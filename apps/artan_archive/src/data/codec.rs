//! # Unified Multi-Format Archive Codec Dispatcher (`src/data/codec.rs`)
//!
//! Auto-detects and parses:
//! - PKZIP (`.zip`) — Stored, DEFLATE, ZipCrypto, WinZip AES-128/192/256
//! - GZIP & TAR.GZ (`.gz`, `.tgz`, `.tar.gz`) — RFC 1952 + chained TAR
//! - POSIX TAR (`.tar`) — `ustar`, GNU LongName, PAX
//! - ISO 9660 (`.iso`) — Primary, Joliet UTF-16BE, Rock Ridge `NM`
//! - RAR4 & RAR5 (`.rar`) — Store, header/entry listing, RAR5 AES-256-CBC decryption
//! - CPIO (`.cpio`) — SVR4 `newc`

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::data::crypto::crc32;
use crate::data::deflate::{build_gzip, parse_gzip};
use crate::data::iso::{is_iso9660, parse_iso9660};
use crate::data::rar::{parse_cpio, parse_rar4, parse_rar5, RAR4_MAGIC, RAR5_MAGIC};
use crate::data::tar::{build_tar_with_progress, is_likely_tar, parse_tar};
use crate::data::zip::{build_zip_with_progress, parse_zip};

#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub packed_size: u64,
    pub method: &'static str,
    pub crc32: u32,
    pub encrypted: bool,
    pub locked: bool,
    pub unsupported_extract: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct ParsedArchive {
    pub kind: &'static str,
    pub volume_label: String,
    pub encrypted: bool,
    pub locked: bool,
    pub cipher_label: &'static str,
    pub entries: Vec<ArchiveEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveError {
    PasswordRequired,
    WrongPassword,
    Unsupported(&'static str),
    Corrupt(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateFormat {
    Zip,
    ZipEncrypted,
    TarGz,
    Tar,
}

impl CreateFormat {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Zip | Self::ZipEncrypted => "zip",
            Self::TarGz => "tar.gz",
            Self::Tar => "tar",
        }
    }
}

pub fn parse_archive_with_password(
    bytes: &[u8],
    file_name: &str,
    password: Option<&str>,
) -> Result<ParsedArchive, ArchiveError> {
    if bytes.len() >= 4 && bytes[0..2] == [b'P', b'K'] {
        return parse_zip(bytes, password);
    }

    if bytes.len() >= 18 && bytes[0] == 0x1F && bytes[1] == 0x8B {
        let (inner_name, dec) = parse_gzip(bytes, file_name).map_err(ArchiveError::Corrupt)?;
        if is_likely_tar(&dec) {
            if let Ok(mut tar_arc) = parse_tar(&dec, "TAR.GZ") {
                // Report compressed archive size proportionally for display
                let ratio_num = bytes.len() as u64;
                let ratio_den = (dec.len() as u64).max(1);
                for ent in &mut tar_arc.entries {
                    if !ent.is_dir {
                        ent.packed_size = ent.size.saturating_mul(ratio_num) / ratio_den;
                    }
                }
                return Ok(tar_arc);
            }
        }
        let c = crc32(&dec);
        return Ok(ParsedArchive {
            kind: "GZIP",
            volume_label: String::new(),
            encrypted: false,
            locked: false,
            cipher_label: "",
            entries: vec![ArchiveEntry {
                name: inner_name,
                is_dir: false,
                size: dec.len() as u64,
                packed_size: bytes.len() as u64,
                method: "GZip",
                crc32: c,
                encrypted: false,
                locked: false,
                unsupported_extract: false,
                data: dec,
            }],
        });
    }

    if bytes.len() >= 8 && bytes[..8] == RAR5_MAGIC {
        return parse_rar5(bytes, password);
    }

    if bytes.len() >= 7 && bytes[..7] == RAR4_MAGIC {
        return parse_rar4(bytes);
    }

    if is_iso9660(bytes) {
        return parse_iso9660(bytes);
    }

    if bytes.len() >= 6 && (&bytes[..6] == b"070701" || &bytes[..6] == b"070702") {
        return parse_cpio(bytes);
    }

    if is_likely_tar(bytes) {
        return parse_tar(bytes, "TAR");
    }

    Err(ArchiveError::Unsupported(
        "Unsupported or unrecognized archive format",
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn build_archive_with_progress(
    fmt: CreateFormat,
    files: &[(String, Vec<u8>)],
    zip_compress: bool,
    password: Option<&str>,
    zip_aes256: bool,
    seed: u64,
    tar_name: &str,
    on_progress: &mut dyn FnMut(usize, usize, u64, u64, &str) -> bool,
) -> Option<Vec<u8>> {
    match fmt {
        CreateFormat::Zip => {
            build_zip_with_progress(files, zip_compress, None, false, seed, on_progress)
        }
        CreateFormat::ZipEncrypted => {
            build_zip_with_progress(files, zip_compress, password, zip_aes256, seed, on_progress)
        }
        CreateFormat::Tar => build_tar_with_progress(files, on_progress),
        CreateFormat::TarGz => {
            let tar_bytes = build_tar_with_progress(files, on_progress)?;
            let total_files = files.len().max(1);
            let total_bytes: u64 = files.iter().map(|(_, d)| d.len() as u64).sum();
            if !on_progress(total_files, total_files, total_bytes, total_bytes, tar_name) {
                return None;
            }
            Some(build_gzip(&tar_bytes, tar_name))
        }
    }
}
