//! # Pure `#![no_std]` Windows ICO / CUR Container Decoder (`kernel/src/ui/image/ico.rs`)
//!
//! Parses standard `.ico` icon directories, selects the highest-resolution / highest-color
//! image entry, and decodes either embedded PNG payloads (Vista+ 256x256 icons) or classic
//! Windows DIB + 1-bpp AND-mask entries via `bmp::decode_dib`.

use crate::ui::image::{bmp, png, ImageBuffer, ImageFormat};

const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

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

/// Returns `true` if `bytes` begins with a valid Windows ICO (`type=1`) or CUR (`type=2`) header.
pub fn is_ico(bytes: &[u8]) -> bool {
    if bytes.len() < 22 {
        return false;
    }
    let reserved = u16::from_le_bytes([bytes[0], bytes[1]]);
    let img_type = u16::from_le_bytes([bytes[2], bytes[3]]);
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    reserved == 0
        && (img_type == 1 || img_type == 2)
        && count >= 1
        && count <= 64
        && bytes.len() >= 6 + count * 16
}

/// Decodes the highest-quality entry inside a Windows `.ico` / `.cur` file.
pub fn decode_ico(bytes: &[u8]) -> Result<ImageBuffer, &'static str> {
    if !is_ico(bytes) {
        return Err("Invalid ICO header");
    }
    let count = read_u16_le(bytes, 4).ok_or("Truncated ICO header")? as usize;

    let mut best_score: u64 = 0;
    let mut best_slice: Option<&[u8]> = None;

    for i in 0..count {
        let dir = 6 + i * 16;
        let w = if bytes[dir] == 0 { 256u64 } else { bytes[dir] as u64 };
        let h = if bytes[dir + 1] == 0 { 256u64 } else { bytes[dir + 1] as u64 };
        let bpp = read_u16_le(bytes, dir + 6).unwrap_or(0) as u64;
        let size = read_u32_le(bytes, dir + 8).unwrap_or(0) as usize;
        let offset = read_u32_le(bytes, dir + 12).unwrap_or(0) as usize;

        if size == 0 || offset < 6 + count * 16 || offset.saturating_add(size) > bytes.len() {
            continue;
        }
        let payload = &bytes[offset..offset + size];
        let is_png = payload.len() >= 8 && payload[0..8] == PNG_SIG;
        let effective_bpp = if bpp == 0 { 32 } else { bpp };
        // Prefer highest pixel area, then highest bpp, then PNG payloads.
        let score = (w * h) * 1024 + effective_bpp * 4 + if is_png { 2 } else { 0 };
        if score >= best_score {
            best_score = score;
            best_slice = Some(payload);
        }
    }

    let payload = best_slice.ok_or("ICO contains no valid image entries")?;
    if payload.len() >= 8 && payload[0..8] == PNG_SIG {
        let mut img = png::decode_png(payload)?;
        img.format = ImageFormat::Ico;
        Ok(img)
    } else {
        bmp::decode_dib(payload, None, true, ImageFormat::Ico)
    }
}
