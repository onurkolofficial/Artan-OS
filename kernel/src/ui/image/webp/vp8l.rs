//! # Pure `#![no_std]` WebP Lossless (`VP8L`) Decoder (`kernel/src/ui/image/webp/vp8l.rs`)
//!
//! Complete RFC 9649 pure-integer decoder implementing:
//! - LSB-first bitstream reader
//! - Simple & Normal canonical Huffman prefix trees with 9-bit fast lookup acceleration
//! - Meta-prefix entropy image code groups
//! - Color Cache (`1..=11` bits, Knuth multiplicative hash `0x1e35a7bd`)
//! - LZ77 backward references with 2D spatial distance plane map (`DISTANCE_MAP[120]`)
//! - All 4 reversible spatial transforms:
//!   - Predictor (all 14 modes `0..=13`)
//!   - Cross-Color (`green_to_red`, `green_to_blue`, `red_to_blue`)
//!   - Subtract Green
//!   - Color Indexing (delta-encoded palette + 1/2/4/8-bit pixel bundling)

use alloc::vec;
use alloc::vec::Vec;

use crate::ui::image::{ImageBuffer, ImageFormat};

const MAX_VP8L_DIM: u32 = 4096;
const MAX_CODE_LENGTH_CODES: usize = 19;
const MAX_HUFFMAN_BITS: usize = 15;
const FAST_BITS: usize = 9;
const FAST_MASK: usize = (1 << FAST_BITS) - 1;
const COLOR_CACHE_MULT: u32 = 0x1e35_a7bd;

const CODE_LENGTH_CODE_ORDER: [usize; MAX_CODE_LENGTH_CODES] = [
    17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
];

/// RFC 9649 Section 4.2.2 — 2D spatial distance lookup table `(xi, yi)`.
const DISTANCE_MAP: [(i8, i8); 120] = [
    (0, 1), (1, 0), (1, 1), (-1, 1), (0, 2), (2, 0), (1, 2), (-1, 2),
    (2, 1), (-2, 1), (2, 2), (-2, 2), (0, 3), (3, 0), (1, 3), (-1, 3),
    (3, 1), (-3, 1), (2, 3), (-2, 3), (3, 2), (-3, 2), (0, 4), (4, 0),
    (1, 4), (-1, 4), (4, 1), (-4, 1), (3, 3), (-3, 3), (2, 4), (-2, 4),
    (4, 2), (-4, 2), (0, 5), (3, 4), (-3, 4), (4, 3), (-4, 3), (5, 0),
    (1, 5), (-1, 5), (5, 1), (-5, 1), (2, 5), (-2, 5), (5, 2), (-5, 2),
    (4, 4), (-4, 4), (3, 5), (-3, 5), (5, 3), (-5, 3), (0, 6), (6, 0),
    (1, 6), (-1, 6), (6, 1), (-6, 1), (2, 6), (-2, 6), (6, 2), (-6, 2),
    (4, 5), (-4, 5), (5, 4), (-5, 4), (3, 6), (-3, 6), (6, 3), (-6, 3),
    (0, 7), (7, 0), (1, 7), (-1, 7), (5, 5), (-5, 5), (7, 1), (-7, 1),
    (4, 6), (-4, 6), (6, 4), (-6, 4), (2, 7), (-2, 7), (7, 2), (-7, 2),
    (3, 7), (-3, 7), (7, 3), (-7, 3), (5, 6), (-5, 6), (6, 5), (-6, 5),
    (8, 0), (4, 7), (-4, 7), (7, 4), (-7, 4), (8, 1), (8, 2), (6, 6),
    (-6, 6), (8, 3), (5, 7), (-5, 7), (7, 5), (-7, 5), (8, 4), (6, 7),
    (-6, 7), (7, 6), (-7, 6), (8, 5), (7, 7), (-7, 7), (8, 6), (8, 7),
];

#[inline]
fn sub_sample_size(size: usize, bits: u32) -> usize {
    (size + (1usize << bits) - 1) >> bits
}

/// LSB-first bitstream reader for VP8L payloads.
struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    cnt: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            cnt: 0,
        }
    }

    #[inline]
    fn refill(&mut self) {
        while self.cnt <= 56 && self.pos < self.data.len() {
            self.buf |= (self.data[self.pos] as u64) << self.cnt;
            self.cnt += 8;
            self.pos += 1;
        }
    }

    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, &'static str> {
        if n == 0 {
            return Ok(0);
        }
        if self.cnt < n {
            self.refill();
            if self.cnt < n {
                return Err("Unexpected EOF in VP8L bitstream");
            }
        }
        let val = (self.buf & ((1u64 << n) - 1)) as u32;
        self.buf >>= n;
        self.cnt -= n;
        Ok(val)
    }

    #[inline]
    fn peek_bits(&mut self, n: u32) -> u32 {
        if self.cnt < n {
            self.refill();
        }
        (self.buf & ((1u64 << n) - 1)) as u32
    }

    #[inline]
    fn consume(&mut self, n: u32) -> Result<(), &'static str> {
        if self.cnt < n {
            self.refill();
            if self.cnt < n {
                return Err("Unexpected EOF in VP8L bitstream");
            }
        }
        self.buf >>= n;
        self.cnt -= n;
        Ok(())
    }
}

/// Canonical prefix tree supporting single-symbol (0-bit) optimization, 9-bit fast LUT,
/// and exact fallback for 10..=15-bit codes.
struct PrefixTree {
    single_symbol: Option<u16>,
    /// Packed `(len << 16) | symbol` for all codes with `len <= FAST_BITS`.
    fast: Vec<u32>,
    /// Long codes (`len > FAST_BITS`): `(rev_code, len, symbol)`.
    long_codes: Vec<(u16, u8, u16)>,
}

impl PrefixTree {
    fn single(sym: u16) -> Self {
        Self {
            single_symbol: Some(sym),
            fast: Vec::new(),
            long_codes: Vec::new(),
        }
    }

    fn from_code_lengths(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut bl_count = [0u32; MAX_HUFFMAN_BITS + 1];
        let mut nonzero_count = 0usize;
        let mut last_nonzero_sym = 0u16;
        let mut max_len = 0usize;

        for (sym, &len) in lengths.iter().enumerate() {
            if len > MAX_HUFFMAN_BITS as u8 {
                return Err("VP8L Huffman code length > 15");
            }
            if len > 0 {
                bl_count[len as usize] += 1;
                nonzero_count += 1;
                last_nonzero_sym = sym as u16;
                if (len as usize) > max_len {
                    max_len = len as usize;
                }
            }
        }

        if nonzero_count == 0 {
            return Ok(Self::single(0));
        }
        if nonzero_count == 1 && max_len == 1 {
            // Standard 1-symbol canonical tree in VP8L (always decodes `last_nonzero_sym` with 0 or 1 bit?
            // Note: in RFC 9649 normal prefix codes, a 1-symbol tree with length 1 still encodes a single
            // symbol without consuming a bit ONLY for simple 1-symbol trees; for normal trees with a single
            // length-1 entry, libwebp allows 0-bit decoding because only 1 symbol exists in the alphabet!)
            return Ok(Self::single(last_nonzero_sym));
        }

        let mut next_code = [0u32; MAX_HUFFMAN_BITS + 1];
        let mut code = 0u32;
        for bits in 1..=MAX_HUFFMAN_BITS {
            code = (code + bl_count[bits - 1]) << 1;
            next_code[bits] = code;
        }

        let mut fast = vec![0u32; 1 << FAST_BITS];
        let mut long_codes = Vec::new();

        for (sym, &len_u8) in lengths.iter().enumerate() {
            let len = len_u8 as usize;
            if len == 0 {
                continue;
            }
            let c = next_code[len];
            next_code[len] += 1;
            let rev = reverse_bits(c as u16, len as u32);
            if len <= FAST_BITS {
                let entry = ((len as u32) << 16) | (sym as u32);
                let step = 1usize << len;
                let mut idx = rev as usize;
                while idx < fast.len() {
                    fast[idx] = entry;
                    idx += step;
                }
            } else {
                long_codes.push((rev, len_u8, sym as u16));
            }
        }

        Ok(Self {
            single_symbol: None,
            fast,
            long_codes,
        })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, &'static str> {
        if let Some(sym) = self.single_symbol {
            return Ok(sym);
        }
        let peek = br.peek_bits(FAST_BITS as u32) as usize;
        let entry = self.fast[peek & FAST_MASK];
        if entry != 0 {
            let len = entry >> 16;
            br.consume(len)?;
            return Ok((entry & 0xFFFF) as u16);
        }
        let peek15 = br.peek_bits(MAX_HUFFMAN_BITS as u32) as u16;
        for &(rev, len, sym) in &self.long_codes {
            let mask = (1u16 << len) - 1;
            if (peek15 & mask) == rev {
                br.consume(len as u32)?;
                return Ok(sym);
            }
        }
        Err("Invalid VP8L Huffman codeword")
    }
}

#[inline]
fn reverse_bits(mut v: u16, bits: u32) -> u16 {
    let mut r = 0u16;
    for _ in 0..bits {
        r = (r << 1) | (v & 1);
        v >>= 1;
    }
    r
}

struct PrefixGroup {
    green: PrefixTree,
    red: PrefixTree,
    blue: PrefixTree,
    alpha: PrefixTree,
    dist: PrefixTree,
}

fn read_prefix_tree(br: &mut BitReader<'_>, alphabet_size: usize) -> Result<PrefixTree, &'static str> {
    let is_simple = br.read_bits(1)? != 0;
    if is_simple {
        let num_symbols = br.read_bits(1)? + 1;
        let is_first_8bits = br.read_bits(1)? != 0;
        let sym0 = br.read_bits(if is_first_8bits { 8 } else { 1 })? as u16;
        if num_symbols == 1 {
            return Ok(PrefixTree::single(sym0));
        }
        let sym1 = br.read_bits(8)? as u16;
        // Build explicit 2-symbol fast table (0 -> sym0, 1 -> sym1) cleanly.
        let mut fast = vec![0u32; 1 << FAST_BITS];
        for i in 0..fast.len() {
            let s = if (i & 1) == 0 { sym0 } else { sym1 };
            fast[i] = (1u32 << 16) | (s as u32);
        }
        return Ok(PrefixTree {
            single_symbol: None,
            fast,
            long_codes: Vec::new(),
        });
    }

    // Normal canonical prefix tree
    let num_cl_codes = (br.read_bits(4)? as usize) + 4;
    if num_cl_codes > MAX_CODE_LENGTH_CODES {
        return Err("Invalid VP8L code-length table count");
    }
    let mut cl_lens = [0u8; MAX_CODE_LENGTH_CODES];
    for i in 0..num_cl_codes {
        cl_lens[CODE_LENGTH_CODE_ORDER[i]] = br.read_bits(3)? as u8;
    }
    let cl_tree = PrefixTree::from_code_lengths(&cl_lens)?;

    let use_max_sym = br.read_bits(1)? != 0;
    let mut max_symbol: usize = if use_max_sym {
        let length_nbits = 2 + 2 * br.read_bits(3)?;
        let val = 2 + (br.read_bits(length_nbits)? as usize);
        if val > alphabet_size {
            return Err("VP8L max_symbol exceeds alphabet size");
        }
        val
    } else {
        alphabet_size
    };

    let mut code_lengths = vec![0u8; alphabet_size];
    let mut sym = 0usize;
    let mut prev_len: u8 = 8;

    while sym < alphabet_size {
        if max_symbol == 0 {
            break;
        }
        max_symbol -= 1;

        let code = cl_tree.decode(br)? as u8;
        if code < 16 {
            code_lengths[sym] = code;
            sym += 1;
            if code != 0 {
                prev_len = code;
            }
        } else {
            let (repeat, val) = match code {
                16 => ((br.read_bits(2)? as usize) + 3, prev_len),
                17 => ((br.read_bits(3)? as usize) + 3, 0u8),
                18 => ((br.read_bits(7)? as usize) + 11, 0u8),
                _ => return Err("Invalid VP8L repeat code length"),
            };
            if sym + repeat > alphabet_size {
                return Err("VP8L code-length repeat overflow");
            }
            for _ in 0..repeat {
                code_lengths[sym] = val;
                sym += 1;
            }
        }
    }

    PrefixTree::from_code_lengths(&code_lengths)
}

#[inline]
fn decode_lz77_prefix(br: &mut BitReader<'_>, code: u32) -> Result<usize, &'static str> {
    if code < 4 {
        Ok((code + 1) as usize)
    } else {
        let extra_bits = (code - 2) >> 1;
        let offset = (2 + (code & 1)) << extra_bits;
        let extra = br.read_bits(extra_bits)?;
        Ok((offset + extra + 1) as usize)
    }
}

#[inline]
fn map_spatial_distance(width: usize, dist_code: usize) -> usize {
    if dist_code > 120 {
        dist_code - 120
    } else if dist_code == 0 {
        1
    } else {
        let (xi, yi) = DISTANCE_MAP[dist_code - 1];
        let d = (yi as i32) * (width as i32) + (xi as i32);
        if d < 1 { 1 } else { d as usize }
    }
}

enum Transform {
    Predictor {
        size_bits: u32,
        tw: usize,
        data: Vec<u32>,
    },
    CrossColor {
        size_bits: u32,
        tw: usize,
        data: Vec<u32>,
    },
    SubtractGreen,
    ColorIndexing {
        orig_width: usize,
        width_bits: u32,
        palette: Vec<u32>,
    },
}

/// Decodes an inner VP8L entropy-coded image stream of dimensions `(width, height)`.
fn decode_image_stream(
    br: &mut BitReader<'_>,
    width: usize,
    height: usize,
    is_top_level: bool,
) -> Result<Vec<u32>, &'static str> {
    let use_color_cache = br.read_bits(1)? != 0;
    let color_cache_bits = if use_color_cache {
        let bits = br.read_bits(4)?;
        if bits < 1 || bits > 11 {
            return Err("Invalid VP8L color cache size");
        }
        bits
    } else {
        0
    };
    let color_cache_size = if color_cache_bits > 0 {
        1usize << color_cache_bits
    } else {
        0
    };
    let mut color_cache = vec![0u32; color_cache_size];
    let cache_shift = 32u32.saturating_sub(color_cache_bits);

    let mut meta_bits: u32 = 0;
    let mut meta_w: usize = 0;
    let mut meta_img: Vec<u32> = Vec::new();
    let mut num_groups: usize = 1;

    if is_top_level && br.read_bits(1)? != 0 {
        meta_bits = br.read_bits(3)? + 2;
        meta_w = sub_sample_size(width, meta_bits);
        let meta_h = sub_sample_size(height, meta_bits);
        meta_img = decode_image_stream(br, meta_w, meta_h, false)?;
        let mut max_id = 0usize;
        for &px in &meta_img {
            let gid = ((px >> 8) & 0xFFFF) as usize;
            if gid > max_id {
                max_id = gid;
            }
        }
        num_groups = max_id + 1;
        if num_groups > 65536 {
            return Err("VP8L meta-prefix group count out of range");
        }
    }

    let green_alphabet = 256 + 24 + color_cache_size;
    let mut groups = Vec::with_capacity(num_groups);
    for _ in 0..num_groups {
        let green = read_prefix_tree(br, green_alphabet)?;
        let red = read_prefix_tree(br, 256)?;
        let blue = read_prefix_tree(br, 256)?;
        let alpha = read_prefix_tree(br, 256)?;
        let dist = read_prefix_tree(br, 40)?;
        groups.push(PrefixGroup {
            green,
            red,
            blue,
            alpha,
            dist,
        });
    }

    let total = width.saturating_mul(height);
    let mut pixels = vec![0u32; total];
    let mut pos = 0usize;
    let mut x = 0usize;
    let mut y = 0usize;
    let has_meta = !meta_img.is_empty();
    let mut cur_group_idx = 0usize;

    while pos < total {
        if has_meta {
            let m_idx = (y >> meta_bits) * meta_w + (x >> meta_bits);
            cur_group_idx = ((meta_img[m_idx] >> 8) & 0xFFFF) as usize;
        }
        let g_tree = &groups[cur_group_idx];
        let sym = g_tree.green.decode(br)? as usize;

        if sym < 256 {
            // Literal ARGB pixel
            let r = g_tree.red.decode(br)? as u32;
            let b = g_tree.blue.decode(br)? as u32;
            let a = g_tree.alpha.decode(br)? as u32;
            let argb = (a << 24) | (r << 16) | ((sym as u32) << 8) | b;
            pixels[pos] = argb;
            if color_cache_bits > 0 {
                let slot = (argb.wrapping_mul(COLOR_CACHE_MULT) >> cache_shift) as usize;
                color_cache[slot] = argb;
            }
            pos += 1;
            x += 1;
            if x == width {
                x = 0;
                y += 1;
            }
        } else if sym < 256 + 24 {
            // LZ77 backward reference
            let len_code = (sym - 256) as u32;
            let length = decode_lz77_prefix(br, len_code)?;
            let dist_sym = g_tree.dist.decode(br)? as u32;
            let dist_code = decode_lz77_prefix(br, dist_sym)?;
            let dist = map_spatial_distance(width, dist_code);
            if dist > pos || pos + length > total {
                return Err("VP8L LZ77 back-reference out of bounds");
            }
            for _ in 0..length {
                let argb = pixels[pos - dist];
                pixels[pos] = argb;
                if color_cache_bits > 0 {
                    let slot = (argb.wrapping_mul(COLOR_CACHE_MULT) >> cache_shift) as usize;
                    color_cache[slot] = argb;
                }
                pos += 1;
                x += 1;
                if x == width {
                    x = 0;
                    y += 1;
                }
            }
        } else {
            // Color cache lookup
            let cache_idx = sym - (256 + 24);
            if cache_idx >= color_cache.len() {
                return Err("VP8L color cache index out of bounds");
            }
            let argb = color_cache[cache_idx];
            pixels[pos] = argb;
            pos += 1;
            x += 1;
            if x == width {
                x = 0;
                y += 1;
            }
        }
    }

    Ok(pixels)
}

#[inline]
fn add_pixels(a: u32, b: u32) -> u32 {
    let aa = ((a >> 24).wrapping_add(b >> 24)) & 0xFF;
    let rr = (((a >> 16) & 0xFF).wrapping_add((b >> 16) & 0xFF)) & 0xFF;
    let gg = (((a >> 8) & 0xFF).wrapping_add((b >> 8) & 0xFF)) & 0xFF;
    let bb = ((a & 0xFF).wrapping_add(b & 0xFF)) & 0xFF;
    (aa << 24) | (rr << 16) | (gg << 8) | bb
}

#[inline]
fn avg2(a: u32, b: u32) -> u32 {
    // Exact per-byte floor average: `(a & b) + (((a ^ b) & 0xFEFE_FEFE) >> 1)`!
    (a & b) + (((a ^ b) & 0xFEFE_FEFE) >> 1)
}

#[inline]
fn clamp_u8(v: i32) -> u32 {
    v.clamp(0, 255) as u32
}

#[inline]
fn select_predictor(l: u32, t: u32, tl: u32) -> u32 {
    let mut pl = 0i32;
    let mut pt = 0i32;
    for shift in [0, 8, 16, 24] {
        let cl = ((l >> shift) & 0xFF) as i32;
        let ct = ((t >> shift) & 0xFF) as i32;
        let ctl = ((tl >> shift) & 0xFF) as i32;
        let p = cl + ct - ctl;
        pl += (p - cl).abs();
        pt += (p - ct).abs();
    }
    if pl < pt { l } else { t }
}

#[inline]
fn clamp_add_sub_full(a: u32, b: u32, c: u32) -> u32 {
    let ch = |s: u32| -> u32 {
        let va = ((a >> s) & 0xFF) as i32;
        let vb = ((b >> s) & 0xFF) as i32;
        let vc = ((c >> s) & 0xFF) as i32;
        clamp_u8(va + vb - vc)
    };
    (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

#[inline]
fn clamp_add_sub_half(a: u32, b: u32) -> u32 {
    let ch = |s: u32| -> u32 {
        let va = ((a >> s) & 0xFF) as i32;
        let vb = ((b >> s) & 0xFF) as i32;
        // Truncating division toward zero matches RFC 9649 Section 3.1 exact spec.
        clamp_u8(va + (va - vb) / 2)
    };
    (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

fn apply_inverse_predictor(pixels: &mut [u32], width: usize, height: usize, size_bits: u32, tw: usize, pred: &[u32]) {
    if width == 0 || height == 0 {
        return;
    }
    // (0, 0): predictor is opaque black (0xFF00_0000).
    pixels[0] = add_pixels(pixels[0], 0xFF00_0000);
    // Top row: predictor is always L.
    for x in 1..width {
        pixels[x] = add_pixels(pixels[x], pixels[x - 1]);
    }
    for y in 1..height {
        let row = y * width;
        let prev_row = (y - 1) * width;
        // Leftmost column: predictor is always T.
        pixels[row] = add_pixels(pixels[row], pixels[prev_row]);
        let pred_row = (y >> size_bits) * tw;
        for x in 1..width {
            let mode = (pred[pred_row + (x >> size_bits)] >> 8) & 0xFF;
            let l = pixels[row + x - 1];
            let t = pixels[prev_row + x];
            let tl = pixels[prev_row + x - 1];
            // RFC 9649 Section 3.1: for rightmost column, TR wraps to leftmost pixel of current row!
            let tr = pixels[prev_row + x + 1];
            let p = match mode {
                0 => 0xFF00_0000,
                1 => l,
                2 => t,
                3 => tr,
                4 => tl,
                5 => avg2(avg2(l, tr), t),
                6 => avg2(l, tl),
                7 => avg2(l, t),
                8 => avg2(tl, t),
                9 => avg2(t, tr),
                10 => avg2(avg2(l, tl), avg2(t, tr)),
                11 => select_predictor(l, t, tl),
                12 => clamp_add_sub_full(l, t, tl),
                13 => clamp_add_sub_half(avg2(l, t), tl),
                _ => 0xFF00_0000,
            };
            pixels[row + x] = add_pixels(pixels[row + x], p);
        }
    }
}

#[inline]
fn color_transform_delta(t: i8, c: i8) -> u8 {
    (((t as i32) * (c as i32)) >> 5) as i8 as u8
}

fn apply_inverse_cross_color(pixels: &mut [u32], width: usize, height: usize, size_bits: u32, tw: usize, ct: &[u32]) {
    for y in 0..height {
        let row = y * width;
        let ct_row = (y >> size_bits) * tw;
        for x in 0..width {
            let m = ct[ct_row + (x >> size_bits)];
            let g_to_r = (m & 0xFF) as i8;
            let g_to_b = ((m >> 8) & 0xFF) as i8;
            let r_to_b = ((m >> 16) & 0xFF) as i8;

            let px = pixels[row + x];
            let a = px & 0xFF00_0000;
            let r = ((px >> 16) & 0xFF) as u8;
            let g = ((px >> 8) & 0xFF) as u8;
            let b = (px & 0xFF) as u8;

            let nr = r.wrapping_add(color_transform_delta(g_to_r, g as i8));
            let tb = b.wrapping_add(color_transform_delta(g_to_b, g as i8));
            let nb = tb.wrapping_add(color_transform_delta(r_to_b, nr as i8));
            pixels[row + x] = a | ((nr as u32) << 16) | ((g as u32) << 8) | (nb as u32);
        }
    }
}

fn apply_inverse_subtract_green(pixels: &mut [u32]) {
    for px in pixels.iter_mut() {
        let a = *px & 0xFF00_0000;
        let g = ((*px >> 8) & 0xFF) as u8;
        let r = (((*px >> 16) & 0xFF) as u8).wrapping_add(g);
        let b = ((*px & 0xFF) as u8).wrapping_add(g);
        *px = a | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    }
}

fn apply_inverse_color_indexing(
    src: &[u32],
    packed_w: usize,
    orig_w: usize,
    height: usize,
    width_bits: u32,
    palette: &[u32],
) -> Vec<u32> {
    let mut out = vec![0u32; orig_w * height];
    if width_bits == 0 {
        for y in 0..height {
            let s_row = y * packed_w;
            let d_row = y * orig_w;
            for x in 0..orig_w {
                let idx = ((src[s_row + x] >> 8) & 0xFF) as usize;
                out[d_row + x] = *palette.get(idx).unwrap_or(&0);
            }
        }
    } else {
        let bpp = 8u32 >> width_bits;
        let mask = (1u32 << bpp) - 1;
        let sub_mask = (1usize << width_bits) - 1;
        for y in 0..height {
            let s_row = y * packed_w;
            let d_row = y * orig_w;
            for x in 0..orig_w {
                let packed_g = (src[s_row + (x >> width_bits)] >> 8) & 0xFF;
                let shift = ((x & sub_mask) as u32) * bpp;
                let idx = ((packed_g >> shift) & mask) as usize;
                out[d_row + x] = *palette.get(idx).unwrap_or(&0);
            }
        }
    }
    out
}

/// Decodes a headerless VP8L image payload (used by `ALPH` chunks with method=1 compression).
/// Note: in WebP `ALPH`, the lossless stream starts directly at the transform bits (no `0x2F` header).
pub(crate) fn decode_vp8l_raw_stream(
    data: &[u8],
    width: u32,
    height: u32,
) -> Result<Vec<u32>, &'static str> {
    if width == 0 || height == 0 || width > MAX_VP8L_DIM || height > MAX_VP8L_DIM {
        return Err("VP8L dimensions out of supported range");
    }
    let mut br = BitReader::new(data);
    decode_vp8l_body(&mut br, width as usize, height as usize)
}

fn decode_vp8l_body(
    br: &mut BitReader<'_>,
    orig_w: usize,
    height: usize,
) -> Result<Vec<u32>, &'static str> {
    let mut transforms: Vec<Transform> = Vec::new();
    let mut seen_mask: u8 = 0;
    let mut cur_w = orig_w;

    while br.read_bits(1)? != 0 {
        let t_type = br.read_bits(2)?;
        if (seen_mask & (1u8 << t_type)) != 0 {
            return Err("Duplicate VP8L transform");
        }
        seen_mask |= 1u8 << t_type;

        match t_type {
            0 => {
                // Predictor transform
                let size_bits = br.read_bits(3)? + 2;
                let tw = sub_sample_size(cur_w, size_bits);
                let th = sub_sample_size(height, size_bits);
                let data = decode_image_stream(br, tw, th, false)?;
                transforms.push(Transform::Predictor { size_bits, tw, data });
            }
            1 => {
                // Cross-color transform
                let size_bits = br.read_bits(3)? + 2;
                let tw = sub_sample_size(cur_w, size_bits);
                let th = sub_sample_size(height, size_bits);
                let data = decode_image_stream(br, tw, th, false)?;
                transforms.push(Transform::CrossColor { size_bits, tw, data });
            }
            2 => {
                // Subtract green transform
                transforms.push(Transform::SubtractGreen);
            }
            3 => {
                // Color indexing transform
                let table_size = (br.read_bits(8)? as usize) + 1;
                let mut palette = decode_image_stream(br, table_size, 1, false)?;
                for i in 1..palette.len() {
                    palette[i] = add_pixels(palette[i], palette[i - 1]);
                }
                let width_bits = if table_size <= 2 {
                    3
                } else if table_size <= 4 {
                    2
                } else if table_size <= 16 {
                    1
                } else {
                    0
                };
                let pre_w = cur_w;
                cur_w = sub_sample_size(cur_w, width_bits);
                transforms.push(Transform::ColorIndexing {
                    orig_width: pre_w,
                    width_bits,
                    palette,
                });
            }
            _ => return Err("Unknown VP8L transform"),
        }
    }

    let mut pixels = decode_image_stream(br, cur_w, height, true)?;

    // Undo transforms in reverse order.
    for t in transforms.iter().rev() {
        match t {
            Transform::Predictor { size_bits, tw, data } => {
                apply_inverse_predictor(&mut pixels, cur_w, height, *size_bits, *tw, data);
            }
            Transform::CrossColor { size_bits, tw, data } => {
                apply_inverse_cross_color(&mut pixels, cur_w, height, *size_bits, *tw, data);
            }
            Transform::SubtractGreen => {
                apply_inverse_subtract_green(&mut pixels);
            }
            Transform::ColorIndexing {
                orig_width,
                width_bits,
                palette,
            } => {
                pixels = apply_inverse_color_indexing(
                    &pixels,
                    cur_w,
                    *orig_width,
                    height,
                    *width_bits,
                    palette,
                );
                cur_w = *orig_width;
            }
        }
    }

    Ok(pixels)
}

/// Decodes a complete `VP8L` chunk payload (beginning with signature byte `0x2F`).
pub fn decode_vp8l_chunk(data: &[u8]) -> Result<ImageBuffer, &'static str> {
    if data.len() < 5 || data[0] != 0x2F {
        return Err("Invalid VP8L signature byte");
    }
    let mut br = BitReader::new(&data[1..]);
    let width = br.read_bits(14)? + 1;
    let height = br.read_bits(14)? + 1;
    let alpha_hint = br.read_bits(1)? != 0;
    let version = br.read_bits(3)?;
    if version != 0 {
        return Err("Unsupported VP8L bitstream version");
    }
    if width > MAX_VP8L_DIM || height > MAX_VP8L_DIM {
        return Err("VP8L dimensions exceed safety limit");
    }

    let mut pixels = decode_vp8l_body(&mut br, width as usize, height as usize)?;
    let has_alpha = if alpha_hint {
        pixels.iter().any(|&px| (px >> 24) < 0xFF)
    } else {
        for px in pixels.iter_mut() {
            *px |= 0xFF00_0000;
        }
        false
    };

    Ok(ImageBuffer {
        width,
        height,
        orig_width: width,
        orig_height: height,
        format: ImageFormat::WebP,
        has_alpha,
        pixels,
    })
}
