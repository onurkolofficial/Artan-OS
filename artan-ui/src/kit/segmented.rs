//! # Artan UI Unified SegmentedControl Component (`artan-ui/src/kit/segmented.rs`)
//!
//! Compact multi-option segmented selector with frosted track, rounded active
//! thumb, hover/press states, and immediate-mode click dispatch.

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI segmented control height (`34px`).
pub const SEGMENTED_HEIGHT: i32 = 34;

const TRACK_PAD: i32 = 3;
const ITEM_GAP: i32 = 2;

/// Declarative Artan UI segmented control anchored at a contiguous `WidgetId` range.
#[derive(Debug, Clone, Copy)]
pub struct SegmentedControl {
    pub id_base: WidgetId,
    pub count: usize,
}

impl SegmentedControl {
    pub const fn new(id_base: WidgetId, count: usize) -> Self {
        Self { id_base, count }
    }

    /// Computes the clickable pill rect for option `index` within `container`.
    pub fn item_rect(container: Rect, count: usize, index: usize) -> Rect {
        let n = count.max(1) as i32;
        let inner = Rect::new(
            container.x + TRACK_PAD,
            container.y + TRACK_PAD,
            (container.w - TRACK_PAD * 2).max(1),
            (container.h - TRACK_PAD * 2).max(1),
        );
        let total_gap = ITEM_GAP * (n - 1);
        let base_w = ((inner.w - total_gap).max(n)) / n;
        let extra = ((inner.w - total_gap).max(n)) % n;
        let idx = index.min(count.saturating_sub(1)) as i32;
        let mut x = inner.x;
        for i in 0..idx {
            let w = base_w + if i < extra { 1 } else { 0 };
            x += w + ITEM_GAP;
        }
        let w = base_w + if idx < extra { 1 } else { 0 };
        Rect::new(x, inner.y, w.max(1), inner.h)
    }

    /// Evaluates pointer input over all segment pills, returning the clicked index.
    pub fn interact(&self, ui: &mut UiState, container: Rect, ev: PointerEvent) -> Option<usize> {
        if self.count == 0 {
            return None;
        }
        let mut clicked = None;
        for i in 0..self.count {
            let id = self.id_base + i as WidgetId;
            let r = Self::item_rect(container, self.count, i);
            if ui.interact(id, r, ev) {
                clicked = Some(i);
            }
        }
        clicked
    }

    /// Renders the segmented track and option pills.
    pub fn draw<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        ui: &UiState,
        container: Rect,
        labels: &[&str],
        selected: Option<usize>,
    ) {
        draw_segmented_control(
            painter,
            theme,
            ui,
            self.id_base,
            container,
            labels,
            selected,
        );
    }
}

/// Renders a segmented selector track with `labels.len().max(1)` options.
#[allow(clippy::too_many_arguments)]
pub fn draw_segmented_control<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id_base: WidgetId,
    container: Rect,
    labels: &[&str],
    selected: Option<usize>,
) {
    if container.w <= 12 || container.h <= 12 || labels.is_empty() {
        return;
    }
    let track = if theme.is_light {
        theme.surface.with_alpha(156)
    } else {
        theme.bg.with_alpha(118)
    };
    painter.fill_rounded_rect(container, 10, track);
    painter.stroke_rounded_rect(
        container,
        10,
        if theme.is_light {
            theme.border.with_alpha(76)
        } else {
            Color::rgba(255, 255, 255, 22)
        },
    );

    let count = labels.len();
    for (i, label) in labels.iter().enumerate() {
        let id = id_base + i as WidgetId;
        let r = SegmentedControl::item_rect(container, count, i);
        let is_sel = selected == Some(i);
        let hovered = ui.is_hovered(id);
        let pressed = ui.is_active(id);

        if is_sel {
            let fill = if pressed {
                theme.accent.darken(20)
            } else if hovered {
                theme.accent.lighten(if theme.is_light { 0 } else { 18 })
            } else {
                theme.accent
            };
            painter.fill_rounded_rect(r, 8, fill.with_alpha(if theme.is_light { 236 } else { 228 }));
            let fg = if theme.is_light {
                Color::rgb(255, 255, 255)
            } else {
                Color::rgb(8, 16, 28)
            };
            painter.draw_text_centered(r, label, fg, 1);
        } else {
            if pressed {
                painter.fill_rounded_rect(
                    r,
                    8,
                    theme.surface_alt.with_alpha(if theme.is_light { 176 } else { 148 }),
                );
            } else if hovered {
                painter.fill_rounded_rect(
                    r,
                    8,
                    if theme.is_light {
                        Color::rgb(255, 255, 255).with_alpha(164)
                    } else {
                        theme.surface_alt.lighten(8).with_alpha(108)
                    },
                );
            }
            let fg = if hovered {
                theme.text_primary
            } else {
                theme.text_primary.mix(theme.text_muted, 74)
            };
            painter.draw_text_centered(r, label, fg, 1);
        }
    }
}
