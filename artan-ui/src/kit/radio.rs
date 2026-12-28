//! # Artan UI Unified RadioButton Component (`artan-ui/src/kit/radio.rs`)
//!
//! Labeled single-choice radio option control (`RADIO_HEIGHT = 44`) with circular
//! indicator ring, accent center dot, hover highlight, and disabled state.

use alloc::string::String;

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI radio button row height (`44px`).
pub const RADIO_HEIGHT: i32 = 44;

/// Renders a labeled Artan UI radio button row (`selected = true/false`).
#[allow(clippy::too_many_arguments)]
pub fn draw_radio<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    label: &str,
    selected: bool,
    disabled: bool,
) {
    if rect.w <= 20 || rect.h <= 16 {
        return;
    }
    let hov = !disabled && ui.is_hovered(id);
    let row_bg = if disabled {
        theme.surface_alt.with_alpha(if theme.is_light { 42 } else { 32 })
    } else if hov {
        if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(158)
        } else {
            theme.surface_alt.lighten(10).with_alpha(122)
        }
    } else if selected {
        theme.accent.with_alpha(if theme.is_light { 18 } else { 26 })
    } else if theme.is_light {
        Color::rgb(255, 255, 255).with_alpha(86)
    } else {
        theme.surface_alt.with_alpha(58)
    };
    painter.fill_rounded_rect(rect, 10, row_bg);
    if hov || (selected && !disabled) {
        painter.stroke_rounded_rect(
            rect,
            10,
            if selected && !disabled {
                theme.accent.with_alpha(110)
            } else if theme.is_light {
                theme.border.with_alpha(78)
            } else {
                Color::rgba(255, 255, 255, 28)
            },
        );
    }

    let pad_x = 12;
    let rad = 9;
    let cx = rect.x + pad_x + rad;
    let cy = rect.y + rect.h / 2;

    let inner_bg = if theme.is_light {
        Color::rgb(255, 255, 255).with_alpha(215)
    } else {
        theme.bg.with_alpha(150)
    };
    let ring_col = if disabled {
        theme.border.with_alpha(70)
    } else if selected {
        theme.accent
    } else if hov {
        theme.accent.with_alpha(165)
    } else {
        theme.border.with_alpha(if theme.is_light { 165 } else { 115 })
    };
    painter.fill_circle(cx, cy, rad, inner_bg);
    painter.stroke_circle(cx, cy, rad, ring_col);
    if selected {
        let dot_col = if disabled {
            theme.text_muted
        } else if hov {
            theme.accent.lighten(14)
        } else {
            theme.accent
        };
        painter.fill_circle(cx, cy, 4, dot_col);
    }

    let text_x = cx + rad + 10;
    let text_w = (rect.right() - text_x - pad_x).max(16);
    let fg = if disabled {
        theme.text_muted
    } else {
        theme.text_primary
    };
    painter.draw_text(text_x, rect.y + (rect.h - 16) / 2, label, fg, text_w);
}

/// Declarative Artan UI [`RadioButton`] widget wrapper.
#[derive(Debug, Clone)]
pub struct RadioButton {
    pub id: WidgetId,
    pub rect: Rect,
    pub label: String,
    pub selected: bool,
    pub disabled: bool,
}

impl RadioButton {
    pub fn new(id: WidgetId, rect: Rect, label: impl Into<String>, selected: bool) -> Self {
        Self {
            id,
            rect,
            label: label.into(),
            selected,
            disabled: false,
        }
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn interact(&mut self, ui: &mut UiState, ev: PointerEvent) -> bool {
        if self.disabled {
            return false;
        }
        if ui.interact(self.id, self.rect, ev) {
            self.selected = true;
            return true;
        }
        false
    }

    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, ui: &UiState) {
        draw_radio(
            painter,
            theme,
            ui,
            self.id,
            self.rect,
            &self.label,
            self.selected,
            self.disabled,
        );
    }
}
