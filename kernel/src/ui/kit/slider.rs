//! # Artan UI Slider Widget (`kernel/src/ui/kit/slider.rs`)
//!
//! Interactive horizontal range slider (`min..=max`, configurable `step`) with:
//! - Click-anywhere-on-track and smooth continuous mouse drag capture,
//! - `Left` / `Right` / `Home` / `End` keyboard stepping when focused,
//! - Optional caption & formatted right-aligned value pill (e.g. `"6 px"` or `"100%"`),
//! - Recessed track, active accent fill, and rounded thumb knob with hover/drag glow.

use alloc::format;

use crate::drivers::keyboard::{KEY_END, KEY_HOME, KEY_LEFT, KEY_RIGHT};
use crate::framebuffer::RgbColor;
use crate::ui::compositor::{Compositor, UI_CHAR_W};
use crate::ui::kit::{blend_rgb, offset_rect, UiContext, WidgetEvent, WidgetId};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

/// Interactive horizontal range slider widget.
#[derive(Debug, Clone, Copy)]
pub struct Slider<'a> {
    pub id: WidgetId,
    pub rect: Rect,
    pub label: &'a str,
    pub unit: &'a str,
    pub min: i32,
    pub max: i32,
    pub step: i32,
    pub value: i32,
}

impl<'a> Slider<'a> {
    /// Creates a slider over `[min, max]` with step `step` and current `value`.
    #[inline]
    pub const fn new(
        id: WidgetId,
        rect: Rect,
        label: &'a str,
        min: i32,
        max: i32,
        value: i32,
    ) -> Self {
        Self {
            id,
            rect,
            label,
            unit: "",
            min,
            max,
            step: 1,
            value,
        }
    }

    /// Sets the step increment (clamped to `>= 1`).
    #[inline]
    pub const fn with_step(mut self, step: i32) -> Self {
        self.step = if step > 0 { step } else { 1 };
        self
    }

    /// Sets an optional display unit suffix (e.g. `"px"`, `"%"`).
    #[inline]
    pub const fn with_unit(mut self, unit: &'a str) -> Self {
        self.unit = unit;
        self
    }

    fn track_rect(&self) -> Rect {
        let track_y = if self.label.is_empty() {
            self.rect.y + (self.rect.h - 6).max(0) / 2
        } else {
            self.rect.y + 24
        };
        Rect::new(self.rect.x + 8, track_y, (self.rect.w - 16).max(16), 6)
    }

    fn hit_rect(&self) -> Rect {
        let tr = self.track_rect();
        Rect::new(self.rect.x, tr.y - 8, self.rect.w, 22)
    }

    fn snap_value(&self, raw: i32) -> i32 {
        let clamped = raw.clamp(self.min, self.max);
        let step = self.step.max(1);
        let offset = clamped - self.min;
        let snapped = ((offset + step / 2) / step) * step;
        (self.min + snapped).clamp(self.min, self.max)
    }

    fn value_from_x(&self, mx: i32) -> i32 {
        let tr = self.track_rect();
        let span = (self.max - self.min).max(1);
        let rel = (mx - tr.x).clamp(0, tr.w);
        let raw = self.min + ((rel as i64 * span as i64 + (tr.w as i64 / 2)) / tr.w.max(1) as i64) as i32;
        self.snap_value(raw)
    }

    /// Processes hover, track click, and continuous pointer drag while left button is held.
    pub fn handle_mouse(&self, ui: &mut UiContext, ev: AppMouseEvent) -> WidgetEvent {
        let inside = self.hit_rect().contains(ev.x, ev.y);
        if inside {
            ui.note_hover(self.id);
        }

        if ev.left_pressed && inside {
            ui.pressed = Some(self.id);
            ui.set_focus(Some(self.id));
            ui.mark_dirty();
            let nv = self.value_from_x(ev.x);
            if nv != self.value {
                return WidgetEvent::ValueChanged(nv);
            }
            return WidgetEvent::Redraw;
        }

        if ui.is_pressed(self.id) {
            if ev.left_held {
                let nv = self.value_from_x(ev.x);
                if nv != self.value {
                    ui.mark_dirty();
                    return WidgetEvent::ValueChanged(nv);
                }
            }
            if ev.left_released {
                ui.pressed = None;
                ui.mark_dirty();
                return WidgetEvent::Redraw;
            }
        }

        WidgetEvent::None
    }

    /// Handles `Left` / `Right` / `Home` / `End` keyboard stepping when focused.
    pub fn handle_key(&self, ui: &UiContext, ch: char) -> WidgetEvent {
        if !ui.is_focused(self.id) {
            return WidgetEvent::None;
        }
        let step = self.step.max(1);
        let next = match ch {
            KEY_LEFT | '-' => (self.value - step).clamp(self.min, self.max),
            KEY_RIGHT | '+' | '=' => (self.value + step).clamp(self.min, self.max),
            KEY_HOME => self.min,
            KEY_END => self.max,
            _ => return WidgetEvent::None,
        };
        if next != self.value {
            WidgetEvent::ValueChanged(next)
        } else {
            WidgetEvent::None
        }
    }

    /// Renders the slider header, value badge, recessed track, active fill, and thumb knob.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, ui: &UiContext, ox: i32, oy: i32) {
        let r = offset_rect(self.rect, ox, oy);
        if r.w <= 16 || r.h <= 12 {
            return;
        }

        let hovered = ui.is_hovered(self.id);
        let dragging = ui.is_pressed(self.id);
        let focused = ui.is_focused(self.id);

        if !self.label.is_empty() {
            let val_txt = if self.unit.is_empty() {
                format!("{}", self.value)
            } else {
                format!("{} {}", self.value, self.unit)
            };
            let vw = (val_txt.len() as i32) * UI_CHAR_W + 10;
            comp.draw_text_clipped(r.x, r.y, self.label, theme.text_primary, (r.w - vw - 6).max(0));

            let pill_x = r.right() - vw;
            comp.fill_rounded_rect_alpha(
                pill_x,
                r.y,
                vw,
                18,
                4,
                if dragging || focused {
                    theme.accent
                } else {
                    theme.surface_alt
                },
                220,
            );
            comp.draw_text_clipped(
                pill_x + 5,
                r.y + 1,
                &val_txt,
                if dragging || focused {
                    RgbColor::new(255, 255, 255)
                } else {
                    theme.text_primary
                },
                vw - 8,
            );
        }

        let tr = offset_rect(self.track_rect(), ox, oy);
        let span = (self.max - self.min).max(1);
        let frac_px = (((self.value.clamp(self.min, self.max) - self.min) as i64 * tr.w as i64)
            / span as i64) as i32;

        // Track background
        comp.fill_rounded_rect_alpha(tr.x, tr.y, tr.w, tr.h, 3, theme.surface_alt, 224);
        comp.stroke_rect(tr.x, tr.y, tr.w, tr.h, theme.border_inactive);

        // Active filled portion
        if frac_px > 0 {
            comp.fill_rounded_rect_alpha(tr.x, tr.y, frac_px.max(4), tr.h, 3, theme.accent, 240);
        }

        // Circular thumb knob (`14x14`, expanding to `16x16` while dragging/hovering)
        let knob_sz = if dragging { 16 } else { 14 };
        let kx = tr.x + frac_px - knob_sz / 2;
        let ky = tr.y + (tr.h - knob_sz) / 2;

        if dragging || hovered || focused {
            comp.fill_rounded_rect_alpha(
                kx - 2,
                ky - 2,
                knob_sz + 4,
                knob_sz + 4,
                (knob_sz + 4) / 2,
                theme.accent,
                92,
            );
        }

        let knob_fill = if dragging {
            blend_rgb(theme.accent, RgbColor::new(255, 255, 255), 140)
        } else {
            RgbColor::new(255, 255, 255)
        };
        comp.fill_rounded_rect_alpha(kx, ky, knob_sz, knob_sz, knob_sz / 2, knob_fill, 255);
        comp.stroke_rect(kx, ky, knob_sz, knob_sz, theme.accent);
    }
}
