//! # Pure `#![no_std]` GIF87a / GIF89a Decoder (`kernel/src/image/gif.rs`)
//!
//! Zero-dependency, pure-integer GIF decoder supporting:
//! - GIF87a and GIF89a containers (Global & Local Color Tables)
//! - Variable-width LZW decompression (`2..=12` bits, Clear/EOI codes, KwKwK, deferred Clear)
//! - Interlaced 4-pass and non-interlaced frames
//! - Graphic Control Extensions (`0x21 0xF9`): transparent index, per-frame delay, and all
//!   4 disposal methods (`None`, `Keep`, `RestoreBackground`, `RestorePrevious`)
//! - `NETSCAPE2.0` / `ANIMEXTS1.0` animation loop count
//! - Fast single-frame decode (`decode_gif`) AND full multi-frame compositing (`decode_gif_animated`).

use alloc::vec;
use alloc::vec::Vec;

use crate::image::{AnimatedImage, AnimationFrame, ImageBuffer, ImageFormat};

const MAX_GIF_DIM: u32 = 4096;
const MAX_ANIM_FRAMES: usize = 128;
const MAX_ANIM_BYTES: usize = 32 * 1024 * 1024;
const LZW_MAX_CODES: usize = 4096;

/// Returns `true` if `bytes` begins with `"GIF87a"` or `"GIF89a"`.
pub fn is_gif(bytes: &[u8]) -> bool {
    bytes.len() >= 13 && (&bytes[0..6] == b"GIF87a" || &bytes[0..6] == b"GIF89a")
}

#[inline]
fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
    let b = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

/// Decodes the first composited frame of a GIF87a/89a file as an `ImageBuffer`.
pub fn decode_gif(bytes: &[u8]) -> Result<ImageBuffer, &'static str> {
    let mut anim = decode_gif_internal(bytes, true)?;
    let frame = anim.frames.pop().ok_or("GIF contains no image frames")?;
    Ok(frame.image)
}

/// Decodes all composited frames (up to safety limits) of a static or animated GIF87a/89a file.
pub fn decode_gif_animated(bytes: &[u8]) -> Result<AnimatedImage, &'static str> {
    decode_gif_internal(bytes, false)
}

fn read_color_table(bytes: &[u8], pos: &mut usize, count: usize) -> Result<Vec<u32>, &'static str> {
    let byte_len = count.saturating_mul(3);
    let end = pos.saturating_add(byte_len);
    if end > bytes.len() {
        return Err("Truncated GIF color table");
    }
    let mut table = Vec::with_capacity(count);
    for i in 0..count {
        let o = *pos + i * 3;
        let r = bytes[o] as u32;
        let g = bytes[o + 1] as u32;
        let b = bytes[o + 2] as u32;
        table.push(0xFF00_0000 | (r << 16) | (g << 8) | b);
    }
    *pos = end;
    Ok(table)
}

fn skip_sub_blocks(bytes: &[u8], pos: &mut usize) {
    while *pos < bytes.len() {
        let sz = bytes[*pos] as usize;
        *pos += 1;
        if sz == 0 {
            break;
        }
        *pos = (*pos).saturating_add(sz).min(bytes.len());
    }
}

fn collect_sub_blocks(bytes: &[u8], pos: &mut usize, max_bytes: usize) -> Result<Vec<u8>, &'static str> {
    let mut out = Vec::new();
    while *pos < bytes.len() {
        let sz = bytes[*pos] as usize;
        *pos += 1;
        if sz == 0 {
            break;
        }
        let end = (*pos).saturating_add(sz).min(bytes.len());
        if out.len().saturating_add(end - *pos) > max_bytes {
            return Err("GIF LZW sub-block payload exceeds safety limit");
        }
        out.extend_from_slice(&bytes[*pos..end]);
        *pos = end;
    }
    Ok(out)
}

#[derive(Clone, Copy)]
struct GraphicControl {
    disposal: u8,
    has_transparency: bool,
    transparent_index: u8,
    delay_ms: u32,
}

impl Default for GraphicControl {
    fn default() -> Self {
        Self {
            disposal: 0,
            has_transparency: false,
            transparent_index: 0,
            delay_ms: 0,
        }
    }
}

fn decode_gif_internal(bytes: &[u8], first_frame_only: bool) -> Result<AnimatedImage, &'static str> {
    if !is_gif(bytes) {
        return Err("Invalid GIF signature");
    }

    let canvas_w = read_u16_le(bytes, 6).ok_or("Truncated GIF screen descriptor")? as u32;
    let canvas_h = read_u16_le(bytes, 8).ok_or("Truncated GIF screen descriptor")? as u32;
    if canvas_w == 0 || canvas_h == 0 || canvas_w > MAX_GIF_DIM || canvas_h > MAX_GIF_DIM {
        return Err("GIF dimensions out of supported range");
    }

    let packed = bytes[10];
    let has_gct = (packed & 0x80) != 0;
    let gct_count = 1usize << ((packed & 0x07) + 1);
    let mut pos = 13usize;

    let gct = if has_gct {
        read_color_table(bytes, &mut pos, gct_count)?
    } else {
        Vec::new()
    };

    let cw = canvas_w as usize;
    let ch = canvas_h as usize;
    let frame_bytes = cw.saturating_mul(ch).saturating_mul(4);
    let mut canvas = vec![0x0000_0000u32; cw * ch];
    let mut frames: Vec<AnimationFrame> = Vec::new();
    let mut loop_count: u16 = 0; // 0 = infinite
    let mut gce = GraphicControl::default();

    // Heap-allocated LZW working tables reused across frames to keep kernel stack usage tiny.
    let mut lzw_prefix = vec![0u16; LZW_MAX_CODES];
    let mut lzw_suffix = vec![0u8; LZW_MAX_CODES];
    let mut lzw_stack = vec![0u8; LZW_MAX_CODES];

    while pos < bytes.len() {
        let block = bytes[pos];
        pos += 1;

        match block {
            0x3B => break, // GIF Trailer
            0x21 => {
                // Extension block
                if pos >= bytes.len() {
                    break;
                }
                let label = bytes[pos];
                pos += 1;
                match label {
                    0xF9 => {
                        // Graphic Control Extension
                        let sub = collect_sub_blocks(bytes, &mut pos, 64)?;
                        if sub.len() >= 4 {
                            let flags = sub[0];
                            let delay_cs = u16::from_le_bytes([sub[1], sub[2]]) as u32;
                            gce = GraphicControl {
                                disposal: (flags >> 2) & 0x07,
                                has_transparency: (flags & 0x01) != 0,
                                transparent_index: sub[3],
                                delay_ms: delay_cs * 10,
                            };
                        }
                    }
                    0xFF => {
                        // Application Extension (check for NETSCAPE2.0 / ANIMEXTS1.0 loop count)
                        if pos < bytes.len() {
                            let app_len = bytes[pos] as usize;
                            pos += 1;
                            let app_end = pos.saturating_add(app_len).min(bytes.len());
                            let app_id = &bytes[pos..app_end];
                            pos = app_end;
                            let is_netscape = app_id == b"NETSCAPE2.0" || app_id == b"ANIMEXTS1.0";
                            let sub = collect_sub_blocks(bytes, &mut pos, 256)?;
                            if is_netscape && sub.len() >= 3 && sub[0] == 1 {
                                loop_count = u16::from_le_bytes([sub[1], sub[2]]);
                            }
                        }
                    }
                    _ => skip_sub_blocks(bytes, &mut pos),
                }
            }
            0x2C => {
                // Image Descriptor
                if pos + 9 > bytes.len() {
                    return Err("Truncated GIF image descriptor");
                }
                let left = read_u16_le(bytes, pos).unwrap_or(0) as usize;
                let top = read_u16_le(bytes, pos + 2).unwrap_or(0) as usize;
                let sub_w = read_u16_le(bytes, pos + 4).unwrap_or(0) as usize;
                let sub_h = read_u16_le(bytes, pos + 6).unwrap_or(0) as usize;
                let img_packed = bytes[pos + 8];
                pos += 9;

                let has_lct = (img_packed & 0x80) != 0;
                let interlaced = (img_packed & 0x40) != 0;
                let lct_count = 1usize << ((img_packed & 0x07) + 1);
                let lct = if has_lct {
                    Some(read_color_table(bytes, &mut pos, lct_count)?)
                } else {
                    None
                };
                let palette: &[u32] = match lct.as_deref() {
                    Some(t) => t,
                    None => &gct,
                };

                if pos >= bytes.len() {
                    return Err("Truncated GIF LZW code size");
                }
                let min_code_size = bytes[pos];
                pos += 1;
                if min_code_size < 1 || min_code_size > 11 {
                    return Err("Invalid GIF LZW minimum code size");
                }

                let compressed = collect_sub_blocks(bytes, &mut pos, 16 * 1024 * 1024)?;
                let pixel_count = sub_w.saturating_mul(sub_h);
                let indices = decode_lzw(
                    &compressed,
                    min_code_size,
                    pixel_count,
                    &mut lzw_prefix,
                    &mut lzw_suffix,
                    &mut lzw_stack,
                )?;

                // Snapshot previous canvas if disposal == 3 (RestorePrevious).
                let saved_prev = if !first_frame_only && gce.disposal == 3 {
                    Some(canvas.clone())
                } else {
                    None
                };

                // Composite decoded sub-frame onto logical screen canvas.
                for src_row in 0..sub_h {
                    let frame_y = if interlaced {
                        interlaced_row(src_row, sub_h)
                    } else {
                        src_row
                    };
                    let dy = top + frame_y;
                    if dy >= ch {
                        continue;
                    }
                    let src_off = src_row * sub_w;
                    let dst_off = dy * cw;
                    for sx in 0..sub_w {
                        let dx = left + sx;
                        if dx >= cw {
                            break;
                        }
                        let idx = *indices.get(src_off + sx).unwrap_or(&0);
                        if gce.has_transparency && idx == gce.transparent_index {
                            continue;
                        }
                        if let Some(&color) = palette.get(idx as usize) {
                            canvas[dst_off + dx] = color;
                        }
                    }
                }

                let has_alpha = canvas.iter().any(|&px| (px >> 24) < 0xFF);
                let frame_img = ImageBuffer {
                    width: canvas_w,
                    height: canvas_h,
                    orig_width: canvas_w,
                    orig_height: canvas_h,
                    format: ImageFormat::Gif,
                    has_alpha,
                    pixels: canvas.clone(),
                };
                frames.push(AnimationFrame {
                    image: frame_img,
                    delay_ms: gce.delay_ms,
                });

                if first_frame_only {
                    break;
                }
                if frames.len() >= MAX_ANIM_FRAMES
                    || frames.len().saturating_mul(frame_bytes) >= MAX_ANIM_BYTES
                {
                    break;
                }

                // Apply post-frame disposal method to canvas for subsequent frames.
                match gce.disposal {
                    2 => {
                        // Restore sub-rectangle to transparent background.
                        let y_end = (top + sub_h).min(ch);
                        let x_end = (left + sub_w).min(cw);
                        for y in top.min(ch)..y_end {
                            let row = &mut canvas[y * cw..(y + 1) * cw];
                            for x in left.min(cw)..x_end {
                                row[x] = 0x0000_0000;
                            }
                        }
                    }
                    3 => {
                        if let Some(prev) = saved_prev {
                            canvas = prev;
                        }
                    }
                    _ => {} // 0 (unspecified) / 1 (do not dispose) -> keep canvas
                }

                // Graphic Control Extension applies strictly to the immediately following image.
                gce = GraphicControl::default();
            }
            0x00 => {
                // Stray block terminator padding occasionally seen in malformed GIFs.
            }
            _ => {
                // Unknown top-level marker; stop gracefully if we already decoded at least one frame.
                if !frames.is_empty() {
                    break;
                }
                return Err("Unexpected GIF block introducer");
            }
        }
    }

    if frames.is_empty() {
        return Err("GIF contains no decodable frames");
    }

    Ok(AnimatedImage {
        width: canvas_w,
        height: canvas_h,
        format: ImageFormat::Gif,
        loop_count,
        frames,
    })
}

/// Maps sequential decoded scanline index `row` into its physical Y coordinate for 4-pass GIF interlacing.
fn interlaced_row(row: usize, height: usize) -> usize {
    const PASS_START: [usize; 4] = [0, 4, 2, 1];
    const PASS_STEP: [usize; 4] = [8, 8, 4, 2];

    let mut rem = row;
    for pass in 0..4 {
        let start = PASS_START[pass];
        let step = PASS_STEP[pass];
        let count = if height > start {
            (height - start + step - 1) / step
        } else {
            0
        };
        if rem < count {
            return start + rem * step;
        }
        rem -= count;
    }
    row.min(height.saturating_sub(1))
}

/// Variable-width LSB-first GIF LZW decompressor (`2..=12` bit codes).
fn decode_lzw(
    data: &[u8],
    min_code_size: u8,
    expected_pixels: usize,
    prefix: &mut [u16],
    suffix: &mut [u8],
    stack: &mut [u8],
) -> Result<Vec<u8>, &'static str> {
    let clear_code = 1u16 << min_code_size;
    let eoi_code = clear_code + 1;

    for i in 0..clear_code as usize {
        prefix[i] = 0;
        suffix[i] = i as u8;
    }

    let mut code_size = (min_code_size as u32) + 1;
    let mut next_code = eoi_code + 1;
    let mut prev_code: Option<u16> = None;
    let mut first_char: u8 = 0;

    let mut out = Vec::with_capacity(expected_pixels);
    let mut byte_pos = 0usize;
    let mut bit_buf: u32 = 0;
    let mut bit_cnt: u32 = 0;

    while out.len() < expected_pixels {
        while bit_cnt < code_size && byte_pos < data.len() {
            bit_buf |= (data[byte_pos] as u32) << bit_cnt;
            bit_cnt += 8;
            byte_pos += 1;
        }
        if bit_cnt < code_size {
            break;
        }
        let code = (bit_buf & ((1u32 << code_size) - 1)) as u16;
        bit_buf >>= code_size;
        bit_cnt -= code_size;

        if code == clear_code {
            code_size = (min_code_size as u32) + 1;
            next_code = eoi_code + 1;
            prev_code = None;
            continue;
        }
        if code == eoi_code {
            break;
        }

        if prev_code.is_none() {
            if code >= clear_code {
                // Tolerate malformed initial code by ignoring until a valid literal or clear arrives.
                continue;
            }
            let ch = suffix[code as usize];
            out.push(ch);
            prev_code = Some(code);
            first_char = ch;
            continue;
        }

        let Some(prev) = prev_code else {
            continue;
        };
        let mut cur_code = code;
        let mut sp = 0usize;

        if cur_code >= next_code {
            if cur_code > next_code {
                return Err("Corrupt GIF LZW code stream");
            }
            // KwKwK special case: `string(prev) + first_char`.
            if sp < stack.len() {
                stack[sp] = first_char;
                sp += 1;
            }
            cur_code = prev;
        }

        while cur_code >= clear_code {
            if sp >= stack.len() {
                return Err("GIF LZW dictionary cycle overflow");
            }
            stack[sp] = suffix[cur_code as usize];
            sp += 1;
            cur_code = prefix[cur_code as usize];
        }

        first_char = suffix[cur_code as usize];
        if sp < stack.len() {
            stack[sp] = first_char;
            sp += 1;
        }

        while sp > 0 && out.len() < expected_pixels {
            sp -= 1;
            out.push(stack[sp]);
        }

        if (next_code as usize) < LZW_MAX_CODES {
            prefix[next_code as usize] = prev;
            suffix[next_code as usize] = first_char;
            next_code += 1;
            if next_code == (1u16 << code_size) && code_size < 12 {
                code_size += 1;
            }
        }

        prev_code = Some(code);
    }

    // Pad gracefully if a real-world GIF ends a few pixels early.
    if out.len() < expected_pixels {
        out.resize(expected_pixels, 0);
    }
    Ok(out)
}
