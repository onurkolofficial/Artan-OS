//! # Artan UI TextBox Widget (`kernel/src/ui/kit/textbox.rs`)
//!
//! Single-line interactive text input field featuring:
//! - Mouse click-to-focus & click-to-place caret positioning,
//! - Blinking caret synchronized to the system timer (`tick`),
//! - Horizontal text scrolling for strings wider than the input box,
//! - Full keyboard editing (`ASCII`, `Backspace`, `Delete`, `Left`, `Right`, `Home`, `End`, `Enter`, `Esc`),
//! - Optional `placeholder`, `password_mode` (`*` masking), and inline clear (`x`) button.

use alloc::string::String;

use crate::drivers::keyboard::{KEY_DELETE, KEY_END, KEY_HOME, KEY_LEFT, KEY_RIGHT};
use crate::framebuffer::RgbColor;
use crate::ui::compositor::{Compositor, UI_CHAR_W};
use crate::ui::kit::{offset_rect, UiContext, WidgetEvent, WidgetId};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

/// Stateful single-line Artan UI text input field.
pub struct TextBox {
    pub id: WidgetId,
    pub value: String,
    pub placeholder: String,
    pub cursor: usize,
    pub scroll_chars: usize,
    pub max_len: usize,
    pub password_mode: bool,
}

impl TextBox {
    /// Creates an empty `TextBox` with `placeholder` text and a `max_len` character cap.
    pub fn new(id: WidgetId, placeholder: &str, max_len: usize) -> Self {
        Self {
            id,
            value: String::new(),
            placeholder: String::from(placeholder),
            cursor: 0,
            scroll_chars: 0,
            max_len: max_len.max(1),
            password_mode: false,
        }
    }

    /// Initializes the text value and places the caret at the end.
    pub fn with_value(mut self, initial: &str) -> Self {
        self.set_value(initial);
        self
    }

    /// Replaces the text content and clamps cursor/scroll state.
    pub fn set_value(&mut self, text: &str) {
        self.value.clear();
        for ch in text.chars().take(self.max_len) {
            if (' '..='~').contains(&ch) {
                self.value.push(ch);
            }
        }
        self.cursor = self.value.len();
        self.scroll_chars = 0;
    }

    /// Clears the text buffer and resets caret & scroll to zero.
    pub fn clear(&mut self) {
        self.value.clear();
        self.cursor = 0;
        self.scroll_chars = 0;
    }

    fn clear_btn_rect(rect: Rect) -> Rect {
        Rect::new(rect.right() - 22, rect.y + (rect.h - 18).max(2) / 2, 18, 18)
    }

    fn visible_chars(rect: Rect, has_clear_btn: bool) -> usize {
        let right_pad = if has_clear_btn { 26 } else { 10 };
        ((rect.w - 10 - right_pad).max(UI_CHAR_W) / UI_CHAR_W) as usize
    }

    fn ensure_caret_visible(&mut self, vis_chars: usize) {
        let v = vis_chars.max(1);
        if self.cursor < self.scroll_chars {
            self.scroll_chars = self.cursor;
        } else if self.cursor > self.scroll_chars + v {
            self.scroll_chars = self.cursor - v;
        }
        if self.scroll_chars > self.value.len() {
            self.scroll_chars = self.value.len();
        }
    }

    /// Processes mouse hover, click-to-focus, caret placement, and inline clear button.
    pub fn handle_mouse(&mut self, ui: &mut UiContext, rect: Rect, ev: AppMouseEvent) -> WidgetEvent {
        let inside = rect.contains(ev.x, ev.y);
        if inside {
            ui.note_hover(self.id);
        }

        if !ev.left_pressed {
            return WidgetEvent::None;
        }

        if inside {
            ui.set_focus(Some(self.id));
            let has_clear = !self.value.is_empty() && rect.w >= 72;
            if has_clear && Self::clear_btn_rect(rect).contains(ev.x, ev.y) {
                self.clear();
                ui.mark_dirty();
                return WidgetEvent::TextChanged;
            }

            let rel_x = (ev.x - rect.x - 8).max(0);
            let clicked_col = ((rel_x + UI_CHAR_W / 2) / UI_CHAR_W) as usize;
            self.cursor = (self.scroll_chars + clicked_col).min(self.value.len());
            self.ensure_caret_visible(Self::visible_chars(rect, has_clear));
            ui.mark_dirty();
            return WidgetEvent::Redraw;
        } else if ui.is_focused(self.id) {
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
        let vis = Self::visible_chars(rect, has_clear);

        match ch {
            '\x08' => {
                if self.cursor > 0 && self.cursor <= self.value.len() {
                    self.cursor -= 1;
                    self.value.remove(self.cursor);
                    self.ensure_caret_visible(vis);
                    return WidgetEvent::TextChanged;
                }
                WidgetEvent::None
            }
            KEY_DELETE => {
                if self.cursor < self.value.len() {
                    self.value.remove(self.cursor);
                    self.ensure_caret_visible(vis);
                    return WidgetEvent::TextChanged;
                }
                WidgetEvent::None
            }
            KEY_LEFT => {
                if self.cursor > 0 {
                    self.cursor -= 1;
                    self.ensure_caret_visible(vis);
                    return WidgetEvent::Redraw;
                }
                WidgetEvent::None
            }
            KEY_RIGHT => {
                if self.cursor < self.value.len() {
                    self.cursor += 1;
                    self.ensure_caret_visible(vis);
                    return WidgetEvent::Redraw;
                }
                WidgetEvent::None
            }
            KEY_HOME => {
                if self.cursor != 0 {
                    self.cursor = 0;
                    self.ensure_caret_visible(vis);
                    return WidgetEvent::Redraw;
                }
                WidgetEvent::None
            }
            KEY_END => {
                if self.cursor != self.value.len() {
                    self.cursor = self.value.len();
                    self.ensure_caret_visible(vis);
                    return WidgetEvent::Redraw;
                }
                WidgetEvent::None
            }
            '\n' => WidgetEvent::Submitted,
            '\x1b' => {
                ui.set_focus(None);
                WidgetEvent::Redraw
            }
            printable if (' '..='~').contains(&printable) => {
                if self.value.len() < self.max_len {
                    self.value.insert(self.cursor, printable);
                    self.cursor += 1;
                    self.ensure_caret_visible(vis);
                    return WidgetEvent::TextChanged;
                }
                WidgetEvent::None
            }
            _ => WidgetEvent::None,
        }
    }

    /// Renders the text field, placeholder or text slice, blinking caret, and optional clear button.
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

        let bg = if theme.is_light() {
            RgbColor::new(255, 255, 255)
        } else {
            theme.canvas
        };
        comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 5, bg, 238);

        let border = if focused {
            theme.accent
        } else if hovered {
            theme.border_active
        } else {
            theme.border_inactive
        };
        comp.stroke_rect(r.x, r.y, r.w, r.h, border);
        if focused && r.w > 4 && r.h > 4 {
            comp.stroke_rect(r.x + 1, r.y + 1, r.w - 2, r.h - 2, theme.border_active);
        }

        let has_clear = !self.value.is_empty() && r.w >= 72;
        let text_max_w = (r.w - 16 - if has_clear { 22 } else { 0 }).max(0);
        let ty = r.y + ((r.h - 16) / 2).max(2);

        if self.value.is_empty() {
            comp.draw_text_clipped(r.x + 8, ty, &self.placeholder, theme.text_muted, text_max_w);
        } else {
            let start = self.scroll_chars.min(self.value.len());
            let slice = &self.value[start..];
            if self.password_mode {
                let mut x = r.x + 8;
                let lim = r.x + 8 + text_max_w;
                for _ in slice.bytes() {
                    if x + UI_CHAR_W > lim {
                        break;
                    }
                    comp.draw_glyph_8x16(x, ty, '*', theme.text_primary);
                    x += UI_CHAR_W;
                }
            } else {
                comp.draw_text_clipped(r.x + 8, ty, slice, theme.text_primary, text_max_w);
            }
        }

        // Blinking 2px vertical caret (`~500 ms` cadence) when focused
        if focused && ((tick / 45) % 2 == 0) {
            let rel_col = self.cursor.saturating_sub(self.scroll_chars) as i32;
            let caret_x = r.x + 8 + rel_col * UI_CHAR_W;
            if caret_x >= r.x + 6 && caret_x <= r.x + 8 + text_max_w {
                comp.fill_rect(caret_x, r.y + 5, 2, (r.h - 10).max(12), theme.accent);
            }
        }

        // Inline clear button (`x`)
        if has_clear {
            let cb = offset_rect(Self::clear_btn_rect(rect), ox, oy);
            comp.fill_rounded_rect_alpha(cb.x, cb.y, cb.w, cb.h, 4, theme.surface_alt, 200);
            comp.draw_glyph_8x16(cb.x + 5, cb.y + 1, 'x', theme.text_muted);
        }
    }
}
