//! # Artan UI Unified ScrollView Component (`artan-ui/src/kit/scrollview.rs`)

use crate::color::{Rect, Theme};
use crate::painter::UiPainter;
use crate::state::PointerEvent;

/// Vertical scroll state + interactive thumb/track scrollbar (`ScrollView`).
#[derive(Debug, Clone, Default)]
pub struct ScrollState {
    pub offset: i32,
    pub content_h: i32,
    pub viewport_h: i32,
    dragging: bool,
    drag_grab_y: i32,
}

impl ScrollState {
    pub const fn new() -> Self {
        Self {
            offset: 0,
            content_h: 0,
            viewport_h: 0,
            dragging: false,
            drag_grab_y: 0,
        }
    }

    pub fn set_bounds(&mut self, content_h: i32, viewport_h: i32) {
        self.content_h = content_h.max(0);
        self.viewport_h = viewport_h.max(1);
        self.clamp();
    }

    #[inline]
    pub const fn is_dragging(&self) -> bool {
        self.dragging
    }

    #[inline]
    pub fn max_offset(&self) -> i32 {
        (self.content_h - self.viewport_h).max(0)
    }

    pub fn clamp(&mut self) {
        self.offset = self.offset.clamp(0, self.max_offset());
    }

    /// Scrolls by wheel `delta_y` (`> 0` scrolls down, `< 0` scrolls up) using `step_px`.
    pub fn scroll_wheel(&mut self, delta_y: i32, step_px: i32) -> bool {
        let old = self.offset;
        self.offset = (self.offset + delta_y * step_px).clamp(0, self.max_offset());
        self.offset != old
    }

    pub fn thumb_rect(&self, track: Rect) -> Rect {
        if self.content_h <= self.viewport_h || track.h < 20 {
            return Rect::default();
        }
        let thumb_h = ((track.h as i64 * self.viewport_h as i64) / self.content_h as i64)
            .clamp(24, track.h as i64) as i32;
        let travel = (track.h - thumb_h).max(1);
        let max_off = self.max_offset().max(1);
        let thumb_y = track.y + ((self.offset as i64 * travel as i64) / max_off as i64) as i32;
        Rect::new(track.x + 1, thumb_y, (track.w - 2).max(4), thumb_h)
    }

    pub fn interact_scrollbar(&mut self, track: Rect, ev: PointerEvent) -> bool {
        if self.max_offset() <= 0 {
            self.dragging = false;
            return false;
        }
        let thumb = self.thumb_rect(track);
        match ev {
            PointerEvent::Down { x, y, button: 1 } => {
                if thumb.contains(x, y) {
                    self.dragging = true;
                    self.drag_grab_y = y - thumb.y;
                    return true;
                } else if track.contains(x, y) {
                    let travel = (track.h - thumb.h).max(1);
                    let target_ty = (y - track.y - thumb.h / 2).clamp(0, travel);
                    self.offset =
                        ((target_ty as i64 * self.max_offset() as i64) / travel as i64) as i32;
                    self.clamp();
                    self.dragging = true;
                    self.drag_grab_y = thumb.h / 2;
                    return true;
                }
            }
            PointerEvent::Move { y, .. } if self.dragging => {
                let travel = (track.h - thumb.h).max(1);
                let target_ty = (y - self.drag_grab_y - track.y).clamp(0, travel);
                let next = ((target_ty as i64 * self.max_offset() as i64) / travel as i64) as i32;
                if next != self.offset {
                    self.offset = next;
                    self.clamp();
                    return true;
                }
            }
            PointerEvent::Up { button: 1, .. } if self.dragging => {
                self.dragging = false;
                return true;
            }
            _ => {}
        }
        false
    }

    pub fn draw_scrollbar<P: UiPainter>(&self, painter: &mut P, theme: &Theme, track: Rect) {
        if self.max_offset() <= 0 || track.w < 4 || track.h < 20 {
            return;
        }
        painter.fill_rounded_rect(track, track.w / 2, theme.bg.with_alpha(95));
        let thumb = self.thumb_rect(track);
        if thumb.h > 0 {
            let c = if self.dragging {
                theme.accent
            } else {
                theme.text_muted.with_alpha(155)
            };
            painter.fill_rounded_rect(thumb, (thumb.w / 2).max(2), c);
        }
    }
}
