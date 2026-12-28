use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    clipboard_get, clipboard_set, create_dir, cursor_kind, exec_shell, list_dir_entries,
    read_file_vec, shell_list_installed_apps, spawn_app, write_file,
};
use libartan_ui::{ArtanWindow, IconId, MenuEntry, PointerEvent, Rect};

use crate::app::TerminalWindow;
use crate::data::history_store::{BUILTIN_CMDS, HELP_TOPICS, HISTORY_PATH};
use crate::id;
use crate::models::term_model::*;

impl TerminalWindow {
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
        let cur = self.input.clone();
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
                    self.input = format!("{} {} ", head, matches[0]);
                } else if matches.len() > 1 {
                    let preview: Vec<String> = matches.into_iter().take(12).collect();
                    self.push_line(preview.join("  "), 0);
                }
                self.cursor = self.input.chars().count();
                self.scroll_to_bottom();
                return;
            }
            let (dir_path, file_prefix, show_dir) = if let Some(sl) = prefix.rfind('/') {
                let d = if sl == 0 { "/" } else { &prefix[..sl] };
                (String::from(d), &prefix[sl + 1..], &prefix[..sl + 1])
            } else {
                (self.cwd.clone(), prefix, "")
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
                self.input = next;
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
                self.input = matches[0].clone();
                self.input.push(' ');
            } else if matches.len() > 1 {
                self.push_line(matches.join("  "), 0);
            }
        }
        self.cursor = self.input.chars().count();
        self.scroll_to_bottom();
    }

    pub(crate) fn byte_idx(s: &str, char_idx: usize) -> usize {
        s.char_indices()
            .nth(char_idx)
            .map(|(i, _)| i)
            .unwrap_or(s.len())
    }

    pub(crate) fn insert_at_cursor(&mut self, text: &str) {
        for ch in text.chars() {
            if ch == '\n' || ch == '\r' {
                break;
            }
            if !ch.is_control() && self.input.len() < 180 {
                let bi = Self::byte_idx(&self.input, self.cursor);
                self.input.insert(bi, ch);
                self.cursor += 1;
            }
        }
    }


    pub(crate) fn header_btns(&self) -> [Rect; 2] {
        [
            Rect::new((self.width - 232).max(180), 8, 54, 28),
            Rect::new((self.width - 172).max(240), 8, 54, 28),
        ]
    }

    pub(crate) fn scroll_to_bottom(&mut self) {
        let area = self.tree.rectOf(id::TERM_AREA);
        let content_h = ((self.lines.len() + 1) as i32) * LINE_H + 16;
        self.scroll.set_bounds(content_h, area.h - 14);
        self.scroll.offset = self.scroll.max_offset();
    }

    pub(crate) fn push_line(&mut self, text: String, tone: u8) {
        self.lines.push(TermLine { text, tone });
        if self.lines.len() > MAX_LINES {
            self.lines.remove(0);
        }
        self.scroll_to_bottom();
    }

    pub(crate) fn append_output(&mut self, raw: &str, default_tone: u8) {
        for line in raw.lines() {
            if line == "\x0c" {
                self.lines.clear();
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
        let raw_line = String::from(self.input.trim());
        let prompt_line = if self.block_depth > 0 {
            let pad = "  ".repeat(self.block_depth.min(6));
            format!("... {}{}", pad, raw_line)
        } else {
            format!("[{}] artan> {}", self.cwd, raw_line)
        };
        self.push_line(prompt_line, 1);
        self.input.clear();
        self.cursor = 0;
        self.hist_idx = None;

        if raw_line.is_empty() && self.block_depth == 0 {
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

        if self.block_depth > 0 || opens_block {
            if opens_block {
                self.block_depth += 1;
            } else if first_kw == "end" {
                self.block_depth = self.block_depth.saturating_sub(1);
            }
            self.block_lines.push(raw_line);
            if self.block_depth > 0 {
                self.scroll_to_bottom();
                return;
            }
            let joined = self.block_lines.join("\n");
            self.block_lines.clear();
            let payload = format!("__artsc_block\n{}", joined);
            let out = exec_shell(&payload);
            if out.contains('\x0c') {
                self.lines.clear();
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

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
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
                        if !txt.is_empty() {
                            self.insert_at_cursor(&txt);
                            self.scroll_to_bottom();
                        }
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

        self.ui.begin(ev);
        let hbtns = self.header_btns();
        let mut dirty = false;

        if self.ui.interact(id::BTN_CLEAR, hbtns[0], ev) {
            self.lines.clear();
            self.scroll_to_bottom();
            dirty = true;
        }
        if self.ui.interact(id::BTN_COPY, hbtns[1], ev) {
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
