//! # Artan OS Unified Multi-Filesystem Virtual File System (`kernel/src/fs/mod.rs`)
//!
//! Phase 20A Multi-Filesystem VFS supporting:
//! - **`AFS` (`afs.rs`)**: Native Artan File System (journaled WAL, CRC32 superblocks/inodes,
//!   extents + 128 B inline files/symlinks, POSIX `mode`/`uid`/`gid`, `mkfs`, `fsck`),
//! - **`FAT12 / FAT16 / FAT32` (`fat.rs` & `fat_vol.rs`)**: Full R/W + VFAT LFN + FSInfo,
//! - **`NTFS 3.x` (`ntfs.rs`)**: `$MFT` + USA fixup + `$INDEX_ROOT`/`$INDEX_ALLOCATION` +
//!   resident/non-resident `$DATA` + UTF-16LE,
//! - **`ext4` (`ext4.rs`, ext2/ext3 compatible)**: Extent tree (`0xF30A`) + legacy blocks +
//!   fast/block symlinks + POSIX permissions + safe R/W,
//! - **`RamFS` (`ramfs.rs`)**: Ephemeral `/Data/Temp` scratchpad & root overlay.
//!
//! Secondary partitions on AHCI SATA, PCIe NVMe, and Legacy ATA/IDE drives are
//! auto-discovered on boot and mounted under `/Volumes/<label>`, while loopback
//! images can be formatted and mounted dynamically at runtime.

pub mod afs;
pub mod block;
pub mod ext4;
pub mod fat;
pub mod fat_vol;
pub mod fileops;
pub mod ntfs;
pub mod ramfs;
pub mod vault;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::drivers::{ahci, rtc};
use crate::fs::afs::{AfsFsckReport, AfsVolume};
use crate::fs::block::{BlockDevice, DetectedFs, DiskKind};
use crate::fs::ext4::Ext4Volume;
use crate::fs::fat_vol::FatMountedVolume;
use crate::fs::ntfs::NtfsVolume;
use crate::serial_println;
use crate::sync::IrqSpinLock;

/// Monotonic generation counter bumped whenever any file/folder inside `/Artan/Users/.../Desktop` changes.
static DESKTOP_DIR_GEN: AtomicU64 = AtomicU64::new(1);

/// Returns the current Desktop folder mutation generation (`Phase 17E`).
#[inline]
pub fn desktop_dir_generation() -> u64 {
    DESKTOP_DIR_GEN.load(Ordering::Acquire)
}

#[inline]
fn maybe_bump_desktop_gen(rel: &str) {
    if has_path_prefix(rel, "Artan/Users") {
        let mut parts = rel.split('/');
        let _ = parts.next();
        let _ = parts.next();
        let _ = parts.next();
        if let Some(sub) = parts.next() {
            if sub.eq_ignore_ascii_case("Desktop") {
                DESKTOP_DIR_GEN.fetch_add(1, Ordering::AcqRel);
            }
        }
    }
}

/// Supported Artan OS filesystem drivers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsKind {
    Afs,
    Fat12,
    Fat16,
    Fat32,
    Ntfs,
    Ext4,
    RamFs,
}

impl FsKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Afs => "AFS",
            Self::Fat12 => "FAT12",
            Self::Fat16 => "FAT16",
            Self::Fat32 => "FAT32",
            Self::Ntfs => "NTFS",
            Self::Ext4 => "ext4",
            Self::RamFs => "RamFS",
        }
    }
}

/// Node classification inside VFS directory listings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VfsNodeKind {
    File,
    Directory,
    Symlink,
}

/// Directory listing entry returned by `fs::list_dir`.
#[derive(Debug, Clone)]
pub struct VfsDirEntry {
    pub name: String,
    pub kind: VfsNodeKind,
    pub size: usize,
}

/// Extended POSIX & filesystem metadata returned by [`stat`].
#[derive(Debug, Clone)]
pub struct VfsMetadata {
    pub kind: VfsNodeKind,
    pub size: u64,
    pub mode: u16,
    pub uid: u32,
    pub gid: u32,
    pub inode: u64,
    pub mtime_utc: i64,
    pub fs_kind: FsKind,
    pub symlink_target: Option<String>,
}

/// Read-only summary of one active entry in the VFS mount table.
#[derive(Debug, Clone)]
pub struct MountInfo {
    pub mount_point: String,
    pub label: String,
    pub source: String,
    pub fs_kind: FsKind,
    pub writable: bool,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub summary: String,
}

/// Read-only summary of the kernel-internal hidden `ARTAN_RECOVERY` AFS partition.
#[derive(Debug, Clone)]
pub struct RecoveryVolumeInfo {
    pub label: String,
    pub source: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub summary: String,
}

/// Summary of VFS & filesystem initialization.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct FsInitReport {
    pub fat_mounted: bool,
    pub fat_writable: bool,
    pub fat_label: String,
    pub fat_kind_str: &'static str,
    pub afs_selftest_passed: bool,
    pub extra_mounts: usize,
    pub selftest_passed: bool,
}

enum MountedVolume {
    Afs(AfsVolume),
    Fat(FatMountedVolume),
    Ntfs(NtfsVolume),
    Ext4(Ext4Volume),
}

impl MountedVolume {
    fn fs_kind(&self) -> FsKind {
        match self {
            Self::Afs(_) => FsKind::Afs,
            Self::Fat(v) => v.fs_kind(),
            Self::Ntfs(_) => FsKind::Ntfs,
            Self::Ext4(_) => FsKind::Ext4,
        }
    }

    fn is_writable(&self) -> bool {
        match self {
            Self::Afs(_) => true,
            Self::Fat(v) => v.is_writable(),
            Self::Ntfs(_) => false,
            Self::Ext4(v) => v.writable,
        }
    }

    fn summary_line(&self) -> String {
        match self {
            Self::Afs(v) => v.summary_line(),
            Self::Fat(v) => v.summary_line(),
            Self::Ntfs(v) => v.summary_line(),
            Self::Ext4(v) => v.summary_line(),
        }
    }

    fn capacity_bytes(&self) -> (u64, u64) {
        match self {
            Self::Afs(v) => v.capacity_bytes(),
            Self::Fat(v) => v.capacity_bytes(),
            Self::Ntfs(v) => v.capacity_bytes(),
            Self::Ext4(v) => v.capacity_bytes(),
        }
    }

    fn volume_label(&self) -> String {
        let raw = match self {
            Self::Afs(v) => v.volume_label(),
            Self::Fat(v) => v.volume_label(),
            Self::Ntfs(v) => v.volume_label(),
            Self::Ext4(v) => v.volume_label(),
        };
        let t = raw.trim();
        if t.is_empty() {
            String::from(self.fs_kind().name())
        } else {
            String::from(t)
        }
    }

    fn loopback_backing(&self) -> Option<(String, Vec<u8>)> {
        let dev = match self {
            Self::Afs(v) => &v.dev,
            Self::Fat(v) => &v.dev,
            Self::Ntfs(v) => &v.dev,
            Self::Ext4(v) => &v.dev,
        };
        if let (Some(path), Some(bytes)) = (dev.source_path.as_ref(), dev.mem_bytes()) {
            Some((path.clone(), bytes.to_vec()))
        } else {
            None
        }
    }
}

struct MountEntry {
    /// Slash-trimmed relative mount path without leading slash (e.g. `"Volumes/ARTAN_AFS"`).
    mount_rel: String,
    source: String,
    vol: MountedVolume,
}

struct RootAfsMount {
    vol: AfsVolume,
    source: String,
}

struct RecoveryAfsMount {
    vol: AfsVolume,
    source: String,
}

static ROOT_AFS: IrqSpinLock<Option<RootAfsMount>> = IrqSpinLock::new(None);
static RECOVERY_AFS: IrqSpinLock<Option<RecoveryAfsMount>> = IrqSpinLock::new(None);
static MOUNTS: IrqSpinLock<Vec<MountEntry>> = IrqSpinLock::new(Vec::new());

/// Returns `true` if `p` is the hidden `ARTAN_RECOVERY` AFS partition (mounted exclusively inside Ring 0).
#[inline]
fn is_recovery_partition(p: &block::DiscoveredPartition) -> bool {
    p.fs_kind == DetectedFs::Afs && p.label_hint.eq_ignore_ascii_case("ARTAN_RECOVERY")
}

/// Returns `true` when the active Artan OS root filesystem `/` is natively backed by `AFS`.
#[allow(dead_code)]
#[inline]
pub fn is_root_afs() -> bool {
    ROOT_AFS.lock().is_some()
}

/// Canonicalizes any VFS path into a clean relative path without leading/trailing slashes,
/// collapsing redundant `/`, `.`, and resolving `..` traversal components safely at root.
pub fn normalize_rel_path(path: &str) -> String {
    let cleaned = path.trim().replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in cleaned.split('/') {
        let s = seg.trim();
        if s.is_empty() || s == "." {
            continue;
        }
        if s == ".." {
            parts.pop();
        } else {
            parts.push(s);
        }
    }
    parts.join("/")
}

/// Normalizes an absolute or cleaned VFS path into a slash-trimmed relative key (`"/System/ui/"` -> `"System/ui"`).
fn trim_root(path: &str) -> &str {
    path.trim().trim_matches('/')
}

/// Helper checking whether `rel_path` equals `prefix` or resides inside `prefix/...` (ASCII case-insensitive,
/// immune to `..`, `.`, and `//` path-traversal tricks).
fn has_path_prefix(rel_path: &str, prefix: &str) -> bool {
    let norm = normalize_rel_path(rel_path);
    let p = norm.as_str();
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
    if crate::task::current_task_has_system_write() {
        return false;
    }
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
        "Artan/Drivers",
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
        "Volumes",
    ];
    let p = trim_root(rel_path);
    p.is_empty() || SKELETON.iter().any(|d| p.eq_ignore_ascii_case(d))
}

/// Public check for whether `path` is a protected core Artan OS skeleton directory.
pub fn is_core_skeleton(path: &str) -> bool {
    is_core_skeleton_dir(trim_root(path))
}

/// Resolves the longest-prefix active mount matching `rel`, returning `(mount_index, sub_rel_path)`.
fn match_mount_locked<'a>(mounts: &[MountEntry], rel: &'a str) -> Option<(usize, &'a str)> {
    let mut best: Option<(usize, usize, &'a str)> = None;
    for (idx, m) in mounts.iter().enumerate() {
        let mp = m.mount_rel.as_str();
        if rel.eq_ignore_ascii_case(mp) {
            if best.map(|(_, l, _)| mp.len() > l).unwrap_or(true) {
                best = Some((idx, mp.len(), ""));
            }
        } else if rel.len() > mp.len()
            && rel[..mp.len()].eq_ignore_ascii_case(mp)
            && rel.as_bytes()[mp.len()] == b'/'
        {
            if best.map(|(_, l, _)| mp.len() > l).unwrap_or(true) {
                best = Some((idx, mp.len(), &rel[mp.len() + 1..]));
            }
        }
    }
    best.map(|(idx, _, sub)| (idx, sub))
}

/// Enforces POSIX read/write permission bits for non-admin users on AFS & ext4 volumes.
fn check_posix_perm(meta: &VfsMetadata, want_write: bool) -> Result<(), &'static str> {
    if crate::security::can_write_system() {
        return Ok(());
    }
    let (uid, gid) = crate::security::current_uid_gid();
    let shift = if uid == meta.uid {
        6
    } else if gid == meta.gid {
        3
    } else {
        0
    };
    let bits = (meta.mode >> shift) & 0o7;
    let need = if want_write { 0o2 } else { 0o4 };
    if (bits & need) == 0 {
        return Err("Permission denied (POSIX file mode)");
    }
    Ok(())
}

fn mount_block_auto(
    dev: BlockDevice,
    fs_hint: DetectedFs,
    mount_point: &str,
    source: String,
) -> Result<FsKind, &'static str> {
    let mp_rel = String::from(trim_root(mount_point));
    if mp_rel.is_empty() {
        return Err("VFS: Cannot replace root '/' mount dynamically");
    }

    let vol = match fs_hint {
        DetectedFs::Afs => MountedVolume::Afs(AfsVolume::mount(dev)?),
        DetectedFs::Fat12 | DetectedFs::Fat16 | DetectedFs::Fat32 => {
            MountedVolume::Fat(FatMountedVolume::mount(dev)?)
        }
        DetectedFs::Ntfs => MountedVolume::Ntfs(NtfsVolume::mount(dev)?),
        DetectedFs::Ext4 => MountedVolume::Ext4(Ext4Volume::mount(dev)?),
        DetectedFs::Unknown => return Err("VFS: Unrecognized filesystem signature"),
    };
    let kind = vol.fs_kind();
    let summary = vol.summary_line();

    let mut mounts = MOUNTS.lock();
    mounts.retain(|m| !m.mount_rel.eq_ignore_ascii_case(&mp_rel));
    mounts.push(MountEntry {
        mount_rel: mp_rel.clone(),
        source: source.clone(),
        vol,
    });
    drop(mounts);

    serial_println!(
        "[VFS] Mounted {} ({}) at /{} -> {}",
        source,
        kind.name(),
        mp_rel,
        summary
    );
    Ok(kind)
}

fn sanitize_mount_label(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.' {
            out.push(ch);
        } else if ch == ' ' && !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    if out.is_empty() {
        String::from(fallback)
    } else {
        out
    }
}

/// Scans all storage controllers and mounts non-root AFS / FAT32 / FAT16 / NTFS / ext4 partitions under `/Volumes/`.
fn auto_mount_secondary_partitions(root_disk: Option<DiskKind>, root_part_lba: Option<u64>) -> usize {
    let parts = block::scan_all_partitions();
    let mut mounted = 0usize;
    let mut used_names: Vec<String> = Vec::new();

    for p in parts {
        if p.fs_kind == DetectedFs::Unknown || is_recovery_partition(&p) {
            continue;
        }
        // Skip the active root FAT/AFS partition already mounted at `/`
        if root_disk == Some(p.disk) && root_part_lba == Some(p.start_lba) {
            continue;
        }
        let dev = BlockDevice::from_partition(p.disk, p.start_lba, p.sector_count);
        let fallback = format!("{}p{}", p.disk.short_name(), p.part_index);
        let mut label = sanitize_mount_label(&p.label_hint, &fallback);
        // For NTFS, peek `$Volume` label via mount if GPT label was generic
        let source = format!(
            "{}p{}@{}",
            p.disk.short_name(),
            p.part_index,
            p.start_lba
        );
        if used_names.iter().any(|u| u.eq_ignore_ascii_case(&label)) {
            label = format!("{}_{}", label, p.part_index);
        }
        let mp = format!("Volumes/{}", label);
        if mount_block_auto(dev, p.fs_kind, &mp, source).is_ok() {
            used_names.push(label);
            mounted += 1;
        }
    }
    mounted
}

/// Initializes the unified Artan OS root hierarchy (`/`), runs AFS WAL self-test,
/// mounts native root AFS (falling back to FAT16/FAT32 on Live ISO / legacy disks)
/// plus all secondary AFS/FAT32/NTFS/ext4 partitions, and logs boot telemetry.
pub fn init() -> FsInitReport {
    ramfs::init();

    let mut root_disk: Option<DiskKind> = None;
    let mut root_lba: Option<u64> = None;
    let mut fat_mounted = false;
    let mut fat_writable = false;
    let mut fat_label = String::from("NONE");
    let mut fat_kind_str: &'static str = "RamOnly";

    // 1. Prefer a native persistent Artan File System (`AFS`) root partition on physical storage!
    let physical_parts = block::scan_all_partitions();
    let afs_candidate = physical_parts
        .iter()
        .find(|p| p.fs_kind == DetectedFs::Afs && p.label_hint.eq_ignore_ascii_case("ARTAN_OS"))
        .or_else(|| {
            physical_parts
                .iter()
                .find(|p| p.fs_kind == DetectedFs::Afs && !is_recovery_partition(p))
        })
        .cloned();

    if let Some(p) = afs_candidate {
        let backend = match p.disk {
            DiskKind::Ahci => ahci::RootBackend::Ahci,
            DiskKind::Nvme => ahci::RootBackend::Nvme,
            DiskKind::AtaIde => ahci::RootBackend::AtaIde,
            DiskKind::LiveRam => ahci::RootBackend::LiveRam,
            DiskKind::MemImage | DiskKind::Usb(_) => ahci::RootBackend::None,
        };
        if backend != ahci::RootBackend::None {
            ahci::select_root_backend(backend);
            crate::drivers::storage::init();
        }
        let dev = BlockDevice::from_partition(p.disk, p.start_lba, p.sector_count);
        match AfsVolume::mount(dev) {
            Ok(vol) => {
                let free_mib = (vol.sb.free_blocks * (afs::AFS_BLOCK_SIZE as u64)) / (1024 * 1024);
                let label = vol.sb.label.clone();
                let backing = ahci::active_backend_label();
                let source = format!("{} ({}p{}@{})", backing, p.disk.short_name(), p.part_index, p.start_lba);
                serial_println!(
                    "[VFS] Root '/' backed by {} AFS '{}' (LBA={}, block=4096B, inodes={}/{}, free={}MiB).",
                    backing,
                    label,
                    p.start_lba,
                    vol.sb.inode_count - vol.sb.free_inodes,
                    vol.sb.inode_count,
                    free_mib
                );
                *ROOT_AFS.lock() = Some(RootAfsMount { vol, source });
                root_disk = Some(p.disk);
                root_lba = Some(p.start_lba);
                fat_mounted = true;
                fat_writable = true;
                fat_label = label;
                fat_kind_str = "AFS";
            }
            Err(err) => {
                serial_println!("[VFS] Warning: AFS root partition mount failed ({}); falling back to FAT.", err);
            }
        }
    }

    // 2. Fallback to FAT16/FAT32 root (used automatically by Live ISO RAM-Disk & legacy FAT disks).
    if !fat_mounted {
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

        match mount_res {
            Ok(info) => {
                root_disk = DiskKind::from_root_backend(ahci::active_root_backend());
                root_lba = Some(info.partition_lba);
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
                fat_mounted = true;
                fat_writable = fat::is_writable_mounted();
                fat_label = info.volume_label;
                fat_kind_str = kind_str;
            }
            Err(err) => {
                serial_println!("[VFS] Warning: Root filesystem unavailable ({})", err);
            }
        }
    }

    // 1b. Mount the hidden `ARTAN_RECOVERY` AFS partition strictly inside Ring 0 (`RECOVERY_AFS`).
    //     It is intentionally excluded from `/Volumes` and `list_mounts()` so Ring 3 apps cannot see or alter it.
    if let Some(rp) = physical_parts.iter().find(|p| is_recovery_partition(p)).cloned() {
        let dev = BlockDevice::from_partition(rp.disk, rp.start_lba, rp.sector_count);
        match AfsVolume::mount(dev) {
            Ok(vol) => {
                let free_mib = (vol.sb.free_blocks * (afs::AFS_BLOCK_SIZE as u64)) / (1024 * 1024);
                let tot_mib = (vol.sb.total_blocks * (afs::AFS_BLOCK_SIZE as u64)) / (1024 * 1024);
                let source = format!("{}p{}@{}", rp.disk.short_name(), rp.part_index, rp.start_lba);
                serial_println!(
                    "[VFS] Hidden Recovery AFS '{}' mounted internally ({}, free={}/{}MiB, invisible to /Volumes).",
                    vol.sb.label,
                    source,
                    free_mib,
                    tot_mib
                );
                *RECOVERY_AFS.lock() = Some(RecoveryAfsMount { vol, source });
            }
            Err(err) => {
                serial_println!("[VFS] Warning: Hidden Recovery AFS mount failed ({}).", err);
            }
        }
    }

    // Auto-mount all secondary partitions (EFI ESP, FAT32, NTFS, ext4, secondary AFS) under `/Volumes/<label>`!
    let extra_mounts = auto_mount_secondary_partitions(root_disk, root_lba);

    // Gate heavy AFS format/WAL replay & PBKDF2 Vault self-tests behind opt-in boot_selftest.cfg
    // (always available on-demand via `selftest` in Terminal) to keep normal boot fast.
    let afs_ok = if boot_selftests_enabled() {
        let ok = afs::self_test();
        serial_println!(
            "[AFS] Native Artan File System (WAL journal replay + extents + POSIX + symlinks + fsck) self-test -> ok={}",
            ok
        );
        let _vault_ok = vault::self_test();
        ok
    } else {
        serial_println!(
            "[AFS] Fast boot active (run 'selftest' in terminal for full AFS/Vault/Crypto verification)."
        );
        true
    };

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

    // Persist live boot diagnostics into `/System/Logs/boot.log`.
    let now = rtc::now_local();
    let disk_desc = ahci::disk_info()
        .map(|d| format!("{} ({} MiB)", d.model, (d.total_sectors * 512) / (1024 * 1024)))
        .unwrap_or_else(|| String::from("None"));
    let boot_log = format!(
        "Artan OS {} Kernel Boot Log\nBoot Time   : {:04}-{:02}-{:02} {:02}:{:02}:{:02} (UTC{:+03}:{:02})\nRoot Layout : /Boot, /Artan, /Data, /System, /Volumes\nStorage Dev : {}\nRoot Volume : {} ({}, writable={})\nFS Drivers  : AFS (Journaled), FAT12/16/32, NTFS 3.x, ext4, RamFS\nExtra Mounts: {}\nStatus      : OK\n",
        artan_shared::ARTAN_OS_VERSION,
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
        fat_writable,
        extra_mounts
    );
    let _ = write_file("/System/Logs/boot.log", boot_log.as_bytes());

    // Self-test 1: Ephemeral `/Data/Temp` RamFS R/W/Remove.
    let temp_ok = write_file("/Data/Temp/.vfs_check", b"ARTAN_TEMP_OK").is_ok()
        && read_file("/Data/Temp/.vfs_check").as_deref() == Ok(b"ARTAN_TEMP_OK".as_slice())
        && remove("/Data/Temp/.vfs_check").is_ok();

    // Self-test 2: Persistent root (AFS or FAT) read & DMA write/flush round-trip.
    let disk_ok = if fat_mounted {
        let boot_cfg_ok = read_file("/Boot/boot.cfg").map(|b| !b.is_empty()).unwrap_or(false)
            && read_file("/System/ui/Themes/artan-ui.cfg")
                .map(|b| !b.is_empty())
                .unwrap_or(false);
        let write_rt_ok = if fat_writable {
            write_file("/Data/System/.dma_write_check", b"ARTAN_PERSIST_OK").is_ok()
                && read_file("/Data/System/.dma_write_check").as_deref()
                    == Ok(b"ARTAN_PERSIST_OK".as_slice())
                && remove("/Data/System/.dma_write_check").is_ok()
        } else {
            true
        };
        boot_cfg_ok && write_rt_ok
    } else {
        false
    };

    let selftest_passed = temp_ok && disk_ok && afs_ok;
    serial_println!(
        "[VFS] Self-tests: Temp(/Data/Temp)={}, PersistentDisk(R/W)={}, AFS(WAL)={}, Volumes={} -> overall={}",
        temp_ok,
        disk_ok,
        afs_ok,
        extra_mounts,
        selftest_passed
    );

    FsInitReport {
        fat_mounted,
        fat_writable,
        fat_label,
        fat_kind_str,
        afs_selftest_passed: afs_ok,
        extra_mounts,
        selftest_passed,
    }
}

/// Returns `true` if `/Data/System/boot_selftest.cfg` explicitly opts into running
/// heavy synchronous boot-time self-tests (`enabled=true` or `1`).
pub fn boot_selftests_enabled() -> bool {
    let Ok(bytes) = read_file("/Data/System/boot_selftest.cfg") else {
        return false;
    };
    let Ok(txt) = core::str::from_utf8(&bytes) else {
        return false;
    };
    for line in txt.lines() {
        let t = line.trim();
        if let Some(val) = t.strip_prefix("enabled=") {
            if crate::constants::parse_bool_flag(val).unwrap_or(false) {
                return true;
            }
        } else if t.eq_ignore_ascii_case("true") || t == "1" {
            return true;
        }
    }
    false
}

/// Runs the full on-demand AFS WAL journal replay & Home Vault cryptographic self-tests (`selftest` command).
pub fn run_storage_selftests() -> (bool, bool) {
    let afs_ok = afs::self_test();
    let vault_ok = vault::self_test();
    serial_println!(
        "[AFS] On-demand storage self-tests: AFS(WAL)={} Vault(ChaCha20+PBKDF2)={}",
        afs_ok,
        vault_ok
    );
    (afs_ok, vault_ok)
}

/// Lists all active mounted filesystems (root + `/Data/Temp` + all `/Volumes/*` / loopback mounts).
pub fn list_mounts() -> Vec<MountInfo> {
    let mut out = Vec::new();
    {
        let root_afs = ROOT_AFS.lock();
        if let Some(ref r) = *root_afs {
            let (total_bytes, free_bytes) = r.vol.capacity_bytes();
            let lbl = r.vol.volume_label().trim();
            out.push(MountInfo {
                mount_point: String::from("/"),
                label: if lbl.is_empty() { String::from("ARTAN_OS") } else { String::from(lbl) },
                source: r.source.clone(),
                fs_kind: FsKind::Afs,
                writable: true,
                total_bytes,
                free_bytes,
                summary: r.vol.summary_line(),
            });
        } else if let Some(info) = fat::mount_info() {
            let kind = match info.fat_type {
                fat::FatType::Fat12 => FsKind::Fat12,
                fat::FatType::Fat16 => FsKind::Fat16,
                fat::FatType::Fat32 { .. } => FsKind::Fat32,
            };
            let total_bytes = (info.total_clusters as u64) * (info.bytes_per_cluster as u64);
            let free_bytes = (info.free_clusters as u64) * (info.bytes_per_cluster as u64);
            let total_kib = total_bytes / 1024;
            let free_kib = free_bytes / 1024;
            let lbl = info.volume_label.trim();
            out.push(MountInfo {
                mount_point: String::from("/"),
                label: if lbl.is_empty() { String::from("ARTAN_OS") } else { String::from(lbl) },
                source: String::from(ahci::active_backend_label()),
                fs_kind: kind,
                writable: fat::is_writable_mounted(),
                total_bytes,
                free_bytes,
                summary: format!(
                    "{} '{}' | {} KiB total ({} KiB free)",
                    kind.name(),
                    info.volume_label,
                    total_kib,
                    free_kib
                ),
            });
        }
    }
    let ramfs_cap: u64 = 16 * 1024 * 1024;
    let ramfs_used = ramfs::temp_used_bytes();
    out.push(MountInfo {
        mount_point: String::from("/Data/Temp"),
        label: String::from("Temp RAM"),
        source: String::from("kernel-ramfs"),
        fs_kind: FsKind::RamFs,
        writable: true,
        total_bytes: ramfs_cap,
        free_bytes: ramfs_cap.saturating_sub(ramfs_used),
        summary: String::from("RamFS ephemeral workspace"),
    });

    let mounts = MOUNTS.lock();
    for m in mounts.iter() {
        let (total_bytes, free_bytes) = m.vol.capacity_bytes();
        out.push(MountInfo {
            mount_point: format!("/{}", m.mount_rel),
            label: m.vol.volume_label(),
            source: m.source.clone(),
            fs_kind: m.vol.fs_kind(),
            writable: m.vol.is_writable(),
            total_bytes,
            free_bytes,
            summary: m.vol.summary_line(),
        });
    }
    out
}

/// Mounts a loopback disk image file (`AFS`, `FAT16/32`, `NTFS`, or `ext4`) from VFS at `mount_point`.
pub fn mount_image(vfs_img_path: &str, mount_point: &str) -> Result<FsKind, &'static str> {
    let bytes = read_file(vfs_img_path)?;
    if bytes.len() < 4096 {
        return Err("VFS: Image file too small (< 4 KiB)");
    }
    let dev = BlockDevice::from_mem(bytes, Some(String::from(vfs_img_path)));
    let (fs_hint, _) = block::probe_fs_and_label(&dev);
    mount_block_auto(dev, fs_hint, mount_point, format!("loop:{}", vfs_img_path))
}

/// Unmounts a mounted volume (persisting loopback image changes back to VFS if applicable).
pub fn unmount(mount_point: &str) -> Result<(), &'static str> {
    let mp_rel = trim_root(mount_point);
    if mp_rel.is_empty() || mp_rel.eq_ignore_ascii_case("Data/Temp") {
        return Err("VFS: Cannot unmount core root or /Data/Temp");
    }
    let removed = {
        let mut mounts = MOUNTS.lock();
        let pos = mounts
            .iter()
            .position(|m| m.mount_rel.eq_ignore_ascii_case(mp_rel))
            .ok_or("VFS: Mount point not found")?;
        mounts.remove(pos)
    };
    if let Some((path, bytes)) = removed.vol.loopback_backing() {
        let _ = write_file(&path, &bytes);
    }
    serial_println!("[VFS] Unmounted /{}", mp_rel);
    Ok(())
}

/// Scans a hot-plugged USB Mass Storage drive (`usb0`..`usb7`) and mounts all discovered
/// partitions under `/Volumes/<label>` (falling back to `/Volumes/USB1`, …).
pub fn mount_usb_disk(usb_idx: u8, total_sectors: u64, product_name: &str) -> usize {
    let kind = DiskKind::Usb(usb_idx);
    let parts = block::scan_single_disk(kind, total_sectors);
    let mut mounted = 0usize;
    let mut mounted_names: Vec<String> = Vec::new();

    for p in parts {
        if p.fs_kind == DetectedFs::Unknown {
            continue;
        }
        let dev = BlockDevice::from_partition(kind, p.start_lba, p.sector_count);
        let fallback = format!("USB{}", (usb_idx as usize) + 1);
        let base_label = sanitize_mount_label(&p.label_hint, &fallback);
        let mut label = if base_label.eq_ignore_ascii_case(kind.short_name())
            || base_label.starts_with("usb")
        {
            fallback.clone()
        } else {
            base_label
        };

        // Deduplicate against currently active mounts
        {
            let mounts = MOUNTS.lock();
            if mounts
                .iter()
                .any(|m| m.mount_rel.eq_ignore_ascii_case(&format!("Volumes/{}", label)))
            {
                label = format!("{}_{}", label, p.part_index.max(1));
            }
        }

        let mp = format!("Volumes/{}", label);
        let source = format!("{}p{}@{}", kind.short_name(), p.part_index, p.start_lba);
        if mount_block_auto(dev, p.fs_kind, &mp, source).is_ok() {
            mounted_names.push(format!("/{}", mp));
            mounted += 1;
        }
    }

    if mounted > 0 {
        let desc = format!("{} -> {}", product_name, mounted_names.join(", "));
        crate::ui::notifications::push(
            "Storage",
            "USB Drive Connected",
            &desc,
            crate::ui::notifications::NotifyTone::Success,
        );
    } else {
        serial_println!(
            "[VFS] USB drive usb{} ('{}', {} sectors) had no recognized AFS/FAT/NTFS/ext4 partitions.",
            usb_idx,
            product_name,
            total_sectors
        );
    }
    mounted
}

/// Unmounts all VFS volumes backed by hot-unplugged USB drive `usb_idx`.
pub fn detach_usb_disk(usb_idx: u8) -> usize {
    let prefix = format!("usb{}", usb_idx);
    let mut removed_paths = Vec::new();
    {
        let mut mounts = MOUNTS.lock();
        let mut i = 0;
        while i < mounts.len() {
            if mounts[i].source.starts_with(&prefix) {
                let m = mounts.remove(i);
                removed_paths.push(format!("/{}", m.mount_rel));
            } else {
                i += 1;
            }
        }
    }
    if !removed_paths.is_empty() {
        let joined = removed_paths.join(", ");
        serial_println!("[VFS] Detached USB drive usb{} ({}).", usb_idx, joined);
        crate::ui::notifications::push(
            "Storage",
            "USB Drive Removed",
            &joined,
            crate::ui::notifications::NotifyTone::Info,
        );
    }
    removed_paths.len()
}

/// Safely flushes VFS buffers, sends SCSI `SYNCHRONIZE CACHE(10)`, and unmounts a USB drive
/// specified by mount point (`/Volumes/ARTAN_USB`), volume label (`ARTAN_USB`), or device (`usb0`).
pub fn eject_usb_disk(target: &str) -> Result<String, &'static str> {
    let clean = target.trim();
    if clean.is_empty() {
        return Err("Usage: eject <mountpoint | label | usb0>");
    }

    let target_usb_idx: Option<u8> = if clean.len() == 4
        && clean[..3].eq_ignore_ascii_case("usb")
        && clean.as_bytes()[3].is_ascii_digit()
    {
        Some(clean.as_bytes()[3] - b'0')
    } else {
        let rel = trim_root(clean);
        let vol_rel = if rel.to_ascii_lowercase().starts_with("volumes/") {
            String::from(rel)
        } else {
            format!("Volumes/{}", rel)
        };
        let mounts = MOUNTS.lock();
        mounts
            .iter()
            .find(|m| {
                m.mount_rel.eq_ignore_ascii_case(rel)
                    || m.mount_rel.eq_ignore_ascii_case(&vol_rel)
            })
            .and_then(|m| {
                if m.source.len() >= 4
                    && m.source[..3].eq_ignore_ascii_case("usb")
                    && m.source.as_bytes()[3].is_ascii_digit()
                {
                    Some(m.source.as_bytes()[3] - b'0')
                } else {
                    None
                }
            })
    };

    let Some(usb_idx) = target_usb_idx else {
        // Fallback: allow unmounting any non-USB secondary volume via `eject` if mounted under `/Volumes/`.
        let rel = trim_root(clean);
        let vol_rel = if rel.to_ascii_lowercase().starts_with("volumes/") {
            String::from(rel)
        } else {
            format!("Volumes/{}", rel)
        };
        let _ = sync();
        unmount(&vol_rel)?;
        return Ok(format!("Unmounted /{}", vol_rel));
    };

    let _ = sync();
    let _ = crate::drivers::usb_xhci::msc_flush(usb_idx);
    crate::drivers::usb_xhci::mark_msc_ejected(usb_idx);

    let prefix = format!("usb{}", usb_idx);
    let mut unmounted = Vec::new();
    {
        let mut mounts = MOUNTS.lock();
        let mut i = 0;
        while i < mounts.len() {
            if mounts[i].source.starts_with(&prefix) {
                let m = mounts.remove(i);
                unmounted.push(format!("/{}", m.mount_rel));
            } else {
                i += 1;
            }
        }
    }

    let summary = if unmounted.is_empty() {
        format!("usb{} flushed and marked safe to remove", usb_idx)
    } else {
        format!("Safely ejected usb{} ({})", usb_idx, unmounted.join(", "))
    };
    serial_println!("[VFS] {}", summary);
    crate::ui::notifications::push(
        "Storage",
        "Safe to Remove Hardware",
        &summary,
        crate::ui::notifications::NotifyTone::Success,
    );
    Ok(summary)
}

/// Drains asynchronous USB Mass Storage hot-plug attach/detach events from `usb_xhci.artdrv`.
/// Must be invoked from PID 0 (never synchronously inside `SYS_DRV_OP`).
pub fn poll_hotplug_usb_mounts() -> bool {
    let mut changed = false;
    for idx in crate::drivers::usb_xhci::take_pending_detaches() {
        if detach_usb_disk(idx) > 0 {
            changed = true;
        }
    }
    for (idx, sectors, prod) in crate::drivers::usb_xhci::take_pending_mounts() {
        if mount_usb_disk(idx, sectors, &prod) > 0 {
            changed = true;
        }
    }
    changed
}

/// Formats a brand-new journaled `AFS` image file at `vfs_img_path` (`size_kib` >= 128 KiB).
pub fn format_afs_image(
    vfs_img_path: &str,
    size_kib: usize,
    label: &str,
) -> Result<String, &'static str> {
    let clamped_kib = size_kib.clamp(128, 8192);
    let buf = vec![0u8; clamped_kib * 1024];
    let dev = BlockDevice::from_mem(buf, Some(String::from(vfs_img_path)));
    let vol = AfsVolume::format(dev, label)?;
    let summary = vol.summary_line();
    let raw = vol
        .dev
        .mem_bytes()
        .ok_or("AFS: Failed to extract formatted image buffer")?
        .to_vec();
    write_file(vfs_img_path, &raw)?;
    Ok(summary)
}

/// Runs `AfsVolume::fsck` on the AFS root `/`, a mounted AFS volume, OR an AFS image path in VFS.
pub fn fsck_afs(target: &str) -> Result<AfsFsckReport, &'static str> {
    let rel = trim_root(target);
    if rel.is_empty() {
        let root_afs = ROOT_AFS.lock();
        if let Some(ref r) = *root_afs {
            return r.vol.fsck();
        }
        return Err("VFS: Root '/' is not mounted as AFS");
    }
    {
        let mounts = MOUNTS.lock();
        if let Some((idx, _)) = match_mount_locked(&mounts, rel) {
            if let MountedVolume::Afs(ref v) = mounts[idx].vol {
                return v.fsck();
            }
            return Err("VFS: Target mount is not an AFS volume");
        }
    }
    let bytes = read_file(target)?;
    let vol = AfsVolume::mount(BlockDevice::from_mem(bytes, None))?;
    vol.fsck()
}

/// Fast existence check without reading file payloads.
pub fn exists(path: &str) -> bool {
    stat(path, false).is_ok()
}

/// Checks whether `path` refers to a valid existing directory across all mounted filesystems.
pub fn dir_exists(path: &str) -> bool {
    let rel = trim_root(path);
    if rel.is_empty() || rel.eq_ignore_ascii_case("Volumes") {
        return true;
    }
    {
        let mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            return match &mounts[idx].vol {
                MountedVolume::Afs(v) => v.list_dir(sub).is_ok(),
                MountedVolume::Fat(v) => v.list_dir(sub).is_ok(),
                MountedVolume::Ntfs(v) => v.list_dir(sub).is_ok(),
                MountedVolume::Ext4(v) => v.list_dir(sub).is_ok(),
            };
        }
    }
    if ramfs::dir_exists(rel) {
        return true;
    }
    {
        let root_afs = ROOT_AFS.lock();
        if let Some(ref r) = *root_afs {
            return r.vol.stat(rel, true).map(|m| m.kind == VfsNodeKind::Directory).unwrap_or(false);
        }
    }
    fat::list_dir(rel).is_ok()
}

/// Lists merged directory entries at `path` across Root, RamFS, `/Volumes`, and mounted sub-filesystems.
pub fn list_dir(path: &str) -> Result<Vec<VfsDirEntry>, &'static str> {
    let rel = trim_root(path);

    // 1. Check active sub-mounts first (`/Volumes/<label>/...` or custom mountpoints)
    {
        let mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            return match &mounts[idx].vol {
                MountedVolume::Afs(v) => {
                    if let Ok(meta) = v.stat(sub, true) {
                        check_posix_perm(&meta, false)?;
                    }
                    v.list_dir(sub)
                }
                MountedVolume::Fat(v) => v.list_dir(sub),
                MountedVolume::Ntfs(v) => v.list_dir(sub),
                MountedVolume::Ext4(v) => {
                    if let Ok(meta) = v.stat(sub, true) {
                        check_posix_perm(&meta, false)?;
                    }
                    v.list_dir(sub)
                }
            };
        }

        // Virtual `/Volumes` directory lists all mounted `/Volumes/<child>` volumes
        if rel.eq_ignore_ascii_case("Volumes") {
            let mut vols = Vec::new();
            for m in mounts.iter() {
                if let Some(rest) = m.mount_rel.strip_prefix("Volumes/") {
                    let top = rest.split('/').next().unwrap_or(rest);
                    if !top.is_empty() && !vols.iter().any(|e: &VfsDirEntry| e.name.eq_ignore_ascii_case(top)) {
                        vols.push(VfsDirEntry {
                            name: String::from(top),
                            kind: VfsNodeKind::Directory,
                            size: 0,
                        });
                    }
                }
            }
            return Ok(vols);
        }
    }

    let overlay_list = ramfs::list_dir(rel);
    let disk_list = {
        let root_afs = ROOT_AFS.lock();
        if let Some(ref r) = *root_afs {
            r.vol.list_dir(rel).ok()
        } else {
            drop(root_afs);
            fat::list_dir(rel).ok()
        }
    };

    if overlay_list.is_none() && disk_list.is_none() {
        return Err("Directory not found");
    }

    let mut merged: Vec<VfsDirEntry> = Vec::new();

    if let Some(ov) = overlay_list {
        for item in ov {
            if item.name != ".keep" {
                merged.push(item);
            }
        }
    }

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

    // Surface `/Volumes` directory at root whenever any secondary volume is mounted
    if rel.is_empty() && !MOUNTS.lock().is_empty()
        && !merged.iter().any(|m| m.name.eq_ignore_ascii_case("Volumes"))
    {
        merged.push(VfsDirEntry {
            name: String::from("Volumes"),
            kind: VfsNodeKind::Directory,
            size: 0,
        });
    }

    crate::task::record_disk_io(512);
    Ok(merged)
}

/// Reads a file from `path` across mounted AFS/FAT32/NTFS/ext4 volumes, RamFS, or Root FAT.
pub fn read_file(path: &str) -> Result<Vec<u8>, &'static str> {
    let res = read_file_inner(path);
    if let Ok(ref data) = res {
        crate::task::record_disk_io(data.len().max(512) as u64);
    }
    res
}

fn read_file_inner(path: &str) -> Result<Vec<u8>, &'static str> {
    let rel = trim_root(path);
    if rel.is_empty() {
        return Err("Cannot read root directory '/' as a file");
    }

    {
        let mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            return match &mounts[idx].vol {
                MountedVolume::Afs(v) => {
                    let meta = v.stat(sub, true)?;
                    check_posix_perm(&meta, false)?;
                    v.read_file(sub)
                }
                MountedVolume::Fat(v) => v.read_file(sub),
                MountedVolume::Ntfs(v) => v.read_file(sub),
                MountedVolume::Ext4(v) => {
                    let meta = v.stat(sub, true)?;
                    check_posix_perm(&meta, false)?;
                    v.read_file(sub)
                }
            };
        }
    }

    if let Some(bytes) = ramfs::read_file(rel) {
        return vault::maybe_open_file(rel, bytes);
    }
    {
        let root_afs = ROOT_AFS.lock();
        if let Some(ref r) = *root_afs {
            let meta = r.vol.stat(rel, true)?;
            check_posix_perm(&meta, false)?;
            let raw = r.vol.read_file(rel)?;
            return vault::maybe_open_file(rel, raw);
        }
    }
    let raw = fat::read_file(rel)?;
    vault::maybe_open_file(rel, raw)
}

/// Reads up to `out.len()` bytes of `path` starting at `offset` (zero-freeze streaming read).
/// Returns `(bytes_read, total_file_size)`.
pub fn read_file_range(
    path: &str,
    offset: usize,
    out: &mut [u8],
) -> Result<(usize, usize), &'static str> {
    let res = read_file_range_inner(path, offset, out);
    if let Ok((n, _)) = res {
        if n > 0 {
            crate::task::record_disk_io((n as u64).max(512));
        }
    }
    res
}

fn read_file_range_inner(
    path: &str,
    offset: usize,
    out: &mut [u8],
) -> Result<(usize, usize), &'static str> {
    let rel = trim_root(path);
    if rel.is_empty() {
        return Err("Cannot read root directory '/' as a file");
    }

    // Encrypted Home Vault files must be AEAD-authenticated & decrypted as a whole
    // before slicing a byte range (never leak raw `ARTANVLT` ciphertext).
    if vault::is_active_vault_path(rel) {
        let data = read_file(path)?;
        let total = data.len();
        if offset >= total || out.is_empty() {
            return Ok((0, total));
        }
        let n = (total - offset).min(out.len());
        out[..n].copy_from_slice(&data[offset..offset + n]);
        return Ok((n, total));
    }

    {
        let mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            return match &mounts[idx].vol {
                MountedVolume::Afs(v) => {
                    let meta = v.stat(sub, true)?;
                    check_posix_perm(&meta, false)?;
                    v.read_file_range(sub, offset, out)
                }
                MountedVolume::Fat(v) => {
                    let data = v.read_file(sub)?;
                    let total = data.len();
                    if offset >= total || out.is_empty() {
                        return Ok((0, total));
                    }
                    let n = (total - offset).min(out.len());
                    out[..n].copy_from_slice(&data[offset..offset + n]);
                    Ok((n, total))
                }
                MountedVolume::Ntfs(v) => {
                    let data = v.read_file(sub)?;
                    let total = data.len();
                    if offset >= total || out.is_empty() {
                        return Ok((0, total));
                    }
                    let n = (total - offset).min(out.len());
                    out[..n].copy_from_slice(&data[offset..offset + n]);
                    Ok((n, total))
                }
                MountedVolume::Ext4(v) => {
                    let meta = v.stat(sub, true)?;
                    check_posix_perm(&meta, false)?;
                    let data = v.read_file(sub)?;
                    let total = data.len();
                    if offset >= total || out.is_empty() {
                        return Ok((0, total));
                    }
                    let n = (total - offset).min(out.len());
                    out[..n].copy_from_slice(&data[offset..offset + n]);
                    Ok((n, total))
                }
            };
        }
    }

    if let Some(bytes) = ramfs::read_file(rel) {
        let total = bytes.len();
        if offset >= total || out.is_empty() {
            return Ok((0, total));
        }
        let n = (total - offset).min(out.len());
        out[..n].copy_from_slice(&bytes[offset..offset + n]);
        return Ok((n, total));
    }

    {
        let root_afs = ROOT_AFS.lock();
        if let Some(ref r) = *root_afs {
            let meta = r.vol.stat(rel, true)?;
            check_posix_perm(&meta, false)?;
            return r.vol.read_file_range(rel, offset, out);
        }
    }

    let data = fat::read_file(rel)?;
    let total = data.len();
    if offset >= total || out.is_empty() {
        return Ok((0, total));
    }
    let n = (total - offset).min(out.len());
    out[..n].copy_from_slice(&data[offset..offset + n]);
    Ok((n, total))
}

/// Writes `data` to `path` across mounted AFS/FAT32/ext4 volumes, `/Data/Temp`, Root AFS, or Root FAT.
pub fn write_file(path: &str, data: &[u8]) -> Result<(), &'static str> {
    let res = write_file_inner(path, data);
    if res.is_ok() {
        crate::task::record_disk_io(data.len().max(512) as u64);
    }
    res
}

fn write_file_inner(path: &str, data: &[u8]) -> Result<(), &'static str> {
    let rel = trim_root(path);
    if rel.is_empty() {
        return Err("Invalid file path '/'");
    }

    {
        let mut mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            let (uid, gid) = crate::security::current_uid_gid();
            let res = match &mut mounts[idx].vol {
                MountedVolume::Afs(v) => {
                    if let Ok(meta) = v.stat(sub, true) {
                        check_posix_perm(&meta, true)?;
                    }
                    v.write_file(sub, data, uid, gid)
                }
                MountedVolume::Fat(v) => v.write_file(sub, data),
                MountedVolume::Ntfs(_) => Err("NTFS volume is mounted read-only"),
                MountedVolume::Ext4(v) => {
                    if let Ok(meta) = v.stat(sub, true) {
                        check_posix_perm(&meta, true)?;
                    }
                    v.write_file(sub, data, uid, gid)
                }
            };
            return res;
        }
    }

    if is_write_protected(rel) {
        return Err("Target system directory is write-protected");
    }
    let sealed_buf = vault::maybe_seal_file(rel, data)?;
    let write_bytes: &[u8] = sealed_buf.as_deref().unwrap_or(data);
    if is_ephemeral_temp(rel) {
        let res = ramfs::write_file(rel, write_bytes);
        if res.is_ok() {
            maybe_bump_desktop_gen(rel);
        }
        return res;
    }

    {
        let mut root_afs = ROOT_AFS.lock();
        if let Some(ref mut r) = *root_afs {
            let (uid, gid) = crate::security::current_uid_gid();
            if let Ok(meta) = r.vol.stat(rel, true) {
                check_posix_perm(&meta, true)?;
            }
            r.vol.write_file(rel, write_bytes, uid, gid)?;
            ramfs::remove_file_if_present(rel);
            maybe_bump_desktop_gen(rel);
            return Ok(());
        }
    }

    if !fat::is_writable_mounted() {
        let res = ramfs::write_file(rel, write_bytes);
        if res.is_ok() {
            maybe_bump_desktop_gen(rel);
        }
        return res;
    }

    fat::write_file(rel, write_bytes)?;
    ramfs::remove_file_if_present(rel);
    maybe_bump_desktop_gen(rel);
    Ok(())
}

/// Streams a chunk of a large file into `path` (`truncate_first=true` pre-allocates `total_size_hint` on AFS).
pub fn write_file_chunk(
    path: &str,
    offset: usize,
    chunk: &[u8],
    total_size_hint: usize,
    truncate_first: bool,
) -> Result<(), &'static str> {
    let res = write_file_chunk_inner(path, offset, chunk, total_size_hint, truncate_first);
    if res.is_ok() {
        crate::task::record_disk_io((chunk.len() as u64).max(512));
    }
    res
}

fn write_file_chunk_inner(
    path: &str,
    offset: usize,
    chunk: &[u8],
    total_size_hint: usize,
    truncate_first: bool,
) -> Result<(), &'static str> {
    let rel = trim_root(path);
    if rel.is_empty() {
        return Err("Invalid file path '/'");
    }

    {
        let mut mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            let (uid, gid) = crate::security::current_uid_gid();
            if let MountedVolume::Afs(v) = &mut mounts[idx].vol {
                if let Ok(meta) = v.stat(sub, true) {
                    check_posix_perm(&meta, true)?;
                }
                return v.write_file_chunk(sub, offset, chunk, total_size_hint, truncate_first, uid, gid);
            }
        }
    }

    if is_write_protected(rel) {
        return Err("Target system directory is write-protected");
    }

    // Encrypted Home Vault files must pass through `write_file` so ChaCha20-Poly1305
    // seals the complete plaintext blob rather than writing raw plaintext chunks.
    if !vault::is_active_vault_path(rel)
        && !is_ephemeral_temp(rel)
        && !MOUNTS.lock().iter().any(|m| has_path_prefix(rel, &m.mount_rel))
    {
        let mut root_afs = ROOT_AFS.lock();
        if let Some(ref mut r) = *root_afs {
            let (uid, gid) = crate::security::current_uid_gid();
            if truncate_first {
                if let Ok(meta) = r.vol.stat(rel, true) {
                    check_posix_perm(&meta, true)?;
                }
            }
            r.vol.write_file_chunk(rel, offset, chunk, total_size_hint, truncate_first, uid, gid)?;
            if truncate_first {
                ramfs::remove_file_if_present(rel);
            }
            if offset.saturating_add(chunk.len()) >= total_size_hint {
                maybe_bump_desktop_gen(rel);
            }
            return Ok(());
        }
    }

    // Fallback for FAT/RamFS/ext4 mounts: read-modify-write buffer
    let mut buf = if truncate_first {
        Vec::with_capacity(total_size_hint.max(offset + chunk.len()))
    } else {
        read_file(path).unwrap_or_default()
    };
    let end = offset.saturating_add(chunk.len());
    if buf.len() < end {
        buf.resize(end, 0);
    }
    buf[offset..end].copy_from_slice(chunk);
    write_file(path, &buf)
}

/// Creates a directory at `path` across mounted AFS/FAT32/ext4 volumes, `/Data/Temp`, or Root FAT.
pub fn create_dir(path: &str) -> Result<(), &'static str> {
    let rel = trim_root(path);
    if rel.is_empty() {
        return Ok(());
    }

    {
        let mut mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            let (uid, gid) = crate::security::current_uid_gid();
            return match &mut mounts[idx].vol {
                MountedVolume::Afs(v) => v.create_dir(sub, uid, gid),
                MountedVolume::Fat(v) => v.create_dir(sub),
                MountedVolume::Ntfs(_) => Err("NTFS volume is mounted read-only"),
                MountedVolume::Ext4(v) => v.create_dir(sub, uid, gid),
            };
        }
    }

    if is_write_protected(rel) {
        return Err("Target system directory is write-protected");
    }
    if is_ephemeral_temp(rel) {
        let res = ramfs::create_dir(rel);
        if res.is_ok() {
            maybe_bump_desktop_gen(rel);
        }
        return res;
    }
    {
        let mut root_afs = ROOT_AFS.lock();
        if let Some(ref mut r) = *root_afs {
            let (uid, gid) = crate::security::current_uid_gid();
            let res = r.vol.create_dir(rel, uid, gid);
            if res.is_ok() {
                maybe_bump_desktop_gen(rel);
            }
            return res;
        }
    }
    if !fat::is_writable_mounted() {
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

/// Removes a file, symlink, or empty directory at `path`.
pub fn remove(path: &str) -> Result<(), &'static str> {
    let rel = trim_root(path);
    if is_core_skeleton_dir(rel) {
        return Err("Core Artan OS system directory cannot be removed");
    }

    {
        let mut mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            if sub.is_empty() {
                return Err("Cannot remove an active mountpoint; unmount first");
            }
            return match &mut mounts[idx].vol {
                MountedVolume::Afs(v) => {
                    if let Ok(meta) = v.stat(sub, false) {
                        check_posix_perm(&meta, true)?;
                    }
                    v.remove(sub)
                }
                MountedVolume::Fat(v) => v.remove(sub),
                MountedVolume::Ntfs(_) => Err("NTFS volume is mounted read-only"),
                MountedVolume::Ext4(v) => {
                    if let Ok(meta) = v.stat(sub, false) {
                        check_posix_perm(&meta, true)?;
                    }
                    v.remove(sub)
                }
            };
        }
    }

    if is_write_protected(rel) {
        return Err("Target system directory is write-protected");
    }
    if is_ephemeral_temp(rel) {
        let res = ramfs::remove(rel);
        if res.is_ok() {
            maybe_bump_desktop_gen(rel);
        }
        return res;
    }
    {
        let mut root_afs = ROOT_AFS.lock();
        if let Some(ref mut r) = *root_afs {
            if let Ok(meta) = r.vol.stat(rel, false) {
                check_posix_perm(&meta, true)?;
            }
            let disk_res = r.vol.remove(rel);
            let ram_res = ramfs::remove(rel);
            if disk_res.is_ok() || ram_res.is_ok() {
                maybe_bump_desktop_gen(rel);
                return Ok(());
            }
            return disk_res;
        }
    }
    if !fat::is_writable_mounted() {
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

/// Renames or moves a file, symlink, or directory (O(1) atomic WAL move on AFS; recursive fallback otherwise).
pub fn rename(old_path: &str, new_path: &str) -> Result<(), &'static str> {
    let old_rel = trim_root(old_path);
    let new_rel = trim_root(new_path);
    if old_rel.is_empty() || new_rel.is_empty() {
        return Err("Cannot rename root directory");
    }
    if old_rel == new_rel {
        return Ok(());
    }
    if is_core_skeleton_dir(old_rel) {
        return Err("Core Artan OS system directory cannot be renamed");
    }
    if is_write_protected(old_rel) || is_write_protected(new_rel) {
        return Err("Target system directory is write-protected");
    }

    // Fast O(1) path: both paths inside the same mounted AFS sub-volume
    {
        let mut mounts = MOUNTS.lock();
        let m1 = match_mount_locked(&mounts, old_rel);
        let m2 = match_mount_locked(&mounts, new_rel);
        if let (Some((i1, s1)), Some((i2, s2))) = (m1, m2) {
            if i1 == i2 {
                if let MountedVolume::Afs(v) = &mut mounts[i1].vol {
                    if let Ok(meta) = v.stat(s1, false) {
                        check_posix_perm(&meta, true)?;
                    }
                    return v.rename(s1, s2);
                }
            }
        }
    }

    // Fast O(1) path: both paths reside on Root AFS `/` and neither touches an active
    // Encrypted Home Vault (Vault blobs bind AEAD AAD to their path and must be
    // transparently re-sealed/unsealed when crossing or moving within a Vault).
    let touches_vault = vault::is_active_vault_path(old_rel) || vault::is_active_vault_path(new_rel);
    let in_sub_or_temp = touches_vault
        || is_ephemeral_temp(old_rel)
        || is_ephemeral_temp(new_rel)
        || MOUNTS
            .lock()
            .iter()
            .any(|m| has_path_prefix(old_rel, &m.mount_rel) || has_path_prefix(new_rel, &m.mount_rel));
    if !in_sub_or_temp {
        let mut root_afs = ROOT_AFS.lock();
        if let Some(ref mut r) = *root_afs {
            if let Ok(meta) = r.vol.stat(old_rel, false) {
                check_posix_perm(&meta, true)?;
            }
            r.vol.rename(old_rel, new_rel)?;
            maybe_bump_desktop_gen(old_rel);
            maybe_bump_desktop_gen(new_rel);
            return Ok(());
        }
    }

    // Cross-mount or FAT/RamFS fallback: copy then remove
    fn copy_recursive_fallback(src: &str, dst: &str, depth: u8) -> Result<(), &'static str> {
        if depth > 16 {
            return Err("VFS: Directory nesting limit exceeded");
        }
        let st = stat(src, false)?;
        if st.kind == VfsNodeKind::Directory {
            create_dir(dst)?;
            let entries = list_dir(src)?;
            for e in entries {
                let cs = format!("{}/{}", src.trim_end_matches('/'), e.name);
                let cd = format!("{}/{}", dst.trim_end_matches('/'), e.name);
                copy_recursive_fallback(&cs, &cd, depth + 1)?;
            }
            Ok(())
        } else {
            let bytes = read_file(src)?;
            write_file(dst, &bytes)
        }
    }

    fn remove_recursive_fallback(target: &str, depth: u8) -> Result<(), &'static str> {
        if depth > 16 {
            return Err("VFS: Directory nesting limit exceeded");
        }
        let st = stat(target, false)?;
        if st.kind == VfsNodeKind::Directory {
            let entries = list_dir(target)?;
            for e in entries {
                let child = format!("{}/{}", target.trim_end_matches('/'), e.name);
                remove_recursive_fallback(&child, depth + 1)?;
            }
        }
        remove(target)
    }

    copy_recursive_fallback(old_path, new_path, 0)?;
    remove_recursive_fallback(old_path, 0)?;
    maybe_bump_desktop_gen(old_rel);
    maybe_bump_desktop_gen(new_rel);
    Ok(())
}

/// Creates a symbolic link (`AFS` root/volumes and `ext4` volumes).
pub fn create_symlink(link_path: &str, target: &str) -> Result<(), &'static str> {
    let rel = trim_root(link_path);
    {
        let mut mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            let (uid, gid) = crate::security::current_uid_gid();
            return match &mut mounts[idx].vol {
                MountedVolume::Afs(v) => v.create_symlink(sub, target, uid, gid),
                MountedVolume::Ext4(v) => v.create_symlink(sub, target, uid, gid),
                MountedVolume::Fat(_) => Err("FAT does not support POSIX symbolic links"),
                MountedVolume::Ntfs(_) => Err("NTFS volume is mounted read-only"),
            };
        }
    }
    if is_write_protected(rel) {
        return Err("Target system directory is write-protected");
    }
    let mut root_afs = ROOT_AFS.lock();
    if let Some(ref mut r) = *root_afs {
        let (uid, gid) = crate::security::current_uid_gid();
        let res = r.vol.create_symlink(rel, target, uid, gid);
        if res.is_ok() {
            maybe_bump_desktop_gen(rel);
        }
        return res;
    }
    Err("Symbolic links are supported on AFS and ext4 mounted volumes")
}

/// Updates POSIX octal permissions (`mode`, e.g. `0o644` / `0o755`) on `AFS` and `ext4` volumes.
pub fn chmod(path: &str, mode: u16) -> Result<(), &'static str> {
    let rel = trim_root(path);
    {
        let mut mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            return match &mut mounts[idx].vol {
                MountedVolume::Afs(v) => {
                    if !crate::security::can_write_system() {
                        let meta = v.stat(sub, true)?;
                        if meta.uid != crate::security::current_uid_gid().0 {
                            return Err("Permission denied (not file owner)");
                        }
                    }
                    v.chmod(sub, mode)
                }
                MountedVolume::Ext4(v) => {
                    if !crate::security::can_write_system() {
                        let meta = v.stat(sub, true)?;
                        if meta.uid != crate::security::current_uid_gid().0 {
                            return Err("Permission denied (not file owner)");
                        }
                    }
                    v.chmod(sub, mode)
                }
                MountedVolume::Fat(_) => Err("FAT does not store POSIX mode bits"),
                MountedVolume::Ntfs(_) => Err("NTFS volume is mounted read-only"),
            };
        }
    }
    if is_write_protected(rel) {
        return Err("Target system directory is write-protected");
    }
    let mut root_afs = ROOT_AFS.lock();
    if let Some(ref mut r) = *root_afs {
        if !crate::security::can_write_system() {
            let meta = r.vol.stat(rel, true)?;
            if meta.uid != crate::security::current_uid_gid().0 {
                return Err("Permission denied (not file owner)");
            }
        }
        return r.vol.chmod(rel, mode);
    }
    Err("chmod is supported on AFS and ext4 mounted volumes")
}

/// Updates numeric `(uid, gid)` ownership on `AFS` and `ext4` volumes (requires Admin clearance).
pub fn chown(path: &str, uid: u32, gid: u32) -> Result<(), &'static str> {
    if !crate::security::can_write_system() {
        return Err("Administrator privileges required for chown");
    }
    let rel = trim_root(path);
    {
        let mut mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            return match &mut mounts[idx].vol {
                MountedVolume::Afs(v) => v.chown(sub, uid, gid),
                MountedVolume::Ext4(v) => v.chown(sub, uid, gid),
                MountedVolume::Fat(_) => Err("FAT does not store POSIX ownership"),
                MountedVolume::Ntfs(_) => Err("NTFS volume is mounted read-only"),
            };
        }
    }
    let mut root_afs = ROOT_AFS.lock();
    if let Some(ref mut r) = *root_afs {
        return r.vol.chown(rel, uid, gid);
    }
    Err("chown is supported on AFS and ext4 mounted volumes")
}

/// Returns detailed inode, POSIX mode, ownership, and filesystem metadata for `path`.
pub fn stat(path: &str, follow_symlink: bool) -> Result<VfsMetadata, &'static str> {
    let rel = trim_root(path);
    if rel.is_empty() {
        {
            let root_afs = ROOT_AFS.lock();
            if let Some(ref r) = *root_afs {
                return r.vol.stat("", follow_symlink);
            }
        }
        let kind = fat::mount_info()
            .map(|i| match i.fat_type {
                fat::FatType::Fat12 => FsKind::Fat12,
                fat::FatType::Fat16 => FsKind::Fat16,
                fat::FatType::Fat32 { .. } => FsKind::Fat32,
            })
            .unwrap_or(FsKind::RamFs);
        return Ok(VfsMetadata {
            kind: VfsNodeKind::Directory,
            size: 0,
            mode: 0o755,
            uid: 0,
            gid: 0,
            inode: 1,
            mtime_utc: 0,
            fs_kind: kind,
            symlink_target: None,
        });
    }

    {
        let mounts = MOUNTS.lock();
        if let Some((idx, sub)) = match_mount_locked(&mounts, rel) {
            return match &mounts[idx].vol {
                MountedVolume::Afs(v) => v.stat(sub, follow_symlink),
                MountedVolume::Fat(v) => v.stat(sub),
                MountedVolume::Ntfs(v) => v.stat(sub),
                MountedVolume::Ext4(v) => v.stat(sub, follow_symlink),
            };
        }
        if rel.eq_ignore_ascii_case("Volumes") {
            return Ok(VfsMetadata {
                kind: VfsNodeKind::Directory,
                size: mounts.len() as u64,
                mode: 0o755,
                uid: 0,
                gid: 0,
                inode: 0,
                mtime_utc: 0,
                fs_kind: FsKind::RamFs,
                symlink_target: None,
            });
        }
    }

    if is_ephemeral_temp(rel) {
        if ramfs::dir_exists(rel) {
            return Ok(VfsMetadata {
                kind: VfsNodeKind::Directory,
                size: 0,
                mode: 0o777,
                uid: 0,
                gid: 0,
                inode: 0,
                mtime_utc: 0,
                fs_kind: FsKind::RamFs,
                symlink_target: None,
            });
        }
        if let Some(b) = ramfs::read_file(rel) {
            return Ok(VfsMetadata {
                kind: VfsNodeKind::File,
                size: b.len() as u64,
                mode: 0o666,
                uid: 0,
                gid: 0,
                inode: 0,
                mtime_utc: 0,
                fs_kind: FsKind::RamFs,
                symlink_target: None,
            });
        }
    }

    {
        let root_afs = ROOT_AFS.lock();
        if let Some(ref r) = *root_afs {
            return r.vol.stat(rel, follow_symlink);
        }
    }

    let root_kind = fat::mount_info()
        .map(|i| match i.fat_type {
            fat::FatType::Fat12 => FsKind::Fat12,
            fat::FatType::Fat16 => FsKind::Fat16,
            fat::FatType::Fat32 { .. } => FsKind::Fat32,
        })
        .unwrap_or(FsKind::RamFs);

    if dir_exists(path) {
        return Ok(VfsMetadata {
            kind: VfsNodeKind::Directory,
            size: 0,
            mode: if is_write_protected(rel) { 0o555 } else { 0o755 },
            uid: 0,
            gid: 0,
            inode: 0,
            mtime_utc: 0,
            fs_kind: root_kind,
            symlink_target: None,
        });
    }
    let data = read_file(path)?;
    Ok(VfsMetadata {
        kind: VfsNodeKind::File,
        size: data.len() as u64,
        mode: if is_write_protected(rel) { 0o444 } else { 0o644 },
        uid: 0,
        gid: 0,
        inode: 0,
        mtime_utc: 0,
        fs_kind: root_kind,
        symlink_target: None,
    })
}

/// Formats POSIX mode bits (`0o755`, `VfsNodeKind`) into a Unix permission string (`drwxr-xr-x`).
pub fn format_mode_string(kind: VfsNodeKind, mode: u16) -> String {
    let mut s = String::with_capacity(10);
    s.push(match kind {
        VfsNodeKind::Directory => 'd',
        VfsNodeKind::Symlink => 'l',
        VfsNodeKind::File => '-',
    });
    for shift in [6, 3, 0] {
        let b = (mode >> shift) & 0o7;
        s.push(if (b & 4) != 0 { 'r' } else { '-' });
        s.push(if (b & 2) != 0 { 'w' } else { '-' });
        s.push(if (b & 1) != 0 { 'x' } else { '-' });
    }
    s
}

/// Explicitly flushes all mounted filesystems and root storage caches to persistent media.
pub fn sync() -> Result<(), &'static str> {
    let mut loopbacks: Vec<(String, Vec<u8>)> = Vec::new();
    {
        let mut mounts = MOUNTS.lock();
        for m in mounts.iter_mut() {
            match &mut m.vol {
                MountedVolume::Afs(v) => {
                    let _ = v.sync();
                }
                MountedVolume::Fat(v) => {
                    let _ = v.sync();
                }
                MountedVolume::Ext4(v) => {
                    let _ = v.sync();
                }
                MountedVolume::Ntfs(_) => {}
            }
            if let Some(lb) = m.vol.loopback_backing() {
                loopbacks.push(lb);
            }
        }
    }
    for (path, bytes) in loopbacks {
        let _ = write_file(&path, &bytes);
    }
    {
        let mut rec = RECOVERY_AFS.lock();
        if let Some(ref mut r) = *rec {
            let _ = r.vol.sync();
        }
    }
    {
        let mut root_afs = ROOT_AFS.lock();
        if let Some(ref mut r) = *root_afs {
            return r.vol.sync();
        }
    }
    fat::sync()
}

// ============================================================================
// Kernel-Internal Hidden Recovery Partition (`ARTAN_RECOVERY`) Accessors
// ============================================================================

/// Returns `true` when the hidden `ARTAN_RECOVERY` AFS partition is mounted.
#[inline]
pub fn recovery_available() -> bool {
    RECOVERY_AFS.lock().is_some()
}

/// Returns read-only capacity and identification metadata for the hidden Recovery partition.
pub fn recovery_info() -> Option<RecoveryVolumeInfo> {
    let rec = RECOVERY_AFS.lock();
    let r = rec.as_ref()?;
    let (total_bytes, free_bytes) = r.vol.capacity_bytes();
    let lbl = r.vol.volume_label().trim();
    Some(RecoveryVolumeInfo {
        label: if lbl.is_empty() {
            String::from("ARTAN_RECOVERY")
        } else {
            String::from(lbl)
        },
        source: r.source.clone(),
        total_bytes,
        free_bytes,
        summary: r.vol.summary_line(),
    })
}

fn recovery_create_dir_all_locked(vol: &mut AfsVolume, rel: &str) -> Result<(), &'static str> {
    let norm = normalize_rel_path(rel);
    if norm.is_empty() {
        return Ok(());
    }
    let mut acc = String::new();
    for seg in norm.split('/') {
        if seg.is_empty() {
            continue;
        }
        if !acc.is_empty() {
            acc.push('/');
        }
        acc.push_str(seg);
        if vol.stat(&acc, true).is_err() {
            vol.create_dir(&acc, 0, 0)?;
        }
    }
    Ok(())
}

/// Lists entries inside `rel` on the hidden `ARTAN_RECOVERY` volume.
pub fn recovery_list_dir(rel: &str) -> Result<Vec<VfsDirEntry>, &'static str> {
    let norm = normalize_rel_path(rel);
    let rec = RECOVERY_AFS.lock();
    let r = rec.as_ref().ok_or("Recovery partition not mounted")?;
    r.vol.list_dir(&norm)
}

/// Stats `rel` on the hidden `ARTAN_RECOVERY` volume.
pub fn recovery_stat(rel: &str) -> Result<VfsMetadata, &'static str> {
    let norm = normalize_rel_path(rel);
    let rec = RECOVERY_AFS.lock();
    let r = rec.as_ref().ok_or("Recovery partition not mounted")?;
    r.vol.stat(&norm, true)
}

/// Reads a file from the hidden `ARTAN_RECOVERY` volume.
pub fn recovery_read_file(rel: &str) -> Result<Vec<u8>, &'static str> {
    let norm = normalize_rel_path(rel);
    let rec = RECOVERY_AFS.lock();
    let r = rec.as_ref().ok_or("Recovery partition not mounted")?;
    r.vol.read_file(&norm)
}

/// Recursively creates `rel` directories on the hidden `ARTAN_RECOVERY` volume.
pub fn recovery_create_dir_all(rel: &str) -> Result<(), &'static str> {
    let mut rec = RECOVERY_AFS.lock();
    let r = rec.as_mut().ok_or("Recovery partition not mounted")?;
    recovery_create_dir_all_locked(&mut r.vol, rel)
}

/// Writes `data` to `rel` on the hidden `ARTAN_RECOVERY` volume (auto-creating parent directories).
pub fn recovery_write_file(rel: &str, data: &[u8]) -> Result<(), &'static str> {
    let norm = normalize_rel_path(rel);
    if norm.is_empty() {
        return Err("Invalid recovery file path");
    }
    let mut rec = RECOVERY_AFS.lock();
    let r = rec.as_mut().ok_or("Recovery partition not mounted")?;
    if let Some((parent, _)) = norm.rsplit_once('/') {
        if !parent.is_empty() {
            recovery_create_dir_all_locked(&mut r.vol, parent)?;
        }
    }
    r.vol.write_file(&norm, data, 0, 0)
}

/// Removes a file or empty directory at `rel` on the hidden `ARTAN_RECOVERY` volume.
pub fn recovery_remove(rel: &str) -> Result<(), &'static str> {
    let norm = normalize_rel_path(rel);
    if norm.is_empty() {
        return Err("Cannot remove recovery volume root");
    }
    let mut rec = RECOVERY_AFS.lock();
    let r = rec.as_mut().ok_or("Recovery partition not mounted")?;
    r.vol.remove(&norm)
}

/// Flushes WAL & block caches on the hidden `ARTAN_RECOVERY` volume.
pub fn recovery_sync() -> Result<(), &'static str> {
    let mut rec = RECOVERY_AFS.lock();
    let r = rec.as_mut().ok_or("Recovery partition not mounted")?;
    r.vol.sync()
}

/// Runs `fsck` on the hidden `ARTAN_RECOVERY` AFS volume.
pub fn recovery_fsck() -> Result<AfsFsckReport, &'static str> {
    let rec = RECOVERY_AFS.lock();
    let r = rec.as_ref().ok_or("Recovery partition not mounted")?;
    r.vol.fsck()
}

/// Converts Unix epoch seconds to `(year, month, day, hour, minute, second)` (Howard Hinnant algorithm).
fn epoch_secs_to_ymd_hms(epoch_secs: i64) -> (u16, u8, u8, u8, u8, u8) {
    let secs_per_day = 86_400i64;
    let days = epoch_secs.div_euclid(secs_per_day);
    let rem = epoch_secs.rem_euclid(secs_per_day) as u32;
    let hour = (rem / 3600) as u8;
    let minute = ((rem % 3600) / 60) as u8;
    let second = (rem % 60) as u8;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = (y + if m <= 2 { 1 } else { 0 }).clamp(1970, 9999) as u16;
    (year, m, d, hour, minute, second)
}

/// Returns the last-modified `(year, month, day, hour, minute, second)` of `path` if backed by disk.
pub fn modified_timestamp(path: &str) -> Option<(u16, u8, u8, u8, u8, u8)> {
    let rel = trim_root(path);
    if rel.is_empty() || is_ephemeral_temp(rel) {
        return None;
    }
    if let Ok(meta) = stat(path, true) {
        if meta.mtime_utc > 0 {
            let tz_secs = (rtc::now_local().tz_offset_mins as i64) * 60;
            return Some(epoch_secs_to_ymd_hms(meta.mtime_utc + tz_secs));
        }
    }
    if MOUNTS.lock().iter().any(|m| has_path_prefix(rel, &m.mount_rel)) {
        return None;
    }
    if ROOT_AFS.lock().is_some() {
        return None;
    }
    fat::modified_timestamp(rel)
}
