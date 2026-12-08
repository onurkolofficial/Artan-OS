//! # Artan UI Button Widget (`kernel/src/ui/kit/button.rs`)
//!
//! Supports `Primary`, `Secondary`, `Ghost`, `Danger`, and `Toggle { active }`
//! variants with Light/Dark glass styling, hover brightness modulation, press
//! indentation feedback, and release-inside-bounds click activation.

use crate::framebuffer::RgbColor;
use crate::ui::compositor::{Compositor, UI_CHAR_W};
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
        let r = offset_rect(self.rect, ox, oy);
        if r.w <= 0 || r.h <= 0 {
            return;
        }

        let hovered = !self.disabled && ui.is_hovered(self.id);
        let pressed = !self.disabled && ui.is_pressed(self.id) && hovered;

        let effective_variant = match self.variant {
            ButtonVariant::Toggle { active: true } => ButtonVariant::Primary,
            ButtonVariant::Toggle { active: false } => ButtonVariant::Secondary,
            other => other,
        };

        let (mut bg, mut fg, mut border, mut alpha, draw_border) = match effective_variant {
            ButtonVariant::Primary => (
                theme.accent,
                RgbColor::new(255, 255, 255),
                theme.border_active,
                236u8,
                true,
            ),
            ButtonVariant::Secondary => (
                theme.surface_alt,
                theme.text_primary,
                theme.border_inactive,
                if theme.is_light() { 226 } else { 216 },
                true,
            ),
            ButtonVariant::Ghost => (
                theme.surface_alt,
                theme.text_primary,
                theme.border_inactive,
                if hovered || pressed { 176 } else { 0 },
                hovered || pressed,
            ),
            ButtonVariant::Danger => (
                theme.danger_red,
                RgbColor::new(255, 255, 255),
                blend_rgb(theme.danger_red, RgbColor::new(255, 255, 255), 72),
                236,
                true,
            ),
            ButtonVariant::Toggle { .. } => unreachable!(),
        };

        if self.disabled {
            bg = theme.surface_recessed;
            fg = theme.text_muted;
            border = theme.border_inactive;
            alpha = 150;
        } else if pressed {
            bg = blend_rgb(bg, RgbColor::new(0, 0, 0), 42);
            border = theme.border_active;
        } else if hovered {
            let tint_target = if theme.is_light() && effective_variant == ButtonVariant::Secondary {
                theme.accent
            } else {
                RgbColor::new(255, 255, 255)
            };
            bg = blend_rgb(bg, tint_target, 34);
            border = theme.border_active;
        }

        if alpha > 0 {
            comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 5, bg, alpha);
            // Subtle 1px top specular highlight when not pressed
            if !pressed && !self.disabled && r.w > 8 {
                comp.fill_rect_alpha(
                    r.x + 3,
                    r.y + 1,
                    r.w - 6,
                    1,
                    RgbColor::new(255, 255, 255),
                    if theme.is_light() { 110 } else { 42 },
                );
            }
        }

        if draw_border {
            comp.stroke_rect(r.x, r.y, r.w, r.h, border);
        }

        let tw = (self.label.len() as i32) * UI_CHAR_W;
        let tx = r.x + ((r.w - tw) / 2).max(6);
        let ty = r.y + ((r.h - 16) / 2).max(2) + if pressed { 1 } else { 0 };
        comp.draw_text_clipped(tx, ty, self.label, fg, (r.w - 10).max(0));
    }
}
