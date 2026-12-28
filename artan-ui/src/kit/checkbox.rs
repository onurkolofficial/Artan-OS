//! # Artan UI Unified Checkbox Component (`artan-ui/src/kit/checkbox.rs`)
//!
//! Labeled checkbox control (`CHECKBOX_HEIGHT = 44`, plus compact toolbar variant
//! [`draw_checkbox_compact`]) with rounded indicator box, crisp integer checkmark,
//! hover highlight, and disabled dimming.

use alloc::string::String;

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI checkbox row height (`44px`).
pub const CHECKBOX_HEIGHT: i32 = 44;

/// Renders a standard labeled Artan UI checkbox row (`44px` recommended).
pub fn draw_checkbox<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    label: &str,
    checked: bool,
    disabled: bool,
) {
    draw_checkbox_inner(painter, theme, ui, id, rect, label, checked, disabled, false);
}

/// Renders a compact inline Artan UI checkbox suitable for toolbars and find bars.
pub fn draw_checkbox_compact<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    label: &str,
    checked: bool,
    disabled: bool,
) {
    draw_checkbox_inner(painter, theme, ui, id, rect, label, checked, disabled, true);
}

#[allow(clippy::too_many_arguments)]
fn draw_checkbox_inner<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    label: &str,
    checked: bool,
    disabled: bool,
    compact: bool,
) {
    if rect.w <= 18 || rect.h <= 16 {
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
    } else if compact {
        if checked {
            theme.accent.with_alpha(if theme.is_light { 24 } else { 34 })
        } else {
            theme.surface_alt.with_alpha(if theme.is_light { 76 } else { 64 })
        }
    } else if theme.is_light {
        Color::rgb(255, 255, 255).with_alpha(86)
    } else {
        theme.surface_alt.with_alpha(58)
    };
    let radius = if compact { 8 } else { 10 };
    painter.fill_rounded_rect(rect, radius, row_bg);
    if hov || (compact && checked && !disabled) {
        painter.stroke_rounded_rect(
            rect,
            radius,
            if checked && !disabled {
                theme.accent.with_alpha(135)
            } else if theme.is_light {
                theme.border.with_alpha(86)
            } else {
                Color::rgba(255, 255, 255, 32)
            },
        );
    }

    let box_sz = if compact { 16 } else { 20 };
    let pad_x = if compact { 8 } else { 12 };
    let bx = rect.x + pad_x;
    let by = rect.y + (rect.h - box_sz) / 2;
    let box_r = Rect::new(bx, by, box_sz, box_sz);

    let box_fill = if disabled {
        theme.surface_alt.with_alpha(96)
    } else if checked {
        if hov {
            theme.accent.lighten(14)
        } else {
            theme.accent
        }
    } else if theme.is_light {
        Color::rgb(255, 255, 255).with_alpha(210)
    } else {
        theme.bg.with_alpha(150)
    };
    let box_border = if disabled {
        theme.border.with_alpha(70)
    } else if checked {
        theme.accent
    } else if hov {
        theme.accent.with_alpha(160)
    } else {
        theme.border.with_alpha(if theme.is_light { 160 } else { 115 })
    };
    painter.fill_rounded_rect(box_r, 5, box_fill);
    painter.stroke_rounded_rect(box_r, 5, box_border);

    if checked {
        let fg = if disabled {
            theme.text_muted
        } else {
            Color::rgb(255, 255, 255)
        };
        let cx = box_r.x + box_r.w / 2;
        let cy = box_r.y + box_r.h / 2;
        if compact {
            for k in 0..3 {
                painter.fill_rect(Rect::new(cx - 4 + k, cy + k, 2, 2), fg);
            }
            for k in 0..5 {
                painter.fill_rect(Rect::new(cx - 1 + k, cy + 2 - k, 2, 2), fg);
            }
        } else {
            for k in 0..4 {
                painter.fill_rect(Rect::new(cx - 5 + k, cy + k, 2, 2), fg);
            }
            for k in 0..7 {
                painter.fill_rect(Rect::new(cx - 2 + k, cy + 3 - k, 2, 2), fg);
            }
        }
    }

    let text_x = box_r.right() + if compact { 6 } else { 10 };
    let text_w = (rect.right() - text_x - pad_x).max(12);
    let fg = if disabled {
        theme.text_muted
    } else {
        theme.text_primary
    };
    painter.draw_text(text_x, rect.y + (rect.h - 16) / 2, label, fg, text_w);
}

/// Declarative Artan UI [`Checkbox`] widget wrapper.
#[derive(Debug, Clone)]
pub struct Checkbox {
    pub id: WidgetId,
    pub rect: Rect,
    pub label: String,
    pub checked: bool,
    pub disabled: bool,
}

impl Checkbox {
    pub fn new(id: WidgetId, rect: Rect, label: impl Into<String>, checked: bool) -> Self {
        Self {
            id,
            rect,
            label: label.into(),
            checked,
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
            self.checked = !self.checked;
            return true;
        }
        false
    }

    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, ui: &UiState) {
        draw_checkbox(
            painter,
            theme,
            ui,
            self.id,
            self.rect,
            &self.label,
            self.checked,
            self.disabled,
        );
    }
}
