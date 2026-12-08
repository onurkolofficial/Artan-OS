//! # Artan UI SelectBox (Dropdown) Widget (`kernel/src/ui/kit/selectbox.rs`)
//!
//! Frosted-glass dropdown combo box with a two-phase z-layer protocol:
//! 1. Call `handle_overlay_mouse` **before** sibling widgets when `is_open(ui)` is true,
//!    so clicks on the floating popup menu never leak into controls underneath.
//! 2. Call `render_overlay` **after** sibling widgets so the frosted dropdown menu
//!    floats crisply above the rest of the window client area.

use crate::drivers::keyboard::{KEY_DOWN, KEY_UP};
use crate::framebuffer::RgbColor;
use crate::ui::compositor::Compositor;
use crate::ui::effects::GlassStyle;
use crate::ui::kit::{blend_rgb, draw_chevron, offset_rect, UiContext, WidgetEvent, WidgetId};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

const OPTION_ROW_H: i32 = 24;

/// Dropdown combo box over a slice of static or owned option labels.
pub struct SelectBox<'a, S: AsRef<str>> {
    pub id: WidgetId,
    pub rect: Rect,
    pub options: &'a [S],
    pub selected: usize,
}

impl<'a, S: AsRef<str>> SelectBox<'a, S> {
    /// Creates a `SelectBox` displaying `options[selected]`.
    #[inline]
    pub const fn new(id: WidgetId, rect: Rect, options: &'a [S], selected: usize) -> Self {
        Self {
            id,
            rect,
            options,
            selected,
        }
    }

    /// Returns `true` when this dropdown's popup menu is currently open.
    #[inline]
    pub const fn is_open(&self, ui: &UiContext) -> bool {
        matches!(ui.open_popup, Some(pid) if pid == self.id)
    }

    fn popup_rect(&self, client_h: i32) -> Rect {
        let count = self.options.len().min(7) as i32;
        let h = (count * OPTION_ROW_H + 6).max(28);
        let below_y = self.rect.bottom() + 2;
        let y = if below_y + h <= client_h - 4 {
            below_y
        } else {
            (self.rect.y - h - 2).max(2)
        };
        Rect::new(self.rect.x, y, self.rect.w, h)
    }

    /// Intercepts mouse events while the dropdown popup is open (`true` if event was consumed).
    pub fn handle_overlay_mouse(
        &self,
        ui: &mut UiContext,
        ev: AppMouseEvent,
    ) -> (bool, WidgetEvent) {
        if !self.is_open(ui) {
            return (false, WidgetEvent::None);
        }

        let popup = self.popup_rect(ev.client_h);
        if popup.contains(ev.x, ev.y) {
            ui.note_hover(self.id);
            if ev.left_pressed {
                let row = ((ev.y - popup.y - 3) / OPTION_ROW_H).max(0) as usize;
                ui.open_popup = None;
                ui.mark_dirty();
                if row < self.options.len() {
                    return (true, WidgetEvent::Selected(row));
                }
                return (true, WidgetEvent::Redraw);
            }
            // Hovering inside popup tracks highlight smoothly
            ui.mark_dirty();
            return (true, WidgetEvent::Redraw);
        }

        if ev.left_pressed {
            ui.open_popup = None;
            ui.mark_dirty();
            // If clicking the trigger button itself, toggle closed and consume click
            if self.rect.contains(ev.x, ev.y) {
                return (true, WidgetEvent::Redraw);
            }
            return (false, WidgetEvent::Redraw);
        }

        (false, WidgetEvent::None)
    }

    /// Handles mouse hover and opening the dropdown when clicking the main box.
    pub fn handle_mouse(&self, ui: &mut UiContext, ev: AppMouseEvent) -> WidgetEvent {
        let inside = self.rect.contains(ev.x, ev.y);
        if inside {
            ui.note_hover(self.id);
        }
        if ev.left_pressed && inside {
            ui.set_focus(Some(self.id));
            if self.is_open(ui) {
                ui.open_popup = None;
            } else {
                ui.open_popup = Some(self.id);
            }
            ui.mark_dirty();
            return WidgetEvent::Redraw;
        }
        WidgetEvent::None
    }

    /// Handles `Up` / `Down` / `Enter` / `Esc` keyboard selection when focused.
    pub fn handle_key(&self, ui: &mut UiContext, ch: char) -> WidgetEvent {
        if !ui.is_focused(self.id) || self.options.is_empty() {
            return WidgetEvent::None;
        }
        match ch {
            KEY_UP => {
                let next = self.selected.saturating_sub(1);
                if next != self.selected {
                    return WidgetEvent::Selected(next);
                }
                WidgetEvent::None
            }
            KEY_DOWN => {
                let next = (self.selected + 1).min(self.options.len() - 1);
                if next != self.selected {
                    return WidgetEvent::Selected(next);
                }
                WidgetEvent::None
            }
            '\n' | ' ' => {
                ui.open_popup = if self.is_open(ui) { None } else { Some(self.id) };
                WidgetEvent::Redraw
            }
            '\x1b' => {
                if self.is_open(ui) {
                    ui.open_popup = None;
                    WidgetEvent::Redraw
                } else {
                    WidgetEvent::None
                }
            }
            _ => WidgetEvent::None,
        }
    }

    /// Renders the collapsed dropdown trigger button.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, ui: &UiContext, ox: i32, oy: i32) {
        let r = offset_rect(self.rect, ox, oy);
        if r.w <= 8 || r.h <= 8 {
            return;
        }

        let open = self.is_open(ui);
        let hovered = ui.is_hovered(self.id);
        let focused = ui.is_focused(self.id);

        let bg = if hovered && !open {
            blend_rgb(theme.surface_alt, theme.accent, 22)
        } else {
            theme.surface_alt
        };
        let border = if open || focused {
            theme.accent
        } else if hovered {
            theme.border_active
        } else {
            theme.border_inactive
        };

        comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 5, bg, 232);
        comp.stroke_rect(r.x, r.y, r.w, r.h, border);

        let label = self
            .options
            .get(self.selected)
            .map(|s| s.as_ref())
            .unwrap_or("Seciniz...");
        let ty = r.y + ((r.h - 16) / 2).max(2);
        comp.draw_text_clipped(r.x + 8, ty, label, theme.text_primary, (r.w - 28).max(0));

        // Right chevron separator + vector chevron
        comp.fill_rect_alpha(r.right() - 22, r.y + 5, 1, (r.h - 10).max(4), theme.border_inactive, 170);
        draw_chevron(
            comp,
            r.right() - 11,
            r.y + r.h / 2,
            open,
            if open { theme.accent } else { theme.text_muted },
        );
    }

    /// Renders the frosted-glass dropdown menu overlay when `self.is_open(ui)` is true.
    pub fn render_overlay(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        ui: &UiContext,
        ox: i32,
        oy: i32,
        client_h: i32,
        hover_client_pos: Option<(i32, i32)>,
    ) {
        if !self.is_open(ui) {
            return;
        }

        let local_popup = self.popup_rect(client_h);
        let p = offset_rect(local_popup, ox, oy);

        comp.draw_soft_shadow(p.x, p.y, p.w, p.h, 6, 6, theme.shadow_focused);
        comp.draw_glass_surface(
            p.x,
            p.y,
            p.w,
            p.h,
            GlassStyle::popup_menu(theme.surface, theme.border_active, theme.is_light()),
        );

        for (i, opt) in self.options.iter().take(7).enumerate() {
            let row_local = Rect::new(
                local_popup.x + 3,
                local_popup.y + 3 + (i as i32) * OPTION_ROW_H,
                local_popup.w - 6,
                OPTION_ROW_H - 2,
            );
            let rr = offset_rect(row_local, ox, oy);
            let is_sel = i == self.selected;
            let is_hov = hover_client_pos
                .map(|(mx, my)| row_local.contains(mx, my))
                .unwrap_or(false);

            if is_sel {
                comp.fill_rounded_rect_alpha(rr.x, rr.y, rr.w, rr.h, 4, theme.accent, 232);
            } else if is_hov {
                comp.fill_rounded_rect_alpha(rr.x, rr.y, rr.w, rr.h, 4, theme.surface_alt, 224);
            }

            let fg = if is_sel {
                RgbColor::new(255, 255, 255)
            } else {
                theme.text_primary
            };
            comp.draw_text_clipped(rr.x + 8, rr.y + 3, opt.as_ref(), fg, (rr.w - 14).max(0));
        }
    }
}
