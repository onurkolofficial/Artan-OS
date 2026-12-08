//! # Artan UI Double-Buffered Compositor (`kernel/src/ui/compositor.rs`)
//!
//! Renders the entire graphical desktop into a fast RAM backbuffer (`Vec<u32>`)
//! before blitting scanlines to the hardware GOP linear framebuffer, eliminating
//! screen tearing and flicker during window dragging and live updates.
//!
//! Integrates with [`crate::ui::effects`] (Phase 7A) to provide:
//! - Luminous procedural Artan UI backdrop AND dynamic decoded image wallpapers.
//! - Zero-allocation-per-frame frosted-glass backdrop blur (`blur_scratch`).
//! - Rounded glass panels, soft multi-ring drop shadows, vertical gradients,
//!   and per-pixel RGBA8888 image blitting.

use alloc::vec;
use alloc::vec::Vec;
use core::ptr;

use artan_shared::{FramebufferInfo, PixelFormat};

use crate::font::{glyph_for, GLYPH_HEIGHT, GLYPH_WIDTH};
use crate::framebuffer::RgbColor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::image::{ImageBuffer, ImageFormat};
use crate::ui::theme::{Rect, ThemeMode};

/// Horizontal character cell advance in pixels for `8x16` UI/Terminal text.
pub const UI_CHAR_W: i32 = 9;

/// Vertical line advance in pixels for `8x16` UI/Terminal text.
pub const UI_LINE_H: i32 = 18;

/// Maximum cursor sprite bounding box (`16x18`) used by the fast `O(1)` cursor restorer.
const CURSOR_W: usize = 16;
const CURSOR_H: usize = 18;

/// Visual pointer shape rendered by the compositor (switches automatically on resize edges/corners).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorShape {
    Arrow,
    ResizeHorizontal,
    ResizeVertical,
    ResizeDiagNWSE,
    ResizeDiagNESW,
}

impl CursorShape {
    /// `(hotspot_x, hotspot_y)` offset subtracted from `(mouse.x, mouse.y)` when drawing centered resize cursors.
    #[inline]
    pub const fn hotspot(&self) -> (i32, i32) {
        match self {
            Self::Arrow => (0, 0),
            Self::ResizeHorizontal
            | Self::ResizeVertical
            | Self::ResizeDiagNWSE
            | Self::ResizeDiagNESW => (7, 7),
        }
    }
}

#[rustfmt::skip]
static ARROW_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0],
    [1, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0],
    [1, 2, 2, 2, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 2, 1, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [1, 2, 1, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [1, 1, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [1, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0, 0],
];

#[rustfmt::skip]
static RESIZE_H_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0],
    [0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0],
    [0, 1, 2, 2, 1, 1, 1, 1, 1, 1, 1, 2, 2, 1, 0, 0],
    [1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 0],
    [0, 1, 2, 2, 1, 1, 1, 1, 1, 1, 1, 2, 2, 1, 0, 0],
    [0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0],
    [0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

#[rustfmt::skip]
static RESIZE_V_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 1, 1, 1, 2, 1, 1, 1, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 1, 1, 1, 1, 2, 1, 1, 1, 1, 0, 0, 0, 0],
    [0, 0, 0, 0, 1, 2, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

#[rustfmt::skip]
static RESIZE_NWSE_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [0, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 1, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 1, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

#[rustfmt::skip]
static RESIZE_NESW_CURSOR: [[u8; CURSOR_W]; CURSOR_H] = [
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 2, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 1, 2, 1, 0],
    [0, 0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 1, 1, 0],
    [0, 0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 0, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 1, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 2, 2, 2, 2, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

/// Double-buffered surface managing offscreen composition, glass effects, and GOP presentation.
pub struct Compositor {
    info: FramebufferInfo,
    width: i32,
    height: i32,
    wallpaper: Vec<u32>,
    custom_wallpaper_active: bool,
    scene_cache: Vec<u32>,
    backbuffer: Vec<u32>,
    vram_shadow: Vec<u32>,
    blur_scratch: Vec<u32>,
}

impl Compositor {
    /// Allocates the RAM backbuffer, scene/VRAM diff caches, and pre-renders the Artan UI wallpaper.
    pub fn new(info: FramebufferInfo, initial_theme: ThemeMode) -> Self {
        let width = info.width as i32;
        let height = info.height as i32;
        let total_pixels = (width as usize) * (height as usize);

        let mut comp = Self {
            info,
            width,
            height,
            wallpaper: vec![0u32; total_pixels],
            custom_wallpaper_active: false,
            scene_cache: vec![0u32; total_pixels],
            backbuffer: vec![0u32; total_pixels],
            vram_shadow: vec![u32::MAX; total_pixels],
            blur_scratch: Vec::with_capacity((width as usize) * 64),
        };
        comp.reset_procedural_wallpaper(initial_theme);
        comp
    }

    /// Returns `true` if a decoded VFS image wallpaper is currently active instead of procedural Artan UI.
    #[inline]
    pub const fn has_custom_wallpaper(&self) -> bool {
        self.custom_wallpaper_active
    }

    /// Generates the procedural Artan UI backdrop (`Dark` = Slate-Aurora, `Light` = Daylight Sky-Crystal).
    pub fn reset_procedural_wallpaper(&mut self, mode: ThemeMode) {
        self.custom_wallpaper_active = false;
        let width = self.width;
        let height = self.height;
        let fmt = self.info.pixel_format;

        let c1x = width / 4;
        let c1y = height / 3;
        let c2x = (width * 3) / 4;
        let c2y = (height * 2) / 3;
        let rad_sq = ((height.max(360) as i64) * (height.max(360) as i64)) / 3;

        for y in 0..height {
            let t = (y * 255) / height.max(1);
            let (base_r, base_g, base_b) = match mode {
                ThemeMode::Dark => (9 + (t * 9) / 255, 15 + (t * 18) / 255, 28 + (t * 34) / 255),
                ThemeMode::Light => (
                    178 + (t * 42) / 255,
                    204 + (t * 34) / 255,
                    236 + (t * 16) / 255,
                ),
            };

            for x in 0..width {
                let d1 = ((x - c1x) as i64) * ((x - c1x) as i64)
                    + ((y - c1y) as i64) * ((y - c1y) as i64);
                let d2 = ((x - c2x) as i64) * ((x - c2x) as i64)
                    + ((y - c2y) as i64) * ((y - c2y) as i64);

                let g1 = if d1 < rad_sq {
                    (((rad_sq - d1) * 42) / rad_sq) as i32
                } else {
                    0
                };
                let g2 = if d2 < rad_sq {
                    (((rad_sq - d2) * 38) / rad_sq) as i32
                } else {
                    0
                };

                let (mut r, mut g, mut b) = match mode {
                    ThemeMode::Dark => (
                        (base_r + (g2 * 2) / 3).min(255) as u8,
                        (base_g + g1 + g2 / 4).min(255) as u8,
                        (base_b + (g1 * 3) / 2 + g2).min(255) as u8,
                    ),
                    ThemeMode::Light => (
                        (base_r + g1 / 2 + g2 / 3).min(255) as u8,
                        (base_g + g1 / 2 + g2 / 4).min(255) as u8,
                        (base_b + g1 / 3 + g2 / 2).min(255) as u8,
                    ),
                };

                if (x % 48 == 0) || (y % 48 == 0) {
                    match mode {
                        ThemeMode::Dark => {
                            r = r.saturating_add(7);
                            g = g.saturating_add(12);
                            b = b.saturating_add(20);
                        }
                        ThemeMode::Light => {
                            r = r.saturating_sub(8);
                            g = g.saturating_sub(6);
                            b = b.saturating_sub(3);
                        }
                    }
                }

                self.wallpaper[(y as usize) * (width as usize) + (x as usize)] =
                    RgbColor::new(r, g, b).encode(fmt);
            }
        }
    }

    /// Replaces the cached desktop wallpaper with a cover-scaled decoded `ImageBuffer`.
    pub fn set_wallpaper_image(&mut self, img: &ImageBuffer) {
        self.custom_wallpaper_active = true;
        let fmt = self.info.pixel_format;
        if img.width == self.width as u32 && img.height == self.height as u32 {
            for (dst, &argb) in self.wallpaper.iter_mut().zip(img.pixels.iter()) {
                let r = ((argb >> 16) & 0xFF) as u8;
                let g = ((argb >> 8) & 0xFF) as u8;
                let b = (argb & 0xFF) as u8;
                *dst = RgbColor::new(r, g, b).encode(fmt);
            }
        } else {
            let fitted = img.scale_cover(self.width as u32, self.height as u32);
            for (dst, &argb) in self.wallpaper.iter_mut().zip(fitted.pixels.iter()) {
                let r = ((argb >> 16) & 0xFF) as u8;
                let g = ((argb >> 8) & 0xFF) as u8;
                let b = (argb & 0xFF) as u8;
                *dst = RgbColor::new(r, g, b).encode(fmt);
            }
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

    /// Renders a complete frosted-glass panel `(x, y, w, h)` (backdrop blur + translucent tint + specular border).
    pub fn draw_glass_surface(&mut self, x: i32, y: i32, w: i32, h: i32, style: GlassStyle) {
        let stride = self.width as usize;
        let fmt = self.info.pixel_format;

        if style.blur_radius > 0 && style.tint_alpha < 255 {
            effects::blur_rounded_rect(
                &mut self.backbuffer,
                stride,
                self.width,
                self.height,
                fmt,
                &mut self.blur_scratch,
                x,
                y,
                w,
                h,
                style.corner_radius,
                style.blur_radius,
                style.blur_passes,
            );
        }

        effects::fill_rounded_rect_alpha(
            &mut self.backbuffer,
            stride,
            self.width,
            self.height,
            fmt,
            x,
            y,
            w,
            h,
            style.corner_radius,
            style.tint,
            style.tint_alpha,
        );

        effects::stroke_rounded_glass_border(
            &mut self.backbuffer,
            stride,
            self.width,
            self.height,
            fmt,
            x,
            y,
            w,
            h,
            style.corner_radius,
            style.border,
            style.border_alpha,
            style.highlight_alpha,
        );
    }

    /// Draws a feathered multi-ring ambient drop shadow behind `(x, y, w, h)`.
    pub fn draw_soft_shadow(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        corner_radius: i32,
        spread: i32,
        max_alpha: u8,
    ) {
        effects::draw_soft_shadow(
            &mut self.backbuffer,
            self.width as usize,
            self.width,
            self.height,
            self.info.pixel_format,
            x,
            y,
            w,
            h,
            corner_radius,
            spread,
            max_alpha,
        );
    }

    /// Fills a rounded rectangle `(x, y, w, h)` with alpha translucency.
    pub fn fill_rounded_rect_alpha(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        radius: i32,
        color: RgbColor,
        alpha: u8,
    ) {
        effects::fill_rounded_rect_alpha(
            &mut self.backbuffer,
            self.width as usize,
            self.width,
            self.height,
            self.info.pixel_format,
            x,
            y,
            w,
            h,
            radius,
            color,
            alpha,
        );
    }

    /// Fills a top-rounded vertical gradient (used for Artan UI window title bars).
    #[allow(clippy::too_many_arguments)]
    pub fn fill_top_rounded_gradient(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        top_radius: i32,
        top_color: RgbColor,
        bottom_color: RgbColor,
        alpha: u8,
    ) {
        effects::fill_top_rounded_gradient(
            &mut self.backbuffer,
            self.width as usize,
            self.width,
            self.height,
            self.info.pixel_format,
            x,
            y,
            w,
            h,
            top_radius,
            top_color,
            bottom_color,
            alpha,
        );
    }

    /// Blits a decoded RGBA `ImageBuffer` onto the backbuffer with per-pixel alpha blending.
    pub fn blit_image(&mut self, img: &ImageBuffer, x: i32, y: i32, opacity: u8) {
        effects::blit_image_alpha(
            &mut self.backbuffer,
            self.width as usize,
            self.width,
            self.height,
            self.info.pixel_format,
            img,
            x,
            y,
            opacity,
        );
    }

    /// Captures and aspect-preserving box-downsamples `region` from the current offscreen backbuffer
    /// into a crisp RGBA `ImageBuffer` thumbnail (used for live dockbar hover previews).
    pub fn capture_thumbnail(&self, region: Rect, max_w: u32, max_h: u32) -> Option<ImageBuffer> {
        let x0 = region.x.clamp(0, self.width);
        let y0 = region.y.clamp(0, self.height);
        let x1 = region.right().clamp(0, self.width);
        let y1 = region.bottom().clamp(0, self.height);
        let sw = (x1 - x0) as u32;
        let sh = (y1 - y0) as u32;
        if sw < 16 || sh < 16 || max_w == 0 || max_h == 0 {
            return None;
        }

        // Compute aspect-preserving target dimensions fitting inside `(max_w, max_h)`.
        let (dw, dh) = if sw <= max_w && sh <= max_h {
            (sw, sh)
        } else if (sw as u64) * (max_h as u64) >= (sh as u64) * (max_w as u64) {
            let h = (((sh as u64) * (max_w as u64)) / (sw as u64)).max(1) as u32;
            (max_w, h.min(max_h))
        } else {
            let w = (((sw as u64) * (max_h as u64)) / (sh as u64)).max(1) as u32;
            (w.min(max_w), max_h)
        };

        let mut pixels = vec![0u32; (dw as usize) * (dh as usize)];
        let stride = self.width as usize;
        let is_bgr = matches!(self.info.pixel_format, PixelFormat::Bgr);

        for dy in 0..dh {
            let sy_a = y0 as u32 + ((dy as u64 * sh as u64) / dh as u64) as u32;
            let sy_b = (y0 as u32 + (((dy + 1) as u64 * sh as u64) / dh as u64) as u32)
                .max(sy_a + 1)
                .min(y1 as u32);
            let sy_mid = (sy_a + sy_b - 1) >> 1;

            let row_a = (sy_a as usize) * stride;
            let row_m = (sy_mid as usize) * stride;
            let dst_row = (dy as usize) * (dw as usize);

            for dx in 0..dw {
                let sx_a = x0 as u32 + ((dx as u64 * sw as u64) / dw as u64) as u32;
                let sx_b = (x0 as u32 + (((dx + 1) as u64 * sw as u64) / dw as u64) as u32)
                    .max(sx_a + 1)
                    .min(x1 as u32);
                let sx_mid = (sx_a + sx_b - 1) >> 1;

                // Crisp 2x2 sub-box filter per destination pixel (preserves thin text & borders cleanly)
                let p0 = self.backbuffer[row_a + sx_a as usize];
                let p1 = self.backbuffer[row_a + sx_mid as usize];
                let p2 = self.backbuffer[row_m + sx_a as usize];
                let p3 = self.backbuffer[row_m + sx_mid as usize];

                let c0 = ((p0 >> 16) & 0xFF)
                    + ((p1 >> 16) & 0xFF)
                    + ((p2 >> 16) & 0xFF)
                    + ((p3 >> 16) & 0xFF);
                let c1 = ((p0 >> 8) & 0xFF)
                    + ((p1 >> 8) & 0xFF)
                    + ((p2 >> 8) & 0xFF)
                    + ((p3 >> 8) & 0xFF);
                let c2 = (p0 & 0xFF) + (p1 & 0xFF) + (p2 & 0xFF) + (p3 & 0xFF);

                let (r, g, b) = if is_bgr {
                    ((c0 + 2) >> 2, (c1 + 2) >> 2, (c2 + 2) >> 2)
                } else {
                    ((c2 + 2) >> 2, (c1 + 2) >> 2, (c0 + 2) >> 2)
                };
                pixels[dst_row + dx as usize] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
            }
        }

        Some(ImageBuffer {
            width: dw,
            height: dh,
            orig_width: sw,
            orig_height: sh,
            format: ImageFormat::Png,
            has_alpha: false,
            pixels,
        })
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

    /// Blends a translucent axis-aligned rectangle `(x, y, w, h)` with `alpha` (`0..=255`).
    pub fn fill_rect_alpha(&mut self, x: i32, y: i32, w: i32, h: i32, color: RgbColor, alpha: u8) {
        self.fill_rounded_rect_alpha(x, y, w, h, 0, color, alpha);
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

    /// Draws a `16x18` outlined mouse cursor sprite (`shape`) centered around its hotspot at `(cx, cy)`.
    pub fn draw_cursor(&mut self, cx: i32, cy: i32, shape: CursorShape) {
        let outline = RgbColor::new(10, 14, 20).encode(self.info.pixel_format);
        let fill = RgbColor::new(245, 248, 255).encode(self.info.pixel_format);
        let stride = self.width as usize;
        let (hx, hy) = shape.hotspot();
        let ox = cx - hx;
        let oy = cy - hy;

        let sprite = match shape {
            CursorShape::Arrow => &ARROW_CURSOR,
            CursorShape::ResizeHorizontal => &RESIZE_H_CURSOR,
            CursorShape::ResizeVertical => &RESIZE_V_CURSOR,
            CursorShape::ResizeDiagNWSE => &RESIZE_NWSE_CURSOR,
            CursorShape::ResizeDiagNESW => &RESIZE_NESW_CURSOR,
        };

        for (ry, row) in sprite.iter().enumerate() {
            let py = oy + (ry as i32);
            if py < 0 || py >= self.height {
                continue;
            }
            let row_base = (py as usize) * stride;
            for (rx, &px_kind) in row.iter().enumerate() {
                if px_kind == 0 {
                    continue;
                }
                let px = ox + (rx as i32);
                if px >= 0 && px < self.width {
                    self.backbuffer[row_base + (px as usize)] =
                        if px_kind == 1 { outline } else { fill };
                }
            }
        }
    }

    /// Snapshots the composed cursor-free desktop into `scene_cache` and draws `shape` at `(cx, cy)`.
    pub fn commit_scene_and_draw_cursor(&mut self, cx: i32, cy: i32, shape: CursorShape) {
        self.scene_cache.copy_from_slice(&self.backbuffer);
        self.draw_cursor(cx, cy, shape);
    }

    /// Fast O(1) cursor update: restores `(prev_x, prev_y, prev_shape)` from `scene_cache` and draws
    /// `(new_x, new_y, new_shape)` without recomputing any window blur or desktop widgets.
    pub fn move_cursor_fast(
        &mut self,
        prev_x: i32,
        prev_y: i32,
        prev_shape: CursorShape,
        new_x: i32,
        new_y: i32,
        new_shape: CursorShape,
    ) {
        let stride = self.width as usize;
        let (hx, hy) = prev_shape.hotspot();
        let ox = prev_x - hx;
        let oy = prev_y - hy;

        for ry in 0..(CURSOR_H as i32) {
            let py = oy + ry;
            if py < 0 || py >= self.height {
                continue;
            }
            let x0 = ox.max(0) as usize;
            let x1 = (ox + CURSOR_W as i32).min(self.width).max(0) as usize;
            if x0 < x1 {
                let row_off = (py as usize) * stride;
                self.backbuffer[row_off + x0..row_off + x1]
                    .copy_from_slice(&self.scene_cache[row_off + x0..row_off + x1]);
            }
        }
        self.draw_cursor(new_x, new_y, new_shape);
    }

    /// Scanline dirty-span presenter: compares `backbuffer` against `vram_shadow` in fast cached RAM
    /// and writes ONLY modified pixel spans to hardware MMIO GOP VRAM (minimizing hypervisor VM-exits).
    pub fn present_diff(&mut self) {
        if !self.info.is_available() {
            return;
        }
        let w = self.width as usize;
        let h = self.height as usize;
        let dst_stride = self.info.pixels_per_scanline as usize;
        let vram_ptr = self.info.base_address as *mut u32;

        for py in 0..h {
            let src_base = py * w;
            let src_row = &self.backbuffer[src_base..src_base + w];
            let shd_row = &mut self.vram_shadow[src_base..src_base + w];

            let mut first_diff: Option<usize> = None;
            for x in 0..w {
                if src_row[x] != shd_row[x] {
                    first_diff = Some(x);
                    break;
                }
            }

            let Some(x0) = first_diff else {
                continue;
            };

            let mut x1 = x0;
            for x in (x0 + 1..w).rev() {
                if src_row[x] != shd_row[x] {
                    x1 = x;
                    break;
                }
            }

            let span_len = x1 - x0 + 1;
            shd_row[x0..=x1].copy_from_slice(&src_row[x0..=x1]);

            let dst_off = py * dst_stride + x0;
            if (dst_off + span_len) * 4 <= self.info.size_bytes {
                unsafe {
                    ptr::copy_nonoverlapping(
                        src_row.as_ptr().add(x0),
                        vram_ptr.add(dst_off),
                        span_len,
                    );
                }
            }
        }
    }
}
