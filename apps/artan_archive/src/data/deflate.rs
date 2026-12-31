//! # Pure-Rust RFC 1951 DEFLATE (Inflater & Deflater) + RFC 1952 GZIP (`src/data/deflate.rs`)

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::data::crypto::crc32;

const MAX_INFLATE_BYTES: usize = 32 * 1024 * 1024;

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

// ============================================================================
// RFC 1951 Raw DEFLATE Inflater
// ============================================================================

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    bits: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            bits: 0,
        }
    }

    fn need(&mut self, n: u8) -> bool {
        while self.bits < n {
            if self.pos >= self.data.len() {
                return false;
            }
            self.buf |= (self.data[self.pos] as u32) << self.bits;
            self.pos += 1;
            self.bits += 8;
        }
        true
    }

    fn read_bits(&mut self, n: u8) -> Option<u32> {
        if n == 0 {
            return Some(0);
        }
        if !self.need(n) {
            return None;
        }
        let v = self.buf & ((1u32 << n) - 1);
        self.buf >>= n;
        self.bits -= n;
        Some(v)
    }

    fn align_byte(&mut self) {
        let drop = self.bits & 7;
        self.buf >>= drop;
        self.bits -= drop;
    }
}

struct HuffTable {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn build(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 15 {
                return Err("Bad Huffman code length");
            }
            if l > 0 {
                counts[l as usize] += 1;
            }
        }
        let mut offs = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..=15 {
            offs[bits] = total;
            total += counts[bits];
        }
        let mut symbols = vec![0u16; total as usize];
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                let idx = offs[l as usize] as usize;
                symbols[idx] = sym as u16;
                offs[l as usize] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, &'static str> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0i32;
        for len in 1..=15 {
            let bit = br.read_bits(1).ok_or("EOF in Huffman")? as i32;
            code |= bit;
            let count = self.counts[len] as i32;
            if code - count < first {
                return Ok(self.symbols[(index + (code - first)) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("Invalid Huffman code")
    }
}

pub fn inflate_raw(input: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut br = BitReader::new(input);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1).ok_or("EOF in DEFLATE")?;
        let btype = br.read_bits(2).ok_or("EOF in DEFLATE")?;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_bits(16).ok_or("EOF in stored block")? as usize;
                let nlen = br.read_bits(16).ok_or("EOF in stored block")? as u16;
                if (len as u16) != !nlen {
                    return Err("Corrupt stored DEFLATE block");
                }
                if out.len().saturating_add(len) > MAX_INFLATE_BYTES {
                    return Err("Decompressed entry exceeds 32 MiB");
                }
                for _ in 0..len {
                    out.push(br.read_bits(8).ok_or("EOF in stored block")? as u8);
                }
            }
            1 | 2 => {
                let (lit_tbl, dist_tbl) = if btype == 1 {
                    let mut ll = [0u8; 288];
                    for v in &mut ll[0..=143] {
                        *v = 8;
                    }
                    for v in &mut ll[144..=255] {
                        *v = 9;
                    }
                    for v in &mut ll[256..=279] {
                        *v = 7;
                    }
                    for v in &mut ll[280..=287] {
                        *v = 8;
                    }
                    let dl = [5u8; 32];
                    (HuffTable::build(&ll)?, HuffTable::build(&dl)?)
                } else {
                    let hlit = br.read_bits(5).ok_or("EOF")? as usize + 257;
                    let hdist = br.read_bits(5).ok_or("EOF")? as usize + 1;
                    let hclen = br.read_bits(4).ok_or("EOF")? as usize + 4;
                    let mut cl = [0u8; 19];
                    for i in 0..hclen {
                        cl[CL_ORDER[i]] = br.read_bits(3).ok_or("EOF")? as u8;
                    }
                    let cl_tbl = HuffTable::build(&cl)?;
                    let mut lens = Vec::with_capacity(hlit + hdist);
                    while lens.len() < hlit + hdist {
                        let sym = cl_tbl.decode(&mut br)?;
                        match sym {
                            0..=15 => lens.push(sym as u8),
                            16 => {
                                let prev = *lens.last().ok_or("Bad repeat")?;
                                let rep = br.read_bits(2).ok_or("EOF")? as usize + 3;
                                for _ in 0..rep {
                                    lens.push(prev);
                                }
                            }
                            17 => {
                                let rep = br.read_bits(3).ok_or("EOF")? as usize + 3;
                                for _ in 0..rep {
                                    lens.push(0);
                                }
                            }
                            18 => {
                                let rep = br.read_bits(7).ok_or("EOF")? as usize + 11;
                                for _ in 0..rep {
                                    lens.push(0);
                                }
                            }
                            _ => return Err("Bad CL symbol"),
                        }
                    }
                    if lens.len() < hlit + hdist {
                        return Err("Truncated Huffman lengths");
                    }
                    (
                        HuffTable::build(&lens[..hlit])?,
                        HuffTable::build(&lens[hlit..hlit + hdist])?,
                    )
                };

                loop {
                    let sym = lit_tbl.decode(&mut br)?;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let li = (sym - 257) as usize;
                        if li >= 29 {
                            return Err("Bad length symbol");
                        }
                        let length = LEN_BASE[li] as usize
                            + br.read_bits(LEN_EXTRA[li]).ok_or("EOF")? as usize;
                        let di = dist_tbl.decode(&mut br)? as usize;
                        if di >= 30 {
                            return Err("Bad distance symbol");
                        }
                        let dist = DIST_BASE[di] as usize
                            + br.read_bits(DIST_EXTRA[di]).ok_or("EOF")? as usize;
                        if dist == 0 || dist > out.len() {
                            return Err("Bad back-reference distance");
                        }
                        if out.len().saturating_add(length) > MAX_INFLATE_BYTES {
                            return Err("Decompressed entry exceeds 32 MiB");
                        }
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                }
            }
            _ => return Err("Invalid DEFLATE block type"),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}

// ============================================================================
// RFC 1951 Raw DEFLATE Compressor (LZ77 + Fixed Huffman BTYPE=1)
// ============================================================================

struct BitWriter {
    out: Vec<u8>,
    buf: u32,
    bits: u8,
}

impl BitWriter {
    fn new(cap: usize) -> Self {
        Self {
            out: Vec::with_capacity(cap),
            buf: 0,
            bits: 0,
        }
    }

    /// Writes `n` bits LSB-first (used for block headers and extra bits).
    #[inline]
    fn write_bits_lsb(&mut self, val: u32, n: u8) {
        self.buf |= (val & ((1u32 << n) - 1)) << self.bits;
        self.bits += n;
        while self.bits >= 8 {
            self.out.push((self.buf & 0xFF) as u8);
            self.buf >>= 8;
            self.bits -= 8;
        }
    }

    /// Writes `n` bits MSB-first (required by RFC 1951 for canonical Huffman codes!).
    #[inline]
    fn write_bits_msb(&mut self, code: u32, n: u8) {
        let mut rev = 0u32;
        for i in 0..n {
            if ((code >> (n - 1 - i)) & 1) != 0 {
                rev |= 1u32 << i;
            }
        }
        self.write_bits_lsb(rev, n);
    }

    fn write_fixed_litlen(&mut self, sym: u16) {
        if sym <= 143 {
            self.write_bits_msb(0x30 + sym as u32, 8);
        } else if sym <= 255 {
            self.write_bits_msb(0x190 + (sym - 144) as u32, 9);
        } else if sym <= 279 {
            self.write_bits_msb((sym - 256) as u32, 7);
        } else {
            self.write_bits_msb(0xC0 + (sym - 280) as u32, 8);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.out.push((self.buf & 0xFF) as u8);
        }
        self.out
    }
}

fn find_len_code(len: usize) -> (u16, u8, u32) {
    for i in (0..29).rev() {
        let base = LEN_BASE[i] as usize;
        if len >= base {
            return (257 + i as u16, LEN_EXTRA[i], (len - base) as u32);
        }
    }
    (257, 0, 0)
}

fn find_dist_code(dist: usize) -> (u16, u8, u32) {
    for i in (0..30).rev() {
        let base = DIST_BASE[i] as usize;
        if dist >= base {
            return (i as u16, DIST_EXTRA[i], (dist - base) as u32);
        }
    }
    (0, 0, 0)
}

#[inline]
fn hash3(data: &[u8], pos: usize) -> usize {
    let h = ((data[pos] as usize) << 8) ^ ((data[pos + 1] as usize) << 4) ^ (data[pos + 2] as usize);
    h & 4095
}

/// Compresses `input` into a raw RFC 1951 DEFLATE stream using LZ77 + Fixed Huffman.
pub fn deflate_raw(input: &[u8]) -> Vec<u8> {
    if input.is_empty() {
        // BFINAL=1, BTYPE=01 (Fixed), EOB (256 -> 0000000)
        return vec![0x03, 0x00];
    }

    let mut bw = BitWriter::new(input.len() / 2 + 16);
    bw.write_bits_lsb(1, 1); // BFINAL = 1
    bw.write_bits_lsb(1, 2); // BTYPE = 01 (Fixed Huffman)

    let mut head = vec![u32::MAX; 4096];
    let mut prev = vec![u32::MAX; input.len().min(32768)];
    let mut pos = 0usize;
    let n = input.len();

    while pos < n {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;

        if pos + 3 <= n {
            let h = hash3(input, pos);
            let mut cand = head[h];
            let mut chain = 0usize;
            while cand != u32::MAX && chain < 24 {
                let cpos = cand as usize;
                let dist = pos.saturating_sub(cpos);
                if dist == 0 || dist > 32768 {
                    break;
                }
                let max_l = (n - pos).min(258);
                if max_l > best_len && input[cpos + best_len] == input[pos + best_len] {
                    let mut l = 0usize;
                    while l < max_l && input[cpos + l] == input[pos + l] {
                        l += 1;
                    }
                    if l >= 3 && l > best_len {
                        best_len = l;
                        best_dist = dist;
                        if l >= 64 {
                            break;
                        }
                    }
                }
                cand = prev[cpos & 32767];
                chain += 1;
            }
            prev[pos & 32767] = head[h];
            head[h] = pos as u32;
        }

        if best_len >= 3 {
            let (l_sym, l_ex_bits, l_ex_val) = find_len_code(best_len);
            bw.write_fixed_litlen(l_sym);
            if l_ex_bits > 0 {
                bw.write_bits_lsb(l_ex_val, l_ex_bits);
            }
            let (d_sym, d_ex_bits, d_ex_val) = find_dist_code(best_dist);
            bw.write_bits_msb(d_sym as u32, 5);
            if d_ex_bits > 0 {
                bw.write_bits_lsb(d_ex_val, d_ex_bits);
            }
            // Register skipped positions into hash table for better ratios
            let end_pos = pos + best_len;
            pos += 1;
            while pos < end_pos {
                if pos + 3 <= n {
                    let h = hash3(input, pos);
                    prev[pos & 32767] = head[h];
                    head[h] = pos as u32;
                }
                pos += 1;
            }
        } else {
            bw.write_fixed_litlen(input[pos] as u16);
            pos += 1;
        }
    }

    bw.write_fixed_litlen(256); // End of block
    bw.finish()
}

// ============================================================================
// RFC 1952 GZIP Parser & Writer
// ============================================================================

pub fn parse_gzip(bytes: &[u8], fallback_name: &str) -> Result<(String, Vec<u8>), &'static str> {
    if bytes.len() < 18 || bytes[0] != 0x1F || bytes[1] != 0x8B {
        return Err("Not a valid GZIP stream");
    }
    if bytes[2] != 8 {
        return Err("Unsupported GZIP compression method");
    }
    let flg = bytes[3];
    let mut off = 10usize;

    // FEXTRA
    if (flg & 0x04) != 0 {
        if off + 2 > bytes.len() {
            return Err("Truncated GZIP FEXTRA");
        }
        let xlen = u16::from_le_bytes([bytes[off], bytes[off + 1]]) as usize;
        off += 2 + xlen;
    }
    // FNAME
    let mut fname = String::new();
    if (flg & 0x08) != 0 {
        let start = off;
        while off < bytes.len() && bytes[off] != 0 {
            off += 1;
        }
        if off >= bytes.len() {
            return Err("Truncated GZIP FNAME");
        }
        if let Ok(s) = core::str::from_utf8(&bytes[start..off]) {
            fname = String::from(s);
        }
        off += 1;
    }
    // FCOMMENT
    if (flg & 0x10) != 0 {
        while off < bytes.len() && bytes[off] != 0 {
            off += 1;
        }
        if off >= bytes.len() {
            return Err("Truncated GZIP FCOMMENT");
        }
        off += 1;
    }
    // FHCRC
    if (flg & 0x02) != 0 {
        off += 2;
    }
    if off + 8 > bytes.len() {
        return Err("Truncated GZIP payload");
    }

    let payload = &bytes[off..bytes.len() - 8];
    let dec = inflate_raw(payload)?;
    let trailer = &bytes[bytes.len() - 8..];
    let expect_crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    if crc32(&dec) != expect_crc {
        return Err("GZIP CRC32 mismatch");
    }

    if fname.is_empty() {
        let base = fallback_name.rsplit('/').next().unwrap_or("file");
        let stripped = base
            .strip_suffix(".gz")
            .or_else(|| base.strip_suffix(".GZ"))
            .unwrap_or(base);
        fname = String::from(if stripped.is_empty() { "file" } else { stripped });
    }
    Ok((fname, dec))
}

pub fn build_gzip(data: &[u8], orig_name: &str) -> Vec<u8> {
    let deflated = deflate_raw(data);
    let mut out = Vec::with_capacity(18 + orig_name.len() + deflated.len());
    out.extend_from_slice(&[0x1F, 0x8B, 0x08]);
    let has_name = !orig_name.is_empty();
    out.push(if has_name { 0x08 } else { 0x00 }); // FLG
    out.extend_from_slice(&0u32.to_le_bytes()); // MTIME
    out.push(0x00); // XFL
    out.push(0x03); // OS = Unix
    if has_name {
        out.extend_from_slice(orig_name.as_bytes());
        out.push(0);
    }
    out.extend_from_slice(&deflated);
    out.extend_from_slice(&crc32(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}
