use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{clipboard_get, clipboard_set, exec_shell, poll_console, sys_config};
use libartan_ui::{
    ctrl_held, keys, shift_held, AppHandler, ArtanApp, ArtanWindow, Canvas, ContextMenuState,
    CsdState, NumberInput, PointerEvent, ScrollState, TabStrip, Theme, Tooltip, UiState, ViewTree,
    WindowConfig, CSD_HEADER_H,
};

use crate::id;
use crate::layouts::term_layout::TermLayout;
use crate::models::term_model::*;
use crate::models::term_settings::{TermSettings, TermSettingsCat};
use crate::views::settings_view;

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
    pub(crate) settings: TermSettings,
    pub(crate) settings_open: bool,
    pub(crate) settings_cat: TermSettingsCat,
    pub(crate) settings_scroll: ScrollState,
    pub(crate) num_font: NumberInput,
    pub(crate) num_scrollback: NumberInput,
    pub(crate) history_cleared_note: bool,
    pub(crate) launched_as_admin: bool,
    pub(crate) home_dir: String,
    pub(crate) pending_admin: Option<PendingAdminAction>,
    pub(crate) blink_on: bool,
    pub(crate) last_blink_ms: u64,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) tree: ViewTree,
}

impl TerminalWindow {
    fn parse_initial_args(raw: &str) -> (bool, String) {
        let trimmed = raw.trim();
        if trimmed == "--admin" {
            return (true, String::new());
        }
        if let Some(rest) = trimmed.strip_prefix("--admin ") {
            return (true, String::from(rest.trim()));
        }
        if let Some(rest) = trimmed.strip_suffix(" --admin") {
            return (true, String::from(rest.trim()));
        }
        (false, String::from(trimmed))
    }

    fn new(raw_args: &str) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.terminal");
        let settings = TermSettings::load();
        let (want_admin, clean_arg) = Self::parse_initial_args(raw_args);

        let mut init_cwd = String::from("/");
        let mut init_home = String::from("/Artan/Users/artan");
        let mut admin_active = false;
        let cfg_raw = sys_config();
        for line in cfg_raw.lines() {
            if let Some(v) = line.strip_prefix("cwd=") {
                init_cwd = String::from(v.trim());
            } else if let Some(v) = line.strip_prefix("user=") {
                let u = v.trim();
                if !u.is_empty() {
                    init_home = format!("/Artan/Users/{}", u);
                }
            } else if let Some(v) = line.strip_prefix("admin_active=") {
                admin_active = v.trim().eq_ignore_ascii_case("true");
            }
        }
        let launched_as_admin = want_admin && admin_active;

        // Drain any stale pre-existing async console output (e.g. from earlier launches)
        // so the fresh Terminal window opens cleanly with only its welcome banner.
        while !poll_console().is_empty() {}

        let mut s = Self {
            loc,
            ui: UiState::new(),
            csd: CsdState::new(),
            ctx_menu: ContextMenuState::new(),
            tooltip: Tooltip::new(),
            tabs: vec![TermTab::new(init_cwd, launched_as_admin)],
            active_tab: 0,
            tab_strip: TabStrip::new(id::TAB_STRIP),
            history: Vec::new(),
            num_font: NumberInput::new(settings.font_px, 12, 32)
                .with_step(1)
                .with_suffix("px"),
            num_scrollback: NumberInput::new(settings.max_lines as i32, 100, 5000).with_step(50),
            settings,
            settings_open: false,
            settings_cat: TermSettingsCat::Appearance,
            settings_scroll: ScrollState::new(),
            history_cleared_note: false,
            launched_as_admin,
            home_dir: init_home,
            pending_admin: None,
            blink_on: true,
            last_blink_ms: 0,
            width: 680,
            height: 440,
            tree: ViewTree::new(),
        };
        s.init_tab_banner();
        s.load_history();
        s.sync_cwd();

        let arg_str = clean_arg.trim();
        if let Some(exec_cmd) = arg_str.strip_prefix("--exec ") {
            let cmd = exec_cmd.trim();
            if !cmd.is_empty() {
                s.run_command_now(cmd);
            }
        } else {
            let script_arg = if let Some(rest) = arg_str.strip_prefix("--run ") {
                Some(rest.trim())
            } else if arg_str.to_ascii_lowercase().ends_with(".artsc") {
                Some(arg_str)
            } else {
                None
            };
            if let Some(script_path) = script_arg {
                if !script_path.is_empty() {
                    s.run_script_now(script_path);
                }
            } else if arg_str.starts_with('/') {
                let _ = exec_shell(&format!("cd {}", arg_str));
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
        self.push_line(welcome_msg, 0);
    }

    pub(crate) fn sync_window_title(&self, win: &ArtanWindow) {
        let title = if self.launched_as_admin {
            self.loc
                .tr("terminal.title_admin", "Terminal (Administrator)")
        } else {
            self.loc.tr("terminal.title", "Terminal")
        };
        win.setTitle(&title);
    }

    pub(crate) fn admin_badge_width(&self) -> i32 {
        if !self.launched_as_admin {
            return 0;
        }
        let lbl = self.loc.tr("terminal.admin_badge", "Admin");
        (Canvas::measure_text_px(&lbl, 13) + 34).clamp(68, 124)
    }

    pub(crate) fn run_command_now(&mut self, cmd: &str) {
        self.sync_kernel_cwd();
        let prompt = self.format_prompt(self.cur());
        let tone = if self.cur().is_admin { 4 } else { 1 };
        self.push_line(format!("{}{}", prompt, cmd), tone);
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
        let _ = self.sync_cwd_and_role();
    }

    pub(crate) fn sync_cwd_and_role(&mut self) -> bool {
        let raw = sys_config();
        let mut role_admin = false;
        for line in raw.lines() {
            if let Some(v) = line.strip_prefix("cwd=") {
                self.cur_mut().cwd = String::from(v.trim());
            } else if let Some(v) = line.strip_prefix("user=") {
                let u = v.trim();
                if !u.is_empty() {
                    self.home_dir = format!("/Artan/Users/{}", u);
                }
            } else if let Some(v) = line.strip_prefix("role=") {
                role_admin = v.trim().eq_ignore_ascii_case("admin");
            }
        }
        role_admin
    }

    pub(crate) fn rebuild_layout(&mut self) {
        let badge_w = self.admin_badge_width();
        TermLayout::build(&mut self.tree, self.width, self.height, badge_w);
    }
}

impl AppHandler for TerminalWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        self.rebuild_layout();
        self.sync_window_title(win);
        self.scroll_to_bottom();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.rebuild_layout();
        self.sync_window_title(win);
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

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        color_rgb: u32,
        _value: &str,
    ) -> bool {
        if tag == TAG_TERM_ADMIN {
            let pending = self.pending_admin.take();
            if !accepted {
                let msg = self.loc.tr(
                    "terminal.sudo_cancelled",
                    "Administrator authentication cancelled.",
                );
                self.push_line(msg, 3);
                self.scroll_to_bottom();
                return true;
            }
            if let Some(act) = pending {
                match act {
                    PendingAdminAction::ElevateTab(tidx) => {
                        let idx = tidx.min(self.tabs.len().saturating_sub(1));
                        self.tabs[idx].is_admin = true;
                        let msg = self.loc.tr(
                            "terminal.sudo_granted",
                            "Administrator privileges granted (#). Type 'exit' to return to normal mode.",
                        );
                        self.push_line(msg, 2);
                        self.scroll_to_bottom();
                    }
                    PendingAdminAction::RunSudoCmd { tab_idx, cmd } => {
                        let prev = self.active_tab;
                        self.active_tab = tab_idx.min(self.tabs.len().saturating_sub(1));
                        self.sync_kernel_cwd();
                        let out = exec_shell(&cmd);
                        if out.contains('\x0c') {
                            self.cur_mut().lines.clear();
                        } else if !out.is_empty() {
                            self.append_output(&out, 0);
                        }
                        self.sync_cwd();
                        self.scroll_to_bottom();
                        self.active_tab = prev.min(self.tabs.len().saturating_sub(1));
                    }
                }
            }
            return true;
        }

        if accepted {
            let rgb = color_rgb & 0x00FF_FFFF;
            match tag {
                TAG_COLOR_TEXT => {
                    self.settings.custom_text = Some(rgb);
                    self.settings.save();
                    return true;
                }
                TAG_COLOR_PROMPT => {
                    self.settings.custom_prompt = Some(rgb);
                    self.settings.save();
                    return true;
                }
                TAG_COLOR_ADMIN => {
                    self.settings.custom_admin_prompt = Some(rgb);
                    self.settings.save();
                    return true;
                }
                TAG_COLOR_SEL => {
                    self.settings.custom_selection = Some(rgb);
                    self.settings.save();
                    return true;
                }
                TAG_COLOR_BG => {
                    self.settings.custom_bg = Some(rgb);
                    self.settings.save();
                    return true;
                }
                _ => {}
            }
        }
        false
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
        if self.settings_open {
            return settings_view::scroll_settings_wheel(
                area,
                self.settings_cat,
                &mut self.settings,
                &mut self.num_font,
                &mut self.num_scrollback,
                &mut self.settings_scroll,
                x,
                y,
                delta_y,
            );
        }
        let line_h = self.settings.line_h();
        let tab = self.cur_mut();
        let content_h = ((tab.lines.len() + 1) as i32) * line_h + 16;
        tab.scroll.set_bounds(content_h, area.h - 14);
        tab.scroll.scroll_wheel(delta_y, line_h * 3)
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
        if self.settings.cursor_blink {
            if uptime_ms.saturating_sub(self.last_blink_ms) >= 500 {
                self.last_blink_ms = uptime_ms;
                self.blink_on = !self.blink_on;
                dirty = true;
            }
        } else if !self.blink_on {
            self.blink_on = true;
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
        if self.settings_open {
            self.settings_open = false;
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

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.on_key(ch);
            if let Some(act_id) = picked {
                self.run_ctx_action(act_id);
                return true;
            }
            if consumed {
                return true;
            }
        }

        // Ctrl+, toggles inline Terminal Settings from anywhere inside the app.
        if ch == ',' && ctrl_held() {
            self.settings_open = !self.settings_open;
            self.history_cleared_note = false;
            return true;
        }

        if self.settings_open {
            if settings_view::handle_settings_key(
                &mut self.settings,
                self.settings_cat,
                &mut self.num_font,
                &mut self.num_scrollback,
                ch,
            ) {
                return true;
            }
            if ch == keys::ESC {
                self.settings_open = false;
                return true;
            }
            return false;
        }

        let max_c = self.cur().input.chars().count();
        self.cur_mut().cursor = self.cur().cursor.min(max_c);
        let shift = shift_held();
        let ctrl = ctrl_held();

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
                self.cur_mut().clear_selection();
                self.scroll_to_bottom();
                true
            }
            keys::CTRL_A => {
                let inp_empty = self.cur().input.is_empty();
                let already_inp_sel = self
                    .input_selection_range()
                    .map(|(a, b)| a == 0 && b == max_c)
                    .unwrap_or(false);
                if shift || inp_empty || already_inp_sel {
                    self.select_all();
                } else {
                    self.select_active_input_all();
                }
                true
            }
            keys::HOME => {
                let old_c = self.cur().cursor;
                if shift {
                    self.update_input_keyboard_selection(old_c, 0);
                } else {
                    let tab = self.cur_mut();
                    tab.clear_selection();
                    tab.cursor = 0;
                }
                self.blink_on = true;
                true
            }
            keys::END => {
                let old_c = self.cur().cursor;
                if shift {
                    self.update_input_keyboard_selection(old_c, max_c);
                } else {
                    let tab = self.cur_mut();
                    tab.clear_selection();
                    tab.cursor = max_c;
                }
                self.blink_on = true;
                true
            }
            keys::LEFT => {
                let old_c = self.cur().cursor;
                let new_c = if ctrl {
                    let chars: Vec<char> = self.cur().input.chars().collect();
                    let mut c = old_c;
                    while c > 0 && chars[c - 1].is_whitespace() {
                        c -= 1;
                    }
                    while c > 0 && !chars[c - 1].is_whitespace() {
                        c -= 1;
                    }
                    c
                } else {
                    old_c.saturating_sub(1)
                };
                if shift {
                    self.update_input_keyboard_selection(old_c, new_c);
                } else {
                    let tab = self.cur_mut();
                    tab.clear_selection();
                    tab.cursor = new_c;
                }
                self.blink_on = true;
                true
            }
            keys::RIGHT => {
                let old_c = self.cur().cursor;
                let new_c = if ctrl {
                    let chars: Vec<char> = self.cur().input.chars().collect();
                    let mut c = old_c;
                    while c < max_c && !chars[c].is_whitespace() {
                        c += 1;
                    }
                    while c < max_c && chars[c].is_whitespace() {
                        c += 1;
                    }
                    c
                } else {
                    (old_c + 1).min(max_c)
                };
                if shift {
                    self.update_input_keyboard_selection(old_c, new_c);
                } else {
                    let tab = self.cur_mut();
                    tab.clear_selection();
                    tab.cursor = new_c;
                }
                self.blink_on = true;
                true
            }
            keys::PAGE_UP => {
                let line_h = self.settings.line_h();
                let step = (self.tree.rectOf(id::TERM_AREA).h - line_h * 2).max(line_h * 3);
                let tab = self.cur_mut();
                tab.scroll.offset = (tab.scroll.offset - step).max(0);
                true
            }
            keys::PAGE_DOWN => {
                let line_h = self.settings.line_h();
                let step = (self.tree.rectOf(id::TERM_AREA).h - line_h * 2).max(line_h * 3);
                let tab = self.cur_mut();
                let max_o = tab.scroll.max_offset();
                tab.scroll.offset = (tab.scroll.offset + step).min(max_o);
                true
            }
            keys::ESC => {
                if self.cur().normalized_selection().is_some() {
                    self.cur_mut().clear_selection();
                    return true;
                }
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
                if self.copy_selection_to_clipboard() {
                    self.cur_mut().clear_selection();
                    return true;
                }
                if shift {
                    if !self.cur().input.is_empty() {
                        let _ = clipboard_set(&self.cur().input);
                    }
                    return false;
                }
                if self.cur().block_depth > 0 {
                    let tab = self.cur_mut();
                    tab.block_lines.clear();
                    tab.block_depth = 0;
                    tab.input.clear();
                    tab.cursor = 0;
                    self.push_line(String::from("^C (script block cancelled)"), 3);
                    return true;
                }
                if !self.cur().input.is_empty() {
                    let prompt = self.format_prompt(self.cur());
                    let cur_inp = self.cur().input.clone();
                    let tone = if self.cur().is_admin { 4 } else { 1 };
                    self.push_line(format!("{}{}^C", prompt, cur_inp), tone);
                    let tab = self.cur_mut();
                    tab.input.clear();
                    tab.cursor = 0;
                    tab.hist_idx = None;
                    self.scroll_to_bottom();
                    return true;
                }
                false
            }
            keys::CTRL_X => {
                if let Some((i0, i1)) = self.input_selection_range() {
                    let tab = self.cur_mut();
                    let b0 = Self::byte_idx(&tab.input, i0);
                    let b1 = Self::byte_idx(&tab.input, i1);
                    let cut = String::from(&tab.input[b0..b1]);
                    let _ = clipboard_set(&cut);
                    tab.input.drain(b0..b1);
                    tab.cursor = i0;
                    tab.clear_selection();
                    return true;
                }
                let tab = self.cur_mut();
                if !tab.input.is_empty() {
                    let _ = clipboard_set(&tab.input);
                    tab.input.clear();
                    tab.cursor = 0;
                    tab.clear_selection();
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
                self.submit(win);
                true
            }
            '\t' => {
                self.tab_complete();
                true
            }
            keys::BACKSPACE => {
                self.scroll_to_bottom();
                if !self.delete_selected_input_if_any() {
                    let tab = self.cur_mut();
                    tab.clear_selection();
                    if tab.cursor > 0 {
                        let b0 = Self::byte_idx(&tab.input, tab.cursor - 1);
                        let b1 = Self::byte_idx(&tab.input, tab.cursor);
                        tab.input.drain(b0..b1);
                        tab.cursor -= 1;
                    }
                }
                self.blink_on = true;
                true
            }
            keys::DELETE => {
                self.scroll_to_bottom();
                if !self.delete_selected_input_if_any() {
                    let tab = self.cur_mut();
                    tab.clear_selection();
                    if tab.cursor < max_c {
                        let b0 = Self::byte_idx(&tab.input, tab.cursor);
                        let b1 = Self::byte_idx(&tab.input, tab.cursor + 1);
                        tab.input.drain(b0..b1);
                    }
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
                    tab.clear_selection();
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
                        tab.clear_selection();
                        tab.hist_idx = Some(i + 1);
                        tab.input = cmd_str;
                        tab.cursor = tab.input.chars().count();
                    } else {
                        let tab = self.cur_mut();
                        tab.clear_selection();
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
                let _ = self.delete_selected_input_if_any();
                self.cur_mut().clear_selection();
                if self.cur().input.len() + c.len_utf8() <= MAX_INPUT_BYTES {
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
