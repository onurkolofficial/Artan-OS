//! # Artan UI Unified Horizontal Slider Component (`artan-ui/src/kit/slider.rs`)
//!
//! Pure-integer draggable range slider with translucent track, accent fill,
//! live hover ring around the circular thumb, and optional value suffix label.

use alloc::format;

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard horizontal slider hit-target height (`32px`).
pub const SLIDER_HEIGHT: i32 = 32;

/// Declarative Artan UI horizontal range slider.
#[derive(Debug, Clone, Copy)]
pub struct Slider<'a> {
    pub id: WidgetId,
    pub rect: Rect,
    pub value: i32,
    pub min: i32,
    pub max: i32,
    pub suffix: &'a str,
}

impl<'a> Slider<'a> {
    pub const fn new(id: WidgetId, rect: Rect, value: i32, min: i32, max: i32) -> Self {
        Self {
            id,
            rect,
            value,
            min,
            max,
            suffix: "",
        }
    }

    pub const fn suffix(mut self, suffix: &'a str) -> Self {
        self.suffix = suffix;
        self
    }

    fn track_rect(&self) -> Rect {
        let label_reserve = if self.suffix.is_empty() { 0 } else { 52 };
        let w = (self.rect.w - label_reserve).max(40);
        Rect::new(self.rect.x, self.rect.y, w, self.rect.h)
    }

    fn value_at(&self, mx: i32) -> i32 {
        let tr = self.track_rect();
        let pad = 8;
        let span = (tr.w - pad * 2).max(1);
        let t = (mx - (tr.x + pad)).clamp(0, span) as i64;
        let range = (self.max - self.min).max(1) as i64;
        (self.min as i64 + (t * range + (span as i64 / 2)) / span as i64) as i32
    }

    /// Processes pointer events; returns `Some(new_value)` whenever the slider value changes.
    pub fn interact(&self, ui: &mut UiState, ev: PointerEvent) -> Option<i32> {
        let tr = self.track_rect();
        let hit = tr.inset(-4, -2);
        let (mx, my) = ev.coords();
        let inside = hit.contains(mx, my);

        match ev {
            PointerEvent::Down { button: 1, .. } if inside => {
                ui.active = Some(self.id);
                ui.hovered = Some(self.id);
                let next = self.value_at(mx);
                if next != self.value {
                    return Some(next);
                }
                Some(self.value)
            }
            PointerEvent::Move { .. } => {
                if inside {
                    ui.hovered = Some(self.id);
                }
                if ui.is_active(self.id) {
                    let next = self.value_at(mx);
                    if next != self.value {
                        return Some(next);
                    }
                }
                None
            }
            PointerEvent::Up { .. } => {
                if ui.is_active(self.id) {
                    ui.active = None;
                    let next = self.value_at(mx);
                    if next != self.value {
                        return Some(next);
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, ui: &UiState) {
        draw_slider(painter, theme, ui, self.id, self.rect, self.value, self.min, self.max, self.suffix);
    }
}

/// Renders a translucent horizontal slider with accent fill, white thumb, and optional value readout.
#[allow(clippy::too_many_arguments)]
pub fn draw_slider<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    value: i32,
    min: i32,
    max: i32,
    suffix: &str,
) {
    let label_reserve = if suffix.is_empty() { 0 } else { 52 };
    let tw = (rect.w - label_reserve).max(40);
    let pad = 8;
    let span = (tw - pad * 2).max(1);
    let range = (max - min).max(1) as i64;
    let clamped = value.clamp(min, max);
    let knob_x = rect.x + pad + (((clamped - min) as i64 * span as i64) / range) as i32;
    let cy = rect.y + rect.h / 2;

    let bar = Rect::new(rect.x + pad, cy - 3, span, 6);
    painter.fill_rounded_rect(
        bar,
        3,
        if theme.is_light {
            Color::rgba(15, 23, 42, 42)
        } else {
            Color::rgba(255, 255, 255, 34)
        },
    );

    let fill_w = (knob_x - bar.x).clamp(0, bar.w);
    if fill_w > 0 {
        painter.fill_rounded_rect(Rect::new(bar.x, bar.y, fill_w, 6), 3, theme.accent);
    }

    let hov = ui.is_hovered(id);
    let act = ui.is_active(id);
    if act || hov {
        painter.fill_circle(
            knob_x,
            cy,
            if act { 12 } else { 10 },
            theme.accent.with_alpha(if act { 76 } else { 48 }),
        );
    }
    painter.fill_circle(knob_x, cy, 7, Color::rgb(255, 255, 255));
    painter.stroke_circle(knob_x, cy, 7, theme.accent.with_alpha(200));

    if !suffix.is_empty() {
        let lbl = format!("{}{}", clamped, suffix);
        painter.draw_text_right(
            Rect::new(rect.x + tw, rect.y, label_reserve, rect.h),
            &lbl,
            theme.text_muted,
            1,
            2,
        );
    }
}
