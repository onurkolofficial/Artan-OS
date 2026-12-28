//! # Artan OS Kernel Recovery Environment & Safe Boot Tools (`kernel/src/recovery.rs`)
//!
//! Phase 15A kernel-resident (`Ring 0`) recovery & diagnostic subsystem completely
//! independent of Ring 3 `.artapp` applications, desktop configs, or TrueType fonts.
//!
//! ## Capabilities
//! - **Boot Mode Manager (`/Data/System/boot_mode.cfg` + `F8`/`F9` early hotkeys):**
//!   Supports `Normal`, `Safe` (no autostart, minimal graphics, safe desktop defaults),
//!   and `Recovery` (pre-desktop Ring 0 recovery environment), including `once=true`
//!   one-shot reboot flags.
//! - **FAT16/FAT32 Filesystem Integrity Check & Repair (`run_fsck`):**
//!   Wraps [`crate::fs::fat::audit_and_repair`] (FAT1/FAT2 mirror verification & resync,
//!   cluster chain walk, cycle/cross-link detection, orphaned cluster reclamation) plus
//!   core Artan OS VFS skeleton directory restoration.
//! - **Package & Language Verification (`run_package_verification`):**
//!   Runs full IEEE 802.3 CRC32 verification (`artan_shared::artapp::verify_package`)
//!   on every `.artapp` under `/System/Apps` & `/Artan/Apps`, plus `.artloc` validation
//!   under `/System/Languages`.
//! - **Configuration, Autostart & Account Recovery:**
//!   Safe UI/desktop config reset, global autostart disable, crash dump inspection/clearing,
//!   and default Admin account restoration (`artan` / `artan`) without touching `/Artan/Users`.
//! - **Interactive Ring 0 Recovery Environment & Recovery Shell (`run_environment`):**
//!   Flicker-free double-buffered GOP framebuffer UI with keyboard-driven menu (`1`–`9`, `0`,
//!   arrows, `Enter`) and a built-in Ring 0 `recovery>` CLI shell.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use artan_shared::artapp::{find_section, section_kind, verify_package};
use artan_shared::artloc::{is_artloc_path, parse_header, ARTLOC_FORMAT, SYSTEM_LANGUAGES_DIR};
use artan_shared::{FramebufferInfo, PixelFormat};

use crate::arch::{self, power};
use crate::crash::CRASH_LOG_DIR;
use crate::drivers::keyboard::{self, KEY_DOWN, KEY_F8, KEY_F9, KEY_UP};
use crate::drivers::{rtc, timer};
use crate::font::{glyph_16_for, GLYPH_HEIGHT_16, GLYPH_WIDTH};
use crate::framebuffer::RgbColor;
use crate::fs::{self, fat, VfsNodeKind};
use crate::io::inb;
use crate::memory;
use crate::serial_println;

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
        "# Artan OS Boot Mode Configuration (Phase 15A)\n{}={}\n{}={}\n",
        bk.MODE,
        mode.as_str(),
        bk.ONCE,
        if once { crate::constants::BOOL.TRUE } else { crate::constants::BOOL.FALSE }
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
                // Mouse byte — ignore cleanly.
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
/// Automatically clears `once=true` one-shot entries so the subsequent reboot returns to normal boot.
pub fn init_boot_mode() -> BootMode {
    let (cfg_mode, once) = read_boot_mode_cfg();
    let hotkey = poll_early_boot_hotkey();
    let chosen = hotkey.unwrap_or(cfg_mode);

    if once && cfg_mode != BootMode::Normal {
        let _ = set_boot_mode_cfg(BootMode::Normal, false);
    }

    ACTIVE_BOOT_MODE.store(chosen as u8, Ordering::Relaxed);
    SAFE_MODE_FLAG.store(chosen == BootMode::Safe, Ordering::Relaxed);
    serial_println!(
        "[RECOVERY] Boot mode resolved -> '{}' (cfg='{}', once={}, hotkey={:?}).",
        chosen.as_str(),
        cfg_mode.as_str(),
        once,
        hotkey
    );
    chosen
}

// ============================================================================
// Reusable Kernel Diagnostic & Repair Engines (Ring 0)
// ============================================================================

/// Runs a full FAT16/FAT32 volume integrity audit + Artan OS VFS skeleton verification.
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
    } else {
        match fat::audit_and_repair(repair) {
            Ok(rep) => {
                let total_mib = ((rep.total_clusters as u64) * (rep.bytes_per_cluster as u64)) / (1024 * 1024);
                let free_mib = ((rep.free_clusters as u64) * (rep.bytes_per_cluster as u64)) / (1024 * 1024);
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
                    if rep.fat_mirror_mismatches == 0 || rep.fat_mirror_mismatches == rep.fat_mirrors_repaired {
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
                    if rep.orphaned_clusters == 0 || rep.orphaned_clusters == rep.orphaned_reclaimed {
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

    // Verify core writable Artan OS VFS skeleton directories.
    const REQUIRED_DIRS: &[&str] = &[
        "/Artan",
        "/Artan/Users",
        "/Artan/Apps",
        "/Data",
        "/Data/Artan",
        "/Data/Logs",
        "/Data/Logs/crashes",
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
            format!("[OK] All {} core Artan OS directories present.", REQUIRED_DIRS.len()),
        ));
    } else if repair {
        let _ = fs::sync();
        out.push((
            TONE_OK,
            format!("[REPAIRED] Recreated {}/{} missing core directories.", recreated, missing),
        ));
    } else {
        out.push((
            TONE_WARN,
            format!("[WARN] {} core directories missing (run 'fsck repair').", missing),
        ));
    }

    serial_println!("[RECOVERY] fsck(repair={}) finished ({} lines).", repair, out.len());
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
                    if ent.kind != VfsNodeKind::File || !crate::task::artapp::is_artapp_path(&ent.name) {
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

    // Verify `.artloc` language packs.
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
                out.push((TONE_OK, String::from("  No crash logs recorded — system is clean!")));
            } else {
                for ent in files.iter().take(12) {
                    let full = format!("{}/{}", CRASH_LOG_DIR, ent.name);
                    let mut reason = String::new();
                    if let Ok(bytes) = fs::read_file(&full) {
                        if let Ok(txt) = core::str::from_utf8(&bytes) {
                            for line in txt.lines() {
                                if let Some(r) = line.strip_prefix("Reason") {
                                    reason = String::from(r.trim_start_matches(|c| c == ':' || c == ' '));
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

    if let Some(fi) = fat::mount_info() {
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
        out.push((TONE_ERR, String::from("Storage   : AHCI FAT NOT MOUNTED (RamOnly)")));
    }

    let pkgs = crate::task::artapp::installed_apps().len();
    let locs = crate::i18n::available_locales().len();
    let crashes = fs::list_dir(CRASH_LOG_DIR)
        .map(|v| {
            v.iter()
                .filter(|e| e.kind == VfsNodeKind::File && crate::crash::is_crash_log_file(&e.name))
                .count()
        })
        .unwrap_or(0);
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

// ============================================================================
// Flicker-Free Ring 0 GOP Framebuffer Renderer (Zero WindowManager Dependence)
// ============================================================================

struct RecoveryFb {
    info: FramebufferInfo,
    w: i32,
    h: i32,
    buf: Vec<u32>,
}

impl RecoveryFb {
    fn new(info: FramebufferInfo) -> Self {
        let w = info.width as i32;
        let h = info.height as i32;
        Self {
            info,
            w,
            h,
            buf: vec![0u32; (w as usize) * (h as usize)],
        }
    }

    #[inline]
    fn encode(&self, c: RgbColor) -> u32 {
        let r = (c.0 >> 16) & 0xFF;
        let g = (c.0 >> 8) & 0xFF;
        let b = c.0 & 0xFF;
        match self.info.pixel_format {
            PixelFormat::Rgb => (b << 16) | (g << 8) | r,
            PixelFormat::Bgr | PixelFormat::Unknown => c.0,
        }
    }

    fn clear(&mut self, c: RgbColor) {
        let px = self.encode(c);
        self.buf.fill(px);
    }

    fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: RgbColor) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(self.w);
        let y1 = (y + h).min(self.h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let px = self.encode(c);
        let stride = self.w as usize;
        for row in y0..y1 {
            let start = (row as usize) * stride + (x0 as usize);
            let end = (row as usize) * stride + (x1 as usize);
            self.buf[start..end].fill(px);
        }
    }

    fn stroke_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: RgbColor) {
        if w <= 1 || h <= 1 {
            return;
        }
        self.fill_rect(x, y, w, 1, c);
        self.fill_rect(x, y + h - 1, w, 1, c);
        self.fill_rect(x, y, 1, h, c);
        self.fill_rect(x + w - 1, y, 1, h, c);
    }

    fn draw_text(&mut self, x: i32, y: i32, text: &str, c: RgbColor, max_w: i32) {
        let gw = GLYPH_WIDTH as i32;
        if max_w < gw {
            return;
        }
        let px = self.encode(c);
        let stride = self.w as usize;
        let mut cx = x;
        let limit_x = (x + max_w).min(self.w);

        for ch in text.chars() {
            if cx + gw > limit_x {
                break;
            }
            let glyph = glyph_16_for(ch);
            for (row, &bits) in glyph.iter().enumerate() {
                let py = y + row as i32;
                if py < 0 || py >= self.h {
                    continue;
                }
                let row_off = (py as usize) * stride;
                for col in 0..8i32 {
                    if ((bits >> (7 - col)) & 1) != 0 {
                        let px_x = cx + col;
                        if px_x >= 0 && px_x < self.w {
                            self.buf[row_off + px_x as usize] = px;
                        }
                    }
                }
            }
            cx += gw + 1;
        }
    }

    fn draw_text_2x(&mut self, x: i32, y: i32, text: &str, c: RgbColor) {
        let gw = GLYPH_WIDTH as i32;
        let px = self.encode(c);
        let stride = self.w as usize;
        let mut cx = x;
        for ch in text.chars() {
            if cx + gw * 2 > self.w {
                break;
            }
            let glyph = glyph_16_for(ch);
            for (row, &bits) in glyph.iter().enumerate() {
                for col in 0..8i32 {
                    if ((bits >> (7 - col)) & 1) != 0 {
                        let bx = cx + col * 2;
                        let by = y + (row as i32) * 2;
                        for dy in 0..2 {
                            let py = by + dy;
                            if py >= 0 && py < self.h {
                                let off = (py as usize) * stride;
                                for dx in 0..2 {
                                    let px_x = bx + dx;
                                    if px_x >= 0 && px_x < self.w {
                                        self.buf[off + px_x as usize] = px;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            cx += (gw + 1) * 2;
        }
    }

    fn present(&self) {
        if !self.info.is_available() {
            return;
        }
        let fb_ptr = self.info.base_address as *mut u32;
        let pps = self.info.pixels_per_scanline as usize;
        let w = self.w as usize;
        let h = self.h as usize;
        unsafe {
            for y in 0..h {
                core::ptr::copy_nonoverlapping(
                    self.buf.as_ptr().add(y * w),
                    fb_ptr.add(y * pps),
                    w,
                );
            }
        }
    }
}

#[inline]
fn tone_color(tone: u8) -> RgbColor {
    match tone {
        TONE_ACCENT => RgbColor::new(56, 189, 248),
        TONE_OK => RgbColor::new(52, 211, 153),
        TONE_WARN => RgbColor::new(251, 191, 36),
        TONE_ERR => RgbColor::new(248, 113, 113),
        _ => RgbColor::new(226, 232, 240),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecoveryView {
    Menu,
    Shell,
}

const MENU_ITEMS: usize = 9;

fn menu_entry_labels(idx: usize) -> (String, String) {
    match idx {
        0 => (
            crate::i18n::tr("recovery.menu.1.title", "[1] Continue Normal Boot"),
            crate::i18n::tr(
                "recovery.menu.1.desc",
                "Exit Recovery Environment and launch Artan UI Desktop normally.",
            ),
        ),
        1 => (
            crate::i18n::tr("recovery.menu.2.title", "[2] Boot into Safe Mode"),
            crate::i18n::tr(
                "recovery.menu.2.desc",
                "Skip all autostart apps, disable heavy effects, use safe defaults.",
            ),
        ),
        2 => (
            crate::i18n::tr("recovery.menu.3.title", "[3] Check & Repair Filesystem (fsck)"),
            crate::i18n::tr(
                "recovery.menu.3.desc",
                "Verify FAT16/32 mirrors, cluster chains, orphans & VFS directories.",
            ),
        ),
        3 => (
            crate::i18n::tr("recovery.menu.4.title", "[4] Verify .artapp & .artloc Integrity"),
            crate::i18n::tr(
                "recovery.menu.4.desc",
                "CRC32-validate every installed .artapp package and .artloc catalog.",
            ),
        ),
        4 => (
            crate::i18n::tr("recovery.menu.5.title", "[5] Reset UI Configs & Disable Autostart"),
            crate::i18n::tr(
                "recovery.menu.5.desc",
                "Restore factory desktop/theme/font settings; keeps /Artan/Users safe.",
            ),
        ),
        5 => (
            crate::i18n::tr("recovery.menu.6.title", "[6] Inspect Saved Crash Logs"),
            crate::i18n::tr(
                "recovery.menu.6.desc",
                "Display system and app crash dumps recorded in /Data/Logs/System.",
            ),
        ),
        6 => (
            crate::i18n::tr("recovery.menu.7.title", "[7] Restore Default Admin Account"),
            crate::i18n::tr(
                "recovery.menu.7.desc",
                "Reset 'artan' (Admin / password: artan) and 'guest' user accounts.",
            ),
        ),
        7 => (
            crate::i18n::tr("recovery.menu.8.title", "[8] Open Kernel Recovery Shell (CLI)"),
            crate::i18n::tr(
                "recovery.menu.8.desc",
                "Interactive Ring 0 command line for advanced repair & inspection.",
            ),
        ),
        _ => (
            crate::i18n::tr("recovery.menu.9.title", "[9] Reboot System   |   [0] Power Off"),
            crate::i18n::tr(
                "recovery.menu.9.desc",
                "Flush storage caches and cleanly restart or power off hardware.",
            ),
        ),
    }
}

fn push_log(log: &mut Vec<(u8, String)>, lines: Vec<(u8, String)>) {
    for item in lines {
        log.push(item);
        if log.len() > 240 {
            log.remove(0);
        }
    }
}

fn execute_recovery_shell_cmd(
    cmd_raw: &str,
    shell_log: &mut Vec<(u8, String)>,
    view: &mut RecoveryView,
) -> Option<RecoveryOutcome> {
    let cmd = cmd_raw.trim();
    if cmd.is_empty() {
        return None;
    }
    shell_log.push((TONE_ACCENT, format!("recovery> {}", cmd)));

    let (verb, rest) = match cmd.split_once(' ') {
        Some((v, r)) => (v.trim(), r.trim()),
        None => (cmd, ""),
    };

    match verb {
        "help" | "?" => {
            push_log(
                shell_log,
                vec![
                    (TONE_ACCENT, String::from("Artan OS Kernel Recovery Shell (Ring 0) Commands:")),
                    (TONE_TEXT, String::from("  status | health            - Show RAM, heap, storage, packages & crashes")),
                    (TONE_TEXT, String::from("  fsck [repair]              - FAT16/32 & VFS integrity audit (or repair)")),
                    (TONE_TEXT, String::from("  verify                     - CRC32 verify all .artapp & .artloc files")),
                    (TONE_TEXT, String::from("  crashes                    - List crash* logs under /Data/Logs/System")),
                    (TONE_TEXT, String::from("  crash-cat <file>           - Print contents of a crash dump file")),
                    (TONE_TEXT, String::from("  crash-clear                - Delete all saved crash logs")),
                    (TONE_TEXT, String::from("  reset-ui                   - Reset desktop/FX/font configs & autostart")),
                    (TONE_TEXT, String::from("  disable-autostart          - Disable all startup .artapp apps")),
                    (TONE_TEXT, String::from("  reset-users                - Restore default artan Admin account")),
                    (TONE_TEXT, String::from("  bootmode [normal|safe|safe-once|recovery|recovery-once]")),
                    (TONE_TEXT, String::from("  ls | cat | rm | mkdir | disk | mem | sync | lang | kbd")),
                    (TONE_TEXT, String::from("  continue | boot            - Exit Recovery and boot Artan UI Desktop")),
                    (TONE_TEXT, String::from("  safemode                   - Exit Recovery and boot in Safe Mode")),
                    (TONE_TEXT, String::from("  menu | clear | reboot | shutdown")),
                ],
            );
        }
        "clear" => {
            shell_log.clear();
        }
        "menu" => {
            *view = RecoveryView::Menu;
        }
        "status" | "health" => {
            push_log(shell_log, health_summary_lines());
        }
        "fsck" => {
            let repair = rest.eq_ignore_ascii_case("repair")
                || rest.eq_ignore_ascii_case("--repair")
                || rest.eq_ignore_ascii_case("-y");
            push_log(shell_log, run_fsck(repair));
        }
        "verify" => {
            push_log(shell_log, run_package_verification());
        }
        "crashes" => {
            push_log(shell_log, list_crash_logs());
        }
        "crash-cat" => {
            if rest.is_empty() {
                shell_log.push((TONE_WARN, String::from("Usage: crash-cat <filename>")));
            } else {
                let path = if rest.starts_with('/') {
                    String::from(rest)
                } else {
                    format!("{}/{}", CRASH_LOG_DIR, rest)
                };
                match fs::read_file(&path) {
                    Ok(bytes) => {
                        let txt = core::str::from_utf8(&bytes).unwrap_or("<binary>");
                        for l in txt.lines().take(32) {
                            shell_log.push((TONE_TEXT, String::from(l)));
                        }
                    }
                    Err(e) => shell_log.push((TONE_ERR, format!("Cannot read '{}': {}", path, e))),
                }
            }
        }
        "crash-clear" => {
            let n = clear_crash_logs();
            shell_log.push((TONE_OK, format!("Cleared {} crash dump file(s).", n)));
        }
        "reset-ui" => {
            push_log(shell_log, reset_ui_and_autostart());
        }
        "disable-autostart" => {
            let n = disable_all_autostart();
            shell_log.push((TONE_OK, format!("Disabled {} autostart entry(ies).", n)));
        }
        "reset-users" => {
            push_log(shell_log, restore_default_admin());
        }
        "bootmode" => {
            if rest.is_empty() {
                let (m, once) = read_boot_mode_cfg();
                shell_log.push((
                    TONE_OK,
                    format!("Configured next boot mode: {} (once={})", m.as_str(), once),
                ));
            } else {
                let (target, once) = match rest.to_ascii_lowercase().as_str() {
                    "normal" => (BootMode::Normal, false),
                    "safe" => (BootMode::Safe, false),
                    "safe-once" => (BootMode::Safe, true),
                    "recovery" => (BootMode::Recovery, false),
                    "recovery-once" => (BootMode::Recovery, true),
                    _ => {
                        shell_log.push((
                            TONE_WARN,
                            String::from("Usage: bootmode <normal|safe|safe-once|recovery|recovery-once>"),
                        ));
                        return None;
                    }
                };
                match set_boot_mode_cfg(target, once) {
                    Ok(()) => shell_log.push((
                        TONE_OK,
                        format!("Saved boot_mode.cfg -> mode={} once={}", target.as_str(), once),
                    )),
                    Err(e) => shell_log.push((TONE_ERR, format!("Failed to write boot_mode.cfg: {}", e))),
                }
            }
        }
        "continue" | "boot" => {
            set_safe_mode(false);
            return Some(RecoveryOutcome::NormalDesktop);
        }
        "safemode" | "safe" => {
            set_safe_mode(true);
            return Some(RecoveryOutcome::SafeDesktop);
        }
        "reboot" => {
            let _ = fs::sync();
            power::reboot_immediate();
        }
        "shutdown" | "poweroff" => {
            let _ = fs::sync();
            power::shutdown_immediate();
        }
        _ => {
            // Passthrough standard VFS / diagnostic commands to kernel shell sink.
            struct RecSink<'a> {
                log: &'a mut Vec<(u8, String)>,
                tone: u8,
                line_buf: String,
            }
            impl<'a> crate::shell::ShellSink for RecSink<'a> {
                fn set_color(&mut self, fg: RgbColor) {
                    let r = ((fg.0 >> 16) & 0xFF) as u8;
                    let g = ((fg.0 >> 8) & 0xFF) as u8;
                    let b = (fg.0 & 0xFF) as u8;
                    self.tone = if r > 200 && g < 120 {
                        TONE_ERR
                    } else if r > 200 && g > 150 && b < 100 {
                        TONE_WARN
                    } else if g > 180 && r < 120 && b < 170 {
                        TONE_OK
                    } else if b > 200 && r < 120 {
                        TONE_ACCENT
                    } else {
                        TONE_TEXT
                    };
                }
                fn write_text(&mut self, s: &str) {
                    for ch in s.chars() {
                        if ch == '\n' {
                            let line = core::mem::take(&mut self.line_buf);
                            self.log.push((self.tone, line));
                            if self.log.len() > 240 {
                                self.log.remove(0);
                            }
                        } else if ch != '\r' {
                            self.line_buf.push(ch);
                        }
                    }
                }
                fn clear(&mut self) {
                    self.log.clear();
                    self.line_buf.clear();
                }
            }
            let mut sink = RecSink {
                log: shell_log,
                tone: TONE_TEXT,
                line_buf: String::new(),
            };
            let _ = crate::shell::execute_command_gui(cmd, &mut sink);
            if !sink.line_buf.is_empty() {
                let rem = core::mem::take(&mut sink.line_buf);
                sink.log.push((sink.tone, rem));
            }
        }
    }

    None
}

fn render_recovery_ui(
    fb: &mut RecoveryFb,
    view: RecoveryView,
    selected: usize,
    diag_log: &[(u8, String)],
    shell_log: &[(u8, String)],
    shell_input: &str,
    blink_on: bool,
) {
    let w = fb.w;
    let h = fb.h;

    let bg = RgbColor::new(10, 15, 26);
    let header_bg = RgbColor::new(15, 23, 42);
    let card_bg = RgbColor::new(19, 28, 46);
    let card_alt = RgbColor::new(26, 38, 60);
    let border = RgbColor::new(45, 62, 92);
    let accent = RgbColor::new(56, 189, 248);
    let amber = RgbColor::new(245, 158, 11);
    let text_hi = RgbColor::new(241, 245, 249);
    let text_muted = RgbColor::new(148, 163, 184);

    fb.clear(bg);

    // Top banner bar
    fb.fill_rect(0, 0, w, 68, header_bg);
    fb.fill_rect(0, 68, w, 2, amber);
    let hdr_title = crate::i18n::tr("recovery.banner.title", "ARTAN OS - KERNEL RECOVERY");
    let hdr_sub = crate::i18n::tr(
        "recovery.banner.subtitle",
        "Ring 0 Pre-Desktop Recovery, Filesystem Repair & Safe Boot Environment",
    );
    fb.draw_text_2x(24, 10, &hdr_title, accent);
    fb.draw_text(24, 46, &hdr_sub, text_muted, w - 260);

    // Right-side status badge + live RTC time
    let dt = rtc::now_local();
    let clock = format!(
        "{:02}:{:02}:{:02}  {:02}.{:02}.{:04}",
        dt.hour, dt.minute, dt.second, dt.day, dt.month, dt.year
    );
    let badge_w = 232;
    fb.fill_rect(w - badge_w - 24, 14, badge_w, 24, RgbColor::new(66, 42, 12));
    fb.stroke_rect(w - badge_w - 24, 14, badge_w, 24, amber);
    fb.draw_text(w - badge_w - 14, 18, "RING 0 RECOVERY TOOLKIT", amber, badge_w - 16);
    fb.draw_text(w - badge_w - 14, 46, &clock, text_muted, badge_w - 16);

    let body_y = 84;
    let footer_h = 34;
    let body_h = (h - body_y - footer_h - 12).max(200);

    match view {
        RecoveryView::Menu => {
            let left_w = ((w - 64) * 48) / 100;
            let right_x = 24 + left_w + 16;
            let right_w = w - right_x - 24;

            // Left Card: Interactive Recovery Menu
            fb.fill_rect(24, body_y, left_w, body_h, card_bg);
            fb.stroke_rect(24, body_y, left_w, body_h, border);
            let menu_hdr = crate::i18n::tr("recovery.menu.header", "Recovery & Repair Actions");
            fb.draw_text(38, body_y + 12, &menu_hdr, accent, left_w - 28);
            fb.fill_rect(36, body_y + 34, left_w - 24, 1, border);

            let item_h = ((body_h - 52) / (MENU_ITEMS as i32)).clamp(42, 56);
            for i in 0..MENU_ITEMS {
                let iy = body_y + 44 + (i as i32) * item_h;
                let (title, desc) = menu_entry_labels(i);
                let is_sel = i == selected;
                if is_sel {
                    fb.fill_rect(34, iy, left_w - 20, item_h - 6, RgbColor::new(20, 56, 86));
                    fb.stroke_rect(34, iy, left_w - 20, item_h - 6, accent);
                    fb.fill_rect(34, iy, 4, item_h - 6, accent);
                } else {
                    fb.fill_rect(34, iy, left_w - 20, item_h - 6, card_alt);
                }
                fb.draw_text(
                    46,
                    iy + 5,
                    &title,
                    if is_sel { accent } else { text_hi },
                    left_w - 44,
                );
                if item_h >= 44 {
                    fb.draw_text(46, iy + 23, &desc, text_muted, left_w - 44);
                }
            }

            // Right Top Card: Live System Health Telemetry
            let health_h = 152;
            fb.fill_rect(right_x, body_y, right_w, health_h, card_bg);
            fb.stroke_rect(right_x, body_y, right_w, health_h, border);
            let h_hdr = crate::i18n::tr("recovery.health.header", "System Health Telemetry");
            fb.draw_text(right_x + 14, body_y + 12, &h_hdr, accent, right_w - 28);
            fb.fill_rect(right_x + 12, body_y + 34, right_w - 24, 1, border);
            for (idx, (tone, line)) in health_summary_lines().iter().take(5).enumerate() {
                fb.draw_text(
                    right_x + 14,
                    body_y + 44 + (idx as i32) * 20,
                    line,
                    tone_color(*tone),
                    right_w - 28,
                );
            }

            // Right Bottom Card: Live Diagnostic Output Console
            let log_y = body_y + health_h + 14;
            let log_h = (body_h - health_h - 14).max(120);
            fb.fill_rect(right_x, log_y, right_w, log_h, RgbColor::new(11, 16, 28));
            fb.stroke_rect(right_x, log_y, right_w, log_h, border);
            let log_hdr = crate::i18n::tr("recovery.log.header", "Diagnostic & Repair Output");
            fb.draw_text(right_x + 14, log_y + 10, &log_hdr, amber, right_w - 28);
            fb.fill_rect(right_x + 12, log_y + 30, right_w - 24, 1, border);

            let max_rows = ((log_h - 42) / 18).max(1) as usize;
            let start = diag_log.len().saturating_sub(max_rows);
            for (row, (tone, line)) in diag_log[start..].iter().enumerate() {
                fb.draw_text(
                    right_x + 14,
                    log_y + 38 + (row as i32) * 18,
                    line,
                    tone_color(*tone),
                    right_w - 28,
                );
            }
        }
        RecoveryView::Shell => {
            fb.fill_rect(24, body_y, w - 48, body_h, RgbColor::new(9, 13, 22));
            fb.stroke_rect(24, body_y, w - 48, body_h, accent);

            let sh_hdr = crate::i18n::tr(
                "recovery.shell.header",
                "Artan OS Kernel Recovery Shell (Ring 0)  —  Type 'help', 'fsck repair', 'verify', 'continue', or press [Esc] for Menu",
            );
            fb.fill_rect(25, body_y + 1, w - 50, 28, card_bg);
            fb.draw_text(36, body_y + 7, &sh_hdr, amber, w - 72);
            fb.fill_rect(25, body_y + 29, w - 50, 1, border);

            let content_top = body_y + 38;
            let prompt_y = body_y + body_h - 28;
            let max_rows = ((prompt_y - content_top - 8) / 18).max(1) as usize;
            let start = shell_log.len().saturating_sub(max_rows);
            for (row, (tone, line)) in shell_log[start..].iter().enumerate() {
                fb.draw_text(
                    36,
                    content_top + (row as i32) * 18,
                    line,
                    tone_color(*tone),
                    w - 72,
                );
            }

            fb.fill_rect(25, prompt_y - 6, w - 50, 1, border);
            let prompt = if blink_on {
                format!("recovery> {}_", shell_input)
            } else {
                format!("recovery> {}", shell_input)
            };
            fb.draw_text(36, prompt_y, &prompt, accent, w - 72);
        }
    }

    // Footer shortcut strip
    fb.fill_rect(0, h - footer_h, w, footer_h, header_bg);
    fb.fill_rect(0, h - footer_h, w, 1, border);
    let foot = match view {
        RecoveryView::Menu => crate::i18n::tr(
            "recovery.footer.menu",
            "Keys: [Up/Down] Navigate  |  [Enter] Run Selected  |  [1-9] Direct Action  |  [0] Power Off",
        ),
        RecoveryView::Shell => crate::i18n::tr(
            "recovery.footer.shell",
            "Keys: [Enter] Run Command  |  [Up/Down] History  |  [Esc] Return to Recovery Menu",
        ),
    };
    fb.draw_text(
        24,
        h - footer_h + (footer_h - GLYPH_HEIGHT_16 as i32) / 2,
        &foot,
        text_muted,
        w - 48,
    );

    fb.present();
}

/// Launches the standalone Ring 0 **Artan OS Kernel Recovery Environment** directly on the GOP framebuffer.
///
/// Can be invoked either pre-desktop at boot (`mode=recovery` / `F9`) OR live from the desktop (`recovery`).
/// Returns [`RecoveryOutcome::NormalDesktop`] or [`RecoveryOutcome::SafeDesktop`] when the user chooses to boot.
pub fn run_environment(fb_info: FramebufferInfo) -> RecoveryOutcome {
    serial_println!(
        "[RECOVERY] Entering Ring 0 Kernel Recovery Environment ({}x{}).",
        fb_info.width,
        fb_info.height
    );
    ACTIVE_BOOT_MODE.store(BootMode::Recovery as u8, Ordering::Relaxed);
    arch::enable_interrupts();

    // Flush any stale queued keys before accepting interactive recovery input.
    while keyboard::pop_char().is_some() {}

    let mut fb = RecoveryFb::new(fb_info);
    let mut view = RecoveryView::Menu;
    let mut selected: usize = 0;

    let mut diag_log: Vec<(u8, String)> = vec![
        (
            TONE_ACCENT,
            String::from("Artan OS Kernel Recovery Toolkit (Phase 15A) ready."),
        ),
        (
            TONE_TEXT,
            String::from("Choose an action or press [8] for Ring 0 Recovery Shell."),
        ),
        (
            TONE_OK,
            String::from("All tools execute natively in Ring 0 without Ring 3 dependencies."),
        ),
    ];

    let mut shell_log: Vec<(u8, String)> = vec![
        (
            TONE_ACCENT,
            String::from("Artan OS Kernel Recovery Shell (Ring 0) — Type 'help' for commands."),
        ),
    ];
    let mut shell_input = String::new();
    let mut shell_history: Vec<String> = Vec::new();
    let mut hist_idx: Option<usize> = None;

    let mut last_blink = timer::ticks();
    let mut blink_on = true;
    let mut dirty = true;

    loop {
        let now = timer::ticks();
        if now.saturating_sub(last_blink) >= 50 {
            last_blink = now;
            blink_on = !blink_on;
            dirty = true;
        }

        crate::drivers::usb_xhci::poll();
        while let Some(ch) = keyboard::pop_char() {
            dirty = true;
            match view {
                RecoveryView::Menu => {
                    let trigger_idx: Option<usize> = match ch {
                        KEY_UP => {
                            selected = if selected == 0 { MENU_ITEMS - 1 } else { selected - 1 };
                            None
                        }
                        KEY_DOWN => {
                            selected = (selected + 1) % MENU_ITEMS;
                            None
                        }
                        '\n' | '\r' => Some(selected),
                        '1' => {
                            selected = 0;
                            Some(0)
                        }
                        '2' => {
                            selected = 1;
                            Some(1)
                        }
                        '3' => {
                            selected = 2;
                            Some(2)
                        }
                        '4' => {
                            selected = 3;
                            Some(3)
                        }
                        '5' => {
                            selected = 4;
                            Some(4)
                        }
                        '6' => {
                            selected = 5;
                            Some(5)
                        }
                        '7' => {
                            selected = 6;
                            Some(6)
                        }
                        '8' => {
                            selected = 7;
                            Some(7)
                        }
                        '9' => {
                            selected = 8;
                            Some(8)
                        }
                        '0' => {
                            let _ = fs::sync();
                            power::shutdown_immediate();
                        }
                        KEY_F8 => Some(1),
                        KEY_F9 => None,
                        _ => None,
                    };

                    if let Some(action) = trigger_idx {
                        match action {
                            0 => {
                                set_safe_mode(false);
                                serial_println!("[RECOVERY] Leaving Recovery -> Normal Boot.");
                                return RecoveryOutcome::NormalDesktop;
                            }
                            1 => {
                                set_safe_mode(true);
                                serial_println!("[RECOVERY] Leaving Recovery -> Safe Mode Boot.");
                                return RecoveryOutcome::SafeDesktop;
                            }
                            2 => {
                                push_log(&mut diag_log, run_fsck(true));
                            }
                            3 => {
                                push_log(&mut diag_log, run_package_verification());
                            }
                            4 => {
                                push_log(&mut diag_log, reset_ui_and_autostart());
                            }
                            5 => {
                                push_log(&mut diag_log, list_crash_logs());
                            }
                            6 => {
                                push_log(&mut diag_log, restore_default_admin());
                            }
                            7 => {
                                view = RecoveryView::Shell;
                            }
                            _ => {
                                let _ = fs::sync();
                                power::reboot_immediate();
                            }
                        }
                    }
                }
                RecoveryView::Shell => match ch {
                    '\x1B' => {
                        view = RecoveryView::Menu;
                    }
                    '\n' | '\r' => {
                        let cmd = core::mem::take(&mut shell_input);
                        hist_idx = None;
                        if !cmd.trim().is_empty() {
                            shell_history.push(cmd.clone());
                            if shell_history.len() > 32 {
                                shell_history.remove(0);
                            }
                        }
                        if let Some(outcome) =
                            execute_recovery_shell_cmd(&cmd, &mut shell_log, &mut view)
                        {
                            return outcome;
                        }
                    }
                    '\x08' => {
                        shell_input.pop();
                    }
                    KEY_UP => {
                        if !shell_history.is_empty() {
                            let next = match hist_idx {
                                None => shell_history.len() - 1,
                                Some(0) => 0,
                                Some(i) => i - 1,
                            };
                            hist_idx = Some(next);
                            shell_input = shell_history[next].clone();
                        }
                    }
                    KEY_DOWN => {
                        if let Some(i) = hist_idx {
                            if i + 1 < shell_history.len() {
                                hist_idx = Some(i + 1);
                                shell_input = shell_history[i + 1].clone();
                            } else {
                                hist_idx = None;
                                shell_input.clear();
                            }
                        }
                    }
                    c if !c.is_control() && shell_input.chars().count() < 110 => {
                        shell_input.push(c);
                    }
                    _ => {}
                },
            }
        }

        if dirty {
            render_recovery_ui(
                &mut fb,
                view,
                selected,
                &diag_log,
                &shell_log,
                &shell_input,
                blink_on,
            );
            dirty = false;
        } else {
            arch::enable_interrupts_and_halt();
        }
    }
}
