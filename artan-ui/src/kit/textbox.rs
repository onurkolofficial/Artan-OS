//! # Artan UI Unified Multi-Line TextBox Component (`artan-ui/src/kit/textbox.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use artan_shared::cursor_kind;

use crate::color::{Color, Rect, Theme};
use crate::keys;
use crate::kit::scrollview::ScrollState;
use crate::painter::{UiCursorHost, UiPainter};
use crate::runtime::{
    clipboard_get, clipboard_set, ctrl_held, is_printable_ui_char, measure_text, shift_held,
    uptime_ms,
};
use crate::state::PointerEvent;

#[derive(Clone)]
struct TextSnapshot {
    lines: Vec<String>,
    cur_line: usize,
    cur_col: usize,
}

/// Multi-line UTF-8 text & code editor widget (`TextBox`) with line numbers, word-wrap,
/// horizontal scroll, mouse/drag & `Shift`/`Ctrl+Arrow` selection, 64-level grouped Undo/Redo,
/// clipboard (`Ctrl+C/X/V/A`), and case-sensitive/insensitive Find & Replace.
#[derive(Clone)]
pub struct TextBox {
    pub lines: Vec<String>,
    pub cur_line: usize,
    pub cur_col: usize,
    pub sel_anchor: Option<(usize, usize)>,
    pub scroll: ScrollState,
    pub scroll_x: i32,
    pub show_line_numbers: bool,
    pub word_wrap: bool,
    pub case_sensitive: bool,
    pub tab_spaces: usize,
    pub auto_indent: bool,
    pub modified: bool,
    pub find_query: String,
    dragging_sel: bool,
    undo_stack: Vec<TextSnapshot>,
    redo_stack: Vec<TextSnapshot>,
    last_edit_kind: u8,
    last_edit_ms: u64,
    last_content_w: i32,
}

impl Default for TextBox {
    fn default() -> Self {
        Self::new()
    }
}

impl TextBox {
    pub const LINE_H: i32 = 20;

    pub fn new() -> Self {
        Self {
            lines: vec![String::new()],
            cur_line: 0,
            cur_col: 0,
            sel_anchor: None,
            scroll: ScrollState::new(),
            scroll_x: 0,
            show_line_numbers: true,
            word_wrap: false,
            case_sensitive: false,
            tab_spaces: 4,
            auto_indent: true,
            modified: false,
            find_query: String::new(),
            dragging_sel: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_edit_kind: 0,
            last_edit_ms: 0,
            last_content_w: 480,
        }
    }

    pub fn set_text(&mut self, text: &str) {
        self.lines.clear();
        for l in text.split('\n') {
            self.lines.push(String::from(l.trim_end_matches('\r')));
        }
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.cur_line = 0;
        self.cur_col = 0;
        self.sel_anchor = None;
        self.scroll.offset = 0;
        self.scroll_x = 0;
        self.modified = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.last_edit_kind = 0;
        self.last_edit_ms = 0;
    }

    pub fn to_string_text(&self) -> String {
        let mut out = String::new();
        for (i, line) in self.lines.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(line);
        }
        out
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn char_count(&self) -> usize {
        self.lines.iter().map(|l| l.chars().count()).sum::<usize>()
            + self.lines.len().saturating_sub(1)
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= 64 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(TextSnapshot {
            lines: self.lines.clone(),
            cur_line: self.cur_line,
            cur_col: self.cur_col,
        });
        self.redo_stack.clear();
        self.last_edit_kind = 0;
        self.last_edit_ms = uptime_ms();
    }

    /// Grouped Undo: coalesces rapid consecutive typing or backspace/delete runs within 800 ms
    /// into a single snapshot (breaking on word-boundary spaces or longer pauses).
    fn push_undo_grouped(&mut self, kind: u8, boundary: bool) {
        let now = uptime_ms();
        let coalesce = kind != 0
            && kind == self.last_edit_kind
            && !boundary
            && now.saturating_sub(self.last_edit_ms) <= 800
            && !self.undo_stack.is_empty();
        if !coalesce {
            if self.undo_stack.len() >= 64 {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(TextSnapshot {
                lines: self.lines.clone(),
                cur_line: self.cur_line,
                cur_col: self.cur_col,
            });
            self.redo_stack.clear();
        }
        self.last_edit_kind = if boundary { 0 } else { kind };
        self.last_edit_ms = now;
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            return false;
        };
        if self.redo_stack.len() >= 64 {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(TextSnapshot {
            lines: self.lines.clone(),
            cur_line: self.cur_line,
            cur_col: self.cur_col,
        });
        self.lines = snap.lines;
        self.cur_line = snap.cur_line;
        self.cur_col = snap.cur_col;
        self.sel_anchor = None;
        self.modified = true;
        self.last_edit_kind = 0;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(TextSnapshot {
            lines: self.lines.clone(),
            cur_line: self.cur_line,
            cur_col: self.cur_col,
        });
        self.lines = snap.lines;
        self.cur_line = snap.cur_line;
        self.cur_col = snap.cur_col;
        self.sel_anchor = None;
        self.modified = true;
        self.last_edit_kind = 0;
        true
    }

    pub fn byte_index_of_char(s: &str, char_idx: usize) -> usize {
        s.char_indices()
            .nth(char_idx)
            .map(|(i, _)| i)
            .unwrap_or(s.len())
    }

    fn clamp_cursor(&mut self) {
        if self.lines.is_empty() {
            self.lines.push(String::new());
        }
        self.cur_line = self.cur_line.min(self.lines.len() - 1);
        let max_c = self.lines[self.cur_line].chars().count();
        self.cur_col = self.cur_col.min(max_c);
    }

    pub fn selection_bounds(&self) -> Option<((usize, usize), (usize, usize))> {
        let anc = self.sel_anchor?;
        let cur = (self.cur_line, self.cur_col);
        if anc == cur {
            return None;
        }
        if anc < cur {
            Some((anc, cur))
        } else {
            Some((cur, anc))
        }
    }

    pub fn selected_text(&self) -> String {
        let Some(((l0, c0), (l1, c1))) = self.selection_bounds() else {
            return String::new();
        };
        if l0 == l1 {
            let line = &self.lines[l0];
            let b0 = Self::byte_index_of_char(line, c0);
            let b1 = Self::byte_index_of_char(line, c1);
            return String::from(&line[b0..b1]);
        }
        let mut out = String::new();
        let b0 = Self::byte_index_of_char(&self.lines[l0], c0);
        out.push_str(&self.lines[l0][b0..]);
        for l in (l0 + 1)..l1 {
            out.push('\n');
            out.push_str(&self.lines[l]);
        }
        out.push('\n');
        let b1 = Self::byte_index_of_char(&self.lines[l1], c1);
        out.push_str(&self.lines[l1][..b1]);
        out
    }

    fn delete_selection(&mut self) -> bool {
        let Some(((l0, c0), (l1, c1))) = self.selection_bounds() else {
            return false;
        };
        if l0 == l1 {
            let b0 = Self::byte_index_of_char(&self.lines[l0], c0);
            let b1 = Self::byte_index_of_char(&self.lines[l0], c1);
            self.lines[l0].drain(b0..b1);
        } else {
            let b0 = Self::byte_index_of_char(&self.lines[l0], c0);
            let b1 = Self::byte_index_of_char(&self.lines[l1], c1);
            let tail = String::from(&self.lines[l1][b1..]);
            self.lines[l0].truncate(b0);
            self.lines[l0].push_str(&tail);
            self.lines.drain((l0 + 1)..=l1);
        }
        self.cur_line = l0;
        self.cur_col = c0;
        self.sel_anchor = None;
        self.modified = true;
        true
    }

    pub fn insert_str(&mut self, s: &str) {
        self.push_undo();
        let _ = self.delete_selection();
        for ch in s.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                let bi = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col);
                let tail = self.lines[self.cur_line].split_off(bi);
                self.cur_line += 1;
                self.lines.insert(self.cur_line, tail);
                self.cur_col = 0;
            } else {
                let bi = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col);
                self.lines[self.cur_line].insert(bi, ch);
                self.cur_col += 1;
            }
        }
        self.modified = true;
    }

    fn is_word_char(ch: char) -> bool {
        ch.is_alphanumeric() || ch == '_'
    }

    /// Computes wrapped `(char_start, char_end)` visual row ranges for `line` given `max_w` px.
    fn visual_segments(line: &str, max_w: i32) -> Vec<(usize, usize)> {
        let total_chars = line.chars().count();
        if total_chars == 0 || max_w <= 24 {
            return vec![(0, total_chars)];
        }
        let mut segs = Vec::new();
        let mut start = 0usize;
        let mut acc_w = 0i32;
        let mut last_space: Option<usize> = None;
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            let mut buf = [0u8; 4];
            let cw = measure_text(chars[i].encode_utf8(&mut buf), 1);
            if chars[i] == ' ' {
                last_space = Some(i + 1);
            }
            if acc_w + cw > max_w && i > start {
                let cut = match last_space {
                    Some(sp) if sp > start => sp,
                    _ => i,
                };
                segs.push((start, cut));
                start = cut;
                i = cut;
                acc_w = 0;
                last_space = None;
                continue;
            }
            acc_w += cw;
            i += 1;
        }
        segs.push((start, total_chars));
        segs
    }

    fn total_visual_rows(&self, max_w: i32) -> usize {
        if !self.word_wrap {
            return self.lines.len();
        }
        self.lines
            .iter()
            .map(|l| Self::visual_segments(l, max_w).len())
            .sum::<usize>()
            .max(1)
    }

    fn cursor_visual_row(&self, max_w: i32) -> usize {
        if !self.word_wrap {
            return self.cur_line;
        }
        let mut row = 0usize;
        for (li, l) in self.lines.iter().enumerate() {
            let segs = Self::visual_segments(l, max_w);
            if li == self.cur_line {
                for (si, &(s0, s1)) in segs.iter().enumerate() {
                    if self.cur_col <= s1 || si + 1 == segs.len() {
                        let _ = s0;
                        return row + si;
                    }
                }
                return row;
            }
            row += segs.len();
        }
        row
    }

    pub fn find_next(&mut self, query: &str) -> bool {
        if query.is_empty() {
            return false;
        }
        self.find_query = String::from(query);
        let q = if self.case_sensitive {
            String::from(query)
        } else {
            query.to_ascii_lowercase()
        };
        let qchars = query.chars().count();
        let total = self.lines.len();
        for step in 0..=total {
            let li = (self.cur_line + step) % total;
            let hay = if self.case_sensitive {
                self.lines[li].clone()
            } else {
                self.lines[li].to_ascii_lowercase()
            };
            let start_char = if step == 0 { self.cur_col } else { 0 };
            let start_b = Self::byte_index_of_char(&hay, start_char);
            if let Some(rel) = hay[start_b..].find(&q) {
                let match_b = start_b + rel;
                let match_c = hay[..match_b].chars().count();
                self.cur_line = li;
                self.sel_anchor = Some((li, match_c));
                self.cur_col = match_c + qchars;
                self.ensure_cursor_visible();
                return true;
            }
        }
        false
    }

    pub fn find_prev(&mut self, query: &str) -> bool {
        if query.is_empty() {
            return false;
        }
        self.find_query = String::from(query);
        let q = if self.case_sensitive {
            String::from(query)
        } else {
            query.to_ascii_lowercase()
        };
        let qchars = query.chars().count();
        let total = self.lines.len();
        let search_before = self
            .selection_bounds()
            .map(|((l0, c0), _)| if l0 == self.cur_line { c0 } else { self.cur_col })
            .unwrap_or(self.cur_col);
        for step in 0..=total {
            let li = (self.cur_line + total - (step % total)) % total;
            let hay = if self.case_sensitive {
                self.lines[li].clone()
            } else {
                self.lines[li].to_ascii_lowercase()
            };
            let end_b = if step == 0 {
                Self::byte_index_of_char(&hay, search_before)
            } else {
                hay.len()
            };
            if let Some(match_b) = hay[..end_b].rfind(&q) {
                let match_c = hay[..match_b].chars().count();
                self.cur_line = li;
                self.sel_anchor = Some((li, match_c));
                self.cur_col = match_c + qchars;
                self.ensure_cursor_visible();
                return true;
            }
        }
        false
    }

    /// Replaces the currently selected match (if it matches `query`) or advances to the next match.
    pub fn replace_current(&mut self, query: &str, replacement: &str) -> bool {
        if query.is_empty() {
            return false;
        }
        let sel = self.selected_text();
        let matches = if self.case_sensitive {
            sel == query
        } else {
            sel.eq_ignore_ascii_case(query)
        };
        if matches {
            self.insert_str(replacement);
            let _ = self.find_next(query);
            return true;
        }
        if self.find_next(query) {
            self.insert_str(replacement);
            let _ = self.find_next(query);
            return true;
        }
        false
    }

    pub fn replace_all(&mut self, from: &str, to: &str) -> usize {
        if from.is_empty() {
            return 0;
        }
        self.push_undo();
        let mut count = 0usize;
        let q_low = from.to_ascii_lowercase();
        let q_chars = from.chars().count();
        for line in &mut self.lines {
            if self.case_sensitive {
                if line.contains(from) {
                    let mut rebuilt = String::new();
                    let mut rest = line.as_str();
                    while let Some(pos) = rest.find(from) {
                        rebuilt.push_str(&rest[..pos]);
                        rebuilt.push_str(to);
                        rest = &rest[pos + from.len()..];
                        count += 1;
                    }
                    rebuilt.push_str(rest);
                    *line = rebuilt;
                }
            } else {
                let low = line.to_ascii_lowercase();
                if low.contains(&q_low) {
                    let mut rebuilt = String::new();
                    let mut byte_pos = 0usize;
                    let mut char_pos = 0usize;
                    while let Some(rel) = low[byte_pos..].find(&q_low) {
                        let abs_low = byte_pos + rel;
                        let delta_chars = low[byte_pos..abs_low].chars().count();
                        let orig_start = Self::byte_index_of_char(line, char_pos);
                        let orig_match = Self::byte_index_of_char(line, char_pos + delta_chars);
                        rebuilt.push_str(&line[orig_start..orig_match]);
                        rebuilt.push_str(to);
                        byte_pos = abs_low + q_low.len();
                        char_pos += delta_chars + q_chars;
                        count += 1;
                    }
                    let tail_start = Self::byte_index_of_char(line, char_pos);
                    rebuilt.push_str(&line[tail_start..]);
                    *line = rebuilt;
                }
            }
        }
        if count > 0 {
            self.modified = true;
            self.clamp_cursor();
        }
        count
    }

    pub fn ensure_cursor_visible(&mut self) {
        let max_w = self.last_content_w.max(60);
        let vis_row = self.cursor_visual_row(max_w) as i32;
        let cy = vis_row * Self::LINE_H;
        if cy < self.scroll.offset {
            self.scroll.offset = cy;
        } else if cy + Self::LINE_H > self.scroll.offset + self.scroll.viewport_h {
            self.scroll.offset = (cy + Self::LINE_H - self.scroll.viewport_h).max(0);
        }
        self.scroll.clamp();

        if self.word_wrap {
            self.scroll_x = 0;
        } else {
            let line = &self.lines[self.cur_line];
            let bi = Self::byte_index_of_char(line, self.cur_col);
            let cx = measure_text(&line[..bi], 1);
            let margin = 24;
            if cx < self.scroll_x {
                self.scroll_x = (cx - margin).max(0);
            } else if cx > self.scroll_x + max_w - margin {
                self.scroll_x = (cx - max_w + margin).max(0);
            }
        }
    }

    pub fn gutter_w(&self) -> i32 {
        if self.show_line_numbers { 44 } else { 10 }
    }

    /// Strips optional `<p align="...">...</p>` wrapper, returning `(align_tag_opt, inner_slice)`.
    fn split_align_wrapper(line: &str) -> (Option<&str>, &str) {
        let trimmed = line.trim();
        for tag in [
            "<p align=\"center\">",
            "<p align=\"right\">",
            "<p align=\"left\">",
        ] {
            if let Some(rest) = trimmed.strip_prefix(tag) {
                if let Some(inner) = rest.strip_suffix("</p>") {
                    return (Some(tag), inner);
                }
            }
        }
        (None, line)
    }

    /// Undo-safe inline formatting helper: wraps/unwraps selected text with `prefix`/`suffix`,
    /// or inserts `prefix + placeholder + suffix` and selects `placeholder`.
    pub fn wrap_selection(&mut self, prefix: &str, suffix: &str, placeholder: &str) {
        self.clamp_cursor();
        self.push_undo();
        let pre_chars = prefix.chars().count();
        let suf_chars = suffix.chars().count();

        if let Some(((l0, c0), (l1, c1))) = self.selection_bounds() {
            let sel = self.selected_text();
            // Case 1: Selected text itself starts with prefix & ends with suffix -> unwrap.
            if sel.len() >= prefix.len() + suffix.len()
                && sel.starts_with(prefix)
                && sel.ends_with(suffix)
            {
                let inner = String::from(&sel[prefix.len()..sel.len() - suffix.len()]);
                let _ = self.delete_selection();
                let start_l = self.cur_line;
                let start_c = self.cur_col;
                self.insert_str_no_undo(&inner);
                self.sel_anchor = Some((start_l, start_c));
                self.modified = true;
                self.ensure_cursor_visible();
                return;
            }
            // Case 2: Single-line selection immediately surrounded by prefix/suffix -> unwrap.
            if l0 == l1 && c0 >= pre_chars {
                let line = &self.lines[l0];
                let line_chars = line.chars().count();
                if c1 + suf_chars <= line_chars {
                    let b_pre0 = Self::byte_index_of_char(line, c0 - pre_chars);
                    let b_c0 = Self::byte_index_of_char(line, c0);
                    let b_c1 = Self::byte_index_of_char(line, c1);
                    let b_suf1 = Self::byte_index_of_char(line, c1 + suf_chars);
                    if &line[b_pre0..b_c0] == prefix && &line[b_c1..b_suf1] == suffix {
                        self.lines[l0].drain(b_c1..b_suf1);
                        self.lines[l0].drain(b_pre0..b_c0);
                        self.sel_anchor = Some((l0, c0 - pre_chars));
                        self.cur_line = l0;
                        self.cur_col = c1 - pre_chars;
                        self.modified = true;
                        self.ensure_cursor_visible();
                        return;
                    }
                }
            }
            // Case 3: Wrap selected text.
            let _ = self.delete_selection();
            let mut wrapped = String::with_capacity(prefix.len() + sel.len() + suffix.len());
            wrapped.push_str(prefix);
            wrapped.push_str(&sel);
            wrapped.push_str(suffix);
            let start_l = self.cur_line;
            let start_c = self.cur_col + pre_chars;
            self.insert_str_no_undo(&wrapped);
            // Keep inner content selected if single line.
            if l0 == l1 {
                self.sel_anchor = Some((start_l, start_c));
                self.cur_line = start_l;
                self.cur_col = start_c + sel.chars().count();
            } else {
                self.sel_anchor = None;
            }
            self.modified = true;
            self.ensure_cursor_visible();
            return;
        }

        // No selection: insert prefix + placeholder + suffix and select placeholder.
        let start_l = self.cur_line;
        let start_c = self.cur_col + pre_chars;
        let mut snippet = String::with_capacity(prefix.len() + placeholder.len() + suffix.len());
        snippet.push_str(prefix);
        snippet.push_str(placeholder);
        snippet.push_str(suffix);
        self.insert_str_no_undo(&snippet);
        self.sel_anchor = Some((start_l, start_c));
        self.cur_line = start_l;
        self.cur_col = start_c + placeholder.chars().count();
        self.modified = true;
        self.ensure_cursor_visible();
    }

    fn insert_str_no_undo(&mut self, s: &str) {
        for ch in s.chars() {
            if ch == '\r' {
                continue;
            }
            if ch == '\n' {
                let bi = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col);
                let tail = self.lines[self.cur_line].split_off(bi);
                self.cur_line += 1;
                self.lines.insert(self.cur_line, tail);
                self.cur_col = 0;
            } else {
                let bi = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col);
                self.lines[self.cur_line].insert(bi, ch);
                self.cur_col += 1;
            }
        }
    }

    /// Cycles heading level on the current line (`""` -> `"# "` -> `"## "` -> `"### "` -> `""`).
    pub fn cycle_heading(&mut self) {
        self.clamp_cursor();
        self.push_undo();
        let line = self.lines[self.cur_line].clone();
        let (align_tag, inner) = Self::split_align_wrapper(&line);
        let new_inner = if let Some(rest) = inner.strip_prefix("### ") {
            String::from(rest)
        } else if let Some(rest) = inner.strip_prefix("## ") {
            format!("### {}", rest)
        } else if let Some(rest) = inner.strip_prefix("# ") {
            format!("## {}", rest)
        } else {
            format!("# {}", inner)
        };
        let rebuilt = match align_tag {
            Some(tag) => format!("{}{}</p>", tag, new_inner),
            None => new_inner,
        };
        let old_len = self.lines[self.cur_line].chars().count();
        let new_len = rebuilt.chars().count();
        self.lines[self.cur_line] = rebuilt;
        if new_len >= old_len {
            self.cur_col = (self.cur_col + (new_len - old_len)).min(new_len);
        } else {
            self.cur_col = self.cur_col.saturating_sub(old_len - new_len).min(new_len);
        }
        self.sel_anchor = None;
        self.modified = true;
        self.ensure_cursor_visible();
    }

    /// Strips a leading Markdown list/quote prefix (`"- [ ] "`, `"- [x] "`, `"- "`, `"* "`, `"> "`, `"1. "`).
    fn strip_list_prefix(s: &str) -> (&str, &str) {
        for p in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "> "] {
            if let Some(rest) = s.strip_prefix(p) {
                return (p, rest);
            }
        }
        let bytes = s.as_bytes();
        let mut digits = 0usize;
        while digits < bytes.len() && bytes[digits].is_ascii_digit() {
            digits += 1;
        }
        if digits > 0 && digits + 1 < bytes.len() && bytes[digits] == b'.' && bytes[digits + 1] == b' ' {
            return (&s[..digits + 2], &s[digits + 2..]);
        }
        ("", s)
    }

    /// Toggles a Markdown line prefix (`"- "`, `"1. "`, `"- [ ] "`, `"> "`) on the current line
    /// or all lines covered by the active selection.
    pub fn toggle_line_prefix(&mut self, prefix: &str) {
        self.clamp_cursor();
        self.push_undo();
        let (l0, l1) = self
            .selection_bounds()
            .map(|((a, _), (b, _))| (a, b))
            .unwrap_or((self.cur_line, self.cur_line));
        let is_numbered = prefix == "1. ";

        // If every target line already has the requested prefix, toggle OFF; otherwise toggle ON.
        let mut all_have = true;
        for li in l0..=l1 {
            let trimmed_start = self.lines[li].trim_start_matches(' ');
            let (existing, _) = Self::strip_list_prefix(trimmed_start);
            let matches = if is_numbered {
                !existing.is_empty() && existing.as_bytes()[0].is_ascii_digit()
            } else if prefix == "- [ ] " {
                existing == "- [ ] " || existing == "- [x] " || existing == "- [X] "
            } else {
                existing == prefix
            };
            if !matches {
                all_have = false;
                break;
            }
        }

        for (idx, li) in (l0..=l1).enumerate() {
            let line = self.lines[li].clone();
            let indent_len = line.len() - line.trim_start_matches(' ').len();
            let indent = &line[..indent_len];
            let (_, rest) = Self::strip_list_prefix(&line[indent_len..]);
            let rebuilt = if all_have {
                format!("{}{}", indent, rest)
            } else if is_numbered {
                format!("{}{}. {}", indent, idx + 1, rest)
            } else {
                format!("{}{}{}", indent, prefix, rest)
            };
            self.lines[li] = rebuilt;
        }
        self.clamp_cursor();
        if l0 == l1 {
            self.cur_col = self.lines[self.cur_line].chars().count();
        }
        self.sel_anchor = None;
        self.modified = true;
        self.ensure_cursor_visible();
    }

    /// Sets Markdown paragraph alignment (`0` = Left, `1` = Center, `2` = Right) on the current line
    /// or all selected lines using GitHub-Flavored `<p align="...">...</p>` tags.
    pub fn set_line_alignment(&mut self, align: u8) {
        self.clamp_cursor();
        self.push_undo();
        let (l0, l1) = self
            .selection_bounds()
            .map(|((a, _), (b, _))| (a, b))
            .unwrap_or((self.cur_line, self.cur_line));

        for li in l0..=l1 {
            let line = self.lines[li].clone();
            let (_, inner) = Self::split_align_wrapper(&line);
            self.lines[li] = match align {
                1 => format!("<p align=\"center\">{}</p>", inner),
                2 => format!("<p align=\"right\">{}</p>", inner),
                _ => String::from(inner),
            };
        }
        self.clamp_cursor();
        self.sel_anchor = None;
        self.modified = true;
        self.ensure_cursor_visible();
    }

    /// Inserts a Markdown hyperlink `[label](url)` wrapping the current selection (or `"link"`).
    pub fn insert_link(&mut self, url: &str) {
        self.clamp_cursor();
        self.push_undo();
        let clean_url = url.trim();
        let target_url = if clean_url.is_empty() {
            "https://example.com"
        } else {
            clean_url
        };
        let had_sel = self.selection_bounds().is_some();
        let label = if had_sel {
            let s = self.selected_text();
            let _ = self.delete_selection();
            s
        } else {
            String::from("link")
        };
        let start_l = self.cur_line;
        let start_c = self.cur_col + 1;
        let md = format!("[{}]({})", label, target_url);
        self.insert_str_no_undo(&md);
        if !had_sel {
            self.sel_anchor = Some((start_l, start_c));
            self.cur_line = start_l;
            self.cur_col = start_c + label.chars().count();
        } else {
            self.sel_anchor = None;
        }
        self.modified = true;
        self.ensure_cursor_visible();
    }

    fn hit_pos(&self, rect: Rect, mx: i32, my: i32) -> (usize, usize) {
        let gw = self.gutter_w();
        let content_x = rect.x + gw + 8;
        let content_w = (rect.w - gw - 26).max(24);
        let target_vrow = (((my - (rect.y + 6)) + self.scroll.offset).max(0) / Self::LINE_H) as usize;
        if self.word_wrap {
            let mut vrow = 0usize;
            for (li, line) in self.lines.iter().enumerate() {
                let segs = Self::visual_segments(line, content_w);
                if target_vrow < vrow + segs.len() {
                    let (s0, s1) = segs[target_vrow - vrow];
                    let rel_x = (mx - content_x).max(0);
                    let mut acc = 0i32;
                    let mut col = s1;
                    for (ci, ch) in line.chars().enumerate().skip(s0).take(s1 - s0) {
                        let mut buf = [0u8; 4];
                        let cw = measure_text(ch.encode_utf8(&mut buf), 1);
                        if rel_x < acc + cw / 2 {
                            col = ci;
                            break;
                        }
                        acc += cw;
                    }
                    return (li, col);
                }
                vrow += segs.len();
            }
            let last = self.lines.len().saturating_sub(1);
            return (last, self.lines[last].chars().count());
        }

        let li = target_vrow.min(self.lines.len().saturating_sub(1));
        let rel_x = (mx - content_x + self.scroll_x).max(0);
        let mut acc = 0i32;
        let mut col = self.lines[li].chars().count();
        for (ci, ch) in self.lines[li].chars().enumerate() {
            let mut buf = [0u8; 4];
            let cw = measure_text(ch.encode_utf8(&mut buf), 1);
            if rel_x < acc + cw / 2 {
                col = ci;
                break;
            }
            acc += cw;
        }
        (li, col)
    }

    /// Handles mouse clicks, click-drag text selection, scrollbar, and dynamic I-Beam cursor.
    pub fn interact<H: UiCursorHost>(&mut self, host: &mut H, rect: Rect, ev: PointerEvent) -> bool {
        let gw = self.gutter_w();
        self.last_content_w = (rect.w - gw - 26).max(24);
        let sb_track = Rect::new(rect.right() - 12, rect.y + 4, 8, rect.h - 8);
        let vrows = self.total_visual_rows(self.last_content_w);
        self.scroll
            .set_bounds((vrows as i32) * Self::LINE_H + 24, rect.h - 12);

        if self.scroll.interact_scrollbar(sb_track, ev) {
            host.set_cursor(cursor_kind::ARROW);
            return true;
        }

        let text_area = Rect::new(
            rect.x + self.gutter_w(),
            rect.y,
            rect.w - self.gutter_w() - 14,
            rect.h,
        );
        let (mx, my) = ev.coords();
        if text_area.contains(mx, my) {
            host.set_cursor(cursor_kind::IBEAM);
        } else if !self.dragging_sel {
            host.set_cursor(cursor_kind::ARROW);
        }

        match ev {
            PointerEvent::Down { x, y, button: 1 } if rect.contains(x, y) => {
                let (li, col) = self.hit_pos(rect, x, y);
                self.cur_line = li;
                self.cur_col = col;
                self.sel_anchor = Some((li, col));
                self.dragging_sel = true;
                return true;
            }
            PointerEvent::Move { x, y } if self.dragging_sel => {
                let (li, col) = self.hit_pos(rect, x, y);
                if li != self.cur_line || col != self.cur_col {
                    self.cur_line = li;
                    self.cur_col = col;
                    return true;
                }
            }
            PointerEvent::Up { button: 1, .. } if self.dragging_sel => {
                self.dragging_sel = false;
                if self.sel_anchor == Some((self.cur_line, self.cur_col)) {
                    self.sel_anchor = None;
                }
                return true;
            }
            _ => {}
        }
        false
    }

    pub fn scroll_wheel(&mut self, delta_y: i32) -> bool {
        self.scroll.scroll_wheel(delta_y, Self::LINE_H * 3)
    }

    pub fn handle_key(&mut self, ch: char) -> bool {
        self.clamp_cursor();
        match ch {
            keys::CTRL_A => {
                self.sel_anchor = Some((0, 0));
                self.cur_line = self.lines.len() - 1;
                self.cur_col = self.lines[self.cur_line].chars().count();
                true
            }
            keys::CTRL_C => {
                let s = self.selected_text();
                if !s.is_empty() {
                    clipboard_set(&s);
                } else {
                    clipboard_set(&self.lines[self.cur_line]);
                }
                false
            }
            keys::CTRL_X => {
                let s = self.selected_text();
                if !s.is_empty() {
                    self.push_undo();
                    clipboard_set(&s);
                    let _ = self.delete_selection();
                    self.ensure_cursor_visible();
                    return true;
                }
                false
            }
            keys::CTRL_V => {
                let clip = clipboard_get();
                if !clip.is_empty() {
                    self.insert_str(&clip);
                    self.ensure_cursor_visible();
                    return true;
                }
                false
            }
            keys::CTRL_Z => {
                let ok = self.undo();
                self.ensure_cursor_visible();
                ok
            }
            keys::CTRL_Y => {
                let ok = self.redo();
                self.ensure_cursor_visible();
                ok
            }
            keys::UP => {
                if shift_held() {
                    if self.sel_anchor.is_none() {
                        self.sel_anchor = Some((self.cur_line, self.cur_col));
                    }
                } else {
                    self.sel_anchor = None;
                }
                if self.cur_line > 0 {
                    self.cur_line -= 1;
                    self.clamp_cursor();
                    self.ensure_cursor_visible();
                    return true;
                }
                false
            }
            keys::DOWN => {
                if shift_held() {
                    if self.sel_anchor.is_none() {
                        self.sel_anchor = Some((self.cur_line, self.cur_col));
                    }
                } else {
                    self.sel_anchor = None;
                }
                if self.cur_line + 1 < self.lines.len() {
                    self.cur_line += 1;
                    self.clamp_cursor();
                    self.ensure_cursor_visible();
                    return true;
                }
                false
            }
            keys::LEFT => {
                if shift_held() {
                    if self.sel_anchor.is_none() {
                        self.sel_anchor = Some((self.cur_line, self.cur_col));
                    }
                } else {
                    self.sel_anchor = None;
                }
                if ctrl_held() {
                    if self.cur_col == 0 && self.cur_line > 0 {
                        self.cur_line -= 1;
                        self.cur_col = self.lines[self.cur_line].chars().count();
                    } else {
                        let chars: Vec<char> = self.lines[self.cur_line].chars().collect();
                        let mut c = self.cur_col;
                        while c > 0 && !Self::is_word_char(chars[c - 1]) {
                            c -= 1;
                        }
                        while c > 0 && Self::is_word_char(chars[c - 1]) {
                            c -= 1;
                        }
                        self.cur_col = c;
                    }
                } else if self.cur_col > 0 {
                    self.cur_col -= 1;
                } else if self.cur_line > 0 {
                    self.cur_line -= 1;
                    self.cur_col = self.lines[self.cur_line].chars().count();
                }
                self.ensure_cursor_visible();
                true
            }
            keys::RIGHT => {
                if shift_held() {
                    if self.sel_anchor.is_none() {
                        self.sel_anchor = Some((self.cur_line, self.cur_col));
                    }
                } else {
                    self.sel_anchor = None;
                }
                let chars: Vec<char> = self.lines[self.cur_line].chars().collect();
                let max_c = chars.len();
                if ctrl_held() {
                    if self.cur_col >= max_c && self.cur_line + 1 < self.lines.len() {
                        self.cur_line += 1;
                        self.cur_col = 0;
                    } else {
                        let mut c = self.cur_col;
                        while c < max_c && Self::is_word_char(chars[c]) {
                            c += 1;
                        }
                        while c < max_c && !Self::is_word_char(chars[c]) {
                            c += 1;
                        }
                        self.cur_col = c;
                    }
                } else if self.cur_col < max_c {
                    self.cur_col += 1;
                } else if self.cur_line + 1 < self.lines.len() {
                    self.cur_line += 1;
                    self.cur_col = 0;
                }
                self.ensure_cursor_visible();
                true
            }
            keys::HOME => {
                if shift_held() {
                    if self.sel_anchor.is_none() {
                        self.sel_anchor = Some((self.cur_line, self.cur_col));
                    }
                } else {
                    self.sel_anchor = None;
                }
                self.cur_col = 0;
                true
            }
            keys::END => {
                if shift_held() {
                    if self.sel_anchor.is_none() {
                        self.sel_anchor = Some((self.cur_line, self.cur_col));
                    }
                } else {
                    self.sel_anchor = None;
                }
                self.cur_col = self.lines[self.cur_line].chars().count();
                true
            }
            keys::PAGE_UP => {
                if shift_held() {
                    if self.sel_anchor.is_none() {
                        self.sel_anchor = Some((self.cur_line, self.cur_col));
                    }
                } else {
                    self.sel_anchor = None;
                }
                let page = ((self.scroll.viewport_h / Self::LINE_H).max(2) - 1) as usize;
                self.cur_line = self.cur_line.saturating_sub(page);
                self.clamp_cursor();
                self.ensure_cursor_visible();
                true
            }
            keys::PAGE_DOWN => {
                if shift_held() {
                    if self.sel_anchor.is_none() {
                        self.sel_anchor = Some((self.cur_line, self.cur_col));
                    }
                } else {
                    self.sel_anchor = None;
                }
                let page = ((self.scroll.viewport_h / Self::LINE_H).max(2) - 1) as usize;
                let last = self.lines.len().saturating_sub(1);
                self.cur_line = (self.cur_line + page).min(last);
                self.clamp_cursor();
                self.ensure_cursor_visible();
                true
            }
            keys::ENTER => {
                self.push_undo();
                let _ = self.delete_selection();
                let mut carried = String::new();
                let bi = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col);
                if self.auto_indent {
                    let before = &self.lines[self.cur_line][..bi];
                    let indent: String = before
                        .chars()
                        .take_while(|c| *c == ' ' || *c == '\t')
                        .collect();
                    let after_indent = &before[indent.len()..];
                    let (marker, rest) = Self::strip_list_prefix(after_indent);
                    let tail_empty = self.lines[self.cur_line][bi..].trim().is_empty();
                    if !marker.is_empty() && rest.is_empty() && tail_empty {
                        // Pressing Enter on an empty bullet/checklist clears the bullet cleanly.
                        self.lines[self.cur_line] = indent;
                        self.cur_col = self.lines[self.cur_line].chars().count();
                        self.modified = true;
                        self.ensure_cursor_visible();
                        return true;
                    }
                    carried.push_str(&indent);
                    if !marker.is_empty() {
                        if marker == "- [x] " || marker == "- [X] " {
                            carried.push_str("- [ ] ");
                        } else if marker.as_bytes()[0].is_ascii_digit() {
                            let num_str = marker.trim_end_matches(". ");
                            let next_num = num_str.parse::<usize>().unwrap_or(1) + 1;
                            carried.push_str(&format!("{}. ", next_num));
                        } else {
                            carried.push_str(marker);
                        }
                    }
                }
                let tail = self.lines[self.cur_line].split_off(bi);
                let mut next_line = String::with_capacity(carried.len() + tail.len());
                next_line.push_str(&carried);
                next_line.push_str(&tail);
                self.cur_line += 1;
                self.lines.insert(self.cur_line, next_line);
                self.cur_col = carried.chars().count();
                self.modified = true;
                self.ensure_cursor_visible();
                true
            }
            keys::TAB => {
                let n = self.tab_spaces.clamp(1, 8);
                let mut spaces = String::with_capacity(n);
                for _ in 0..n {
                    spaces.push(' ');
                }
                self.insert_str(&spaces);
                self.ensure_cursor_visible();
                true
            }
            keys::BACKSPACE => {
                if self.selection_bounds().is_some() {
                    self.push_undo();
                    let _ = self.delete_selection();
                    self.ensure_cursor_visible();
                    return true;
                }
                self.push_undo_grouped(2, self.cur_col == 0);
                if self.cur_col > 0 {
                    let b0 = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col - 1);
                    let b1 = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col);
                    self.lines[self.cur_line].drain(b0..b1);
                    self.cur_col -= 1;
                    self.modified = true;
                } else if self.cur_line > 0 {
                    let tail = self.lines.remove(self.cur_line);
                    self.cur_line -= 1;
                    self.cur_col = self.lines[self.cur_line].chars().count();
                    self.lines[self.cur_line].push_str(&tail);
                    self.modified = true;
                }
                self.ensure_cursor_visible();
                true
            }
            keys::DELETE => {
                if self.selection_bounds().is_some() {
                    self.push_undo();
                    let _ = self.delete_selection();
                    self.ensure_cursor_visible();
                    return true;
                }
                let max_c = self.lines[self.cur_line].chars().count();
                self.push_undo_grouped(2, self.cur_col >= max_c);
                if self.cur_col < max_c {
                    let b0 = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col);
                    let b1 = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col + 1);
                    self.lines[self.cur_line].drain(b0..b1);
                    self.modified = true;
                } else if self.cur_line + 1 < self.lines.len() {
                    let next = self.lines.remove(self.cur_line + 1);
                    self.lines[self.cur_line].push_str(&next);
                    self.modified = true;
                }
                self.ensure_cursor_visible();
                true
            }
            c if is_printable_ui_char(c) => {
                if self.selection_bounds().is_some() {
                    self.push_undo();
                    let _ = self.delete_selection();
                } else {
                    self.push_undo_grouped(1, c == ' ');
                }
                let bi = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col);
                self.lines[self.cur_line].insert(bi, c);
                self.cur_col += 1;
                self.modified = true;
                self.ensure_cursor_visible();
                true
            }
            _ => false,
        }
    }

    pub fn draw<P: UiPainter>(&mut self, painter: &mut P, theme: &Theme, rect: Rect) {
        let gw = self.gutter_w();
        let content_x = rect.x + gw + 8;
        let content_w = (rect.w - gw - 26).max(24);
        self.last_content_w = content_w;
        let total_vrows = self.total_visual_rows(content_w);
        self.scroll
            .set_bounds((total_vrows as i32) * Self::LINE_H + 24, rect.h - 12);

        let editor_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(152)
        } else {
            theme.bg.with_alpha(108)
        };
        painter.fill_rounded_rect(rect, 10, editor_bg);
        painter.stroke_rounded_rect(
            rect,
            10,
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 26)
            },
        );
        if self.show_line_numbers {
            painter.fill_rounded_rect(
                Rect::new(rect.x, rect.y, gw, rect.h),
                8,
                theme.surface_alt.with_alpha(if theme.is_light { 86 } else { 64 }),
            );
            painter.fill_rect(
                Rect::new(rect.x + gw, rect.y + 4, 1, rect.h - 8),
                if theme.is_light {
                    theme.border.with_alpha(75)
                } else {
                    Color::rgba(255, 255, 255, 24)
                },
            );
        }

        let sel = self.selection_bounds();
        let q_cmp = if self.case_sensitive {
            self.find_query.clone()
        } else {
            self.find_query.to_ascii_lowercase()
        };
        let q_chars = self.find_query.chars().count();
        let sx_off = if self.word_wrap { 0 } else { self.scroll_x };

        let mut vrow = 0usize;
        for li in 0..self.lines.len() {
            let line = &self.lines[li];
            let segs = if self.word_wrap {
                Self::visual_segments(line, content_w)
            } else {
                vec![(0, line.chars().count())]
            };
            let seg_count = segs.len();
            for (si, &(s0, s1)) in segs.iter().enumerate() {
                let py = rect.y + 6 + (vrow as i32) * Self::LINE_H - self.scroll.offset;
                vrow += 1;
                if py + Self::LINE_H < rect.y + 4 || py > rect.bottom() - 16 {
                    continue;
                }

                if li == self.cur_line {
                    painter.fill_rect(
                        Rect::new(rect.x + gw + 2, py, (rect.w - gw - 16).max(8), Self::LINE_H),
                        theme.surface_alt.with_alpha(if theme.is_light { 90 } else { 75 }),
                    );
                }

                if self.show_line_numbers && si == 0 {
                    let num = format!("{}", li + 1);
                    painter.draw_text_right(
                        Rect::new(rect.x, py, gw - 4, Self::LINE_H),
                        &num,
                        if li == self.cur_line { theme.accent } else { theme.text_muted },
                        1,
                        4,
                    );
                }

                let seg_b0 = Self::byte_index_of_char(line, s0);
                let seg_b1 = Self::byte_index_of_char(line, s1);
                let seg_str = &line[seg_b0..seg_b1];

                // For horizontal scroll (`!word_wrap`), find first char at/past `sx_off`
                let (vis_char_start, vis_x_shift) = if sx_off > 0 {
                    let mut acc = 0i32;
                    let mut start_c = s0;
                    let mut shift = 0i32;
                    for (ci, ch) in seg_str.chars().enumerate() {
                        let mut buf = [0u8; 4];
                        let cw = measure_text(ch.encode_utf8(&mut buf), 1);
                        if acc + cw > sx_off {
                            start_c = s0 + ci;
                            shift = acc - sx_off;
                            break;
                        }
                        acc += cw;
                        start_c = s0 + ci + 1;
                    }
                    (start_c, shift)
                } else {
                    (s0, 0)
                };
                let vis_b0 = Self::byte_index_of_char(line, vis_char_start);
                let vis_str = &line[vis_b0..seg_b1];

                if !q_cmp.is_empty() {
                    let hay = if self.case_sensitive {
                        String::from(seg_str)
                    } else {
                        seg_str.to_ascii_lowercase()
                    };
                    let mut pos = 0;
                    while let Some(rel) = hay[pos..].find(&q_cmp) {
                        let abs = pos + rel;
                        let mc = s0 + hay[..abs].chars().count();
                        let mb0 = Self::byte_index_of_char(line, mc);
                        let mb1 = Self::byte_index_of_char(line, (mc + q_chars).min(s1));
                        let hx = content_x + measure_text(&line[seg_b0..mb0], 1) - sx_off;
                        let hw = measure_text(&line[mb0..mb1], 1).max(6);
                        let x0 = hx.max(content_x);
                        let x1 = (hx + hw).min(content_x + content_w);
                        if x1 > x0 {
                            painter.fill_rounded_rect(
                                Rect::new(x0, py + 1, x1 - x0, Self::LINE_H - 2),
                                3,
                                theme.warn_amber.with_alpha(85),
                            );
                        }
                        pos = abs + q_cmp.len().max(1);
                    }
                }

                if let Some(((l0, c0), (l1, c1))) = sel {
                    if li >= l0 && li <= l1 {
                        let line_c0 = if li == l0 { c0 } else { 0 };
                        let line_c1 = if li == l1 { c1 } else { line.chars().count() };
                        let sc0 = line_c0.max(s0).min(s1);
                        let sc1 = line_c1.max(s0).min(s1);
                        if sc1 > sc0 || (line_c0 <= s1 && line_c1 >= s0 && sc0 == sc1 && si + 1 == seg_count) {
                            let b0 = Self::byte_index_of_char(line, sc0);
                            let b1 = Self::byte_index_of_char(line, sc1);
                            let sx = content_x + measure_text(&line[seg_b0..b0], 1) - sx_off;
                            let sw = if sc1 > sc0 {
                                measure_text(&line[b0..b1], 1).max(6)
                            } else {
                                8
                            };
                            let x0 = sx.max(content_x);
                            let x1 = (sx + sw).min(content_x + content_w);
                            if x1 > x0 {
                                painter.fill_rounded_rect(
                                    Rect::new(x0, py + 1, x1 - x0, Self::LINE_H - 2),
                                    3,
                                    theme.accent.with_alpha(95),
                                );
                            }
                        }
                    }
                }

                painter.draw_text(
                    content_x + vis_x_shift,
                    py + 2,
                    vis_str,
                    theme.text_primary,
                    (content_w - vis_x_shift).max(8),
                );

                let caret_here = li == self.cur_line
                    && self.cur_col >= s0
                    && (self.cur_col < s1 || (self.cur_col == s1 && si + 1 == seg_count));
                if caret_here {
                    let bi = Self::byte_index_of_char(line, self.cur_col);
                    let cx = content_x + measure_text(&line[seg_b0..bi], 1) - sx_off;
                    if cx >= content_x && cx < content_x + content_w {
                        painter.fill_rect(Rect::new(cx, py + 2, 2, Self::LINE_H - 4), theme.accent);
                    }
                }
            }
        }

        let sb_track = Rect::new(rect.right() - 12, rect.y + 4, 8, rect.h - 8);
        self.scroll.draw_scrollbar(painter, theme, sb_track);
    }
}
