use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{clipboard_get, clipboard_set, exec_shell, poll_console, spawn_app, sys_config};
use libartan_ui::{
    keys, AppHandler, ArtanApp, ArtanWindow, Canvas, ContextMenuState, CsdState, PointerEvent,
    ScrollState, Theme, UiState, ViewTree, WindowConfig,
};

use crate::id;
use crate::layouts::term_layout::TermLayout;
use crate::models::term_model::*;

pub(crate) struct TerminalWindow {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) scroll: ScrollState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) lines: Vec<TermLine>,
    pub(crate) input: String,
    pub(crate) cursor: usize,
    pub(crate) block_lines: Vec<String>,
    pub(crate) block_depth: usize,
    pub(crate) history: Vec<String>,
    pub(crate) hist_idx: Option<usize>,
    pub(crate) cwd: String,
    pub(crate) blink_on: bool,
    pub(crate) last_blink_ms: u64,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) tree: ViewTree,
}


impl TerminalWindow {
    fn new(initial_dir: &str) -> Self {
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
            ctx_menu: ContextMenuState::new(),
            lines: Vec::new(),
            input: String::new(),
            cursor: 0,
            block_lines: Vec::new(),
            block_depth: 0,
            history: Vec::new(),
            hist_idx: None,
            cwd: String::from("/"),
            blink_on: true,
            last_blink_ms: 0,
            width: 680,
            height: 440,
            tree: ViewTree::new(),
        };
        s.push_line(
            format!(
                "Artan OS Ring 3 Terminal (PID {}) // Artan UI",
                libartan::getpid()
            ),
            1,
        );
        s.push_line(welcome_msg, 0);
        s.load_history();
        s.sync_cwd();
        let raw_arg = initial_dir.trim();
        if let Some(exec_cmd) = raw_arg.strip_prefix("--exec ") {
            let cmd = exec_cmd.trim();
            if !cmd.is_empty() {
                s.run_command_now(cmd);
            }
        } else {
            let script_arg = if let Some(rest) = raw_arg.strip_prefix("--run ") {
                Some(rest.trim())
            } else if raw_arg.to_ascii_lowercase().ends_with(".artsc") {
                Some(raw_arg)
            } else {
                None
            };
            if let Some(script_path) = script_arg {
                if !script_path.is_empty() {
                    s.run_script_now(script_path);
                }
            } else if raw_arg.starts_with('/') {
                let _ = exec_shell(&format!("cd {}", raw_arg));
                s.sync_cwd();
            }
        }
        s
    }

    pub(crate) fn run_command_now(&mut self, cmd: &str) {
        let prompt_line = format!("[{}] artan> {}", self.cwd, cmd);
        self.push_line(prompt_line, 1);
        let out = exec_shell(cmd);
        if !out.is_empty() {
            self.append_output(&out, 0);
        }
        self.sync_cwd();
        self.scroll_to_bottom();
    }

    pub(crate) fn run_script_now(&mut self, script_path: &str) {
        let cmd = format!("artsc \"{}\"", script_path);
        self.run_command_now(&cmd);
    }

    pub(crate) fn sync_cwd(&mut self) {
        let raw = sys_config();
        for line in raw.lines() {
            if let Some(v) = line.strip_prefix("cwd=") {
                self.cwd = String::from(v.trim());
                return;
            }
        }
    }


    pub(crate) fn rebuild_layout(&mut self) {
        TermLayout::build(&mut self.tree, self.width, self.height);
    }
}

impl AppHandler for TerminalWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        self.rebuild_layout();
        win.setTitle(&self.loc.tr("terminal.title", "Terminal"));
        self.scroll_to_bottom();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("terminal.title", "Terminal"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
        self.rebuild_layout();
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
        let area = self.tree.rectOf(id::TERM_AREA);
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
        if first.to_ascii_lowercase().ends_with(".artsc") {
            self.run_script_now(first);
            return true;
        }
        if !self.input.is_empty() && !self.input.ends_with(' ') {
            self.insert_at_cursor(" ");
        }
        self.insert_at_cursor(first);
        self.scroll_to_bottom();
        true
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.on_key(ch);
            if let Some(id) = picked {
                match id {
                    CTX_COPY => {
                        let mut all = String::new();
                        for l in &self.lines {
                            all.push_str(&l.text);
                            all.push('\n');
                        }
                        let _ = clipboard_set(&all);
                    }
                    CTX_PASTE => {
                        let txt = clipboard_get();
                        self.insert_at_cursor(&txt);
                    }
                    CTX_CLEAR => {
                        self.lines.clear();
                        self.scroll_to_bottom();
                    }
                    CTX_MONITOR => {
                        let _ = spawn_app("/System/Apps/monitor.artapp", "");
                    }
                    _ => {}
                }
                return true;
            }
            if consumed {
                return true;
            }
        }
        let max_c = self.input.chars().count();
        self.cursor = self.cursor.min(max_c);
        match ch {
            keys::CTRL_L => {
                self.lines.clear();
                self.scroll_to_bottom();
                true
            }
            keys::CTRL_A | keys::HOME => {
                self.cursor = 0;
                self.blink_on = true;
                true
            }
            keys::END => {
                self.cursor = max_c;
                self.blink_on = true;
                true
            }
            keys::LEFT => {
                if libartan_ui::ctrl_held() {
                    let chars: Vec<char> = self.input.chars().collect();
                    let mut c = self.cursor;
                    while c > 0 && chars[c - 1].is_whitespace() {
                        c -= 1;
                    }
                    while c > 0 && !chars[c - 1].is_whitespace() {
                        c -= 1;
                    }
                    self.cursor = c;
                } else if self.cursor > 0 {
                    self.cursor -= 1;
                }
                self.blink_on = true;
                true
            }
            keys::RIGHT => {
                if libartan_ui::ctrl_held() {
                    let chars: Vec<char> = self.input.chars().collect();
                    let mut c = self.cursor;
                    while c < max_c && !chars[c].is_whitespace() {
                        c += 1;
                    }
                    while c < max_c && chars[c].is_whitespace() {
                        c += 1;
                    }
                    self.cursor = c;
                } else if self.cursor < max_c {
                    self.cursor += 1;
                }
                self.blink_on = true;
                true
            }
            keys::PAGE_UP => {
                let step = (self.tree.rectOf(id::TERM_AREA).h - LINE_H * 2).max(LINE_H * 3);
                self.scroll.offset = (self.scroll.offset - step).max(0);
                true
            }
            keys::PAGE_DOWN => {
                let step = (self.tree.rectOf(id::TERM_AREA).h - LINE_H * 2).max(LINE_H * 3);
                let max_o = self.scroll.max_offset();
                self.scroll.offset = (self.scroll.offset + step).min(max_o);
                true
            }
            keys::ESC => {
                if self.block_depth > 0 {
                    self.block_lines.clear();
                    self.block_depth = 0;
                    self.input.clear();
                    self.cursor = 0;
                    self.push_line(String::from("(script block cancelled)"), 3);
                    return true;
                }
                false
            }
            keys::CTRL_C => {
                if self.block_depth > 0 {
                    self.block_lines.clear();
                    self.block_depth = 0;
                    self.input.clear();
                    self.cursor = 0;
                    self.push_line(String::from("^C (script block cancelled)"), 3);
                    return true;
                }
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
                    self.cursor = 0;
                    return true;
                }
                false
            }
            keys::CTRL_V => {
                let clip = clipboard_get();
                if clip.is_empty() {
                    return false;
                }
                self.insert_at_cursor(&clip);
                self.scroll_to_bottom();
                true
            }
            keys::ENTER | '\r' => {
                self.submit();
                true
            }
            '\t' => {
                self.tab_complete();
                true
            }
            keys::BACKSPACE => {
                self.scroll_to_bottom();
                if self.cursor > 0 {
                    let b0 = Self::byte_idx(&self.input, self.cursor - 1);
                    let b1 = Self::byte_idx(&self.input, self.cursor);
                    self.input.drain(b0..b1);
                    self.cursor -= 1;
                }
                self.blink_on = true;
                true
            }
            keys::DELETE => {
                self.scroll_to_bottom();
                if self.cursor < max_c {
                    let b0 = Self::byte_idx(&self.input, self.cursor);
                    let b1 = Self::byte_idx(&self.input, self.cursor + 1);
                    self.input.drain(b0..b1);
                }
                self.blink_on = true;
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
                    self.cursor = self.input.chars().count();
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
                    self.cursor = self.input.chars().count();
                    self.scroll_to_bottom();
                    return true;
                }
                false
            }
            c if !c.is_control() && (c as u32) < 0xE000 => {
                if self.input.len() < 180 {
                    let bi = Self::byte_idx(&self.input, self.cursor);
                    self.input.insert(bi, c);
                    self.cursor += 1;
                    self.blink_on = true;
                    self.scroll_to_bottom();
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.render_main(canvas, theme);
    }
}

pub fn run(args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.terminal",
            title: "Terminal",
            width: 680,
            height: 440,
            min_width: 440,
            min_height: 280,
        },
        TerminalWindow::new(args),
    )
}
