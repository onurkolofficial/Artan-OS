//! # Artan UI Unified Single-Line Label Component (`artan-ui/src/kit/label.rs`)
//!
//! Single-line semantic text display component shared across Ring 0 kernel
//! overlays and Ring 3 `.artapp` applications, supporting [`TextTone`],
//! [`TextAlign`], integer font scaling, and optional custom color overrides.

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;
use crate::runtime::measure_text;
use crate::state::{TextAlign, TextTone};

/// Semantic single-line text display component (`Label`).
#[derive(Debug, Clone, Copy)]
pub struct Label<'a> {
    pub rect: Rect,
    pub text: &'a str,
    pub tone: TextTone,
    pub align: TextAlign,
    pub scale: i32,
    pub color_override: Option<Color>,
}

impl<'a> Label<'a> {
    #[inline]
    pub const fn new(rect: Rect, text: &'a str) -> Self {
        Self {
            rect,
            text,
            tone: TextTone::Primary,
            align: TextAlign::Left,
            scale: 1,
            color_override: None,
        }
    }

    #[inline]
    pub const fn tone(mut self, tone: TextTone) -> Self {
        self.tone = tone;
        self
    }

    #[inline]
    pub const fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    #[inline]
    pub const fn scale(mut self, scale: i32) -> Self {
        self.scale = if scale > 0 { scale } else { 1 };
        self
    }

    #[inline]
    pub const fn color(mut self, color: Color) -> Self {
        self.color_override = Some(color);
        self
    }

    /// Renders this label offset by `(ox, oy)` (for parent-relative layout containers).
    pub fn render<P: UiPainter>(&self, painter: &mut P, theme: &Theme, ox: i32, oy: i32) {
        let r = self.rect.offset(ox, oy);
        if r.w <= 0 || r.h <= 0 || self.text.is_empty() {
            return;
        }
        let sc = self.scale.max(1);
        let col = self.color_override.unwrap_or_else(|| self.tone.color(theme));
        let glyph_h = 16 * sc;
        let tw = measure_text(self.text, sc);
        let tx = match self.align {
            TextAlign::Left => r.x,
            TextAlign::Center => r.x + ((r.w - tw) / 2).max(0),
            TextAlign::Right => r.x + (r.w - tw).max(0),
        };
        let ty = r.y + ((r.h - glyph_h) / 2).max(0);
        let max_w = (r.right() - tx).max(0);
        if sc == 1 {
            painter.draw_text(tx, ty, self.text, col, max_w);
        } else {
            painter.draw_text_scaled(tx, ty, self.text, col, sc, max_w);
        }
    }

    /// Renders this label directly at `self.rect` without parent offset.
    #[inline]
    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme) {
        self.render(painter, theme, 0, 0);
    }
}

/// Immediate-mode single-line label helper bound to [`TextTone`] and [`TextAlign`].
#[inline]
pub fn draw_label<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    text: &str,
    tone: TextTone,
    align: TextAlign,
) {
    Label::new(rect, text).tone(tone).align(align).draw(painter, theme);
}
