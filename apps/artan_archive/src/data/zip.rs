//! # Standards-Compliant PKZIP Parser & Writer (`src/data/zip.rs`)
//!
//! - Central Directory (`PK\x05\x06` EOCD -> `PK\x01\x02` CD -> `PK\x03\x04` LFH)
//!   with full support for Data Descriptors (GP bit 3)
//! - Compression: Stored (`0`) and RFC 1951 DEFLATE (`8`)
//! - Encryption: Traditional PKWARE ZipCrypto + WinZip AE-1/AE-2 (AES-128/192/256)
//! - Writer supports real DEFLATE compression and AES-256 / ZipCrypto encryption.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::data::codec::{ArchiveEntry, ArchiveError, ParsedArchive};
use crate::data::crypto::{
    crc32, derive_salt, winzip_aes256_encrypt, winzip_aes_decrypt, zipcrypto_decrypt,
    zipcrypto_encrypt,
};
use crate::data::deflate::{deflate_raw, inflate_raw};

#[inline]
fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

#[inline]
fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[derive(Clone, Copy)]
struct AesExtra {
    ae_version: u16,
    strength: u8,     // 1=128, 2=192, 3=256
    real_method: u16, // 0=Store, 8=Deflate
}

fn parse_aes_extra(extra: &[u8]) -> Option<AesExtra> {
    let mut off = 0usize;
    while off + 4 <= extra.len() {
        let id = le16(extra, off);
        let sz = le16(extra, off + 2) as usize;
        off += 4;
        if off + sz > extra.len() {
            break;
        }
        if id == 0x9901 && sz >= 7 && extra[off + 2] == b'A' && extra[off + 3] == b'E' {
            return Some(AesExtra {
                ae_version: le16(extra, off),
                strength: extra[off + 4],
                real_method: le16(extra, off + 5),
            });
        }
        off += sz;
    }
    None
}

fn find_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let min_pos = bytes.len().saturating_sub(22 + 65535);
    let mut pos = bytes.len() - 22;
    loop {
        if bytes[pos..pos + 4] == [0x50, 0x4B, 0x05, 0x06] {
            let comment_len = le16(bytes, pos + 20) as usize;
            if pos + 22 + comment_len == bytes.len() {
                return Some(pos);
            }
        }
        if pos == min_pos {
            break;
        }
        pos -= 1;
    }
    None
}

struct CdEntry {
    flags: u16,
    method: u16,
    mod_time: u16,
    crc: u32,
    comp_sz: usize,
    uncomp_sz: usize,
    local_off: usize,
    name: String,
    aes: Option<AesExtra>,
}

fn parse_central_dir(bytes: &[u8], eocd: usize) -> Vec<CdEntry> {
    let mut out = Vec::new();
    let cd_size = le32(bytes, eocd + 12) as usize;
    let cd_off = le32(bytes, eocd + 16) as usize;
    if cd_off >= bytes.len() {
        return out;
    }
    let cd_end = cd_off.saturating_add(cd_size).min(bytes.len());
    let mut off = cd_off;
    while off + 46 <= cd_end {
        if bytes[off..off + 4] != [0x50, 0x4B, 0x01, 0x02] {
            break;
        }
        let flags = le16(bytes, off + 8);
        let method = le16(bytes, off + 10);
        let mod_time = le16(bytes, off + 12);
        let crc = le32(bytes, off + 16);
        let comp_sz = le32(bytes, off + 20) as usize;
        let uncomp_sz = le32(bytes, off + 24) as usize;
        let name_len = le16(bytes, off + 28) as usize;
        let extra_len = le16(bytes, off + 30) as usize;
        let comm_len = le16(bytes, off + 32) as usize;
        let local_off = le32(bytes, off + 42) as usize;

        let name_start = off + 46;
        let extra_start = name_start.saturating_add(name_len);
        let next = extra_start
            .saturating_add(extra_len)
            .saturating_add(comm_len);
        if next > bytes.len() {
            break;
        }
        let raw_name = core::str::from_utf8(&bytes[name_start..extra_start]).unwrap_or("entry");
        let name = String::from(raw_name.replace('\\', "/").trim_start_matches('/'));
        let aes = parse_aes_extra(&bytes[extra_start..extra_start + extra_len]);
        out.push(CdEntry {
            flags,
            method,
            mod_time,
            crc,
            comp_sz,
            uncomp_sz,
            local_off,
            name,
            aes,
        });
        off = next;
    }
    out
}

fn parse_local_fallback(bytes: &[u8]) -> Vec<CdEntry> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 30 <= bytes.len() {
        if bytes[off..off + 4] != [0x50, 0x4B, 0x03, 0x04] {
            break;
        }
        let flags = le16(bytes, off + 6);
        let method = le16(bytes, off + 8);
        let mod_time = le16(bytes, off + 10);
        let crc = le32(bytes, off + 14);
        let comp_sz = le32(bytes, off + 18) as usize;
        let uncomp_sz = le32(bytes, off + 22) as usize;
        let name_len = le16(bytes, off + 26) as usize;
        let extra_len = le16(bytes, off + 28) as usize;
        let name_start = off + 30;
        let extra_start = name_start.saturating_add(name_len);
        let data_start = extra_start.saturating_add(extra_len);
        if data_start.saturating_add(comp_sz) > bytes.len() {
            break;
        }
        let raw_name = core::str::from_utf8(&bytes[name_start..extra_start]).unwrap_or("entry");
        let name = String::from(raw_name.replace('\\', "/").trim_start_matches('/'));
        let aes = parse_aes_extra(&bytes[extra_start..data_start]);
        out.push(CdEntry {
            flags,
            method,
            mod_time,
            crc,
            comp_sz,
            uncomp_sz,
            local_off: off,
            name,
            aes,
        });
        off = data_start + comp_sz;
    }
    out
}

fn aes_strength_label(strength: u8) -> &'static str {
    match strength {
        1 => "AES-128",
        2 => "AES-192",
        _ => "AES-256",
    }
}

pub fn parse_zip(bytes: &[u8], password: Option<&str>) -> Result<ParsedArchive, ArchiveError> {
    let cd_entries = match find_eocd(bytes) {
        Some(eocd) => {
            let v = parse_central_dir(bytes, eocd);
            if v.is_empty() {
                parse_local_fallback(bytes)
            } else {
                v
            }
        }
        None => parse_local_fallback(bytes),
    };

    if cd_entries.is_empty() {
        return Err(ArchiveError::Corrupt("No ZIP entries found"));
    }

    let mut entries = Vec::with_capacity(cd_entries.len());
    let mut any_encrypted = false;
    let mut any_locked = false;
    let mut cipher_label: &'static str = "";

    for cd in cd_entries {
        if cd.name.is_empty() {
            continue;
        }
        let is_dir = cd.name.ends_with('/');
        let is_enc = (cd.flags & 0x0001) != 0 && !is_dir;

        // Locate payload bytes via Local File Header
        let (raw_payload, local_aes) = if cd.local_off + 30 <= bytes.len()
            && bytes[cd.local_off..cd.local_off + 4] == [0x50, 0x4B, 0x03, 0x04]
        {
            let nl = le16(bytes, cd.local_off + 26) as usize;
            let el = le16(bytes, cd.local_off + 28) as usize;
            let ex_start = cd.local_off + 30 + nl;
            let data_off = ex_start.saturating_add(el);
            let l_aes = if ex_start + el <= bytes.len() {
                parse_aes_extra(&bytes[ex_start..ex_start + el])
            } else {
                None
            };
            if data_off.saturating_add(cd.comp_sz) <= bytes.len() {
                (&bytes[data_off..data_off + cd.comp_sz], l_aes)
            } else {
                (&[][..], l_aes)
            }
        } else {
            (&[][..], None)
        };

        let aes_info = cd.aes.or(local_aes);
        let eff_method = if cd.method == 99 {
            aes_info.map(|a| a.real_method).unwrap_or(0)
        } else {
            cd.method
        };

        if is_enc {
            any_encrypted = true;
            if cipher_label.is_empty() {
                cipher_label = if cd.method == 99 {
                    aes_strength_label(aes_info.map(|a| a.strength).unwrap_or(3))
                } else {
                    "ZipCrypto"
                };
            }
        }

        if is_dir {
            entries.push(ArchiveEntry {
                name: cd.name,
                is_dir: true,
                size: 0,
                packed_size: 0,
                method: "Dir",
                crc32: 0,
                encrypted: false,
                locked: false,
                unsupported_extract: false,
                data: Vec::new(),
            });
            continue;
        }

        if is_enc && password.is_none() {
            any_locked = true;
            let m_lbl = if cd.method == 99 {
                aes_strength_label(aes_info.map(|a| a.strength).unwrap_or(3))
            } else {
                "ZipCrypto"
            };
            entries.push(ArchiveEntry {
                name: cd.name,
                is_dir: false,
                size: cd.uncomp_sz as u64,
                packed_size: cd.comp_sz as u64,
                method: m_lbl,
                crc32: cd.crc,
                encrypted: true,
                locked: true,
                unsupported_extract: false,
                data: Vec::new(),
            });
            continue;
        }

        // Decrypt payload when encrypted and password provided
        let decrypted_buf: Vec<u8>;
        let compressed_slice: &[u8] = if is_enc {
            let pw = password.unwrap_or("");
            if cd.method == 99 {
                let st = aes_info.map(|a| a.strength).unwrap_or(3);
                match winzip_aes_decrypt(raw_payload, pw, st) {
                    Ok(dec) => {
                        decrypted_buf = dec;
                        &decrypted_buf
                    }
                    Err("wrong_password") => return Err(ArchiveError::WrongPassword),
                    Err(e) => return Err(ArchiveError::Corrupt(e)),
                }
            } else {
                let check = if (cd.flags & 0x0008) != 0 {
                    (cd.mod_time >> 8) as u8
                } else {
                    (cd.crc >> 24) as u8
                };
                match zipcrypto_decrypt(raw_payload, pw, check) {
                    Ok(dec) => {
                        decrypted_buf = dec;
                        &decrypted_buf
                    }
                    Err("wrong_password") => return Err(ArchiveError::WrongPassword),
                    Err(e) => return Err(ArchiveError::Corrupt(e)),
                }
            }
        } else {
            raw_payload
        };

        let (method_lbl, data, unsup) = match eff_method {
            0 => (
                if is_enc { "Store*" } else { "Store" },
                compressed_slice.to_vec(),
                false,
            ),
            8 => match inflate_raw(compressed_slice) {
                Ok(dec) => (if is_enc { "Deflate*" } else { "Deflate" }, dec, false),
                Err(_) if is_enc => return Err(ArchiveError::WrongPassword),
                Err(_) => ("Deflate!", Vec::new(), true),
            },
            _ => ("Other", Vec::new(), true),
        };

        // For ZipCrypto, also verify CRC32 to catch the 1/256 false-positive check-byte collision
        let is_ae2 = cd.method == 99 && aes_info.map(|a| a.ae_version == 2).unwrap_or(false);
        if is_enc && !unsup && !is_ae2 && cd.crc != 0 && crc32(&data) != cd.crc {
            return Err(ArchiveError::WrongPassword);
        }

        let calc_crc = if cd.crc != 0 { cd.crc } else { crc32(&data) };
        entries.push(ArchiveEntry {
            name: cd.name,
            is_dir: false,
            size: if cd.uncomp_sz > 0 {
                cd.uncomp_sz as u64
            } else {
                data.len() as u64
            },
            packed_size: cd.comp_sz as u64,
            method: method_lbl,
            crc32: calc_crc,
            encrypted: is_enc,
            locked: false,
            unsupported_extract: unsup,
            data,
        });
    }

    Ok(ParsedArchive {
        kind: "ZIP",
        volume_label: String::new(),
        encrypted: any_encrypted,
        locked: any_locked,
        cipher_label,
        entries,
    })
}

/// Builds a standards-compliant ZIP archive with optional DEFLATE compression,
/// optional password protection, and per-file progress/cancel callback.
pub fn build_zip_with_progress(
    files: &[(String, Vec<u8>)],
    compress: bool,
    password: Option<&str>,
    use_aes256: bool,
    seed: u64,
    on_progress: &mut dyn FnMut(usize, usize, u64, u64, &str) -> bool,
) -> Option<Vec<u8>> {
    let pw_clean = password.filter(|p| !p.is_empty());
    let mut out = Vec::new();
    let mut cdir = Vec::new();
    let total_files = files.len();
    let total_bytes: u64 = files.iter().map(|(_, d)| d.len() as u64).sum();
    let mut done_bytes = 0u64;

    for (idx, (name, raw)) in files.iter().enumerate() {
        if !on_progress(idx, total_files, done_bytes, total_bytes, name) {
            return None;
        }
        let lho = out.len() as u32;
        let nb = name.as_bytes();
        let uncomp_sz = raw.len() as u32;
        let raw_crc = crc32(raw);

        // Compress via RFC 1951 DEFLATE if enabled and smaller than Store
        let (comp_data, actual_method): (Vec<u8>, u16) = if compress && raw.len() >= 16 {
            let def = deflate_raw(raw);
            if def.len() < raw.len() {
                (def, 8u16)
            } else {
                (raw.clone(), 0u16)
            }
        } else {
            (raw.clone(), 0u16)
        };

        let (payload, hdr_method, flags, hdr_crc, extra, ver_needed): (
            Vec<u8>,
            u16,
            u16,
            u32,
            Vec<u8>,
            u16,
        ) = match pw_clean {
            Some(pw) if use_aes256 => {
                let mut salt = [0u8; 16];
                derive_salt(seed, idx, &mut salt);
                let enc = winzip_aes256_encrypt(&comp_data, pw, salt);
                // WinZip AE-2 extra field (0x9901, len 7)
                let mut ex = Vec::with_capacity(11);
                ex.extend_from_slice(&0x9901u16.to_le_bytes());
                ex.extend_from_slice(&7u16.to_le_bytes());
                ex.extend_from_slice(&2u16.to_le_bytes()); // AE-2
                ex.extend_from_slice(b"AE");
                ex.push(3u8); // AES-256
                ex.extend_from_slice(&actual_method.to_le_bytes());
                (enc, 99u16, 0x0801u16, 0u32, ex, 51u16)
            }
            Some(pw) => {
                let mut salt = [0u8; 11];
                derive_salt(seed, idx, &mut salt);
                let enc = zipcrypto_encrypt(&comp_data, pw, (raw_crc >> 24) as u8, salt);
                (enc, actual_method, 0x0801u16, raw_crc, Vec::new(), 20u16)
            }
            None => (comp_data, actual_method, 0x0800u16, raw_crc, Vec::new(), 20u16),
        };

        let comp_sz = payload.len() as u32;
        let ex_len = extra.len() as u16;

        // Local File Header
        out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        out.extend_from_slice(&ver_needed.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&hdr_method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // time
        out.extend_from_slice(&0u16.to_le_bytes()); // date
        out.extend_from_slice(&hdr_crc.to_le_bytes());
        out.extend_from_slice(&comp_sz.to_le_bytes());
        out.extend_from_slice(&uncomp_sz.to_le_bytes());
        out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        out.extend_from_slice(&ex_len.to_le_bytes());
        out.extend_from_slice(nb);
        out.extend_from_slice(&extra);
        out.extend_from_slice(&payload);

        // Central Directory Header
        cdir.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        cdir.extend_from_slice(&ver_needed.to_le_bytes());
        cdir.extend_from_slice(&ver_needed.to_le_bytes());
        cdir.extend_from_slice(&flags.to_le_bytes());
        cdir.extend_from_slice(&hdr_method.to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes());
        cdir.extend_from_slice(&hdr_crc.to_le_bytes());
        cdir.extend_from_slice(&comp_sz.to_le_bytes());
        cdir.extend_from_slice(&uncomp_sz.to_le_bytes());
        cdir.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cdir.extend_from_slice(&ex_len.to_le_bytes());
        cdir.extend_from_slice(&0u16.to_le_bytes()); // comment len
        cdir.extend_from_slice(&0u16.to_le_bytes()); // disk start
        cdir.extend_from_slice(&0u16.to_le_bytes()); // int attr
        cdir.extend_from_slice(&0u32.to_le_bytes()); // ext attr
        cdir.extend_from_slice(&lho.to_le_bytes());
        cdir.extend_from_slice(nb);
        cdir.extend_from_slice(&extra);

        done_bytes = done_bytes.saturating_add(raw.len() as u64);
        if !on_progress(idx + 1, total_files, done_bytes, total_bytes, name) {
            return None;
        }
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
    let _ = format!("");
    Some(out)
}
