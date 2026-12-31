use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    clipboard_get, clipboard_set, create_dir, cursor_kind, exec_shell, list_dir_entries,
    read_file_vec, shell_list_installed_apps, uptime_ms, win_close, write_file,
};
use libartan_ui::{
    shift_held, ArtanWindow, Canvas, IconId, MenuEntry, PointerEvent, Rect, TabStripAction,
};

use crate::app::TerminalWindow;
use crate::data::history_store::{BUILTIN_CMDS, HELP_TOPICS, HISTORY_PATH};
use crate::id;
use crate::models::term_model::*;
use crate::views::settings_view;

fn shorten_path(cwd: &str, home_dir: &str) -> String {
    let clean = cwd.trim();
    if clean.is_empty() || clean == "/" {
        return String::from("/");
    }
    if !home_dir.is_empty() {
        let h = home_dir.trim_end_matches('/');
        if clean.eq_ignore_ascii_case(h) {
            return String::from("~");
        }
        if clean.len() > h.len()
            && clean[..h.len()].eq_ignore_ascii_case(h)
            && clean.as_bytes()[h.len()] == b'/'
        {
            return format!("~{}", &clean[h.len()..]);
        }
    }
    String::from(clean.trim_end_matches('/').rsplit('/').next().unwrap_or(clean))
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '.' || ch == '/' || ch == '\\'
}

impl TerminalWindow {
    pub(crate) fn tab_display_name(&self, cwd: &str) -> String {
        let clean = cwd.trim().trim_end_matches('/');
        if clean.is_empty() {
            return self.loc.tr("terminal.title", "Terminal");
        }
        String::from(clean.rsplit('/').next().unwrap_or(clean))
    }

    pub(crate) fn format_prompt(&self, tab: &TermTab) -> String {
        if tab.block_depth > 0 {
            let pad = "  ".repeat(tab.block_depth.min(6));
            return format!("... {}", pad);
        }
        let sigil = if tab.is_admin { '#' } else { '$' };
        let path_str = if self.settings.short_path {
            shorten_path(&tab.cwd, &self.home_dir)
        } else if tab.cwd.is_empty() {
            String::from("/")
        } else {
            tab.cwd.clone()
        };
        format!("{} {}> ", sigil, path_str)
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
        self.tabs.push(TermTab::new(inherit_cwd, self.launched_as_admin));
        self.active_tab = self.tabs.len() - 1;
        self.settings_open = false;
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
        self.settings_open = false;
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
        let set_r = self.tree.rectOf(id::BTN_SETTINGS);
        if set_r.contains(mx, my) {
            let txt = self.loc.tr("terminal.settings", "Terminal Settings");
            return self
                .tooltip
                .set_hover(id::BTN_SETTINGS, set_r, &txt, Some("Ctrl+,"), now);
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

    pub(crate) fn clear_history(&mut self) {
        self.history.clear();
        for t in &mut self.tabs {
            t.hist_idx = None;
        }
        self.save_history();
        self.history_cleared_note = true;
    }

    // =========================================================================
    // Pixel <-> Character Mapping & Multi-Line Selection Engine
    // =========================================================================

    pub(crate) fn row_display_text(&self, row: usize) -> String {
        let tab = self.cur();
        if row < tab.lines.len() {
            tab.lines[row].text.clone()
        } else {
            format!("{}{}", self.format_prompt(tab), tab.input)
        }
    }

    pub(crate) fn x_at_col(text: &str, col: usize, font_px: i32, half_w: i32, gap: i32) -> i32 {
        if let Some((left, right)) = text.split_once('\t') {
            let left_chars = left.chars().count();
            if col <= left_chars {
                let bi = Self::byte_idx(left, col);
                Canvas::measure_text_px(&left[..bi], font_px)
            } else {
                let rcol = col.saturating_sub(left_chars + 1).min(right.chars().count());
                let bi = Self::byte_idx(right, rcol);
                half_w + gap + Canvas::measure_text_px(&right[..bi], font_px)
            }
        } else {
            let bi = Self::byte_idx(text, col.min(text.chars().count()));
            Canvas::measure_text_px(&text[..bi], font_px)
        }
    }

    pub(crate) fn col_at_x(text: &str, rel_x: i32, font_px: i32, half_w: i32, gap: i32) -> usize {
        if rel_x <= 0 {
            return 0;
        }
        if let Some((left, right)) = text.split_once('\t') {
            let left_chars = left.chars().count();
            let right_start = half_w + gap;
            if rel_x < right_start {
                return Self::col_at_x_plain(left, rel_x, font_px);
            }
            return left_chars + 1 + Self::col_at_x_plain(right, rel_x - right_start, font_px);
        }
        Self::col_at_x_plain(text, rel_x, font_px)
    }

    fn col_at_x_plain(s: &str, rel_x: i32, font_px: i32) -> usize {
        if rel_x <= 0 {
            return 0;
        }
        let mut x = 0i32;
        let mut tmp = [0u8; 4];
        for (idx, ch) in s.chars().enumerate() {
            let cw = Canvas::measure_text_px(ch.encode_utf8(&mut tmp), font_px).max(4);
            if rel_x < x + cw / 2 {
                return idx;
            }
            x += cw;
        }
        s.chars().count()
    }

    pub(crate) fn hit_test_term_pos(&self, mx: i32, my: i32) -> TermPos {
        let area = self.tree.rectOf(id::TERM_AREA);
        let line_h = self.settings.line_h();
        let font_px = self.settings.font_px;
        let text_max_w = (area.w - 30).max(64);
        let gap = 14;
        let half_w = ((text_max_w - gap) / 2).max(120);
        let total_rows = self.cur().lines.len() + 1;
        let rel_y = (my - (area.y + 8) + self.cur().scroll.offset).max(0);
        let row = ((rel_y / line_h) as usize).min(total_rows.saturating_sub(1));
        let row_str = self.row_display_text(row);
        let col = Self::col_at_x(&row_str, mx - (area.x + 12), font_px, half_w, gap);
        TermPos { row, col }
    }

    pub(crate) fn selected_text(&self) -> Option<String> {
        let tab = self.cur();
        let (s, e) = tab.normalized_selection()?;
        let mut out = String::new();
        for row in s.row..=e.row {
            let row_str = self.row_display_text(row);
            let total_c = row_str.chars().count();
            let c0 = if row == s.row { s.col.min(total_c) } else { 0 };
            let c1 = if row == e.row { e.col.min(total_c) } else { total_c };
            if c1 > c0 {
                let b0 = Self::byte_idx(&row_str, c0);
                let b1 = Self::byte_idx(&row_str, c1);
                out.push_str(&row_str[b0..b1]);
            }
            if row < e.row {
                out.push('\n');
            }
        }
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    pub(crate) fn copy_selection_to_clipboard(&self) -> bool {
        if let Some(txt) = self.selected_text() {
            let _ = clipboard_set(&txt);
            return true;
        }
        false
    }

    pub(crate) fn select_word_at(&mut self, pos: TermPos) {
        let row_str = self.row_display_text(pos.row);
        let chars: Vec<char> = row_str.chars().collect();
        if chars.is_empty() {
            return;
        }
        let idx = pos.col.min(chars.len().saturating_sub(1));
        let want_word = is_word_char(chars[idx]);
        let mut start = idx;
        while start > 0 && is_word_char(chars[start - 1]) == want_word {
            start -= 1;
        }
        let mut end = idx + 1;
        while end < chars.len() && is_word_char(chars[end]) == want_word {
            end += 1;
        }
        let tab = self.cur_mut();
        tab.sel_anchor = Some(TermPos { row: pos.row, col: start });
        tab.sel_head = Some(TermPos { row: pos.row, col: end });
        tab.selecting = false;
    }

    pub(crate) fn select_line(&mut self, row: usize) {
        let len = self.row_display_text(row).chars().count();
        let tab = self.cur_mut();
        tab.sel_anchor = Some(TermPos { row, col: 0 });
        tab.sel_head = Some(TermPos { row, col: len });
        tab.selecting = false;
    }

    pub(crate) fn select_all(&mut self) {
        let last_row = self.cur().lines.len();
        let last_len = self.row_display_text(last_row).chars().count();
        let tab = self.cur_mut();
        tab.sel_anchor = Some(TermPos { row: 0, col: 0 });
        tab.sel_head = Some(TermPos { row: last_row, col: last_len });
        tab.selecting = false;
    }

    pub(crate) fn select_active_input_all(&mut self) {
        let prompt_len = self.format_prompt(self.cur()).chars().count();
        let inp_len = self.cur().input.chars().count();
        let row = self.cur().lines.len();
        let tab = self.cur_mut();
        tab.sel_anchor = Some(TermPos { row, col: prompt_len });
        tab.sel_head = Some(TermPos { row, col: prompt_len + inp_len });
        tab.cursor = inp_len;
        tab.selecting = false;
    }

    pub(crate) fn input_selection_range(&self) -> Option<(usize, usize)> {
        let tab = self.cur();
        let (s, e) = tab.normalized_selection()?;
        let active_row = tab.lines.len();
        if s.row != active_row || e.row != active_row {
            return None;
        }
        let prompt_len = self.format_prompt(tab).chars().count();
        let inp_len = tab.input.chars().count();
        if e.col <= prompt_len {
            return None;
        }
        let i0 = s.col.saturating_sub(prompt_len).min(inp_len);
        let i1 = e.col.saturating_sub(prompt_len).min(inp_len);
        if i1 > i0 {
            Some((i0, i1))
        } else {
            None
        }
    }

    pub(crate) fn delete_selected_input_if_any(&mut self) -> bool {
        if let Some((i0, i1)) = self.input_selection_range() {
            let tab = self.cur_mut();
            let b0 = Self::byte_idx(&tab.input, i0);
            let b1 = Self::byte_idx(&tab.input, i1);
            tab.input.drain(b0..b1);
            tab.cursor = i0;
            tab.clear_selection();
            return true;
        }
        false
    }

    pub(crate) fn update_input_keyboard_selection(&mut self, old_cursor: usize, new_cursor: usize) {
        let prompt_len = self.format_prompt(self.cur()).chars().count();
        let active_row = self.cur().lines.len();
        let tab = self.cur_mut();
        if tab.sel_anchor.is_none() || tab.sel_anchor.map(|p| p.row) != Some(active_row) {
            tab.sel_anchor = Some(TermPos {
                row: active_row,
                col: prompt_len + old_cursor,
            });
        }
        tab.sel_head = Some(TermPos {
            row: active_row,
            col: prompt_len + new_cursor,
        });
        tab.cursor = new_cursor;
    }

    // =========================================================================
    // Tab Completion & Input Editing
    // =========================================================================

    pub(crate) fn tab_complete(&mut self) {
        self.cur_mut().clear_selection();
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
        let _ = self.delete_selected_input_if_any();
        self.cur_mut().clear_selection();
        let tab = self.cur_mut();
        let mut prev_space = false;
        for ch in text.chars() {
            let mapped = if ch == '\n' || ch == '\r' || ch == '\t' {
                if prev_space {
                    continue;
                }
                prev_space = true;
                ' '
            } else if ch.is_control() {
                continue;
            } else {
                prev_space = false;
                ch
            };
            if tab.input.len() + mapped.len_utf8() <= MAX_INPUT_BYTES {
                let bi = Self::byte_idx(&tab.input, tab.cursor);
                tab.input.insert(bi, mapped);
                tab.cursor += 1;
            }
        }
    }

    pub(crate) fn scroll_to_bottom(&mut self) {
        let area = self.tree.rectOf(id::TERM_AREA);
        let line_h = self.settings.line_h();
        let tab = self.cur_mut();
        let content_h = ((tab.lines.len() + 1) as i32) * line_h + 16;
        tab.scroll.set_bounds(content_h, area.h - 14);
        tab.scroll.offset = tab.scroll.max_offset();
    }

    pub(crate) fn push_line(&mut self, text: String, tone: u8) {
        let max_lines = self.settings.max_lines.clamp(100, 5000);
        let auto_scroll = self.settings.auto_scroll;
        let tab = self.cur_mut();
        tab.lines.push(TermLine { text, tone });
        while tab.lines.len() > max_lines {
            tab.lines.remove(0);
            tab.clear_selection();
        }
        if auto_scroll {
            self.scroll_to_bottom();
        }
    }

    pub(crate) fn append_output(&mut self, raw: &str, default_tone: u8) {
        for line in raw.lines() {
            if line == "\x0c" {
                self.cur_mut().lines.clear();
                self.cur_mut().clear_selection();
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

    // =========================================================================
    // Command Execution (`su`, `sudo`, `exit`, `.artsc` blocks & shell)
    // =========================================================================

    pub(crate) fn submit(&mut self, win: &mut ArtanWindow) {
        let (raw_line, depth_before, is_admin_before, prompt_prefix) = {
            let tab = self.cur();
            (
                String::from(tab.input.trim()),
                tab.block_depth,
                tab.is_admin,
                self.format_prompt(tab),
            )
        };
        let prompt_tone = if depth_before > 0 {
            1
        } else if is_admin_before {
            4
        } else {
            1
        };
        self.push_line(format!("{}{}", prompt_prefix, raw_line), prompt_tone);
        {
            let tab = self.cur_mut();
            tab.input.clear();
            tab.cursor = 0;
            tab.hist_idx = None;
            tab.clear_selection();
        }

        if raw_line.is_empty() && depth_before == 0 {
            self.scroll_to_bottom();
            return;
        }

        // Multi-line `.artsc` blocks (`if` / `for` / `while` / `fn` ... `end`)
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
            self.history_cleared_note = false;
        }

        if cmd == "clear" {
            self.cur_mut().lines.clear();
            self.cur_mut().clear_selection();
            self.scroll_to_bottom();
            return;
        }

        if cmd.eq_ignore_ascii_case("exit") {
            if self.cur().is_admin && !self.launched_as_admin {
                self.cur_mut().is_admin = false;
                let msg = self.loc.tr(
                    "terminal.sudo_dropped",
                    "Returned to normal privilege mode ($).",
                );
                self.push_line(msg, 2);
                self.scroll_to_bottom();
            } else if self.tabs.len() > 1 {
                self.close_tab(self.active_tab);
            } else {
                let _ = win_close(win.handle());
            }
            return;
        }

        // Interactive `su` / `sudo` Administrator elevation with `#` prompt & UAC dialog
        let (head_raw, tail_raw) = match cmd.find(' ') {
            Some(i) => (&cmd[..i], cmd[i + 1..].trim()),
            None => (cmd.as_str(), ""),
        };
        if !is_help_postfix {
            if head_raw.eq_ignore_ascii_case("su") {
                let target = tail_raw.trim();
                if target.is_empty()
                    || target.eq_ignore_ascii_case("root")
                    || target.eq_ignore_ascii_case("admin")
                    || target == "-"
                {
                    if self.cur().is_admin {
                        let msg = self.loc.tr(
                            "terminal.sudo_already",
                            "Already running with Administrator privileges (#).",
                        );
                        self.push_line(msg, 2);
                    } else {
                        self.request_uac(
                            win,
                            PendingAdminAction::ElevateTab(self.active_tab),
                            "su (Terminal)",
                            &self.loc.tr(
                                "terminal.sudo_prompt_elevate",
                                "Elevate this Terminal tab to Administrator privileges (#)?",
                            ),
                        );
                    }
                    self.scroll_to_bottom();
                    return;
                }
                // `su <username> [password]` -> switch user session in kernel & reflect role
                self.sync_kernel_cwd();
                let out = exec_shell(&cmd);
                if !out.is_empty() {
                    self.append_output(&out, 0);
                }
                let role_admin = self.sync_cwd_and_role();
                if out.contains("Switched session") {
                    self.cur_mut().is_admin = role_admin;
                }
                self.scroll_to_bottom();
                return;
            }

            if head_raw.eq_ignore_ascii_case("sudo") || head_raw.eq_ignore_ascii_case("admin") {
                if tail_raw.eq_ignore_ascii_case("drop") || tail_raw.eq_ignore_ascii_case("off") {
                    self.cur_mut().is_admin = false;
                    let _ = exec_shell("sudo drop");
                    let msg = self.loc.tr(
                        "terminal.sudo_dropped",
                        "Returned to normal privilege mode ($).",
                    );
                    self.push_line(msg, 2);
                    self.scroll_to_bottom();
                    return;
                }
                if tail_raw.is_empty()
                    || tail_raw.eq_ignore_ascii_case("-i")
                    || tail_raw.eq_ignore_ascii_case("-s")
                    || tail_raw.eq_ignore_ascii_case("su")
                {
                    if self.cur().is_admin {
                        let msg = self.loc.tr(
                            "terminal.sudo_already",
                            "Already running with Administrator privileges (#).",
                        );
                        self.push_line(msg, 2);
                    } else {
                        self.request_uac(
                            win,
                            PendingAdminAction::ElevateTab(self.active_tab),
                            "sudo (Terminal)",
                            &self.loc.tr(
                                "terminal.sudo_prompt_elevate",
                                "Elevate this Terminal tab to Administrator privileges (#)?",
                            ),
                        );
                    }
                    self.scroll_to_bottom();
                    return;
                }
                if !tail_raw.starts_with("-p ") {
                    if self.cur().is_admin {
                        self.sync_kernel_cwd();
                        let out = exec_shell(tail_raw);
                        if out.contains('\x0c') {
                            self.cur_mut().lines.clear();
                        } else if !out.is_empty() {
                            self.append_output(&out, 0);
                        }
                        self.sync_cwd();
                    } else {
                        let prompt = self
                            .loc
                            .tr_fmt(
                                "terminal.sudo_prompt_cmd",
                                "Run '{cmd}' with Administrator privileges?",
                                &[("cmd", tail_raw)],
                            );
                        let app_lbl = format!("sudo {}", tail_raw);
                        self.request_uac(
                            win,
                            PendingAdminAction::RunSudoCmd {
                                tab_idx: self.active_tab,
                                cmd: String::from(tail_raw),
                            },
                            &app_lbl,
                            &prompt,
                        );
                    }
                    self.scroll_to_bottom();
                    return;
                }
            }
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

    fn request_uac(
        &mut self,
        win: &ArtanWindow,
        action: PendingAdminAction,
        app_lbl: &str,
        prompt: &str,
    ) {
        self.pending_admin = Some(action);
        let title = self.loc.tr("uac.title", "Administrator Authentication");
        let _ = win.adminAuthDialog(TAG_TERM_ADMIN, &title, prompt, app_lbl);
    }

    // =========================================================================
    // Pointer Handling (Header, Inline Settings, Mouse Selection & Context Menu)
    // =========================================================================

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(id) = picked {
                self.run_ctx_action(id);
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
        let set_r = self.tree.rectOf(id::BTN_SETTINGS);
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

        if self.ui.interact(id::BTN_SETTINGS, set_r, ev) {
            self.settings_open = !self.settings_open;
            self.history_cleared_note = false;
            self.cur_mut().selecting = false;
            dirty = true;
        }
        if self.ui.interact(id::BTN_CLEAR, clear_r, ev) {
            self.cur_mut().lines.clear();
            self.cur_mut().clear_selection();
            self.settings_open = false;
            self.scroll_to_bottom();
            dirty = true;
        }

        let mut excludes = self
            .tab_strip
            .layout(zone, self.tabs.len(), allow_new)
            .exclude_rects();
        excludes.push(set_r);
        excludes.push(clear_r);
        if self.launched_as_admin {
            excludes.push(self.tree.rectOf(id::ADMIN_BADGE));
        }

        if self.csd.interact_header(win, &mut self.ui, ev, &excludes) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let area = self.tree.rectOf(id::TERM_AREA);
        if self.settings_open {
            let theme = libartan_ui::current_theme();
            let (s_dirty, over_ibeam, close_set, clr_hist) =
                settings_view::handle_settings_pointer(
                    win,
                    area,
                    &mut self.ui,
                    &mut self.settings,
                    &mut self.settings_cat,
                    &mut self.num_font,
                    &mut self.num_scrollback,
                    &mut self.settings_scroll,
                    &self.loc,
                    ev,
                    &theme,
                );
            if close_set {
                self.settings_open = false;
            }
            if clr_hist {
                self.clear_history();
            }
            dirty |= s_dirty;
            if over_ibeam {
                win.setCursor(cursor_kind::IBEAM);
            } else if self.ui.hovered.is_some() {
                win.setCursor(cursor_kind::HAND);
            } else {
                win.setCursor(cursor_kind::ARROW);
            }
            let vis = self.ui.finish(ev);
            return dirty || vis;
        }

        // Right-click context menu inside terminal area
        if let PointerEvent::Down { x, y, button: 2 } = ev {
            if area.contains(x, y) {
                let has_sel = self.cur().normalized_selection().is_some();
                let has_clip = !clipboard_get().is_empty();
                let l_copy = self.loc.tr("common.copy", "Copy");
                let l_paste = self.loc.tr("common.paste", "Paste");
                let l_selall = self.loc.tr("terminal.select_all", "Select All");
                let l_clear = self.loc.tr("terminal.clear_term", "Clear Terminal");
                let l_set = self.loc.tr("terminal.settings", "Terminal Settings");
                self.ctx_menu.show(
                    x,
                    y,
                    self.width,
                    self.height,
                    alloc::vec![
                        MenuEntry::item(CTX_COPY, &l_copy)
                            .with_icon(IconId::Copy)
                            .with_shortcut("Ctrl+C")
                            .with_disabled(!has_sel),
                        MenuEntry::item(CTX_PASTE, &l_paste)
                            .with_icon(IconId::Paste)
                            .with_shortcut("Ctrl+V")
                            .with_disabled(!has_clip),
                        MenuEntry::item(CTX_SELECT_ALL, &l_selall)
                            .with_icon(IconId::FileText)
                            .with_shortcut("Ctrl+A")
                            .with_divider(),
                        MenuEntry::item(CTX_CLEAR, &l_clear)
                            .with_icon(IconId::Trash)
                            .with_shortcut("Ctrl+L"),
                        MenuEntry::item(CTX_SETTINGS, &l_set)
                            .with_icon(IconId::Settings)
                            .with_shortcut("Ctrl+,"),
                    ],
                );
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        let sb_track = Rect::new(area.right() - 10, area.y + 6, 7, area.h - 12);
        let sb_hit = self.cur_mut().scroll.interact_scrollbar(sb_track, ev);
        if sb_hit {
            dirty = true;
        }

        // Left-click mouse text selection (single / drag / double-word / triple-line / Shift+click)
        if !sb_hit {
            match ev {
                PointerEvent::Down { x, y, button: 1 } if area.contains(x, y) && !sb_track.contains(x, y) => {
                    let pos = self.hit_test_term_pos(x, y);
                    let now = uptime_ms();
                    let active_row = self.cur().lines.len();
                    let prompt_len = self.format_prompt(self.cur()).chars().count();

                    if shift_held() && self.cur().sel_anchor.is_some() {
                        let tab = self.cur_mut();
                        tab.sel_head = Some(pos);
                        tab.selecting = true;
                    } else {
                        let is_multi = self
                            .cur()
                            .last_click_pos
                            .map(|prev| {
                                prev.row == pos.row
                                    && prev.col.abs_diff(pos.col) <= 2
                                    && now.saturating_sub(self.cur().last_click_ms) <= 380
                            })
                            .unwrap_or(false);
                        let streak = if is_multi {
                            (self.cur().click_streak + 1).min(3)
                        } else {
                            1
                        };
                        {
                            let tab = self.cur_mut();
                            tab.last_click_ms = now;
                            tab.last_click_pos = Some(pos);
                            tab.click_streak = streak;
                        }
                        if streak == 2 {
                            self.select_word_at(pos);
                        } else if streak >= 3 {
                            self.select_line(pos.row);
                        } else {
                            let tab = self.cur_mut();
                            tab.sel_anchor = Some(pos);
                            tab.sel_head = Some(pos);
                            tab.selecting = true;
                            if pos.row == active_row {
                                let inp_len = tab.input.chars().count();
                                tab.cursor = pos.col.saturating_sub(prompt_len).min(inp_len);
                                self.blink_on = true;
                            }
                        }
                    }
                    dirty = true;
                }
                PointerEvent::Move { x, y } if self.cur().selecting => {
                    let line_h = self.settings.line_h();
                    if y < area.y + 8 {
                        let tab = self.cur_mut();
                        tab.scroll.offset = (tab.scroll.offset - line_h).max(0);
                    } else if y > area.bottom() - 8 {
                        let tab = self.cur_mut();
                        let max_o = tab.scroll.max_offset();
                        tab.scroll.offset = (tab.scroll.offset + line_h).min(max_o);
                    }
                    let pos = self.hit_test_term_pos(x, y.clamp(area.y + 8, area.bottom() - 8));
                    let active_row = self.cur().lines.len();
                    let prompt_len = self.format_prompt(self.cur()).chars().count();
                    let tab = self.cur_mut();
                    if tab.sel_head != Some(pos) {
                        tab.sel_head = Some(pos);
                        if pos.row == active_row {
                            let inp_len = tab.input.chars().count();
                            tab.cursor = pos.col.saturating_sub(prompt_len).min(inp_len);
                        }
                        dirty = true;
                    }
                }
                PointerEvent::Up { button: 1, .. } if self.cur().selecting => {
                    self.cur_mut().selecting = false;
                    if self.settings.copy_on_select {
                        let _ = self.copy_selection_to_clipboard();
                    }
                    dirty = true;
                }
                _ => {}
            }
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

    pub(crate) fn run_ctx_action(&mut self, action_id: u32) {
        match action_id {
            CTX_COPY => {
                let _ = self.copy_selection_to_clipboard();
            }
            CTX_PASTE => {
                let txt = clipboard_get();
                if !txt.is_empty() {
                    self.insert_at_cursor(&txt);
                    self.scroll_to_bottom();
                }
            }
            CTX_SELECT_ALL => {
                self.select_all();
            }
            CTX_CLEAR => {
                self.cur_mut().lines.clear();
                self.cur_mut().clear_selection();
                self.scroll_to_bottom();
            }
            CTX_SETTINGS => {
                self.settings_open = !self.settings_open;
                self.history_cleared_note = false;
            }
            _ => {}
        }
    }
}
