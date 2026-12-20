//! # Artan Terminal (`terminal.artapp` — Artan UI CSD)
//!
//! Modern Client-Side Decorated (`HIDE_TITLEBAR`) Ring 3 graphical terminal with:
//! - CSD header displaying active working directory badge + `Clear` & `Copy` header actions
//! - Free-area dragging from header strip
//! - Interactive `ScrollState` scrollbar + wheel scrollback
//! - Real `keys::UP`/`DOWN` command history, `Ctrl+C/X/V` clipboard, Drag-and-Drop path insertion,
//!   and dynamic `IBEAM` cursor inside the console viewport.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{clipboard_get, clipboard_set, cursor_kind, exec_shell, poll_console, sys_config};
use libartan_ui::{
    draw_button, keys, AppHandler, ArtanApp, ArtanWindow, ButtonVariant, Canvas, Color, CsdState,
    PointerEvent, Rect, ScrollState, Theme, UiState, WidgetId, WindowConfig, CSD_HEADER_H,
};

libartan::entry_point!(run);

const MAX_LINES: usize = 320;
const LINE_H: i32 = 18;
const ID_CLEAR: WidgetId = 10;
const ID_COPY: WidgetId = 11;

struct TermLine {
    text: String,
    tone: u8, // 0=normal, 1=accent, 2=green, 3=amber
}

struct TerminalWindow {
    loc: LocaleCatalog,
    ui: UiState,
    csd: CsdState,
    scroll: ScrollState,
    lines: Vec<TermLine>,
    input: String,
    history: Vec<String>,
    hist_idx: Option<usize>,
    cwd: String,
    blink_on: bool,
    last_blink_ms: u64,
    width: i32,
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
            ui: UiState::new(),
            csd: CsdState::new(),
            scroll: ScrollState::new(),
            lines: Vec::new(),
            input: String::new(),
            history: Vec::new(),
            hist_idx: None,
            cwd: String::from("/"),
            blink_on: true,
            last_blink_ms: 0,
            width: 680,
            height: 440,
        };
        s.push_line(
            format!(
                "Artan OS Ring 3 Terminal (PID {}) // Artan UI",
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

    fn area_rect(&self) -> Rect {
        Rect::new(8, CSD_HEADER_H + 6, (self.width - 16).max(160), (self.height - CSD_HEADER_H - 14).max(100))
    }

    fn header_btns(&self) -> [Rect; 2] {
        [
            Rect::new((self.width - 232).max(180), 8, 54, 28),
            Rect::new((self.width - 172).max(240), 8, 54, 28),
        ]
    }

    fn scroll_to_bottom(&mut self) {
        let area = self.area_rect();
        let content_h = ((self.lines.len() + 1) as i32) * LINE_H + 16;
        self.scroll.set_bounds(content_h, area.h - 14);
        self.scroll.offset = self.scroll.max_offset();
    }

    fn push_line(&mut self, text: String, tone: u8) {
        self.lines.push(TermLine { text, tone });
        if self.lines.len() > MAX_LINES {
            self.lines.remove(0);
        }
        self.scroll_to_bottom();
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

    fn submit(&mut self) {
        let cmd = String::from(self.input.trim());
        let prompt_line = format!("[{}] artan> {}", self.cwd, cmd);
        self.push_line(prompt_line, 1);
        self.input.clear();
        self.hist_idx = None;

        if cmd.is_empty() {
            self.scroll_to_bottom();
            return;
        }
        self.history.push(cmd.clone());
        if self.history.len() > 48 {
            self.history.remove(0);
        }

        if cmd == "clear" {
            self.lines.clear();
            self.scroll_to_bottom();
            return;
        }

        let out = exec_shell(&cmd);
        if out.contains('\x0c') {
            self.lines.clear();
        } else if !out.is_empty() {
            self.append_output(&out, 0);
        }
        self.sync_cwd();
        self.scroll_to_bottom();
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let hbtns = self.header_btns();
        let mut dirty = false;

        if self.ui.interact(ID_CLEAR, hbtns[0], ev) {
            self.lines.clear();
            self.scroll_to_bottom();
            dirty = true;
        }
        if self.ui.interact(ID_COPY, hbtns[1], ev) {
            let mut all = String::new();
            for l in &self.lines {
                all.push_str(&l.text);
                all.push('\n');
            }
            let _ = clipboard_set(&all);
            dirty = true;
        }

        if self.csd.interact_header(win, &mut self.ui, ev, &hbtns) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let area = self.area_rect();
        let sb_track = Rect::new(area.right() - 10, area.y + 6, 7, area.h - 12);
        if self.scroll.interact_scrollbar(sb_track, ev) {
            dirty = true;
        }

        let (mx, my) = ev.coords();
        if self.ui.hovered.is_some() {
            win.setCursor(cursor_kind::HAND);
        } else if area.contains(mx, my) && !sb_track.contains(mx, my) {
            win.setCursor(cursor_kind::IBEAM);
        } else {
            win.setCursor(cursor_kind::ARROW);
        }

        let vis = self.ui.finish(ev);
        dirty || vis
    }
}

impl AppHandler for TerminalWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        win.setTitle(&self.loc.tr("terminal.title", "Artan Terminal"));
        self.scroll_to_bottom();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("terminal.title", "Artan Terminal"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
        self.scroll_to_bottom();
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.handle_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        let area = self.area_rect();
        let content_h = ((self.lines.len() + 1) as i32) * LINE_H + 16;
        self.scroll.set_bounds(content_h, area.h - 14);
        self.scroll.scroll_wheel(delta_y, LINE_H * 3)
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
            if self.input.len() >= 180 {
                break;
            }
            if !c.is_control() {
                self.input.push(c);
            }
        }
        self.scroll_to_bottom();
        true
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        match ch {
            keys::CTRL_C => {
                let to_copy = if !self.input.is_empty() {
                    self.input.as_str()
                } else {
                    self.lines.last().map(|l| l.text.as_str()).unwrap_or("")
                };
                if !to_copy.is_empty() {
                    let _ = clipboard_set(to_copy);
                }
                false
            }
            keys::CTRL_X => {
                if !self.input.is_empty() {
                    let _ = clipboard_set(&self.input);
                    self.input.clear();
                    return true;
                }
                false
            }
            keys::CTRL_V => {
                let clip = clipboard_get();
                let line = clip.lines().next().unwrap_or("");
                if line.is_empty() {
                    return false;
                }
                for c in line.chars() {
                    if self.input.len() >= 180 {
                        break;
                    }
                    if !c.is_control() {
                        self.input.push(c);
                    }
                }
                self.scroll_to_bottom();
                true
            }
            keys::ENTER | '\r' => {
                self.submit();
                true
            }
            keys::BACKSPACE => {
                self.scroll_to_bottom();
                self.input.pop();
                true
            }
            keys::UP => {
                if !self.history.is_empty() {
                    let next = match self.hist_idx {
                        None => self.history.len() - 1,
                        Some(i) => i.saturating_sub(1),
                    };
                    self.hist_idx = Some(next);
                    self.input = self.history[next].clone();
                    self.scroll_to_bottom();
                    return true;
                }
                false
            }
            keys::DOWN => {
                if let Some(i) = self.hist_idx {
                    if i + 1 < self.history.len() {
                        self.hist_idx = Some(i + 1);
                        self.input = self.history[i + 1].clone();
                    } else {
                        self.hist_idx = None;
                        self.input.clear();
                    }
                    self.scroll_to_bottom();
                    return true;
                }
                false
            }
            c if !c.is_control() && (c as u32) < 0xE000 => {
                if self.input.len() < 180 {
                    self.input.push(c);
                    self.scroll_to_bottom();
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("terminal.title", "Artan Terminal");
        CsdState::draw_header(canvas, theme, &self.ui, &title, &self.cwd);
        let hbtns = self.header_btns();
        draw_button(canvas, theme, &self.ui, ID_CLEAR, hbtns[0], "Clear", ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, ID_COPY, hbtns[1], "Copy", ButtonVariant::Subtle, 1);

        let area = self.area_rect();
        let term_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(145)
        } else {
            theme.bg.with_alpha(104)
        };
        canvas.fill_rounded_rect(area, 10, term_bg);
        canvas.stroke_rounded_rect(
            area,
            10,
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 26)
            },
        );

        let total_rows = self.lines.len() + 1;
        self.scroll.set_bounds((total_rows as i32) * LINE_H + 16, area.h - 14);

        let text_max_w = area.w - 30;
        let first_idx = (self.scroll.offset / LINE_H).max(0) as usize;
        let vis_count = ((area.h - 12) / LINE_H + 2).max(1) as usize;
        for row in first_idx..(first_idx + vis_count).min(total_rows) {
            let py = area.y + 8 + (row as i32) * LINE_H - self.scroll.offset;
            if py + LINE_H < area.y + 4 || py > area.bottom() - 14 {
                continue;
            }
            if row < self.lines.len() {
                let line = &self.lines[row];
                let col = match line.tone {
                    1 => theme.accent,
                    2 => theme.ok_green,
                    3 => theme.warn_amber,
                    _ => theme.text_primary,
                };
                canvas.draw_text(area.x + 12, py, &line.text, col, text_max_w);
            } else {
                let prompt = format!(
                    "[{}] artan> {}{}",
                    self.cwd,
                    self.input,
                    if self.blink_on { "_" } else { "" }
                );
                canvas.draw_text(area.x + 12, py, &prompt, theme.accent, text_max_w);
            }
        }

        self.scroll
            .draw_scrollbar(canvas, theme, Rect::new(area.right() - 10, area.y + 6, 7, area.h - 12));
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.terminal",
            title: "Artan Terminal",
            width: 680,
            height: 440,
            min_width: 440,
            min_height: 280,
        },
        TerminalWindow::new(),
    )
}
