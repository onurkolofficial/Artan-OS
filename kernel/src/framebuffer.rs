//! # Linear Framebuffer Primitives (`kernel/src/framebuffer.rs`)
//!
//! Provides `RgbColor` pixel encoding and a direct fallback framebuffer text
//! console when running without the double-buffered Artan UI Desktop compositor.

#![allow(dead_code)]

use core::fmt;

use artan_shared::{FramebufferInfo, PixelFormat};

use crate::font::{glyph_for, GLYPH_HEIGHT, GLYPH_WIDTH};

/// Integer scaling factor applied to the 8x8 bitmap font (2x => 16x16 pixels).
pub const FONT_SCALE: usize = 2;

/// Horizontal spacing between consecutive glyphs in pixels.
pub const CHAR_ADVANCE_X: usize = GLYPH_WIDTH * FONT_SCALE + 2;

/// Rendered glyph cell height in pixels (`8 * 2 = 16`).
pub const GLYPH_HEIGHT_PX: usize = GLYPH_HEIGHT * FONT_SCALE;

/// Vertical spacing between consecutive lines of text in pixels.
pub const LINE_HEIGHT_Y: usize = GLYPH_HEIGHT * FONT_SCALE + 6;

/// 24-bit RGB color helper (`0x00RRGGBB`).
#[derive(Clone, Copy)]
pub struct RgbColor(pub u32);

impl RgbColor {
    /// Creates an `RgbColor` from 8-bit red, green, and blue channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self(((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
    }

    /// Encodes this color into the 32-bit pixel layout expected by `PixelFormat`.
    #[inline]
    pub const fn encode(self, format: PixelFormat) -> u32 {
        let r = (self.0 >> 16) & 0xFF;
        let g = (self.0 >> 8) & 0xFF;
        let b = self.0 & 0xFF;
        match format {
            // Memory bytes [R, G, B, 0] -> little-endian u32 = 0x00BBGGRR
            PixelFormat::Rgb => (b << 16) | (g << 8) | r,
            // Memory bytes [B, G, R, 0] -> little-endian u32 = 0x00RRGGBB
            PixelFormat::Bgr | PixelFormat::Unknown => (r << 16) | (g << 8) | b,
        }
    }
}

/// Graphics renderer and text console over the UEFI GOP linear framebuffer.
pub struct FramebufferConsole {
    info: FramebufferInfo,
    cursor_x: usize,
    cursor_y: usize,
    margin_x: usize,
    top_y: usize,
    right_x: usize,
    bottom_y: usize,
    fg_color: RgbColor,
    bg_color: RgbColor,
}

impl FramebufferConsole {
    /// Constructs a new `FramebufferConsole` wrapping `info`.
    pub fn new(info: FramebufferInfo) -> Self {
        Self {
            info,
            cursor_x: 32,
            cursor_y: 32,
            margin_x: 32,
            top_y: 32,
            right_x: (info.width as usize).saturating_sub(32),
            bottom_y: (info.height as usize).saturating_sub(32),
            fg_color: RgbColor::new(230, 237, 243),
            bg_color: RgbColor::new(13, 17, 23),
        }
    }

    /// Returns `true` if a valid framebuffer memory region is available.
    pub fn is_available(&self) -> bool {
        self.info.is_available() && self.info.pixel_format != PixelFormat::Unknown
    }

    /// Sets the active text foreground and background colors.
    pub fn set_colors(&mut self, fg: RgbColor, bg: RgbColor) {
        self.fg_color = fg;
        self.bg_color = bg;
    }

    /// Moves the text cursor to `(x, y)` in pixel coordinates and updates the left margin.
    pub fn set_cursor(&mut self, x: usize, y: usize) {
        self.margin_x = x;
        self.cursor_x = x;
        self.cursor_y = y;
    }

    /// Restricts text wrapping and page wraparound to the rectangle `(left_x, top_y)..(right_x, bottom_y)`.
    pub fn set_viewport(&mut self, left_x: usize, top_y: usize, right_x: usize, bottom_y: usize) {
        self.margin_x = left_x;
        self.top_y = top_y;
        self.right_x = right_x.min(self.info.width as usize);
        self.bottom_y = bottom_y.min(self.info.height as usize);
        self.cursor_x = left_x;
        self.cursor_y = top_y;
    }

    /// Clears only the active bounded viewport rectangle and resets cursor to its top-left.
    pub fn clear_viewport(&mut self) {
        if !self.is_available() {
            return;
        }
        let w = self.right_x.saturating_sub(self.margin_x);
        let h = self.bottom_y.saturating_sub(self.top_y);
        self.fill_rect(self.margin_x, self.top_y, w, h, self.bg_color);
        self.cursor_x = self.margin_x;
        self.cursor_y = self.top_y;
    }

    /// Returns the current `(cursor_x, cursor_y)` pixel position.
    #[inline]
    pub fn cursor(&self) -> (usize, usize) {
        (self.cursor_x, self.cursor_y)
    }

    /// Writes one 32-bit pixel at `(x, y)` if within framebuffer bounds.
    #[allow(dead_code)]
    #[inline]
    pub fn put_pixel(&mut self, x: usize, y: usize, color: RgbColor) {
        if !self.is_available() {
            return;
        }
        if x >= self.info.width as usize || y >= self.info.height as usize {
            return;
        }
        let offset = y * (self.info.pixels_per_scanline as usize) + x;
        if offset * 4 + 4 > self.info.size_bytes {
            return;
        }
        let encoded = color.encode(self.info.pixel_format);
        let ptr = self.info.base_address as *mut u32;
        unsafe {
            ptr.add(offset).write_volatile(encoded);
        }
    }

    /// Fills a solid rectangle `(x, y, width, height)` with `color`.
    pub fn fill_rect(&mut self, x: usize, y: usize, width: usize, height: usize, color: RgbColor) {
        if !self.is_available() {
            return;
        }
        let max_x = (x + width).min(self.info.width as usize);
        let max_y = (y + height).min(self.info.height as usize);
        let encoded = color.encode(self.info.pixel_format);
        let stride = self.info.pixels_per_scanline as usize;
        let ptr = self.info.base_address as *mut u32;

        for py in y..max_y {
            let row_base = py * stride;
            for px in x..max_x {
                let offset = row_base + px;
                if offset * 4 + 4 <= self.info.size_bytes {
                    unsafe {
                        ptr.add(offset).write_volatile(encoded);
                    }
                }
            }
        }
    }

    /// Clears the entire framebuffer with `color`.
    pub fn clear(&mut self, color: RgbColor) {
        self.fill_rect(
            0,
            0,
            self.info.width as usize,
            self.info.height as usize,
            color,
        );
    }

    /// Draws a single scaled 8x8 ASCII glyph at `(x, y)`.
    pub fn draw_char(&mut self, x: usize, y: usize, ch: char, fg: RgbColor, bg: RgbColor) {
        let glyph = glyph_for(ch);
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..GLYPH_WIDTH {
                let color = if ((bits >> (7 - col)) & 1) != 0 {
                    fg
                } else {
                    bg
                };
                self.fill_rect(
                    x + col * FONT_SCALE,
                    y + row * FONT_SCALE,
                    FONT_SCALE,
                    FONT_SCALE,
                    color,
                );
            }
        }
    }

    /// Draws a single-line ASCII string starting at `(x, y)` without altering cursor or viewport state.
    pub fn draw_str_at(&mut self, mut x: usize, y: usize, text: &str, fg: RgbColor, bg: RgbColor) {
        if !self.is_available() {
            return;
        }
        let max_x = self.info.width as usize;
        for ch in text.chars() {
            if x + CHAR_ADVANCE_X > max_x {
                break;
            }
            self.draw_char(x, y, ch, fg, bg);
            x += CHAR_ADVANCE_X;
        }
    }

    /// Erases a single character cell to the left of the cursor without crossing `min_x`.
    pub fn backspace(&mut self, min_x: usize) {
        if !self.is_available() || self.cursor_x < min_x + CHAR_ADVANCE_X {
            return;
        }
        // Clear any visual underscore cursor at the current cell before stepping back.
        self.fill_rect(
            self.cursor_x,
            self.cursor_y,
            CHAR_ADVANCE_X,
            GLYPH_HEIGHT * FONT_SCALE,
            self.bg_color,
        );
        self.cursor_x -= CHAR_ADVANCE_X;
        self.fill_rect(
            self.cursor_x,
            self.cursor_y,
            CHAR_ADVANCE_X,
            GLYPH_HEIGHT * FONT_SCALE,
            self.bg_color,
        );
    }

    /// Draws or erases a visual underscore cursor at the current cursor cell.
    pub fn draw_cursor_indicator(&mut self, visible: bool, color: RgbColor) {
        if !self.is_available() {
            return;
        }
        let paint = if visible { color } else { self.bg_color };
        self.fill_rect(
            self.cursor_x,
            self.cursor_y + GLYPH_HEIGHT * FONT_SCALE - 3,
            GLYPH_WIDTH * FONT_SCALE,
            3,
            paint,
        );
    }

    /// Advances the cursor to the next line, clearing the viewport when reaching `bottom_y`.
    fn new_line(&mut self) {
        self.cursor_x = self.margin_x;
        self.cursor_y += LINE_HEIGHT_Y;
        if self.cursor_y + LINE_HEIGHT_Y > self.bottom_y {
            let w = self.right_x.saturating_sub(self.margin_x);
            let h = self.bottom_y.saturating_sub(self.top_y);
            self.fill_rect(self.margin_x, self.top_y, w, h, self.bg_color);
            self.cursor_y = self.top_y;
        }
    }

    /// Renders one character at the active cursor position and advances it.
    pub fn write_char(&mut self, ch: char) {
        if !self.is_available() {
            return;
        }
        match ch {
            '\n' => self.new_line(),
            '\r' => self.cursor_x = self.margin_x,
            '\t' => {
                for _ in 0..4 {
                    self.write_char(' ');
                }
            }
            _ => {
                if self.cursor_x + CHAR_ADVANCE_X > self.right_x {
                    self.new_line();
                }
                self.draw_char(self.cursor_x, self.cursor_y, ch, self.fg_color, self.bg_color);
                self.cursor_x += CHAR_ADVANCE_X;
            }
        }
    }
}

impl fmt::Write for FramebufferConsole {
    /// Writes a UTF-8 string onto the framebuffer console.
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for ch in s.chars() {
            self.write_char(ch);
        }
        Ok(())
    }
}
