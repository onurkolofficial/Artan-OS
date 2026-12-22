//! # Artan UI Unified Sidebar Navigation Component (`artan-ui/src/kit/sidebar.rs`)
//!
//! Frosted-glass navigation rail with section headers, selectable icon rows,
//! and vertical wheel/thumb scrolling shared by Settings-style apps across
//! Ring 0 kernel overlays and Ring 3 `.artapp` processes.

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_icon, IconId};
use crate::kit::scrollview::ScrollState;
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI sidebar width (`232px`).
pub const SIDEBAR_WIDTH: i32 = 232;

/// Standard sidebar navigation item height (`34px`).
pub const SIDEBAR_ITEM_HEIGHT: i32 = 34;

/// Standard sidebar section heading height (`27px`).
pub const SIDEBAR_SECTION_HEIGHT: i32 = 27;

/// Renders the frosted-glass sidebar panel surface.
pub fn draw_sidebar_panel<P: UiPainter>(painter: &mut P, theme: &Theme, rect: Rect) {
    if rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let bg = if theme.is_light {
        Color::rgb(255, 255, 255)
            .mix(theme.surface, 46)
            .with_alpha(142)
    } else {
        theme.surface_alt.mix(theme.surface, 132).with_alpha(92)
    };
    let rim = if theme.is_light {
        theme.border.with_alpha(72)
    } else {
        Color::rgba(255, 255, 255, 24)
    };
    painter.fill_rounded_rect(rect, 14, bg);
    painter.stroke_rounded_rect(rect, 14, rim);
}

/// Renders a single sidebar navigation item with icon, label, active accent, and hover/press states.
#[allow(clippy::too_many_arguments)]
pub fn draw_sidebar_item<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    label: &str,
    icon: IconId,
    active: bool,
) {
    if rect.w <= 12 || rect.h <= 12 {
        return;
    }
    let hovered = ui.is_hovered(id);
    let pressed = ui.is_active(id);
    if active {
        let fill = if pressed {
            theme.accent.with_alpha(if theme.is_light { 58 } else { 52 })
        } else if hovered {
            theme.accent.with_alpha(if theme.is_light { 48 } else { 42 })
        } else {
            theme.accent.with_alpha(if theme.is_light { 36 } else { 30 })
        };
        painter.fill_rounded_rect(rect, 10, fill);
        painter.stroke_rounded_rect(rect, 10, theme.accent.with_alpha(84));
        painter.fill_rounded_rect(
            Rect::new(rect.x + 4, rect.y + (rect.h - 16) / 2, 3, 16),
            1,
            theme.accent,
        );
    } else if pressed {
        painter.fill_rounded_rect(
            rect,
            10,
            theme.surface_alt.with_alpha(if theme.is_light { 162 } else { 128 }),
        );
    } else if hovered {
        painter.fill_rounded_rect(
            rect,
            10,
            if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(154)
            } else {
                theme.surface_alt.lighten(8).with_alpha(92)
            },
        );
    }

    let icon_xy = rect.y + (rect.h - 16) / 2;
    draw_icon(painter, theme, icon, rect.x + 13, icon_xy, 16, if active { 255 } else { 210 });
    let fg = if active {
        theme.text_primary
    } else if hovered {
        theme.text_primary
    } else {
        theme.text_primary.mix(theme.text_muted, 64)
    };
    painter.draw_text(
        rect.x + 37,
        rect.y + (rect.h - 16) / 2,
        label,
        fg,
        (rect.w - 46).max(12),
    );
}

/// Renders an uppercase sidebar section heading.
pub fn draw_sidebar_section<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    label: &str,
) {
    if rect.w <= 8 {
        return;
    }
    painter.draw_text(
        rect.x + 12,
        rect.y + (rect.h - 16) / 2,
        label,
        theme.text_muted,
        (rect.w - 20).max(12),
    );
}

/// Reusable stateful sidebar rail bundling panel rendering, item helpers, and scroll state.
#[derive(Debug, Clone, Default)]
pub struct Sidebar {
    pub width: i32,
    pub scroll: ScrollState,
}

impl Sidebar {
    pub const fn new(width: i32) -> Self {
        Self {
            width,
            scroll: ScrollState::new(),
        }
    }

    #[inline]
    pub fn draw_panel<P: UiPainter>(&self, painter: &mut P, theme: &Theme, rect: Rect) {
        draw_sidebar_panel(painter, theme, rect);
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn draw_item<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        ui: &UiState,
        id: WidgetId,
        rect: Rect,
        label: &str,
        icon: IconId,
        active: bool,
    ) {
        draw_sidebar_item(painter, theme, ui, id, rect, label, icon, active);
    }

    #[inline]
    pub fn draw_section<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        rect: Rect,
        label: &str,
    ) {
        draw_sidebar_section(painter, theme, rect, label);
    }

    #[inline]
    pub fn interact_item(
        &self,
        ui: &mut UiState,
        id: WidgetId,
        rect: Rect,
        ev: PointerEvent,
    ) -> bool {
        ui.interact(id, rect, ev)
    }

    #[inline]
    pub fn interact_scrollbar(&mut self, track: Rect, ev: PointerEvent) -> bool {
        self.scroll.interact_scrollbar(track, ev)
    }
}
