//! # Artan UI Unified Dialog Frame & Header Component (`artan-ui/src/kit/dialog.rs`)
//!
//! Shared frosted-glass dialog surface, scrim, icon badge, and compact header
//! backing both Ring 0 `DialogManager` (system/crash/file dialogs) and Ring 3 modals.

use crate::animation::modulate_alpha;
use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_icon, IconId};
use crate::painter::UiPainter;

/// Semantic tone for an Artan UI dialog box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogTone {
    Info,
    Warning,
    Error,
    Question,
}

impl DialogTone {
    pub const fn icon(self) -> IconId {
        match self {
            Self::Info => IconId::Info,
            Self::Warning => IconId::Warning,
            Self::Error => IconId::Error,
            Self::Question => IconId::Question,
        }
    }

    pub const fn badge_color(self, theme: &Theme) -> Color {
        match self {
            Self::Error => theme.danger_red,
            Self::Warning => theme.warn_amber,
            Self::Info | Self::Question => theme.accent,
        }
    }
}

/// Renders the dimmed full-viewport modal scrim behind a dialog.
pub fn draw_dialog_scrim<P: UiPainter>(painter: &mut P, theme: &Theme, opacity: u8) {
    if opacity <= 4 {
        return;
    }
    let scrim = if theme.is_light {
        Color::rgb(18, 28, 46)
    } else {
        Color::rgb(2, 6, 14)
    };
    painter.fill_rect(
        Rect::new(0, 0, painter.width(), painter.height()),
        scrim.with_alpha(modulate_alpha(96, opacity)),
    );
}

/// Renders a frosted-glass Artan UI dialog shell with drop shadow and either a
/// rounded tinted icon badge header (standard Message/Confirm/Input) or a compact
/// file-picker header strip (`compact_header = true`).
#[allow(clippy::too_many_arguments)]
pub fn draw_dialog_shell<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    icon: IconId,
    badge_color: Color,
    title: &str,
    compact_header: bool,
    opacity: u8,
) {
    if opacity <= 4 || rect.w < 48 || rect.h < 40 {
        return;
    }

    painter.draw_soft_shadow(rect, 14, 12, modulate_alpha(theme.shadow_focused, opacity));
    painter.draw_glass_rect(
        rect,
        14,
        theme.surface.with_alpha(if theme.is_light { 236 } else { 224 }),
        theme.border.with_alpha(135),
        opacity,
        theme.is_light,
    );

    if compact_header {
        draw_icon(painter, theme, icon, rect.x + 14, rect.y + 10, 18, opacity);
        if opacity >= 72 {
            painter.draw_text(
                rect.x + 40,
                rect.y + 11,
                title,
                theme.text_primary.scale_alpha(opacity),
                (rect.w - 56).max(16),
            );
        }
        painter.fill_rect(
            Rect::new(rect.x + 12, rect.y + 34, (rect.w - 24).max(0), 1),
            theme.border.with_alpha(modulate_alpha(110, opacity)),
        );
    } else {
        painter.fill_rounded_rect(
            Rect::new(rect.x + 18, rect.y + 16, 36, 36),
            10,
            badge_color.with_alpha(modulate_alpha(48, opacity)),
        );
        draw_icon(painter, theme, icon, rect.x + 26, rect.y + 24, 20, opacity);
        if opacity >= 72 {
            painter.draw_text(
                rect.x + 66,
                rect.y + 18,
                title,
                theme.text_primary.scale_alpha(opacity),
                (rect.w - 84).max(16),
            );
        }
    }
}
