//! # Artan UI Unified Category Card Component (`artan-ui/src/kit/category_card.rs`)
//!
//! Large two-column navigation card with an accent-tinted icon tile, title,
//! description, and hover/press feedback — used by Settings home centers.

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_icon, IconId};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI category card height (`84px`).
pub const CATEGORY_CARD_HEIGHT: i32 = 84;

/// Declarative Artan UI category navigation card.
#[derive(Debug, Clone, Copy)]
pub struct CategoryCard<'a> {
    pub id: WidgetId,
    pub rect: Rect,
    pub title: &'a str,
    pub description: &'a str,
    pub icon: IconId,
    /// Optional accent override for the icon tile/border (defaults to `theme.accent`).
    pub accent: Option<Color>,
}

impl<'a> CategoryCard<'a> {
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
        draw_category_card(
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

/// Renders a category navigation card with hover/press feedback and accent icon tile.
#[allow(clippy::too_many_arguments)]
pub fn draw_category_card<P: UiPainter>(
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
            .mix(theme.surface, 34)
            .with_alpha(if hovered { 204 } else { 154 })
    } else {
        theme
            .surface_alt
            .mix(theme.surface, 104)
            .mix(acc, if hovered { 20 } else { 0 })
            .with_alpha(if hovered { 122 } else { 84 })
    };
    let bg = if pressed { base.darken(18) } else { base };
    painter.fill_rounded_rect(rect, 14, bg);
    let rim = if hovered {
        acc.with_alpha(if theme.is_light { 132 } else { 120 })
    } else if theme.is_light {
        theme.border.with_alpha(70)
    } else {
        Color::rgba(255, 255, 255, 24)
    };
    painter.stroke_rounded_rect(rect, 14, rim);

    let tile_size = 46;
    let tile = Rect::new(
        rect.x + 14,
        rect.y + (rect.h - tile_size) / 2,
        tile_size,
        tile_size,
    );
    painter.fill_rounded_rect(tile, 12, acc.with_alpha(if hovered { 48 } else { 34 }));
    painter.stroke_rounded_rect(tile, 12, acc.with_alpha(if hovered { 110 } else { 68 }));

    let mut accent_theme = *theme;
    accent_theme.accent = acc;
    accent_theme.accent_hover = acc.lighten(if theme.is_light { 0 } else { 28 });
    draw_icon(
        painter,
        &accent_theme,
        icon,
        tile.x + (tile_size - 24) / 2,
        tile.y + (tile_size - 24) / 2,
        24,
        if hovered { 255 } else { 232 },
    );

    let text_x = tile.right() + 14;
    let max_w = (rect.right() - 14 - text_x).max(24);
    let title_y = rect.y + ((rect.h - 39) / 2).max(8);
    painter.draw_text(
        text_x,
        title_y,
        title,
        if hovered {
            theme.text_primary
        } else {
            theme.text_primary.mix(theme.text_muted, 12)
        },
        max_w,
    );
    painter.draw_text(text_x, title_y + 21, description, theme.text_muted, max_w);
}
