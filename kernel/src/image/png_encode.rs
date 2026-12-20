//! # Zero-Dependency Pure-Rust PNG Encoder (`kernel/src/image/png_encode.rs`)
//!
//! Phase 17D native `#![no_std]` PNG encoder for Artan OS Screenshots:
//! encodes RGB24 scanlines captured from the compositor's `scene_cache` into
//! standards-compliant PNG files (`\x89PNG\r\n\x1a\n`, `IHDR`, Zlib stored
//! DEFLATE `IDAT` with Adler-32 + IEEE CRC32, and `IEND`).
//!
//! Produces files readable by Artan OS's own `png.rs` decoder as well as
//! Windows, Linux, macOS, and web browsers — with zero external crates.

use alloc::vec::Vec;
use artan_shared::PixelFormat;

/// Computes standard IEEE 802.3 CRC-32 over `chunk_type` + `data`.
fn crc32(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in chunk_type.iter().chain(data.iter()) {
        crc ^= b as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Appends one PNG chunk (`length + type + data + crc32`) to `out`.
fn push_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let c = crc32(chunk_type, data);
    out.extend_from_slice(&c.to_be_bytes());
}

/// Encodes a sub-rectangle `(rx, ry, rw, rh)` from a packed `u32` framebuffer (`stride` pixels/row)
/// into a valid 24-bit RGB PNG byte vector.
pub fn encode_framebuffer_png(
    pixels: &[u32],
    stride: usize,
    fmt: PixelFormat,
    rx: usize,
    ry: usize,
    rw: usize,
    rh: usize,
) -> Option<Vec<u8>> {
    if rw == 0 || rh == 0 || stride == 0 {
        return None;
    }
    let row_bytes = 1 + rw * 3; // filter byte (0 = None) + RGB24
    let raw_len = row_bytes.checked_mul(rh)?;

    // 1. Build raw filtered scanlines & streaming Adler-32 checksum.
    let mut raw = Vec::with_capacity(raw_len);
    let is_bgr = matches!(fmt, PixelFormat::Bgr | PixelFormat::Unknown);
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;

    for y in 0..rh {
        let src_row = (ry + y).checked_mul(stride)?;
        if src_row + rx + rw > pixels.len() {
            return None;
        }
        raw.push(0u8); // PNG Filter Type 0 (None)
        s1 = (s1 + 0) % 65521;
        s2 = (s2 + s1) % 65521;

        for x in 0..rw {
            let px = pixels[src_row + rx + x];
            let (r, g, b) = if is_bgr {
                (((px >> 16) & 0xFF) as u8, ((px >> 8) & 0xFF) as u8, (px & 0xFF) as u8)
            } else {
                ((px & 0xFF) as u8, ((px >> 8) & 0xFF) as u8, ((px >> 16) & 0xFF) as u8)
            };
            raw.push(r);
            raw.push(g);
            raw.push(b);

            s1 += r as u32;
            if s1 >= 65521 {
                s1 -= 65521;
            }
            s2 += s1;
            if s2 >= 65521 {
                s2 -= 65521;
            }
            s1 += g as u32;
            if s1 >= 65521 {
                s1 -= 65521;
            }
            s2 += s1;
            if s2 >= 65521 {
                s2 -= 65521;
            }
            s1 += b as u32;
            if s1 >= 65521 {
                s1 -= 65521;
            }
            s2 += s1;
            if s2 >= 65521 {
                s2 -= 65521;
            }
        }
    }

    // 2. Wrap raw scanlines in valid Zlib stream (RFC 1950 + RFC 1951 stored DEFLATE blocks).
    let max_block = 65535usize;
    let block_count = (raw.len() + max_block - 1) / max_block;
    let mut zlib = Vec::with_capacity(2 + raw.len() + block_count * 5 + 4);
    zlib.push(0x78); // CMF: DEFLATE, 32K window
    zlib.push(0x01); // FLG: fastest / no dict (`0x7801 % 31 == 0`)

    let mut pos = 0usize;
    while pos < raw.len() {
        let len = (raw.len() - pos).min(max_block);
        let is_final = pos + len >= raw.len();
        zlib.push(if is_final { 0x01 } else { 0x00 }); // BFINAL + BTYPE=00 (stored)
        let len16 = len as u16;
        let nlen16 = !len16;
        zlib.extend_from_slice(&len16.to_le_bytes());
        zlib.extend_from_slice(&nlen16.to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + len]);
        pos += len;
    }
    let adler = (s2 << 16) | s1;
    zlib.extend_from_slice(&adler.to_be_bytes());

    // 3. Emit complete PNG container (`Signature` + `IHDR` + `IDAT` + `IEND`).
    let mut out = Vec::with_capacity(8 + 25 + 12 + zlib.len() + 12);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&(rw as u32).to_be_bytes());
    ihdr[4..8].copy_from_slice(&(rh as u32).to_be_bytes());
    ihdr[8] = 8; // 8 bits per channel
    ihdr[9] = 2; // Color type 2 = Truecolor RGB
    ihdr[10] = 0; // Compression = DEFLATE
    ihdr[11] = 0; // Filter = standard
    ihdr[12] = 0; // Interlace = none
    push_chunk(&mut out, b"IHDR", &ihdr);
    push_chunk(&mut out, b"IDAT", &zlib);
    push_chunk(&mut out, b"IEND", &[]);
    Some(out)
}
