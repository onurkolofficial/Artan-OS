//! # 2D ARGB32 Software Canvas & System TrueType Font Cache (`sdk/libartan-ui/src/canvas.rs`)
//!
//! Renders rounded cards, borders, alpha-blended glass overlays, and crisp
//! anti-aliased text synchronized with Artan OS's active system TrueType (`.ttf`)
//! font via `SYS_GET_GLYPH` + a zero-syscall-per-frame local glyph cache.

use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

use libartan::{get_glyph, SharedGlyphMetrics};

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

/// 32-bit `0xAARRGGBB` color value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub u32);

impl Color {
    pub const TRANSPARENT: Self = Self(0x0000_0000);

    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self(0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
    }

    #[inline]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
    }

    #[inline]
    pub const fn from_rgb24(rgb24: u32) -> Self {
        Self(0xFF00_0000 | (rgb24 & 0x00FF_FFFF))
    }

    #[inline]
    pub const fn with_alpha(self, a: u8) -> Self {
        Self(((a as u32) << 24) | (self.0 & 0x00FF_FFFF))
    }

    #[inline]
    pub const fn r(self) -> u8 {
        ((self.0 >> 16) & 0xFF) as u8
    }

    #[inline]
    pub const fn g(self) -> u8 {
        ((self.0 >> 8) & 0xFF) as u8
    }

    #[inline]
    pub const fn b(self) -> u8 {
        (self.0 & 0xFF) as u8
    }

    #[inline]
    pub const fn a(self) -> u8 {
        ((self.0 >> 24) & 0xFF) as u8
    }

    /// Mixes `self` toward `other` by factor `t` (`0..=255`).
    #[inline]
    pub const fn mix(self, other: Self, t: u8) -> Self {
        let f = t as u32;
        let inv = 255 - f;
        let nr = (self.r() as u32 * inv + other.r() as u32 * f + 127) / 255;
        let ng = (self.g() as u32 * inv + other.g() as u32 * f + 127) / 255;
        let nb = (self.b() as u32 * inv + other.b() as u32 * f + 127) / 255;
        Self::rgba(nr as u8, ng as u8, nb as u8, self.a())
    }

    #[inline]
    pub const fn lighten(self, amount: u8) -> Self {
        self.mix(Self::rgb(255, 255, 255), amount)
    }

    #[inline]
    pub const fn darken(self, amount: u8) -> Self {
        self.mix(Self::rgb(0, 0, 0), amount)
    }
}

/// Axis-aligned integer rectangle in client pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    #[inline]
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub const fn right(&self) -> i32 {
        self.x + self.w
    }

    #[inline]
    pub const fn bottom(&self) -> i32 {
        self.y + self.h
    }

    #[inline]
    pub const fn inset(&self, dx: i32, dy: i32) -> Self {
        let nw = self.w - dx * 2;
        let nh = self.h - dy * 2;
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: if nw > 0 { nw } else { 0 },
            h: if nh > 0 { nh } else { 0 },
        }
    }

    #[inline]
    pub const fn contains(&self, px: i32, py: i32) -> bool {
        self.w > 0
            && self.h > 0
            && px >= self.x
            && px < self.x + self.w
            && py >= self.y
            && py < self.y + self.h
    }
}

/// Immediate-mode 2D software renderer operating directly over an SHM `u32` ARGB slice.
pub struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: i32,
    height: i32,
}

impl<'a> Canvas<'a> {
    pub fn new(pixels: &'a mut [u32], width: i32, height: i32) -> Self {
        Self {
            pixels,
            width,
            height,
        }
    }

    #[inline]
    pub fn width(&self) -> i32 {
        self.width
    }

    #[inline]
    pub fn height(&self) -> i32 {
        self.height
    }

    /// Fills the entire surface with `color` (pass `Color::TRANSPARENT` to show Artan 1.0 frosted glass behind).
    pub fn clear(&mut self, color: Color) {
        self.pixels.fill(color.0);
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: Color) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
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
        let nr = (sr * a + dr * inv + 127) / 255;
        let ng = (sg * a + dg * inv + 127) / 255;
        let nb = (sb * a + db * inv + 127) / 255;
        let na = a + (da * inv + 127) / 255;
        self.pixels[idx] = ((na.min(255)) << 24) | (nr << 16) | (ng << 8) | nb;
    }

    pub fn fill_rect(&mut self, r: Rect, color: Color) {
        let x0 = r.x.max(0);
        let y0 = r.y.max(0);
        let x1 = r.right().min(self.width);
        let y1 = r.bottom().min(self.height);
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
    fn inside_rounded(lx: i32, ly: i32, w: i32, h: i32, radius: i32) -> bool {
        let r = radius.min(w / 2).min(h / 2).max(0);
        if r == 0 {
            return true;
        }
        let cx = if lx < r {
            r - 1 - lx
        } else if lx >= w - r {
            lx - (w - r)
        } else {
            return true;
        };
        let cy = if ly < r {
            r - 1 - ly
        } else if ly >= h - r {
            ly - (h - r)
        } else {
            return true;
        };
        cx * cx + cy * cy <= r * r
    }

    pub fn fill_rounded_rect(&mut self, rect: Rect, radius: i32, color: Color) {
        if rect.w <= 0 || rect.h <= 0 || color.a() == 0 {
            return;
        }
        let r = radius.min(rect.w / 2).min(rect.h / 2).max(0);
        if r == 0 {
            self.fill_rect(rect, color);
            return;
        }
        for ly in 0..rect.h {
            let py = rect.y + ly;
            if py < 0 || py >= self.height {
                continue;
            }
            if ly >= r && ly < rect.h - r {
                self.fill_rect(Rect::new(rect.x, py, rect.w, 1), color);
                continue;
            }
            for lx in 0..rect.w {
                if Self::inside_rounded(lx, ly, rect.w, rect.h, r) {
                    self.blend_pixel(rect.x + lx, py, color);
                }
            }
        }
    }

    pub fn stroke_rounded_rect(&mut self, rect: Rect, radius: i32, color: Color) {
        if rect.w <= 1 || rect.h <= 1 || color.a() == 0 {
            return;
        }
        let r = radius.min(rect.w / 2).min(rect.h / 2).max(0);
        for ly in 0..rect.h {
            let py = rect.y + ly;
            if py < 0 || py >= self.height {
                continue;
            }
            if ly >= r && ly < rect.h - r {
                self.blend_pixel(rect.x, py, color);
                self.blend_pixel(rect.x + rect.w - 1, py, color);
                continue;
            }
            for lx in 0..rect.w {
                if !Self::inside_rounded(lx, ly, rect.w, rect.h, r) {
                    continue;
                }
                let is_edge = lx == 0
                    || ly == 0
                    || lx == rect.w - 1
                    || ly == rect.h - 1
                    || !Self::inside_rounded(lx - 1, ly, rect.w, rect.h, r)
                    || !Self::inside_rounded(lx + 1, ly, rect.w, rect.h, r)
                    || !Self::inside_rounded(lx, ly - 1, rect.w, rect.h, r)
                    || !Self::inside_rounded(lx, ly + 1, rect.w, rect.h, r);
                if is_edge {
                    self.blend_pixel(rect.x + lx, py, color);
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
                let px = gx0 + rx;
                if px < 0 || px >= max_x {
                    continue;
                }
                let eff_a = ((ga * base_a + 127) / 255) as u8;
                self.blend_pixel(px, py, color.with_alpha(eff_a));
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
}
