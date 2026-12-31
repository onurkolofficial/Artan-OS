//! # RAR4, RAR5 (with AES-256-CBC Encryption) & CPIO (`newc`) Parser (`src/data/rar.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::data::codec::{ArchiveEntry, ArchiveError, ParsedArchive};
use crate::data::crypto::{aes256_cbc_decrypt, crc32, rar5_kdf};

pub const RAR4_MAGIC: [u8; 7] = [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x00];
pub const RAR5_MAGIC: [u8; 8] = [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x01, 0x00];

#[inline]
fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

#[inline]
fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn read_vint(data: &[u8], pos: &mut usize) -> Option<u64> {
    let mut val = 0u64;
    let mut shift = 0u32;
    while *pos < data.len() && shift < 64 {
        let b = data[*pos];
        *pos += 1;
        val |= ((b & 0x7F) as u64) << shift;
        if (b & 0x80) == 0 {
            return Some(val);
        }
        shift += 7;
    }
    None
}

// ============================================================================
// RAR4 Parser (`Rar!\x1A\x07\x00`)
// ============================================================================

pub fn parse_rar4(bytes: &[u8]) -> Result<ParsedArchive, ArchiveError> {
    if bytes.len() < 14 || bytes[..7] != RAR4_MAGIC {
        return Err(ArchiveError::Corrupt("Invalid RAR4 signature"));
    }

    let mut off = 7usize;
    let mut entries = Vec::new();
    let mut any_encrypted = false;

    while off + 7 <= bytes.len() {
        let htype = bytes[off + 2];
        let flags = le16(bytes, off + 3);
        let hsz = le16(bytes, off + 5) as usize;
        if hsz < 7 || off + hsz > bytes.len() {
            break;
        }
        let has_add = (flags & 0x8000) != 0;
        let add_sz = if has_add && off + 11 <= bytes.len() {
            le32(bytes, off + 7) as usize
        } else {
            0
        };

        if htype == 0x73 {
            // Main Archive Header: MHD_PASSWORD (0x0080) = encrypted headers
            if (flags & 0x0080) != 0 {
                return Err(ArchiveError::PasswordRequired);
            }
        } else if htype == 0x74 && hsz >= 32 {
            // File Header
            let pack_lo = le32(bytes, off + 7) as u64;
            let unp_lo = le32(bytes, off + 11) as u64;
            let file_crc = le32(bytes, off + 16);
            let method = bytes[off + 25];
            let name_sz = le16(bytes, off + 26) as usize;

            let is_enc = (flags & 0x0004) != 0;
            let is_dir = (flags & 0x00E0) == 0x00E0;
            let has_large = (flags & 0x0100) != 0;

            let mut name_off = off + 32;
            let mut pack_sz = pack_lo;
            let mut unp_sz = unp_lo;
            if has_large && name_off + 8 <= off + hsz {
                pack_sz |= (le32(bytes, name_off) as u64) << 32;
                unp_sz |= (le32(bytes, name_off + 4) as u64) << 32;
                name_off += 8;
            }
            let name_end = name_off.saturating_add(name_sz).min(off + hsz);
            let raw_name = core::str::from_utf8(&bytes[name_off..name_end]).unwrap_or("entry");
            let norm = raw_name.replace('\\', "/");
            let name = if is_dir {
                format!("{}/", norm.trim_matches('/'))
            } else {
                String::from(norm.trim_start_matches('/'))
            };

            let data_start = off + hsz;
            let data_end = data_start.saturating_add(pack_sz as usize).min(bytes.len());
            if is_enc {
                any_encrypted = true;
            }

            let (method_lbl, data, unsup) = if is_dir {
                ("Dir", Vec::new(), false)
            } else if is_enc {
                ("RAR4-Enc", Vec::new(), true)
            } else if method == 0x30 {
                ("Store", bytes[data_start..data_end].to_vec(), false)
            } else {
                ("RAR4-LZ", Vec::new(), true)
            };

            entries.push(ArchiveEntry {
                name,
                is_dir,
                size: unp_sz,
                packed_size: pack_sz,
                method: method_lbl,
                crc32: file_crc,
                encrypted: is_enc,
                locked: is_enc,
                unsupported_extract: unsup,
                data,
            });
            off = data_end;
            continue;
        } else if htype == 0x7B {
            break; // ENDARC
        }

        off = off.saturating_add(hsz).saturating_add(add_sz);
    }

    if entries.is_empty() {
        return Err(ArchiveError::Corrupt("No RAR4 entries found"));
    }
    Ok(ParsedArchive {
        kind: "RAR4",
        volume_label: String::new(),
        encrypted: any_encrypted,
        locked: any_encrypted,
        cipher_label: if any_encrypted { "RAR4-AES" } else { "" },
        entries,
    })
}

// ============================================================================
// RAR5 Parser (`Rar!\x1A\x07\x01\x00`) with AES-256-CBC Header & Entry Support
// ============================================================================

struct Rar5FileEnc {
    kdf_count: u8,
    salt: [u8; 16],
    iv: [u8; 16],
    check: Option<[u8; 8]>,
}

fn parse_rar5_file_enc_extra(extra: &[u8]) -> Option<Rar5FileEnc> {
    let mut pos = 0usize;
    while pos < extra.len() {
        let rec_size = read_vint(extra, &mut pos)? as usize;
        let rec_end = pos.saturating_add(rec_size).min(extra.len());
        let mut rpos = pos;
        pos = rec_end;
        let rec_type = read_vint(extra, &mut rpos)?;
        if rec_type == 0x01 {
            let _enc_ver = read_vint(extra, &mut rpos)?;
            let enc_flags = read_vint(extra, &mut rpos)?;
            if rpos + 1 + 16 + 16 > rec_end {
                return None;
            }
            let kdf_count = extra[rpos];
            rpos += 1;
            let mut salt = [0u8; 16];
            salt.copy_from_slice(&extra[rpos..rpos + 16]);
            rpos += 16;
            let mut iv = [0u8; 16];
            iv.copy_from_slice(&extra[rpos..rpos + 16]);
            rpos += 16;
            let check = if (enc_flags & 0x01) != 0 && rpos + 8 <= rec_end {
                let mut c = [0u8; 8];
                c.copy_from_slice(&extra[rpos..rpos + 8]);
                Some(c)
            } else {
                None
            };
            return Some(Rar5FileEnc {
                kdf_count,
                salt,
                iv,
                check,
            });
        }
    }
    None
}

pub fn parse_rar5(bytes: &[u8], password: Option<&str>) -> Result<ParsedArchive, ArchiveError> {
    if bytes.len() < 16 || bytes[..8] != RAR5_MAGIC {
        return Err(ArchiveError::Corrupt("Invalid RAR5 signature"));
    }

    let mut off = 8usize;
    let mut hdr_key: Option<[u8; 32]> = None;
    let mut entries = Vec::new();
    let mut any_encrypted = false;
    let mut any_locked = false;

    while off + 8 <= bytes.len() {
        let dec_hdr_storage: Vec<u8>;
        let (hdr_slice, data_start_after_hdr): (&[u8], usize) = if let Some(ref key) = hdr_key {
            // Encrypted RAR5 block: 16-byte IV followed by AES-256-CBC encrypted header (multiple of 16 bytes)
            if off + 32 > bytes.len() {
                break;
            }
            let mut iv = [0u8; 16];
            iv.copy_from_slice(&bytes[off..off + 16]);
            // Decrypt first 16 bytes to discover header CRC + vint size
            let first16 = aes256_cbc_decrypt(key, &iv, &bytes[off + 16..off + 32]);
            if first16.len() < 16 {
                break;
            }
            let mut p = 4usize;
            let hsz = match read_vint(&first16, &mut p) {
                Some(v) => v as usize,
                None => break,
            };
            let total_plain = p.saturating_add(hsz);
            let enc_len = ((total_plain + 15) / 16) * 16;
            if off + 16 + enc_len > bytes.len() {
                break;
            }
            dec_hdr_storage = aes256_cbc_decrypt(key, &iv, &bytes[off + 16..off + 16 + enc_len]);
            (&dec_hdr_storage[..total_plain.min(dec_hdr_storage.len())], off + 16 + enc_len)
        } else {
            let mut p = off + 4;
            let hsz = match read_vint(bytes, &mut p) {
                Some(v) => v as usize,
                None => break,
            };
            let end = p.saturating_add(hsz);
            if end > bytes.len() {
                break;
            }
            (&bytes[off..end], end)
        };

        // Parse header body starting after 4-byte CRC + size vint
        let mut hp = 4usize;
        let _hsz = match read_vint(hdr_slice, &mut hp) {
            Some(v) => v,
            None => break,
        };
        let htype = match read_vint(hdr_slice, &mut hp) {
            Some(v) => v,
            None => break,
        };
        let hflags = match read_vint(hdr_slice, &mut hp) {
            Some(v) => v,
            None => break,
        };
        let extra_sz = if (hflags & 0x01) != 0 {
            read_vint(hdr_slice, &mut hp).unwrap_or(0) as usize
        } else {
            0
        };
        let data_sz = if (hflags & 0x02) != 0 {
            read_vint(hdr_slice, &mut hp).unwrap_or(0) as usize
        } else {
            0
        };

        if htype == 4 {
            // Archive Encryption Header (encrypted filenames + headers)
            any_encrypted = true;
            let _enc_ver = read_vint(hdr_slice, &mut hp).unwrap_or(0);
            let enc_flags = read_vint(hdr_slice, &mut hp).unwrap_or(0);
            if hp + 17 > hdr_slice.len() {
                return Err(ArchiveError::Corrupt("Truncated RAR5 encryption header"));
            }
            let kdf_count = hdr_slice[hp];
            hp += 1;
            let mut salt = [0u8; 16];
            salt.copy_from_slice(&hdr_slice[hp..hp + 16]);
            hp += 16;

            let Some(pw) = password else {
                return Err(ArchiveError::PasswordRequired);
            };
            if kdf_count > 18 {
                return Err(ArchiveError::Unsupported(
                    "RAR5 KDF iteration count too high for embedded CPU",
                ));
            }
            let iters = 1u32 << (kdf_count as u32);
            let (key, _hk, pw_check) = rar5_kdf(pw.as_bytes(), &salt, iters);
            if (enc_flags & 0x01) != 0 && hp + 8 <= hdr_slice.len() {
                if &pw_check[..8] != &hdr_slice[hp..hp + 8] {
                    return Err(ArchiveError::WrongPassword);
                }
            }
            hdr_key = Some(key);
            off = data_start_after_hdr;
            continue;
        }

        if htype == 2 {
            // File Header
            let fflags = read_vint(hdr_slice, &mut hp).unwrap_or(0);
            let unp_sz = read_vint(hdr_slice, &mut hp).unwrap_or(0);
            let _attrs = read_vint(hdr_slice, &mut hp).unwrap_or(0);
            if (fflags & 0x02) != 0 && hp + 4 <= hdr_slice.len() {
                hp += 4; // mtime
            }
            let file_crc = if (fflags & 0x04) != 0 && hp + 4 <= hdr_slice.len() {
                let c = le32(hdr_slice, hp);
                hp += 4;
                c
            } else {
                0
            };
            let comp_info = read_vint(hdr_slice, &mut hp).unwrap_or(0);
            let comp_method = ((comp_info >> 7) & 0x07) as u8; // 0 = Store
            let _host_os = read_vint(hdr_slice, &mut hp).unwrap_or(0);
            let name_len = read_vint(hdr_slice, &mut hp).unwrap_or(0) as usize;
            let name_end = hp.saturating_add(name_len).min(hdr_slice.len());
            let raw_name = core::str::from_utf8(&hdr_slice[hp..name_end]).unwrap_or("entry");
            hp = name_end;

            let extra_slice = if extra_sz > 0 && hp + extra_sz <= hdr_slice.len() {
                &hdr_slice[hp..hp + extra_sz]
            } else {
                &[][..]
            };
            let file_enc = parse_rar5_file_enc_extra(extra_slice);
            let is_dir = (fflags & 0x01) != 0;
            let norm = raw_name.replace('\\', "/");
            let name = if is_dir {
                format!("{}/", norm.trim_matches('/'))
            } else {
                String::from(norm.trim_start_matches('/'))
            };

            let data_end = data_start_after_hdr.saturating_add(data_sz).min(bytes.len());
            let raw_data = &bytes[data_start_after_hdr..data_end];

            let is_enc = file_enc.is_some() || hdr_key.is_some();
            if is_enc {
                any_encrypted = true;
            }

            let (method_lbl, data, locked, unsup) = if is_dir {
                ("Dir", Vec::new(), false, false)
            } else if let Some(enc) = file_enc {
                match password {
                    None => {
                        any_locked = true;
                        ("RAR5-AES", Vec::new(), true, false)
                    }
                    Some(pw) => {
                        if enc.kdf_count > 18 {
                            ("RAR5-AES", Vec::new(), false, true)
                        } else {
                            let (fk, _, pwc) = rar5_kdf(pw.as_bytes(), &enc.salt, 1u32 << (enc.kdf_count as u32));
                            if let Some(chk) = enc.check {
                                if pwc[..8] != chk {
                                    return Err(ArchiveError::WrongPassword);
                                }
                            }
                            if comp_method == 0 {
                                let mut dec = aes256_cbc_decrypt(&fk, &enc.iv, raw_data);
                                dec.truncate(unp_sz as usize);
                                ("Store*", dec, false, false)
                            } else {
                                ("RAR5-LZ*", Vec::new(), false, true)
                            }
                        }
                    }
                }
            } else if comp_method == 0 {
                ("Store", raw_data.to_vec(), false, false)
            } else {
                ("RAR5-LZ", Vec::new(), false, true)
            };

            entries.push(ArchiveEntry {
                name,
                is_dir,
                size: unp_sz,
                packed_size: data_sz as u64,
                method: method_lbl,
                crc32: file_crc,
                encrypted: is_enc,
                locked,
                unsupported_extract: unsup,
                data,
            });
            off = data_end;
            continue;
        }

        if htype == 5 {
            break; // End of Archive
        }
        off = data_start_after_hdr.saturating_add(data_sz);
    }

    if entries.is_empty() && !any_encrypted {
        return Err(ArchiveError::Corrupt("No RAR5 entries found"));
    }
    Ok(ParsedArchive {
        kind: "RAR5",
        volume_label: String::new(),
        encrypted: any_encrypted,
        locked: any_locked,
        cipher_label: if any_encrypted { "AES-256" } else { "" },
        entries,
    })
}

// ============================================================================
// SVR4 CPIO (`070701` / `070702` newc) Parser
// ============================================================================

fn parse_hex8(b: &[u8]) -> usize {
    core::str::from_utf8(b)
        .ok()
        .and_then(|s| usize::from_str_radix(s, 16).ok())
        .unwrap_or(0)
}

pub fn parse_cpio(bytes: &[u8]) -> Result<ParsedArchive, ArchiveError> {
    let mut off = 0usize;
    let mut entries = Vec::new();
    while off + 110 <= bytes.len() {
        let magic = &bytes[off..off + 6];
        if magic != b"070701" && magic != b"070702" {
            break;
        }
        let mode = parse_hex8(&bytes[off + 14..off + 22]);
        let filesize = parse_hex8(&bytes[off + 54..off + 62]);
        let namesize = parse_hex8(&bytes[off + 94..off + 102]);
        let name_start = off + 110;
        let name_end = name_start.saturating_add(namesize).min(bytes.len());
        let raw_name = core::str::from_utf8(&bytes[name_start..name_end])
            .unwrap_or("")
            .trim_end_matches('\0');
        if raw_name == "TRAILER!!!" {
            break;
        }
        let data_start = (name_end + 3) & !3;
        let data_end = data_start.saturating_add(filesize).min(bytes.len());
        let next_off = (data_end + 3) & !3;

        let norm = raw_name.trim_start_matches("./").trim_start_matches('/');
        if !norm.is_empty() && norm != "." {
            let is_dir = (mode & 0o170000) == 0o040000;
            let name = if is_dir {
                format!("{}/", norm.trim_end_matches('/'))
            } else {
                String::from(norm)
            };
            let data = if is_dir {
                Vec::new()
            } else {
                bytes[data_start..data_end].to_vec()
            };
            let c = crc32(&data);
            entries.push(ArchiveEntry {
                name,
                is_dir,
                size: filesize as u64,
                packed_size: filesize as u64,
                method: "CPIO",
                crc32: c,
                encrypted: false,
                locked: false,
                unsupported_extract: false,
                data,
            });
        }
        if next_off <= off {
            break;
        }
        off = next_off;
    }

    if entries.is_empty() {
        return Err(ArchiveError::Corrupt("Not a valid CPIO archive"));
    }
    Ok(ParsedArchive {
        kind: "CPIO",
        volume_label: String::new(),
        encrypted: false,
        locked: false,
        cipher_label: "",
        entries,
    })
}
