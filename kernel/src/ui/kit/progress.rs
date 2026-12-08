//! # Artan UI ProgressBar Widget (`kernel/src/ui/kit/progress.rs`)
//!
//! Renders rounded glass progress bars supporting both determinate percentage
//! values (`0..=100`) and timer-driven indeterminate shimmer animations.

use alloc::format;

use crate::framebuffer::RgbColor;
use crate::ui::compositor::{Compositor, UI_CHAR_W};
use crate::ui::kit::{blend_rgb, offset_rect};
use crate::ui::theme::{ArtanTheme, Rect};

/// Semantic color tone for [`ProgressBar`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressTone {
    Accent,
    Success,
    Warning,
    Danger,
}

impl ProgressTone {
    #[inline]
    pub const fn color(&self, theme: &ArtanTheme) -> RgbColor {
        match self {
            Self::Accent => theme.accent,
            Self::Success => theme.ok_green,
            Self::Warning => theme.warn_amber,
            Self::Danger => theme.danger_red,
        }
    }
}

/// Determinate or indeterminate Artan UI progress bar.
#[derive(Debug, Clone, Copy)]
pub struct ProgressBar<'a> {
    pub rect: Rect,
    pub label: Option<&'a str>,
    /// Percentage `0..=100` (ignored when `indeterminate` is `true`).
    pub percent: u8,
    pub tone: ProgressTone,
    pub indeterminate: bool,
    pub show_percent: bool,
}

impl<'a> ProgressBar<'a> {
    /// Creates a determinate progress bar (`percent` clamped to `0..=100`).
    #[inline]
    pub const fn new(rect: Rect, percent: u8, tone: ProgressTone) -> Self {
        Self {
            rect,
            label: None,
            percent: if percent > 100 { 100 } else { percent },
            tone,
            indeterminate: false,
            show_percent: true,
        }
    }

    /// Creates an animated indeterminate progress bar.
    #[inline]
    pub const fn indeterminate(rect: Rect, tone: ProgressTone) -> Self {
        Self {
            rect,
            label: None,
            percent: 0,
            tone,
            indeterminate: true,
            show_percent: false,
        }
    }

    /// Attaches an optional caption above the progress bar track.
    #[inline]
    pub const fn with_label(mut self, label: &'a str) -> Self {
        self.label = Some(label);
        self
    }

    /// Renders the progress bar track, fill (or sliding pulse), specular sheen, and caption.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, ox: i32, oy: i32, tick: u64) {
        let r = offset_rect(self.rect, ox, oy);
        if r.w <= 4 || r.h <= 4 {
            return;
        }

        let bar_y;
        let bar_h;
        if let Some(lbl) = self.label {
            comp.draw_text_clipped(r.x, r.y, lbl, theme.text_primary, (r.w - 48).max(0));
            if self.show_percent && !self.indeterminate {
                let pct_txt = format!("{}%", self.percent);
                let pw = (pct_txt.len() as i32) * UI_CHAR_W;
                comp.draw_text_clipped(
                    r.right() - pw,
                    r.y,
                    &pct_txt,
                    theme.text_muted,
                    pw,
                );
            }
            bar_y = r.y + 18;
            bar_h = (r.h - 18).clamp(8, 16);
        } else {
            bar_y = r.y;
            bar_h = r.h.clamp(8, 22);
        }

        let radius = (bar_h / 2).min(7);
        comp.fill_rounded_rect_alpha(
            r.x,
            bar_y,
            r.w,
            bar_h,
            radius,
            theme.surface_alt,
            if theme.is_light() { 220 } else { 204 },
        );
        comp.stroke_rect(r.x, bar_y, r.w, bar_h, theme.border_inactive);

        let fill_col = self.tone.color(theme);
        let inner_w = (r.w - 2).max(0);
        let inner_h = (bar_h - 2).max(2);

        if self.indeterminate {
            let seg_w = (inner_w / 3).max(28).min(inner_w);
            let travel = (inner_w - seg_w).max(1);
            // Smooth triangle-wave bounce across track using 100 Hz tick
            let cycle = ((tick * 3) % ((travel as u64) * 2)) as i32;
            let pos = if cycle <= travel {
                cycle
            } else {
                travel * 2 - cycle
            };
            comp.fill_rounded_rect_alpha(
                r.x + 1 + pos,
                bar_y + 1,
                seg_w,
                inner_h,
                (radius - 1).max(2),
                fill_col,
                238,
            );
            comp.fill_rect_alpha(
                r.x + 3 + pos,
                bar_y + 2,
                (seg_w - 4).max(0),
                2,
                blend_rgb(fill_col, RgbColor::new(255, 255, 255), 110),
                160,
            );
        } else {
            let fill_w = (inner_w * (self.percent as i32)) / 100;
            if fill_w > 0 {
                comp.fill_rounded_rect_alpha(
                    r.x + 1,
                    bar_y + 1,
                    fill_w,
                    inner_h,
                    (radius - 1).max(2),
                    fill_col,
                    240,
                );
                if fill_w > 6 {
                    comp.fill_rect_alpha(
                        r.x + 3,
                        bar_y + 2,
                        fill_w - 4,
                        2,
                        RgbColor::new(255, 255, 255),
                        72,
                    );
                }
            }
            if self.label.is_none() && self.show_percent && bar_h >= 16 {
                let pct_txt = format!("{}%", self.percent);
                let pw = (pct_txt.len() as i32) * UI_CHAR_W;
                comp.draw_text_clipped(
                    r.x + ((r.w - pw) / 2).max(4),
                    bar_y + ((bar_h - 16) / 2).max(0),
                    &pct_txt,
                    if self.percent > 52 {
                        RgbColor::new(255, 255, 255)
                    } else {
                        theme.text_primary
                    },
                    r.w - 8,
                );
            }
        }
    }
}
