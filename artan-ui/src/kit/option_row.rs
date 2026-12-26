//! # Artan UI Unified OptionRow & SectionHeader Components (`artan-ui/src/kit/option_row.rs`)
//!
//! Reusable preference-row building blocks: a translucent rounded row with
//! optional icon tile, title, description, reserved trailing control slot,
//! plus an accent-bar section heading.

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_outline_icon, IconId};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard Artan UI option row height (`68px`).
pub const OPTION_ROW_HEIGHT: i32 = 68;

/// Horizontal padding between an option row edge and its content/trailing control (`14px`).
pub const OPTION_ROW_PADDING: i32 = 14;

/// Declarative Artan UI option row with title, description, optional icon, and trailing control slot.
#[derive(Debug, Clone, Copy)]
pub struct OptionRow<'a> {
    pub id: WidgetId,
    pub rect: Rect,
    pub title: &'a str,
    pub description: &'a str,
    pub icon: Option<IconId>,
    /// Width reserved on the right for an external button, switch, slider, or segmented control.
    pub trailing_w: i32,
    /// Whether the entire row reacts to hover/press (e.g. toggle rows).
    pub interactive: bool,
}

impl<'a> OptionRow<'a> {
    pub const fn new(id: WidgetId, rect: Rect, title: &'a str) -> Self {
        Self {
            id,
            rect,
            title,
            description: "",
            icon: None,
            trailing_w: 0,
            interactive: false,
        }
    }

    pub const fn description(mut self, description: &'a str) -> Self {
        self.description = description;
        self
    }

    pub const fn icon(mut self, icon: IconId) -> Self {
        self.icon = Some(icon);
        self
    }

    pub const fn trailing(mut self, width: i32) -> Self {
        self.trailing_w = width;
        self
    }

    pub const fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    #[inline]
    pub const fn trailing_left(&self) -> i32 {
        if self.trailing_w > 0 {
            self.rect.right() - OPTION_ROW_PADDING - self.trailing_w
        } else {
            self.rect.right() - OPTION_ROW_PADDING
        }
    }

    #[inline]
    pub fn interact(&self, ui: &mut UiState, ev: PointerEvent) -> bool {
        self.interactive && ui.interact(self.id, self.rect, ev)
    }

    #[inline]
    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, ui: &UiState) {
        draw_option_row(
            painter,
            theme,
            ui,
            self.id,
            self.rect,
            self.title,
            self.description,
            self.icon,
            self.trailing_w,
            self.interactive,
        );
    }
}

/// Renders a translucent option row; caller draws its control inside the reserved trailing slot.
#[allow(clippy::too_many_arguments)]
pub fn draw_option_row<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    title: &str,
    description: &str,
    icon: Option<IconId>,
    trailing_w: i32,
    interactive: bool,
) {
    if rect.w <= 24 || rect.h <= 20 {
        return;
    }
    let hovered = interactive && ui.is_hovered(id);
    let pressed = interactive && ui.is_active(id);

    let base = if theme.is_light {
        Color::rgb(255, 255, 255)
            .mix(theme.surface, 34)
            .with_alpha(if hovered { 184 } else { 126 })
    } else {
        theme
            .surface_alt
            .mix(theme.surface, 98)
            .mix(if hovered { theme.accent } else { theme.surface }, if hovered { 20 } else { 0 })
            .with_alpha(if hovered { 112 } else { 66 })
    };
    let bg = if pressed { base.darken(16) } else { base };
    painter.fill_rounded_rect(rect, 12, bg);

    let rim = if hovered {
        theme.accent.with_alpha(if theme.is_light { 122 } else { 114 })
    } else if theme.is_light {
        theme.border.with_alpha(52)
    } else {
        Color::rgba(255, 255, 255, 18)
    };
    painter.stroke_rounded_rect(rect, 12, rim);

    let trailing = trailing_w.max(0);
    let text_x = if let Some(icon_id) = icon {
        let tile_size = 36;
        let tx = rect.x + OPTION_ROW_PADDING;
        let ty = rect.y + (rect.h - tile_size) / 2;
        let tile = Rect::new(tx, ty, tile_size, tile_size);
        painter.fill_rounded_rect(
            tile,
            10,
            theme.accent.with_alpha(if hovered { 48 } else { 28 }),
        );
        let icon_col = if theme.is_light {
            theme.accent.darken(16)
        } else {
            theme.accent.lighten(24)
        };
        draw_outline_icon(
            painter,
            icon_id,
            tx + (tile_size - 20) / 2,
            ty + (tile_size - 20) / 2,
            20,
            icon_col,
            255,
        );
        tx + tile_size + 12
    } else {
        rect.x + OPTION_ROW_PADDING + 2
    };

    let control_left = rect.right() - OPTION_ROW_PADDING - trailing;
    let text_right = if trailing > 0 {
        control_left - 12
    } else {
        rect.right() - OPTION_ROW_PADDING
    };
    let max_w = (text_right - text_x).max(24);
    let has_desc = !description.is_empty();
    let title_y = if has_desc {
        rect.y + ((rect.h - 38) / 2).max(7)
    } else {
        rect.y + (rect.h - 16) / 2
    };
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
    if has_desc {
        painter.draw_text_px(text_x, title_y + 20, description, theme.text_muted, 13, max_w);
    }
}

/// Declarative section heading with a short accent bar and optional subtitle.
#[derive(Debug, Clone, Copy)]
pub struct SectionHeader<'a> {
    pub rect: Rect,
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
}

impl<'a> SectionHeader<'a> {
    pub const fn new(rect: Rect, title: &'a str) -> Self {
        Self {
            rect,
            title,
            subtitle: None,
        }
    }

    pub const fn subtitle(mut self, subtitle: &'a str) -> Self {
        self.subtitle = Some(subtitle);
        self
    }

    #[inline]
    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme) {
        draw_section_header(painter, theme, self.rect, self.title, self.subtitle);
    }
}

/// Renders a section heading with an accent indicator bar and optional muted subtitle.
pub fn draw_section_header<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    title: &str,
    subtitle: Option<&str>,
) {
    if rect.w <= 12 || rect.h <= 12 {
        return;
    }
    if let Some(sub) = subtitle {
        painter.fill_rounded_rect(Rect::new(rect.x, rect.y + 4, 3, 14), 1, theme.accent);
        painter.draw_text(
            rect.x + 11,
            rect.y + 2,
            title,
            theme.accent,
            (rect.w - 11).max(16),
        );
        painter.draw_text_px(
            rect.x + 11,
            rect.y + 22,
            sub,
            theme.text_muted,
            13,
            (rect.w - 11).max(16),
        );
    } else {
        let ty = rect.y + (rect.h - 16) / 2;
        painter.fill_rounded_rect(Rect::new(rect.x, ty + 1, 3, 14), 1, theme.accent);
        painter.draw_text(
            rect.x + 11,
            ty,
            title,
            theme.accent,
            (rect.w - 11).max(16),
        );
    }
}
