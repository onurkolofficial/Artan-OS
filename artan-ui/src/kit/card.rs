//! # Artan UI Unified Card & Divider Components (`artan-ui/src/kit/card.rs`)

use crate::color::{Color, Rect, Theme};
use crate::kit::layout::LayoutDirection;
use crate::painter::UiPainter;

/// Renders a luminous translucent frosted-glass card over the compositor's blurred surface.
pub fn draw_card<P: UiPainter>(painter: &mut P, theme: &Theme, rect: Rect, radius: i32) {
    if rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let rad = radius.max(10);
    let fill = if theme.is_light {
        Color::rgb(255, 255, 255)
            .mix(theme.surface, 52)
            .with_alpha(128)
    } else {
        theme.surface_alt.mix(theme.surface, 120).with_alpha(86)
    };
    let rim = if theme.is_light {
        theme.border.with_alpha(64)
    } else {
        Color::rgba(255, 255, 255, 24)
    };
    painter.fill_rounded_rect(rect, rad, fill);
    painter.stroke_rounded_rect(rect, rad, rim);
}

/// Renders a subtle horizontal divider line.
pub fn draw_divider<P: UiPainter>(painter: &mut P, theme: &Theme, x: i32, y: i32, w: i32) {
    if w <= 0 {
        return;
    }
    let c = if theme.is_light {
        theme.border.with_alpha(85)
    } else {
        Color::rgba(255, 255, 255, 28)
    };
    painter.fill_rect(Rect::new(x, y, w, 1), c);
}

/// Declarative `1 px` hairline separator component (`Divider`), horizontal or vertical.
#[derive(Debug, Clone, Copy)]
pub struct Divider {
    pub direction: LayoutDirection,
    pub x: i32,
    pub y: i32,
    pub length: i32,
}

impl Divider {
    #[inline]
    pub const fn new(direction: LayoutDirection, x: i32, y: i32, length: i32) -> Self {
        Self {
            direction,
            x,
            y,
            length,
        }
    }

    #[inline]
    pub const fn horizontal(x: i32, y: i32, width: i32) -> Self {
        Self::new(LayoutDirection::Horizontal, x, y, width)
    }

    #[inline]
    pub const fn vertical(x: i32, y: i32, height: i32) -> Self {
        Self::new(LayoutDirection::Vertical, x, y, height)
    }

    pub fn render<P: UiPainter>(&self, painter: &mut P, theme: &Theme, ox: i32, oy: i32) {
        if self.length <= 0 {
            return;
        }
        let c = if theme.is_light {
            theme.border.with_alpha(160)
        } else {
            Color::rgba(255, 255, 255, 34)
        };
        match self.direction {
            LayoutDirection::Horizontal => {
                painter.fill_rect(Rect::new(ox + self.x, oy + self.y, self.length, 1), c);
            }
            LayoutDirection::Vertical => {
                painter.fill_rect(Rect::new(ox + self.x, oy + self.y, 1, self.length), c);
            }
        }
    }
}
