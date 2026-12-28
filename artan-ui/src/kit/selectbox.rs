//! # Artan UI SelectBox (Dropdown / ComboBox) Component (`artan-ui/src/kit/selectbox.rs`)
//!
//! Reusable frosted-glass dropdown selector shared across Artan UI apps.
//! Supports downward/upward screen-edge clamping, hover highlight, and active
//! selection checkmark.

use alloc::string::String;

use crate::color::{Color, Rect, Theme};
use crate::keys;
use crate::painter::UiPainter;
use crate::state::PointerEvent;

/// Standard SelectBox trigger height (`38px`).
pub const SELECT_BOX_HEIGHT: i32 = 38;
/// Row height inside an open SelectBox dropdown popup (`36px`).
pub const SELECT_BOX_ITEM_HEIGHT: i32 = 36;
/// Maximum visible rows before scrolling activates inside an open SelectBox popup.
const SELECT_BOX_MAX_VISIBLE: usize = 8;

/// Interactive state for a single [`SelectBox`] dropdown control.
#[derive(Debug, Clone, Default)]
pub struct SelectBox {
    pub open: bool,
    pub selected: usize,
    pub hovered: Option<usize>,
    pub scroll_offset: usize,
}

impl SelectBox {
    pub const fn new(selected: usize) -> Self {
        Self {
            open: false,
            selected,
            hovered: None,
            scroll_offset: 0,
        }
    }

    fn clamp_scroll(&mut self, count: usize) {
        let max_off = count.saturating_sub(SELECT_BOX_MAX_VISIBLE);
        if self.scroll_offset > max_off {
            self.scroll_offset = max_off;
        }
    }

    fn ensure_visible(&mut self, idx: usize, count: usize) {
        if idx < self.scroll_offset {
            self.scroll_offset = idx;
        } else if idx >= self.scroll_offset + SELECT_BOX_MAX_VISIBLE {
            self.scroll_offset = idx + 1 - SELECT_BOX_MAX_VISIBLE;
        }
        self.clamp_scroll(count);
    }

    /// Computes the floating popup list rectangle anchored to `anchor`, flipping
    /// upward cleanly if there is insufficient vertical room below within `bounds`.
    pub fn popup_rect(&self, anchor: Rect, count: usize, bounds: Rect) -> Rect {
        let vis_count = count.clamp(1, 8) as i32;
        let h = vis_count * SELECT_BOX_ITEM_HEIGHT + 10;
        let w = anchor.w.max(160);
        let x = anchor.x.clamp(bounds.x + 6, (bounds.right() - w - 6).max(bounds.x + 6));
        let below_space = bounds.bottom() - anchor.bottom() - 8;
        let y = if below_space >= h || anchor.y - bounds.y < h {
            (anchor.bottom() + 4).min((bounds.bottom() - h - 6).max(bounds.y + 6))
        } else {
            (anchor.y - h - 4).max(bounds.y + 6)
        };
        Rect::new(x, y, w, h)
    }

    /// Handles pointer events for both the trigger header and open dropdown list.
    ///
    /// Returns `(consumed_or_dirty, newly_selected_index)`.
    pub fn interact(
        &mut self,
        anchor: Rect,
        count: usize,
        bounds: Rect,
        ev: PointerEvent,
    ) -> (bool, Option<usize>) {
        let (mx, my) = ev.coords();
        self.clamp_scroll(count);
        if self.open {
            let popup = self.popup_rect(anchor, count, bounds);
            let mut new_hov = None;
            if popup.contains(mx, my) {
                let rel_y = my - (popup.y + 5);
                if rel_y >= 0 {
                    let vis_row = (rel_y / SELECT_BOX_ITEM_HEIGHT) as usize;
                    let idx = self.scroll_offset + vis_row;
                    if vis_row < SELECT_BOX_MAX_VISIBLE && idx < count {
                        new_hov = Some(idx);
                    }
                }
            }
            let hov_changed = self.hovered != new_hov;
            self.hovered = new_hov;

            match ev {
                PointerEvent::Down { button: 1, .. } => {
                    if let Some(idx) = new_hov {
                        self.selected = idx;
                        self.open = false;
                        self.hovered = None;
                        return (true, Some(idx));
                    }
                    self.open = false;
                    self.hovered = None;
                    return (true, None);
                }
                PointerEvent::Move { .. } => {
                    return (hov_changed || popup.contains(mx, my), None);
                }
                PointerEvent::Up { .. } => {
                    return (popup.contains(mx, my), None);
                }
                _ => {
                    self.open = false;
                    self.hovered = None;
                    return (true, None);
                }
            }
        }

        if matches!(ev, PointerEvent::Down { button: 1, .. }) && anchor.contains(mx, my) {
            self.open = true;
            let sel = self.selected.min(count.saturating_sub(1));
            self.hovered = if count > 0 { Some(sel) } else { None };
            self.ensure_visible(sel, count);
            return (true, None);
        }
        (false, None)
    }

    /// Handles mouse-wheel scrolling inside an open SelectBox popup (`count > 8`).
    pub fn on_scroll(
        &mut self,
        anchor: Rect,
        count: usize,
        bounds: Rect,
        mx: i32,
        my: i32,
        delta_y: i32,
    ) -> bool {
        if !self.open || count <= SELECT_BOX_MAX_VISIBLE {
            return false;
        }
        let popup = self.popup_rect(anchor, count, bounds);
        if !popup.contains(mx, my) {
            return false;
        }
        let max_off = count.saturating_sub(SELECT_BOX_MAX_VISIBLE);
        let prev = self.scroll_offset;
        if delta_y < 0 {
            self.scroll_offset = (self.scroll_offset + 2).min(max_off);
        } else if delta_y > 0 {
            self.scroll_offset = self.scroll_offset.saturating_sub(2);
        }
        self.scroll_offset != prev
    }

    /// Handles keyboard navigation (`Up`/`Down`/`Enter`/`Esc`) while the dropdown is open.
    pub fn on_key(&mut self, count: usize, ch: char) -> (bool, Option<usize>) {
        if !self.open || count == 0 {
            return (false, None);
        }
        match ch {
            keys::ESC => {
                self.open = false;
                self.hovered = None;
                (true, None)
            }
            keys::UP => {
                let cur = self.hovered.unwrap_or(self.selected.min(count - 1));
                let next = if cur > 0 { cur - 1 } else { count - 1 };
                self.hovered = Some(next);
                self.ensure_visible(next, count);
                (true, None)
            }
            keys::DOWN => {
                let cur = self.hovered.unwrap_or(self.selected.min(count - 1));
                let next = (cur + 1) % count;
                self.hovered = Some(next);
                self.ensure_visible(next, count);
                (true, None)
            }
            keys::ENTER => {
                let idx = self.hovered.unwrap_or(self.selected).min(count - 1);
                self.selected = idx;
                self.open = false;
                self.hovered = None;
                (true, Some(idx))
            }
            _ => (false, None),
        }
    }

    /// Draws the closed/open trigger pill showing `current_label` and a directional chevron.
    pub fn draw_header<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        anchor: Rect,
        current_label: &str,
        hovered: bool,
    ) {
        let bg = if self.open {
            theme.accent.with_alpha(if theme.is_light { 34 } else { 44 })
        } else if hovered {
            if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(228)
            } else {
                theme.surface_alt.mix(theme.accent, 28).with_alpha(190)
            }
        } else if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(196)
        } else {
            theme.surface_alt.with_alpha(156)
        };
        let border = if self.open {
            theme.accent.with_alpha(180)
        } else if hovered {
            theme.accent.with_alpha(110)
        } else {
            theme.border.with_alpha(if theme.is_light { 118 } else { 76 })
        };
        painter.fill_rounded_rect(anchor, 10, bg);
        painter.stroke_rounded_rect(anchor, 10, border);

        let text_max = (anchor.w - 38).max(24);
        painter.draw_text(
            anchor.x + 12,
            anchor.y + (anchor.h - 16) / 2,
            current_label,
            theme.text_primary,
            text_max,
        );

        // Vector chevron (`v` when closed, `^` when open)
        let cx = anchor.right() - 16;
        let cy = anchor.y + anchor.h / 2;
        let chev_c = if self.open || hovered {
            theme.accent
        } else {
            theme.text_muted
        };
        if self.open {
            for k in 0..4 {
                painter.fill_rect(Rect::new(cx - 4 + k, cy + 2 - k, 2, 2), chev_c);
                painter.fill_rect(Rect::new(cx + 3 - k, cy + 2 - k, 2, 2), chev_c);
            }
        } else {
            for k in 0..4 {
                painter.fill_rect(Rect::new(cx - 4 + k, cy - 2 + k, 2, 2), chev_c);
                painter.fill_rect(Rect::new(cx + 3 - k, cy - 2 + k, 2, 2), chev_c);
            }
        }
    }

    /// Draws the floating dropdown list popup when `self.open == true`.
    /// Call this after unclipping the scroll viewport so the popup floats freely above content.
    pub fn draw_popup<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        anchor: Rect,
        items: &[String],
        bounds: Rect,
    ) {
        if !self.open || items.is_empty() {
            return;
        }
        let popup = self.popup_rect(anchor, items.len(), bounds);
        let menu_alpha = if theme.is_light {
            theme.launcher_alpha.saturating_add(12).min(255)
        } else {
            theme.launcher_alpha
        };
        painter.draw_soft_shadow(popup, 10, 10, theme.shadow_focused);
        painter.draw_glass_rect(
            popup,
            10,
            theme.surface.with_alpha(menu_alpha),
            theme.border.with_alpha(150),
            255,
            theme.is_light,
        );

        let max_off = items.len().saturating_sub(SELECT_BOX_MAX_VISIBLE);
        let scroll = self.scroll_offset.min(max_off);
        let has_sb = items.len() > SELECT_BOX_MAX_VISIBLE;
        let row_w = if has_sb { popup.w - 16 } else { popup.w - 10 };

        let mut y = popup.y + 5;
        for (i, label) in items.iter().enumerate().skip(scroll).take(SELECT_BOX_MAX_VISIBLE) {
            let row = Rect::new(popup.x + 5, y + 1, row_w, SELECT_BOX_ITEM_HEIGHT - 2);
            let is_sel = i == self.selected;
            let is_hov = self.hovered == Some(i);
            if is_hov {
                painter.fill_rounded_rect(
                    row,
                    8,
                    theme.accent.with_alpha(if theme.is_light { 44 } else { 62 }),
                );
            } else if is_sel {
                painter.fill_rounded_rect(
                    row,
                    8,
                    theme.accent.with_alpha(if theme.is_light { 24 } else { 32 }),
                );
            }
            let fg = if is_sel {
                if theme.is_light {
                    theme.accent.darken(16)
                } else {
                    theme.accent.lighten(26)
                }
            } else {
                theme.text_primary
            };
            painter.draw_text(
                row.x + 12,
                row.y + (row.h - 16) / 2,
                label,
                fg,
                (row.w - 34).max(20),
            );
            if is_sel {
                let cx = row.right() - 16;
                let cy = row.y + row.h / 2;
                for k in 0..3 {
                    painter.fill_rect(Rect::new(cx - 4 + k, cy + k, 2, 2), theme.accent);
                }
                for k in 0..6 {
                    painter.fill_rect(Rect::new(cx - 1 + k, cy + 2 - k, 2, 2), theme.accent);
                }
            }
            y += SELECT_BOX_ITEM_HEIGHT;
        }

        if has_sb {
            let track = Rect::new(popup.right() - 8, popup.y + 6, 4, (popup.h - 12).max(16));
            let thumb_h = ((SELECT_BOX_MAX_VISIBLE as i32 * track.h) / (items.len() as i32).max(1))
                .clamp(18, track.h);
            let thumb_y = track.y + ((scroll as i32) * (track.h - thumb_h)) / (max_off as i32).max(1);
            painter.fill_rounded_rect(track, 2, theme.border.with_alpha(65));
            painter.fill_rounded_rect(
                Rect::new(track.x, thumb_y, track.w, thumb_h),
                2,
                theme.text_muted.with_alpha(150),
            );
        }
    }
}
