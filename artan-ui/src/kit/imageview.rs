//! # Artan UI Unified ImageView Component (`artan-ui/src/kit/imageview.rs`)

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;

/// Renders an ARGB32 image inside `viewport` with aspect-preserving zoom (`zoom_pct`, `100` = fit),
/// pan `(pan_x, pan_y)`, and subtle checkerboard behind transparent images (`has_alpha`).
#[allow(clippy::too_many_arguments)]
pub fn draw_image_view<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    viewport: Rect,
    src_w: u32,
    src_h: u32,
    pixels: &[u32],
    has_alpha: bool,
    zoom_pct: i32,
    pan_x: i32,
    pan_y: i32,
) {
    painter.fill_rounded_rect(viewport, 10, theme.bg.with_alpha(118));
    painter.stroke_rounded_rect(
        viewport,
        10,
        if theme.is_light {
            theme.border.with_alpha(68)
        } else {
            Color::rgba(255, 255, 255, 24)
        },
    );
    if src_w == 0 || src_h == 0 || pixels.is_empty() || viewport.w < 16 || viewport.h < 16 {
        return;
    }

    let inner = viewport.inset(6, 6);
    let (fit_w, fit_h) = if (src_w as i64) * (inner.h as i64) >= (src_h as i64) * (inner.w as i64) {
        let w = inner.w.min(src_w as i32).max(1);
        let h = (((src_h as i64) * (w as i64)) / (src_w as i64)).max(1) as i32;
        (w, h)
    } else {
        let h = inner.h.min(src_h as i32).max(1);
        let w = (((src_w as i64) * (h as i64)) / (src_h as i64)).max(1) as i32;
        (w, h)
    };

    let zp = zoom_pct.clamp(25, 400);
    let dw = ((fit_w as i64 * zp as i64) / 100).max(8) as i32;
    let dh = ((fit_h as i64 * zp as i64) / 100).max(8) as i32;
    let dx = inner.x + (inner.w - dw) / 2 + pan_x;
    let dy = inner.y + (inner.h - dh) / 2 + pan_y;
    let dst = Rect::new(dx, dy, dw, dh);

    if has_alpha {
        let cx0 = dst.x.max(inner.x);
        let cy0 = dst.y.max(inner.y);
        let cx1 = dst.right().min(inner.right());
        let cy1 = dst.bottom().min(inner.bottom());
        let c_a = if theme.is_light {
            Color::rgb(228, 232, 238)
        } else {
            Color::rgb(34, 40, 54)
        };
        let c_b = if theme.is_light {
            Color::rgb(206, 212, 222)
        } else {
            Color::rgb(46, 54, 72)
        };
        let tile = 10;
        let mut py = cy0;
        while py < cy1 {
            let th = (cy1 - py).min(tile);
            let mut px = cx0;
            while px < cx1 {
                let tw = (cx1 - px).min(tile);
                let odd = (((px - cx0) / tile) + ((py - cy0) / tile)) & 1 != 0;
                painter.fill_rect(Rect::new(px, py, tw, th), if odd { c_b } else { c_a });
                px += tile;
            }
            py += tile;
        }
    }

    painter.blit_argb32_scaled_clipped(dst, inner, src_w as i32, src_h as i32, pixels, has_alpha);
}
