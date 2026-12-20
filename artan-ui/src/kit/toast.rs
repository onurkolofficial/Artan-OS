//! # Artan UI Unified Toast & Notification Card Component (`artan-ui/src/kit/toast.rs`)
//!
//! Single visual source of truth for floating Toast banners and Notification Center
//! cards across both Ring 0 `NotificationCenter` and Ring 3 `.artapp` notifications.

use crate::animation::{lerp_u8, modulate_alpha};
use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_icon, IconId};
use crate::painter::UiPainter;
use crate::runtime::measure_text;

/// Semantic severity tone for an Artan UI notification or toast banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastTone {
    Info,
    Success,
    Warning,
    Error,
}

impl ToastTone {
    pub const fn accent(self, theme: &Theme) -> Color {
        match self {
            Self::Info => theme.accent,
            Self::Success => theme.ok_green,
            Self::Warning => theme.warn_amber,
            Self::Error => theme.danger_red,
        }
    }

    pub const fn icon(self) -> IconId {
        match self {
            Self::Info => IconId::Info,
            Self::Success => IconId::CheckCircle,
            Self::Warning => IconId::Warning,
            Self::Error => IconId::Error,
        }
    }
}

/// Renders a floating frosted-glass Toast notification banner with tone accent bar,
/// icon, title, body, hoverable dismiss `x`, and remaining TTL progress indicator (`ttl_pct: 0..=100`).
#[allow(clippy::too_many_arguments)]
pub fn draw_toast_card<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    tone: ToastTone,
    title: &str,
    body: &str,
    opacity: u8,
    close_hover_t: u8,
    ttl_pct: u8,
) {
    if opacity <= 6 || rect.w < 48 || rect.h < 32 {
        return;
    }
    let accent = tone.accent(theme);

    painter.draw_soft_shadow(rect, 12, 10, modulate_alpha(theme.shadow_focused, opacity));
    painter.draw_glass_rect(
        rect,
        12,
        theme.surface.with_alpha(if theme.is_light { 236 } else { 226 }),
        accent.with_alpha(150),
        opacity,
        theme.is_light,
    );

    // Left tone accent stripe + icon + text
    painter.fill_rounded_rect(
        Rect::new(rect.x + 5, rect.y + 10, 3, (rect.h - 22).max(8)),
        2,
        accent.with_alpha(modulate_alpha(245, opacity)),
    );
    draw_icon(painter, theme, tone.icon(), rect.x + 16, rect.y + 13, 18, opacity);
    painter.draw_text(
        rect.x + 42,
        rect.y + 12,
        title,
        theme.text_primary.scale_alpha(opacity),
        (rect.w - 76).max(16),
    );
    painter.draw_text(
        rect.x + 42,
        rect.y + 34,
        body,
        theme.text_muted.scale_alpha(opacity),
        (rect.w - 54).max(16),
    );

    // Hoverable dismiss `x`
    let cls = Rect::new(rect.right() - 28, rect.y + 8, 20, 20);
    if close_hover_t > 4 {
        painter.fill_rounded_rect(
            cls,
            6,
            theme.surface_alt.with_alpha(modulate_alpha(lerp_u8(0, 210, close_hover_t), opacity)),
        );
    }
    let xfg = theme.text_muted.mix(theme.text_primary, close_hover_t);
    painter.draw_text(cls.x + 6, cls.y + 2, "x", xfg.scale_alpha(opacity), 12);

    // Subtle TTL progress bar along bottom edge
    let bar_w = (((rect.w - 20).max(0) as u32 * ttl_pct.min(100) as u32) / 100) as i32;
    if bar_w > 2 {
        painter.fill_rounded_rect(
            Rect::new(rect.x + 10, rect.bottom() - 4, bar_w, 2),
            1,
            accent.with_alpha(modulate_alpha(190, opacity)),
        );
    }
}

/// Renders an inline Notification History card inside a drawer or notification list.
#[allow(clippy::too_many_arguments)]
pub fn draw_notification_card<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    tone: ToastTone,
    title: &str,
    detail: &str,
    time_str: &str,
    opacity: u8,
    close_hover_t: u8,
) {
    if opacity <= 6 || rect.w < 48 || rect.h < 32 {
        return;
    }
    let accent = tone.accent(theme);

    painter.fill_rounded_rect(
        rect,
        10,
        theme.surface_alt.with_alpha(modulate_alpha(
            if theme.is_light { 195 } else { 172 },
            opacity,
        )),
    );
    painter.fill_rounded_rect(
        Rect::new(rect.x + 4, rect.y + 10, 3, (rect.h - 20).max(8)),
        2,
        accent.with_alpha(modulate_alpha(230, opacity)),
    );
    draw_icon(painter, theme, tone.icon(), rect.x + 14, rect.y + 12, 16, opacity);

    let time_w = measure_text(time_str, 1).max(38);
    painter.draw_text(
        rect.x + 36,
        rect.y + 11,
        title,
        theme.text_primary.scale_alpha(opacity),
        (rect.w - 76 - time_w).max(100),
    );
    painter.draw_text(
        rect.right() - 32 - time_w,
        rect.y + 11,
        time_str,
        theme.text_muted.scale_alpha(opacity),
        time_w + 4,
    );
    painter.draw_text(
        rect.x + 36,
        rect.y + 34,
        detail,
        theme.text_muted.scale_alpha(opacity),
        (rect.w - 48).max(16),
    );

    let close_r = Rect::new(rect.right() - 24, rect.y + 8, 20, 20);
    if close_hover_t > 4 {
        painter.fill_rounded_rect(
            close_r,
            6,
            theme.danger_red.with_alpha(modulate_alpha(lerp_u8(0, 210, close_hover_t), opacity)),
        );
    }
    let xfg = theme.text_muted.mix(Color::rgb(255, 255, 255), close_hover_t);
    painter.draw_text(close_r.x + 6, close_r.y + 2, "x", xfg.scale_alpha(opacity), 12);
}
