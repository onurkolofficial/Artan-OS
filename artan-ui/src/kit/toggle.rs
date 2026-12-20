//! # Artan UI Unified Toggle Switch Component (`artan-ui/src/kit/toggle.rs`)
//!
//! Labeled boolean switch row (`TOGGLE_HEIGHT = 44`) with frosted row surface,
//! hover highlight, and tactile rounded switch track + thumb, exposing both
//! immediate-mode ([`draw_toggle`]) and declarative ([`ToggleSwitch`]) APIs.

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI labeled toggle switch height (`44px`).
pub const TOGGLE_HEIGHT: i32 = 44;

/// Renders a labeled Artan UI toggle switch (`checked = true/false`).
pub fn draw_toggle<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    label: &str,
    checked: bool,
) {
    if rect.w <= 20 || rect.h <= 16 {
        return;
    }
    let hov = ui.is_hovered(id);
    let row_bg = if hov {
        if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(158)
        } else {
            theme.surface_alt.lighten(10).with_alpha(122)
        }
    } else if theme.is_light {
        Color::rgb(255, 255, 255).with_alpha(86)
    } else {
        theme.surface_alt.with_alpha(58)
    };
    painter.fill_rounded_rect(rect, 10, row_bg);
    if hov {
        painter.stroke_rounded_rect(
            rect,
            10,
            if theme.is_light {
                theme.border.with_alpha(78)
            } else {
                Color::rgba(255, 255, 255, 28)
            },
        );
    }

    let (pill_w, pill_h, knob_d) = if rect.h >= 38 { (46, 26, 20) } else { (42, 22, 16) };
    let pad_x = 12;

    painter.draw_text(
        rect.x + pad_x,
        rect.y + (rect.h - 16) / 2,
        label,
        theme.text_primary,
        (rect.w - pill_w - pad_x * 2 - 8).max(16),
    );

    let pill = Rect::new(
        rect.right() - pill_w - pad_x,
        rect.y + (rect.h - pill_h) / 2,
        pill_w,
        pill_h,
    );
    let track_bg = if checked {
        if hov {
            theme.accent.lighten(14)
        } else {
            theme.accent
        }
    } else if hov {
        theme.surface_alt.lighten(if theme.is_light { 0 } else { 22 })
    } else if theme.is_light {
        theme.border.with_alpha(210)
    } else {
        theme.surface_alt.lighten(8)
    };
    painter.fill_rounded_rect(pill, pill_h / 2, track_bg);

    let inset = (pill_h - knob_d) / 2;
    let knob_x = if checked {
        pill.right() - knob_d - inset
    } else {
        pill.x + inset
    };
    let knob = Rect::new(knob_x, pill.y + inset, knob_d, knob_d);
    painter.fill_rounded_rect(knob, knob_d / 2, Color::rgb(248, 250, 252));
}

/// Declarative Artan UI [`ToggleSwitch`] component (`TOGGLE_HEIGHT = 44`).
#[derive(Debug, Clone, Copy)]
pub struct ToggleSwitch<'a> {
    pub id: WidgetId,
    pub rect: Rect,
    pub label: &'a str,
    pub checked: bool,
}

impl<'a> ToggleSwitch<'a> {
    #[inline]
    pub const fn new(id: WidgetId, rect: Rect, label: &'a str, checked: bool) -> Self {
        Self {
            id,
            rect,
            label,
            checked,
        }
    }

    #[inline]
    pub fn interact(&self, ui: &mut UiState, ev: PointerEvent) -> bool {
        ui.interact(self.id, self.rect, ev)
    }

    #[inline]
    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, ui: &UiState) {
        draw_toggle(painter, theme, ui, self.id, self.rect, self.label, self.checked);
    }
}
