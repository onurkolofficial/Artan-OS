//! # Artan UI Segmented Stacked Bar (`artan-ui/src/kit/stackedbar.rs`)
//!
//! Modern multi-category horizontal capacity bar chart (e.g., Storage usage by file type)
//! using pure-integer arithmetic and crisp rounded geometry.

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;

/// Single colored slice inside [`draw_stacked_bar`].
#[derive(Debug, Clone, Copy)]
pub struct BarSegment {
    pub value: u64,
    pub color: Color,
}

/// Renders a horizontal multi-segment capacity bar scaled proportionally to `total`.
///
/// Unused capacity (`total - sum(segments)`) remains visible as the recessed track background.
pub fn draw_stacked_bar<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    total: u64,
    segments: &[BarSegment],
    radius: i32,
) {
    if rect.w <= 8 || rect.h <= 4 {
        return;
    }

    let rad = radius.clamp(2, rect.h / 2);
    let track_bg = if theme.is_light {
        Color::rgba(15, 23, 42, 22)
    } else {
        Color::rgba(255, 255, 255, 20)
    };
    let track_border = if theme.is_light {
        theme.border.with_alpha(150)
    } else {
        Color::rgba(255, 255, 255, 36)
    };

    painter.fill_rounded_rect(rect, rad, track_bg);
    painter.stroke_rounded_rect(rect, rad, track_border);

    let denom = total.max(1);
    let pad = 2;
    let inner = Rect::new(
        rect.x + pad,
        rect.y + pad,
        (rect.w - pad * 2).max(0),
        (rect.h - pad * 2).max(1),
    );
    if inner.w <= 0 {
        return;
    }
    let inner_rad = (rad - 1).clamp(1, inner.h / 2);

    // Count active non-zero segments to reserve 1px crisp separators.
    let active_count = segments.iter().filter(|s| s.value > 0).count();
    if active_count == 0 {
        return;
    }

    let gap = 1i32;
    let mut widths = [0i32; 16];
    let seg_n = segments.len().min(16);
    let mut sum_w = 0i32;

    for i in 0..seg_n {
        let v = segments[i].value;
        if v == 0 {
            continue;
        }
        let raw = (((v as u128) * (inner.w as u128)) / (denom as u128)) as i32;
        widths[i] = raw.max(3);
        sum_w += widths[i];
    }

    let total_gaps = ((active_count.saturating_sub(1)) as i32) * gap;
    let max_sum = (inner.w - total_gaps).max(0);
    if sum_w > max_sum && sum_w > 0 {
        // Proportionally trim excess starting from the largest segments while keeping >= 2px.
        let mut overflow = sum_w - max_sum;
        for _ in 0..32 {
            if overflow <= 0 {
                break;
            }
            let mut largest_idx = None;
            let mut largest_w = 2i32;
            for i in 0..seg_n {
                if widths[i] > largest_w {
                    largest_w = widths[i];
                    largest_idx = Some(i);
                }
            }
            let Some(idx) = largest_idx else {
                break;
            };
            let take = overflow.min(widths[idx] - 2);
            widths[idx] -= take;
            overflow -= take;
        }
    }

    let mut cur_x = inner.x;
    let mut drawn = 0usize;
    for i in 0..seg_n {
        let w = widths[i];
        if w <= 0 || cur_x >= inner.right() {
            continue;
        }
        let clipped_w = w.min(inner.right() - cur_x);
        if clipped_w <= 0 {
            continue;
        }
        let seg_r = Rect::new(cur_x, inner.y, clipped_w, inner.h);
        let seg_rad = if drawn == 0 || drawn + 1 == active_count {
            inner_rad.min(clipped_w / 2)
        } else {
            2.min(clipped_w / 2)
        };
        painter.fill_rounded_rect(seg_r, seg_rad, segments[i].color);
        cur_x += clipped_w + gap;
        drawn += 1;
    }
}
