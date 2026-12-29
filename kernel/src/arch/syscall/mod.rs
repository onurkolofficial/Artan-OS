//! # x86_64 System Call Interface (`kernel/src/arch/syscall.rs`)
//!
//! Configures the architectural `SYSCALL`/`SYSRET` MSRs (`IA32_EFER.SCE`,
//! `IA32_STAR`, `IA32_LSTAR`, `IA32_FMASK`) and implements the low-level
//! Ring 3 -> Ring 0 entry trampoline (`syscall_entry`) and Rust dispatcher.
//!
//! ## Artan OS Syscall ABI (`extern "sysv64"` register convention)
//! - `rax`: System call number (`SYS_*`); return value placed in `rax`.
//! - `rdi`: Argument 0
//! - `rsi`: Argument 1
//! - `rdx`: Argument 2
//! - `r10`: Argument 3 (`rcx` and `r11` are used by hardware `syscall`/`sysretq`)

mod fs;
mod media;
mod proc;
mod sys;
mod ui;
mod user_mem;

use alloc::string::String;
use core::arch::global_asm;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub use artan_shared::syscall::{
    SYSCALL_ERR, SYSCALL_ERR_PROTECTED, SYS_AUDIO_OP, SYS_BRK, SYS_CAMERA_OP, SYS_CAPTURE_CTL,
    SYS_CLIPBOARD_GET, SYS_CLIPBOARD_SET,
    SYS_DND_BEGIN, SYS_DND_TAKE_DROP, SYS_DIALOG, SYS_EXEC_SHELL, SYS_EXIT, SYS_FS_OP, SYS_GETPID,
    SYS_GET_DATETIME, SYS_GET_EXEC_PATH, SYS_GET_GLYPH, SYS_GET_LOCALE, SYS_GET_SYSINFO,
    SYS_GET_THEME, SYS_INPUT_POLL, SYS_INSTALL_APP, SYS_KILL_TASK, SYS_LIST_DIR, SYS_LIST_LOCALES,
    SYS_LIST_TASKS, SYS_LOCATION_OP, SYS_MKDIR, SYS_NOTIFY, SYS_POLL_CONSOLE, SYS_QUERY_HW,
    SYS_READ_FILE,
    SYS_REMOVE, SYS_REPORT_CRASH, SYS_SHELL_OP, SYS_SHM_CREATE, SYS_SHM_MAP, SYS_SHM_UNMAP,
    SYS_SLEEP_MS, SYS_SPAWN_APP, SYS_SYNC, SYS_SYS_CONFIG, SYS_TRANSLATE, SYS_UPTIME_MS,
    SYS_VIDEO_OP, SYS_WIN_CLOSE, SYS_WIN_CREATE, SYS_WIN_CTL, SYS_WIN_POLL_EVENT, SYS_WIN_PRESENT,
    SYS_WIN_PRESENT_RECT, SYS_WIN_SET_TITLE, SYS_DRV_OP, SYS_IMAGE_OP, SYS_NET_OP, SYS_WRITE,
    SYS_WRITE_FILE, SYS_YIELD,
};

use crate::arch::gdt::{KERNEL_CODE_SELECTOR, MAX_CPUS};
use crate::arch::idt::InterruptFrame;
use crate::drivers::timer;
use crate::serial_println;

/// Single-slot animated image cache for fast O(1) GIF/WebP frame playback in `SYS_IMAGE_OP`.
pub(super) static IMAGE_ANIM_CACHE: crate::sync::IrqSpinLock<Option<(String, crate::image::AnimatedImage)>> =
    crate::sync::IrqSpinLock::new(None);

/// MSR address: Extended Feature Enable Register (`IA32_EFER`).
const MSR_EFER: u32 = 0xC000_0080;
/// `IA32_EFER` bit 0: System Call Extensions (`SCE`) enabling `syscall`/`sysret`.
const EFER_SCE: u64 = 1 << 0;

/// MSR address: Ring 0 / Ring 3 segment selector bases (`IA32_STAR`).
const MSR_STAR: u32 = 0xC000_0081;
/// MSR address: 64-bit Long Mode `syscall` target `RIP` (`IA32_LSTAR`).
const MSR_LSTAR: u32 = 0xC000_0082;
/// MSR address: `RFLAGS` clear mask applied on `syscall` entry (`IA32_FMASK`).
const MSR_FMASK: u32 = 0xC000_0084;
/// MSR address: Kernel per-CPU `GS` base swapped in via `swapgs` (`IA32_KERNEL_GS_BASE`).
const MSR_KERNEL_GS_BASE: u32 = 0xC000_0102;

/// Clear Trap (`TF`), Interrupt (`IF`), Direction (`DF`), and Alignment Check / SMAP (`AC`) on `syscall` entry.
const SYSCALL_RFLAGS_MASK: u64 = (1 << 8) | (1 << 9) | (1 << 10) | (1 << 18);

/// Maximum bytes accepted in a single `SYS_WRITE` call.
pub(super) const MAX_SYS_WRITE_LEN: usize = 512;

/// Cache-line-aligned per-CPU kernel state accessed via `IA32_KERNEL_GS_BASE` (`swapgs`).
#[repr(C, align(64))]
#[derive(Clone, Copy)]
pub struct CpuLocal {
    /// Offset `+0`: Active task kernel stack top loaded on `syscall` entry.
    pub kernel_rsp: u64,
    /// Offset `+8`: Temporary per-CPU scratch holding user `RSP` while `IF == 0`.
    pub user_rsp_scratch: u64,
    /// Offset `+16`: Logical CPU index (`0..MAX_CPUS`).
    pub cpu_index: u64,
    /// Offset `+24`: Currently executing PID on this CPU core.
    pub current_pid: u64,
    /// Offset `+32`: Saved AP idle loop `InterruptFrame` pointer.
    pub ap_idle_rsp: u64,
    /// Offset `+40`: Optional pointer to outgoing task's `TASK_STACK_BUSY[slot]` byte cleared in `isr_restore_from_rax`.
    pub unlock_flag_ptr: u64,
}

impl CpuLocal {
    const fn zeroed() -> Self {
        Self {
            kernel_rsp: 0,
            user_rsp_scratch: 0,
            cpu_index: 0,
            current_pid: 0,
            ap_idle_rsp: 0,
            unlock_flag_ptr: 0,
        }
    }
}

/// Per-CPU kernel local state array (`BSP = 0`, `APs = 1..MAX_CPUS`).
static mut CPU_LOCALS: [CpuLocal; MAX_CPUS] = [const { CpuLocal::zeroed() }; MAX_CPUS];

/// Total count of Ring 3 system calls serviced since boot.
static SYSCALL_COUNT: AtomicU64 = AtomicU64::new(0);

/// Total count of Ring 3 syscalls denied by Phase 20B capability enforcement.
pub(super) static CAP_DENIALS: AtomicU64 = AtomicU64::new(0);

/// Returns total capability denials recorded since boot (displayed in `secinfo`).
pub fn capability_denials() -> u64 {
    CAP_DENIALS.load(Ordering::Relaxed)
}

/// Returns `true` if `path` points to kernel authentication or Vault secret metadata
/// that unprivileged Ring 3 tasks must never read directly (canonicalized against `..`/`//`).
pub(super) fn is_sensitive_auth_path(path: &str) -> bool {
    let clean = crate::fs::normalize_rel_path(path).to_ascii_lowercase();
    clean == "data/system/users.cfg"
        || clean.starts_with("data/system/vault")
        || (clean.starts_with("artan/users/") && clean.ends_with("/.vault.meta"))
}

/// Checks whether the active Ring 3 task holds capability `required_flag`; checks runtime permission
/// overrides and queues an interactive Layer 5 security prompt on first undecided access.
pub(super) fn require_cap(required_flag: u32, op_name: &str) -> bool {
    let (pid, app_id, caps) = crate::task::current_task_security();
    if caps.has(required_flag) {
        return true;
    }
    if !app_id.is_empty() {
        match crate::security::check_runtime_permission(&app_id, required_flag) {
            crate::security::PermDecision::Allowed => {
                crate::task::update_app_capability(&app_id, required_flag, true);
                return true;
            }
            crate::security::PermDecision::Undecided => {
                if !caps.has(crate::security::AppCapabilities::DRIVER_HW)
                    && crate::ui::is_desktop_active()
                {
                    crate::security::request_runtime_permission_prompt(
                        &app_id,
                        required_flag,
                        op_name,
                    );
                }
            }
            crate::security::PermDecision::Denied => {}
        }
    }
    CAP_DENIALS.fetch_add(1, Ordering::Relaxed);
    serial_println!(
        "[SECURITY] Denied PID={} ('{}') {} (missing capability mask 0x{:X}, has=[{}])",
        pid,
        app_id,
        op_name,
        required_flag,
        caps.describe()
    );
    false
}

/// Checks whether the active Ring 3 task is permitted to read/list/stat `vfs_path`.
pub(super) fn require_read_path(vfs_path: &str, op_name: &str) -> bool {
    let (pid, app_id, caps) = crate::task::current_task_security();
    if crate::security::check_app_read_access(&app_id, caps, vfs_path) {
        return true;
    }
    if !app_id.is_empty() {
        let flag = crate::security::AppCapabilities::STORAGE_READ;
        match crate::security::check_runtime_permission(&app_id, flag) {
            crate::security::PermDecision::Allowed => {
                crate::task::update_app_capability(&app_id, flag, true);
                return true;
            }
            crate::security::PermDecision::Undecided => {
                if !caps.has(crate::security::AppCapabilities::DRIVER_HW)
                    && crate::ui::is_desktop_active()
                {
                    crate::security::request_runtime_permission_prompt(&app_id, flag, op_name);
                }
            }
            crate::security::PermDecision::Denied => {}
        }
    }
    CAP_DENIALS.fetch_add(1, Ordering::Relaxed);
    serial_println!(
        "[SECURITY] Denied PID={} ('{}') {} '{}' (outside sandbox & missing storage.read)",
        pid,
        app_id,
        op_name,
        vfs_path
    );
    false
}

/// Checks whether the active Ring 3 task is permitted to write/modify `vfs_path`.
pub(super) fn require_write_path(vfs_path: &str, op_name: &str) -> bool {
    let (pid, app_id, caps) = crate::task::current_task_security();
    if crate::security::check_app_write_access(&app_id, caps, vfs_path) {
        return true;
    }
    if !app_id.is_empty() {
        let flag = crate::security::AppCapabilities::STORAGE_WRITE;
        match crate::security::check_runtime_permission(&app_id, flag) {
            crate::security::PermDecision::Allowed => {
                crate::task::update_app_capability(&app_id, flag, true);
                return true;
            }
            crate::security::PermDecision::Undecided => {
                if !caps.has(crate::security::AppCapabilities::DRIVER_HW)
                    && crate::ui::is_desktop_active()
                {
                    crate::security::request_runtime_permission_prompt(&app_id, flag, op_name);
                }
            }
            crate::security::PermDecision::Denied => {}
        }
    }
    CAP_DENIALS.fetch_add(1, Ordering::Relaxed);
    serial_println!(
        "[SECURITY] Denied PID={} ('{}') {} '{}' (outside /Data/Apps sandbox & missing storage.write)",
        pid,
        app_id,
        op_name,
        vfs_path
    );
    false
}

/// Reads a 64-bit Model-Specific Register (`rdmsr`).
#[inline]
unsafe fn rdmsr(msr: u32) -> u64 {
    let low: u32;
    let high: u32;
    core::arch::asm!(
        "rdmsr",
        in("ecx") msr,
        out("eax") low,
        out("edx") high,
        options(nomem, nostack, preserves_flags)
    );
    ((high as u64) << 32) | (low as u64)
}

/// Writes a 64-bit value to a Model-Specific Register (`wrmsr`).
#[inline]
unsafe fn wrmsr(msr: u32, value: u64) {
    let low = value as u32;
    let high = (value >> 32) as u32;
    core::arch::asm!(
        "wrmsr",
        in("ecx") msr,
        in("eax") low,
        in("edx") high,
        options(nomem, nostack, preserves_flags)
    );
}

// Low-level `syscall` entry point and fast `sysretq` exit path.
//
// Builds an `InterruptFrame` identical to `isr_common` on the active task's
// kernel stack so blocking/yielding syscalls (`SYS_YIELD`, `SYS_SLEEP_MS`,
// `SYS_EXIT`) can seamlessly context-switch via `isr_restore_from_rax`, while
// non-switching syscalls return directly to Ring 3 via `sysretq`.
global_asm!(
    r#"
    .section .text
    .global syscall_entry
    syscall_entry:
        // Interrupts and AC are disabled here by hardware via IA32_FMASK (IF=0, DF=0, TF=0, AC=0).
        // Briefly swap GS to per-CPU `CpuLocal` (`IA32_KERNEL_GS_BASE`), switch stacks, push
        // User SS/RSP, and immediately restore GS so kernel/ISR/sysretq never desync `swapgs`.
        swapgs
        mov gs:[8], rsp
        mov rsp, gs:[0]

        // Push synthetic `iretq`-compatible frame header matching `InterruptFrame`:
        push 0x1b              // ss  (USER_DATA_SELECTOR)
        push qword ptr gs:[8]  // rsp (User RSP)
        swapgs
        push r11               // rflags (saved by syscall)
        push 0x23              // cs  (USER_CODE_SELECTOR)
        push rcx               // rip (saved by syscall)
        push 0                 // error_code
        push 0x80              // vector (syscall marker)

        // Save general-purpose registers (`rax..r15`)
        push rax
        push rbx
        push rcx
        push rdx
        push rsi
        push rdi
        push rbp
        push r8
        push r9
        push r10
        push r11
        push r12
        push r13
        push r14
        push r15

        mov rdi, rsp
        mov rbp, rsp
        and rsp, -16
        call syscall_dispatch

        // If the scheduler switched to a different task (`rax != rbp`), exit via `iretq`.
        cmp rax, rbp
        jne isr_restore_from_rax

        // Hardening (CVE-2012-0217): Intel `sysretq` faults in Ring 0 with user RSP if RCX
        // (frame.rip at [rbp + 136]) is non-canonical or outside lower-half user space (`>= 0x0000_8000_0000_0000`).
        // Also fall back to `iretq` if RFLAGS ([rbp + 152]) has TF (bit 8) or RF (bit 16) set.
        mov rdx, [rbp + 136]
        shr rdx, 47
        test rdx, rdx
        jnz isr_restore_from_rax
        mov rdx, [rbp + 152]
        test rdx, 0x10100
        jnz isr_restore_from_rax

        // Fast path: returning to the same Ring 3 caller via hardware `sysretq`.
        mov rsp, rbp
        pop r15
        pop r14
        pop r13
        pop r12
        pop r11
        pop r10
        pop r9
        pop r8
        pop rbp
        pop rdi
        pop rsi
        pop rdx
        pop rcx
        pop rbx
        pop rax

        // Stack layout here: [0]=vector, [8]=err, [16]=rip, [24]=cs, [32]=rflags, [40]=user_rsp
        mov rcx, [rsp + 16]
        mov r11, [rsp + 32]
        btr r11, 12            // Enforce IOPL = 0
        btr r11, 13
        or r11, 0x202          // Enforce IF = 1 and reserved bit 1 = 1
        mov rsp, [rsp + 40]
        .byte 0x48, 0x0f, 0x07 // sysretq (64-bit return to Ring 3, restoring RFLAGS from r11)
"#
);

extern "C" {
    fn syscall_entry();
}

/// Set once `init_cpu_local(0)` has programmed `IA32_KERNEL_GS_BASE` on BSP.
static CPU_LOCAL_READY: AtomicBool = AtomicBool::new(false);

/// Initializes per-CPU `CpuLocal` and programs `IA32_KERNEL_GS_BASE` on logical CPU `cpu_idx`.
pub fn init_cpu_local(cpu_idx: usize) {
    let idx = cpu_idx.min(MAX_CPUS - 1);
    unsafe {
        CPU_LOCALS[idx].cpu_index = idx as u64;
        CPU_LOCALS[idx].unlock_flag_ptr = 0;
        let ptr = (&raw const CPU_LOCALS[idx]) as u64;
        wrmsr(MSR_KERNEL_GS_BASE, ptr);
    }
    if idx == 0 {
        CPU_LOCAL_READY.store(true, Ordering::Release);
    }
}

/// Reads the executing core's logical CPU index (`0..MAX_CPUS`) in O(1) directly from
/// per-CPU `CpuLocal` (`gs:[16]`), avoiding uncached LAPIC MMIO reads and linear scans.
#[inline]
pub fn fast_cpu_index() -> usize {
    if !CPU_LOCAL_READY.load(Ordering::Relaxed) {
        return 0;
    }
    let idx: u64;
    unsafe {
        core::arch::asm!(
            "pushfq",
            "cli",
            "swapgs",
            "mov {out}, gs:[16]",
            "swapgs",
            "popfq",
            out = out(reg) idx,
            options(preserves_flags)
        );
    }
    (idx as usize).min(MAX_CPUS - 1)
}

/// Reads the active PID on the executing CPU core in O(1) directly from `CpuLocal` (`gs:[24]`).
#[inline]
pub fn fast_current_pid() -> u64 {
    if !CPU_LOCAL_READY.load(Ordering::Relaxed) {
        return 0;
    }
    let pid: u64;
    unsafe {
        core::arch::asm!(
            "pushfq",
            "cli",
            "swapgs",
            "mov {out}, gs:[24]",
            "swapgs",
            "popfq",
            out = out(reg) pid,
            options(preserves_flags)
        );
    }
    pid
}

/// Programs `IA32_EFER.SCE`, `IA32_STAR`, `IA32_LSTAR`, `IA32_FMASK`, and `IA32_KERNEL_GS_BASE` on CPU `cpu_idx`.
fn program_syscall_msrs(cpu_idx: usize) {
    init_cpu_local(cpu_idx);
    unsafe {
        // 1. Enable `syscall` / `sysret` instructions in IA32_EFER.
        let efer = rdmsr(MSR_EFER);
        wrmsr(MSR_EFER, efer | EFER_SCE);

        // 2. Configure STAR (must set RPL=3 -> `0x0013` in bits 48..63 for real AMD64 CPUs!):
        //    - Bits 32..47 = 0x0008 (SYSCALL loads CS=0x08, SS=0x10)
        //    - Bits 48..63 = 0x0013 (SYSRETQ loads SS=0x0013+8=0x1B, CS=(0x0013+16)|3=0x23)
        let star: u64 = ((0x0013u64) << 48) | ((KERNEL_CODE_SELECTOR as u64) << 32);
        wrmsr(MSR_STAR, star);

        // 3. Point LSTAR at our assembly `syscall_entry` trampoline and set FMASK (incl. AC for SMAP).
        wrmsr(MSR_LSTAR, syscall_entry as *const () as u64);
        wrmsr(MSR_FMASK, SYSCALL_RFLAGS_MASK);
    }
}

/// Programs `SYSCALL`/`SYSRET` MSRs and per-CPU `CpuLocal` on the BSP.
pub fn init() {
    program_syscall_msrs(0);
}

/// Programs `SYSCALL`/`SYSRET` MSRs and per-CPU `CpuLocal` on Application Processor `cpu_idx`.
pub fn init_ap(cpu_idx: usize) {
    program_syscall_msrs(cpu_idx);
}

/// Updates the per-CPU kernel stack top loaded into `RSP` on the next Ring 3 `syscall`.
#[inline]
pub fn set_kernel_rsp_for_cpu(cpu_idx: usize, rsp0: u64) {
    if cpu_idx < MAX_CPUS {
        unsafe {
            CPU_LOCALS[cpu_idx].kernel_rsp = rsp0;
        }
    }
}

/// Updates the kernel stack top for the currently executing CPU core.
#[allow(dead_code)]
#[inline]
pub fn set_kernel_rsp(rsp0: u64) {
    set_kernel_rsp_for_cpu(crate::drivers::apic::current_cpu_index(), rsp0);
}

/// Updates the per-CPU active PID cache for fast lock-free `current_pid()` lookups across SMP cores.
#[inline]
pub fn set_current_pid_for_cpu(cpu_idx: usize, pid: u64) {
    if cpu_idx < MAX_CPUS {
        unsafe {
            CPU_LOCALS[cpu_idx].current_pid = pid;
        }
    }
}

/// Returns the active PID on the specified logical CPU core.
#[allow(dead_code)]
#[inline]
pub fn current_pid_for_cpu(cpu_idx: usize) -> u64 {
    if cpu_idx < MAX_CPUS {
        unsafe { core::ptr::read_volatile(&raw const CPU_LOCALS[cpu_idx].current_pid) }
    } else {
        0
    }
}

/// Arms a deferred `TASK_STACK_BUSY[slot]` unlock pointer to be zeroed by `isr_restore_from_rax`
/// immediately after switching `RSP` off the outgoing task's kernel stack.
#[inline]
pub fn set_unlock_flag_for_cpu(cpu_idx: usize, flag_ptr: u64) {
    if cpu_idx < MAX_CPUS {
        unsafe {
            core::ptr::write_volatile(&raw mut CPU_LOCALS[cpu_idx].unlock_flag_ptr, flag_ptr);
        }
    }
}

/// Returns the total number of `syscall` invocations handled since boot.
#[inline]
pub fn total_syscalls() -> u64 {
    SYSCALL_COUNT.load(Ordering::Relaxed)
}

/// RAII guard enabling hardware interrupts (`IF = 1`) for heavy blocking/compute syscalls
/// (VFS/disk I/O, image/video codecs, network, shell exec, process spawn) so timer IRQs,
/// mouse movement, and audio/UI ticks stay responsive, strictly restoring `IF = 0` (`cli`)
/// before returning to `syscall_entry` (`sysretq`).
pub(super) struct PreemptibleSyscallGuard;

impl PreemptibleSyscallGuard {
    #[inline(always)]
    pub(super) fn enter() -> Self {
        unsafe {
            core::arch::asm!("sti", options(nomem, nostack, preserves_flags));
        }
        Self
    }
}

impl Drop for PreemptibleSyscallGuard {
    #[inline(always)]
    fn drop(&mut self) {
        unsafe {
            core::arch::asm!("cli", options(nomem, nostack, preserves_flags));
        }
    }
}

/// High-level Rust `syscall` dispatcher invoked from `syscall_entry`.
#[no_mangle]
pub extern "sysv64" fn syscall_dispatch(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    SYSCALL_COUNT.fetch_add(1, Ordering::Relaxed);
    let f = unsafe { &mut *frame };

    let syscall_num = f.rax;
    let arg0 = f.rdi;

    // Control & task-switching syscalls never touch Ring 3 pointers -> keep SMAP strictly armed (AC=0).
    match syscall_num {
        SYS_YIELD => {
            f.rax = 0;
            return crate::task::schedule_yield(frame);
        }
        SYS_SLEEP_MS => {
            let ticks = ((arg0.saturating_add(9)) / 10).max(1);
            f.rax = 0;
            return crate::task::sleep_current_task(frame, ticks);
        }
        SYS_EXIT => {
            let exit_code = arg0 as i32;
            return crate::task::exit_current_task_from_frame(frame, exit_code);
        }
        SYS_GETPID => {
            f.rax = crate::task::current_pid();
            return frame;
        }
        SYS_UPTIME_MS => {
            f.rax = timer::ticks() * (1000 / timer::TIMER_HZ);
            return frame;
        }
        _ => {}
    }

    // Validated Ring 3 buffer syscalls: enable SMAP user-access window (`stac`) and auto-`clac` on drop.
    // Delegate to domain handlers: `fs` and `proc` execute with SMAP strictly armed (`AC=0`)
    // and use `user_mem` for tightly scoped user copies; `ui`, `media`, and `sys` scope SMAP internally.
    if fs::handle(f)
        || proc::handle(f)
        || ui::handle(f)
        || media::handle(f)
        || sys::handle(f)
    {
        return frame;
    }

    serial_println!(
        "[SYSCALL] Unknown syscall {} from PID={}",
        syscall_num,
        crate::task::current_pid()
    );
    f.rax = SYSCALL_ERR;
    frame
}
