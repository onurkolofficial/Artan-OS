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
use crate::runtime::{clipboard_get, clipboard_set, is_printable_ui_char, measure_text};
use crate::state::PointerEvent;

#[derive(Clone)]
struct TextSnapshot {
    lines: Vec<String>,
    cur_line: usize,
    cur_col: usize,
}

/// Multi-line UTF-8 text & code editor widget (`TextBox`) with line numbers, mouse/drag
/// selection, 32-level Undo/Redo (`Ctrl+Z`/`Ctrl+Y`), clipboard (`Ctrl+C/X/V/A`), and search highlight.
#[derive(Clone)]
pub struct TextBox {
    pub lines: Vec<String>,
    pub cur_line: usize,
    pub cur_col: usize,
    pub sel_anchor: Option<(usize, usize)>,
    pub scroll: ScrollState,
    pub show_line_numbers: bool,
    pub modified: bool,
    pub find_query: String,
    dragging_sel: bool,
    undo_stack: Vec<TextSnapshot>,
    redo_stack: Vec<TextSnapshot>,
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
            show_line_numbers: true,
            modified: false,
            find_query: String::new(),
            dragging_sel: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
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
        self.modified = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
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
        if self.undo_stack.len() >= 32 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(TextSnapshot {
            lines: self.lines.clone(),
            cur_line: self.cur_line,
            cur_col: self.cur_col,
        });
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            return false;
        };
        if self.redo_stack.len() >= 32 {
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
        true
    }

    fn byte_index_of_char(s: &str, char_idx: usize) -> usize {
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

    fn selection_bounds(&self) -> Option<((usize, usize), (usize, usize))> {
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

    pub fn find_next(&mut self, query: &str) -> bool {
        if query.is_empty() {
            return false;
        }
        self.find_query = String::from(query);
        let qlow = query.to_ascii_lowercase();
        let qchars = query.chars().count();
        let total = self.lines.len();
        for step in 0..=total {
            let li = (self.cur_line + step) % total;
            let line_low = self.lines[li].to_ascii_lowercase();
            let start_char = if step == 0 { self.cur_col } else { 0 };
            let start_b = Self::byte_index_of_char(&line_low, start_char);
            if let Some(rel) = line_low[start_b..].find(&qlow) {
                let match_b = start_b + rel;
                let match_c = line_low[..match_b].chars().count();
                self.cur_line = li;
                self.sel_anchor = Some((li, match_c));
                self.cur_col = match_c + qchars;
                self.ensure_cursor_visible();
                return true;
            }
        }
        false
    }

    pub fn replace_all(&mut self, from: &str, to: &str) -> usize {
        if from.is_empty() {
            return 0;
        }
        self.push_undo();
        let mut count = 0usize;
        for line in &mut self.lines {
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
        }
        if count > 0 {
            self.modified = true;
            self.clamp_cursor();
        }
        count
    }

    pub fn ensure_cursor_visible(&mut self) {
        let cy = (self.cur_line as i32) * Self::LINE_H;
        if cy < self.scroll.offset {
            self.scroll.offset = cy;
        } else if cy + Self::LINE_H > self.scroll.offset + self.scroll.viewport_h {
            self.scroll.offset = (cy + Self::LINE_H - self.scroll.viewport_h).max(0);
        }
        self.scroll.clamp();
    }

    fn gutter_w(&self) -> i32 {
        if self.show_line_numbers { 44 } else { 10 }
    }

    fn hit_pos(&self, rect: Rect, mx: i32, my: i32) -> (usize, usize) {
        let content_x = rect.x + self.gutter_w() + 8;
        let line_idx = (((my - (rect.y + 6)) + self.scroll.offset).max(0) / Self::LINE_H) as usize;
        let li = line_idx.min(self.lines.len().saturating_sub(1));
        let rel_x = (mx - content_x).max(0);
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
        let sb_track = Rect::new(rect.right() - 12, rect.y + 4, 8, rect.h - 8);
        self.scroll
            .set_bounds((self.lines.len() as i32) * Self::LINE_H + 24, rect.h - 12);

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
                self.sel_anchor = None;
                if self.cur_line > 0 {
                    self.cur_line -= 1;
                    self.clamp_cursor();
                    self.ensure_cursor_visible();
                    return true;
                }
                false
            }
            keys::DOWN => {
                self.sel_anchor = None;
                if self.cur_line + 1 < self.lines.len() {
                    self.cur_line += 1;
                    self.clamp_cursor();
                    self.ensure_cursor_visible();
                    return true;
                }
                false
            }
            keys::LEFT => {
                self.sel_anchor = None;
                if self.cur_col > 0 {
                    self.cur_col -= 1;
                } else if self.cur_line > 0 {
                    self.cur_line -= 1;
                    self.cur_col = self.lines[self.cur_line].chars().count();
                }
                self.ensure_cursor_visible();
                true
            }
            keys::RIGHT => {
                self.sel_anchor = None;
                let max_c = self.lines[self.cur_line].chars().count();
                if self.cur_col < max_c {
                    self.cur_col += 1;
                } else if self.cur_line + 1 < self.lines.len() {
                    self.cur_line += 1;
                    self.cur_col = 0;
                }
                self.ensure_cursor_visible();
                true
            }
            keys::HOME => {
                self.sel_anchor = None;
                self.cur_col = 0;
                true
            }
            keys::END => {
                self.sel_anchor = None;
                self.cur_col = self.lines[self.cur_line].chars().count();
                true
            }
            keys::ENTER => {
                self.push_undo();
                let _ = self.delete_selection();
                let bi = Self::byte_index_of_char(&self.lines[self.cur_line], self.cur_col);
                let tail = self.lines[self.cur_line].split_off(bi);
                self.cur_line += 1;
                self.lines.insert(self.cur_line, tail);
                self.cur_col = 0;
                self.modified = true;
                self.ensure_cursor_visible();
                true
            }
            keys::TAB => {
                self.insert_str("    ");
                self.ensure_cursor_visible();
                true
            }
            keys::BACKSPACE => {
                self.push_undo();
                if self.delete_selection() {
                    self.ensure_cursor_visible();
                    return true;
                }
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
                self.push_undo();
                if self.delete_selection() {
                    self.ensure_cursor_visible();
                    return true;
                }
                let max_c = self.lines[self.cur_line].chars().count();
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
                true
            }
            c if is_printable_ui_char(c) => {
                self.push_undo();
                let _ = self.delete_selection();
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
        self.scroll
            .set_bounds((self.lines.len() as i32) * Self::LINE_H + 24, rect.h - 12);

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
        let gw = self.gutter_w();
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

        let content_x = rect.x + gw + 8;
        let content_w = (rect.w - gw - 26).max(24);
        let first_line = (self.scroll.offset / Self::LINE_H).max(0) as usize;
        let vis_lines = ((rect.h - 12) / Self::LINE_H + 2).max(1) as usize;
        let sel = self.selection_bounds();
        let qlow = self.find_query.to_ascii_lowercase();

        for li in first_line..(first_line + vis_lines).min(self.lines.len()) {
            let py = rect.y + 6 + (li as i32) * Self::LINE_H - self.scroll.offset;
            if py + Self::LINE_H < rect.y + 4 || py > rect.bottom() - 16 {
                continue;
            }

            if li == self.cur_line {
                painter.fill_rect(
                    Rect::new(rect.x + gw + 2, py, (rect.w - gw - 16).max(8), Self::LINE_H),
                    theme.surface_alt.with_alpha(if theme.is_light { 90 } else { 75 }),
                );
            }

            if self.show_line_numbers {
                let num = format!("{}", li + 1);
                painter.draw_text_right(
                    Rect::new(rect.x, py, gw - 4, Self::LINE_H),
                    &num,
                    if li == self.cur_line { theme.accent } else { theme.text_muted },
                    1,
                    4,
                );
            }

            let line = &self.lines[li];
            if !qlow.is_empty() {
                let llow = line.to_ascii_lowercase();
                let mut pos = 0;
                while let Some(rel) = llow[pos..].find(&qlow) {
                    let abs = pos + rel;
                    let pre = &line[..abs];
                    let mt = &line[abs..(abs + qlow.len()).min(line.len())];
                    let hx = content_x + measure_text(pre, 1);
                    let hw = measure_text(mt, 1).max(6);
                    if hx < content_x + content_w {
                        painter.fill_rounded_rect(
                            Rect::new(hx, py + 1, hw.min(content_x + content_w - hx), Self::LINE_H - 2),
                            3,
                            theme.warn_amber.with_alpha(85),
                        );
                    }
                    pos = abs + qlow.len().max(1);
                }
            }

            if let Some(((l0, c0), (l1, c1))) = sel {
                if li >= l0 && li <= l1 {
                    let sc0 = if li == l0 { c0 } else { 0 };
                    let sc1 = if li == l1 { c1 } else { line.chars().count() };
                    let b0 = Self::byte_index_of_char(line, sc0);
                    let b1 = Self::byte_index_of_char(line, sc1);
                    let sx = content_x + measure_text(&line[..b0], 1);
                    let sw = if sc1 > sc0 {
                        measure_text(&line[b0..b1], 1).max(6)
                    } else {
                        8
                    };
                    if sx < content_x + content_w {
                        painter.fill_rounded_rect(
                            Rect::new(sx, py + 1, sw.min(content_x + content_w - sx), Self::LINE_H - 2),
                            3,
                            theme.accent.with_alpha(95),
                        );
                    }
                }
            }

            painter.draw_text(content_x, py + 2, line, theme.text_primary, content_w);

            if li == self.cur_line {
                let bi = Self::byte_index_of_char(line, self.cur_col);
                let cx = content_x + measure_text(&line[..bi], 1);
                if cx < content_x + content_w {
                    painter.fill_rect(Rect::new(cx, py + 2, 2, Self::LINE_H - 4), theme.accent);
                }
            }
        }

        let sb_track = Rect::new(rect.right() - 12, rect.y + 4, 8, rect.h - 8);
        self.scroll.draw_scrollbar(painter, theme, sb_track);
    }
}
