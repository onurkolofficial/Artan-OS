//! # Artan Terminal Application (`kernel/src/ui/apps/terminal.rs`)
//!
//! Responsive, scrollable interactive terminal implementing [`DesktopApp`].
//! Executes shell built-ins and launches Ring 3 ELF64 binaries **non-blockingly**
//! (`active_fg_pid`) so `PID 0` continues compositing mouse motion, window resizing,
//! and panel clock updates at full speed while user-space programs run.

#![allow(non_snake_case)]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::framebuffer::RgbColor;
use crate::fs;
use crate::shell::{self, ShellSink};
use crate::task;
use crate::ui::compositor::{Compositor, UI_CHAR_W, UI_LINE_H};
use crate::ui::lifecycle::{AppContext, DesktopApp};
use crate::ui::theme::{ArtanTheme, Rect};

/// Persistent state file recording the last working directory / command across sessions.
const TERMINAL_STATE_PATH: &str = "/Data/Artan/terminal.state";

/// Maximum scrollback lines retained per Terminal window instance.
const MAX_TERM_LINES: usize = 96;

struct TermLine {
    text: String,
    color: RgbColor,
}

/// Ring-buffered colored text surface implementing [`ShellSink`].
pub struct TerminalBuffer {
    lines: Vec<TermLine>,
    active_color: RgbColor,
    line_open: bool,
    max_cols: usize,
}

impl TerminalBuffer {
    fn new() -> Self {
        Self {
            lines: Vec::with_capacity(MAX_TERM_LINES),
            active_color: RgbColor::new(234, 240, 248),
            line_open: false,
            max_cols: 120,
        }
    }

    fn trim_history(&mut self) {
        while self.lines.len() > MAX_TERM_LINES {
            self.lines.remove(0);
        }
    }
}

impl ShellSink for TerminalBuffer {
    fn set_color(&mut self, fg: RgbColor) {
        self.active_color = fg;
    }

    fn write_text(&mut self, s: &str) {
        for ch in s.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                if !self.line_open {
                    self.lines.push(TermLine {
                        text: String::new(),
                        color: self.active_color,
                    });
                }
                self.line_open = false;
                self.trim_history();
            } else {
                if !self.line_open || self.lines.is_empty() {
                    self.lines.push(TermLine {
                        text: String::new(),
                        color: self.active_color,
                    });
                    self.line_open = true;
                }
                if let Some(last) = self.lines.last_mut() {
                    last.color = self.active_color;
                    if last.text.len() < self.max_cols {
                        last.text.push(ch);
                    }
                }
            }
        }
    }

    fn clear(&mut self) {
        self.lines.clear();
        self.line_open = false;
    }
}

/// Interactive `Artan Terminal` window application.
pub struct TerminalApp {
    instance_index: u32,
    buffer: TerminalBuffer,
    input_line: String,
    last_command: String,
    active_fg_pid: Option<u64>,
    focus_tick: u64,
    client_w: i32,
    client_h: i32,
}

impl TerminalApp {
    /// Creates a new `TerminalApp` instance (`instance_index` distinguishes multiple open terminals).
    pub fn new(instance_index: u32) -> Self {
        Self {
            instance_index,
            buffer: TerminalBuffer::new(),
            input_line: String::new(),
            last_command: String::new(),
            active_fg_pid: None,
            focus_tick: 0,
            client_w: 600,
            client_h: 400,
        }
    }

    fn poll_foreground_pid(&mut self) -> bool {
        if let Some(pid) = self.active_fg_pid {
            if !task::is_pid_running(pid) {
                self.active_fg_pid = None;
                task::reap_zombies();
                return true;
            }
        }
        false
    }
}

impl DesktopApp for TerminalApp {
    fn app_id(&self) -> &'static str {
        "artan.terminal"
    }

    fn default_title(&self) -> &str {
        "Artan Terminal"
    }

    fn min_size(&self) -> (i32, i32) {
        (380, 220)
    }

    fn onCreate(&mut self, ctx: &mut AppContext) {
        if self.instance_index > 1 {
            ctx.set_title(format!("Artan Terminal #{}", self.instance_index));
        }

        self.buffer.set_color(RgbColor::new(88, 178, 255));
        self.buffer.write_text(&format!(
            "Artan UI Terminal (Pencere #{}) // Mimari & Yasam Dongusu Hazir\n",
            ctx.window_id
        ));
        self.buffer.set_color(RgbColor::new(148, 162, 180));
        self.buffer
            .write_text("Komutlar: panel [top|bottom|both], open [terminal|filemanager|monitor|settings], wm\n");

        // Restore last saved command hint if `/Data/Artan/terminal.state` exists.
        if let Ok(bytes) = fs::read_file(TERMINAL_STATE_PATH) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                for line in txt.lines() {
                    if let Some(cmd) = line.strip_prefix("last_cmd=") {
                        if !cmd.trim().is_empty() {
                            self.last_command = String::from(cmd.trim());
                        }
                    }
                }
            }
        }
        self.buffer.set_color(RgbColor::new(234, 240, 248));
    }

    fn onStart(&mut self, _ctx: &mut AppContext) {
        let _ = self.poll_foreground_pid();
    }

    fn onResume(&mut self, _ctx: &mut AppContext) {
        self.focus_tick = 0;
        let _ = self.poll_foreground_pid();
    }

    fn onPause(&mut self, _ctx: &mut AppContext) {}

    fn onSaveState(&mut self, _ctx: &mut AppContext) {
        let state_payload = format!(
            "cwd={}\nlast_cmd={}\n",
            shell::current_dir(),
            self.last_command
        );
        let _ = fs::write_file(TERMINAL_STATE_PATH, state_payload.as_bytes());
    }

    fn onClose(&mut self, _ctx: &mut AppContext) -> bool {
        self.active_fg_pid = None;
        true
    }

    fn onResize(&mut self, _ctx: &mut AppContext, width: i32, height: i32) {
        self.client_w = width;
        self.client_h = height;
        let cols = ((width - 20) / UI_CHAR_W).clamp(36, 160) as usize;
        self.buffer.max_cols = cols;
    }

    fn onKey(&mut self, _ctx: &mut AppContext, ch: char) -> bool {
        let _ = self.poll_foreground_pid();

        match ch {
            '\x08' => {
                let _ = self.input_line.pop();
                true
            }
            '\n' => {
                let cmd = self.input_line.clone();
                self.input_line.clear();

                let cwd = shell::current_dir();
                self.buffer.set_color(RgbColor::new(88, 178, 255));
                self.buffer.write_text(&format!("[{}] artan> ", cwd));
                self.buffer.set_color(RgbColor::new(234, 240, 248));
                self.buffer.write_text(&cmd);
                self.buffer.write_text("\n");

                if !cmd.trim().is_empty() {
                    self.last_command = String::from(cmd.trim());
                }

                if let Some(pid) = shell::execute_command_gui(&cmd, &mut self.buffer) {
                    if task::is_pid_running(pid) {
                        self.active_fg_pid = Some(pid);
                    } else {
                        task::reap_zombies();
                    }
                }
                true
            }
            '\x1b' => {
                self.input_line.clear();
                true
            }
            printable if (' '..='~').contains(&printable) => {
                let max_input = self.buffer.max_cols.saturating_sub(14).max(24);
                if self.input_line.len() < max_input {
                    self.input_line.push(printable);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn onTick(&mut self, _ctx: &mut AppContext, tick: u64) -> bool {
        self.focus_tick = tick;
        self.poll_foreground_pid()
    }

    fn onAsyncOutput(&mut self, msg: &str, theme: &ArtanTheme) -> bool {
        if msg.is_empty() {
            return false;
        }
        let fg = if msg.contains("[SECURITY]") {
            theme.warn_amber
        } else {
            theme.ok_green
        };
        self.buffer.set_color(fg);
        self.buffer.write_text(msg);
        if !msg.ends_with('\n') {
            self.buffer.write_text("\n");
        }
        self.buffer.set_color(theme.text_primary);
        let _ = self.poll_foreground_pid();
        true
    }

    fn hasActiveProcess(&self) -> bool {
        self.active_fg_pid.is_some()
    }

    fn onRunElf(&mut self, path: &str, args: &str, theme: &ArtanTheme) -> bool {
        self.buffer.set_color(theme.dir_cyan);
        self.buffer
            .write_text(&format!("[Dosya Yoneticisi] Calistiriliyor: {}\n", path));
        self.buffer.set_color(theme.text_primary);
        if let Some(pid) = shell::launch_elf_gui(path, args, &mut self.buffer) {
            if task::is_pid_running(pid) {
                self.active_fg_pid = Some(pid);
            }
        }
        true
    }

    fn onRender(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        rect: Rect,
        is_focused: bool,
        tick: u64,
    ) {
        comp.fill_rounded_rect_alpha(rect.x, rect.y, rect.w, rect.h, 5, theme.canvas, 208);
        comp.stroke_rect(rect.x, rect.y, rect.w, rect.h, theme.border_inactive);

        let pad_x = rect.x + 10;
        let pad_y = rect.y + 8;
        let inner_w = (rect.w - 20).max(20);
        let max_rows = ((rect.h - 16) / UI_LINE_H).max(1) as usize;
        let history_rows = max_rows.saturating_sub(1);

        let total = self.buffer.lines.len();
        let start = total.saturating_sub(history_rows);

        let mut row_y = pad_y;
        for line in &self.buffer.lines[start..] {
            let fg = adapt_terminal_color(line.color, theme);
            comp.draw_text_clipped(pad_x, row_y, &line.text, fg, inner_w);
            row_y += UI_LINE_H;
        }

        if let Some(pid) = self.active_fg_pid {
            let status = format!("[PID {} Ring 3 calisiyor...] {}", pid, self.input_line);
            comp.draw_text_clipped(pad_x, row_y, &status, theme.warn_amber, inner_w);
        } else {
            let cwd = shell::current_dir();
            let prompt = format!("[{}] artan> ", cwd);
            let prompt_px = (prompt.len() as i32) * UI_CHAR_W;
            comp.draw_text_clipped(pad_x, row_y, &prompt, theme.dir_cyan, inner_w);

            let input_x = pad_x + prompt_px;
            let avail_w = (inner_w - prompt_px).max(0);
            comp.draw_text_clipped(input_x, row_y, &self.input_line, theme.text_primary, avail_w);

            if is_focused && ((tick / 45) & 1) == 0 {
                let cur_x = input_x + (self.input_line.len() as i32) * UI_CHAR_W;
                if cur_x + UI_CHAR_W <= pad_x + inner_w {
                    comp.fill_rect(cur_x, row_y + 13, UI_CHAR_W - 1, 2, theme.dir_cyan);
                }
            }
        }
    }
}

/// Maps terminal line colors smoothly onto `theme` so scrollback lines remain high-contrast
/// when switching live between Dark Mode and Light Mode.
fn adapt_terminal_color(raw: RgbColor, theme: &ArtanTheme) -> RgbColor {
    if !theme.is_light() {
        return raw;
    }
    let r = ((raw.0 >> 16) & 0xFF) as i32;
    let g = ((raw.0 >> 8) & 0xFF) as i32;
    let b = (raw.0 & 0xFF) as i32;

    if r > 200 && g > 200 && b > 200 {
        theme.text_primary
    } else if b > r + 50 {
        theme.dir_cyan
    } else if g > r + 35 && g > b + 15 {
        theme.ok_green
    } else if r > 180 && b < 100 {
        theme.warn_amber
    } else if (r - g).abs() < 40 && (g - b).abs() < 40 {
        theme.text_muted
    } else {
        theme.text_primary
    }
}
