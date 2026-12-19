//! # Artan Terminal — Standalone Ring 3 `.artapp` Application
//!
//! Isolated Ring 3 graphical terminal executing commands via `SYS_EXEC_SHELL`
//! and streaming asynchronous Ring 3 child outputs via `SYS_POLL_CONSOLE`.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{exec_shell, poll_console, sys_config};
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, Color, Rect, Theme, WindowConfig,
};

libartan::entry_point!(run);

const MAX_LINES: usize = 240;
const KEY_UP: char = '\u{F700}';
const KEY_DOWN: char = '\u{F701}';

struct TermLine {
    text: String,
    tone: u8, // 0=normal, 1=accent, 2=green, 3=amber
}

struct TerminalWindow {
    loc: LocaleCatalog,
    lines: Vec<TermLine>,
    input: String,
    history: Vec<String>,
    hist_idx: Option<usize>,
    scroll_offset: usize,
    cwd: String,
    blink_on: bool,
    last_blink_ms: u64,
    height: i32,
}

impl TerminalWindow {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.terminal");
        let welcome_msg = loc.tr(
            "terminal.welcome",
            "Artan OS Native Terminal — Type 'help' for commands.",
        );
        let mut s = Self {
            loc,
            lines: Vec::new(),
            input: String::new(),
            history: Vec::new(),
            hist_idx: None,
            scroll_offset: 0,
            cwd: String::from("/"),
            blink_on: true,
            last_blink_ms: 0,
            height: 410,
        };
        s.push_line(
            format!(
                "Artan OS Ring 3 Terminal (PID {}) // Isolated .artapp Mode",
                libartan::getpid()
            ),
            1,
        );
        s.push_line(welcome_msg, 0);
        s.sync_cwd();
        s
    }

    fn sync_cwd(&mut self) {
        let raw = sys_config();
        for line in raw.lines() {
            if let Some(v) = line.strip_prefix("cwd=") {
                self.cwd = String::from(v.trim());
                return;
            }
        }
    }

    fn push_line(&mut self, text: String, tone: u8) {
        self.lines.push(TermLine { text, tone });
        if self.lines.len() > MAX_LINES {
            self.lines.remove(0);
        }
    }

    fn append_output(&mut self, raw: &str, default_tone: u8) {
        for line in raw.lines() {
            if line == "\x0c" {
                self.lines.clear();
                continue;
            }
            let tone = if line.starts_with("[SECURITY]") || line.starts_with("[CRASH]") {
                3
            } else if line.starts_with("[ARTAPP]")
                || line.starts_with("ARTAPP:")
                || (line.starts_with('[') && line.ends_with(']'))
            {
                1
            } else {
                default_tone
            };
            self.push_line(String::from(line), tone);
        }
    }

    fn max_visible_lines(&self) -> usize {
        let area_h = (self.height - 8).max(80);
        ((area_h - 32) / 18).max(1) as usize
    }

    fn submit(&mut self) {
        let cmd = String::from(self.input.trim());
        let prompt_line = format!("[{}] artan> {}", self.cwd, cmd);
        self.push_line(prompt_line, 1);
        self.input.clear();
        self.hist_idx = None;
        self.scroll_offset = 0;

        if cmd.is_empty() {
            return;
        }
        self.history.push(cmd.clone());
        if self.history.len() > 32 {
            self.history.remove(0);
        }

        if cmd == "clear" {
            self.lines.clear();
            return;
        }

        let out = exec_shell(&cmd);
        if out.contains('\x0c') {
            self.lines.clear();
        } else if !out.is_empty() {
            self.append_output(&out, 0);
        }
        self.sync_cwd();
    }
}

impl AppHandler for TerminalWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        win.setTitle(&self.loc.tr("terminal.title", "Artan Terminal"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("terminal.title", "Artan Terminal"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, _width: i32, height: i32) {
        self.height = height;
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        let max_scroll = self.lines.len().saturating_sub(self.max_visible_lines());
        let prev = self.scroll_offset;
        if delta_y < 0 {
            self.scroll_offset = (self.scroll_offset + 3).min(max_scroll);
        } else if delta_y > 0 {
            self.scroll_offset = self.scroll_offset.saturating_sub(3);
        }
        self.scroll_offset != prev
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, uptime_ms: u64) -> bool {
        let mut dirty = false;
        let async_out = poll_console();
        if !async_out.is_empty() {
            self.append_output(&async_out, 2);
            dirty = true;
        }
        if uptime_ms.saturating_sub(self.last_blink_ms) >= 500 {
            self.last_blink_ms = uptime_ms;
            self.blink_on = !self.blink_on;
            dirty = true;
        }
        dirty
    }

    fn onDrop(
        &mut self,
        _win: &mut ArtanWindow,
        _x: i32,
        _y: i32,
        _mime: u32,
        payload: &str,
    ) -> bool {
        let first = payload.lines().next().unwrap_or(payload).trim();
        if first.is_empty() {
            return false;
        }
        if !self.input.is_empty() && !self.input.ends_with(' ') {
            self.input.push(' ');
        }
        for c in first.chars() {
            if self.input.len() >= 160 {
                break;
            }
            if !c.is_control() {
                self.input.push(c);
            }
        }
        self.scroll_offset = 0;
        true
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        match ch {
            '\x03' => {
                // Ctrl+C: copy active command input (or last terminal output line if empty).
                let to_copy = if !self.input.is_empty() {
                    self.input.as_str()
                } else {
                    self.lines.last().map(|l| l.text.as_str()).unwrap_or("")
                };
                if !to_copy.is_empty() {
                    let _ = libartan::clipboard_set(to_copy);
                }
                false
            }
            '\x04' => {
                // Ctrl+X: cut active command input into the system clipboard.
                if !self.input.is_empty() {
                    let _ = libartan::clipboard_set(&self.input);
                    self.input.clear();
                    return true;
                }
                false
            }
            '\x05' => {
                // Ctrl+V: paste text from the Artan OS system clipboard.
                let clip = libartan::clipboard_get();
                let line = clip.lines().next().unwrap_or("");
                if line.is_empty() {
                    return false;
                }
                for c in line.chars() {
                    if self.input.len() >= 160 {
                        break;
                    }
                    if !c.is_control() {
                        self.input.push(c);
                    }
                }
                self.scroll_offset = 0;
                true
            }
            '\n' | '\r' => {
                self.submit();
                true
            }
            '\x08' => {
                self.scroll_offset = 0;
                self.input.pop();
                true
            }
            KEY_UP => {
                if !self.history.is_empty() {
                    let next = match self.hist_idx {
                        None => self.history.len() - 1,
                        Some(i) => i.saturating_sub(1),
                    };
                    self.hist_idx = Some(next);
                    self.input = self.history[next].clone();
                    return true;
                }
                false
            }
            KEY_DOWN => {
                if let Some(i) = self.hist_idx {
                    if i + 1 < self.history.len() {
                        self.hist_idx = Some(i + 1);
                        self.input = self.history[i + 1].clone();
                    } else {
                        self.hist_idx = None;
                        self.input.clear();
                    }
                    return true;
                }
                false
            }
            c if !c.is_control() && (c as u32) < 0xE000 => {
                if self.input.len() < 160 {
                    self.scroll_offset = 0;
                    self.input.push(c);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();

        let area = Rect::new(4, 4, (w - 8).max(120), (h - 8).max(80));
        canvas.fill_rounded_rect(area, 8, theme.bg.with_alpha(206));
        canvas.stroke_rounded_rect(area, 8, theme.border.with_alpha(110));

        let line_h = 18;
        let max_vis = ((area.h - 32) / line_h).max(1) as usize;
        let max_scroll = self.lines.len().saturating_sub(max_vis);
        let eff_scroll = self.scroll_offset.min(max_scroll);
        let end = self.lines.len().saturating_sub(eff_scroll);
        let start = end.saturating_sub(max_vis);

        let text_max_w = area.w - 28;
        let mut y = area.y + 8;
        for line in &self.lines[start..end] {
            let col = match line.tone {
                1 => theme.accent,
                2 => theme.ok_green,
                3 => theme.warn_amber,
                _ => theme.text_primary,
            };
            canvas.draw_text(area.x + 10, y, &line.text, col, text_max_w);
            y += line_h;
        }

        if eff_scroll == 0 {
            let prompt = format!(
                "[{}] artan> {}{}",
                self.cwd,
                self.input,
                if self.blink_on { "_" } else { "" }
            );
            canvas.draw_text(area.x + 10, y, &prompt, theme.accent, text_max_w);
        } else {
            let hint = format!("-- Scrolled up {} lines (scroll down or type to return) --", eff_scroll);
            canvas.draw_text(area.x + 10, area.bottom() - 22, &hint, theme.text_muted, text_max_w);
        }

        // Subtle scrollbar thumb when scrollback exceeds visible viewport
        if self.lines.len() > max_vis {
            let track_h = (area.h - 16).max(24);
            let thumb_h = ((max_vis as i32 * track_h) / (self.lines.len() as i32)).clamp(20, track_h);
            let travel = (track_h - thumb_h).max(0);
            let frac = max_scroll.saturating_sub(eff_scroll);
            let thumb_y = area.y + 8 + if max_scroll > 0 {
                (frac as i32 * travel) / (max_scroll as i32)
            } else {
                travel
            };
            canvas.fill_rounded_rect(
                Rect::new(area.right() - 8, thumb_y, 4, thumb_h),
                2,
                theme.accent.with_alpha(165),
            );
        }
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.terminal",
            title: "Artan Terminal",
            width: 640,
            height: 410,
            min_width: 380,
            min_height: 240,
        },
        TerminalWindow::new(),
    )
}
