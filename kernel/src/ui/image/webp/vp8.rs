//! # Pure `#![no_std]` WebP Lossy Keyframe (`VP8 `) Decoder (`kernel/src/ui/image/webp/vp8.rs`)
//!
//! Complete RFC 6386 pure-integer intra-frame VP8 decoder implementing:
//! - Boolean Arithmetic Decoder (`BoolDecoder`)
//! - Keyframe header parsing (segmentation, loop filter, token partitions, dequantizers,
//!   and token probability updates)
//! - Macroblock & 4x4 sub-block intra mode tree decoding (`YMode`, `UVMode`, `BMode`)
//! - Residual DCT / Walsh-Hadamard token decoding with exact RFC 6386 `CHECK_0_` EOB skip rule
//! - Pure-integer 4x4 Inverse Walsh-Hadamard (`iwht4x4`) and 4x4 Inverse DCT (`idct4x4`)
//! - All 16x16, 8x8, and 10x 4x4 directional intra predictors
//! - Normal & Simple in-loop deblocking filters (RFC 6386 Section 15)
//! - Fixed-point BT.601 YUV 4:2:0 -> ARGB conversion.

use alloc::vec;
use alloc::vec::Vec;

use crate::ui::image::webp::vp8_tables::{
    AC_QLOOKUP, COEFF_UPDATE_PROBS, DC_QLOOKUP, DEFAULT_COEFF_PROBS, KF_BMODE_PROB,
    KF_UV_MODE_PROB, KF_YMODE_PROB, PROB_CAT1, PROB_CAT2, PROB_CAT3, PROB_CAT4, PROB_CAT5,
    PROB_CAT6,
};
use crate::ui::image::{ImageBuffer, ImageFormat};

const MAX_VP8_DIM: u32 = 4096;

// Macroblock Y / UV prediction modes (RFC 6386)
const DC_PRED: u8 = 0;
const V_PRED: u8 = 1;
const H_PRED: u8 = 2;
const TM_PRED: u8 = 3;
const B_PRED: u8 = 4;

// 4x4 sub-block prediction modes (RFC 6386 Section 11.3)
const B_DC_PRED: u8 = 0;
const B_TM_PRED: u8 = 1;
const B_VE_PRED: u8 = 2;
const B_HE_PRED: u8 = 3;
const B_LD_PRED: u8 = 4;
const B_RD_PRED: u8 = 5;
const B_VR_PRED: u8 = 6;
const B_VL_PRED: u8 = 7;
const B_HD_PRED: u8 = 8;
const B_HU_PRED: u8 = 9;

const COEFF_BANDS: [usize; 16] = [0, 1, 2, 3, 6, 4, 5, 6, 6, 6, 6, 6, 6, 6, 6, 7];
const ZIGZAG: [usize; 16] = [0, 1, 4, 8, 5, 2, 3, 6, 9, 12, 13, 10, 7, 11, 14, 15];

const KF_YMODE_TREE: [i8; 8] = [
    -(B_PRED as i8), 2,
    4, 6,
    -(DC_PRED as i8), -(V_PRED as i8),
    -(H_PRED as i8), -(TM_PRED as i8),
];

const UV_MODE_TREE: [i8; 6] = [
    -(DC_PRED as i8), 2,
    -(V_PRED as i8), 4,
    -(H_PRED as i8), -(TM_PRED as i8),
];

const BMODE_TREE: [i8; 18] = [
    -(B_DC_PRED as i8), 2,
    -(B_TM_PRED as i8), 4,
    -(B_VE_PRED as i8), 6,
    8, 12,
    -(B_HE_PRED as i8), 10,
    -(B_RD_PRED as i8), -(B_VR_PRED as i8),
    -(B_LD_PRED as i8), 14,
    -(B_VL_PRED as i8), 16,
    -(B_HD_PRED as i8), -(B_HU_PRED as i8),
];

const SEGMENT_TREE: [i8; 6] = [2, 4, 0, -1, -2, -3];

#[inline]
fn clamp_u8(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

#[inline]
fn clamp_i8(v: i32) -> i32 {
    v.clamp(-128, 127)
}

/// RFC 6386 Section 7.3 Boolean Arithmetic Decoder.
struct BoolDecoder<'a> {
    data: &'a [u8],
    pos: usize,
    range: u32,
    value: u32,
    bit_count: i32,
}

impl<'a> BoolDecoder<'a> {
    fn new(data: &'a [u8]) -> Self {
        let b0 = *data.first().unwrap_or(&0) as u32;
        let b1 = *data.get(1).unwrap_or(&0) as u32;
        Self {
            data,
            pos: 2.min(data.len()),
            range: 255,
            value: (b0 << 8) | b1,
            bit_count: 0,
        }
    }

    #[inline]
    fn read_bool(&mut self, prob: u8) -> bool {
        let split = 1 + (((self.range - 1) * (prob as u32)) >> 8);
        let big_split = split << 8;
        let bit = if self.value >= big_split {
            self.range -= split;
            self.value -= big_split;
            true
        } else {
            self.range = split;
            false
        };

        while self.range < 128 {
            self.range <<= 1;
            self.value <<= 1;
            self.bit_count += 1;
            if self.bit_count == 8 {
                self.bit_count = 0;
                if self.pos < self.data.len() {
                    self.value |= self.data[self.pos] as u32;
                    self.pos += 1;
                }
            }
        }
        bit
    }

    #[inline]
    fn read_bit(&mut self) -> bool {
        self.read_bool(128)
    }

    #[inline]
    fn read_uint(&mut self, bits: u32) -> u32 {
        let mut v = 0u32;
        for _ in 0..bits {
            v = (v << 1) | (self.read_bit() as u32);
        }
        v
    }

    #[inline]
    fn read_maybe_signed(&mut self, bits: u32) -> i32 {
        if self.read_bit() {
            let mag = self.read_uint(bits) as i32;
            if self.read_bit() { -mag } else { mag }
        } else {
            0
        }
    }

    #[inline]
    fn read_tree(&mut self, tree: &[i8], probs: &[u8]) -> u8 {
        let mut idx: i8 = 0;
        loop {
            let prob = probs[(idx as usize) >> 1];
            let bit = self.read_bool(prob) as usize;
            let next = tree[(idx as usize) + bit];
            if next <= 0 {
                return (-next) as u8;
            }
            idx = next;
        }
    }
}

#[derive(Clone, Copy)]
struct DequantFactors {
    y_dc: i16,
    y_ac: i16,
    y2_dc: i16,
    y2_ac: i16,
    uv_dc: i16,
    uv_ac: i16,
}

#[derive(Clone, Copy)]
struct MbInfo {
    y_mode: u8,
    uv_mode: u8,
    b_modes: [u8; 16],
    segment_id: u8,
    skip_coeff: bool,
    has_non_zero: bool,
}

impl Default for MbInfo {
    fn default() -> Self {
        Self {
            y_mode: DC_PRED,
            uv_mode: DC_PRED,
            b_modes: [B_DC_PRED; 16],
            segment_id: 0,
            skip_coeff: false,
            has_non_zero: false,
        }
    }
}

/// Decodes a single 4x4 block of quantized coefficients using RFC 6386 `tokens.c` exact logic.
/// Returns `true` if any non-zero coefficient was decoded.
fn decode_block_tokens(
    bd: &mut BoolDecoder<'_>,
    probs: &[[[[u8; 11]; 3]; 8]; 4],
    plane: usize,
    start_idx: usize,
    init_ctx: usize,
    dc_q: i16,
    ac_q: i16,
    coeffs: &mut [i16; 16],
) -> bool {
    let mut c = start_idx;
    let mut ctx = init_ctx.min(2);
    let mut has_nz = false;
    let mut check_eob = true;

    while c < 16 {
        let p = &probs[plane][COEFF_BANDS[c]][ctx];
        if check_eob && !bd.read_bool(p[0]) {
            // DCT_EOB
            break;
        }
        if !bd.read_bool(p[1]) {
            // DCT_0: skip EOB check for next coefficient!
            c += 1;
            ctx = 0;
            check_eob = false;
            continue;
        }

        let mag: i32 = if !bd.read_bool(p[2]) {
            1
        } else if !bd.read_bool(p[3]) {
            if !bd.read_bool(p[4]) {
                2
            } else if !bd.read_bool(p[5]) {
                3
            } else {
                4
            }
        } else if !bd.read_bool(p[6]) {
            if !bd.read_bool(p[7]) {
                read_cat(bd, 5, PROB_CAT1)
            } else {
                read_cat(bd, 7, PROB_CAT2)
            }
        } else if !bd.read_bool(p[8]) {
            if !bd.read_bool(p[9]) {
                read_cat(bd, 11, PROB_CAT3)
            } else {
                read_cat(bd, 19, PROB_CAT4)
            }
        } else if !bd.read_bool(p[10]) {
            read_cat(bd, 35, PROB_CAT5)
        } else {
            read_cat(bd, 67, PROB_CAT6)
        };

        let signed = if bd.read_bit() { -mag } else { mag };
        let q = if c == 0 { dc_q } else { ac_q } as i32;
        coeffs[ZIGZAG[c]] = (signed * q) as i16;
        has_nz = true;
        ctx = if mag == 1 { 1 } else { 2 };
        c += 1;
        check_eob = true;
    }

    has_nz
}

#[inline]
fn read_cat(bd: &mut BoolDecoder<'_>, base: i32, probs: &[u8]) -> i32 {
    let mut extra = 0i32;
    for &prob in probs {
        extra = (extra << 1) | (bd.read_bool(prob) as i32);
    }
    base + extra
}

/// RFC 6386 Section 14.2 — 4x4 Inverse Walsh-Hadamard Transform (Y2 DC block).
fn iwht4x4(input: &[i16; 16]) -> [i16; 16] {
    let mut tmp = [0i32; 16];
    for i in 0..4 {
        let a1 = (input[i] as i32) + (input[12 + i] as i32);
        let b1 = (input[4 + i] as i32) + (input[8 + i] as i32);
        let c1 = (input[4 + i] as i32) - (input[8 + i] as i32);
        let d1 = (input[i] as i32) - (input[12 + i] as i32);
        tmp[i] = a1 + b1;
        tmp[4 + i] = c1 + d1;
        tmp[8 + i] = a1 - b1;
        tmp[12 + i] = d1 - c1;
    }
    let mut out = [0i16; 16];
    for i in 0..4 {
        let r = i * 4;
        let a1 = tmp[r] + tmp[r + 3];
        let b1 = tmp[r + 1] + tmp[r + 2];
        let c1 = tmp[r + 1] - tmp[r + 2];
        let d1 = tmp[r] - tmp[r + 3];
        out[r] = ((a1 + b1 + 3) >> 3) as i16;
        out[r + 1] = ((c1 + d1 + 3) >> 3) as i16;
        out[r + 2] = ((a1 - b1 + 3) >> 3) as i16;
        out[r + 3] = ((d1 - c1 + 3) >> 3) as i16;
    }
    out
}

/// RFC 6386 Section 14.3 — 4x4 Inverse DCT added onto a 4x4 predicted block in `plane`.
fn idct4x4_add(plane: &mut [u8], stride: usize, off: usize, coeffs: &[i16; 16]) {
    const C1: i32 = 20091; // cos(pi/8) * sqrt(2) - 1 in Q16
    const C2: i32 = 35468; // sin(pi/8) * sqrt(2) in Q16

    // Fast path: DC-only block
    let mut only_dc = true;
    for k in 1..16 {
        if coeffs[k] != 0 {
            only_dc = false;
            break;
        }
    }
    if only_dc {
        let dc = ((coeffs[0] as i32) + 4) >> 3;
        if dc == 0 {
            return;
        }
        for r in 0..4 {
            let row = off + r * stride;
            for c in 0..4 {
                plane[row + c] = clamp_u8((plane[row + c] as i32) + dc);
            }
        }
        return;
    }

    let mut tmp = [0i32; 16];
    for i in 0..4 {
        let ip0 = coeffs[i] as i32;
        let ip4 = coeffs[4 + i] as i32;
        let ip8 = coeffs[8 + i] as i32;
        let ip12 = coeffs[12 + i] as i32;

        let a1 = ip0 + ip8;
        let b1 = ip0 - ip8;
        let t1 = (ip4 * C2) >> 16;
        let t2 = ip12 + ((ip12 * C1) >> 16);
        let c1 = t1 - t2;
        let t3 = ip4 + ((ip4 * C1) >> 16);
        let t4 = (ip12 * C2) >> 16;
        let d1 = t3 + t4;

        tmp[i] = a1 + d1;
        tmp[4 + i] = b1 + c1;
        tmp[8 + i] = b1 - c1;
        tmp[12 + i] = a1 - d1;
    }

    for i in 0..4 {
        let r = i * 4;
        let p0 = tmp[r];
        let p1 = tmp[r + 1];
        let p2 = tmp[r + 2];
        let p3 = tmp[r + 3];

        let a1 = p0 + p2;
        let b1 = p0 - p2;
        let t1 = (p1 * C2) >> 16;
        let t2 = p3 + ((p3 * C1) >> 16);
        let c1 = t1 - t2;
        let t3 = p1 + ((p1 * C1) >> 16);
        let t4 = (p3 * C2) >> 16;
        let d1 = t3 + t4;

        let row = off + i * stride;
        plane[row] = clamp_u8((plane[row] as i32) + ((a1 + d1 + 4) >> 3));
        plane[row + 1] = clamp_u8((plane[row + 1] as i32) + ((b1 + c1 + 4) >> 3));
        plane[row + 2] = clamp_u8((plane[row + 2] as i32) + ((b1 - c1 + 4) >> 3));
        plane[row + 3] = clamp_u8((plane[row + 3] as i32) + ((a1 - d1 + 4) >> 3));
    }
}

/// 16x16 or 8x8 Macroblock Intra Prediction (`DC`, `V`, `H`, `TM`).
fn predict_nxn(
    plane: &mut [u8],
    stride: usize,
    px: usize,
    py: usize,
    n: usize,
    mode: u8,
    has_left: bool,
    has_above: bool,
) {
    let base = py * stride + px;
    match mode {
        DC_PRED => {
            let dc: u8 = match (has_above, has_left) {
                (true, true) => {
                    let mut sum = 0u32;
                    for i in 0..n {
                        sum += plane[(py - 1) * stride + px + i] as u32;
                        sum += plane[(py + i) * stride + px - 1] as u32;
                    }
                    let shift = if n == 16 { 5 } else { 4 };
                    ((sum + (1 << (shift - 1))) >> shift) as u8
                }
                (true, false) => {
                    let mut sum = 0u32;
                    for i in 0..n {
                        sum += plane[(py - 1) * stride + px + i] as u32;
                    }
                    let shift = if n == 16 { 4 } else { 3 };
                    ((sum + (1 << (shift - 1))) >> shift) as u8
                }
                (false, true) => {
                    let mut sum = 0u32;
                    for i in 0..n {
                        sum += plane[(py + i) * stride + px - 1] as u32;
                    }
                    let shift = if n == 16 { 4 } else { 3 };
                    ((sum + (1 << (shift - 1))) >> shift) as u8
                }
                (false, false) => 128,
            };
            for r in 0..n {
                let row = base + r * stride;
                for c in 0..n {
                    plane[row + c] = dc;
                }
            }
        }
        V_PRED => {
            for r in 0..n {
                for c in 0..n {
                    plane[base + r * stride + c] = plane[(py - 1) * stride + px + c];
                }
            }
        }
        H_PRED => {
            for r in 0..n {
                let v = plane[(py + r) * stride + px - 1];
                let row = base + r * stride;
                for c in 0..n {
                    plane[row + c] = v;
                }
            }
        }
        TM_PRED => {
            let tl = plane[(py - 1) * stride + px - 1] as i32;
            for r in 0..n {
                let l = plane[(py + r) * stride + px - 1] as i32;
                let row = base + r * stride;
                for c in 0..n {
                    let a = plane[(py - 1) * stride + px + c] as i32;
                    plane[row + c] = clamp_u8(l + a - tl);
                }
            }
        }
        _ => {}
    }
}

#[inline]
fn avg2_u8(a: i32, b: i32) -> u8 {
    ((a + b + 1) >> 1) as u8
}

#[inline]
fn avg3_u8(a: i32, b: i32, c: i32) -> u8 {
    ((a + 2 * b + c + 2) >> 2) as u8
}

/// 4x4 Sub-block Intra Prediction (all 10 RFC 6386 Section 12.3 directional modes).
fn predict_4x4(
    plane: &mut [u8],
    stride: usize,
    px: usize,
    py: usize,
    sub_x: usize,
    sub_y: usize,
    mb_py: usize,
    mode: u8,
) {
    let tl = plane[(py - 1) * stride + px - 1] as i32;
    let l = [
        plane[py * stride + px - 1] as i32,
        plane[(py + 1) * stride + px - 1] as i32,
        plane[(py + 2) * stride + px - 1] as i32,
        plane[(py + 3) * stride + px - 1] as i32,
    ];
    let mut a = [0i32; 8];
    for i in 0..4 {
        a[i] = plane[(py - 1) * stride + px + i] as i32;
    }
    // RFC 6386 Section 12.3: for right-column subblocks (sub_x == 3, sub_y > 0),
    // above-right pixels `a[4..8]` come from the macroblock's top-right above row.
    if sub_x == 3 && sub_y > 0 {
        for i in 0..4 {
            a[4 + i] = plane[(mb_py - 1) * stride + px + 4 + i] as i32;
        }
    } else {
        for i in 0..4 {
            a[4 + i] = plane[(py - 1) * stride + px + 4 + i] as i32;
        }
    }

    let base = py * stride + px;
    let mut set = |r: usize, c: usize, v: u8| {
        plane[base + r * stride + c] = v;
    };

    match mode {
        B_DC_PRED => {
            let sum = a[0] + a[1] + a[2] + a[3] + l[0] + l[1] + l[2] + l[3];
            let dc = ((sum + 4) >> 3) as u8;
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, dc);
                }
            }
        }
        B_TM_PRED => {
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, clamp_u8(l[r] + a[c] - tl));
                }
            }
        }
        B_VE_PRED => {
            let v0 = avg3_u8(tl, a[0], a[1]);
            let v1 = avg3_u8(a[0], a[1], a[2]);
            let v2 = avg3_u8(a[1], a[2], a[3]);
            let v3 = avg3_u8(a[2], a[3], a[4]);
            for r in 0..4 {
                set(r, 0, v0);
                set(r, 1, v1);
                set(r, 2, v2);
                set(r, 3, v3);
            }
        }
        B_HE_PRED => {
            let h = [
                avg3_u8(tl, l[0], l[1]),
                avg3_u8(l[0], l[1], l[2]),
                avg3_u8(l[1], l[2], l[3]),
                avg3_u8(l[2], l[3], l[3]),
            ];
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, h[r]);
                }
            }
        }
        B_LD_PRED => {
            let p0 = avg3_u8(a[0], a[1], a[2]);
            let p1 = avg3_u8(a[1], a[2], a[3]);
            let p2 = avg3_u8(a[2], a[3], a[4]);
            let p3 = avg3_u8(a[3], a[4], a[5]);
            let p4 = avg3_u8(a[4], a[5], a[6]);
            let p5 = avg3_u8(a[5], a[6], a[7]);
            let p6 = avg3_u8(a[6], a[7], a[7]);
            let rows = [[p0, p1, p2, p3], [p1, p2, p3, p4], [p2, p3, p4, p5], [p3, p4, p5, p6]];
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, rows[r][c]);
                }
            }
        }
        B_RD_PRED => {
            let p0 = avg3_u8(l[0], tl, a[0]);
            let p1 = avg3_u8(tl, a[0], a[1]);
            let p2 = avg3_u8(a[0], a[1], a[2]);
            let p3 = avg3_u8(a[1], a[2], a[3]);
            let p4 = avg3_u8(l[1], l[0], tl);
            let p5 = avg3_u8(l[2], l[1], l[0]);
            let p6 = avg3_u8(l[3], l[2], l[1]);
            let rows = [[p0, p1, p2, p3], [p4, p0, p1, p2], [p5, p4, p0, p1], [p6, p5, p4, p0]];
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, rows[r][c]);
                }
            }
        }
        B_VR_PRED => {
            let p0 = avg2_u8(tl, a[0]);
            let p1 = avg2_u8(a[0], a[1]);
            let p2 = avg2_u8(a[1], a[2]);
            let p3 = avg2_u8(a[2], a[3]);
            let p4 = avg3_u8(l[0], tl, a[0]);
            let p5 = avg3_u8(tl, a[0], a[1]);
            let p6 = avg3_u8(a[0], a[1], a[2]);
            let p7 = avg3_u8(a[1], a[2], a[3]);
            let p8 = avg3_u8(l[1], l[0], tl);
            let p9 = avg3_u8(l[2], l[1], l[0]);
            let rows = [[p0, p1, p2, p3], [p4, p5, p6, p7], [p8, p0, p1, p2], [p9, p4, p5, p6]];
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, rows[r][c]);
                }
            }
        }
        B_VL_PRED => {
            let p0 = avg2_u8(a[0], a[1]);
            let p1 = avg2_u8(a[1], a[2]);
            let p2 = avg2_u8(a[2], a[3]);
            let p3 = avg2_u8(a[3], a[4]);
            let p4 = avg3_u8(a[0], a[1], a[2]);
            let p5 = avg3_u8(a[1], a[2], a[3]);
            let p6 = avg3_u8(a[2], a[3], a[4]);
            let p7 = avg3_u8(a[3], a[4], a[5]);
            let p8 = avg3_u8(a[4], a[5], a[6]);
            let p9 = avg3_u8(a[5], a[6], a[7]);
            let rows = [[p0, p1, p2, p3], [p4, p5, p6, p7], [p1, p2, p3, p8], [p5, p6, p7, p9]];
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, rows[r][c]);
                }
            }
        }
        B_HD_PRED => {
            let p0 = avg2_u8(l[0], tl);
            let p1 = avg3_u8(l[0], tl, a[0]);
            let p2 = avg3_u8(tl, a[0], a[1]);
            let p3 = avg3_u8(a[0], a[1], a[2]);
            let p4 = avg2_u8(l[1], l[0]);
            let p5 = avg3_u8(l[1], l[0], tl);
            let p6 = avg2_u8(l[2], l[1]);
            let p7 = avg3_u8(l[2], l[1], l[0]);
            let p8 = avg2_u8(l[3], l[2]);
            let p9 = avg3_u8(l[3], l[2], l[1]);
            let rows = [[p0, p1, p2, p3], [p4, p5, p0, p1], [p6, p7, p4, p5], [p8, p9, p6, p7]];
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, rows[r][c]);
                }
            }
        }
        B_HU_PRED => {
            let p0 = avg2_u8(l[0], l[1]);
            let p1 = avg3_u8(l[0], l[1], l[2]);
            let p2 = avg2_u8(l[1], l[2]);
            let p3 = avg3_u8(l[1], l[2], l[3]);
            let p4 = avg2_u8(l[2], l[3]);
            let p5 = avg3_u8(l[2], l[3], l[3]);
            let p6 = l[3] as u8;
            let rows = [[p0, p1, p2, p3], [p2, p3, p4, p5], [p4, p5, p6, p6], [p6, p6, p6, p6]];
            for r in 0..4 {
                for c in 0..4 {
                    set(r, c, rows[r][c]);
                }
            }
        }
        _ => {}
    }
}

// ============================================================================
// RFC 6386 Section 15 — In-Loop Deblocking Filter (Simple & Normal)
// ============================================================================

#[inline]
fn simple_filter_segment(plane: &mut [u8], pos: usize, step: usize, b_limit: i32) {
    let p1 = plane[pos - 2 * step] as i32;
    let p0 = plane[pos - step] as i32;
    let q0 = plane[pos] as i32;
    let q1 = plane[pos + step] as i32;
    if (p0 - q0).abs() * 2 + ((p1 - q1).abs() >> 1) <= b_limit {
        let f = clamp_i8(3 * (q0 - p0) + clamp_i8(p1 - q1));
        let f1 = clamp_i8(f + 4) >> 3;
        let f2 = clamp_i8(f + 3) >> 3;
        plane[pos - step] = clamp_u8(p0 + f2);
        plane[pos] = clamp_u8(q0 - f1);
    }
}

#[inline]
fn normal_filter_common(
    plane: &mut [u8],
    pos: usize,
    step: usize,
    b_limit: i32,
    i_limit: i32,
    hev_thresh: i32,
    is_mb_edge: bool,
) {
    let p3 = plane[pos - 4 * step] as i32;
    let p2 = plane[pos - 3 * step] as i32;
    let p1 = plane[pos - 2 * step] as i32;
    let p0 = plane[pos - step] as i32;
    let q0 = plane[pos] as i32;
    let q1 = plane[pos + step] as i32;
    let q2 = plane[pos + 2 * step] as i32;
    let q3 = plane[pos + 3 * step] as i32;

    if (p0 - q0).abs() * 2 + ((p1 - q1).abs() >> 1) > b_limit
        || (p3 - p2).abs() > i_limit
        || (p2 - p1).abs() > i_limit
        || (p1 - p0).abs() > i_limit
        || (q3 - q2).abs() > i_limit
        || (q2 - q1).abs() > i_limit
        || (q1 - q0).abs() > i_limit
    {
        return;
    }

    let hev = (p1 - p0).abs() > hev_thresh || (q1 - q0).abs() > hev_thresh;
    if is_mb_edge && !hev {
        let w = clamp_i8(clamp_i8(p1 - q1) + 3 * (q0 - p0));
        let a27 = (27 * w + 63) >> 7;
        let a18 = (18 * w + 63) >> 7;
        let a9 = (9 * w + 63) >> 7;
        plane[pos - 3 * step] = clamp_u8(p2 + a9);
        plane[pos - 2 * step] = clamp_u8(p1 + a18);
        plane[pos - step] = clamp_u8(p0 + a27);
        plane[pos] = clamp_u8(q0 - a27);
        plane[pos + step] = clamp_u8(q1 - a18);
        plane[pos + 2 * step] = clamp_u8(q2 - a9);
    } else {
        let outer = if hev { clamp_i8(p1 - q1) } else { 0 };
        let f = clamp_i8(3 * (q0 - p0) + outer);
        let f1 = clamp_i8(f + 4) >> 3;
        let f2 = clamp_i8(f + 3) >> 3;
        plane[pos - step] = clamp_u8(p0 + f2);
        plane[pos] = clamp_u8(q0 - f1);
        if !hev {
            let a = (f1 + 1) >> 1;
            plane[pos - 2 * step] = clamp_u8(p1 + a);
            plane[pos + step] = clamp_u8(q1 - a);
        }
    }
}

fn filter_edge(
    plane: &mut [u8],
    start: usize,
    edge_step: usize,
    orth_step: usize,
    count: usize,
    use_simple: bool,
    b_limit: i32,
    i_limit: i32,
    hev_thresh: i32,
    is_mb_edge: bool,
) {
    for k in 0..count {
        let pos = start + k * edge_step;
        if use_simple {
            simple_filter_segment(plane, pos, orth_step, b_limit);
        } else {
            normal_filter_common(plane, pos, orth_step, b_limit, i_limit, hev_thresh, is_mb_edge);
        }
    }
}

/// Decodes a VP8 lossy keyframe chunk (`"VP8 "`) into an opaque ARGB `ImageBuffer`.
pub fn decode_vp8_chunk(data: &[u8]) -> Result<ImageBuffer, &'static str> {
    if data.len() < 10 {
        return Err("Truncated VP8 keyframe header");
    }
    let tag = (data[0] as u32) | ((data[1] as u32) << 8) | ((data[2] as u32) << 16);
    let is_keyframe = (tag & 1) == 0;
    if !is_keyframe {
        return Err("VP8 chunk is not a keyframe");
    }
    let first_part_size = ((tag >> 5) & 0x7FFFF) as usize;
    if data[3] != 0x9D || data[4] != 0x01 || data[5] != 0x2A {
        return Err("Invalid VP8 keyframe start code");
    }
    let width = (u16::from_le_bytes([data[6], data[7]]) & 0x3FFF) as u32;
    let height = (u16::from_le_bytes([data[8], data[9]]) & 0x3FFF) as u32;
    if width == 0 || height == 0 || width > MAX_VP8_DIM || height > MAX_VP8_DIM {
        return Err("VP8 dimensions out of supported range");
    }
    if 10 + first_part_size > data.len() {
        return Err("VP8 first partition extends past chunk end");
    }

    let mut bd = BoolDecoder::new(&data[10..10 + first_part_size]);

    // 1. Color space & clamping (keyframe only)
    let _color_space = bd.read_bit();
    let _clamping = bd.read_bit();

    // 2. Segmentation header
    let seg_enabled = bd.read_bit();
    let mut seg_update_map = false;
    let mut seg_abs = false;
    let mut seg_quant = [0i32; 4];
    let mut seg_lf = [0i32; 4];
    let mut seg_probs = [255u8; 3];
    if seg_enabled {
        seg_update_map = bd.read_bit();
        let update_data = bd.read_bit();
        if update_data {
            seg_abs = bd.read_bit();
            for q in seg_quant.iter_mut() {
                *q = bd.read_maybe_signed(7);
            }
            for l in seg_lf.iter_mut() {
                *l = bd.read_maybe_signed(6);
            }
        }
        if seg_update_map {
            for p in seg_probs.iter_mut() {
                *p = if bd.read_bit() { bd.read_uint(8) as u8 } else { 255 };
            }
        }
    }

    // 3. Loop filter header
    let lf_simple = bd.read_bit();
    let lf_level = bd.read_uint(6) as i32;
    let lf_sharpness = bd.read_uint(3) as i32;
    let lf_delta_enabled = bd.read_bit();
    let mut lf_ref_delta = [0i32; 4];
    let mut lf_mode_delta = [0i32; 4];
    if lf_delta_enabled && bd.read_bit() {
        for r in lf_ref_delta.iter_mut() {
            *r = bd.read_maybe_signed(6);
        }
        for m in lf_mode_delta.iter_mut() {
            *m = bd.read_maybe_signed(6);
        }
    }

    // 4. Token partitions (1, 2, 4, or 8)
    let num_parts = 1usize << (bd.read_uint(2) as usize);
    let mut part_start = 10 + first_part_size;
    let size_table_bytes = 3 * (num_parts - 1);
    if part_start + size_table_bytes > data.len() {
        return Err("Truncated VP8 token partition table");
    }
    let mut part_sizes = [0usize; 8];
    for i in 0..(num_parts - 1) {
        let o = part_start + i * 3;
        part_sizes[i] =
            (data[o] as usize) | ((data[o + 1] as usize) << 8) | ((data[o + 2] as usize) << 16);
    }
    part_start += size_table_bytes;
    let mut token_decoders: Vec<BoolDecoder<'_>> = Vec::with_capacity(num_parts);
    let mut cur = part_start;
    for i in 0..num_parts {
        let end = if i + 1 == num_parts {
            data.len()
        } else {
            cur.saturating_add(part_sizes[i]).min(data.len())
        };
        token_decoders.push(BoolDecoder::new(&data[cur.min(data.len())..end]));
        cur = end;
    }

    // 5. Quantizer indices
    let base_q = bd.read_uint(7) as i32;
    let y1_dc_delta = bd.read_maybe_signed(4);
    let y2_dc_delta = bd.read_maybe_signed(4);
    let y2_ac_delta = bd.read_maybe_signed(4);
    let uv_dc_delta = bd.read_maybe_signed(4);
    let uv_ac_delta = bd.read_maybe_signed(4);

    let mut dqf = [DequantFactors {
        y_dc: 4,
        y_ac: 4,
        y2_dc: 8,
        y2_ac: 8,
        uv_dc: 4,
        uv_ac: 4,
    }; 4];
    for seg in 0..4 {
        let q = if seg_enabled {
            if seg_abs {
                seg_quant[seg]
            } else {
                base_q + seg_quant[seg]
            }
        } else {
            base_q
        };
        let clamp_q = |v: i32| v.clamp(0, 127) as usize;
        dqf[seg] = DequantFactors {
            y_dc: DC_QLOOKUP[clamp_q(q + y1_dc_delta)],
            y_ac: AC_QLOOKUP[clamp_q(q)],
            y2_dc: DC_QLOOKUP[clamp_q(q + y2_dc_delta)] * 2,
            y2_ac: (((AC_QLOOKUP[clamp_q(q + y2_ac_delta)] as i32) * 155) / 100).max(8) as i16,
            uv_dc: DC_QLOOKUP[clamp_q(q + uv_dc_delta)].min(132),
            uv_ac: AC_QLOOKUP[clamp_q(q + uv_ac_delta)],
        };
    }

    // 6. Refresh entropy probs (keyframe)
    let _refresh_entropy = bd.read_bit();

    // 7. Token probability updates (heap-allocated copy of DEFAULT_COEFF_PROBS)
    let mut coeff_probs = alloc::boxed::Box::new(DEFAULT_COEFF_PROBS);
    for i in 0..4 {
        for j in 0..8 {
            for k in 0..3 {
                for l in 0..11 {
                    if bd.read_bool(COEFF_UPDATE_PROBS[i][j][k][l]) {
                        coeff_probs[i][j][k][l] = bd.read_uint(8) as u8;
                    }
                }
            }
        }
    }

    // 8. Macroblock skip coefficient flag
    let mb_no_skip_coeff = bd.read_bit();
    let prob_skip_false = if mb_no_skip_coeff {
        bd.read_uint(8) as u8
    } else {
        0
    };

    // 9. Decode Macroblock Headers (Partition 0)
    let mb_w = ((width as usize) + 15) / 16;
    let mb_h = ((height as usize) + 15) / 16;
    let mut mbs = vec![MbInfo::default(); mb_w * mb_h];
    let mut above_bmodes = vec![B_DC_PRED; mb_w * 4];

    for mb_y in 0..mb_h {
        let mut left_bmodes = [B_DC_PRED; 4];
        for mb_x in 0..mb_w {
            let mut info = MbInfo::default();
            if seg_enabled && seg_update_map {
                info.segment_id = bd.read_tree(&SEGMENT_TREE, &seg_probs);
            }
            if mb_no_skip_coeff {
                info.skip_coeff = bd.read_bool(prob_skip_false);
            }
            info.y_mode = bd.read_tree(&KF_YMODE_TREE, &KF_YMODE_PROB);
            if info.y_mode == B_PRED {
                for sy in 0..4 {
                    for sx in 0..4 {
                        let a_mode = above_bmodes[mb_x * 4 + sx] as usize;
                        let l_mode = left_bmodes[sy] as usize;
                        let bm = bd.read_tree(&BMODE_TREE, &KF_BMODE_PROB[a_mode][l_mode]);
                        info.b_modes[sy * 4 + sx] = bm;
                        above_bmodes[mb_x * 4 + sx] = bm;
                        left_bmodes[sy] = bm;
                    }
                }
            } else {
                let mapped = match info.y_mode {
                    V_PRED => B_VE_PRED,
                    H_PRED => B_HE_PRED,
                    TM_PRED => B_TM_PRED,
                    _ => B_DC_PRED,
                };
                for k in 0..4 {
                    above_bmodes[mb_x * 4 + k] = mapped;
                    left_bmodes[k] = mapped;
                }
            }
            info.uv_mode = bd.read_tree(&UV_MODE_TREE, &KF_UV_MODE_PROB);
            mbs[mb_y * mb_w + mb_x] = info;
        }
    }

    // 10. Allocate bordered Y, U, V planes (`+1` top/left border, `+4` right border for Y `B_LD`/`B_VL`).
    let y_stride = mb_w * 16 + 1 + 4;
    let y_rows = mb_h * 16 + 1;
    let uv_stride = mb_w * 8 + 1;
    let uv_rows = mb_h * 8 + 1;

    let mut y_plane = vec![128u8; y_stride * y_rows];
    let mut u_plane = vec![128u8; uv_stride * uv_rows];
    let mut v_plane = vec![128u8; uv_stride * uv_rows];

    // Pre-fill top border (`y = 0`) with 127 and left border (`x = 0, y >= 1`) with 129 per RFC 6386.
    for x in 0..y_stride {
        y_plane[x] = 127;
    }
    for y in 1..y_rows {
        y_plane[y * y_stride] = 129;
    }
    for x in 0..uv_stride {
        u_plane[x] = 127;
        v_plane[x] = 127;
    }
    for y in 1..uv_rows {
        u_plane[y * uv_stride] = 129;
        v_plane[y * uv_stride] = 129;
    }

    // Non-zero token context trackers: `[y0, y1, y2, y3, u0, u1, v0, v1, y2]`
    let mut above_nz = vec![[0u8; 9]; mb_w];

    // 11. Reconstruct Macroblocks (Token Decode + Intra Prediction + IDCT/IWHT)
    for mb_y in 0..mb_h {
        let mut left_nz = [0u8; 9];
        let td = &mut token_decoders[mb_y % num_parts];

        for mb_x in 0..mb_w {
            let mb = &mut mbs[mb_y * mb_w + mb_x];
            let dq = dqf[(mb.segment_id as usize).min(3)];
            let has_y2 = mb.y_mode != B_PRED;

            let mut y2_dc = [0i16; 16];
            let mut y_blocks = [[0i16; 16]; 16];
            let mut u_blocks = [[0i16; 16]; 4];
            let mut v_blocks = [[0i16; 16]; 4];
            let mut any_nz = false;

            if mb.skip_coeff {
                for k in 0..8 {
                    left_nz[k] = 0;
                    above_nz[mb_x][k] = 0;
                }
                if has_y2 {
                    left_nz[8] = 0;
                    above_nz[mb_x][8] = 0;
                }
            } else {
                // Y2 block (16x16 DC transform)
                if has_y2 {
                    let mut raw_y2 = [0i16; 16];
                    let ctx = (left_nz[8] + above_nz[mb_x][8]) as usize;
                    let nz = decode_block_tokens(
                        td,
                        &coeff_probs,
                        1,
                        0,
                        ctx,
                        dq.y2_dc,
                        dq.y2_ac,
                        &mut raw_y2,
                    );
                    let f = nz as u8;
                    left_nz[8] = f;
                    above_nz[mb_x][8] = f;
                    if nz {
                        y2_dc = iwht4x4(&raw_y2);
                        any_nz = true;
                    }
                }

                // 16x Y 4x4 blocks
                let (y_plane_type, y_start) = if has_y2 { (0usize, 1usize) } else { (3usize, 0usize) };
                for sy in 0..4 {
                    for sx in 0..4 {
                        let b = sy * 4 + sx;
                        let ctx = (left_nz[sy] + above_nz[mb_x][sx]) as usize;
                        let nz = decode_block_tokens(
                            td,
                            &coeff_probs,
                            y_plane_type,
                            y_start,
                            ctx,
                            dq.y_dc,
                            dq.y_ac,
                            &mut y_blocks[b],
                        );
                        let f = nz as u8;
                        left_nz[sy] = f;
                        above_nz[mb_x][sx] = f;
                        if has_y2 {
                            y_blocks[b][0] = y2_dc[b];
                        }
                        if nz || y_blocks[b][0] != 0 {
                            any_nz = true;
                        }
                    }
                }

                // 4x U 4x4 blocks
                for sy in 0..2 {
                    for sx in 0..2 {
                        let b = sy * 2 + sx;
                        let ctx = (left_nz[4 + sy] + above_nz[mb_x][4 + sx]) as usize;
                        let nz = decode_block_tokens(
                            td,
                            &coeff_probs,
                            2,
                            0,
                            ctx,
                            dq.uv_dc,
                            dq.uv_ac,
                            &mut u_blocks[b],
                        );
                        let f = nz as u8;
                        left_nz[4 + sy] = f;
                        above_nz[mb_x][4 + sx] = f;
                        if nz {
                            any_nz = true;
                        }
                    }
                }

                // 4x V 4x4 blocks
                for sy in 0..2 {
                    for sx in 0..2 {
                        let b = sy * 2 + sx;
                        let ctx = (left_nz[6 + sy] + above_nz[mb_x][6 + sx]) as usize;
                        let nz = decode_block_tokens(
                            td,
                            &coeff_probs,
                            2,
                            0,
                            ctx,
                            dq.uv_dc,
                            dq.uv_ac,
                            &mut v_blocks[b],
                        );
                        let f = nz as u8;
                        left_nz[6 + sy] = f;
                        above_nz[mb_x][6 + sx] = f;
                        if nz {
                            any_nz = true;
                        }
                    }
                }
            }
            mb.has_non_zero = any_nz;

            // Reconstruct Luma (Y)
            let y_px = mb_x * 16 + 1;
            let y_py = mb_y * 16 + 1;
            if mb.y_mode == B_PRED {
                for sy in 0..4 {
                    for sx in 0..4 {
                        let b = sy * 4 + sx;
                        let sx_px = y_px + sx * 4;
                        let sy_py = y_py + sy * 4;
                        predict_4x4(
                            &mut y_plane,
                            y_stride,
                            sx_px,
                            sy_py,
                            sx,
                            sy,
                            y_py,
                            mb.b_modes[b],
                        );
                        idct4x4_add(&mut y_plane, y_stride, sy_py * y_stride + sx_px, &y_blocks[b]);
                    }
                }
            } else {
                predict_nxn(
                    &mut y_plane,
                    y_stride,
                    y_px,
                    y_py,
                    16,
                    mb.y_mode,
                    mb_x > 0,
                    mb_y > 0,
                );
                for sy in 0..4 {
                    for sx in 0..4 {
                        let b = sy * 4 + sx;
                        let off = (y_py + sy * 4) * y_stride + (y_px + sx * 4);
                        idct4x4_add(&mut y_plane, y_stride, off, &y_blocks[b]);
                    }
                }
            }

            // Replicate rightmost column of this macroblock row into the 4-pixel right margin
            // when on the final macroblock column (needed by `B_LD`/`B_VL` on row `mb_y + 1`).
            if mb_x + 1 == mb_w {
                let last_col = mb_w * 16;
                for r in 0..16 {
                    let row = (y_py + r) * y_stride;
                    let edge = y_plane[row + last_col];
                    for k in 1..=4 {
                        y_plane[row + last_col + k] = edge;
                    }
                }
            }

            // Reconstruct Chroma (U & V)
            let uv_px = mb_x * 8 + 1;
            let uv_py = mb_y * 8 + 1;
            predict_nxn(
                &mut u_plane,
                uv_stride,
                uv_px,
                uv_py,
                8,
                mb.uv_mode,
                mb_x > 0,
                mb_y > 0,
            );
            predict_nxn(
                &mut v_plane,
                uv_stride,
                uv_px,
                uv_py,
                8,
                mb.uv_mode,
                mb_x > 0,
                mb_y > 0,
            );
            for sy in 0..2 {
                for sx in 0..2 {
                    let b = sy * 2 + sx;
                    let off = (uv_py + sy * 4) * uv_stride + (uv_px + sx * 4);
                    idct4x4_add(&mut u_plane, uv_stride, off, &u_blocks[b]);
                    idct4x4_add(&mut v_plane, uv_stride, off, &v_blocks[b]);
                }
            }
        }
    }

    // 12. In-Loop Deblocking Filter (RFC 6386 Section 15)
    if lf_level > 0 {
        for mb_y in 0..mb_h {
            for mb_x in 0..mb_w {
                let mb = mbs[mb_y * mb_w + mb_x];
                let mut lvl = lf_level;
                if seg_enabled {
                    let s = (mb.segment_id as usize).min(3);
                    lvl = if seg_abs { seg_lf[s] } else { lvl + seg_lf[s] };
                }
                lvl = lvl.clamp(0, 63);
                if lf_delta_enabled {
                    // Keyframes are all INTRA_FRAME (ref_delta[0]); B_PRED adds mode_delta[0].
                    lvl += lf_ref_delta[0];
                    if mb.y_mode == B_PRED {
                        lvl += lf_mode_delta[0];
                    }
                    lvl = lvl.clamp(0, 63);
                }
                if lvl == 0 {
                    continue;
                }

                let mut i_limit = lvl;
                if lf_sharpness > 0 {
                    i_limit >>= if lf_sharpness > 4 { 2 } else { 1 };
                    let cap = 9 - lf_sharpness;
                    if i_limit > cap {
                        i_limit = cap;
                    }
                }
                if i_limit == 0 {
                    i_limit = 1;
                }
                let hev_thresh = if lvl >= 40 {
                    2
                } else if lvl >= 15 {
                    1
                } else {
                    0
                };
                let mb_blimit = (lvl + 2) * 2 + i_limit;
                let sub_blimit = lvl * 2 + i_limit;
                let do_sub = mb.has_non_zero || mb.y_mode == B_PRED;

                let y_px = mb_x * 16 + 1;
                let y_py = mb_y * 16 + 1;
                let uv_px = mb_x * 8 + 1;
                let uv_py = mb_y * 8 + 1;

                // Vertical macroblock edge (left)
                if mb_x > 0 {
                    filter_edge(
                        &mut y_plane,
                        y_py * y_stride + y_px,
                        y_stride,
                        1,
                        16,
                        lf_simple,
                        mb_blimit,
                        i_limit,
                        hev_thresh,
                        true,
                    );
                    if !lf_simple {
                        filter_edge(
                            &mut u_plane,
                            uv_py * uv_stride + uv_px,
                            uv_stride,
                            1,
                            8,
                            false,
                            mb_blimit,
                            i_limit,
                            hev_thresh,
                            true,
                        );
                        filter_edge(
                            &mut v_plane,
                            uv_py * uv_stride + uv_px,
                            uv_stride,
                            1,
                            8,
                            false,
                            mb_blimit,
                            i_limit,
                            hev_thresh,
                            true,
                        );
                    }
                }
                // Vertical internal subblock edges
                if do_sub {
                    for s in [4usize, 8, 12] {
                        filter_edge(
                            &mut y_plane,
                            y_py * y_stride + y_px + s,
                            y_stride,
                            1,
                            16,
                            lf_simple,
                            sub_blimit,
                            i_limit,
                            hev_thresh,
                            false,
                        );
                    }
                    if !lf_simple {
                        filter_edge(
                            &mut u_plane,
                            uv_py * uv_stride + uv_px + 4,
                            uv_stride,
                            1,
                            8,
                            false,
                            sub_blimit,
                            i_limit,
                            hev_thresh,
                            false,
                        );
                        filter_edge(
                            &mut v_plane,
                            uv_py * uv_stride + uv_px + 4,
                            uv_stride,
                            1,
                            8,
                            false,
                            sub_blimit,
                            i_limit,
                            hev_thresh,
                            false,
                        );
                    }
                }
                // Horizontal macroblock edge (top)
                if mb_y > 0 {
                    filter_edge(
                        &mut y_plane,
                        y_py * y_stride + y_px,
                        1,
                        y_stride,
                        16,
                        lf_simple,
                        mb_blimit,
                        i_limit,
                        hev_thresh,
                        true,
                    );
                    if !lf_simple {
                        filter_edge(
                            &mut u_plane,
                            uv_py * uv_stride + uv_px,
                            1,
                            uv_stride,
                            8,
                            false,
                            mb_blimit,
                            i_limit,
                            hev_thresh,
                            true,
                        );
                        filter_edge(
                            &mut v_plane,
                            uv_py * uv_stride + uv_px,
                            1,
                            uv_stride,
                            8,
                            false,
                            mb_blimit,
                            i_limit,
                            hev_thresh,
                            true,
                        );
                    }
                }
                // Horizontal internal subblock edges
                if do_sub {
                    for s in [4usize, 8, 12] {
                        filter_edge(
                            &mut y_plane,
                            (y_py + s) * y_stride + y_px,
                            1,
                            y_stride,
                            16,
                            lf_simple,
                            sub_blimit,
                            i_limit,
                            hev_thresh,
                            false,
                        );
                    }
                    if !lf_simple {
                        filter_edge(
                            &mut u_plane,
                            (uv_py + 4) * uv_stride + uv_px,
                            1,
                            uv_stride,
                            8,
                            false,
                            sub_blimit,
                            i_limit,
                            hev_thresh,
                            false,
                        );
                        filter_edge(
                            &mut v_plane,
                            (uv_py + 4) * uv_stride + uv_px,
                            1,
                            uv_stride,
                            8,
                            false,
                            sub_blimit,
                            i_limit,
                            hev_thresh,
                            false,
                        );
                    }
                }
            }
        }
    }

    // 13. BT.601 Fixed-Point YUV 4:2:0 -> ARGB Conversion (matching libwebp exact coefficients).
    let w = width as usize;
    let h = height as usize;
    let mut pixels = vec![0xFF00_0000u32; w * h];
    for y in 0..h {
        let y_row = (y + 1) * y_stride + 1;
        let uv_row = ((y >> 1) + 1) * uv_stride + 1;
        let dst_row = y * w;
        for x in 0..w {
            let yv = (y_plane[y_row + x] as i32) - 16;
            let uv = (u_plane[uv_row + (x >> 1)] as i32) - 128;
            let vv = (v_plane[uv_row + (x >> 1)] as i32) - 128;
            let c = 19077 * yv;
            let r = ((c + 26149 * vv + 8192) >> 14).clamp(0, 255) as u32;
            let g = ((c - 6419 * uv - 13320 * vv + 8192) >> 14).clamp(0, 255) as u32;
            let b = ((c + 33050 * uv + 8192) >> 14).clamp(0, 255) as u32;
            pixels[dst_row + x] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
        }
    }

    Ok(ImageBuffer {
        width,
        height,
        orig_width: width,
        orig_height: height,
        format: ImageFormat::WebP,
        has_alpha: false,
        pixels,
    })
}
