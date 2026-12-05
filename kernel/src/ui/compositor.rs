//! # Artan Vitre Double-Buffered Compositor (`kernel/src/ui/compositor.rs`)
//!
//! Renders the entire graphical desktop into a fast RAM backbuffer (`Vec<u32>`)
//! before blitting scanlines to the hardware GOP linear framebuffer, eliminating
//! screen tearing and flicker during window dragging and live updates.
//!
//! Supports:
//! - Pre-rendered Vitre gradient & subtle grid wallpaper buffer.
//! - Signed `i32` clipped rectangles, 1px glass bevel borders, and alpha blending.
//! - Crisp `8x16` (`9 px` advance) transparent-background text rendering.
//! - Hardware-style `12x18` outlined arrow mouse cursor sprite.

use alloc::vec;
use alloc::vec::Vec;
use core::ptr;

use artan_shared::{FramebufferInfo, PixelFormat};

use crate::font::{glyph_for, GLYPH_HEIGHT, GLYPH_WIDTH};
use crate::framebuffer::RgbColor;

/// Horizontal character cell advance in pixels for `8x16` UI/Terminal text.
pub const UI_CHAR_W: i32 = 9;

/// Vertical line advance in pixels for `8x16` UI/Terminal text.
pub const UI_LINE_H: i32 = 18;

/// 12x18 mouse arrow cursor sprite (`0` = transparent, `1` = dark border, `2` = white fill).
const CURSOR_W: usize = 12;
const CURSOR_H: usize = 18;

#[rustfmt::skip]
static ARROW_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0],
    [1, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1],
    [1, 2, 2, 2, 1, 2, 2, 1, 0, 0, 0, 0],
    [1, 2, 2, 1, 0, 1, 2, 2, 1, 0, 0, 0],
    [1, 2, 1, 0, 0, 1, 2, 2, 1, 0, 0, 0],
    [1, 1, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0],
    [1, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0],
];

/// Double-buffered surface managing offscreen composition and GOP hardware presentation.
pub struct Compositor {
    info: FramebufferInfo,
    width: i32,
    height: i32,
    wallpaper: Vec<u32>,
    backbuffer: Vec<u32>,
}

impl Compositor {
    /// Allocates the RAM backbuffer and pre-renders the Artan Vitre desktop wallpaper.
    pub fn new(info: FramebufferInfo) -> Self {
        let width = info.width as i32;
        let height = info.height as i32;
        let total_pixels = (width as usize) * (height as usize);

        let mut wallpaper = vec![0u32; total_pixels];
        let backbuffer = vec![0u32; total_pixels];

        // Pre-bake a rich slate-blue vertical gradient with subtle Vitre grid accents.
        for y in 0..height {
            let t = (y * 255) / height.max(1);
            let base_r = (10 + (t * 8) / 255) as u8;
            let base_g = (15 + (t * 16) / 255) as u8;
            let base_b = (26 + (t * 28) / 255) as u8;

            for x in 0..width {
                let mut r = base_r;
                let mut g = base_g;
                let mut b = base_b;

                // Subtle 64px architectural grid lines for the Vitre desktop backdrop.
                if (x % 64 == 0) || (y % 64 == 0) {
                    r = r.saturating_add(4);
                    g = g.saturating_add(7);
                    b = b.saturating_add(12);
                }

                wallpaper[(y as usize) * (width as usize) + (x as usize)] =
                    RgbColor::new(r, g, b).encode(info.pixel_format);
            }
        }

        Self {
            info,
            width,
            height,
            wallpaper,
            backbuffer,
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

    /// Resets the backbuffer to the cached desktop wallpaper in a single fast slice copy.
    pub fn restore_wallpaper(&mut self) {
        self.backbuffer.copy_from_slice(&self.wallpaper);
    }

    /// Fills a clipped solid rectangle `(x, y, w, h)` in the backbuffer.
    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: RgbColor) {
        if w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let encoded = color.encode(self.info.pixel_format);
        let stride = self.width as usize;
        let row_len = (x1 - x0) as usize;

        for py in y0..y1 {
            let start = (py as usize) * stride + (x0 as usize);
            self.backbuffer[start..start + row_len].fill(encoded);
        }
    }

    /// Blends a translucent rectangle `(x, y, w, h)` with `alpha` (`0..=255`) for glass/shadow effects.
    pub fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, color: RgbColor, alpha: u8) {
        if w <= 0 || h <= 0 || alpha == 0 {
            return;
        }
        if alpha == 255 {
            self.fill_rect(x, y, w, h, color);
            return;
        }

        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.width);
        let y1 = (y + h).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let a = alpha as u32;
        let inv_a = 256 - a;
        let sr_a = ((color.0 >> 16) & 0xFF) * a;
        let sg_a = ((color.0 >> 8) & 0xFF) * a;
        let sb_a = (color.0 & 0xFF) * a;
        let fmt = self.info.pixel_format;
        let stride = self.width as usize;
        let ux0 = x0 as usize;
        let ux1 = x1 as usize;

        for py in y0..y1 {
            let row_off = (py as usize) * stride;
            let row_slice = &mut self.backbuffer[row_off + ux0..row_off + ux1];
            for dst_px in row_slice.iter_mut() {
                let dst = *dst_px;
                let (dr, dg, db) = match fmt {
                    PixelFormat::Rgb => (dst & 0xFF, (dst >> 8) & 0xFF, (dst >> 16) & 0xFF),
                    PixelFormat::Bgr | PixelFormat::Unknown => {
                        ((dst >> 16) & 0xFF, (dst >> 8) & 0xFF, dst & 0xFF)
                    }
                };

                let out_r = ((sr_a + dr * inv_a) >> 8) as u8;
                let out_g = ((sg_a + dg * inv_a) >> 8) as u8;
                let out_b = ((sb_a + db * inv_a) >> 8) as u8;
                *dst_px = RgbColor::new(out_r, out_g, out_b).encode(fmt);
            }
        }
    }

    /// Draws a 1-pixel outline rectangle around `(x, y, w, h)`.
    pub fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: RgbColor) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, color);
        self.fill_rect(x, y + h - 1, w, 1, color);
        self.fill_rect(x, y, 1, h, color);
        self.fill_rect(x + w - 1, y, 1, h, color);
    }

    /// Draws a single `8x16` (`1x` horizontal, `2x` vertical) ASCII glyph with transparent background.
    pub fn draw_glyph_8x16(&mut self, x: i32, y: i32, ch: char, fg: RgbColor) {
        if x + (GLYPH_WIDTH as i32) <= 0
            || x >= self.width
            || y + (GLYPH_HEIGHT as i32 * 2) <= 0
            || y >= self.height
        {
            return;
        }

        let glyph = glyph_for(ch);
        let encoded = fg.encode(self.info.pixel_format);
        let stride = self.width as usize;

        for (row, &bits) in glyph.iter().enumerate() {
            for dy in 0..2 {
                let py = y + (row as i32) * 2 + dy;
                if py < 0 || py >= self.height {
                    continue;
                }
                let row_base = (py as usize) * stride;
                for col in 0..GLYPH_WIDTH {
                    if ((bits >> (7 - col)) & 1) != 0 {
                        let px = x + (col as i32);
                        if px >= 0 && px < self.width {
                            self.backbuffer[row_base + (px as usize)] = encoded;
                        }
                    }
                }
            }
        }
    }

    /// Draws a single-line `8x16` text string clipped horizontally to `max_width` pixels.
    pub fn draw_text_clipped(&mut self, mut x: i32, y: i32, text: &str, fg: RgbColor, max_width: i32) {
        let limit_x = x + max_width;
        for ch in text.chars() {
            if x + UI_CHAR_W > limit_x {
                break;
            }
            if ch != ' ' {
                self.draw_glyph_8x16(x, y, ch, fg);
            }
            x += UI_CHAR_W;
        }
    }

    /// Draws a `12x18` outlined mouse cursor sprite at `(cx, cy)`.
    pub fn draw_cursor(&mut self, cx: i32, cy: i32) {
        let outline = RgbColor::new(10, 14, 20).encode(self.info.pixel_format);
        let fill = RgbColor::new(245, 248, 255).encode(self.info.pixel_format);
        let stride = self.width as usize;

        for (ry, row) in ARROW_CURSOR.iter().enumerate() {
            let py = cy + (ry as i32);
            if py < 0 || py >= self.height {
                continue;
            }
            let row_base = (py as usize) * stride;
            for (rx, &px_kind) in row.iter().enumerate() {
                if px_kind == 0 {
                    continue;
                }
                let px = cx + (rx as i32);
                if px >= 0 && px < self.width {
                    self.backbuffer[row_base + (px as usize)] =
                        if px_kind == 1 { outline } else { fill };
                }
            }
        }
    }

    /// Copies the entire composed backbuffer into the hardware GOP framebuffer.
    pub fn present_all(&self) {
        self.present_rect(0, 0, self.width, self.height);
    }

    /// Copies only the clipped rectangle `(x, y, w, h)` from the backbuffer to GOP VRAM.
    pub fn present_rect(&self, x: i32, y: i32, w: i32, h: i32) {
        if !self.info.is_available() || w <= 0 || h <= 0 {
            return;
        }
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = (x + w).min(self.width).max(0) as usize;
        let y1 = (y + h).min(self.height).max(0) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let row_pixels = x1 - x0;
        let src_stride = self.width as usize;
        let dst_stride = self.info.pixels_per_scanline as usize;
        let vram_ptr = self.info.base_address as *mut u32;

        for py in y0..y1 {
            let src_off = py * src_stride + x0;
            let dst_off = py * dst_stride + x0;
            if (dst_off + row_pixels) * 4 <= self.info.size_bytes {
                unsafe {
                    ptr::copy_nonoverlapping(
                        self.backbuffer.as_ptr().add(src_off),
                        vram_ptr.add(dst_off),
                        row_pixels,
                    );
                }
            }
        }
    }
}
