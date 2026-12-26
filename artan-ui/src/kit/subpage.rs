//! # Artan UI Unified SubPage Navigation Component (`artan-ui/src/kit/subpage.rs`)
//!
//! Standardized sub-screen header, layout calculator, and clickable drill-down row
//! shared across Ring 0 overlays and Ring 3 `.artapp` applications:
//! - Optional `hide_sidebar` preference so a sub-page can either expand cleanly across the
//!   entire window width or sit beside the navigation sidebar.
//! - Optional right-aligned sidebar visibility toggle pill directly in the sub-page header.
//! - Crisp pure-integer pixel chevrons (`<` / `>`) with zero missing-glyph dependencies.

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_outline_icon, IconId};
use crate::kit::option_row::draw_option_row;
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard vertical height reserved for a [`SubPage`] header inside its content container.
pub const SUBPAGE_HEADER_HEIGHT: i32 = 76;

/// Interaction result returned by [`SubPage::interact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubPageAction {
    None,
    Back,
    ToggleSidebar,
}

/// Draws a crisp pure-integer left (`left = true`) or right (`left = false`) chevron centered at `(cx, cy)`.
pub fn draw_pixel_chevron<P: UiPainter>(
    painter: &mut P,
    cx: i32,
    cy: i32,
    left: bool,
    color: Color,
) {
    for step in 0..=4 {
        let dx = if left { step - 2 } else { 2 - step };
        painter.fill_rect(Rect::new(cx + dx, cy - step, 2, 2), color);
        if step > 0 {
            painter.fill_rect(Rect::new(cx + dx, cy + step, 2, 2), color);
        }
    }
}

/// Declarative SubPage header & layout helper supporting configurable sidebar hiding.
#[derive(Debug, Clone, Copy)]
pub struct SubPage<'a> {
    pub back_id: WidgetId,
    pub title: &'a str,
    pub breadcrumb: Option<&'a str>,
    pub icon: Option<IconId>,
    pub accent: Option<Color>,
    /// When `true`, the sub-page requests hiding the parent sidebar and expanding full-width.
    pub hide_sidebar: bool,
    /// Optional widget ID for an inline sidebar show/hide preference pill in the sub-page header.
    pub sidebar_toggle_id: Option<WidgetId>,
    /// Optional label for the inline sidebar toggle pill.
    pub sidebar_toggle_label: Option<&'a str>,
}

impl<'a> SubPage<'a> {
    pub const fn new(back_id: WidgetId, title: &'a str) -> Self {
        Self {
            back_id,
            title,
            breadcrumb: None,
            icon: None,
            accent: None,
            hide_sidebar: false,
            sidebar_toggle_id: None,
            sidebar_toggle_label: None,
        }
    }

    pub const fn breadcrumb(mut self, breadcrumb: &'a str) -> Self {
        self.breadcrumb = Some(breadcrumb);
        self
    }

    pub const fn icon(mut self, icon: IconId) -> Self {
        self.icon = Some(icon);
        self
    }

    pub const fn accent(mut self, accent: Color) -> Self {
        self.accent = Some(accent);
        self
    }

    /// Configures whether this sub-page hides the sidebar and expands across `body_bounds`.
    pub const fn hide_sidebar(mut self, hide: bool) -> Self {
        self.hide_sidebar = hide;
        self
    }

    /// Adds a compact right-aligned toggle button in the sub-page header to switch sidebar visibility live.
    pub const fn sidebar_toggle(mut self, id: WidgetId, label: &'a str) -> Self {
        self.sidebar_toggle_id = Some(id);
        self.sidebar_toggle_label = Some(label);
        self
    }

    /// Computes the sub-page content bounds relative to `body_bounds` and `sidebar_rect`.
    /// When `hide_sidebar` is `true`, expands seamlessly across the full `body_bounds`.
    pub fn content_rect(
        body_bounds: Rect,
        sidebar_rect: Rect,
        hide_sidebar: bool,
        pad: i32,
    ) -> Rect {
        if hide_sidebar || sidebar_rect.w <= 0 {
            Rect::new(
                body_bounds.x + pad,
                body_bounds.y,
                (body_bounds.w - pad * 2).max(180),
                body_bounds.h.max(120),
            )
        } else {
            let x = sidebar_rect.right() + pad;
            Rect::new(
                x,
                body_bounds.y,
                (body_bounds.right() - pad - x).max(180),
                body_bounds.h.max(120),
            )
        }
    }

    /// Computes the scrollable content viewport below the sub-page header inside `content`.
    pub fn viewport_rect(content: Rect) -> Rect {
        Rect::new(
            content.x + 14,
            content.y + SUBPAGE_HEADER_HEIGHT + 2,
            (content.w - 28).max(120),
            (content.h - SUBPAGE_HEADER_HEIGHT - 16).max(60),
        )
    }

    /// Hit rectangle of the rounded Back button inside `content`.
    pub fn back_button_rect(content: Rect) -> Rect {
        Rect::new(content.x + 16, content.y + 18, 36, 36)
    }

    /// Hit rectangle of the optional sidebar visibility toggle pill inside `content`.
    pub fn sidebar_toggle_rect(content: Rect, label: &str) -> Rect {
        let est_w = ((label.chars().count() as i32) * 7 + 34).clamp(96, 176);
        Rect::new(content.right() - 16 - est_w, content.y + 21, est_w, 30)
    }

    /// Processes pointer events for the Back button and optional Sidebar Toggle pill.
    pub fn interact(&self, ui: &mut UiState, content: Rect, ev: PointerEvent) -> SubPageAction {
        let back_r = Self::back_button_rect(content);
        if ui.interact(self.back_id, back_r, ev) {
            return SubPageAction::Back;
        }
        if let (Some(tid), Some(lbl)) = (self.sidebar_toggle_id, self.sidebar_toggle_label) {
            let tr = Self::sidebar_toggle_rect(content, lbl);
            if ui.interact(tid, tr, ev) {
                return SubPageAction::ToggleSidebar;
            }
        }
        SubPageAction::None
    }

    /// Renders the sub-page header (Back button, icon tile, title, breadcrumb, and optional sidebar toggle).
    pub fn draw_header<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        ui: &UiState,
        content: Rect,
    ) {
        let back_r = Self::back_button_rect(content);
        let bhov = ui.is_hovered(self.back_id);
        let back_bg = if bhov {
            theme.accent.with_alpha(52)
        } else if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(164)
        } else {
            Color::rgba(255, 255, 255, 24)
        };
        let back_rim = if bhov {
            theme.accent.with_alpha(132)
        } else {
            theme.border.with_alpha(64)
        };
        painter.fill_rounded_rect(back_r, 10, back_bg);
        painter.stroke_rounded_rect(back_r, 10, back_rim);
        draw_pixel_chevron(
            painter,
            back_r.x + back_r.w / 2,
            back_r.y + back_r.h / 2,
            true,
            if bhov { theme.accent } else { theme.text_primary },
        );

        let mut text_x = back_r.right() + 12;
        if let Some(icon) = self.icon {
            let accent = self.accent.unwrap_or(theme.accent);
            let tile = Rect::new(text_x, content.y + 16, 44, 44);
            painter.fill_rounded_rect(tile, 12, accent.with_alpha(44));
            painter.stroke_rounded_rect(tile, 12, accent.with_alpha(92));
            let icon_col = if theme.is_light {
                accent.darken(16)
            } else {
                accent.lighten(24)
            };
            draw_outline_icon(painter, icon, tile.x + 12, tile.y + 12, 20, icon_col, 255);
            text_x = tile.right() + 14;
        }

        let mut right_edge = content.right() - 18;
        if let (Some(tid), Some(lbl)) = (self.sidebar_toggle_id, self.sidebar_toggle_label) {
            let tr = Self::sidebar_toggle_rect(content, lbl);
            let thov = ui.is_hovered(tid);
            let tbg = if thov {
                theme.accent.with_alpha(48)
            } else if !self.hide_sidebar {
                theme.accent.with_alpha(28)
            } else if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(150)
            } else {
                Color::rgba(255, 255, 255, 20)
            };
            let trim = if thov || !self.hide_sidebar {
                theme.accent.with_alpha(120)
            } else {
                theme.border.with_alpha(68)
            };
            painter.fill_rounded_rect(tr, 9, tbg);
            painter.stroke_rounded_rect(tr, 9, trim);
            // Compact mini sidebar glyph on left of toggle pill
            let gx = tr.x + 9;
            let gy = tr.y + 9;
            let gcol = if thov || !self.hide_sidebar {
                theme.accent
            } else {
                theme.text_muted
            };
            painter.stroke_rounded_rect(Rect::new(gx, gy, 13, 12), 2, gcol);
            painter.fill_rect(Rect::new(gx + 4, gy + 1, 1, 10), gcol);
            if !self.hide_sidebar {
                painter.fill_rect(Rect::new(gx + 1, gy + 1, 3, 10), gcol.with_alpha(140));
            }
            painter.draw_text_px(
                gx + 18,
                tr.y + 8,
                lbl,
                if thov { theme.accent } else { theme.text_primary },
                13,
                (tr.w - 24).max(24),
            );
            right_edge = (tr.x - 12).max(text_x + 40);
        }

        let max_w = (right_edge - text_x).max(60);
        painter.draw_text_scaled(text_x, content.y + 13, self.title, theme.text_primary, 2, max_w);
        if let Some(crumb) = self.breadcrumb {
            painter.draw_text(text_x, content.y + 48, crumb, theme.text_muted, max_w);
        }
    }
}

/// Renders a reusable drill-down navigation row opening a [`SubPage`] (icon, title, description, pill badge, `>` chevron).
#[allow(clippy::too_many_arguments)]
pub fn draw_subpage_nav_row<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    title: &str,
    desc: &str,
    badge: &str,
    icon: IconId,
) {
    let badge_w = if badge.is_empty() {
        32
    } else {
        ((badge.chars().count() as i32) * 8 + 46).clamp(84, 184)
    };
    draw_option_row(
        painter,
        theme,
        ui,
        id,
        rect,
        title,
        desc,
        Some(icon),
        badge_w,
        true,
    );
    if !badge.is_empty() {
        let pill_w = (badge_w - 28).max(56);
        let pill = Rect::new(
            rect.right() - 34 - pill_w,
            rect.y + (rect.h - 26) / 2,
            pill_w,
            26,
        );
        painter.fill_rounded_rect(
            pill,
            9,
            theme.accent.with_alpha(if theme.is_light { 34 } else { 44 }),
        );
        painter.draw_text_centered(pill, badge, theme.accent, 1);
    }
    draw_pixel_chevron(
        painter,
        rect.right() - 18,
        rect.y + rect.h / 2,
        false,
        if ui.is_hovered(id) {
            theme.accent
        } else {
            theme.text_muted
        },
    );
}
