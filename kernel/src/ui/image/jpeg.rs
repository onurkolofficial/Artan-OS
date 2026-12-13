//! # Pure `#![no_std]` Baseline (`SOF0`) & Progressive (`SOF2`) JPEG Decoder
//! (`kernel/src/ui/image/jpeg.rs`)
//!
//! Implements ITU-T T.81 / JFIF decoding completely from scratch:
//! - Quantization (`DQT`), Restart Intervals (`DRI` / `RST0..RST7`), and MSB-first
//!   canonical Huffman tables (`DHT`) with 9-bit fast O(1) lookup.
//! - Both **Baseline Sequential (`SOF0`)** and multi-scan **Progressive (`SOF2`)**
//!   spectral selection & successive approximation (`DC First`, `DC Refine`,
//!   `AC First`, `AC Refine` with `EOBRUN` and `ZRL` handling).
//! - Separable integer 2D Inverse Discrete Cosine Transform (`IDCT`), `4:4:4`,
//!   `4:2:2`, `4:2:0`, and Grayscale chroma upsampling, ITU-R BT.601 `YCbCr -> RGB`,
//!   and strip-based output scaling to minimize peak kernel heap footprint.

use alloc::vec;
use alloc::vec::Vec;

use crate::ui::image::{fit_dimensions, ImageBuffer, ImageFormat};

const MAX_JPEG_DIM: u32 = 4096;

/// Maps zig-zag scan index `0..64` -> natural `8x8` block offset `row * 8 + col`.
#[rustfmt::skip]
const ZIGZAG_TO_NATURAL: [usize; 64] = [
     0,  1,  8, 16,  9,  2,  3, 10,
    17, 24, 32, 25, 18, 11,  4,  5,
    12, 19, 26, 33, 40, 48, 41, 34,
    27, 20, 13,  6,  7, 14, 21, 28,
    35, 42, 49, 56, 57, 50, 43, 36,
    29, 22, 15, 23, 30, 37, 44, 51,
    58, 59, 52, 45, 38, 31, 39, 46,
    53, 60, 61, 54, 47, 55, 62, 63,
];

/// MSB-first JPEG Huffman table with 9-bit fast lookup acceleration.
#[derive(Clone)]
struct JpegHuffTable {
    present: bool,
    /// `(len << 8) | sym` for codes with `len <= 9`, else `0`.
    fast: [u16; 512],
    max_code: [i32; 17],
    val_offset: [i32; 17],
    vals: [u8; 256],
}

impl JpegHuffTable {
    const fn empty() -> Self {
        Self {
            present: false,
            fast: [0; 512],
            max_code: [-1; 17],
            val_offset: [0; 17],
            vals: [0; 256],
        }
    }

    fn build(counts: &[u8; 16], symbols: &[u8]) -> Result<Self, &'static str> {
        let mut tbl = Self::empty();
        tbl.present = true;
        tbl.vals[..symbols.len()].copy_from_slice(symbols);

        let mut code = 0i32;
        let mut sym_idx = 0usize;

        for len in 1..=16usize {
            let cnt = counts[len - 1] as usize;
            if cnt == 0 {
                tbl.max_code[len] = -1;
            } else {
                tbl.val_offset[len] = (sym_idx as i32) - code;
                for _ in 0..cnt {
                    let sym = symbols[sym_idx];
                    if len <= 9 {
                        let prefix = (code as usize) << (9 - len);
                        let span = 1usize << (9 - len);
                        let entry = ((len as u16) << 8) | (sym as u16);
                        for slot in prefix..prefix + span {
                            tbl.fast[slot] = entry;
                        }
                    }
                    code += 1;
                    sym_idx += 1;
                }
                tbl.max_code[len] = code - 1;
            }
            code <<= 1;
        }

        Ok(tbl)
    }
}

/// MSB-first entropy bitstream handling `0xFF 0x00` byte stuffing and `RSTm` boundaries.
struct EntropyReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bit_cnt: u8,
    hit_marker: bool,
}

impl<'a> EntropyReader<'a> {
    fn new(data: &'a [u8], start_pos: usize) -> Self {
        Self {
            data,
            pos: start_pos,
            bit_buf: 0,
            bit_cnt: 0,
            hit_marker: false,
        }
    }

    #[inline]
    fn fill(&mut self) {
        while self.bit_cnt <= 24 {
            if self.hit_marker || self.pos >= self.data.len() {
                // Pad with 1-bits so fast Huffman peeks near end-of-scan remain safe.
                self.bit_buf = (self.bit_buf << 8) | 0xFF;
                self.bit_cnt += 8;
                continue;
            }

            let b = self.data[self.pos];
            if b == 0xFF {
                if self.pos + 1 >= self.data.len() {
                    self.hit_marker = true;
                    continue;
                }
                let next = self.data[self.pos + 1];
                if next == 0x00 {
                    // Stuffed literal `0xFF` byte.
                    self.pos += 2;
                    self.bit_buf = (self.bit_buf << 8) | 0xFF;
                    self.bit_cnt += 8;
                } else {
                    // Encountered a real JPEG marker (`RSTm`, `DHT`, `SOS`, `EOI`, etc.).
                    self.hit_marker = true;
                }
            } else {
                self.pos += 1;
                self.bit_buf = (self.bit_buf << 8) | (b as u32);
                self.bit_cnt += 8;
            }
        }
    }

    #[inline]
    fn peek_u9(&mut self) -> usize {
        if self.bit_cnt < 9 {
            self.fill();
        }
        ((self.bit_buf >> (self.bit_cnt - 9)) & 0x1FF) as usize
    }

    #[inline]
    fn drop_bits(&mut self, n: u8) {
        self.bit_cnt -= n;
    }

    #[inline]
    fn read_bits(&mut self, n: u8) -> i32 {
        if n == 0 {
            return 0;
        }
        if self.bit_cnt < n {
            self.fill();
        }
        let shift = self.bit_cnt - n;
        let val = ((self.bit_buf >> shift) & ((1u32 << n) - 1)) as i32;
        self.bit_cnt = shift;
        val
    }

    #[inline]
    fn read_bit(&mut self) -> i32 {
        self.read_bits(1)
    }

    #[inline]
    fn receive_extend(&mut self, s: u8) -> i32 {
        if s == 0 {
            return 0;
        }
        let vt = self.read_bits(s);
        if vt < (1i32 << (s - 1)) {
            vt + ((-1i32) << s) + 1
        } else {
            vt
        }
    }

    #[inline]
    fn decode_huff(&mut self, tbl: &JpegHuffTable) -> Result<u8, &'static str> {
        let peek = self.peek_u9();
        let entry = tbl.fast[peek];
        if entry != 0 {
            let len = (entry >> 8) as u8;
            self.drop_bits(len);
            return Ok((entry & 0xFF) as u8);
        }

        let mut code = self.read_bits(9);
        for len in 10..=16usize {
            code = (code << 1) | self.read_bit();
            if code <= tbl.max_code[len] {
                let idx = (code + tbl.val_offset[len]) as usize;
                return Ok(*tbl.vals.get(idx).ok_or("JPEG: Huffman symbol out of bounds")?);
            }
        }
        Err("JPEG: Invalid Huffman code in scan")
    }

    /// Consumes a restart marker (`0xFFD0..=0xFFD7`) at an MCU restart interval boundary.
    fn consume_restart_marker(&mut self) {
        self.bit_buf = 0;
        self.bit_cnt = 0;
        self.hit_marker = false;

        if self.pos + 1 < self.data.len() && self.data[self.pos] == 0xFF {
            let mut p = self.pos;
            while p < self.data.len() && self.data[p] == 0xFF {
                p += 1;
            }
            if p < self.data.len() && (0xD0..=0xD7).contains(&self.data[p]) {
                self.pos = p + 1;
            }
        }
    }
}

/// Per-component geometry and zig-zag DCT coefficient storage.
struct JpegComponent {
    id: u8,
    h_samp: usize,
    v_samp: usize,
    quant_id: usize,
    /// Block grid stride (`mcu_cols * h_samp`).
    stride_blocks: usize,
    /// Non-interleaved valid horizontal block count (`ceil(comp_w / 8)`).
    ni_blocks_x: usize,
    /// Non-interleaved valid vertical block count (`ceil(comp_h / 8)`).
    ni_blocks_y: usize,
    /// Zig-zag ordered `8x8` quantized DCT blocks (`stride_blocks * mcu_rows * v_samp`).
    coeffs: Vec<[i16; 64]>,
}

#[inline]
fn be_u16(b: &[u8], off: usize) -> u16 {
    u16::from_be_bytes([b[off], b[off + 1]])
}

/// Decodes a Baseline (`SOF0`) or Progressive (`SOF2`) JPEG, scaling output inside `(max_w, max_h)` if non-zero.
#[inline(never)]
pub fn decode_jpeg_fit(bytes: &[u8], max_w: u32, max_h: u32) -> Result<ImageBuffer, &'static str> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err("JPEG: Missing SOI (0xFFD8) marker");
    }

    let mut qtables = [[0i32; 64]; 4];
    let mut dc_huff: [JpegHuffTable; 4] = core::array::from_fn(|_| JpegHuffTable::empty());
    let mut ac_huff: [JpegHuffTable; 4] = core::array::from_fn(|_| JpegHuffTable::empty());

    let mut width = 0u32;
    let mut height = 0u32;
    let mut progressive = false;
    let mut samp_max_h = 1usize;
    let mut samp_max_v = 1usize;
    let mut mcu_cols = 0usize;
    let mut mcu_rows = 0usize;
    let mut restart_interval = 0usize;
    let mut comps: Vec<JpegComponent> = Vec::new();

    let mut pos = 2usize;
    while pos + 1 < bytes.len() {
        // Advance to next `0xFF` marker prefix.
        while pos < bytes.len() && bytes[pos] != 0xFF {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }

        let marker = bytes[pos];
        pos += 1;

        if marker == 0xD9 {
            // EOI reached!
            break;
        }
        if marker == 0x00 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if pos + 2 > bytes.len() {
            return Err("JPEG: Truncated marker segment length");
        }
        let seg_len = be_u16(bytes, pos) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            return Err("JPEG: Invalid marker segment length");
        }
        let seg = &bytes[pos + 2..pos + seg_len];
        let next_marker_pos = pos + seg_len;

        match marker {
            0xDB => {
                // DQT: Define Quantization Table(s)
                let mut off = 0usize;
                while off < seg.len() {
                    let pq_tq = seg[off];
                    off += 1;
                    let prec = pq_tq >> 4;
                    let tq = (pq_tq & 0x0F) as usize;
                    if tq >= 4 {
                        return Err("JPEG: Quantization table ID >= 4");
                    }
                    if prec == 0 {
                        if off + 64 > seg.len() {
                            return Err("JPEG: Truncated 8-bit DQT");
                        }
                        for i in 0..64 {
                            qtables[tq][i] = seg[off + i] as i32;
                        }
                        off += 64;
                    } else {
                        if off + 128 > seg.len() {
                            return Err("JPEG: Truncated 16-bit DQT");
                        }
                        for i in 0..64 {
                            qtables[tq][i] = be_u16(seg, off + i * 2) as i32;
                        }
                        off += 128;
                    }
                }
            }
            0xC0 | 0xC2 => {
                // SOF0 (Baseline) or SOF2 (Progressive)
                if seg.len() < 6 {
                    return Err("JPEG: Truncated SOF header");
                }
                if seg[0] != 8 {
                    return Err("JPEG: Only 8-bit sample precision is supported");
                }
                progressive = marker == 0xC2;
                height = be_u16(seg, 1) as u32;
                width = be_u16(seg, 3) as u32;
                let nf = seg[5] as usize;

                if width == 0 || height == 0 || width > MAX_JPEG_DIM || height > MAX_JPEG_DIM {
                    return Err("JPEG: Invalid image dimensions");
                }
                if !(nf == 1 || nf == 3) || seg.len() < 6 + nf * 3 {
                    return Err("JPEG: Unsupported component count");
                }

                samp_max_h = 1;
                samp_max_v = 1;
                let mut raw_specs = Vec::with_capacity(nf);
                for c in 0..nf {
                    let cid = seg[6 + c * 3];
                    let hv = seg[6 + c * 3 + 1];
                    let qid = seg[6 + c * 3 + 2] as usize;
                    let h_s = (hv >> 4) as usize;
                    let v_s = (hv & 0x0F) as usize;
                    if h_s == 0 || v_s == 0 || h_s > 4 || v_s > 4 || qid >= 4 {
                        return Err("JPEG: Invalid component sampling factor");
                    }
                    samp_max_h = samp_max_h.max(h_s);
                    samp_max_v = samp_max_v.max(v_s);
                    raw_specs.push((cid, h_s, v_s, qid));
                }

                let mcu_w = samp_max_h * 8;
                let mcu_h = samp_max_v * 8;
                mcu_cols = ((width as usize) + mcu_w - 1) / mcu_w;
                mcu_rows = ((height as usize) + mcu_h - 1) / mcu_h;

                comps.clear();
                for (cid, h_s, v_s, qid) in raw_specs {
                    let stride_blocks = mcu_cols * h_s;
                    let total_blocks = stride_blocks * mcu_rows * v_s;
                    let ni_blocks_x = ((width as usize) * h_s + mcu_w - 1) / mcu_w;
                    let ni_blocks_y = ((height as usize) * v_s + mcu_h - 1) / mcu_h;
                    comps.push(JpegComponent {
                        id: cid,
                        h_samp: h_s,
                        v_samp: v_s,
                        quant_id: qid,
                        stride_blocks,
                        ni_blocks_x,
                        ni_blocks_y,
                        coeffs: vec![[0i16; 64]; total_blocks],
                    });
                }
            }
            0xC4 => {
                // DHT: Define Huffman Table(s)
                let mut off = 0usize;
                while off + 17 <= seg.len() {
                    let tc_th = seg[off];
                    off += 1;
                    let tc = (tc_th >> 4) as usize;
                    let th = (tc_th & 0x0F) as usize;
                    if tc >= 2 || th >= 4 {
                        return Err("JPEG: Invalid Huffman table slot");
                    }
                    let mut counts = [0u8; 16];
                    counts.copy_from_slice(&seg[off..off + 16]);
                    off += 16;

                    let total_syms: usize = counts.iter().map(|&c| c as usize).sum();
                    if total_syms > 256 || off + total_syms > seg.len() {
                        return Err("JPEG: Truncated DHT symbol list");
                    }
                    let built = JpegHuffTable::build(&counts, &seg[off..off + total_syms])?;
                    off += total_syms;
                    if tc == 0 {
                        dc_huff[th] = built;
                    } else {
                        ac_huff[th] = built;
                    }
                }
            }
            0xDD => {
                // DRI: Define Restart Interval
                if seg.len() >= 2 {
                    restart_interval = be_u16(seg, 0) as usize;
                }
            }
            0xDA => {
                // SOS: Start of Scan
                if comps.is_empty() || seg.is_empty() {
                    return Err("JPEG: SOS encountered before SOF");
                }
                let ns = seg[0] as usize;
                if ns == 0 || ns > 4 || seg.len() < 1 + ns * 2 + 3 {
                    return Err("JPEG: Invalid SOS header");
                }

                let mut scan_comps: [(usize, usize, usize); 4] = [(0, 0, 0); 4];
                for i in 0..ns {
                    let cs = seg[1 + i * 2];
                    let td_ta = seg[1 + i * 2 + 1];
                    let td = (td_ta >> 4) as usize;
                    let ta = (td_ta & 0x0F) as usize;
                    if td >= 4 || ta >= 4 {
                        return Err("JPEG: Invalid SOS Huffman selector");
                    }
                    let c_idx = comps
                        .iter()
                        .position(|c| c.id == cs)
                        .ok_or("JPEG: Unknown component ID in SOS")?;
                    scan_comps[i] = (c_idx, td, ta);
                }

                let ss = seg[1 + ns * 2] as usize;
                let se = seg[2 + ns * 2] as usize;
                let ah_al = seg[3 + ns * 2];
                let ah = ah_al >> 4;
                let al = ah_al & 0x0F;

                if se >= 64 || ss > se {
                    return Err("JPEG: Invalid spectral range in SOS");
                }

                let mut reader = EntropyReader::new(bytes, next_marker_pos);
                let mut dc_pred = [0i32; 4];
                let mut eobrun = 0u32;
                let mut todo_rst = restart_interval;

                if ns == 1 {
                    // Non-interleaved scan (single component in raster 8x8 block order).
                    let (c_idx, td, ta) = scan_comps[0];
                    let comp = &mut comps[c_idx];
                    for by in 0..comp.ni_blocks_y {
                        for bx in 0..comp.ni_blocks_x {
                            if restart_interval > 0 && todo_rst == 0 {
                                reader.consume_restart_marker();
                                dc_pred = [0; 4];
                                eobrun = 0;
                                todo_rst = restart_interval;
                            }

                            let blk = &mut comp.coeffs[by * comp.stride_blocks + bx];
                            decode_scan_block(
                                &mut reader,
                                blk,
                                progressive,
                                ss,
                                se,
                                ah,
                                al,
                                &mut dc_pred[c_idx],
                                &mut eobrun,
                                &dc_huff[td],
                                &ac_huff[ta],
                            )?;

                            if restart_interval > 0 {
                                todo_rst -= 1;
                            }
                        }
                    }
                } else {
                    // Interleaved multi-component MCU scan.
                    for my in 0..mcu_rows {
                        for mx in 0..mcu_cols {
                            if restart_interval > 0 && todo_rst == 0 {
                                reader.consume_restart_marker();
                                dc_pred = [0; 4];
                                eobrun = 0;
                                todo_rst = restart_interval;
                            }

                            for &(c_idx, td, ta) in scan_comps.iter().take(ns) {
                                let comp = &mut comps[c_idx];
                                for vy in 0..comp.v_samp {
                                    for hx in 0..comp.h_samp {
                                        let bx = mx * comp.h_samp + hx;
                                        let by = my * comp.v_samp + vy;
                                        let blk = &mut comp.coeffs[by * comp.stride_blocks + bx];
                                        decode_scan_block(
                                            &mut reader,
                                            blk,
                                            progressive,
                                            ss,
                                            se,
                                            ah,
                                            al,
                                            &mut dc_pred[c_idx],
                                            &mut eobrun,
                                            &dc_huff[td],
                                            &ac_huff[ta],
                                        )?;
                                    }
                                }
                            }

                            if restart_interval > 0 {
                                todo_rst -= 1;
                            }
                        }
                    }
                }

                // Advance `pos` to right after the entropy-coded segment.
                pos = reader.pos;
                continue;
            }
            _ => {
                // Skip APPn, COM, and other metadata segments cleanly.
            }
        }

        pos = next_marker_pos;
    }

    if comps.is_empty() || width == 0 || height == 0 {
        return Err("JPEG: No image frame decoded");
    }

    // Reconstruct spatial pixels strip-by-strip (1 MCU row at a time) directly into `(out_w, out_h)`.
    let (out_w, out_h) = if max_w > 0 && max_h > 0 {
        fit_dimensions(width, height, max_w, max_h)
    } else {
        (width, height)
    };

    let pixels = reconstruct_and_scale_strips(
        &comps,
        &qtables,
        width as usize,
        height as usize,
        samp_max_h,
        samp_max_v,
        mcu_cols,
        mcu_rows,
        out_w as usize,
        out_h as usize,
    );

    Ok(ImageBuffer {
        width: out_w,
        height: out_h,
        orig_width: width,
        orig_height: height,
        format: ImageFormat::Jpeg,
        has_alpha: false,
        pixels,
    })
}

/// Decodes one `8x8` block in any of the 5 ITU-T T.81 Baseline / Progressive scan modes.
#[allow(clippy::too_many_arguments)]
fn decode_scan_block(
    reader: &mut EntropyReader<'_>,
    block: &mut [i16; 64],
    progressive: bool,
    ss: usize,
    se: usize,
    ah: u8,
    al: u8,
    dc_pred: &mut i32,
    eobrun: &mut u32,
    dc_tbl: &JpegHuffTable,
    ac_tbl: &JpegHuffTable,
) -> Result<(), &'static str> {
    if !progressive {
        if !dc_tbl.present || !ac_tbl.present {
            return Err("JPEG: Missing Baseline Huffman table");
        }
        let s = reader.decode_huff(dc_tbl)?;
        let diff = reader.receive_extend(s);
        *dc_pred += diff;
        block[0] = *dc_pred as i16;

        let mut k = 1usize;
        while k < 64 {
            let rs = reader.decode_huff(ac_tbl)?;
            let r = (rs >> 4) as usize;
            let s = rs & 0x0F;
            if s == 0 {
                if r == 15 {
                    k += 16;
                    continue;
                }
                break;
            }
            k += r;
            if k < 64 {
                block[k] = reader.receive_extend(s) as i16;
            }
            k += 1;
        }
        return Ok(());
    }

    // Progressive mode (`SOF2`):
    if ss == 0 {
        if ah == 0 {
            if !dc_tbl.present {
                return Err("JPEG: Missing Progressive DC Huffman table");
            }
            let s = reader.decode_huff(dc_tbl)?;
            let diff = reader.receive_extend(s);
            *dc_pred += diff;
            block[0] = ((*dc_pred) << al) as i16;
        } else if reader.read_bit() != 0 {
            block[0] |= 1i16 << al;
        }
        return Ok(());
    }

    if !ac_tbl.present {
        return Err("JPEG: Missing Progressive AC Huffman table");
    }

    if ah == 0 {
        // Progressive AC First scan
        if *eobrun > 0 {
            *eobrun -= 1;
            return Ok(());
        }
        let mut k = ss;
        while k <= se {
            let rs = reader.decode_huff(ac_tbl)?;
            let r = (rs >> 4) as usize;
            let s = rs & 0x0F;
            if s == 0 {
                if r == 15 {
                    k += 16;
                    continue;
                }
                *eobrun = ((1u32 << r) - 1) + (reader.read_bits(r as u8) as u32);
                break;
            }
            k += r;
            if k <= se {
                block[k] = (reader.receive_extend(s) << al) as i16;
            }
            k += 1;
        }
    } else {
        // Progressive AC Successive Approximation Refinement scan (ITU-T T.81 Annex G.1.2.3)
        let p1 = 1i16 << al;
        let m1 = (-1i16) << al;
        let mut k = ss;

        if *eobrun == 0 {
            while k <= se {
                let rs = reader.decode_huff(ac_tbl)?;
                let mut r = (rs >> 4) as usize;
                let s = rs & 0x0F;
                let mut new_coeff = 0i16;

                if s == 0 {
                    if r < 15 {
                        *eobrun = (1u32 << r) + (reader.read_bits(r as u8) as u32);
                        break;
                    }
                    // r == 15 (`ZRL`): advance past 15 zero coefficients while refining nonzeros.
                } else {
                    new_coeff = if reader.read_bit() != 0 { p1 } else { m1 };
                }

                while k <= se {
                    if block[k] != 0 {
                        if reader.read_bit() != 0 && (block[k] & p1) == 0 {
                            block[k] += if block[k] > 0 { p1 } else { m1 };
                        }
                    } else {
                        if r == 0 {
                            break;
                        }
                        r -= 1;
                    }
                    k += 1;
                }

                if new_coeff != 0 && k <= se {
                    block[k] = new_coeff;
                }
                k += 1;
            }
        }

        if *eobrun > 0 {
            while k <= se {
                if block[k] != 0 && reader.read_bit() != 0 && (block[k] & p1) == 0 {
                    block[k] += if block[k] > 0 { p1 } else { m1 };
                }
                k += 1;
            }
            *eobrun -= 1;
        }
    }

    Ok(())
}

/// Exact separable integer 8x8 Inverse DCT (`Q12` ortho-normalized ITU-T T.81 basis).
fn idct_8x8(zz_coeffs: &[i16; 64], qtable: &[i32; 64], out_pixels: &mut [u8; 64]) {
    let mut work = [0i64; 64];
    for i in 0..64 {
        work[ZIGZAG_TO_NATURAL[i]] = (zz_coeffs[i] as i64) * (qtable[i] as i64);
    }

    // Ortho-normalized 1D IDCT weights (`round(sqrt(2) * cos(k * pi / 16) * 4096)`),
    // paired with `4096` (`<< 12`) on `X0` and `X4` (`sqrt(2) * (1/sqrt(2)) * 4096 = 4096`).
    const W1: i64 = 5681;
    const W2: i64 = 5352;
    const W3: i64 = 4816;
    const W5: i64 = 3218;
    const W6: i64 = 2217;
    const W7: i64 = 1130;

    // Pass 1: Row-wise 1D IDCT
    for r in 0..8 {
        let base = r * 8;
        let x0 = work[base];
        let x1 = work[base + 1];
        let x2 = work[base + 2];
        let x3 = work[base + 3];
        let x4 = work[base + 4];
        let x5 = work[base + 5];
        let x6 = work[base + 6];
        let x7 = work[base + 7];

        if (x1 | x2 | x3 | x4 | x5 | x6 | x7) == 0 {
            let dc = x0 << 3;
            for k in 0..8 {
                work[base + k] = dc;
            }
            continue;
        }

        let s0 = (x0 + x4) << 12;
        let s1 = (x0 - x4) << 12;
        let s2 = x2 * W6 - x6 * W2;
        let s3 = x2 * W2 + x6 * W6;
        let e0 = s0 + s3;
        let e3 = s0 - s3;
        let e1 = s1 + s2;
        let e2 = s1 - s2;

        let o0 = W1 * x1 + W3 * x3 + W5 * x5 + W7 * x7;
        let o1 = W3 * x1 - W7 * x3 - W1 * x5 - W5 * x7;
        let o2 = W5 * x1 - W1 * x3 + W7 * x5 + W3 * x7;
        let o3 = W7 * x1 - W5 * x3 + W3 * x5 - W1 * x7;

        work[base]     = (e0 + o0 + 256) >> 9;
        work[base + 7] = (e0 - o0 + 256) >> 9;
        work[base + 1] = (e1 + o1 + 256) >> 9;
        work[base + 6] = (e1 - o1 + 256) >> 9;
        work[base + 2] = (e2 + o2 + 256) >> 9;
        work[base + 5] = (e2 - o2 + 256) >> 9;
        work[base + 3] = (e3 + o3 + 256) >> 9;
        work[base + 4] = (e3 - o3 + 256) >> 9;
    }

    // Pass 2: Column-wise 1D IDCT + level shift (`+128`) + clamp `[0, 255]`.
    for c in 0..8 {
        let x0 = work[c];
        let x1 = work[c + 8];
        let x2 = work[c + 16];
        let x3 = work[c + 24];
        let x4 = work[c + 32];
        let x5 = work[c + 40];
        let x6 = work[c + 48];
        let x7 = work[c + 56];

        let s0 = (x0 + x4) << 12;
        let s1 = (x0 - x4) << 12;
        let s2 = x2 * W6 - x6 * W2;
        let s3 = x2 * W2 + x6 * W6;
        let e0 = s0 + s3;
        let e3 = s0 - s3;
        let e1 = s1 + s2;
        let e2 = s1 - s2;

        let o0 = W1 * x1 + W3 * x3 + W5 * x5 + W7 * x7;
        let o1 = W3 * x1 - W7 * x3 - W1 * x5 - W5 * x7;
        let o2 = W5 * x1 - W1 * x3 + W7 * x5 + W3 * x7;
        let o3 = W7 * x1 - W5 * x3 + W3 * x5 - W1 * x7;

        let to_u8 = |v: i64| -> u8 { (((v + 131072) >> 18) + 128).clamp(0, 255) as u8 };

        out_pixels[c]      = to_u8(e0 + o0);
        out_pixels[c + 56] = to_u8(e0 - o0);
        out_pixels[c + 8]  = to_u8(e1 + o1);
        out_pixels[c + 48] = to_u8(e1 - o1);
        out_pixels[c + 16] = to_u8(e2 + o2);
        out_pixels[c + 40] = to_u8(e2 - o2);
        out_pixels[c + 24] = to_u8(e3 + o3);
        out_pixels[c + 32] = to_u8(e3 - o3);
    }
}

/// Reconstructs MCU strips with JFIF bilinear chroma upsampling and either outputs
/// full native `(src_w, src_h)` directly or box-downsamples into `(out_w, out_h)`.
#[allow(clippy::too_many_arguments)]
fn reconstruct_and_scale_strips(
    comps: &[JpegComponent],
    qtables: &[[i32; 64]; 4],
    src_w: usize,
    src_h: usize,
    max_h: usize,
    max_v: usize,
    mcu_cols: usize,
    mcu_rows: usize,
    out_w: usize,
    out_h: usize,
) -> Vec<u32> {
    let mcu_px_w = max_h * 8;
    let mcu_px_h = max_v * 8;
    let strip_w = mcu_cols * mcu_px_w;
    let native_1to1 = out_w == src_w && out_h == src_h;

    let mut y_plane = vec![0u8; strip_w * mcu_px_h];
    let mut cb_plane = vec![128u8; strip_w * mcu_px_h];
    let mut cr_plane = vec![128u8; strip_w * mcu_px_h];
    let mut sub_buf = vec![128u8; strip_w * mcu_px_h];

    let mut out = vec![0xFF00_0000u32; out_w * out_h];

    // Allocate downsampling accumulators ONLY when `out != src` (saves ~61 MiB on native 2400x1600 decodes!).
    let mut acc_r = if native_1to1 { Vec::new() } else { vec![0u32; out_w * out_h] };
    let mut acc_g = if native_1to1 { Vec::new() } else { vec![0u32; out_w * out_h] };
    let mut acc_b = if native_1to1 { Vec::new() } else { vec![0u32; out_w * out_h] };
    let mut acc_n = if native_1to1 { Vec::new() } else { vec![0u32; out_w * out_h] };

    let mut map_x = if native_1to1 {
        Vec::new()
    } else {
        let mut m = vec![0usize; src_w];
        for (sx, slot) in m.iter_mut().enumerate() {
            *slot = (sx * out_w) / src_w;
        }
        m
    };
    let _ = &mut map_x;

    let mut blk_pixels = [0u8; 64];

    for my in 0..mcu_rows {
        for (c_idx, comp) in comps.iter().enumerate() {
            let scale_x = max_h / comp.h_samp;
            let scale_y = max_v / comp.v_samp;
            let qt = &qtables[comp.quant_id];
            let dst_plane = match c_idx {
                0 => &mut y_plane,
                1 => &mut cb_plane,
                _ => &mut cr_plane,
            };

            if scale_x == 1 && scale_y == 1 {
                for mx in 0..mcu_cols {
                    for vy in 0..comp.v_samp {
                        for hx in 0..comp.h_samp {
                            let bx = mx * comp.h_samp + hx;
                            let by = my * comp.v_samp + vy;
                            idct_8x8(
                                &comp.coeffs[by * comp.stride_blocks + bx],
                                qt,
                                &mut blk_pixels,
                            );
                            let base_px_x = mx * mcu_px_w + hx * 8;
                            let base_px_y = vy * 8;
                            for py in 0..8 {
                                let dst_off = (base_px_y + py) * strip_w + base_px_x;
                                dst_plane[dst_off..dst_off + 8]
                                    .copy_from_slice(&blk_pixels[py * 8..py * 8 + 8]);
                            }
                        }
                    }
                }
            } else {
                // Reconstruct unscaled subsampled strip `(sub_w x sub_h)` first, then apply
                // smooth JFIF `[3, 1]/4` bilinear chroma interpolation into `dst_plane`!
                let sub_w = mcu_cols * comp.h_samp * 8;
                let sub_h = comp.v_samp * 8;
                for mx in 0..mcu_cols {
                    for vy in 0..comp.v_samp {
                        for hx in 0..comp.h_samp {
                            let bx = mx * comp.h_samp + hx;
                            let by = my * comp.v_samp + vy;
                            idct_8x8(
                                &comp.coeffs[by * comp.stride_blocks + bx],
                                qt,
                                &mut blk_pixels,
                            );
                            let base_sx = (mx * comp.h_samp + hx) * 8;
                            let base_sy = vy * 8;
                            for py in 0..8 {
                                let soff = (base_sy + py) * sub_w + base_sx;
                                sub_buf[soff..soff + 8]
                                    .copy_from_slice(&blk_pixels[py * 8..py * 8 + 8]);
                            }
                        }
                    }
                }

                if scale_x == 2 && scale_y == 2 {
                    // Fancy 2x2 JFIF triangle-filter (`9:3:3:1 / 16`) chroma upsampling
                    for dy in 0..mcu_px_h {
                        let sy_near = dy / 2;
                        let sy_far = if (dy & 1) == 0 {
                            sy_near.saturating_sub(1)
                        } else {
                            (sy_near + 1).min(sub_h - 1)
                        };
                        let r_near = sy_near * sub_w;
                        let r_far = sy_far * sub_w;
                        let dst_row = dy * strip_w;

                        for dx in 0..strip_w {
                            let sx_near = dx / 2;
                            let sx_far = if (dx & 1) == 0 {
                                sx_near.saturating_sub(1)
                            } else {
                                (sx_near + 1).min(sub_w - 1)
                            };
                            let c00 = sub_buf[r_near + sx_near] as u32;
                            let c10 = sub_buf[r_near + sx_far] as u32;
                            let c01 = sub_buf[r_far + sx_near] as u32;
                            let c11 = sub_buf[r_far + sx_far] as u32;
                            dst_plane[dst_row + dx] =
                                ((9 * c00 + 3 * c10 + 3 * c01 + c11 + 8) >> 4) as u8;
                        }
                    }
                } else {
                    for sy in 0..sub_h {
                        for sx in 0..sub_w {
                            let val = sub_buf[sy * sub_w + sx];
                            for uy in 0..scale_y {
                                let row_off = (sy * scale_y + uy) * strip_w;
                                for ux in 0..scale_x {
                                    dst_plane[row_off + sx * scale_x + ux] = val;
                                }
                            }
                        }
                    }
                }
            }
        }

        let is_gray = comps.len() == 1;
        let strip_y0 = my * mcu_px_h;
        let rows_valid = mcu_px_h.min(src_h.saturating_sub(strip_y0));

        if native_1to1 {
            for ry in 0..rows_valid {
                let sy = strip_y0 + ry;
                let dst_row_off = sy * out_w;
                let src_row_off = ry * strip_w;

                for sx in 0..src_w {
                    let yv = y_plane[src_row_off + sx] as i32;
                    let (r, g, b) = if is_gray {
                        (yv as u32, yv as u32, yv as u32)
                    } else {
                        let cb = (cb_plane[src_row_off + sx] as i32) - 128;
                        let cr = (cr_plane[src_row_off + sx] as i32) - 128;
                        let r = (yv + ((91881 * cr + 32768) >> 16)).clamp(0, 255) as u32;
                        let g =
                            (yv - ((22554 * cb + 46802 * cr + 32768) >> 16)).clamp(0, 255) as u32;
                        let b = (yv + ((116130 * cb + 32768) >> 16)).clamp(0, 255) as u32;
                        (r, g, b)
                    };
                    out[dst_row_off + sx] = 0xFF00_0000 | (r << 16) | (g << 8) | b;
                }
            }
        } else {
            for ry in 0..rows_valid {
                let sy = strip_y0 + ry;
                let dy = (sy * out_h) / src_h;
                let dst_row_off = dy * out_w;
                let src_row_off = ry * strip_w;

                for sx in 0..src_w {
                    let yv = y_plane[src_row_off + sx] as i32;
                    let (r, g, b) = if is_gray {
                        (yv as u32, yv as u32, yv as u32)
                    } else {
                        let cb = (cb_plane[src_row_off + sx] as i32) - 128;
                        let cr = (cr_plane[src_row_off + sx] as i32) - 128;
                        let r = (yv + ((91881 * cr + 32768) >> 16)).clamp(0, 255) as u32;
                        let g =
                            (yv - ((22554 * cb + 46802 * cr + 32768) >> 16)).clamp(0, 255) as u32;
                        let b = (yv + ((116130 * cb + 32768) >> 16)).clamp(0, 255) as u32;
                        (r, g, b)
                    };

                    let dst_idx = dst_row_off + map_x[sx];
                    acc_r[dst_idx] += r;
                    acc_g[dst_idx] += g;
                    acc_b[dst_idx] += b;
                    acc_n[dst_idx] += 1;
                }
            }
        }
    }

    if !native_1to1 {
        let mut last_valid = 0xFF00_0000u32;
        for i in 0..out.len() {
            let n = acc_n[i];
            if n > 0 {
                let r = acc_r[i] / n;
                let g = acc_g[i] / n;
                let b = acc_b[i] / n;
                last_valid = 0xFF00_0000 | (r << 16) | (g << 8) | b;
            }
            out[i] = last_valid;
        }
    }

    out
}
