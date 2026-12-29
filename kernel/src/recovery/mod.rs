//! # Artan OS Kernel Recovery Environment & Safe Boot Tools (`kernel/src/recovery/mod.rs`)
//!
//! Kernel-resident (`Ring 0`) recovery & diagnostic subsystem completely independent of
//! Ring 3 `.artapp` applications or WindowManager state:
//! - **Boot Mode Manager (`/Data/System/boot_mode.cfg` + `F8`/`F9` early hotkeys)**
//! - **AFS & FAT16/FAT32 Filesystem Integrity Check & Repair (`run_fsck`)**
//! - **Package & Language Verification (`run_package_verification`)**
//! - **Hidden `ARTAN_RECOVERY` Backup, Restore, Repair & Factory Reset Integration**
//! - **Interactive Ring 0 Grid-Card Recovery Environment & CLI Shell (`ui::run_environment`)**

mod ui;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use artan_shared::artapp::{find_section, section_kind, verify_package};
use artan_shared::artloc::{is_artloc_path, parse_header, ARTLOC_FORMAT, SYSTEM_LANGUAGES_DIR};

use crate::crash::CRASH_LOG_DIR;
use crate::fs::{self, fat, VfsNodeKind};
use crate::io::inb;
use crate::memory;
use crate::serial_println;

pub use ui::run_environment;

/// Persistent boot mode configuration path (`mode=normal|safe|recovery`, `once=true|false`).
pub const BOOT_MODE_CFG_PATH: &str = crate::constants::PATH.CFG.BOOT_MODE;

/// Diagnostic output line tone constants (`0=normal`, `1=accent`, `2=ok`, `3=warn`, `4=error`).
pub const TONE_TEXT: u8 = 0;
pub const TONE_ACCENT: u8 = 1;
pub const TONE_OK: u8 = 2;
pub const TONE_WARN: u8 = 3;
pub const TONE_ERR: u8 = 4;

/// System boot profile selected prior to launching Artan UI Desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BootMode {
    Normal = 0,
    Safe = 1,
    Recovery = 2,
}

impl BootMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => crate::constants::SYSTEM.BOOT.MODE.NORMAL,
            Self::Safe => crate::constants::SYSTEM.BOOT.MODE.SAFE,
            Self::Recovery => crate::constants::SYSTEM.BOOT.MODE.RECOVERY,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => crate::constants::SYSTEM.BOOT.MODE.NORMAL_LABEL,
            Self::Safe => crate::constants::SYSTEM.BOOT.MODE.SAFE_LABEL,
            Self::Recovery => crate::constants::SYSTEM.BOOT.MODE.RECOVERY_LABEL,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        let bm = &crate::constants::SYSTEM.BOOT.MODE;
        if crate::constants::matches_any(s, bm.NORMAL_ALIASES) {
            Some(Self::Normal)
        } else if crate::constants::matches_any(s, bm.SAFE_ALIASES) {
            Some(Self::Safe)
        } else if crate::constants::matches_any(s, bm.RECOVERY_ALIASES) {
            Some(Self::Recovery)
        } else {
            None
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Safe,
            2 => Self::Recovery,
            _ => Self::Normal,
        }
    }
}

/// Action returned when leaving the interactive Ring 0 Kernel Recovery Environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryOutcome {
    NormalDesktop,
    SafeDesktop,
}

static ACTIVE_BOOT_MODE: AtomicU8 = AtomicU8::new(BootMode::Normal as u8);
static SAFE_MODE_FLAG: AtomicBool = AtomicBool::new(false);

/// Returns `true` when the system is currently operating in **Safe Boot Mode**.
#[inline]
pub fn is_safe_mode() -> bool {
    SAFE_MODE_FLAG.load(Ordering::Relaxed)
}

/// Explicitly toggles Safe Mode status (used when booting or transitioning out of Recovery).
pub fn set_safe_mode(enabled: bool) {
    SAFE_MODE_FLAG.store(enabled, Ordering::Relaxed);
    ACTIVE_BOOT_MODE.store(
        if enabled {
            BootMode::Safe as u8
        } else {
            BootMode::Normal as u8
        },
        Ordering::Relaxed,
    );
}

/// Returns the currently active [`BootMode`].
#[inline]
pub fn active_boot_mode() -> BootMode {
    BootMode::from_u8(ACTIVE_BOOT_MODE.load(Ordering::Relaxed))
}

/// Reads `/Data/System/boot_mode.cfg` and returns `(mode, once)`.
pub fn read_boot_mode_cfg() -> (BootMode, bool) {
    let bk = &crate::constants::SYSTEM.BOOT.KEY;
    let mut mode = BootMode::Normal;
    let mut once = false;
    if let Ok(bytes) = fs::read_file(BOOT_MODE_CFG_PATH) {
        if let Ok(txt) = core::str::from_utf8(&bytes) {
            for line in txt.lines() {
                if let Some((k, v)) = line.trim().split_once('=') {
                    let key = k.trim();
                    if key == bk.MODE {
                        if let Some(m) = BootMode::from_str(v) {
                            mode = m;
                        }
                    } else if key == bk.ONCE {
                        once = crate::constants::parse_bool_flag(v).unwrap_or(false);
                    }
                }
            }
        }
    }
    (mode, once)
}

/// Persists next boot mode (`normal`, `safe`, or `recovery`) and one-shot flag to `/Data/System/boot_mode.cfg`.
pub fn set_boot_mode_cfg(mode: BootMode, once: bool) -> Result<(), &'static str> {
    let bk = &crate::constants::SYSTEM.BOOT.KEY;
    let _ = fs::create_dir("/Data");
    let _ = fs::create_dir(crate::constants::PATH.DIR.DATA_SYSTEM);
    let body = format!(
        "# Artan OS Boot Mode Configuration\n{}={}\n{}={}\n",
        bk.MODE,
        mode.as_str(),
        bk.ONCE,
        if once {
            crate::constants::BOOL.TRUE
        } else {
            crate::constants::BOOL.FALSE
        }
    );
    fs::write_file(BOOT_MODE_CFG_PATH, body.as_bytes())?;
    let _ = fs::sync();
    serial_println!(
        "[RECOVERY] Saved {} -> mode='{}' once={}.",
        BOOT_MODE_CFG_PATH,
        mode.as_str(),
        once
    );
    Ok(())
}

/// Non-blockingly inspects PS/2 port `0x64`/`0x60` during early boot for `F8` (Safe) or `F9` (Recovery).
fn poll_early_boot_hotkey() -> Option<BootMode> {
    let mut detected = None;
    for _ in 0..8 {
        unsafe {
            let status = inb(0x64);
            if (status & 0x01) == 0 {
                break;
            }
            if (status & 0x20) != 0 {
                let _ = inb(0x60);
                continue;
            }
            let sc = inb(0x60);
            match sc {
                0x42 => detected = Some(BootMode::Safe),     // F8
                0x43 => detected = Some(BootMode::Recovery), // F9
                _ => {}
            }
        }
    }
    detected
}

/// Determines the startup [`BootMode`] from `/Data/System/boot_mode.cfg` and early `F8`/`F9` hotkeys.
///
/// Automatically clears non-normal boot entries upon consumption so subsequent reboots always
/// return to Normal Mode unless Safe Mode or Recovery is explicitly selected again.
pub fn init_boot_mode() -> BootMode {
    let (cfg_mode, once) = read_boot_mode_cfg();
    let hotkey = poll_early_boot_hotkey();
    let bflags = crate::ui::live_welcome::boot_flags();
    let uefi_forced = if (bflags & artan_shared::boot_flags::FORCE_RECOVERY) != 0 {
        Some(BootMode::Recovery)
    } else if (bflags & artan_shared::boot_flags::FORCE_SAFE_MODE) != 0 {
        Some(BootMode::Safe)
    } else {
        None
    };
    let chosen = uefi_forced.or(hotkey).unwrap_or(cfg_mode);

    if cfg_mode != BootMode::Normal {
        let _ = set_boot_mode_cfg(BootMode::Normal, false);
    }

    ACTIVE_BOOT_MODE.store(chosen as u8, Ordering::Relaxed);
    SAFE_MODE_FLAG.store(chosen == BootMode::Safe, Ordering::Relaxed);
    serial_println!(
        "[RECOVERY] Boot mode resolved -> '{}' (cfg='{}', once={}, hotkey={:?}, uefi={:?}).",
        chosen.as_str(),
        cfg_mode.as_str(),
        once,
        hotkey,
        uefi_forced
    );
    chosen
}

// ============================================================================
// Reusable Kernel Diagnostic & Repair Engines (Ring 0)
// ============================================================================

/// Runs a full AFS/FAT volume integrity audit + hidden Recovery check + Artan OS VFS skeleton check.
/// When `repair == true`, repairs FAT mirror mismatches, reclaims orphaned clusters, and recreates missing system folders.
pub fn run_fsck(repair: bool) -> Vec<(u8, String)> {
    let mut out = Vec::new();
    out.push((
        TONE_ACCENT,
        String::from(if repair {
            "=== Artan OS Filesystem Check & Repair (fsck --repair) ==="
        } else {
            "=== Artan OS Filesystem Integrity Check (fsck read-only) ==="
        }),
    ));

    if fs::is_root_afs() {
        match fs::fsck_afs("/") {
            Ok(rep) => {
                out.push((
                    TONE_TEXT,
                    format!(
                        "Root Volume: Artan File System (AFS) | Superblock: {} | Backup SB: {}",
                        if rep.superblock_ok { "OK" } else { "CORRUPT" },
                        if rep.backup_superblock_ok { "OK" } else { "WARN" }
                    ),
                ));
                out.push((
                    TONE_TEXT,
                    format!(
                        "WAL Journal : {} | Inodes checked: {} ({} corrupt)",
                        if rep.journal_replayed { "Replayed" } else { "Clean" },
                        rep.inodes_checked,
                        rep.corrupt_inodes
                    ),
                ));
                out.push((
                    if rep.free_blocks_reported == rep.free_blocks_actual {
                        TONE_OK
                    } else {
                        TONE_WARN
                    },
                    format!(
                        "Blocks      : {} used verified | Free: {} reported / {} actual",
                        rep.used_blocks_verified,
                        rep.free_blocks_reported,
                        rep.free_blocks_actual
                    ),
                ));
                out.push((
                    if rep.ok { TONE_OK } else { TONE_WARN },
                    if rep.ok {
                        String::from("[OK] Native AFS root volume passed integrity checks.")
                    } else {
                        String::from("[WARN] AFS anomalies detected; inspect superblock/bitmap.")
                    },
                ));
            }
            Err(err) => {
                out.push((TONE_ERR, format!("[ERROR] Native AFS audit failed: {}", err)));
            }
        }
        if fs::recovery_available() {
            match fs::recovery_fsck() {
                Ok(rrep) => {
                    out.push((
                        if rrep.ok { TONE_OK } else { TONE_WARN },
                        format!(
                            "Recovery AFS: {} (SB={} Bkp={} Inodes={} Err={})",
                            if rrep.ok { "OK" } else { "WARN" },
                            if rrep.superblock_ok { "OK" } else { "BAD" },
                            if rrep.backup_superblock_ok { "OK" } else { "WARN" },
                            rrep.inodes_checked,
                            rrep.corrupt_inodes
                        ),
                    ));
                }
                Err(err) => {
                    out.push((
                        TONE_WARN,
                        format!("[WARN] Hidden Recovery AFS fsck failed: {}", err),
                    ));
                }
            }
        }
    } else {
        match fat::audit_and_repair(repair) {
            Ok(rep) => {
                let total_mib =
                    ((rep.total_clusters as u64) * (rep.bytes_per_cluster as u64)) / (1024 * 1024);
                let free_mib =
                    ((rep.free_clusters as u64) * (rep.bytes_per_cluster as u64)) / (1024 * 1024);
                out.push((
                    TONE_TEXT,
                    format!(
                        "Volume: '{}' ({}) | Cluster: {} B | Free: {} / {} MiB",
                        rep.volume_label, rep.fat_kind, rep.bytes_per_cluster, free_mib, total_mib
                    ),
                ));
                out.push((
                    TONE_TEXT,
                    format!(
                        "Scanned: {} directories, {} files | Clusters: {} used, {} free, {} bad",
                        rep.dirs_checked,
                        rep.files_checked,
                        rep.allocated_clusters,
                        rep.free_clusters,
                        rep.bad_clusters
                    ),
                ));
                out.push((
                    if rep.fat_mirror_mismatches == 0
                        || rep.fat_mirror_mismatches == rep.fat_mirrors_repaired
                    {
                        TONE_OK
                    } else {
                        TONE_WARN
                    },
                    format!(
                        "FAT1/FAT2 Mirrors : {} mismatch(es) ({} repaired)",
                        rep.fat_mirror_mismatches, rep.fat_mirrors_repaired
                    ),
                ));
                out.push((
                    if rep.broken_chains == 0 && rep.cross_linked_clusters == 0 {
                        TONE_OK
                    } else {
                        TONE_ERR
                    },
                    format!(
                        "Cluster Chains    : {} broken, {} cross-linked",
                        rep.broken_chains, rep.cross_linked_clusters
                    ),
                ));
                out.push((
                    if rep.orphaned_clusters == 0
                        || rep.orphaned_clusters == rep.orphaned_reclaimed
                    {
                        TONE_OK
                    } else {
                        TONE_WARN
                    },
                    format!(
                        "Orphaned Clusters : {} detected ({} reclaimed)",
                        rep.orphaned_clusters, rep.orphaned_reclaimed
                    ),
                ));
                out.push((
                    if rep.is_healthy() { TONE_OK } else { TONE_WARN },
                    if rep.is_healthy() {
                        String::from("[OK] FAT volume structure passed integrity checks.")
                    } else {
                        String::from("[WARN] Anomalies detected; run 'fsck repair' to repair disk.")
                    },
                ));
            }
            Err(err) => {
                out.push((TONE_ERR, format!("[ERROR] FAT volume audit failed: {}", err)));
            }
        }
    }

    const REQUIRED_DIRS: &[&str] = &[
        "/Artan",
        "/Artan/Users",
        "/Artan/Apps",
        "/Data",
        "/Data/Artan",
        "/Data/Logs",
        "/Data/Logs/System",
        "/Data/System",
        "/System/Logs",
    ];
    let mut missing = 0u32;
    let mut recreated = 0u32;
    for dir in REQUIRED_DIRS {
        if !fs::dir_exists(dir) {
            missing += 1;
            if repair && fs::create_dir(dir).is_ok() {
                recreated += 1;
            }
        }
    }
    if missing == 0 {
        out.push((
            TONE_OK,
            format!(
                "[OK] All {} core Artan OS directories present.",
                REQUIRED_DIRS.len()
            ),
        ));
    } else if repair {
        let _ = fs::sync();
        out.push((
            TONE_OK,
            format!(
                "[REPAIRED] Recreated {}/{} missing core directories.",
                recreated, missing
            ),
        ));
    } else {
        out.push((
            TONE_WARN,
            format!(
                "[WARN] {} core directories missing (run 'fsck repair').",
                missing
            ),
        ));
    }

    serial_println!(
        "[RECOVERY] fsck(repair={}) finished ({} lines).",
        repair,
        out.len()
    );
    out
}

/// CRC32-verifies every `.artapp` package in `/System/Apps` & `/Artan/Apps` and checks `/System/Languages/*.artloc`.
pub fn run_package_verification() -> Vec<(u8, String)> {
    let mut out = Vec::new();
    out.push((
        TONE_ACCENT,
        String::from("=== Artan OS Package (.artapp) & Locale (.artloc) Verification ==="),
    ));

    let mut ok_pkgs = 0u32;
    let mut bad_pkgs = 0u32;
    for dir in ["/System/Apps", "/Artan/Apps"] {
        match fs::list_dir(dir) {
            Ok(entries) => {
                for ent in entries {
                    if ent.kind != VfsNodeKind::File
                        || !crate::task::artapp::is_artapp_path(&ent.name)
                    {
                        continue;
                    }
                    let path = format!("{}/{}", dir, ent.name);
                    match fs::read_file(&path) {
                        Ok(bytes) => match verify_package(&bytes) {
                            Ok(hdr) => {
                                let has_loc = find_section(&bytes, section_kind::LOCALES).is_some();
                                ok_pkgs += 1;
                                out.push((
                                    TONE_OK,
                                    format!(
                                        "  [OK]  {:<32} ({} B, {} sec, CRC=0x{:08X}{})",
                                        path,
                                        hdr.total_size,
                                        hdr.section_count,
                                        hdr.payload_crc32,
                                        if has_loc { ", +loc" } else { "" }
                                    ),
                                ));
                            }
                            Err(e) => {
                                bad_pkgs += 1;
                                out.push((TONE_ERR, format!("  [BAD] {} -> {}", path, e)));
                            }
                        },
                        Err(e) => {
                            bad_pkgs += 1;
                            out.push((TONE_ERR, format!("  [ERR] {} -> {}", path, e)));
                        }
                    }
                }
            }
            Err(_) => {
                out.push((TONE_WARN, format!("  [WARN] Directory '{}' not found.", dir)));
            }
        }
    }

    let mut ok_loc = 0u32;
    let mut bad_loc = 0u32;
    if let Ok(entries) = fs::list_dir(SYSTEM_LANGUAGES_DIR) {
        for ent in entries {
            if ent.kind != VfsNodeKind::File || !is_artloc_path(&ent.name) {
                continue;
            }
            let path = format!("{}/{}", SYSTEM_LANGUAGES_DIR, ent.name);
            if let Ok(bytes) = fs::read_file(&path) {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    let hdr = parse_header(txt);
                    if hdr.format == ARTLOC_FORMAT && !hdr.locale.is_empty() {
                        ok_loc += 1;
                        out.push((
                            TONE_OK,
                            format!("  [LOC] {:<32} ({} / {})", path, hdr.locale, hdr.name),
                        ));
                    } else {
                        bad_loc += 1;
                        out.push((TONE_WARN, format!("  [LOC] {} (invalid header)", path)));
                    }
                } else {
                    bad_loc += 1;
                    out.push((TONE_ERR, format!("  [LOC] {} (invalid UTF-8)", path)));
                }
            }
        }
    }

    let tone = if bad_pkgs == 0 && bad_loc == 0 {
        TONE_OK
    } else {
        TONE_ERR
    };
    out.push((
        tone,
        format!(
            "Summary: {} valid / {} corrupt .artapp | {} valid / {} invalid .artloc",
            ok_pkgs, bad_pkgs, ok_loc, bad_loc
        ),
    ));
    out
}

/// Resets desktop, effects, font, clock, and shortcut configs to clean defaults AND disables all autostart apps.
/// User files under `/Artan/Users` are never modified.
pub fn reset_ui_and_autostart() -> Vec<(u8, String)> {
    let mut out = Vec::new();
    out.push((
        TONE_ACCENT,
        String::from("=== Resetting Artan UI Configs & Disabling Autostart ==="),
    ));

    let targets = [
        "/Data/System/desktop.cfg",
        "/Data/System/effects.cfg",
        "/Data/System/font.cfg",
        "/Data/System/clock.cfg",
        "/Data/Artan/desktop_icons.cfg",
    ];
    let mut removed = 0u32;
    for p in targets {
        if fs::remove(p).is_ok() {
            removed += 1;
            out.push((TONE_OK, format!("  [RESET] Removed {}", p)));
        }
    }

    let disabled_count = disable_all_autostart();
    out.push((
        TONE_OK,
        format!(
            "  [AUTOSTART] Disabled {} startup entry(ies) in /Data/System/autostart.cfg",
            disabled_count
        ),
    ));
    let _ = fs::sync();
    out.push((
        TONE_OK,
        format!(
            "[OK] Reset {} config file(s); /Artan/Users files preserved intact.",
            removed
        ),
    ));
    serial_println!(
        "[RECOVERY] Reset {} UI config(s) & disabled {} autostart entries.",
        removed,
        disabled_count
    );
    out
}

/// Marks every entry in `/Data/System/autostart.cfg` as `disabled` and returns the entry count.
pub fn disable_all_autostart() -> usize {
    let mut entries = crate::task::autostart::load_entries();
    let count = entries.len();
    for e in &mut entries {
        e.enabled = false;
    }
    let _ = crate::task::autostart::save_entries(&entries);
    count
}

pub(super) fn count_crash_logs() -> usize {
    fs::list_dir(CRASH_LOG_DIR)
        .map(|v| {
            v.iter()
                .filter(|e| e.kind == VfsNodeKind::File && crate::crash::is_crash_log_file(&e.name))
                .count()
        })
        .unwrap_or(0)
}

/// Lists all saved crash dumps (`crash*`) in `/Data/Logs/System` with sizes and summary headers.
pub fn list_crash_logs() -> Vec<(u8, String)> {
    let mut out = Vec::new();
    out.push((
        TONE_ACCENT,
        format!("=== Crash Logs ({}/crash*) ===", CRASH_LOG_DIR),
    ));
    match fs::list_dir(CRASH_LOG_DIR) {
        Ok(entries) => {
            let files: Vec<_> = entries
                .into_iter()
                .filter(|e| e.kind == VfsNodeKind::File && crate::crash::is_crash_log_file(&e.name))
                .collect();
            if files.is_empty() {
                out.push((
                    TONE_OK,
                    String::from("  No crash logs recorded — system is clean!"),
                ));
            } else {
                for ent in files.iter().take(12) {
                    let full = format!("{}/{}", CRASH_LOG_DIR, ent.name);
                    let mut reason = String::new();
                    if let Ok(bytes) = fs::read_file(&full) {
                        if let Ok(txt) = core::str::from_utf8(&bytes) {
                            for line in txt.lines() {
                                if let Some(r) = line.strip_prefix("Reason") {
                                    reason = String::from(
                                        r.trim_start_matches(|c| c == ':' || c == ' '),
                                    );
                                    break;
                                }
                            }
                        }
                    }
                    out.push((
                        TONE_WARN,
                        format!("  {:<28} ({:>4} B) {}", ent.name, ent.size, reason),
                    ));
                }
                out.push((
                    TONE_TEXT,
                    format!(
                        "Total: {} crash log(s). Use Recovery Shell 'crash-cat <name>' or 'crash-clear'.",
                        files.len()
                    ),
                ));
            }
        }
        Err(_) => {
            out.push((TONE_OK, String::from("  Crash log directory is empty.")));
        }
    }
    out
}

/// Deletes all `crash*` dump files under `/Data/Logs/System` and returns how many were removed.
pub fn clear_crash_logs() -> usize {
    let mut removed = 0usize;
    if let Ok(entries) = fs::list_dir(CRASH_LOG_DIR) {
        for ent in entries {
            if ent.kind == VfsNodeKind::File && crate::crash::is_crash_log_file(&ent.name) {
                let path = format!("{}/{}", CRASH_LOG_DIR, ent.name);
                if fs::remove(&path).is_ok() {
                    removed += 1;
                }
            }
        }
        let _ = fs::sync();
    }
    removed
}

/// Restores the default `artan` (Admin, password `artan`) and `guest` accounts.
pub fn restore_default_admin() -> Vec<(u8, String)> {
    crate::security::reset_to_defaults();
    vec![
        (
            TONE_ACCENT,
            String::from("=== Default System User Accounts Restored ==="),
        ),
        (
            TONE_OK,
            String::from("  [OK] Restored 'artan' (Administrator, password: artan)"),
        ),
        (
            TONE_OK,
            String::from("  [OK] Restored 'guest' (Standard User, empty password)"),
        ),
    ]
}

/// Collects a compact multi-line health summary for status cards and `recovery status`.
pub fn health_summary_lines() -> Vec<(u8, String)> {
    let mut out = Vec::new();
    let pmm = memory::pmm::stats();
    let heap = memory::heap::stats();
    let used_ram_mib = (pmm.used_frames * 4) / 1024;
    let total_ram_mib = (pmm.usable_frames * 4) / 1024;
    let (cfg_mode, cfg_once) = read_boot_mode_cfg();

    out.push((
        TONE_ACCENT,
        format!(
            "Boot Mode : {}  |  Next Cfg: {}{}",
            active_boot_mode().label(),
            cfg_mode.as_str(),
            if cfg_once { " (once)" } else { "" }
        ),
    ));
    out.push((
        TONE_TEXT,
        format!(
            "Memory    : {} / {} MiB RAM  |  Heap: {} / {} KiB",
            used_ram_mib,
            total_ram_mib,
            heap.used_bytes / 1024,
            heap.total_bytes / 1024
        ),
    ));

    if fs::is_root_afs() {
        if let Some(root_m) = fs::list_mounts().into_iter().find(|m| m.mount_point == "/") {
            let free_mib = root_m.free_bytes / (1024 * 1024);
            let tot_mib = root_m.total_bytes / (1024 * 1024);
            out.push((
                TONE_OK,
                format!(
                    "Storage   : AFS '{}' ({} / {} MiB free)",
                    root_m.label, free_mib, tot_mib
                ),
            ));
        } else {
            out.push((TONE_OK, String::from("Storage   : Native AFS '/' mounted")));
        }
    } else if let Some(fi) = fat::mount_info() {
        let free_mib = ((fi.free_clusters as u64) * (fi.bytes_per_cluster as u64)) / (1024 * 1024);
        let tot_mib = ((fi.total_clusters as u64) * (fi.bytes_per_cluster as u64)) / (1024 * 1024);
        out.push((
            TONE_OK,
            format!(
                "Storage   : AHCI FAT '{}' ({} / {} MiB free)",
                fi.volume_label, free_mib, tot_mib
            ),
        ));
    } else {
        out.push((
            TONE_ERR,
            String::from("Storage   : Storage NOT MOUNTED (RamOnly)"),
        ));
    }

    let rec_st = crate::backup::recovery_status();
    if rec_st.mounted {
        let free_mib = rec_st.free_bytes / (1024 * 1024);
        let tot_mib = rec_st.total_bytes / (1024 * 1024);
        out.push((
            TONE_OK,
            format!(
                "Recovery  : Hidden AFS '{}' ({}/{} MiB free, {} snap(s), factory={})",
                rec_st.label,
                free_mib,
                tot_mib,
                rec_st.snapshot_count,
                if rec_st.factory.present { "OK" } else { "MISSING" }
            ),
        ));
    } else {
        out.push((
            TONE_WARN,
            String::from("Recovery  : Hidden ARTAN_RECOVERY partition not present"),
        ));
    }

    let pkgs = crate::task::artapp::installed_apps().len();
    let locs = crate::i18n::available_locales().len();
    let crashes = count_crash_logs();
    let autostart_on = crate::task::autostart::load_entries()
        .iter()
        .filter(|e| e.enabled)
        .count();

    out.push((
        TONE_TEXT,
        format!(
            "Packages  : {} .artapp  |  {} .artloc ({})  |  Autostart: {}",
            pkgs,
            locs,
            crate::i18n::active_code(),
            autostart_on
        ),
    ));
    out.push((
        if crashes == 0 { TONE_OK } else { TONE_WARN },
        format!(
            "Stability : {} saved crash dump(s) in {}",
            crashes, CRASH_LOG_DIR
        ),
    ));
    out
}

pub(super) fn storage_overview_lines() -> Vec<(u8, String)> {
    let mut out = Vec::new();
    out.push((
        TONE_ACCENT,
        String::from("=== Mounted Filesystems & Hidden Recovery Partition ==="),
    ));
    let mounts = fs::list_mounts();
    for m in &mounts {
        let free_mib = m.free_bytes / (1024 * 1024);
        let tot_mib = m.total_bytes / (1024 * 1024);
        out.push((
            TONE_OK,
            format!(
                "  {:<18} [{:<5}] '{}' ({}/{} MiB free, {})",
                m.mount_point,
                m.fs_kind.name(),
                m.label,
                free_mib,
                tot_mib,
                if m.writable { "R/W" } else { "RO" }
            ),
        ));
    }
    let rec = crate::backup::recovery_status();
    if rec.mounted {
        out.push((
            TONE_ACCENT,
            format!(
                "  [HIDDEN] {} [AFS] '{}' ({}/{} MiB free)",
                rec.source,
                rec.label,
                rec.free_bytes / (1024 * 1024),
                rec.total_bytes / (1024 * 1024)
            ),
        ));
        out.push((
            if rec.factory.present { TONE_OK } else { TONE_WARN },
            format!(
                "  Factory: {} (v{}, {} files, {} KiB)",
                if rec.factory.present { "READY" } else { "MISSING" },
                rec.factory.version,
                rec.factory.files,
                rec.factory.bytes / 1024
            ),
        ));
    } else {
        out.push((
            TONE_WARN,
            String::from("  [HIDDEN] ARTAN_RECOVERY partition not detected."),
        ));
    }
    out
}

pub(super) fn backup_overview_lines(
    snaps: &[crate::backup::SnapshotInfo],
    selected_idx: usize,
) -> Vec<(u8, String)> {
    let mut out = Vec::new();
    let st = crate::backup::recovery_status();
    out.push((
        TONE_ACCENT,
        String::from("=== Hidden ARTAN_RECOVERY Backup & Reset Status ==="),
    ));
    if !st.mounted {
        out.push((
            TONE_ERR,
            String::from("[ERROR] Hidden ARTAN_RECOVERY partition is not mounted."),
        ));
        return out;
    }
    out.push((
        TONE_OK,
        format!(
            "Partition : {} ({}) | Free: {} / {} MiB",
            st.label,
            st.source,
            st.free_bytes / (1024 * 1024),
            st.total_bytes / (1024 * 1024)
        ),
    ));
    out.push((
        if st.factory.present { TONE_OK } else { TONE_WARN },
        format!(
            "Factory   : {} (v{}, {} files, {} KiB)",
            if st.factory.present { "Ready" } else { "Missing" },
            st.factory.version,
            st.factory.files,
            st.factory.bytes / 1024
        ),
    ));
    if let Some(ref op) = st.pending_op {
        out.push((
            TONE_WARN,
            format!("Pending   : {} (target='{}')", op.kind.as_str(), op.target),
        ));
    }
    out.push((
        TONE_ACCENT,
        format!("Saved Restore Points ({}):", snaps.len()),
    ));
    if snaps.is_empty() {
        out.push((
            TONE_TEXT,
            String::from("  (None saved yet — select [1] or [2] to create a restore point)"),
        ));
    } else {
        for (i, s) in snaps.iter().take(10).enumerate() {
            let mark = if i == selected_idx { ">" } else { " " };
            out.push((
                if i == selected_idx { TONE_OK } else { TONE_TEXT },
                format!(
                    "{} {} [{}] {} ({} files, {} KiB) - {}",
                    mark,
                    s.id,
                    s.scope.as_str(),
                    s.created,
                    s.file_count,
                    s.total_bytes / 1024,
                    s.name
                ),
            ));
        }
    }
    out
}

pub(super) fn latest_crash_dump_lines() -> Vec<(u8, String)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::list_dir(CRASH_LOG_DIR) else {
        out.push((TONE_OK, String::from("No crash logs directory found.")));
        return out;
    };
    let mut files: Vec<String> = entries
        .into_iter()
        .filter(|e| e.kind == VfsNodeKind::File && crate::crash::is_crash_log_file(&e.name))
        .map(|e| e.name)
        .collect();
    files.sort();
    let Some(newest) = files.pop() else {
        out.push((
            TONE_OK,
            String::from("No saved crash dumps — system is healthy."),
        ));
        return out;
    };
    let full = format!("{}/{}", CRASH_LOG_DIR, newest);
    out.push((TONE_ACCENT, format!("=== Latest Crash Dump: {} ===", newest)));
    match fs::read_file(&full) {
        Ok(bytes) => {
            let txt = core::str::from_utf8(&bytes).unwrap_or("<binary>");
            for line in txt.lines().take(24) {
                let tone = if line.starts_with("Reason") || line.contains("PANIC") {
                    TONE_ERR
                } else if line.starts_with("RIP") || line.starts_with("RSP") {
                    TONE_WARN
                } else {
                    TONE_TEXT
                };
                out.push((tone, String::from(line)));
            }
        }
        Err(e) => {
            out.push((TONE_ERR, format!("Failed to read {}: {}", full, e)));
        }
    }
    out
}

pub(super) fn boot_and_ops_log_lines() -> Vec<(u8, String)> {
    let mut out = Vec::new();
    out.push((TONE_ACCENT, String::from("=== /System/Logs/boot.log ===")));
    match fs::read_file("/System/Logs/boot.log") {
        Ok(bytes) => {
            let txt = core::str::from_utf8(&bytes).unwrap_or("");
            for l in txt.lines().take(12) {
                out.push((TONE_TEXT, String::from(l)));
            }
        }
        Err(_) => out.push((TONE_WARN, String::from("  (boot.log not found)"))),
    }
    out.push((
        TONE_ACCENT,
        String::from("=== /System/Logs/recovery_ops.log (recent) ==="),
    ));
    match fs::read_file("/System/Logs/recovery_ops.log") {
        Ok(bytes) => {
            let txt = core::str::from_utf8(&bytes).unwrap_or("");
            let all: Vec<&str> = txt.lines().collect();
            let start = all.len().saturating_sub(8);
            for l in &all[start..] {
                out.push((TONE_OK, String::from(*l)));
            }
        }
        Err(_) => out.push((
            TONE_TEXT,
            String::from("  (No recovery/backup operations recorded yet)"),
        )),
    }
    out
}

pub(super) fn run_os_detect_and_sync_lines() -> Vec<(u8, String)> {
    let mut out = Vec::new();
    out.push((
        TONE_ACCENT,
        String::from("=== OS Detector Scan & UEFI Boot Menu Sync ==="),
    ));
    let report = crate::os_detector::scan_all();
    out.push((
        TONE_TEXT,
        format!(
            "Scanned {} partition(s) ({} ESP), discovered {} OS entry(ies):",
            report.partitions_scanned,
            report.esp_partitions_scanned,
            report.entries.len()
        ),
    ));
    for (idx, ent) in report.entries.iter().enumerate() {
        out.push((
            if ent.uefi_bootable { TONE_OK } else { TONE_WARN },
            format!(
                "  [{}] {:<24} ({:<7}) {} [{}]",
                idx + 1,
                ent.name,
                ent.kind.label(),
                ent.boot_path,
                ent.partition
            ),
        ));
    }
    match crate::os_detector::sync_to_esp() {
        Ok(msg) => out.push((TONE_OK, format!("[OK] {}", msg))),
        Err(err) => out.push((TONE_WARN, format!("[WARN] ESP sync: {}", err))),
    }
    out
}

pub(super) fn run_selftest_lines() -> Vec<(u8, String)> {
    let mut out = Vec::new();
    out.push((
        TONE_ACCENT,
        String::from("=== Artan OS Storage & Crypto Self-Tests ==="),
    ));
    let (afs_ok, vault_ok) = fs::run_storage_selftests();
    out.push((
        if afs_ok { TONE_OK } else { TONE_ERR },
        format!(
            "  AFS WAL Replay / Extents / POSIX / fsck : {}",
            if afs_ok { "PASS" } else { "FAIL" }
        ),
    ));
    out.push((
        if vault_ok { TONE_OK } else { TONE_ERR },
        format!(
            "  Home Vault ChaCha20-Poly1305 + PBKDF2   : {}",
            if vault_ok { "PASS" } else { "FAIL" }
        ),
    ));
    out
}
