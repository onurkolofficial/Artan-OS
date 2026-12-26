//! # Artan OS Unified Image Codec & Resampler (`kernel/src/image/mod.rs`)
//!
//! Zero-dependency, pure-integer `#![no_std]` image decoding and high-quality resampling
//! subsystem supporting:
//! - **PNG** (`\x89PNG\r\n\x1A\n`): RFC 1950 Zlib + RFC 1951 DEFLATE + all 5 scanline filters
//!   + Grayscale, RGB, Palette (`PLTE`/`tRNS`), Gray+Alpha, and RGBA.
//! - **JPEG** (`\xFF\xD8\xFF`): ITU-T T.81 Baseline (`SOF0`) and Progressive (`SOF2`) DCT.
//! - **GIF** (`GIF87a` / `GIF89a`): Variable-width LZW (`2..=12` bits), interlacing, transparency,
//!   disposal methods, and multi-frame animation compositing (`AnimatedImage`).
//! - **WebP** (`RIFF....WEBP`): Complete Lossless (`VP8L`, RFC 9649), Lossy Keyframe (`VP8 `,
//!   RFC 6386), Extended Alpha (`VP8X` + `ALPH`), and Animated (`ANMF`) compositing.
//! - **BMP** (`BM`): `BITMAPCOREHEADER` through `BITMAPV5HEADER`, 1/4/8/16/24/32-bpp,
//!   `BI_RGB`, `BI_RLE8`, `BI_RLE4`, `BI_BITFIELDS`, and `BI_ALPHABITFIELDS`.
//! - **ICO / CUR**: Multi-entry Windows icon containers (PNG-embedded and DIB + 1-bpp AND mask).
//! - **TGA**: Uncompressed and RLE-compressed TrueColor, Grayscale, and Color-Mapped images.
//! - **PNM** (`P1`–`P6`): ASCII and binary PBM, PGM, and PPM images.
//! - **Smooth & Bicubic Scaling:** Area-integrated downsampling, bilinear upsampling, and
//!   2-pass separable Catmull-Rom bicubic cover resampling.

pub mod bmp;
pub mod gif;
pub mod ico;
pub mod jpeg;
pub mod jpeg_encode;
pub mod png;
pub mod png_encode;
pub mod pnm;
pub mod tga;
pub mod webp;

use alloc::vec;
use alloc::vec::Vec;

use crate::fs;

/// Detected container format of a decoded image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Bmp,
    Gif,
    WebP,
    Ico,
    Tga,
    Pnm,
}

impl ImageFormat {
    pub const fn as_str(self) -> &'static str {
        let im = &crate::constants::SYSTEM.IMAGE;
        match self {
            ImageFormat::Png => im.PNG,
            ImageFormat::Jpeg => im.JPEG,
            ImageFormat::Bmp => im.BMP,
            ImageFormat::Gif => im.GIF,
            ImageFormat::WebP => im.WEBP,
            ImageFormat::Ico => im.ICO,
            ImageFormat::Tga => im.TGA,
            ImageFormat::Pnm => im.PNM,
        }
    }

    /// Detects the container format from file magic bytes (returns `None` if unrecognized).
    pub fn detect(bytes: &[u8]) -> Option<Self> {
        if bytes.len() >= 8 && bytes[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
            Some(Self::Png)
        } else if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
            Some(Self::Jpeg)
        } else if gif::is_gif(bytes) {
            Some(Self::Gif)
        } else if webp::is_webp(bytes) {
            Some(Self::WebP)
        } else if bytes.len() >= 26 && bytes[0] == b'B' && bytes[1] == b'M' {
            Some(Self::Bmp)
        } else if pnm::is_pnm(bytes) {
            Some(Self::Pnm)
        } else if ico::is_ico(bytes) {
            Some(Self::Ico)
        } else if tga::is_plausible_tga(bytes) {
            Some(Self::Tga)
        } else {
            None
        }
    }
}

/// Returns `true` if `path` ends with an image file extension supported by the kernel codec suite.
#[allow(dead_code)]
pub fn is_supported_extension(path: &str) -> bool {
    let dot = match path.rfind('.') {
        Some(i) => &path[i + 1..],
        None => return false,
    };
    crate::constants::matches_any(dot, crate::constants::SYSTEM.IMAGE.EXTS)
}

/// A single composited frame inside an animated GIF or WebP sequence.
#[derive(Clone)]
pub struct AnimationFrame {
    pub image: ImageBuffer,
    /// Frame display duration in milliseconds (`0` for still images or unspecified delay).
    pub delay_ms: u32,
}

/// Decoded still or multi-frame animated image container (GIF89a / animated WebP).
#[derive(Clone)]
pub struct AnimatedImage {
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    /// Animation repeat count (`0` = loop infinitely).
    pub loop_count: u16,
    pub frames: Vec<AnimationFrame>,
}

impl AnimatedImage {
    /// Decodes a static or animated image from raw container bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, &'static str> {
        if gif::is_gif(bytes) {
            gif::decode_gif_animated(bytes)
        } else if webp::is_webp(bytes) {
            webp::decode_webp_animated(bytes)
        } else {
            let img = ImageBuffer::decode_bounded(bytes, 0, 0)?;
            let width = img.width;
            let height = img.height;
            let format = img.format;
            Ok(Self {
                width,
                height,
                format,
                loop_count: 0,
                frames: vec![AnimationFrame {
                    image: img,
                    delay_ms: 0,
                }],
            })
        }
    }

    /// Reads an image file from the Artan OS VFS and decodes all animation frames.
    #[allow(dead_code)]
    pub fn load_from_vfs(path: &str) -> Result<Self, &'static str> {
        let bytes = fs::read_file(path)?;
        Self::decode(&bytes)
    }

    #[inline]
    #[allow(dead_code)]
    pub fn is_animated(&self) -> bool {
        self.frames.len() > 1
    }

    pub fn total_duration_ms(&self) -> u32 {
        self.frames
            .iter()
            .fold(0u32, |acc, f| acc.saturating_add(f.delay_ms))
    }
}

/// Decoded 32-bit straight-alpha image buffer (`0xAA_RR_GG_BB` per pixel).
#[derive(Clone)]
pub struct ImageBuffer {
    pub width: u32,
    pub height: u32,
    pub orig_width: u32,
    pub orig_height: u32,
    pub format: ImageFormat,
    pub has_alpha: bool,
    /// Row-major pixels packed as `(A << 24) | (R << 16) | (G << 8) | B`.
    pub pixels: Vec<u32>,
}

impl ImageBuffer {
    /// Inspects `bytes` magic header and decodes any supported format (clamping output to `max_w x max_h` if > 0).
    pub fn decode_bounded(bytes: &[u8], max_w: u32, max_h: u32) -> Result<Self, &'static str> {
        let fmt = ImageFormat::detect(bytes)
            .ok_or("Unsupported image signature (supported: PNG, JPEG, GIF, WebP, BMP, ICO, TGA, PNM)")?;

        if fmt == ImageFormat::Jpeg {
            return jpeg::decode_jpeg_fit(bytes, max_w, max_h);
        }

        let img = match fmt {
            ImageFormat::Png => png::decode_png(bytes)?,
            ImageFormat::Gif => gif::decode_gif(bytes)?,
            ImageFormat::WebP => webp::decode_webp(bytes)?,
            ImageFormat::Bmp => bmp::decode_bmp(bytes)?,
            ImageFormat::Ico => ico::decode_ico(bytes)?,
            ImageFormat::Tga => tga::decode_tga(bytes)?,
            ImageFormat::Pnm => pnm::decode_pnm(bytes)?,
            ImageFormat::Jpeg => unreachable!(),
        };

        if max_w > 0 && max_h > 0 && (img.width > max_w || img.height > max_h) {
            let (tw, th) = fit_dimensions(img.width, img.height, max_w, max_h);
            Ok(img.scale_smooth(tw, th))
        } else {
            Ok(img)
        }
    }

    /// Reads an image file from the Artan OS VFS and decodes it within `(max_w, max_h)`.
    #[allow(dead_code)]
    pub fn load_from_vfs_fit(path: &str, max_w: u32, max_h: u32) -> Result<Self, &'static str> {
        let bytes = fs::read_file(path)?;
        Self::decode_bounded(&bytes, max_w, max_h)
    }

    /// Reads an image file at its native resolution (`0x0` = unbounded up to 4096x4096).
    pub fn load_from_vfs(path: &str) -> Result<Self, &'static str> {
        let bytes = fs::read_file(path)?;
        Self::decode_bounded(&bytes, 0, 0)
    }

    /// Decodes an image at full native resolution and resamples its exact aspect-matched
    /// center crop directly to `(dst_w, dst_h)` via 2-pass separable Catmull-Rom bicubic filtering.
    pub fn load_from_vfs_cover(path: &str, dst_w: u32, dst_h: u32) -> Result<Self, &'static str> {
        let native = Self::load_from_vfs(path)?;
        Ok(native.scale_cover(dst_w, dst_h))
    }

    /// Resamples this image to `(dst_w, dst_h)` using premultiplied-alpha area-integration
    /// for downscaling and 2-pass separable Catmull-Rom bicubic interpolation for upscaling.
    pub fn scale_smooth(&self, dst_w: u32, dst_h: u32) -> Self {
        let dw = dst_w.max(1);
        let dh = dst_h.max(1);
        if dw == self.width && dh == self.height {
            return self.clone();
        }
        // High-quality upsampling: premultiplied-alpha bilinear for transparent icons/UI
        // (avoids Catmull-Rom negative-lobe dark fringes), bicubic for opaque photos.
        if dw > self.width || dh > self.height {
            if self.has_alpha {
                let sw = self.width.max(1) as usize;
                let sh = self.height.max(1) as usize;
                let mut out = vec![0u32; (dw as usize) * (dh as usize)];
                for dy in 0..dh as usize {
                    let fy = (((dy as u64) * 2 + 1) * (sh as u64) * 128) / (dh as u64);
                    let sy_f = fy.saturating_sub(128);
                    let y0 = ((sy_f >> 8) as usize).min(sh - 1);
                    let y1 = (y0 + 1).min(sh - 1);
                    let wy = (sy_f & 0xFF) as u32;
                    for dx in 0..dw as usize {
                        let fx = (((dx as u64) * 2 + 1) * (sw as u64) * 128) / (dw as u64);
                        let sx_f = fx.saturating_sub(128);
                        let x0 = ((sx_f >> 8) as usize).min(sw - 1);
                        let x1 = (x0 + 1).min(sw - 1);
                        let wx = (sx_f & 0xFF) as u32;
                        let p00 = self.pixels[y0 * sw + x0];
                        let p10 = self.pixels[y0 * sw + x1];
                        let p01 = self.pixels[y1 * sw + x0];
                        let p11 = self.pixels[y1 * sw + x1];
                        out[dy * (dw as usize) + dx] = bilerp_argb(p00, p10, p01, p11, wx, wy);
                    }
                }
                return Self {
                    width: dw,
                    height: dh,
                    orig_width: self.orig_width,
                    orig_height: self.orig_height,
                    format: self.format,
                    has_alpha: self.has_alpha,
                    pixels: out,
                };
            }
            return self.scale_bicubic_crop(0, 0, self.width.max(1), self.height.max(1), dw, dh);
        }

        let sw = self.width as usize;
        let sh = self.height as usize;
        let mut out = vec![0u32; (dw as usize) * (dh as usize)];

        {
            // Exact fixed-point Q8 fractional area-integration downsampler
            // (eliminates beat-frequency stair-stepping and edge shimmer at non-integer ratios).
            let sw_u = sw as u64;
            let sh_u = sh as u64;
            let dw_u = dw as u64;
            let dh_u = dh as u64;
            for dy in 0..dh as usize {
                let y0_q8 = ((dy as u64) * sh_u * 256) / dh_u;
                let y1_q8 = ((((dy as u64) + 1) * sh_u * 256) / dh_u).max(y0_q8 + 1);
                let sy_start = (y0_q8 >> 8) as usize;
                let sy_end = (((y1_q8 - 1) >> 8) as usize).min(sh - 1);
                for dx in 0..dw as usize {
                    let x0_q8 = ((dx as u64) * sw_u * 256) / dw_u;
                    let x1_q8 = ((((dx as u64) + 1) * sw_u * 256) / dw_u).max(x0_q8 + 1);
                    let sx_start = (x0_q8 >> 8) as usize;
                    let sx_end = (((x1_q8 - 1) >> 8) as usize).min(sw - 1);

                    let mut sum_w = 0u64;
                    let mut sum_a = 0u64;
                    let mut sum_r = 0u64;
                    let mut sum_g = 0u64;
                    let mut sum_b = 0u64;

                    for sy in sy_start..=sy_end {
                        let wy = y1_q8.min(((sy as u64) + 1) << 8) - y0_q8.max((sy as u64) << 8);
                        if wy == 0 {
                            continue;
                        }
                        let row = &self.pixels[sy * sw..sy * sw + sw];
                        for sx in sx_start..=sx_end {
                            let wx = x1_q8.min(((sx as u64) + 1) << 8) - x0_q8.max((sx as u64) << 8);
                            if wx == 0 {
                                continue;
                            }
                            let w = wx * wy;
                            let px = row[sx];
                            let a = ((px >> 24) & 0xFF) as u64;
                            let aw = a * w;
                            sum_w += w;
                            sum_a += aw;
                            sum_r += (((px >> 16) & 0xFF) as u64) * aw;
                            sum_g += (((px >> 8) & 0xFF) as u64) * aw;
                            sum_b += ((px & 0xFF) as u64) * aw;
                        }
                    }

                    let out_a = ((sum_a + sum_w / 2) / sum_w.max(1)).min(255) as u32;
                    let (out_r, out_g, out_b) = if sum_a > 0 {
                        (
                            ((sum_r + sum_a / 2) / sum_a).min(255) as u32,
                            ((sum_g + sum_a / 2) / sum_a).min(255) as u32,
                            ((sum_b + sum_a / 2) / sum_a).min(255) as u32,
                        )
                    } else {
                        (0, 0, 0)
                    };
                    out[dy * (dw as usize) + dx] = (out_a << 24) | (out_r << 16) | (out_g << 8) | out_b;
                }
            }
        }

        Self {
            width: dw,
            height: dh,
            orig_width: self.orig_width,
            orig_height: self.orig_height,
            format: self.format,
            has_alpha: self.has_alpha,
            pixels: out,
        }
    }

    /// Scales and center-crops this image directly to `(dst_w, dst_h)` in a single
    /// high-precision 2-pass separable Catmull-Rom (`a = -0.5`) bicubic pass (zero double-scaling!).
    pub fn scale_cover(&self, dst_w: u32, dst_h: u32) -> Self {
        let dw = dst_w.max(1);
        let dh = dst_h.max(1);
        if self.width == dw && self.height == dh {
            return self.clone();
        }

        let sw = self.width.max(1) as u64;
        let sh = self.height.max(1) as u64;

        // Compute exact aspect-matched source crop `(crop_x, crop_y, crop_w, crop_h)` inside `self`!
        let (crop_x, crop_y, crop_w, crop_h) = if sw * (dh as u64) >= sh * (dw as u64) {
            // Source is wider than target aspect -> keep full height `sh`, center-crop width!
            let cw = ((sh * (dw as u64) + (dh as u64 / 2)) / (dh as u64))
                .clamp(1, sw) as u32;
            let cx = (self.width - cw) / 2;
            (cx, 0, cw, self.height.max(1))
        } else {
            // Source is taller than target aspect (e.g. `2400x1600` -> `1280x720`) -> keep full width `sw`, center-crop height (`2400x1350`)!
            let ch = ((sw * (dh as u64) + (dw as u64 / 2)) / (dw as u64))
                .clamp(1, sh) as u32;
            let cy = (self.height - ch) / 2;
            (0, cy, self.width.max(1), ch)
        };

        self.scale_bicubic_crop(crop_x, crop_y, crop_w, crop_h, dw, dh)
    }

    /// Resamples source sub-rectangle `(crop_x, crop_y, crop_w, crop_h)` to `(dst_w, dst_h)` using a
    /// pure-integer `Q12` 2-pass separable scale-adaptive Catmull-Rom (`a = -0.5`) bicubic filter.
    pub fn scale_bicubic_crop(
        &self,
        crop_x: u32,
        crop_y: u32,
        crop_w: u32,
        crop_h: u32,
        dst_w: u32,
        dst_h: u32,
    ) -> Self {
        let sw = self.width.max(1) as usize;
        let sh = self.height.max(1) as usize;
        let cx = (crop_x as usize).min(sw - 1);
        let cy = (crop_y as usize).min(sh - 1);
        let cw = (crop_w.max(1) as usize).min(sw - cx);
        let ch = (crop_h.max(1) as usize).min(sh - cy);
        let dw = dst_w.max(1) as usize;
        let dh = dst_h.max(1) as usize;

        let x_bank = build_catmull_rom_bank(cx, cw, sw, dw);
        let y_bank = build_catmull_rom_bank(cy, ch, sh, dh);

        // Pass 1 (Horizontal): `cw -> dw` across `ch` cropped rows (`ch * dw` intermediate pixels).
        let mut horiz = vec![0u32; ch * dw];
        for ry in 0..ch {
            let src_row = &self.pixels[(cy + ry) * sw..(cy + ry) * sw + sw];
            let dst_row = &mut horiz[ry * dw..(ry + 1) * dw];

            for dx in 0..dw {
                let taps = x_bank.taps_for(dx);
                let mut sr = 2048i32;
                let mut sg = 2048i32;
                let mut sb = 2048i32;
                let mut sa = 2048i32;

                for &(sx, w) in taps {
                    let px = src_row[sx];
                    sa += (((px >> 24) & 0xFF) as i32) * w;
                    sr += (((px >> 16) & 0xFF) as i32) * w;
                    sg += (((px >> 8) & 0xFF) as i32) * w;
                    sb += ((px & 0xFF) as i32) * w;
                }

                let oa = (sa >> 12).clamp(0, 255) as u32;
                let or = (sr >> 12).clamp(0, 255) as u32;
                let og = (sg >> 12).clamp(0, 255) as u32;
                let ob = (sb >> 12).clamp(0, 255) as u32;
                dst_row[dx] = (oa << 24) | (or << 16) | (og << 8) | ob;
            }
        }

        // Pass 2 (Vertical): `ch -> dh` across `dw` columns with sub-LSB 4x4 Bayer `Q12`
        // rounding (`0..4096`) to eliminate 8-bit Mach banding on smooth dark gradients
        // while keeping exact integer colors 100% noise-free!
        const BAYER_4X4: [i32; 16] = [
             0,  8,  2, 10,
            12,  4, 14,  6,
             3, 11,  1,  9,
            15,  7, 13,  5,
        ];
        let mut out = vec![0u32; dh * dw];
        for dy in 0..dh {
            let taps = y_bank.taps_for(dy);
            let out_row = &mut out[dy * dw..(dy + 1) * dw];
            let bayer_row = (dy & 3) * 4;

            for dx in 0..dw {
                let dither = BAYER_4X4[bayer_row + (dx & 3)] * 256 + 128;
                let mut sr = dither;
                let mut sg = dither;
                let mut sb = dither;
                let mut sa = 2048i32;

                for &(ry_abs, w) in taps {
                    let ry_local = ry_abs - cy;
                    let px = horiz[ry_local * dw + dx];
                    sa += (((px >> 24) & 0xFF) as i32) * w;
                    sr += (((px >> 16) & 0xFF) as i32) * w;
                    sg += (((px >> 8) & 0xFF) as i32) * w;
                    sb += ((px & 0xFF) as i32) * w;
                }

                let oa = (sa >> 12).clamp(0, 255) as u32;
                let or = (sr >> 12).clamp(0, 255) as u32;
                let og = (sg >> 12).clamp(0, 255) as u32;
                let ob = (sb >> 12).clamp(0, 255) as u32;
                out_row[dx] = (oa << 24) | (or << 16) | (og << 8) | ob;
            }
        }

        Self {
            width: dst_w.max(1),
            height: dst_h.max(1),
            orig_width: self.orig_width,
            orig_height: self.orig_height,
            format: self.format,
            has_alpha: self.has_alpha,
            pixels: out,
        }
    }
}

/// Computes aspect-preserving `(w, h)` fitting inside `(max_w, max_h)`.
pub fn fit_dimensions(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 {
        return (1, 1);
    }
    if src_w <= max_w && src_h <= max_h {
        return (src_w, src_h);
    }
    let w_by_h = ((src_w as u64) * (max_h as u64)) / (src_h as u64);
    if w_by_h <= max_w as u64 {
        ((w_by_h as u32).max(1), max_h.max(1))
    } else {
        let h_by_w = ((src_h as u64) * (max_w as u64)) / (src_w as u64);
        (max_w.max(1), (h_by_w as u32).max(1))
    }
}

#[inline]
fn bilerp_argb(p00: u32, p10: u32, p01: u32, p11: u32, wx: u32, wy: u32) -> u32 {
    let ix = (256 - wx) as u64;
    let iy = (256 - wy) as u64;
    let w00 = ix * iy;
    let w10 = (wx as u64) * iy;
    let w01 = ix * (wy as u64);
    let w11 = (wx as u64) * (wy as u64);

    let a00 = ((p00 >> 24) & 0xFF) as u64;
    let a10 = ((p10 >> 24) & 0xFF) as u64;
    let a01 = ((p01 >> 24) & 0xFF) as u64;
    let a11 = ((p11 >> 24) & 0xFF) as u64;
    let sa = a00 * w00 + a10 * w10 + a01 * w01 + a11 * w11;
    let oa = ((sa + 32768) >> 16).min(255) as u32;
    if sa == 0 || oa == 0 {
        return 0;
    }

    let chan = |shift: u32| -> u32 {
        let c00 = (((p00 >> shift) & 0xFF) as u64) * a00;
        let c10 = (((p10 >> shift) & 0xFF) as u64) * a10;
        let c01 = (((p01 >> shift) & 0xFF) as u64) * a01;
        let c11 = (((p11 >> shift) & 0xFF) as u64) * a11;
        let num = c00 * w00 + c10 * w10 + c01 * w01 + c11 * w11;
        ((num + sa / 2) / sa).min(255) as u32
    };

    (oa << 24) | (chan(16) << 16) | (chan(8) << 8) | chan(0)
}

/// Flattened 1D filter tap table storing `(source_index, weight_q12)` slices per output coordinate.
struct FilterBank {
    offsets: Vec<(usize, usize)>,
    taps: Vec<(usize, i32)>,
}

impl FilterBank {
    #[inline]
    fn taps_for(&self, dst_idx: usize) -> &[(usize, i32)] {
        let (start, len) = self.offsets[dst_idx];
        &self.taps[start..start + len]
    }
}

/// Evaluates the Catmull-Rom (`a = -0.5`) cubic spline kernel in `Q12` (`ONE = 4096`)
/// for normalized distance `u` in `0..8192` (`[0.0, 2.0)`).
#[inline]
fn catmull_rom_q12(u: i64) -> i32 {
    if u >= 8192 {
        return 0;
    }
    let u2 = (u * u) >> 12;
    let u3 = (u2 * u) >> 12;
    let w = if u < 4096 {
        // 1.5 * t^3 - 2.5 * t^2 + 1.0
        ((3 * u3 - 5 * u2) >> 1) + 4096
    } else {
        // -0.5 * t^3 + 2.5 * t^2 - 4.0 * t + 2.0
        ((-u3 + 5 * u2) >> 1) - 4 * u + 8192
    };
    w as i32
}

/// Precomputes normalized `Q12` (`sum == 4096`) scale-adaptive Catmull-Rom taps mapping
/// `[crop_start .. crop_start + crop_len)` onto `0..dst_len`.
fn build_catmull_rom_bank(
    crop_start: usize,
    crop_len: usize,
    src_limit: usize,
    dst_len: usize,
) -> FilterBank {
    let min_idx = crop_start;
    let max_idx = (crop_start + crop_len).saturating_sub(1).min(src_limit.saturating_sub(1));
    let downscaling = crop_len > dst_len;

    // Filter support radius in `Q12` source coordinates (`2.0 * max(1.0, crop_len / dst_len)`).
    let radius_q12: i64 = if downscaling {
        (2 * 4096 * (crop_len as i64)) / (dst_len as i64)
    } else {
        2 * 4096
    };

    let mut offsets = Vec::with_capacity(dst_len);
    let mut taps: Vec<(usize, i32)> = Vec::with_capacity(dst_len * 8);
    let mut local_taps: [(usize, i32); 32] = [(0, 0); 32];

    for d in 0..dst_len {
        let center_q12 = (crop_start as i64) * 4096
            + (((2 * (d as i64) + 1) * (crop_len as i64) * 4096) / (2 * (dst_len as i64)))
            - 2048;

        let left_src = ((center_q12 - radius_q12) >> 12).max(min_idx as i64 - 2);
        let right_src = (((center_q12 + radius_q12 + 4095) >> 12)).min(max_idx as i64 + 2);

        let mut count = 0usize;
        let mut weight_sum = 0i32;

        for s_raw in left_src..=right_src {
            let dist_q12 = (s_raw * 4096 - center_q12).abs();
            let u_q12 = if downscaling {
                (dist_q12 * (dst_len as i64)) / (crop_len as i64)
            } else {
                dist_q12
            };
            let w = catmull_rom_q12(u_q12);
            if w == 0 {
                continue;
            }

            let clamped_s = (s_raw.clamp(min_idx as i64, max_idx as i64)) as usize;
            // Coalesce boundary-clamped duplicate indices
            if count > 0 && local_taps[count - 1].0 == clamped_s {
                local_taps[count - 1].1 += w;
            } else if count < local_taps.len() {
                local_taps[count] = (clamped_s, w);
                count += 1;
            }
            weight_sum += w;
        }

        let start = taps.len();
        if count == 0 || weight_sum == 0 {
            let fallback = (center_q12 >> 12).clamp(min_idx as i64, max_idx as i64) as usize;
            taps.push((fallback, 4096));
            offsets.push((start, 1));
        } else {
            let mut norm_sum = 0i32;
            let mut peak_pos = 0usize;
            let mut peak_w = i32::MIN;
            for (i, &(idx_s, raw_w)) in local_taps[..count].iter().enumerate() {
                let nw = ((raw_w as i64 * 4096) / (weight_sum as i64)) as i32;
                norm_sum += nw;
                if nw > peak_w {
                    peak_w = nw;
                    peak_pos = i;
                }
                taps.push((idx_s, nw));
            }
            // Guarantee exact DC sum (`4096`) on the dominant center tap!
            taps[start + peak_pos].1 += 4096 - norm_sum;
            offsets.push((start, count));
        }
    }

    FilterBank { offsets, taps }
}
