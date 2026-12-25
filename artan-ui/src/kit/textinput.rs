//! # Artan UI Unified Single-Line TextInput Component (`artan-ui/src/kit/textinput.rs`)
//!
//! Single source of truth for single-line UTF-8 text inputs across **both** Ring 0
//! kernel surfaces (`LockScreen`, `StartMenu`, `DialogManager`) and Ring 3 `.artapp` apps!
//! Features:
//! - Single-click caret placement & `Shift+Click` range extension,
//! - Double-click Unicode word selection & word-granular dragging,
//! - Triple-click select-all (`0..len`),
//! - Left-button press-and-drag selection with horizontal auto-scroll,
//! - Full keyboard editing & selection (`Ctrl+A/C/X/V`, `Shift+Arrow/Home/End`, `Backspace`/`Delete`),
//! - Optional `password_mode` (`*` masking), `leading_icon`, inline clear (`x`) button, and blinking caret.

use alloc::string::String;
use alloc::vec::Vec;

use crate::color::{Color, Rect, Theme};
use crate::keys;
use crate::painter::UiPainter;
use crate::runtime::{
    clipboard_get, clipboard_set, is_printable_ui_char, measure_char, shift_held, uptime_ms,
};
use crate::state::{MouseInput, PointerEvent, UiContext, WidgetEvent, WidgetId};

/// Maximum interval (`450 ms`) between consecutive clicks for double/triple-click selection.
const MULTI_CLICK_MS: u64 = 450;

/// Maximum horizontal drift in pixels allowed between consecutive multi-clicks.
const MULTI_CLICK_DIST_PX: i32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    Chars,
    Words { origin_start: usize, origin_end: usize },
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Word,
    Space,
    Punct,
}

#[inline]
fn classify_char(ch: char) -> CharClass {
    if ch.is_alphanumeric() || ch == '_' {
        CharClass::Word
    } else if ch.is_whitespace() {
        CharClass::Space
    } else {
        CharClass::Punct
    }
}

/// Unified Artan UI single-line UTF-8 text input field (`TextInput`).
#[derive(Debug, Clone)]
pub struct TextInput {
    pub text: String,
    pub placeholder: String,
    pub focused: bool,
    /// Caret position in Unicode **character** index (`0..=char_len()`).
    pub cursor: usize,
    /// Selection anchor in Unicode **character** index (`anchor != cursor` => active selection).
    pub anchor: usize,
    /// Leftmost visible character index for horizontal scrolling.
    pub scroll_chars: usize,
    /// Maximum allowed character count.
    pub max_len: usize,
    /// Masks characters with `*` when enabled (e.g. Lock Screen password input).
    pub password_mode: bool,
    /// Optional leading named vector icon (e.g. `"search"` in Start Menu).
    pub leading_icon: Option<&'static str>,
    /// Shows inline clear (`x`) button when text is non-empty and width allows.
    pub show_clear_btn: bool,
    /// Convenience compatibility flag synced with full-field selection.
    pub select_all: bool,
    drag_mode: DragMode,
    dragging: bool,
    click_count: u8,
    last_click_ms: u64,
    last_click_x: i32,
}

impl Default for TextInput {
    fn default() -> Self {
        Self::new("")
    }
}

impl TextInput {
    /// Creates an empty single-line `TextInput` with `placeholder` and `512`-char capacity.
    pub fn new(placeholder: &str) -> Self {
        Self {
            text: String::new(),
            placeholder: String::from(placeholder),
            focused: false,
            cursor: 0,
            anchor: 0,
            scroll_chars: 0,
            max_len: 512,
            password_mode: false,
            leading_icon: None,
            show_clear_btn: false,
            select_all: false,
            drag_mode: DragMode::None,
            dragging: false,
            click_count: 0,
            last_click_ms: 0,
            last_click_x: 0,
        }
    }

    /// Configures maximum character length.
    pub fn with_max_len(mut self, max_len: usize) -> Self {
        self.max_len = max_len.max(1);
        self
    }

    /// Initializes the field with `initial` text and places the caret at the end.
    pub fn with_value(mut self, initial: &str) -> Self {
        self.set_text(initial);
        self
    }

    /// Replaces the text content, filtering non-printable control chars, and moves caret to end.
    pub fn set_text(&mut self, s: &str) {
        self.text.clear();
        for ch in s.chars().take(self.max_len) {
            if is_printable_ui_char(ch) {
                self.text.push(ch);
            }
        }
        self.cursor = self.char_len();
        self.anchor = self.cursor;
        self.scroll_chars = 0;
        self.select_all = false;
        self.drag_mode = DragMode::None;
        self.dragging = false;
    }

    /// Clears the text buffer and resets caret, selection, and scroll state.
    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.anchor = 0;
        self.scroll_chars = 0;
        self.select_all = false;
        self.drag_mode = DragMode::None;
        self.dragging = false;
    }

    #[inline]
    pub fn char_len(&self) -> usize {
        self.text.chars().count()
    }

    fn byte_index_for_char(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(self.text.len())
    }

    /// Returns the active selected character range `(start, end)` (`start < end`), if any.
    #[inline]
    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let len = self.char_len();
        if self.select_all && len > 0 {
            return Some((0, len));
        }
        let a = self.anchor.min(len);
        let c = self.cursor.min(len);
        if a != c {
            Some((a.min(c), a.max(c)))
        } else {
            None
        }
    }

    #[inline]
    pub fn has_selection(&self) -> bool {
        self.selection_range().is_some()
    }

    pub fn selected_text(&self) -> &str {
        match self.selection_range() {
            Some((s, e)) => {
                let bs = self.byte_index_for_char(s);
                let be = self.byte_index_for_char(e);
                &self.text[bs..be]
            }
            None => "",
        }
    }

    pub fn select_all_text(&mut self) {
        self.anchor = 0;
        self.cursor = self.char_len();
        self.select_all = !self.text.is_empty();
    }

    /// Focuses the input and selects the filename stem before the final `.ext` (Windows-style `F2` rename).
    /// For directories or filenames without an extension, selects the entire name.
    pub fn select_filename_stem(&mut self, is_dir: bool) {
        self.focused = true;
        self.scroll_chars = 0;
        let len = self.char_len();
        if len == 0 {
            self.anchor = 0;
            self.cursor = 0;
            self.select_all = false;
            return;
        }
        if !is_dir {
            let mut last_dot: Option<usize> = None;
            for (ci, ch) in self.text.chars().enumerate() {
                if ch == '.' {
                    last_dot = Some(ci);
                }
            }
            if let Some(d) = last_dot {
                if d > 0 {
                    self.anchor = 0;
                    self.cursor = d;
                    self.select_all = false;
                    return;
                }
            }
        }
        self.select_all_text();
    }

    #[inline]
    pub fn clear_selection(&mut self) {
        self.anchor = self.cursor;
        self.select_all = false;
    }

    fn delete_selection(&mut self) -> bool {
        let Some((s, e)) = self.selection_range() else {
            return false;
        };
        let bs = self.byte_index_for_char(s);
        let be = self.byte_index_for_char(e);
        self.text.replace_range(bs..be, "");
        self.cursor = s;
        self.anchor = s;
        self.select_all = false;
        true
    }

    fn clear_btn_rect(rect: Rect) -> Rect {
        Rect::new(rect.right() - 22, rect.y + (rect.h - 18).max(2) / 2, 18, 18)
    }

    #[inline]
    fn text_pad_left(&self) -> i32 {
        if self.leading_icon.is_some() { 34 } else { 10 }
    }

    #[inline]
    fn has_clear_btn(&self, rect: Rect) -> bool {
        self.show_clear_btn && !self.text.is_empty() && rect.w >= 72
    }

    #[inline]
    fn text_max_w(&self, rect: Rect, has_clear: bool) -> i32 {
        (rect.w - self.text_pad_left() - 8 - if has_clear { 22 } else { 0 }).max(16)
    }

    #[inline]
    fn char_width(&self, ch: char) -> i32 {
        if self.password_mode {
            measure_char('*').max(1)
        } else {
            measure_char(ch).max(1)
        }
    }

    fn slice_width_chars(&self, from_char: usize, to_char: usize) -> i32 {
        if to_char <= from_char {
            return 0;
        }
        let mut px = 0i32;
        for ch in self.text.chars().skip(from_char).take(to_char - from_char) {
            px += self.char_width(ch);
        }
        px
    }

    fn ensure_caret_visible(&mut self, rect: Rect) {
        let len = self.char_len();
        self.cursor = self.cursor.min(len);
        self.anchor = self.anchor.min(len);
        self.scroll_chars = self.scroll_chars.min(len);

        let max_w = self.text_max_w(rect, self.has_clear_btn(rect));
        if self.cursor < self.scroll_chars {
            self.scroll_chars = self.cursor;
        } else {
            while self.scroll_chars < self.cursor
                && self.slice_width_chars(self.scroll_chars, self.cursor) > max_w
            {
                self.scroll_chars += 1;
            }
        }
        while self.scroll_chars > 0 && self.slice_width_chars(self.scroll_chars - 1, len) <= max_w {
            self.scroll_chars -= 1;
        }
    }

    fn char_boundary_at_x(&self, rect: Rect, ev_x: i32, allow_left_autoscroll: bool) -> usize {
        let len = self.char_len();
        if len == 0 {
            return 0;
        }
        let text_left = rect.x + self.text_pad_left();
        if ev_x < text_left {
            return if allow_left_autoscroll {
                self.scroll_chars.saturating_sub(1)
            } else {
                self.scroll_chars.min(len)
            };
        }
        let rel_x = ev_x - text_left;
        let start_b = self.byte_index_for_char(self.scroll_chars);
        let mut acc_px = 0i32;
        let mut col = 0usize;
        for ch in self.text[start_b..].chars() {
            let cw = self.char_width(ch);
            if rel_x < acc_px + cw / 2 {
                break;
            }
            acc_px += cw;
            col += 1;
        }
        (self.scroll_chars + col).min(len)
    }

    fn glyph_index_at_x(&self, rect: Rect, ev_x: i32) -> usize {
        let len = self.char_len();
        if len == 0 {
            return 0;
        }
        let text_left = rect.x + self.text_pad_left();
        if ev_x <= text_left {
            return self.scroll_chars.min(len - 1);
        }
        let rel_x = ev_x - text_left;
        let start_b = self.byte_index_for_char(self.scroll_chars);
        let mut acc_px = 0i32;
        let mut col = 0usize;
        for ch in self.text[start_b..].chars() {
            let cw = self.char_width(ch);
            if rel_x < acc_px + cw {
                return (self.scroll_chars + col).min(len - 1);
            }
            acc_px += cw;
            col += 1;
        }
        len - 1
    }

    fn word_bounds_at(&self, glyph_idx: usize) -> (usize, usize) {
        let len = self.char_len();
        if len == 0 {
            return (0, 0);
        }
        if self.password_mode {
            return (0, len);
        }
        let chars: Vec<char> = self.text.chars().collect();
        let idx = glyph_idx.min(chars.len() - 1);
        let cls = classify_char(chars[idx]);
        let mut start = idx;
        while start > 0 && classify_char(chars[start - 1]) == cls {
            start -= 1;
        }
        let mut end = idx + 1;
        while end < chars.len() && classify_char(chars[end]) == cls {
            end += 1;
        }
        (start, end)
    }

    /// Full stateful pointer handler shared across Ring 0 and Ring 3 `TextInput` controls.
    pub fn handle_pointer_ex(
        &mut self,
        rect: Rect,
        x: i32,
        y: i32,
        left_pressed: bool,
        left_held: bool,
        left_released: bool,
    ) -> WidgetEvent {
        let inside = rect.contains(x, y);
        let has_clear = self.has_clear_btn(rect);

        if self.dragging {
            if left_held {
                let mut changed = false;
                match self.drag_mode {
                    DragMode::Chars => {
                        let hit = self.char_boundary_at_x(rect, x, true);
                        if hit != self.cursor {
                            self.cursor = hit;
                            self.select_all = false;
                            self.ensure_caret_visible(rect);
                            changed = true;
                        }
                    }
                    DragMode::Words {
                        origin_start,
                        origin_end,
                    } => {
                        if !self.text.is_empty() {
                            let g = self.glyph_index_at_x(rect, x);
                            let (ws, we) = self.word_bounds_at(g);
                            let (na, nc) = if ws < origin_start {
                                (origin_end, ws)
                            } else if we > origin_end {
                                (origin_start, we)
                            } else {
                                (origin_start, origin_end)
                            };
                            if na != self.anchor || nc != self.cursor {
                                self.anchor = na;
                                self.cursor = nc;
                                self.select_all = false;
                                self.ensure_caret_visible(rect);
                                changed = true;
                            }
                        }
                    }
                    DragMode::All | DragMode::None => {}
                }
                if changed {
                    return WidgetEvent::Redraw;
                }
            }
            if left_released || !left_held {
                self.drag_mode = DragMode::None;
                self.dragging = false;
                return WidgetEvent::Redraw;
            }
            return WidgetEvent::None;
        }

        if !left_pressed {
            return WidgetEvent::None;
        }

        if inside {
            self.focused = true;
            if has_clear && Self::clear_btn_rect(rect).contains(x, y) {
                self.clear();
                self.click_count = 0;
                return WidgetEvent::TextChanged;
            }

            let now_ms = uptime_ms();
            if now_ms > 0
                && now_ms.saturating_sub(self.last_click_ms) <= MULTI_CLICK_MS
                && (x - self.last_click_x).abs() <= MULTI_CLICK_DIST_PX
            {
                self.click_count = if self.click_count >= 3 { 1 } else { self.click_count + 1 };
            } else {
                self.click_count = 1;
            }
            self.last_click_ms = now_ms;
            self.last_click_x = x;

            match self.click_count {
                1 => {
                    let hit = self.char_boundary_at_x(rect, x, false);
                    self.select_all = false;
                    if shift_held() {
                        self.cursor = hit;
                    } else {
                        self.cursor = hit;
                        self.anchor = hit;
                    }
                    self.drag_mode = DragMode::Chars;
                }
                2 => {
                    if !self.text.is_empty() {
                        let g = self.glyph_index_at_x(rect, x);
                        let (ws, we) = self.word_bounds_at(g);
                        self.anchor = ws;
                        self.cursor = we;
                        self.select_all = false;
                        self.drag_mode = DragMode::Words {
                            origin_start: ws,
                            origin_end: we,
                        };
                    } else {
                        self.drag_mode = DragMode::Chars;
                    }
                }
                _ => {
                    self.select_all_text();
                    self.drag_mode = DragMode::All;
                }
            }

            self.dragging = true;
            self.ensure_caret_visible(rect);
            WidgetEvent::Redraw
        } else if self.focused {
            self.focused = false;
            self.clear_selection();
            self.drag_mode = DragMode::None;
            self.dragging = false;
            WidgetEvent::Redraw
        } else {
            WidgetEvent::None
        }
    }

    /// Ring 3 immediate-mode pointer helper returning `(dirty, inside_rect)`.
    pub fn interact(&mut self, rect: Rect, ev: PointerEvent) -> (bool, bool) {
        let (x, y) = ev.coords();
        let inside = rect.contains(x, y);
        let res = match ev {
            PointerEvent::Down { button: 1, .. } => {
                self.handle_pointer_ex(rect, x, y, true, true, false)
            }
            PointerEvent::Move { .. } => {
                self.handle_pointer_ex(rect, x, y, false, self.dragging, false)
            }
            PointerEvent::Up { button: 1, .. } => {
                self.handle_pointer_ex(rect, x, y, false, false, true)
            }
            _ => WidgetEvent::None,
        };
        (res.is_dirty(), inside)
    }

    /// Full stateful keyboard handler shared by Ring 0 and Ring 3.
    pub fn handle_key_ex(&mut self, rect: Option<Rect>, ch: char) -> WidgetEvent {
        if !self.focused {
            return WidgetEvent::None;
        }
        let len = self.char_len();
        self.cursor = self.cursor.min(len);
        self.anchor = self.anchor.min(len);
        let shift = shift_held();

        let ev = match ch {
            keys::CTRL_A => {
                if len > 0 {
                    self.select_all_text();
                    WidgetEvent::Redraw
                } else {
                    WidgetEvent::None
                }
            }
            keys::CTRL_C => {
                if !self.password_mode {
                    let s = self.selected_text();
                    if !s.is_empty() {
                        clipboard_set(s);
                    } else if !self.text.is_empty() {
                        clipboard_set(&self.text);
                    }
                }
                WidgetEvent::None
            }
            keys::CTRL_X => {
                if self.has_selection() {
                    if !self.password_mode {
                        clipboard_set(self.selected_text());
                    }
                    self.delete_selection();
                    WidgetEvent::TextChanged
                } else if !self.text.is_empty() {
                    if !self.password_mode {
                        clipboard_set(&self.text);
                    }
                    self.clear();
                    WidgetEvent::TextChanged
                } else {
                    WidgetEvent::None
                }
            }
            keys::CTRL_V => {
                let clip = clipboard_get();
                let clean = clip.lines().next().unwrap_or("");
                if clean.is_empty() {
                    return WidgetEvent::None;
                }
                let mut changed = self.delete_selection();
                for pch in clean.chars() {
                    if !is_printable_ui_char(pch) {
                        continue;
                    }
                    if self.char_len() >= self.max_len {
                        break;
                    }
                    let bidx = self.byte_index_for_char(self.cursor);
                    self.text.insert(bidx, pch);
                    self.cursor += 1;
                    self.anchor = self.cursor;
                    changed = true;
                }
                if changed {
                    WidgetEvent::TextChanged
                } else {
                    WidgetEvent::None
                }
            }
            keys::BACKSPACE => {
                if self.delete_selection() {
                    WidgetEvent::TextChanged
                } else if self.cursor > 0 && self.cursor <= len {
                    self.cursor -= 1;
                    self.anchor = self.cursor;
                    let bidx = self.byte_index_for_char(self.cursor);
                    self.text.remove(bidx);
                    WidgetEvent::TextChanged
                } else {
                    WidgetEvent::None
                }
            }
            keys::DELETE => {
                if self.delete_selection() {
                    WidgetEvent::TextChanged
                } else if self.cursor < len {
                    let bidx = self.byte_index_for_char(self.cursor);
                    self.text.remove(bidx);
                    self.anchor = self.cursor;
                    WidgetEvent::TextChanged
                } else {
                    WidgetEvent::None
                }
            }
            keys::LEFT => {
                if !shift {
                    if let Some((s, _)) = self.selection_range() {
                        self.cursor = s;
                        self.anchor = s;
                        self.select_all = false;
                        if let Some(r) = rect {
                            self.ensure_caret_visible(r);
                        }
                        return WidgetEvent::Redraw;
                    }
                }
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.select_all = false;
                    if !shift {
                        self.anchor = self.cursor;
                    }
                    WidgetEvent::Redraw
                } else {
                    WidgetEvent::None
                }
            }
            keys::RIGHT => {
                if !shift {
                    if let Some((_, e)) = self.selection_range() {
                        self.cursor = e;
                        self.anchor = e;
                        self.select_all = false;
                        if let Some(r) = rect {
                            self.ensure_caret_visible(r);
                        }
                        return WidgetEvent::Redraw;
                    }
                }
                if self.cursor < len {
                    self.cursor += 1;
                    self.select_all = false;
                    if !shift {
                        self.anchor = self.cursor;
                    }
                    WidgetEvent::Redraw
                } else {
                    WidgetEvent::None
                }
            }
            keys::HOME => {
                let prev = (self.anchor, self.cursor);
                self.cursor = 0;
                self.select_all = false;
                if !shift {
                    self.anchor = 0;
                }
                if (self.anchor, self.cursor) != prev {
                    WidgetEvent::Redraw
                } else {
                    WidgetEvent::None
                }
            }
            keys::END => {
                let prev = (self.anchor, self.cursor);
                self.cursor = len;
                self.select_all = false;
                if !shift {
                    self.anchor = len;
                }
                if (self.anchor, self.cursor) != prev {
                    WidgetEvent::Redraw
                } else {
                    WidgetEvent::None
                }
            }
            keys::ENTER => WidgetEvent::Submitted,
            keys::ESC => {
                if self.has_selection() {
                    self.clear_selection();
                    WidgetEvent::Redraw
                } else {
                    self.focused = false;
                    WidgetEvent::Redraw
                }
            }
            c if is_printable_ui_char(c) => {
                let replaced = self.delete_selection();
                if self.char_len() < self.max_len {
                    let bidx = self.byte_index_for_char(self.cursor);
                    self.text.insert(bidx, c);
                    self.cursor += 1;
                    self.anchor = self.cursor;
                    WidgetEvent::TextChanged
                } else if replaced {
                    WidgetEvent::TextChanged
                } else {
                    WidgetEvent::None
                }
            }
            _ => WidgetEvent::None,
        };

        if ev.is_dirty() {
            if let Some(r) = rect {
                self.ensure_caret_visible(r);
            }
        }
        ev
    }

    /// Ring 3 convenience keyboard helper returning `(dirty, enter_pressed)`.
    pub fn handle_key(&mut self, ch: char) -> (bool, bool) {
        let ev = self.handle_key_ex(None, ch);
        match ev {
            WidgetEvent::Submitted => (false, true),
            other => (other.is_dirty(), false),
        }
    }

    /// Unified frosted-glass renderer supporting hover, focus, selection highlight,
    /// leading icon, password masking, blinking caret, and optional inline clear button.
    pub fn draw_styled<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        rect: Rect,
        focused: bool,
        hovered: bool,
        caret_visible: bool,
    ) {
        if rect.w <= 0 || rect.h <= 0 {
            return;
        }

        let base_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(188)
        } else {
            theme.bg.with_alpha(132)
        };
        let bg = if hovered && !focused {
            if theme.is_light {
                Color::rgb(244, 248, 255).with_alpha(205)
            } else {
                base_bg.mix(theme.accent, 18).with_alpha(152)
            }
        } else {
            base_bg
        };

        let radius = if self.leading_icon.is_some() { 12 } else { 9 };
        painter.fill_rounded_rect(rect, radius, bg);

        let border = if focused {
            theme.accent.with_alpha(220)
        } else if hovered {
            theme.border.with_alpha(130)
        } else if theme.is_light {
            theme.border.with_alpha(96)
        } else {
            Color::rgba(255, 255, 255, 34)
        };
        painter.stroke_rounded_rect(rect, radius, border);

        if let Some(icon_name) = self.leading_icon {
            let icon_tint = if focused {
                theme.text_primary
            } else {
                theme.text_muted
            };
            let _ = painter.draw_named_icon(
                icon_name,
                rect.x + 11,
                rect.y + (rect.h - 15) / 2,
                15,
                Some(icon_tint),
                215,
            );
        }

        let pad_l = self.text_pad_left();
        let has_clear = self.has_clear_btn(rect);
        let text_max_w = self.text_max_w(rect, has_clear);
        let ty = rect.y + ((rect.h - 16) / 2).max(2);

        if let Some((sel_s, sel_e)) = self.selection_range() {
            let vis_s = sel_s.max(self.scroll_chars);
            let vis_e = sel_e.max(self.scroll_chars);
            if vis_e > vis_s {
                let x0_off = self.slice_width_chars(self.scroll_chars, vis_s).min(text_max_w);
                let x1_off = self.slice_width_chars(self.scroll_chars, vis_e).min(text_max_w);
                if x1_off > x0_off {
                    let sel_alpha = if focused {
                        if theme.is_light { 82 } else { 112 }
                    } else {
                        54
                    };
                    let sel_r = Rect::new(
                        rect.x + pad_l + x0_off,
                        rect.y + 4,
                        (x1_off - x0_off).max(2),
                        (rect.h - 8).max(12),
                    );
                    painter.fill_rounded_rect(sel_r, 4, theme.accent.with_alpha(sel_alpha));
                    if focused {
                        painter.stroke_rounded_rect(sel_r, 4, theme.accent.with_alpha(155));
                    }
                }
            }
        }

        if self.text.is_empty() {
            painter.draw_text(
                rect.x + pad_l,
                ty,
                &self.placeholder,
                theme.text_muted,
                text_max_w,
            );
        } else {
            let start_b = self.byte_index_for_char(self.scroll_chars);
            let slice = &self.text[start_b..];
            if self.password_mode {
                let mut x = rect.x + pad_l;
                let lim = rect.x + pad_l + text_max_w;
                let star_adv = measure_char('*').max(1);
                for _ in slice.chars() {
                    if x + star_adv > lim {
                        break;
                    }
                    painter.draw_text(x, ty, "*", theme.text_primary, lim - x);
                    x += star_adv;
                }
            } else {
                painter.draw_text(rect.x + pad_l, ty, slice, theme.text_primary, text_max_w);
            }
        }

        if focused && !self.has_selection() && caret_visible {
            let caret_offset_px = self.slice_width_chars(self.scroll_chars, self.cursor);
            let caret_x = rect.x + pad_l + caret_offset_px;
            if caret_x >= rect.x + pad_l - 2 && caret_x <= rect.x + pad_l + text_max_w {
                painter.fill_rect(
                    Rect::new(caret_x, rect.y + 5, 2, (rect.h - 10).max(12)),
                    theme.accent,
                );
            }
        }

        if has_clear {
            let cb = Self::clear_btn_rect(rect);
            painter.fill_rounded_rect(cb, 5, theme.surface_alt.with_alpha(180));
            painter.draw_text_centered(cb, "x", theme.text_muted, 1);
        }
    }

    /// Standard Ring 3 draw entrypoint.
    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, rect: Rect) {
        self.draw_styled(painter, theme, rect, self.focused, false, true);
    }

    /// Binds mouse input to a stateful [`UiContext`] (used by system overlays & multi-field forms).
    pub fn handle_mouse_ctx(
        &mut self,
        id: WidgetId,
        ui: &mut UiContext,
        rect: Rect,
        ev: MouseInput,
    ) -> WidgetEvent {
        let inside = rect.contains(ev.x, ev.y);
        if inside {
            ui.note_hover(id);
        }
        self.focused = ui.is_focused(id);
        let wev = self.handle_pointer_ex(
            rect,
            ev.x,
            ev.y,
            ev.left_pressed,
            ev.left_held,
            ev.left_released,
        );
        if self.focused {
            ui.set_focus(Some(id));
        } else if ui.is_focused(id) {
            ui.set_focus(None);
        }
        if ev.left_pressed && inside {
            ui.pressed = Some(id);
        } else if ev.left_released && ui.is_pressed(id) {
            ui.pressed = None;
        }
        if wev.is_dirty() {
            ui.mark_dirty();
        }
        wev
    }

    /// Binds keyboard input to a stateful [`UiContext`].
    pub fn handle_key_ctx(
        &mut self,
        id: WidgetId,
        ui: &mut UiContext,
        rect: Rect,
        ch: char,
    ) -> WidgetEvent {
        if !ui.is_focused(id) {
            return WidgetEvent::None;
        }
        self.focused = true;
        let wev = self.handle_key_ex(Some(rect), ch);
        if !self.focused {
            ui.set_focus(None);
        }
        wev
    }

    /// Renders this `TextInput` using [`UiContext`] focus/hover state and blinking caret tick.
    #[allow(clippy::too_many_arguments)]
    pub fn render_ctx<P: UiPainter>(
        &self,
        id: WidgetId,
        painter: &mut P,
        theme: &Theme,
        ui: &UiContext,
        rect: Rect,
        ox: i32,
        oy: i32,
        window_focused: bool,
        tick: u64,
    ) {
        let focused = window_focused && ui.is_focused(id);
        let hovered = ui.is_hovered(id);
        let caret_visible = (tick / 45) % 2 == 0;
        self.draw_styled(painter, theme, rect.offset(ox, oy), focused, hovered, caret_visible);
    }
}
