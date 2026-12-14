//! # Preemptive Multitasking & Process Scheduler (`kernel/src/task/mod.rs`)
//!
//! Manages Ring 0 kernel threads and isolated Ring 3 user processes (each with
//! its own per-process `CR3` page table hierarchy), Round-Robin preemptive
//! scheduling (`40 ms` quantum), sleep timers, foreground `PID` wait helpers,
//! and zero-leak zombie process reclamation.

pub mod artapp;
pub mod autostart;
pub mod elf_loader;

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

/// Stack size allocated on the kernel heap for each spawned task (`64 KiB` — ample for deep VFS/PNG/TTF syscalls).
const TASK_KERNEL_STACK_SIZE: usize = 64 * 1024;

/// Preemptive Round-Robin time slice in PIT ticks (`4` ticks = `40 ms` at `100 Hz`).
const TIME_SLICE_TICKS: u64 = 4;

/// Default `RFLAGS` for newly spawned tasks (`IF = 1` bit 9, reserved bit 1 = `1`).
const INITIAL_RFLAGS: u64 = 0x0202;

/// Virtual base address of each Ring 3 process's dynamic heap (`SYS_BRK`, 512 MiB mark).
const USER_HEAP_BASE: u64 = 0x0000_0000_2000_0000;
/// Maximum virtual end of a single Ring 3 process's dynamic heap (`64 MiB` cap).
const USER_HEAP_LIMIT: u64 = USER_HEAP_BASE + 64 * 1024 * 1024;
/// Virtual base address for Ring 3 shared-memory mappings (`SYS_SHM_MAP`, 1 GiB mark).
const USER_SHM_BASE: u64 = 0x0000_0000_4000_0000;
/// Maximum virtual limit for Ring 3 shared-memory mappings.
const USER_SHM_LIMIT: u64 = 0x0000_0000_8000_0000;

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
    exec_path: String,
    cmdline_args: String,
    ring: u8,
    state: TaskState,
    saved_rsp: u64,
    kernel_stack_top: u64,
    /// Physical `PML4` root (`CR3`) for this task's virtual address space.
    cr3: u64,
    /// Current dynamic heap break (`SYS_BRK`) for Ring 3 processes.
    heap_brk: u64,
    /// Next free virtual address for Ring 3 shared-memory mappings (`SYS_SHM_MAP`).
    next_shm_virt: u64,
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
/// scans installed `.artapp` packages, and boots `/Artan/Apps/hello.artapp` from VFS.
pub fn init() {
    let kern_cr3 = vmm::kernel_pml4_phys();
    {
        let mut sched = SCHEDULER.lock();
        sched.tasks.push(Task {
            pid: 0,
            name: String::from("kernel-shell"),
            exec_path: String::new(),
            cmdline_args: String::new(),
            ring: 0,
            state: TaskState::Running,
            saved_rsp: 0,
            kernel_stack_top: 0,
            cr3: kern_cr3,
            heap_brk: 0,
            next_shm_virt: 0,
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

    // Discover installed `.artapp` application packages across `/Artan/Apps` and `/System/Apps`.
    let artapp_count = artapp::scan_installed_apps();
    serial_println!("[TASK] Indexed {} installed .artapp package(s).", artapp_count);

    // Boot-time Ring 3 `.artapp` verification: skipped in Safe Mode / Recovery Mode to guarantee a clean Ring 0 start.
    if crate::recovery::active_boot_mode() == crate::recovery::BootMode::Normal {
        match artapp::spawn_artapp_from_vfs("/Artan/Apps/hello.artapp", "ArtanOS") {
            Ok((pid, entry)) => {
                serial_println!(
                    "[TASK] Loaded Ring 3 package '/Artan/Apps/hello.artapp' (PID={}, entry=0x{:x}).",
                    pid,
                    entry
                );
            }
            Err(err) => {
                serial_println!(
                    "[TASK] Note: boot verification package '/Artan/Apps/hello.artapp' not launched ({}).",
                    err
                );
            }
        }
    } else {
        serial_println!(
            "[TASK] Boot mode '{}' active: skipping Ring 3 boot probe.",
            crate::recovery::active_boot_mode().as_str()
        );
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
        exec_path: String::new(),
        cmdline_args: String::new(),
        ring: 0,
        state: TaskState::Ready,
        saved_rsp: frame_addr,
        kernel_stack_top: aligned_top,
        cr3: vmm::kernel_pml4_phys(),
        heap_brk: 0,
        next_shm_virt: 0,
        _kernel_stack: Some(stack),
        owned_frames: Vec::new(),
        cpu_ticks: 0,
    });
    pid
}

/// Registers a Ring 3 user process with its private `user_cr3`, `(arg_ptr, arg_len)` in `(rdi, rsi)`, and `owned_frames`.
#[allow(dead_code)]
pub fn register_user_process(
    name: &str,
    user_entry: u64,
    user_rsp: u64,
    arg_ptr: u64,
    arg_len: u64,
    user_cr3: u64,
    owned_frames: Vec<u64>,
) -> u64 {
    register_user_process_with_exec(
        name,
        "",
        "",
        user_entry,
        user_rsp,
        arg_ptr,
        arg_len,
        user_cr3,
        owned_frames,
    )
}

/// Registers a Ring 3 user process with explicit `exec_path` and `cmdline_args` metadata for crash recovery/restart.
#[allow(clippy::too_many_arguments)]
pub fn register_user_process_with_exec(
    name: &str,
    exec_path: &str,
    cmdline_args: &str,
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
        exec_path: String::from(exec_path),
        cmdline_args: String::from(cmdline_args),
        ring: 3,
        state: TaskState::Ready,
        saved_rsp: frame_addr,
        kernel_stack_top,
        cr3: user_cr3,
        heap_brk: USER_HEAP_BASE,
        next_shm_virt: USER_SHM_BASE,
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
    let mut exited_pid = 0u64;
    let next_frame = {
        let mut sched = SCHEDULER.lock();
        if sched.initialized && sched.current_idx != 0 {
            let cur = sched.current_idx;
            let pid = sched.tasks[cur].pid;
            let ring = sched.tasks[cur].ring;
            exited_pid = pid;
            sched.tasks[cur].state = TaskState::Exited(exit_code);
            serial_println!(
                "[TASK] Task PID={} (Ring {}) exited with status {}.",
                pid,
                ring,
                exit_code
            );
        }
        sched.switch_next(frame)
    };
    if exited_pid != 0 {
        crate::crash::unregister_pid(exited_pid);
        crate::ui::ipc::on_pid_exit(exited_pid);
        crate::memory::shm::cleanup_for_pid(exited_pid);
    }
    next_frame
}

/// Adjusts or queries the calling Ring 3 process's dynamic heap break (`SYS_BRK`).
pub fn current_task_brk(requested: u64) -> Result<u64, &'static str> {
    let mut sched = SCHEDULER.lock();
    let cur_idx = sched.current_idx;
    let task = sched
        .tasks
        .get_mut(cur_idx)
        .ok_or("BRK: No current task")?;
    if task.ring != 3 {
        return Err("BRK: Kernel task cannot invoke SYS_BRK");
    }

    if requested == 0 || requested <= task.heap_brk {
        return Ok(task.heap_brk);
    }
    if requested > USER_HEAP_LIMIT {
        return Err("BRK: Exceeds per-process heap limit");
    }

    let page_sz = vmm::PAGE_SIZE;
    let old_mapped_end = (task.heap_brk + page_sz - 1) & !(page_sz - 1);
    let new_mapped_end = (requested + page_sz - 1) & !(page_sz - 1);
    let flags = vmm::PAGE_PRESENT | vmm::PAGE_WRITABLE | vmm::PAGE_USER | vmm::PAGE_NO_EXECUTE;

    let mut vpage = old_mapped_end;
    while vpage < new_mapped_end {
        let phys = pmm::alloc_frame_zeroed().ok_or("BRK: Out of physical frames")?;
        task.owned_frames.push(phys);
        vmm::map_user_page_in(task.cr3, vpage, phys, flags, &mut task.owned_frames)?;
        vpage += page_sz;
    }

    task.heap_brk = requested;
    Ok(task.heap_brk)
}

/// Maps shared-memory region `shm_id` into the calling Ring 3 process's virtual address space (`SYS_SHM_MAP`).
pub fn current_task_map_shm(shm_id: u64) -> Result<u64, &'static str> {
    let pid = current_pid();
    let (frames, existing) = crate::memory::shm::begin_map(pid, shm_id)?;
    if let Some(vaddr) = existing {
        return Ok(vaddr);
    }

    let page_sz = vmm::PAGE_SIZE;
    let span_bytes = (frames.len() as u64) * page_sz;
    let base_vaddr = {
        let mut sched = SCHEDULER.lock();
        let cur_idx = sched.current_idx;
        let task = sched
            .tasks
            .get_mut(cur_idx)
            .ok_or("SHM: No active task")?;
        if task.ring != 3 {
            return Err("SHM: Only Ring 3 tasks may map SHM");
        }
        let base = task.next_shm_virt;
        let next = base.saturating_add(span_bytes).saturating_add(page_sz); // 1-page guard gap
        if next > USER_SHM_LIMIT {
            return Err("SHM: User SHM virtual address space exhausted");
        }
        let flags = vmm::PAGE_PRESENT | vmm::PAGE_WRITABLE | vmm::PAGE_USER | vmm::PAGE_NO_EXECUTE;
        for (idx, &phys) in frames.iter().enumerate() {
            let vpage = base + (idx as u64) * page_sz;
            // Note: `owned_frames` records ONLY new page-table frames, NOT `phys` (owned by `SHM_TABLE`).
            vmm::map_user_page_in(task.cr3, vpage, phys, flags, &mut task.owned_frames)?;
        }
        task.next_shm_virt = next;
        base
    };

    crate::memory::shm::finish_map(pid, shm_id, base_vaddr);
    Ok(base_vaddr)
}

/// Unmaps and releases the calling Ring 3 process's handle on `shm_id` (`SYS_SHM_UNMAP`).
pub fn current_task_unmap_shm(shm_id: u64) -> Result<(), &'static str> {
    let pid = current_pid();
    let (mapped_vaddr, pages) = crate::memory::shm::release_by_owner(pid, shm_id)?;
    if let Some(base) = mapped_vaddr {
        let cr3 = {
            let sched = SCHEDULER.lock();
            sched.tasks.get(sched.current_idx).map(|t| t.cr3).unwrap_or(0)
        };
        if cr3 != 0 {
            let page_sz = vmm::PAGE_SIZE;
            for idx in 0..pages {
                let _ = vmm::unmap_user_page_in(cr3, base + (idx as u64) * page_sz);
            }
        }
    }
    Ok(())
}

/// Returns `(pid, name, exec_path, cmdline_args)` for the currently executing task.
pub fn current_task_meta() -> (u64, String, String, String) {
    let sched = SCHEDULER.lock();
    if let Some(t) = sched.tasks.get(sched.current_idx) {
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

/// Force-terminates a non-kernel Ring 3 task by `pid` (used by ANR Watchdog / Task Manager / `kill`).
#[allow(dead_code)]
pub fn kill_pid(pid: u64) -> bool {
    if pid == 0 {
        return false;
    }
    let mut killed = false;
    {
        let mut sched = SCHEDULER.lock();
        for task in sched.tasks.iter_mut() {
            if task.pid == pid && task.ring == 3 && !matches!(task.state, TaskState::Exited(_)) {
                task.state = TaskState::Exited(-9);
                killed = true;
                break;
            }
        }
    }
    if killed {
        crate::crash::unregister_pid(pid);
        crate::ui::ipc::on_pid_exit(pid);
        crate::memory::shm::cleanup_for_pid(pid);
        serial_println!("[TASK] Force-terminated Ring 3 PID={}.", pid);
    }
    killed
}

/// Cleanly terminates every running Ring 3 user application and reclaims their memory (used on Sign Out / Switch User).
pub fn terminate_all_user_tasks() -> usize {
    let pids: Vec<u64> = {
        let sched = SCHEDULER.lock();
        sched
            .tasks
            .iter()
            .filter(|t| t.ring == 3 && !matches!(t.state, TaskState::Exited(_)))
            .map(|t| t.pid)
            .collect()
    };
    let mut count = 0usize;
    for pid in pids {
        if kill_pid(pid) {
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
