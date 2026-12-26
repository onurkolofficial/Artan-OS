//! # Pure-Integer Fixed-Point Ogg Vorbis I Audio Decoder (`kernel/src/audio/vorbis.rs`)
//!
//! Zero-dependency, zero-floating-point (`#![no_std]` + `alloc`) Xiph Vorbis I decoder:
//! - Reassembles multi-page Ogg packets cleanly across page boundaries,
//! - Parses Identification (`\x01vorbis`), Comment (`\x03vorbis`), and Setup (`\x05vorbis`) headers,
//! - Builds canonical MSB-first Huffman codebook trees & pure-integer `float32_unpack` VQ LUTs,
//! - Decodes **Floor 1** piecewise-linear spectral envelopes (`FLOOR1_INV_DB_Q15`) and
//!   **Residue Types 0, 1, and 2** cascaded vector passes,
//! - Performs exact integer polar channel uncoupling, **Radix-2 FFT-based Q15 IMDCT**
//!   (`N = 64..=8192`), Vorbis slope windowing, and overlap-add into signed 16-bit PCM.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use super::mp3_tables::{FLOOR1_INV_DB_Q15, SIN_QTR_1024_Q15};
use super::{parse_vorbis_comments, AudioFormat, AudioInfo, DecodedPcm};

/// Pure-integer Q15 sine for angle `phase` in `0..4096` (`4096 == 2*pi`).
#[inline]
pub fn sin_q15(phase4096: u32) -> i32 {
    let p = phase4096 & 4095;
    let q = p >> 10;
    let idx = (p & 1023) as usize;
    match q {
        0 => SIN_QTR_1024_Q15[idx] as i32,
        1 => SIN_QTR_1024_Q15[1024 - idx] as i32,
        2 => -(SIN_QTR_1024_Q15[idx] as i32),
        _ => -(SIN_QTR_1024_Q15[1024 - idx] as i32),
    }
}

/// Pure-integer Q15 cosine for angle `phase` in `0..4096`.
#[inline]
pub fn cos_q15(phase4096: u32) -> i32 {
    sin_q15(phase4096.wrapping_add(1024))
}

#[inline]
fn ilog(v: u32) -> u32 {
    if v == 0 {
        0
    } else {
        32 - v.leading_zeros()
    }
}

/// Pure-integer Vorbis `float32_unpack(x)` returning Q14 fixed-point (`1.0 == 16384`).
/// Spec: `val = (-1)^sign * mantissa * 2^(exp - 788)` where `mantissa = x & 0x1FFFFF`, `exp = (x >> 21) & 0x3FF`.
fn vorbis_float32_unpack_q14(x: u32) -> i32 {
    let mant = (x & 0x001F_FFFF) as i64;
    let sign = (x & 0x8000_0000) != 0;
    let exp = ((x >> 21) & 0x3FF) as i32;
    if mant == 0 {
        return 0;
    }
    // We want mant * 2^(exp - 788 + 14) = mant * 2^(exp - 774)
    let shift = exp - 774;
    let scaled = if shift >= 0 {
        let s = (shift as u32).min(30);
        mant.saturating_mul(1i64 << s)
    } else {
        let s = ((-shift) as u32).min(62);
        mant >> s
    };
    let clamped = scaled.clamp(-1_073_741_824, 1_073_741_824) as i32;
    if sign { -clamped } else { clamped }
}

/// LSB-first bitstream reader for Vorbis packets.
struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit_pos: 0 }
    }

    #[inline]
    fn bits_left(&self) -> usize {
        self.data.len().saturating_mul(8).saturating_sub(self.bit_pos)
    }

    #[inline]
    fn read_bit(&mut self) -> Option<u32> {
        let byte_idx = self.bit_pos >> 3;
        if byte_idx >= self.data.len() {
            return None;
        }
        let bit = (self.data[byte_idx] >> (self.bit_pos & 7)) & 1;
        self.bit_pos += 1;
        Some(bit as u32)
    }

    fn read_bits(&mut self, n: u32) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        if n > 32 || self.bits_left() < n as usize {
            return None;
        }
        let mut val = 0u32;
        for i in 0..n {
            let byte_idx = self.bit_pos >> 3;
            let b = ((self.data[byte_idx] >> (self.bit_pos & 7)) & 1) as u32;
            val |= b << i;
            self.bit_pos += 1;
        }
        Some(val)
    }
}

/// Compact binary Huffman node: `>= 0` is child node index, `< 0` is `-(symbol + 1)`, `i32::MIN` is empty.
#[derive(Clone, Copy)]
struct HuffNode {
    left: i32,
    right: i32,
}

struct Codebook {
    dimensions: usize,
    _entries: usize,
    nodes: Vec<HuffNode>,
    single_sym: Option<usize>,
    /// Optional flattened VQ lookup table (`entries * dimensions` in Q14 fixed-point).
    vq_q14: Vec<i32>,
}

impl Codebook {
    fn parse(br: &mut BitReader<'_>) -> Result<Self, &'static str> {
        let sync = br.read_bits(24).ok_or("Vorbis: EOF reading codebook sync")?;
        if sync != 0x564342 {
            return Err("Vorbis: Invalid codebook sync marker");
        }
        let dimensions = br.read_bits(16).ok_or("Vorbis: EOF cb dim")? as usize;
        let entries = br.read_bits(24).ok_or("Vorbis: EOF cb entries")? as usize;
        if entries == 0 || entries > 65_536 || dimensions > 256 {
            return Err("Vorbis: Codebook dimensions out of safe bounds");
        }

        let ordered = br.read_bit().ok_or("Vorbis: EOF cb ordered")? != 0;
        let mut lengths = vec![0u8; entries];
        if !ordered {
            let sparse = br.read_bit().ok_or("Vorbis: EOF cb sparse")? != 0;
            for len in &mut lengths {
                if sparse {
                    let flag = br.read_bit().ok_or("Vorbis: EOF cb flag")?;
                    if flag != 0 {
                        *len = (br.read_bits(5).ok_or("Vorbis: EOF cb len")? + 1) as u8;
                    }
                } else {
                    *len = (br.read_bits(5).ok_or("Vorbis: EOF cb len")? + 1) as u8;
                }
            }
        } else {
            let mut cur_len = (br.read_bits(5).ok_or("Vorbis: EOF cb curlen")? + 1) as u8;
            let mut cur_entry = 0usize;
            while cur_entry < entries {
                let rem = (entries - cur_entry) as u32;
                let num = br.read_bits(ilog(rem)).ok_or("Vorbis: EOF cb ordered num")? as usize;
                let end = (cur_entry + num).min(entries);
                for l in &mut lengths[cur_entry..end] {
                    *l = cur_len;
                }
                cur_entry = end;
                cur_len = cur_len.saturating_add(1);
            }
        }

        // Build Vorbis canonical Huffman tree (left-first assignment)
        let mut nodes = vec![HuffNode { left: i32::MIN, right: i32::MIN }];
        let mut used_syms = 0usize;
        let mut last_sym = 0usize;
        let mut avail = [0u32; 33]; // next available prefix code per length
        let mut has_avail = [false; 33];
        has_avail[0] = true;

        for (sym, &l_u8) in lengths.iter().enumerate() {
            let l = l_u8 as usize;
            if l == 0 || l > 32 {
                continue;
            }
            used_syms += 1;
            last_sym = sym;

            // Find deepest available prefix at depth <= l
            let mut d = l;
            while d > 0 && !has_avail[d] {
                d -= 1;
            }
            if !has_avail[d] {
                continue;
            }
            let code = avail[d];
            has_avail[d] = false;
            for k in (d + 1)..=l {
                avail[k] = (code << (k - d)) | 1;
                has_avail[k] = true;
            }
            let codeword = code << (l - d);

            // Insert `codeword` (MSB-first of `l` bits) into binary tree
            let mut cur = 0usize;
            for bit_i in (0..l).rev() {
                let bit = ((codeword >> bit_i) & 1) != 0;
                if bit_i == 0 {
                    if !bit {
                        nodes[cur].left = -(sym as i32) - 1;
                    } else {
                        nodes[cur].right = -(sym as i32) - 1;
                    }
                } else {
                    let next = if !bit { nodes[cur].left } else { nodes[cur].right };
                    let next_idx = if next >= 0 {
                        next as usize
                    } else {
                        let ni = nodes.len();
                        nodes.push(HuffNode { left: i32::MIN, right: i32::MIN });
                        if !bit {
                            nodes[cur].left = ni as i32;
                        } else {
                            nodes[cur].right = ni as i32;
                        }
                        ni
                    };
                    cur = next_idx;
                }
            }
        }

        let single_sym = if used_syms == 1 { Some(last_sym) } else { None };

        // Optional VQ Lookup Table
        let lookup_type = br.read_bits(4).ok_or("Vorbis: EOF cb lookup_type")?;
        let mut vq_q14 = Vec::new();
        if lookup_type == 1 || lookup_type == 2 {
            let min_val = vorbis_float32_unpack_q14(br.read_bits(32).ok_or("Vorbis: EOF cb min")?);
            let delta_val =
                vorbis_float32_unpack_q14(br.read_bits(32).ok_or("Vorbis: EOF cb delta")?);
            let value_bits = (br.read_bits(4).ok_or("Vorbis: EOF cb vbits")? + 1) as u32;
            let seq_p = br.read_bit().ok_or("Vorbis: EOF cb seqp")? != 0;

            let lookup_values = if lookup_type == 1 {
                lookup1_values(entries, dimensions)
            } else {
                entries.saturating_mul(dimensions)
            };
            if lookup_values > 131_072 {
                return Err("Vorbis: Codebook VQ table too large");
            }
            let mut mults = Vec::with_capacity(lookup_values);
            for _ in 0..lookup_values {
                mults.push(br.read_bits(value_bits).ok_or("Vorbis: EOF cb mult")?);
            }

            // Expand VQ entries in Q14 fixed-point (cap total memory cleanly)
            let total = entries.saturating_mul(dimensions);
            if total <= 262_144 && dimensions > 0 {
                vq_q14 = vec![0i32; total];
                if lookup_type == 1 && lookup_values > 0 {
                    for e in 0..entries {
                        let mut last: i32 = 0;
                        let mut idx_div = 1usize;
                        for d in 0..dimensions {
                            let off = (e / idx_div) % lookup_values;
                            let v = (mults[off] as i64 * delta_val as i64 + min_val as i64 + last as i64)
                                .clamp(-1_073_741_824, 1_073_741_824) as i32;
                            vq_q14[e * dimensions + d] = v;
                            if seq_p {
                                last = v;
                            }
                            idx_div = idx_div.saturating_mul(lookup_values).max(1);
                        }
                    }
                } else if lookup_type == 2 {
                    for e in 0..entries {
                        let mut last: i32 = 0;
                        let base = e * dimensions;
                        for d in 0..dimensions {
                            let m = *mults.get(base + d).unwrap_or(&0);
                            let v = (m as i64 * delta_val as i64 + min_val as i64 + last as i64)
                                .clamp(-1_073_741_824, 1_073_741_824) as i32;
                            vq_q14[base + d] = v;
                            if seq_p {
                                last = v;
                            }
                        }
                    }
                }
            }
        } else if lookup_type > 2 {
            return Err("Vorbis: Unsupported codebook lookup type");
        }

        Ok(Self {
            dimensions,
            _entries: entries,
            nodes,
            single_sym,
            vq_q14,
        })
    }

    fn decode_scalar(&self, br: &mut BitReader<'_>) -> Option<usize> {
        if let Some(s) = self.single_sym {
            return Some(s);
        }
        let mut cur = 0usize;
        for _ in 0..33 {
            let bit = br.read_bit()?;
            let next = if bit == 0 {
                self.nodes[cur].left
            } else {
                self.nodes[cur].right
            };
            if next == i32::MIN {
                return None;
            }
            if next < 0 {
                return Some((-next - 1) as usize);
            }
            cur = next as usize;
            if cur >= self.nodes.len() {
                return None;
            }
        }
        None
    }

    #[inline]
    fn vq_slice(&self, sym: usize) -> &[i32] {
        if self.dimensions == 0 || self.vq_q14.is_empty() {
            return &[];
        }
        let start = sym.saturating_mul(self.dimensions);
        let end = start.saturating_add(self.dimensions);
        if end <= self.vq_q14.len() {
            &self.vq_q14[start..end]
        } else {
            &[]
        }
    }
}

/// Pure-integer `floor(entries^(1/dimensions))` per Vorbis I spec.
fn lookup1_values(entries: usize, dims: usize) -> usize {
    if dims == 0 || entries == 0 {
        return 0;
    }
    let mut r = 1usize;
    loop {
        let mut p = 1u128;
        let next = (r + 1) as u128;
        for _ in 0..dims {
            p = p.saturating_mul(next);
            if p > entries as u128 {
                return r;
            }
        }
        r += 1;
    }
}

struct Floor1 {
    partition_classes: Vec<u8>,
    class_dims: Vec<u8>,
    class_subs: Vec<u8>,
    class_masterbooks: Vec<u8>,
    subclass_books: Vec<Vec<i16>>,
    multiplier: u8,
    x_list: Vec<u16>,
    /// Indices sorting `x_list` in ascending order.
    sort_order: Vec<usize>,
    low_neighbor: Vec<usize>,
    high_neighbor: Vec<usize>,
}

enum FloorConfig {
    Floor0,
    Floor1(Floor1),
}

impl FloorConfig {
    fn parse(br: &mut BitReader<'_>) -> Result<Self, &'static str> {
        let ftype = br.read_bits(16).ok_or("Vorbis: EOF floor type")?;
        if ftype == 0 {
            // Skip Floor 0 parameters cleanly
            let _order = br.read_bits(8).ok_or("Vorbis: EOF f0")?;
            let _rate = br.read_bits(16).ok_or("Vorbis: EOF f0")?;
            let _bark = br.read_bits(16).ok_or("Vorbis: EOF f0")?;
            let _amp_bits = br.read_bits(6).ok_or("Vorbis: EOF f0")?;
            let _amp_off = br.read_bits(8).ok_or("Vorbis: EOF f0")?;
            let num_books = br.read_bits(4).ok_or("Vorbis: EOF f0")? + 1;
            for _ in 0..num_books {
                let _ = br.read_bits(8).ok_or("Vorbis: EOF f0 book")?;
            }
            return Ok(Self::Floor0);
        }
        if ftype != 1 {
            return Err("Vorbis: Unknown floor type");
        }
        let partitions = br.read_bits(5).ok_or("Vorbis: EOF f1 parts")? as usize;
        let mut partition_classes = Vec::with_capacity(partitions);
        let mut max_class = 0u8;
        for _ in 0..partitions {
            let c = br.read_bits(4).ok_or("Vorbis: EOF f1 pclass")? as u8;
            if c > max_class {
                max_class = c;
            }
            partition_classes.push(c);
        }
        let num_classes = (max_class as usize) + 1;
        let mut class_dims = Vec::with_capacity(num_classes);
        let mut class_subs = Vec::with_capacity(num_classes);
        let mut class_masterbooks = Vec::with_capacity(num_classes);
        let mut subclass_books = Vec::with_capacity(num_classes);
        for _ in 0..num_classes {
            let dim = (br.read_bits(3).ok_or("Vorbis: EOF f1 cdim")? + 1) as u8;
            let sub = br.read_bits(2).ok_or("Vorbis: EOF f1 csub")? as u8;
            let mb = if sub > 0 {
                br.read_bits(8).ok_or("Vorbis: EOF f1 mb")? as u8
            } else {
                0
            };
            let sc_cnt = 1usize << sub;
            let mut sb = Vec::with_capacity(sc_cnt);
            for _ in 0..sc_cnt {
                let raw = br.read_bits(8).ok_or("Vorbis: EOF f1 sb")? as i16;
                sb.push(raw - 1);
            }
            class_dims.push(dim);
            class_subs.push(sub);
            class_masterbooks.push(mb);
            subclass_books.push(sb);
        }
        let multiplier = (br.read_bits(2).ok_or("Vorbis: EOF f1 mult")? + 1) as u8;
        let rangebits = br.read_bits(4).ok_or("Vorbis: EOF f1 rbits")?;
        let mut x_list = Vec::with_capacity(66);
        x_list.push(0);
        x_list.push(1u16 << rangebits);
        for &cls in &partition_classes {
            let dim = class_dims[cls as usize] as usize;
            for _ in 0..dim {
                let xv = br.read_bits(rangebits).ok_or("Vorbis: EOF f1 x")? as u16;
                x_list.push(xv);
            }
        }
        let values = x_list.len();
        let mut sort_order: Vec<usize> = (0..values).collect();
        sort_order.sort_by_key(|&i| x_list[i]);

        let mut low_neighbor = vec![0usize; values];
        let mut high_neighbor = vec![0usize; values];
        for i in 2..values {
            let xi = x_list[i];
            let mut lo_idx = 0usize;
            let mut lo_x = 0u16;
            let mut hi_idx = 1usize;
            let mut hi_x = u16::MAX;
            for j in 0..i {
                let xj = x_list[j];
                if xj < xi && xj >= lo_x {
                    lo_x = xj;
                    lo_idx = j;
                }
                if xj > xi && xj <= hi_x {
                    hi_x = xj;
                    hi_idx = j;
                }
            }
            low_neighbor[i] = lo_idx;
            high_neighbor[i] = hi_idx;
        }

        Ok(Self::Floor1(Floor1 {
            partition_classes,
            class_dims,
            class_subs,
            class_masterbooks,
            subclass_books,
            multiplier,
            x_list,
            sort_order,
            low_neighbor,
            high_neighbor,
        }))
    }
}

struct ResidueConfig {
    rtype: u16,
    begin: usize,
    end: usize,
    partition_size: usize,
    classifications: usize,
    classbook: usize,
    _cascades: Vec<u8>,
    books: Vec<[i16; 8]>,
}

impl ResidueConfig {
    fn parse(br: &mut BitReader<'_>) -> Result<Self, &'static str> {
        let rtype = br.read_bits(16).ok_or("Vorbis: EOF res type")? as u16;
        if rtype > 2 {
            return Err("Vorbis: Invalid residue type");
        }
        let begin = br.read_bits(24).ok_or("Vorbis: EOF res begin")? as usize;
        let end = br.read_bits(24).ok_or("Vorbis: EOF res end")? as usize;
        let partition_size = (br.read_bits(24).ok_or("Vorbis: EOF res psize")? + 1) as usize;
        let classifications = (br.read_bits(6).ok_or("Vorbis: EOF res cls")? + 1) as usize;
        let classbook = br.read_bits(8).ok_or("Vorbis: EOF res cbook")? as usize;

        let mut cascades = Vec::with_capacity(classifications);
        for _ in 0..classifications {
            let low = br.read_bits(3).ok_or("Vorbis: EOF res casc lo")? as u8;
            let bit = br.read_bit().ok_or("Vorbis: EOF res casc f")?;
            let high = if bit != 0 {
                br.read_bits(5).ok_or("Vorbis: EOF res casc hi")? as u8
            } else {
                0
            };
            cascades.push((high << 3) | low);
        }
        let mut books = vec![[-1i16; 8]; classifications];
        for c in 0..classifications {
            for b in 0..8 {
                if ((cascades[c] >> b) & 1) != 0 {
                    books[c][b] = br.read_bits(8).ok_or("Vorbis: EOF res book")? as i16;
                }
            }
        }
        Ok(Self {
            rtype,
            begin,
            end,
            partition_size,
            classifications,
            classbook,
            _cascades: cascades,
            books,
        })
    }
}

struct MappingConfig {
    coupling_mag: Vec<usize>,
    coupling_ang: Vec<usize>,
    mux: Vec<usize>,
    submap_floor: Vec<usize>,
    submap_residue: Vec<usize>,
}

impl MappingConfig {
    fn parse(br: &mut BitReader<'_>, channels: usize) -> Result<Self, &'static str> {
        let mtype = br.read_bits(16).ok_or("Vorbis: EOF map type")?;
        if mtype != 0 {
            return Err("Vorbis: Unsupported mapping type");
        }
        let submaps = if br.read_bit().ok_or("Vorbis: EOF map subf")? != 0 {
            (br.read_bits(4).ok_or("Vorbis: EOF map subm")? + 1) as usize
        } else {
            1
        };
        let mut coupling_mag = Vec::new();
        let mut coupling_ang = Vec::new();
        if br.read_bit().ok_or("Vorbis: EOF map coup")? != 0 {
            let steps = (br.read_bits(8).ok_or("Vorbis: EOF map csteps")? + 1) as usize;
            let ch_bits = ilog((channels.saturating_sub(1)) as u32);
            for _ in 0..steps {
                let mag = br.read_bits(ch_bits).ok_or("Vorbis: EOF map mag")? as usize;
                let ang = br.read_bits(ch_bits).ok_or("Vorbis: EOF map ang")? as usize;
                if mag < channels && ang < channels && mag != ang {
                    coupling_mag.push(mag);
                    coupling_ang.push(ang);
                }
            }
        }
        let reserved = br.read_bits(2).ok_or("Vorbis: EOF map res")?;
        if reserved != 0 {
            return Err("Vorbis: Invalid mapping reserved field");
        }
        let mut mux = vec![0usize; channels];
        if submaps > 1 {
            for m in &mut mux {
                *m = br.read_bits(4).ok_or("Vorbis: EOF map mux")? as usize;
            }
        }
        let mut submap_floor = Vec::with_capacity(submaps);
        let mut submap_residue = Vec::with_capacity(submaps);
        for _ in 0..submaps {
            let _ = br.read_bits(8).ok_or("Vorbis: EOF map time")?;
            submap_floor.push(br.read_bits(8).ok_or("Vorbis: EOF map fl")? as usize);
            submap_residue.push(br.read_bits(8).ok_or("Vorbis: EOF map rs")? as usize);
        }
        Ok(Self {
            coupling_mag,
            coupling_ang,
            mux,
            submap_floor,
            submap_residue,
        })
    }
}

struct ModeConfig {
    blockflag: bool,
    mapping: usize,
}

struct VorbisDecoder {
    channels: usize,
    sample_rate: u32,
    blocksize: [usize; 2],
    codebooks: Vec<Codebook>,
    floors: Vec<FloorConfig>,
    residues: Vec<ResidueConfig>,
    mappings: Vec<MappingConfig>,
    modes: Vec<ModeConfig>,
    mode_bits: u32,
    prev_window_valid: bool,
    prev_blockflag: usize,
    prev_right: Vec<Vec<i32>>,
    win_half: [Vec<i32>; 2],
}

fn build_vorbis_window(half_n: usize) -> Vec<i32> {
    // Vorbis slope: sin(pi/2 * sin^2((i + 0.5) / half_n * pi/2)) in Q15
    let mut w = vec![0i32; half_n];
    for i in 0..half_n {
        // inner angle in 0..1024 (= 0..pi/2)
        let inner_idx = (((2 * i + 1) * 1024) / (2 * half_n)).min(1024);
        let s = SIN_QTR_1024_Q15[inner_idx] as i64;
        // s^2 in Q30 -> map 0..1.0 to 0..1024
        let s2_idx = (((s * s) >> 20).clamp(0, 1024)) as usize;
        w[i] = SIN_QTR_1024_Q15[s2_idx] as i32;
    }
    w
}

/// Pure-integer in-place radix-2 Cooley-Tukey complex FFT of length `m` (power of 2) in Q15.
fn fft_radix2_q15(re: &mut [i32], im: &mut [i32]) {
    let n = re.len();
    if n <= 1 {
        return;
    }
    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while (j & bit) != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        // step in 4096-circle = 4096 / len (for len <= 4096)
        let mut i = 0usize;
        while i < n {
            for k in 0..half {
                let phase = ((k as u64 * 4096) / (len as u64)) as u32;
                let wr = cos_q15(phase) as i64;
                let wi = -sin_q15(phase) as i64; // e^{-i 2pi k / len}

                let u_r = re[i + k] as i64;
                let u_i = im[i + k] as i64;
                let v_r = re[i + k + half] as i64;
                let v_i = im[i + k + half] as i64;

                let t_r = (v_r * wr - v_i * wi) >> 15;
                let t_i = (v_r * wi + v_i * wr) >> 15;

                // Divide by 2 at each stage to avoid i32 overflow cleanly
                re[i + k] = ((u_r + t_r) >> 1) as i32;
                im[i + k] = ((u_i + t_i) >> 1) as i32;
                re[i + k + half] = ((u_r - t_r) >> 1) as i32;
                im[i + k + half] = ((u_i - t_i) >> 1) as i32;
            }
            i += len;
        }
        len <<= 1;
    }
}

/// Fast pure-integer `O(N log N)` Vorbis IMDCT (`spec[0..N/2]` -> `out[0..N]`).
/// Uses standard N/4-point complex FFT formulation with Q15 twiddles.
fn imdct_vorbis_q15(spec: &[i32], out: &mut [i32]) {
    let n = out.len();
    let n2 = n >> 1;
    let n4 = n >> 2;
    if n < 64 || n4 == 0 || spec.len() < n2 {
        out.fill(0);
        return;
    }

    // Pre-twiddle into N/4 complex FFT buffer
    let mut re = vec![0i32; n4];
    let mut im = vec![0i32; n4];
    for k in 0..n4 {
        let a = spec[n2 - 1 - 2 * k] as i64;
        let b = spec[2 * k] as i64;
        // angle = 2*pi*(k + 1/8) / N = (8*k + 1) * 4096 / (8 * N)
        let phase = (((8 * k as u64 + 1) * 4096) / (8 * n as u64)) as u32;
        let c = cos_q15(phase) as i64;
        let s = sin_q15(phase) as i64;
        re[k] = ((a * c - b * s) >> 15) as i32;
        im[k] = ((b * c + a * s) >> 15) as i32;
    }

    fft_radix2_q15(&mut re, &mut im);

    // Post-twiddle & unfold into N time-domain samples
    // Gain compensation for log2(n4) shifts inside FFT (scale gently to Q15 PCM range)
    let mut gain_shift = (ilog(n4 as u32) as i32) - 4;
    if gain_shift < 0 {
        gain_shift = 0;
    }
    let gs = gain_shift.min(8) as u32;

    let n8 = n >> 3;
    for k in 0..n4 {
        let phase = (((8 * k as u64 + 1) * 4096) / (8 * n as u64)) as u32;
        let c = cos_q15(phase) as i64;
        let s = sin_q15(phase) as i64;
        let xr = re[k] as i64;
        let xi = im[k] as i64;
        let y_r = (((xr * c - xi * s) >> 15) << gs).clamp(-262_144, 262_144) as i32;
        let y_i = (((xi * c + xr * s) >> 15) << gs).clamp(-262_144, 262_144) as i32;

        // Place symmetric quadrants per Vorbis I IMDCT definition
        let idx1 = (n4 + 2 * k) % n;
        let idx2 = (n - 1 - idx1) % n;
        out[idx1] = y_r;
        out[idx2] = -y_r;
        let idx3 = (n4 + n2 + 2 * k) % n;
        let idx4 = (n - 1 - idx3) % n;
        if n8 > 0 {
            out[idx3] = y_i;
            out[idx4] = y_i;
        }
    }
}

fn render_point(x0: i32, y0: i32, x1: i32, y1: i32, x: i32) -> i32 {
    let dy = y1 - y0;
    let adx = (x1 - x0).max(1);
    let ady = dy.abs();
    let err = ady * (x - x0);
    let off = err / adx;
    if dy < 0 { y0 - off } else { y0 + off }
}

fn render_line(x0: i32, y0: i32, x1: i32, y1: i32, out: &mut [u8]) {
    let n = out.len() as i32;
    if x0 >= n || x1 <= x0 {
        return;
    }
    let dy = y1 - y0;
    let adx = (x1 - x0).max(1);
    let ady = dy.abs();
    let base = dy / adx;
    let sy = if dy < 0 { base - 1 } else { base + 1 };
    let ady_rem = ady - base.abs() * adx;
    let mut err = 0i32;
    let mut y = y0;
    if x0 >= 0 && (x0 as usize) < out.len() {
        out[x0 as usize] = y.clamp(0, 255) as u8;
    }
    for x in (x0 + 1)..x1.min(n) {
        err += ady_rem;
        if err >= adx {
            err -= adx;
            y += sy;
        } else {
            y += base;
        }
        if x >= 0 {
            out[x as usize] = y.clamp(0, 255) as u8;
        }
    }
}

impl VorbisDecoder {
    fn from_headers(p0: &[u8], p2: &[u8]) -> Result<Box<Self>, &'static str> {
        if p0.len() < 30 || &p0[0..7] != b"\x01vorbis" {
            return Err("Vorbis: Invalid identification header");
        }
        let ver = u32::from_le_bytes([p0[7], p0[8], p0[9], p0[10]]);
        if ver != 0 {
            return Err("Vorbis: Unsupported Vorbis version");
        }
        let channels = p0[11] as usize;
        let sample_rate = u32::from_le_bytes([p0[12], p0[13], p0[14], p0[15]]);
        let bs0 = 1usize << (p0[28] & 0x0F);
        let bs1 = 1usize << ((p0[28] >> 4) & 0x0F);
        if channels == 0 || channels > 8 || sample_rate == 0 || bs0 < 64 || bs1 < bs0 || bs1 > 8192 {
            return Err("Vorbis: Invalid stream geometry");
        }

        if p2.len() < 8 || &p2[0..7] != b"\x05vorbis" {
            return Err("Vorbis: Missing setup header");
        }
        let mut br = BitReader::new(&p2[7..]);

        // 1. Codebooks
        let cb_cnt = (br.read_bits(8).ok_or("Vorbis: EOF cb count")? + 1) as usize;
        let mut codebooks = Vec::with_capacity(cb_cnt);
        for _ in 0..cb_cnt {
            codebooks.push(Codebook::parse(&mut br)?);
        }

        // 2. Time domain transforms (always zero)
        let time_cnt = (br.read_bits(6).ok_or("Vorbis: EOF time count")? + 1) as usize;
        for _ in 0..time_cnt {
            let _ = br.read_bits(16).ok_or("Vorbis: EOF time")?;
        }

        // 3. Floors
        let floor_cnt = (br.read_bits(6).ok_or("Vorbis: EOF floor count")? + 1) as usize;
        let mut floors = Vec::with_capacity(floor_cnt);
        for _ in 0..floor_cnt {
            floors.push(FloorConfig::parse(&mut br)?);
        }

        // 4. Residues
        let res_cnt = (br.read_bits(6).ok_or("Vorbis: EOF res count")? + 1) as usize;
        let mut residues = Vec::with_capacity(res_cnt);
        for _ in 0..res_cnt {
            residues.push(ResidueConfig::parse(&mut br)?);
        }

        // 5. Mappings
        let map_cnt = (br.read_bits(6).ok_or("Vorbis: EOF map count")? + 1) as usize;
        let mut mappings = Vec::with_capacity(map_cnt);
        for _ in 0..map_cnt {
            mappings.push(MappingConfig::parse(&mut br, channels)?);
        }

        // 6. Modes
        let mode_cnt = (br.read_bits(6).ok_or("Vorbis: EOF mode count")? + 1) as usize;
        let mut modes = Vec::with_capacity(mode_cnt);
        for _ in 0..mode_cnt {
            let blockflag = br.read_bit().ok_or("Vorbis: EOF mode bf")? != 0;
            let _wtype = br.read_bits(16).ok_or("Vorbis: EOF mode wt")?;
            let _ttype = br.read_bits(16).ok_or("Vorbis: EOF mode tt")?;
            let mapping = br.read_bits(8).ok_or("Vorbis: EOF mode map")? as usize;
            modes.push(ModeConfig { blockflag, mapping });
        }

        let mode_bits = ilog((mode_cnt.saturating_sub(1)) as u32);
        let prev_right = vec![vec![0i32; bs1 / 2]; channels];
        let win_half = [build_vorbis_window(bs0 / 2), build_vorbis_window(bs1 / 2)];

        Ok(Box::new(Self {
            channels,
            sample_rate,
            blocksize: [bs0, bs1],
            codebooks,
            floors,
            residues,
            mappings,
            modes,
            mode_bits,
            prev_window_valid: false,
            prev_blockflag: 0,
            prev_right,
            win_half,
        }))
    }

    fn decode_floor(&self, br: &mut BitReader<'_>, fl_idx: usize, n2: usize) -> Option<Vec<u8>> {
        let fl = self.floors.get(fl_idx)?;
        match fl {
            FloorConfig::Floor0 => Some(vec![128u8; n2]),
            FloorConfig::Floor1(f1) => {
                if br.read_bit()? == 0 {
                    return None; // unused / silent channel
                }
                let range: i32 = match f1.multiplier {
                    1 => 256,
                    2 => 128,
                    3 => 86,
                    _ => 64,
                };
                let rbits = ilog((range - 1) as u32);
                let mut y_vals = vec![0i32; f1.x_list.len()];
                y_vals[0] = br.read_bits(rbits)? as i32;
                y_vals[1] = br.read_bits(rbits)? as i32;
                let mut offset = 2usize;

                for &cls_u8 in &f1.partition_classes {
                    let cls = cls_u8 as usize;
                    let cdim = f1.class_dims[cls] as usize;
                    let cbits = f1.class_subs[cls] as u32;
                    let csub = (1u32 << cbits) - 1;
                    let mut cval = 0u32;
                    if cbits > 0 {
                        let mb = self.codebooks.get(f1.class_masterbooks[cls] as usize)?;
                        cval = mb.decode_scalar(br)? as u32;
                    }
                    for _ in 0..cdim {
                        let book_id = f1.subclass_books[cls][(cval & csub) as usize];
                        cval >>= cbits;
                        if offset < y_vals.len() {
                            if book_id >= 0 {
                                let cb = self.codebooks.get(book_id as usize)?;
                                y_vals[offset] = cb.decode_scalar(br)? as i32;
                            } else {
                                y_vals[offset] = 0;
                            }
                            offset += 1;
                        }
                    }
                }

                // Amplitude synthesis (step 2)
                let mut step2 = vec![false; y_vals.len()];
                let mut final_y = vec![0i32; y_vals.len()];
                step2[0] = true;
                step2[1] = true;
                final_y[0] = y_vals[0];
                final_y[1] = y_vals[1];

                for i in 2..y_vals.len() {
                    let lo = f1.low_neighbor[i];
                    let hi = f1.high_neighbor[i];
                    let pred = render_point(
                        f1.x_list[lo] as i32,
                        final_y[lo],
                        f1.x_list[hi] as i32,
                        final_y[hi],
                        f1.x_list[i] as i32,
                    );
                    let val = y_vals[i];
                    let highroom = range - pred;
                    let lowroom = pred;
                    let room = highroom.min(lowroom) * 2;
                    if val != 0 {
                        step2[lo] = true;
                        step2[hi] = true;
                        step2[i] = true;
                        final_y[i] = if val >= room {
                            if highroom > lowroom {
                                val - lowroom + pred
                            } else {
                                pred - val + highroom - 1
                            }
                        } else if (val & 1) != 0 {
                            pred - ((val + 1) >> 1)
                        } else {
                            pred + (val >> 1)
                        };
                    } else {
                        final_y[i] = pred;
                    }
                }

                // Piecewise linear curve render
                let mut curve = vec![0u8; n2];
                let mut hx = 0i32;
                let mut hy = (final_y[0] * f1.multiplier as i32).clamp(0, 255);
                for &idx in &f1.sort_order {
                    if idx == 0 || !step2[idx] {
                        continue;
                    }
                    let nx = f1.x_list[idx] as i32;
                    let ny = (final_y[idx] * f1.multiplier as i32).clamp(0, 255);
                    render_line(hx, hy, nx, ny, &mut curve);
                    hx = nx;
                    hy = ny;
                }
                if hx < n2 as i32 {
                    for v in &mut curve[(hx.max(0) as usize)..n2] {
                        *v = hy as u8;
                    }
                }
                Some(curve)
            }
        }
    }

    fn decode_residue(
        &self,
        br: &mut BitReader<'_>,
        res_idx: usize,
        ch_list: &[usize],
        do_not_decode: &[bool],
        n2: usize,
        spectra: &mut [Vec<i32>],
    ) {
        let Some(res) = self.residues.get(res_idx) else {
            return;
        };
        let Some(cbook) = self.codebooks.get(res.classbook) else {
            return;
        };
        let ch_cnt = ch_list.len();
        if ch_cnt == 0 || cbook.dimensions == 0 || res.partition_size == 0 {
            return;
        }
        let max_end = if res.rtype == 2 { n2 * ch_cnt } else { n2 };
        let r_begin = res.begin.min(max_end);
        let r_end = res.end.min(max_end);
        if r_end <= r_begin {
            return;
        }
        let n_to_read = r_end - r_begin;
        let parts_to_read = n_to_read / res.partition_size;
        let classwords = cbook.dimensions;
        if parts_to_read == 0 {
            return;
        }

        if res.rtype == 2 {
            if ch_list.iter().all(|&c| do_not_decode[c]) {
                return;
            }
            let mut classifications = vec![0usize; parts_to_read + classwords];
            for pass in 0..8usize {
                let mut pcount = 0usize;
                while pcount < parts_to_read {
                    if pass == 0 {
                        let Some(mut temp) = cbook.decode_scalar(br) else {
                            return;
                        };
                        for k in (0..classwords).rev() {
                            if pcount + k < classifications.len() {
                                classifications[pcount + k] = temp % res.classifications;
                            }
                            temp /= res.classifications;
                        }
                    }
                    for _ in 0..classwords {
                        if pcount >= parts_to_read {
                            break;
                        }
                        let cls = classifications[pcount];
                        let bk_id = res.books[cls][pass];
                        if bk_id >= 0 {
                            if let Some(bk) = self.codebooks.get(bk_id as usize) {
                                let off = r_begin + pcount * res.partition_size;
                                let dim = bk.dimensions.max(1);
                                let mut i = 0usize;
                                while i < res.partition_size {
                                    let Some(sym) = bk.decode_scalar(br) else {
                                        return;
                                    };
                                    let vq = bk.vq_slice(sym);
                                    for d in 0..dim {
                                        let pos = off + i + d;
                                        let ch = ch_list[pos % ch_cnt];
                                        let bin = pos / ch_cnt;
                                        if bin < n2 && d < vq.len() {
                                            spectra[ch][bin] = spectra[ch][bin].saturating_add(vq[d]);
                                        }
                                    }
                                    i += dim;
                                }
                            }
                        }
                        pcount += 1;
                    }
                }
            }
        } else {
            let mut classifications = vec![vec![0usize; parts_to_read + classwords]; ch_cnt];
            for pass in 0..8usize {
                let mut pcount = 0usize;
                while pcount < parts_to_read {
                    if pass == 0 {
                        for (j, &ch) in ch_list.iter().enumerate() {
                            if do_not_decode[ch] {
                                continue;
                            }
                            let Some(mut temp) = cbook.decode_scalar(br) else {
                                return;
                            };
                            for k in (0..classwords).rev() {
                                if pcount + k < classifications[j].len() {
                                    classifications[j][pcount + k] = temp % res.classifications;
                                }
                                temp /= res.classifications;
                            }
                        }
                    }
                    for _ in 0..classwords {
                        if pcount >= parts_to_read {
                            break;
                        }
                        for (j, &ch) in ch_list.iter().enumerate() {
                            if do_not_decode[ch] {
                                continue;
                            }
                            let cls = classifications[j][pcount];
                            let bk_id = res.books[cls][pass];
                            if bk_id >= 0 {
                                if let Some(bk) = self.codebooks.get(bk_id as usize) {
                                    let off = r_begin + pcount * res.partition_size;
                                    let dim = bk.dimensions.max(1);
                                    if res.rtype == 0 {
                                        let step = (res.partition_size / dim).max(1);
                                        for s in 0..step {
                                            let Some(sym) = bk.decode_scalar(br) else {
                                                return;
                                            };
                                            let vq = bk.vq_slice(sym);
                                            for d in 0..dim {
                                                let bin = off + s + d * step;
                                                if bin < n2 && d < vq.len() {
                                                    spectra[ch][bin] =
                                                        spectra[ch][bin].saturating_add(vq[d]);
                                                }
                                            }
                                        }
                                    } else {
                                        let mut i = 0usize;
                                        while i < res.partition_size {
                                            let Some(sym) = bk.decode_scalar(br) else {
                                                return;
                                            };
                                            let vq = bk.vq_slice(sym);
                                            for d in 0..dim {
                                                let bin = off + i + d;
                                                if bin < n2 && d < vq.len() {
                                                    spectra[ch][bin] =
                                                        spectra[ch][bin].saturating_add(vq[d]);
                                                }
                                            }
                                            i += dim;
                                        }
                                    }
                                }
                            }
                        }
                        pcount += 1;
                    }
                }
            }
        }
    }

    fn decode_audio_packet(&mut self, pkt: &[u8], out_pcm: &mut Vec<i16>, out_ch: usize) {
        if pkt.is_empty() {
            return;
        }
        let mut br = BitReader::new(pkt);
        if br.read_bit() != Some(0) {
            return; // not an audio packet
        }
        let Some(mode_num) = br.read_bits(self.mode_bits) else {
            return;
        };
        let Some(mode) = self.modes.get(mode_num as usize) else {
            return;
        };
        let bf = if mode.blockflag { 1usize } else { 0usize };
        let n = self.blocksize[bf];
        let n2 = n >> 1;
        let map_idx = mode.mapping;
        if map_idx >= self.mappings.len() {
            return;
        }

        let (prev_wf, next_wf) = if bf == 1 {
            let p = br.read_bit().unwrap_or(0) != 0;
            let nx = br.read_bit().unwrap_or(0) != 0;
            (p, nx)
        } else {
            (false, false)
        };

        // 1. Decode Floor per channel
        let mut floor_curves: Vec<Option<Vec<u8>>> = Vec::with_capacity(self.channels);
        let mut no_residue = vec![false; self.channels];
        for ch in 0..self.channels {
            let sm = self.mappings[map_idx].mux[ch];
            let fl_idx = *self.mappings[map_idx].submap_floor.get(sm).unwrap_or(&0);
            let curve = self.decode_floor(&mut br, fl_idx, n2);
            no_residue[ch] = curve.is_none();
            floor_curves.push(curve);
        }

        // Propagate nonzero across coupled channel pairs
        let coupling_len = self.mappings[map_idx].coupling_mag.len();
        for c in 0..coupling_len {
            let m = self.mappings[map_idx].coupling_mag[c];
            let a = self.mappings[map_idx].coupling_ang[c];
            if !no_residue[m] || !no_residue[a] {
                no_residue[m] = false;
                no_residue[a] = false;
            }
        }

        // 2. Decode Residue per submap
        let mut spectra = vec![vec![0i32; n2]; self.channels];
        let submaps = self.mappings[map_idx].submap_residue.len();
        for sm in 0..submaps {
            let mut ch_list = Vec::new();
            for ch in 0..self.channels {
                if self.mappings[map_idx].mux[ch] == sm {
                    ch_list.push(ch);
                }
            }
            let res_idx = self.mappings[map_idx].submap_residue[sm];
            self.decode_residue(&mut br, res_idx, &ch_list, &no_residue, n2, &mut spectra);
        }

        // 3. Inverse Channel Coupling (exact integer Vorbis polar uncoupling)
        for c in (0..coupling_len).rev() {
            let m_ch = self.mappings[map_idx].coupling_mag[c];
            let a_ch = self.mappings[map_idx].coupling_ang[c];
            for i in 0..n2 {
                let m = spectra[m_ch][i];
                let a = spectra[a_ch][i];
                let (nm, na) = if m > 0 {
                    if a > 0 { (m, m - a) } else { (m + a, m) }
                } else if a > 0 {
                    (m, m + a)
                } else {
                    (m - a, m)
                };
                spectra[m_ch][i] = nm;
                spectra[a_ch][i] = na;
            }
        }

        // 4. Dot product: Residue (Q14) * Floor1_inv_dB (Q15) -> Q14 spectrum, then IMDCT + Window
        let mut time_ch = vec![vec![0i32; n]; self.channels];
        let left_start = if bf == 1 && !prev_wf {
            n / 4 - self.blocksize[0] / 4
        } else {
            0
        };
        let left_n = if bf == 1 && !prev_wf {
            self.blocksize[0] / 2
        } else {
            n2
        };
        let right_start = if bf == 1 && !next_wf {
            (3 * n) / 4 - self.blocksize[0] / 4
        } else {
            n2
        };
        let right_n = if bf == 1 && !next_wf {
            self.blocksize[0] / 2
        } else {
            n2
        };
        let left_win = if bf == 1 && !prev_wf { &self.win_half[0] } else { &self.win_half[bf] };
        let right_win = if bf == 1 && !next_wf { &self.win_half[0] } else { &self.win_half[bf] };

        for ch in 0..self.channels {
            if let Some(curve) = &floor_curves[ch] {
                for i in 0..n2 {
                    let g = FLOOR1_INV_DB_Q15[curve[i] as usize] as i64;
                    spectra[ch][i] = ((spectra[ch][i] as i64 * g) >> 15) as i32;
                }
                imdct_vorbis_q15(&spectra[ch], &mut time_ch[ch]);
                // Apply Vorbis window
                for i in 0..left_start {
                    time_ch[ch][i] = 0;
                }
                for i in 0..left_n {
                    let idx = left_start + i;
                    time_ch[ch][idx] = ((time_ch[ch][idx] as i64 * left_win[i] as i64) >> 15) as i32;
                }
                for i in 0..right_n {
                    let idx = right_start + i;
                    let w = right_win[right_n - 1 - i] as i64;
                    time_ch[ch][idx] = ((time_ch[ch][idx] as i64 * w) >> 15) as i32;
                }
                for i in (right_start + right_n)..n {
                    time_ch[ch][i] = 0;
                }
            }
        }

        // 5. Overlap-add with previous frame's right half
        if self.prev_window_valid {
            let prev_n = self.blocksize[self.prev_blockflag];
            let prev_half = prev_n >> 1;
            let overlap_len = left_n.min(prev_half);
            let prev_off = (prev_half - overlap_len) / 2;
            let cur_off = left_start;
            let emit_frames = (prev_half / 2) + (n / 4);

            for f in 0..emit_frames {
                for c in 0..out_ch {
                    let ch = c.min(self.channels - 1);
                    let prev_s = if f < prev_half - prev_off {
                        self.prev_right[ch][prev_off + f]
                    } else {
                        0
                    };
                    let cur_s = if f < n2 - cur_off {
                        time_ch[ch][cur_off + f]
                    } else {
                        0
                    };
                    let sample = (prev_s + cur_s).clamp(-32767, 32767) as i16;
                    out_pcm.push(sample);
                }
            }
        }

        for ch in 0..self.channels {
            self.prev_right[ch].clear();
            self.prev_right[ch].extend_from_slice(&time_ch[ch][n2..n]);
        }
        self.prev_blockflag = bf;
        self.prev_window_valid = true;
    }
}

/// Reassembles logical Ogg packets from sequential `"OggS"` pages cleanly across page boundaries.
fn extract_ogg_packets(bytes: &[u8], max_packets: usize) -> Vec<Vec<u8>> {
    let mut packets = Vec::new();
    let mut current = Vec::new();
    let mut off = 0usize;

    while off + 27 <= bytes.len() && packets.len() < max_packets {
        if &bytes[off..off + 4] != b"OggS" {
            off += 1;
            continue;
        }
        let seg_cnt = bytes[off + 26] as usize;
        let seg_start = off + 27;
        if seg_start + seg_cnt > bytes.len() {
            break;
        }
        let mut data_pos = seg_start + seg_cnt;
        for &lacing in &bytes[seg_start..seg_start + seg_cnt] {
            let l = lacing as usize;
            let end = data_pos.saturating_add(l).min(bytes.len());
            current.extend_from_slice(&bytes[data_pos..end]);
            data_pos = end;
            if lacing < 255 {
                packets.push(core::mem::take(&mut current));
                if packets.len() >= max_packets {
                    break;
                }
            }
        }
        off = data_pos.max(off + 27);
    }
    packets
}

/// Decodes an Ogg Vorbis (`.ogg` / `.oga`) bitstream into playable signed 16-bit PCM (`max_seconds` cap).
pub fn decode_ogg_vorbis(bytes: &[u8], max_seconds: u32) -> Result<DecodedPcm, &'static str> {
    let packets = extract_ogg_packets(bytes, 4096);
    if packets.len() < 3 {
        return Err("Vorbis: Incomplete Ogg Vorbis header packets");
    }
    let mut dec = VorbisDecoder::from_headers(&packets[0], &packets[2])?;
    let out_ch = dec.channels.min(2);
    let max_samples = (dec.sample_rate as usize)
        .saturating_mul(max_seconds.clamp(1, 30) as usize)
        .saturating_mul(out_ch);

    let mut samples = Vec::with_capacity(max_samples.min(262_144));
    for pkt in &packets[3..] {
        if samples.len() >= max_samples {
            break;
        }
        dec.decode_audio_packet(pkt, &mut samples, out_ch);
    }

    let mut info = AudioInfo::empty(AudioFormat::OggVorbis, "Ogg Vorbis");
    info.sample_rate = dec.sample_rate;
    info.channels = out_ch as u8;
    info.bits_per_sample = 16;
    info.playable = true;
    info.duration_ms = if dec.sample_rate > 0 {
        ((samples.len() / out_ch) as u64 * 1000) / (dec.sample_rate as u64)
    } else {
        0
    };
    if packets[1].len() > 7 && &packets[1][0..7] == b"\x03vorbis" {
        let (t, a, al) = parse_vorbis_comments(&packets[1][7..]);
        info.title = t;
        info.artist = a;
        info.album = al;
    }

    Ok(DecodedPcm {
        info,
        sample_rate: dec.sample_rate,
        channels: out_ch as u8,
        samples,
    })
}
