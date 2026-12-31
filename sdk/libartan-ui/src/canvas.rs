//! # 2D ARGB32 Software Canvas & System TrueType Font Cache (`sdk/libartan-ui/src/canvas.rs`)
//!
//! Renders rounded cards, borders, alpha-blended glass overlays, and crisp
//! anti-aliased text synchronized with Artan OS's active system TrueType (`.ttf`)
//! font via `SYS_GET_GLYPH` + a zero-syscall-per-frame local glyph cache.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use libartan::{get_glyph, image_decode, SharedGlyphMetrics};

use crate::font8x16::{glyph_16, CHAR_ADVANCE, GLYPH_H, GLYPH_W};

/// Cached anti-aliased system glyph rasterized via `SYS_GET_GLYPH`.
struct CachedGlyph {
    ch: char,
    px_h: i32,
    metrics: SharedGlyphMetrics,
    alpha: Vec<u8>,
}

struct GlyphCacheGuard {
    lock: AtomicBool,
    entries: UnsafeCell<Vec<CachedGlyph>>,
}

unsafe impl Sync for GlyphCacheGuard {}

impl GlyphCacheGuard {
    const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            entries: UnsafeCell::new(Vec::new()),
        }
    }

    #[inline]
    fn with<R>(&self, f: impl FnOnce(&mut Vec<CachedGlyph>) -> R) -> R {
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let res = unsafe { f(&mut *self.entries.get()) };
        self.lock.store(false, Ordering::Release);
        res
    }
}

static GLYPH_CACHE: GlyphCacheGuard = GlyphCacheGuard::new();

struct CachedNamedIcon {
    name: String,
    size: u32,
    width: u32,
    height: u32,
    pixels: Option<Vec<u32>>,
}

struct IconCacheGuard {
    lock: AtomicBool,
    entries: UnsafeCell<Vec<CachedNamedIcon>>,
}

unsafe impl Sync for IconCacheGuard {}

impl IconCacheGuard {
    const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            entries: UnsafeCell::new(Vec::new()),
        }
    }

    #[inline]
    fn with<R>(&self, f: impl FnOnce(&mut Vec<CachedNamedIcon>) -> R) -> R {
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let res = unsafe { f(&mut *self.entries.get()) };
        self.lock.store(false, Ordering::Release);
        res
    }
}

static NAMED_ICON_CACHE: IconCacheGuard = IconCacheGuard::new();

/// Clears the Ring 3 TrueType glyph cache (automatically invoked on `WIN_EVENT_FONT_CHANGED`).
pub fn clear_font_cache() {
    GLYPH_CACHE.with(|entries| entries.clear());
}

fn with_cached_glyph<R>(ch: char, px_h: i32, f: impl FnOnce(&SharedGlyphMetrics, &[u8]) -> R) -> Option<R> {
    let mut f_opt = Some(f);

    // 1. Fast cache hit path
    let found = GLYPH_CACHE.with(|entries| {
        if let Some(g) = entries.iter().find(|e| e.ch == ch && e.px_h == px_h) {
            f_opt.take().map(|cb| cb(&g.metrics, &g.alpha))
        } else {
            None
        }
    });
    if found.is_some() {
        return found;
    }

    // 2. Cache miss -> rasterize ONCE from the kernel's live active system font (`SYS_GET_GLYPH`)
    let mut scratch = [0u8; 4096];
    let metrics = get_glyph(ch, px_h, &mut scratch)?;
    let total = (metrics.width.max(0) as usize)
        .saturating_mul(metrics.height.max(0) as usize)
        .min(4096);
    let mut alpha = Vec::with_capacity(total);
    alpha.extend_from_slice(&scratch[..total]);

    let result = f_opt.take().map(|cb| cb(&metrics, &alpha))?;

    GLYPH_CACHE.with(|entries| {
        if entries.len() >= 512 {
            entries.remove(0);
        }
        entries.push(CachedGlyph {
            ch,
            px_h,
            metrics,
            alpha,
        });
    });

    Some(result)
}

pub use artan_ui::{Color, Rect};

/// Immediate-mode 2D software renderer operating directly over an SHM `u32` ARGB slice.
pub struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: i32,
    height: i32,
    clip: Option<Rect>,
    blur_radius: u8,
}

impl<'a> Canvas<'a> {
    pub fn new(pixels: &'a mut [u32], width: i32, height: i32) -> Self {
        Self::new_with_blur(pixels, width, height, 8)
    }

    pub fn new_with_blur(
        pixels: &'a mut [u32],
        width: i32,
        height: i32,
        blur_radius: u8,
    ) -> Self {
        Self {
            pixels,
            width,
            height,
            clip: None,
            blur_radius: blur_radius.min(16),
        }
    }

    #[inline]
    pub fn set_clip(&mut self, rect: Option<Rect>) {
        self.clip = rect;
    }

    #[inline]
    pub fn width(&self) -> i32 {
        self.width
    }

    #[inline]
    pub fn height(&self) -> i32 {
        self.height
    }

    /// Fills the entire surface with `color` (pass `Color::TRANSPARENT` to show Artan frosted glass behind).
    pub fn clear(&mut self, color: Color) {
        self.pixels.fill(color.0);
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: Color) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        if let Some(c) = self.clip {
            if !c.contains(x, y) {
                return;
            }
        }
        let a = color.a() as u32;
        if a == 0 {
            return;
        }
        let idx = (y as usize) * (self.width as usize) + (x as usize);
        if idx >= self.pixels.len() {
            return;
        }
        if a == 255 {
            self.pixels[idx] = color.0;
            return;
        }

        let dst = self.pixels[idx];
        let da = (dst >> 24) & 0xFF;
        if da == 0 {
            self.pixels[idx] = color.0;
            return;
        }

        let sr = (color.0 >> 16) & 0xFF;
        let sg = (color.0 >> 8) & 0xFF;
        let sb = color.0 & 0xFF;
        let dr = (dst >> 16) & 0xFF;
        let dg = (dst >> 8) & 0xFF;
        let db = dst & 0xFF;
        let inv = 255 - a;
        if da == 255 {
            let nr = (sr * a + dr * inv + 127) / 255;
            let ng = (sg * a + dg * inv + 127) / 255;
            let nb = (sb * a + db * inv + 127) / 255;
            self.pixels[idx] = (0xFF << 24) | (nr << 16) | (ng << 8) | nb;
        } else {
            let rem_da = (da * inv + 127) / 255;
            let na = (a + rem_da).min(255);
            if na == 0 {
                return;
            }
            let half = na / 2;
            let nr = ((sr * a + dr * rem_da + half) / na).min(255);
            let ng = ((sg * a + dg * rem_da + half) / na).min(255);
            let nb = ((sb * a + db * rem_da + half) / na).min(255);
            self.pixels[idx] = (na << 24) | (nr << 16) | (ng << 8) | nb;
        }
    }

    pub fn fill_rect(&mut self, r: Rect, color: Color) {
        let mut x0 = r.x.max(0);
        let mut y0 = r.y.max(0);
        let mut x1 = r.right().min(self.width);
        let mut y1 = r.bottom().min(self.height);
        if let Some(c) = self.clip {
            x0 = x0.max(c.x);
            y0 = y0.max(c.y);
            x1 = x1.min(c.right());
            y1 = y1.min(c.bottom());
        }
        if x0 >= x1 || y0 >= y1 || color.a() == 0 {
            return;
        }
        if color.a() == 255 {
            let stride = self.width as usize;
            for py in y0..y1 {
                let row = (py as usize) * stride;
                let s = row + (x0 as usize);
                let e = row + (x1 as usize);
                if e <= self.pixels.len() {
                    self.pixels[s..e].fill(color.0);
                }
            }
        } else {
            for py in y0..y1 {
                for px in x0..x1 {
                    self.blend_pixel(px, py, color);
                }
            }
        }
    }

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

    #[inline]
    fn corner_sd_q4(dx2: i32, dy2: i32, r: i32) -> i32 {
        let dist_q4 =
            Self::isqrt_u64(((dx2 as u64) * (dx2 as u64) + (dy2 as u64) * (dy2 as u64)) * 64)
                as i32;
        dist_q4 - r * 16
    }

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

    #[inline]
    fn sd_to_stroke_cov(sd_q4: i32) -> u32 {
        let d = (sd_q4 + 8).abs();
        if d >= 16 {
            0
        } else {
            (((16 - d) as u32) * 255 + 8) / 16
        }
    }

    /// Fills a rounded rectangle with smooth integer `Q4` SDF anti-aliased corners.
    pub fn fill_rounded_rect(&mut self, rect: Rect, radius: i32, color: Color) {
        if rect.w <= 0 || rect.h <= 0 || color.a() == 0 {
            return;
        }
        let r = radius.clamp(0, (rect.w / 2).min(rect.h / 2));
        if r == 0 {
            self.fill_rect(rect, color);
            return;
        }
        let base_a = color.a() as u32;
        for ly in 0..rect.h {
            let py = rect.y + ly;
            if py < 0 || py >= self.height {
                continue;
            }
            if ly >= r && ly < rect.h - r {
                self.fill_rect(Rect::new(rect.x, py, rect.w, 1), color);
                continue;
            }
            let dy2 = if ly < r {
                2 * r - (2 * ly + 1)
            } else {
                (2 * ly + 1) - 2 * (rect.h - r)
            };
            for k in 0..r {
                let dx2 = 2 * r - (2 * k + 1);
                let cov = Self::sd_to_fill_cov(Self::corner_sd_q4(dx2, dy2, r));
                if cov == 0 {
                    continue;
                }
                let eff_a = ((base_a * cov + 127) / 255) as u8;
                if eff_a == 0 {
                    continue;
                }
                let c = color.with_alpha(eff_a);
                let lx = rect.x + k;
                let rx = rect.x + rect.w - 1 - k;
                self.blend_pixel(lx, py, c);
                if rx > lx {
                    self.blend_pixel(rx, py, c);
                }
            }
            let mid_w = rect.w - r * 2;
            if mid_w > 0 {
                self.fill_rect(Rect::new(rect.x + r, py, mid_w, 1), color);
            }
        }
    }

    /// Strokes a smooth 1px anti-aliased rounded rectangle border.
    pub fn stroke_rounded_rect(&mut self, rect: Rect, radius: i32, color: Color) {
        if rect.w <= 1 || rect.h <= 1 || color.a() == 0 {
            return;
        }
        let r = radius.clamp(0, (rect.w / 2).min(rect.h / 2));
        let base_a = color.a() as u32;

        // Flat top & bottom edges
        let mid_w = rect.w - r * 2;
        if mid_w > 0 {
            self.fill_rect(Rect::new(rect.x + r, rect.y, mid_w, 1), color);
            self.fill_rect(Rect::new(rect.x + r, rect.bottom() - 1, mid_w, 1), color);
        }
        // Flat left & right edges
        let mid_h = rect.h - r * 2;
        if mid_h > 0 {
            self.fill_rect(Rect::new(rect.x, rect.y + r, 1, mid_h), color);
            self.fill_rect(Rect::new(rect.right() - 1, rect.y + r, 1, mid_h), color);
        }
        // Four symmetric anti-aliased corner arcs
        if r > 0 {
            for ky in 0..r {
                let dy2 = 2 * r - (2 * ky + 1);
                let top_y = rect.y + ky;
                let bot_y = rect.bottom() - 1 - ky;
                for kx in 0..r {
                    let dx2 = 2 * r - (2 * kx + 1);
                    let cov = Self::sd_to_stroke_cov(Self::corner_sd_q4(dx2, dy2, r));
                    if cov == 0 {
                        continue;
                    }
                    let eff_a = ((base_a * cov + 127) / 255) as u8;
                    if eff_a == 0 {
                        continue;
                    }
                    let c = color.with_alpha(eff_a);
                    let lx = rect.x + kx;
                    let rx = rect.right() - 1 - kx;
                    self.blend_pixel(lx, top_y, c);
                    if rx > lx {
                        self.blend_pixel(rx, top_y, c);
                    }
                    if bot_y > top_y {
                        self.blend_pixel(lx, bot_y, c);
                        if rx > lx {
                            self.blend_pixel(rx, bot_y, c);
                        }
                    }
                }
            }
        }
    }

    /// Measures exact text pixel width at integer `scale` (`1` = 16px, `2` = 32px, `3` = 48px)
    /// using the live active system TrueType (`.ttf`) font metrics!
    pub fn measure_text(text: &str, scale: i32) -> i32 {
        let s = scale.clamp(1, 3);
        let px_h = (16 * s).clamp(16, 48);
        let mut total = 0i32;
        for ch in text.chars() {
            let adv = with_cached_glyph(ch, px_h, |m, _| m.advance).unwrap_or(CHAR_ADVANCE * s);
            total += adv;
        }
        total
    }

    fn blit_alpha_glyph(
        &mut self,
        x: i32,
        y: i32,
        m: &SharedGlyphMetrics,
        alpha: &[u8],
        color: Color,
        clip_right: i32,
    ) {
        self.blit_alpha_glyph_styled(x, y, m, alpha, color, clip_right, false, false);
    }

    fn blit_alpha_glyph_styled(
        &mut self,
        x: i32,
        y: i32,
        m: &SharedGlyphMetrics,
        alpha: &[u8],
        color: Color,
        clip_right: i32,
        bold: bool,
        italic: bool,
    ) {
        if m.width <= 0 || m.height <= 0 || alpha.is_empty() {
            return;
        }
        let base_a = color.a() as u32;
        let gx0 = x + m.x_off;
        let gy0 = y + m.y_off;
        let max_x = self.width.min(clip_right);

        for ry in 0..m.height {
            let py = gy0 + ry;
            if py < 0 || py >= self.height {
                continue;
            }
            let shear = if italic {
                (m.height - 1 - ry).max(0) / 4
            } else {
                0
            };
            let row_off = (ry as usize) * (m.width as usize);
            for rx in 0..m.width {
                let idx = row_off + (rx as usize);
                if idx >= alpha.len() {
                    break;
                }
                let ga = alpha[idx] as u32;
                if ga == 0 {
                    continue;
                }
                let px = gx0 + rx + shear;
                let eff_a = ((ga * base_a + 127) / 255) as u8;
                if px >= 0 && px < max_x {
                    self.blend_pixel(px, py, color.with_alpha(eff_a));
                }
                if bold {
                    let bpx = px + 1;
                    if bpx >= 0 && bpx < max_x {
                        let bold_a = ((eff_a as u32 * 3) / 4) as u8;
                        if bold_a > 0 {
                            self.blend_pixel(bpx, py, color.with_alpha(bold_a));
                        }
                    }
                }
            }
        }
    }

    fn draw_char_fallback(&mut self, x: i32, y: i32, ch: char, color: Color, scale: i32) {
        let s = scale.max(1);
        let glyph = glyph_16(ch);
        for (row, &bits) in glyph.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            for col in 0..GLYPH_W {
                if ((bits >> (7 - col)) & 1) == 0 {
                    continue;
                }
                let px0 = x + col * s;
                let py0 = y + (row as i32) * s;
                for sy in 0..s {
                    for sx in 0..s {
                        self.blend_pixel(px0 + sx, py0 + sy, color);
                    }
                }
            }
        }
    }

    /// Draws UTF-8 text at `scale` (`1` = 16px, `2` = 32px, `3` = 48px) using Artan OS's active system font.
    pub fn draw_text_scaled(
        &mut self,
        mut x: i32,
        y: i32,
        text: &str,
        color: Color,
        scale: i32,
        max_w: i32,
    ) {
        if max_w <= 0 {
            return;
        }
        let s = scale.clamp(1, 3);
        let px_h = (16 * s).clamp(16, 48);
        let limit_x = x + max_w;

        for ch in text.chars() {
            if x >= limit_x {
                break;
            }
            let drawn = with_cached_glyph(ch, px_h, |m, alpha| {
                self.blit_alpha_glyph(x, y, m, alpha, color, limit_x);
                m.advance
            });
            match drawn {
                Some(adv) => x += adv,
                None => {
                    if ch != ' ' {
                        self.draw_char_fallback(x, y, ch, color, s);
                    }
                    x += CHAR_ADVANCE * s;
                }
            }
        }
    }

    #[inline]
    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, color: Color, max_w: i32) {
        self.draw_text_scaled(x, y, text, color, 1, max_w);
    }

    /// Draws UTF-8 text at an explicit TrueType pixel height (`12..=48px`, e.g. `13px` tray labels).
    pub fn draw_text_px(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: Color,
        px_height: i32,
        max_w: i32,
    ) {
        let _ = self.draw_text_styled_px(x, y, text, color, px_height, max_w, false, false);
    }

    /// Draws UTF-8 text at an explicit TrueType pixel height (`12..=48px`) with optional
    /// faux-bold and sheared italic styling, returning total horizontal advance in pixels.
    pub fn draw_text_styled_px(
        &mut self,
        mut x: i32,
        y: i32,
        text: &str,
        color: Color,
        px_height: i32,
        max_w: i32,
        bold: bool,
        italic: bool,
    ) -> i32 {
        if max_w <= 0 {
            return 0;
        }
        let start_x = x;
        let ph = px_height.clamp(12, 48);
        let limit_x = x + max_w;
        for ch in text.chars() {
            if x >= limit_x {
                break;
            }
            let drawn = with_cached_glyph(ch, ph, |m, alpha| {
                self.blit_alpha_glyph_styled(x, y, m, alpha, color, limit_x, bold, italic);
                m.advance
            });
            match drawn {
                Some(adv) => x += adv,
                None => {
                    if ch != ' ' {
                        self.draw_char_fallback(x, y, ch, color, 1);
                        if bold {
                            self.draw_char_fallback(x + 1, y, ch, color.with_alpha((color.a() as u32 * 3 / 4) as u8), 1);
                        }
                    }
                    x += (CHAR_ADVANCE * ph) / 16;
                }
            }
        }
        x - start_x
    }

    /// Measures UTF-8 text width at an explicit TrueType pixel height (`12..=48px`).
    pub fn measure_text_px(text: &str, px_height: i32) -> i32 {
        let ph = px_height.clamp(12, 48);
        let mut total = 0i32;
        for ch in text.chars() {
            let adv = with_cached_glyph(ch, ph, |m, _| m.advance)
                .unwrap_or((CHAR_ADVANCE * ph) / 16);
            total += adv;
        }
        total
    }

    pub fn draw_text_centered(&mut self, rect: Rect, text: &str, color: Color, scale: i32) {
        let s = scale.clamp(1, 3);
        let tw = Self::measure_text(text, s).min(rect.w);
        let th = GLYPH_H * s;
        let tx = rect.x + (rect.w - tw) / 2;
        let ty = rect.y + (rect.h - th) / 2;
        self.draw_text_scaled(tx, ty, text, color, s, rect.w);
    }

    pub fn draw_text_right(&mut self, rect: Rect, text: &str, color: Color, scale: i32, pad_r: i32) {
        let s = scale.clamp(1, 3);
        let full_w = Self::measure_text(text, s);
        let th = GLYPH_H * s;
        let avail_w = (rect.w - pad_r * 2).max(0);
        let ty = rect.y + (rect.h - th) / 2;
        if full_w <= avail_w {
            let tx = rect.right() - pad_r - full_w;
            self.draw_text_scaled(tx, ty, text, color, s, avail_w);
        } else {
            // Trim leading characters until trailing part fits inside `avail_w`.
            let mut slice = text;
            while Self::measure_text(slice, s) > avail_w {
                let mut chars = slice.chars();
                if chars.next().is_none() {
                    break;
                }
                slice = chars.as_str();
            }
            let fit_w = Self::measure_text(slice, s);
            let tx = rect.right() - pad_r - fit_w;
            self.draw_text_scaled(tx, ty, slice, color, s, avail_w);
        }
    }

    /// Blits an opaque `0xAARRGGBB` pixel buffer (`src_w x src_h`) onto the canvas at `(dst_x, dst_y)`.
    pub fn blit_argb32(&mut self, dst_x: i32, dst_y: i32, src_w: i32, src_h: i32, pixels: &[u32]) {
        if src_w <= 0 || src_h <= 0 || pixels.len() < (src_w as usize) * (src_h as usize) {
            return;
        }
        let x0 = dst_x.max(0);
        let y0 = dst_y.max(0);
        let x1 = (dst_x + src_w).min(self.width);
        let y1 = (dst_y + src_h).min(self.height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let copy_w = (x1 - x0) as usize;
        let sx0 = (x0 - dst_x) as usize;
        for py in y0..y1 {
            let sy = (py - dst_y) as usize;
            let src_off = sy * (src_w as usize) + sx0;
            let dst_off = (py as usize) * (self.width as usize) + (x0 as usize);
            self.pixels[dst_off..dst_off + copy_w]
                .copy_from_slice(&pixels[src_off..src_off + copy_w]);
        }
    }

    /// Blits a scaled `0xAARRGGBB` pixel buffer into `dst`, clipped cleanly to `clip`
    /// using premultiplied-alpha area-box downsampling or 16.8 bilinear upsampling (no pixelation!).
    #[allow(clippy::too_many_arguments)]
    pub fn blit_argb32_scaled_clipped(
        &mut self,
        dst: Rect,
        clip: Rect,
        src_w: i32,
        src_h: i32,
        pixels: &[u32],
        alpha_blend: bool,
    ) {
        if dst.w <= 0
            || dst.h <= 0
            || src_w <= 0
            || src_h <= 0
            || pixels.len() < (src_w as usize) * (src_h as usize)
        {
            return;
        }
        let x0 = dst.x.max(clip.x).max(0);
        let y0 = dst.y.max(clip.y).max(0);
        let x1 = dst.right().min(clip.right()).min(self.width);
        let y1 = dst.bottom().min(clip.bottom()).min(self.height);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let sw = src_w as usize;
        let sh = src_h as usize;
        let dw = dst.w as usize;
        let dh = dst.h as usize;

        if dw == sw && dh == sh {
            for py in y0..y1 {
                let sy = (py - dst.y) as usize;
                let src_row = sy * sw;
                for px in x0..x1 {
                    let sx = (px - dst.x) as usize;
                    let c = Color(pixels[src_row + sx]);
                    if alpha_blend && c.a() < 255 {
                        self.blend_pixel(px, py, c);
                    } else {
                        self.pixels[(py as usize) * (self.width as usize) + (px as usize)] =
                            c.0 | 0xFF00_0000;
                    }
                }
            }
            return;
        }

        if dw < sw || dh < sh {
            // Exact fixed-point Q8 fractional area-integration downsampling (zero edge shimmer).
            let sw_u = sw as u64;
            let sh_u = sh as u64;
            let dw_u = dw as u64;
            let dh_u = dh as u64;
            for py in y0..y1 {
                let dy = (py - dst.y) as u64;
                let y0_q8 = (dy * sh_u * 256) / dh_u;
                let y1_q8 = (((dy + 1) * sh_u * 256) / dh_u).max(y0_q8 + 1);
                let sy_start = (y0_q8 >> 8) as usize;
                let sy_end = (((y1_q8 - 1) >> 8) as usize).min(sh - 1);
                for px in x0..x1 {
                    let dx = (px - dst.x) as u64;
                    let x0_q8 = (dx * sw_u * 256) / dw_u;
                    let x1_q8 = (((dx + 1) * sw_u * 256) / dw_u).max(x0_q8 + 1);
                    let sx_start = (x0_q8 >> 8) as usize;
                    let sx_end = (((x1_q8 - 1) >> 8) as usize).min(sw - 1);

                    let mut sw_tot = 0u64;
                    let mut sa = 0u64;
                    let mut sr = 0u64;
                    let mut sg = 0u64;
                    let mut sb = 0u64;
                    for sy in sy_start..=sy_end {
                        let wy = y1_q8.min(((sy as u64) + 1) << 8) - y0_q8.max((sy as u64) << 8);
                        if wy == 0 {
                            continue;
                        }
                        let row = sy * sw;
                        for sx in sx_start..=sx_end {
                            let wx = x1_q8.min(((sx as u64) + 1) << 8) - x0_q8.max((sx as u64) << 8);
                            if wx == 0 {
                                continue;
                            }
                            let w = wx * wy;
                            let p = pixels[row + sx];
                            let a = ((p >> 24) & 0xFF) as u64;
                            let aw = a * w;
                            sw_tot += w;
                            sa += aw;
                            sr += (((p >> 16) & 0xFF) as u64) * aw;
                            sg += (((p >> 8) & 0xFF) as u64) * aw;
                            sb += ((p & 0xFF) as u64) * aw;
                        }
                    }
                    let oa = ((sa + sw_tot / 2) / sw_tot.max(1)).min(255) as u8;
                    if sa == 0 || oa == 0 {
                        continue;
                    }
                    let r = ((sr + sa / 2) / sa).min(255) as u8;
                    let g = ((sg + sa / 2) / sa).min(255) as u8;
                    let b = ((sb + sa / 2) / sa).min(255) as u8;
                    if alpha_blend && oa < 255 {
                        self.blend_pixel(px, py, Color::rgba(r, g, b, oa));
                    } else {
                        self.pixels[(py as usize) * (self.width as usize) + (px as usize)] =
                            0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                    }
                }
            }
            return;
        }

        // Fixed-point 16.8 premultiplied-alpha bilinear upsampling (zero jaggedness, zero dark halos).
        let sm1_x = sw.saturating_sub(1);
        let sm1_y = sh.saturating_sub(1);
        let dm1_x = dw.saturating_sub(1).max(1);
        let dm1_y = dh.saturating_sub(1).max(1);
        for py in y0..y1 {
            let dy = (py - dst.y) as usize;
            let fy = (dy * sm1_y * 256) / dm1_y;
            let iy0 = (fy >> 8).min(sm1_y);
            let iy1 = (iy0 + 1).min(sm1_y);
            let wy = (fy & 0xFF) as u64;
            let iwy = 256 - wy;
            for px in x0..x1 {
                let dx = (px - dst.x) as usize;
                let fx = (dx * sm1_x * 256) / dm1_x;
                let ix0 = (fx >> 8).min(sm1_x);
                let ix1 = (ix0 + 1).min(sm1_x);
                let wx = (fx & 0xFF) as u64;
                let iwx = 256 - wx;

                let p00 = pixels[iy0 * sw + ix0];
                let p10 = pixels[iy0 * sw + ix1];
                let p01 = pixels[iy1 * sw + ix0];
                let p11 = pixels[iy1 * sw + ix1];

                let w00 = iwx * iwy;
                let w10 = wx * iwy;
                let w01 = iwx * wy;
                let w11 = wx * wy;

                let a00 = ((p00 >> 24) & 0xFF) as u64;
                let a10 = ((p10 >> 24) & 0xFF) as u64;
                let a01 = ((p01 >> 24) & 0xFF) as u64;
                let a11 = ((p11 >> 24) & 0xFF) as u64;
                let sa = a00 * w00 + a10 * w10 + a01 * w01 + a11 * w11;
                let oa = ((sa + 32768) >> 16).min(255) as u8;
                if sa == 0 || oa == 0 {
                    continue;
                }
                let pr = |shift: u32| -> u8 {
                    let c00 = ((p00 >> shift) & 0xFF) as u64 * a00;
                    let c10 = ((p10 >> shift) & 0xFF) as u64 * a10;
                    let c01 = ((p01 >> shift) & 0xFF) as u64 * a01;
                    let c11 = ((p11 >> shift) & 0xFF) as u64 * a11;
                    let num = c00 * w00 + c10 * w10 + c01 * w01 + c11 * w11;
                    ((num + sa / 2) / sa).min(255) as u8
                };
                let r = pr(16);
                let g = pr(8);
                let b = pr(0);
                if alpha_blend && oa < 255 {
                    self.blend_pixel(px, py, Color::rgba(r, g, b, oa));
                } else {
                    self.pixels[(py as usize) * (self.width as usize) + (px as usize)] =
                        0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                }
            }
        }
    }

    /// Draws a smooth sub-pixel anti-aliased SDF capsule line of `thickness` pixels (`1..=5`)
    /// between `(x0, y0)` and `(x1, y1)` using pure-integer `Q4` distance evaluation.
    pub fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, thickness: i32, color: Color) {
        if color.a() == 0 {
            return;
        }
        let t = thickness.clamp(1, 5);
        let half = t / 2;
        if y0 == y1 {
            let lx = x0.min(x1);
            let w = (x0 - x1).abs() + 1;
            self.fill_rect(Rect::new(lx, y0 - half, w, t), color);
            return;
        }
        if x0 == x1 {
            let ty = y0.min(y1);
            let h = (y0 - y1).abs() + 1;
            self.fill_rect(Rect::new(x0 - half, ty, t, h), color);
            return;
        }

        let vx = (x1 - x0) as i64;
        let vy = (y1 - y0) as i64;
        let len2 = vx * vx + vy * vy;
        if len2 == 0 {
            self.fill_circle(x0, y0, (t + 1) / 2, color);
            return;
        }

        let half_q4 = t * 8;
        let max_q4 = half_q4 + 8;
        let min_q4 = half_q4 - 8;
        let pad = (t + 3) / 2 + 1;
        let base_a = color.a() as u32;

        let mut clip_x0 = 0;
        let mut clip_y0 = 0;
        let mut clip_x1 = self.width - 1;
        let mut clip_y1 = self.height - 1;
        if let Some(c) = self.clip {
            clip_x0 = clip_x0.max(c.x);
            clip_y0 = clip_y0.max(c.y);
            clip_x1 = clip_x1.min(c.right() - 1);
            clip_y1 = clip_y1.min(c.bottom() - 1);
        }
        if clip_x0 > clip_x1 || clip_y0 > clip_y1 {
            return;
        }

        let min_y = (y0.min(y1) - pad).max(clip_y0);
        let max_y = (y0.max(y1) + pad).min(clip_y1);
        let bb_min_x = (x0.min(x1) - pad).max(clip_x0);
        let bb_max_x = (x0.max(x1) + pad).min(clip_x1);
        if min_y > max_y || bb_min_x > bb_max_x {
            return;
        }

        let abs_vx = vx.abs();
        let abs_vy = vy.abs().max(1);
        let x_pad = (pad as i64 + (abs_vx * (pad as i64 + 1)) / abs_vy).min(abs_vx + pad as i64) as i32;

        for py in min_y..=max_y {
            let dy = (py - y0) as i64;
            let x_mid = x0 + ((dy * vx) / vy) as i32;
            let row_x0 = (x_mid - x_pad).max(bb_min_x);
            let row_x1 = (x_mid + x_pad).min(bb_max_x);
            for px in row_x0..=row_x1 {
                let dx = (px - x0) as i64;
                let dot = dx * vx + dy * vy;
                let t_q12 = ((dot * 4096) / len2).clamp(0, 4096);
                let dx_q4 = (dx * 16) - ((vx * t_q12 + 128) >> 8);
                let dy_q4 = (dy * 16) - ((vy * t_q12 + 128) >> 8);
                let dist_q4 = Self::isqrt_u64((dx_q4 * dx_q4 + dy_q4 * dy_q4) as u64) as i32;
                if dist_q4 >= max_q4 {
                    continue;
                }
                let cov = if dist_q4 <= min_q4 {
                    255u32
                } else {
                    (((max_q4 - dist_q4) as u32) * 255 + 8) / 16
                };
                if cov == 0 {
                    continue;
                }
                let eff_a = ((base_a * cov + 127) / 255) as u8;
                if eff_a > 0 {
                    self.blend_pixel(px, py, color.with_alpha(eff_a));
                }
            }
        }
    }

    /// Draws a filled circle centered at `(cx, cy)` with radius `r`.
    pub fn fill_circle(&mut self, cx: i32, cy: i32, r: i32, color: Color) {
        if r <= 0 {
            return;
        }
        self.fill_rounded_rect(Rect::new(cx - r, cy - r, r * 2, r * 2), r, color);
    }

    /// Strokes a 1px anti-aliased circle centered at `(cx, cy)` with radius `r`.
    pub fn stroke_circle(&mut self, cx: i32, cy: i32, r: i32, color: Color) {
        if r <= 1 {
            return;
        }
        self.stroke_rounded_rect(Rect::new(cx - r, cy - r, r * 2, r * 2), r, color);
    }

    #[inline]
    fn rounded_fill_cov(lx: i32, ly: i32, w: i32, h: i32, radius: i32) -> u32 {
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
        Self::sd_to_fill_cov(Self::corner_sd_q4(dx2, dy2, r))
    }

    /// Applies a multi-pass separable `O(1)`-per-pixel integer box blur over `self.pixels`
    /// in premultiplied ARGB space inside `rect` clipped to `corner_radius`.
    pub fn blur_rounded_rect(
        &mut self,
        rect: Rect,
        corner_radius: i32,
        blur_radius: u8,
        passes: u8,
    ) {
        if blur_radius == 0 || passes == 0 || rect.w <= 2 || rect.h <= 2 {
            return;
        }
        let mut x0 = rect.x.max(0);
        let mut y0 = rect.y.max(0);
        let mut x1 = rect.right().min(self.width);
        let mut y1 = rect.bottom().min(self.height);
        if let Some(c) = self.clip {
            x0 = x0.max(c.x);
            y0 = y0.max(c.y);
            x1 = x1.min(c.right());
            y1 = y1.min(c.bottom());
        }
        if x1 - x0 <= 2 || y1 - y0 <= 2 {
            return;
        }

        let rw = (x1 - x0) as usize;
        let rh = (y1 - y0) as usize;
        let r = (blur_radius as usize)
            .min((rw / 2).max(1))
            .min((rh / 2).max(1));
        if r == 0 {
            return;
        }

        let stride = self.width as usize;
        let total = rw * rh;
        let mut work = vec![0u32; total];
        let mut scratch = vec![0u32; total];

        // Pack into premultiplied ARGB so transparent pixels never bleed dark halos.
        for ry in 0..rh {
            let src_row = (y0 as usize + ry) * stride + (x0 as usize);
            let dst_row = ry * rw;
            for rx in 0..rw {
                let p = self.pixels[src_row + rx];
                let a = (p >> 24) & 0xFF;
                if a == 0 {
                    work[dst_row + rx] = 0;
                } else if a == 255 {
                    work[dst_row + rx] = p;
                } else {
                    let pr = (((p >> 16) & 0xFF) * a + 127) / 255;
                    let pg = (((p >> 8) & 0xFF) * a + 127) / 255;
                    let pb = ((p & 0xFF) * a + 127) / 255;
                    work[dst_row + rx] = (a << 24) | (pr << 16) | (pg << 8) | pb;
                }
            }
        }

        let diam = (2 * r + 1) as u32;
        let inv = ((1u32 << 16) + (diam >> 1)) / diam;
        let total_passes = passes.min(2);

        for _ in 0..total_passes {
            // Horizontal pass: work -> scratch
            for ry in 0..rh {
                let row = ry * rw;
                let p0 = work[row];
                let mult = (r + 1) as u32;
                let mut sa = ((p0 >> 24) & 0xFF) * mult;
                let mut sr = ((p0 >> 16) & 0xFF) * mult;
                let mut sg = ((p0 >> 8) & 0xFF) * mult;
                let mut sb = (p0 & 0xFF) * mult;

                for i in 1..=r {
                    let p = work[row + i.min(rw - 1)];
                    sa += (p >> 24) & 0xFF;
                    sr += (p >> 16) & 0xFF;
                    sg += (p >> 8) & 0xFF;
                    sb += p & 0xFF;
                }

                for rx in 0..rw {
                    let aa = ((sa * inv + 32768) >> 16).min(255);
                    let ar = ((sr * inv + 32768) >> 16).min(255);
                    let ag = ((sg * inv + 32768) >> 16).min(255);
                    let ab = ((sb * inv + 32768) >> 16).min(255);
                    scratch[row + rx] = (aa << 24) | (ar << 16) | (ag << 8) | ab;

                    let out_p = work[row + rx.saturating_sub(r)];
                    let in_p = work[row + (rx + r + 1).min(rw - 1)];
                    sa = sa + ((in_p >> 24) & 0xFF) - ((out_p >> 24) & 0xFF);
                    sr = sr + ((in_p >> 16) & 0xFF) - ((out_p >> 16) & 0xFF);
                    sg = sg + ((in_p >> 8) & 0xFF) - ((out_p >> 8) & 0xFF);
                    sb = sb + (in_p & 0xFF) - (out_p & 0xFF);
                }
            }

            // Vertical pass: scratch -> work
            for rx in 0..rw {
                let p0 = scratch[rx];
                let mult = (r + 1) as u32;
                let mut sa = ((p0 >> 24) & 0xFF) * mult;
                let mut sr = ((p0 >> 16) & 0xFF) * mult;
                let mut sg = ((p0 >> 8) & 0xFF) * mult;
                let mut sb = (p0 & 0xFF) * mult;

                for i in 1..=r {
                    let p = scratch[i.min(rh - 1) * rw + rx];
                    sa += (p >> 24) & 0xFF;
                    sr += (p >> 16) & 0xFF;
                    sg += (p >> 8) & 0xFF;
                    sb += p & 0xFF;
                }

                for ry in 0..rh {
                    let aa = ((sa * inv + 32768) >> 16).min(255);
                    let ar = ((sr * inv + 32768) >> 16).min(255);
                    let ag = ((sg * inv + 32768) >> 16).min(255);
                    let ab = ((sb * inv + 32768) >> 16).min(255);
                    work[ry * rw + rx] = (aa << 24) | (ar << 16) | (ag << 8) | ab;

                    let out_p = scratch[ry.saturating_sub(r) * rw + rx];
                    let in_p = scratch[(ry + r + 1).min(rh - 1) * rw + rx];
                    sa = sa + ((in_p >> 24) & 0xFF) - ((out_p >> 24) & 0xFF);
                    sr = sr + ((in_p >> 16) & 0xFF) - ((out_p >> 16) & 0xFF);
                    sg = sg + ((in_p >> 8) & 0xFF) - ((out_p >> 8) & 0xFF);
                    sb = sb + (in_p & 0xFF) - (out_p & 0xFF);
                }
            }
        }

        // Unpremultiply and write back with smooth Q4 SDF rounded-corner clipping.
        let clip_corners = corner_radius > 0;
        for ry in 0..rh {
            let py = y0 + (ry as i32);
            let ly = py - rect.y;
            let dst_row = (py as usize) * stride + (x0 as usize);
            let src_row = ry * rw;
            for rx in 0..rw {
                let cov = if clip_corners {
                    let lx = (x0 + rx as i32) - rect.x;
                    Self::rounded_fill_cov(lx, ly, rect.w, rect.h, corner_radius)
                } else {
                    255
                };
                if cov == 0 {
                    continue;
                }
                let p = work[src_row + rx];
                let pa = (p >> 24) & 0xFF;
                let blur_px = if pa == 0 {
                    0u32
                } else if pa == 255 {
                    p
                } else {
                    let half = pa / 2;
                    let ur = ((((p >> 16) & 0xFF) * 255 + half) / pa).min(255);
                    let ug = ((((p >> 8) & 0xFF) * 255 + half) / pa).min(255);
                    let ub = (((p & 0xFF) * 255 + half) / pa).min(255);
                    (pa << 24) | (ur << 16) | (ug << 8) | ub
                };
                if cov == 255 {
                    self.pixels[dst_row + rx] = blur_px;
                } else {
                    let dst = self.pixels[dst_row + rx];
                    let inv_c = 255 - cov;
                    let da = (dst >> 24) & 0xFF;
                    let dr = (dst >> 16) & 0xFF;
                    let dg = (dst >> 8) & 0xFF;
                    let db = dst & 0xFF;
                    let ba = (blur_px >> 24) & 0xFF;
                    let br = (blur_px >> 16) & 0xFF;
                    let bg = (blur_px >> 8) & 0xFF;
                    let bb = blur_px & 0xFF;
                    let oa = (ba * cov + da * inv_c + 127) / 255;
                    let or = (br * cov + dr * inv_c + 127) / 255;
                    let og = (bg * cov + dg * inv_c + 127) / 255;
                    let ob = (bb * cov + db * inv_c + 127) / 255;
                    self.pixels[dst_row + rx] = (oa << 24) | (or << 16) | (og << 8) | ob;
                }
            }
        }
    }
}

impl<'a> artan_ui::UiPainter for Canvas<'a> {
    #[inline]
    fn width(&self) -> i32 {
        Canvas::width(self)
    }

    #[inline]
    fn height(&self) -> i32 {
        Canvas::height(self)
    }

    #[inline]
    fn fill_rect(&mut self, rect: Rect, color: Color) {
        Canvas::fill_rect(self, rect, color);
    }

    #[inline]
    fn fill_rounded_rect(&mut self, rect: Rect, radius: i32, color: Color) {
        Canvas::fill_rounded_rect(self, rect, radius, color);
    }

    #[inline]
    fn stroke_rounded_rect(&mut self, rect: Rect, radius: i32, color: Color) {
        Canvas::stroke_rounded_rect(self, rect, radius, color);
    }

    #[inline]
    fn fill_circle(&mut self, cx: i32, cy: i32, radius: i32, color: Color) {
        Canvas::fill_circle(self, cx, cy, radius, color);
    }

    #[inline]
    fn stroke_circle(&mut self, cx: i32, cy: i32, radius: i32, color: Color) {
        Canvas::stroke_circle(self, cx, cy, radius, color);
    }

    #[inline]
    fn draw_text(&mut self, x: i32, y: i32, text: &str, color: Color, max_w: i32) {
        Canvas::draw_text(self, x, y, text, color, max_w);
    }

    #[inline]
    fn draw_text_px(&mut self, x: i32, y: i32, text: &str, color: Color, px_height: i32, max_w: i32) {
        Canvas::draw_text_px(self, x, y, text, color, px_height, max_w);
    }

    #[inline]
    fn draw_text_scaled(&mut self, x: i32, y: i32, text: &str, color: Color, scale: i32, max_w: i32) {
        Canvas::draw_text_scaled(self, x, y, text, color, scale, max_w);
    }

    #[inline]
    fn draw_text_centered(&mut self, rect: Rect, text: &str, color: Color, scale: i32) {
        Canvas::draw_text_centered(self, rect, text, color, scale);
    }

    #[inline]
    fn draw_text_right(&mut self, rect: Rect, text: &str, color: Color, scale: i32, pad_right: i32) {
        Canvas::draw_text_right(self, rect, text, color, scale, pad_right);
    }

    #[inline]
    fn set_clip(&mut self, rect: Option<Rect>) {
        Canvas::set_clip(self, rect);
    }

    fn draw_glass_rect(
        &mut self,
        rect: Rect,
        radius: i32,
        tint: Color,
        border: Color,
        opacity: u8,
        is_light: bool,
    ) {
        if opacity <= 4 || rect.w <= 0 || rect.h <= 0 {
            return;
        }
        let fill = tint.scale_alpha(opacity);
        if self.blur_radius > 0 && fill.a() < 255 {
            self.blur_rounded_rect(rect, radius, self.blur_radius, 2);
        }
        if fill.a() > 0 {
            self.fill_rounded_rect(rect, radius, fill);
        }
        let hi_base: u32 = if is_light { 112 } else { 34 };
        let hi_a = ((hi_base * (opacity as u32) + 127) / 255) as u8;
        let r = radius.clamp(0, (rect.w / 2).min(rect.h / 2));
        if hi_a > 0 && rect.w > r * 2 {
            self.fill_rect(
                Rect::new(rect.x + r, rect.y + 1, rect.w - r * 2, 1),
                Color::rgba(255, 255, 255, hi_a),
            );
        }
        let rim = border.scale_alpha(opacity);
        if rim.a() > 0 {
            self.stroke_rounded_rect(rect, radius, rim);
        }
    }

    fn draw_soft_shadow(&mut self, rect: Rect, radius: i32, spread: i32, alpha: u8) {
        if alpha <= 4 || spread <= 0 || rect.w <= 0 || rect.h <= 0 {
            return;
        }
        let s1 = spread.clamp(3, 14);
        let s2 = (s1 * 2) / 3;
        let s3 = (s1 / 3).max(1);
        let a1 = (((alpha as u32) * 14) / 255).min(24) as u8;
        let a2 = (((alpha as u32) * 26) / 255).min(42) as u8;
        let a3 = (((alpha as u32) * 44) / 255).min(68) as u8;
        let shells = [(s1, 3, a1), (s2, 2, a2), (s3, 1, a3)];
        for (pad, dy, a) in shells {
            if a > 0 {
                self.fill_rounded_rect(
                    Rect::new(rect.x - pad, rect.y - pad + dy, rect.w + pad * 2, rect.h + pad * 2),
                    radius + pad,
                    Color::rgba(0, 0, 0, a),
                );
            }
        }
    }

    #[inline]
    fn blit_argb32_scaled_clipped(
        &mut self,
        dst: Rect,
        clip: Rect,
        src_w: i32,
        src_h: i32,
        pixels: &[u32],
        has_alpha: bool,
    ) {
        Canvas::blit_argb32_scaled_clipped(self, dst, clip, src_w, src_h, pixels, has_alpha);
    }

    fn draw_named_icon(
        &mut self,
        name: &str,
        x: i32,
        y: i32,
        size: i32,
        tint: Option<Color>,
        alpha: u8,
    ) -> bool {
        if size <= 0 || alpha == 0 {
            return true;
        }
        let sz = (size as u32).clamp(8, 128);

        let cached_miss_or_hit = NAMED_ICON_CACHE.with(|entries| {
            entries
                .iter()
                .find(|e| e.size == sz && e.name == name)
                .map(|e| {
                    e.pixels
                        .as_ref()
                        .map(|px| (e.width as i32, e.height as i32, px.clone()))
                })
        });

        let decoded: Option<(i32, i32, Vec<u32>)> = match cached_miss_or_hit {
            Some(existing) => existing,
            None => {
                let path = format!("/System/ui/Icons/{}.png", name);
                let cap_sz = sz.max(16) as usize;
                let mut buf = vec![0u32; cap_sz * cap_sz];
                let loaded = image_decode(&path, sz, sz, &mut buf).and_then(|meta| {
                    let count = (meta.width as usize).saturating_mul(meta.height as usize);
                    if count == 0 || count > buf.len() {
                        None
                    } else {
                        buf.truncate(count);
                        Some((meta.width, meta.height, buf))
                    }
                });
                NAMED_ICON_CACHE.with(|entries| {
                    if entries.len() >= 96 {
                        entries.remove(0);
                    }
                    entries.push(CachedNamedIcon {
                        name: String::from(name),
                        size: sz,
                        width: loaded.as_ref().map(|(w, _, _)| *w).unwrap_or(0),
                        height: loaded.as_ref().map(|(_, h, _)| *h).unwrap_or(0),
                        pixels: loaded.as_ref().map(|(_, _, p)| p.clone()),
                    });
                });
                loaded.map(|(w, h, p)| (w as i32, h as i32, p))
            }
        };

        let Some((iw, ih, px)) = decoded else {
            return false;
        };
        if iw == size && ih == size {
            let a_scale = alpha as u32;
            for ry in 0..ih {
                let dy = y + ry;
                let row = (ry as usize) * (iw as usize);
                for rx in 0..iw {
                    let p = px[row + rx as usize];
                    let sa = (p >> 24) & 0xFF;
                    if sa == 0 {
                        continue;
                    }
                    let ea = ((sa * a_scale + 127) / 255) as u8;
                    if ea == 0 {
                        continue;
                    }
                    let mut sr = (p >> 16) & 0xFF;
                    let mut sg = (p >> 8) & 0xFF;
                    let mut sb = p & 0xFF;
                    if let Some(t) = tint {
                        sr = (sr * (t.r() as u32) + 127) / 255;
                        sg = (sg * (t.g() as u32) + 127) / 255;
                        sb = (sb * (t.b() as u32) + 127) / 255;
                    }
                    self.blend_pixel(x + rx, dy, Color::rgba(sr as u8, sg as u8, sb as u8, ea));
                }
            }
            return true;
        }
        // Smooth premultiplied-alpha upscaling/downscaling when icon size != cached source PNG (e.g. 48px -> 64px)
        let tinted_buf: Option<Vec<u32>> = tint.map(|t| {
            px.iter()
                .map(|&p| {
                    let a = ((p >> 24) & 0xFF) as u32;
                    let ea = (a * (alpha as u32) + 127) / 255;
                    let r = (((p >> 16) & 0xFF) * (t.r() as u32) + 127) / 255;
                    let g = (((p >> 8) & 0xFF) * (t.g() as u32) + 127) / 255;
                    let b = ((p & 0xFF) * (t.b() as u32) + 127) / 255;
                    (ea << 24) | (r << 16) | (g << 8) | b
                })
                .collect()
        });
        let src_slice = if let Some(ref tb) = tinted_buf {
            tb.as_slice()
        } else {
            px.as_slice()
        };
        let dst = Rect::new(x, y, size, size);
        let full = Rect::new(0, 0, self.width, self.height);
        let clip = match self.clip {
            Some(c) => full.intersect(c),
            None => full,
        };
        self.blit_argb32_scaled_clipped(dst, clip, iw, ih, src_slice, true);
        true
    }
}
