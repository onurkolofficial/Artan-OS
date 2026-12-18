//! # Pure `#![no_std]` Netpbm (PBM / PGM / PPM) Decoder (`kernel/src/ui/image/pnm.rs`)
//!
//! Supports all six standard Netpbm variants:
//! - `P1` (ASCII 1-bit PBM) & `P4` (Raw binary 1-bit PBM)
//! - `P2` (ASCII Grayscale PGM) & `P5` (Raw 8/16-bit Grayscale PGM)
//! - `P3` (ASCII RGB PPM) & `P6` (Raw 8/16-bit RGB PPM)

use alloc::vec;

use crate::ui::image::{ImageBuffer, ImageFormat};

const MAX_PNM_DIM: u32 = 4096;

/// Returns `true` if `bytes` begins with a Netpbm magic tag (`P1`..`P6`).
pub fn is_pnm(bytes: &[u8]) -> bool {
    bytes.len() >= 3
        && bytes[0] == b'P'
        && matches!(bytes[1], b'1'..=b'6')
        && matches!(bytes[2], b' ' | b'\t' | b'\r' | b'\n' | b'#')
}

struct PnmScanner<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> PnmScanner<'a> {
    fn skip_ws_and_comments(&mut self) {
        while self.pos < self.data.len() {
            let b = self.data[self.pos];
            if b == b'#' {
                while self.pos < self.data.len() && self.data[self.pos] != b'\n' {
                    self.pos += 1;
                }
            } else if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn next_u32(&mut self) -> Result<u32, &'static str> {
        self.skip_ws_and_comments();
        let start = self.pos;
        let mut val = 0u32;
        while self.pos < self.data.len() && self.data[self.pos].is_ascii_digit() {
            val = val
                .checked_mul(10)
                .and_then(|v| v.checked_add((self.data[self.pos] - b'0') as u32))
                .ok_or("PNM integer overflow")?;
            self.pos += 1;
        }
        if self.pos == start {
            return Err("Expected integer token in PNM header");
        }
        Ok(val)
    }

    /// Consumes the single whitespace delimiter separating a binary PNM header from pixel bytes.
    fn skip_single_ws(&mut self) -> Result<(), &'static str> {
        if self.pos < self.data.len() && self.data[self.pos] == b'#' {
            while self.pos < self.data.len() && self.data[self.pos] != b'\n' {
                self.pos += 1;
            }
        }
        if self.pos < self.data.len() && matches!(self.data[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            // Handle CRLF cleanly for text-generated files.
            if self.data[self.pos] == b'\r' && self.data.get(self.pos + 1) == Some(&b'\n') {
                self.pos += 2;
            } else {
                self.pos += 1;
            }
            Ok(())
        } else {
            Err("Missing whitespace after PNM header")
        }
    }
}

#[inline]
fn scale_sample(v: u32, maxval: u32) -> u32 {
    if maxval == 255 {
        v.min(255)
    } else if maxval == 0 {
        0
    } else {
        ((v.min(maxval) * 255 + (maxval >> 1)) / maxval).min(255)
    }
}

/// Decodes a `P1`..`P6` Netpbm image into an opaque `ImageBuffer`.
pub fn decode_pnm(bytes: &[u8]) -> Result<ImageBuffer, &'static str> {
    if !is_pnm(bytes) {
        return Err("Invalid PNM signature");
    }
    let kind = bytes[1];
    let mut sc = PnmScanner { data: bytes, pos: 2 };
    let width = sc.next_u32()?;
    let height = sc.next_u32()?;
    if width == 0 || height == 0 || width > MAX_PNM_DIM || height > MAX_PNM_DIM {
        return Err("PNM dimensions out of supported range");
    }

    let maxval = if matches!(kind, b'2' | b'3' | b'5' | b'6') {
        let mv = sc.next_u32()?;
        if mv == 0 || mv > 65535 {
            return Err("Invalid PNM maxval");
        }
        mv
    } else {
        1
    };

    let w = width as usize;
    let h = height as usize;
    let mut pixels = vec![0xFF00_0000u32; w * h];

    match kind {
        b'1' => {
            // ASCII PBM (1 = black, 0 = white)
            for dst in pixels.iter_mut() {
                sc.skip_ws_and_comments();
                if sc.pos >= bytes.len() {
                    return Err("Truncated P1 PBM data");
                }
                let bit = bytes[sc.pos];
                sc.pos += 1;
                *dst = if bit == b'1' { 0xFF00_0000 } else { 0xFFFF_FFFF };
            }
        }
        b'2' => {
            // ASCII PGM
            for dst in pixels.iter_mut() {
                let g = scale_sample(sc.next_u32()?, maxval);
                *dst = 0xFF00_0000 | (g << 16) | (g << 8) | g;
            }
        }
        b'3' => {
            // ASCII PPM
            for dst in pixels.iter_mut() {
                let r = scale_sample(sc.next_u32()?, maxval);
                let g = scale_sample(sc.next_u32()?, maxval);
                let b = scale_sample(sc.next_u32()?, maxval);
                *dst = 0xFF00_0000 | (r << 16) | (g << 8) | b;
            }
        }
        b'4' => {
            // Raw binary PBM (row-packed bits, MSB first, 1 = black)
            sc.skip_single_ws()?;
            let row_bytes = (w + 7) / 8;
            let raw = bytes.get(sc.pos..sc.pos + row_bytes * h).ok_or("Truncated P4 PBM data")?;
            for y in 0..h {
                let row = &raw[y * row_bytes..(y + 1) * row_bytes];
                for x in 0..w {
                    let is_black = ((row[x >> 3] >> (7 - (x & 7))) & 1) != 0;
                    pixels[y * w + x] = if is_black { 0xFF00_0000 } else { 0xFFFF_FFFF };
                }
            }
        }
        b'5' => {
            // Raw binary PGM
            sc.skip_single_ws()?;
            let bpc = if maxval > 255 { 2usize } else { 1usize };
            let raw = bytes.get(sc.pos..sc.pos + w * h * bpc).ok_or("Truncated P5 PGM data")?;
            for i in 0..w * h {
                let v = if bpc == 1 {
                    raw[i] as u32
                } else {
                    u16::from_be_bytes([raw[i * 2], raw[i * 2 + 1]]) as u32
                };
                let g = scale_sample(v, maxval);
                pixels[i] = 0xFF00_0000 | (g << 16) | (g << 8) | g;
            }
        }
        b'6' => {
            // Raw binary PPM
            sc.skip_single_ws()?;
            let bpc = if maxval > 255 { 2usize } else { 1usize };
            let raw = bytes.get(sc.pos..sc.pos + w * h * 3 * bpc).ok_or("Truncated P6 PPM data")?;
            for i in 0..w * h {
                let o = i * 3 * bpc;
                let (r, g, b) = if bpc == 1 {
                    (raw[o] as u32, raw[o + 1] as u32, raw[o + 2] as u32)
                } else {
                    (
                        u16::from_be_bytes([raw[o], raw[o + 1]]) as u32,
                        u16::from_be_bytes([raw[o + 2], raw[o + 3]]) as u32,
                        u16::from_be_bytes([raw[o + 4], raw[o + 5]]) as u32,
                    )
                };
                let rr = scale_sample(r, maxval);
                let gg = scale_sample(g, maxval);
                let bb = scale_sample(b, maxval);
                pixels[i] = 0xFF00_0000 | (rr << 16) | (gg << 8) | bb;
            }
        }
        _ => return Err("Unsupported PNM variant"),
    }

    Ok(ImageBuffer {
        width,
        height,
        orig_width: width,
        orig_height: height,
        format: ImageFormat::Pnm,
        has_alpha: false,
        pixels,
    })
}
