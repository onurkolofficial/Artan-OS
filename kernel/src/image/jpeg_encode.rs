//! # Zero-Dependency Pure-Integer Baseline JPEG Encoder (`kernel/src/image/jpeg_encode.rs`)
//!
//! Encodes framebuffer regions or RGB24 buffers into standards-compliant
//! **ITU-T T.81 / JFIF Baseline Sequential (`SOF0`, 4:2:0)** JPEG bitstreams
//! with zero external crates and zero floating-point arithmetic.
//!
//! Used by the Artan OS MJPEG `.avi` Screen Recorder so recorded videos achieve
//! ~40–60× compression over raw RGB while playing natively both inside Artan OS
//! (`jpeg.rs`) and in VLC / FFmpeg / Windows Media Player.

use alloc::vec;
use alloc::vec::Vec;
use artan_shared::PixelFormat;

/// Standard ITU-T T.81 Annex K luminance quantization table (natural 8×8 order).
#[rustfmt::skip]
const STD_LUMA_Q: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61,
    12, 12, 14, 19, 26, 58, 60, 55,
    14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62,
    18, 22, 37, 56, 68, 109, 103, 77,
    24, 35, 55, 64, 81, 104, 113, 92,
    49, 64, 78, 87, 103, 121, 120, 101,
    72, 92, 95, 98, 112, 100, 103, 99,
];

/// Standard ITU-T T.81 Annex K chrominance quantization table (natural 8×8 order).
#[rustfmt::skip]
const STD_CHROMA_Q: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99,
    18, 21, 26, 66, 99, 99, 99, 99,
    24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99,
];

/// Zig-zag scan index `0..64` -> natural `row * 8 + col`.
#[rustfmt::skip]
const ZIGZAG: [usize; 64] = [
     0,  1,  8, 16,  9,  2,  3, 10,
    17, 24, 32, 25, 18, 11,  4,  5,
    12, 19, 26, 33, 40, 48, 41, 34,
    27, 20, 13,  6,  7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36,
    29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46,
    53, 60, 61, 54, 47, 55, 62, 63,
];

// Standard ITU-T T.81 Annex K Huffman tables (DC/AC Luminance & Chrominance)
const DC_LUMA_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
const DC_LUMA_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

const DC_CHROMA_BITS: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
const DC_CHROMA_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

const AC_LUMA_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125];
#[rustfmt::skip]
const AC_LUMA_VALS: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12,
    0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
    0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16,
    0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39,
    0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59,
    0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79,
    0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98,
    0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
    0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6,
    0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5,
    0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4,
    0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
    0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea,
    0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

const AC_CHROMA_BITS: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119];
#[rustfmt::skip]
const AC_CHROMA_VALS: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21,
    0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
    0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91,
    0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0,
    0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34,
    0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
    0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38,
    0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58,
    0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
    0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78,
    0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96,
    0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5,
    0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4,
    0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
    0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2,
    0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda,
    0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9,
    0xea, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8,
    0xf9, 0xfa,
];

/// Fixed-point 1D 8-point orthonormal DCT matrix `C[k][n] = round(alpha(k) * cos((2n+1)k*pi/16) * 4096)`.
/// `alpha(0) = sqrt(1/8) = 0.353553`, `alpha(k>0) = sqrt(2/8) = 0.5`.
#[rustfmt::skip]
const DCT_MAT: [[i32; 8]; 8] = [
    [ 1448,  1448,  1448,  1448,  1448,  1448,  1448,  1448],
    [ 2009,  1703,  1138,   400,  -400, -1138, -1703, -2009],
    [ 1892,   784,  -784, -1892, -1892,  -784,   784,  1892],
    [ 1703,  -400, -2009, -1138,  1138,  2009,   400, -1703],
    [ 1448, -1448, -1448,  1448,  1448, -1448, -1448,  1448],
    [ 1138, -2009,   400,  1703, -1703,  -400,  2009, -1138],
    [  784, -1892,  1892,  -784,  -784,  1892, -1892,   784],
    [  400, -1138,  1703, -2009,  2009, -1703,  1138,  -400],
];

struct HuffLut {
    code: [u16; 256],
    len: [u8; 256],
}

impl HuffLut {
    fn build(bits: &[u8; 16], vals: &[u8]) -> Self {
        let mut lut = Self {
            code: [0; 256],
            len: [0; 256],
        };
        let mut code: u16 = 0;
        let mut idx = 0usize;
        for bit_len in 1..=16u8 {
            let cnt = bits[(bit_len - 1) as usize] as usize;
            for _ in 0..cnt {
                let sym = vals[idx] as usize;
                lut.code[sym] = code;
                lut.len[sym] = bit_len;
                code = code.wrapping_add(1);
                idx += 1;
            }
            code <<= 1;
        }
        lut
    }
}

struct BitWriter<'a> {
    out: &'a mut Vec<u8>,
    buf: u32,
    bits: u8,
}

impl<'a> BitWriter<'a> {
    fn new(out: &'a mut Vec<u8>) -> Self {
        Self {
            out,
            buf: 0,
            bits: 0,
        }
    }

    #[inline]
    fn write_bits(&mut self, val: u16, nbits: u8) {
        if nbits == 0 {
            return;
        }
        let mask = (1u32 << nbits) - 1;
        self.buf = (self.buf << nbits) | ((val as u32) & mask);
        self.bits += nbits;
        while self.bits >= 8 {
            self.bits -= 8;
            let b = ((self.buf >> self.bits) & 0xFF) as u8;
            self.out.push(b);
            if b == 0xFF {
                self.out.push(0x00); // JPEG byte stuffing
            }
        }
    }

    fn flush(&mut self) {
        if self.bits > 0 {
            let pad = 8 - self.bits;
            self.write_bits((1u16 << pad) - 1, pad);
        }
    }
}

fn scale_quant_table(base: &[u8; 64], quality: u8) -> [u8; 64] {
    let q = (quality as i32).clamp(10, 98);
    let scale = if q < 50 { 5000 / q } else { 200 - q * 2 };
    let mut out = [1u8; 64];
    for i in 0..64 {
        let v = ((base[i] as i32) * scale + 50) / 100;
        out[i] = v.clamp(1, 255) as u8;
    }
    out
}

/// Separable pure-integer 2D Forward DCT (`block` entries are level-shifted `-128..=127`).
/// Produces orthonormal JPEG coefficients ready for direct division by `quant[i]`.
fn fdct_8x8(block: &[i32; 64], out: &mut [i32; 64]) {
    let mut tmp = [0i32; 64];
    // 1. Row transform: `tmp[r][k] = (sum_n DCT_MAT[k][n] * block[r][n]) >> 12`
    for r in 0..8 {
        let row = r * 8;
        let x0 = block[row];
        let x1 = block[row + 1];
        let x2 = block[row + 2];
        let x3 = block[row + 3];
        let x4 = block[row + 4];
        let x5 = block[row + 5];
        let x6 = block[row + 6];
        let x7 = block[row + 7];
        for k in 0..8 {
            let m = &DCT_MAT[k];
            let s = m[0] * x0
                + m[1] * x1
                + m[2] * x2
                + m[3] * x3
                + m[4] * x4
                + m[5] * x5
                + m[6] * x6
                + m[7] * x7;
            tmp[row + k] = (s + 2048) >> 12;
        }
    }
    // 2. Column transform: `out[v][u] = (sum_r DCT_MAT[v][r] * tmp[r][u]) >> 12`
    for u in 0..8 {
        let c0 = tmp[u];
        let c1 = tmp[8 + u];
        let c2 = tmp[16 + u];
        let c3 = tmp[24 + u];
        let c4 = tmp[32 + u];
        let c5 = tmp[40 + u];
        let c6 = tmp[48 + u];
        let c7 = tmp[56 + u];
        for v in 0..8 {
            let m = &DCT_MAT[v];
            let s = m[0] * c0
                + m[1] * c1
                + m[2] * c2
                + m[3] * c3
                + m[4] * c4
                + m[5] * c5
                + m[6] * c6
                + m[7] * c7;
            // Rounding towards zero/nearest for signed values
            out[v * 8 + u] = if s >= 0 {
                (s + 2048) >> 12
            } else {
                -((-s + 2048) >> 12)
            };
        }
    }
}

#[inline]
fn category_and_bits(v: i32) -> (u8, u16) {
    let abs_v = if v < 0 { -v } else { v } as u32;
    if abs_v == 0 {
        return (0, 0);
    }
    let cat = (32 - abs_v.leading_zeros()) as u8;
    let bits = if v > 0 {
        v as u16
    } else {
        ((1i32 << cat) - 1 + v) as u16
    };
    (cat, bits)
}

fn encode_block(
    bw: &mut BitWriter<'_>,
    samples: &[i32; 64],
    quant: &[u8; 64],
    prev_dc: &mut i32,
    dc_lut: &HuffLut,
    ac_lut: &HuffLut,
) {
    let mut coeffs = [0i32; 64];
    fdct_8x8(samples, &mut coeffs);

    let mut zz = [0i32; 64];
    for i in 0..64 {
        let nat = ZIGZAG[i];
        let c = coeffs[nat];
        let q = quant[nat] as i32;
        zz[i] = if c >= 0 {
            (c + (q >> 1)) / q
        } else {
            -(((-c) + (q >> 1)) / q)
        };
    }

    // DC coefficient (differential)
    let diff = zz[0] - *prev_dc;
    *prev_dc = zz[0];
    let (dc_cat, dc_bits) = category_and_bits(diff);
    let sym = dc_cat as usize;
    bw.write_bits(dc_lut.code[sym], dc_lut.len[sym]);
    if dc_cat > 0 {
        bw.write_bits(dc_bits, dc_cat);
    }

    // AC coefficients (run-length encoded in zig-zag order)
    let mut last_nz = 63usize;
    while last_nz > 0 && zz[last_nz] == 0 {
        last_nz -= 1;
    }
    if last_nz == 0 {
        // EOB (`0x00`)
        bw.write_bits(ac_lut.code[0x00], ac_lut.len[0x00]);
        return;
    }

    let mut run = 0u8;
    for i in 1..=last_nz {
        let val = zz[i];
        if val == 0 {
            run += 1;
            if run == 16 {
                // ZRL (`0xF0`)
                bw.write_bits(ac_lut.code[0xF0], ac_lut.len[0xF0]);
                run = 0;
            }
        } else {
            let (ac_cat, ac_bits) = category_and_bits(val);
            let ac_sym = (((run as usize) << 4) | (ac_cat as usize)) & 0xFF;
            bw.write_bits(ac_lut.code[ac_sym], ac_lut.len[ac_sym]);
            bw.write_bits(ac_bits, ac_cat);
            run = 0;
        }
    }
    if last_nz < 63 {
        // EOB (`0x00`)
        bw.write_bits(ac_lut.code[0x00], ac_lut.len[0x00]);
    }
}

fn push_dht(out: &mut Vec<u8>, tc_th: u8, bits: &[u8; 16], vals: &[u8]) {
    let seg_len = (2 + 1 + 16 + vals.len()) as u16;
    out.extend_from_slice(&[0xFF, 0xC4]);
    out.extend_from_slice(&seg_len.to_be_bytes());
    out.push(tc_th);
    out.extend_from_slice(bits);
    out.extend_from_slice(vals);
}

fn push_dqt(out: &mut Vec<u8>, table_id: u8, quant_natural: &[u8; 64]) {
    out.extend_from_slice(&[0xFF, 0xDB, 0x00, 67, table_id]);
    for i in 0..64 {
        out.push(quant_natural[ZIGZAG[i]]);
    }
}

#[inline]
fn rgb_to_ycbcr_shifted(r: i32, g: i32, b: i32) -> (i32, i32, i32) {
    // ITU-R BT.601 fixed-point scaled by 256, already level-shifted by -128 -> [-128..127]
    let y = ((77 * r + 150 * g + 29 * b + 128) >> 8) - 128;
    let cb = (-43 * r - 85 * g + 128 * b + 128) >> 8;
    let cr = (128 * r - 107 * g - 21 * b + 128) >> 8;
    (y.clamp(-128, 127), cb.clamp(-128, 127), cr.clamp(-128, 127))
}

/// Encodes an RGB24 byte slice (`width * height * 3`) into a standard Baseline 4:2:0 JFIF JPEG.
pub fn encode_rgb_jpeg(rgb: &[u8], width: usize, height: usize, quality: u8) -> Vec<u8> {
    if width == 0 || height == 0 || rgb.len() < width * height * 3 {
        return Vec::new();
    }

    let q_y = scale_quant_table(&STD_LUMA_Q, quality);
    let q_c = scale_quant_table(&STD_CHROMA_Q, quality);
    let dc_y = HuffLut::build(&DC_LUMA_BITS, &DC_LUMA_VALS);
    let ac_y = HuffLut::build(&AC_LUMA_BITS, &AC_LUMA_VALS);
    let dc_c = HuffLut::build(&DC_CHROMA_BITS, &DC_CHROMA_VALS);
    let ac_c = HuffLut::build(&AC_CHROMA_BITS, &AC_CHROMA_VALS);

    let mut out = Vec::with_capacity((width * height) / 6 + 1024);

    // SOI + APP0 (JFIF 1.01)
    out.extend_from_slice(&[
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00,
    ]);

    // DQT (0 = Luma, 1 = Chroma)
    push_dqt(&mut out, 0, &q_y);
    push_dqt(&mut out, 1, &q_c);

    // SOF0 (Baseline DCT, 8-bit, 3 components, 4:2:0 sampling: Y=2x2, Cb=1x1, Cr=1x1)
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 17, 8]);
    out.extend_from_slice(&(height as u16).to_be_bytes());
    out.extend_from_slice(&(width as u16).to_be_bytes());
    out.extend_from_slice(&[
        3, // components
        1, 0x22, 0, // Y: 2x2, quant 0
        2, 0x11, 1, // Cb: 1x1, quant 1
        3, 0x11, 1, // Cr: 1x1, quant 1
    ]);

    // DHT (DC0, AC0, DC1, AC1)
    push_dht(&mut out, 0x00, &DC_LUMA_BITS, &DC_LUMA_VALS);
    push_dht(&mut out, 0x10, &AC_LUMA_BITS, &AC_LUMA_VALS);
    push_dht(&mut out, 0x01, &DC_CHROMA_BITS, &DC_CHROMA_VALS);
    push_dht(&mut out, 0x11, &AC_CHROMA_BITS, &AC_CHROMA_VALS);

    // SOS (Start of Scan)
    out.extend_from_slice(&[
        0xFF, 0xDA, 0x00, 12, 3, 1, 0x00, 2, 0x11, 3, 0x11, 0x00, 0x3F, 0x00,
    ]);

    let mut bw = BitWriter::new(&mut out);
    let mut prev_dc_y = 0i32;
    let mut prev_dc_cb = 0i32;
    let mut prev_dc_cr = 0i32;

    let mut y_blk = [[0i32; 64]; 4];
    let mut cb_blk = [0i32; 64];
    let mut cr_blk = [0i32; 64];

    let mcu_rows = (height + 15) / 16;
    let mcu_cols = (width + 15) / 16;

    for my in 0..mcu_rows {
        let base_y = my * 16;
        for mx in 0..mcu_cols {
            let base_x = mx * 16;
            cb_blk.fill(0);
            cr_blk.fill(0);

            for dy in 0..16 {
                let sy = (base_y + dy).min(height - 1);
                let row_off = sy * width * 3;
                let by = dy >> 3;
                let ly = dy & 7;
                let cy = dy >> 1;
                for dx in 0..16 {
                    let sx = (base_x + dx).min(width - 1);
                    let p = row_off + sx * 3;
                    let (yv, cb, cr) =
                        rgb_to_ycbcr_shifted(rgb[p] as i32, rgb[p + 1] as i32, rgb[p + 2] as i32);
                    let bidx = (by << 1) | (dx >> 3);
                    y_blk[bidx][ly * 8 + (dx & 7)] = yv;
                    let ci = cy * 8 + (dx >> 1);
                    cb_blk[ci] += cb;
                    cr_blk[ci] += cr;
                }
            }

            for i in 0..64 {
                cb_blk[i] >>= 2;
                cr_blk[i] >>= 2;
            }

            for b in 0..4 {
                encode_block(&mut bw, &y_blk[b], &q_y, &mut prev_dc_y, &dc_y, &ac_y);
            }
            encode_block(&mut bw, &cb_blk, &q_c, &mut prev_dc_cb, &dc_c, &ac_c);
            encode_block(&mut bw, &cr_blk, &q_c, &mut prev_dc_cr, &dc_c, &ac_c);
        }
    }

    bw.flush();
    // EOI
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

/// Captures a framebuffer region directly into a compressed JFIF JPEG frame.
/// Automatically applies a crisp 2× box downscale when `rw > max_w` (keeping even dimensions for 4:2:0).
/// Returns `(jpeg_bytes, encoded_width, encoded_height)`.
#[allow(clippy::too_many_arguments)]
pub fn encode_framebuffer_jpeg(
    fb: &[u32],
    stride: usize,
    fmt: PixelFormat,
    rx: usize,
    ry: usize,
    rw: usize,
    rh: usize,
    max_w: usize,
    quality: u8,
) -> Option<(Vec<u8>, usize, usize)> {
    if rw < 4 || rh < 4 || stride == 0 {
        return None;
    }
    let scale2 = rw > max_w && rw >= 16 && rh >= 16;
    let out_w = if scale2 { (rw / 2) & !1 } else { rw & !1 }.max(8);
    let out_h = if scale2 { (rh / 2) & !1 } else { rh & !1 }.max(8);

    let decode_px = |px: u32| -> (u32, u32, u32) {
        match fmt {
            PixelFormat::Rgb => (px & 0xFF, (px >> 8) & 0xFF, (px >> 16) & 0xFF),
            _ => ((px >> 16) & 0xFF, (px >> 8) & 0xFF, px & 0xFF),
        }
    };

    let mut rgb = vec![0u8; out_w * out_h * 3];
    if scale2 {
        for y in 0..out_h {
            let sy0 = ry + y * 2;
            let sy1 = sy0 + 1;
            let r0 = sy0 * stride;
            let r1 = sy1 * stride;
            let dst_row = y * out_w * 3;
            for x in 0..out_w {
                let sx0 = rx + x * 2;
                let (ra, ga, ba) = decode_px(*fb.get(r0 + sx0).unwrap_or(&0));
                let (rb, gb, bb) = decode_px(*fb.get(r0 + sx0 + 1).unwrap_or(&0));
                let (rc, gc, bc) = decode_px(*fb.get(r1 + sx0).unwrap_or(&0));
                let (rd, gd, bd) = decode_px(*fb.get(r1 + sx0 + 1).unwrap_or(&0));
                let d = dst_row + x * 3;
                rgb[d] = ((ra + rb + rc + rd + 2) >> 2) as u8;
                rgb[d + 1] = ((ga + gb + gc + gd + 2) >> 2) as u8;
                rgb[d + 2] = ((ba + bb + bc + bd + 2) >> 2) as u8;
            }
        }
    } else {
        for y in 0..out_h {
            let src_row = (ry + y) * stride;
            let dst_row = y * out_w * 3;
            for x in 0..out_w {
                let (r, g, b) = decode_px(*fb.get(src_row + rx + x).unwrap_or(&0));
                let d = dst_row + x * 3;
                rgb[d] = r as u8;
                rgb[d + 1] = g as u8;
                rgb[d + 2] = b as u8;
            }
        }
    }

    let jpg = encode_rgb_jpeg(&rgb, out_w, out_h, quality);
    if jpg.is_empty() {
        None
    } else {
        Some((jpg, out_w, out_h))
    }
}
