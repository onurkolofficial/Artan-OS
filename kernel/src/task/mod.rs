//! # Preemptive Multitasking & Process Scheduler (`kernel/src/task/mod.rs`)
//!
//! Manages Ring 0 kernel threads and isolated Ring 3 user processes (each with
//! its own per-process `CR3` page table hierarchy), Round-Robin preemptive
//! scheduling (`40 ms` quantum), sleep timers, foreground `PID` wait helpers,
//! and zero-leak zombie process reclamation.

pub mod elf_loader;
pub mod user;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::arch::gdt::{
    set_tss_rsp0, KERNEL_CODE_SELECTOR, KERNEL_DATA_SELECTOR, USER_CODE_SELECTOR,
    USER_DATA_SELECTOR,
};
use crate::arch::idt::InterruptFrame;
use crate::arch::syscall::set_kernel_rsp;
use crate::drivers::timer;
use crate::memory::{pmm, vmm};
use crate::serial_println;
use crate::sync::IrqSpinLock;

/// Stack size allocated on the kernel heap for each spawned task (`16 KiB`).
const TASK_KERNEL_STACK_SIZE: usize = 16 * 1024;

/// Preemptive Round-Robin time slice in PIT ticks (`4` ticks = `40 ms` at `100 Hz`).
const TIME_SLICE_TICKS: u64 = 4;

/// Default `RFLAGS` for newly spawned tasks (`IF = 1` bit 9, reserved bit 1 = `1`).
const INITIAL_RFLAGS: u64 = 0x0202;

/// Lifecycle state of a scheduled kernel thread or Ring 3 user process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Running,
    Ready,
    Sleeping { wake_tick: u64 },
    Exited(i32),
}

/// Read-only snapshot of a single task for diagnostic display (`tasks` command).
#[derive(Debug, Clone)]
pub struct TaskSnapshot {
    pub pid: u64,
    pub name: String,
    pub ring: u8,
    pub state: TaskState,
    pub cpu_ticks: u64,
}

/// Aggregate scheduler telemetry displayed in the status bar and shell.
#[derive(Debug, Clone, Copy)]
pub struct SchedulerStats {
    pub active_tasks: usize,
    pub context_switches: u64,
    pub bg_heartbeats: u64,
    pub reaped_tasks: u64,
}

/// Task Control Block (TCB) representing either a Ring 0 thread or Ring 3 process.
struct Task {
    pid: u64,
    name: String,
    ring: u8,
    state: TaskState,
    saved_rsp: u64,
    kernel_stack_top: u64,
    /// Physical `PML4` root (`CR3`) for this task's virtual address space.
    cr3: u64,
    /// Owned heap buffer backing this task's kernel stack (`None` for boot PID 0).
    _kernel_stack: Option<Vec<u8>>,
    /// All physical frames exclusively owned by this process (user code/data/stack + user page tables).
    owned_frames: Vec<u64>,
    cpu_ticks: u64,
}

/// Global Round-Robin scheduler state protected by [`SCHEDULER`].
struct Scheduler {
    tasks: Vec<Task>,
    current_idx: usize,
    next_pid: u64,
    slice_ticks: u64,
    context_switches: u64,
    reaped_tasks: u64,
    initialized: bool,
}

impl Scheduler {
    const fn new() -> Self {
        Self {
            tasks: Vec::new(),
            current_idx: 0,
            next_pid: 1,
            slice_ticks: 0,
            context_switches: 0,
            reaped_tasks: 0,
            initialized: false,
        }
    }

    /// Selects the next `Ready` task in Round-Robin order, updates `CR3` + `TSS.RSP0`, and returns its frame.
    fn switch_next(&mut self, current_frame: *mut InterruptFrame) -> *mut InterruptFrame {
        if !self.initialized || self.tasks.is_empty() {
            return current_frame;
        }

        let cur = self.current_idx;
        self.tasks[cur].saved_rsp = current_frame as u64;
        if self.tasks[cur].state == TaskState::Running {
            self.tasks[cur].state = TaskState::Ready;
        }

        let count = self.tasks.len();
        let mut chosen = cur;
        for offset in 1..=count {
            let candidate = (cur + offset) % count;
            if self.tasks[candidate].state == TaskState::Ready {
                chosen = candidate;
                break;
            }
        }

        if chosen != cur {
            self.context_switches += 1;
        }

        self.current_idx = chosen;
        self.slice_ticks = 0;
        let next_task = &mut self.tasks[chosen];
        next_task.state = TaskState::Running;

        CURRENT_PID.store(next_task.pid, Ordering::Relaxed);
        if next_task.kernel_stack_top != 0 {
            set_tss_rsp0(next_task.kernel_stack_top);
            set_kernel_rsp(next_task.kernel_stack_top);
        }
        vmm::load_cr3(next_task.cr3);

        next_task.saved_rsp as *mut InterruptFrame
    }
}

static SCHEDULER: IrqSpinLock<Scheduler> = IrqSpinLock::new(Scheduler::new());
static CONSOLE_OUTPUT_QUEUE: IrqSpinLock<String> = IrqSpinLock::new(String::new());
static CURRENT_PID: AtomicU64 = AtomicU64::new(0);
static BG_HEARTBEATS: AtomicU64 = AtomicU64::new(0);

/// Initializes the scheduler with `PID 0` (`kernel-shell`), `PID 1` (`bg-heartbeat`),
/// and boots `/Artan/Apps/hello.elf` from VFS if present (falling back to embedded Ring 3 demo).
pub fn init() {
    let kern_cr3 = vmm::kernel_pml4_phys();
    {
        let mut sched = SCHEDULER.lock();
        sched.tasks.push(Task {
            pid: 0,
            name: String::from("kernel-shell"),
            ring: 0,
            state: TaskState::Running,
            saved_rsp: 0,
            kernel_stack_top: 0,
            cr3: kern_cr3,
            _kernel_stack: None,
            owned_frames: Vec::new(),
            cpu_ticks: 0,
        });
        sched.current_idx = 0;
        sched.next_pid = 1;
        sched.initialized = true;
    }

    let bg_pid = spawn_kernel_thread("bg-heartbeat", background_heartbeat_worker);
    serial_println!("[TASK] Spawned Ring 0 worker 'bg-heartbeat' (PID={}).", bg_pid);

    // Boot-time Ring 3 ELF64 verification: launch `/Artan/Apps/hello.elf` directly from SATA disk!
    match elf_loader::spawn_elf_from_vfs("/Artan/Apps/hello.elf", "ArtanOS") {
        Ok((pid, entry)) => {
            serial_println!(
                "[TASK] Loaded Ring 3 ELF64 '/Artan/Apps/hello.elf' (PID={}, entry=0x{:x}).",
                pid,
                entry
            );
        }
        Err(_) => {
            if let Ok(pid) = user::spawn_demo_user_process("user-boot-check") {
                serial_println!("[TASK] Spawned fallback Ring 3 check (PID={}).", pid);
            }
        }
    }
}

/// Allocates a 16-byte-aligned kernel stack and writes `initial_frame` at its top.
fn allocate_task_kernel_stack(initial_frame: InterruptFrame) -> (Vec<u8>, u64, u64) {
    let mut stack = alloc::vec![0u8; TASK_KERNEL_STACK_SIZE + 16];
    let raw_top = stack.as_mut_ptr() as u64 + stack.len() as u64;
    let aligned_top = raw_top & !0xFu64;

    let frame_addr = aligned_top - (size_of::<InterruptFrame>() as u64);
    unsafe {
        core::ptr::write(frame_addr as *mut InterruptFrame, initial_frame);
    }

    (stack, aligned_top, frame_addr)
}

extern "sysv64" fn kernel_thread_trampoline(entry_raw: u64) -> ! {
    let entry: fn() = unsafe { core::mem::transmute(entry_raw as usize) };
    entry();
    exit_kernel_thread(0);
}

/// Spawns a preemptible Ring 0 kernel thread sharing `kernel_pml4_phys`.
pub fn spawn_kernel_thread(name: &str, entry: fn()) -> u64 {
    let mut dummy_frame = InterruptFrame {
        r15: 0,
        r14: 0,
        r13: 0,
        r12: 0,
        r11: 0,
        r10: 0,
        r9: 0,
        r8: 0,
        rbp: 0,
        rdi: entry as usize as u64,
        rsi: 0,
        rdx: 0,
        rcx: 0,
        rbx: 0,
        rax: 0,
        vector: 0,
        error_code: 0,
        rip: kernel_thread_trampoline as *const () as u64,
        cs: KERNEL_CODE_SELECTOR as u64,
        rflags: INITIAL_RFLAGS,
        rsp: 0,
        ss: KERNEL_DATA_SELECTOR as u64,
    };

    let (stack, aligned_top, frame_addr) = allocate_task_kernel_stack(dummy_frame);
    dummy_frame.rsp = aligned_top - 8;
    unsafe {
        core::ptr::write(frame_addr as *mut InterruptFrame, dummy_frame);
    }

    let mut sched = SCHEDULER.lock();
    let pid = sched.next_pid;
    sched.next_pid += 1;

    sched.tasks.push(Task {
        pid,
        name: String::from(name),
        ring: 0,
        state: TaskState::Ready,
        saved_rsp: frame_addr,
        kernel_stack_top: aligned_top,
        cr3: vmm::kernel_pml4_phys(),
        _kernel_stack: Some(stack),
        owned_frames: Vec::new(),
        cpu_ticks: 0,
    });
    pid
}

/// Registers a Ring 3 user process with its private `user_cr3`, `(arg_ptr, arg_len)` in `(rdi, rsi)`, and `owned_frames`.
pub fn register_user_process(
    name: &str,
    user_entry: u64,
    user_rsp: u64,
    arg_ptr: u64,
    arg_len: u64,
    user_cr3: u64,
    owned_frames: Vec<u64>,
) -> u64 {
    let frame = InterruptFrame {
        r15: 0,
        r14: 0,
        r13: 0,
        r12: 0,
        r11: 0,
        r10: 0,
        r9: 0,
        r8: 0,
        rbp: 0,
        rdi: arg_ptr,
        rsi: arg_len,
        rdx: 0,
        rcx: 0,
        rbx: 0,
        rax: 0,
        vector: 0,
        error_code: 0,
        rip: user_entry,
        cs: USER_CODE_SELECTOR as u64,
        rflags: INITIAL_RFLAGS,
        rsp: user_rsp,
        ss: USER_DATA_SELECTOR as u64,
    };

    let (kernel_stack, kernel_stack_top, frame_addr) = allocate_task_kernel_stack(frame);

    let mut sched = SCHEDULER.lock();
    let pid = sched.next_pid;
    sched.next_pid += 1;

    sched.tasks.push(Task {
        pid,
        name: String::from(name),
        ring: 3,
        state: TaskState::Ready,
        saved_rsp: frame_addr,
        kernel_stack_top,
        cr3: user_cr3,
        _kernel_stack: Some(kernel_stack),
        owned_frames,
        cpu_ticks: 0,
    });
    pid
}

fn background_heartbeat_worker() {
    loop {
        BG_HEARTBEATS.fetch_add(1, Ordering::Relaxed);
        sleep_ms(250);
    }
}

pub fn demo_worker_job() {
    let pid = current_pid();
    enqueue_console_output(&format!("[Ring0 worker PID={}] started (sleeping 120ms)...\n", pid));
    sleep_ms(120);
    enqueue_console_output(&format!("[Ring0 worker PID={}] completed work cleanly.\n", pid));
}

/// Voluntarily yields the current Ring 0 kernel thread's remaining time slice.
#[allow(dead_code)]
pub fn yield_now() {
    unsafe {
        core::arch::asm!(
            "int 0x81",
            in("rax") 0u64,
            in("rdi") 0u64,
            lateout("rax") _,
            options(preserves_flags)
        );
    }
}

/// Suspends the calling Ring 0 kernel thread for approximately `duration_ms` milliseconds.
pub fn sleep_ms(duration_ms: u64) {
    let ticks = ((duration_ms.saturating_add(9)) / 10).max(1);
    unsafe {
        core::arch::asm!(
            "int 0x81",
            in("rax") 1u64,
            in("rdi") ticks,
            lateout("rax") _,
            options(preserves_flags)
        );
    }
}

/// Terminates the calling Ring 0 kernel thread with `exit_code`.
pub fn exit_kernel_thread(exit_code: i32) -> ! {
    unsafe {
        core::arch::asm!(
            "int 0x81",
            in("rax") 2u64,
            in("rdi") exit_code as i64 as u64,
            options(noreturn)
        );
    }
}

pub fn on_kernel_int81(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let f = unsafe { &*frame };
    match f.rax {
        0 => schedule_yield(frame),
        1 => sleep_current_task(frame, f.rdi),
        2 => exit_current_task_from_frame(frame, f.rdi as i32),
        _ => frame,
    }
}

pub fn on_timer_tick(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let now = timer::ticks();
    let mut sched = SCHEDULER.lock();
    if !sched.initialized || sched.tasks.is_empty() {
        return frame;
    }

    let mut woke_any = false;
    for task in sched.tasks.iter_mut() {
        if let TaskState::Sleeping { wake_tick } = task.state {
            if now >= wake_tick {
                task.state = TaskState::Ready;
                woke_any = true;
            }
        }
    }

    let cur = sched.current_idx;
    sched.tasks[cur].cpu_ticks += 1;
    sched.slice_ticks += 1;

    if sched.slice_ticks >= TIME_SLICE_TICKS || (woke_any && cur == 0) {
        return sched.switch_next(frame);
    }

    frame
}

pub fn schedule_yield(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let mut sched = SCHEDULER.lock();
    sched.switch_next(frame)
}

pub fn sleep_current_task(frame: *mut InterruptFrame, ticks: u64) -> *mut InterruptFrame {
    let wake_tick = timer::ticks().saturating_add(ticks.max(1));
    let mut sched = SCHEDULER.lock();
    if sched.initialized && sched.current_idx != 0 {
        let cur = sched.current_idx;
        sched.tasks[cur].state = TaskState::Sleeping { wake_tick };
    }
    sched.switch_next(frame)
}

pub fn exit_current_task_from_frame(
    frame: *mut InterruptFrame,
    exit_code: i32,
) -> *mut InterruptFrame {
    let mut sched = SCHEDULER.lock();
    if sched.initialized && sched.current_idx != 0 {
        let cur = sched.current_idx;
        let pid = sched.tasks[cur].pid;
        let ring = sched.tasks[cur].ring;
        sched.tasks[cur].state = TaskState::Exited(exit_code);
        serial_println!(
            "[TASK] Task PID={} (Ring {}) exited with status {}.",
            pid,
            ring,
            exit_code
        );
    }
    sched.switch_next(frame)
}

pub fn kill_faulting_user_task(
    frame: *mut InterruptFrame,
    exc_name: &str,
    cr2: u64,
) -> *mut InterruptFrame {
    let f = unsafe { &*frame };
    let pid = current_pid();
    serial_println!(
        "[SECURITY] Ring 3 fault in PID={}: {} (err=0x{:x}, RIP=0x{:x}, CR2=0x{:x}) -> task terminated, kernel safe.",
        pid,
        exc_name,
        f.error_code,
        f.rip,
        cr2
    );
    enqueue_console_output(&format!(
        "[SECURITY] Killed Ring 3 PID={} ({} @ 0x{:X}) - OS safe!\n",
        pid, exc_name, f.rip
    ));
    exit_current_task_from_frame(frame, -1)
}

/// Returns `true` if `pid` exists and has not yet transitioned to `TaskState::Exited`.
pub fn is_pid_running(pid: u64) -> bool {
    let sched = SCHEDULER.lock();
    sched
        .tasks
        .iter()
        .any(|t| t.pid == pid && !matches!(t.state, TaskState::Exited(_)))
}

/// Reclaims exited tasks' kernel stacks and private `CR3` physical frames when called from `PID 0`.
pub fn reap_zombies() {
    let mut frames_to_free: Vec<u64> = Vec::new();

    {
        let mut sched = SCHEDULER.lock();
        if !sched.initialized || sched.current_idx != 0 {
            return;
        }

        let mut i = 1usize;
        while i < sched.tasks.len() {
            if matches!(sched.tasks[i].state, TaskState::Exited(_)) {
                let mut dead = sched.tasks.remove(i);
                frames_to_free.append(&mut dead.owned_frames);
                sched.reaped_tasks += 1;
            } else {
                i += 1;
            }
        }
    }

    for phys in frames_to_free {
        let _ = pmm::free_frame(phys);
    }
}

#[inline]
pub fn current_pid() -> u64 {
    CURRENT_PID.load(Ordering::Relaxed)
}

pub fn enqueue_console_output(text: &str) {
    let mut q = CONSOLE_OUTPUT_QUEUE.lock();
    if q.len() + text.len() <= 4096 {
        q.push_str(text);
    }
}

pub fn take_console_output() -> Option<String> {
    let mut q = CONSOLE_OUTPUT_QUEUE.lock();
    if q.is_empty() {
        return None;
    }
    let out = q.clone();
    q.clear();
    Some(out)
}

pub fn snapshot_tasks() -> Vec<TaskSnapshot> {
    let sched = SCHEDULER.lock();
    sched
        .tasks
        .iter()
        .map(|t| TaskSnapshot {
            pid: t.pid,
            name: t.name.clone(),
            ring: t.ring,
            state: t.state,
            cpu_ticks: t.cpu_ticks,
        })
        .collect()
}

pub fn stats() -> SchedulerStats {
    let sched = SCHEDULER.lock();
    SchedulerStats {
        active_tasks: sched.tasks.len(),
        context_switches: sched.context_switches,
        bg_heartbeats: BG_HEARTBEATS.load(Ordering::Relaxed),
        reaped_tasks: sched.reaped_tasks,
    }
}
