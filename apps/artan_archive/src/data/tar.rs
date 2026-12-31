//! # POSIX TAR (`ustar`), GNU LongName (`L`) & PAX (`x`) Parser & Writer (`src/data/tar.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::data::codec::{ArchiveEntry, ArchiveError, ParsedArchive};
use crate::data::crypto::crc32;

fn parse_octal(field: &[u8]) -> u64 {
    if !field.is_empty() && (field[0] & 0x80) != 0 {
        // GNU base-256 binary size extension
        let mut val = (field[0] & 0x7F) as u64;
        for &b in &field[1..] {
            val = (val << 8) | (b as u64);
        }
        return val;
    }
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

pub fn is_likely_tar(bytes: &[u8]) -> bool {
    if bytes.len() < 512 {
        return false;
    }
    if &bytes[257..262] == b"ustar" {
        return true;
    }
    // Verify classic TAR header checksum for non-ustar v7 tarballs
    let stored = parse_octal(&bytes[148..156]) as u32;
    if stored == 0 {
        return false;
    }
    let mut sum = 0u32;
    for (i, &b) in bytes[0..512].iter().enumerate() {
        sum += if (148..156).contains(&i) { b' ' as u32 } else { b as u32 };
    }
    sum == stored
}

fn parse_pax_path(data: &[u8]) -> Option<String> {
    let text = core::str::from_utf8(data).ok()?;
    for line in text.lines() {
        if let Some((_, kv)) = line.split_once(' ') {
            if let Some(p) = kv.strip_prefix("path=") {
                return Some(String::from(p.trim()));
            }
        }
    }
    None
}

pub fn parse_tar(bytes: &[u8], kind_label: &'static str) -> Result<ParsedArchive, ArchiveError> {
    let mut entries = Vec::new();
    let mut off = 0usize;
    let mut next_long_name: Option<String> = None;

    while off + 512 <= bytes.len() {
        let hdr = &bytes[off..off + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let name_end = hdr[0..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name_raw = core::str::from_utf8(&hdr[0..name_end]).unwrap_or("");
        let pref_end = hdr[345..500].iter().position(|&b| b == 0).unwrap_or(155);
        let pref = core::str::from_utf8(&hdr[345..345 + pref_end]).unwrap_or("");
        let size = parse_octal(&hdr[124..136]) as usize;
        let typeflag = hdr[156];
        off += 512;

        if off + size > bytes.len() {
            break;
        }
        let payload = &bytes[off..off + size];
        let blocks = (size + 511) / 512;
        off += blocks * 512;

        // GNU LongName ('L')
        if typeflag == b'L' {
            let end = payload.iter().position(|&b| b == 0).unwrap_or(payload.len());
            if let Ok(s) = core::str::from_utf8(&payload[..end]) {
                next_long_name = Some(String::from(s));
            }
            continue;
        }
        // PAX Extended Header ('x' or 'g')
        if typeflag == b'x' || typeflag == b'g' {
            if typeflag == b'x' {
                if let Some(p) = parse_pax_path(payload) {
                    next_long_name = Some(p);
                }
            }
            continue;
        }

        let raw_full = if let Some(ln) = next_long_name.take() {
            ln
        } else if !pref.is_empty() {
            format!("{}/{}", pref.trim_end_matches('/'), name_raw)
        } else {
            String::from(name_raw)
        };

        let norm = raw_full
            .trim_start_matches("./")
            .trim_start_matches('/');
        if norm.is_empty() {
            continue;
        }
        let is_dir = typeflag == b'5' || raw_full.ends_with('/');
        let clean_name = if is_dir {
            format!("{}/", norm.trim_end_matches('/'))
        } else {
            String::from(norm)
        };

        let data = if is_dir { Vec::new() } else { payload.to_vec() };
        let c = crc32(&data);
        entries.push(ArchiveEntry {
            name: clean_name,
            is_dir,
            size: size as u64,
            packed_size: size as u64,
            method: if kind_label == "TAR.GZ" { "GZip" } else { "TAR" },
            crc32: c,
            encrypted: false,
            locked: false,
            unsupported_extract: false,
            data,
        });
    }

    if entries.is_empty() {
        return Err(ArchiveError::Corrupt("Not a valid TAR archive"));
    }
    Ok(ParsedArchive {
        kind: kind_label,
        volume_label: String::new(),
        encrypted: false,
        locked: false,
        cipher_label: "",
        entries,
    })
}

fn write_tar_record(out: &mut Vec<u8>, name: &str, typeflag: u8, data: &[u8]) {
    let mut hdr = [0u8; 512];
    let nb = name.as_bytes();
    let nlen = nb.len().min(99);
    hdr[..nlen].copy_from_slice(&nb[..nlen]);
    hdr[100..107].copy_from_slice(if typeflag == b'5' { b"0000755" } else { b"0000644" });
    hdr[108..115].copy_from_slice(b"0000000");
    hdr[116..123].copy_from_slice(b"0000000");
    let sz_s = format!("{:011o}", data.len());
    hdr[124..135].copy_from_slice(sz_s.as_bytes());
    hdr[136..147].copy_from_slice(b"00000000000");
    hdr[148..156].fill(b' ');
    hdr[156] = typeflag;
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

pub fn build_tar_with_progress(
    files: &[(String, Vec<u8>)],
    on_progress: &mut dyn FnMut(usize, usize, u64, u64, &str) -> bool,
) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let total_files = files.len();
    let total_bytes: u64 = files.iter().map(|(_, d)| d.len() as u64).sum();
    let mut done_bytes = 0u64;
    for (idx, (name, data)) in files.iter().enumerate() {
        if !on_progress(idx, total_files, done_bytes, total_bytes, name) {
            return None;
        }
        if name.len() > 99 {
            let mut ln = name.as_bytes().to_vec();
            ln.push(0);
            write_tar_record(&mut out, "././@LongLink", b'L', &ln);
        }
        write_tar_record(&mut out, name, b'0', data);
        done_bytes = done_bytes.saturating_add(data.len() as u64);
        if !on_progress(idx + 1, total_files, done_bytes, total_bytes, name) {
            return None;
        }
    }
    out.resize(out.len() + 1024, 0);
    Some(out)
}
