//! # Artan UI On-Screen Display (OSD) Component (`artan-ui/src/kit/osd.rs`)
//!
//! Compact frosted-glass OSD pill for hardware hotkeys (`Fn+` / Multimedia Volume & Brightness):
//! - Centered near the bottom above the panel/dockbar with smooth slide-up & fade animation
//! - Monochrome SVG-style outline icon (`Audio`, `AudioMuted`, `Sun`) tinted semantically
//! - Localized title + percentage readout + rounded progress track.

use alloc::format;

use crate::animation::modulate_alpha;
use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_outline_icon, IconId};
use crate::painter::UiPainter;

/// Standard Artan UI OSD pill width (`248px`).
pub const OSD_WIDTH: i32 = 248;

/// Standard Artan UI OSD pill height (`54px`).
pub const OSD_HEIGHT: i32 = 54;

/// Semantic category rendered by [`draw_osd_pill`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdKind {
    Volume,
    VolumeMuted,
    Brightness,
}

/// Renders a translucent frosted-glass Volume / Brightness OSD pill onto any [`UiPainter`].
#[allow(clippy::too_many_arguments)]
pub fn draw_osd_pill<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    screen_w: i32,
    screen_h: i32,
    bottom_offset: i32,
    kind: OsdKind,
    title: &str,
    percent: u8,
    alpha: u8,
) {
    if alpha <= 4 || screen_w < 120 || screen_h < 120 {
        return;
    }

    let pct = percent.min(100);
    let w = OSD_WIDTH.min(screen_w - 24).max(160);
    let h = OSD_HEIGHT;
    let slide_y = ((255 - alpha as i32) * 10) / 255;
    let x = (screen_w - w) / 2;
    let y = (screen_h - bottom_offset - h - 22 + slide_y).clamp(16, (screen_h - h - 12).max(16));
    let pill = Rect::new(x, y, w, h);

    let bg_tint = if theme.is_light {
        Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(236)
    } else {
        theme.surface.mix(theme.surface_alt, 96).with_alpha(226)
    };
    let rim = if theme.is_light {
        theme.border.with_alpha(148)
    } else {
        Color::rgba(255, 255, 255, 42)
    };

    painter.draw_soft_shadow(pill, 14, 10, modulate_alpha(theme.shadow_focused, alpha));
    painter.draw_glass_rect(pill, 14, bg_tint, rim, alpha, theme.is_light);

    let (icon, accent) = match kind {
        OsdKind::Volume => (IconId::Audio, theme.accent),
        OsdKind::VolumeMuted => (IconId::AudioMuted, theme.danger_red),
        OsdKind::Brightness => (IconId::Sun, theme.warn_amber),
    };

    // Subtle left icon badge + monochrome outline icon
    let badge = Rect::new(pill.x + 12, pill.y + (pill.h - 32) / 2, 32, 32);
    painter.fill_rounded_rect(
        badge,
        10,
        accent.with_alpha(modulate_alpha(if theme.is_light { 34 } else { 44 }, alpha)),
    );
    draw_outline_icon(
        painter,
        icon,
        badge.x + 6,
        badge.y + 6,
        20,
        accent,
        alpha,
    );

    if alpha >= 32 {
        let tx = badge.right() + 12;
        let tr_w = (pill.right() - 14 - tx).max(40);
        let pct_str = format!("{}%", pct);
        let fg = theme.text_primary.with_alpha(alpha);
        let pct_col = theme.text_muted.with_alpha(alpha);

        painter.draw_text_px(tx, pill.y + 11, title, fg, 13, (tr_w - 42).max(24));
        painter.draw_text_right(
            Rect::new(tx, pill.y + 10, tr_w, 16),
            &pct_str,
            pct_col,
            1,
            0,
        );

        // Sleek 6px rounded progress track + filled level bar
        let track = Rect::new(tx, pill.y + 34, tr_w, 6);
        let track_col = if theme.is_light {
            Color::rgba(0, 0, 0, modulate_alpha(28, alpha))
        } else {
            Color::rgba(255, 255, 255, modulate_alpha(34, alpha))
        };
        painter.fill_rounded_rect(track, 3, track_col);

        if pct > 0 {
            let fill_w = ((track.w * pct as i32) / 100).max(6).min(track.w);
            let fill_col = if matches!(kind, OsdKind::VolumeMuted) {
                theme.text_muted.with_alpha(modulate_alpha(180, alpha))
            } else {
                accent.with_alpha(alpha)
            };
            painter.fill_rounded_rect(Rect::new(track.x, track.y, fill_w, track.h), 3, fill_col);
        }
    }
}
