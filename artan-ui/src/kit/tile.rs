//! # Artan UI Unified Tile Component (`artan-ui/src/kit/tile.rs`)
//!
//! Large rounded navigation card / dashboard tile with an accent-tinted icon
//! badge, title, description, and hover/press feedback.

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_icon, IconId};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI tile height (`84px`).
pub const TILE_HEIGHT: i32 = 84;

/// Declarative Artan UI navigation tile.
#[derive(Debug, Clone, Copy)]
pub struct Tile<'a> {
    pub id: WidgetId,
    pub rect: Rect,
    pub title: &'a str,
    pub description: &'a str,
    pub icon: IconId,
    /// Optional accent override for the icon badge/rim (defaults to `theme.accent`).
    pub accent: Option<Color>,
}

impl<'a> Tile<'a> {
    pub const fn new(
        id: WidgetId,
        rect: Rect,
        title: &'a str,
        description: &'a str,
        icon: IconId,
    ) -> Self {
        Self {
            id,
            rect,
            title,
            description,
            icon,
            accent: None,
        }
    }

    pub const fn accent(mut self, accent: Color) -> Self {
        self.accent = Some(accent);
        self
    }

    #[inline]
    pub fn interact(&self, ui: &mut UiState, ev: PointerEvent) -> bool {
        ui.interact(self.id, self.rect, ev)
    }

    #[inline]
    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, ui: &UiState) {
        draw_tile(
            painter,
            theme,
            ui,
            self.id,
            self.rect,
            self.title,
            self.description,
            self.icon,
            self.accent,
        );
    }
}

/// Renders a rounded navigation tile with hover/press feedback and accent icon badge.
#[allow(clippy::too_many_arguments)]
pub fn draw_tile<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    title: &str,
    description: &str,
    icon: IconId,
    accent: Option<Color>,
) {
    if rect.w <= 24 || rect.h <= 24 {
        return;
    }
    let acc = accent.unwrap_or(theme.accent);
    let hovered = ui.is_hovered(id);
    let pressed = ui.is_active(id);

    let base = if theme.is_light {
        Color::rgb(255, 255, 255)
            .mix(theme.surface, 30)
            .with_alpha(if hovered { 188 } else { 132 })
    } else {
        theme
            .surface_alt
            .mix(theme.surface, 96)
            .mix(acc, if hovered { 24 } else { 0 })
            .with_alpha(if hovered { 116 } else { 72 })
    };
    let bg = if pressed { base.darken(18) } else { base };
    painter.fill_rounded_rect(rect, 14, bg);
    let rim = if hovered {
        acc.with_alpha(if theme.is_light { 138 } else { 128 })
    } else if theme.is_light {
        theme.border.with_alpha(58)
    } else {
        Color::rgba(255, 255, 255, 20)
    };
    painter.stroke_rounded_rect(rect, 14, rim);

    let tile_size = 46;
    let badge = Rect::new(
        rect.x + 14,
        rect.y + (rect.h - tile_size) / 2,
        tile_size,
        tile_size,
    );
    painter.fill_rounded_rect(badge, 12, acc.with_alpha(if hovered { 54 } else { 36 }));
    painter.stroke_rounded_rect(badge, 12, acc.with_alpha(if hovered { 118 } else { 68 }));

    let mut accent_theme = *theme;
    accent_theme.accent = acc;
    accent_theme.accent_hover = acc.lighten(if theme.is_light { 0 } else { 28 });
    draw_icon(
        painter,
        &accent_theme,
        icon,
        badge.x + (tile_size - 24) / 2,
        badge.y + (tile_size - 24) / 2,
        24,
        if hovered { 255 } else { 236 },
    );

    let text_x = badge.right() + 14;
    let max_w = (rect.right() - 14 - text_x).max(24);
    let title_y = rect.y + ((rect.h - 38) / 2).max(8);
    painter.draw_text(
        text_x,
        title_y,
        title,
        if hovered {
            theme.text_primary
        } else {
            theme.text_primary.mix(theme.text_muted, 10)
        },
        max_w,
    );
    painter.draw_text_px(text_x, title_y + 21, description, theme.text_muted, 13, max_w);
}
