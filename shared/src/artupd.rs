//! # Artan OS Signed System Update Container Format (`*.artupd`)
//!
//! Single-file binary container for offline Ring 0 Artan OS system updates
//! (`shared/src/artupd.rs`). Verified with IEEE CRC-32, per-file SHA-256,
//! and RFC 8032 Ed25519 digital signatures in `kernel/src/crypto/pkg_sign.rs`.
//!
//! ## Binary Layout (Little-Endian, Zero Implicit Padding)
//! ```text
//! ┌─────────────────────────────────────────────────────────────┐
//! │ ArtUpdHeader (160 bytes)                                    │
//! │   magic = "ARTUPD\0\x01", format_version = 1, flags,        │
//! │   entry_count, payload_crc32, total_size,                   │
//! │   target_version[32], min_version[32], channel[16],         │
//! │   summary[48]                                               │
//! ├─────────────────────────────────────────────────────────────┤
//! │ ArtUpdEntry[0..entry_count] (128 bytes each)                │
//! │   action (WriteFile | DeleteFile | Signature), target_vol,  │
//! │   flags, offset, length, sha256[32], path[72]               │
//! ├─────────────────────────────────────────────────────────────┤
//! │ Entry Payloads (8-byte aligned)                             │
//! └─────────────────────────────────────────────────────────────┘
//! ```

use core::cmp::Ordering;
use core::mem::size_of;

/// 8-byte magic signature identifying an Artan OS `.artupd` system update package.
pub const ARTUPD_MAGIC: [u8; 8] = *b"ARTUPD\0\x01";

/// Current `.artupd` binary container schema version.
pub const ARTUPD_VERSION: u32 = 1;

/// Fixed byte size of [`ArtUpdHeader`].
pub const ARTUPD_HEADER_SIZE: usize = 160;

/// Fixed byte size of [`ArtUpdEntry`].
pub const ARTUPD_ENTRY_SIZE: usize = 128;

/// Maximum number of entries accepted inside one `.artupd` package.
pub const ARTUPD_MAX_ENTRIES: usize = 2048;

/// `ArtUpdHeader::flags` bit 0: package carries an RFC 8032 Ed25519 signature entry.
pub const ARTUPD_FLAG_SIGNED: u32 = 1 << 0;

/// `ArtUpdHeader::flags` bit 1: package updates EFI bootloader / kernel image (`ARTAN_EFI`).
pub const ARTUPD_FLAG_INCLUDES_KERNEL: u32 = 1 << 1;

/// `ArtUpdHeader::flags` bit 2: package requires offline reboot installation.
pub const ARTUPD_FLAG_REBOOT_REQUIRED: u32 = 1 << 2;

/// Entry actions supported inside an `.artupd` container.
pub mod entry_action {
    /// Write payload bytes to the destination path (creating parent directories if needed).
    pub const WRITE_FILE: u8 = 1;
    /// Delete the file at the destination path if it exists.
    pub const DELETE_FILE: u8 = 2;
    /// 96-byte Ed25519 digital signature (`pubkey[32] || signature[64]`) over canonical digest.
    pub const SIGNATURE: u8 = 7;
}

/// Target storage volumes addressable by an `.artupd` entry.
pub mod target_vol {
    /// Root Artan OS VFS (`ARTAN_OS` — restricted to `/System/`, `/Boot/`, `/Data/System/`).
    pub const ROOT_VFS: u8 = 0;
    /// Mounted EFI System Partition (`ARTAN_EFI` — restricted to `Boot/` and `EFI/BOOT/`).
    pub const EFI_ESP: u8 = 1;
}

/// Fixed 160-byte `.artupd` file header at byte offset `0`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ArtUpdHeader {
    pub magic: [u8; 8],
    pub format_version: u32,
    pub flags: u32,
    pub entry_count: u32,
    pub payload_crc32: u32,
    pub total_size: u64,
    pub target_version: [u8; 32],
    pub min_version: [u8; 32],
    pub channel: [u8; 16],
    pub summary: [u8; 48],
}

/// Fixed 128-byte `.artupd` entry directory descriptor.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ArtUpdEntry {
    pub action: u8,
    pub target_vol: u8,
    pub reserved: u16,
    pub flags: u32,
    pub offset: u64,
    pub length: u64,
    pub sha256: [u8; 32],
    pub path: [u8; 72],
}

const _: () = assert!(size_of::<ArtUpdHeader>() == ARTUPD_HEADER_SIZE);
const _: () = assert!(size_of::<ArtUpdEntry>() == ARTUPD_ENTRY_SIZE);

/// Extracts a trimmed UTF-8 string up to the first NUL byte in a fixed-width header/entry buffer.
pub fn cstr_trim(buf: &[u8]) -> &str {
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    core::str::from_utf8(&buf[..end]).unwrap_or("").trim()
}

/// Parses and validates the fixed 160-byte [`ArtUpdHeader`] at the start of `bytes`.
pub fn parse_header(bytes: &[u8]) -> Result<ArtUpdHeader, &'static str> {
    if bytes.len() < ARTUPD_HEADER_SIZE {
        return Err("ARTUPD: File shorter than 160-byte header");
    }
    let hdr = unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const ArtUpdHeader) };
    if hdr.magic != ARTUPD_MAGIC {
        return Err("ARTUPD: Invalid magic signature");
    }
    if hdr.format_version != ARTUPD_VERSION {
        return Err("ARTUPD: Unsupported container format version");
    }
    if (hdr.entry_count as usize) > ARTUPD_MAX_ENTRIES {
        return Err("ARTUPD: Too many update entries");
    }
    Ok(hdr)
}

/// Reads the `idx`-th [`ArtUpdEntry`] from the entry table, returning `None` if out of bounds.
pub fn get_entry(bytes: &[u8], idx: usize) -> Option<ArtUpdEntry> {
    let hdr = parse_header(bytes).ok()?;
    if idx >= (hdr.entry_count as usize) {
        return None;
    }
    let off = ARTUPD_HEADER_SIZE.checked_add(idx.checked_mul(ARTUPD_ENTRY_SIZE)?)?;
    let end = off.checked_add(ARTUPD_ENTRY_SIZE)?;
    if end > bytes.len() {
        return None;
    }
    Some(unsafe { core::ptr::read_unaligned(bytes.as_ptr().add(off) as *const ArtUpdEntry) })
}

/// Performs complete structural and CRC-32 validation of an `.artupd` package buffer.
pub fn verify_container(bytes: &[u8]) -> Result<ArtUpdHeader, &'static str> {
    let hdr = parse_header(bytes)?;
    if (hdr.total_size as usize) != bytes.len() {
        return Err("ARTUPD: File size does not match header total_size");
    }
    let count = hdr.entry_count as usize;
    let table_bytes = count
        .checked_mul(ARTUPD_ENTRY_SIZE)
        .ok_or("ARTUPD: Entry table overflow")?;
    let dir_end = ARTUPD_HEADER_SIZE
        .checked_add(table_bytes)
        .ok_or("ARTUPD: Directory end overflow")?;
    if dir_end > bytes.len() {
        return Err("ARTUPD: Entry table truncated");
    }

    let calc_crc = crate::artapp::crc32(&bytes[ARTUPD_HEADER_SIZE..]);
    if calc_crc != hdr.payload_crc32 {
        return Err("ARTUPD: Payload CRC32 integrity mismatch");
    }

    for i in 0..count {
        let entry = get_entry(bytes, i).ok_or("ARTUPD: Missing entry")?;
        if entry.length > 0 {
            let start = entry.offset as usize;
            let len = entry.length as usize;
            let end = start
                .checked_add(len)
                .ok_or("ARTUPD: Entry payload bounds overflow")?;
            if start < dir_end || end > bytes.len() {
                return Err("ARTUPD: Entry payload out of bounds");
            }
        }
    }

    Ok(hdr)
}

/// Returns the byte slice belonging to `entry` inside `bytes`.
pub fn entry_payload<'a>(bytes: &'a [u8], entry: &ArtUpdEntry) -> Result<&'a [u8], &'static str> {
    if entry.length == 0 {
        return Ok(&[]);
    }
    let start = entry.offset as usize;
    let len = entry.length as usize;
    let end = start
        .checked_add(len)
        .ok_or("ARTUPD: Entry payload overflow")?;
    if end > bytes.len() {
        return Err("ARTUPD: Entry payload out of bounds");
    }
    Ok(&bytes[start..end])
}

/// Locates the 96-byte `SIGNATURE` entry payload inside `bytes`, if present.
pub fn find_signature_section(bytes: &[u8]) -> Option<&[u8]> {
    let hdr = parse_header(bytes).ok()?;
    for i in 0..(hdr.entry_count as usize) {
        let entry = get_entry(bytes, i)?;
        if entry.action == entry_action::SIGNATURE {
            return entry_payload(bytes, &entry).ok();
        }
    }
    None
}

/// Compares dot-separated numeric OS version strings (e.g. `"1.0.0.2702"` vs `"1.0.0.2701"`).
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    let parse_parts = |s: &str| -> ([u32; 8], usize) {
        let clean = s.trim().trim_start_matches(['v', 'V']);
        let mut out = [0u32; 8];
        let mut n = 0usize;
        for seg in clean.split('.') {
            if n >= out.len() {
                break;
            }
            let num_part = seg
                .split(['-', '+', ' '])
                .next()
                .unwrap_or("")
                .trim();
            out[n] = num_part.parse::<u32>().unwrap_or(0);
            n += 1;
        }
        (out, n)
    };

    let (pa, na) = parse_parts(a);
    let (pb, nb) = parse_parts(b);
    let len = na.max(nb).max(1);
    for i in 0..len {
        match pa[i].cmp(&pb[i]) {
            Ordering::Equal => continue,
            ord => return ord,
        }
    }
    Ordering::Equal
}
