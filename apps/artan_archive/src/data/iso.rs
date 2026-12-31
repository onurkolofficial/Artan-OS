//! # ISO 9660 + Joliet (UTF-16BE) + Rock Ridge (`NM`) Disc Image Parser (`src/data/iso.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::data::codec::{ArchiveEntry, ArchiveError, ParsedArchive};
use crate::data::crypto::crc32;

const SECTOR_SIZE: usize = 2048;

#[inline]
fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

pub fn is_iso9660(bytes: &[u8]) -> bool {
    bytes.len() >= 17 * SECTOR_SIZE && &bytes[16 * SECTOR_SIZE + 1..16 * SECTOR_SIZE + 6] == b"CD001"
}

fn decode_utf16be(raw: &[u8]) -> String {
    let mut u16s = Vec::with_capacity(raw.len() / 2);
    for pair in raw.chunks_exact(2) {
        let code = u16::from_be_bytes([pair[0], pair[1]]);
        if code == 0 {
            break;
        }
        u16s.push(code);
    }
    core::char::decode_utf16(u16s)
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect()
}

fn strip_iso_version(name: &str) -> String {
    let s = match name.rfind(';') {
        Some(idx) => &name[..idx],
        None => name,
    };
    String::from(s.trim_end_matches('.'))
}

fn parse_rock_ridge_nm(su: &[u8]) -> Option<String> {
    let mut off = 0usize;
    let mut out = String::new();
    while off + 4 <= su.len() {
        let sig0 = su[off];
        let sig1 = su[off + 1];
        let len = su[off + 2] as usize;
        if len < 4 || off + len > su.len() {
            break;
        }
        if sig0 == b'N' && sig1 == b'M' && len > 5 {
            if let Ok(part) = core::str::from_utf8(&su[off + 5..off + len]) {
                out.push_str(part);
            }
        }
        off += len;
    }
    if out.is_empty() { None } else { Some(out) }
}

fn walk_iso_dir(
    bytes: &[u8],
    lba: usize,
    dir_len: usize,
    prefix: &str,
    joliet: bool,
    depth: u8,
    entries: &mut Vec<ArchiveEntry>,
) {
    if depth > 16 || entries.len() >= 2048 {
        return;
    }
    let start = match lba.checked_mul(SECTOR_SIZE) {
        Some(s) => s,
        None => return,
    };
    let end = start.saturating_add(dir_len).min(bytes.len());
    let mut off = start;

    while off < end && entries.len() < 2048 {
        let rec_len = bytes[off] as usize;
        if rec_len == 0 {
            // Advance to next 2048-byte sector boundary
            let next_sec = ((off / SECTOR_SIZE) + 1) * SECTOR_SIZE;
            if next_sec <= off || next_sec >= end {
                break;
            }
            off = next_sec;
            continue;
        }
        if rec_len < 34 || off + rec_len > end {
            break;
        }
        let rec = &bytes[off..off + rec_len];
        off += rec_len;

        let ext_lba = le32(rec, 2) as usize;
        let data_len = le32(rec, 10) as usize;
        let flags = rec[25];
        let fi_len = rec[32] as usize;
        if 33 + fi_len > rec.len() {
            continue;
        }
        let fi = &rec[33..33 + fi_len];
        // Skip `.` (0x00) and `..` (0x01)
        if fi_len == 1 && (fi[0] == 0x00 || fi[0] == 0x01) {
            continue;
        }

        let su_off = 33 + fi_len + if (fi_len & 1) == 0 { 1 } else { 0 };
        let rr_name = if !joliet && su_off < rec.len() {
            parse_rock_ridge_nm(&rec[su_off..])
        } else {
            None
        };

        let raw_name = if let Some(rr) = rr_name {
            rr
        } else if joliet {
            strip_iso_version(&decode_utf16be(fi))
        } else {
            strip_iso_version(core::str::from_utf8(fi).unwrap_or("entry"))
        };
        if raw_name.is_empty() {
            continue;
        }

        let is_dir = (flags & 0x02) != 0;
        let full_path = if prefix.is_empty() {
            raw_name.clone()
        } else {
            format!("{}/{}", prefix, raw_name)
        };

        if is_dir {
            entries.push(ArchiveEntry {
                name: format!("{}/", full_path),
                is_dir: true,
                size: 0,
                packed_size: 0,
                method: "ISO",
                crc32: 0,
                encrypted: false,
                locked: false,
                unsupported_extract: false,
                data: Vec::new(),
            });
            if ext_lba != lba {
                walk_iso_dir(bytes, ext_lba, data_len, &full_path, joliet, depth + 1, entries);
            }
        } else {
            let f_start = ext_lba.saturating_mul(SECTOR_SIZE);
            let f_end = f_start.saturating_add(data_len).min(bytes.len());
            let data = if f_start < f_end && (f_end - f_start) <= 32 * 1024 * 1024 {
                bytes[f_start..f_end].to_vec()
            } else {
                Vec::new()
            };
            let c = crc32(&data);
            entries.push(ArchiveEntry {
                name: full_path,
                is_dir: false,
                size: data_len as u64,
                packed_size: data_len as u64,
                method: if joliet { "Joliet" } else { "ISO9660" },
                crc32: c,
                encrypted: false,
                locked: false,
                unsupported_extract: false,
                data,
            });
        }
    }
}

pub fn parse_iso9660(bytes: &[u8]) -> Result<ParsedArchive, ArchiveError> {
    if !is_iso9660(bytes) {
        return Err(ArchiveError::Corrupt("Not a valid ISO 9660 image"));
    }

    let mut pvd_root: Option<(usize, usize, String)> = None;
    let mut svd_root: Option<(usize, usize, String)> = None;

    for sec in 16..48 {
        let off = sec * SECTOR_SIZE;
        if off + SECTOR_SIZE > bytes.len() {
            break;
        }
        let vd = &bytes[off..off + SECTOR_SIZE];
        if &vd[1..6] != b"CD001" {
            break;
        }
        match vd[0] {
            1 => {
                // Primary Volume Descriptor
                let vol = core::str::from_utf8(&vd[40..72]).unwrap_or("").trim();
                let root_lba = le32(vd, 156 + 2) as usize;
                let root_len = le32(vd, 156 + 10) as usize;
                pvd_root = Some((root_lba, root_len, String::from(vol)));
            }
            2 => {
                // Supplementary Volume Descriptor (check Joliet UCS-2 escape sequences)
                let esc = &vd[88..91];
                if esc == [0x25, 0x2F, 0x40]
                    || esc == [0x25, 0x2F, 0x43]
                    || esc == [0x25, 0x2F, 0x45]
                {
                    let vol = decode_utf16be(&vd[40..72]);
                    let root_lba = le32(vd, 156 + 2) as usize;
                    let root_len = le32(vd, 156 + 10) as usize;
                    svd_root = Some((root_lba, root_len, String::from(vol.trim())));
                }
            }
            255 => break,
            _ => {}
        }
    }

    let (root_lba, root_len, volume_label, joliet) = if let Some((l, len, v)) = svd_root {
        (l, len, v, true)
    } else if let Some((l, len, v)) = pvd_root {
        (l, len, v, false)
    } else {
        return Err(ArchiveError::Corrupt("ISO 9660 volume descriptor missing"));
    };

    let mut entries = Vec::new();
    walk_iso_dir(bytes, root_lba, root_len, "", joliet, 0, &mut entries);

    Ok(ParsedArchive {
        kind: if joliet { "ISO (Joliet)" } else { "ISO 9660" },
        volume_label,
        encrypted: false,
        locked: false,
        cipher_label: "",
        entries,
    })
}
