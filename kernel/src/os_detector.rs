//! # Artan OS Operating System Detector & Boot Manager Registry (`kernel/src/os_detector.rs`)
//!
//! Deep multi-partition operating system discovery engine (`os-detector` / `os -find`) that:
//! 1. Scans every mounted `/Volumes/*` partition and any unmounted physical GPT/MBR partition
//!    across AHCI SATA, PCIe NVMe, Legacy ATA/IDE, and USB Mass Storage drives.
//! 2. Inspects FAT12/FAT16/FAT32 EFI System Partitions for curated UEFI loaders, 2-level
//!    generic `\EFI\<Vendor>\[<SubDir>\]*.efi` binaries, and systemd-boot BLS entries
//!    (`/loader/entries/*.conf`), validating every `.efi` binary against PE32+ (`MZ` + `PE\0\0`
//!    + `0x020B`) headers.
//! 3. Fingerprints NTFS (Windows `winload.efi`/`ntoskrnl.exe`/`bootmgr`), ext4 (Linux
//!    `/etc/os-release` `PRETTY_NAME` / GRUB), and secondary AFS (Artan OS) root partitions.
//! 4. Manages manual entries (`/Data/System/os_entries.cfg`) and synchronizes them with the
//!    active UEFI EFI System Partition (`\Boot\os_entries.cfg` and `\Boot\boot.cfg`) so
//!    `artan-boot`'s UEFI Operating System Selector stays up to date on reboot.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::constants::PATH;
use crate::drivers::timer;
use crate::fs::afs::AfsVolume;
use crate::fs::block::{self, BlockDevice, DetectedFs};
use crate::fs::ext4::Ext4Volume;
use crate::fs::fat_vol::FatMountedVolume;
use crate::fs::ntfs::NtfsVolume;
use crate::fs::{self, FsKind, VfsNodeKind};
use crate::security;
use crate::serial_println;
use crate::sync::IrqSpinLock;

const MAX_EFI_PROBE_BYTES: u64 = 16 * 1024 * 1024;

/// Classification of a detected operating system entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedOsKind {
    Artan,
    Windows,
    Linux,
    MacOs,
    Bsd,
    Other,
}

impl DetectedOsKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Artan => "artan",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::MacOs => "macos",
            Self::Bsd => "bsd",
            Self::Other => "other",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Artan => "Artan",
            Self::Windows => "Windows",
            Self::Linux => "Linux",
            Self::MacOs => "macOS",
            Self::Bsd => "BSD",
            Self::Other => "Other",
        }
    }

    pub fn from_str(raw: &str) -> Self {
        let s = raw.trim();
        if s.eq_ignore_ascii_case("artan") {
            Self::Artan
        } else if s.eq_ignore_ascii_case("windows") || s.eq_ignore_ascii_case("win") {
            Self::Windows
        } else if s.eq_ignore_ascii_case("linux") {
            Self::Linux
        } else if s.eq_ignore_ascii_case("macos") || s.eq_ignore_ascii_case("mac") {
            Self::MacOs
        } else if s.eq_ignore_ascii_case("bsd") {
            Self::Bsd
        } else {
            Self::Other
        }
    }
}

/// How an operating system entry was discovered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsDiscoverySource {
    /// Currently running Artan OS installation (always Entry 0).
    ActiveArtan,
    /// Automatically discovered UEFI `.efi` loader on a FAT EFI System Partition.
    UefiAuto,
    /// Fingerprinted OS root filesystem (NTFS, ext4, or secondary AFS).
    RootPartition,
    /// Manually registered via `os-detector add`.
    Manual,
}

impl OsDiscoverySource {
    pub const fn cfg_tag(self) -> &'static str {
        match self {
            Self::ActiveArtan => "artan",
            Self::UefiAuto => "auto",
            Self::RootPartition => "root",
            Self::Manual => "manual",
        }
    }

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::ActiveArtan => "Active",
            Self::UefiAuto => "UEFI",
            Self::RootPartition => "OS-Root",
            Self::Manual => "Manual",
        }
    }
}

/// Single discovered or registered operating system entry.
#[derive(Debug, Clone)]
pub struct DetectedOsEntry {
    pub name: String,
    pub kind: DetectedOsKind,
    pub source: OsDiscoverySource,
    pub boot_path: String,
    pub partition: String,
    pub uefi_bootable: bool,
    pub pe_verified: bool,
}

/// Snapshot returned by [`scan_all`] and [`cached_or_scan`].
#[derive(Debug, Clone)]
pub struct OsScanReport {
    pub entries: Vec<DetectedOsEntry>,
    pub partitions_scanned: usize,
    pub esp_partitions_scanned: usize,
    pub last_scan_ms: u64,
    pub active_esp_mount: Option<String>,
}

impl OsScanReport {
    pub fn external_count(&self) -> usize {
        self.entries.len().saturating_sub(1)
    }

    pub fn uefi_external_count(&self) -> usize {
        self.entries
            .iter()
            .skip(1)
            .filter(|e| e.uefi_bootable)
            .count()
    }
}

/// Parsed snapshot of `\Boot\boot.cfg` on the active EFI System Partition.
#[derive(Debug, Clone)]
pub struct BootCfgSnapshot {
    pub menu_mode: String,
    pub timeout_secs: u32,
    pub lang: String,
    pub default_index: usize,
    pub esp_path: Option<String>,
}

impl BootCfgSnapshot {
    fn defaults(esp_path: Option<String>) -> Self {
        Self {
            menu_mode: String::from("auto"),
            timeout_secs: 10,
            lang: String::from("tr"),
            default_index: 0,
            esp_path,
        }
    }
}

struct KnownUefiLoader {
    vendor: &'static str,
    name: &'static str,
    rel_path: &'static str,
    efi_path: &'static str,
    kind: DetectedOsKind,
}

const KNOWN_UEFI_LOADERS: &[KnownUefiLoader] = &[
    KnownUefiLoader {
        vendor: "Microsoft",
        name: "Windows Boot Manager",
        rel_path: "EFI/Microsoft/Boot/bootmgfw.efi",
        efi_path: "\\EFI\\Microsoft\\Boot\\bootmgfw.efi",
        kind: DetectedOsKind::Windows,
    },
    KnownUefiLoader {
        vendor: "ubuntu",
        name: "Ubuntu Linux",
        rel_path: "EFI/ubuntu/shimx64.efi",
        efi_path: "\\EFI\\ubuntu\\shimx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "ubuntu",
        name: "Ubuntu Linux",
        rel_path: "EFI/ubuntu/grubx64.efi",
        efi_path: "\\EFI\\ubuntu\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "fedora",
        name: "Fedora Linux",
        rel_path: "EFI/fedora/shimx64.efi",
        efi_path: "\\EFI\\fedora\\shimx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "fedora",
        name: "Fedora Linux",
        rel_path: "EFI/fedora/grubx64.efi",
        efi_path: "\\EFI\\fedora\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "debian",
        name: "Debian GNU/Linux",
        rel_path: "EFI/debian/shimx64.efi",
        efi_path: "\\EFI\\debian\\shimx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "debian",
        name: "Debian GNU/Linux",
        rel_path: "EFI/debian/grubx64.efi",
        efi_path: "\\EFI\\debian\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "arch",
        name: "Arch Linux",
        rel_path: "EFI/arch/grubx64.efi",
        efi_path: "\\EFI\\arch\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "manjaro",
        name: "Manjaro Linux",
        rel_path: "EFI/manjaro/grubx64.efi",
        efi_path: "\\EFI\\manjaro\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "opensuse",
        name: "openSUSE Linux",
        rel_path: "EFI/opensuse/shim.efi",
        efi_path: "\\EFI\\opensuse\\shim.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "opensuse",
        name: "openSUSE Linux",
        rel_path: "EFI/opensuse/grubx64.efi",
        efi_path: "\\EFI\\opensuse\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "pop",
        name: "Pop!_OS",
        rel_path: "EFI/pop/grubx64.efi",
        efi_path: "\\EFI\\pop\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "linuxmint",
        name: "Linux Mint",
        rel_path: "EFI/linuxmint/shimx64.efi",
        efi_path: "\\EFI\\linuxmint\\shimx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "kali",
        name: "Kali Linux",
        rel_path: "EFI/kali/grubx64.efi",
        efi_path: "\\EFI\\kali\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "endeavouros",
        name: "EndeavourOS",
        rel_path: "EFI/endeavouros/grubx64.efi",
        efi_path: "\\EFI\\endeavouros\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "nixos",
        name: "NixOS",
        rel_path: "EFI/nixos/grubx64.efi",
        efi_path: "\\EFI\\nixos\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "gentoo",
        name: "Gentoo Linux",
        rel_path: "EFI/gentoo/grubx64.efi",
        efi_path: "\\EFI\\gentoo\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "alpine",
        name: "Alpine Linux",
        rel_path: "EFI/alpine/grubx64.efi",
        efi_path: "\\EFI\\alpine\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "void",
        name: "Void Linux",
        rel_path: "EFI/void/grubx64.efi",
        efi_path: "\\EFI\\void\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "rocky",
        name: "Rocky Linux",
        rel_path: "EFI/rocky/shimx64.efi",
        efi_path: "\\EFI\\rocky\\shimx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "almalinux",
        name: "AlmaLinux",
        rel_path: "EFI/almalinux/shimx64.efi",
        efi_path: "\\EFI\\almalinux\\shimx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "elementary",
        name: "elementary OS",
        rel_path: "EFI/elementary/shimx64.efi",
        efi_path: "\\EFI\\elementary\\shimx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "zorin",
        name: "Zorin OS",
        rel_path: "EFI/zorin/shimx64.efi",
        efi_path: "\\EFI\\zorin\\shimx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "cachyos",
        name: "CachyOS",
        rel_path: "EFI/cachyos/grubx64.efi",
        efi_path: "\\EFI\\cachyos\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "nobara",
        name: "Nobara Linux",
        rel_path: "EFI/nobara/shimx64.efi",
        efi_path: "\\EFI\\nobara\\shimx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "bazzite",
        name: "Bazzite Linux",
        rel_path: "EFI/bazzite/shimx64.efi",
        efi_path: "\\EFI\\bazzite\\shimx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "steamos",
        name: "SteamOS",
        rel_path: "EFI/steamos/steamcl.efi",
        efi_path: "\\EFI\\steamos\\steamcl.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "refind",
        name: "rEFInd Boot Manager",
        rel_path: "EFI/refind/refind_x64.efi",
        efi_path: "\\EFI\\refind\\refind_x64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "systemd",
        name: "Linux (systemd-boot)",
        rel_path: "EFI/systemd/systemd-bootx64.efi",
        efi_path: "\\EFI\\systemd\\systemd-bootx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "grub",
        name: "GRUB Bootloader",
        rel_path: "EFI/grub/grubx64.efi",
        efi_path: "\\EFI\\grub\\grubx64.efi",
        kind: DetectedOsKind::Linux,
    },
    KnownUefiLoader {
        vendor: "OC",
        name: "macOS (OpenCore)",
        rel_path: "EFI/OC/OpenCore.efi",
        efi_path: "\\EFI\\OC\\OpenCore.efi",
        kind: DetectedOsKind::MacOs,
    },
    KnownUefiLoader {
        vendor: "FreeBSD",
        name: "FreeBSD",
        rel_path: "EFI/FreeBSD/loader.efi",
        efi_path: "\\EFI\\FreeBSD\\loader.efi",
        kind: DetectedOsKind::Bsd,
    },
    KnownUefiLoader {
        vendor: "OpenBSD",
        name: "OpenBSD",
        rel_path: "EFI/OpenBSD/BOOTX64.EFI",
        efi_path: "\\EFI\\OpenBSD\\BOOTX64.EFI",
        kind: DetectedOsKind::Bsd,
    },
    KnownUefiLoader {
        vendor: "NetBSD",
        name: "NetBSD",
        rel_path: "EFI/NetBSD/bootx64.efi",
        efi_path: "\\EFI\\NetBSD\\bootx64.efi",
        kind: DetectedOsKind::Bsd,
    },
    KnownUefiLoader {
        vendor: "Haiku",
        name: "Haiku OS",
        rel_path: "EFI/Haiku/BOOTX64.EFI",
        efi_path: "\\EFI\\Haiku\\BOOTX64.EFI",
        kind: DetectedOsKind::Other,
    },
    KnownUefiLoader {
        vendor: "ReactOS",
        name: "ReactOS",
        rel_path: "EFI/ReactOS/freeldr.efi",
        efi_path: "\\EFI\\ReactOS\\freeldr.efi",
        kind: DetectedOsKind::Windows,
    },
];

static OS_DETECTOR_CACHE: IrqSpinLock<Option<OsScanReport>> = IrqSpinLock::new(None);

/// Validates that `bytes` begins with a real PE32+ (`MZ` + `PE\0\0` + `0x020B`) x86_64 UEFI header.
pub fn is_valid_pe32_plus(bytes: &[u8]) -> bool {
    if bytes.len() < 64 || bytes[0] != b'M' || bytes[1] != b'Z' {
        return false;
    }
    let pe_off = u32::from_le_bytes([bytes[60], bytes[61], bytes[62], bytes[63]]) as usize;
    if pe_off < 64 || pe_off >= 65536 {
        return false;
    }
    if pe_off + 26 <= bytes.len() {
        if &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
            return false;
        }
        let opt_magic = u16::from_le_bytes([bytes[pe_off + 24], bytes[pe_off + 25]]);
        if opt_magic != 0x020B {
            return false;
        }
    }
    true
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return false;
    }
    for i in 0..=(hb.len() - nb.len()) {
        if hb[i..i + nb.len()].eq_ignore_ascii_case(nb) {
            return true;
        }
    }
    false
}

fn infer_os_kind(vendor: &str, file: &str) -> DetectedOsKind {
    if contains_ci(vendor, "microsoft")
        || contains_ci(vendor, "windows")
        || contains_ci(file, "bootmgfw")
    {
        DetectedOsKind::Windows
    } else if contains_ci(vendor, "apple")
        || contains_ci(vendor, "opencore")
        || vendor.eq_ignore_ascii_case("oc")
    {
        DetectedOsKind::MacOs
    } else if contains_ci(vendor, "bsd") {
        DetectedOsKind::Bsd
    } else if contains_ci(vendor, "linux")
        || contains_ci(vendor, "grub")
        || contains_ci(vendor, "systemd")
        || contains_ci(vendor, "ubuntu")
        || contains_ci(vendor, "fedora")
        || contains_ci(vendor, "debian")
        || contains_ci(vendor, "arch")
        || contains_ci(vendor, "manjaro")
        || contains_ci(vendor, "suse")
        || contains_ci(vendor, "nixos")
        || contains_ci(vendor, "gentoo")
        || contains_ci(vendor, "kali")
        || contains_ci(vendor, "mint")
        || contains_ci(vendor, "alpine")
        || contains_ci(vendor, "void")
        || contains_ci(vendor, "refind")
        || contains_ci(file, "grub")
        || contains_ci(file, "shim")
        || contains_ci(file, "systemd-boot")
    {
        DetectedOsKind::Linux
    } else {
        DetectedOsKind::Other
    }
}

fn push_unique_entry(entries: &mut Vec<DetectedOsEntry>, cand: DetectedOsEntry) {
    for ex in entries.iter() {
        if ex.boot_path.eq_ignore_ascii_case(&cand.boot_path)
            && (ex.partition.eq_ignore_ascii_case(&cand.partition)
                || ex.source == OsDiscoverySource::Manual
                || cand.source == OsDiscoverySource::Manual)
        {
            return;
        }
    }
    entries.push(cand);
}

fn parse_os_release_pretty_name(bytes: &[u8]) -> Option<String> {
    let txt = core::str::from_utf8(bytes).ok()?;
    let mut name_fallback: Option<String> = None;
    for raw in txt.lines() {
        let line = raw.trim();
        if let Some(val) = line.strip_prefix("PRETTY_NAME=") {
            let clean = val.trim().trim_matches('"').trim_matches('\'').trim();
            if !clean.is_empty() {
                return Some(String::from(clean));
            }
        } else if let Some(val) = line.strip_prefix("NAME=") {
            let clean = val.trim().trim_matches('"').trim_matches('\'').trim();
            if !clean.is_empty() {
                name_fallback = Some(String::from(clean));
            }
        }
    }
    name_fallback
}

fn parse_bls_title(bytes: &[u8]) -> Option<String> {
    let txt = core::str::from_utf8(bytes).ok()?;
    for raw in txt.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("title") {
            if rest.starts_with(' ') || rest.starts_with('\t') {
                let t = rest.trim();
                if !t.is_empty() {
                    return Some(String::from(t));
                }
            }
        }
    }
    None
}

/// Locates the mounted active Artan OS EFI System Partition under `/Volumes/*` (e.g. `/Volumes/ARTAN_EFI`).
pub fn find_active_esp_mount() -> Option<String> {
    let mounts = fs::list_mounts();
    for m in mounts {
        if !matches!(m.fs_kind, FsKind::Fat12 | FsKind::Fat16 | FsKind::Fat32) {
            continue;
        }
        if !m.mount_point.starts_with("/Volumes/") {
            continue;
        }
        let base = m.mount_point.trim_end_matches('/');
        let kpath = format!("{}/Boot/kernel.elf", base);
        let epath = format!("{}/EFI/BOOT/BOOTX64.EFI", base);
        if fs::stat(&kpath, true).is_ok() || fs::stat(&epath, true).is_ok() {
            return Some(m.mount_point);
        }
    }
    None
}

fn probe_vfs_pe32(vfs_path: &str) -> Option<bool> {
    let meta = fs::stat(vfs_path, true).ok()?;
    if meta.kind != VfsNodeKind::File || meta.size < 64 || meta.size > MAX_EFI_PROBE_BYTES {
        return Some(false);
    }
    let bytes = fs::read_file(vfs_path).ok()?;
    Some(is_valid_pe32_plus(&bytes))
}

fn scan_mounted_fat_esp(
    mount_point: &str,
    part_tag: &str,
    entries: &mut Vec<DetectedOsEntry>,
    esp_count: &mut usize,
) {
    let base = mount_point.trim_end_matches('/');
    let efi_root = format!("{}/EFI", base);
    let Ok(efi_dirs) = fs::list_dir(&efi_root) else {
        return;
    };
    *esp_count += 1;

    let mut bls_title: Option<String> = None;
    let bls_dir = format!("{}/loader/entries", base);
    if let Ok(bls_files) = fs::list_dir(&bls_dir) {
        for bf in bls_files {
            if bf.kind == VfsNodeKind::File && bf.name.to_ascii_lowercase().ends_with(".conf") {
                let p = format!("{}/{}", bls_dir, bf.name);
                if let Ok(bytes) = fs::read_file(&p) {
                    if let Some(t) = parse_bls_title(&bytes) {
                        bls_title = Some(t);
                        break;
                    }
                }
            }
        }
    }

    let mut matched_vendors: Vec<String> = Vec::new();
    for kl in KNOWN_UEFI_LOADERS {
        if matched_vendors
            .iter()
            .any(|v| v.eq_ignore_ascii_case(kl.vendor))
        {
            continue;
        }
        let full = format!("{}/{}", base, kl.rel_path);
        match probe_vfs_pe32(&full) {
            Some(true) => {
                let display_name = if kl.vendor.eq_ignore_ascii_case("systemd") {
                    if let Some(ref bt) = bls_title {
                        format!("{} (systemd-boot)", bt)
                    } else {
                        String::from(kl.name)
                    }
                } else {
                    String::from(kl.name)
                };
                push_unique_entry(
                    entries,
                    DetectedOsEntry {
                        name: display_name,
                        kind: kl.kind,
                        source: OsDiscoverySource::UefiAuto,
                        boot_path: String::from(kl.efi_path),
                        partition: String::from(part_tag),
                        uefi_bootable: true,
                        pe_verified: true,
                    },
                );
                matched_vendors.push(String::from(kl.vendor));
            }
            Some(false) => {
                serial_println!(
                    "[OS-DETECTOR] Skipped non-PE32+ EFI candidate '{}' on {}",
                    kl.efi_path,
                    part_tag
                );
            }
            None => {}
        }
    }

    // Generic 2-level scan: `/EFI/<Vendor>/*.efi` and `/EFI/<Vendor>/<SubDir>/*.efi`
    for dent in efi_dirs {
        if dent.kind != VfsNodeKind::Directory {
            continue;
        }
        let vname = dent.name.as_str();
        if vname.is_empty()
            || vname == "."
            || vname == ".."
            || vname.eq_ignore_ascii_case("BOOT")
            || vname.eq_ignore_ascii_case("ARTAN")
            || matched_vendors.iter().any(|v| v.eq_ignore_ascii_case(vname))
        {
            continue;
        }
        let vdir = format!("{}/{}", efi_root, vname);
        let Ok(children) = fs::list_dir(&vdir) else {
            continue;
        };
        let mut found_in_vendor = false;
        let mut subdirs: Vec<String> = Vec::new();
        for ch in children {
            if ch.kind == VfsNodeKind::Directory {
                if ch.name != "." && ch.name != ".." {
                    subdirs.push(ch.name);
                }
                continue;
            }
            if ch.name.len() > 4 && ch.name[ch.name.len() - 4..].eq_ignore_ascii_case(".efi") {
                let full = format!("{}/{}", vdir, ch.name);
                if probe_vfs_pe32(&full) == Some(true) {
                    let efi_path = format!("\\EFI\\{}\\{}", vname, ch.name);
                    push_unique_entry(
                        entries,
                        DetectedOsEntry {
                            name: String::from(vname),
                            kind: infer_os_kind(vname, &ch.name),
                            source: OsDiscoverySource::UefiAuto,
                            boot_path: efi_path,
                            partition: String::from(part_tag),
                            uefi_bootable: true,
                            pe_verified: true,
                        },
                    );
                    found_in_vendor = true;
                    break;
                }
            }
        }
        if !found_in_vendor {
            for sd in subdirs.into_iter().take(6) {
                let sdir = format!("{}/{}", vdir, sd);
                let Ok(sfiles) = fs::list_dir(&sdir) else {
                    continue;
                };
                for sf in sfiles {
                    if sf.kind != VfsNodeKind::File {
                        continue;
                    }
                    if sf.name.len() > 4 && sf.name[sf.name.len() - 4..].eq_ignore_ascii_case(".efi")
                    {
                        let full = format!("{}/{}", sdir, sf.name);
                        if probe_vfs_pe32(&full) == Some(true) {
                            let efi_path = format!("\\EFI\\{}\\{}\\{}", vname, sd, sf.name);
                            push_unique_entry(
                                entries,
                                DetectedOsEntry {
                                    name: String::from(vname),
                                    kind: infer_os_kind(vname, &sf.name),
                                    source: OsDiscoverySource::UefiAuto,
                                    boot_path: efi_path,
                                    partition: String::from(part_tag),
                                    uefi_bootable: true,
                                    pe_verified: true,
                                },
                            );
                            found_in_vendor = true;
                            break;
                        }
                    }
                }
                if found_in_vendor {
                    break;
                }
            }
        }
    }
}

fn scan_unmounted_fat_esp(
    vol: &FatMountedVolume,
    part_tag: &str,
    entries: &mut Vec<DetectedOsEntry>,
    esp_count: &mut usize,
) {
    let Ok(efi_dirs) = vol.list_dir("EFI") else {
        return;
    };
    *esp_count += 1;

    let mut matched_vendors: Vec<String> = Vec::new();
    for kl in KNOWN_UEFI_LOADERS {
        if matched_vendors
            .iter()
            .any(|v| v.eq_ignore_ascii_case(kl.vendor))
        {
            continue;
        }
        if let Ok(bytes) = vol.read_file(kl.rel_path) {
            if is_valid_pe32_plus(&bytes) {
                push_unique_entry(
                    entries,
                    DetectedOsEntry {
                        name: String::from(kl.name),
                        kind: kl.kind,
                        source: OsDiscoverySource::UefiAuto,
                        boot_path: String::from(kl.efi_path),
                        partition: String::from(part_tag),
                        uefi_bootable: true,
                        pe_verified: true,
                    },
                );
                matched_vendors.push(String::from(kl.vendor));
            }
        }
    }

    for dent in efi_dirs {
        if dent.kind != VfsNodeKind::Directory {
            continue;
        }
        let vname = dent.name.as_str();
        if vname.is_empty()
            || vname == "."
            || vname == ".."
            || vname.eq_ignore_ascii_case("BOOT")
            || vname.eq_ignore_ascii_case("ARTAN")
            || matched_vendors.iter().any(|v| v.eq_ignore_ascii_case(vname))
        {
            continue;
        }
        let vrel = format!("EFI/{}", vname);
        let Ok(children) = vol.list_dir(&vrel) else {
            continue;
        };
        let mut found = false;
        let mut subdirs: Vec<String> = Vec::new();
        for ch in children {
            if ch.kind == VfsNodeKind::Directory {
                if ch.name != "." && ch.name != ".." {
                    subdirs.push(ch.name);
                }
                continue;
            }
            if ch.name.len() > 4 && ch.name[ch.name.len() - 4..].eq_ignore_ascii_case(".efi") {
                let rel = format!("{}/{}", vrel, ch.name);
                if let Ok(bytes) = vol.read_file(&rel) {
                    if is_valid_pe32_plus(&bytes) {
                        push_unique_entry(
                            entries,
                            DetectedOsEntry {
                                name: String::from(vname),
                                kind: infer_os_kind(vname, &ch.name),
                                source: OsDiscoverySource::UefiAuto,
                                boot_path: format!("\\EFI\\{}\\{}", vname, ch.name),
                                partition: String::from(part_tag),
                                uefi_bootable: true,
                                pe_verified: true,
                            },
                        );
                        found = true;
                        break;
                    }
                }
            }
        }
        if !found {
            for sd in subdirs.into_iter().take(6) {
                let srel = format!("{}/{}", vrel, sd);
                let Ok(sfiles) = vol.list_dir(&srel) else {
                    continue;
                };
                for sf in sfiles {
                    if sf.kind != VfsNodeKind::File {
                        continue;
                    }
                    if sf.name.len() > 4 && sf.name[sf.name.len() - 4..].eq_ignore_ascii_case(".efi")
                    {
                        let rel = format!("{}/{}", srel, sf.name);
                        if let Ok(bytes) = vol.read_file(&rel) {
                            if is_valid_pe32_plus(&bytes) {
                                push_unique_entry(
                                    entries,
                                    DetectedOsEntry {
                                        name: String::from(vname),
                                        kind: infer_os_kind(vname, &sf.name),
                                        source: OsDiscoverySource::UefiAuto,
                                        boot_path: format!("\\EFI\\{}\\{}\\{}", vname, sd, sf.name),
                                        partition: String::from(part_tag),
                                        uefi_bootable: true,
                                        pe_verified: true,
                                    },
                                );
                                found = true;
                                break;
                            }
                        }
                    }
                }
                if found {
                    break;
                }
            }
        }
    }
}

fn record_linux_root(
    pretty: Option<String>,
    root_path_hint: String,
    part_tag: &str,
    entries: &mut Vec<DetectedOsEntry>,
) {
    let label = pretty.unwrap_or_else(|| String::from("Linux OS"));
    // If a generic GRUB / systemd-boot UEFI entry exists, enrich its name with the discovered distro!
    let mut enriched = false;
    for e in entries.iter_mut().skip(1) {
        if e.kind == DetectedOsKind::Linux
            && e.uefi_bootable
            && (e.name.eq_ignore_ascii_case("GRUB Bootloader")
                || e.name.eq_ignore_ascii_case("Linux (systemd-boot)"))
        {
            e.name = format!("{} ({})", label, e.name);
            enriched = true;
            break;
        }
    }
    let has_any_linux_uefi = entries
        .iter()
        .skip(1)
        .any(|e| e.kind == DetectedOsKind::Linux && e.uefi_bootable);
    if !enriched && !has_any_linux_uefi {
        push_unique_entry(
            entries,
            DetectedOsEntry {
                name: label,
                kind: DetectedOsKind::Linux,
                source: OsDiscoverySource::RootPartition,
                boot_path: root_path_hint,
                partition: String::from(part_tag),
                uefi_bootable: false,
                pe_verified: false,
            },
        );
    }
}

fn record_windows_root(
    is_uefi_layout: bool,
    root_path_hint: String,
    part_tag: &str,
    entries: &mut Vec<DetectedOsEntry>,
) {
    let has_win_uefi = entries
        .iter()
        .skip(1)
        .any(|e| e.kind == DetectedOsKind::Windows && e.uefi_bootable);
    if !has_win_uefi {
        let name = if is_uefi_layout {
            String::from("Microsoft Windows (NTFS Root)")
        } else {
            String::from("Microsoft Windows (Legacy/NTFS)")
        };
        push_unique_entry(
            entries,
            DetectedOsEntry {
                name,
                kind: DetectedOsKind::Windows,
                source: OsDiscoverySource::RootPartition,
                boot_path: root_path_hint,
                partition: String::from(part_tag),
                uefi_bootable: false,
                pe_verified: false,
            },
        );
    }
}

fn verify_efi_on_mounted_esps(efi_path: &str) -> (bool, Option<String>) {
    let rel = efi_path.trim().replace('\\', "/");
    let rel_clean = rel.trim_start_matches('/');
    if rel_clean.is_empty() {
        return (false, None);
    }
    for m in fs::list_mounts() {
        if !matches!(m.fs_kind, FsKind::Fat12 | FsKind::Fat16 | FsKind::Fat32) {
            continue;
        }
        if !m.mount_point.starts_with("/Volumes/") {
            continue;
        }
        let full = format!("{}/{}", m.mount_point.trim_end_matches('/'), rel_clean);
        if probe_vfs_pe32(&full) == Some(true) {
            return (true, Some(format!("{} ({})", m.source, m.label)));
        }
    }
    (false, None)
}

fn load_manual_entries_from_cfg() -> Vec<DetectedOsEntry> {
    let mut out = Vec::new();
    let Ok(bytes) = fs::read_file(PATH.CFG.OS_ENTRIES) else {
        return out;
    };
    let Ok(txt) = core::str::from_utf8(&bytes) else {
        return out;
    };
    for raw_line in txt.lines() {
        let line = raw_line.trim();
        let Some(rest) = line.strip_prefix("entry=") else {
            continue;
        };
        let mut parts = rest.split('|');
        let kind_s = parts.next().unwrap_or("other").trim();
        let mode_s = parts.next().unwrap_or("auto").trim();
        if !mode_s.eq_ignore_ascii_case("manual") {
            continue;
        }
        let name_s = parts.next().unwrap_or("").trim();
        let path_s = parts.next().unwrap_or("").trim();
        let part_s = parts.next().unwrap_or("manual").trim();
        if name_s.is_empty() || path_s.is_empty() {
            continue;
        }
        let is_efi = path_s.to_ascii_lowercase().ends_with(".efi");
        let (verified, found_part) = if is_efi {
            verify_efi_on_mounted_esps(path_s)
        } else {
            (false, None)
        };
        out.push(DetectedOsEntry {
            name: String::from(name_s),
            kind: DetectedOsKind::from_str(kind_s),
            source: OsDiscoverySource::Manual,
            boot_path: String::from(path_s),
            partition: found_part.unwrap_or_else(|| String::from(part_s)),
            uefi_bootable: is_efi,
            pe_verified: verified,
        });
    }
    out
}

fn serialize_entries_cfg(entries: &[DetectedOsEntry]) -> String {
    let mut out = String::from(
        "# Artan OS Operating System Registry (generated by os-detector)\n\
         # Format: entry=<kind>|<source_mode>|<name>|<efi_or_root_path>|<partition_hint>\n",
    );
    for e in entries.iter().skip(1) {
        if !e.uefi_bootable && e.source != OsDiscoverySource::Manual {
            continue;
        }
        let clean_name = e.name.replace('|', " ").replace('\n', " ");
        let clean_path = e.boot_path.replace('|', "").replace('\n', "");
        let clean_part = e.partition.replace('|', " ").replace('\n', " ");
        out.push_str(&format!(
            "entry={}|{}|{}|{}|{}\n",
            e.kind.as_str(),
            e.source.cfg_tag(),
            clean_name,
            clean_path,
            clean_part
        ));
    }
    out
}

/// Runs a full live scan across all mounted volumes, unmounted physical partitions,
/// EFI System Partitions, OS root filesystems, and saved manual entries.
pub fn scan_all() -> OsScanReport {
    let mounts = fs::list_mounts();
    let active_root_src = mounts
        .iter()
        .find(|m| m.mount_point == "/")
        .map(|m| m.source.clone())
        .unwrap_or_else(|| String::from("root"));

    let active_esp_mount = find_active_esp_mount();

    let mut entries: Vec<DetectedOsEntry> = Vec::new();
    entries.push(DetectedOsEntry {
        name: String::from("Artan OS 1.0.0"),
        kind: DetectedOsKind::Artan,
        source: OsDiscoverySource::ActiveArtan,
        boot_path: String::from("\\Boot\\kernel.elf"),
        partition: active_root_src.clone(),
        uefi_bootable: true,
        pe_verified: true,
    });

    let mut partitions_scanned = 0usize;
    let mut esp_partitions_scanned = 0usize;
    let mut mounted_sources: Vec<String> = Vec::new();

    // Pass 1: Scan all mounted `/Volumes/*` FAT ESPs first so UEFI loaders take priority.
    for m in &mounts {
        if m.mount_point == "/" || m.mount_point == "/Data/Temp" {
            continue;
        }
        mounted_sources.push(m.source.clone());
        partitions_scanned += 1;
        if matches!(m.fs_kind, FsKind::Fat12 | FsKind::Fat16 | FsKind::Fat32) {
            let part_tag = format!("{} ({})", m.source, m.label);
            scan_mounted_fat_esp(
                &m.mount_point,
                &part_tag,
                &mut entries,
                &mut esp_partitions_scanned,
            );
        }
    }

    // Pass 2: Scan mounted NTFS / ext4 / secondary AFS volumes for OS root fingerprints.
    for m in &mounts {
        if m.mount_point == "/" || m.mount_point == "/Data/Temp" {
            continue;
        }
        let base = m.mount_point.trim_end_matches('/');
        let part_tag = format!("{} ({})", m.source, m.label);
        match m.fs_kind {
            FsKind::Ntfs => {
                let winload = format!("{}/Windows/System32/winload.efi", base);
                let ntos = format!("{}/Windows/System32/ntoskrnl.exe", base);
                let bootmgr = format!("{}/bootmgr", base);
                if fs::stat(&winload, true).is_ok() {
                    record_windows_root(true, winload, &part_tag, &mut entries);
                } else if fs::stat(&ntos, true).is_ok() || fs::stat(&bootmgr, true).is_ok() {
                    record_windows_root(false, bootmgr, &part_tag, &mut entries);
                }
            }
            FsKind::Ext4 => {
                let etc_rel = format!("{}/etc/os-release", base);
                let usr_rel = format!("{}/usr/lib/os-release", base);
                let grub_cfg = format!("{}/boot/grub/grub.cfg", base);
                if let Ok(bytes) = fs::read_file(&etc_rel).or_else(|_| fs::read_file(&usr_rel)) {
                    let pretty = parse_os_release_pretty_name(&bytes);
                    record_linux_root(pretty, etc_rel, &part_tag, &mut entries);
                } else if fs::stat(&grub_cfg, true).is_ok() {
                    record_linux_root(None, grub_cfg, &part_tag, &mut entries);
                }
            }
            FsKind::Afs => {
                let kpath = format!("{}/Boot/kernel.elf", base);
                let ipath = format!("{}/Data/System/installed.cfg", base);
                if fs::stat(&kpath, true).is_ok() || fs::stat(&ipath, true).is_ok() {
                    push_unique_entry(
                        &mut entries,
                        DetectedOsEntry {
                            name: format!("Artan OS ({})", m.label),
                            kind: DetectedOsKind::Artan,
                            source: OsDiscoverySource::RootPartition,
                            boot_path: kpath,
                            partition: part_tag,
                            uefi_bootable: false,
                            pe_verified: false,
                        },
                    );
                }
            }
            _ => {}
        }
    }

    // Pass 3: Probe any unmounted physical GPT/MBR partitions not already covered by `/Volumes/*` or `/`.
    let phys_parts = block::scan_all_partitions();
    for p in phys_parts {
        if p.fs_kind == DetectedFs::Unknown {
            continue;
        }
        let src_key = format!("{}p{}@{}", p.disk.short_name(), p.part_index, p.start_lba);
        if active_root_src.contains(&src_key)
            || mounted_sources
                .iter()
                .any(|s| s.eq_ignore_ascii_case(&src_key))
        {
            continue;
        }
        partitions_scanned += 1;
        let part_tag = format!("{} ({})", src_key, p.label_hint);
        let dev = BlockDevice::from_partition(p.disk, p.start_lba, p.sector_count);
        match p.fs_kind {
            DetectedFs::Fat12 | DetectedFs::Fat16 | DetectedFs::Fat32 => {
                if let Ok(vol) = FatMountedVolume::mount(dev) {
                    scan_unmounted_fat_esp(&vol, &part_tag, &mut entries, &mut esp_partitions_scanned);
                }
            }
            DetectedFs::Ntfs => {
                if let Ok(vol) = NtfsVolume::mount(dev) {
                    if vol.read_file("Windows/System32/winload.efi").is_ok() {
                        record_windows_root(
                            true,
                            String::from("Windows/System32/winload.efi"),
                            &part_tag,
                            &mut entries,
                        );
                    } else if vol.read_file("bootmgr").is_ok() {
                        record_windows_root(false, String::from("bootmgr"), &part_tag, &mut entries);
                    }
                }
            }
            DetectedFs::Ext4 => {
                if let Ok(vol) = Ext4Volume::mount(dev) {
                    if let Ok(bytes) = vol
                        .read_file("etc/os-release")
                        .or_else(|_| vol.read_file("usr/lib/os-release"))
                    {
                        let pretty = parse_os_release_pretty_name(&bytes);
                        record_linux_root(
                            pretty,
                            String::from("/etc/os-release"),
                            &part_tag,
                            &mut entries,
                        );
                    } else if vol.read_file("boot/grub/grub.cfg").is_ok() {
                        record_linux_root(
                            None,
                            String::from("/boot/grub/grub.cfg"),
                            &part_tag,
                            &mut entries,
                        );
                    }
                }
            }
            DetectedFs::Afs => {
                if let Ok(vol) = AfsVolume::mount(dev) {
                    if vol.read_file("Boot/kernel.elf").is_ok()
                        || vol.read_file("Data/System/installed.cfg").is_ok()
                    {
                        push_unique_entry(
                            &mut entries,
                            DetectedOsEntry {
                                name: format!("Artan OS ({})", p.label_hint),
                                kind: DetectedOsKind::Artan,
                                source: OsDiscoverySource::RootPartition,
                                boot_path: String::from("/Boot/kernel.elf"),
                                partition: part_tag,
                                uefi_bootable: false,
                                pe_verified: false,
                            },
                        );
                    }
                }
            }
            DetectedFs::Unknown => {}
        }
    }

    // Pass 4: Merge manually registered entries from `/Data/System/os_entries.cfg`.
    for manual in load_manual_entries_from_cfg() {
        push_unique_entry(&mut entries, manual);
    }

    let report = OsScanReport {
        entries,
        partitions_scanned,
        esp_partitions_scanned,
        last_scan_ms: timer::ticks().saturating_mul(10),
        active_esp_mount,
    };

    crate::ui::live_welcome::set_detected_other_os_count(report.uefi_external_count() as u32);

    serial_println!(
        "[OS-DETECTOR] Scanned {} partition(s) ({} ESP) -> {} total OS entry/entries ({} external, {} UEFI-bootable).",
        report.partitions_scanned,
        report.esp_partitions_scanned,
        report.entries.len(),
        report.external_count(),
        report.uefi_external_count()
    );

    if security::can_write_system() {
        let serialized = serialize_entries_cfg(&report.entries);
        let _ = fs::write_file(PATH.CFG.OS_ENTRIES, serialized.as_bytes());
    }

    *OS_DETECTOR_CACHE.lock() = Some(report.clone());
    report
}

/// Returns the cached scan report, or triggers an initial [`scan_all`] if not yet scanned.
pub fn cached_or_scan() -> OsScanReport {
    if let Some(rep) = OS_DETECTOR_CACHE.lock().clone() {
        return rep;
    }
    scan_all()
}

/// Manually registers a custom UEFI operating system entry (admin required).
pub fn add_manual_entry(
    raw_name: &str,
    raw_path: &str,
    kind_str: &str,
) -> Result<DetectedOsEntry, &'static str> {
    if !security::is_admin_active() {
        return Err("Permission denied: administrator privileges required (use 'sudo os-detector add ...')");
    }
    let name = raw_name.trim();
    if name.is_empty() || name.contains('|') || name.contains('\n') || name.contains('\r') {
        return Err("Invalid OS name (must be non-empty and must not contain '|' or newlines)");
    }
    let normalized = raw_path.trim().replace('/', "\\");
    if normalized.is_empty() || normalized.contains('|') || normalized.contains('\n') {
        return Err("Invalid EFI loader path");
    }
    let boot_path = if normalized.starts_with('\\') {
        normalized
    } else {
        format!("\\{}", normalized)
    };
    if !boot_path.to_ascii_lowercase().ends_with(".efi") {
        return Err("UEFI loader path must end with '.efi' (e.g. \\EFI\\custom\\grubx64.efi)");
    }

    let kind = if kind_str.trim().is_empty() {
        infer_os_kind(name, &boot_path)
    } else {
        DetectedOsKind::from_str(kind_str)
    };
    let (verified, found_part) = verify_efi_on_mounted_esps(&boot_path);

    let mut report = cached_or_scan();
    if report
        .entries
        .iter()
        .any(|e| e.boot_path.eq_ignore_ascii_case(&boot_path))
    {
        return Err("An OS entry with this EFI path already exists");
    }

    let entry = DetectedOsEntry {
        name: String::from(name),
        kind,
        source: OsDiscoverySource::Manual,
        boot_path,
        partition: found_part.unwrap_or_else(|| String::from("manual")),
        uefi_bootable: true,
        pe_verified: verified,
    };
    report.entries.push(entry.clone());

    let serialized = serialize_entries_cfg(&report.entries);
    security::with_system_write(|| fs::write_file(PATH.CFG.OS_ENTRIES, serialized.as_bytes()))?;
    let _ = fs::sync();

    crate::ui::live_welcome::set_detected_other_os_count(report.uefi_external_count() as u32);
    *OS_DETECTOR_CACHE.lock() = Some(report);
    Ok(entry)
}

/// Removes a manually registered OS entry by 1-based index or path/name (admin required).
pub fn remove_manual_entry(selector: &str) -> Result<String, &'static str> {
    if !security::is_admin_active() {
        return Err("Permission denied: administrator privileges required (use 'sudo os-detector remove ...')");
    }
    let sel = selector.trim();
    if sel.is_empty() {
        return Err("Usage: os-detector remove <index | efi_path | name>");
    }
    if sel == "0" {
        return Err("Cannot remove default Artan OS entry (#0)");
    }

    let mut report = cached_or_scan();
    let idx_to_remove: Option<usize> = if let Ok(num) = sel.parse::<usize>() {
        if num > 0 && num < report.entries.len() {
            if report.entries[num].source != OsDiscoverySource::Manual {
                return Err("Entry is auto-detected from disk; only manual entries can be removed");
            }
            Some(num)
        } else {
            None
        }
    } else {
        let sel_norm = sel.replace('/', "\\");
        report.entries.iter().enumerate().skip(1).find_map(|(i, e)| {
            if e.source == OsDiscoverySource::Manual
                && (e.boot_path.eq_ignore_ascii_case(&sel_norm)
                    || e.name.eq_ignore_ascii_case(sel))
            {
                Some(i)
            } else {
                None
            }
        })
    };

    let Some(idx) = idx_to_remove else {
        return Err("No matching manual OS entry found");
    };
    let removed = report.entries.remove(idx);

    let serialized = serialize_entries_cfg(&report.entries);
    security::with_system_write(|| fs::write_file(PATH.CFG.OS_ENTRIES, serialized.as_bytes()))?;
    let _ = fs::sync();

    crate::ui::live_welcome::set_detected_other_os_count(report.uefi_external_count() as u32);
    *OS_DETECTOR_CACHE.lock() = Some(report);
    Ok(format!("{} ({})", removed.name, removed.boot_path))
}

/// Re-scans all storage and writes `\Boot\os_entries.cfg` to both `/Data/System/os_entries.cfg`
/// and the active UEFI EFI System Partition so `artan-boot` picks up the entries on next reboot.
pub fn sync_to_esp() -> Result<String, &'static str> {
    if !security::is_admin_active() {
        return Err("Permission denied: administrator privileges required (use 'sudo os-detector sync')");
    }
    let report = scan_all();
    let serialized = serialize_entries_cfg(&report.entries);
    security::with_system_write(|| fs::write_file(PATH.CFG.OS_ENTRIES, serialized.as_bytes()))?;

    let uefi_cnt = report.uefi_external_count();
    if let Some(ref esp) = report.active_esp_mount {
        let esp_cfg = format!("{}/Boot/os_entries.cfg", esp.trim_end_matches('/'));
        fs::write_file(&esp_cfg, serialized.as_bytes())?;
        let _ = fs::sync();
        Ok(format!(
            "Synced {} UEFI external OS entry/entries -> {} and {}",
            uefi_cnt,
            esp_cfg,
            PATH.CFG.OS_ENTRIES
        ))
    } else {
        let _ = fs::sync();
        Ok(format!(
            "Saved {} entry/entries to {} (no writable UEFI ESP mounted under /Volumes).",
            uefi_cnt,
            PATH.CFG.OS_ENTRIES
        ))
    }
}

/// Reads `\Boot\boot.cfg` from the active UEFI EFI System Partition.
pub fn read_boot_cfg() -> BootCfgSnapshot {
    let esp = find_active_esp_mount();
    let Some(ref esp_mount) = esp else {
        return BootCfgSnapshot::defaults(None);
    };
    let cfg_path = format!("{}/Boot/boot.cfg", esp_mount.trim_end_matches('/'));
    let mut snap = BootCfgSnapshot::defaults(Some(cfg_path.clone()));
    let Ok(bytes) = fs::read_file(&cfg_path) else {
        return snap;
    };
    let Ok(txt) = core::str::from_utf8(&bytes) else {
        return snap;
    };
    for raw in txt.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.eq_ignore_ascii_case("boot_menu") {
            snap.menu_mode = val.to_ascii_lowercase();
        } else if key.eq_ignore_ascii_case("boot_timeout") {
            if let Ok(t) = val.parse::<u32>() {
                snap.timeout_secs = t.min(60);
            }
        } else if key.eq_ignore_ascii_case("boot_lang") {
            snap.lang = val.to_ascii_lowercase();
        } else if key.eq_ignore_ascii_case("boot_default") {
            if let Ok(d) = val.parse::<usize>() {
                snap.default_index = d.min(11);
            }
        }
    }
    snap
}

/// Updates `boot_menu`, `boot_timeout`, `boot_lang`, and/or `boot_default` in `<ESP>/Boot/boot.cfg`.
pub fn update_boot_cfg(
    menu_mode: Option<&str>,
    timeout: Option<u32>,
    lang: Option<&str>,
    default_idx: Option<usize>,
) -> Result<BootCfgSnapshot, &'static str> {
    if !security::is_admin_active() {
        return Err("Permission denied: administrator privileges required (use 'sudo os-detector config ...')");
    }
    let Some(esp_mount) = find_active_esp_mount() else {
        return Err("No writable UEFI EFI System Partition mounted under /Volumes");
    };
    let cfg_path = format!("{}/Boot/boot.cfg", esp_mount.trim_end_matches('/'));
    let mut snap = read_boot_cfg();

    if let Some(m) = menu_mode {
        let low = m.trim().to_ascii_lowercase();
        if !matches!(low.as_str(), "auto" | "always" | "never") {
            return Err("boot_menu must be 'auto', 'always', or 'never'");
        }
        snap.menu_mode = low;
    }
    if let Some(t) = timeout {
        snap.timeout_secs = t.min(60);
    }
    if let Some(l) = lang {
        let low = l.trim().to_ascii_lowercase();
        if low == "tr" || low == "tr-tr" {
            snap.lang = String::from("tr");
        } else if low == "en" || low == "en-us" {
            snap.lang = String::from("en");
        } else {
            return Err("boot_lang must be 'tr' or 'en'");
        }
    }
    if let Some(d) = default_idx {
        snap.default_index = d.min(11);
    }

    // Preserve any unrelated lines (e.g. `resolution=...` or comments) already in boot.cfg.
    let mut preserved: Vec<String> = Vec::new();
    if let Ok(bytes) = fs::read_file(&cfg_path) {
        if let Ok(txt) = core::str::from_utf8(&bytes) {
            for raw in txt.lines() {
                let t = raw.trim();
                if let Some((k, _)) = t.split_once('=') {
                    let key = k.trim();
                    if key.eq_ignore_ascii_case("boot_menu")
                        || key.eq_ignore_ascii_case("boot_timeout")
                        || key.eq_ignore_ascii_case("boot_lang")
                        || key.eq_ignore_ascii_case("boot_default")
                    {
                        continue;
                    }
                }
                preserved.push(String::from(raw));
            }
        }
    }

    let mut out = String::new();
    for line in preserved {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str(&format!("boot_menu={}\n", snap.menu_mode));
    out.push_str(&format!("boot_timeout={}\n", snap.timeout_secs));
    out.push_str(&format!("boot_lang={}\n", snap.lang));
    out.push_str(&format!("boot_default={}\n", snap.default_index));

    fs::write_file(&cfg_path, out.as_bytes())?;
    let _ = fs::sync();
    Ok(snap)
}
