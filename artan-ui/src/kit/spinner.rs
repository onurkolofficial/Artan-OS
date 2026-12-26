//! # Artan UI Pure-Integer Loading Spinner (`artan-ui/src/kit/spinner.rs`)
//!
//! Smooth, zero-floating-point 12-spoke rotating progress ring shared across
//! Ring 0 overlays and Ring 3 `.artapp` applications (e.g., incremental storage scan).

use crate::color::Color;
use crate::painter::UiPainter;

/// 12-position circular unit-vector LUT scaled by 256 (`(cos * 256, sin * 256)`).
const SPOKE_LUT: [(i32, i32); 12] = [
    (256, 0),
    (222, 128),
    (128, 222),
    (0, 256),
    (-128, 222),
    (-222, 128),
    (-256, 0),
    (-222, -128),
    (-128, -222),
    (0, -256),
    (128, -222),
    (222, -128),
];

/// Fading alpha trail behind the leading spoke (`head = 0`).
const SPOKE_ALPHA: [u8; 12] = [255, 222, 188, 154, 122, 94, 70, 50, 36, 26, 18, 12];

/// Renders a crisp rotating 12-dot loading ring centered at `(cx, cy)` with radius `radius`.
pub fn draw_spinner<P: UiPainter>(
    painter: &mut P,
    cx: i32,
    cy: i32,
    radius: i32,
    color: Color,
    tick_ms: u64,
) {
    let r = radius.max(5);
    let dot_r = (r / 5).clamp(1, 3);
    let head = ((tick_ms / 75) % 12) as usize;
    for i in 0..12 {
        let dist = (head + 12 - i) % 12;
        let alpha = SPOKE_ALPHA[dist];
        let (dx, dy) = SPOKE_LUT[i];
        let px = cx + (dx * r) / 256;
        let py = cy + (dy * r) / 256;
        painter.fill_circle(px, py, dot_r, color.with_alpha(alpha));
    }
}
