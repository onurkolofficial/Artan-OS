//! # Artan OS Unified Virtual File System (`kernel/src/fs/mod.rs`)
//!
//! Exposes Artan OS's native root directory hierarchy directly at `/`:
//! - `/Boot`             — Kernel ELF & boot configuration (read-only protected).
//! - `/Artan`            — Persistent user homes (`/Artan/Users`) & apps (`/Artan/Apps`).
//! - `/Data`             — Persistent OS/user data (`/Data/Artan`, `/Data/System`) +
//!                         ephemeral RAM scratchpad (`/Data/Temp`).
//! - `/System`           — Core OS resources (`/System/Apps`, `/System/Drivers`,
//!                         `/System/Fonts`, `/System/Languages`, persistent `/System/Logs`,
//!                         and `/System/ui/{Themes,Cursors,Images,Wallpapers}`).
//!
//! Routes persistent writes directly to the **AHCI SATA FAT16/FAT32** disk and
//! ephemeral `/Data/Temp` writes to the **in-memory `RamFS`**, with zero Linux-style
//! `/disk` or `/ram` mount prefixes.

pub mod fat;
pub mod ramfs;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::drivers::{ahci, rtc};
use crate::serial_println;

/// Monotonic generation counter bumped whenever any file/folder inside `/Artan/Users/.../Desktop` changes.
/// Lets `DesktopSurface` stay live-synced with File Manager & Terminal in O(1) with zero polling disk I/O!
static DESKTOP_DIR_GEN: AtomicU64 = AtomicU64::new(1);

/// Returns the current Desktop folder mutation generation (`Phase 17E`).
#[inline]
pub fn desktop_dir_generation() -> u64 {
    DESKTOP_DIR_GEN.load(Ordering::Acquire)
}

#[inline]
fn maybe_bump_desktop_gen(rel: &str) {
    // Match `Artan/Users/<user>/Desktop` or `Artan/Users/<user>/Desktop/...` (case-insensitive).
    if has_path_prefix(rel, "Artan/Users") {
        let mut parts = rel.split('/');
        let _ = parts.next(); // Artan
        let _ = parts.next(); // Users
        let _ = parts.next(); // <username>
        if let Some(sub) = parts.next() {
            if sub.eq_ignore_ascii_case("Desktop") {
                DESKTOP_DIR_GEN.fetch_add(1, Ordering::AcqRel);
            }
        }
    }
}

/// Node classification inside VFS directory listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VfsNodeKind {
    File,
    Directory,
}

/// Directory listing entry returned by `fs::list_dir`.
#[derive(Debug, Clone)]
pub struct VfsDirEntry {
    pub name: String,
    pub kind: VfsNodeKind,
    pub size: usize,
}

/// Summary of VFS & filesystem initialization.
#[derive(Debug, Clone)]
pub struct FsInitReport {
    pub fat_mounted: bool,
    pub fat_writable: bool,
    pub fat_label: String,
    pub fat_kind_str: &'static str,
    pub selftest_passed: bool,
}

/// Normalizes an absolute or cleaned VFS path into a slash-trimmed relative key (`"/System/ui/"` -> `"System/ui"`).
fn trim_root(path: &str) -> &str {
    path.trim().trim_matches('/')
}

/// Helper checking whether `rel_path` equals `prefix` or resides inside `prefix/...` (ASCII case-insensitive).
fn has_path_prefix(rel_path: &str, prefix: &str) -> bool {
    let p = trim_root(rel_path);
    if p.eq_ignore_ascii_case(prefix) {
        return true;
    }
    p.len() > prefix.len()
        && p[..prefix.len()].eq_ignore_ascii_case(prefix)
        && p.as_bytes()[prefix.len()] == b'/'
}

/// Returns `true` if `rel_path` targets the ephemeral RAM-backed `/Data/Temp` workspace.
fn is_ephemeral_temp(rel_path: &str) -> bool {
    has_path_prefix(rel_path, "Data/Temp")
}

/// Returns `true` if `rel_path` targets a read-only system asset/boot tree OR requires Admin privileges.
fn is_write_protected(rel_path: &str) -> bool {
    const PROTECTED_PREFIXES: &[&str] = &[
        "Boot",
        "System/Apps",
        "System/Drivers",
        "System/Fonts",
        "System/Languages",
        "System/ui/Cursors",
        "System/ui/Images",
        "System/ui/Wallpapers",
    ];
    if PROTECTED_PREFIXES
        .iter()
        .any(|prefix| has_path_prefix(rel_path, prefix))
    {
        return true;
    }
    if (has_path_prefix(rel_path, "Data/System") || has_path_prefix(rel_path, "System/ui/Themes"))
        && !crate::security::can_write_system()
    {
        return true;
    }
    false
}

/// Returns `true` if `rel_path` is one of the core root skeleton directories that must not be deleted.
fn is_core_skeleton_dir(rel_path: &str) -> bool {
    const SKELETON: &[&str] = &[
        "Boot",
        "Artan",
        "Artan/Users",
        "Artan/Apps",
        "Data",
        "Data/Apps",
        "Data/Logs",
        "Data/Logs/System",
        "Data/System",
        "Data/Temp",
        "System",
        "System/ui",
        "System/ui/Themes",
        "System/ui/Icons",
        "System/ui/Cursors",
        "System/ui/Images",
        "System/ui/Wallpapers",
        "System/Apps",
        "System/Drivers",
        "System/Fonts",
        "System/Languages",
        "System/Logs",
    ];
    let p = trim_root(rel_path);
    p.is_empty() || SKELETON.iter().any(|d| p.eq_ignore_ascii_case(d))
}

/// Initializes the unified Artan OS root hierarchy (`/`), mounts AHCI FAT, persists `/System/Logs/boot.log`, and runs self-tests.
pub fn init() -> FsInitReport {
    ramfs::init();

    // Try the primary selected block backend first, then automatically probe secondary physical
    // backends (`AHCI -> NVMe -> ATA/IDE`) and finally fall back to Live ISO RAM Disk if attached
    // physical disks are blank/unformatted (e.g., fresh VirtualBox VDI alongside Live ISO).
    let mount_res = match fat::init() {
        Ok(info) => Ok(info),
        Err(first_err) => {
            let initial = ahci::active_root_backend();
            let candidates = [
                (ahci::RootBackend::Ahci, ahci::has_physical_ahci()),
                (ahci::RootBackend::Nvme, crate::drivers::nvme::disk_info().is_some()),
                (ahci::RootBackend::AtaIde, crate::drivers::ata_ide::disk_info().is_some()),
            ];
            let mut found = Err(first_err);
            for (cand, avail) in candidates {
                if !avail || cand == initial {
                    continue;
                }
                serial_println!(
                    "[VFS] Primary backend '{}' had no FAT volume ({}); probing '{}'.",
                    initial.label(),
                    first_err,
                    cand.label()
                );
                ahci::select_root_backend(cand);
                if let Ok(info) = fat::init() {
                    crate::drivers::storage::init();
                    found = Ok(info);
                    break;
                }
            }
            if found.is_err() && ahci::has_live_ram_disk() && !ahci::is_live_ram_disk() {
                serial_println!(
                    "[VFS] No physical disk contains a FAT volume ({}); switching to Live ISO RAM Disk.",
                    first_err
                );
                let _ = ahci::activate_live_ram_disk();
                crate::drivers::storage::init();
                found = fat::init();
            }
            found
        }
    };

    let (fat_mounted, fat_label, fat_kind_str) = match mount_res {
        Ok(info) => {
            let kind_str = match info.fat_type {
                fat::FatType::Fat12 => "FAT12",
                fat::FatType::Fat16 => "FAT16",
                fat::FatType::Fat32 { .. } => "FAT32",
            };
            let free_mib = ((info.free_clusters as u64) * (info.bytes_per_cluster as u64))
                / (1024 * 1024);
            let backing = ahci::active_backend_label();
            serial_println!(
                "[VFS] Root '/' backed by {} {} '{}' (LBA={}, cluster={}B, free={}MiB).",
                backing,
                kind_str,
                info.volume_label,
                info.partition_lba,
                info.bytes_per_cluster,
                free_mib
            );
            (true, info.volume_label, kind_str)
        }
        Err(err) => {
            serial_println!("[VFS] Warning: Root FAT filesystem unavailable ({})", err);
            (false, String::from("NONE"), "RamOnly")
        }
    };

    let fat_writable = fat::is_writable_mounted();

    // Restore persisted timezone configuration (`/Data/System/clock.cfg`) if present on disk.
    if let Ok(cfg_bytes) = read_file("/Data/System/clock.cfg") {
        if let Ok(cfg_txt) = core::str::from_utf8(&cfg_bytes) {
            for line in cfg_txt.lines() {
                if let Some(val) = line.strip_prefix("tz_offset_mins=") {
                    if let Ok(mins) = val.trim().parse::<i16>() {
                        rtc::set_timezone_offset_mins(mins);
                    }
                }
            }
        }
    }

    // Persist live boot diagnostics (stamped with real CMOS/RTC local timestamp) into `/System/Logs/boot.log`.
    let now = rtc::now_local();
    let disk_desc = ahci::disk_info()
        .map(|d| format!("{} ({} MiB)", d.model, (d.total_sectors * 512) / (1024 * 1024)))
        .unwrap_or_else(|| String::from("None"));
    let boot_log = format!(
        "Artan OS Kernel Boot Log\nBoot Time   : {:04}-{:02}-{:02} {:02}:{:02}:{:02} (UTC{:+03}:{:02})\nRoot Layout : /Boot, /Artan, /Data, /System\nSATA Device : {}\nFAT Volume  : {} ({}, writable={})\nStatus      : OK\n",
        now.year,
        now.month,
        now.day,
        now.hour,
        now.minute,
        now.second,
        now.tz_offset_mins / 60,
        now.tz_offset_mins.abs() % 60,
        disk_desc,
        fat_label,
        fat_kind_str,
        fat_writable
    );
    let _ = write_file("/System/Logs/boot.log", boot_log.as_bytes());

    // Self-test 1: Ephemeral `/Data/Temp` RamFS R/W/Remove.
    let temp_ok = write_file("/Data/Temp/.vfs_check", b"ARTAN_TEMP_OK").is_ok()
        && read_file("/Data/Temp/.vfs_check").as_deref() == Ok(b"ARTAN_TEMP_OK".as_slice())
        && remove("/Data/Temp/.vfs_check").is_ok();

    // Self-test 2: Persistent AHCI SATA FAT read & DMA write/flush round-trip.
    let disk_ok = if fat_mounted {
        let boot_cfg_ok = read_file("/Boot/boot.cfg").map(|b| !b.is_empty()).unwrap_or(false)
            && read_file("/System/ui/Themes/artan-ui.cfg")
                .map(|b| !b.is_empty())
                .unwrap_or(false);
        let write_rt_ok = if fat_writable {
            write_file("/Data/System/.dma_write_check", b"ARTAN_PERSIST_OK").is_ok()
                && fat::read_file("Data/System/.dma_write_check").as_deref()
                    == Ok(b"ARTAN_PERSIST_OK".as_slice())
                && remove("/Data/System/.dma_write_check").is_ok()
        } else {
            true
        };
        boot_cfg_ok && write_rt_ok
    } else {
        false
    };

    let selftest_passed = temp_ok && disk_ok;
    serial_println!(
        "[VFS] Self-tests: Temp(/Data/Temp)={}, PersistentDisk(R/W)={} -> overall={}",
        temp_ok,
        disk_ok,
        selftest_passed
    );

    FsInitReport {
        fat_mounted,
        fat_writable,
        fat_label,
        fat_kind_str,
        selftest_passed,
    }
}

/// Checks whether `path` refers to a valid existing directory in either RamFS or the FAT volume.
pub fn dir_exists(path: &str) -> bool {
    let rel = trim_root(path);
    if rel.is_empty() || ramfs::dir_exists(rel) {
        return true;
    }
    fat::list_dir(rel).is_ok()
}

/// Lists merged directory entries at `path` (`"/"`, `"/System"`, `"/System/ui"`, `"/Artan/Users"`, etc.).
pub fn list_dir(path: &str) -> Result<Vec<VfsDirEntry>, &'static str> {
    let rel = trim_root(path);
    let overlay_list = ramfs::list_dir(rel);
    let disk_list = fat::list_dir(rel).ok();

    if overlay_list.is_none() && disk_list.is_none() {
        return Err("Directory not found");
    }

    let mut merged: Vec<VfsDirEntry> = Vec::new();

    // 1. Add RamFS entries first so canonical Artan directory casing (`Boot`, `Artan`, `Data`, `System`, `ui`) wins.
    if let Some(ov) = overlay_list {
        for item in ov {
            if item.name != ".keep" {
                merged.push(item);
            }
        }
    }

    // 2. Merge persistent FAT disk entries (updating file sizes if a disk file exists).
    if let Some(dk) = disk_list {
        for item in dk {
            if item.name.eq_ignore_ascii_case(".keep") {
                continue;
            }
            if rel.is_empty()
                && (item.name.eq_ignore_ascii_case("EFI")
                    || item.name.eq_ignore_ascii_case("NvVars"))
            {
                continue;
            }

            if !merged
                .iter()
                .any(|m| m.name.eq_ignore_ascii_case(&item.name))
            {
                merged.push(item);
            }
        }
    }

    Ok(merged)
}

/// Reads a file from `path` (checking `/Data/Temp` / RamFS first, then the persistent AHCI FAT disk).
pub fn read_file(path: &str) -> Result<Vec<u8>, &'static str> {
    let rel = trim_root(path);
    if rel.is_empty() {
        return Err("Cannot read root directory '/' as a file");
    }
    if let Some(bytes) = ramfs::read_file(rel) {
        return Ok(bytes);
    }
    fat::read_file(rel)
}

/// Writes `data` to `path` — persisting to the AHCI SATA FAT disk (except ephemeral `/Data/Temp`).
pub fn write_file(path: &str, data: &[u8]) -> Result<(), &'static str> {
    let rel = trim_root(path);
    if rel.is_empty() {
        return Err("Invalid file path '/'");
    }
    if is_write_protected(rel) {
        return Err("Target system directory is write-protected");
    }
    if is_ephemeral_temp(rel) || !fat::is_writable_mounted() {
        let res = ramfs::write_file(rel, data);
        if res.is_ok() {
            maybe_bump_desktop_gen(rel);
        }
        return res;
    }

    fat::write_file(rel, data)?;
    ramfs::remove_file_if_present(rel);
    maybe_bump_desktop_gen(rel);
    Ok(())
}

/// Creates a directory at `path` (persisting to AHCI SATA FAT disk unless inside `/Data/Temp`).
pub fn create_dir(path: &str) -> Result<(), &'static str> {
    let rel = trim_root(path);
    if rel.is_empty() {
        return Ok(());
    }
    if is_write_protected(rel) {
        return Err("Target system directory is write-protected");
    }
    if is_ephemeral_temp(rel) || !fat::is_writable_mounted() {
        let res = ramfs::create_dir(rel);
        if res.is_ok() {
            maybe_bump_desktop_gen(rel);
        }
        return res;
    }
    let res = fat::create_dir(rel);
    if res.is_ok() {
        maybe_bump_desktop_gen(rel);
    }
    res
}

/// Removes a file or empty directory at `path` from either `/Data/Temp` or the persistent FAT disk.
pub fn remove(path: &str) -> Result<(), &'static str> {
    let rel = trim_root(path);
    if is_core_skeleton_dir(rel) {
        return Err("Core Artan OS system directory cannot be removed");
    }
    if is_write_protected(rel) {
        return Err("Target system directory is write-protected");
    }
    if is_ephemeral_temp(rel) || !fat::is_writable_mounted() {
        let res = ramfs::remove(rel);
        if res.is_ok() {
            maybe_bump_desktop_gen(rel);
        }
        return res;
    }

    let disk_res = fat::remove(rel);
    let ram_res = ramfs::remove(rel);
    if disk_res.is_ok() || ram_res.is_ok() {
        maybe_bump_desktop_gen(rel);
        Ok(())
    } else {
        disk_res
    }
}

/// Explicitly flushes any pending SATA disk cache writes to persistent media.
pub fn sync() -> Result<(), &'static str> {
    fat::sync()
}

/// Returns the FAT last-modified `(year, month, day, hour, minute, second)` of `path` if backed by disk.
pub fn modified_timestamp(path: &str) -> Option<(u16, u8, u8, u8, u8, u8)> {
    let rel = trim_root(path);
    if rel.is_empty() || is_ephemeral_temp(rel) {
        return None;
    }
    fat::modified_timestamp(rel)
}
