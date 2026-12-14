//! # Artan UI TextBox Widget (`kernel/src/ui/kit/textbox.rs`)
//!
//! Single-line interactive text input field featuring:
//! - Single left-click caret placement & `Shift+Click` range extension,
//! - Double left-click **word selection** (Turkish/Unicode-aware) + word-granular drag,
//! - Triple left-click **select all** (`0..len`),
//! - Left-button press-and-drag character selection with horizontal auto-scroll,
//! - Full keyboard editing & selection (`Ctrl+A/C/X/V`, `Shift+Arrow/Home/End`,
//!   `Backspace`/`Delete` replacing/clearing selection, `Enter`, `Esc`),
//! - Pixel-accurate proportional TrueType (`.ttf`) & monospace bitmap measurement,
//! - Optional `placeholder`, `password_mode` (`*` masking), and inline clear (`x`) button.

use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::keyboard::{
    self, KEY_CTRL_A, KEY_CTRL_C, KEY_CTRL_V, KEY_CTRL_X, KEY_DELETE, KEY_END, KEY_HOME, KEY_LEFT,
    KEY_RIGHT,
};
use crate::drivers::timer;
use crate::font::{self, is_printable_ui_char};
use crate::framebuffer::RgbColor;
use crate::ui::compositor::Compositor;
use crate::ui::kit::{
    blend_rgb, clipboard_copy, clipboard_paste, offset_rect, UiContext, WidgetEvent, WidgetId,
};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

/// Maximum interval (`450 ms` @ 100 Hz PIT) between consecutive clicks for double/triple-click.
const MULTI_CLICK_TICKS: u64 = 45;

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

/// Stateful single-line Artan UI text input field with full mouse & keyboard selection.
pub struct TextBox {
    pub id: WidgetId,
    pub value: String,
    pub placeholder: String,
    pub cursor: usize,
    pub anchor: usize,
    pub scroll_chars: usize,
    pub max_len: usize,
    pub password_mode: bool,
    pub leading_icon: Option<&'static str>,
    drag_mode: DragMode,
    click_count: u8,
    last_click_tick: u64,
    last_click_x: i32,
}

impl TextBox {
    /// Creates an empty `TextBox` with `placeholder` text and a `max_len` character cap.
    pub fn new(id: WidgetId, placeholder: &str, max_len: usize) -> Self {
        Self {
            id,
            value: String::new(),
            placeholder: String::from(placeholder),
            cursor: 0,
            anchor: 0,
            scroll_chars: 0,
            max_len: max_len.max(1),
            password_mode: false,
            leading_icon: None,
            drag_mode: DragMode::None,
            click_count: 0,
            last_click_tick: 0,
            last_click_x: 0,
        }
    }

    /// Initializes the text value and places the caret at the end.
    pub fn with_value(mut self, initial: &str) -> Self {
        self.set_value(initial);
        self
    }

    /// Converts a Unicode character index to a safe UTF-8 byte offset inside `self.value`.
    fn byte_index_for_char(&self, char_idx: usize) -> usize {
        self.value
            .char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(self.value.len())
    }

    #[inline]
    fn char_len(&self) -> usize {
        self.value.chars().count()
    }

    /// Returns the active selected character range `(start, end)` (`start < end`), if any.
    #[inline]
    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let len = self.char_len();
        let a = self.anchor.min(len);
        let c = self.cursor.min(len);
        if a != c {
            Some((a.min(c), a.max(c)))
        } else {
            None
        }
    }

    /// Returns `true` when at least one character is selected.
    #[inline]
    pub fn has_selection(&self) -> bool {
        self.selection_range().is_some()
    }

    /// Returns the currently selected UTF-8 slice (empty when no selection is active).
    pub fn selected_text(&self) -> &str {
        match self.selection_range() {
            Some((s, e)) => {
                let bs = self.byte_index_for_char(s);
                let be = self.byte_index_for_char(e);
                &self.value[bs..be]
            }
            None => "",
        }
    }

    /// Selects the entire text field (`anchor = 0`, `cursor = char_len()`).
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.char_len();
    }

    /// Collapses any active selection onto the current caret position.
    #[inline]
    pub fn clear_selection(&mut self) {
        self.anchor = self.cursor;
    }

    /// Deletes the active selection and collapses caret to its start (`true` if text changed).
    fn delete_selection(&mut self) -> bool {
        let Some((s, e)) = self.selection_range() else {
            return false;
        };
        let bs = self.byte_index_for_char(s);
        let be = self.byte_index_for_char(e);
        self.value.replace_range(bs..be, "");
        self.cursor = s;
        self.anchor = s;
        true
    }

    /// Replaces the text content and clamps cursor/selection/scroll state (UTF-8 safe).
    pub fn set_value(&mut self, text: &str) {
        self.value.clear();
        for ch in text.chars().take(self.max_len) {
            if is_printable_ui_char(ch) {
                self.value.push(ch);
            }
        }
        self.cursor = self.char_len();
        self.anchor = self.cursor;
        self.scroll_chars = 0;
        self.drag_mode = DragMode::None;
    }

    /// Clears the text buffer and resets caret, selection, and scroll to zero.
    pub fn clear(&mut self) {
        self.value.clear();
        self.cursor = 0;
        self.anchor = 0;
        self.scroll_chars = 0;
        self.drag_mode = DragMode::None;
    }

    fn clear_btn_rect(rect: Rect) -> Rect {
        Rect::new(rect.right() - 22, rect.y + (rect.h - 18).max(2) / 2, 18, 18)
    }

    #[inline]
    fn text_pad_left(&self) -> i32 {
        if self.leading_icon.is_some() { 34 } else { 8 }
    }

    #[inline]
    fn text_max_w(&self, rect: Rect, has_clear_btn: bool) -> i32 {
        (rect.w - self.text_pad_left() - 8 - if has_clear_btn { 22 } else { 0 }).max(16)
    }

    #[inline]
    fn char_width(&self, ch: char) -> i32 {
        if self.password_mode {
            font::measure_char_px('*', 16)
        } else {
            font::measure_char_px(ch, 16)
        }
    }

    /// Measures exact pixel width of characters `[from_char..to_char)` under the active font.
    fn slice_width_chars(&self, from_char: usize, to_char: usize) -> i32 {
        if to_char <= from_char {
            return 0;
        }
        let mut px = 0i32;
        for ch in self
            .value
            .chars()
            .skip(from_char)
            .take(to_char - from_char)
        {
            px += self.char_width(ch);
        }
        px
    }

    /// Ensures `self.cursor` remains visible inside `rect` using exact pixel widths.
    fn ensure_caret_visible(&mut self, rect: Rect, has_clear_btn: bool) {
        let len = self.char_len();
        self.cursor = self.cursor.min(len);
        self.anchor = self.anchor.min(len);
        self.scroll_chars = self.scroll_chars.min(len);

        let max_w = self.text_max_w(rect, has_clear_btn);
        if self.cursor < self.scroll_chars {
            self.scroll_chars = self.cursor;
        } else {
            while self.scroll_chars < self.cursor
                && self.slice_width_chars(self.scroll_chars, self.cursor) > max_w
            {
                self.scroll_chars += 1;
            }
        }
        // Pull viewport left smoothly if text was deleted and remaining text fits comfortably.
        while self.scroll_chars > 0 && self.slice_width_chars(self.scroll_chars - 1, len) <= max_w {
            self.scroll_chars -= 1;
        }
    }

    /// Maps a client X coordinate to the nearest caret boundary (`0..=char_len()`).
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
        for ch in self.value[start_b..].chars() {
            let cw = self.char_width(ch);
            if rel_x < acc_px + cw / 2 {
                break;
            }
            acc_px += cw;
            col += 1;
        }
        (self.scroll_chars + col).min(len)
    }

    /// Maps a client X coordinate to the glyph index directly underneath the pointer (`0..char_len()`).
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
        for ch in self.value[start_b..].chars() {
            let cw = self.char_width(ch);
            if rel_x < acc_px + cw {
                return (self.scroll_chars + col).min(len - 1);
            }
            acc_px += cw;
            col += 1;
        }
        len - 1
    }

    /// Computes Unicode-aware word/space/punctuation bounds `[start, end)` around `glyph_idx`.
    fn word_bounds_at(&self, glyph_idx: usize) -> (usize, usize) {
        let len = self.char_len();
        if len == 0 {
            return (0, 0);
        }
        if self.password_mode {
            return (0, len);
        }
        let chars: Vec<char> = self.value.chars().collect();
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

    /// Processes mouse hover, click-to-focus, double-click word select, triple-click select-all,
    /// left-button drag text selection, and inline clear button.
    pub fn handle_mouse(&mut self, ui: &mut UiContext, rect: Rect, ev: AppMouseEvent) -> WidgetEvent {
        let inside = rect.contains(ev.x, ev.y);
        if inside {
            ui.note_hover(self.id);
        }

        let has_clear = !self.value.is_empty() && rect.w >= 72;

        // 1. Continue active mouse-drag selection while left button is held (even outside rect!).
        if ui.is_pressed(self.id) {
            if ev.left_held {
                let mut changed = false;
                match self.drag_mode {
                    DragMode::Chars => {
                        let hit = self.char_boundary_at_x(rect, ev.x, true);
                        if hit != self.cursor {
                            self.cursor = hit;
                            self.ensure_caret_visible(rect, has_clear);
                            changed = true;
                        }
                    }
                    DragMode::Words {
                        origin_start,
                        origin_end,
                    } => {
                        if !self.value.is_empty() {
                            let g = self.glyph_index_at_x(rect, ev.x);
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
                                self.ensure_caret_visible(rect, has_clear);
                                changed = true;
                            }
                        }
                    }
                    DragMode::All | DragMode::None => {}
                }
                if changed {
                    ui.mark_dirty();
                    return WidgetEvent::Redraw;
                }
            }
            if ev.left_released || !ev.left_held {
                self.drag_mode = DragMode::None;
                ui.pressed = None;
                ui.mark_dirty();
                return WidgetEvent::Redraw;
            }
            return WidgetEvent::None;
        }

        if !ev.left_pressed {
            return WidgetEvent::None;
        }

        // 2. Fresh left click inside or outside the TextBox.
        if inside {
            ui.set_focus(Some(self.id));
            if has_clear && Self::clear_btn_rect(rect).contains(ev.x, ev.y) {
                self.clear();
                self.click_count = 0;
                ui.pressed = None;
                ui.mark_dirty();
                return WidgetEvent::TextChanged;
            }

            let now = timer::ticks();
            if now.saturating_sub(self.last_click_tick) <= MULTI_CLICK_TICKS
                && (ev.x - self.last_click_x).abs() <= MULTI_CLICK_DIST_PX
            {
                self.click_count = if self.click_count >= 3 { 1 } else { self.click_count + 1 };
            } else {
                self.click_count = 1;
            }
            self.last_click_tick = now;
            self.last_click_x = ev.x;

            match self.click_count {
                1 => {
                    let hit = self.char_boundary_at_x(rect, ev.x, false);
                    if keyboard::is_shift_held() {
                        self.cursor = hit;
                    } else {
                        self.cursor = hit;
                        self.anchor = hit;
                    }
                    self.drag_mode = DragMode::Chars;
                }
                2 => {
                    if !self.value.is_empty() {
                        let g = self.glyph_index_at_x(rect, ev.x);
                        let (ws, we) = self.word_bounds_at(g);
                        self.anchor = ws;
                        self.cursor = we;
                        self.drag_mode = DragMode::Words {
                            origin_start: ws,
                            origin_end: we,
                        };
                    } else {
                        self.drag_mode = DragMode::Chars;
                    }
                }
                _ => {
                    self.select_all();
                    self.drag_mode = DragMode::All;
                }
            }

            ui.pressed = Some(self.id);
            self.ensure_caret_visible(rect, has_clear);
            ui.mark_dirty();
            return WidgetEvent::Redraw;
        } else if ui.is_focused(self.id) {
            self.clear_selection();
            self.drag_mode = DragMode::None;
            ui.set_focus(None);
            return WidgetEvent::Redraw;
        }

        WidgetEvent::None
    }

    /// Handles keyboard input when this `TextBox` holds focus (`ui.is_focused(self.id)`).
    pub fn handle_key(&mut self, ui: &mut UiContext, rect: Rect, ch: char) -> WidgetEvent {
        if !ui.is_focused(self.id) {
            return WidgetEvent::None;
        }

        let has_clear = !self.value.is_empty() && rect.w >= 72;
        let len = self.char_len();
        let shift = keyboard::is_shift_held();

        match ch {
            KEY_CTRL_A => {
                if len > 0 {
                    self.select_all();
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::Redraw;
                }
                WidgetEvent::None
            }
            KEY_CTRL_C => {
                if !self.password_mode && self.has_selection() {
                    clipboard_copy(self.selected_text());
                }
                WidgetEvent::None
            }
            KEY_CTRL_X => {
                if self.has_selection() {
                    if !self.password_mode {
                        clipboard_copy(self.selected_text());
                    }
                    self.delete_selection();
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::TextChanged;
                }
                WidgetEvent::None
            }
            KEY_CTRL_V => {
                let clip = clipboard_paste();
                if clip.is_empty() {
                    return WidgetEvent::None;
                }
                let mut changed = self.delete_selection();
                for pch in clip.chars() {
                    if !is_printable_ui_char(pch) {
                        continue;
                    }
                    if self.char_len() >= self.max_len {
                        break;
                    }
                    let bidx = self.byte_index_for_char(self.cursor);
                    self.value.insert(bidx, pch);
                    self.cursor += 1;
                    self.anchor = self.cursor;
                    changed = true;
                }
                if changed {
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::TextChanged;
                }
                WidgetEvent::None
            }
            '\x08' => {
                if self.delete_selection() {
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::TextChanged;
                }
                if self.cursor > 0 && self.cursor <= len {
                    self.cursor -= 1;
                    self.anchor = self.cursor;
                    let bidx = self.byte_index_for_char(self.cursor);
                    self.value.remove(bidx);
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::TextChanged;
                }
                WidgetEvent::None
            }
            KEY_DELETE => {
                if self.delete_selection() {
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::TextChanged;
                }
                if self.cursor < len {
                    let bidx = self.byte_index_for_char(self.cursor);
                    self.value.remove(bidx);
                    self.anchor = self.cursor;
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::TextChanged;
                }
                WidgetEvent::None
            }
            KEY_LEFT => {
                if !shift {
                    if let Some((s, _)) = self.selection_range() {
                        self.cursor = s;
                        self.anchor = s;
                        self.ensure_caret_visible(rect, has_clear);
                        return WidgetEvent::Redraw;
                    }
                }
                if self.cursor > 0 {
                    self.cursor -= 1;
                    if !shift {
                        self.anchor = self.cursor;
                    }
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::Redraw;
                }
                WidgetEvent::None
            }
            KEY_RIGHT => {
                if !shift {
                    if let Some((_, e)) = self.selection_range() {
                        self.cursor = e;
                        self.anchor = e;
                        self.ensure_caret_visible(rect, has_clear);
                        return WidgetEvent::Redraw;
                    }
                }
                if self.cursor < len {
                    self.cursor += 1;
                    if !shift {
                        self.anchor = self.cursor;
                    }
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::Redraw;
                }
                WidgetEvent::None
            }
            KEY_HOME => {
                let prev = (self.anchor, self.cursor);
                self.cursor = 0;
                if !shift {
                    self.anchor = 0;
                }
                if (self.anchor, self.cursor) != prev {
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::Redraw;
                }
                WidgetEvent::None
            }
            KEY_END => {
                let prev = (self.anchor, self.cursor);
                self.cursor = len;
                if !shift {
                    self.anchor = len;
                }
                if (self.anchor, self.cursor) != prev {
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::Redraw;
                }
                WidgetEvent::None
            }
            '\n' => WidgetEvent::Submitted,
            '\x1b' => {
                if self.has_selection() {
                    self.clear_selection();
                    return WidgetEvent::Redraw;
                }
                ui.set_focus(None);
                WidgetEvent::Redraw
            }
            printable if is_printable_ui_char(printable) => {
                let replaced = self.delete_selection();
                if self.char_len() < self.max_len {
                    let bidx = self.byte_index_for_char(self.cursor);
                    self.value.insert(bidx, printable);
                    self.cursor += 1;
                    self.anchor = self.cursor;
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::TextChanged;
                }
                if replaced {
                    self.ensure_caret_visible(rect, has_clear);
                    return WidgetEvent::TextChanged;
                }
                WidgetEvent::None
            }
            _ => WidgetEvent::None,
        }
    }

    /// Renders the text field, active selection highlight, placeholder or text slice,
    /// blinking caret, and inline clear button.
    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        ui: &UiContext,
        rect: Rect,
        ox: i32,
        oy: i32,
        window_focused: bool,
        tick: u64,
    ) {
        let r = offset_rect(rect, ox, oy);
        if r.w <= 0 || r.h <= 0 {
            return;
        }

        let focused = window_focused && ui.is_focused(self.id);
        let hovered = ui.is_hovered(self.id);

        let base_bg = if theme.is_light() {
            RgbColor::new(255, 255, 255)
        } else {
            theme.canvas
        };
        let bg = if hovered && !focused {
            if theme.is_light() {
                RgbColor::new(244, 248, 255)
            } else {
                blend_rgb(base_bg, theme.accent, 18)
            }
        } else {
            base_bg
        };
        let radius = if self.leading_icon.is_some() { 12 } else { 9 };
        comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, radius, bg, 238);

        if focused {
            comp.stroke_rounded_rect_alpha(r.x, r.y, r.w, r.h, radius, theme.accent, 215);
        } else if hovered {
            comp.stroke_rounded_rect_alpha(r.x, r.y, r.w, r.h, radius, theme.border_inactive, 110);
        }

        if let Some(icon_name) = self.leading_icon {
            let icon_tint = if focused { theme.text_primary } else { theme.text_muted };
            crate::ui::icons::draw_named_icon(
                comp,
                icon_name,
                r.x + 11,
                r.y + (r.h - 15) / 2,
                15,
                Some(icon_tint),
                215,
            );
        }

        let pad_l = self.text_pad_left();
        let has_clear = !self.value.is_empty() && r.w >= 72;
        let text_max_w = self.text_max_w(r, has_clear);
        let ty = r.y + ((r.h - 16) / 2).max(2);

        // Translucent Artan 1.0 rounded text selection highlight behind selected span
        if let Some((sel_s, sel_e)) = self.selection_range() {
            let vis_s = sel_s.max(self.scroll_chars);
            let vis_e = sel_e.max(self.scroll_chars);
            if vis_e > vis_s {
                let x0_off = self.slice_width_chars(self.scroll_chars, vis_s).min(text_max_w);
                let x1_off = self.slice_width_chars(self.scroll_chars, vis_e).min(text_max_w);
                if x1_off > x0_off {
                    let sel_alpha = if focused {
                        if theme.is_light() { 82 } else { 112 }
                    } else {
                        54
                    };
                    comp.fill_rounded_rect_alpha(
                        r.x + pad_l + x0_off,
                        r.y + 4,
                        (x1_off - x0_off).max(2),
                        (r.h - 8).max(12),
                        4,
                        theme.accent,
                        sel_alpha,
                    );
                    if focused {
                        comp.stroke_rounded_rect_alpha(
                            r.x + pad_l + x0_off,
                            r.y + 4,
                            (x1_off - x0_off).max(2),
                            (r.h - 8).max(12),
                            4,
                            theme.accent,
                            155,
                        );
                    }
                }
            }
        }

        if self.value.is_empty() {
            comp.draw_text_clipped(r.x + pad_l, ty, &self.placeholder, theme.text_muted, text_max_w);
        } else {
            let start_b = self.byte_index_for_char(self.scroll_chars);
            let slice = &self.value[start_b..];
            if self.password_mode {
                let mut x = r.x + pad_l;
                let lim = r.x + pad_l + text_max_w;
                let star_adv = font::measure_char_px('*', 16).max(1);
                for _ in slice.chars() {
                    if x + star_adv > lim {
                        break;
                    }
                    comp.draw_text_clipped(x, ty, "*", theme.text_primary, lim - x);
                    x += star_adv;
                }
            } else {
                comp.draw_text_clipped(r.x + pad_l, ty, slice, theme.text_primary, text_max_w);
            }
        }

        // Blinking 2px vertical caret (`~500 ms` cadence) when focused without an active range selection
        if focused && !self.has_selection() && ((tick / 45) % 2 == 0) {
            let caret_offset_px = self.slice_width_chars(self.scroll_chars, self.cursor);
            let caret_x = r.x + pad_l + caret_offset_px;
            if caret_x >= r.x + pad_l - 2 && caret_x <= r.x + pad_l + text_max_w {
                comp.fill_rect(caret_x, r.y + 5, 2, (r.h - 10).max(12), theme.accent);
            }
        }

        // Inline clear button (`x`)
        if has_clear {
            let cb = offset_rect(Self::clear_btn_rect(rect), ox, oy);
            comp.fill_rounded_rect_alpha(cb.x, cb.y, cb.w, cb.h, 5, theme.surface_alt, 200);
            comp.draw_glyph_8x16(cb.x + 5, cb.y + 1, 'x', theme.text_muted);
        }
    }
}
