//! # Pure `#![no_std]` Truevision TGA Decoder (`kernel/src/ui/image/tga.rs`)
//!
//! Zero-dependency, pure-integer TGA decoder supporting:
//! - Uncompressed & RLE-compressed TrueColor (`type 2 / 10`, 15/16/24/32-bpp)
//! - Uncompressed & RLE-compressed Grayscale (`type 3 / 11`, 8-bpp)
//! - Uncompressed & RLE-compressed Color-Mapped (`type 1 / 9`, 8-bpp with 15/16/24/32-bpp palette)
//! - Top-down and bottom-up scanline origins, left-to-right and right-to-left horizontal mirroring.

use alloc::vec;
use alloc::vec::Vec;

use crate::ui::image::{ImageBuffer, ImageFormat};

const MAX_TGA_DIM: u32 = 4096;

#[inline]
fn decode_pixel(src: &[u8], bpp: u8, has_alpha_bits: bool) -> (u32, bool) {
    match bpp {
        8 => {
            let v = src[0] as u32;
            (0xFF00_0000 | (v << 16) | (v << 8) | v, false)
        }
        15 | 16 => {
            let raw = u16::from_le_bytes([src[0], src[1]]);
            let r5 = ((raw >> 10) & 0x1F) as u32;
            let g5 = ((raw >> 5) & 0x1F) as u32;
            let b5 = (raw & 0x1F) as u32;
            let r = (r5 << 3) | (r5 >> 2);
            let g = (g5 << 3) | (g5 >> 2);
            let b = (b5 << 3) | (b5 >> 2);
            let (a, alpha_used) = if bpp == 16 && has_alpha_bits {
                if (raw & 0x8000) != 0 {
                    (0xFFu32, false)
                } else {
                    (0x00u32, true)
                }
            } else {
                (0xFFu32, false)
            };
            ((a << 24) | (r << 16) | (g << 8) | b, alpha_used)
        }
        24 => {
            let b = src[0] as u32;
            let g = src[1] as u32;
            let r = src[2] as u32;
            (0xFF00_0000 | (r << 16) | (g << 8) | b, false)
        }
        32 => {
            let b = src[0] as u32;
            let g = src[1] as u32;
            let r = src[2] as u32;
            let a = src[3] as u32;
            ((a << 24) | (r << 16) | (g << 8) | b, a < 255)
        }
        _ => (0xFF00_0000, false),
    }
}

/// Validates structural TGA header invariants (used before attempting fallback decoding).
pub fn is_plausible_tga(bytes: &[u8]) -> bool {
    if bytes.len() < 18 {
        return false;
    }
    let id_len = bytes[0] as usize;
    let cmap_type = bytes[1];
    let img_type = bytes[2];
    let cmap_len = u16::from_le_bytes([bytes[5], bytes[6]]) as usize;
    let cmap_depth = bytes[7];
    let w = u16::from_le_bytes([bytes[12], bytes[13]]) as u32;
    let h = u16::from_le_bytes([bytes[14], bytes[15]]) as u32;
    let bpp = bytes[16];

    if cmap_type > 1 || w == 0 || h == 0 || w > MAX_TGA_DIM || h > MAX_TGA_DIM {
        return false;
    }
    let type_ok = matches!(img_type, 1 | 2 | 3 | 9 | 10 | 11);
    if !type_ok {
        return false;
    }
    let bpp_ok = match img_type {
        1 | 9 => bpp == 8 && cmap_type == 1 && matches!(cmap_depth, 15 | 16 | 24 | 32),
        2 | 10 => matches!(bpp, 15 | 16 | 24 | 32),
        3 | 11 => bpp == 8,
        _ => false,
    };
    if !bpp_ok {
        return false;
    }
    let cmap_bytes = if cmap_type == 1 {
        cmap_len.saturating_mul(((cmap_depth as usize) + 7) / 8)
    } else {
        0
    };
    let data_start = 18usize.saturating_add(id_len).saturating_add(cmap_bytes);
    if data_start >= bytes.len() {
        return false;
    }
    // For uncompressed TGA, ensure payload is large enough to cover every pixel.
    if img_type <= 3 {
        let px_bytes = ((bpp as usize) + 7) / 8;
        let needed = (w as usize)
            .saturating_mul(h as usize)
            .saturating_mul(px_bytes);
        if data_start.saturating_add(needed) > bytes.len() {
            return false;
        }
    }
    true
}

/// Decodes a Truevision `.tga` image into a straight-alpha ARGB `ImageBuffer`.
pub fn decode_tga(bytes: &[u8]) -> Result<ImageBuffer, &'static str> {
    if !is_plausible_tga(bytes) {
        return Err("Invalid TGA header");
    }

    let id_len = bytes[0] as usize;
    let cmap_type = bytes[1];
    let img_type = bytes[2];
    let cmap_first = u16::from_le_bytes([bytes[3], bytes[4]]) as usize;
    let cmap_len = u16::from_le_bytes([bytes[5], bytes[6]]) as usize;
    let cmap_depth = bytes[7];
    let width = u16::from_le_bytes([bytes[12], bytes[13]]) as u32;
    let height = u16::from_le_bytes([bytes[14], bytes[15]]) as u32;
    let bpp = bytes[16];
    let desc = bytes[17];

    let top_origin = (desc & 0x20) != 0;
    let right_origin = (desc & 0x10) != 0;
    let has_alpha_bits = (desc & 0x0F) != 0;
    let is_rle = img_type >= 9;
    let is_indexed = img_type == 1 || img_type == 9;

    let mut pos = 18 + id_len;
    let mut palette: Vec<u32> = Vec::new();
    let mut palette_has_alpha = false;
    if cmap_type == 1 {
        let entry_bytes = ((cmap_depth as usize) + 7) / 8;
        let cmap_end = pos.saturating_add(cmap_len.saturating_mul(entry_bytes));
        if cmap_end > bytes.len() {
            return Err("Truncated TGA color map");
        }
        palette.reserve(cmap_len);
        for i in 0..cmap_len {
            let off = pos + i * entry_bytes;
            let (px, alpha_used) = decode_pixel(&bytes[off..off + entry_bytes], cmap_depth, has_alpha_bits);
            if alpha_used {
                palette_has_alpha = true;
            }
            palette.push(px);
        }
        pos = cmap_end;
    }

    let w = width as usize;
    let h = height as usize;
    let total = w * h;
    let px_bytes = ((bpp as usize) + 7) / 8;
    let mut raw_pixels = vec![0xFF00_0000u32; total];
    let mut any_nonzero_alpha = false;
    let mut any_translucent = palette_has_alpha;

    let read_one = |p: &mut usize| -> Result<u32, &'static str> {
        if *p + px_bytes > bytes.len() {
            return Err("Truncated TGA pixel data");
        }
        let slice = &bytes[*p..*p + px_bytes];
        *p += px_bytes;
        if is_indexed {
            let idx = (slice[0] as usize).saturating_sub(cmap_first);
            Ok(*palette.get(idx).unwrap_or(&0xFF00_0000))
        } else {
            let (px, _) = decode_pixel(slice, bpp, has_alpha_bits);
            Ok(px)
        }
    };

    if !is_rle {
        for dst in raw_pixels.iter_mut() {
            let px = read_one(&mut pos)?;
            let a = (px >> 24) & 0xFF;
            if a != 0 {
                any_nonzero_alpha = true;
            }
            if a < 255 {
                any_translucent = true;
            }
            *dst = px;
        }
    } else {
        let mut out_idx = 0usize;
        while out_idx < total {
            if pos >= bytes.len() {
                return Err("Truncated TGA RLE packet");
            }
            let hdr = bytes[pos];
            pos += 1;
            let run_len = ((hdr & 0x7F) as usize) + 1;
            if (hdr & 0x80) != 0 {
                // Run-length packet
                let px = read_one(&mut pos)?;
                let a = (px >> 24) & 0xFF;
                if a != 0 {
                    any_nonzero_alpha = true;
                }
                if a < 255 {
                    any_translucent = true;
                }
                let end = (out_idx + run_len).min(total);
                for dst in &mut raw_pixels[out_idx..end] {
                    *dst = px;
                }
                out_idx = end;
            } else {
                // Raw literal packet
                let end = (out_idx + run_len).min(total);
                for dst in &mut raw_pixels[out_idx..end] {
                    let px = read_one(&mut pos)?;
                    let a = (px >> 24) & 0xFF;
                    if a != 0 {
                        any_nonzero_alpha = true;
                    }
                    if a < 255 {
                        any_translucent = true;
                    }
                    *dst = px;
                }
                out_idx = end;
            }
        }
    }

    // If 32-bpp TGA stored 0 in every alpha byte and alpha_bits == 0, treat as opaque BGRX.
    let mut has_alpha = any_translucent;
    if bpp == 32 && !is_indexed && !has_alpha_bits && !any_nonzero_alpha {
        for px in raw_pixels.iter_mut() {
            *px |= 0xFF00_0000;
        }
        has_alpha = false;
    }

    // Reorder scanlines to standard top-down, left-to-right orientation.
    let pixels = if top_origin && !right_origin {
        raw_pixels
    } else {
        let mut ordered = vec![0xFF00_0000u32; total];
        for sy in 0..h {
            let dy = if top_origin { sy } else { h - 1 - sy };
            for sx in 0..w {
                let dx = if right_origin { w - 1 - sx } else { sx };
                ordered[dy * w + dx] = raw_pixels[sy * w + sx];
            }
        }
        ordered
    };

    Ok(ImageBuffer {
        width,
        height,
        orig_width: width,
        orig_height: height,
        format: ImageFormat::Tga,
        has_alpha,
        pixels,
    })
}
