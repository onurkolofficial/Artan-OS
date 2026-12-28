//! # Artan UI Unified SplitPane Component (`artan-ui/src/kit/splitpane.rs`)
//!
//! Pure-integer resizable two-pane split container ([`SplitOrientation::Horizontal`]
//! or [`SplitOrientation::Vertical`]) with clamped minimum pane extents, smooth
//! pointer-drag resizing, dynamic resize cursor hints, and subtle pill handle.

use artan_shared::cursor_kind;

use crate::color::{Color, Rect, Theme};
use crate::painter::{UiCursorHost, UiPainter};
use crate::state::PointerEvent;

/// Orientation of a [`SplitPane`] divider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitOrientation {
    /// Left and right panes separated by a vertical draggable divider.
    Horizontal,
    /// Top and bottom panes separated by a horizontal draggable divider.
    Vertical,
}

/// Resizable two-pane layout container using pure-integer permille ratio (`0..=1000`).
#[derive(Debug, Clone)]
pub struct SplitPane {
    pub orientation: SplitOrientation,
    /// Split ratio in permille (`500` = 50/50 split).
    pub ratio_permille: i32,
    pub min_first: i32,
    pub min_second: i32,
    pub divider_px: i32,
    dragging: bool,
    hovered: bool,
}

impl SplitPane {
    pub const fn new(orientation: SplitOrientation, ratio_permille: i32) -> Self {
        Self {
            orientation,
            ratio_permille,
            min_first: 80,
            min_second: 80,
            divider_px: 10,
            dragging: false,
            hovered: false,
        }
    }

    pub const fn with_min_sizes(mut self, min_first: i32, min_second: i32) -> Self {
        self.min_first = min_first;
        self.min_second = min_second;
        self
    }

    /// Returns `(first_pane, divider_rect, second_pane)` inside `bounds`.
    pub fn panes(&self, bounds: Rect) -> (Rect, Rect, Rect) {
        let div = self.divider_px.clamp(6, 20);
        match self.orientation {
            SplitOrientation::Horizontal => {
                let avail = (bounds.w - div).max(0);
                let min_a = self.min_first.min(avail / 2);
                let max_a = (avail - self.min_second).max(min_a);
                let first_w = ((avail * self.ratio_permille.clamp(100, 900)) / 1000).clamp(min_a, max_a);
                let second_w = (avail - first_w).max(0);
                let r1 = Rect::new(bounds.x, bounds.y, first_w, bounds.h);
                let rd = Rect::new(bounds.x + first_w, bounds.y, div, bounds.h);
                let r2 = Rect::new(rd.right(), bounds.y, second_w, bounds.h);
                (r1, rd, r2)
            }
            SplitOrientation::Vertical => {
                let avail = (bounds.h - div).max(0);
                let min_a = self.min_first.min(avail / 2);
                let max_a = (avail - self.min_second).max(min_a);
                let first_h = ((avail * self.ratio_permille.clamp(100, 900)) / 1000).clamp(min_a, max_a);
                let second_h = (avail - first_h).max(0);
                let r1 = Rect::new(bounds.x, bounds.y, bounds.w, first_h);
                let rd = Rect::new(bounds.x, bounds.y + first_h, bounds.w, div);
                let r2 = Rect::new(bounds.x, rd.bottom(), bounds.w, second_h);
                (r1, rd, r2)
            }
        }
    }

    /// Returns `true` if the user is actively dragging the divider.
    #[inline]
    pub const fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// Processes pointer events on the split divider, updating `ratio_permille` and cursor shape.
    pub fn interact<H: UiCursorHost>(
        &mut self,
        host: &mut H,
        bounds: Rect,
        ev: PointerEvent,
    ) -> bool {
        let (_, div_r, _) = self.panes(bounds);
        let (mx, my) = ev.coords();
        let over = div_r.contains(mx, my);
        let resize_cursor = match self.orientation {
            SplitOrientation::Horizontal => cursor_kind::RESIZE_H,
            SplitOrientation::Vertical => cursor_kind::RESIZE_V,
        };
        if over || self.dragging {
            host.set_cursor(resize_cursor);
        }

        let prev_hov = self.hovered;
        self.hovered = over;
        let mut dirty = prev_hov != self.hovered;

        match ev {
            PointerEvent::Down { button: 1, .. } if over => {
                self.dragging = true;
                dirty = true;
            }
            PointerEvent::Move { x, y } if self.dragging => {
                let div = self.divider_px.clamp(6, 20);
                let next_ratio = match self.orientation {
                    SplitOrientation::Horizontal => {
                        let avail = (bounds.w - div).max(1);
                        let min_a = self.min_first.min(avail / 2);
                        let max_a = (avail - self.min_second).max(min_a);
                        let pos = (x - bounds.x - div / 2).clamp(min_a, max_a);
                        ((pos * 1000) / avail).clamp(100, 900)
                    }
                    SplitOrientation::Vertical => {
                        let avail = (bounds.h - div).max(1);
                        let min_a = self.min_first.min(avail / 2);
                        let max_a = (avail - self.min_second).max(min_a);
                        let pos = (y - bounds.y - div / 2).clamp(min_a, max_a);
                        ((pos * 1000) / avail).clamp(100, 900)
                    }
                };
                if next_ratio != self.ratio_permille {
                    self.ratio_permille = next_ratio;
                    dirty = true;
                }
            }
            PointerEvent::Up { button: 1, .. } if self.dragging => {
                self.dragging = false;
                dirty = true;
            }
            _ => {}
        }
        dirty
    }

    /// Renders the interactive split divider grip pill inside `bounds`.
    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme, bounds: Rect) {
        let (_, div_r, _) = self.panes(bounds);
        let active = self.dragging || self.hovered;
        let col = if self.dragging {
            theme.accent
        } else if self.hovered {
            theme.accent.with_alpha(180)
        } else if theme.is_light {
            theme.border.with_alpha(120)
        } else {
            Color::rgba(255, 255, 255, 48)
        };
        match self.orientation {
            SplitOrientation::Horizontal => {
                let line_x = div_r.x + div_r.w / 2;
                painter.fill_rect(
                    Rect::new(line_x, div_r.y + 6, 1, (div_r.h - 12).max(4)),
                    theme.border.with_alpha(if active { 110 } else { 55 }),
                );
                let grip_h = 34.min((div_r.h - 16).max(12));
                let grip_w = if active { 4 } else { 3 };
                painter.fill_rounded_rect(
                    Rect::new(
                        div_r.x + (div_r.w - grip_w) / 2,
                        div_r.y + (div_r.h - grip_h) / 2,
                        grip_w,
                        grip_h,
                    ),
                    2,
                    col,
                );
            }
            SplitOrientation::Vertical => {
                let line_y = div_r.y + div_r.h / 2;
                painter.fill_rect(
                    Rect::new(div_r.x + 6, line_y, (div_r.w - 12).max(4), 1),
                    theme.border.with_alpha(if active { 110 } else { 55 }),
                );
                let grip_w = 34.min((div_r.w - 16).max(12));
                let grip_h = if active { 4 } else { 3 };
                painter.fill_rounded_rect(
                    Rect::new(
                        div_r.x + (div_r.w - grip_w) / 2,
                        div_r.y + (div_r.h - grip_h) / 2,
                        grip_w,
                        grip_h,
                    ),
                    2,
                    col,
                );
            }
        }
    }
}
