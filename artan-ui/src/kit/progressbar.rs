//! # Artan UI Unified ProgressBar Component (`artan-ui/src/kit/progressbar.rs`)

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;

/// Renders a translucent capsule progress bar (`0..=100` percent).
pub fn draw_progress_bar<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    percent: u8,
    fill: Color,
) {
    let r = (rect.h / 2).clamp(4, 10);
    painter.fill_rounded_rect(
        rect,
        r,
        theme.bg.with_alpha(if theme.is_light { 92 } else { 126 }),
    );
    let inner_w = (rect.w - 4).max(0);
    let fill_w = (inner_w * (percent.min(100) as i32)) / 100;
    if fill_w > 0 {
        let ir = ((rect.h - 4) / 2).clamp(3, 8);
        painter.fill_rounded_rect(
            Rect::new(rect.x + 2, rect.y + 2, fill_w.max(6).min(inner_w), rect.h - 4),
            ir,
            fill,
        );
    }
}
