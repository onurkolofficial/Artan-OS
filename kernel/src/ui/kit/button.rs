//! # Artan UI Button Widget (`kernel/src/ui/kit/button.rs`)
//!
//! Supports `Primary`, `Secondary`, `Ghost`, `Danger`, and `Toggle { active }`
//! variants with Light/Dark glass styling, hover brightness modulation, press
//! indentation feedback, and release-inside-bounds click activation.

#![allow(dead_code)]

use crate::drivers::timer;
use crate::framebuffer::RgbColor;
use crate::ui::animation::{blend_rgb_u8, lerp_u8, modulate_alpha};
use crate::ui::compositor::Compositor;
use crate::ui::kit::{blend_rgb, offset_rect, UiContext, WidgetEvent, WidgetId};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

/// Visual style preset for an Artan UI [`Button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    /// Accent-filled call-to-action button with white text.
    Primary,
    /// Standard frosted surface button with semantic border.
    Secondary,
    /// Minimal borderless button that illuminates on hover.
    Ghost,
    /// High-contrast destructive action button (`theme.danger_red`).
    Danger,
    /// Selectable option card / pill that switches between `Primary` and `Secondary`.
    Toggle { active: bool },
}

/// Stateless-descriptor Artan UI button bound to a [`WidgetId`] and `Rect`.
#[derive(Debug, Clone, Copy)]
pub struct Button<'a> {
    pub id: WidgetId,
    pub rect: Rect,
    pub label: &'a str,
    pub variant: ButtonVariant,
    pub disabled: bool,
}

impl<'a> Button<'a> {
    /// Creates an enabled button with `variant`.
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

    /// Marks the button enabled or disabled.
    #[inline]
    pub const fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Processes mouse hover, press capture, and release activation in client coordinates.
    pub fn handle_mouse(&self, ui: &mut UiContext, ev: AppMouseEvent) -> WidgetEvent {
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
            if inside {
                return WidgetEvent::Clicked;
            }
            return WidgetEvent::Redraw;
        }

        WidgetEvent::None
    }

    /// Renders this button at screen origin `(ox, oy)` using the active [`ArtanTheme`].
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, ui: &UiContext, ox: i32, oy: i32) {
        self.render_animated(comp, theme, ui, ox, oy, 255, timer::ticks());
    }

    /// Renders this button with smooth hover color/alpha interpolation and overall fade `opacity`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_animated(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        ui: &UiContext,
        ox: i32,
        oy: i32,
        opacity: u8,
        now_tick: u64,
    ) {
        if opacity <= 4 {
            return;
        }
        let r = offset_rect(self.rect, ox, oy);
        if r.w <= 0 || r.h <= 0 {
            return;
        }

        let hovered = !self.disabled && ui.is_hovered(self.id);
        let pressed = !self.disabled && ui.is_pressed(self.id) && hovered;
        let hov_t = if self.disabled {
            0
        } else {
            ui.hover_strength(self.id, now_tick)
        };

        let effective_variant = match self.variant {
            ButtonVariant::Toggle { active: true } => ButtonVariant::Primary,
            ButtonVariant::Toggle { active: false } => ButtonVariant::Secondary,
            other => other,
        };

        let primary_fg = if theme.is_light() {
            RgbColor::new(255, 255, 255)
        } else {
            RgbColor::new(10, 16, 26)
        };
        let (base_bg, mut fg, base_alpha) = match effective_variant {
            ButtonVariant::Primary => (theme.accent, primary_fg, 245u8),
            ButtonVariant::Secondary => (
                theme.surface_alt,
                theme.text_primary,
                if theme.is_light() { 218 } else { 200 },
            ),
            ButtonVariant::Ghost => (theme.surface_alt, theme.text_primary, 0u8),
            ButtonVariant::Danger => (theme.danger_red, RgbColor::new(255, 255, 255), 238u8),
            ButtonVariant::Toggle { .. } => unreachable!(),
        };

        let (bg, alpha) = if self.disabled {
            fg = theme.text_muted;
            (theme.surface_recessed, 150u8)
        } else if pressed {
            let a = if effective_variant == ButtonVariant::Ghost {
                188
            } else {
                base_alpha.max(225)
            };
            (blend_rgb(base_bg, RgbColor::new(0, 0, 0), 44), a)
        } else if hov_t > 0 {
            let hov_bg = match effective_variant {
                ButtonVariant::Primary => blend_rgb(base_bg, RgbColor::new(255, 255, 255), 42),
                ButtonVariant::Danger => blend_rgb(base_bg, RgbColor::new(255, 255, 255), 42),
                ButtonVariant::Secondary | ButtonVariant::Ghost => {
                    if theme.is_light() {
                        blend_rgb(base_bg, theme.accent, 34)
                    } else {
                        blend_rgb(base_bg, theme.accent, 46)
                    }
                }
                ButtonVariant::Toggle { .. } => unreachable!(),
            };
            let target_alpha = match effective_variant {
                ButtonVariant::Ghost => 172,
                _ => base_alpha.max(225),
            };
            (
                blend_rgb_u8(base_bg, hov_bg, hov_t),
                lerp_u8(base_alpha, target_alpha, hov_t),
            )
        } else {
            (base_bg, base_alpha)
        };

        let eff_alpha = modulate_alpha(alpha, opacity);
        if eff_alpha > 0 {
            comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 9, bg, eff_alpha);
        }

        if opacity >= 72 {
            let tw = Compositor::measure_text_px(self.label);
            let tx = r.x + ((r.w - tw) / 2).max(6);
            let ty = r.y + ((r.h - 16) / 2).max(2) + if pressed { 1 } else { 0 };
            comp.draw_text_clipped(tx, ty, self.label, fg, (r.w - 10).max(0));
        }
    }
}
