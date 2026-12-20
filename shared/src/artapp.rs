//! # Artan OS Native Application Container Format (`*.artapp` v1)
//!
//! Single-file binary executable & resource container for standalone Ring 3
//! Artan OS applications (`shared/src/artapp.rs`).
//!
//! ## Binary Layout (Little-Endian)
//! ```text
//! ┌────────────────────────────────────────────────────────┐
//! │ ArtAppHeader (32 bytes)                                │
//! │   magic = "ARTAPP\0\x01", version = 1, arch = x86_64   │
//! │   section_count, total_size, payload_crc32, flags      │
//! ├────────────────────────────────────────────────────────┤
//! │ ArtAppSection[0..section_count] (32 bytes each)        │
//! │   kind (Manifest | Elf64 | IconPng | Assets | Locales) │
//! │   offset, length, crc32                                │
//! ├────────────────────────────────────────────────────────┤
//! │ Section Payloads (8-byte aligned)                      │
//! └────────────────────────────────────────────────────────┘
//! ```

use core::mem::size_of;

/// 8-byte magic signature identifying an Artan OS `.artapp` v1 package.
pub const ARTAPP_MAGIC: [u8; 8] = *b"ARTAPP\0\x01";

/// Current binary container schema version.
pub const ARTAPP_VERSION: u16 = 1;

/// Target CPU architecture constant for `x86_64`.
pub const ARTAPP_ARCH_X86_64: u16 = 1;

/// `ArtAppHeader::flags` bit 0: package is an interactive setup/installer wizard bundle (`setup.exe` style).
pub const ARTAPP_FLAG_INSTALLER: u32 = 1 << 0;

/// `ArtAppHeader::flags` bit 1: package carries an RFC 8032 Ed25519 digital signature (`section_kind::SIGNATURE`).
pub const ARTAPP_FLAG_SIGNED: u32 = 1 << 1;

/// Section kinds embedded inside an `.artapp` container.
pub mod section_kind {
    /// UTF-8 `key=value` application manifest (`id`, `name`, `version`, `category`, ...).
    pub const MANIFEST: u16 = 1;
    /// Static `x86_64` Ring 3 ELF64 executable binary.
    pub const ELF64: u16 = 2;
    /// Embedded RGBA PNG application icon (recommended 48x48 or 64x64).
    pub const ICON_PNG: u16 = 3;
    /// Optional packed binary assets section.
    pub const ASSETS: u16 = 4;
    /// Optional packed localization strings section.
    pub const LOCALES: u16 = 5;
    /// Complete inner runnable `.artapp` binary embedded inside an installer `.artapp` package.
    pub const INSTALL_PAYLOAD: u16 = 6;
    /// 96-byte Ed25519 digital signature (`pubkey[32] || signature[64]`) over canonical section digest.
    pub const SIGNATURE: u16 = 7;
}

/// Fixed 32-byte `.artapp` file header at byte offset `0`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ArtAppHeader {
    pub magic: [u8; 8],
    pub version: u16,
    pub arch: u16,
    pub section_count: u32,
    pub total_size: u64,
    pub payload_crc32: u32,
    pub flags: u32,
}

/// Fixed 32-byte section directory entry immediately following [`ArtAppHeader`].
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ArtAppSection {
    pub kind: u16,
    pub flags: u16,
    pub reserved: u32,
    pub offset: u64,
    pub length: u64,
    pub crc32: u32,
    pub _pad: u32,
}

/// Standard IEEE 802.3 CRC32 (polynomial `0xEDB88320`), pure `#![no_std]`.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Human-readable section kind label for diagnostics (`artapp info`).
pub const fn section_kind_name(kind: u16) -> &'static str {
    match kind {
        section_kind::MANIFEST => "Manifest",
        section_kind::ELF64 => "ELF64",
        section_kind::ICON_PNG => "IconPNG",
        section_kind::ASSETS => "Assets",
        section_kind::LOCALES => "Locales",
        section_kind::INSTALL_PAYLOAD => "InstallPkg",
        section_kind::SIGNATURE => "Signature",
        _ => "Unknown",
    }
}

/// Parses and validates an `.artapp` header + full package CRC32 + all section bounds & CRCs.
pub fn verify_package(bytes: &[u8]) -> Result<ArtAppHeader, &'static str> {
    let hdr_sz = size_of::<ArtAppHeader>();
    let sec_sz = size_of::<ArtAppSection>();

    if bytes.len() < hdr_sz {
        return Err("ARTAPP: File smaller than header");
    }

    let hdr = unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const ArtAppHeader) };
    if hdr.magic != ARTAPP_MAGIC {
        return Err("ARTAPP: Invalid magic signature");
    }
    if hdr.version != ARTAPP_VERSION {
        return Err("ARTAPP: Unsupported package version");
    }
    if hdr.arch != ARTAPP_ARCH_X86_64 {
        return Err("ARTAPP: Unsupported CPU architecture");
    }
    if hdr.total_size as usize != bytes.len() {
        return Err("ARTAPP: File size mismatch (truncated or corrupted)");
    }
    if hdr.section_count == 0 || hdr.section_count > 32 {
        return Err("ARTAPP: Invalid section count");
    }

    let dir_bytes = (hdr.section_count as usize)
        .checked_mul(sec_sz)
        .ok_or("ARTAPP: Section directory overflow")?;
    let dir_end = hdr_sz
        .checked_add(dir_bytes)
        .ok_or("ARTAPP: Header size overflow")?;
    if dir_end > bytes.len() {
        return Err("ARTAPP: Section directory exceeds file size");
    }

    let calc_payload_crc = crc32(&bytes[hdr_sz..]);
    if calc_payload_crc != hdr.payload_crc32 {
        return Err("ARTAPP: Package CRC32 checksum mismatch");
    }

    for i in 0..(hdr.section_count as usize) {
        let off = hdr_sz + i * sec_sz;
        let sec = unsafe { core::ptr::read_unaligned(bytes.as_ptr().add(off) as *const ArtAppSection) };
        let s_start = sec.offset as usize;
        let s_end = s_start
            .checked_add(sec.length as usize)
            .ok_or("ARTAPP: Section bounds overflow")?;
        if s_start < dir_end || s_end > bytes.len() {
            return Err("ARTAPP: Section offset/length out of bounds");
        }
        if crc32(&bytes[s_start..s_end]) != sec.crc32 {
            return Err("ARTAPP: Section CRC32 mismatch");
        }
    }

    Ok(hdr)
}

/// Reads the `index`-th [`ArtAppSection`] descriptor from a validated `.artapp` buffer.
pub fn get_section_entry(bytes: &[u8], index: usize) -> Option<ArtAppSection> {
    let hdr_sz = size_of::<ArtAppHeader>();
    let sec_sz = size_of::<ArtAppSection>();
    if bytes.len() < hdr_sz {
        return None;
    }
    let hdr = unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const ArtAppHeader) };
    if index >= hdr.section_count as usize {
        return None;
    }
    let off = hdr_sz + index * sec_sz;
    if off + sec_sz > bytes.len() {
        return None;
    }
    Some(unsafe { core::ptr::read_unaligned(bytes.as_ptr().add(off) as *const ArtAppSection) })
}

/// Extracts the payload byte slice of the first section matching `kind`.
pub fn find_section<'a>(bytes: &'a [u8], kind: u16) -> Option<&'a [u8]> {
    let hdr_sz = size_of::<ArtAppHeader>();
    if bytes.len() < hdr_sz {
        return None;
    }
    let hdr = unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const ArtAppHeader) };
    for i in 0..(hdr.section_count as usize) {
        let sec = get_section_entry(bytes, i)?;
        if sec.kind == kind {
            let start = sec.offset as usize;
            let end = start.checked_add(sec.length as usize)?;
            if end <= bytes.len() {
                return Some(&bytes[start..end]);
            }
        }
    }
    None
}
