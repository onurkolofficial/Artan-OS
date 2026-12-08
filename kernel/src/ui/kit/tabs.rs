//! # Artan UI TabBar Widget (`kernel/src/ui/kit/tabs.rs`)
//!
//! Segmented frosted-glass tab switcher supporting arbitrary tab labels, hover
//! highlighting, active accent pill + bottom indicator bar, and click selection.

use crate::framebuffer::RgbColor;
use crate::ui::compositor::{Compositor, UI_CHAR_W};
use crate::ui::kit::{blend_rgb, offset_rect, UiContext, WidgetEvent, WidgetId};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

/// Segmented Artan UI tab bar occupying `rect`.
pub struct TabBar<'a> {
    /// Base [`WidgetId`]; each tab `i` uses hover id `base_id + i as u16`.
    pub base_id: WidgetId,
    pub rect: Rect,
    pub labels: &'a [&'a str],
    pub active: usize,
}

impl<'a> TabBar<'a> {
    /// Creates a `TabBar` with `labels` and currently selected index `active`.
    #[inline]
    pub const fn new(base_id: WidgetId, rect: Rect, labels: &'a [&'a str], active: usize) -> Self {
        Self {
            base_id,
            rect,
            labels,
            active,
        }
    }

    fn tab_rect(&self, idx: usize) -> Rect {
        let n = self.labels.len().max(1) as i32;
        let inner_w = (self.rect.w - 6).max(1);
        let gap = 4;
        let seg_w = ((inner_w - gap * (n - 1)) / n).max(24);
        let x = self.rect.x + 3 + (idx as i32) * (seg_w + gap);
        let w = if idx + 1 == self.labels.len() {
            (self.rect.right() - 3 - x).max(seg_w)
        } else {
            seg_w
        };
        Rect::new(x, self.rect.y + 3, w, (self.rect.h - 6).max(16))
    }

    /// Processes mouse hover and tab-switching clicks in client coordinates.
    pub fn handle_mouse(&self, ui: &mut UiContext, ev: AppMouseEvent) -> WidgetEvent {
        for idx in 0..self.labels.len() {
            let tr = self.tab_rect(idx);
            if tr.contains(ev.x, ev.y) {
                let tid = self.base_id.wrapping_add(idx as WidgetId);
                ui.note_hover(tid);
                if ev.left_pressed {
                    ui.set_focus(Some(tid));
                    ui.open_popup = None;
                    if idx != self.active {
                        ui.mark_dirty();
                        return WidgetEvent::Selected(idx);
                    }
                    return WidgetEvent::Redraw;
                }
            }
        }
        WidgetEvent::None
    }

    /// Renders the recessed tab strip container and each segmented tab button.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, ui: &UiContext, ox: i32, oy: i32) {
        let r = offset_rect(self.rect, ox, oy);
        if r.w <= 8 || r.h <= 8 {
            return;
        }

        comp.fill_rounded_rect_alpha(
            r.x,
            r.y,
            r.w,
            r.h,
            6,
            theme.surface_recessed,
            if theme.is_light() { 226 } else { 216 },
        );
        comp.stroke_rect(r.x, r.y, r.w, r.h, theme.border_inactive);

        for (idx, &lbl) in self.labels.iter().enumerate() {
            let tr = offset_rect(self.tab_rect(idx), ox, oy);
            let tid = self.base_id.wrapping_add(idx as WidgetId);
            let is_active = idx == self.active;
            let is_hovered = ui.is_hovered(tid);

            if is_active {
                comp.fill_rounded_rect_alpha(tr.x, tr.y, tr.w, tr.h, 4, theme.accent, 236);
                comp.fill_rect_alpha(
                    tr.x + 6,
                    tr.bottom() - 2,
                    (tr.w - 12).max(0),
                    2,
                    RgbColor::new(255, 255, 255),
                    190,
                );
            } else if is_hovered {
                let hcol = blend_rgb(theme.surface_alt, theme.accent, 34);
                comp.fill_rounded_rect_alpha(tr.x, tr.y, tr.w, tr.h, 4, hcol, 200);
            }

            let fg = if is_active {
                RgbColor::new(255, 255, 255)
            } else if is_hovered {
                theme.text_primary
            } else {
                theme.text_muted
            };
            let tw = (lbl.len() as i32) * UI_CHAR_W;
            let tx = tr.x + ((tr.w - tw) / 2).max(4);
            let ty = tr.y + ((tr.h - 16) / 2).max(1);
            comp.draw_text_clipped(tx, ty, lbl, fg, (tr.w - 8).max(0));
        }
    }
}
