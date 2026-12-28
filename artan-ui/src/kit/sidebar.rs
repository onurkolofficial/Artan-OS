//! # Artan UI Unified Sidebar Navigation Component (`artan-ui/src/kit/sidebar.rs`)
//!
//! Frosted-glass navigation rail supporting two first-class visual styles shared across
//! Ring 0 kernel overlays and Ring 3 `.artapp` applications:
//! - [`SidebarStyle::Card`]: Inset rounded glass card with left-edge accent bar indicator (System Settings style).
//! - [`SidebarStyle::Docked`]: Flush edge-to-edge translucent rail with right hairline divider, rounded pill selection,
//!   optional drop-target highlight ring, and pinned footer separator (System Monitor & File Manager style).

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_outline_icon, IconId};
use crate::kit::scrollview::ScrollState;
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI card sidebar width (`232px`).
pub const SIDEBAR_WIDTH: i32 = 232;

/// Standard sidebar navigation item height (`34px`).
pub const SIDEBAR_ITEM_HEIGHT: i32 = 34;

/// Standard sidebar section heading height (`27px`).
pub const SIDEBAR_SECTION_HEIGHT: i32 = 27;

/// Visual presentation style of an Artan UI [`Sidebar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarStyle {
    /// Inset rounded frosted-glass card with left vertical accent bar on active items.
    #[default]
    Card,
    /// Flush edge-to-edge rail separated by a right vertical divider with rounded pill selection.
    Docked,
}

/// Renders the sidebar container surface using [`SidebarStyle::Card`] (legacy convenience wrapper).
pub fn draw_sidebar_panel<P: UiPainter>(painter: &mut P, theme: &Theme, rect: Rect) {
    draw_sidebar_panel_styled(painter, theme, rect, SidebarStyle::Card);
}

/// Renders the sidebar container surface in the chosen [`SidebarStyle`].
pub fn draw_sidebar_panel_styled<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    style: SidebarStyle,
) {
    if rect.w <= 0 || rect.h <= 0 {
        return;
    }
    match style {
        SidebarStyle::Card => {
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
        SidebarStyle::Docked => {
            let bg = if theme.is_light {
                Color::rgb(245, 248, 253).with_alpha(132)
            } else {
                theme.bg.mix(theme.surface, 36).with_alpha(96)
            };
            let sep = if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 24)
            };
            painter.fill_rect(rect, bg);
            painter.fill_rect(Rect::new(rect.right() - 1, rect.y, 1, rect.h), sep);
        }
    }
}

/// Renders a single sidebar navigation item using [`SidebarStyle::Card`].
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
    draw_sidebar_item_styled(
        painter,
        theme,
        ui,
        id,
        rect,
        label,
        icon,
        active,
        false,
        SidebarStyle::Card,
    );
}

/// Renders a single sidebar navigation item in [`SidebarStyle::Card`] or [`SidebarStyle::Docked`],
/// with optional drag-and-drop `drop_target` highlight ring.
#[allow(clippy::too_many_arguments)]
pub fn draw_sidebar_item_styled<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    label: &str,
    icon: IconId,
    active: bool,
    drop_target: bool,
    style: SidebarStyle,
) {
    if rect.w <= 12 || rect.h <= 12 {
        return;
    }
    let hovered = ui.is_hovered(id);
    let pressed = ui.is_active(id);

    match style {
        SidebarStyle::Card => {
            if drop_target {
                painter.fill_rounded_rect(rect, 10, theme.accent.with_alpha(72));
                painter.stroke_rounded_rect(rect, 10, theme.accent.with_alpha(220));
            } else if active {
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

            let icon_y = rect.y + (rect.h - 16) / 2;
            let icon_col = if active || drop_target {
                theme.accent
            } else if hovered {
                theme.text_primary
            } else {
                theme.text_primary.mix(theme.text_muted, 84)
            };
            draw_outline_icon(painter, icon, rect.x + 13, icon_y, 16, icon_col, 255);
            let fg = if active || hovered || drop_target {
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
        SidebarStyle::Docked => {
            if drop_target {
                painter.fill_rounded_rect(rect, 9, theme.accent.with_alpha(82));
                painter.stroke_rounded_rect(rect, 9, theme.accent.with_alpha(230));
            } else if active {
                painter.fill_rounded_rect(
                    rect,
                    9,
                    theme.accent.with_alpha(if theme.is_light { 44 } else { 60 }),
                );
                painter.stroke_rounded_rect(rect, 9, theme.accent.with_alpha(145));
            } else if pressed {
                painter.fill_rounded_rect(
                    rect,
                    9,
                    if theme.is_light {
                        Color::rgba(0, 0, 0, 22)
                    } else {
                        Color::rgba(255, 255, 255, 28)
                    },
                );
            } else if hovered {
                painter.fill_rounded_rect(
                    rect,
                    9,
                    if theme.is_light {
                        Color::rgba(0, 0, 0, 12)
                    } else {
                        Color::rgba(255, 255, 255, 18)
                    },
                );
            }

            let icon_y = rect.y + (rect.h - 16) / 2;
            let icon_col = if active || drop_target {
                theme.accent
            } else if hovered {
                theme.text_primary
            } else {
                theme.text_primary.mix(theme.text_muted, 84)
            };
            draw_outline_icon(painter, icon, rect.x + 11, icon_y, 16, icon_col, 255);
            let fg = if active || drop_target || hovered {
                theme.text_primary
            } else {
                theme.text_primary.mix(theme.text_muted, 36)
            };
            painter.draw_text_px(
                rect.x + 35,
                rect.y + (rect.h - 14) / 2,
                label,
                fg,
                14,
                (rect.w - 43).max(12),
            );
        }
    }
}

/// Renders an uppercase sidebar section heading using [`SidebarStyle::Card`].
pub fn draw_sidebar_section<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    label: &str,
) {
    draw_sidebar_section_styled(painter, theme, rect, label, SidebarStyle::Card);
}

/// Renders an uppercase sidebar section heading in the chosen [`SidebarStyle`].
pub fn draw_sidebar_section_styled<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    label: &str,
    style: SidebarStyle,
) {
    if rect.w <= 8 {
        return;
    }
    match style {
        SidebarStyle::Card => {
            painter.draw_text(
                rect.x + 12,
                rect.y + (rect.h - 16) / 2,
                label,
                theme.text_muted,
                (rect.w - 20).max(12),
            );
        }
        SidebarStyle::Docked => {
            painter.draw_text_px(
                rect.x + 14,
                rect.y + (rect.h - 12) / 2,
                label,
                theme.text_muted,
                12,
                (rect.w - 22).max(12),
            );
        }
    }
}

/// Renders a subtle horizontal separator line above a pinned sidebar footer item.
pub fn draw_sidebar_footer_divider<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    sidebar_rect: Rect,
    y: i32,
) {
    if sidebar_rect.w <= 24 {
        return;
    }
    let col = if theme.is_light {
        theme.border.with_alpha(64)
    } else {
        Color::rgba(255, 255, 255, 22)
    };
    painter.fill_rect(Rect::new(sidebar_rect.x + 12, y, sidebar_rect.w - 24, 1), col);
}

/// Reusable stateful sidebar rail bundling style, panel rendering, item helpers, and scroll state.
#[derive(Debug, Clone, Default)]
pub struct Sidebar {
    pub width: i32,
    pub style: SidebarStyle,
    pub scroll: ScrollState,
}

impl Sidebar {
    pub const fn new(width: i32) -> Self {
        Self {
            width,
            style: SidebarStyle::Card,
            scroll: ScrollState::new(),
        }
    }

    pub const fn with_style(mut self, style: SidebarStyle) -> Self {
        self.style = style;
        self
    }

    #[inline]
    pub fn draw_panel<P: UiPainter>(&self, painter: &mut P, theme: &Theme, rect: Rect) {
        draw_sidebar_panel_styled(painter, theme, rect, self.style);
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
        draw_sidebar_item_styled(painter, theme, ui, id, rect, label, icon, active, false, self.style);
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn draw_item_drop<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        ui: &UiState,
        id: WidgetId,
        rect: Rect,
        label: &str,
        icon: IconId,
        active: bool,
        drop_target: bool,
    ) {
        draw_sidebar_item_styled(
            painter,
            theme,
            ui,
            id,
            rect,
            label,
            icon,
            active,
            drop_target,
            self.style,
        );
    }

    #[inline]
    pub fn draw_section<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        rect: Rect,
        label: &str,
    ) {
        draw_sidebar_section_styled(painter, theme, rect, label, self.style);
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
