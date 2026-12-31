//! # Background Command & `.artsc` Script Job Runner (`kernel/src/task/jobs.rs`)
//!
//! Runs shell commands and `.artsc` scripts asynchronously on a dedicated
//! preemptible Ring 0 worker thread (`artan_bg_worker`), buffering stdout and
//! delivering live completion summaries to Ring 3 Terminal via `enqueue_console_output`.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::drivers::timer;
use crate::serial_println;
use crate::shell::{self, StringShellSink};
use crate::sync::IrqSpinLock;

const MAX_BG_JOBS: usize = 32;
const MAX_OUTPUT_BYTES: usize = 65536;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgJobState {
    Queued,
    Running,
    Done(i32),
    Cancelled,
}

impl BgJobState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Running => "Running",
            Self::Done(0) => "Done",
            Self::Done(_) => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone)]
pub struct BgJobSnapshot {
    pub id: u32,
    pub pid: u64,
    pub command: String,
    pub state: BgJobState,
    pub started_ms: u64,
    pub finished_ms: u64,
}

struct BgJobEntry {
    id: u32,
    pid: u64,
    command: String,
    state: BgJobState,
    started_ms: u64,
    finished_ms: u64,
    output: String,
    silent: bool,
}

struct JobManager {
    next_id: u32,
    jobs: Vec<BgJobEntry>,
    queue: VecDeque<u32>,
}

impl JobManager {
    const fn new() -> Self {
        Self {
            next_id: 1,
            jobs: Vec::new(),
            queue: VecDeque::new(),
        }
    }
}

static JOB_MGR: IrqSpinLock<JobManager> = IrqSpinLock::new(JobManager::new());
static WORKER_STARTED: AtomicBool = AtomicBool::new(false);
static WORKER_PID: AtomicU64 = AtomicU64::new(0);

fn ensure_worker_started() {
    if WORKER_STARTED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        let pid = super::spawn_kernel_thread("artan_bg_worker", bg_worker_loop);
        WORKER_PID.store(pid, Ordering::Release);
        serial_println!("[JOBS] Background command worker started (PID={}).", pid);
    }
}

fn bg_worker_loop() {
    loop {
        let next_job = {
            let mut mgr = JOB_MGR.lock();
            let mut found = None;
            while let Some(jid) = mgr.queue.pop_front() {
                if let Some(job) = mgr.jobs.iter_mut().find(|j| j.id == jid) {
                    if job.state == BgJobState::Queued {
                        job.state = BgJobState::Running;
                        job.pid = WORKER_PID.load(Ordering::Acquire);
                        job.started_ms = timer::uptime_ms();
                        found = Some((jid, job.command.clone()));
                        break;
                    }
                }
            }
            found
        };

        let Some((jid, cmd)) = next_job else {
            super::sleep_ms(50);
            continue;
        };

        let mut cap = StringShellSink::new();
        let code = shell::execute_command_with_status(&cmd, &mut cap);
        let fin_ms = timer::uptime_ms();

        let mut output = cap.buf;
        if output.len() > MAX_OUTPUT_BYTES {
            output.truncate(MAX_OUTPUT_BYTES);
            output.push_str("\n...[truncated]\n");
        }

        let (cancelled, silent) = {
            let mut mgr = JOB_MGR.lock();
            if let Some(job) = mgr.jobs.iter_mut().find(|j| j.id == jid) {
                let was_cancelled = job.state == BgJobState::Cancelled;
                if !was_cancelled {
                    job.state = BgJobState::Done(code);
                }
                job.finished_ms = fin_ms;
                job.output = output;
                (was_cancelled, job.silent)
            } else {
                (false, true)
            }
        };

        if !cancelled && !silent {
            let summary = format!("[job #{}] done (exit={}) — {}\n", jid, code, cmd);
            super::enqueue_console_output(&summary);
            serial_println!("[JOBS] {}", summary.trim());
        }
    }
}

fn submit_bg_job_inner(cmd: &str, silent: bool) -> Result<u32, &'static str> {
    let clean = cmd.trim();
    if clean.is_empty() {
        return Err("empty background command");
    }
    ensure_worker_started();

    let mut mgr = JOB_MGR.lock();
    let id = mgr.next_id;
    mgr.next_id = mgr.next_id.wrapping_add(1).max(1);
    if mgr.jobs.len() >= MAX_BG_JOBS {
        if let Some(pos) = mgr
            .jobs
            .iter()
            .position(|j| matches!(j.state, BgJobState::Done(_) | BgJobState::Cancelled))
        {
            mgr.jobs.remove(pos);
        } else {
            return Err("background job table full (max 32 active jobs)");
        }
    }
    mgr.jobs.push(BgJobEntry {
        id,
        pid: WORKER_PID.load(Ordering::Acquire),
        command: String::from(clean),
        state: BgJobState::Queued,
        started_ms: timer::uptime_ms(),
        finished_ms: 0,
        output: String::new(),
        silent,
    });
    mgr.queue.push_back(id);
    Ok(id)
}

/// Submits a shell command or `.artsc` script for asynchronous background execution.
pub fn submit_bg_job(cmd: &str) -> Result<u32, &'static str> {
    submit_bg_job_inner(cmd, false)
}

/// Submits a silent background shell command (no Terminal console completion banner),
/// intended for non-blocking Ring 3 GUI apps polling via `jobpoll`.
pub fn submit_bg_job_silent(cmd: &str) -> Result<u32, &'static str> {
    submit_bg_job_inner(cmd, true)
}

/// Returns a snapshot of all tracked background jobs.
pub fn list_jobs() -> Vec<BgJobSnapshot> {
    let mgr = JOB_MGR.lock();
    mgr.jobs
        .iter()
        .map(|j| BgJobSnapshot {
            id: j.id,
            pid: j.pid,
            command: j.command.clone(),
            state: j.state,
            started_ms: j.started_ms,
            finished_ms: j.finished_ms,
        })
        .collect()
}

/// Returns `(command, state, captured_output)` for job `id`.
pub fn job_output(id: u32) -> Option<(String, BgJobState, String)> {
    let mgr = JOB_MGR.lock();
    mgr.jobs
        .iter()
        .find(|j| j.id == id)
        .map(|j| (j.command.clone(), j.state, j.output.clone()))
}

/// Polls a background job and consumes its entry + output once finished or cancelled.
pub fn poll_job_consume(id: u32) -> Option<(BgJobState, Option<String>)> {
    let mut mgr = JOB_MGR.lock();
    let pos = mgr.jobs.iter().position(|j| j.id == id)?;
    let st = mgr.jobs[pos].state;
    if matches!(st, BgJobState::Queued | BgJobState::Running) {
        Some((st, None))
    } else {
        let entry = mgr.jobs.remove(pos);
        Some((st, Some(entry.output)))
    }
}

/// Marks a queued or running background job as cancelled.
pub fn cancel_job(id: u32) -> bool {
    let mut mgr = JOB_MGR.lock();
    if let Some(job) = mgr.jobs.iter_mut().find(|j| j.id == id) {
        if matches!(job.state, BgJobState::Queued | BgJobState::Running) {
            job.state = BgJobState::Cancelled;
            job.finished_ms = timer::uptime_ms();
            return true;
        }
    }
    false
}
