//! # Artan UI Layout & Surface Components (`kernel/src/ui/kit/layout.rs`)
//!
//! Provides unified layout and visual surface primitives following the standard
//! Artan UI client-relative component convention:
//! - [`Layout`] (`LayoutDirection::Vertical` | `LayoutDirection::Horizontal`):
//!   Allocates sequential cells, spacers, equal splits, and remaining space.
//! - [`Card`]: Frosted-glass or recessed surface container.
//! - [`Label`]: Semantic single-line text label with alignment and tone.
//! - [`Divider`]: Crisp horizontal or vertical hairline separator.

#![allow(dead_code)]

use crate::ui::compositor::Compositor;
use crate::ui::effects::GlassStyle;
use crate::ui::kit::{offset_rect, TextAlign, TextTone};
use crate::ui::theme::{ArtanTheme, Rect};

/// Orientation axis for [`Layout`] and [`Divider`].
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
    /// Creates a new `Layout` inside `bounds` flowing along `direction` with `gap` px spacing.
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

    /// Convenience constructor for `Layout::new(LayoutDirection::Vertical, bounds, gap)`.
    #[inline]
    pub const fn vertical(bounds: Rect, gap: i32) -> Self {
        Self::new(LayoutDirection::Vertical, bounds, gap)
    }

    /// Convenience constructor for `Layout::new(LayoutDirection::Horizontal, bounds, gap)`.
    #[inline]
    pub const fn horizontal(bounds: Rect, gap: i32) -> Self {
        Self::new(LayoutDirection::Horizontal, bounds, gap)
    }

    /// Allocates the next cell of `size` pixels along the active axis (`height` if vertical, `width` if horizontal).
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

    /// Advances the layout cursor by `extra` pixels along the active axis without allocating a cell.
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

    /// Returns slice `idx` of `count` equal segments dividing `bounds` along `direction` with `gap` spacing.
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

/// Visual surface container component (`Card`) supporting frosted-glass and recessed modes.
#[derive(Debug, Clone, Copy)]
pub struct Card {
    pub rect: Rect,
    pub frosted: bool,
    pub highlighted: bool,
}

impl Card {
    /// Creates a recessed `Card` covering client-relative `rect`.
    #[inline]
    pub const fn new(rect: Rect) -> Self {
        Self {
            rect,
            frosted: false,
            highlighted: false,
        }
    }

    /// Enables or disables live frosted backdrop blur on this card.
    #[inline]
    #[allow(dead_code)]
    pub const fn frosted(mut self, frosted: bool) -> Self {
        self.frosted = frosted;
        self
    }

    /// Uses `theme.border_active` when `highlighted` is `true`.
    #[inline]
    #[allow(dead_code)]
    pub const fn highlighted(mut self, highlighted: bool) -> Self {
        self.highlighted = highlighted;
        self
    }

    /// Renders this card at window client origin `(ox, oy)`.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, ox: i32, oy: i32) {
        let r = offset_rect(self.rect, ox, oy);
        if r.w <= 0 || r.h <= 0 {
            return;
        }
        let border = if self.highlighted {
            theme.border_active
        } else {
            theme.border_inactive
        };
        if self.frosted {
            comp.draw_glass_surface(
                r.x,
                r.y,
                r.w,
                r.h,
                GlassStyle::frosted_card(theme.surface_alt, border, theme.is_light()),
            );
        } else {
            comp.fill_rounded_rect_alpha(
                r.x,
                r.y,
                r.w,
                r.h,
                10,
                theme.surface_recessed,
                if theme.is_light() { 210 } else { 188 },
            );
            comp.stroke_rounded_rect_alpha(r.x, r.y, r.w, r.h, 10, border, 135);
        }
    }
}

/// Semantic single-line text display component (`Label`).
#[derive(Debug, Clone, Copy)]
pub struct Label<'a> {
    pub rect: Rect,
    pub text: &'a str,
    pub tone: TextTone,
    pub align: TextAlign,
}

impl<'a> Label<'a> {
    /// Creates a left-aligned `Primary` label covering client-relative `rect`.
    #[inline]
    pub const fn new(rect: Rect, text: &'a str) -> Self {
        Self {
            rect,
            text,
            tone: TextTone::Primary,
            align: TextAlign::Left,
        }
    }

    /// Sets the semantic color tone of this label.
    #[inline]
    pub const fn tone(mut self, tone: TextTone) -> Self {
        self.tone = tone;
        self
    }

    /// Sets the horizontal text alignment inside `self.rect`.
    #[inline]
    #[allow(dead_code)]
    pub const fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Renders the clipped label text at window client origin `(ox, oy)`.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, ox: i32, oy: i32) {
        let r = offset_rect(self.rect, ox, oy);
        if r.w <= 0 || r.h <= 0 {
            return;
        }
        let tw = Compositor::measure_text_px(self.text);
        let tx = match self.align {
            TextAlign::Left => r.x,
            TextAlign::Center => r.x + ((r.w - tw) / 2).max(0),
            TextAlign::Right => r.x + (r.w - tw).max(0),
        };
        let ty = r.y + ((r.h - 16) / 2).max(0);
        let max_w = (r.right() - tx).max(0);
        comp.draw_text_clipped(tx, ty, self.text, self.tone.color(theme), max_w);
    }
}

/// Crisp `1 px` hairline separator component (`Divider`), horizontal or vertical.
#[derive(Debug, Clone, Copy)]
pub struct Divider {
    pub direction: LayoutDirection,
    pub x: i32,
    pub y: i32,
    pub length: i32,
}

impl Divider {
    /// Creates a `Divider` flowing along `direction` starting at client-relative `(x, y)`.
    #[inline]
    pub const fn new(direction: LayoutDirection, x: i32, y: i32, length: i32) -> Self {
        Self {
            direction,
            x,
            y,
            length,
        }
    }

    /// Convenience constructor for a horizontal separator line.
    #[inline]
    pub const fn horizontal(x: i32, y: i32, width: i32) -> Self {
        Self::new(LayoutDirection::Horizontal, x, y, width)
    }

    /// Convenience constructor for a vertical separator line.
    #[inline]
    #[allow(dead_code)]
    pub const fn vertical(x: i32, y: i32, height: i32) -> Self {
        Self::new(LayoutDirection::Vertical, x, y, height)
    }

    /// Renders this `1 px` divider line at window client origin `(ox, oy)`.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, ox: i32, oy: i32) {
        if self.length <= 0 {
            return;
        }
        let alpha = if theme.is_light() { 180 } else { 150 };
        match self.direction {
            LayoutDirection::Horizontal => {
                comp.fill_rect_alpha(ox + self.x, oy + self.y, self.length, 1, theme.border_inactive, alpha);
            }
            LayoutDirection::Vertical => {
                comp.fill_rect_alpha(ox + self.x, oy + self.y, 1, self.length, theme.border_inactive, alpha);
            }
        }
    }
}
