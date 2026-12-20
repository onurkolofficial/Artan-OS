//! # Artan UI Unified Segmented TabBar Component (`artan-ui/src/kit/tabbar.rs`)
//!
//! Shared segmented tab strip (`TAB_BAR_HEIGHT = 44`) with frosted pill track,
//! elevated active tab indicator, smooth hover illumination, and both declarative
//! ([`TabBar`]) and immediate-mode ([`draw_tab_bar`] / [`interact_tab_bar`]) APIs.

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI segmented [`TabBar`] height (`44px`, aligned with titlebars, switches, and list rows).
pub const TAB_BAR_HEIGHT: i32 = 44;

/// Computes the rectangle for tab index `idx` out of `count` equal segments inside `bar`.
#[inline]
pub fn tab_item_rect(bar: Rect, count: usize, idx: usize) -> Rect {
    let c = (count as i32).max(1);
    let gap = 4;
    let w = (bar.w - gap * (c - 1)).max(c) / c;
    let x = bar.x + (idx as i32) * (w + gap);
    let rw = if idx + 1 == count { bar.right() - x } else { w };
    Rect::new(x, bar.y, rw.max(12), bar.h)
}

/// Evaluates pointer clicks and hover across all tabs in `bar`.
pub fn interact_tab_bar(
    base_id: WidgetId,
    bar: Rect,
    labels: &[&str],
    ui: &mut UiState,
    ev: PointerEvent,
) -> Option<usize> {
    let mut picked = None;
    for idx in 0..labels.len() {
        let r = tab_item_rect(bar, labels.len(), idx);
        if ui.interact(base_id + idx as WidgetId, r, ev) {
            picked = Some(idx);
        }
    }
    picked
}

/// Renders a segmented Artan UI [`TabBar`] track and tab pills inside `bar`.
pub fn draw_tab_bar<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    base_id: WidgetId,
    bar: Rect,
    labels: &[&str],
    active_idx: usize,
) {
    if bar.w <= 8 || bar.h <= 8 || labels.is_empty() {
        return;
    }
    let track_r = (bar.h / 3).clamp(10, 12);
    painter.fill_rounded_rect(
        bar,
        track_r,
        theme.bg.with_alpha(if theme.is_light { 118 } else { 132 }),
    );
    painter.stroke_rounded_rect(
        bar,
        track_r,
        if theme.is_light {
            theme.border.with_alpha(72)
        } else {
            Color::rgba(255, 255, 255, 22)
        },
    );

    let pad = if bar.h >= 38 { 4 } else { 3 };
    let inner = bar.inset(pad, pad);
    let pill_r = (track_r - 3).max(6);

    for (idx, lbl) in labels.iter().enumerate() {
        let r = tab_item_rect(inner, labels.len(), idx);
        let id = base_id + idx as WidgetId;
        let hov = ui.is_hovered(id);
        if idx == active_idx {
            let bg = if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(232)
            } else {
                theme.surface_alt.lighten(10).with_alpha(214)
            };
            painter.fill_rounded_rect(r, pill_r, bg);
            painter.stroke_rounded_rect(
                r,
                pill_r,
                if theme.is_light {
                    theme.border.with_alpha(86)
                } else {
                    Color::rgba(255, 255, 255, 34)
                },
            );
            // Subtle bottom accent indicator pill centered inside active tab
            let ind_w = (r.w / 3).clamp(24, 56);
            let ind_x = r.x + (r.w - ind_w) / 2;
            painter.fill_rounded_rect(
                Rect::new(ind_x, r.bottom() - 3, ind_w, 2),
                1,
                theme.accent,
            );
            painter.draw_text_centered(r, lbl, theme.text_primary, 1);
        } else {
            if hov {
                painter.fill_rounded_rect(
                    r,
                    pill_r,
                    if theme.is_light {
                        Color::rgb(255, 255, 255).with_alpha(118)
                    } else {
                        theme.surface_alt.with_alpha(115)
                    },
                );
            }
            painter.draw_text_centered(
                r,
                lbl,
                if hov { theme.text_primary } else { theme.text_muted },
                1,
            );
        }
    }
}

/// Declarative Artan UI segmented [`TabBar`] component (`TAB_BAR_HEIGHT = 44`).
#[derive(Debug, Clone, Copy)]
pub struct TabBar<'a> {
    pub base_id: WidgetId,
    pub rect: Rect,
    pub labels: &'a [&'a str],
    pub active_idx: usize,
}

impl<'a> TabBar<'a> {
    #[inline]
    pub const fn new(
        base_id: WidgetId,
        rect: Rect,
        labels: &'a [&'a str],
        active_idx: usize,
    ) -> Self {
        Self {
            base_id,
            rect,
            labels,
            active_idx,
        }
    }

    #[inline]
    pub fn interact(&self, ui: &mut UiState, ev: PointerEvent) -> Option<usize> {
        interact_tab_bar(self.base_id, self.rect, self.labels, ui, ev)
    }

    #[inline]
    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, ui: &UiState) {
        draw_tab_bar(
            painter,
            theme,
            ui,
            self.base_id,
            self.rect,
            self.labels,
            self.active_idx,
        );
    }
}
