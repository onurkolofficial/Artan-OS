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
use crate::image::ImageBuffer;

/// Default per-surface Artan UI visual effect constants.
pub const DEFAULT_PANEL_BLUR: u8 = 8;
pub const DEFAULT_PANEL_ALPHA: u8 = 198;
pub const DEFAULT_WINDOW_BLUR: u8 = 10;
pub const DEFAULT_WINDOW_ALPHA: u8 = 196;
pub const DEFAULT_LAUNCHER_BLUR: u8 = 8;
pub const DEFAULT_LAUNCHER_ALPHA: u8 = 214;
pub const DEFAULT_SHADOW_SPREAD: u8 = 10;
pub const DEFAULT_CORNER_RADIUS: u8 = 12;

/// Live runtime-tunable parameters of the Artan UI Effects Engine (`fx` command & Settings).
static FX_PANEL_BLUR: AtomicU8 = AtomicU8::new(DEFAULT_PANEL_BLUR);
static FX_PANEL_ALPHA: AtomicU8 = AtomicU8::new(DEFAULT_PANEL_ALPHA);
static FX_WINDOW_BLUR: AtomicU8 = AtomicU8::new(DEFAULT_WINDOW_BLUR);
static FX_WINDOW_ALPHA: AtomicU8 = AtomicU8::new(DEFAULT_WINDOW_ALPHA);
static FX_LAUNCHER_BLUR: AtomicU8 = AtomicU8::new(DEFAULT_LAUNCHER_BLUR);
static FX_LAUNCHER_ALPHA: AtomicU8 = AtomicU8::new(DEFAULT_LAUNCHER_ALPHA);
static FX_SHADOW_SPREAD: AtomicU8 = AtomicU8::new(DEFAULT_SHADOW_SPREAD);
static FX_CORNER_RADIUS: AtomicU8 = AtomicU8::new(DEFAULT_CORNER_RADIUS);

/// Snapshot of active global and per-surface Artan UI visual effect settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectsConfig {
    /// Legacy alias mirroring `window_blur` for existing callers.
    pub blur_radius: u8,
    pub panel_blur: u8,
    pub panel_alpha: u8,
    pub window_blur: u8,
    pub window_alpha: u8,
    pub launcher_blur: u8,
    pub launcher_alpha: u8,
    pub shadow_spread: u8,
    pub corner_radius: u8,
}

impl Default for EffectsConfig {
    fn default() -> Self {
        Self {
            blur_radius: DEFAULT_WINDOW_BLUR,
            panel_blur: DEFAULT_PANEL_BLUR,
            panel_alpha: DEFAULT_PANEL_ALPHA,
            window_blur: DEFAULT_WINDOW_BLUR,
            window_alpha: DEFAULT_WINDOW_ALPHA,
            launcher_blur: DEFAULT_LAUNCHER_BLUR,
            launcher_alpha: DEFAULT_LAUNCHER_ALPHA,
            shadow_spread: DEFAULT_SHADOW_SPREAD,
            corner_radius: DEFAULT_CORNER_RADIUS,
        }
    }
}

/// Returns `true` when system Power Saver mode is active and temporarily disables
/// backdrop blur, surface transparency, and ambient drop shadows.
#[inline]
pub fn is_power_saver_active() -> bool {
    crate::drivers::battery::is_power_saver()
}

/// Returns the user's configured Artan UI effects parameters (preserved even while Power Saver is on).
pub fn config() -> EffectsConfig {
    let window_blur = FX_WINDOW_BLUR.load(Ordering::Relaxed);
    EffectsConfig {
        blur_radius: window_blur,
        panel_blur: FX_PANEL_BLUR.load(Ordering::Relaxed),
        panel_alpha: FX_PANEL_ALPHA.load(Ordering::Relaxed),
        window_blur,
        window_alpha: FX_WINDOW_ALPHA.load(Ordering::Relaxed),
        launcher_blur: FX_LAUNCHER_BLUR.load(Ordering::Relaxed),
        launcher_alpha: FX_LAUNCHER_ALPHA.load(Ordering::Relaxed),
        shadow_spread: FX_SHADOW_SPREAD.load(Ordering::Relaxed),
        corner_radius: FX_CORNER_RADIUS.load(Ordering::Relaxed),
    }
}

/// Applies a complete persisted [`EffectsConfig`] snapshot atomically.
pub fn apply_config(cfg: EffectsConfig) {
    FX_PANEL_BLUR.store(cfg.panel_blur.min(16), Ordering::Relaxed);
    FX_PANEL_ALPHA.store(cfg.panel_alpha.clamp(96, 255), Ordering::Relaxed);
    FX_WINDOW_BLUR.store(cfg.window_blur.min(16), Ordering::Relaxed);
    FX_WINDOW_ALPHA.store(cfg.window_alpha.clamp(96, 255), Ordering::Relaxed);
    FX_LAUNCHER_BLUR.store(cfg.launcher_blur.min(16), Ordering::Relaxed);
    FX_LAUNCHER_ALPHA.store(cfg.launcher_alpha.clamp(96, 255), Ordering::Relaxed);
    FX_SHADOW_SPREAD.store(cfg.shadow_spread.min(16), Ordering::Relaxed);
    FX_CORNER_RADIUS.store(cfg.corner_radius.min(16), Ordering::Relaxed);
}

/// Restores all per-surface blur, opacity, shadow, and corner settings to Artan UI defaults.
pub fn reset_defaults() {
    apply_config(EffectsConfig::default());
}

/// Updates backdrop blur radius (`0..=16`) across all surfaces (panels, windows, and launcher).
pub fn set_blur_radius(radius: u8) {
    let r = radius.min(16);
    FX_PANEL_BLUR.store(r, Ordering::Relaxed);
    FX_WINDOW_BLUR.store(r, Ordering::Relaxed);
    FX_LAUNCHER_BLUR.store(r, Ordering::Relaxed);
}

/// Updates panel frosted backdrop blur radius (`0..=16`, `0` disables blur).
pub fn set_panel_blur(radius: u8) {
    FX_PANEL_BLUR.store(radius.min(16), Ordering::Relaxed);
}

/// Updates panel surface opacity (`96..=255`, `255` = opaque).
pub fn set_panel_alpha(alpha: u8) {
    FX_PANEL_ALPHA.store(alpha.clamp(96, 255), Ordering::Relaxed);
}

/// Updates application window backdrop blur radius (`0..=16`, `0` disables blur).
pub fn set_window_blur(radius: u8) {
    FX_WINDOW_BLUR.store(radius.min(16), Ordering::Relaxed);
}

/// Updates application window surface opacity (`96..=255`, `255` = opaque).
pub fn set_window_alpha(alpha: u8) {
    FX_WINDOW_ALPHA.store(alpha.clamp(96, 255), Ordering::Relaxed);
}

/// Updates launcher & system popup backdrop blur radius (`0..=16`, `0` disables blur).
pub fn set_launcher_blur(radius: u8) {
    FX_LAUNCHER_BLUR.store(radius.min(16), Ordering::Relaxed);
}

/// Updates launcher & system popup surface opacity (`96..=255`, `255` = opaque).
pub fn set_launcher_alpha(alpha: u8) {
    FX_LAUNCHER_ALPHA.store(alpha.clamp(96, 255), Ordering::Relaxed);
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
        let power_saver = is_power_saver_active();
        let tint_alpha = if power_saver {
            255
        } else if is_light {
            cfg.panel_alpha.saturating_add(16).min(255)
        } else {
            cfg.panel_alpha
        };
        Self {
            blur_radius: if power_saver { 0 } else { cfg.panel_blur },
            blur_passes: if power_saver { 0 } else { 2 },
            tint,
            tint_alpha,
            border,
            border_alpha: if power_saver {
                if is_light { 120 } else { 96 }
            } else if floating {
                if is_light { 86 } else { 70 }
            } else if is_light {
                64
            } else {
                44
            },
            highlight_alpha: if power_saver {
                0
            } else if floating {
                if is_light { 110 } else { 32 }
            } else if is_light {
                90
            } else {
                22
            },
            corner_radius: if floating { 14 } else { 0 },
        }
    }

    /// Frosted glass style used by floating Artan UI desktop windows.
    pub fn window_frame(surface: RgbColor, border: RgbColor, is_focused: bool, is_light: bool) -> Self {
        let cfg = config();
        let power_saver = is_power_saver_active();
        let base_alpha = if power_saver {
            255
        } else if is_light {
            cfg.window_alpha.saturating_add(12).min(255)
        } else {
            cfg.window_alpha
        };
        let tint_alpha = if power_saver || base_alpha == 255 {
            255
        } else if is_focused {
            base_alpha
        } else {
            base_alpha.saturating_sub(14).max(96)
        };
        Self {
            blur_radius: if power_saver { 0 } else { cfg.window_blur },
            blur_passes: if power_saver { 0 } else { 2 },
            tint: surface,
            tint_alpha,
            border,
            border_alpha: if power_saver {
                if is_focused { 175 } else { 110 }
            } else if is_focused {
                132
            } else {
                58
            },
            highlight_alpha: if power_saver {
                0
            } else if is_light {
                105
            } else if is_focused {
                36
            } else {
                18
            },
            corner_radius: cfg.corner_radius as i32,
        }
    }

    /// Frosted glass overlay used by the Artan Start Menu in Panel Mode (`Layer 4`).
    pub fn launcher_panel(surface: RgbColor, border: RgbColor, is_light: bool) -> Self {
        let cfg = config();
        let power_saver = is_power_saver_active();
        let tint_alpha = if power_saver {
            255
        } else if is_light {
            cfg.launcher_alpha.saturating_add(12).min(255)
        } else {
            cfg.launcher_alpha
        };
        Self {
            blur_radius: if power_saver { 0 } else { cfg.launcher_blur },
            blur_passes: if power_saver { 0 } else { 2 },
            tint: surface,
            tint_alpha,
            border,
            border_alpha: if power_saver {
                if is_light { 128 } else { 104 }
            } else if is_light {
                84
            } else {
                68
            },
            highlight_alpha: if power_saver {
                0
            } else if is_light {
                112
            } else {
                34
            },
            corner_radius: 16,
        }
    }

    /// Full-screen frosted veil used by the Artan Start Menu in Full-Screen Mode (`Layer 4`).
    pub fn launcher_fullscreen(tint: RgbColor, border: RgbColor, is_light: bool) -> Self {
        let cfg = config();
        let power_saver = is_power_saver_active();
        let tint_alpha = if power_saver {
            255
        } else if is_light {
            cfg.launcher_alpha.saturating_add(8).min(255)
        } else {
            cfg.launcher_alpha
        };
        Self {
            blur_radius: if power_saver { 0 } else { cfg.launcher_blur.min(12) },
            blur_passes: if power_saver { 0 } else { 1 },
            tint,
            tint_alpha,
            border,
            border_alpha: 0,
            highlight_alpha: 0,
            corner_radius: 0,
        }
    }

    /// Elevated frosted glass overlay used by system popups (Quick Settings, Calendar, Dialogs, etc.).
    pub fn popup_menu(surface: RgbColor, border: RgbColor, is_light: bool) -> Self {
        let cfg = config();
        let power_saver = is_power_saver_active();
        let tint_alpha = if power_saver {
            255
        } else if is_light {
            cfg.launcher_alpha.saturating_add(12).min(255)
        } else {
            cfg.launcher_alpha
        };
        Self {
            blur_radius: if power_saver { 0 } else { cfg.launcher_blur },
            blur_passes: if power_saver { 0 } else { 2 },
            tint: surface,
            tint_alpha,
            border,
            border_alpha: if power_saver {
                if is_light { 128 } else { 104 }
            } else if is_light {
                84
            } else {
                68
            },
            highlight_alpha: if power_saver {
                0
            } else if is_light {
                112
            } else {
                34
            },
            corner_radius: (cfg.corner_radius as i32).max(12),
        }
    }

    /// Lightly tinted frosted card overlay (used for image preview & Appearance cards).
    #[allow(dead_code)]
    pub fn frosted_card(tint: RgbColor, border: RgbColor, is_light: bool) -> Self {
        let cfg = config();
        let power_saver = is_power_saver_active();
        Self {
            blur_radius: if power_saver { 0 } else { cfg.window_blur },
            blur_passes: if power_saver { 0 } else { 2 },
            tint,
            tint_alpha: if power_saver {
                255
            } else if is_light {
                186
            } else {
                148
            },
            border,
            border_alpha: 0,
            highlight_alpha: 0,
            corner_radius: 10,
        }
    }
}

/// Fast integer square root for `u64` (converges in <= 5 Newton iterations via `leading_zeros`).
#[inline]
fn isqrt_u64(n: u64) -> u64 {
    if n <= 1 {
        return n;
    }
    let shift = (64 - n.leading_zeros() + 1) >> 1;
    let mut x = 1u64 << shift;
    loop {
        let y = (x + n / x) >> 1;
        if y >= x {
            return x;
        }
        x = y;
    }
}

/// Fast integer square root for `n >= 0`.
#[inline]
fn isqrt_i32(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    isqrt_u64(n as u64) as i32
}

/// Computes exact `Q4` (`16 units = 1 px`) signed distance from the corner arc for a pixel
/// inside one of the four `r x r` corner quadrants (`dx2 >= 1`, `dy2 >= 1` in 2x pixel coords).
#[inline]
fn corner_sd_q4(dx2: i32, dy2: i32, r: i32) -> i32 {
    let dist_q4 = isqrt_u64(((dx2 as u64) * (dx2 as u64) + (dy2 as u64) * (dy2 as u64)) * 64) as i32;
    dist_q4 - r * 16
}

/// Converts a `Q4` signed distance to smooth 0..=255 anti-aliased fill coverage.
#[inline]
fn sd_to_fill_cov(sd_q4: i32) -> u32 {
    if sd_q4 <= -8 {
        255
    } else if sd_q4 >= 8 {
        0
    } else {
        (((8 - sd_q4) as u32) * 255 + 8) / 16
    }
}

/// Converts a `Q4` signed distance to smooth 0..=255 anti-aliased 1px hairline stroke coverage.
#[inline]
fn sd_to_stroke_cov(sd_q4: i32) -> u32 {
    let d = (sd_q4 + 8).abs();
    if d >= 16 {
        0
    } else {
        (((16 - d) as u32) * 255 + 8) / 16
    }
}

/// Computes smooth anti-aliased fill coverage (`0..=255`) at local pixel `(lx, ly)` inside `(w, h, r)`.
#[inline]
pub fn rounded_fill_coverage(lx: i32, ly: i32, w: i32, h: i32, radius: i32) -> u32 {
    let r = radius.clamp(0, (w / 2).min(h / 2));
    if r <= 0 {
        return 255;
    }
    let dx2 = if lx < r {
        2 * r - (2 * lx + 1)
    } else if lx >= w - r {
        (2 * lx + 1) - 2 * (w - r)
    } else {
        return 255;
    };
    let dy2 = if ly < r {
        2 * r - (2 * ly + 1)
    } else if ly >= h - r {
        (2 * ly + 1) - 2 * (h - r)
    } else {
        return 255;
    };
    sd_to_fill_cov(corner_sd_q4(dx2, dy2, r))
}

/// Computes the horizontal pixel inset on `row_in_rect` (`0..h`) for rounded corners of `radius`.
#[inline]
#[allow(dead_code)]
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

    for _pass in 0..total_passes {
        let clip_corners = corner_radius > 0;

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

                if clip_corners {
                    let cov = rounded_fill_coverage(abs_x - x, (y0 + ry as i32) - y, w, h, corner_radius);
                    if cov == 255 {
                        buf[(y0 as usize + ry) * stride + (x0 as usize + rx)] =
                            pack_rgb(ar, ag, ab, fmt);
                    } else if cov > 0 {
                        let idx = (y0 as usize + ry) * stride + (x0 as usize + rx);
                        buf[idx] = blend_pixel(buf[idx], ar, ag, ab, cov, fmt);
                    }
                } else {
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

/// Fills an anti-aliased alpha-blended rounded rectangle `(x, y, w, h)` with corner `radius`.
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
    fill_rounded_rect_alpha_clipped(
        buf,
        stride,
        (0, 0, screen_w, screen_h),
        fmt,
        x,
        y,
        w,
        h,
        radius,
        color,
        alpha,
    );
}

/// Fills an anti-aliased alpha-blended rounded rectangle `(x, y, w, h)` clipped to `clip` `(cx0, cy0, cx1, cy1)`.
#[allow(clippy::too_many_arguments)]
pub fn fill_rounded_rect_alpha_clipped(
    buf: &mut [u32],
    stride: usize,
    clip: (i32, i32, i32, i32),
    fmt: PixelFormat,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
    color: RgbColor,
    alpha: u8,
) {
    let (cx0, cy0, cx1, cy1) = clip;
    if w <= 0 || h <= 0 || alpha == 0 || cx0 >= cx1 || cy0 >= cy1 {
        return;
    }

    let y0 = y.max(cy0);
    let y1 = (y + h).min(cy1);
    if y0 >= y1 {
        return;
    }

    let r = radius.clamp(0, (w / 2).min(h / 2));
    let sr = (color.0 >> 16) & 0xFF;
    let sg = (color.0 >> 8) & 0xFF;
    let sb = color.0 & 0xFF;
    let a = alpha as u32;
    let solid = pack_rgb(sr, sg, sb, fmt);

    for py in y0..y1 {
        let ly = py - y;
        let row_base = (py as usize) * stride;
        let in_corner_y = r > 0 && (ly < r || ly >= h - r);

        if !in_corner_y {
            let rx0 = x.max(cx0);
            let rx1 = (x + w).min(cx1);
            if rx0 >= rx1 {
                continue;
            }
            let row = &mut buf[row_base + (rx0 as usize)..row_base + (rx1 as usize)];
            if alpha == 255 {
                row.fill(solid);
            } else {
                for dst in row.iter_mut() {
                    *dst = blend_pixel(*dst, sr, sg, sb, a, fmt);
                }
            }
            continue;
        }

        // Anti-aliased symmetric left & right corner quadrants (`0..r` and `w-r..w`)
        let dy2 = if ly < r {
            2 * r - (2 * ly + 1)
        } else {
            (2 * ly + 1) - 2 * (h - r)
        };
        for k in 0..r {
            let dx2 = 2 * r - (2 * k + 1);
            let cov = sd_to_fill_cov(corner_sd_q4(dx2, dy2, r));
            if cov == 0 {
                continue;
            }
            let eff_a = (a * cov + 127) / 255;
            if eff_a == 0 {
                continue;
            }
            let px_l = x + k;
            if px_l >= cx0 && px_l < cx1 {
                let idx = row_base + (px_l as usize);
                buf[idx] = blend_pixel(buf[idx], sr, sg, sb, eff_a, fmt);
            }
            let px_r = x + w - 1 - k;
            if px_r > px_l && px_r >= cx0 && px_r < cx1 {
                let idx = row_base + (px_r as usize);
                buf[idx] = blend_pixel(buf[idx], sr, sg, sb, eff_a, fmt);
            }
        }

        // Fast full-coverage flat middle span (`x + r .. x + w - r`)
        let mid_x0 = (x + r).max(cx0);
        let mid_x1 = (x + w - r).min(cx1);
        if mid_x0 < mid_x1 {
            let row = &mut buf[row_base + (mid_x0 as usize)..row_base + (mid_x1 as usize)];
            if alpha == 255 {
                row.fill(solid);
            } else {
                for dst in row.iter_mut() {
                    *dst = blend_pixel(*dst, sr, sg, sb, a, fmt);
                }
            }
        }
    }
}

/// Fills an anti-aliased top-rounded vertical linear gradient (ideal for Artan UI window title bars).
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

    let r = top_radius.clamp(0, (w / 2).min(h));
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
        let t = (rel_y as u32).min(denom);
        let inv_t = denom - t;
        let sr = (tr * inv_t + br * t) / denom;
        let sg = (tg * inv_t + bg * t) / denom;
        let sb = (tb * inv_t + bb * t) / denom;
        let row_base = (py as usize) * stride;

        if r > 0 && rel_y < r {
            let dy2 = 2 * r - (2 * rel_y + 1);
            for k in 0..r {
                let dx2 = 2 * r - (2 * k + 1);
                let cov = sd_to_fill_cov(corner_sd_q4(dx2, dy2, r));
                if cov == 0 {
                    continue;
                }
                let eff_a = (a * cov + 127) / 255;
                if eff_a == 0 {
                    continue;
                }
                let px_l = x + k;
                if px_l >= 0 && px_l < screen_w {
                    let idx = row_base + (px_l as usize);
                    buf[idx] = blend_pixel(buf[idx], sr, sg, sb, eff_a, fmt);
                }
                let px_r = x + w - 1 - k;
                if px_r > px_l && px_r >= 0 && px_r < screen_w {
                    let idx = row_base + (px_r as usize);
                    buf[idx] = blend_pixel(buf[idx], sr, sg, sb, eff_a, fmt);
                }
            }
            let mid_x0 = (x + r).max(0);
            let mid_x1 = (x + w - r).min(screen_w);
            if mid_x0 < mid_x1 {
                let row = &mut buf[row_base + (mid_x0 as usize)..row_base + (mid_x1 as usize)];
                if alpha == 255 {
                    row.fill(pack_rgb(sr, sg, sb, fmt));
                } else {
                    for dst in row.iter_mut() {
                        *dst = blend_pixel(*dst, sr, sg, sb, a, fmt);
                    }
                }
            }
        } else {
            let rx0 = x.max(0);
            let rx1 = (x + w).min(screen_w);
            if rx0 < rx1 {
                let row = &mut buf[row_base + (rx0 as usize)..row_base + (rx1 as usize)];
                if alpha == 255 {
                    row.fill(pack_rgb(sr, sg, sb, fmt));
                } else {
                    for dst in row.iter_mut() {
                        *dst = blend_pixel(*dst, sr, sg, sb, a, fmt);
                    }
                }
            }
        }
    }
}

/// Strokes a smooth anti-aliased 1px translucent rounded border plus an optional subtle top glass sheen.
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
    stroke_rounded_glass_border_clipped(
        buf,
        stride,
        screen_w,
        screen_h,
        fmt,
        x,
        y,
        w,
        h,
        radius,
        color,
        alpha,
        highlight_alpha,
        (0, 0, screen_w, screen_h),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn stroke_rounded_glass_border_clipped(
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
    clip: (i32, i32, i32, i32),
) {
    if w <= 1 || h <= 1 || (alpha == 0 && highlight_alpha == 0) {
        return;
    }

    let cx0 = clip.0.max(0);
    let cy0 = clip.1.max(0);
    let cx1 = clip.2.min(screen_w);
    let cy1 = clip.3.min(screen_h);
    if cx0 >= cx1 || cy0 >= cy1 {
        return;
    }

    let r = radius.clamp(0, (w / 2).min(h / 2));
    let sr = (color.0 >> 16) & 0xFF;
    let sg = (color.0 >> 8) & 0xFF;
    let sb = color.0 & 0xFF;
    let a = alpha as u32;

    if a > 0 {
        // 1. Flat top & bottom edges (`x + r .. x + w - r`)
        let flat_x0 = (x + r).max(cx0);
        let flat_x1 = (x + w - r).min(cx1);
        if flat_x0 < flat_x1 {
            if y >= cy0 && y < cy1 {
                let row_base = (y as usize) * stride;
                for px in flat_x0..flat_x1 {
                    let idx = row_base + (px as usize);
                    buf[idx] = blend_pixel(buf[idx], sr, sg, sb, a, fmt);
                }
            }
            let by = y + h - 1;
            if by > y && by >= cy0 && by < cy1 {
                let row_base = (by as usize) * stride;
                for px in flat_x0..flat_x1 {
                    let idx = row_base + (px as usize);
                    buf[idx] = blend_pixel(buf[idx], sr, sg, sb, a, fmt);
                }
            }
        }

        // 2. Flat left & right edges (`y + r .. y + h - r`)
        let flat_y0 = (y + r).max(cy0);
        let flat_y1 = (y + h - r).min(cy1);
        if flat_y0 < flat_y1 {
            let lx = x;
            let rx = x + w - 1;
            for py in flat_y0..flat_y1 {
                let row_base = (py as usize) * stride;
                if lx >= cx0 && lx < cx1 {
                    let idx = row_base + (lx as usize);
                    buf[idx] = blend_pixel(buf[idx], sr, sg, sb, a, fmt);
                }
                if rx > lx && rx >= cx0 && rx < cx1 {
                    let idx = row_base + (rx as usize);
                    buf[idx] = blend_pixel(buf[idx], sr, sg, sb, a, fmt);
                }
            }
        }

        // 3. Four symmetric anti-aliased corner arcs (`r x r` quadrants, exact `Q4` SDF stroke)
        if r > 0 {
            for ky in 0..r {
                let dy2 = 2 * r - (2 * ky + 1);
                let top_py = y + ky;
                let bot_py = y + h - 1 - ky;
                let top_ok = top_py >= cy0 && top_py < cy1;
                let bot_ok = bot_py > top_py && bot_py >= cy0 && bot_py < cy1;
                if !top_ok && !bot_ok {
                    continue;
                }
                for kx in 0..r {
                    let dx2 = 2 * r - (2 * kx + 1);
                    let cov = sd_to_stroke_cov(corner_sd_q4(dx2, dy2, r));
                    if cov == 0 {
                        continue;
                    }
                    let eff_a = (a * cov + 127) / 255;
                    if eff_a == 0 {
                        continue;
                    }
                    let lx = x + kx;
                    let rx = x + w - 1 - kx;
                    if top_ok {
                        let rb = (top_py as usize) * stride;
                        if lx >= cx0 && lx < cx1 {
                            buf[rb + lx as usize] = blend_pixel(buf[rb + lx as usize], sr, sg, sb, eff_a, fmt);
                        }
                        if rx > lx && rx >= cx0 && rx < cx1 {
                            buf[rb + rx as usize] = blend_pixel(buf[rb + rx as usize], sr, sg, sb, eff_a, fmt);
                        }
                    }
                    if bot_ok {
                        let rb = (bot_py as usize) * stride;
                        if lx >= cx0 && lx < cx1 {
                            buf[rb + lx as usize] = blend_pixel(buf[rb + lx as usize], sr, sg, sb, eff_a, fmt);
                        }
                        if rx > lx && rx >= cx0 && rx < cx1 {
                            buf[rb + rx as usize] = blend_pixel(buf[rb + rx as usize], sr, sg, sb, eff_a, fmt);
                        }
                    }
                }
            }
        }
    }

    // 4. Subtle inner top specular sheen along `y + 1` spanning flat top strip
    if highlight_alpha > 0 && h > 2 {
        let hy = y + 1;
        if hy >= cy0 && hy < cy1 {
            let hx0 = (x + r.max(1)).max(cx0);
            let hx1 = (x + w - r.max(1)).min(cx1);
            if hx0 < hx1 {
                let rb = (hy as usize) * stride;
                let ha = highlight_alpha as u32;
                for px in hx0..hx1 {
                    let idx = rb + (px as usize);
                    buf[idx] = blend_pixel(buf[idx], 255, 255, 255, ha, fmt);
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

    let plot_shadow_span = |buf: &mut [u32], py: i32, span_x0: i32, span_x1: i32| {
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
            let ly = py - y;
            if r > 0 && (ly < r || ly >= h - r) {
                // Outside left/right of bounding box + smoothly attenuated corner pixels
                let left_out = x.min(max_x);
                let right_out = (x + w).max(min_x);
                plot_shadow_span(buf, py, min_x, left_out);
                plot_shadow_span(buf, py, right_out, max_x);

                // Anti-aliased corner triangles outside the rounded silhouette
                let dy_c = if py < core_y0 {
                    core_y0 - py
                } else if py > core_y1 {
                    py - core_y1
                } else {
                    0
                };
                let dy2 = dy_c * dy_c;
                let row_base = (py as usize) * stride;
                for k in 0..r {
                    for px in [x + k, x + w - 1 - k] {
                        if px < min_x || px >= max_x {
                            continue;
                        }
                        let fill_cov = rounded_fill_coverage(px - x, ly, w, h, r);
                        if fill_cov >= 255 {
                            continue;
                        }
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
                        let base_a = (peak_alpha * t * t) / denom;
                        let a = (base_a * (255 - fill_cov) + 127) / 255;
                        if a > 0 {
                            let idx = row_base + (px as usize);
                            buf[idx] = blend_pixel(buf[idx], 0, 0, 0, a.min(200), fmt);
                        }
                    }
                }
            } else {
                // Skip strictly inside flat window interior
                let left_end = x.min(max_x);
                let right_start = (x + w).max(min_x);
                plot_shadow_span(buf, py, min_x, left_end);
                plot_shadow_span(buf, py, right_start, max_x);
            }
        } else {
            plot_shadow_span(buf, py, min_x, max_x);
        }
    }
}

/// Blits a decoded straight-alpha `ImageBuffer` (`0xAARRGGBB`) at `(dst_x, dst_y)` clipped to `clip`.
#[allow(clippy::too_many_arguments)]
pub fn blit_image_alpha_clipped(
    buf: &mut [u32],
    stride: usize,
    clip: (i32, i32, i32, i32),
    fmt: PixelFormat,
    img: &ImageBuffer,
    dst_x: i32,
    dst_y: i32,
    opacity: u8,
) {
    let (cx0, cy0, cx1, cy1) = clip;
    if opacity == 0 || img.width == 0 || img.height == 0 || cx0 >= cx1 || cy0 >= cy1 {
        return;
    }

    let iw = img.width as i32;
    let ih = img.height as i32;
    let x0 = dst_x.max(cx0);
    let y0 = dst_y.max(cy0);
    let x1 = (dst_x + iw).min(cx1);
    let y1 = (dst_y + ih).min(cy1);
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
/// (`sr * tr / 255`, preserving internal shading/opacity) clipped to `clip`.
#[allow(clippy::too_many_arguments)]
pub fn blit_image_tinted_clipped(
    buf: &mut [u32],
    stride: usize,
    clip: (i32, i32, i32, i32),
    fmt: PixelFormat,
    img: &ImageBuffer,
    dst_x: i32,
    dst_y: i32,
    tint: RgbColor,
    opacity: u8,
) {
    let (cx0, cy0, cx1, cy1) = clip;
    if opacity == 0 || img.width == 0 || img.height == 0 || cx0 >= cx1 || cy0 >= cy1 {
        return;
    }

    let iw = img.width as i32;
    let ih = img.height as i32;
    let x0 = dst_x.max(cx0);
    let y0 = dst_y.max(cy0);
    let x1 = (dst_x + iw).min(cx1);
    let y1 = (dst_y + ih).min(cy1);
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
