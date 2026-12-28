use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{clipboard_get, clipboard_set, exec_shell, poll_console, spawn_app, sys_config};
use libartan_ui::{
    keys, AppHandler, ArtanApp, ArtanWindow, Canvas, ContextMenuState, CsdState, PointerEvent,
    TabStrip, Theme, Tooltip, UiState, ViewTree, WindowConfig, CSD_HEADER_H,
};

use crate::id;
use crate::layouts::term_layout::TermLayout;
use crate::models::term_model::*;

pub(crate) struct TerminalWindow {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) tooltip: Tooltip,
    pub(crate) tabs: Vec<TermTab>,
    pub(crate) active_tab: usize,
    pub(crate) tab_strip: TabStrip,
    pub(crate) history: Vec<String>,
    pub(crate) blink_on: bool,
    pub(crate) last_blink_ms: u64,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) tree: ViewTree,
}

impl TerminalWindow {
    fn new(initial_dir: &str) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.terminal");
        let mut s = Self {
            loc,
            ui: UiState::new(),
            csd: CsdState::new(),
            ctx_menu: ContextMenuState::new(),
            tooltip: Tooltip::new(),
            tabs: vec![TermTab::new(String::from("/"))],
            active_tab: 0,
            tab_strip: TabStrip::new(id::TAB_STRIP),
            history: Vec::new(),
            blink_on: true,
            last_blink_ms: 0,
            width: 680,
            height: 440,
            tree: ViewTree::new(),
        };
        s.init_tab_banner();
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

    #[inline]
    pub(crate) fn cur(&self) -> &TermTab {
        let idx = self.active_tab.min(self.tabs.len() - 1);
        &self.tabs[idx]
    }

    #[inline]
    pub(crate) fn cur_mut(&mut self) -> &mut TermTab {
        let idx = self.active_tab.min(self.tabs.len() - 1);
        &mut self.tabs[idx]
    }

    pub(crate) fn init_tab_banner(&mut self) {
        let welcome_msg = self.loc.tr(
            "terminal.welcome",
            "Artan OS Native Terminal — Type 'help' for commands.",
        );
        self.push_line(
            format!(
                "Artan OS Ring 3 Terminal (PID {}) // Artan UI",
                libartan::getpid()
            ),
            1,
        );
        self.push_line(welcome_msg, 0);
    }

    pub(crate) fn run_command_now(&mut self, cmd: &str) {
        self.sync_kernel_cwd();
        let prompt_line = format!("[{}] artan> {}", self.cur().cwd, cmd);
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
                self.cur_mut().cwd = String::from(v.trim());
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
        let zone = self.tree.rectOf(id::TAB_STRIP);
        self.tab_strip
            .ensure_visible(zone, self.tabs.len(), self.active_tab, self.tabs.len() < MAX_TABS);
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

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        if y >= 0 && y < CSD_HEADER_H {
            let zone = self.tree.rectOf(id::TAB_STRIP);
            return self.tab_strip.scroll_wheel(
                zone,
                self.tabs.len(),
                self.tabs.len() < MAX_TABS,
                x,
                y,
                delta_y,
            );
        }
        let area = self.tree.rectOf(id::TERM_AREA);
        let tab = self.cur_mut();
        let content_h = ((tab.lines.len() + 1) as i32) * LINE_H + 16;
        tab.scroll.set_bounds(content_h, area.h - 14);
        tab.scroll.scroll_wheel(delta_y, LINE_H * 3)
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, uptime_ms: u64) -> bool {
        let mut dirty = false;
        if self.tooltip.update(uptime_ms) {
            dirty = true;
        }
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
        let need_space = {
            let inp = &self.cur().input;
            !inp.is_empty() && !inp.ends_with(' ')
        };
        if need_space {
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
                        for l in &self.cur().lines {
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
                        self.cur_mut().lines.clear();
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
        let max_c = self.cur().input.chars().count();
        self.cur_mut().cursor = self.cur().cursor.min(max_c);
        match ch {
            keys::CTRL_T => {
                self.open_new_tab();
                true
            }
            keys::CTRL_W => {
                if self.tabs.len() > 1 {
                    self.close_tab(self.active_tab);
                    return true;
                }
                false
            }
            keys::CTRL_L => {
                self.cur_mut().lines.clear();
                self.scroll_to_bottom();
                true
            }
            keys::CTRL_A | keys::HOME => {
                self.cur_mut().cursor = 0;
                self.blink_on = true;
                true
            }
            keys::END => {
                self.cur_mut().cursor = max_c;
                self.blink_on = true;
                true
            }
            keys::LEFT => {
                if libartan_ui::ctrl_held() {
                    let tab = self.cur_mut();
                    let chars: Vec<char> = tab.input.chars().collect();
                    let mut c = tab.cursor;
                    while c > 0 && chars[c - 1].is_whitespace() {
                        c -= 1;
                    }
                    while c > 0 && !chars[c - 1].is_whitespace() {
                        c -= 1;
                    }
                    tab.cursor = c;
                } else {
                    let tab = self.cur_mut();
                    if tab.cursor > 0 {
                        tab.cursor -= 1;
                    }
                }
                self.blink_on = true;
                true
            }
            keys::RIGHT => {
                if libartan_ui::ctrl_held() {
                    let tab = self.cur_mut();
                    let chars: Vec<char> = tab.input.chars().collect();
                    let mut c = tab.cursor;
                    while c < max_c && !chars[c].is_whitespace() {
                        c += 1;
                    }
                    while c < max_c && chars[c].is_whitespace() {
                        c += 1;
                    }
                    tab.cursor = c;
                } else {
                    let tab = self.cur_mut();
                    if tab.cursor < max_c {
                        tab.cursor += 1;
                    }
                }
                self.blink_on = true;
                true
            }
            keys::PAGE_UP => {
                let step = (self.tree.rectOf(id::TERM_AREA).h - LINE_H * 2).max(LINE_H * 3);
                let tab = self.cur_mut();
                tab.scroll.offset = (tab.scroll.offset - step).max(0);
                true
            }
            keys::PAGE_DOWN => {
                let step = (self.tree.rectOf(id::TERM_AREA).h - LINE_H * 2).max(LINE_H * 3);
                let tab = self.cur_mut();
                let max_o = tab.scroll.max_offset();
                tab.scroll.offset = (tab.scroll.offset + step).min(max_o);
                true
            }
            keys::ESC => {
                if self.cur().block_depth > 0 {
                    let tab = self.cur_mut();
                    tab.block_lines.clear();
                    tab.block_depth = 0;
                    tab.input.clear();
                    tab.cursor = 0;
                    self.push_line(String::from("(script block cancelled)"), 3);
                    return true;
                }
                false
            }
            keys::CTRL_C => {
                if self.cur().block_depth > 0 {
                    let tab = self.cur_mut();
                    tab.block_lines.clear();
                    tab.block_depth = 0;
                    tab.input.clear();
                    tab.cursor = 0;
                    self.push_line(String::from("^C (script block cancelled)"), 3);
                    return true;
                }
                let tab = self.cur();
                let to_copy = if !tab.input.is_empty() {
                    tab.input.as_str()
                } else {
                    tab.lines.last().map(|l| l.text.as_str()).unwrap_or("")
                };
                if !to_copy.is_empty() {
                    let _ = clipboard_set(to_copy);
                }
                false
            }
            keys::CTRL_X => {
                let tab = self.cur_mut();
                if !tab.input.is_empty() {
                    let _ = clipboard_set(&tab.input);
                    tab.input.clear();
                    tab.cursor = 0;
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
                let tab = self.cur_mut();
                if tab.cursor > 0 {
                    let b0 = Self::byte_idx(&tab.input, tab.cursor - 1);
                    let b1 = Self::byte_idx(&tab.input, tab.cursor);
                    tab.input.drain(b0..b1);
                    tab.cursor -= 1;
                }
                self.blink_on = true;
                true
            }
            keys::DELETE => {
                self.scroll_to_bottom();
                let tab = self.cur_mut();
                if tab.cursor < max_c {
                    let b0 = Self::byte_idx(&tab.input, tab.cursor);
                    let b1 = Self::byte_idx(&tab.input, tab.cursor + 1);
                    tab.input.drain(b0..b1);
                }
                self.blink_on = true;
                true
            }
            keys::UP => {
                if !self.history.is_empty() {
                    let next = match self.cur().hist_idx {
                        None => self.history.len() - 1,
                        Some(i) => i.saturating_sub(1),
                    };
                    let cmd_str = self.history[next].clone();
                    let tab = self.cur_mut();
                    tab.hist_idx = Some(next);
                    tab.input = cmd_str;
                    tab.cursor = tab.input.chars().count();
                    self.scroll_to_bottom();
                    return true;
                }
                false
            }
            keys::DOWN => {
                if let Some(i) = self.cur().hist_idx {
                    if i + 1 < self.history.len() {
                        let cmd_str = self.history[i + 1].clone();
                        let tab = self.cur_mut();
                        tab.hist_idx = Some(i + 1);
                        tab.input = cmd_str;
                        tab.cursor = tab.input.chars().count();
                    } else {
                        let tab = self.cur_mut();
                        tab.hist_idx = None;
                        tab.input.clear();
                        tab.cursor = 0;
                    }
                    self.scroll_to_bottom();
                    return true;
                }
                false
            }
            c if !c.is_control() && (c as u32) < 0xE000 => {
                if self.cur().input.len() < 180 {
                    let tab = self.cur_mut();
                    let bi = Self::byte_idx(&tab.input, tab.cursor);
                    tab.input.insert(bi, c);
                    tab.cursor += 1;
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
