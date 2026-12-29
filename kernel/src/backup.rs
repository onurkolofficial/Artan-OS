//! # Artan OS Backup, Restore Points, Factory Reset & Offline Pending Ops (`kernel/src/backup.rs`)
//!
//! Ring 0 engine operating on the hidden `ARTAN_RECOVERY` AFS partition (mounted internally in
//! [`crate::fs`] and invisible to `/Volumes` and Ring 3 applications):
//! - **System Restore Points (`ARTAN_RECOVERY:/snapshots/<id>/`):** Create, list, delete, and
//!   restore configuration (`SystemConfig`) or full (`Full`, including `/Artan/Users`) snapshots.
//! - **Factory Image (`ARTAN_RECOVERY:/factory/`):** Verify and repair missing/corrupt `/System`
//!   files and perform two-mode Factory Reset (`Soft` preserving `/Artan/Users`, or `Full`).
//! - **Extensible Offline Pending Operations (`ARTAN_RECOVERY:/pending_op.cfg`):** Schedule
//!   reboot-time Restore, Factory Reset, System Repair, or future System Updates to run cleanly
//!   on `BootSplash` in Ring 0 before Ring 3 applications and the desktop start.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use artan_shared::artapp::verify_package;

use crate::drivers::rtc;
use crate::fs::{self, VfsNodeKind};
use crate::recovery::{TONE_ACCENT, TONE_OK, TONE_WARN};
use crate::security;
use crate::serial_println;
use crate::ui::boot_splash::BootSplash;

const PENDING_OP_REC_PATH: &str = "pending_op.cfg";
const PENDING_OP_FALLBACK_VFS: &str = "/Data/System/pending_op.cfg";
const RECOVERY_OPS_LOG_VFS: &str = "/System/Logs/recovery_ops.log";
const MIN_FREE_RESERVE_BYTES: u64 = 256 * 1024;
const MAX_SNAPSHOT_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Scope of data captured in a System Restore Point.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupScope {
    /// System settings, app settings/data, themes, and boot configuration.
    SystemConfig,
    /// Everything in `SystemConfig` plus `/Artan/Users` personal files (excluding `.Trash`).
    Full,
}

impl BackupScope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SystemConfig => "system",
            Self::Full => "full",
        }
    }

    pub fn from_str(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("full") || t.eq_ignore_ascii_case("all") {
            Self::Full
        } else {
            Self::SystemConfig
        }
    }
}

/// Metadata describing one restore point stored under `ARTAN_RECOVERY:/snapshots/<id>/`.
#[derive(Debug, Clone)]
pub struct SnapshotInfo {
    pub id: String,
    pub name: String,
    pub scope: BackupScope,
    pub created: String,
    pub os_version: String,
    pub file_count: u32,
    pub total_bytes: u64,
}

/// Metadata describing the clean factory image under `ARTAN_RECOVERY:/factory/`.
#[derive(Debug, Clone)]
pub struct FactoryImageInfo {
    pub present: bool,
    pub version: String,
    pub files: u32,
    pub bytes: u64,
}

/// Kind of offline Ring 0 operation queued to run on next boot before Desktop starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingOpKind {
    RestoreSnapshot,
    FactoryResetSoft,
    FactoryResetFull,
    RepairSystemFiles,
    SystemUpdate,
}

impl PendingOpKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RestoreSnapshot => "restore_snapshot",
            Self::FactoryResetSoft => "factory_soft",
            Self::FactoryResetFull => "factory_full",
            Self::RepairSystemFiles => "repair_system",
            Self::SystemUpdate => "system_update",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("restore_snapshot") || t.eq_ignore_ascii_case("restore") {
            Some(Self::RestoreSnapshot)
        } else if t.eq_ignore_ascii_case("factory_soft") || t.eq_ignore_ascii_case("reset_soft") {
            Some(Self::FactoryResetSoft)
        } else if t.eq_ignore_ascii_case("factory_full") || t.eq_ignore_ascii_case("reset_full") {
            Some(Self::FactoryResetFull)
        } else if t.eq_ignore_ascii_case("repair_system") || t.eq_ignore_ascii_case("repair") {
            Some(Self::RepairSystemFiles)
        } else if t.eq_ignore_ascii_case("system_update") || t.eq_ignore_ascii_case("update") {
            Some(Self::SystemUpdate)
        } else {
            None
        }
    }
}

/// Persistent pending operation entry loaded from `ARTAN_RECOVERY:/pending_op.cfg`.
#[derive(Debug, Clone)]
pub struct PendingSystemOp {
    pub kind: PendingOpKind,
    pub target: String,
    pub note: String,
    pub requested_at: String,
}

/// Complete status snapshot of the hidden `ARTAN_RECOVERY` partition and its contents.
#[derive(Debug, Clone)]
pub struct RecoveryPartitionStatus {
    pub mounted: bool,
    pub label: String,
    pub source: String,
    pub summary: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub factory: FactoryImageInfo,
    pub snapshot_count: usize,
    pub pending_op: Option<PendingSystemOp>,
}

#[derive(Default)]
struct CopyStats {
    files: u32,
    bytes: u64,
    repaired: u32,
    checked: u32,
}

fn format_now_iso() -> String {
    let dt = rtc::now_local();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    )
}

fn format_now_stamp() -> String {
    let dt = rtc::now_local();
    format!(
        "{:04}{:02}{:02}_{:02}{:02}{:02}",
        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    )
}

/// Strict snapshot ID validator (prevents path traversal or malformed folder names).
pub fn is_valid_snapshot_id(id: &str) -> bool {
    let b = id.as_bytes();
    if b.is_empty() || b.len() > 48 {
        return false;
    }
    b.iter()
        .all(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

fn sanitize_meta_value(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.trim().chars() {
        if out.chars().count() >= 64 {
            break;
        }
        if ch == '\r' || ch == '\n' || ch == '|' || ch == '=' {
            out.push(' ');
        } else if !ch.is_control() {
            out.push(ch);
        }
    }
    String::from(out.trim())
}

fn ensure_vfs_dir_all(path: &str) {
    let clean = path.trim().trim_matches('/');
    if clean.is_empty() {
        return;
    }
    let mut acc = String::new();
    for seg in clean.split('/') {
        if seg.is_empty() {
            continue;
        }
        acc.push('/');
        acc.push_str(seg);
        if !fs::dir_exists(&acc) {
            let _ = fs::create_dir(&acc);
        }
    }
}

/// Depth-first recursive removal of a path inside `ARTAN_RECOVERY`.
fn remove_recovery_tree(rel: &str) -> Result<(), &'static str> {
    let clean = rel.trim().trim_matches('/');
    if clean.is_empty() {
        return Err("Cannot remove recovery root");
    }
    let meta = fs::recovery_stat(clean)?;
    if meta.kind == VfsNodeKind::Directory {
        if let Ok(entries) = fs::recovery_list_dir(clean) {
            for ent in entries {
                if ent.name == "." || ent.name == ".." {
                    continue;
                }
                let child = format!("{}/{}", clean, ent.name);
                remove_recovery_tree(&child)?;
            }
        }
    }
    fs::recovery_remove(clean)
}

/// Recursively deletes all files and non-skeleton subdirectories inside `root_path` on `ARTAN_OS`.
fn clear_vfs_tree_contents(root_path: &str, skip_logs: bool) {
    let clean_root = root_path.trim().trim_end_matches('/');
    let dir_path = if clean_root.is_empty() { "/" } else { clean_root };
    let Ok(entries) = fs::list_dir(dir_path) else {
        return;
    };
    for ent in entries {
        if ent.name == "." || ent.name == ".." {
            continue;
        }
        if skip_logs && (ent.name.eq_ignore_ascii_case("Logs") || ent.name.eq_ignore_ascii_case("Temp"))
        {
            continue;
        }
        let child = if dir_path == "/" {
            format!("/{}", ent.name)
        } else {
            format!("{}/{}", dir_path, ent.name)
        };
        if ent.kind == VfsNodeKind::Directory {
            clear_vfs_tree_contents(&child, false);
            if !fs::is_core_skeleton(&child) {
                let _ = fs::remove(&child);
            }
        } else {
            let _ = fs::remove(&child);
        }
    }
}

fn check_recovery_space(need_bytes: u64) -> Result<(), &'static str> {
    let info = fs::recovery_info().ok_or("Hidden recovery partition not mounted")?;
    let required = need_bytes.saturating_add(MIN_FREE_RESERVE_BYTES);
    if info.free_bytes < required {
        return Err("Insufficient free space on hidden recovery partition");
    }
    Ok(())
}

/// Streams files one-by-one from `ARTAN_OS` (`vfs_src`) into `ARTAN_RECOVERY` (`rec_dst`).
/// Never holds `ROOT_AFS` and `RECOVERY_AFS` locks simultaneously.
fn copy_vfs_tree_to_recovery(
    vfs_src: &str,
    rec_dst: &str,
    stats: &mut CopyStats,
    skip_trash: bool,
    skip_logs: bool,
) -> Result<(), &'static str> {
    let Ok(meta) = fs::stat(vfs_src, false) else {
        return Ok(());
    };
    match meta.kind {
        VfsNodeKind::File => {
            if meta.size > MAX_SNAPSHOT_FILE_BYTES {
                return Ok(());
            }
            check_recovery_space(meta.size)?;
            let data = fs::read_file(vfs_src)?;
            fs::recovery_write_file(rec_dst, &data)?;
            stats.files = stats.files.saturating_add(1);
            stats.bytes = stats.bytes.saturating_add(data.len() as u64);
            Ok(())
        }
        VfsNodeKind::Directory => {
            let _ = fs::recovery_create_dir_all(rec_dst);
            let entries = fs::list_dir(vfs_src)?;
            let src_trim = vfs_src.trim_end_matches('/');
            let dst_trim = rec_dst.trim_matches('/');
            for ent in entries {
                if ent.name == "." || ent.name == ".." {
                    continue;
                }
                if skip_trash && ent.name.eq_ignore_ascii_case(".Trash") {
                    continue;
                }
                if skip_logs
                    && (ent.name.eq_ignore_ascii_case("Logs")
                        || ent.name.eq_ignore_ascii_case("Temp"))
                {
                    continue;
                }
                let child_src = if src_trim.is_empty() {
                    format!("/{}", ent.name)
                } else {
                    format!("{}/{}", src_trim, ent.name)
                };
                let child_dst = if dst_trim.is_empty() {
                    ent.name.clone()
                } else {
                    format!("{}/{}", dst_trim, ent.name)
                };
                copy_vfs_tree_to_recovery(&child_src, &child_dst, stats, skip_trash, false)?;
            }
            Ok(())
        }
        VfsNodeKind::Symlink => Ok(()),
    }
}

/// Streams files one-by-one from `ARTAN_RECOVERY` (`rec_src`) onto `ARTAN_OS` (`vfs_dst`).
/// Caller must wrap in `security::with_system_write` when restoring protected paths.
fn copy_recovery_tree_to_vfs(
    rec_src: &str,
    vfs_dst: &str,
    stats: &mut CopyStats,
) -> Result<(), &'static str> {
    let clean_src = rec_src.trim().trim_matches('/');
    let Ok(meta) = fs::recovery_stat(clean_src) else {
        return Ok(());
    };
    match meta.kind {
        VfsNodeKind::File => {
            if let Some((parent, _)) = vfs_dst.rsplit_once('/') {
                if !parent.is_empty() {
                    ensure_vfs_dir_all(parent);
                }
            }
            let data = fs::recovery_read_file(clean_src)?;
            fs::write_file(vfs_dst, &data)?;
            stats.files = stats.files.saturating_add(1);
            stats.bytes = stats.bytes.saturating_add(data.len() as u64);
            Ok(())
        }
        VfsNodeKind::Directory => {
            ensure_vfs_dir_all(vfs_dst);
            let entries = fs::recovery_list_dir(clean_src)?;
            let dst_trim = vfs_dst.trim_end_matches('/');
            for ent in entries {
                if ent.name == "." || ent.name == ".." {
                    continue;
                }
                let child_src = if clean_src.is_empty() {
                    ent.name.clone()
                } else {
                    format!("{}/{}", clean_src, ent.name)
                };
                let child_dst = if dst_trim.is_empty() {
                    format!("/{}", ent.name)
                } else {
                    format!("{}/{}", dst_trim, ent.name)
                };
                copy_recovery_tree_to_vfs(&child_src, &child_dst, stats)?;
            }
            Ok(())
        }
        VfsNodeKind::Symlink => Ok(()),
    }
}

fn append_ops_log(entry: &str) {
    let ts = format_now_iso();
    let line = format!("[{}] {}\n", ts, entry);
    security::with_system_write(|| {
        ensure_vfs_dir_all("/System/Logs");
        let mut buf = fs::read_file(RECOVERY_OPS_LOG_VFS).unwrap_or_default();
        if buf.len() > 16 * 1024 {
            let cut = buf.len() - 8 * 1024;
            buf.drain(..cut);
        }
        buf.extend_from_slice(line.as_bytes());
        let _ = fs::write_file(RECOVERY_OPS_LOG_VFS, &buf);
    });
}

/// Reads factory image manifest from `ARTAN_RECOVERY:/factory/manifest.cfg`.
pub fn factory_info() -> FactoryImageInfo {
    let mut info = FactoryImageInfo {
        present: false,
        version: String::new(),
        files: 0,
        bytes: 0,
    };
    let Ok(bytes) = fs::recovery_read_file("factory/manifest.cfg") else {
        return info;
    };
    let Ok(txt) = core::str::from_utf8(&bytes) else {
        return info;
    };
    info.present = true;
    for line in txt.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "version" => info.version = String::from(val),
                "files" => info.files = val.parse::<u32>().unwrap_or(0),
                "bytes" => info.bytes = val.parse::<u64>().unwrap_or(0),
                _ => {}
            }
        }
    }
    info
}

fn parse_snapshot_meta(id: &str) -> Option<SnapshotInfo> {
    let meta_path = format!("snapshots/{}/meta.cfg", id);
    let bytes = fs::recovery_read_file(&meta_path).ok()?;
    let txt = core::str::from_utf8(&bytes).ok()?;
    let mut name = String::from(id);
    let mut scope = BackupScope::SystemConfig;
    let mut created = String::new();
    let mut os_version = String::from(artan_shared::ARTAN_OS_VERSION);
    let mut file_count = 0u32;
    let mut total_bytes = 0u64;
    for line in txt.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "name" if !val.is_empty() => name = String::from(val),
                "scope" => scope = BackupScope::from_str(val),
                "created" => created = String::from(val),
                "os_version" if !val.is_empty() => os_version = String::from(val),
                "files" => file_count = val.parse::<u32>().unwrap_or(0),
                "bytes" => total_bytes = val.parse::<u64>().unwrap_or(0),
                _ => {}
            }
        }
    }
    Some(SnapshotInfo {
        id: String::from(id),
        name,
        scope,
        created,
        os_version,
        file_count,
        total_bytes,
    })
}

/// Lists all valid restore points on `ARTAN_RECOVERY:/snapshots/`, sorted newest-first.
pub fn list_snapshots() -> Vec<SnapshotInfo> {
    let Ok(entries) = fs::recovery_list_dir("snapshots") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ent in entries {
        if ent.kind != VfsNodeKind::Directory || !is_valid_snapshot_id(&ent.name) {
            continue;
        }
        if let Some(meta) = parse_snapshot_meta(&ent.name) {
            out.push(meta);
        }
    }
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

/// Collects complete status of the hidden `ARTAN_RECOVERY` partition, factory image, snapshots & pending op.
pub fn recovery_status() -> RecoveryPartitionStatus {
    let pending_op = read_pending_op();
    if let Some(vi) = fs::recovery_info() {
        let factory = factory_info();
        let snapshot_count = list_snapshots().len();
        let used_bytes = vi.total_bytes.saturating_sub(vi.free_bytes);
        RecoveryPartitionStatus {
            mounted: true,
            label: vi.label,
            source: vi.source,
            summary: vi.summary,
            total_bytes: vi.total_bytes,
            free_bytes: vi.free_bytes,
            used_bytes,
            factory,
            snapshot_count,
            pending_op,
        }
    } else {
        RecoveryPartitionStatus {
            mounted: false,
            label: String::from("ARTAN_RECOVERY"),
            source: String::new(),
            summary: String::new(),
            total_bytes: 0,
            free_bytes: 0,
            used_bytes: 0,
            factory: FactoryImageInfo {
                present: false,
                version: String::new(),
                files: 0,
                bytes: 0,
            },
            snapshot_count: 0,
            pending_op,
        }
    }
}

/// Creates a new System Restore Point on the hidden `ARTAN_RECOVERY` AFS partition.
pub fn create_snapshot(name: &str, scope: BackupScope) -> Result<SnapshotInfo, &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required to create system backup");
    }
    if !fs::recovery_available() {
        return Err("Hidden recovery partition (ARTAN_RECOVERY) is not available");
    }
    check_recovery_space(512 * 1024)?;

    let base_id = format!("snap_{}", format_now_stamp());
    let mut snap_id = base_id.clone();
    for suffix in 2..=99u32 {
        let probe = format!("snapshots/{}", snap_id);
        if fs::recovery_stat(&probe).is_err() {
            break;
        }
        snap_id = format!("{}_{}", base_id, suffix);
    }

    let clean_name = {
        let s = sanitize_meta_value(name);
        if s.is_empty() {
            match scope {
                BackupScope::SystemConfig => String::from("System Restore Point"),
                BackupScope::Full => String::from("Full System Backup"),
            }
        } else {
            s
        }
    };

    let snap_root = format!("snapshots/{}", snap_id);
    let files_root = format!("{}/files", snap_root);
    let _ = fs::recovery_create_dir_all("snapshots");
    fs::recovery_create_dir_all(&files_root)?;

    let mut stats = CopyStats::default();
    let mut copy_res: Result<(), &'static str> = Ok(());

    let subtrees: &[(&str, &str, bool, bool)] = match scope {
        BackupScope::SystemConfig => &[
            ("/Data/System", "Data/System", false, true),
            ("/Data/Apps", "Data/Apps", false, false),
            ("/Data/Artan", "Data/Artan", false, false),
            ("/System/ui/Themes", "System/ui/Themes", false, false),
            ("/Boot/boot.cfg", "Boot/boot.cfg", false, false),
        ],
        BackupScope::Full => &[
            ("/Data/System", "Data/System", false, true),
            ("/Data/Apps", "Data/Apps", false, false),
            ("/Data/Artan", "Data/Artan", false, false),
            ("/System/ui/Themes", "System/ui/Themes", false, false),
            ("/Boot/boot.cfg", "Boot/boot.cfg", false, false),
            ("/Artan/Users", "Artan/Users", true, false),
        ],
    };

    for &(vfs_src, rel_dst, skip_trash, skip_logs) in subtrees {
        let rec_dst = format!("{}/{}", files_root, rel_dst);
        if let Err(e) = copy_vfs_tree_to_recovery(vfs_src, &rec_dst, &mut stats, skip_trash, skip_logs) {
            copy_res = Err(e);
            break;
        }
    }

    if let Err(e) = copy_res {
        let _ = remove_recovery_tree(&snap_root);
        let _ = fs::recovery_sync();
        return Err(e);
    }

    let created = format_now_iso();
    let meta_body = format!(
        "# Artan OS System Restore Point\nid={}\nname={}\nscope={}\ncreated={}\nos_version={}\nfiles={}\nbytes={}\n",
        snap_id,
        clean_name,
        scope.as_str(),
        created,
        artan_shared::ARTAN_OS_VERSION,
        stats.files,
        stats.bytes
    );
    let meta_path = format!("{}/meta.cfg", snap_root);
    if let Err(e) = fs::recovery_write_file(&meta_path, meta_body.as_bytes()) {
        let _ = remove_recovery_tree(&snap_root);
        let _ = fs::recovery_sync();
        return Err(e);
    }
    let _ = fs::recovery_sync();

    let info = SnapshotInfo {
        id: snap_id.clone(),
        name: clean_name.clone(),
        scope,
        created,
        os_version: String::from(artan_shared::ARTAN_OS_VERSION),
        file_count: stats.files,
        total_bytes: stats.bytes,
    };
    serial_println!(
        "[BACKUP] Created restore point '{}' ('{}', scope={}, {} files, {} B).",
        info.id,
        info.name,
        info.scope.as_str(),
        info.file_count,
        info.total_bytes
    );
    append_ops_log(&format!(
        "CREATE snapshot={} name='{}' scope={} files={} bytes={}",
        info.id,
        info.name,
        info.scope.as_str(),
        info.file_count,
        info.total_bytes
    ));
    Ok(info)
}

/// Deletes a saved restore point from `ARTAN_RECOVERY:/snapshots/<id>`.
pub fn delete_snapshot(id: &str) -> Result<(), &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required to delete restore point");
    }
    if !is_valid_snapshot_id(id) {
        return Err("Invalid restore point ID");
    }
    let snap_root = format!("snapshots/{}", id);
    if fs::recovery_stat(&snap_root).is_err() {
        return Err("Restore point not found");
    }
    remove_recovery_tree(&snap_root)?;
    let _ = fs::recovery_sync();
    serial_println!("[BACKUP] Deleted restore point '{}'.", id);
    append_ops_log(&format!("DELETE snapshot={}", id));
    Ok(())
}

/// Immediately restores a saved restore point onto `ARTAN_OS` (for Ring 0 Recovery or boot-time execution).
pub fn restore_snapshot_now(id: &str) -> Result<Vec<(u8, String)>, &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required to restore backup");
    }
    if !is_valid_snapshot_id(id) {
        return Err("Invalid restore point ID");
    }
    let meta = parse_snapshot_meta(id).ok_or("Restore point not found")?;
    let files_root = format!("snapshots/{}/files", id);
    if fs::recovery_stat(&files_root).is_err() {
        return Err("Restore point payload directory missing");
    }

    let mut out = Vec::new();
    out.push((
        TONE_ACCENT,
        format!(
            "=== Restoring System Backup '{}' ({}, {}) ===",
            meta.name,
            meta.id,
            meta.scope.as_str()
        ),
    ));

    let had_installed = fs::read_file("/Data/System/installed.cfg").ok();
    let mut stats = CopyStats::default();

    let res: Result<(), &'static str> = security::with_system_write(|| {
        clear_vfs_tree_contents("/Data/System", true);
        clear_vfs_tree_contents("/Data/Apps", false);
        clear_vfs_tree_contents("/Data/Artan", false);
        if meta.scope == BackupScope::Full {
            clear_vfs_tree_contents("/Artan/Users", false);
        }
        copy_recovery_tree_to_vfs(&files_root, "/", &mut stats)?;
        if let Some(inst_bytes) = had_installed {
            if fs::read_file("/Data/System/installed.cfg").is_err() {
                ensure_vfs_dir_all("/Data/System");
                let _ = fs::write_file("/Data/System/installed.cfg", &inst_bytes);
            }
        }
        Ok(())
    });

    res?;
    let _ = fs::sync();

    out.push((
        TONE_OK,
        format!(
            "[OK] Restored {} file(s) ({} KiB) from '{}'.",
            stats.files,
            stats.bytes / 1024,
            meta.id
        ),
    ));
    serial_println!(
        "[BACKUP] Restored snapshot '{}' ({} files, {} B).",
        meta.id,
        stats.files,
        stats.bytes
    );
    append_ops_log(&format!(
        "RESTORE snapshot={} scope={} files={} bytes={}",
        meta.id,
        meta.scope.as_str(),
        stats.files,
        stats.bytes
    ));
    Ok(out)
}

fn repair_tree_from_factory_inner(
    rec_src: &str,
    vfs_dst: &str,
    stats: &mut CopyStats,
    log: &mut Vec<(u8, String)>,
) -> Result<(), &'static str> {
    let clean_src = rec_src.trim().trim_matches('/');
    let Ok(meta) = fs::recovery_stat(clean_src) else {
        return Ok(());
    };
    match meta.kind {
        VfsNodeKind::File => {
            stats.checked = stats.checked.saturating_add(1);
            let mut needs_repair = false;
            match fs::stat(vfs_dst, false) {
                Ok(cur_meta) => {
                    if cur_meta.kind != VfsNodeKind::File || cur_meta.size != meta.size {
                        needs_repair = true;
                    } else if vfs_dst.to_ascii_lowercase().ends_with(".artapp") {
                        if let Ok(cur_bytes) = fs::read_file(vfs_dst) {
                            if verify_package(&cur_bytes).is_err() {
                                needs_repair = true;
                            }
                        } else {
                            needs_repair = true;
                        }
                    }
                }
                Err(_) => {
                    needs_repair = true;
                }
            }
            if needs_repair {
                if let Some((parent, _)) = vfs_dst.rsplit_once('/') {
                    if !parent.is_empty() {
                        ensure_vfs_dir_all(parent);
                    }
                }
                let clean_data = fs::recovery_read_file(clean_src)?;
                fs::write_file(vfs_dst, &clean_data)?;
                stats.repaired = stats.repaired.saturating_add(1);
                stats.bytes = stats.bytes.saturating_add(clean_data.len() as u64);
                log.push((TONE_WARN, format!("  [REPAIRED] {}", vfs_dst)));
            }
            Ok(())
        }
        VfsNodeKind::Directory => {
            ensure_vfs_dir_all(vfs_dst);
            let entries = fs::recovery_list_dir(clean_src)?;
            let dst_trim = vfs_dst.trim_end_matches('/');
            for ent in entries {
                if ent.name == "." || ent.name == ".." {
                    continue;
                }
                let child_src = format!("{}/{}", clean_src, ent.name);
                let child_dst = if dst_trim.is_empty() {
                    format!("/{}", ent.name)
                } else {
                    format!("{}/{}", dst_trim, ent.name)
                };
                repair_tree_from_factory_inner(&child_src, &child_dst, stats, log)?;
            }
            Ok(())
        }
        VfsNodeKind::Symlink => Ok(()),
    }
}

/// Verifies `/System` & `/Boot/boot.cfg` against `ARTAN_RECOVERY:/factory` and repairs missing/corrupt files.
pub fn repair_system_from_factory() -> Result<Vec<(u8, String)>, &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required to repair system files");
    }
    let finfo = factory_info();
    if !finfo.present {
        return Err("Factory recovery image not found on ARTAN_RECOVERY");
    }

    let mut out = Vec::new();
    out.push((
        TONE_ACCENT,
        format!(
            "=== Repairing Artan OS System Files (Factory v{}) ===",
            finfo.version
        ),
    ));

    let mut stats = CopyStats::default();
    security::with_system_write(|| -> Result<(), &'static str> {
        repair_tree_from_factory_inner("factory/System", "/System", &mut stats, &mut out)?;
        if fs::recovery_stat("factory/Boot/boot.cfg").is_ok() {
            repair_tree_from_factory_inner(
                "factory/Boot/boot.cfg",
                "/Boot/boot.cfg",
                &mut stats,
                &mut out,
            )?;
        }
        Ok(())
    })?;
    let _ = fs::sync();

    out.push((
        TONE_OK,
        format!(
            "[OK] Verified {} system file(s); repaired {} file(s) ({} KiB).",
            stats.checked,
            stats.repaired,
            stats.bytes / 1024
        ),
    ));
    serial_println!(
        "[BACKUP] System repair complete: checked={} repaired={}.",
        stats.checked,
        stats.repaired
    );
    append_ops_log(&format!(
        "REPAIR checked={} repaired={}",
        stats.checked, stats.repaired
    ));
    Ok(out)
}

/// Resets `ARTAN_OS` back to the clean factory image stored on `ARTAN_RECOVERY:/factory`.
///
/// - `keep_user_files == true` (Soft Reset): resets `/Data/System`, `/Data/Apps`, `/Data/Artan`,
///   and `/System/ui/Themes`, repairs corrupt `/System` files, and preserves `/Artan/Users`.
/// - `keep_user_files == false` (Full Reset): wipes `/Artan/Users` & `/Artan/Apps` as well,
///   restores the full factory user skeleton, and resets default user accounts (`artan` / `guest`).
pub fn factory_reset_now(keep_user_files: bool) -> Result<Vec<(u8, String)>, &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required for factory reset");
    }
    let finfo = factory_info();
    if !finfo.present {
        return Err("Factory recovery image not found on ARTAN_RECOVERY");
    }

    let mode_lbl = if keep_user_files {
        "Keep Personal Files (Soft Reset)"
    } else {
        "Full Factory Reset (Erase All Data)"
    };
    let mut out = Vec::new();
    out.push((
        TONE_ACCENT,
        format!("=== Artan OS Factory Reset: {} ===", mode_lbl),
    ));

    let preserved_users_cfg = if keep_user_files {
        fs::read_file("/Data/System/users.cfg").ok()
    } else {
        None
    };

    let mut copy_stats = CopyStats::default();
    let mut repair_stats = CopyStats::default();

    security::with_system_write(|| -> Result<(), &'static str> {
        clear_vfs_tree_contents("/Data/System", true);
        clear_vfs_tree_contents("/Data/Apps", false);
        clear_vfs_tree_contents("/Data/Artan", false);
        clear_vfs_tree_contents("/System/ui/Themes", false);

        if !keep_user_files {
            clear_vfs_tree_contents("/Artan/Users", false);
            clear_vfs_tree_contents("/Artan/Apps", false);
        }

        copy_recovery_tree_to_vfs("factory/Data", "/Data", &mut copy_stats)?;
        copy_recovery_tree_to_vfs(
            "factory/System/ui/Themes",
            "/System/ui/Themes",
            &mut copy_stats,
        )?;
        if fs::recovery_stat("factory/Boot/boot.cfg").is_ok() {
            copy_recovery_tree_to_vfs(
                "factory/Boot/boot.cfg",
                "/Boot/boot.cfg",
                &mut copy_stats,
            )?;
        }
        repair_tree_from_factory_inner("factory/System", "/System", &mut repair_stats, &mut out)?;

        if keep_user_files {
            if let Some(ucfg) = preserved_users_cfg {
                ensure_vfs_dir_all("/Data/System");
                let _ = fs::write_file("/Data/System/users.cfg", &ucfg);
            }
        } else {
            copy_recovery_tree_to_vfs("factory/Artan", "/Artan", &mut copy_stats)?;
        }
        Ok(())
    })?;

    if !keep_user_files {
        security::reset_to_defaults();
    }
    let _ = fs::sync();

    out.push((
        TONE_OK,
        format!(
            "[OK] Factory reset complete: restored {} factory file(s), verified {} / repaired {} system file(s).",
            copy_stats.files, repair_stats.checked, repair_stats.repaired
        ),
    ));
    if keep_user_files {
        out.push((
            TONE_OK,
            String::from("[OK] Personal files in /Artan/Users were preserved."),
        ));
    } else {
        out.push((
            TONE_OK,
            String::from("[OK] Default user accounts restored (artan / guest)."),
        ));
    }
    serial_println!(
        "[BACKUP] Factory reset (keep_users={}) complete: restored={} repaired={}.",
        keep_user_files,
        copy_stats.files,
        repair_stats.repaired
    );
    append_ops_log(&format!(
        "FACTORY_RESET keep_users={} restored={} repaired={}",
        keep_user_files, copy_stats.files, repair_stats.repaired
    ));
    Ok(out)
}

// ============================================================================
// Persistent Offline Pending Operation Queue (Boot-Time Execution Engine)
// ============================================================================

fn parse_pending_op_text(txt: &str) -> Option<PendingSystemOp> {
    let mut kind: Option<PendingOpKind> = None;
    let mut target = String::new();
    let mut note = String::new();
    let mut requested_at = String::new();
    for line in txt.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            let key = k.trim();
            let val = v.trim();
            match key {
                "op" => kind = PendingOpKind::from_str(val),
                "target" => target = String::from(val),
                "note" => note = String::from(val),
                "requested_at" => requested_at = String::from(val),
                _ => {}
            }
        }
    }
    Some(PendingSystemOp {
        kind: kind?,
        target,
        note,
        requested_at,
    })
}

/// Reads any scheduled offline operation from `ARTAN_RECOVERY:/pending_op.cfg` (or fallback VFS).
pub fn read_pending_op() -> Option<PendingSystemOp> {
    if let Ok(bytes) = fs::recovery_read_file(PENDING_OP_REC_PATH) {
        if let Ok(txt) = core::str::from_utf8(&bytes) {
            if let Some(op) = parse_pending_op_text(txt) {
                return Some(op);
            }
        }
    }
    if let Ok(bytes) = fs::read_file(PENDING_OP_FALLBACK_VFS) {
        if let Ok(txt) = core::str::from_utf8(&bytes) {
            return parse_pending_op_text(txt);
        }
    }
    None
}

/// Schedules an offline Ring 0 operation to run cleanly on the next boot before Desktop starts.
pub fn schedule_pending_op(
    kind: PendingOpKind,
    target: &str,
    note: &str,
) -> Result<(), &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required to schedule system operation");
    }
    if !fs::recovery_available() {
        return Err("Hidden recovery partition (ARTAN_RECOVERY) is not available");
    }
    match kind {
        PendingOpKind::RestoreSnapshot => {
            if !is_valid_snapshot_id(target) || parse_snapshot_meta(target).is_none() {
                return Err("Selected restore point does not exist");
            }
        }
        PendingOpKind::FactoryResetSoft
        | PendingOpKind::FactoryResetFull
        | PendingOpKind::RepairSystemFiles => {
            if !factory_info().present {
                return Err("Factory recovery image not found on ARTAN_RECOVERY");
            }
        }
        PendingOpKind::SystemUpdate => {
            if target.trim().is_empty() {
                return Err("Update package target required");
            }
        }
    }

    let clean_target = sanitize_meta_value(target);
    let clean_note = sanitize_meta_value(note);
    let ts = format_now_iso();
    let body = format!(
        "# Artan OS Pending Offline System Operation\nop={}\ntarget={}\nnote={}\nrequested_at={}\n",
        kind.as_str(),
        clean_target,
        clean_note,
        ts
    );
    fs::recovery_write_file(PENDING_OP_REC_PATH, body.as_bytes())?;
    let _ = fs::recovery_sync();
    serial_println!(
        "[BACKUP] Scheduled pending boot op='{}' target='{}'.",
        kind.as_str(),
        clean_target
    );
    Ok(())
}

/// Clears any scheduled offline pending operation.
pub fn clear_pending_op() -> Result<(), &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required");
    }
    clear_pending_op_internal();
    Ok(())
}

fn clear_pending_op_internal() {
    let _ = fs::recovery_remove(PENDING_OP_REC_PATH);
    let _ = fs::recovery_sync();
    security::with_system_write(|| {
        let _ = fs::remove(PENDING_OP_FALLBACK_VFS);
    });
    let _ = fs::sync();
}

/// Executes any pending offline operation queued in `ARTAN_RECOVERY:/pending_op.cfg` during early
/// Ring 0 boot (after VFS + fonts + i18n, before Ring 3 scheduler & Desktop start).
///
/// Clears `pending_op.cfg` immediately after reading so an interrupted or failed operation can
/// never trigger an infinite boot loop. Returns `true` if an operation ran and configs should be reloaded.
pub fn execute_pending_op_at_boot(splash: &mut BootSplash) -> bool {
    let Some(op) = read_pending_op() else {
        return false;
    };

    // Consume pending operation immediately on disk before running mutating I/O (anti-boot-loop guarantee).
    clear_pending_op_internal();

    serial_println!(
        "[BACKUP] Executing pending offline boot op='{}' target='{}' (requested_at='{}').",
        op.kind.as_str(),
        op.target,
        op.requested_at
    );

    let title = match op.kind {
        PendingOpKind::RestoreSnapshot => crate::i18n::tr(
            "boot.op.restore.title",
            "Restoring System Backup...",
        ),
        PendingOpKind::FactoryResetSoft => crate::i18n::tr(
            "boot.op.factory_soft.title",
            "Resetting System (Keeping Personal Files)...",
        ),
        PendingOpKind::FactoryResetFull => crate::i18n::tr(
            "boot.op.factory_full.title",
            "Performing Full Factory Reset...",
        ),
        PendingOpKind::RepairSystemFiles => crate::i18n::tr(
            "boot.op.repair.title",
            "Repairing System Files...",
        ),
        PendingOpKind::SystemUpdate => crate::i18n::tr(
            "boot.op.update.title",
            "Applying System Update...",
        ),
    };
    let note_str = if op.note.is_empty() {
        op.target.clone()
    } else {
        op.note.clone()
    };

    let st_prep = crate::i18n::tr("boot.op.stage.prepare", "Preparing recovery partition...");
    let st_apply = crate::i18n::tr(
        "boot.op.stage.apply",
        "Applying changes to system volume...",
    );
    let st_fin = crate::i18n::tr(
        "boot.op.stage.finalize",
        "Synchronizing storage & reloading settings...",
    );
    let st_done = crate::i18n::tr("boot.op.done", "Operation completed successfully.");

    splash.render_offline_op(&title, &note_str, &st_prep, 18);
    splash.render_offline_op(&title, &note_str, &st_apply, 52);

    let result = security::with_system_write(|| match op.kind {
        PendingOpKind::RestoreSnapshot => restore_snapshot_now(&op.target),
        PendingOpKind::FactoryResetSoft => factory_reset_now(true),
        PendingOpKind::FactoryResetFull => factory_reset_now(false),
        PendingOpKind::RepairSystemFiles => repair_system_from_factory(),
        PendingOpKind::SystemUpdate => {
            append_ops_log(&format!("SYSTEM_UPDATE target='{}'", op.target));
            crate::update::apply_staged_update_now(&op.target, Some(splash))
        }
    });

    splash.render_offline_op(&title, &note_str, &st_fin, 88);
    let _ = fs::sync();
    let _ = fs::recovery_sync();

    match result {
        Ok(lines) => {
            for (_, l) in &lines {
                serial_println!("[BACKUP] {}", l);
            }
            splash.render_offline_op(&title, &note_str, &st_done, 100);
        }
        Err(err) => {
            serial_println!("[BACKUP] ERROR executing pending boot op: {}", err);
            splash.render_offline_op(&title, err, &st_fin, 100);
        }
    }
    true
}
