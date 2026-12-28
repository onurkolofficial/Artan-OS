use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    clipboard_get, clipboard_set, create_dir, cursor_kind, exec_shell, list_dir_entries,
    read_file_vec, shell_list_installed_apps, spawn_app, uptime_ms, write_file,
};
use libartan_ui::{ArtanWindow, IconId, MenuEntry, PointerEvent, Rect, TabStripAction};

use crate::app::TerminalWindow;
use crate::data::history_store::{BUILTIN_CMDS, HELP_TOPICS, HISTORY_PATH};
use crate::id;
use crate::models::term_model::*;

impl TerminalWindow {
    pub(crate) fn tab_display_name(&self, cwd: &str) -> String {
        let clean = cwd.trim().trim_end_matches('/');
        if clean.is_empty() {
            return self.loc.tr("terminal.title", "Terminal");
        }
        String::from(clean.rsplit('/').next().unwrap_or(clean))
    }

    pub(crate) fn sync_kernel_cwd(&self) {
        let cwd = self.cur().cwd.as_str();
        let target = if cwd.is_empty() { "/" } else { cwd };
        let _ = exec_shell(&format!("cd {}", target));
    }

    pub(crate) fn open_new_tab(&mut self) {
        if self.tabs.len() >= MAX_TABS {
            return;
        }
        let inherit_cwd = self.cur().cwd.clone();
        self.tabs.push(TermTab::new(inherit_cwd));
        self.active_tab = self.tabs.len() - 1;
        self.init_tab_banner();
        self.sync_kernel_cwd();
        self.rebuild_layout();
        let zone = self.tree.rectOf(id::TAB_STRIP);
        self.tab_strip
            .ensure_visible(zone, self.tabs.len(), self.active_tab, self.tabs.len() < MAX_TABS);
        self.scroll_to_bottom();
    }

    pub(crate) fn switch_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() || idx == self.active_tab {
            return;
        }
        self.active_tab = idx;
        self.sync_kernel_cwd();
        self.rebuild_layout();
        let zone = self.tree.rectOf(id::TAB_STRIP);
        self.tab_strip
            .ensure_visible(zone, self.tabs.len(), self.active_tab, self.tabs.len() < MAX_TABS);
    }

    pub(crate) fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if idx < self.active_tab {
            self.active_tab -= 1;
        }
        self.sync_kernel_cwd();
        self.rebuild_layout();
        let zone = self.tree.rectOf(id::TAB_STRIP);
        self.tab_strip
            .ensure_visible(zone, self.tabs.len(), self.active_tab, self.tabs.len() < MAX_TABS);
    }

    pub(crate) fn update_header_tooltip(&mut self, mx: i32, my: i32) -> bool {
        if self.ctx_menu.open {
            return self.tooltip.clear();
        }
        let now = uptime_ms();
        let zone = self.tree.rectOf(id::TAB_STRIP);
        if let Some(plus_r) = self
            .tab_strip
            .layout(zone, self.tabs.len(), self.tabs.len() < MAX_TABS)
            .plus_btn
        {
            if plus_r.contains(mx, my) {
                let txt = self.loc.tr("terminal.new_tab", "New Tab");
                return self.tooltip.set_hover(
                    self.tab_strip.id_new_tab(),
                    plus_r,
                    &txt,
                    Some("Ctrl+T"),
                    now,
                );
            }
        }
        let copy_r = self.tree.rectOf(id::BTN_COPY);
        if copy_r.contains(mx, my) {
            let txt = self.loc.tr("terminal.copy_output", "Copy Output");
            return self.tooltip.set_hover(id::BTN_COPY, copy_r, &txt, None, now);
        }
        let clear_r = self.tree.rectOf(id::BTN_CLEAR);
        if clear_r.contains(mx, my) {
            let txt = self.loc.tr("terminal.clear_term", "Clear Terminal");
            return self
                .tooltip
                .set_hover(id::BTN_CLEAR, clear_r, &txt, Some("Ctrl+L"), now);
        }
        self.tooltip.clear()
    }

    pub(crate) fn load_history(&mut self) {
        if let Some(bytes) = read_file_vec(HISTORY_PATH) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                for line in text.lines() {
                    let t = line.trim();
                    if !t.is_empty() {
                        self.history.push(String::from(t));
                    }
                }
                if self.history.len() > 100 {
                    let drop_n = self.history.len() - 100;
                    self.history.drain(0..drop_n);
                }
            }
        }
    }

    pub(crate) fn save_history(&self) {
        let _ = create_dir("/Data/Apps");
        let _ = create_dir("/Data/Apps/artan.terminal");
        let mut out = String::new();
        for h in &self.history {
            out.push_str(h);
            out.push('\n');
        }
        let _ = write_file(HISTORY_PATH, out.as_bytes());
    }

    pub(crate) fn tab_complete(&mut self) {
        let cur = self.cur().input.clone();
        let cur_cwd = self.cur().cwd.clone();
        if let Some(space_pos) = cur.rfind(' ') {
            let head = cur[..space_pos].trim();
            let prefix = &cur[space_pos + 1..];
            if head.eq_ignore_ascii_case("help") || head == "?" {
                let mut matches: Vec<String> = HELP_TOPICS
                    .iter()
                    .chain(BUILTIN_CMDS.iter())
                    .copied()
                    .filter(|c| c.starts_with(prefix))
                    .map(String::from)
                    .collect();
                for app in shell_list_installed_apps() {
                    let base = app.path.rsplit('/').next().unwrap_or("");
                    let short = base
                        .strip_suffix(".artapp")
                        .or_else(|| base.strip_suffix(".ARTAPP"))
                        .unwrap_or(base);
                    if !short.is_empty()
                        && short.starts_with(prefix)
                        && !matches.iter().any(|m| m.eq_ignore_ascii_case(short))
                    {
                        matches.push(String::from(short));
                    }
                }
                matches.sort();
                matches.dedup();
                if matches.len() == 1 {
                    self.cur_mut().input = format!("{} {} ", head, matches[0]);
                } else if matches.len() > 1 {
                    let preview: Vec<String> = matches.into_iter().take(12).collect();
                    self.push_line(preview.join("  "), 0);
                }
                let len = self.cur().input.chars().count();
                self.cur_mut().cursor = len;
                self.scroll_to_bottom();
                return;
            }
            let (dir_path, file_prefix, show_dir) = if let Some(sl) = prefix.rfind('/') {
                let d = if sl == 0 { "/" } else { &prefix[..sl] };
                (String::from(d), &prefix[sl + 1..], &prefix[..sl + 1])
            } else {
                (cur_cwd, prefix, "")
            };
            let matches: Vec<(String, bool)> = list_dir_entries(&dir_path)
                .into_iter()
                .filter(|e| e.name.starts_with(file_prefix))
                .map(|e| (e.name, e.is_dir))
                .collect();
            if matches.len() == 1 {
                let (mname, is_dir) = &matches[0];
                let mut next = String::from(&cur[..space_pos + 1]);
                next.push_str(show_dir);
                next.push_str(mname);
                if *is_dir {
                    next.push('/');
                }
                self.cur_mut().input = next;
            } else if matches.len() > 1 {
                let list_str: Vec<String> = matches
                    .iter()
                    .take(8)
                    .map(|(n, d)| if *d { format!("{}/", n) } else { n.clone() })
                    .collect();
                self.push_line(list_str.join("  "), 0);
            }
        } else {
            let mut matches: Vec<String> = BUILTIN_CMDS
                .iter()
                .copied()
                .filter(|c| c.starts_with(cur.as_str()))
                .map(String::from)
                .collect();
            for app in shell_list_installed_apps() {
                let base = app.path.rsplit('/').next().unwrap_or("");
                let short = base
                    .strip_suffix(".artapp")
                    .or_else(|| base.strip_suffix(".ARTAPP"))
                    .unwrap_or(base);
                if !short.is_empty()
                    && short.starts_with(cur.as_str())
                    && !matches.iter().any(|m| m.eq_ignore_ascii_case(short))
                {
                    matches.push(String::from(short));
                }
            }
            matches.sort();
            matches.dedup();
            if matches.len() == 1 {
                let tab = self.cur_mut();
                tab.input = matches[0].clone();
                tab.input.push(' ');
            } else if matches.len() > 1 {
                self.push_line(matches.join("  "), 0);
            }
        }
        let len = self.cur().input.chars().count();
        self.cur_mut().cursor = len;
        self.scroll_to_bottom();
    }

    pub(crate) fn byte_idx(s: &str, char_idx: usize) -> usize {
        s.char_indices()
            .nth(char_idx)
            .map(|(i, _)| i)
            .unwrap_or(s.len())
    }

    pub(crate) fn insert_at_cursor(&mut self, text: &str) {
        let tab = self.cur_mut();
        for ch in text.chars() {
            if ch == '\n' || ch == '\r' {
                break;
            }
            if !ch.is_control() && tab.input.len() < 180 {
                let bi = Self::byte_idx(&tab.input, tab.cursor);
                tab.input.insert(bi, ch);
                tab.cursor += 1;
            }
        }
    }

    pub(crate) fn scroll_to_bottom(&mut self) {
        let area = self.tree.rectOf(id::TERM_AREA);
        let tab = self.cur_mut();
        let content_h = ((tab.lines.len() + 1) as i32) * LINE_H + 16;
        tab.scroll.set_bounds(content_h, area.h - 14);
        tab.scroll.offset = tab.scroll.max_offset();
    }

    pub(crate) fn push_line(&mut self, text: String, tone: u8) {
        let tab = self.cur_mut();
        tab.lines.push(TermLine { text, tone });
        if tab.lines.len() > MAX_LINES {
            tab.lines.remove(0);
        }
        self.scroll_to_bottom();
    }

    pub(crate) fn append_output(&mut self, raw: &str, default_tone: u8) {
        for line in raw.lines() {
            if line == "\x0c" {
                self.cur_mut().lines.clear();
                continue;
            }
            let tone = if line.starts_with("[SECURITY]") || line.starts_with("[CRASH]") {
                3
            } else if line.starts_with("[ARTAPP]")
                || line.starts_with("ARTAPP:")
                || line.starts_with("[HELP:")
                || (line.starts_with('[') && line.ends_with(']'))
            {
                1
            } else {
                default_tone
            };
            self.push_line(String::from(line), tone);
        }
    }

    pub(crate) fn submit(&mut self) {
        let (raw_line, depth_before, cur_cwd) = {
            let tab = self.cur();
            (String::from(tab.input.trim()), tab.block_depth, tab.cwd.clone())
        };
        let prompt_line = if depth_before > 0 {
            let pad = "  ".repeat(depth_before.min(6));
            format!("... {}{}", pad, raw_line)
        } else {
            format!("[{}] artan> {}", cur_cwd, raw_line)
        };
        self.push_line(prompt_line, 1);
        {
            let tab = self.cur_mut();
            tab.input.clear();
            tab.cursor = 0;
            tab.hist_idx = None;
        }

        if raw_line.is_empty() && depth_before == 0 {
            self.scroll_to_bottom();
            return;
        }

        // Track interactive multi-line `.artsc` blocks (`if` / `for` / `while` / `fn` ... `end`).
        let first_kw = raw_line.split_whitespace().next().unwrap_or("");
        let rest_after_kw = raw_line[first_kw.len()..].trim();
        let is_help_postfix = matches!(
            rest_after_kw,
            "help" | "-?" | "/?" | "?" | "--help" | "-h"
        );
        let opens_block = matches!(first_kw, "if" | "for" | "while" | "fn")
            && !is_help_postfix
            && raw_line.split_whitespace().last() != Some("end");

        if depth_before > 0 || opens_block {
            let still_open = {
                let tab = self.cur_mut();
                if opens_block {
                    tab.block_depth += 1;
                } else if first_kw == "end" {
                    tab.block_depth = tab.block_depth.saturating_sub(1);
                }
                tab.block_lines.push(raw_line);
                tab.block_depth > 0
            };
            if still_open {
                self.scroll_to_bottom();
                return;
            }
            let joined = {
                let tab = self.cur_mut();
                let j = tab.block_lines.join("\n");
                tab.block_lines.clear();
                j
            };
            self.sync_kernel_cwd();
            let payload = format!("__artsc_block\n{}", joined);
            let out = exec_shell(&payload);
            if out.contains('\x0c') {
                self.cur_mut().lines.clear();
            } else if !out.is_empty() {
                self.append_output(&out, 0);
            }
            self.sync_cwd();
            self.scroll_to_bottom();
            return;
        }

        let cmd = raw_line;
        if self.history.last().map(|s| s.as_str()) != Some(cmd.as_str()) {
            self.history.push(cmd.clone());
            if self.history.len() > 100 {
                self.history.remove(0);
            }
            self.save_history();
        }

        if cmd == "clear" {
            self.cur_mut().lines.clear();
            self.scroll_to_bottom();
            return;
        }

        self.sync_kernel_cwd();
        let out = exec_shell(&cmd);
        if out.contains('\x0c') {
            self.cur_mut().lines.clear();
        } else if !out.is_empty() {
            self.append_output(&out, 0);
        }
        self.sync_cwd();
        self.scroll_to_bottom();
    }

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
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
                        if !txt.is_empty() {
                            self.insert_at_cursor(&txt);
                            self.scroll_to_bottom();
                        }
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

        self.ui.begin(ev);
        let (mx, my) = ev.coords();
        let mut dirty = if matches!(ev, PointerEvent::Down { .. }) {
            self.tooltip.clear()
        } else if matches!(ev, PointerEvent::Move { .. }) {
            self.update_header_tooltip(mx, my)
        } else {
            false
        };

        let zone = self.tree.rectOf(id::TAB_STRIP);
        let allow_new = self.tabs.len() < MAX_TABS;
        let copy_r = self.tree.rectOf(id::BTN_COPY);
        let clear_r = self.tree.rectOf(id::BTN_CLEAR);

        let (tab_hit, tab_act) = self.tab_strip.interact(
            zone,
            self.tabs.len(),
            allow_new,
            true,
            &mut self.ui,
            ev,
        );
        match tab_act {
            TabStripAction::NewTab => {
                self.open_new_tab();
                let _ = self.ui.finish(ev);
                return true;
            }
            TabStripAction::Select(i) => {
                self.switch_tab(i);
                let _ = self.ui.finish(ev);
                return true;
            }
            TabStripAction::Close(i) => {
                self.close_tab(i);
                let _ = self.ui.finish(ev);
                return true;
            }
            TabStripAction::Scrolled => {
                let _ = self.ui.finish(ev);
                return true;
            }
            TabStripAction::None => {
                dirty |= tab_hit;
            }
        }
        if self.ui.interact(id::BTN_CLEAR, clear_r, ev) {
            self.cur_mut().lines.clear();
            self.scroll_to_bottom();
            dirty = true;
        }
        if self.ui.interact(id::BTN_COPY, copy_r, ev) {
            let mut all = String::new();
            for l in &self.cur().lines {
                all.push_str(&l.text);
                all.push('\n');
            }
            let _ = clipboard_set(&all);
            dirty = true;
        }

        let mut excludes = self
            .tab_strip
            .layout(zone, self.tabs.len(), allow_new)
            .exclude_rects();
        excludes.push(copy_r);
        excludes.push(clear_r);

        if self.csd.interact_header(win, &mut self.ui, ev, &excludes) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let area = self.tree.rectOf(id::TERM_AREA);
        if let PointerEvent::Down { x, y, button: 2 } = ev {
            if area.contains(x, y) {
                let l_copy = self.loc.tr("terminal.copy_output", "Copy Output");
                let l_paste = self.loc.tr("common.paste", "Paste");
                let l_clear = self.loc.tr("terminal.clear_term", "Clear Terminal");
                let l_mon = self.loc.tr("monitor.title", "System Monitor");
                self.ctx_menu.show(
                    x,
                    y,
                    self.width,
                    self.height,
                    alloc::vec![
                        MenuEntry::item(CTX_COPY, &l_copy)
                            .with_icon(IconId::FileText)
                            .with_shortcut("Ctrl+C"),
                        MenuEntry::item(CTX_PASTE, &l_paste)
                            .with_icon(IconId::Notes)
                            .with_shortcut("Ctrl+V"),
                        MenuEntry::item(CTX_CLEAR, &l_clear)
                            .with_icon(IconId::Trash)
                            .with_shortcut("Ctrl+L")
                            .with_divider(),
                        MenuEntry::item(CTX_MONITOR, &l_mon)
                            .with_icon(IconId::SystemMonitor),
                    ],
                );
                let _ = self.ui.finish(ev);
                return true;
            }
        }
        let sb_track = Rect::new(area.right() - 10, area.y + 6, 7, area.h - 12);
        if self.cur_mut().scroll.interact_scrollbar(sb_track, ev) {
            dirty = true;
        }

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
