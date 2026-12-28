//! # Zero-Dependency Pure-Rust TAR (`ustar`) & PKZIP (`Stored` + RFC 1951 `DEFLATE`) Codec

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u32,
    pub packed_size: u32,
    pub method: &'static str,
    pub crc32: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct ParsedArchive {
    pub kind: &'static str,
    pub entries: Vec<ArchiveEntry>,
}

/// IEEE 802.3 CRC32 used by ZIP headers.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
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

#[inline]
fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

#[inline]
fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

pub fn parse_archive(bytes: &[u8]) -> Result<ParsedArchive, &'static str> {
    if bytes.len() >= 4 && bytes[0..2] == [b'P', b'K'] {
        parse_zip(bytes)
    } else if bytes.len() >= 512 {
        parse_tar(bytes)
    } else {
        Err("Unsupported or truncated archive")
    }
}

// ============================================================================
// POSIX TAR (`ustar`) Parser & Writer
// ============================================================================

fn parse_octal(field: &[u8]) -> u64 {
    let mut val = 0u64;
    for &b in field {
        if b == 0 || b == b' ' {
            if val > 0 {
                break;
            }
            continue;
        }
        if (b'0'..=b'7').contains(&b) {
            val = (val << 3) | ((b - b'0') as u64);
        }
    }
    val
}

fn parse_tar(bytes: &[u8]) -> Result<ParsedArchive, &'static str> {
    let mut entries = Vec::new();
    let mut off = 0usize;
    while off + 512 <= bytes.len() {
        let hdr = &bytes[off..off + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = hdr[0..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name_raw = core::str::from_utf8(&hdr[0..name_end]).unwrap_or("");
        let pref_end = hdr[345..500].iter().position(|&b| b == 0).unwrap_or(155);
        let pref = core::str::from_utf8(&hdr[345..345 + pref_end]).unwrap_or("");
        let full_name = if !pref.is_empty() {
            format!("{}/{}", pref.trim_end_matches('/'), name_raw)
        } else {
            String::from(name_raw)
        };
        if full_name.is_empty() {
            break;
        }
        let size = parse_octal(&hdr[124..136]) as usize;
        let typeflag = hdr[156];
        let is_dir = typeflag == b'5' || full_name.ends_with('/');
        off += 512;
        if off + size > bytes.len() {
            break;
        }
        let data = if is_dir {
            Vec::new()
        } else {
            bytes[off..off + size].to_vec()
        };
        let c = crc32(&data);
        entries.push(ArchiveEntry {
            name: full_name,
            is_dir,
            size: size as u32,
            packed_size: size as u32,
            method: "TAR",
            crc32: c,
            data,
        });
        let blocks = (size + 511) / 512;
        off += blocks * 512;
    }
    if entries.is_empty() {
        return Err("Not a valid TAR archive");
    }
    Ok(ParsedArchive {
        kind: "TAR",
        entries,
    })
}

pub fn build_tar(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, data) in files {
        let mut hdr = [0u8; 512];
        let nb = name.as_bytes();
        let nlen = nb.len().min(99);
        hdr[..nlen].copy_from_slice(&nb[..nlen]);
        hdr[100..107].copy_from_slice(b"0000644");
        hdr[108..115].copy_from_slice(b"0000000");
        hdr[116..123].copy_from_slice(b"0000000");
        let sz_s = format!("{:011o}", data.len());
        hdr[124..135].copy_from_slice(sz_s.as_bytes());
        hdr[136..147].copy_from_slice(b"00000000000");
        hdr[148..156].fill(b' ');
        hdr[156] = b'0';
        hdr[257..263].copy_from_slice(b"ustar\0");
        hdr[263..265].copy_from_slice(b"00");
        let csum: u32 = hdr.iter().map(|&b| b as u32).sum();
        let cs_s = format!("{:06o}\0 ", csum);
        hdr[148..156].copy_from_slice(cs_s.as_bytes());
        out.extend_from_slice(&hdr);
        out.extend_from_slice(data);
        let pad = (512 - (data.len() % 512)) % 512;
        out.resize(out.len() + pad, 0);
    }
    out.resize(out.len() + 1024, 0);
    out
}

// ============================================================================
// PKZIP Parser (`Stored` + RFC 1951 `DEFLATE`) & Writer
// ============================================================================

fn parse_zip(bytes: &[u8]) -> Result<ParsedArchive, &'static str> {
    // Locate End of Central Directory (`PK\x05\x06`) or fall back to sequential local headers.
    let mut entries = Vec::new();
    let mut off = 0usize;
    while off + 30 <= bytes.len() {
        if bytes[off..off + 4] != [0x50, 0x4B, 0x03, 0x04] {
            break;
        }
        let method = le16(bytes, off + 8);
        let crc = le32(bytes, off + 14);
        let comp_sz = le32(bytes, off + 18) as usize;
        let uncomp_sz = le32(bytes, off + 22) as usize;
        let name_len = le16(bytes, off + 26) as usize;
        let extra_len = le16(bytes, off + 28) as usize;
        let name_off = off + 30;
        if name_off + name_len + extra_len > bytes.len() {
            break;
        }
        let name = String::from(
            core::str::from_utf8(&bytes[name_off..name_off + name_len]).unwrap_or("entry"),
        );
        let data_off = name_off + name_len + extra_len;
        if data_off + comp_sz > bytes.len() {
            break;
        }
        let raw = &bytes[data_off..data_off + comp_sz];
        let is_dir = name.ends_with('/');
        let (method_str, data) = if is_dir {
            ("Dir", Vec::new())
        } else if method == 0 {
            ("Store", raw.to_vec())
        } else if method == 8 {
            let dec = inflate_raw(raw).unwrap_or_default();
            ("Deflate", dec)
        } else {
            ("Other", Vec::new())
        };
        entries.push(ArchiveEntry {
            name,
            is_dir,
            size: uncomp_sz as u32,
            packed_size: comp_sz as u32,
            method: method_str,
            crc32: crc,
            data,
        });
        off = data_off + comp_sz;
    }
    if entries.is_empty() {
        return Err("No ZIP entries found");
    }
    Ok(ParsedArchive {
        kind: "ZIP",
        entries,
    })
}

pub fn build_zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cdir = Vec::new();
    for (name, data) in files {
        let lho = out.len() as u32;
        let nb = name.as_bytes();
        let c = crc32(data);
        let sz = data.len() as u32;
        // Local File Header
        out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // Stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&c.to_le_bytes());
        out.extend_from_slice(&sz.to_le_bytes());
        out.extend_from_slice(&sz.to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(data);

        // Central Directory Header
        cdir.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        cdir.extend_from_slice(&20u16.to_le_bytes());
        cdir.extend_from_slice(&20u16.to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes());
        cdir.extend_from_slice(&c.to_le_bytes());
        cdir.extend_from_slice(&sz.to_le_bytes());
        cdir.extend_from_slice(&sz.to_le_bytes());
        cdir.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes());
        cdir.extend_from_slice(&0u32.to_le_bytes());
        cdir.extend_from_slice(&lho.to_le_bytes());
        cdir.extend_from_slice(nb);
    }
    let cd_off = out.len() as u32;
    let cd_sz = cdir.len() as u32;
    out.extend_from_slice(&cdir);
    // End of Central Directory
    let count = files.len() as u16;
    out.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_sz.to_le_bytes());
    out.extend_from_slice(&cd_off.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

// ============================================================================
// Pure-Rust RFC 1951 Raw DEFLATE Inflater (Stored, Fixed & Dynamic Huffman)
// ============================================================================

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u32,
    bits: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, buf: 0, bits: 0 }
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
        if n == 0 { return Some(0); }
        if !self.need(n) { return None; }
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
            if l > 15 { return Err("Bad Huffman length"); }
            if l > 0 { counts[l as usize] += 1; }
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

fn inflate_raw(input: &[u8]) -> Result<Vec<u8>, &'static str> {
    const LEN_BASE: [u16; 29] = [
        3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0,
    ];
    const DIST_BASE: [u16; 30] = [
        1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,
        1025,1537,2049,3073,4097,6145,8193,12289,16385,24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13,
    ];
    const CL_ORDER: [usize; 19] = [16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15];

    let mut br = BitReader::new(input);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1).ok_or("EOF")?;
        let btype = br.read_bits(2).ok_or("EOF")?;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_bits(16).ok_or("EOF")? as usize;
                let _nlen = br.read_bits(16).ok_or("EOF")?;
                for _ in 0..len {
                    out.push(br.read_bits(8).ok_or("EOF")? as u8);
                }
            }
            1 | 2 => {
                let (lit_tbl, dist_tbl) = if btype == 1 {
                    let mut ll = [0u8; 288];
                    for i in 0..=143 { ll[i] = 8; }
                    for i in 144..=255 { ll[i] = 9; }
                    for i in 256..=279 { ll[i] = 7; }
                    for i in 280..=287 { ll[i] = 8; }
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
                                let prev = *lens.last().ok_or("Bad rep")?;
                                let rep = br.read_bits(2).ok_or("EOF")? as usize + 3;
                                for _ in 0..rep { lens.push(prev); }
                            }
                            17 => {
                                let rep = br.read_bits(3).ok_or("EOF")? as usize + 3;
                                for _ in 0..rep { lens.push(0); }
                            }
                            18 => {
                                let rep = br.read_bits(7).ok_or("EOF")? as usize + 11;
                                for _ in 0..rep { lens.push(0); }
                            }
                            _ => return Err("Bad CL sym"),
                        }
                    }
                    (HuffTable::build(&lens[..hlit])?, HuffTable::build(&lens[hlit..hlit + hdist])?)
                };

                loop {
                    let sym = lit_tbl.decode(&mut br)?;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let li = (sym - 257) as usize;
                        if li >= 29 { return Err("Bad len sym"); }
                        let length = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li]).ok_or("EOF")? as usize;
                        let di = dist_tbl.decode(&mut br)? as usize;
                        if di >= 30 { return Err("Bad dist sym"); }
                        let dist = DIST_BASE[di] as usize + br.read_bits(DIST_EXTRA[di]).ok_or("EOF")? as usize;
                        if dist == 0 || dist > out.len() { return Err("Bad distance"); }
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                    if out.len() > 8 * 1024 * 1024 {
                        return Err("Decompressed entry exceeds 8 MiB");
                    }
                }
            }
            _ => return Err("Invalid DEFLATE block"),
        }
        if bfinal != 0 {
            break;
        }
    }
    Ok(out)
}
