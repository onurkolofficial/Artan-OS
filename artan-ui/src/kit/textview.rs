//! # Artan UI Unified Multi-Line Read-Only TextView Component (`artan-ui/src/kit/textview.rs`)
//!
//! Pure-integer word-wrapping, scrollable read-only text display component shared
//! across Ring 0 kernel surfaces and Ring 3 `.artapp` applications (about boxes,
//! descriptions, telemetry logs, release notes, and documentation panels).

use alloc::string::String;
use alloc::vec::Vec;

use crate::color::{Color, Rect, Theme};
use crate::kit::card::draw_card;
use crate::kit::scrollview::ScrollState;
use crate::painter::UiPainter;
use crate::runtime::measure_text;
use crate::state::{PointerEvent, TextAlign, TextTone};

/// Word-wraps `text` into display lines fitting within `max_width` pixels (`scale >= 1`).
fn wrap_lines(text: &str, max_width: i32, scale: i32, wrap: bool) -> Vec<String> {
    let mut out = Vec::new();
    let limit = max_width.max(24);
    for raw_line in text.split('\n') {
        if !wrap || raw_line.is_empty() || measure_text(raw_line, scale) <= limit {
            out.push(String::from(raw_line));
            continue;
        }
        let mut current = String::new();
        for word in raw_line.split(' ') {
            if current.is_empty() {
                if measure_text(word, scale) <= limit {
                    current.push_str(word);
                } else {
                    // Break overly long unspaced token cleanly at character boundaries.
                    let mut chunk = String::new();
                    for ch in word.chars() {
                        let mut probe = chunk.clone();
                        probe.push(ch);
                        if !chunk.is_empty() && measure_text(&probe, scale) > limit {
                            out.push(chunk);
                            chunk = String::new();
                        }
                        chunk.push(ch);
                    }
                    current = chunk;
                }
            } else {
                let mut probe = current.clone();
                probe.push(' ');
                probe.push_str(word);
                if measure_text(&probe, scale) <= limit {
                    current = probe;
                } else {
                    out.push(current);
                    current = String::from(word);
                }
            }
        }
        out.push(current);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Multi-line read-only, word-wrapping, scrollable Artan UI [`TextView`] component.
#[derive(Debug, Clone)]
pub struct TextView {
    pub text: String,
    pub tone: TextTone,
    pub align: TextAlign,
    pub scale: i32,
    pub line_height: i32,
    pub padding: i32,
    pub wrap: bool,
    pub show_card: bool,
    pub color_override: Option<Color>,
    pub scroll: ScrollState,
}

impl Default for TextView {
    fn default() -> Self {
        Self::new("")
    }
}

impl TextView {
    /// Creates a new multi-line wrapped [`TextView`] with `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: TextTone::Primary,
            align: TextAlign::Left,
            scale: 1,
            line_height: 20,
            padding: 10,
            wrap: true,
            show_card: false,
            color_override: None,
            scroll: ScrollState::new(),
        }
    }

    #[inline]
    pub fn with_tone(mut self, tone: TextTone) -> Self {
        self.tone = tone;
        self
    }

    #[inline]
    pub fn with_align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    #[inline]
    pub fn with_scale(mut self, scale: i32) -> Self {
        self.scale = scale.max(1);
        self.line_height = (16 * self.scale) + 4;
        self
    }

    #[inline]
    pub fn with_line_height(mut self, line_height: i32) -> Self {
        self.line_height = line_height.max(16);
        self
    }

    #[inline]
    pub fn with_padding(mut self, padding: i32) -> Self {
        self.padding = padding.max(0);
        self
    }

    #[inline]
    pub fn with_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }

    #[inline]
    pub fn with_card(mut self, show_card: bool) -> Self {
        self.show_card = show_card;
        self
    }

    #[inline]
    pub fn with_color(mut self, color: Color) -> Self {
        self.color_override = Some(color);
        self
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.scroll.offset = 0;
    }

    fn content_metrics(&self, rect: Rect) -> (Rect, i32, Vec<String>, bool) {
        let pad = if self.show_card { self.padding.max(8) } else { self.padding };
        let inner = rect.inset(pad, pad);
        let sc = self.scale.max(1);
        let lh = self.line_height.max(16 * sc);
        let probe = wrap_lines(&self.text, inner.w, sc, self.wrap);
        let total_h = (probe.len() as i32) * lh;
        if total_h > inner.h && inner.w > 36 {
            let narrow_w = (inner.w - 14).max(24);
            let lines = wrap_lines(&self.text, narrow_w, sc, self.wrap);
            let final_h = (lines.len() as i32) * lh;
            (Rect::new(inner.x, inner.y, narrow_w, inner.h), final_h, lines, true)
        } else {
            (inner, total_h, probe, false)
        }
    }

    /// Handles scrollbar dragging when content exceeds `rect.h`.
    pub fn interact(&mut self, rect: Rect, ev: PointerEvent) -> bool {
        let (inner, total_h, _, has_sb) = self.content_metrics(rect);
        self.scroll.set_bounds(total_h, inner.h);
        if !has_sb {
            return false;
        }
        let sb = Rect::new(rect.right() - 12, inner.y, 8, inner.h.max(16));
        self.scroll.interact_scrollbar(sb, ev)
    }

    /// Handles mouse-wheel vertical scrolling inside `rect`.
    pub fn on_scroll(&mut self, rect: Rect, delta_y: i32) -> bool {
        let (inner, total_h, _, _) = self.content_metrics(rect);
        self.scroll.set_bounds(total_h, inner.h);
        self.scroll.scroll_wheel(delta_y, self.line_height.max(16) * 2)
    }

    /// Renders this multi-line [`TextView`] clipped cleanly inside `rect`.
    pub fn draw<P: UiPainter>(&mut self, painter: &mut P, theme: &Theme, rect: Rect) {
        if rect.w <= 8 || rect.h <= 8 {
            return;
        }
        if self.show_card {
            draw_card(painter, theme, rect, 10);
        }

        let (inner, total_h, lines, has_sb) = self.content_metrics(rect);
        self.scroll.set_bounds(total_h, inner.h);

        let sc = self.scale.max(1);
        let lh = self.line_height.max(16 * sc);
        let col = self.color_override.unwrap_or_else(|| self.tone.color(theme));
        let glyph_h = 16 * sc;
        let vpad = ((lh - glyph_h) / 2).max(0);

        painter.set_clip(Some(inner));
        for (idx, line) in lines.iter().enumerate() {
            let ly = inner.y + (idx as i32) * lh - self.scroll.offset;
            if ly + lh < inner.y {
                continue;
            }
            if ly > inner.bottom() {
                break;
            }
            if line.is_empty() {
                continue;
            }
            let tw = measure_text(line, sc);
            let tx = match self.align {
                TextAlign::Left => inner.x,
                TextAlign::Center => inner.x + ((inner.w - tw) / 2).max(0),
                TextAlign::Right => inner.x + (inner.w - tw).max(0),
            };
            let max_w = (inner.right() - tx).max(0);
            if sc == 1 {
                painter.draw_text(tx, ly + vpad, line, col, max_w);
            } else {
                painter.draw_text_scaled(tx, ly + vpad, line, col, sc, max_w);
            }
        }
        painter.set_clip(None);

        if has_sb {
            let sb = Rect::new(rect.right() - 12, inner.y, 8, inner.h.max(16));
            self.scroll.draw_scrollbar(painter, theme, sb);
        }
    }
}

/// Immediate-mode multi-line word-wrapped read-only text block helper.
pub fn draw_text_view<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    text: &str,
    tone: TextTone,
) {
    let mut tv = TextView::new(text).with_tone(tone).with_padding(0);
    tv.draw(painter, theme, rect);
}
