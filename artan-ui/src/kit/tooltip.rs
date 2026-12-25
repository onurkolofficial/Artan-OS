//! # Artan UI Unified Floating Tooltip Component (`artan-ui/src/kit/tooltip.rs`)
//!
//! Frosted-glass delayed hover tooltip shared across Ring 0 overlays and Ring 3 `.artapp`
//! applications:
//! - Automatic viewport clamping & smart `Auto` placement (below anchor, flipping above near bottom edge)
//! - Pure-integer pixel pointer caret facing the anchor widget
//! - Optional right-aligned keyboard shortcut hint (e.g. `F5`, `Ctrl+T`)
//! - Smooth millisecond-driven reveal delay (`TOOLTIP_DELAY_MS`) and opacity ramp with zero idle redraws.

use alloc::string::String;

use crate::animation::modulate_alpha;
use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;
use crate::runtime::measure_text;
use crate::state::WidgetId;

/// Default hover delay in milliseconds before a [`Tooltip`] fades in.
pub const TOOLTIP_DELAY_MS: u64 = 420;

/// Standard corner radius for Artan UI tooltips (`8px`).
pub const TOOLTIP_RADIUS: i32 = 8;

/// Standard horizontal padding inside a tooltip pill (`10px`).
pub const TOOLTIP_PAD_X: i32 = 10;

/// Standard vertical padding inside a tooltip pill (`6px`).
pub const TOOLTIP_PAD_Y: i32 = 6;

const TOOLTIP_FADE_MS: u64 = 110;
const TOOLTIP_GAP: i32 = 6;
const TOOLTIP_HEIGHT: i32 = 28;

/// Preferred placement of a [`Tooltip`] relative to its anchor rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TooltipPlacement {
    /// Prefer placing below the anchor; flip above automatically if near the bottom edge.
    #[default]
    Auto,
    Top,
    Bottom,
    Left,
    Right,
}

/// Computes the clamped screen rectangle and resolved placement for a tooltip pill.
pub fn compute_tooltip_rect(
    anchor: Rect,
    text: &str,
    shortcut: Option<&str>,
    placement: TooltipPlacement,
    bounds: Rect,
) -> (Rect, TooltipPlacement) {
    let text_w = measure_text(text, 1);
    let sc_clean = shortcut.map(str::trim).filter(|s| !s.is_empty());
    let sc_w = sc_clean.map(|s| measure_text(s, 1) + 12).unwrap_or(0);
    let max_w = (bounds.w - 16).max(64);
    let pill_w = (TOOLTIP_PAD_X * 2 + text_w + sc_w).clamp(36, max_w);
    let pill_h = TOOLTIP_HEIGHT;

    let resolved = match placement {
        TooltipPlacement::Auto => {
            if anchor.bottom() + TOOLTIP_GAP + pill_h <= bounds.bottom() - 4 {
                TooltipPlacement::Bottom
            } else {
                TooltipPlacement::Top
            }
        }
        other => other,
    };

    let (raw_x, raw_y) = match resolved {
        TooltipPlacement::Top => (
            anchor.x + (anchor.w - pill_w) / 2,
            anchor.y - TOOLTIP_GAP - pill_h,
        ),
        TooltipPlacement::Bottom | TooltipPlacement::Auto => (
            anchor.x + (anchor.w - pill_w) / 2,
            anchor.bottom() + TOOLTIP_GAP,
        ),
        TooltipPlacement::Left => (
            anchor.x - TOOLTIP_GAP - pill_w,
            anchor.y + (anchor.h - pill_h) / 2,
        ),
        TooltipPlacement::Right => (
            anchor.right() + TOOLTIP_GAP,
            anchor.y + (anchor.h - pill_h) / 2,
        ),
    };

    let safe = bounds.inset(4, 4);
    let px = raw_x.clamp(safe.x, (safe.right() - pill_w).max(safe.x));
    let py = raw_y.clamp(safe.y, (safe.bottom() - pill_h).max(safe.y));
    (Rect::new(px, py, pill_w, pill_h), resolved)
}

/// Stateless renderer for a single Artan UI frosted-glass tooltip pill.
#[allow(clippy::too_many_arguments)]
pub fn draw_tooltip<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    anchor: Rect,
    text: &str,
    shortcut: Option<&str>,
    placement: TooltipPlacement,
    bounds: Rect,
    alpha: u8,
) {
    if alpha <= 4 || text.is_empty() || bounds.w <= 20 || bounds.h <= 20 {
        return;
    }

    let sc_clean = shortcut.map(str::trim).filter(|s| !s.is_empty());
    let sc_w = sc_clean.map(|s| measure_text(s, 1) + 12).unwrap_or(0);
    let (pill, resolved) = compute_tooltip_rect(anchor, text, shortcut, placement, bounds);

    let bg_base = if theme.is_light {
        Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(246)
    } else {
        theme.surface_alt.mix(theme.surface, 128).with_alpha(242)
    };
    let border_base = if theme.is_light {
        theme.border.with_alpha(175)
    } else {
        Color::rgba(255, 255, 255, 48)
    };

    painter.draw_soft_shadow(
        pill,
        TOOLTIP_RADIUS,
        6,
        modulate_alpha(theme.shadow_focused, alpha),
    );
    painter.draw_glass_rect(
        pill,
        TOOLTIP_RADIUS,
        bg_base,
        border_base,
        alpha,
        theme.is_light,
    );

    // Crisp 5x3 pure-integer pointer caret facing the anchor for Top/Bottom placement
    let caret_col = bg_base.scale_alpha(alpha);
    let caret_x = (anchor.x + anchor.w / 2).clamp(pill.x + 10, (pill.right() - 10).max(pill.x + 10));
    match resolved {
        TooltipPlacement::Bottom | TooltipPlacement::Auto => {
            for row in 0..3 {
                let half = row;
                painter.fill_rect(
                    Rect::new(caret_x - half, pill.y - 3 + row, half * 2 + 1, 1),
                    caret_col,
                );
            }
        }
        TooltipPlacement::Top => {
            for row in 0..3 {
                let half = 2 - row;
                painter.fill_rect(
                    Rect::new(caret_x - half, pill.bottom() + row, half * 2 + 1, 1),
                    caret_col,
                );
            }
        }
        _ => {}
    }

    if alpha >= 40 {
        let fg = theme.text_primary.with_alpha(alpha);
        let text_y = pill.y + (pill.h - 14) / 2;
        let max_label_w = (pill.w - TOOLTIP_PAD_X * 2 - sc_w).max(16);
        painter.draw_text_px(pill.x + TOOLTIP_PAD_X, text_y, text, fg, 13, max_label_w);

        if let Some(sc) = sc_clean {
            let sc_col = theme.text_muted.with_alpha(modulate_alpha(220, alpha));
            painter.draw_text_right(pill, sc, sc_col, 1, TOOLTIP_PAD_X);
        }
    }
}

/// Stateful delayed-hover tooltip controller for Artan UI applications & overlays.
#[derive(Debug, Clone)]
pub struct Tooltip {
    pub delay_ms: u64,
    pub placement: TooltipPlacement,
    target_id: Option<WidgetId>,
    anchor: Rect,
    text: String,
    shortcut: String,
    hover_since_ms: u64,
    visible: bool,
    alpha: u8,
}

impl Default for Tooltip {
    fn default() -> Self {
        Self::new()
    }
}

impl Tooltip {
    pub const fn new() -> Self {
        Self {
            delay_ms: TOOLTIP_DELAY_MS,
            placement: TooltipPlacement::Auto,
            target_id: None,
            anchor: Rect::new(0, 0, 0, 0),
            text: String::new(),
            shortcut: String::new(),
            hover_since_ms: 0,
            visible: false,
            alpha: 0,
        }
    }

    pub const fn with_delay_ms(mut self, delay_ms: u64) -> Self {
        self.delay_ms = delay_ms;
        self
    }

    pub const fn with_placement(mut self, placement: TooltipPlacement) -> Self {
        self.placement = placement;
        self
    }

    /// Immediately hides any active or pending tooltip. Returns `true` if a repaint is needed.
    pub fn clear(&mut self) -> bool {
        let was_vis = self.visible && self.alpha > 0;
        self.target_id = None;
        self.visible = false;
        self.alpha = 0;
        was_vis
    }

    /// Registers the currently hovered target widget. Resets the reveal timer only when `id` changes.
    /// Returns `true` if hiding a previously visible tooltip requires a repaint.
    pub fn set_hover(
        &mut self,
        id: WidgetId,
        anchor: Rect,
        text: &str,
        shortcut: Option<&str>,
        now_ms: u64,
    ) -> bool {
        if self.target_id == Some(id) {
            self.anchor = anchor;
            return false;
        }
        let was_vis = self.visible && self.alpha > 0;
        self.target_id = Some(id);
        self.anchor = anchor;
        self.text.clear();
        self.text.push_str(text);
        self.shortcut.clear();
        if let Some(sc) = shortcut {
            self.shortcut.push_str(sc);
        }
        self.hover_since_ms = now_ms;
        self.visible = false;
        self.alpha = 0;
        was_vis
    }

    /// Advances the hover reveal delay & fade-in animation. Call from `onTick`; returns `true` only when alpha changes.
    pub fn update(&mut self, now_ms: u64) -> bool {
        if self.target_id.is_none() || self.text.is_empty() {
            return false;
        }
        let reveal_at = self.hover_since_ms.saturating_add(self.delay_ms);
        if now_ms < reveal_at {
            return false;
        }
        let elapsed = now_ms.saturating_sub(reveal_at);
        let next_alpha = if elapsed >= TOOLTIP_FADE_MS {
            255u8
        } else {
            ((elapsed * 255) / TOOLTIP_FADE_MS).min(255) as u8
        };
        let changed = !self.visible || next_alpha != self.alpha;
        self.visible = true;
        self.alpha = next_alpha;
        changed
    }

    #[inline]
    pub const fn is_visible(&self) -> bool {
        self.visible && self.alpha > 0
    }

    /// Returns the screen bounding box of the currently visible tooltip pill (for Layer-Shell subrect blitting).
    pub fn bounds_rect(&self, bounds: Rect) -> Option<Rect> {
        if !self.is_visible() || self.text.is_empty() {
            return None;
        }
        let sc = if self.shortcut.is_empty() {
            None
        } else {
            Some(self.shortcut.as_str())
        };
        let (pill, _) = compute_tooltip_rect(self.anchor, &self.text, sc, self.placement, bounds);
        Some(pill)
    }

    /// Renders the tooltip on top of the active surface when visible.
    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, bounds: Rect) {
        if !self.is_visible() || self.text.is_empty() {
            return;
        }
        let sc = if self.shortcut.is_empty() {
            None
        } else {
            Some(self.shortcut.as_str())
        };
        draw_tooltip(
            painter,
            theme,
            self.anchor,
            &self.text,
            sc,
            self.placement,
            bounds,
            self.alpha,
        );
    }
}
