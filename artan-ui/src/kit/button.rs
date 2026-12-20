//! # Artan UI Unified Button Component (`artan-ui/src/kit/button.rs`)
//!
//! Single source of truth for Artan UI buttons across both Ring 0 kernel surfaces
//! (`LockScreen`, `DialogManager`) and Ring 3 `.artapp` applications.

use crate::animation::lerp_u8;
use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;
use crate::state::{MouseInput, UiContext, UiState, WidgetEvent, WidgetId};

/// Standard Artan UI button height (`32px`, balanced slightly slimmer than the `36px` Capture bar pills).
pub const BUTTON_HEIGHT: i32 = 32;

/// Compact Artan UI toolbar / inline button height (`30px`).
pub const BUTTON_HEIGHT_COMPACT: i32 = 30;

/// Prominent hero / floating-bar button height (`36px`, e.g. Screen Capture bar & Lock Screen CTA).
pub const BUTTON_HEIGHT_LARGE: i32 = 36;

/// Visual role of an Artan UI button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Standard frosted tonal surface button.
    Standard,
    /// Accent-tinted operator / active selection button.
    Operator,
    /// High-contrast accent call-to-action button.
    Primary,
    /// Destructive action button (`theme.danger_red`).
    Danger,
    /// Low-emphasis ghost/subtle button that illuminates on hover.
    Subtle,
}

/// Core shared button renderer parameterized by smooth hover factor (`hover_t: 0..=255`),
/// active-press state, disabled flag, and overall fade `opacity` (`0..=255`).
///
/// Any styling change here updates **both** Ring 0 kernel UI and all Ring 3 `.artapp` apps!
#[allow(clippy::too_many_arguments)]
pub fn draw_button_styled<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    label: &str,
    variant: ButtonVariant,
    scale: i32,
    hover_t: u8,
    active: bool,
    disabled: bool,
    opacity: u8,
) {
    if opacity <= 4 || rect.w <= 0 || rect.h <= 0 {
        return;
    }

    let (base_bg, mut fg, hov_bg, hov_alpha) = match variant {
        ButtonVariant::Standard => {
            let bg = if theme.is_light {
                Color::rgb(255, 255, 255)
                    .mix(theme.surface_alt, 84)
                    .with_alpha(196)
            } else {
                theme.surface_alt.lighten(14).with_alpha(164)
            };
            let hbg = if theme.is_light {
                bg.darken(14)
            } else {
                bg.lighten(28)
            };
            (bg, theme.text_primary, hbg, bg.a().max(192))
        }
        ButtonVariant::Operator => {
            let bg = theme
                .surface_alt
                .mix(theme.accent, if theme.is_light { 44 } else { 58 })
                .with_alpha(198);
            let hbg = if theme.is_light {
                bg.darken(14)
            } else {
                bg.lighten(28)
            };
            (
                bg,
                theme.accent.lighten(if theme.is_light { 0 } else { 24 }),
                hbg,
                bg.a().max(212),
            )
        }
        ButtonVariant::Primary => {
            let bg = theme.accent.with_alpha(245);
            let fg_p = if theme.is_light {
                Color::rgb(255, 255, 255)
            } else {
                Color::rgb(8, 16, 28)
            };
            let hbg = if theme.is_light {
                bg.darken(14)
            } else {
                bg.lighten(28)
            };
            (bg, fg_p, hbg, 252)
        }
        ButtonVariant::Danger => {
            let bg = theme
                .surface_alt
                .mix(theme.danger_red, if theme.is_light { 42 } else { 56 })
                .with_alpha(210);
            let hbg = if theme.is_light {
                bg.darken(14)
            } else {
                bg.lighten(28)
            };
            (
                bg,
                theme.danger_red.lighten(if theme.is_light { 0 } else { 64 }),
                hbg,
                232,
            )
        }
        ButtonVariant::Subtle => {
            let bg = theme
                .surface_alt
                .with_alpha(if theme.is_light { 126 } else { 96 });
            let hbg = if theme.is_light {
                bg.darken(14)
            } else {
                bg.lighten(28)
            };
            (bg, theme.text_primary.mix(theme.text_muted, 84), hbg, 168)
        }
    };

    let bg = if disabled {
        fg = theme.text_muted;
        theme.bg.mix(theme.surface, 128).with_alpha(140)
    } else if active {
        base_bg.darken(24).with_alpha(base_bg.a().max(210))
    } else if hover_t > 0 {
        let mixed = base_bg.mix(hov_bg, hover_t);
        mixed.with_alpha(lerp_u8(base_bg.a(), hov_alpha, hover_t))
    } else {
        base_bg
    };

    let radius = (rect.h / 3).clamp(8, 11);
    let final_bg = bg.scale_alpha(opacity);
    if final_bg.a() > 0 {
        painter.fill_rounded_rect(rect, radius, final_bg);
    }

    if !disabled
        && !active
        && matches!(variant, ButtonVariant::Standard | ButtonVariant::Operator)
    {
        let rim = if theme.is_light {
            theme.border.with_alpha(72)
        } else {
            Color::rgba(255, 255, 255, lerp_u8(24, 42, hover_t))
        };
        let final_rim = rim.scale_alpha(opacity);
        if final_rim.a() > 0 {
            painter.stroke_rounded_rect(rect, radius, final_rim);
        }
    }

    if opacity >= 72 {
        let text_rect = if active && !disabled {
            Rect::new(rect.x, rect.y + 1, rect.w, rect.h)
        } else {
            rect
        };
        painter.draw_text_centered(text_rect, label, fg.scale_alpha(opacity), scale);
    }
}

/// Immediate-mode Artan UI button helper bound to [`UiState`] and `WidgetId`.
#[allow(clippy::too_many_arguments)]
pub fn draw_button<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    label: &str,
    variant: ButtonVariant,
    scale: i32,
) {
    let hov_t = if ui.is_hovered(id) { 255 } else { 0 };
    let active = ui.is_active(id);
    draw_button_styled(
        painter, theme, rect, label, variant, scale, hov_t, active, false, 255,
    );
}

/// Declarative stateless-descriptor Artan UI button bound to [`UiContext`].
#[derive(Debug, Clone, Copy)]
pub struct Button<'a> {
    pub id: WidgetId,
    pub rect: Rect,
    pub label: &'a str,
    pub variant: ButtonVariant,
    pub disabled: bool,
}

impl<'a> Button<'a> {
    #[inline]
    pub const fn new(id: WidgetId, rect: Rect, label: &'a str, variant: ButtonVariant) -> Self {
        Self {
            id,
            rect,
            label,
            variant,
            disabled: false,
        }
    }

    #[inline]
    pub const fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn handle_mouse(&self, ui: &mut UiContext, ev: MouseInput) -> WidgetEvent {
        if self.disabled {
            return WidgetEvent::None;
        }
        let inside = self.rect.contains(ev.x, ev.y);
        if inside {
            ui.note_hover(self.id);
        }
        if ev.left_pressed && inside {
            ui.pressed = Some(self.id);
            ui.set_focus(Some(self.id));
            ui.mark_dirty();
            return WidgetEvent::Redraw;
        }
        if ev.left_released && ui.is_pressed(self.id) {
            ui.pressed = None;
            ui.mark_dirty();
            return if inside {
                WidgetEvent::Clicked
            } else {
                WidgetEvent::Redraw
            };
        }
        WidgetEvent::None
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_animated<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        ui: &UiContext,
        ox: i32,
        oy: i32,
        opacity: u8,
        now_tick: u64,
    ) {
        let hovered = !self.disabled && ui.is_hovered(self.id);
        let pressed = !self.disabled && ui.is_pressed(self.id) && hovered;
        let hov_t = if self.disabled {
            0
        } else {
            ui.hover_strength(self.id, now_tick)
        };
        draw_button_styled(
            painter,
            theme,
            self.rect.offset(ox, oy),
            self.label,
            self.variant,
            1,
            hov_t,
            pressed,
            self.disabled,
            opacity,
        );
    }
}
