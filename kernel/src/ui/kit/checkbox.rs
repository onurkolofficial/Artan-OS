//! # Artan UI CheckBox & ToggleSwitch Widgets (`kernel/src/ui/kit/checkbox.rs`)
//!
//! Provides two native boolean controls:
//! - [`CheckBox`]: Rounded `18x18` glass box with crisp pixel-stroked checkmark + label.
//! - [`ToggleSwitch`]: Fluent/modern `38x20` pill switch with sliding thumb knob + label.

use crate::framebuffer::RgbColor;
use crate::ui::compositor::Compositor;
use crate::ui::kit::{blend_rgb, draw_checkmark, offset_rect, UiContext, WidgetEvent, WidgetId};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

/// Interactive checkbox widget with label and vector checkmark.
#[derive(Debug, Clone, Copy)]
pub struct CheckBox<'a> {
    pub id: WidgetId,
    pub rect: Rect,
    pub label: &'a str,
    pub checked: bool,
    pub disabled: bool,
}

impl<'a> CheckBox<'a> {
    /// Creates an enabled checkbox occupying `rect`.
    #[inline]
    pub const fn new(id: WidgetId, rect: Rect, label: &'a str, checked: bool) -> Self {
        Self {
            id,
            rect,
            label,
            checked,
            disabled: false,
        }
    }

    /// Processes mouse hover and click-to-toggle inside `self.rect`.
    pub fn handle_mouse(&self, ui: &mut UiContext, ev: AppMouseEvent) -> WidgetEvent {
        if self.disabled {
            return WidgetEvent::None;
        }
        let inside = self.rect.contains(ev.x, ev.y);
        if inside {
            ui.note_hover(self.id);
        }
        if ev.left_pressed && inside {
            ui.set_focus(Some(self.id));
            ui.mark_dirty();
            return WidgetEvent::Toggled(!self.checked);
        }
        WidgetEvent::None
    }

    /// Renders the checkbox box, checkmark, and adjacent text label.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, ui: &UiContext, ox: i32, oy: i32) {
        let r = offset_rect(self.rect, ox, oy);
        if r.w <= 0 || r.h <= 0 {
            return;
        }

        let hovered = !self.disabled && ui.is_hovered(self.id);
        let box_sz = 18;
        let bx = r.x;
        let by = r.y + ((r.h - box_sz) / 2).max(0);

        let (bg, border) = if self.checked {
            let base = if hovered {
                blend_rgb(theme.accent, RgbColor::new(255, 255, 255), 32)
            } else {
                theme.accent
            };
            (base, theme.border_active)
        } else {
            let base = if theme.is_light() {
                RgbColor::new(255, 255, 255)
            } else {
                theme.canvas
            };
            (
                if hovered {
                    blend_rgb(base, theme.accent, 26)
                } else {
                    base
                },
                if hovered {
                    theme.border_active
                } else {
                    theme.border_inactive
                },
            )
        };

        comp.fill_rounded_rect_alpha(bx, by, box_sz, box_sz, 4, bg, 236);
        comp.stroke_rect(bx, by, box_sz, box_sz, border);

        if self.checked {
            draw_checkmark(comp, bx + 3, by + 4, RgbColor::new(255, 255, 255));
        }

        let text_x = bx + box_sz + 8;
        let text_y = r.y + ((r.h - 16) / 2).max(0);
        let fg = if self.disabled {
            theme.text_muted
        } else {
            theme.text_primary
        };
        comp.draw_text_clipped(text_x, text_y, self.label, fg, (r.right() - text_x).max(0));
    }
}

/// Modern pill-shaped sliding toggle switch (`38x20`) with descriptive label.
#[derive(Debug, Clone, Copy)]
pub struct ToggleSwitch<'a> {
    pub id: WidgetId,
    pub rect: Rect,
    pub label: &'a str,
    pub checked: bool,
    pub disabled: bool,
}

impl<'a> ToggleSwitch<'a> {
    /// Creates an enabled pill toggle switch occupying `rect`.
    #[inline]
    pub const fn new(id: WidgetId, rect: Rect, label: &'a str, checked: bool) -> Self {
        Self {
            id,
            rect,
            label,
            checked,
            disabled: false,
        }
    }

    /// Processes hover and click-to-toggle anywhere inside `self.rect`.
    pub fn handle_mouse(&self, ui: &mut UiContext, ev: AppMouseEvent) -> WidgetEvent {
        if self.disabled {
            return WidgetEvent::None;
        }
        let inside = self.rect.contains(ev.x, ev.y);
        if inside {
            ui.note_hover(self.id);
        }
        if ev.left_pressed && inside {
            ui.set_focus(Some(self.id));
            ui.mark_dirty();
            return WidgetEvent::Toggled(!self.checked);
        }
        WidgetEvent::None
    }

    /// Renders the pill track, circular thumb knob, and left-aligned label.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, ui: &UiContext, ox: i32, oy: i32) {
        let r = offset_rect(self.rect, ox, oy);
        if r.w <= 0 || r.h <= 0 {
            return;
        }

        let hovered = !self.disabled && ui.is_hovered(self.id);
        let pill_w = 38;
        let pill_h = 20;
        let px = r.right() - pill_w;
        let py = r.y + ((r.h - pill_h) / 2).max(0);

        // Label on the left side
        let ty = r.y + ((r.h - 16) / 2).max(0);
        let fg = if self.disabled {
            theme.text_muted
        } else {
            theme.text_primary
        };
        comp.draw_text_clipped(r.x, ty, self.label, fg, (px - r.x - 8).max(0));

        // Pill track
        let track_col = if self.checked {
            if hovered {
                blend_rgb(theme.accent, RgbColor::new(255, 255, 255), 30)
            } else {
                theme.accent
            }
        } else if hovered {
            blend_rgb(theme.surface_alt, theme.border_active, 56)
        } else {
            theme.surface_alt
        };
        comp.fill_rounded_rect_alpha(px, py, pill_w, pill_h, 10, track_col, 236);

        // Knob thumb (`14x14` rounded pill)
        let knob_sz = 14;
        let knob_x = if self.checked {
            px + pill_w - knob_sz - 3
        } else {
            px + 3
        };
        let knob_y = py + 3;
        let knob_col = if self.checked || !theme.is_light() {
            RgbColor::new(255, 255, 255)
        } else {
            theme.text_primary
        };
        comp.fill_rounded_rect_alpha(knob_x, knob_y, knob_sz, knob_sz, 7, knob_col, 255);
    }
}
