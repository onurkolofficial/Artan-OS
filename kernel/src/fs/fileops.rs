//! # Artan OS Asynchronous Chunked File Operations Engine (`kernel/src/fs/fileops.rs`)
//!
//! Central non-blocking Ring 0 worker managing concurrent Copy, Move, Trash,
//! and Delete jobs submitted by File Manager, Desktop, and Ring 3 applications
//! via `SYS_FS_OP (JOB_SUBMIT / JOB_CTL / JOB_STATUS)`.
//!
//! ## Guarantees
//! - Pure integer arithmetic (zero floats) and zero external crates.
//! - Runs `64 KiB` cooperative chunks in round-robin across all active jobs on a
//!   dedicated kernel thread (`fileops-worker`) so large/multi-file operations
//!   never block the UI compositor or other concurrent jobs.
//! - **Lock discipline:** `FILEOPS` spinlock is NEVER held across VFS disk I/O,
//!   notifications, shell wakeups, or thread yields/sleeps.
//! - **Collision safety:** Reserves destination paths across all active/paused
//!   jobs so parallel pastes into the same directory never overwrite each other.
//! - **Cancel safety:** Cancelling a job removes partially written destination
//!   files and never deletes source files on cancelled Move/Trash operations.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use artan_shared::{fop_ctl, fop_kind, fop_state};

use crate::drivers::timer;
use crate::fs::{self, VfsNodeKind};
use crate::i18n;
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::ui::notifications::{self, NotifyTone};
use crate::ui::shell_svc;

const CHUNK_BYTES: usize = 64 * 1024;
const MAX_JOBS: usize = 16;
const MAX_DEPTH: u8 = 16;
const DONE_LINGER_TICKS: u64 = 5 * 60 * timer::TIMER_HZ; // 5 minutes @ 100 Hz before auto-pruning finished cards
const PROGRESS_NOTIFY_INTERVAL_TICKS: u64 = 15; // ~150 ms

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOpKind {
    Copy,
    Move,
    Delete,
    Trash,
    ArchiveCreate,
    ArchiveExtract,
    Custom,
}

impl FileOpKind {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            fop_kind::COPY => Some(Self::Copy),
            fop_kind::MOVE => Some(Self::Move),
            fop_kind::DELETE => Some(Self::Delete),
            fop_kind::TRASH => Some(Self::Trash),
            fop_kind::ARCHIVE_CREATE => Some(Self::ArchiveCreate),
            fop_kind::ARCHIVE_EXTRACT => Some(Self::ArchiveExtract),
            fop_kind::CUSTOM => Some(Self::Custom),
            _ => None,
        }
    }

    pub const fn as_u32(self) -> u32 {
        match self {
            Self::Copy => fop_kind::COPY,
            Self::Move => fop_kind::MOVE,
            Self::Delete => fop_kind::DELETE,
            Self::Trash => fop_kind::TRASH,
            Self::ArchiveCreate => fop_kind::ARCHIVE_CREATE,
            Self::ArchiveExtract => fop_kind::ARCHIVE_EXTRACT,
            Self::Custom => fop_kind::CUSTOM,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOpState {
    Running,
    Paused,
    Completed,
    Cancelled,
    Failed,
}

impl FileOpState {
    pub const fn as_u32(self) -> u32 {
        match self {
            Self::Running => fop_state::RUNNING,
            Self::Paused => fop_state::PAUSED,
            Self::Completed => fop_state::COMPLETED,
            Self::Cancelled => fop_state::CANCELLED,
            Self::Failed => fop_state::FAILED,
        }
    }

    pub const fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Paused)
    }

    pub const fn is_finished(self) -> bool {
        !self.is_active()
    }
}

#[derive(Clone)]
enum PlannedStep {
    CreateDir {
        dst: String,
        display: String,
    },
    CopyFile {
        src: String,
        dst: String,
        display: String,
        size: u64,
        offset: u64,
        started: bool,
        remove_src_after: bool,
        trash_info_dst: Option<(String, String)>,
    },
    RenameNode {
        src: String,
        dst: String,
        display: String,
        size_hint: u64,
        trash_info_dst: Option<(String, String)>,
    },
    RemoveFile {
        path: String,
        display: String,
        also_trashinfo: Option<String>,
    },
    RemoveEmptyDir {
        path: String,
        display: String,
    },
}

struct FileOpJob {
    id: u64,
    kind: FileOpKind,
    state: FileOpState,
    /// `None` for kernel-driven chunked jobs; `Some(pid)` for Ring 3 app-driven progress jobs.
    owner_pid: Option<u64>,
    last_notify_tick: u64,
    dest_label: String,
    first_name: String,
    source_count: u32,
    steps: Vec<PlannedStep>,
    step_idx: usize,
    total_bytes: u64,
    done_bytes: u64,
    total_items: u32,
    done_items: u32,
    current_name: String,
    error_msg: String,
    reserved_paths: Vec<String>,
    finished_tick: Option<u64>,
}

/// Read-only snapshot published to `artan.shell` via `GET_SHELL_STATE` (`FOP|...`).
#[derive(Clone)]
pub struct FileOpSnapshot {
    pub id: u64,
    pub kind: u32,
    pub state: u32,
    pub pct: u8,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub done_items: u32,
    pub total_items: u32,
    pub current_name: String,
    pub dest_label: String,
}

struct FileOpsManager {
    next_id: u64,
    rr_cursor: usize,
    jobs: Vec<FileOpJob>,
}

impl FileOpsManager {
    const fn new() -> Self {
        Self {
            next_id: 1,
            rr_cursor: 0,
            jobs: Vec::new(),
        }
    }
}

static FILEOPS: IrqSpinLock<FileOpsManager> = IrqSpinLock::new(FileOpsManager::new());
static WORKER_SPAWNED: AtomicBool = AtomicBool::new(false);
static COMPLETED_GEN: AtomicU64 = AtomicU64::new(1);

fn normalize_path(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() || t == "/" {
        return String::from("/");
    }
    let trimmed = t.trim_end_matches('/');
    if trimmed.is_empty() {
        String::from("/")
    } else if trimmed.starts_with('/') {
        String::from(trimmed)
    } else {
        format!("/{}", trimmed)
    }
}

fn leaf_name(path: &str) -> &str {
    let clean = path.trim_end_matches('/');
    if clean.is_empty() {
        "/"
    } else {
        clean.rsplit('/').next().unwrap_or(clean)
    }
}

fn parent_dir(path: &str) -> &str {
    let clean = path.trim_end_matches('/');
    match clean.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &clean[..i],
    }
}

fn join_dir_leaf(dir: &str, leaf: &str) -> String {
    let d = dir.trim_end_matches('/');
    if d.is_empty() {
        format!("/{}", leaf)
    } else {
        format!("{}/{}", d, leaf)
    }
}

fn is_protected_root(path: &str) -> bool {
    let n = normalize_path(path);
    matches!(
        n.to_ascii_lowercase().as_str(),
        "/" | "/system" | "/boot" | "/artan" | "/artan/users" | "/volumes" | "/data"
    )
}

fn is_same_or_descendant(parent: &str, candidate: &str) -> bool {
    let p = parent.trim_end_matches('/');
    let c = candidate.trim_end_matches('/');
    if p.eq_ignore_ascii_case(c) {
        return true;
    }
    if p.is_empty() {
        return true;
    }
    c.len() > p.len()
        && c[..p.len()].eq_ignore_ascii_case(p)
        && c.as_bytes()[p.len()] == b'/'
}

fn mount_root_key(path: &str) -> String {
    let n = normalize_path(path);
    let low = n.to_ascii_lowercase();
    if let Some(rest) = low.strip_prefix("/volumes/") {
        let vol = rest.split('/').next().unwrap_or("");
        if !vol.is_empty() {
            return format!("/volumes/{}", vol);
        }
    }
    if low == "/data/temp" || low.starts_with("/data/temp/") {
        return String::from("/data/temp");
    }
    String::from("/")
}

fn same_mount_root(a: &str, b: &str) -> bool {
    mount_root_key(a) == mount_root_key(b)
}

fn is_in_trash_dir(path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    low.contains("/.trash/")
}

fn path_exists_fast(path: &str) -> bool {
    fs::stat(path, false).is_ok()
}

fn resolve_unique_dest(
    dest_dir: &str,
    base_name: &str,
    is_dir: bool,
    prefer_direct: bool,
    reserved: &mut Vec<String>,
) -> String {
    let is_taken = |cand: &str, res: &[String]| -> bool {
        let low = cand.to_ascii_lowercase();
        if res.iter().any(|r| r == &low) {
            return true;
        }
        path_exists_fast(cand)
    };

    let direct = join_dir_leaf(dest_dir, base_name);
    if prefer_direct && !is_taken(&direct, reserved) {
        reserved.push(direct.to_ascii_lowercase());
        return direct;
    }
    if !is_taken(&direct, reserved) {
        reserved.push(direct.to_ascii_lowercase());
        return direct;
    }

    let (stem, ext) = if !is_dir {
        match base_name.rfind('.') {
            Some(dot) if dot > 0 => (&base_name[..dot], &base_name[dot..]),
            _ => (base_name, ""),
        }
    } else {
        (base_name, "")
    };

    for n in 2..=9999u32 {
        let name = format!("{} ({}){}", stem, n, ext);
        let cand = join_dir_leaf(dest_dir, &name);
        if !is_taken(&cand, reserved) {
            reserved.push(cand.to_ascii_lowercase());
            return cand;
        }
    }
    let fallback = join_dir_leaf(dest_dir, &format!("{}_copy{}", stem, ext));
    reserved.push(fallback.to_ascii_lowercase());
    fallback
}

fn plan_copy_tree(
    src: &str,
    dst: &str,
    remove_src_after: bool,
    top_trashinfo: Option<(String, String)>,
    steps: &mut Vec<PlannedStep>,
    total_bytes: &mut u64,
    total_items: &mut u32,
    depth: u8,
) -> Result<(), &'static str> {
    if depth > MAX_DEPTH {
        return Err("Directory nesting depth exceeded");
    }
    let meta = fs::stat(src, false)?;
    let disp = String::from(leaf_name(src));
    if meta.kind == VfsNodeKind::Directory {
        steps.push(PlannedStep::CreateDir {
            dst: String::from(dst),
            display: disp.clone(),
        });
        *total_items = total_items.saturating_add(1);
        let entries = fs::list_dir(src)?;
        for ent in entries {
            let cs = join_dir_leaf(src, &ent.name);
            let cd = join_dir_leaf(dst, &ent.name);
            plan_copy_tree(
                &cs,
                &cd,
                remove_src_after,
                None,
                steps,
                total_bytes,
                total_items,
                depth + 1,
            )?;
        }
        if let Some((ti_path, ti_body)) = top_trashinfo {
            // Attach trashinfo write to a tiny synthetic zero-step or write after directory finishes
            steps.push(PlannedStep::CopyFile {
                src: String::new(),
                dst: ti_path,
                display: disp.clone(),
                size: ti_body.len() as u64,
                offset: 0,
                started: false,
                remove_src_after: false,
                trash_info_dst: Some((String::new(), ti_body)),
            });
        }
        if remove_src_after {
            steps.push(PlannedStep::RemoveEmptyDir {
                path: String::from(src),
                display: disp,
            });
        }
        Ok(())
    } else {
        let sz = meta.size;
        *total_bytes = total_bytes.saturating_add(sz);
        *total_items = total_items.saturating_add(1);
        steps.push(PlannedStep::CopyFile {
            src: String::from(src),
            dst: String::from(dst),
            display: disp,
            size: sz,
            offset: 0,
            started: false,
            remove_src_after,
            trash_info_dst: top_trashinfo,
        });
        Ok(())
    }
}

fn plan_delete_tree(
    path: &str,
    steps: &mut Vec<PlannedStep>,
    total_items: &mut u32,
    depth: u8,
) -> Result<(), &'static str> {
    if depth > MAX_DEPTH {
        return Err("Directory nesting depth exceeded");
    }
    let meta = fs::stat(path, false)?;
    let disp = String::from(leaf_name(path));
    if meta.kind == VfsNodeKind::Directory {
        let entries = fs::list_dir(path)?;
        for ent in entries {
            let child = join_dir_leaf(path, &ent.name);
            plan_delete_tree(&child, steps, total_items, depth + 1)?;
        }
        steps.push(PlannedStep::RemoveEmptyDir {
            path: String::from(path),
            display: disp,
        });
        *total_items = total_items.saturating_add(1);
    } else {
        let also_ti = if is_in_trash_dir(path) && !path.ends_with(".trashinfo") {
            Some(format!("{}.trashinfo", path))
        } else {
            None
        };
        steps.push(PlannedStep::RemoveFile {
            path: String::from(path),
            display: disp,
            also_trashinfo: also_ti,
        });
        *total_items = total_items.saturating_add(1);
    }
    Ok(())
}

fn sum_tree_size(path: &str, depth: u8) -> u64 {
    if depth > 8 {
        return 0;
    }
    let Ok(meta) = fs::stat(path, false) else {
        return 0;
    };
    if meta.kind != VfsNodeKind::Directory {
        return meta.size;
    }
    let mut sum = 0u64;
    if let Ok(entries) = fs::list_dir(path) {
        for e in entries {
            sum = sum.saturating_add(sum_tree_size(&join_dir_leaf(path, &e.name), depth + 1));
        }
    }
    sum
}

fn ensure_worker_started() {
    if WORKER_SPAWNED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        let pid = crate::task::spawn_kernel_thread("fileops-worker", worker_loop);
        serial_println!("[FILEOPS] Started async chunked fileops-worker (PID={}).", pid);
    }
}

fn emit_error_notification(
    first_name: &str,
    source_count: u32,
    done_items: u32,
    error_msg: &str,
) {
    let items_word = i18n::tr("fop.items", "items");
    let subject = if source_count > 1 {
        format!("{} {}", done_items.max(source_count), items_word)
    } else {
        String::from(first_name)
    };
    let title = i18n::tr("fop.notif.failed", "File Operation Failed");
    let body = if error_msg.is_empty() {
        subject
    } else {
        format!("{} — {}", subject, error_msg)
    };
    notifications::push("Files", &title, &body, NotifyTone::Error);
}

/// Plans and submits a new non-blocking asynchronous file operation job.
/// Returns the monotonic `job_id` on success.
pub fn submit_job(
    kind: FileOpKind,
    sources: Vec<String>,
    dest_dir_raw: String,
) -> Result<u64, &'static str> {
    if sources.is_empty() {
        return Err("No source paths provided");
    }

    let dest_dir = if matches!(kind, FileOpKind::Delete) {
        String::new()
    } else {
        normalize_path(&dest_dir_raw)
    };
    if matches!(kind, FileOpKind::Trash) && !dest_dir.is_empty() {
        let _ = fs::create_dir(&dest_dir);
    }

    // Snapshot currently reserved destinations from active/paused jobs (brief lock)
    let mut reserved_all: Vec<String> = {
        let mgr = FILEOPS.lock();
        let mut v = Vec::new();
        for j in &mgr.jobs {
            if j.state.is_active() {
                v.extend(j.reserved_paths.iter().cloned());
            }
        }
        v
    };
    let mut own_reserved: Vec<String> = Vec::new();

    let mut steps: Vec<PlannedStep> = Vec::new();
    let mut total_bytes: u64 = 0;
    let mut total_items: u32 = 0;
    let mut first_name = String::new();
    let mut valid_sources: u32 = 0;

    for raw_src in sources {
        let src = normalize_path(&raw_src);
        if src == "/" {
            continue;
        }
        if matches!(kind, FileOpKind::Move | FileOpKind::Delete | FileOpKind::Trash)
            && is_protected_root(&src)
        {
            continue;
        }
        let Ok(meta) = fs::stat(&src, false) else {
            continue;
        };
        let is_dir = meta.kind == VfsNodeKind::Directory;
        let base = String::from(leaf_name(&src));
        if first_name.is_empty() {
            first_name = base.clone();
        }

        match kind {
            FileOpKind::Copy => {
                if is_dir && is_same_or_descendant(&src, &dest_dir) {
                    continue;
                }
                let dst = resolve_unique_dest(&dest_dir, &base, is_dir, false, &mut reserved_all);
                own_reserved.push(dst.to_ascii_lowercase());
                if plan_copy_tree(
                    &src,
                    &dst,
                    false,
                    None,
                    &mut steps,
                    &mut total_bytes,
                    &mut total_items,
                    0,
                )
                .is_ok()
                {
                    valid_sources += 1;
                }
            }
            FileOpKind::Move => {
                if is_dir && is_same_or_descendant(&src, &dest_dir) {
                    continue;
                }
                if parent_dir(&src).eq_ignore_ascii_case(&dest_dir) {
                    continue;
                }
                let dst = resolve_unique_dest(&dest_dir, &base, is_dir, true, &mut reserved_all);
                own_reserved.push(dst.to_ascii_lowercase());
                if same_mount_root(&src, &dest_dir) {
                    let sz = if is_dir { sum_tree_size(&src, 0) } else { meta.size };
                    total_bytes = total_bytes.saturating_add(sz);
                    total_items = total_items.saturating_add(1);
                    steps.push(PlannedStep::RenameNode {
                        src,
                        dst,
                        display: base,
                        size_hint: sz,
                        trash_info_dst: None,
                    });
                    valid_sources += 1;
                } else if plan_copy_tree(
                    &src,
                    &dst,
                    true,
                    None,
                    &mut steps,
                    &mut total_bytes,
                    &mut total_items,
                    0,
                )
                .is_ok()
                {
                    valid_sources += 1;
                }
            }
            FileOpKind::Trash => {
                if is_dir && is_same_or_descendant(&src, &dest_dir) {
                    continue;
                }
                let dst = resolve_unique_dest(&dest_dir, &base, is_dir, false, &mut reserved_all);
                own_reserved.push(dst.to_ascii_lowercase());
                let ti = (format!("{}.trashinfo", dst), format!("orig={}\n", src));
                if same_mount_root(&src, &dest_dir) {
                    let sz = if is_dir { sum_tree_size(&src, 0) } else { meta.size };
                    total_bytes = total_bytes.saturating_add(sz);
                    total_items = total_items.saturating_add(1);
                    steps.push(PlannedStep::RenameNode {
                        src,
                        dst,
                        display: base,
                        size_hint: sz,
                        trash_info_dst: Some(ti),
                    });
                    valid_sources += 1;
                } else if plan_copy_tree(
                    &src,
                    &dst,
                    true,
                    Some(ti),
                    &mut steps,
                    &mut total_bytes,
                    &mut total_items,
                    0,
                )
                .is_ok()
                {
                    valid_sources += 1;
                }
            }
            FileOpKind::Delete => {
                if plan_delete_tree(&src, &mut steps, &mut total_items, 0).is_ok() {
                    valid_sources += 1;
                }
            }
            FileOpKind::ArchiveCreate | FileOpKind::ArchiveExtract | FileOpKind::Custom => {
                return Err("External file op kinds must use JOB_BEGIN_EXT");
            }
        }
    }

    if steps.is_empty() || valid_sources == 0 {
        return Err("No valid items to process");
    }

    let dest_label = match kind {
        FileOpKind::Delete
        | FileOpKind::ArchiveCreate
        | FileOpKind::ArchiveExtract
        | FileOpKind::Custom => String::new(),
        FileOpKind::Trash => i18n::tr("filemanager.place.trash", "Trash"),
        FileOpKind::Copy | FileOpKind::Move => String::from(leaf_name(&dest_dir)),
    };
    let initial_name = first_name.clone();

    let job_id = {
        let mut mgr = FILEOPS.lock();
        if mgr.jobs.len() >= MAX_JOBS {
            if let Some(pos) = mgr.jobs.iter().position(|j| j.state.is_finished()) {
                mgr.jobs.remove(pos);
            } else {
                return Err("Maximum concurrent file operations reached");
            }
        }
        let id = mgr.next_id;
        mgr.next_id += 1;
        mgr.jobs.push(FileOpJob {
            id,
            kind,
            state: FileOpState::Running,
            owner_pid: None,
            last_notify_tick: 0,
            dest_label: dest_label.clone(),
            first_name: first_name.clone(),
            source_count: valid_sources,
            steps,
            step_idx: 0,
            total_bytes,
            done_bytes: 0,
            total_items: total_items.max(1),
            done_items: 0,
            current_name: initial_name,
            error_msg: String::new(),
            reserved_paths: own_reserved,
            finished_tick: None,
        });
        id
    };

    ensure_worker_started();
    shell_svc::notify_panel_state_changed();
    serial_println!(
        "[FILEOPS] Job #{} submitted (kind={}, sources={}, items={}, bytes={}).",
        job_id,
        kind.as_u32(),
        valid_sources,
        total_items,
        total_bytes
    );
    Ok(job_id)
}

/// Registers an externally-driven Ring 3 progress job (e.g., Archive creation/extraction)
/// inside the unified bottom-corner system File Operations overlay.
pub fn begin_external_job(
    owner_pid: u64,
    kind: FileOpKind,
    current_name: String,
    dest_label: String,
    total_items: u32,
    total_bytes: u64,
) -> Result<u64, &'static str> {
    let now = timer::ticks();
    let job_id = {
        let mut mgr = FILEOPS.lock();
        if mgr.jobs.len() >= MAX_JOBS {
            if let Some(pos) = mgr.jobs.iter().position(|j| j.state.is_finished()) {
                mgr.jobs.remove(pos);
            } else {
                return Err("Maximum concurrent file operations reached");
            }
        }
        let id = mgr.next_id;
        mgr.next_id += 1;
        mgr.jobs.push(FileOpJob {
            id,
            kind,
            state: FileOpState::Running,
            owner_pid: Some(owner_pid),
            last_notify_tick: now,
            dest_label,
            first_name: current_name.clone(),
            source_count: total_items.max(1),
            steps: Vec::new(),
            step_idx: 0,
            total_bytes,
            done_bytes: 0,
            total_items: total_items.max(1),
            done_items: 0,
            current_name,
            error_msg: String::new(),
            reserved_paths: Vec::new(),
            finished_tick: None,
        });
        id
    };

    ensure_worker_started();
    shell_svc::notify_panel_state_changed();
    Ok(job_id)
}

/// Updates progress and/or terminal state for a Ring 3 app-owned external job.
/// Returns the authoritative live `fop_state::*` so the caller can honor user Pause/Cancel clicks.
#[allow(clippy::too_many_arguments)]
pub fn update_external_job(
    owner_pid: u64,
    job_id: u64,
    desired_state: u32,
    current_name: Option<String>,
    done_items: u32,
    total_items: u32,
    done_bytes: u64,
    total_bytes: u64,
) -> Option<u32> {
    let now = timer::ticks();
    let mut should_notify = false;
    let mut bumped_gen = false;

    let live_state = {
        let mut mgr = FILEOPS.lock();
        let job = mgr
            .jobs
            .iter_mut()
            .find(|j| j.id == job_id && j.owner_pid == Some(owner_pid))?;

        // Never overwrite a user-triggered cancellation
        if job.state == FileOpState::Cancelled {
            return Some(fop_state::CANCELLED);
        }
        // Preserve user-triggered Pause while caller reports Running
        if job.state == FileOpState::Paused && desired_state == fop_state::RUNNING {
            return Some(fop_state::PAUSED);
        }

        if let Some(name) = current_name {
            if !name.is_empty() {
                job.current_name = name;
            }
        }
        if total_items > 0 {
            job.total_items = total_items;
        }
        job.done_items = done_items.min(job.total_items);
        if total_bytes > 0 {
            job.total_bytes = total_bytes;
        }
        job.done_bytes = done_bytes.min(job.total_bytes.max(done_bytes));

        let prev_finished = job.state.is_finished();
        match desired_state {
            fop_state::COMPLETED => {
                job.state = FileOpState::Completed;
                job.done_items = job.total_items;
                job.done_bytes = job.total_bytes;
                job.finished_tick = Some(now);
                should_notify = true;
                if !prev_finished {
                    bumped_gen = true;
                }
            }
            fop_state::CANCELLED => {
                job.state = FileOpState::Cancelled;
                job.finished_tick = Some(now);
                should_notify = true;
                if !prev_finished {
                    bumped_gen = true;
                }
            }
            fop_state::FAILED => {
                job.state = FileOpState::Failed;
                job.finished_tick = Some(now);
                should_notify = true;
                if !prev_finished {
                    bumped_gen = true;
                }
            }
            _ => {
                if now.saturating_sub(job.last_notify_tick) >= PROGRESS_NOTIFY_INTERVAL_TICKS {
                    job.last_notify_tick = now;
                    should_notify = true;
                }
            }
        }

        job.state.as_u32()
    };

    if bumped_gen {
        COMPLETED_GEN.fetch_add(1, Ordering::AcqRel);
    }
    if should_notify {
        shell_svc::notify_panel_state_changed();
    }
    Some(live_state)
}

/// Controls an active/paused/finished background file operation job.
pub fn control_job(id: u64, ctl: u32) -> bool {
    let mut partial_cleanup: Option<String> = None;
    let mut was_cancelled = false;
    let mut changed = false;

    {
        let mut mgr = FILEOPS.lock();
        if let Some(pos) = mgr.jobs.iter().position(|j| j.id == id) {
            let job = &mut mgr.jobs[pos];
            match ctl {
                fop_ctl::PAUSE => {
                    if job.state == FileOpState::Running {
                        job.state = FileOpState::Paused;
                        changed = true;
                    }
                }
                fop_ctl::RESUME => {
                    if job.state == FileOpState::Paused {
                        job.state = FileOpState::Running;
                        changed = true;
                    }
                }
                fop_ctl::CANCEL => {
                    if job.state.is_active() {
                        if let Some(PlannedStep::CopyFile {
                            dst,
                            started,
                            offset,
                            size,
                            ..
                        }) = job.steps.get(job.step_idx)
                        {
                            if *started && *offset < *size && !dst.is_empty() {
                                partial_cleanup = Some(dst.clone());
                            }
                        }
                        job.state = FileOpState::Cancelled;
                        job.finished_tick = Some(timer::ticks());
                        job.reserved_paths.clear();
                        was_cancelled = true;
                        changed = true;
                    }
                }
                fop_ctl::DISMISS => {
                    if job.state.is_finished() {
                        mgr.jobs.remove(pos);
                        changed = true;
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(partial) = partial_cleanup {
        let _ = fs::remove(&partial);
        let _ = fs::sync();
    }
    if was_cancelled {
        COMPLETED_GEN.fetch_add(1, Ordering::AcqRel);
    }
    if changed {
        shell_svc::notify_panel_state_changed();
    }
    changed
}

/// Returns the number of currently active (`Running | Paused`) file operation jobs.
pub fn active_count() -> u32 {
    let mgr = FILEOPS.lock();
    mgr.jobs.iter().filter(|j| j.state.is_active()).count() as u32
}

/// Returns the monotonic generation counter bumped whenever any job finishes or is cancelled.
#[inline]
pub fn completed_gen() -> u64 {
    COMPLETED_GEN.load(Ordering::Acquire)
}

/// Returns a snapshot of active and recently finished jobs for `artan.shell`.
pub fn snapshot() -> Vec<FileOpSnapshot> {
    let mgr = FILEOPS.lock();
    let mut out = Vec::with_capacity(mgr.jobs.len());
    for j in &mgr.jobs {
        let pct: u8 = if j.state == FileOpState::Completed {
            100
        } else if j.total_bytes > 0 {
            ((j.done_bytes.saturating_mul(100)) / j.total_bytes).min(100) as u8
        } else if j.total_items > 0 {
            (((j.done_items as u64).saturating_mul(100)) / (j.total_items as u64)).min(100) as u8
        } else {
            0
        };
        out.push(FileOpSnapshot {
            id: j.id,
            kind: j.kind.as_u32(),
            state: j.state.as_u32(),
            pct,
            done_bytes: j.done_bytes,
            total_bytes: j.total_bytes,
            done_items: j.done_items,
            total_items: j.total_items,
            current_name: j.current_name.clone(),
            dest_label: j.dest_label.clone(),
        });
    }
    out.sort_by(|a, b| {
        let a_active = matches!(a.state, fop_state::RUNNING | fop_state::PAUSED);
        let b_active = matches!(b.state, fop_state::RUNNING | fop_state::PAUSED);
        b_active.cmp(&a_active).then_with(|| b.id.cmp(&a.id))
    });
    out
}

#[derive(Clone)]
enum WorkUnit {
    CreateDir {
        job_id: u64,
        step_idx: usize,
        dst: String,
    },
    CopyChunk {
        job_id: u64,
        step_idx: usize,
        src: String,
        dst: String,
        size: u64,
        offset: u64,
        remove_src_after: bool,
        trash_info_dst: Option<(String, String)>,
    },
    RenameNode {
        job_id: u64,
        step_idx: usize,
        src: String,
        dst: String,
        size_hint: u64,
        trash_info_dst: Option<(String, String)>,
    },
    RemoveFile {
        job_id: u64,
        step_idx: usize,
        path: String,
        also_trashinfo: Option<String>,
    },
    RemoveEmptyDir {
        job_id: u64,
        step_idx: usize,
        path: String,
    },
}

fn is_job_still_running(job_id: u64) -> bool {
    let mgr = FILEOPS.lock();
    mgr.jobs
        .iter()
        .find(|j| j.id == job_id)
        .map(|j| j.state == FileOpState::Running)
        .unwrap_or(false)
}

fn worker_loop() {
    let mut chunk_buf = vec![0u8; CHUNK_BYTES];
    let mut last_notify_tick: u64 = 0;

    loop {
        let now = timer::ticks();

        // 1. Prune lingered finished cards & pop the next single work unit in round-robin
        let (pruned, unit_opt) = {
            let mut mgr = FILEOPS.lock();
            let before = mgr.jobs.len();
            mgr.jobs.retain(|j| {
                if let Some(ft) = j.finished_tick {
                    now.saturating_sub(ft) < DONE_LINGER_TICKS
                } else {
                    true
                }
            });
            let pruned = mgr.jobs.len() != before;

            let n = mgr.jobs.len();
            let mut picked: Option<WorkUnit> = None;
            if n > 0 {
                let start = mgr.rr_cursor % n;
                for off in 0..n {
                    let idx = (start + off) % n;
                    if mgr.jobs[idx].owner_pid.is_some()
                        || mgr.jobs[idx].state != FileOpState::Running
                    {
                        continue;
                    }
                    mgr.rr_cursor = (idx + 1) % n;
                    let jid = mgr.jobs[idx].id;
                    let sidx = mgr.jobs[idx].step_idx;
                    if let Some(step) = mgr.jobs[idx].steps.get_mut(sidx) {
                        match step {
                            PlannedStep::CreateDir { dst, display } => {
                                let d = dst.clone();
                                let disp = display.clone();
                                mgr.jobs[idx].current_name = disp;
                                picked = Some(WorkUnit::CreateDir {
                                    job_id: jid,
                                    step_idx: sidx,
                                    dst: d,
                                });
                            }
                            PlannedStep::CopyFile {
                                src,
                                dst,
                                display,
                                size,
                                offset,
                                started,
                                remove_src_after,
                                trash_info_dst,
                            } => {
                                *started = true;
                                let u = WorkUnit::CopyChunk {
                                    job_id: jid,
                                    step_idx: sidx,
                                    src: src.clone(),
                                    dst: dst.clone(),
                                    size: *size,
                                    offset: *offset,
                                    remove_src_after: *remove_src_after,
                                    trash_info_dst: trash_info_dst.clone(),
                                };
                                let disp = display.clone();
                                mgr.jobs[idx].current_name = disp;
                                picked = Some(u);
                            }
                            PlannedStep::RenameNode {
                                src,
                                dst,
                                display,
                                size_hint,
                                trash_info_dst,
                            } => {
                                let u = WorkUnit::RenameNode {
                                    job_id: jid,
                                    step_idx: sidx,
                                    src: src.clone(),
                                    dst: dst.clone(),
                                    size_hint: *size_hint,
                                    trash_info_dst: trash_info_dst.clone(),
                                };
                                let disp = display.clone();
                                mgr.jobs[idx].current_name = disp;
                                picked = Some(u);
                            }
                            PlannedStep::RemoveFile {
                                path,
                                display,
                                also_trashinfo,
                            } => {
                                let u = WorkUnit::RemoveFile {
                                    job_id: jid,
                                    step_idx: sidx,
                                    path: path.clone(),
                                    also_trashinfo: also_trashinfo.clone(),
                                };
                                let disp = display.clone();
                                mgr.jobs[idx].current_name = disp;
                                picked = Some(u);
                            }
                            PlannedStep::RemoveEmptyDir { path, display } => {
                                let u = WorkUnit::RemoveEmptyDir {
                                    job_id: jid,
                                    step_idx: sidx,
                                    path: path.clone(),
                                };
                                let disp = display.clone();
                                mgr.jobs[idx].current_name = disp;
                                picked = Some(u);
                            }
                        }
                    }
                    break;
                }
            }
            (pruned, picked)
        };

        if pruned {
            shell_svc::notify_panel_state_changed();
        }

        let Some(unit) = unit_opt else {
            crate::task::sleep_ms(40);
            continue;
        };

        // 2. Execute ONE small VFS operation completely outside `FILEOPS` lock
        let mut step_done = false;
        let mut bytes_delta: u64 = 0;
        let mut items_delta: u32 = 0;
        let mut err_opt: Option<&'static str> = None;
        let mut cleanup_dst_if_cancelled: Option<String> = None;
        let job_id: u64;
        let unit_step_idx: usize;

        match unit {
            WorkUnit::CreateDir {
                job_id: jid,
                step_idx,
                dst,
            } => {
                job_id = jid;
                unit_step_idx = step_idx;
                match fs::create_dir(&dst) {
                    Ok(()) => {
                        step_done = true;
                        items_delta = 1;
                    }
                    Err(e) => {
                        if fs::dir_exists(&dst) {
                            step_done = true;
                            items_delta = 1;
                        } else {
                            err_opt = Some(e);
                        }
                    }
                }
            }
            WorkUnit::CopyChunk {
                job_id: jid,
                step_idx,
                src,
                dst,
                size,
                offset,
                remove_src_after,
                trash_info_dst,
            } => {
                job_id = jid;
                unit_step_idx = step_idx;
                // Synthetic directory .trashinfo write when `src` is empty
                if src.is_empty() {
                    if let Some((_, ref ti_body)) = trash_info_dst {
                        let _ = fs::write_file(&dst, ti_body.as_bytes());
                    }
                    step_done = true;
                } else if size == 0 {
                    match fs::write_file_chunk(&dst, 0, &[], 0, true) {
                        Ok(()) => {
                            step_done = true;
                            items_delta = 1;
                            if let Some((ref ti_p, ref ti_b)) = trash_info_dst {
                                if !ti_p.is_empty() {
                                    let _ = fs::write_file(ti_p, ti_b.as_bytes());
                                }
                            }
                            if remove_src_after && is_job_still_running(jid) {
                                let _ = fs::remove(&src);
                            }
                        }
                        Err(e) => err_opt = Some(e),
                    }
                } else {
                    let want = ((size.saturating_sub(offset)) as usize).min(CHUNK_BYTES);
                    match fs::read_file_range(&src, offset as usize, &mut chunk_buf[..want]) {
                        Ok((got, _)) => {
                            if got == 0 {
                                step_done = true;
                                items_delta = 1;
                            } else {
                                match fs::write_file_chunk(
                                    &dst,
                                    offset as usize,
                                    &chunk_buf[..got],
                                    size as usize,
                                    offset == 0,
                                ) {
                                    Ok(()) => {
                                        bytes_delta = got as u64;
                                        let next_off = offset.saturating_add(got as u64);
                                        if next_off >= size {
                                            step_done = true;
                                            items_delta = 1;
                                            if let Some((ref ti_p, ref ti_b)) = trash_info_dst {
                                                if !ti_p.is_empty() {
                                                    let _ = fs::write_file(ti_p, ti_b.as_bytes());
                                                }
                                            }
                                            if remove_src_after && is_job_still_running(jid) {
                                                let _ = fs::remove(&src);
                                            }
                                        } else {
                                            cleanup_dst_if_cancelled = Some(dst);
                                        }
                                    }
                                    Err(e) => err_opt = Some(e),
                                }
                            }
                        }
                        Err(e) => err_opt = Some(e),
                    }
                }
            }
            WorkUnit::RenameNode {
                job_id: jid,
                step_idx,
                src,
                dst,
                size_hint,
                trash_info_dst,
            } => {
                job_id = jid;
                unit_step_idx = step_idx;
                match fs::rename(&src, &dst) {
                    Ok(()) => {
                        if let Some((ref ti_p, ref ti_b)) = trash_info_dst {
                            if !ti_p.is_empty() {
                                let _ = fs::write_file(ti_p, ti_b.as_bytes());
                            }
                        }
                        bytes_delta = size_hint;
                        items_delta = 1;
                        step_done = true;
                    }
                    Err(e) => err_opt = Some(e),
                }
            }
            WorkUnit::RemoveFile {
                job_id: jid,
                step_idx,
                path,
                also_trashinfo,
            } => {
                job_id = jid;
                unit_step_idx = step_idx;
                match fs::remove(&path) {
                    Ok(()) => {
                        if let Some(ti) = also_trashinfo {
                            let _ = fs::remove(&ti);
                        }
                        items_delta = 1;
                        step_done = true;
                    }
                    Err(e) => err_opt = Some(e),
                }
            }
            WorkUnit::RemoveEmptyDir {
                job_id: jid,
                step_idx,
                path,
            } => {
                job_id = jid;
                unit_step_idx = step_idx;
                match fs::remove(&path) {
                    Ok(()) => {
                        items_delta = 1;
                        step_done = true;
                    }
                    Err(e) => err_opt = Some(e),
                }
            }
        }

        // 3. Commit progress under lock & detect completion/cancellation/error
        enum FinishOutcome {
            Completed,
            Failed(String, u32, u32, String),
        }

        let mut was_cancelled_mid_chunk = false;
        let mut finish_event: Option<FinishOutcome> = None;

        {
            let mut mgr = FILEOPS.lock();
            if let Some(job) = mgr.jobs.iter_mut().find(|j| j.id == job_id) {
                if job.state == FileOpState::Cancelled {
                    was_cancelled_mid_chunk = true;
                } else if let Some(err) = err_opt {
                    job.state = FileOpState::Failed;
                    job.error_msg = String::from(err);
                    job.finished_tick = Some(timer::ticks());
                    job.reserved_paths.clear();
                    finish_event = Some(FinishOutcome::Failed(
                        job.first_name.clone(),
                        job.source_count,
                        job.done_items,
                        job.error_msg.clone(),
                    ));
                } else {
                    job.done_bytes = job.done_bytes.saturating_add(bytes_delta);
                    job.done_items = job.done_items.saturating_add(items_delta);
                    if step_done {
                        job.step_idx = unit_step_idx + 1;
                    } else if let Some(PlannedStep::CopyFile { offset, .. }) =
                        job.steps.get_mut(unit_step_idx)
                    {
                        *offset = offset.saturating_add(bytes_delta);
                    }

                    if job.step_idx >= job.steps.len() {
                        job.state = FileOpState::Completed;
                        job.done_bytes = job.total_bytes;
                        job.done_items = job.total_items;
                        job.finished_tick = Some(timer::ticks());
                        job.reserved_paths.clear();
                        finish_event = Some(FinishOutcome::Completed);
                    }
                }
            }
        }

        if was_cancelled_mid_chunk {
            if let Some(partial) = cleanup_dst_if_cancelled {
                let _ = fs::remove(&partial);
                let _ = fs::sync();
            }
        }

        if let Some(outcome) = finish_event {
            let _ = fs::sync();
            COMPLETED_GEN.fetch_add(1, Ordering::AcqRel);
            if let FinishOutcome::Failed(fname, scnt, ditems, emsg) = outcome {
                emit_error_notification(&fname, scnt, ditems, &emsg);
            }
            shell_svc::notify_panel_state_changed();
            last_notify_tick = timer::ticks();
        } else {
            let t = timer::ticks();
            if t.saturating_sub(last_notify_tick) >= PROGRESS_NOTIFY_INTERVAL_TICKS {
                last_notify_tick = t;
                shell_svc::notify_panel_state_changed();
            }
        }

        crate::task::yield_now();
    }
}
