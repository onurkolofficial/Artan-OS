//! # Pure `#![no_std]` PNG + Zlib/DEFLATE Decoder (`kernel/src/ui/image/png.rs`)
//!
//! Implements from scratch:
//! 1. **RFC 1950 Zlib** container verification.
//! 2. **RFC 1951 DEFLATE** bitstream decompression (uncompressed stored blocks,
//!    fixed canonical Huffman blocks, and dynamic canonical Huffman blocks with
//!    9-bit fast lookup acceleration + LZ77 sliding window back-references).
//! 3. **PNG Chunk & Scanline Reconstruction:** `IHDR`, `PLTE`, `tRNS`, multi-chunk
//!    `IDAT`, `IEND`, all 5 row filters (`None`, `Sub`, `Up`, `Average`, `Paeth`),
//!    and color types `0` (Gray), `2` (RGB), `3` (Indexed), `4` (Gray+Alpha), `6` (RGBA).

use alloc::vec;
use alloc::vec::Vec;

use crate::ui::image::{ImageBuffer, ImageFormat};

const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const MAX_PNG_DIM: u32 = 4096;
const MAX_DEFLATE_OUT: usize = 32 * 1024 * 1024;

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// LSB-first bit reader for RFC 1951 DEFLATE streams.
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u64,
    bit_cnt: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bit_buf: 0,
            bit_cnt: 0,
        }
    }

    #[inline]
    fn refill(&mut self) {
        while self.bit_cnt <= 56 && self.pos < self.data.len() {
            self.bit_buf |= (self.data[self.pos] as u64) << self.bit_cnt;
            self.pos += 1;
            self.bit_cnt += 8;
        }
    }

    #[inline]
    fn read_bits(&mut self, n: u8) -> Result<u32, &'static str> {
        if n == 0 {
            return Ok(0);
        }
        if self.bit_cnt < n {
            self.refill();
            if self.bit_cnt < n {
                return Err("PNG DEFLATE: Unexpected end of bitstream");
            }
        }
        let val = (self.bit_buf & ((1u64 << n) - 1)) as u32;
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Ok(val)
    }

    fn align_byte(&mut self) {
        let drop_bits = self.bit_cnt & 7;
        self.bit_buf >>= drop_bits;
        self.bit_cnt -= drop_bits;
    }

    fn read_u16_le_aligned(&mut self) -> Result<u16, &'static str> {
        self.align_byte();
        let lo = self.read_bits(8)? as u16;
        let hi = self.read_bits(8)? as u16;
        Ok(lo | (hi << 8))
    }
}

/// Canonical DEFLATE Huffman decoder with a 9-bit O(1) primary lookup table.
struct DeflateHuffman {
    /// `(bit_len << 10) | symbol` for codes of length `1..=9`, or `0` if longer/invalid.
    fast: [u16; 512],
    counts: [u16; 16],
    symbols: [u16; 288],
}

impl DeflateHuffman {
    fn from_lengths(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len > 15 {
                return Err("PNG DEFLATE: Invalid Huffman code length > 15");
            }
            if len > 0 {
                counts[len as usize] += 1;
            }
        }

        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..=15 {
            offsets[bits] = total;
            total += counts[bits];
        }

        let mut next_code = [0u16; 16];
        let mut code = 0u32;
        for bits in 1..=15 {
            code = (code + counts[bits - 1] as u32) << 1;
            next_code[bits] = code as u16;
        }

        let mut symbols = [0u16; 288];
        let mut fast = [0u16; 512];
        let mut running_off = offsets;

        for (sym, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let l = len as usize;
            let idx = running_off[l] as usize;
            running_off[l] += 1;
            symbols[idx] = sym as u16;

            let canonical = next_code[l];
            next_code[l] = next_code[l].wrapping_add(1);

            if l <= 9 {
                let rev = reverse_bits(canonical, len);
                let entry = ((len as u16) << 10) | (sym as u16);
                let step = 1usize << l;
                let mut slot = rev as usize;
                while slot < 512 {
                    fast[slot] = entry;
                    slot += step;
                }
            }
        }

        Ok(Self {
            fast,
            counts,
            symbols,
        })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, &'static str> {
        if br.bit_cnt < 15 {
            br.refill();
        }
        let peek = (br.bit_buf & 0x1FF) as usize;
        let fast_entry = self.fast[peek];
        if fast_entry != 0 {
            let len = (fast_entry >> 10) as u8;
            if br.bit_cnt >= len {
                br.bit_buf >>= len;
                br.bit_cnt -= len;
                return Ok(fast_entry & 0x3FF);
            }
        }

        // Slow path for code lengths 10..=15 (or near stream end).
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for len in 1..=15 {
            let bit = br.read_bits(1)? as i32;
            code |= bit;
            let count = self.counts[len] as i32;
            if code - count < first {
                return Ok(self.symbols[index + (code - first) as usize]);
            }
            index += count as usize;
            first = (first + count) << 1;
            code <<= 1;
        }

        Err("PNG DEFLATE: Corrupted Huffman code")
    }
}

#[inline]
fn reverse_bits(mut val: u16, len: u8) -> u16 {
    let mut out = 0u16;
    for _ in 0..len {
        out = (out << 1) | (val & 1);
        val >>= 1;
    }
    out
}

/// Decompresses a Zlib-wrapped (`RFC 1950`) DEFLATE (`RFC 1951`) byte slice.
fn inflate_zlib(zlib_bytes: &[u8], expected_size: usize) -> Result<Vec<u8>, &'static str> {
    if zlib_bytes.len() < 6 {
        return Err("PNG: Zlib stream too short");
    }
    let cmf = zlib_bytes[0];
    let flg = zlib_bytes[1];
    if (cmf & 0x0F) != 8 || (((cmf as u16) * 256 + (flg as u16)) % 31) != 0 {
        return Err("PNG: Invalid Zlib header");
    }
    let start_off = if (flg & 0x20) != 0 { 6 } else { 2 };
    if zlib_bytes.len() <= start_off {
        return Err("PNG: Truncated Zlib payload");
    }

    let mut br = BitReader::new(&zlib_bytes[start_off..]);
    let mut out = Vec::with_capacity(expected_size.min(MAX_DEFLATE_OUT));

    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;

        match btype {
            0 => {
                // Stored uncompressed block
                let len = br.read_u16_le_aligned()?;
                let nlen = br.read_u16_le_aligned()?;
                if len != !nlen {
                    return Err("PNG DEFLATE: Stored block LEN/NLEN mismatch");
                }
                if out.len() + (len as usize) > MAX_DEFLATE_OUT {
                    return Err("PNG DEFLATE: Decompressed output exceeds safety cap");
                }
                for _ in 0..len {
                    out.push(br.read_bits(8)? as u8);
                }
            }
            1 | 2 => {
                let (lit_huff, dist_huff) = if btype == 1 {
                    let mut lit_lens = [0u8; 288];
                    lit_lens[0..144].fill(8);
                    lit_lens[144..256].fill(9);
                    lit_lens[256..280].fill(7);
                    lit_lens[280..288].fill(8);
                    let dist_lens = [5u8; 32];
                    (
                        DeflateHuffman::from_lengths(&lit_lens)?,
                        DeflateHuffman::from_lengths(&dist_lens)?,
                    )
                } else {
                    let hlit = (br.read_bits(5)? as usize) + 257;
                    let hdist = (br.read_bits(5)? as usize) + 1;
                    let hclen = (br.read_bits(4)? as usize) + 4;

                    let mut cl_lens = [0u8; 19];
                    for i in 0..hclen {
                        cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                    }
                    let cl_huff = DeflateHuffman::from_lengths(&cl_lens)?;

                    let total_codes = hlit + hdist;
                    let mut combined = vec![0u8; total_codes];
                    let mut idx = 0usize;
                    while idx < total_codes {
                        let sym = cl_huff.decode(&mut br)?;
                        match sym {
                            0..=15 => {
                                combined[idx] = sym as u8;
                                idx += 1;
                            }
                            16 => {
                                if idx == 0 {
                                    return Err("PNG DEFLATE: Repeat code 16 at start");
                                }
                                let prev = combined[idx - 1];
                                let rep = (br.read_bits(2)? as usize) + 3;
                                for _ in 0..rep {
                                    if idx < total_codes {
                                        combined[idx] = prev;
                                        idx += 1;
                                    }
                                }
                            }
                            17 => {
                                let rep = (br.read_bits(3)? as usize) + 3;
                                idx = (idx + rep).min(total_codes);
                            }
                            18 => {
                                let rep = (br.read_bits(7)? as usize) + 11;
                                idx = (idx + rep).min(total_codes);
                            }
                            _ => return Err("PNG DEFLATE: Invalid code-length symbol"),
                        }
                    }

                    (
                        DeflateHuffman::from_lengths(&combined[..hlit])?,
                        DeflateHuffman::from_lengths(&combined[hlit..])?,
                    )
                };

                loop {
                    let sym = lit_huff.decode(&mut br)?;
                    if sym < 256 {
                        if out.len() >= MAX_DEFLATE_OUT {
                            return Err("PNG DEFLATE: Output exceeded limit");
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let len_idx = (sym as usize) - 257;
                        if len_idx >= LEN_BASE.len() {
                            return Err("PNG DEFLATE: Invalid length symbol");
                        }
                        let length = (LEN_BASE[len_idx] as usize)
                            + (br.read_bits(LEN_EXTRA[len_idx])? as usize);

                        let dist_sym = dist_huff.decode(&mut br)? as usize;
                        if dist_sym >= DIST_BASE.len() {
                            return Err("PNG DEFLATE: Invalid distance symbol");
                        }
                        let dist = (DIST_BASE[dist_sym] as usize)
                            + (br.read_bits(DIST_EXTRA[dist_sym])? as usize);

                        if dist == 0 || dist > out.len() {
                            return Err("PNG DEFLATE: Back-reference distance out of bounds");
                        }
                        if out.len() + length > MAX_DEFLATE_OUT {
                            return Err("PNG DEFLATE: Output exceeded limit");
                        }

                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err("PNG DEFLATE: Reserved block type 3"),
        }

        if bfinal != 0 {
            break;
        }
    }

    Ok(out)
}

#[inline]
fn be_u32(b: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let p = (a as i32) + (b as i32) - (c as i32);
    let pa = (p - (a as i32)).abs();
    let pb = (p - (b as i32)).abs();
    let pc = (p - (c as i32)).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Decodes an 8-bit non-interlaced PNG image into a straight-alpha `ImageBuffer` (`0xAARRGGBB`).
#[inline(never)]
pub fn decode_png(bytes: &[u8]) -> Result<ImageBuffer, &'static str> {
    if bytes.len() < 33 || bytes[0..8] != PNG_SIG {
        return Err("PNG: Invalid file signature");
    }

    let mut width = 0u32;
    let mut height = 0u32;
    let mut color_type = 0u8;
    let mut got_ihdr = false;

    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat_stream: Vec<u8> = Vec::new();

    let mut off = 8usize;
    while off + 12 <= bytes.len() {
        let chunk_len = be_u32(bytes, off) as usize;
        let chunk_type = &bytes[off + 4..off + 8];
        let data_start = off + 8;
        let data_end = data_start.checked_add(chunk_len).ok_or("PNG: Chunk overflow")?;
        if data_end + 4 > bytes.len() {
            return Err("PNG: Truncated chunk");
        }
        let chunk_data = &bytes[data_start..data_end];

        match chunk_type {
            b"IHDR" => {
                if chunk_len < 13 {
                    return Err("PNG: Invalid IHDR length");
                }
                width = be_u32(chunk_data, 0);
                height = be_u32(chunk_data, 4);
                let bit_depth = chunk_data[8];
                color_type = chunk_data[9];
                let comp_method = chunk_data[10];
                let filter_method = chunk_data[11];
                let interlace = chunk_data[12];

                if width == 0 || height == 0 || width > MAX_PNG_DIM || height > MAX_PNG_DIM {
                    return Err("PNG: Unsupported image dimensions");
                }
                if bit_depth != 8 {
                    return Err("PNG: Only 8-bit channel depth is supported");
                }
                if comp_method != 0 || filter_method != 0 || interlace != 0 {
                    return Err("PNG: Interlaced or non-standard PNG is unsupported");
                }
                got_ihdr = true;
            }
            b"PLTE" => {
                for rgb in chunk_data.chunks_exact(3) {
                    palette.push([rgb[0], rgb[1], rgb[2]]);
                }
            }
            b"tRNS" => {
                trns.extend_from_slice(chunk_data);
            }
            b"IDAT" => {
                idat_stream.extend_from_slice(chunk_data);
            }
            b"IEND" => break,
            _ => {}
        }

        off = data_end + 4;
    }

    if !got_ihdr || idat_stream.is_empty() {
        return Err("PNG: Missing IHDR or IDAT data");
    }

    let bpp: usize = match color_type {
        0 => 1, // Grayscale
        2 => 3, // Truecolor RGB
        3 => 1, // Indexed Palette
        4 => 2, // Grayscale + Alpha
        6 => 4, // Truecolor RGBA
        _ => return Err("PNG: Unsupported color type"),
    };

    let w = width as usize;
    let h = height as usize;
    let stride = w * bpp;
    let expected_raw = h * (1 + stride);
    let raw = inflate_zlib(&idat_stream, expected_raw)?;
    if raw.len() < expected_raw {
        return Err("PNG: Decompressed scanlines shorter than image dimensions");
    }

    let mut prev_row = vec![0u8; stride];
    let mut curr_row = vec![0u8; stride];
    let mut pixels = vec![0u32; w * h];
    let mut any_translucent = false;

    for y in 0..h {
        let src_off = y * (1 + stride);
        let filter = raw[src_off];
        let scan = &raw[src_off + 1..src_off + 1 + stride];

        for i in 0..stride {
            let x = scan[i];
            let a = if i >= bpp { curr_row[i - bpp] } else { 0 };
            let b = prev_row[i];
            let c = if i >= bpp { prev_row[i - bpp] } else { 0 };

            curr_row[i] = match filter {
                0 => x,
                1 => x.wrapping_add(a),
                2 => x.wrapping_add(b),
                3 => x.wrapping_add((((a as u16) + (b as u16)) >> 1) as u8),
                4 => x.wrapping_add(paeth_predictor(a, b, c)),
                _ => return Err("PNG: Unknown scanline filter type"),
            };
        }

        let dst_row = &mut pixels[y * w..(y + 1) * w];
        match color_type {
            0 => {
                let key = if trns.len() >= 2 { Some(trns[1]) } else { None };
                for x in 0..w {
                    let g = curr_row[x];
                    let alpha = if key == Some(g) { 0u32 } else { 255u32 };
                    if alpha < 255 {
                        any_translucent = true;
                    }
                    dst_row[x] = (alpha << 24) | ((g as u32) << 16) | ((g as u32) << 8) | (g as u32);
                }
            }
            2 => {
                let key = if trns.len() >= 6 {
                    Some((trns[1], trns[3], trns[5]))
                } else {
                    None
                };
                for x in 0..w {
                    let r = curr_row[x * 3];
                    let g = curr_row[x * 3 + 1];
                    let b = curr_row[x * 3 + 2];
                    let alpha = if key == Some((r, g, b)) { 0u32 } else { 255u32 };
                    if alpha < 255 {
                        any_translucent = true;
                    }
                    dst_row[x] = (alpha << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                }
            }
            3 => {
                for x in 0..w {
                    let idx = curr_row[x] as usize;
                    let [r, g, b] = palette.get(idx).copied().unwrap_or([0, 0, 0]);
                    let alpha = trns.get(idx).copied().unwrap_or(255) as u32;
                    if alpha < 255 {
                        any_translucent = true;
                    }
                    dst_row[x] = (alpha << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
                }
            }
            4 => {
                for x in 0..w {
                    let g = curr_row[x * 2] as u32;
                    let alpha = curr_row[x * 2 + 1] as u32;
                    if alpha < 255 {
                        any_translucent = true;
                    }
                    dst_row[x] = (alpha << 24) | (g << 16) | (g << 8) | g;
                }
            }
            6 => {
                for x in 0..w {
                    let r = curr_row[x * 4] as u32;
                    let g = curr_row[x * 4 + 1] as u32;
                    let b = curr_row[x * 4 + 2] as u32;
                    let alpha = curr_row[x * 4 + 3] as u32;
                    if alpha < 255 {
                        any_translucent = true;
                    }
                    dst_row[x] = (alpha << 24) | (r << 16) | (g << 8) | b;
                }
            }
            _ => unreachable!(),
        }

        core::mem::swap(&mut prev_row, &mut curr_row);
    }

    Ok(ImageBuffer {
        width,
        height,
        orig_width: width,
        orig_height: height,
        format: ImageFormat::Png,
        has_alpha: any_translucent,
        pixels,
    })
}
