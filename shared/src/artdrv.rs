//! # Artan OS Native Driver Container Format (`*.artdrv`)
//!
//! Single-file binary driver container for Artan OS system drivers (`/System/Drivers/*.artdrv`),
//! future first-party hardware drivers, and 3rd-party vendor drivers (`/Artan/Drivers/*.artdrv`).
//!
//! ## Binary Layout (Little-Endian)
//! ```text
//! ┌─────────────────────────────────────────────────────────────┐
//! │ ArtDrvHeader (32 bytes)                                     │
//! │   magic = "ARTDRV\0\x01", version = 1, arch = x86_64        │
//! │   section_count, total_size, payload_crc32, flags           │
//! ├─────────────────────────────────────────────────────────────┤
//! │ ArtDrvSection[0..section_count] (32 bytes each)             │
//! │   kind (Manifest | Elf64 | Firmware | Config | Signature)   │
//! │   offset, length, crc32                                     │
//! ├─────────────────────────────────────────────────────────────┤
//! │ Section Payloads (8-byte aligned)                           │
//! └─────────────────────────────────────────────────────────────┘
//! ```

use core::mem::size_of;

use crate::artapp::crc32;

/// 8-byte magic signature identifying an Artan OS `.artdrv` driver container.
pub const ARTDRV_MAGIC: [u8; 8] = *b"ARTDRV\0\x01";

/// Current binary driver container schema version.
pub const ARTDRV_VERSION: u16 = 1;

/// Target CPU architecture constant for `x86_64`.
pub const ARTDRV_ARCH_X86_64: u16 = 1;

/// Driver SDK / ABI compatibility level.
pub const ARTDRV_ABI_VERSION: u32 = 1;

/// `ArtDrvHeader::flags` bit 0: Official Artan OS system driver (`/System/Drivers`).
pub const ARTDRV_FLAG_SYSTEM: u32 = 1 << 0;

/// `ArtDrvHeader::flags` bit 1: Carries an RFC 8032 Ed25519 signature (`drv_section::SIGNATURE`).
pub const ARTDRV_FLAG_SIGNED: u32 = 1 << 1;

/// `ArtDrvHeader::flags` bit 2: Auto-probe and start during boot when matching hardware exists.
pub const ARTDRV_FLAG_AUTOLOAD: u32 = 1 << 2;

/// `ArtDrvHeader::flags` bit 3: 3rd-party / vendor driver (`/Artan/Drivers`).
pub const ARTDRV_FLAG_THIRD_PARTY: u32 = 1 << 3;

/// Standardized driver device classes.
pub mod drv_class {
    pub const GENERIC: u32 = 0;
    pub const STORAGE: u32 = 1;
    pub const NETWORK: u32 = 2;
    pub const DISPLAY: u32 = 3;
    pub const AUDIO: u32 = 4;
    pub const INPUT: u32 = 5;
    pub const USB: u32 = 6;
    pub const BLUETOOTH: u32 = 7;
    pub const SENSOR: u32 = 8;
    pub const VIRTUAL: u32 = 9;
    pub const FILESYSTEM: u32 = 10;
    pub const POWER: u32 = 11;
    pub const CAMERA: u32 = 12;

    pub const fn name(c: u32) -> &'static str {
        match c {
            STORAGE => "Storage",
            NETWORK => "Network",
            DISPLAY => "Display",
            AUDIO => "Audio",
            INPUT => "Input",
            USB => "USB",
            BLUETOOTH => "Bluetooth",
            SENSOR => "Sensor",
            VIRTUAL => "Virtual",
            FILESYSTEM => "Filesystem",
            POWER => "Power",
            CAMERA => "Camera",
            _ => "Generic",
        }
    }

    pub fn from_str(s: &str) -> u32 {
        let t = s.trim();
        if t.eq_ignore_ascii_case("storage") || t.eq_ignore_ascii_case("block") {
            STORAGE
        } else if t.eq_ignore_ascii_case("network") || t.eq_ignore_ascii_case("net") {
            NETWORK
        } else if t.eq_ignore_ascii_case("display") || t.eq_ignore_ascii_case("gpu") {
            DISPLAY
        } else if t.eq_ignore_ascii_case("audio") || t.eq_ignore_ascii_case("sound") {
            AUDIO
        } else if t.eq_ignore_ascii_case("input") || t.eq_ignore_ascii_case("hid") {
            INPUT
        } else if t.eq_ignore_ascii_case("usb") {
            USB
        } else if t.eq_ignore_ascii_case("bluetooth") || t.eq_ignore_ascii_case("bt") {
            BLUETOOTH
        } else if t.eq_ignore_ascii_case("sensor") || t.eq_ignore_ascii_case("telemetry") {
            SENSOR
        } else if t.eq_ignore_ascii_case("virtual") || t.eq_ignore_ascii_case("platform") {
            VIRTUAL
        } else if t.eq_ignore_ascii_case("filesystem") || t.eq_ignore_ascii_case("fs") {
            FILESYSTEM
        } else if t.eq_ignore_ascii_case("power")
            || t.eq_ignore_ascii_case("battery")
            || t.eq_ignore_ascii_case("acpi")
        {
            POWER
        } else if t.eq_ignore_ascii_case("camera")
            || t.eq_ignore_ascii_case("webcam")
            || t.eq_ignore_ascii_case("uvc")
        {
            CAMERA
        } else {
            GENERIC
        }
    }
}

/// Section kinds embedded inside an `.artdrv` container.
pub mod drv_section {
    /// UTF-8 `key=value` driver manifest (`id`, `name`, `version`, `vendor`, `class`, `pci_match`, ...).
    pub const MANIFEST: u16 = 1;
    /// Static `x86_64` Ring 3 isolated driver ELF64 executable (`libartan-drv`).
    pub const ELF64: u16 = 2;
    /// Optional binary device firmware payload (Wi-Fi/GPU/DSP firmware).
    pub const FIRMWARE: u16 = 3;
    /// Optional default driver configuration template.
    pub const CONFIG: u16 = 4;
    /// 96-byte Ed25519 digital signature (`pubkey[32] || signature[64]`) over canonical digest.
    pub const SIGNATURE: u16 = 7;

    pub const fn name(kind: u16) -> &'static str {
        match kind {
            MANIFEST => "MANIFEST",
            ELF64 => "ELF64",
            FIRMWARE => "FIRMWARE",
            CONFIG => "CONFIG",
            SIGNATURE => "SIGNATURE",
            _ => "UNKNOWN",
        }
    }
}

/// Fixed 32-byte `.artdrv` file header at byte offset `0`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ArtDrvHeader {
    pub magic: [u8; 8],
    pub version: u16,
    pub arch: u16,
    pub section_count: u32,
    pub total_size: u64,
    pub payload_crc32: u32,
    pub flags: u32,
}

/// Fixed 32-byte section directory entry immediately following [`ArtDrvHeader`].
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ArtDrvSection {
    pub kind: u16,
    pub flags: u16,
    pub reserved: u32,
    pub offset: u64,
    pub length: u64,
    pub crc32: u32,
    pub _pad: u32,
}

/// Human-readable section kind label for `drv info`.
pub const fn section_kind_name(kind: u16) -> &'static str {
    match kind {
        drv_section::MANIFEST => "Manifest",
        drv_section::ELF64 => "ELF64",
        drv_section::FIRMWARE => "Firmware",
        drv_section::CONFIG => "Config",
        drv_section::SIGNATURE => "Signature",
        _ => "Unknown",
    }
}

/// Parses and validates an `.artdrv` header, full package CRC32, and all section bounds & CRCs.
pub fn verify_package(bytes: &[u8]) -> Result<ArtDrvHeader, &'static str> {
    let hdr_sz = size_of::<ArtDrvHeader>();
    let sec_sz = size_of::<ArtDrvSection>();

    if bytes.len() < hdr_sz {
        return Err("ARTDRV: File smaller than header");
    }

    let hdr = unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const ArtDrvHeader) };
    if hdr.magic != ARTDRV_MAGIC {
        return Err("ARTDRV: Invalid magic signature");
    }
    if hdr.version != ARTDRV_VERSION {
        return Err("ARTDRV: Unsupported driver container version");
    }
    if hdr.arch != ARTDRV_ARCH_X86_64 {
        return Err("ARTDRV: Unsupported CPU architecture");
    }
    if hdr.total_size as usize != bytes.len() {
        return Err("ARTDRV: File size mismatch (truncated or corrupted)");
    }
    if hdr.section_count == 0 || hdr.section_count > 32 {
        return Err("ARTDRV: Invalid section count");
    }

    let dir_bytes = (hdr.section_count as usize)
        .checked_mul(sec_sz)
        .ok_or("ARTDRV: Section directory overflow")?;
    let dir_end = hdr_sz
        .checked_add(dir_bytes)
        .ok_or("ARTDRV: Header size overflow")?;
    if dir_end > bytes.len() {
        return Err("ARTDRV: Section directory exceeds file size");
    }

    if crc32(&bytes[hdr_sz..]) != hdr.payload_crc32 {
        return Err("ARTDRV: Package CRC32 checksum mismatch");
    }

    for i in 0..(hdr.section_count as usize) {
        let off = hdr_sz + i * sec_sz;
        let sec =
            unsafe { core::ptr::read_unaligned(bytes.as_ptr().add(off) as *const ArtDrvSection) };
        let s_start = sec.offset as usize;
        let s_end = s_start
            .checked_add(sec.length as usize)
            .ok_or("ARTDRV: Section bounds overflow")?;
        if s_start < dir_end || s_end > bytes.len() {
            return Err("ARTDRV: Section offset/length out of bounds");
        }
        if crc32(&bytes[s_start..s_end]) != sec.crc32 {
            return Err("ARTDRV: Section CRC32 mismatch");
        }
    }

    Ok(hdr)
}

/// Reads the `index`-th [`ArtDrvSection`] descriptor from a validated `.artdrv` buffer.
pub fn get_section_entry(bytes: &[u8], index: usize) -> Option<ArtDrvSection> {
    let hdr_sz = size_of::<ArtDrvHeader>();
    let sec_sz = size_of::<ArtDrvSection>();
    if bytes.len() < hdr_sz {
        return None;
    }
    let hdr = unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const ArtDrvHeader) };
    if index >= hdr.section_count as usize {
        return None;
    }
    let off = hdr_sz + index * sec_sz;
    if off + sec_sz > bytes.len() {
        return None;
    }
    Some(unsafe { core::ptr::read_unaligned(bytes.as_ptr().add(off) as *const ArtDrvSection) })
}

/// Extracts the payload byte slice of the first section matching `kind`.
pub fn find_section<'a>(bytes: &'a [u8], kind: u16) -> Option<&'a [u8]> {
    let hdr_sz = size_of::<ArtDrvHeader>();
    if bytes.len() < hdr_sz {
        return None;
    }
    let hdr = unsafe { core::ptr::read_unaligned(bytes.as_ptr() as *const ArtDrvHeader) };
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
