//! # Artan UI Unified Layout Component (`artan-ui/src/kit/layout.rs`)

use crate::color::Rect;

/// Orientation axis for [`Layout`] and [`crate::kit::card::Divider`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutDirection {
    Vertical,
    Horizontal,
}

/// Unified Artan UI layout cursor supporting both `Vertical` and `Horizontal` flow.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    direction: LayoutDirection,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    right: i32,
    bottom: i32,
    gap: i32,
}

impl Layout {
    #[inline]
    pub const fn new(direction: LayoutDirection, bounds: Rect, gap: i32) -> Self {
        Self {
            direction,
            x: bounds.x,
            y: bounds.y,
            w: bounds.w,
            h: bounds.h,
            right: bounds.right(),
            bottom: bounds.bottom(),
            gap,
        }
    }

    #[inline]
    pub const fn vertical(bounds: Rect, gap: i32) -> Self {
        Self::new(LayoutDirection::Vertical, bounds, gap)
    }

    #[inline]
    pub const fn horizontal(bounds: Rect, gap: i32) -> Self {
        Self::new(LayoutDirection::Horizontal, bounds, gap)
    }

    /// Allocates the next cell of `size` pixels along the active axis.
    #[inline]
    pub fn next(&mut self, size: i32) -> Rect {
        let s = if size > 0 { size } else { 0 };
        match self.direction {
            LayoutDirection::Vertical => {
                let r = Rect::new(self.x, self.y, self.w, s);
                self.y += size + self.gap;
                r
            }
            LayoutDirection::Horizontal => {
                let r = Rect::new(self.x, self.y, s, self.h);
                self.x += size + self.gap;
                r
            }
        }
    }

    /// Advances the layout cursor by `extra` pixels along the active axis.
    #[inline]
    pub fn space(&mut self, extra: i32) {
        match self.direction {
            LayoutDirection::Vertical => self.y += extra,
            LayoutDirection::Horizontal => self.x += extra,
        }
    }

    /// Allocates all remaining unconsumed space inside the original `bounds`.
    #[inline]
    pub fn remaining(&self) -> Rect {
        match self.direction {
            LayoutDirection::Vertical => {
                let rem_h = self.bottom - self.y;
                Rect::new(self.x, self.y, self.w, if rem_h > 0 { rem_h } else { 0 })
            }
            LayoutDirection::Horizontal => {
                let rem_w = self.right - self.x;
                Rect::new(self.x, self.y, if rem_w > 0 { rem_w } else { 0 }, self.h)
            }
        }
    }

    /// Returns slice `idx` of `count` equal segments dividing `bounds` along `direction`.
    #[inline]
    pub const fn split_equal(
        direction: LayoutDirection,
        bounds: Rect,
        count: usize,
        idx: usize,
        gap: i32,
    ) -> Rect {
        let c = if count == 0 { 1 } else { count as i32 };
        let total_gap = gap * (c - 1);
        match direction {
            LayoutDirection::Horizontal => {
                let cell_w = (bounds.w - total_gap) / c;
                let x = bounds.x + (idx as i32) * (cell_w + gap);
                let w = if idx + 1 == count {
                    bounds.right() - x
                } else {
                    cell_w
                };
                Rect::new(x, bounds.y, if w > 0 { w } else { 0 }, bounds.h)
            }
            LayoutDirection::Vertical => {
                let cell_h = (bounds.h - total_gap) / c;
                let y = bounds.y + (idx as i32) * (cell_h + gap);
                let h = if idx + 1 == count {
                    bounds.bottom() - y
                } else {
                    cell_h
                };
                Rect::new(bounds.x, y, bounds.w, if h > 0 { h } else { 0 })
            }
        }
    }
}
