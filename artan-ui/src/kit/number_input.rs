//! # Artan UI Unified Numeric Input Component (`artan-ui/src/kit/number_input.rs`)
//!
//! Frosted-glass numeric stepper and direct-entry `<input type="number">` widget
//! shared across Ring 0 kernel surfaces and Ring 3 `.artapp` applications.
//! Supports `-` / `+` stepper buttons, direct keyboard digit entry (`0-9`, `-`,
//! `Backspace`, `Enter`, `Esc`, `Up`/`Down`), blur commit with `[min, max]` clamping,
//! optional unit suffix (e.g. `"px"`), and mouse-wheel stepping.

use alloc::format;
use alloc::string::String;

use crate::color::{Color, Rect, Theme};
use crate::keys;
use crate::painter::UiPainter;
use crate::runtime::measure_text;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI numeric input height (`34px`).
pub const NUMBER_INPUT_HEIGHT: i32 = 34;

/// Frosted numeric `<input type="number">` + `-` / `+` stepper control.
#[derive(Debug, Clone)]
pub struct NumberInput {
    pub value: i32,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub suffix: String,
    pub focused: bool,
    pub buf: String,
}

impl NumberInput {
    /// Creates a new `NumberInput` clamped to `[min, max]` with `step = 1`.
    pub fn new(value: i32, min: i32, max: i32) -> Self {
        let lo = min.min(max);
        let hi = min.max(max);
        let clamped = value.clamp(lo, hi);
        Self {
            value: clamped,
            min: lo,
            max: hi,
            step: 1,
            suffix: String::new(),
            focused: false,
            buf: format!("{}", clamped),
        }
    }

    pub fn with_step(mut self, step: i32) -> Self {
        self.step = step.max(1);
        self
    }

    pub fn with_suffix(mut self, suffix: &str) -> Self {
        self.suffix = String::from(suffix);
        self
    }

    /// Updates the current value, clamping to `[min, max]` and syncing the text buffer.
    pub fn set_value(&mut self, v: i32) {
        self.value = v.clamp(self.min, self.max);
        self.buf = format!("{}", self.value);
    }

    /// Parses and clamps `self.buf` into `self.value`, clearing focus.
    /// Returns `true` if `self.value` changed.
    pub fn commit(&mut self) -> bool {
        let old = self.value;
        if let Ok(parsed) = self.buf.trim().parse::<i32>() {
            self.value = parsed.clamp(self.min, self.max);
        }
        self.buf = format!("{}", self.value);
        self.focused = false;
        self.value != old
    }

    /// Steps the numeric value by `delta` (committing any typed buffer first) and clamps `[min, max]`.
    pub fn step_by(&mut self, delta: i32) -> bool {
        let old = self.value;
        if self.focused {
            if let Ok(parsed) = self.buf.trim().parse::<i32>() {
                self.value = parsed.clamp(self.min, self.max);
            }
        }
        self.value = self.value.saturating_add(delta).clamp(self.min, self.max);
        self.buf = format!("{}", self.value);
        self.focused = false;
        self.value != old
    }

    fn step_while_focused(&mut self, delta: i32) -> bool {
        let old = self.value;
        if let Ok(parsed) = self.buf.trim().parse::<i32>() {
            self.value = parsed.clamp(self.min, self.max);
        }
        self.value = self.value.saturating_add(delta).clamp(self.min, self.max);
        self.buf = format!("{}", self.value);
        self.value != old
    }

    #[inline]
    pub fn minus_rect(rect: Rect) -> Rect {
        let btn_w = 28.min((rect.w / 4).max(18));
        Rect::new(rect.x + 3, rect.y + 3, btn_w, (rect.h - 6).max(12))
    }

    #[inline]
    pub fn plus_rect(rect: Rect) -> Rect {
        let btn_w = 28.min((rect.w / 4).max(18));
        Rect::new(rect.right() - btn_w - 3, rect.y + 3, btn_w, (rect.h - 6).max(12))
    }

    #[inline]
    pub fn field_rect(rect: Rect) -> Rect {
        let m = Self::minus_rect(rect);
        let p = Self::plus_rect(rect);
        let x = m.right() + 2;
        Rect::new(x, rect.y + 2, (p.x - x - 2).max(16), (rect.h - 4).max(12))
    }

    #[inline]
    pub fn is_over_field(&self, rect: Rect, mx: i32, my: i32) -> bool {
        Self::field_rect(rect).contains(mx, my)
    }

    /// Evaluates pointer input using 3 contiguous IDs (`id_base`, `id_base + 1`, `id_base + 2`).
    ///
    /// Returns `(dirty, Option<new_value>)`.
    pub fn interact(
        &mut self,
        ui: &mut UiState,
        id_base: WidgetId,
        rect: Rect,
        ev: PointerEvent,
    ) -> (bool, Option<i32>) {
        if rect.w <= 24 || rect.h <= 14 {
            return (false, None);
        }
        let m_r = Self::minus_rect(rect);
        let p_r = Self::plus_rect(rect);
        let f_r = Self::field_rect(rect);

        let minus_clicked = ui.interact(id_base + 1, m_r, ev);
        let plus_clicked = ui.interact(id_base + 2, p_r, ev);
        let _ = ui.interact(id_base, f_r, ev);

        if minus_clicked {
            let changed = self.step_by(-self.step);
            return (true, if changed { Some(self.value) } else { None });
        }
        if plus_clicked {
            let changed = self.step_by(self.step);
            return (true, if changed { Some(self.value) } else { None });
        }

        if let PointerEvent::Down { x, y, button: 1 } = ev {
            if f_r.contains(x, y) {
                if !self.focused {
                    self.focused = true;
                    self.buf = format!("{}", self.value);
                    return (true, None);
                }
            } else if self.focused && !rect.contains(x, y) {
                let changed = self.commit();
                return (true, if changed { Some(self.value) } else { None });
            }
        }

        (false, None)
    }

    /// Handles keyboard input while `self.focused` is true.
    ///
    /// Returns `(consumed_or_dirty, Option<new_value>)`.
    pub fn handle_key(&mut self, ch: char) -> (bool, Option<i32>) {
        if !self.focused {
            return (false, None);
        }
        match ch {
            keys::ENTER | '\r' => {
                let changed = self.commit();
                (true, if changed { Some(self.value) } else { None })
            }
            keys::ESC => {
                self.focused = false;
                self.buf = format!("{}", self.value);
                (true, None)
            }
            keys::UP => {
                let changed = self.step_while_focused(self.step);
                (true, if changed { Some(self.value) } else { None })
            }
            keys::DOWN => {
                let changed = self.step_while_focused(-self.step);
                (true, if changed { Some(self.value) } else { None })
            }
            keys::BACKSPACE => {
                self.buf.pop();
                (true, None)
            }
            '0'..='9' => {
                if self.buf.len() < 7 {
                    self.buf.push(ch);
                }
                (true, None)
            }
            '-' if self.min < 0 && self.buf.is_empty() => {
                self.buf.push('-');
                (true, None)
            }
            _ => (true, None),
        }
    }

    /// Steps the numeric value on mouse wheel when cursor hovers `rect`.
    /// (`delta_y < 0` scrolls up -> increments; `delta_y > 0` scrolls down -> decrements).
    pub fn scroll_wheel(&mut self, rect: Rect, mx: i32, my: i32, delta_y: i32) -> Option<i32> {
        if !rect.contains(mx, my) || delta_y == 0 {
            return None;
        }
        let delta = if delta_y < 0 { self.step } else { -self.step };
        if self.step_by(delta) {
            Some(self.value)
        } else {
            None
        }
    }

    /// Renders the frosted numeric input track, `-` / `+` stepper pills, value/buffer, and caret.
    pub fn draw<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        ui: &UiState,
        id_base: WidgetId,
        rect: Rect,
    ) {
        if rect.w <= 24 || rect.h <= 14 {
            return;
        }
        let m_r = Self::minus_rect(rect);
        let p_r = Self::plus_rect(rect);
        let f_r = Self::field_rect(rect);

        let track_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(if self.focused { 215 } else { 166 })
        } else {
            theme.bg.with_alpha(if self.focused { 168 } else { 128 })
        };
        let track_rim = if self.focused {
            theme.accent
        } else if ui.is_hovered(id_base) {
            theme.accent.with_alpha(130)
        } else if theme.is_light {
            theme.border.with_alpha(86)
        } else {
            Color::rgba(255, 255, 255, 28)
        };
        painter.fill_rounded_rect(rect, 10, track_bg);
        painter.stroke_rounded_rect(rect, 10, track_rim);

        // Minus stepper button (`id_base + 1`)
        let can_dec = self.value > self.min;
        let m_hov = can_dec && ui.is_hovered(id_base + 1);
        let m_act = can_dec && ui.is_active(id_base + 1);
        let m_bg = if m_act {
            theme.accent.with_alpha(64)
        } else if m_hov {
            theme.accent.with_alpha(38)
        } else if theme.is_light {
            Color::rgba(0, 0, 0, 10)
        } else {
            Color::rgba(255, 255, 255, 14)
        };
        painter.fill_rounded_rect(m_r, 7, m_bg);
        let m_fg = if !can_dec {
            theme.text_muted.with_alpha(96)
        } else if m_hov || m_act {
            theme.accent
        } else {
            theme.text_primary
        };
        let mcx = m_r.x + m_r.w / 2;
        let mcy = m_r.y + m_r.h / 2;
        painter.fill_rect(Rect::new(mcx - 4, mcy - 1, 8, 2), m_fg);

        // Plus stepper button (`id_base + 2`)
        let can_inc = self.value < self.max;
        let p_hov = can_inc && ui.is_hovered(id_base + 2);
        let p_act = can_inc && ui.is_active(id_base + 2);
        let p_bg = if p_act {
            theme.accent.with_alpha(64)
        } else if p_hov {
            theme.accent.with_alpha(38)
        } else if theme.is_light {
            Color::rgba(0, 0, 0, 10)
        } else {
            Color::rgba(255, 255, 255, 14)
        };
        painter.fill_rounded_rect(p_r, 7, p_bg);
        let p_fg = if !can_inc {
            theme.text_muted.with_alpha(96)
        } else if p_hov || p_act {
            theme.accent
        } else {
            theme.text_primary
        };
        let pcx = p_r.x + p_r.w / 2;
        let pcy = p_r.y + p_r.h / 2;
        painter.fill_rect(Rect::new(pcx - 4, pcy - 1, 8, 2), p_fg);
        painter.fill_rect(Rect::new(pcx - 1, pcy - 4, 2, 8), p_fg);

        // Center editable value + caret
        if self.focused {
            let tw = measure_text(&self.buf, 1).min((f_r.w - 8).max(0));
            let tx = f_r.x + ((f_r.w - tw - 2) / 2).max(2);
            let ty = f_r.y + (f_r.h - 16) / 2;
            if !self.buf.is_empty() {
                painter.draw_text(tx, ty, &self.buf, theme.text_primary, (f_r.w - 6).max(8));
            }
            let cx = (tx + tw + 1).min(f_r.right() - 4);
            painter.fill_rect(Rect::new(cx, f_r.y + 5, 2, (f_r.h - 10).max(12)), theme.accent);
        } else {
            let label = if self.suffix.is_empty() {
                format!("{}", self.value)
            } else {
                format!("{}{}", self.value, self.suffix)
            };
            painter.draw_text_centered(f_r, &label, theme.text_primary, 1);
        }
    }
}
