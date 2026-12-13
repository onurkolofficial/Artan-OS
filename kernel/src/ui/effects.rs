//! # Artan UI Graphical Effects Engine (`kernel/src/ui/effects.rs`)
//!
//! Provides hardware-independent, zero-allocation-per-frame visual primitives
//! defining the signature **Artan UI** (*frosted glass*) aesthetic:
//! - **Frosted Backdrop Blur (`blur_rounded_rect`):** Multi-pass separable
//!   `O(1)`-per-pixel sliding-window blur with fixed-point reciprocals and
//!   rounded-corner clipping.
//! - **Alpha Blending & Gradients:** Straight-alpha surface fills, rounded
//!   rectangles, vertical linear gradients, and per-pixel RGBA8888 sprite blitting.
//! - **Ambient Drop Shadows (`draw_soft_shadow`):** Multi-shell concentric
//!   feathered shadows behind floating windows and cards.
//! - **Glass Material Profiles (`GlassStyle`):** Unified descriptor combining
//!   backdrop blur, surface tint, outer border, and inner top specular sheen.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering};

use artan_shared::PixelFormat;

use crate::framebuffer::RgbColor;
use crate::ui::image::ImageBuffer;

/// Live runtime-tunable parameters of the Artan UI Effects Engine (`fx` command).
static FX_BLUR_RADIUS: AtomicU8 = AtomicU8::new(8);
static FX_WINDOW_ALPHA: AtomicU8 = AtomicU8::new(216);
static FX_PANEL_ALPHA: AtomicU8 = AtomicU8::new(198);
static FX_SHADOW_SPREAD: AtomicU8 = AtomicU8::new(10);
static FX_CORNER_RADIUS: AtomicU8 = AtomicU8::new(12);

/// Snapshot of active global Artan UI visual effect settings.
#[derive(Debug, Clone, Copy)]
pub struct EffectsConfig {
    pub blur_radius: u8,
    pub window_alpha: u8,
    pub panel_alpha: u8,
    pub shadow_spread: u8,
    pub corner_radius: u8,
}

/// Returns the current runtime Artan UI effects configuration.
pub fn config() -> EffectsConfig {
    EffectsConfig {
        blur_radius: FX_BLUR_RADIUS.load(Ordering::Relaxed),
        window_alpha: FX_WINDOW_ALPHA.load(Ordering::Relaxed),
        panel_alpha: FX_PANEL_ALPHA.load(Ordering::Relaxed),
        shadow_spread: FX_SHADOW_SPREAD.load(Ordering::Relaxed),
        corner_radius: FX_CORNER_RADIUS.load(Ordering::Relaxed),
    }
}

/// Updates the global frosted backdrop blur radius (`0..=16`, `0` disables blur).
pub fn set_blur_radius(radius: u8) {
    FX_BLUR_RADIUS.store(radius.min(16), Ordering::Relaxed);
}

/// Updates the global window surface translucency (`96..=255`).
pub fn set_window_alpha(alpha: u8) {
    FX_WINDOW_ALPHA.store(alpha.clamp(96, 255), Ordering::Relaxed);
}

/// Updates the global ambient shadow spread (`0..=16` pixels).
pub fn set_shadow_spread(spread: u8) {
    FX_SHADOW_SPREAD.store(spread.min(16), Ordering::Relaxed);
}

/// Updates the global window corner radius (`0..=16` pixels).
pub fn set_corner_radius(radius: u8) {
    FX_CORNER_RADIUS.store(radius.min(16), Ordering::Relaxed);
}

/// Declarative material profile for an Artan UI frosted-glass surface.
#[derive(Clone, Copy)]
pub struct GlassStyle {
    pub blur_radius: u8,
    pub blur_passes: u8,
    pub tint: RgbColor,
    pub tint_alpha: u8,
    pub border: RgbColor,
    pub border_alpha: u8,
    pub highlight_alpha: u8,
    pub corner_radius: i32,
}

impl GlassStyle {
    /// Frosted glass style used by desktop top/bottom panels (docked or floating) in Dark and Light themes.
    pub fn panel_bar(tint: RgbColor, border: RgbColor, is_light: bool, floating: bool) -> Self {
        let cfg = config();
        Self {
            blur_radius: cfg.blur_radius,
            blur_passes: 2,
            tint,
            tint_alpha: if is_light {
                cfg.panel_alpha.saturating_add(24).min(232)
            } else {
                cfg.panel_alpha
            },
            border,
            border_alpha: if floating {
                if is_light { 225 } else { 215 }
            } else if is_light {
                205
            } else {
                190
            },
            highlight_alpha: if floating {
                if is_light { 175 } else { 68 }
            } else if is_light {
                150
            } else {
                42
            },
            corner_radius: if floating { 12 } else { 0 },
        }
    }

    /// Frosted glass style used by floating Artan UI desktop windows.
    pub fn window_frame(surface: RgbColor, border: RgbColor, is_focused: bool, is_light: bool) -> Self {
        let cfg = config();
        let base_alpha = if is_light {
            cfg.window_alpha.saturating_add(16).min(238)
        } else {
            cfg.window_alpha
        };
        Self {
            blur_radius: cfg.blur_radius,
            blur_passes: 2,
            tint: surface,
            tint_alpha: if is_focused {
                base_alpha
            } else {
                base_alpha.saturating_sub(14).max(110)
            },
            border,
            border_alpha: if is_focused { 235 } else { 175 },
            highlight_alpha: if is_light { 165 } else if is_focused { 70 } else { 36 },
            corner_radius: cfg.corner_radius as i32,
        }
    }

    /// Elevated frosted glass overlay used by the Artan Start Menu (`Layer 4`).
    pub fn popup_menu(surface: RgbColor, border: RgbColor, is_light: bool) -> Self {
        let cfg = config();
        Self {
            blur_radius: cfg.blur_radius.max(6),
            blur_passes: 2,
            tint: surface,
            tint_alpha: if is_light { 226 } else { 214 },
            border,
            border_alpha: 230,
            highlight_alpha: if is_light { 180 } else { 80 },
            corner_radius: (cfg.corner_radius as i32).max(10),
        }
    }

    /// Lightly tinted frosted card overlay (used for image preview & Appearance cards).
    #[allow(dead_code)]
    pub fn frosted_card(tint: RgbColor, border: RgbColor, is_light: bool) -> Self {
        let cfg = config();
        Self {
            blur_radius: cfg.blur_radius.max(4),
            blur_passes: 2,
            tint,
            tint_alpha: if is_light { 186 } else { 148 },
            border,
            border_alpha: 185,
            highlight_alpha: if is_light { 140 } else { 64 },
            corner_radius: 6,
        }
    }
}

/// Fast integer square root for `n >= 0`.
#[inline]
fn isqrt_i32(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    let mut x = n;
    let mut y = (x + 1) >> 1;
    while y < x {
        x = y;
        y = (x + n / x) >> 1;
    }
    x
}

/// Computes the horizontal pixel inset on `row_in_rect` (`0..h`) for rounded corners of `radius`.
#[inline]
pub fn rounded_row_inset(row_in_rect: i32, rect_h: i32, radius: i32) -> i32 {
    let r = radius.min(rect_h / 2);
    if r <= 1 {
        return 0;
    }
    let dist_from_edge = if row_in_rect < r {
        row_in_rect
    } else if row_in_rect >= rect_h - r {
        rect_h - 1 - row_in_rect
    } else {
        return 0;
    };

    // Evaluate circle equation at half-pixel vertical offset `(2*r - 2*d - 1)` (`scale = 2`).
    let two_r = 2 * r;
    let v = two_r - 2 * dist_from_edge - 1;
    let u2 = isqrt_i32(two_r * two_r - v * v);
    ((two_r - u2) / 2).max(0)
}

#[inline]
fn unpack_rgb(pixel: u32, fmt: PixelFormat) -> (u32, u32, u32) {
    match fmt {
        PixelFormat::Rgb => (pixel & 0xFF, (pixel >> 8) & 0xFF, (pixel >> 16) & 0xFF),
        PixelFormat::Bgr | PixelFormat::Unknown => {
            ((pixel >> 16) & 0xFF, (pixel >> 8) & 0xFF, pixel & 0xFF)
        }
    }
}

#[inline]
fn pack_rgb(r: u32, g: u32, b: u32, fmt: PixelFormat) -> u32 {
    match fmt {
        PixelFormat::Rgb => (b << 16) | (g << 8) | r,
        PixelFormat::Bgr | PixelFormat::Unknown => (r << 16) | (g << 8) | b,
    }
}

#[inline]
fn blend_pixel(dst: u32, sr: u32, sg: u32, sb: u32, alpha: u32, fmt: PixelFormat) -> u32 {
    if alpha == 0 {
        return dst;
    }
    if alpha >= 255 {
        return pack_rgb(sr, sg, sb, fmt);
    }
    let inv = 256 - alpha;
    let (dr, dg, db) = unpack_rgb(dst, fmt);
    let r = (sr * alpha + dr * inv) >> 8;
    let g = (sg * alpha + dg * inv) >> 8;
    let b = (sb * alpha + db * inv) >> 8;
    pack_rgb(r, g, b, fmt)
}

/// Applies a multi-pass separable `O(1)`-per-pixel frosted box blur inside `(x, y, w, h)`
/// clipped to `corner_radius`, reusing `scratch` to avoid heap allocations.
#[allow(clippy::too_many_arguments)]
pub fn blur_rounded_rect(
    buf: &mut [u32],
    stride: usize,
    screen_w: i32,
    screen_h: i32,
    fmt: PixelFormat,
    scratch: &mut Vec<u32>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    corner_radius: i32,
    blur_radius: u8,
    passes: u8,
) {
    if blur_radius == 0 || passes == 0 || w <= 2 || h <= 2 {
        return;
    }

    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(screen_w);
    let y1 = (y + h).min(screen_h);
    if x1 - x0 <= 2 || y1 - y0 <= 2 {
        return;
    }

    let rw = (x1 - x0) as usize;
    let rh = (y1 - y0) as usize;
    let r = (blur_radius as usize).min((rw / 2).max(1)).min((rh / 2).max(1));
    if r == 0 {
        return;
    }

    let needed = rw * rh;
    if scratch.len() < needed {
        scratch.resize(needed, 0);
    }

    let diam = (2 * r + 1) as u32;
    // Fixed-point 16-bit reciprocal (`(sum * inv + 32768) >> 16 == sum / diam`).
    let inv = ((1u32 << 16) + (diam >> 1)) / diam;
    let total_passes = passes.min(3);

    for pass in 0..total_passes {
        let clip_corners = pass + 1 == total_passes && corner_radius > 1;

        // 1. Horizontal sliding-window pass (`buf` -> `scratch`).
        for ry in 0..rh {
            let src_row = &buf[(y0 as usize + ry) * stride + (x0 as usize)..][..rw];
            let dst_row = &mut scratch[ry * rw..(ry + 1) * rw];

            let (r0, g0, b0) = unpack_rgb(src_row[0], fmt);
            let mut sum_r = r0 * ((r + 1) as u32);
            let mut sum_g = g0 * ((r + 1) as u32);
            let mut sum_b = b0 * ((r + 1) as u32);

            for i in 1..=r {
                let (pr, pg, pb) = unpack_rgb(src_row[i.min(rw - 1)], fmt);
                sum_r += pr;
                sum_g += pg;
                sum_b += pb;
            }

            for rx in 0..rw {
                let ar = (sum_r * inv + 32768) >> 16;
                let ag = (sum_g * inv + 32768) >> 16;
                let ab = (sum_b * inv + 32768) >> 16;
                dst_row[rx] = pack_rgb(ar, ag, ab, fmt);

                let out_idx = rx.saturating_sub(r);
                let in_idx = (rx + r + 1).min(rw - 1);
                let (or, og, ob) = unpack_rgb(src_row[out_idx], fmt);
                let (ir, ig, ib) = unpack_rgb(src_row[in_idx], fmt);
                sum_r = sum_r + ir - or;
                sum_g = sum_g + ig - og;
                sum_b = sum_b + ib - ob;
            }
        }

        // 2. Vertical sliding-window pass (`scratch` -> `buf`).
        for rx in 0..rw {
            let (r0, g0, b0) = unpack_rgb(scratch[rx], fmt);
            let mut sum_r = r0 * ((r + 1) as u32);
            let mut sum_g = g0 * ((r + 1) as u32);
            let mut sum_b = b0 * ((r + 1) as u32);

            for i in 1..=r {
                let (pr, pg, pb) = unpack_rgb(scratch[i.min(rh - 1) * rw + rx], fmt);
                sum_r += pr;
                sum_g += pg;
                sum_b += pb;
            }

            let abs_x = x0 + (rx as i32);
            for ry in 0..rh {
                let ar = (sum_r * inv + 32768) >> 16;
                let ag = (sum_g * inv + 32768) >> 16;
                let ab = (sum_b * inv + 32768) >> 16;

                let write_ok = if clip_corners {
                    let rel_y = (y0 + ry as i32) - y;
                    let inset = rounded_row_inset(rel_y, h, corner_radius);
                    abs_x >= x + inset && abs_x < x + w - inset
                } else {
                    true
                };
                if write_ok {
                    buf[(y0 as usize + ry) * stride + (x0 as usize + rx)] =
                        pack_rgb(ar, ag, ab, fmt);
                }

                let out_idx = ry.saturating_sub(r);
                let in_idx = (ry + r + 1).min(rh - 1);
                let (or, og, ob) = unpack_rgb(scratch[out_idx * rw + rx], fmt);
                let (ir, ig, ib) = unpack_rgb(scratch[in_idx * rw + rx], fmt);
                sum_r = sum_r + ir - or;
                sum_g = sum_g + ig - og;
                sum_b = sum_b + ib - ob;
            }
        }
    }
}

/// Fills an alpha-blended rounded rectangle `(x, y, w, h)` with corner `radius`.
#[allow(clippy::too_many_arguments)]
pub fn fill_rounded_rect_alpha(
    buf: &mut [u32],
    stride: usize,
    screen_w: i32,
    screen_h: i32,
    fmt: PixelFormat,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
    color: RgbColor,
    alpha: u8,
) {
    if w <= 0 || h <= 0 || alpha == 0 {
        return;
    }

    let y0 = y.max(0);
    let y1 = (y + h).min(screen_h);
    if y0 >= y1 {
        return;
    }

    let sr = (color.0 >> 16) & 0xFF;
    let sg = (color.0 >> 8) & 0xFF;
    let sb = color.0 & 0xFF;
    let a = alpha as u32;
    let solid = pack_rgb(sr, sg, sb, fmt);

    for py in y0..y1 {
        let inset = rounded_row_inset(py - y, h, radius);
        let rx0 = (x + inset).max(0);
        let rx1 = (x + w - inset).min(screen_w);
        if rx0 >= rx1 {
            continue;
        }
        let row = &mut buf[(py as usize) * stride + (rx0 as usize)..(py as usize) * stride + (rx1 as usize)];
        if alpha == 255 {
            row.fill(solid);
        } else {
            for dst in row.iter_mut() {
                *dst = blend_pixel(*dst, sr, sg, sb, a, fmt);
            }
        }
    }
}

/// Fills a top-rounded vertical linear gradient (ideal for Artan UI window title bars).
#[allow(clippy::too_many_arguments)]
pub fn fill_top_rounded_gradient(
    buf: &mut [u32],
    stride: usize,
    screen_w: i32,
    screen_h: i32,
    fmt: PixelFormat,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    top_radius: i32,
    top_color: RgbColor,
    bottom_color: RgbColor,
    alpha: u8,
) {
    if w <= 0 || h <= 0 || alpha == 0 {
        return;
    }
    let y0 = y.max(0);
    let y1 = (y + h).min(screen_h);
    if y0 >= y1 {
        return;
    }

    let tr = (top_color.0 >> 16) & 0xFF;
    let tg = (top_color.0 >> 8) & 0xFF;
    let tb = top_color.0 & 0xFF;
    let br = (bottom_color.0 >> 16) & 0xFF;
    let bg = (bottom_color.0 >> 8) & 0xFF;
    let bb = bottom_color.0 & 0xFF;
    let a = alpha as u32;
    let denom = (h - 1).max(1) as u32;

    for py in y0..y1 {
        let rel_y = py - y;
        let inset = if rel_y < top_radius {
            rounded_row_inset(rel_y, top_radius * 2, top_radius)
        } else {
            0
        };
        let rx0 = (x + inset).max(0);
        let rx1 = (x + w - inset).min(screen_w);
        if rx0 >= rx1 {
            continue;
        }

        let t = (rel_y as u32).min(denom);
        let inv_t = denom - t;
        let sr = (tr * inv_t + br * t) / denom;
        let sg = (tg * inv_t + bg * t) / denom;
        let sb = (tb * inv_t + bb * t) / denom;

        let row = &mut buf[(py as usize) * stride + (rx0 as usize)..(py as usize) * stride + (rx1 as usize)];
        if alpha == 255 {
            row.fill(pack_rgb(sr, sg, sb, fmt));
        } else {
            for dst in row.iter_mut() {
                *dst = blend_pixel(*dst, sr, sg, sb, a, fmt);
            }
        }
    }
}

/// Strokes a 1px translucent rounded border plus an optional 1px inner top glass highlight.
#[allow(clippy::too_many_arguments)]
pub fn stroke_rounded_glass_border(
    buf: &mut [u32],
    stride: usize,
    screen_w: i32,
    screen_h: i32,
    fmt: PixelFormat,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
    color: RgbColor,
    alpha: u8,
    highlight_alpha: u8,
) {
    if w <= 1 || h <= 1 || alpha == 0 {
        return;
    }

    let sr = (color.0 >> 16) & 0xFF;
    let sg = (color.0 >> 8) & 0xFF;
    let sb = color.0 & 0xFF;
    let a = alpha as u32;

    for rel_y in 0..h {
        let py = y + rel_y;
        if py < 0 || py >= screen_h {
            continue;
        }
        let inset = rounded_row_inset(rel_y, h, radius);
        let lx = x + inset;
        let rx = x + w - 1 - inset;

        if rel_y == 0 || rel_y == h - 1 {
            let cx0 = lx.max(0);
            let cx1 = (rx + 1).min(screen_w);
            for px in cx0..cx1 {
                let idx = (py as usize) * stride + (px as usize);
                buf[idx] = blend_pixel(buf[idx], sr, sg, sb, a, fmt);
            }
        } else {
            let prev_inset = rounded_row_inset(rel_y - 1, h, radius);
            let next_inset = rounded_row_inset(rel_y + 1, h, radius);
            let span = (prev_inset - inset).abs().max((next_inset - inset).abs()).max(1);

            for k in 0..span {
                let px_l = lx + k;
                if px_l >= 0 && px_l < screen_w {
                    let idx = (py as usize) * stride + (px_l as usize);
                    buf[idx] = blend_pixel(buf[idx], sr, sg, sb, a, fmt);
                }
                let px_r = rx - k;
                if px_r > px_l && px_r >= 0 && px_r < screen_w {
                    let idx = (py as usize) * stride + (px_r as usize);
                    buf[idx] = blend_pixel(buf[idx], sr, sg, sb, a, fmt);
                }
            }

            // Inner top specular sheen along `rel_y == 1`.
            if rel_y == 1 && highlight_alpha > 0 {
                let hx0 = (lx + 1).max(0);
                let hx1 = rx.min(screen_w);
                for px in hx0..hx1 {
                    let idx = (py as usize) * stride + (px as usize);
                    buf[idx] = blend_pixel(buf[idx], 255, 255, 255, highlight_alpha as u32, fmt);
                }
            }
        }
    }
}

/// Renders a silky, pinhole-free, gap-free ambient drop shadow around `(x, y, w, h)`
/// using an exact `Q4` fixed-point signed distance field to the rounded caster rectangle,
/// while skipping the window's interior so translucent frosted glass is never darkened.
#[allow(clippy::too_many_arguments)]
pub fn draw_soft_shadow(
    buf: &mut [u32],
    stride: usize,
    screen_w: i32,
    screen_h: i32,
    fmt: PixelFormat,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
    spread: i32,
    max_alpha: u8,
) {
    if spread <= 0 || max_alpha == 0 || w <= 0 || h <= 0 {
        return;
    }

    let rings = spread.clamp(1, 16);
    let dy_off = 2; // Subtle natural top-down studio light offset with zero gap under bottom border
    let r = radius.clamp(0, (w / 2).min(h / 2));

    // Inner core rectangle of the rounded shadow caster `(x, y + dy_off, w, h, r)`.
    let core_x0 = x + r;
    let core_x1 = x + w - 1 - r;
    let core_y0 = y + dy_off + r;
    let core_y1 = y + dy_off + h - 1 - r;

    let min_x = (x - rings).max(0);
    let max_x = (x + w + rings).min(screen_w);
    let min_y = (y + dy_off - rings).min(y - rings).max(0);
    let max_y = (y + dy_off + h + rings).min(screen_h);
    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let r_q4 = r * 16;
    let max_dist_q4 = rings * 16;
    let denom = (max_dist_q4 as u32) * (max_dist_q4 as u32);
    // Calibrate peak edge darkness so the continuous SDF shadow matches studio-soft ambient falloff.
    let peak_alpha = ((max_alpha as u32) * 3) / 4;

    let mut plot_shadow_span = |py: i32, span_x0: i32, span_x1: i32| {
        if span_x0 >= span_x1 {
            return;
        }
        let dy_c = if py < core_y0 {
            core_y0 - py
        } else if py > core_y1 {
            py - core_y1
        } else {
            0
        };
        let dy2 = dy_c * dy_c;
        let row_base = (py as usize) * stride;

        for px in span_x0..span_x1 {
            let dx = if px < core_x0 {
                core_x0 - px
            } else if px > core_x1 {
                px - core_x1
            } else {
                0
            };

            let dist_q4 = if dx == 0 {
                dy_c * 16 - r_q4
            } else if dy_c == 0 {
                dx * 16 - r_q4
            } else {
                isqrt_i32((dx * dx + dy2) * 256) - r_q4
            };

            if dist_q4 >= max_dist_q4 {
                continue;
            }
            let d = dist_q4.max(0);
            let t = (max_dist_q4 - d) as u32;
            let a = (peak_alpha * t * t) / denom;
            if a > 0 {
                let idx = row_base + (px as usize);
                buf[idx] = blend_pixel(buf[idx], 0, 0, 0, a.min(200), fmt);
            }
        }
    };

    for py in min_y..max_y {
        if py >= y && py < y + h {
            // Skip strictly inside the window's rounded silhouette so glass interior stays crystal clear.
            let win_in = rounded_row_inset(py - y, h, radius);
            let left_end = (x + win_in).min(max_x);
            let right_start = (x + w - win_in).max(min_x);
            plot_shadow_span(py, min_x, left_end);
            plot_shadow_span(py, right_start, max_x);
        } else {
            plot_shadow_span(py, min_x, max_x);
        }
    }
}

/// Blits a decoded straight-alpha `ImageBuffer` (`0xAARRGGBB`) at `(dst_x, dst_y)` with global `opacity` (`0..=255`).
pub fn blit_image_alpha(
    buf: &mut [u32],
    stride: usize,
    screen_w: i32,
    screen_h: i32,
    fmt: PixelFormat,
    img: &ImageBuffer,
    dst_x: i32,
    dst_y: i32,
    opacity: u8,
) {
    if opacity == 0 || img.width == 0 || img.height == 0 {
        return;
    }

    let iw = img.width as i32;
    let ih = img.height as i32;
    let x0 = dst_x.max(0);
    let y0 = dst_y.max(0);
    let x1 = (dst_x + iw).min(screen_w);
    let y1 = (dst_y + ih).min(screen_h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let op = opacity as u32;
    for py in y0..y1 {
        let sy = (py - dst_y) as usize;
        let src_row = &img.pixels[sy * (img.width as usize)..(sy + 1) * (img.width as usize)];
        let dst_row_base = (py as usize) * stride;

        for px in x0..x1 {
            let sx = (px - dst_x) as usize;
            let argb = src_row[sx];
            let sa = ((argb >> 24) & 0xFF) * op / 255;
            if sa == 0 {
                continue;
            }
            let sr = (argb >> 16) & 0xFF;
            let sg = (argb >> 8) & 0xFF;
            let sb = argb & 0xFF;
            let dst_idx = dst_row_base + (px as usize);
            buf[dst_idx] = blend_pixel(buf[dst_idx], sr, sg, sb, sa, fmt);
        }
    }
}

/// Blits a decoded straight-alpha `ImageBuffer` (`0xAARRGGBB`) multiplicatively tinted by `tint`
/// (`sr * tr / 255`, preserving internal shading/opacity) with global `opacity` (`0..=255`).
#[allow(clippy::too_many_arguments)]
pub fn blit_image_tinted(
    buf: &mut [u32],
    stride: usize,
    screen_w: i32,
    screen_h: i32,
    fmt: PixelFormat,
    img: &ImageBuffer,
    dst_x: i32,
    dst_y: i32,
    tint: RgbColor,
    opacity: u8,
) {
    if opacity == 0 || img.width == 0 || img.height == 0 {
        return;
    }

    let iw = img.width as i32;
    let ih = img.height as i32;
    let x0 = dst_x.max(0);
    let y0 = dst_y.max(0);
    let x1 = (dst_x + iw).min(screen_w);
    let y1 = (dst_y + ih).min(screen_h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let op = opacity as u32;
    let tr = ((tint.0 >> 16) & 0xFF) as u32;
    let tg = ((tint.0 >> 8) & 0xFF) as u32;
    let tb = (tint.0 & 0xFF) as u32;

    for py in y0..y1 {
        let sy = (py - dst_y) as usize;
        let src_row = &img.pixels[sy * (img.width as usize)..(sy + 1) * (img.width as usize)];
        let dst_row_base = (py as usize) * stride;

        for px in x0..x1 {
            let sx = (px - dst_x) as usize;
            let argb = src_row[sx];
            let sa = (((argb >> 24) & 0xFF) * op + 127) / 255;
            if sa == 0 {
                continue;
            }
            let sr = (((argb >> 16) & 0xFF) * tr + 127) / 255;
            let sg = (((argb >> 8) & 0xFF) * tg + 127) / 255;
            let sb = ((argb & 0xFF) * tb + 127) / 255;
            let dst_idx = dst_row_base + (px as usize);
            buf[dst_idx] = blend_pixel(buf[dst_idx], sr, sg, sb, sa, fmt);
        }
    }
}
