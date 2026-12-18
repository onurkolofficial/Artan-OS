//! # Pure `#![no_std]` WebP Container Decoder (`kernel/src/ui/image/webp/mod.rs`)
//!
//! Zero-dependency, pure-integer RIFF/WebP decoder supporting:
//! - **Simple Lossless (`VP8L`)** — full RFC 9649 decoder (`vp8l.rs`)
//! - **Simple Lossy (`VP8 `)** — full RFC 6386 VP8 keyframe decoder (`vp8.rs`)
//! - **Extended WebP (`VP8X`)**:
//!   - `ALPH` alpha channel chunks (raw method `0` AND VP8L-compressed method `1`,
//!     plus all 4 scanline filters: `None`, `Horizontal`, `Vertical`, `Gradient`)
//!   - `ANIM` + `ANMF` animated WebP frame compositing (alpha blending, background disposal,
//!     per-frame durations, and loop count).

mod vp8;
mod vp8_tables;
mod vp8l;

use alloc::vec;
use alloc::vec::Vec;

use crate::ui::image::{AnimatedImage, AnimationFrame, ImageBuffer, ImageFormat};

const MAX_WEBP_DIM: u32 = 4096;
const MAX_ANIM_FRAMES: usize = 128;
const MAX_ANIM_BYTES: usize = 32 * 1024 * 1024;

/// Returns `true` if `bytes` starts with `"RIFF" <size> "WEBP"`.
pub fn is_webp(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

#[inline]
fn read_u16_le(d: &[u8], off: usize) -> Option<u16> {
    let b = d.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

#[inline]
fn read_u24_le(d: &[u8], off: usize) -> Option<u32> {
    let b = d.get(off..off + 3)?;
    Some((b[0] as u32) | ((b[1] as u32) << 8) | ((b[2] as u32) << 16))
}

#[inline]
fn read_u32_le(d: &[u8], off: usize) -> Option<u32> {
    let b = d.get(off..off + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Decodes the first (or still) frame of a `.webp` image into an `ImageBuffer`.
pub fn decode_webp(bytes: &[u8]) -> Result<ImageBuffer, &'static str> {
    let mut anim = decode_webp_internal(bytes, true)?;
    let frame = anim.frames.pop().ok_or("WebP contains no image frame")?;
    Ok(frame.image)
}

/// Decodes a static or animated `.webp` image into all composited `AnimationFrame`s.
pub fn decode_webp_animated(bytes: &[u8]) -> Result<AnimatedImage, &'static str> {
    decode_webp_internal(bytes, false)
}

/// Decodes an `ALPH` chunk payload into `width * height` 8-bit alpha values.
fn decode_alph_chunk(data: &[u8], width: u32, height: u32) -> Result<Vec<u8>, &'static str> {
    if data.is_empty() {
        return Err("Empty WebP ALPH chunk");
    }
    let header = data[0];
    let compression = header & 0x03;
    let filter = (header >> 2) & 0x03;
    let payload = &data[1..];
    let w = width as usize;
    let h = height as usize;
    let total = w.saturating_mul(h);

    let mut alpha = match compression {
        0 => {
            if payload.len() < total {
                return Err("Truncated raw WebP ALPH payload");
            }
            payload[..total].to_vec()
        }
        1 => {
            // Lossless VP8L-compressed alpha: alpha values live in the GREEN channel!
            let argb = vp8l::decode_vp8l_raw_stream(payload, width, height)?;
            let mut out = Vec::with_capacity(total);
            for px in argb {
                out.push(((px >> 8) & 0xFF) as u8);
            }
            out
        }
        _ => return Err("Unsupported WebP ALPH compression method"),
    };

    // Undo optional scanline filtering (RFC 9649 Section 2.7.2).
    match filter {
        0 => {}
        1 => {
            // Horizontal
            for y in 0..h {
                let row = y * w;
                if y > 0 {
                    alpha[row] = alpha[row].wrapping_add(alpha[(y - 1) * w]);
                }
                for x in 1..w {
                    alpha[row + x] = alpha[row + x].wrapping_add(alpha[row + x - 1]);
                }
            }
        }
        2 => {
            // Vertical
            for x in 1..w {
                alpha[x] = alpha[x].wrapping_add(alpha[x - 1]);
            }
            for y in 1..h {
                let row = y * w;
                let prev = (y - 1) * w;
                for x in 0..w {
                    alpha[row + x] = alpha[row + x].wrapping_add(alpha[prev + x]);
                }
            }
        }
        3 => {
            // Gradient
            for x in 1..w {
                alpha[x] = alpha[x].wrapping_add(alpha[x - 1]);
            }
            for y in 1..h {
                let row = y * w;
                let prev = (y - 1) * w;
                alpha[row] = alpha[row].wrapping_add(alpha[prev]);
                for x in 1..w {
                    let a = alpha[row + x - 1] as i32;
                    let b = alpha[prev + x] as i32;
                    let c = alpha[prev + x - 1] as i32;
                    let pred = (a + b - c).clamp(0, 255) as u8;
                    alpha[row + x] = alpha[row + x].wrapping_add(pred);
                }
            }
        }
        _ => {}
    }

    Ok(alpha)
}

/// Decodes a single bitstream sequence of chunks (`ALPH` + `VP8 ` or `VP8L`) into an `ImageBuffer`.
fn decode_subframe_chunks(chunks: &[u8]) -> Result<ImageBuffer, &'static str> {
    let mut pos = 0usize;
    let mut alph_data: Option<&[u8]> = None;

    while pos + 8 <= chunks.len() {
        let fourcc = &chunks[pos..pos + 4];
        let size = read_u32_le(chunks, pos + 4).unwrap_or(0) as usize;
        let data_start = pos + 8;
        let data_end = data_start.saturating_add(size).min(chunks.len());
        let payload = &chunks[data_start..data_end];
        pos = data_start.saturating_add(size + (size & 1));

        match fourcc {
            b"ALPH" => alph_data = Some(payload),
            b"VP8L" => return vp8l::decode_vp8l_chunk(payload),
            b"VP8 " => {
                let mut img = vp8::decode_vp8_chunk(payload)?;
                if let Some(a_chunk) = alph_data {
                    let alpha = decode_alph_chunk(a_chunk, img.width, img.height)?;
                    let mut has_alpha = false;
                    for (px, &a) in img.pixels.iter_mut().zip(alpha.iter()) {
                        if a < 255 {
                            has_alpha = true;
                        }
                        *px = ((a as u32) << 24) | (*px & 0x00FF_FFFF);
                    }
                    img.has_alpha = has_alpha;
                }
                return Ok(img);
            }
            _ => {}
        }
    }

    Err("WebP frame contains neither VP8 nor VP8L bitstream")
}

/// Straight-alpha Porter-Duff Source-Over compositing (`src` over `dst`) in pure integer arithmetic.
#[inline]
fn blend_over(dst: u32, src: u32) -> u32 {
    let sa = (src >> 24) & 0xFF;
    if sa == 255 {
        return src;
    }
    if sa == 0 {
        return dst;
    }
    let da = (dst >> 24) & 0xFF;
    let inv_sa = 255 - sa;
    let out_a = sa + ((da * inv_sa + 127) / 255);
    if out_a == 0 {
        return 0;
    }
    let blend_ch = |shift: u32| -> u32 {
        let sc = (src >> shift) & 0xFF;
        let dc = (dst >> shift) & 0xFF;
        let num = sc * sa * 255 + dc * da * inv_sa;
        let den = out_a * 255;
        ((num + (den >> 1)) / den).min(255)
    };
    (out_a << 24) | (blend_ch(16) << 16) | (blend_ch(8) << 8) | blend_ch(0)
}

fn decode_webp_internal(bytes: &[u8], first_frame_only: bool) -> Result<AnimatedImage, &'static str> {
    if !is_webp(bytes) {
        return Err("Invalid WebP RIFF signature");
    }

    let riff_size = read_u32_le(bytes, 4).unwrap_or(0) as usize;
    let end_limit = (8usize.saturating_add(riff_size)).min(bytes.len());

    let mut pos = 12usize;
    let mut canvas_w: u32 = 0;
    let mut canvas_h: u32 = 0;
    let mut is_animated = false;
    let mut bg_color: u32 = 0x0000_0000;
    let mut loop_count: u16 = 0;
    let mut alph_data: Option<&[u8]> = None;
    let mut anmf_chunks: Vec<&[u8]> = Vec::new();

    while pos + 8 <= end_limit {
        let fourcc = &bytes[pos..pos + 4];
        let size = read_u32_le(bytes, pos + 4).unwrap_or(0) as usize;
        let data_start = pos + 8;
        let data_end = data_start.saturating_add(size).min(end_limit);
        let payload = &bytes[data_start..data_end];
        pos = data_start.saturating_add(size + (size & 1));

        match fourcc {
            b"VP8X" => {
                if payload.len() < 10 {
                    return Err("Truncated WebP VP8X header");
                }
                let flags = payload[0];
                is_animated = (flags & 0x02) != 0;
                canvas_w = read_u24_le(payload, 4).unwrap_or(0) + 1;
                canvas_h = read_u24_le(payload, 7).unwrap_or(0) + 1;
                if canvas_w > MAX_WEBP_DIM || canvas_h > MAX_WEBP_DIM {
                    return Err("WebP VP8X canvas exceeds safety limit");
                }
            }
            b"ANIM" => {
                if payload.len() >= 6 {
                    // Background color stored as BGRA in WebP ANIM chunk.
                    let b = payload[0] as u32;
                    let g = payload[1] as u32;
                    let r = payload[2] as u32;
                    let a = payload[3] as u32;
                    bg_color = (a << 24) | (r << 16) | (g << 8) | b;
                    loop_count = read_u16_le(payload, 4).unwrap_or(0);
                }
            }
            b"ANMF" => {
                anmf_chunks.push(payload);
                if first_frame_only {
                    break;
                }
            }
            b"ALPH" => {
                alph_data = Some(payload);
            }
            b"VP8L" => {
                let img = vp8l::decode_vp8l_chunk(payload)?;
                let w = img.width;
                let h = img.height;
                return Ok(AnimatedImage {
                    width: w,
                    height: h,
                    format: ImageFormat::WebP,
                    loop_count: 0,
                    frames: vec![AnimationFrame {
                        image: img,
                        delay_ms: 0,
                    }],
                });
            }
            b"VP8 " => {
                let mut img = vp8::decode_vp8_chunk(payload)?;
                if let Some(a_chunk) = alph_data {
                    let alpha = decode_alph_chunk(a_chunk, img.width, img.height)?;
                    let mut has_alpha = false;
                    for (px, &a) in img.pixels.iter_mut().zip(alpha.iter()) {
                        if a < 255 {
                            has_alpha = true;
                        }
                        *px = ((a as u32) << 24) | (*px & 0x00FF_FFFF);
                    }
                    img.has_alpha = has_alpha;
                }
                let w = img.width;
                let h = img.height;
                return Ok(AnimatedImage {
                    width: w,
                    height: h,
                    format: ImageFormat::WebP,
                    loop_count: 0,
                    frames: vec![AnimationFrame {
                        image: img,
                        delay_ms: 0,
                    }],
                });
            }
            _ => {} // Ignore ICCP, EXIF, XMP, and unknown chunks
        }
    }

    // Animated WebP (`VP8X` + `ANIM` + `ANMF` chunks)
    if is_animated || !anmf_chunks.is_empty() {
        if anmf_chunks.is_empty() || canvas_w == 0 || canvas_h == 0 {
            return Err("Animated WebP has no valid ANMF frames");
        }
        let cw = canvas_w as usize;
        let ch = canvas_h as usize;
        let frame_bytes = cw.saturating_mul(ch).saturating_mul(4);
        let mut canvas = vec![bg_color; cw * ch];
        let mut frames = Vec::new();

        for anmf in anmf_chunks {
            if anmf.len() < 16 {
                continue;
            }
            let fx = (read_u24_le(anmf, 0).unwrap_or(0) * 2) as usize;
            let fy = (read_u24_le(anmf, 3).unwrap_or(0) * 2) as usize;
            let fw = (read_u24_le(anmf, 6).unwrap_or(0) + 1) as usize;
            let fh = (read_u24_le(anmf, 9).unwrap_or(0) + 1) as usize;
            let delay_ms = read_u24_le(anmf, 12).unwrap_or(0);
            let flags = anmf[15];
            let dispose_bg = (flags & 0x01) != 0;
            let no_blend = (flags & 0x02) != 0;

            let sub = decode_subframe_chunks(&anmf[16..])?;
            let sw = sub.width as usize;
            let sh = sub.height as usize;

            for sy in 0..sh.min(fh) {
                let dy = fy + sy;
                if dy >= ch {
                    break;
                }
                for sx in 0..sw.min(fw) {
                    let dx = fx + sx;
                    if dx >= cw {
                        break;
                    }
                    let src = sub.pixels[sy * sw + sx];
                    let dst_idx = dy * cw + dx;
                    canvas[dst_idx] = if no_blend {
                        src
                    } else {
                        blend_over(canvas[dst_idx], src)
                    };
                }
            }

            let has_alpha = canvas.iter().any(|&px| (px >> 24) < 0xFF);
            frames.push(AnimationFrame {
                image: ImageBuffer {
                    width: canvas_w,
                    height: canvas_h,
                    orig_width: canvas_w,
                    orig_height: canvas_h,
                    format: ImageFormat::WebP,
                    has_alpha,
                    pixels: canvas.clone(),
                },
                delay_ms,
            });

            if first_frame_only
                || frames.len() >= MAX_ANIM_FRAMES
                || frames.len().saturating_mul(frame_bytes) >= MAX_ANIM_BYTES
            {
                break;
            }

            if dispose_bg {
                for sy in 0..fh {
                    let dy = fy + sy;
                    if dy >= ch {
                        break;
                    }
                    for sx in 0..fw {
                        let dx = fx + sx;
                        if dx >= cw {
                            break;
                        }
                        canvas[dy * cw + dx] = bg_color;
                    }
                }
            }
        }

        if frames.is_empty() {
            return Err("Animated WebP produced no decodable frames");
        }
        return Ok(AnimatedImage {
            width: canvas_w,
            height: canvas_h,
            format: ImageFormat::WebP,
            loop_count,
            frames,
        });
    }

    Err("Unsupported or empty WebP container")
}
