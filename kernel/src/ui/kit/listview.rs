//! # Artan UI ListView Widget (`kernel/src/ui/kit/listview.rs`)
//!
//! Scrollable multi-row list container with:
//! - Primary title + optional right-aligned badge column per [`ListItem`],
//! - Proportional vertical scrollbar with track click & continuous thumb dragging,
//! - Hover row highlight, selected row accent bar, and `Up` / `Down` / `Enter` keyboard nav.

#![allow(dead_code)]

use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::keyboard::{KEY_DOWN, KEY_END, KEY_HOME, KEY_UP};
use crate::framebuffer::RgbColor;
use crate::ui::compositor::{Compositor, UI_CHAR_W};
use crate::ui::kit::{offset_rect, UiContext, WidgetEvent, WidgetId};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

const ROW_H: i32 = 24;
const SCROLLBAR_W: i32 = 12;

/// Single entry inside a [`ListView`].
#[derive(Clone)]
pub struct ListItem {
    pub title: String,
    pub badge: String,
    pub accent: bool,
}

impl ListItem {
    /// Creates a standard list row with title and optional right-side badge.
    pub fn new(title: impl Into<String>, badge: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            badge: badge.into(),
            accent: false,
        }
    }

    /// Marks this row's title with the semantic accent color (e.g., directories or active tags).
    pub fn accented(mut self) -> Self {
        self.accent = true;
        self
    }
}

/// Stateful scrollable Artan UI list box.
pub struct ListView {
    pub id: WidgetId,
    pub items: Vec<ListItem>,
    pub selected: Option<usize>,
    pub scroll_top: usize,
    hovered_row: Option<usize>,
    dragging_thumb: bool,
}

impl ListView {
    /// Creates an empty `ListView` bound to `id`.
    pub fn new(id: WidgetId) -> Self {
        Self {
            id,
            items: Vec::new(),
            selected: None,
            scroll_top: 0,
            hovered_row: None,
            dragging_thumb: false,
        }
    }

    /// Replaces the item collection while clamping selection and scroll offset cleanly.
    pub fn set_items(&mut self, items: Vec<ListItem>) {
        self.items = items;
        if let Some(sel) = self.selected {
            if sel >= self.items.len() {
                self.selected = if self.items.is_empty() {
                    None
                } else {
                    Some(self.items.len() - 1)
                };
            }
        }
        if self.scroll_top >= self.items.len() {
            self.scroll_top = 0;
        }
    }

    /// Selects `idx` and scrolls the viewport so the item is visible.
    pub fn select(&mut self, idx: usize, rect: Rect) {
        if idx < self.items.len() {
            self.selected = Some(idx);
            self.ensure_visible(idx, Self::visible_rows(rect));
        }
    }

    fn visible_rows(rect: Rect) -> usize {
        ((rect.h - 8).max(ROW_H) / ROW_H) as usize
    }

    fn max_scroll(&self, vis: usize) -> usize {
        self.items.len().saturating_sub(vis)
    }

    fn ensure_visible(&mut self, idx: usize, vis: usize) {
        let v = vis.max(1);
        if idx < self.scroll_top {
            self.scroll_top = idx;
        } else if idx >= self.scroll_top + v {
            self.scroll_top = idx + 1 - v;
        }
        let max_s = self.max_scroll(v);
        if self.scroll_top > max_s {
            self.scroll_top = max_s;
        }
    }

    fn scrollbar_rect(rect: Rect) -> Rect {
        Rect::new(rect.right() - SCROLLBAR_W - 2, rect.y + 3, SCROLLBAR_W, (rect.h - 6).max(16))
    }

    fn thumb_rect(&self, rect: Rect) -> Rect {
        let sb = Self::scrollbar_rect(rect);
        let vis = Self::visible_rows(rect);
        let total = self.items.len().max(1);
        let thumb_h = ((sb.h as usize * vis) / total).clamp(20, sb.h as usize) as i32;
        let max_s = self.max_scroll(vis).max(1);
        let travel = (sb.h - thumb_h).max(0);
        let ty = sb.y + ((self.scroll_top.min(max_s) as i32 * travel) / max_s as i32);
        Rect::new(sb.x + 2, ty, sb.w - 4, thumb_h)
    }

    /// Processes row hover, row click selection, and scrollbar track/thumb dragging.
    pub fn handle_mouse(&mut self, ui: &mut UiContext, rect: Rect, ev: AppMouseEvent) -> WidgetEvent {
        let inside = rect.contains(ev.x, ev.y);
        let vis = Self::visible_rows(rect);
        let has_sb = self.items.len() > vis;
        let sb = Self::scrollbar_rect(rect);

        if inside {
            ui.note_hover(self.id);
            if ev.scroll_y != 0 && has_sb {
                let max_s = self.max_scroll(vis);
                let next_top = if ev.scroll_y > 0 {
                    self.scroll_top.saturating_add(ev.scroll_y as usize).min(max_s)
                } else {
                    self.scroll_top.saturating_sub((-ev.scroll_y) as usize)
                };
                if next_top != self.scroll_top {
                    self.scroll_top = next_top;
                    ui.mark_dirty();
                    return WidgetEvent::Redraw;
                }
            }
        }

        // Ongoing scrollbar thumb drag
        if self.dragging_thumb {
            if ev.left_held && has_sb {
                let max_s = self.max_scroll(vis);
                let rel = (ev.y - sb.y).clamp(0, sb.h.max(1));
                let next_top = ((rel as usize * max_s + (sb.h as usize / 2)) / sb.h.max(1) as usize)
                    .min(max_s);
                if next_top != self.scroll_top {
                    self.scroll_top = next_top;
                    ui.mark_dirty();
                    return WidgetEvent::Redraw;
                }
            }
            if ev.left_released || !ev.left_held {
                self.dragging_thumb = false;
                ui.pressed = None;
                ui.mark_dirty();
                return WidgetEvent::Redraw;
            }
            return WidgetEvent::None;
        }

        // Track row hover diffs cleanly
        let new_hover_row = if inside && (!has_sb || ev.x < sb.x) {
            let r_idx = ((ev.y - rect.y - 4) / ROW_H).max(0) as usize;
            let abs_idx = self.scroll_top + r_idx;
            if abs_idx < self.items.len() && r_idx < vis {
                Some(abs_idx)
            } else {
                None
            }
        } else {
            None
        };

        let mut hover_changed = false;
        if new_hover_row != self.hovered_row {
            self.hovered_row = new_hover_row;
            hover_changed = true;
            ui.mark_dirty();
        }

        if ev.left_pressed && inside {
            ui.set_focus(Some(self.id));
            if has_sb && sb.contains(ev.x, ev.y) {
                self.dragging_thumb = true;
                ui.pressed = Some(self.id);
                let max_s = self.max_scroll(vis);
                let rel = (ev.y - sb.y).clamp(0, sb.h.max(1));
                self.scroll_top = ((rel as usize * max_s) / sb.h.max(1) as usize).min(max_s);
                ui.mark_dirty();
                return WidgetEvent::Redraw;
            }

            if let Some(idx) = new_hover_row {
                self.selected = Some(idx);
                ui.mark_dirty();
                return WidgetEvent::Selected(idx);
            }
        }

        if hover_changed {
            WidgetEvent::Redraw
        } else {
            WidgetEvent::None
        }
    }

    /// Handles `Up` / `Down` / `Home` / `End` / `Enter` keyboard navigation when focused.
    pub fn handle_key(&mut self, ui: &UiContext, rect: Rect, ch: char) -> WidgetEvent {
        if !ui.is_focused(self.id) || self.items.is_empty() {
            return WidgetEvent::None;
        }
        let vis = Self::visible_rows(rect);
        let cur = self.selected.unwrap_or(0);
        match ch {
            KEY_UP => {
                let next = cur.saturating_sub(1);
                self.selected = Some(next);
                self.ensure_visible(next, vis);
                WidgetEvent::Selected(next)
            }
            KEY_DOWN => {
                let next = (cur + 1).min(self.items.len() - 1);
                self.selected = Some(next);
                self.ensure_visible(next, vis);
                WidgetEvent::Selected(next)
            }
            KEY_HOME => {
                self.selected = Some(0);
                self.ensure_visible(0, vis);
                WidgetEvent::Selected(0)
            }
            KEY_END => {
                let last = self.items.len() - 1;
                self.selected = Some(last);
                self.ensure_visible(last, vis);
                WidgetEvent::Selected(last)
            }
            '\n' => {
                if self.selected.is_some() {
                    WidgetEvent::Submitted
                } else {
                    WidgetEvent::None
                }
            }
            _ => WidgetEvent::None,
        }
    }

    /// Renders the list container, visible rows, selection & hover bars, and vertical scrollbar.
    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        ui: &UiContext,
        rect: Rect,
        ox: i32,
        oy: i32,
    ) {
        let r = offset_rect(rect, ox, oy);
        if r.w <= 16 || r.h <= 16 {
            return;
        }

        let focused = ui.is_focused(self.id);
        let bg = if theme.is_light() {
            RgbColor::new(255, 255, 255)
        } else {
            theme.canvas
        };
        comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 9, bg, 224);
        comp.stroke_rounded_rect_alpha(
            r.x,
            r.y,
            r.w,
            r.h,
            9,
            if focused {
                theme.border_active
            } else {
                theme.border_inactive
            },
            if focused { 220 } else { 135 },
        );

        let vis = Self::visible_rows(rect);
        let has_sb = self.items.len() > vis;
        let row_w = (r.w - 8 - if has_sb { SCROLLBAR_W + 4 } else { 0 }).max(16);

        if self.items.is_empty() {
            comp.draw_text_clipped(r.x + 10, r.y + 10, "(Empty list)", theme.text_muted, row_w);
            return;
        }

        let start = self.scroll_top.min(self.items.len().saturating_sub(1));
        for (slot, (abs_idx, item)) in self
            .items
            .iter()
            .enumerate()
            .skip(start)
            .take(vis)
            .enumerate()
        {
            let ry = r.y + 4 + (slot as i32) * ROW_H;
            let is_sel = self.selected == Some(abs_idx);
            let is_hov = self.hovered_row == Some(abs_idx);

            if is_sel {
                comp.fill_rounded_rect_alpha(r.x + 4, ry, row_w, ROW_H - 2, 6, theme.accent, 236);
            } else if is_hov {
                comp.fill_rounded_rect_alpha(r.x + 4, ry, row_w, ROW_H - 2, 6, theme.accent, 54);
                comp.stroke_rounded_rect_alpha(r.x + 4, ry, row_w, ROW_H - 2, 6, theme.accent, 165);
            } else if slot % 2 == 1 {
                comp.fill_rect_alpha(
                    r.x + 4,
                    ry,
                    row_w,
                    ROW_H - 2,
                    theme.surface_recessed,
                    if theme.is_light() { 110 } else { 95 },
                );
            }

            let badge_w = if item.badge.is_empty() {
                0
            } else {
                ((item.badge.len() as i32) * UI_CHAR_W + 10).min(row_w / 2)
            };
            let title_fg = if is_sel {
                if theme.is_light() {
                    RgbColor::new(255, 255, 255)
                } else {
                    RgbColor::new(10, 16, 26)
                }
            } else if item.accent {
                theme.dir_cyan
            } else {
                theme.text_primary
            };
            comp.draw_text_clipped(
                r.x + 10,
                ry + 3,
                &item.title,
                title_fg,
                (row_w - badge_w - 14).max(0),
            );

            if !item.badge.is_empty() {
                let bx = r.x + 4 + row_w - badge_w + 4;
                let badge_fg = if is_sel {
                    RgbColor::new(230, 242, 255)
                } else {
                    theme.text_muted
                };
                comp.draw_text_clipped(bx, ry + 3, &item.badge, badge_fg, (badge_w - 6).max(0));
            }
        }

        // Proportional vertical scrollbar
        if has_sb {
            let sb = offset_rect(Self::scrollbar_rect(rect), ox, oy);
            comp.fill_rounded_rect_alpha(sb.x, sb.y, sb.w, sb.h, 5, theme.surface_recessed, 200);
            let thumb = offset_rect(self.thumb_rect(rect), ox, oy);
            let thumb_col = if self.dragging_thumb {
                theme.accent
            } else {
                theme.border_active
            };
            comp.fill_rounded_rect_alpha(thumb.x, thumb.y, thumb.w, thumb.h, 4, thumb_col, 224);
        }
    }
}
