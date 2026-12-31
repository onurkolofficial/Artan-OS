//! # True Multi-Core SMP Preemptive Scheduler & Process Manager (`kernel/src/task/mod.rs`)
//!
//! Phase 25A per-CPU runqueue + work-stealing SMP scheduler managing Ring 0 kernel
//! threads and isolated Ring 3 user processes across BSP and all online AP cores:
//! - Fixed-slot (`MAX_TASKS = 256`) zero-shift TCB table with per-slot stack-busy
//!   deferred handoff (`TASK_STACK_BUSY`) released inside `isr_restore_from_rax`
//!   only after `RSP` has switched off the outgoing kernel stack (zero SMP stack race).
//! - Per-CPU ready queues (`per_cpu_rq[0..MAX_CPUS]`) with automatic load-balanced
//!   placement, idle-AP IPI wakeup, and Chase-Lev-style work stealing from busy peers.
//! - Per-process `CR3` isolation, ASLR heaps/SHM, hardware stack guard pages, and
//!   zero-leak zombie reclamation.

pub mod artand;
pub mod artapp;
pub mod autostart;
pub mod elf_loader;
pub mod jobs;

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem::size_of;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};

use crate::arch::gdt::{
    set_tss_rsp0_for_cpu, KERNEL_CODE_SELECTOR, KERNEL_DATA_SELECTOR, MAX_CPUS,
    USER_CODE_SELECTOR, USER_DATA_SELECTOR,
};
use crate::arch::idt::{InterruptFrame, APIC_IPI_WAKE_VECTOR};
use crate::arch::syscall::{
    fast_current_pid, set_current_pid_for_cpu, set_kernel_rsp_for_cpu, set_unlock_flag_for_cpu,
};
use crate::crypto::rng;
use crate::drivers::{apic, timer};
use crate::memory::{pmm, vmm};
use crate::security::AppCapabilities;
use crate::serial_println;
use crate::sync::IrqSpinLock;

/// Maximum concurrent tasks in the fixed-slot TCB table (slots never shift on reap).
const MAX_TASKS: usize = 256;

/// Number of 4 KiB pages allocated for each task's guarded kernel stack (`64 KiB` + 4 KiB guard page).
const TASK_KERNEL_STACK_PAGES: usize = 16;

/// Preemptive Round-Robin time slice in ticks (`4` ticks = `40 ms` at `100 Hz`).
const TIME_SLICE_TICKS: u64 = 4;

/// Default `RFLAGS` for newly spawned tasks (`IF = 1` bit 9, reserved bit 1 = `1`).
const INITIAL_RFLAGS: u64 = 0x0202;

/// Virtual base anchor for ASLR-randomized Ring 3 dynamic heaps (`SYS_BRK`).
const USER_HEAP_BASE: u64 = 0x0000_0000_2000_0000;
/// Per-process dynamic heap cap (`64 MiB`).
const USER_HEAP_SPAN: u64 = 64 * 1024 * 1024;
/// Virtual base anchor for ASLR-randomized Ring 3 shared-memory mappings (`SYS_SHM_MAP`).
const USER_SHM_BASE: u64 = 0x0000_0000_4000_0000;
/// Maximum virtual limit for Ring 3 shared-memory mappings.
const USER_SHM_LIMIT: u64 = 0x0000_0000_9000_0000;

/// Permanent static per-slot stack-busy flags (`1` = stack active on a CPU, `0` = safe to resume/reap).
/// Cleared inside `isr_restore_from_rax` immediately after `mov rsp, rax` switches to the next stack.
static TASK_STACK_BUSY: [AtomicU8; MAX_TASKS] = [const { AtomicU8::new(0) }; MAX_TASKS];

/// 16-byte-aligned 512-byte architectural x87 FPU / MMX / SSE (`XMM0..XMM15` + `MXCSR`) save area.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct FxSaveArea {
    data: [u8; 512],
}

impl FxSaveArea {
    /// Constructs a clean initial FPU/SSE context (`FCW = 0x037F`, `MXCSR = 0x1F80`, all XMM zeroed).
    const fn clean() -> Self {
        let mut data = [0u8; 512];
        data[0] = 0x7F;
        data[1] = 0x03;
        data[24] = 0x80;
        data[25] = 0x1F;
        Self { data }
    }

    /// Saves the executing CPU's live x87/SSE registers into this task's 16-byte-aligned save area.
    #[inline]
    fn save(&mut self) {
        if !crate::arch::is_fpu_sse_ready() {
            return;
        }
        let ptr = self.data.as_mut_ptr();
        if (ptr as usize & 0xF) == 0 {
            unsafe {
                core::arch::asm!(
                    "fxsave64 [{}]",
                    in(reg) ptr,
                    options(nostack, preserves_flags)
                );
            }
        }
    }

    /// Restores this task's saved x87/SSE registers into the executing CPU.
    #[inline]
    fn restore(&self) {
        if !crate::arch::is_fpu_sse_ready() {
            return;
        }
        let ptr = self.data.as_ptr();
        if (ptr as usize & 0xF) == 0 {
            unsafe {
                core::arch::asm!(
                    "fxrstor64 [{}]",
                    in(reg) ptr,
                    options(nostack, preserves_flags)
                );
            }
        }
    }
}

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
    pub last_cpu: usize,
    pub is_service: bool,
    pub mem_kib: u64,
    pub disk_io_bytes: u64,
}

/// Result of a user/application request to terminate a process (`SYS_KILL_TASK` / `kill`).
#[derive(Debug, Clone)]
pub enum KillOutcome {
    Killed,
    ProtectedService { driver_id: String, name: String },
    NotFound,
}

/// Aggregate scheduler telemetry displayed in the status bar and shell.
#[derive(Debug, Clone, Copy)]
pub struct SchedulerStats {
    pub active_tasks: usize,
    pub context_switches: u64,
    pub bg_heartbeats: u64,
    pub reaped_tasks: u64,
    pub total_steals: u64,
}

/// Security & ASLR memory layout snapshot for Phase 20B `secinfo` & `caps` commands.
#[derive(Debug, Clone)]
pub struct TaskSecuritySnapshot {
    pub pid: u64,
    pub name: String,
    pub app_id: String,
    pub ring: u8,
    pub caps: AppCapabilities,
    pub stack_top: u64,
    pub stack_guard: u64,
    pub heap_base: u64,
    pub shm_base: u64,
    pub kstack_guard: u64,
}

/// Task Control Block (TCB) representing either a Ring 0 thread or Ring 3 process.
struct Task {
    #[allow(dead_code)]
    slot: usize,
    pid: u64,
    name: String,
    app_id: String,
    exec_path: String,
    cmdline_args: String,
    ring: u8,
    caps: AppCapabilities,
    state: TaskState,
    saved_rsp: u64,
    kernel_stack_top: u64,
    kernel_stack_guard: u64,
    kernel_stack_frames: Vec<u64>,
    /// Physical `PML4` root (`CR3`) for this task's virtual address space.
    cr3: u64,
    /// ASLR-randomized Ring 3 stack top & unmapped guard page address.
    user_stack_top: u64,
    user_stack_guard: u64,
    /// ASLR-randomized Ring 3 dynamic heap base, current break, and upper limit (`SYS_BRK`).
    heap_base: u64,
    heap_brk: u64,
    heap_limit: u64,
    /// ASLR-randomized Ring 3 shared-memory mapping base & next address (`SYS_SHM_MAP`).
    shm_base: u64,
    next_shm_virt: u64,
    /// Optional fallback heap kernel stack if virtual guard pool was unavailable.
    _fallback_kstack: Option<Vec<u8>>,
    /// All physical frames exclusively owned by this process (user code/data/stack + user page tables).
    owned_frames: Vec<u64>,
    /// Saved 512-byte x87 FPU / SSE (`XMM0..15`, `MXCSR`) context for preemptive task isolation.
    fpu_state: FxSaveArea,
    /// Per-task nesting depth for kernel-internal `security::with_system_write` calls.
    system_write_depth: u32,
    cpu_ticks: u64,
    disk_io_bytes: u64,
    running_on_cpu: Option<usize>,
    last_cpu: usize,
    pinned_bsp: bool,
    queued: bool,
}

/// Per-CPU multi-core scheduler state protected by [`SCHEDULER`].
struct Scheduler {
    tasks: Vec<Option<Task>>,
    per_cpu_rq: [VecDeque<usize>; MAX_CPUS],
    current_slot: [Option<usize>; MAX_CPUS],
    slice_ticks: [u64; MAX_CPUS],
    ap_idle_frame: [u64; MAX_CPUS],
    cpu_dispatches: [u64; MAX_CPUS],
    cpu_steals: [u64; MAX_CPUS],
    next_pid: u64,
    rr_assign_cursor: usize,
    context_switches: u64,
    reaped_tasks: u64,
    initialized: bool,
    smp_sched_enabled: bool,
}

impl Scheduler {
    const fn new() -> Self {
        Self {
            tasks: Vec::new(),
            per_cpu_rq: [const { VecDeque::new() }; MAX_CPUS],
            current_slot: [None; MAX_CPUS],
            slice_ticks: [0; MAX_CPUS],
            ap_idle_frame: [0; MAX_CPUS],
            cpu_dispatches: [0; MAX_CPUS],
            cpu_steals: [0; MAX_CPUS],
            next_pid: 1,
            rr_assign_cursor: 1,
            context_switches: 0,
            reaped_tasks: 0,
            initialized: false,
            smp_sched_enabled: false,
        }
    }

    fn alloc_slot(&self) -> Option<usize> {
        for s in 1..self.tasks.len() {
            if self.tasks[s].is_none() && TASK_STACK_BUSY[s].load(Ordering::Acquire) == 0 {
                return Some(s);
            }
        }
        None
    }

    #[inline]
    fn current_task_for_cpu(&self, cpu: usize) -> Option<&Task> {
        let slot = self.current_slot.get(cpu).copied().flatten()?;
        self.tasks.get(slot)?.as_ref()
    }

    #[inline]
    fn current_task_mut_for_cpu(&mut self, cpu: usize) -> Option<&mut Task> {
        let slot = self.current_slot.get(cpu).copied().flatten()?;
        self.tasks.get_mut(slot)?.as_mut()
    }

    /// Places a `Ready` task slot into the least-loaded online CPU runqueue,
    /// returning an optional idle AP CPU index to wake via IPI after dropping the lock.
    fn enqueue_slot(&mut self, slot: usize) -> Option<usize> {
        let Some(task) = self.tasks.get_mut(slot).and_then(|o| o.as_mut()) else {
            return None;
        };
        if task.state != TaskState::Ready || task.running_on_cpu.is_some() || task.queued {
            return None;
        }
        let pinned = task.pinned_bsp;
        let online = apic::online_cpu_count().min(MAX_CPUS);

        let target_cpu = if pinned || !self.smp_sched_enabled || online <= 1 {
            0
        } else {
            // Prefer an idle AP first, then shortest queue across APs (keeping BSP responsive for UI).
            let mut best: Option<usize> = None;
            let mut best_load = usize::MAX;
            for offset in 0..(online - 1) {
                let c = 1 + ((self.rr_assign_cursor + offset) % (online - 1));
                if apic::apic_id_for_cpu(c).is_none() {
                    continue;
                }
                let load = self.per_cpu_rq[c].len() + if self.current_slot[c].is_some() { 1 } else { 0 };
                if load < best_load {
                    best_load = load;
                    best = Some(c);
                    if load == 0 {
                        break;
                    }
                }
            }
            self.rr_assign_cursor = self.rr_assign_cursor.wrapping_add(1);
            best.unwrap_or(0)
        };

        task.queued = true;
        self.per_cpu_rq[target_cpu].push_back(slot);

        if target_cpu > 0 && self.current_slot[target_cpu].is_none() {
            Some(target_cpu)
        } else {
            None
        }
    }

    /// Attempts to pop a runnable slot from `cpu`'s local queue; if empty, work-steals
    /// from the back of the busiest online peer CPU's queue!
    fn pop_or_steal_for_cpu(&mut self, cpu: usize) -> Option<usize> {
        // 1. Local per-CPU runqueue (FIFO)
        let local_len = self.per_cpu_rq[cpu].len();
        for _ in 0..local_len {
            let Some(slot) = self.per_cpu_rq[cpu].pop_front() else {
                break;
            };
            let runnable = match self.tasks.get(slot).and_then(|o| o.as_ref()) {
                Some(t) => {
                    t.state == TaskState::Ready
                        && t.running_on_cpu.is_none()
                        && (!t.pinned_bsp || cpu == 0)
                }
                None => false,
            };
            if !runnable {
                if let Some(t) = self.tasks.get_mut(slot).and_then(|o| o.as_mut()) {
                    t.queued = false;
                }
                continue;
            }
            if TASK_STACK_BUSY[slot].load(Ordering::Acquire) != 0 {
                // Outgoing CPU is still in its ~15 ns epilogue before `isr_restore_from_rax`; defer.
                self.per_cpu_rq[cpu].push_back(slot);
                continue;
            }
            if let Some(t) = self.tasks.get_mut(slot).and_then(|o| o.as_mut()) {
                t.queued = false;
            }
            return Some(slot);
        }

        // 2. Work stealing from the busiest online peer CPU (pop from back to minimize contention)
        if !self.smp_sched_enabled {
            return None;
        }
        let online = apic::online_cpu_count().min(MAX_CPUS);
        let mut best_victim: Option<usize> = None;
        let mut max_q = 0usize;
        for v in 0..online {
            if v == cpu {
                continue;
            }
            let qlen = self.per_cpu_rq[v].len();
            if qlen > max_q {
                max_q = qlen;
                best_victim = Some(v);
            }
        }

        if let Some(victim) = best_victim {
            let vlen = self.per_cpu_rq[victim].len();
            for _ in 0..vlen {
                let Some(slot) = self.per_cpu_rq[victim].pop_back() else {
                    break;
                };
                let can_steal = match self.tasks.get(slot).and_then(|o| o.as_ref()) {
                    Some(t) => {
                        t.state == TaskState::Ready
                            && t.running_on_cpu.is_none()
                            && (!t.pinned_bsp || cpu == 0)
                    }
                    None => false,
                };
                if !can_steal {
                    if let Some(t) = self.tasks.get_mut(slot).and_then(|o| o.as_mut()) {
                        if t.pinned_bsp && cpu != 0 {
                            self.per_cpu_rq[victim].push_front(slot);
                            continue;
                        }
                        t.queued = false;
                    }
                    continue;
                }
                if TASK_STACK_BUSY[slot].load(Ordering::Acquire) != 0 {
                    self.per_cpu_rq[victim].push_front(slot);
                    continue;
                }
                if let Some(t) = self.tasks.get_mut(slot).and_then(|o| o.as_mut()) {
                    t.queued = false;
                }
                self.cpu_steals[cpu] = self.cpu_steals[cpu].saturating_add(1);
                return Some(slot);
            }
        }

        None
    }

    /// Performs a per-CPU context switch for `cpu`, arming deferred stack-busy release
    /// in `CpuLocal::unlock_flag_ptr` so the outgoing kernel stack is never raced.
    fn switch_for_cpu(
        &mut self,
        cpu: usize,
        current_frame: *mut InterruptFrame,
    ) -> (*mut InterruptFrame, Option<usize>) {
        if !self.initialized || cpu >= MAX_CPUS || self.tasks.is_empty() {
            return (current_frame, None);
        }

        let old_slot_opt = self.current_slot[cpu];
        let mut old_still_ready = false;
        let mut old_can_stay_on_cpu = false;
        if let Some(old_slot) = old_slot_opt {
            if let Some(t) = self.tasks.get_mut(old_slot).and_then(|o| o.as_mut()) {
                t.saved_rsp = current_frame as u64;
                t.running_on_cpu = None;
                if t.state == TaskState::Running {
                    t.state = TaskState::Ready;
                }
                old_still_ready = t.state == TaskState::Ready;
                old_can_stay_on_cpu = old_still_ready && (!t.pinned_bsp || cpu == 0);
            }
        } else if cpu > 0 {
            // Save this AP's idle `sti; hlt` interrupt frame so we can cleanly return to idle later.
            self.ap_idle_frame[cpu] = current_frame as u64;
        }

        // First look for a DIFFERENT ready task (`TASK_STACK_BUSY == 0`) before re-queuing `old_slot`.
        let mut wake_ap: Option<usize> = None;
        let other_slot_opt = self.pop_or_steal_for_cpu(cpu);

        if let Some(next_slot) = other_slot_opt {
            // Save outgoing task's FPU/SSE registers before switching context and re-enqueue if Ready.
            if let Some(old_slot) = old_slot_opt {
                if let Some(t) = self.tasks.get_mut(old_slot).and_then(|o| o.as_mut()) {
                    t.fpu_state.save();
                    if old_still_ready && !t.queued {
                        let dst_cpu = if old_slot == 0 { 0 } else { cpu };
                        t.queued = true;
                        self.per_cpu_rq[dst_cpu].push_back(old_slot);
                    }
                }
            }

            self.slice_ticks[cpu] = 0;
            self.context_switches = self.context_switches.saturating_add(1);
            if let Some(old_slot) = old_slot_opt {
                let ptr = (&TASK_STACK_BUSY[old_slot] as *const AtomicU8) as u64;
                set_unlock_flag_for_cpu(cpu, ptr);
            } else {
                set_unlock_flag_for_cpu(cpu, 0);
            }

            self.current_slot[cpu] = Some(next_slot);
            self.cpu_dispatches[cpu] = self.cpu_dispatches[cpu].saturating_add(1);
            TASK_STACK_BUSY[next_slot].store(1, Ordering::Release);

            let Some(next_task) = self.tasks[next_slot].as_mut() else {
                set_unlock_flag_for_cpu(cpu, 0);
                return (current_frame, None);
            };
            next_task.state = TaskState::Running;
            next_task.running_on_cpu = Some(cpu);
            next_task.last_cpu = cpu;
            next_task.fpu_state.restore();

            let pid = next_task.pid;
            let ktop = next_task.kernel_stack_top;
            let cr3 = next_task.cr3;
            let rsp = next_task.saved_rsp;

            set_current_pid_for_cpu(cpu, pid);
            if ktop != 0 {
                set_tss_rsp0_for_cpu(cpu, ktop);
                set_kernel_rsp_for_cpu(cpu, ktop);
            }
            vmm::load_cr3_for_cpu(cpu, cr3);

            // If BSP has queued non-pinned work and an AP is idle, signal wakeup!
            if cpu == 0 && self.smp_sched_enabled && !self.per_cpu_rq[0].is_empty() {
                let online = apic::online_cpu_count().min(MAX_CPUS);
                for ap in 1..online {
                    if self.current_slot[ap].is_none() && apic::apic_id_for_cpu(ap).is_some() {
                        wake_ap = Some(ap);
                        break;
                    }
                }
            }

            return (rsp as *mut InterruptFrame, wake_ap);
        }

        // No other task was available. If `old_slot` is still Ready and allowed on `cpu`, keep running it!
        self.slice_ticks[cpu] = 0;
        if let Some(old_slot) = old_slot_opt {
            if old_can_stay_on_cpu {
                if let Some(t) = self.tasks.get_mut(old_slot).and_then(|o| o.as_mut()) {
                    t.state = TaskState::Running;
                    t.running_on_cpu = Some(cpu);
                    t.last_cpu = cpu;
                }
                set_unlock_flag_for_cpu(cpu, 0);
                return (current_frame, None);
            }
        }

        // Otherwise `old_slot` slept/exited: BSP falls back to PID 0, AP returns to idle `sti; hlt`!
        if cpu == 0 {
            let can_run_0 = self
                .tasks
                .first()
                .and_then(|o| o.as_ref())
                .map(|t| t.state == TaskState::Ready && t.running_on_cpu.is_none())
                .unwrap_or(false);
            if can_run_0 {
                if old_slot_opt != Some(0) {
                    if let Some(old_slot) = old_slot_opt {
                        if let Some(old_t) = self.tasks.get_mut(old_slot).and_then(|o| o.as_mut()) {
                            old_t.fpu_state.save();
                        }
                    }
                    self.context_switches = self.context_switches.saturating_add(1);
                    if let Some(old_slot) = old_slot_opt {
                        let ptr = (&TASK_STACK_BUSY[old_slot] as *const AtomicU8) as u64;
                        set_unlock_flag_for_cpu(cpu, ptr);
                    } else {
                        set_unlock_flag_for_cpu(cpu, 0);
                    }
                } else {
                    set_unlock_flag_for_cpu(cpu, 0);
                }
                self.current_slot[0] = Some(0);
                self.cpu_dispatches[0] = self.cpu_dispatches[0].saturating_add(1);
                TASK_STACK_BUSY[0].store(1, Ordering::Release);
                let Some(t0) = self.tasks[0].as_mut() else {
                    set_unlock_flag_for_cpu(0, 0);
                    return (current_frame, None);
                };
                t0.queued = false;
                t0.state = TaskState::Running;
                t0.running_on_cpu = Some(0);
                t0.last_cpu = 0;
                if old_slot_opt != Some(0) {
                    t0.fpu_state.restore();
                }
                let cr3 = t0.cr3;
                let rsp = t0.saved_rsp;
                set_current_pid_for_cpu(0, 0);
                vmm::load_cr3_for_cpu(0, cr3);
                return (rsp as *mut InterruptFrame, None);
            }
        }

        // AP has no ready tasks -> save outgoing FPU state and return cleanly to AP's `sti; hlt` idle frame!
        if let Some(old_slot) = old_slot_opt {
            if let Some(old_t) = self.tasks.get_mut(old_slot).and_then(|o| o.as_mut()) {
                old_t.fpu_state.save();
            }
            self.context_switches = self.context_switches.saturating_add(1);
            let ptr = (&TASK_STACK_BUSY[old_slot] as *const AtomicU8) as u64;
            set_unlock_flag_for_cpu(cpu, ptr);
        } else {
            set_unlock_flag_for_cpu(cpu, 0);
        }
        self.current_slot[cpu] = None;
        set_current_pid_for_cpu(cpu, 0);
        vmm::load_cr3_for_cpu(cpu, vmm::kernel_pml4_phys());
        let idle_rsp = self.ap_idle_frame[cpu];
        if idle_rsp != 0 {
            (idle_rsp as *mut InterruptFrame, None)
        } else {
            (current_frame, None)
        }
    }
}

static SCHEDULER: IrqSpinLock<Scheduler> = IrqSpinLock::new(Scheduler::new());
static CONSOLE_OUTPUT_QUEUE: IrqSpinLock<String> = IrqSpinLock::new(String::new());
static BG_HEARTBEATS: AtomicU64 = AtomicU64::new(0);
static NET_IO_WAITING: AtomicBool = AtomicBool::new(false);
static ACTIVE_SYSTEM_WRITERS: AtomicU32 = AtomicU32::new(0);
static BOOT_SYSTEM_WRITE_DEPTH: AtomicU32 = AtomicU32::new(0);

/// Increments the executing task's per-TCB kernel-internal `with_system_write` nesting depth
/// (survives preemption and SMP core migration without leaking privilege to sibling tasks).
pub fn enter_system_write() {
    ACTIVE_SYSTEM_WRITERS.fetch_add(1, Ordering::AcqRel);
    let cpu = apic::current_cpu_index();
    let mut sched = SCHEDULER.lock();
    if !sched.initialized {
        BOOT_SYSTEM_WRITE_DEPTH.fetch_add(1, Ordering::AcqRel);
        return;
    }
    if let Some(t) = sched.current_task_mut_for_cpu(cpu) {
        t.system_write_depth = t.system_write_depth.saturating_add(1);
    } else {
        BOOT_SYSTEM_WRITE_DEPTH.fetch_add(1, Ordering::AcqRel);
    }
}

/// Decrements the executing task's per-TCB kernel-internal `with_system_write` nesting depth.
pub fn exit_system_write() {
    let cpu = apic::current_cpu_index();
    {
        let mut sched = SCHEDULER.lock();
        if !sched.initialized {
            let _ = BOOT_SYSTEM_WRITE_DEPTH.try_update(
                Ordering::AcqRel,
                Ordering::Acquire,
                |v| Some(v.saturating_sub(1)),
            );
        } else if let Some(t) = sched.current_task_mut_for_cpu(cpu) {
            if t.system_write_depth > 0 {
                t.system_write_depth -= 1;
            } else {
                let _ = BOOT_SYSTEM_WRITE_DEPTH.try_update(
                    Ordering::AcqRel,
                    Ordering::Acquire,
                    |v| Some(v.saturating_sub(1)),
                );
            }
        } else {
            let _ = BOOT_SYSTEM_WRITE_DEPTH.try_update(
                Ordering::AcqRel,
                Ordering::Acquire,
                |v| Some(v.saturating_sub(1)),
            );
        }
    }
    let _ = ACTIVE_SYSTEM_WRITERS.try_update(Ordering::AcqRel, Ordering::Acquire, |v| {
        Some(v.saturating_sub(1))
    });
}

/// Returns `true` if the currently executing task (or early boot context) holds a `with_system_write` guard.
/// Uses a lock-free fast path (`ACTIVE_SYSTEM_WRITERS == 0`) to avoid scheduler lock overhead in the common case.
#[inline]
pub fn current_task_has_system_write() -> bool {
    if ACTIVE_SYSTEM_WRITERS.load(Ordering::Acquire) == 0 {
        return false;
    }
    let cpu = apic::current_cpu_index();
    let sched = SCHEDULER.lock();
    if !sched.initialized {
        return BOOT_SYSTEM_WRITE_DEPTH.load(Ordering::Acquire) > 0;
    }
    sched
        .current_task_for_cpu(cpu)
        .map(|t| t.system_write_depth > 0)
        .unwrap_or(false)
        || BOOT_SYSTEM_WRITE_DEPTH.load(Ordering::Acquire) > 0
}

#[inline]
fn wake_ap_if_needed(ap_opt: Option<usize>) {
    if let Some(ap_cpu) = ap_opt {
        if let Some(apic_id) = apic::apic_id_for_cpu(ap_cpu) {
            apic::send_ipi(apic_id, APIC_IPI_WAKE_VECTOR as u8);
        }
    }
}

/// Hints the preemptive scheduler to switch on the next 10 ms tick while a kernel caller
/// awaits Ring 3 `.artdrv` DMA TX/RX turnaround.
#[inline]
pub fn set_net_io_waiting(waiting: bool) {
    NET_IO_WAITING.store(waiting, Ordering::Relaxed);
}

/// Initializes the multi-core SMP scheduler with `PID 0` (`kernel-shell`), `PID 1` (`bg-heartbeat`),
/// discovers `.artapp` packages, and auto-loads `.artdrv` drivers across all online cores.
pub fn init() {
    let kern_cr3 = vmm::kernel_pml4_phys();
    let online = apic::online_cpu_count().min(MAX_CPUS);
    {
        let mut sched = SCHEDULER.lock();
        sched.tasks.clear();
        for _ in 0..MAX_TASKS {
            sched.tasks.push(None);
        }
        TASK_STACK_BUSY[0].store(1, Ordering::Release);
        sched.tasks[0] = Some(Task {
            slot: 0,
            pid: 0,
            name: String::from("kernel-shell"),
            app_id: String::from("artan.kernel"),
            exec_path: String::new(),
            cmdline_args: String::new(),
            ring: 0,
            caps: AppCapabilities::ALL,
            state: TaskState::Running,
            saved_rsp: 0,
            kernel_stack_top: 0,
            kernel_stack_guard: 0,
            kernel_stack_frames: Vec::new(),
            cr3: kern_cr3,
            user_stack_top: 0,
            user_stack_guard: 0,
            heap_base: 0,
            heap_brk: 0,
            heap_limit: 0,
            shm_base: 0,
            next_shm_virt: 0,
            _fallback_kstack: None,
            owned_frames: Vec::new(),
            fpu_state: FxSaveArea::clean(),
            system_write_depth: 0,
            cpu_ticks: 0,
            disk_io_bytes: 0,
            running_on_cpu: Some(0),
            last_cpu: 0,
            pinned_bsp: true,
            queued: false,
        });
        sched.current_slot[0] = Some(0);
        sched.next_pid = 1;
        sched.initialized = true;
        sched.smp_sched_enabled = online > 1;
    }
    set_current_pid_for_cpu(0, 0);

    serial_println!(
        "[SMP] Per-CPU multi-core scheduler ready ({} online core(s), work-stealing={}).",
        online,
        online > 1
    );

    let bg_pid = spawn_kernel_thread("bg-heartbeat", background_heartbeat_worker);
    serial_println!("[TASK] Spawned Ring 0 worker 'bg-heartbeat' (PID={}).", bg_pid);

    // Discover installed `.artapp` application packages across `/Artan/Apps` and `/System/Apps`.
    let artapp_count = artapp::scan_installed_apps();
    serial_println!("[TASK] Indexed {} installed .artapp package(s).", artapp_count);

    // Discover & auto-load trusted `.artdrv` system and 3rd-party drivers (`/System/Drivers`, `/Artan/Drivers`).
    let _ = crate::drivers::artdrv::init_and_autoload();
}

/// Allocates a 16-byte-aligned hardware-guarded kernel stack (4 KiB unmapped guard page + 64 KiB stack)
/// and writes `initial_frame` at its top.
fn allocate_task_kernel_stack(
    initial_frame: InterruptFrame,
) -> (Option<Vec<u8>>, u64, Vec<u64>, u64, u64) {
    if let Ok((guard_virt, top_virt, frames)) =
        vmm::alloc_guarded_kernel_stack(TASK_KERNEL_STACK_PAGES)
    {
        let aligned_top = top_virt & !0xFu64;
        let frame_addr = aligned_top - (size_of::<InterruptFrame>() as u64);
        unsafe {
            core::ptr::write(frame_addr as *mut InterruptFrame, initial_frame);
        }
        return (None, guard_virt, frames, aligned_top, frame_addr);
    }

    let mut stack = alloc::vec![0u8; TASK_KERNEL_STACK_PAGES * (vmm::PAGE_SIZE as usize) + 16];
    let raw_top = stack.as_mut_ptr() as u64 + stack.len() as u64;
    let aligned_top = raw_top & !0xFu64;
    let frame_addr = aligned_top - (size_of::<InterruptFrame>() as u64);
    unsafe {
        core::ptr::write(frame_addr as *mut InterruptFrame, initial_frame);
    }
    (Some(stack), 0, Vec::new(), aligned_top, frame_addr)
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

    let (fallback_stack, kguard, kframes, aligned_top, frame_addr) =
        allocate_task_kernel_stack(dummy_frame);
    dummy_frame.rsp = aligned_top - 8;
    unsafe {
        core::ptr::write(frame_addr as *mut InterruptFrame, dummy_frame);
    }

    let task_name = String::from(name);
    let task_app_id = String::from("artan.kernel");
    let (pid, wake_ap) = {
        let mut sched = SCHEDULER.lock();
        let Some(slot) = sched.alloc_slot() else {
            return 0;
        };
        let pid = sched.next_pid;
        sched.next_pid += 1;

        TASK_STACK_BUSY[slot].store(0, Ordering::Release);
        sched.tasks[slot] = Some(Task {
            slot,
            pid,
            name: task_name,
            app_id: task_app_id,
            exec_path: String::new(),
            cmdline_args: String::new(),
            ring: 0,
            caps: AppCapabilities::ALL,
            state: TaskState::Ready,
            saved_rsp: frame_addr,
            kernel_stack_top: aligned_top,
            kernel_stack_guard: kguard,
            kernel_stack_frames: kframes,
            cr3: vmm::kernel_pml4_phys(),
            user_stack_top: 0,
            user_stack_guard: 0,
            heap_base: 0,
            heap_brk: 0,
            heap_limit: 0,
            shm_base: 0,
            next_shm_virt: 0,
            _fallback_kstack: fallback_stack,
            owned_frames: Vec::new(),
            fpu_state: FxSaveArea::clean(),
            system_write_depth: 0,
            cpu_ticks: 0,
            disk_io_bytes: 0,
            running_on_cpu: None,
            last_cpu: 0,
            pinned_bsp: false,
            queued: false,
        });
        let wake = sched.enqueue_slot(slot);
        (pid, wake)
    };
    wake_ap_if_needed(wake_ap);
    pid
}

/// Registers a Ring 3 user process with Phase 20B ASLR heap/SHM bases, hardware guard pages, and capabilities.
#[allow(clippy::too_many_arguments)]
pub fn register_user_process_hardened(
    name: &str,
    app_id: &str,
    exec_path: &str,
    cmdline_args: &str,
    user_entry: u64,
    user_rsp: u64,
    user_stack_top: u64,
    user_stack_guard: u64,
    arg_ptr: u64,
    arg_len: u64,
    user_cr3: u64,
    owned_frames: Vec<u64>,
    caps: AppCapabilities,
) -> u64 {
    register_user_process_inner(
        name,
        app_id,
        exec_path,
        cmdline_args,
        user_entry,
        user_rsp,
        user_stack_top,
        user_stack_guard,
        arg_ptr,
        arg_len,
        user_cr3,
        owned_frames,
        caps,
        false,
    )
}

/// Registers a Ring 3 user process initially paused (`wake_tick = u64::MAX`) until the caller
/// finishes installing kernel grants/metadata and explicitly invokes [`mark_task_ready`].
#[allow(clippy::too_many_arguments)]
pub fn register_user_process_paused(
    name: &str,
    app_id: &str,
    exec_path: &str,
    cmdline_args: &str,
    user_entry: u64,
    user_rsp: u64,
    user_stack_top: u64,
    user_stack_guard: u64,
    arg_ptr: u64,
    arg_len: u64,
    user_cr3: u64,
    owned_frames: Vec<u64>,
    caps: AppCapabilities,
) -> u64 {
    register_user_process_inner(
        name,
        app_id,
        exec_path,
        cmdline_args,
        user_entry,
        user_rsp,
        user_stack_top,
        user_stack_guard,
        arg_ptr,
        arg_len,
        user_cr3,
        owned_frames,
        caps,
        true,
    )
}

/// Transitions a task registered with [`register_user_process_paused`] into `TaskState::Ready`.
pub fn mark_task_ready(pid: u64) {
    let wake_ap = {
        let mut sched = SCHEDULER.lock();
        let mut target_slot: Option<usize> = None;
        for s in 1..sched.tasks.len() {
            if let Some(t) = sched.tasks[s].as_mut() {
                if t.pid == pid && matches!(t.state, TaskState::Sleeping { wake_tick: u64::MAX }) {
                    t.state = TaskState::Ready;
                    target_slot = Some(s);
                    break;
                }
            }
        }
        target_slot.and_then(|s| sched.enqueue_slot(s))
    };
    wake_ap_if_needed(wake_ap);
}

#[allow(clippy::too_many_arguments)]
fn register_user_process_inner(
    name: &str,
    app_id: &str,
    exec_path: &str,
    cmdline_args: &str,
    user_entry: u64,
    user_rsp: u64,
    user_stack_top: u64,
    user_stack_guard: u64,
    arg_ptr: u64,
    arg_len: u64,
    user_cr3: u64,
    owned_frames: Vec<u64>,
    caps: AppCapabilities,
    start_paused: bool,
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

    let (fallback_stack, kguard, kframes, kernel_stack_top, frame_addr) =
        allocate_task_kernel_stack(frame);

    // Phase 20B ASLR: randomize Ring 3 heap and SHM bases across 64 MiB (16384-page) windows.
    let heap_off = (rng::next_u64() & 0x3FFF) * vmm::PAGE_SIZE;
    let shm_off = (rng::next_u64() & 0x3FFF) * vmm::PAGE_SIZE;
    let heap_base = USER_HEAP_BASE + heap_off;
    let heap_limit = heap_base + USER_HEAP_SPAN;
    let shm_base = USER_SHM_BASE + shm_off;

    let task_name = String::from(name);
    let task_app_id = String::from(app_id);
    let task_exec_path = String::from(exec_path);
    let task_cmdline = String::from(cmdline_args);
    let (pid, wake_ap) = {
        let mut sched = SCHEDULER.lock();
        let Some(slot) = sched.alloc_slot() else {
            return 0;
        };
        let pid = sched.next_pid;
        sched.next_pid += 1;

        TASK_STACK_BUSY[slot].store(0, Ordering::Release);
        sched.tasks[slot] = Some(Task {
            slot,
            pid,
            name: task_name,
            app_id: task_app_id,
            exec_path: task_exec_path,
            cmdline_args: task_cmdline,
            ring: 3,
            caps,
            state: if start_paused {
                TaskState::Sleeping { wake_tick: u64::MAX }
            } else {
                TaskState::Ready
            },
            saved_rsp: frame_addr,
            kernel_stack_top,
            kernel_stack_guard: kguard,
            kernel_stack_frames: kframes,
            cr3: user_cr3,
            user_stack_top,
            user_stack_guard,
            heap_base,
            heap_brk: heap_base,
            heap_limit,
            shm_base,
            next_shm_virt: shm_base,
            _fallback_kstack: fallback_stack,
            owned_frames,
            fpu_state: FxSaveArea::clean(),
            system_write_depth: 0,
            cpu_ticks: 0,
            disk_io_bytes: 0,
            running_on_cpu: None,
            last_cpu: 0,
            pinned_bsp: false,
            queued: false,
        });
        let wake = if start_paused {
            None
        } else {
            sched.enqueue_slot(slot)
        };
        (pid, wake)
    };
    wake_ap_if_needed(wake_ap);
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
    let cpu = apic::current_cpu_index();
    enqueue_console_output(&format!(
        "[Ring0 worker PID={} on CPU#{}] started (sleeping 120ms)...\n",
        pid, cpu
    ));
    sleep_ms(120);
    let end_cpu = apic::current_cpu_index();
    enqueue_console_output(&format!(
        "[Ring0 worker PID={} on CPU#{}] completed work cleanly.\n",
        pid, end_cpu
    ));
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

/// BSP 100 Hz timer tick handler: wakes sleeping tasks, dispatches idle APs, and preempts BSP.
pub fn on_timer_tick(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let now = timer::ticks();
    let cpu = apic::current_cpu_index();
    let mut wake_aps: [Option<usize>; MAX_CPUS] = [None; MAX_CPUS];
    let mut wake_n = 0usize;

    let next_frame = {
        let mut sched = SCHEDULER.lock();
        if !sched.initialized || sched.tasks.is_empty() {
            return frame;
        }

        let mut woke_any = false;
        let n_slots = sched.tasks.len();
        for s in 1..n_slots {
            let wake_it = match sched.tasks[s].as_ref() {
                Some(t) => matches!(t.state, TaskState::Sleeping { wake_tick } if wake_tick != u64::MAX && now >= wake_tick),
                None => false,
            };
            if wake_it {
                if let Some(t) = sched.tasks[s].as_mut() {
                    t.state = TaskState::Ready;
                }
                woke_any = true;
                if let Some(ap) = sched.enqueue_slot(s) {
                    if wake_n < MAX_CPUS {
                        wake_aps[wake_n] = Some(ap);
                        wake_n += 1;
                    }
                }
            }
        }

        let cur_slot = sched.current_slot[cpu].unwrap_or(0);
        let cur_exited = match sched.tasks[cur_slot].as_mut() {
            Some(t) => {
                t.cpu_ticks = t.cpu_ticks.saturating_add(1);
                t.state != TaskState::Running
            }
            None => true,
        };
        sched.slice_ticks[cpu] = sched.slice_ticks[cpu].saturating_add(1);

        if cur_exited
            || sched.slice_ticks[cpu] >= TIME_SLICE_TICKS
            || (woke_any && cur_slot == 0)
            || NET_IO_WAITING.load(Ordering::Relaxed)
        {
            let (nf, extra_ap) = sched.switch_for_cpu(cpu, frame);
            if let Some(ap) = extra_ap {
                if wake_n < MAX_CPUS {
                    wake_aps[wake_n] = Some(ap);
                    wake_n += 1;
                }
            }
            nf
        } else {
            frame
        }
    };

    for i in 0..wake_n {
        wake_ap_if_needed(wake_aps[i]);
    }
    next_frame
}

/// Per-AP 100 Hz Local APIC timer tick (`Vector 253`): preempts running Ring 3/0 tasks or steals ready work!
pub fn on_ap_timer_tick(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let cpu = apic::current_cpu_index();
    if cpu == 0 || cpu >= MAX_CPUS {
        return frame;
    }
    let mut sched = SCHEDULER.lock();
    if !sched.initialized || !sched.smp_sched_enabled {
        return frame;
    }

    if let Some(slot) = sched.current_slot[cpu] {
        let must_switch = match sched.tasks[slot].as_mut() {
            Some(t) => {
                t.cpu_ticks = t.cpu_ticks.saturating_add(1);
                t.state != TaskState::Running
            }
            None => true,
        };
        sched.slice_ticks[cpu] = sched.slice_ticks[cpu].saturating_add(1);
        if must_switch || sched.slice_ticks[cpu] >= TIME_SLICE_TICKS {
            let (nf, _) = sched.switch_for_cpu(cpu, frame);
            return nf;
        }
        return frame;
    }

    // AP is currently idle: check local queue or steal work from a busy core!
    let has_work = !sched.per_cpu_rq[cpu].is_empty()
        || sched.per_cpu_rq.iter().any(|q| !q.is_empty());
    if has_work {
        let (nf, _) = sched.switch_for_cpu(cpu, frame);
        return nf;
    }
    frame
}

/// Per-AP SMP IPI wakeup handler (`Vector 254`): immediately dispatches queued/stolen work on idle APs.
pub fn on_ap_ipi_wake(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let cpu = apic::current_cpu_index();
    if cpu == 0 || cpu >= MAX_CPUS {
        return frame;
    }
    let mut sched = SCHEDULER.lock();
    if !sched.initialized || !sched.smp_sched_enabled || sched.current_slot[cpu].is_some() {
        return frame;
    }
    let has_work = !sched.per_cpu_rq[cpu].is_empty()
        || sched.per_cpu_rq.iter().any(|q| !q.is_empty());
    if has_work {
        let (nf, _) = sched.switch_for_cpu(cpu, frame);
        return nf;
    }
    frame
}

pub fn schedule_yield(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    let cpu = apic::current_cpu_index();
    let (nf, wake_ap) = {
        let mut sched = SCHEDULER.lock();
        sched.switch_for_cpu(cpu, frame)
    };
    wake_ap_if_needed(wake_ap);
    nf
}

pub fn sleep_current_task(frame: *mut InterruptFrame, ticks: u64) -> *mut InterruptFrame {
    let wake_tick = timer::ticks().saturating_add(ticks.max(1));
    let cpu = apic::current_cpu_index();
    let (nf, wake_ap) = {
        let mut sched = SCHEDULER.lock();
        if sched.initialized {
            if let Some(slot) = sched.current_slot[cpu] {
                if slot != 0 {
                    if let Some(t) = sched.tasks[slot].as_mut() {
                        t.state = TaskState::Sleeping { wake_tick };
                    }
                }
            }
        }
        sched.switch_for_cpu(cpu, frame)
    };
    wake_ap_if_needed(wake_ap);
    nf
}

pub fn exit_current_task_from_frame(
    frame: *mut InterruptFrame,
    exit_code: i32,
) -> *mut InterruptFrame {
    let cpu = apic::current_cpu_index();
    let mut exited_pid = 0u64;
    let mut exited_ring = 0u8;
    let (next_frame, wake_ap) = {
        let mut sched = SCHEDULER.lock();
        if sched.initialized {
            if let Some(slot) = sched.current_slot[cpu] {
                if slot != 0 {
                    if let Some(t) = sched.tasks[slot].as_mut() {
                        exited_pid = t.pid;
                        exited_ring = t.ring;
                        t.state = TaskState::Exited(exit_code);
                    }
                }
            }
        }
        sched.switch_for_cpu(cpu, frame)
    };
    wake_ap_if_needed(wake_ap);
    if exited_pid != 0 {
        serial_println!(
            "[TASK] Task PID={} (Ring {}, CPU#{}) exited with status {}.",
            exited_pid,
            exited_ring,
            cpu,
            exit_code
        );
        crate::ui::ipc::on_pid_exit(exited_pid);
        crate::memory::shm::cleanup_for_pid(exited_pid);
        crate::drivers::net::tcp::cleanup_owner(exited_pid);
        crate::drivers::artdrv::on_pid_exit(exited_pid, exit_code < 0);
        crate::ui::shell_svc::on_pid_exit(exited_pid, exit_code < 0);
    }
    next_frame
}

/// Live-grants or revokes capability bit `cap_flag` on all active tasks matching `app_id`.
/// Returns the number of live tasks updated.
pub fn update_app_capability(app_id: &str, cap_flag: u32, allow: bool) -> usize {
    let mut sched = SCHEDULER.lock();
    let mut updated = 0usize;
    for slot in sched.tasks.iter_mut().flatten() {
        if slot.app_id.eq_ignore_ascii_case(app_id) && !matches!(slot.state, TaskState::Exited(_)) {
            if allow {
                slot.caps.0 |= cap_flag;
            } else {
                slot.caps.0 &= !cap_flag;
            }
            updated += 1;
        }
    }
    updated
}

/// Adjusts or queries the calling Ring 3 process's dynamic heap break (`SYS_BRK`).
///
/// Allocates frames and updates page tables strictly OUTSIDE `SCHEDULER.lock()` to prevent
/// `SCHEDULER -> VMM_LOCK` / `SCHEDULER -> KERNEL_HEAP` lock-order inversions.
pub fn current_task_brk(requested: u64) -> Result<u64, &'static str> {
    let cpu = apic::current_cpu_index();
    let page_sz = vmm::PAGE_SIZE;

    let (cr3, old_brk, old_mapped_end, new_mapped_end) = {
        let mut sched = SCHEDULER.lock();
        let task = sched
            .current_task_mut_for_cpu(cpu)
            .ok_or("BRK: No current task")?;
        if task.ring != 3 {
            return Err("BRK: Kernel task cannot invoke SYS_BRK");
        }
        if requested == 0 || requested <= task.heap_brk {
            return Ok(task.heap_brk);
        }
        if requested > task.heap_limit {
            return Err("BRK: Exceeds per-process heap limit");
        }
        let prev = task.heap_brk;
        let old_end = (prev + page_sz - 1) & !(page_sz - 1);
        let new_end = (requested + page_sz - 1) & !(page_sz - 1);
        task.heap_brk = requested;
        (task.cr3, prev, old_end, new_end)
    };

    let flags = vmm::PAGE_PRESENT | vmm::PAGE_WRITABLE | vmm::PAGE_USER | vmm::PAGE_NO_EXECUTE;
    let mut new_frames: Vec<u64> = Vec::new();
    let mut vpage = old_mapped_end;
    let mut map_err: Option<&'static str> = None;

    while vpage < new_mapped_end {
        let Some(phys) = pmm::alloc_frame_zeroed() else {
            map_err = Some("BRK: Out of physical frames");
            break;
        };
        if let Err(e) = vmm::map_user_page_in(cr3, vpage, phys, flags, &mut new_frames) {
            let _ = pmm::free_frame(phys);
            map_err = Some(e);
            break;
        }
        new_frames.push(phys);
        vpage += page_sz;
    }

    if let Some(err) = map_err {
        let mut roll = old_mapped_end;
        while roll < vpage {
            let _ = vmm::unmap_user_page_in(cr3, roll);
            roll += page_sz;
        }
        for phys in new_frames {
            let _ = pmm::free_frame(phys);
        }
        let mut sched = SCHEDULER.lock();
        if let Some(task) = sched.current_task_mut_for_cpu(cpu) {
            task.heap_brk = old_brk;
        }
        return Err(err);
    }

    if !new_frames.is_empty() {
        let mut sched = SCHEDULER.lock();
        if let Some(task) = sched.current_task_mut_for_cpu(cpu) {
            task.owned_frames.extend_from_slice(&new_frames);
        }
    }
    Ok(requested)
}

/// Maps shared-memory region `shm_id` into the calling Ring 3 process's virtual address space (`SYS_SHM_MAP`).
pub fn current_task_map_shm(shm_id: u64) -> Result<u64, &'static str> {
    let cpu = apic::current_cpu_index();
    let pid = current_pid();
    let (frames, existing) = crate::memory::shm::begin_map(pid, shm_id)?;
    if let Some(vaddr) = existing {
        return Ok(vaddr);
    }

    let page_sz = vmm::PAGE_SIZE;
    let span_bytes = (frames.len() as u64) * page_sz;
    let (cr3, base_vaddr) = {
        let mut sched = SCHEDULER.lock();
        let task = sched
            .current_task_mut_for_cpu(cpu)
            .ok_or("SHM: No active task")?;
        if task.ring != 3 {
            return Err("SHM: Only Ring 3 tasks may map SHM");
        }
        let base = task.next_shm_virt;
        let next = base.saturating_add(span_bytes).saturating_add(page_sz); // 1-page guard gap
        if next > USER_SHM_LIMIT {
            return Err("SHM: User SHM virtual address space exhausted");
        }
        task.next_shm_virt = next;
        (task.cr3, base)
    };

    let flags = vmm::PAGE_PRESENT | vmm::PAGE_WRITABLE | vmm::PAGE_USER | vmm::PAGE_NO_EXECUTE;
    let mut new_pt_frames: Vec<u64> = Vec::new();
    for (idx, &phys) in frames.iter().enumerate() {
        let vpage = base_vaddr + (idx as u64) * page_sz;
        if let Err(e) = vmm::map_user_page_in(cr3, vpage, phys, flags, &mut new_pt_frames) {
            for undo in 0..idx {
                let _ = vmm::unmap_user_page_in(cr3, base_vaddr + (undo as u64) * page_sz);
            }
            if !new_pt_frames.is_empty() {
                let mut sched = SCHEDULER.lock();
                if let Some(task) = sched.current_task_mut_for_cpu(cpu) {
                    task.owned_frames.extend_from_slice(&new_pt_frames);
                }
            }
            return Err(e);
        }
    }

    if !new_pt_frames.is_empty() {
        let mut sched = SCHEDULER.lock();
        if let Some(task) = sched.current_task_mut_for_cpu(cpu) {
            task.owned_frames.extend_from_slice(&new_pt_frames);
        }
    }

    crate::memory::shm::finish_map(pid, shm_id, base_vaddr);
    Ok(base_vaddr)
}

/// Unmaps and releases the calling Ring 3 process's handle on `shm_id` (`SYS_SHM_UNMAP`).
///
/// Strictly unmaps all Ring 3 PTEs BEFORE releasing backing physical frames back to the PMM,
/// eliminating any use-after-free window where a user thread could touch freed frames.
pub fn current_task_unmap_shm(shm_id: u64) -> Result<(), &'static str> {
    let cpu = apic::current_cpu_index();
    let pid = current_pid();
    let (mapped_vaddr, pages) = crate::memory::shm::lookup_owner_mapping(pid, shm_id)?;
    if let Some(base) = mapped_vaddr {
        let cr3 = {
            let sched = SCHEDULER.lock();
            sched.current_task_for_cpu(cpu).map(|t| t.cr3).unwrap_or(0)
        };
        if cr3 != 0 {
            let page_sz = vmm::PAGE_SIZE;
            for idx in 0..pages {
                let _ = vmm::unmap_user_page_in(cr3, base + (idx as u64) * page_sz);
            }
        }
    }
    let _ = crate::memory::shm::release_by_owner(pid, shm_id)?;
    Ok(())
}

/// Maps a contiguous physical region (`phys_base`, `pages * 4 KiB`) into the calling Ring 3 driver's
/// virtual address space with strict `W^X` (`PAGE_USER | PAGE_WRITABLE | PAGE_NO_EXECUTE`, optional UC/WT).
pub fn current_task_map_phys_region(
    phys_base: u64,
    pages: usize,
    cache_disable: bool,
) -> Result<u64, &'static str> {
    if pages == 0 {
        return Err("DRV-MAP: Zero pages requested");
    }
    let cpu = apic::current_cpu_index();
    let page_sz = vmm::PAGE_SIZE;
    let span_bytes = (pages as u64).saturating_mul(page_sz);

    let (cr3, base) = {
        let mut sched = SCHEDULER.lock();
        let task = sched
            .current_task_mut_for_cpu(cpu)
            .ok_or("DRV-MAP: No active task")?;
        if task.ring != 3 {
            return Err("DRV-MAP: Only Ring 3 drivers may map device regions");
        }
        let base = task.next_shm_virt;
        let next = base.saturating_add(span_bytes).saturating_add(page_sz); // 1-page guard gap
        if next > USER_SHM_LIMIT {
            return Err("DRV-MAP: Virtual mapping region exhausted");
        }
        task.next_shm_virt = next;
        (task.cr3, base)
    };

    let mut flags = vmm::PAGE_PRESENT | vmm::PAGE_WRITABLE | vmm::PAGE_USER | vmm::PAGE_NO_EXECUTE;
    if cache_disable {
        flags |= vmm::PAGE_NO_CACHE | vmm::PAGE_WRITE_THROUGH;
    }
    let mut new_pt_frames: Vec<u64> = Vec::new();
    for idx in 0..pages {
        let vpage = base + (idx as u64) * page_sz;
        let phys = phys_base + (idx as u64) * page_sz;
        if let Err(e) = vmm::map_user_page_in(cr3, vpage, phys, flags, &mut new_pt_frames) {
            for undo in 0..idx {
                let _ = vmm::unmap_user_page_in(cr3, base + (undo as u64) * page_sz);
            }
            if !new_pt_frames.is_empty() {
                let mut sched = SCHEDULER.lock();
                if let Some(task) = sched.current_task_mut_for_cpu(cpu) {
                    task.owned_frames.extend_from_slice(&new_pt_frames);
                }
            }
            return Err(e);
        }
    }
    if !new_pt_frames.is_empty() {
        let mut sched = SCHEDULER.lock();
        if let Some(task) = sched.current_task_mut_for_cpu(cpu) {
            task.owned_frames.extend_from_slice(&new_pt_frames);
        }
    }
    Ok(base)
}

/// Unmaps a previously mapped driver physical region (`vaddr`, `pages * 4 KiB`) from the calling Ring 3 task.
pub fn current_task_unmap_region(vaddr: u64, pages: usize) {
    let cpu = apic::current_cpu_index();
    let cr3 = {
        let sched = SCHEDULER.lock();
        sched.current_task_for_cpu(cpu).map(|t| t.cr3).unwrap_or(0)
    };
    if cr3 == 0 {
        return;
    }
    let page_sz = vmm::PAGE_SIZE;
    for idx in 0..pages {
        let _ = vmm::unmap_user_page_in(cr3, vaddr + (idx as u64) * page_sz);
    }
}

/// Returns `(pid, name, exec_path, cmdline_args)` for the currently executing task on this CPU.
pub fn current_task_meta() -> (u64, String, String, String) {
    let cpu = apic::current_cpu_index();
    let sched = SCHEDULER.lock();
    if let Some(t) = sched.current_task_for_cpu(cpu) {
        (
            t.pid,
            t.name.clone(),
            t.exec_path.clone(),
            t.cmdline_args.clone(),
        )
    } else {
        (0, String::from("unknown"), String::new(), String::new())
    }
}

/// Returns the `.artapp` manifest identifier (`app_id`) of the currently executing task.
pub fn current_task_app_id() -> String {
    let cpu = apic::current_cpu_index();
    let sched = SCHEDULER.lock();
    sched
        .current_task_for_cpu(cpu)
        .map(|t| t.app_id.clone())
        .unwrap_or_default()
}

/// Authorized internal force-termination for Service Manager (`drv unload/restart`) and session teardown.
pub fn kill_pid_force(pid: u64) -> bool {
    if pid == 0 {
        return false;
    }
    let mut killed = false;
    {
        let mut sched = SCHEDULER.lock();
        for task in sched.tasks.iter_mut().flatten() {
            if task.pid == pid && task.ring == 3 && !matches!(task.state, TaskState::Exited(_)) {
                task.state = TaskState::Exited(-9);
                killed = true;
                break;
            }
        }
    }
    if killed {
        crate::ui::ipc::on_pid_exit(pid);
        crate::memory::shm::cleanup_for_pid(pid);
        crate::drivers::net::tcp::cleanup_owner(pid);
        crate::drivers::artdrv::on_pid_exit(pid, false);
        crate::ui::shell_svc::on_pid_exit(pid, false);
        serial_println!("[TASK] Terminated Ring 3 PID={}.", pid);
    }
    killed
}

/// User-facing process termination (`SYS_KILL_TASK` / `kill <pid>`): blocks direct termination
/// of protected `.artdrv` driver services and the Ring 3 Desktop Shell service, emitting a warning toast.
pub fn kill_pid_checked(pid: u64) -> KillOutcome {
    if pid == 0 {
        return KillOutcome::NotFound;
    }
    if let Some((svc_id, svc_name)) = crate::drivers::artdrv::is_protected_driver_pid(pid)
        .or_else(|| crate::ui::shell_svc::is_protected_shell_pid(pid))
        .or_else(|| {
            if artand::is_artand_pid(pid) {
                Some((
                    String::from(artand::ARTAND_SVC_ID),
                    String::from(artand::ARTAND_SVC_NAME),
                ))
            } else {
                None
            }
        })
    {
        serial_println!(
            "[SECURITY] Blocked direct kill of protected system service '{}' (id='{}', PID={}). Use Services Manager or 'service stop'.",
            svc_name,
            svc_id,
            pid
        );
        crate::ui::notifications::push(
            "System Service Protection",
            "Protected System Service",
            &format!(
                "'{}' (PID {}) cannot be terminated directly. Manage it from Services.",
                svc_name, pid
            ),
            crate::ui::notifications::NotifyTone::Warning,
        );
        return KillOutcome::ProtectedService {
            driver_id: svc_id,
            name: svc_name,
        };
    }
    if kill_pid_force(pid) {
        KillOutcome::Killed
    } else {
        KillOutcome::NotFound
    }
}

/// Legacy wrapper for kernel callers (ANR watchdog) that only kill non-driver user apps.
#[allow(dead_code)]
pub fn kill_pid(pid: u64) -> bool {
    matches!(kill_pid_checked(pid), KillOutcome::Killed)
}

/// Returns the first active PID executing `app_id` (case-insensitive), if running.
pub fn running_pid_for_app_id(app_id: &str) -> Option<u64> {
    if app_id.is_empty() {
        return None;
    }
    let sched = SCHEDULER.lock();
    sched
        .tasks
        .iter()
        .flatten()
        .find(|t| {
            t.ring == 3
                && t.app_id.eq_ignore_ascii_case(app_id)
                && !matches!(t.state, TaskState::Exited(_))
        })
        .map(|t| t.pid)
}

/// Force-stops all running Ring 3 processes matching `app_id` (refuses core kernel/desktop/shell).
pub fn stop_tasks_by_app_id(app_id: &str) -> usize {
    let clean = app_id.trim();
    if clean.is_empty()
        || clean.eq_ignore_ascii_case("artan.kernel")
        || clean.eq_ignore_ascii_case("artan.desktop")
        || clean.eq_ignore_ascii_case("artan.shell")
    {
        return 0;
    }
    let pids: Vec<u64> = {
        let sched = SCHEDULER.lock();
        sched
            .tasks
            .iter()
            .flatten()
            .filter(|t| {
                t.ring == 3
                    && !t.caps.has(AppCapabilities::DRIVER_HW)
                    && t.app_id.eq_ignore_ascii_case(clean)
                    && !matches!(t.state, TaskState::Exited(_))
            })
            .map(|t| t.pid)
            .collect()
    };
    let mut stopped = 0usize;
    for pid in pids {
        if kill_pid_force(pid) {
            stopped += 1;
        }
    }
    if stopped > 0 {
        reap_zombies();
    }
    stopped
}

/// Cleanly terminates every running Ring 3 user application (preserving active `.artdrv` hardware drivers).
pub fn terminate_all_user_tasks() -> usize {
    crate::ui::shell_svc::on_session_teardown();
    let pids: Vec<u64> = {
        let sched = SCHEDULER.lock();
        sched
            .tasks
            .iter()
            .flatten()
            .filter(|t| {
                t.ring == 3
                    && !t.caps.has(AppCapabilities::DRIVER_HW)
                    && !matches!(t.state, TaskState::Exited(_))
            })
            .map(|t| t.pid)
            .collect()
    };
    let mut count = 0usize;
    for pid in pids {
        if kill_pid_force(pid) {
            count += 1;
        }
    }
    CONSOLE_OUTPUT_QUEUE.lock().clear();
    reap_zombies();
    serial_println!(
        "[TASK] Session teardown terminated {} Ring 3 user process(es).",
        count
    );
    count
}

pub fn kill_faulting_user_task(
    frame: *mut InterruptFrame,
    exc_name: &str,
    cr2: u64,
) -> *mut InterruptFrame {
    let f = unsafe { &*frame };
    let (pid, app_name, exec_path, cmdline_args) = current_task_meta();
    serial_println!(
        "[SECURITY] Ring 3 fault in '{}' (PID={}): {} (err=0x{:x}, RIP=0x{:x}, CR2=0x{:x}) -> task terminated, kernel safe.",
        app_name,
        pid,
        exc_name,
        f.error_code,
        f.rip,
        cr2
    );
    enqueue_console_output(&format!(
        "[SECURITY] Killed '{}' (PID={}, {} @ 0x{:X}) - OS safe!\n",
        app_name, pid, exc_name, f.rip
    ));
    crate::crash::record_user_exception(
        pid,
        app_name,
        exec_path,
        cmdline_args,
        exc_name,
        f,
        cr2,
    );
    exit_current_task_from_frame(frame, -1)
}

/// Returns `true` if `pid` exists and has not yet transitioned to `TaskState::Exited`.
pub fn is_pid_running(pid: u64) -> bool {
    let sched = SCHEDULER.lock();
    sched
        .tasks
        .iter()
        .flatten()
        .any(|t| t.pid == pid && !matches!(t.state, TaskState::Exited(_)))
}

/// Returns `(pid, app_id, caps)` for the currently executing task on this CPU.
pub fn current_task_security() -> (u64, String, AppCapabilities) {
    let cpu = apic::current_cpu_index();
    let sched = SCHEDULER.lock();
    if let Some(t) = sched.current_task_for_cpu(cpu) {
        (t.pid, t.app_id.clone(), t.caps)
    } else {
        (0, String::from("artan.kernel"), AppCapabilities::ALL)
    }
}

/// Returns security, capability, and ASLR layout snapshots for all active tasks (`secinfo`/`caps`).
pub fn security_snapshots() -> Vec<TaskSecuritySnapshot> {
    let sched = SCHEDULER.lock();
    sched
        .tasks
        .iter()
        .flatten()
        .map(|t| TaskSecuritySnapshot {
            pid: t.pid,
            name: t.name.clone(),
            app_id: t.app_id.clone(),
            ring: t.ring,
            caps: t.caps,
            stack_top: t.user_stack_top,
            stack_guard: t.user_stack_guard,
            heap_base: t.heap_base,
            shm_base: t.shm_base,
            kstack_guard: t.kernel_stack_guard,
        })
        .collect()
}

/// Reclaims exited tasks' guarded kernel stacks and private `CR3` physical frames once no CPU uses their stack.
pub fn reap_zombies() {
    let mut frames_to_free: Vec<u64> = Vec::new();
    let mut kstacks_to_free: Vec<(u64, Vec<u64>)> = Vec::new();

    {
        let mut sched = SCHEDULER.lock();
        if !sched.initialized {
            return;
        }
        let n = sched.tasks.len();
        for s in 1..n {
            let can_reap = match sched.tasks[s].as_ref() {
                Some(t) => {
                    matches!(t.state, TaskState::Exited(_))
                        && t.running_on_cpu.is_none()
                        && TASK_STACK_BUSY[s].load(Ordering::Acquire) == 0
                }
                None => false,
            };
            if can_reap {
                if let Some(mut dead) = sched.tasks[s].take() {
                    frames_to_free.append(&mut dead.owned_frames);
                    if dead.kernel_stack_guard != 0 {
                        kstacks_to_free.push((dead.kernel_stack_guard, dead.kernel_stack_frames));
                    }
                    sched.reaped_tasks = sched.reaped_tasks.saturating_add(1);
                }
            }
        }
    }

    for (guard_virt, kframes) in kstacks_to_free {
        vmm::free_guarded_kernel_stack(guard_virt, kframes.len(), &kframes);
    }
    for phys in frames_to_free {
        let _ = pmm::free_frame(phys);
    }
}

#[inline]
pub fn current_pid() -> u64 {
    fast_current_pid()
}

/// Attributes `bytes` of VFS/disk I/O activity to the currently executing task (lock-safe, never deadlocks).
pub fn record_disk_io(bytes: u64) {
    if bytes == 0 {
        return;
    }
    let cpu = apic::current_cpu_index().min(MAX_CPUS - 1);
    if let Some(mut sched) = SCHEDULER.try_lock() {
        if !sched.initialized {
            return;
        }
        if let Some(slot) = sched.current_slot[cpu] {
            if let Some(Some(t)) = sched.tasks.get_mut(slot) {
                t.disk_io_bytes = t.disk_io_bytes.saturating_add(bytes);
            }
        }
    }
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
    let mut rows: Vec<(TaskSnapshot, usize)> = {
        let sched = SCHEDULER.lock();
        sched
            .tasks
            .iter()
            .flatten()
            .map(|t| {
                (
                    TaskSnapshot {
                        pid: t.pid,
                        name: t.name.clone(),
                        ring: t.ring,
                        state: t.state,
                        cpu_ticks: t.cpu_ticks,
                        last_cpu: t.last_cpu,
                        is_service: t.caps.has(AppCapabilities::DRIVER_HW)
                            || t.caps.has(AppCapabilities::SYSTEM_SHELL)
                            || artand::is_artand_pid(t.pid),
                        mem_kib: 0,
                        disk_io_bytes: t.disk_io_bytes,
                    },
                    t.owned_frames.len(),
                )
            })
            .collect()
    };
    let heap_kib = (crate::memory::heap::stats().used_bytes as u64) / 1024;
    let kstack_kib = (TASK_KERNEL_STACK_PAGES as u64) * 4;
    for (snap, owned_frames) in &mut rows {
        snap.mem_kib = if snap.ring == 3 {
            let shm_kib = (crate::memory::shm::bytes_for_pid(snap.pid) as u64) / 1024;
            (*owned_frames as u64).saturating_mul(4).saturating_add(kstack_kib).saturating_add(shm_kib)
        } else if snap.pid == 0 {
            heap_kib.saturating_add(kstack_kib)
        } else {
            kstack_kib
        };
    }
    rows.into_iter().map(|(snap, _)| snap).collect()
}

/// Returns per-CPU `(cpu_index, runqueue_len, dispatches, work_steals)` for `smp` telemetry.
pub fn per_cpu_sched_stats() -> Vec<(usize, usize, u64, u64)> {
    let online = apic::online_cpu_count().min(MAX_CPUS);
    let sched = SCHEDULER.lock();
    let mut out = Vec::with_capacity(online);
    for c in 0..online {
        out.push((c, sched.per_cpu_rq[c].len(), sched.cpu_dispatches[c], sched.cpu_steals[c]));
    }
    out
}

pub fn stats() -> SchedulerStats {
    let sched = SCHEDULER.lock();
    let active_tasks = sched.tasks.iter().filter(|o| o.is_some()).count();
    let total_steals: u64 = sched.cpu_steals.iter().copied().sum();
    SchedulerStats {
        active_tasks,
        context_switches: sched.context_switches,
        bg_heartbeats: BG_HEARTBEATS.load(Ordering::Relaxed),
        reaped_tasks: sched.reaped_tasks,
        total_steals,
    }
}
