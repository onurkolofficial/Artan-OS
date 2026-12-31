//! # Pure `#![no_std]` BMP & Windows DIB Decoder (`kernel/src/image/bmp.rs`)
//!
//! Zero-dependency, pure-integer decoder supporting:
//! - `BITMAPCOREHEADER` (12B), `BITMAPINFOHEADER` (40B), `BITMAPV2`/`V3`/`V4`/`V5` (52..124B)
//! - Bottom-up (`height > 0`) and top-down (`height < 0`) scanlines
//! - 1-bpp, 4-bpp, 8-bpp paletted; 16-bpp (`X1R5G5B5` / `R5G6B5` / bitfields); 24-bpp BGR; 32-bpp BGRX/BGRA/bitfields
//! - `BI_RGB` (0), `BI_RLE8` (1), `BI_RLE4` (2), `BI_BITFIELDS` (3), and `BI_ALPHABITFIELDS` (6)
//! - Shared DIB + 1-bpp AND-mask decoding helper (`decode_dib`) reused by `ico.rs`.

use alloc::vec;
use alloc::vec::Vec;

use crate::image::{ImageBuffer, ImageFormat};

const MAX_BMP_DIM: u32 = 4096;
const BI_RGB: u32 = 0;
const BI_RLE8: u32 = 1;
const BI_RLE4: u32 = 2;
const BI_BITFIELDS: u32 = 3;
const BI_ALPHABITFIELDS: u32 = 6;

#[inline]
fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

#[inline]
fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let b = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[inline]
fn read_i32_le(data: &[u8], off: usize) -> Option<i32> {
    let b = data.get(off..off + 4)?;
    Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Extracts an 8-bit normalized color channel from `val` using an arbitrary contiguous bitmask.
#[inline]
fn extract_masked(val: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let shifted_mask = mask >> shift;
    let bits = shifted_mask.count_ones();
    let raw = (val & mask) >> shift;
    if bits == 0 {
        0
    } else if bits >= 8 {
        (raw >> (bits - 8)).min(255) as u8
    } else {
        let max_v = (1u32 << bits) - 1;
        ((raw * 255 + (max_v >> 1)) / max_v).min(255) as u8
    }
}

/// Decodes a complete `.bmp` file (`"BM"` file header + DIB header + pixel data).
pub fn decode_bmp(bytes: &[u8]) -> Result<ImageBuffer, &'static str> {
    if bytes.len() < 26 || bytes[0] != b'B' || bytes[1] != b'M' {
        return Err("Invalid BMP signature");
    }
    let data_offset = read_u32_le(bytes, 10).ok_or("Truncated BMP file header")? as usize;
    if data_offset < 14 || data_offset > bytes.len() {
        return Err("Invalid BMP pixel data offset");
    }
    decode_dib(&bytes[14..], Some(data_offset - 14), false, ImageFormat::Bmp)
}

/// Decodes a Windows DIB payload (starting at `biSize`).
///
/// When `is_ico_xor_and` is `true`:
/// - `biHeight` is treated as `2 * actual_height` (XOR color bitmap + 1-bpp AND opacity mask).
/// - If the image lacks explicit 32-bpp alpha, the trailing 1-bpp AND mask sets transparent pixels.
pub(crate) fn decode_dib(
    dib: &[u8],
    pixel_offset_opt: Option<usize>,
    is_ico_xor_and: bool,
    format: ImageFormat,
) -> Result<ImageBuffer, &'static str> {
    let dib_size = read_u32_le(dib, 0).ok_or("Truncated DIB header")? as usize;
    if dib_size < 12 || dib_size > dib.len() {
        return Err("Unsupported or truncated DIB header size");
    }

    let (width_i32, raw_height_i32, bpp, compression, colors_used, palette_entry_size) =
        if dib_size == 12 {
            // OS/2 BITMAPCOREHEADER
            let w = read_u16_le(dib, 4).ok_or("Truncated CORE header")? as i32;
            let h = read_u16_le(dib, 6).ok_or("Truncated CORE header")? as i32;
            let _planes = read_u16_le(dib, 8).ok_or("Truncated CORE header")?;
            let bpp = read_u16_le(dib, 10).ok_or("Truncated CORE header")?;
            (w, h, bpp, BI_RGB, 0u32, 3usize)
        } else if dib_size >= 40 {
            let w = read_i32_le(dib, 4).ok_or("Truncated INFO header")?;
            let h = read_i32_le(dib, 8).ok_or("Truncated INFO header")?;
            let _planes = read_u16_le(dib, 12).ok_or("Truncated INFO header")?;
            let bpp = read_u16_le(dib, 14).ok_or("Truncated INFO header")?;
            let comp = read_u32_le(dib, 16).ok_or("Truncated INFO header")?;
            let clr = read_u32_le(dib, 32).ok_or("Truncated INFO header")?;
            (w, h, bpp, comp, clr, 4usize)
        } else {
            return Err("Unsupported DIB header version");
        };

    if width_i32 <= 0 || raw_height_i32 == 0 {
        return Err("Invalid BMP dimensions");
    }
    let top_down = raw_height_i32 < 0;
    let width = width_i32 as u32;
    let abs_h = raw_height_i32.unsigned_abs();
    let height = if is_ico_xor_and {
        (abs_h / 2).max(1)
    } else {
        abs_h
    };
    if width == 0 || height == 0 || width > MAX_BMP_DIM || height > MAX_BMP_DIM {
        return Err("BMP dimensions out of supported range");
    }
    if (width as usize).saturating_mul(height as usize) > (MAX_BMP_DIM as usize) * (MAX_BMP_DIM as usize) {
        return Err("BMP pixel count exceeds safety limit");
    }

    match compression {
        BI_RGB | BI_RLE8 | BI_RLE4 | BI_BITFIELDS | BI_ALPHABITFIELDS => {}
        _ => return Err("Unsupported BMP compression mode"),
    }

    // Resolve optional RGB(A) channel masks for BI_BITFIELDS / BI_ALPHABITFIELDS / V2+ headers.
    let mut r_mask: u32 = 0;
    let mut g_mask: u32 = 0;
    let mut b_mask: u32 = 0;
    let mut a_mask: u32 = 0;
    let mut extra_mask_bytes: usize = 0;

    if compression == BI_BITFIELDS || compression == BI_ALPHABITFIELDS {
        if dib_size >= 52 {
            r_mask = read_u32_le(dib, 40).unwrap_or(0);
            g_mask = read_u32_le(dib, 44).unwrap_or(0);
            b_mask = read_u32_le(dib, 48).unwrap_or(0);
            if dib_size >= 56 {
                a_mask = read_u32_le(dib, 52).unwrap_or(0);
            }
        } else if dib_size == 40 {
            r_mask = read_u32_le(dib, 40).ok_or("Missing BMP bitfield masks")?;
            g_mask = read_u32_le(dib, 44).ok_or("Missing BMP bitfield masks")?;
            b_mask = read_u32_le(dib, 48).ok_or("Missing BMP bitfield masks")?;
            if compression == BI_ALPHABITFIELDS {
                a_mask = read_u32_le(dib, 52).ok_or("Missing BMP alpha bitfield mask")?;
                extra_mask_bytes = 16;
            } else {
                extra_mask_bytes = 12;
            }
        }
    } else if dib_size >= 56 && bpp == 32 {
        // V3/V4/V5 headers can supply an alpha mask even when compression == BI_RGB.
        let rm = read_u32_le(dib, 40).unwrap_or(0);
        let gm = read_u32_le(dib, 44).unwrap_or(0);
        let bm = read_u32_le(dib, 48).unwrap_or(0);
        let am = read_u32_le(dib, 52).unwrap_or(0);
        if rm != 0 && gm != 0 && bm != 0 {
            r_mask = rm;
            g_mask = gm;
            b_mask = bm;
            a_mask = am;
        }
    }

    // Default masks if BI_RGB or empty masks.
    if r_mask == 0 && g_mask == 0 && b_mask == 0 {
        if bpp == 16 {
            // Standard X1R5G5B5
            r_mask = 0x7C00;
            g_mask = 0x03E0;
            b_mask = 0x001F;
            a_mask = 0;
        } else if bpp == 32 {
            r_mask = 0x00FF_0000;
            g_mask = 0x0000_FF00;
            b_mask = 0x0000_00FF;
        }
    }

    // Parse palette for <= 8 bpp images.
    let palette_start = dib_size + extra_mask_bytes;
    let mut palette: Vec<u32> = Vec::new();
    let palette_bytes_used: usize;
    if bpp <= 8 {
        let max_entries = 1usize << (bpp as usize);
        let entry_count = if colors_used == 0 {
            max_entries
        } else {
            (colors_used as usize).min(max_entries)
        };
        let avail_end = pixel_offset_opt.unwrap_or(dib.len()).min(dib.len());
        let max_avail = avail_end.saturating_sub(palette_start) / palette_entry_size;
        let count = entry_count.min(max_avail);
        palette.reserve(count.max(1));
        for i in 0..count {
            let off = palette_start + i * palette_entry_size;
            let b = dib[off] as u32;
            let g = dib[off + 1] as u32;
            let r = dib[off + 2] as u32;
            palette.push(0xFF00_0000 | (r << 16) | (g << 8) | b);
        }
        if palette.is_empty() {
            palette.push(0xFF00_0000);
        }
        palette_bytes_used = entry_count * palette_entry_size;
    } else {
        palette_bytes_used = 0;
    }

    let pixel_start = match pixel_offset_opt {
        Some(off) => off,
        None => palette_start + palette_bytes_used,
    };
    if pixel_start > dib.len() {
        return Err("BMP pixel offset past end of buffer");
    }
    let pix_data = &dib[pixel_start..];

    let w = width as usize;
    let h = height as usize;
    let mut pixels = vec![0xFF00_0000u32; w * h];
    let mut has_alpha = false;
    let xor_bytes_consumed: usize;

    match compression {
        BI_RLE8 => {
            if bpp != 8 {
                return Err("BMP BI_RLE8 requires 8-bpp");
            }
            decode_rle8(pix_data, w, h, top_down, &palette, &mut pixels);
            xor_bytes_consumed = pix_data.len();
        }
        BI_RLE4 => {
            if bpp != 4 {
                return Err("BMP BI_RLE4 requires 4-bpp");
            }
            decode_rle4(pix_data, w, h, top_down, &palette, &mut pixels);
            xor_bytes_consumed = pix_data.len();
        }
        _ => {
            let row_stride = (((w as u64) * (bpp as u64) + 31) / 32 * 4) as usize;
            let needed = row_stride.saturating_mul(h);
            if pix_data.len() < needed {
                return Err("Truncated BMP pixel payload");
            }
            xor_bytes_consumed = needed;

            let mut any_nonzero_alpha = false;
            let mut any_translucent_alpha = false;
            let explicit_alpha_mask = a_mask != 0;

            for row in 0..h {
                let dst_y = if top_down { row } else { h - 1 - row };
                let src = &pix_data[row * row_stride..(row + 1) * row_stride];
                let dst = &mut pixels[dst_y * w..(dst_y + 1) * w];

                match bpp {
                    1 => {
                        for x in 0..w {
                            let byte = src[x >> 3];
                            let idx = ((byte >> (7 - (x & 7))) & 1) as usize;
                            dst[x] = *palette.get(idx).unwrap_or(&0xFF00_0000);
                        }
                    }
                    4 => {
                        for x in 0..w {
                            let byte = src[x >> 1];
                            let idx = if (x & 1) == 0 {
                                (byte >> 4) as usize
                            } else {
                                (byte & 0x0F) as usize
                            };
                            dst[x] = *palette.get(idx).unwrap_or(&0xFF00_0000);
                        }
                    }
                    8 => {
                        for x in 0..w {
                            let idx = src[x] as usize;
                            dst[x] = *palette.get(idx).unwrap_or(&0xFF00_0000);
                        }
                    }
                    16 => {
                        for x in 0..w {
                            let v = u16::from_le_bytes([src[x * 2], src[x * 2 + 1]]) as u32;
                            let r = extract_masked(v, r_mask) as u32;
                            let g = extract_masked(v, g_mask) as u32;
                            let b = extract_masked(v, b_mask) as u32;
                            let a = if explicit_alpha_mask {
                                let av = extract_masked(v, a_mask);
                                if av < 255 {
                                    any_translucent_alpha = true;
                                }
                                av as u32
                            } else {
                                0xFF
                            };
                            dst[x] = (a << 24) | (r << 16) | (g << 8) | b;
                        }
                    }
                    24 => {
                        for x in 0..w {
                            let o = x * 3;
                            let b = src[o] as u32;
                            let g = src[o + 1] as u32;
                            let r = src[o + 2] as u32;
                            dst[x] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
                        }
                    }
                    32 => {
                        if compression == BI_BITFIELDS || compression == BI_ALPHABITFIELDS {
                            for x in 0..w {
                                let o = x * 4;
                                let v = u32::from_le_bytes([src[o], src[o + 1], src[o + 2], src[o + 3]]);
                                let r = extract_masked(v, r_mask) as u32;
                                let g = extract_masked(v, g_mask) as u32;
                                let b = extract_masked(v, b_mask) as u32;
                                let a = if explicit_alpha_mask {
                                    let av = extract_masked(v, a_mask);
                                    if av != 0 {
                                        any_nonzero_alpha = true;
                                    }
                                    if av < 255 {
                                        any_translucent_alpha = true;
                                    }
                                    av as u32
                                } else {
                                    0xFF
                                };
                                dst[x] = (a << 24) | (r << 16) | (g << 8) | b;
                            }
                        } else {
                            // Standard 32-bpp BGRA / BGRX.
                            for x in 0..w {
                                let o = x * 4;
                                let b = src[o] as u32;
                                let g = src[o + 1] as u32;
                                let r = src[o + 2] as u32;
                                let a = src[o + 3] as u32;
                                if a != 0 {
                                    any_nonzero_alpha = true;
                                }
                                if a < 255 {
                                    any_translucent_alpha = true;
                                }
                                dst[x] = (a << 24) | (r << 16) | (g << 8) | b;
                            }
                        }
                    }
                    _ => return Err("Unsupported BMP bit depth"),
                }
            }

            if bpp == 32 && !(compression == BI_BITFIELDS && !explicit_alpha_mask) {
                if !any_nonzero_alpha {
                    // All alpha bytes were 0 -> classic BGRX opaque bitmap.
                    for px in pixels.iter_mut() {
                        *px |= 0xFF00_0000;
                    }
                    has_alpha = false;
                } else {
                    has_alpha = any_translucent_alpha;
                }
            } else if explicit_alpha_mask {
                has_alpha = any_translucent_alpha;
            }
        }
    }

    // For Windows `.ico` DIB entries without an explicit 32-bpp alpha channel, apply the 1-bpp AND mask.
    if is_ico_xor_and && !has_alpha {
        let and_stride = ((w + 31) / 32) * 4;
        let and_offset = xor_bytes_consumed;
        if and_offset + and_stride * h <= pix_data.len() {
            let and_data = &pix_data[and_offset..];
            for row in 0..h {
                let dst_y = if top_down { row } else { h - 1 - row };
                let src = &and_data[row * and_stride..(row + 1) * and_stride];
                let dst = &mut pixels[dst_y * w..(dst_y + 1) * w];
                for x in 0..w {
                    let transparent = ((src[x >> 3] >> (7 - (x & 7))) & 1) != 0;
                    if transparent {
                        dst[x] = 0x0000_0000;
                        has_alpha = true;
                    }
                }
            }
        }
    }

    Ok(ImageBuffer {
        width,
        height,
        orig_width: width,
        orig_height: height,
        format,
        has_alpha,
        pixels,
    })
}

fn decode_rle8(
    data: &[u8],
    w: usize,
    h: usize,
    top_down: bool,
    palette: &[u32],
    pixels: &mut [u32],
) {
    let mut pos = 0usize;
    let mut x = 0usize;
    let mut y = 0usize;
    let bg = *palette.first().unwrap_or(&0xFF00_0000);
    for p in pixels.iter_mut() {
        *p = bg;
    }

    while pos + 1 < data.len() && y < h {
        let count = data[pos] as usize;
        let val = data[pos + 1] as usize;
        pos += 2;

        if count > 0 {
            let color = *palette.get(val).unwrap_or(&0xFF00_0000);
            let dst_y = if top_down { y } else { h - 1 - y };
            for _ in 0..count {
                if x < w {
                    pixels[dst_y * w + x] = color;
                    x += 1;
                }
            }
        } else {
            match val {
                0 => {
                    // End of scanline
                    x = 0;
                    y += 1;
                }
                1 => break, // End of bitmap
                2 => {
                    // Delta offset
                    if pos + 1 >= data.len() {
                        break;
                    }
                    x = x.saturating_add(data[pos] as usize);
                    y = y.saturating_add(data[pos + 1] as usize);
                    pos += 2;
                }
                n => {
                    // Absolute mode (`n` literal pixels, word-aligned)
                    let dst_y = if top_down { y } else { h - 1 - y };
                    for _ in 0..n {
                        if pos >= data.len() {
                            return;
                        }
                        let idx = data[pos] as usize;
                        pos += 1;
                        if x < w {
                            pixels[dst_y * w + x] = *palette.get(idx).unwrap_or(&0xFF00_0000);
                            x += 1;
                        }
                    }
                    if (n & 1) != 0 && pos < data.len() {
                        pos += 1;
                    }
                }
            }
        }
    }
}

fn decode_rle4(
    data: &[u8],
    w: usize,
    h: usize,
    top_down: bool,
    palette: &[u32],
    pixels: &mut [u32],
) {
    let mut pos = 0usize;
    let mut x = 0usize;
    let mut y = 0usize;
    let bg = *palette.first().unwrap_or(&0xFF00_0000);
    for p in pixels.iter_mut() {
        *p = bg;
    }

    while pos + 1 < data.len() && y < h {
        let count = data[pos] as usize;
        let val = data[pos + 1];
        pos += 2;

        if count > 0 {
            let hi = *palette.get((val >> 4) as usize).unwrap_or(&0xFF00_0000);
            let lo = *palette.get((val & 0x0F) as usize).unwrap_or(&0xFF00_0000);
            let dst_y = if top_down { y } else { h - 1 - y };
            for i in 0..count {
                if x < w {
                    pixels[dst_y * w + x] = if (i & 1) == 0 { hi } else { lo };
                    x += 1;
                }
            }
        } else {
            match val {
                0 => {
                    x = 0;
                    y += 1;
                }
                1 => break,
                2 => {
                    if pos + 1 >= data.len() {
                        break;
                    }
                    x = x.saturating_add(data[pos] as usize);
                    y = y.saturating_add(data[pos + 1] as usize);
                    pos += 2;
                }
                n_u8 => {
                    let n = n_u8 as usize;
                    let byte_len = (n + 1) / 2;
                    let dst_y = if top_down { y } else { h - 1 - y };
                    for i in 0..n {
                        let b_idx = pos + (i >> 1);
                        if b_idx >= data.len() {
                            return;
                        }
                        let idx = if (i & 1) == 0 {
                            (data[b_idx] >> 4) as usize
                        } else {
                            (data[b_idx] & 0x0F) as usize
                        };
                        if x < w {
                            pixels[dst_y * w + x] = *palette.get(idx).unwrap_or(&0xFF00_0000);
                            x += 1;
                        }
                    }
                    pos += byte_len;
                    if (byte_len & 1) != 0 && pos < data.len() {
                        pos += 1;
                    }
                }
            }
        }
    }
}

/// Encodes a sub-rectangle `(rx, ry, rw, rh)` from a packed `u32` framebuffer (`stride` pixels/row)
/// into a standards-compliant 24-bit `BI_RGB` bottom-up Windows BMP byte vector.
pub fn encode_framebuffer_bmp(
    pixels: &[u32],
    stride: usize,
    fmt: artan_shared::PixelFormat,
    rx: usize,
    ry: usize,
    rw: usize,
    rh: usize,
) -> Option<Vec<u8>> {
    if rw == 0 || rh == 0 || stride == 0 {
        return None;
    }
    let row_stride = (rw.checked_mul(3)? + 3) & !3;
    let img_bytes = row_stride.checked_mul(rh)?;
    let file_size = 54usize.checked_add(img_bytes)?;
    let mut out = Vec::with_capacity(file_size);

    // BITMAPFILEHEADER (14 bytes)
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(file_size as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());

    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(rw as i32).to_le_bytes());
    out.extend_from_slice(&(rh as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&BI_RGB.to_le_bytes());
    out.extend_from_slice(&(img_bytes as u32).to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    let is_bgr = matches!(
        fmt,
        artan_shared::PixelFormat::Bgr | artan_shared::PixelFormat::Unknown
    );
    let pad = row_stride - rw * 3;
    for y in (0..rh).rev() {
        let src_row = (ry + y).checked_mul(stride)?;
        if src_row + rx + rw > pixels.len() {
            return None;
        }
        for x in 0..rw {
            let px = pixels[src_row + rx + x];
            let (r, g, b) = if is_bgr {
                (
                    ((px >> 16) & 0xFF) as u8,
                    ((px >> 8) & 0xFF) as u8,
                    (px & 0xFF) as u8,
                )
            } else {
                (
                    (px & 0xFF) as u8,
                    ((px >> 8) & 0xFF) as u8,
                    ((px >> 16) & 0xFF) as u8,
                )
            };
            out.push(b);
            out.push(g);
            out.push(r);
        }
        for _ in 0..pad {
            out.push(0);
        }
    }

    Some(out)
}
