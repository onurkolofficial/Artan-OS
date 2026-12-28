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

use alloc::format;
use alloc::string::String;
use core::arch::global_asm;
use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};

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
    SYS_WIN_SET_TITLE, SYS_DRV_OP, SYS_IMAGE_OP, SYS_NET_OP, SYS_WRITE, SYS_WRITE_FILE, SYS_YIELD,
};
use artan_shared::{
    audio_op, camera_op, capture_cmd, dialog_kind, dialog_op, drv_op, fs_op, image_op, loc_op,
    net_op, shell_op, video_op, win_flags, AudioOpDesc, CameraOpDesc, CaptureActionDesc,
    CaptureStatusDesc, DrvOpDesc, DrvPciDevice, FsOpDesc, ImageOpDesc, LocationFix, NetOpDesc,
    NotifyDesc, RawInputState, RtcDateTime, SharedGlyphMetrics, SharedThemeInfo, ShellOpDesc,
    ShellRegion, SysDialogDesc, SystemInfoSnapshot, VideoOpDesc, WinCreateDesc, WinEvent,
};

use crate::arch::gdt::{KERNEL_CODE_SELECTOR, MAX_CPUS};
use crate::arch::idt::InterruptFrame;
use crate::drivers::{rtc, timer};
use crate::fs::VfsNodeKind;
use crate::memory::vmm;
use crate::serial_println;

/// Single-slot animated image cache for fast O(1) GIF/WebP frame playback in `SYS_IMAGE_OP`.
static IMAGE_ANIM_CACHE: crate::sync::IrqSpinLock<Option<(String, crate::image::AnimatedImage)>> =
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
const MAX_SYS_WRITE_LEN: usize = 512;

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
static CAP_DENIALS: AtomicU64 = AtomicU64::new(0);

/// Returns total capability denials recorded since boot (displayed in `secinfo`).
pub fn capability_denials() -> u64 {
    CAP_DENIALS.load(Ordering::Relaxed)
}

/// Returns `true` if `path` points to kernel authentication or Vault secret metadata
/// that unprivileged Ring 3 tasks must never read directly.
fn is_sensitive_auth_path(path: &str) -> bool {
    let clean = path.trim().trim_start_matches('/').to_ascii_lowercase();
    clean == "data/system/users.cfg"
        || clean.starts_with("data/system/vault")
        || (clean.starts_with("artan/users/") && clean.ends_with("/.vault.meta"))
}

/// Checks whether the active Ring 3 task holds capability `required_flag`; checks runtime permission
/// overrides and queues an interactive Layer 5 security prompt on first undecided access.
fn require_cap(required_flag: u32, op_name: &str) -> bool {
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

/// Checks whether the active Ring 3 task is permitted to write/modify `vfs_path`.
fn require_write_path(vfs_path: &str, op_name: &str) -> bool {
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
        mov rsp, [rsp + 40]
        .byte 0x48, 0x0f, 0x07 // sysretq (64-bit return to Ring 3, restoring RFLAGS from r11)
"#
);

extern "C" {
    fn syscall_entry();
}

/// Initializes per-CPU `CpuLocal` and programs `IA32_KERNEL_GS_BASE` on logical CPU `cpu_idx`.
pub fn init_cpu_local(cpu_idx: usize) {
    let idx = cpu_idx.min(MAX_CPUS - 1);
    unsafe {
        CPU_LOCALS[idx].cpu_index = idx as u64;
        CPU_LOCALS[idx].unlock_flag_ptr = 0;
        let ptr = (&raw const CPU_LOCALS[idx]) as u64;
        wrmsr(MSR_KERNEL_GS_BASE, ptr);
    }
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

/// Returns the active PID on the currently executing CPU core.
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

/// High-level Rust `syscall` dispatcher invoked from `syscall_entry`.
#[no_mangle]
pub extern "sysv64" fn syscall_dispatch(frame: *mut InterruptFrame) -> *mut InterruptFrame {
    SYSCALL_COUNT.fetch_add(1, Ordering::Relaxed);
    let f = unsafe { &mut *frame };

    let syscall_num = f.rax;
    let arg0 = f.rdi;
    let arg1 = f.rsi;
    let arg2 = f.rdx;
    let arg3 = f.r10;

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
    let _uac = crate::arch::UserAccessGuard::new();

    match syscall_num {
        SYS_WRITE => {
            let len = (arg1 as usize).min(MAX_SYS_WRITE_LEN);
            if !vmm::is_user_range_accessible(arg0, len, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, len) };
            if let Ok(text) = core::str::from_utf8(bytes) {
                let pid = crate::task::current_pid();
                serial_println!("[SYSCALL write pid={}] {}", pid, text.trim_end_matches('\n'));
                crate::task::enqueue_console_output(text);
                f.rax = len as u64;
            } else {
                f.rax = SYSCALL_ERR;
            }
            frame
        }
        SYS_READ_FILE => {
            let path_len = (arg1 as usize).min(256);
            let out_cap = (arg3 as usize).min(32 * 1024 * 1024);
            if !vmm::is_user_range_accessible(arg0, path_len, false)
                || !vmm::is_user_range_accessible(arg2, out_cap, true)
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let path_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, path_len) };
            let path_str = match core::str::from_utf8(path_bytes) {
                Ok(s) => s,
                Err(_) => {
                    f.rax = SYSCALL_ERR;
                    return frame;
                }
            };
            if is_sensitive_auth_path(path_str) && !crate::security::can_write_system() {
                CAP_DENIALS.fetch_add(1, Ordering::Relaxed);
                f.rax = SYSCALL_ERR;
                return frame;
            }
            match crate::fs::read_file(path_str) {
                Ok(data) => {
                    let copy_len = data.len().min(out_cap);
                    unsafe {
                        core::ptr::copy_nonoverlapping(data.as_ptr(), arg2 as *mut u8, copy_len);
                    }
                    f.rax = copy_len as u64;
                }
                Err(_) => f.rax = SYSCALL_ERR,
            }
            frame
        }
        SYS_WRITE_FILE => {
            let path_len = (arg1 as usize).min(256);
            let data_len = (arg3 as usize).min(32 * 1024 * 1024);
            if !vmm::is_user_range_accessible(arg0, path_len, false)
                || !vmm::is_user_range_accessible(arg2, data_len, false)
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let path_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, path_len) };
            let data_bytes = unsafe { core::slice::from_raw_parts(arg2 as *const u8, data_len) };
            match core::str::from_utf8(path_bytes) {
                Ok(path_str) => {
                    if !require_write_path(path_str, "SYS_WRITE_FILE") {
                        f.rax = SYSCALL_ERR;
                    } else {
                        match crate::fs::write_file(path_str, data_bytes) {
                            Ok(()) => f.rax = data_len as u64,
                            Err(_) => f.rax = SYSCALL_ERR,
                        }
                    }
                }
                Err(_) => f.rax = SYSCALL_ERR,
            }
            frame
        }
        SYS_LIST_DIR => {
            let path_len = (arg1 as usize).min(256);
            let out_cap = (arg3 as usize).min(16 * 1024);
            if !vmm::is_user_range_accessible(arg0, path_len, false)
                || !vmm::is_user_range_accessible(arg2, out_cap, true)
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let path_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, path_len) };
            let path_str = match core::str::from_utf8(path_bytes) {
                Ok(s) => s,
                Err(_) => {
                    f.rax = SYSCALL_ERR;
                    return frame;
                }
            };
            match crate::fs::list_dir(path_str) {
                Ok(entries) => {
                    let mut listing = String::new();
                    for ent in &entries {
                        match ent.kind {
                            VfsNodeKind::Directory => {
                                listing.push_str(&format!("  [DIR]  {}/\n", ent.name));
                            }
                            VfsNodeKind::Symlink => {
                                listing.push_str(&format!(
                                    "  [LINK] {:<20} ({} B)\n",
                                    ent.name, ent.size
                                ));
                            }
                            VfsNodeKind::File => {
                                listing.push_str(&format!(
                                    "  [FILE] {:<20} ({} B)\n",
                                    ent.name, ent.size
                                ));
                            }
                        }
                    }
                    let bytes = listing.as_bytes();
                    let copy_len = bytes.len().min(out_cap);
                    unsafe {
                        core::ptr::copy_nonoverlapping(bytes.as_ptr(), arg2 as *mut u8, copy_len);
                    }
                    f.rax = copy_len as u64;
                }
                Err(_) => f.rax = SYSCALL_ERR,
            }
            frame
        }
        SYS_MKDIR => {
            let path_len = (arg1 as usize).min(256);
            if !vmm::is_user_range_accessible(arg0, path_len, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let path_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, path_len) };
            match core::str::from_utf8(path_bytes) {
                Ok(path_str) => {
                    if !require_write_path(path_str, "SYS_MKDIR") {
                        f.rax = SYSCALL_ERR;
                    } else {
                        match crate::fs::create_dir(path_str) {
                            Ok(()) => f.rax = 0,
                            Err(_) => f.rax = SYSCALL_ERR,
                        }
                    }
                }
                Err(_) => f.rax = SYSCALL_ERR,
            }
            frame
        }
        SYS_REMOVE => {
            let path_len = (arg1 as usize).min(256);
            if !vmm::is_user_range_accessible(arg0, path_len, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let path_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, path_len) };
            match core::str::from_utf8(path_bytes) {
                Ok(path_str) => {
                    if !require_write_path(path_str, "SYS_REMOVE") {
                        f.rax = SYSCALL_ERR;
                    } else {
                        match crate::fs::remove(path_str) {
                            Ok(()) => f.rax = 0,
                            Err(_) => f.rax = SYSCALL_ERR,
                        }
                    }
                }
                Err(_) => f.rax = SYSCALL_ERR,
            }
            frame
        }
        SYS_SYNC => {
            f.rax = if crate::fs::sync().is_ok() { 0 } else { SYSCALL_ERR };
            frame
        }
        SYS_GET_DATETIME => {
            let need = size_of::<RtcDateTime>();
            if !vmm::is_user_range_accessible(arg0, need, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let now = rtc::now_local();
            unsafe {
                core::ptr::write_unaligned(arg0 as *mut RtcDateTime, now);
            }
            f.rax = 0;
            frame
        }
        SYS_REPORT_CRASH => {
            let len = (arg1 as usize).min(512);
            if len > 0 && !vmm::is_user_range_accessible(arg0, len, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let msg = if len == 0 {
                "Application panicked"
            } else {
                let bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, len) };
                core::str::from_utf8(bytes).unwrap_or("Application panicked (invalid UTF-8)")
            };
            let (pid, app_name, exec_path, cmdline_args) = crate::task::current_task_meta();
            crate::task::enqueue_console_output(&format!(
                "[CRASH] '{}' (PID={}) reported panic: {}\n",
                app_name, pid, msg
            ));
            crate::crash::record_user_panic(pid, app_name, exec_path, cmdline_args, msg);
            f.rax = 0;
            frame
        }
        SYS_BRK => {
            f.rax = match crate::task::current_task_brk(arg0) {
                Ok(brk) => brk,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_SHM_CREATE => {
            let pid = crate::task::current_pid();
            f.rax = match crate::memory::shm::create(pid, arg0 as usize) {
                Ok(id) => id,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_SHM_MAP => {
            f.rax = match crate::task::current_task_map_shm(arg0) {
                Ok(vaddr) => vaddr,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_SHM_UNMAP => {
            f.rax = match crate::task::current_task_unmap_shm(arg0) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_WIN_CREATE => {
            let need = size_of::<WinCreateDesc>();
            if !vmm::is_user_range_accessible(arg0, need, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let desc = unsafe { core::ptr::read_unaligned(arg0 as *const WinCreateDesc) };
            let title_len = (desc.title_len as usize).min(128);
            let app_id_len = (desc.app_id_len as usize).min(128);
            if (title_len > 0 && !vmm::is_user_range_accessible(desc.title_ptr, title_len, false))
                || (app_id_len > 0
                    && !vmm::is_user_range_accessible(desc.app_id_ptr, app_id_len, false))
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let title = if title_len > 0 {
                let b = unsafe { core::slice::from_raw_parts(desc.title_ptr as *const u8, title_len) };
                String::from(core::str::from_utf8(b).unwrap_or("Artan App"))
            } else {
                String::from("Artan App")
            };
            let app_id = if app_id_len > 0 {
                let b = unsafe { core::slice::from_raw_parts(desc.app_id_ptr as *const u8, app_id_len) };
                String::from(core::str::from_utf8(b).unwrap_or("artan.app"))
            } else {
                String::from("artan.app")
            };
            let is_layer = (desc.flags
                & (win_flags::LAYER_BACKGROUND | win_flags::LAYER_PANEL | win_flags::LAYER_OVERLAY))
                != 0;
            if is_layer
                && !require_cap(
                    crate::security::AppCapabilities::SYSTEM_SHELL,
                    "SYS_WIN_CREATE(LAYER)",
                )
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let pid = crate::task::current_pid();
            f.rax = match crate::ui::ipc::create_window(
                pid,
                title,
                app_id,
                desc.width,
                desc.height,
                desc.min_width,
                desc.min_height,
                desc.shm_id,
                desc.flags,
            ) {
                Ok(handle) => handle,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_WIN_PRESENT => {
            let pid = crate::task::current_pid();
            f.rax = match crate::ui::ipc::present_window(pid, arg0, arg1, arg2 as u32, arg3 as u32) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_WIN_POLL_EVENT => {
            let need = size_of::<WinEvent>();
            if !vmm::is_user_range_accessible(arg1, need, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let pid = crate::task::current_pid();
            match crate::ui::ipc::poll_event(pid, arg0) {
                Ok(Some(ev)) => {
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut WinEvent, ev);
                    }
                    f.rax = 1;
                }
                Ok(None) => {
                    f.rax = 0;
                }
                Err(_) => {
                    f.rax = SYSCALL_ERR;
                }
            }
            frame
        }
        SYS_WIN_SET_TITLE => {
            let len = (arg2 as usize).min(128);
            if len > 0 && !vmm::is_user_range_accessible(arg1, len, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let title = if len > 0 {
                let b = unsafe { core::slice::from_raw_parts(arg1 as *const u8, len) };
                String::from(core::str::from_utf8(b).unwrap_or("Artan App"))
            } else {
                String::from("Artan App")
            };
            let pid = crate::task::current_pid();
            f.rax = match crate::ui::ipc::set_title(pid, arg0, title) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_WIN_CLOSE => {
            let pid = crate::task::current_pid();
            f.rax = match crate::ui::ipc::close_from_client(pid, arg0) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_GET_THEME => {
            let need = size_of::<SharedThemeInfo>();
            if !vmm::is_user_range_accessible(arg0, need, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let info = crate::ui::ipc::current_shared_theme();
            unsafe {
                core::ptr::write_unaligned(arg0 as *mut SharedThemeInfo, info);
            }
            f.rax = 0;
            frame
        }
        SYS_GET_SYSINFO => {
            let need = size_of::<SystemInfoSnapshot>();
            if !vmm::is_user_range_accessible(arg0, need, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let pmm_st = crate::memory::pmm::stats();
            let heap_st = crate::memory::heap::stats();
            let sched_st = crate::task::stats();
            let snap = SystemInfoSnapshot {
                total_ram_kib: (pmm_st.usable_frames as u64) * 4,
                used_ram_kib: (pmm_st.used_frames as u64) * 4,
                heap_total_kib: (heap_st.total_bytes as u64) / 1024,
                heap_used_kib: (heap_st.used_bytes as u64) / 1024,
                heap_allocs: heap_st.active_allocations as u64,
                uptime_ms: timer::ticks() * (1000 / timer::TIMER_HZ),
                context_switches: sched_st.context_switches,
                syscall_count: total_syscalls(),
                active_tasks: sched_st.active_tasks as u32,
                cpu_cores: crate::drivers::cpu::info().logical_cores.max(1) as u32,
                disk_writes: crate::drivers::ahci::io_stats().sectors_written,
                app_crashes: crate::crash::total_app_crashes(),
            };
            unsafe {
                core::ptr::write_unaligned(arg0 as *mut SystemInfoSnapshot, snap);
            }
            f.rax = 0;
            frame
        }
        SYS_LIST_TASKS => {
            let cap = (arg1 as usize).min(16 * 1024);
            if !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut out = String::new();
            for t in crate::task::snapshot_tasks() {
                let st = match t.state {
                    crate::task::TaskState::Running => "Running",
                    crate::task::TaskState::Ready => "Ready",
                    crate::task::TaskState::Sleeping { .. } => "Sleeping",
                    crate::task::TaskState::Exited(_) => "Exited",
                };
                let kind = if t.ring == 0 {
                    "SYS"
                } else if t.is_service {
                    "SVC"
                } else {
                    "APP"
                };
                out.push_str(&format!(
                    "{}|R{}|{}|{}|{}|{}|{}\n",
                    t.pid, t.ring, t.cpu_ticks, st, t.name, kind, t.mem_kib
                ));
            }
            let b = out.as_bytes();
            let n = b.len().min(cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
            }
            f.rax = n as u64;
            frame
        }
        SYS_KILL_TASK => {
            if !require_cap(crate::security::AppCapabilities::PROCESS_CTRL, "SYS_KILL_TASK") {
                f.rax = SYSCALL_ERR;
            } else {
                f.rax = match crate::task::kill_pid_checked(arg0) {
                    crate::task::KillOutcome::Killed => 0,
                    crate::task::KillOutcome::ProtectedService { .. } => SYSCALL_ERR_PROTECTED,
                    crate::task::KillOutcome::NotFound => SYSCALL_ERR,
                };
            }
            frame
        }
        SYS_QUERY_HW => {
            let cap = (arg2 as usize).min(16 * 1024);
            if !vmm::is_user_range_accessible(arg1, cap, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut out = String::new();
            match arg0 {
                0 => {
                    // Tab 0: CPU, SMP/APIC & Power
                    let c = crate::drivers::cpu::info();
                    let s = crate::drivers::apic::snapshot();
                    let bat = crate::drivers::battery::snapshot();
                    out.push_str(&format!("CPU Vendor: {}\n", c.vendor));
                    out.push_str(&format!("CPU Brand: {}\n", c.brand));
                    out.push_str(&format!(
                        "SMP Cores: {}/{} Online | IRQ: {} | HPET: {} ({} MHz)\n",
                        s.online_cores,
                        s.total_cores,
                        if s.apic_active { "LAPIC+IOAPIC" } else { "8259A PIC" },
                        if s.hpet_active { "Active" } else { "Fallback" },
                        s.hpet_freq_mhz
                    ));
                    out.push_str(&format!(
                        "Features: APIC={} x2APIC={} AVX={} SSE2={}\n",
                        c.has_apic, c.has_x2apic, c.has_avx, c.has_sse2
                    ));
                    out.push_str(&format!(
                        "Battery: {}% ({}) | Profile: {}\n",
                        bat.percent,
                        if bat.ac_online { "AC Plugged" } else { "Discharging" },
                        bat.profile.label()
                    ));
                }
                1 => {
                    // Tab 1: Net, Bluetooth & Audio
                    let n = crate::drivers::net::snapshot();
                    let bt = crate::drivers::bluetooth::snapshot();
                    out.push_str(&format!(
                        "Ethernet: {} | Link={} | IP={}.{}.{}.{}\n",
                        if n.hardware_present { n.adapter_name.as_str() } else { "None" },
                        if n.link_up { "UP" } else { "DOWN" },
                        n.ip[0], n.ip[1], n.ip[2], n.ip[3]
                    ));
                    out.push_str(&format!(
                        "MAC: {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} | Wi-Fi: {}\n",
                        n.mac[0], n.mac[1], n.mac[2], n.mac[3], n.mac[4], n.mac[5],
                        if n.wifi_enabled { "ON" } else { "OFF" }
                    ));
                    out.push_str(&format!(
                        "Bluetooth HCI: {} | Discoverable={}\n",
                        if bt.powered { "ON" } else { "OFF" },
                        if bt.discoverable { "Yes" } else { "No" }
                    ));
                    let aud = crate::drivers::audio::snapshot();
                    out.push_str(&format!(
                        "Audio: {} | {} | Volume={}% | Muted={}\n",
                        aud.controller_name,
                        aud.backend.label(),
                        aud.volume,
                        if aud.muted { "Yes" } else { "No" }
                    ));
                    out.push_str(&format!(
                        "Audio Output: {} (Mode={}) | Headphones Jack={} | DAC=0x{:02X} HP=0x{:02X}\n",
                        if aud.active_output_is_hp { "Headphones" } else { "Speakers" },
                        aud.output_mode.as_str(),
                        if aud.hp_plugged { "Plugged" } else { "Unplugged" },
                        aud.dac_nid,
                        aud.hp_pin_nid
                    ));
                    out.push_str(&format!(
                        "Microphone: {} | Vol={}% | Muted={} | DMA={} | ADC=0x{:02X} MIC=0x{:02X}\n",
                        if aud.mic_present { "Detected" } else { "Not Present" },
                        aud.mic_volume,
                        if aud.mic_muted { "Yes" } else { "No" },
                        if aud.mic_dma_ready { "Ready" } else { "Software" },
                        aud.adc_nid,
                        aud.mic_pin_nid
                    ));
                }
                2 => {
                    // Tab 2: Display & GPU
                    let cam = crate::drivers::camera::snapshot();
                    out.push_str(&format!(
                        "Camera: {} | {}x{} @ {}FPS | Ready={} | Streaming={}\n",
                        cam.device_name,
                        cam.width,
                        cam.height,
                        cam.fps,
                        if cam.driver_ready { "Yes" } else { "No" },
                        if cam.streaming { "Yes" } else { "No" }
                    ));
                    let d = crate::drivers::display::snapshot();
                    out.push_str(&format!(
                        "Display: {}x{} @ {}Hz ({}) | Brightness={}% | NightLight={}\n",
                        d.width,
                        d.height,
                        d.refresh_hz,
                        d.modeset_backend,
                        d.brightness,
                        if d.night_light { "ON" } else { "OFF" }
                    ));
                    let gpus = crate::drivers::gpu::adapters();
                    if gpus.is_empty() {
                        out.push_str("GPU: UEFI GOP Framebuffer (Active)\n");
                    } else {
                        for g in gpus {
                            out.push_str(&format!(
                                "GPU: {} ({}) [{:04x}:{:04x}]\n",
                                g.name, g.pci_addr, g.vendor_id, g.device_id
                            ));
                        }
                    }
                    let hids = crate::drivers::usb_xhci::hid_devices();
                    if hids.is_empty() {
                        out.push_str(&format!(
                            "Input: PS/2 Keyboard ({}) + IntelliMouse Wheel\n",
                            crate::drivers::keyboard::layout().display_name()
                        ));
                    } else {
                        out.push_str(&format!(
                            "Input: PS/2 + {} USB HID device(s) ({})\n",
                            hids.len(),
                            crate::drivers::keyboard::layout().display_name()
                        ));
                        for h in &hids {
                            out.push_str(&format!(
                                "  - {} [{:04x}:{:04x}] ({}, port {})\n",
                                h.kind.label(),
                                h.vendor_id,
                                h.product_id,
                                h.speed_str,
                                h.port
                            ));
                        }
                    }
                }
                _ => {
                    // Tab 3: Storage, USB & PCI Bus Inventory
                    for st in crate::drivers::storage::devices() {
                        out.push_str(&format!(
                            "[{}] {} ({} MiB, {}) @{}\n",
                            st.kind, st.name, st.capacity_mib, st.partition_scheme, st.pci_addr
                        ));
                    }
                    for u in crate::drivers::usb_xhci::controllers() {
                        out.push_str(&format!(
                            "[USB] {} ({}) v{}.{:02x} {} ports ({} active) @{}\n",
                            u.kind, u.vendor, u.hci_version.0, u.hci_version.1, u.max_ports, u.connected_ports, u.pci_addr
                        ));
                    }
                    for h in crate::drivers::usb_xhci::hid_devices() {
                        out.push_str(&format!(
                            "  [USB-HID] {} {:04x}:{:04x} port={} ({} pkts)\n",
                            h.kind.label(),
                            h.vendor_id,
                            h.product_id,
                            h.port,
                            h.packets
                        ));
                    }
                    let drv_inv = crate::drivers::artdrv::format_driver_inventory();
                    if !drv_inv.is_empty() {
                        out.push_str(&drv_inv);
                    }
                    for dev in crate::drivers::pci::enumerate_all() {
                        out.push_str(&format!(
                            "{:02x}:{:02x}.{} {:04x}:{:04x} {} - {}\n",
                            dev.bus,
                            dev.device,
                            dev.function,
                            dev.vendor_id,
                            dev.device_id,
                            dev.vendor_name(),
                            dev.class_name()
                        ));
                    }
                }
            }
            let b = out.as_bytes();
            let n = b.len().min(cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg1 as *mut u8, n);
            }
            f.rax = n as u64;
            frame
        }
        SYS_SPAWN_APP => {
            if !require_cap(crate::security::AppCapabilities::PROCESS_CTRL, "SYS_SPAWN_APP") {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let path_len = (arg1 as usize).min(256);
            let args_len = (arg3 as usize).min(256);
            if !vmm::is_user_range_accessible(arg0, path_len, false)
                || (args_len > 0 && !vmm::is_user_range_accessible(arg2, args_len, false))
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let p_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, path_len) };
            let a_bytes = if args_len > 0 {
                unsafe { core::slice::from_raw_parts(arg2 as *const u8, args_len) }
            } else {
                &[]
            };
            let Ok(path_str) = core::str::from_utf8(p_bytes) else {
                f.rax = SYSCALL_ERR;
                return frame;
            };
            let args_str = core::str::from_utf8(a_bytes).unwrap_or("");
            let res = if crate::task::artapp::is_artapp_path(path_str) {
                crate::task::artapp::spawn_artapp_from_vfs(path_str, args_str)
            } else {
                crate::task::elf_loader::spawn_elf_from_vfs(path_str, args_str)
            };
            f.rax = match res {
                Ok((pid, _)) => pid,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_SYS_CONFIG => {
            let cap = (arg1 as usize).min(4096);
            if !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let fx = crate::ui::effects::config();
            let theme = crate::ui::pending_theme_mode_override()
                .unwrap_or_else(crate::ui::theme::current_theme_mode);
            let pmode = crate::ui::pending_panel_mode_override()
                .unwrap_or_else(crate::ui::panel::current_mode);
            let pfloat = crate::ui::pending_panel_floating_override()
                .unwrap_or_else(crate::ui::panel::is_floating);
            let dmode = crate::ui::pending_dock_mode_override()
                .unwrap_or_else(crate::ui::panel::current_dock_mode);
            let dwidth = crate::ui::pending_dock_width_override()
                .unwrap_or_else(crate::ui::panel::current_dock_width);
            let dalign = crate::ui::pending_dock_align_override()
                .unwrap_or_else(crate::ui::panel::current_dock_align);
            let user = crate::security::active_user();
            let pwr = crate::drivers::battery::snapshot();
            let net_snap = crate::drivers::net::snapshot();
            let bt_snap = crate::drivers::bluetooth::snapshot();
            let disp_snap = crate::drivers::display::snapshot();
            let disp_scale = crate::ui::pending_display_scale_override().unwrap_or(disp_snap.scale_pct);
            let accent = match crate::ui::pending_accent_override() {
                Some(Some(rgb)) => rgb & 0x00FF_FFFF,
                Some(None) => crate::ui::theme::ArtanTheme::for_mode(theme).accent.0 & 0x00FF_FFFF,
                None => crate::ui::ipc::current_shared_theme().accent & 0x00FF_FFFF,
            };
            let wp_cur = crate::ui::pending_wallpaper_override()
                .unwrap_or_else(|| crate::ui::theme::DesktopConfig::load().wallpaper_path)
                .unwrap_or_else(|| String::from("procedural"));
            let desk_icon_sz = {
                let p = format!("{}/Data/desktop_icon_size.cfg", user.home_dir);
                crate::fs::read_file(&p)
                    .ok()
                    .and_then(|b| core::str::from_utf8(&b).ok().map(|s| String::from(s.trim())))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| String::from("medium"))
            };
            let (mut qs_fs, mut qs_cols) = crate::ui::shell_svc::quick_settings_config();
            if let Some((ov_fs, ov_cols)) = crate::ui::pending_quick_config_override() {
                if let Some(fs) = ov_fs {
                    qs_fs = fs;
                }
                if let Some(cols) = ov_cols {
                    qs_cols = cols;
                }
            }
            let pending_lnch = crate::ui::pending_launcher_override();
            let lnch_mode = pending_lnch
                .and_then(|u| u.display)
                .unwrap_or_else(crate::ui::start_menu::current_display_mode);
            let lnch_view = pending_lnch
                .and_then(|u| u.view)
                .unwrap_or_else(crate::ui::start_menu::current_view_mode);
            let aud_snap = crate::drivers::audio::snapshot();
            let loc_snap = crate::drivers::location::snapshot();
            let (_, caller_app_id, _) = crate::task::current_task_security();
            let loc_allowed = caller_app_id.is_empty()
                || caller_app_id == "artan.settings"
                || caller_app_id == "artan.shell"
                || caller_app_id == "artan.desktop"
                || crate::drivers::location::is_app_allowed(&caller_app_id);
            let loc_preset = if loc_allowed { loc_snap.preset.as_str() } else { "" };
            let loc_lat = if loc_allowed {
                crate::drivers::location::format_coord(loc_snap.lat_e6, 'N', 'S')
            } else {
                String::from("--")
            };
            let loc_lon = if loc_allowed {
                crate::drivers::location::format_coord(loc_snap.lon_e6, 'E', 'W')
            } else {
                String::from("--")
            };
            let loc_alt = if loc_allowed {
                crate::drivers::location::format_altitude(loc_snap.alt_dm)
            } else {
                String::from("--")
            };
            let loc_acc = if loc_allowed { loc_snap.accuracy_m } else { 0 };
            let loc_sats = if loc_allowed { loc_snap.satellites } else { 0 };
            let loc_fix = if loc_allowed { loc_snap.has_fix } else { false };
            let loc_last = if loc_allowed { loc_snap.last_access_app.as_str() } else { "" };
            let out = format!(
                "theme={}\naccent=#{:06X}\nwallpaper={}\npanel={}\nfloating={}\ndock={}\ndock_width={}\ndock_align={}\nqs_fullscreen={}\nqs_columns={}\npanel_show_kbd={}\npanel_show_battery_pct={}\nairplane={}\nhotspot={}\nhotspot_ssid={}\nhotspot_password={}\nhotspot_band={}\nhotspot_security={}\nhotspot_share_from={}\nhotspot_max_clients={}\nlocation_enabled={}\nlocation_mode={}\nlocation_preset={}\nlocation_lat={}\nlocation_lon={}\nlocation_alt={}\nlocation_acc={}\nlocation_sats={}\nlocation_fix={}\nlocation_provider={}\nlocation_last_app={}\nblur={}\nalpha={}\npanel_blur={}\npanel_alpha={}\nwindow_blur={}\nwindow_alpha={}\nlauncher_blur={}\nlauncher_alpha={}\nshadow={}\nradius={}\nanim={}\npower_profile={}\npower_saver={}\nbattery_pct={}\nbattery_ac={}\nlang={}\nlang_name={}\nkbd={}\nfont={}\nfont_id={}\nfont_size={}\nuser={}\ndisplay_name={}\nrole={}\nadmin_active={}\nboot_login={}\nsession={}\nuac_mode={}\nperm_count={}\nvolume={}\naudio_muted={}\naudio_output={}\naudio_hp_plugged={}\naudio_active_hp={}\nmic_present={}\nmic_muted={}\nmic_vol={}\nmic_recording={}\nbrightness={}\nnight_light={}\ndisplay_scale={}\ndnd={}\nwifi={}\nwifi_ssid={}\nwifi_autoconnect={}\nwifi_rand_mac={}\nwifi_band={}\neth_metered={}\neth_auto_dhcp={}\nnet_dns={}\nvpn={}\nvpn_profile={}\nvpn_protocol={}\nvpn_killswitch={}\nvpn_autoconnect={}\nvpn_dns_protect={}\nbt={}\nbt_disc={}\nbt_autoconnect={}\nbt_profile={}\nmouse_speed={}\nmouse_left={}\nmouse_natural={}\ntz_mins={}\ndate_fmt={}\ntime_fmt={}\nclock_show_seconds={}\ndesktop_icon_size={}\nipv6_enabled={}\nipv6_slaac={}\nipv6_link_local={}\nipv6_global={}\nipv6_gateway={}\nipv6_dns={}\nipv6_ndp_count={}\ntls_strict_verify={}\nroot_ca_count={}\nlauncher_mode={}\nlauncher_view={}\ncwd={}\n",
                theme.as_cfg_str(),
                accent,
                wp_cur,
                pmode.as_cfg_str(),
                pfloat,
                dmode.as_cfg_str(),
                dwidth.as_cfg_str(),
                dalign.as_cfg_str(),
                qs_fs,
                qs_cols,
                crate::ui::panel_show_kbd(),
                crate::ui::panel_show_battery_pct(),
                crate::drivers::net::airplane_mode(),
                crate::drivers::net::hotspot_enabled(),
                net_snap.hotspot_ssid,
                net_snap.hotspot_password,
                net_snap.hotspot_band,
                net_snap.hotspot_security,
                net_snap.hotspot_share_from,
                net_snap.hotspot_max_clients,
                loc_snap.enabled,
                loc_snap.mode.slug(),
                loc_preset,
                loc_lat,
                loc_lon,
                loc_alt,
                loc_acc,
                loc_sats,
                loc_fix,
                loc_snap.provider_name,
                loc_last,
                fx.window_blur,
                fx.window_alpha,
                fx.panel_blur,
                fx.panel_alpha,
                fx.window_blur,
                fx.window_alpha,
                fx.launcher_blur,
                fx.launcher_alpha,
                fx.shadow_spread,
                fx.corner_radius,
                crate::ui::animation::is_enabled(),
                pwr.profile.slug(),
                pwr.profile == crate::drivers::battery::PowerProfile::PowerSaver,
                pwr.percent,
                pwr.ac_online,
                crate::i18n::active_code(),
                crate::i18n::active_name(),
                crate::drivers::keyboard::layout().display_name(),
                crate::font::active_font_name(),
                crate::font::active_font_id(),
                crate::font::active_font_size().slug(),
                user.username,
                user.display_name,
                user.role.label(),
                crate::security::is_admin_active(),
                crate::security::require_login_on_boot(),
                crate::security::session_state().as_str(),
                crate::security::admin_auth_mode().as_str(),
                crate::security::runtime_permissions_count(),
                aud_snap.volume,
                aud_snap.muted,
                aud_snap.output_mode.as_str(),
                aud_snap.hp_plugged,
                aud_snap.active_output_is_hp,
                aud_snap.mic_present,
                aud_snap.mic_muted,
                aud_snap.mic_volume,
                aud_snap.mic_recording,
                disp_snap.brightness,
                disp_snap.night_light,
                disp_scale,
                crate::ui::notifications::is_dnd(),
                net_snap.wifi_enabled,
                net_snap.wifi_ssid,
                net_snap.wifi_autoconnect,
                net_snap.wifi_rand_mac,
                net_snap.wifi_band,
                net_snap.eth_metered,
                net_snap.eth_auto_dhcp,
                crate::drivers::net::fmt_ip(net_snap.dns),
                net_snap.vpn_enabled,
                net_snap.vpn_profile,
                net_snap.vpn_protocol,
                net_snap.vpn_killswitch,
                net_snap.vpn_autoconnect,
                net_snap.vpn_dns_protect,
                bt_snap.powered,
                bt_snap.discoverable,
                bt_snap.auto_reconnect,
                bt_snap.audio_profile,
                crate::drivers::mouse::sensitivity_percent(),
                crate::drivers::mouse::left_handed(),
                crate::drivers::mouse::natural_scroll(),
                rtc::timezone_offset_mins(),
                rtc::date_format().slug(),
                rtc::time_format().slug(),
                rtc::show_seconds(),
                desk_icon_sz,
                net_snap.ipv6.enabled,
                net_snap.ipv6.slaac_enabled,
                crate::drivers::net::ipv6::fmt_ipv6(net_snap.ipv6.link_local),
                net_snap
                    .ipv6
                    .global_ip
                    .map(crate::drivers::net::ipv6::fmt_ipv6)
                    .unwrap_or_default(),
                net_snap
                    .ipv6
                    .gateway
                    .map(crate::drivers::net::ipv6::fmt_ipv6)
                    .unwrap_or_default(),
                net_snap
                    .ipv6
                    .dns
                    .map(crate::drivers::net::ipv6::fmt_ipv6)
                    .unwrap_or_default(),
                net_snap.ipv6.ndp_count,
                net_snap.tls_strict_verify,
                net_snap.root_ca_count,
                lnch_mode.as_cfg_str(),
                lnch_view.as_cfg_str(),
                crate::shell::current_dir(),
            );
            let b = out.as_bytes();
            let n = b.len().min(cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
            }
            f.rax = n as u64;
            frame
        }
        SYS_EXEC_SHELL => {
            if !require_cap(crate::security::AppCapabilities::SHELL_EXEC, "SYS_EXEC_SHELL") {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let _busy = crate::ui::BusyGuard::enter();
            let cmd_len = (arg1 as usize).min(4096);
            let out_cap = (arg3 as usize).min(16 * 1024);
            if !vmm::is_user_range_accessible(arg0, cmd_len, false)
                || !vmm::is_user_range_accessible(arg2, out_cap, true)
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let cmd_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, cmd_len) };
            let Ok(cmd_str) = core::str::from_utf8(cmd_bytes) else {
                f.rax = SYSCALL_ERR;
                return frame;
            };
            struct BufSink {
                buf: String,
                cleared: bool,
            }
            impl crate::shell::ShellSink for BufSink {
                fn set_color(&mut self, _fg: crate::framebuffer::RgbColor) {}
                fn write_text(&mut self, s: &str) {
                    if self.buf.len() + s.len() <= 16 * 1024 {
                        self.buf.push_str(s);
                    }
                }
                fn clear(&mut self) {
                    self.buf.clear();
                    self.cleared = true;
                }
            }
            let mut sink = BufSink {
                buf: String::new(),
                cleared: false,
            };
            let _ = crate::shell::execute_command_gui(cmd_str, &mut sink);
            if sink.cleared && sink.buf.is_empty() {
                sink.buf.push('\x0c'); // Form-feed marker signaling clear to Ring 3 Terminal!
            }
            let b = sink.buf.as_bytes();
            let n = b.len().min(out_cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg2 as *mut u8, n);
            }
            f.rax = n as u64;
            frame
        }
        SYS_POLL_CONSOLE => {
            let cap = (arg1 as usize).min(4096);
            if !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            if let Some(msg) = crate::task::take_console_output() {
                let b = msg.as_bytes();
                let n = b.len().min(cap);
                unsafe {
                    core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
                }
                f.rax = n as u64;
            } else {
                f.rax = 0;
            }
            frame
        }
        SYS_GET_GLYPH => {
            let Some(ch) = char::from_u32(arg0 as u32) else {
                f.rax = SYSCALL_ERR;
                return frame;
            };
            let px_h = (arg1 as i32).clamp(8, 48);
            let metrics_sz = size_of::<SharedGlyphMetrics>();
            const MAX_ALPHA_BUF: usize = 4096;
            if !vmm::is_user_range_accessible(arg2, metrics_sz, true)
                || (arg3 != 0 && !vmm::is_user_range_accessible(arg3, MAX_ALPHA_BUF, true))
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }

            let ttf_written = crate::font::with_ttf_glyph(ch, px_h, |g| {
                let total = (g.width.max(0) as usize).saturating_mul(g.height.max(0) as usize);
                if total <= MAX_ALPHA_BUF && total <= g.alpha.len() {
                    let m = SharedGlyphMetrics {
                        width: g.width,
                        height: g.height,
                        x_off: g.x_off,
                        y_off: g.y_off,
                        advance: g.advance,
                        is_ttf: 1,
                    };
                    unsafe {
                        core::ptr::write_unaligned(arg2 as *mut SharedGlyphMetrics, m);
                        if arg3 != 0 && total > 0 {
                            core::ptr::copy_nonoverlapping(g.alpha.as_ptr(), arg3 as *mut u8, total);
                        }
                    }
                    true
                } else {
                    false
                }
            });

            if ttf_written != Some(true) {
                // Fallback to built-in 8x16 crisp bitmap profile scaled cleanly to `px_h`.
                let scale = (px_h / 16).max(1).min(3);
                let gw = 8 * scale;
                let gh = 16 * scale;
                let glyph = crate::font::glyph_16_for(ch);
                let m = SharedGlyphMetrics {
                    width: gw,
                    height: gh,
                    x_off: 0,
                    y_off: 0,
                    advance: 9 * scale,
                    is_ttf: 0,
                };
                unsafe {
                    core::ptr::write_unaligned(arg2 as *mut SharedGlyphMetrics, m);
                    if arg3 != 0 {
                        let out = core::slice::from_raw_parts_mut(arg3 as *mut u8, (gw * gh) as usize);
                        out.fill(0);
                        for (row, &bits) in glyph.iter().enumerate() {
                            for col in 0..8usize {
                                if ((bits >> (7 - col)) & 1) != 0 {
                                    for sy in 0..(scale as usize) {
                                        let py = row * (scale as usize) + sy;
                                        for sx in 0..(scale as usize) {
                                            let px = col * (scale as usize) + sx;
                                            out[py * (gw as usize) + px] = 255;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            f.rax = 0;
            frame
        }
        SYS_INSTALL_APP => {
            if !require_cap(
                crate::security::AppCapabilities::STORAGE_APPS,
                "SYS_INSTALL_APP",
            ) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let _busy = crate::ui::BusyGuard::enter();
            let path_len = (arg1 as usize).min(256);
            if path_len == 0 || !vmm::is_user_range_accessible(arg0, path_len, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let p_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, path_len) };
            let Ok(path_str) = core::str::from_utf8(p_bytes) else {
                f.rax = SYSCALL_ERR;
                return frame;
            };
            let create_shortcut = (arg2 & 1) != 0;
            f.rax = match crate::task::artapp::install_artapp_package(path_str, create_shortcut) {
                Ok(_) => 0,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_GET_LOCALE => {
            let cap = (arg1 as usize).min(64);
            if cap == 0 || !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let code = crate::i18n::active_code();
            let b = code.as_bytes();
            let n = b.len().min(cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
            }
            f.rax = n as u64;
            frame
        }
        SYS_TRANSLATE => {
            let key_len = (arg1 as usize).min(128);
            let out_cap = (arg3 as usize).min(4096);
            if key_len == 0
                || out_cap == 0
                || !vmm::is_user_range_accessible(arg0, key_len, false)
                || !vmm::is_user_range_accessible(arg2, out_cap, true)
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let k_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, key_len) };
            let Ok(key_str) = core::str::from_utf8(k_bytes) else {
                f.rax = SYSCALL_ERR;
                return frame;
            };
            if let Some(val) = crate::i18n::tr_opt(key_str) {
                let b = val.as_bytes();
                let n = b.len().min(out_cap);
                unsafe {
                    core::ptr::copy_nonoverlapping(b.as_ptr(), arg2 as *mut u8, n);
                }
                f.rax = n as u64;
            } else {
                f.rax = SYSCALL_ERR;
            }
            frame
        }
        SYS_LIST_LOCALES => {
            let cap = (arg1 as usize).min(4096);
            if cap == 0 || !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut out = String::new();
            for loc in crate::i18n::available_locales() {
                out.push_str(&format!("{}|{}|{}\n", loc.code, loc.name, loc.english_name));
            }
            let b = out.as_bytes();
            let n = b.len().min(cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
            }
            f.rax = n as u64;
            frame
        }
        SYS_GET_EXEC_PATH => {
            let cap = (arg1 as usize).min(256);
            if cap == 0 || !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let (_, _, exec_path, _) = crate::task::current_task_meta();
            let b = exec_path.as_bytes();
            let n = b.len().min(cap);
            unsafe {
                core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
            }
            f.rax = n as u64;
            frame
        }
        SYS_CLIPBOARD_SET => {
            let len = (arg1 as usize).min(crate::ui::ipc::MAX_CLIPBOARD_BYTES);
            let mime = arg2 as u32;
            if len > 0 && !vmm::is_user_range_accessible(arg0, len, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            if len == 0 {
                crate::ui::ipc::clipboard_set("", mime);
                f.rax = 0;
            } else {
                let bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, len) };
                if let Ok(text) = core::str::from_utf8(bytes) {
                    crate::ui::ipc::clipboard_set(text, mime);
                    f.rax = 0;
                } else {
                    f.rax = SYSCALL_ERR;
                }
            }
            frame
        }
        SYS_CLIPBOARD_GET => {
            let cap = (arg1 as usize).min(crate::ui::ipc::MAX_CLIPBOARD_BYTES);
            if cap > 0 && !vmm::is_user_range_accessible(arg0, cap, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            if arg2 != 0 && !vmm::is_user_range_accessible(arg2, size_of::<u32>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let (data, mime, _) = crate::ui::ipc::clipboard_get();
            let b = data.as_bytes();
            let n = b.len().min(cap);
            if n > 0 {
                unsafe {
                    core::ptr::copy_nonoverlapping(b.as_ptr(), arg0 as *mut u8, n);
                }
            }
            if arg2 != 0 {
                unsafe {
                    *(arg2 as *mut u32) = mime;
                }
            }
            f.rax = n as u64;
            frame
        }
        SYS_DND_BEGIN => {
            let handle = arg0;
            let len = (arg2 as usize).min(crate::ui::ipc::MAX_CLIPBOARD_BYTES);
            let mime = arg3 as u32;
            if len == 0 || !vmm::is_user_range_accessible(arg1, len, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let bytes = unsafe { core::slice::from_raw_parts(arg1 as *const u8, len) };
            if let Ok(payload) = core::str::from_utf8(bytes) {
                crate::ui::ipc::dnd_begin(handle, payload, mime);
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
            frame
        }
        SYS_DND_TAKE_DROP => {
            let pid = crate::task::current_pid();
            let handle = arg0;
            let cap = (arg2 as usize).min(crate::ui::ipc::MAX_CLIPBOARD_BYTES);
            if cap > 0 && !vmm::is_user_range_accessible(arg1, cap, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            if arg3 != 0 && !vmm::is_user_range_accessible(arg3, size_of::<u32>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            if let Some((payload, mime)) = crate::ui::ipc::dnd_take_drop(pid, handle) {
                let b = payload.as_bytes();
                let n = b.len().min(cap);
                if n > 0 {
                    unsafe {
                        core::ptr::copy_nonoverlapping(b.as_ptr(), arg1 as *mut u8, n);
                    }
                }
                if arg3 != 0 {
                    unsafe {
                        *(arg3 as *mut u32) = mime;
                    }
                }
                f.rax = n as u64;
            } else {
                f.rax = 0;
            }
            frame
        }
        SYS_NOTIFY => {
            if !vmm::is_user_range_accessible(arg0, size_of::<NotifyDesc>(), false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let desc = unsafe { *(arg0 as *const NotifyDesc) };
            let tlen = (desc.title_len as usize).min(128);
            let blen = (desc.body_len as usize).min(256);
            if (tlen > 0 && !vmm::is_user_range_accessible(desc.title_ptr, tlen, false))
                || (blen > 0 && !vmm::is_user_range_accessible(desc.body_ptr, blen, false))
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let title = if tlen > 0 {
                let b = unsafe { core::slice::from_raw_parts(desc.title_ptr as *const u8, tlen) };
                core::str::from_utf8(b).unwrap_or("Notification")
            } else {
                "Notification"
            };
            let body = if blen > 0 {
                let b = unsafe { core::slice::from_raw_parts(desc.body_ptr as *const u8, blen) };
                core::str::from_utf8(b).unwrap_or("")
            } else {
                ""
            };
            let (pid, name, _, _) = crate::task::current_task_meta();
            let app_id = crate::task::current_task_app_id();
            let src = if name.is_empty() {
                format!("PID {}", pid)
            } else {
                name
            };
            let tone = crate::ui::notifications::NotifyTone::from_u32(desc.tone);
            crate::ui::notifications::push_from_app(&app_id, &src, title, body, tone);
            f.rax = 0;
            frame
        }
        SYS_CAPTURE_CTL => {
            if arg0 != capture_cmd::STATUS
                && !require_cap(crate::security::AppCapabilities::VIDEO_CAPTURE, "SYS_CAPTURE_CTL")
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            use crate::ui::theme::Rect;
            use crate::video::{self, CaptureRequest};
            match arg0 {
                capture_cmd::STATUS => {
                    if !vmm::is_user_range_accessible(arg1, size_of::<CaptureStatusDesc>(), true) {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }
                    let snap = video::snapshot_status();
                    let mut out = CaptureStatusDesc {
                        recording: if snap.recording { 1 } else { 0 },
                        selecting_region: if snap.selecting_region { 1 } else { 0 },
                        elapsed_ms: snap.elapsed_ms,
                        frame_count: snap.frame_count,
                        est_bytes: snap.est_bytes,
                        fps: snap.fps,
                        has_region: if snap.selected_region.is_some() { 1 } else { 0 },
                        region_x: snap.selected_region.map(|r| r.x).unwrap_or(0),
                        region_y: snap.selected_region.map(|r| r.y).unwrap_or(0),
                        region_w: snap.selected_region.map(|r| r.w).unwrap_or(0),
                        region_h: snap.selected_region.map(|r| r.h).unwrap_or(0),
                        last_is_video: if snap.last_saved_is_video { 1 } else { 0 },
                        last_path_len: 0,
                        last_path: [0u8; 128],
                    };
                    let pb = snap.last_saved_path.as_bytes();
                    let n = pb.len().min(128);
                    out.last_path[..n].copy_from_slice(&pb[..n]);
                    out.last_path_len = n as u32;
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut CaptureStatusDesc, out);
                    }
                    f.rax = 0;
                }
                capture_cmd::TAKE_SCREENSHOT => {
                    let act = if arg1 != 0
                        && vmm::is_user_range_accessible(arg1, size_of::<CaptureActionDesc>(), false)
                    {
                        unsafe { core::ptr::read_unaligned(arg1 as *const CaptureActionDesc) }
                    } else {
                        CaptureActionDesc::default()
                    };
                    let hide = act.hide_self != 0;
                    if act.use_region != 0 {
                        let explicit = if act.w >= 8 && act.h >= 8 {
                            Some(Rect::new(act.x, act.y, act.w, act.h))
                        } else {
                            video::snapshot_status().selected_region
                        };
                        if let Some(r) = explicit {
                            video::queue_request(CaptureRequest::TakeScreenshot {
                                region: Some(r),
                                hide_capture_win: hide,
                            });
                        } else {
                            video::queue_request(CaptureRequest::SelectRegion {
                                after_action: 1,
                                fps: act.fps.clamp(4, 15),
                                hide_capture_win: hide,
                            });
                        }
                    } else {
                        video::queue_request(CaptureRequest::TakeScreenshot {
                            region: None,
                            hide_capture_win: hide,
                        });
                    }
                    f.rax = 0;
                }
                capture_cmd::START_RECORD => {
                    let act = if arg1 != 0
                        && vmm::is_user_range_accessible(arg1, size_of::<CaptureActionDesc>(), false)
                    {
                        unsafe { core::ptr::read_unaligned(arg1 as *const CaptureActionDesc) }
                    } else {
                        CaptureActionDesc {
                            fps: 8,
                            ..CaptureActionDesc::default()
                        }
                    };
                    let fps = if act.fps == 0 { 8 } else { act.fps.clamp(4, 15) };
                    if act.use_region != 0 {
                        let explicit = if act.w >= 8 && act.h >= 8 {
                            Some(Rect::new(act.x, act.y, act.w, act.h))
                        } else {
                            video::snapshot_status().selected_region
                        };
                        if let Some(r) = explicit {
                            video::queue_request(CaptureRequest::StartRecording {
                                region: Some(r),
                                fps,
                            });
                        } else {
                            video::queue_request(CaptureRequest::SelectRegion {
                                after_action: 2,
                                fps,
                                hide_capture_win: false,
                            });
                        }
                    } else {
                        video::queue_request(CaptureRequest::StartRecording { region: None, fps });
                    }
                    f.rax = 0;
                }
                capture_cmd::STOP_RECORD => {
                    video::queue_request(CaptureRequest::StopRecording);
                    f.rax = 0;
                }
                capture_cmd::SELECT_REGION => {
                    let act = if arg1 != 0
                        && vmm::is_user_range_accessible(arg1, size_of::<CaptureActionDesc>(), false)
                    {
                        unsafe { core::ptr::read_unaligned(arg1 as *const CaptureActionDesc) }
                    } else {
                        CaptureActionDesc::default()
                    };
                    let fps = if act.fps == 0 { 8 } else { act.fps.clamp(4, 15) };
                    video::queue_request(CaptureRequest::SelectRegion {
                        after_action: (act.auto_action as u8).min(2),
                        fps,
                        hide_capture_win: act.hide_self != 0,
                    });
                    f.rax = 0;
                }
                capture_cmd::CLEAR_REGION => {
                    video::clear_selected_region();
                    f.rax = 0;
                }
                _ => {
                    f.rax = SYSCALL_ERR;
                }
            }
            frame
        }
        SYS_VIDEO_OP => {
            if arg0 == video_op::DECODE_FRAME {
                crate::ui::notify_background_busy(300);
            }
            if !vmm::is_user_range_accessible(arg1, size_of::<VideoOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const VideoOpDesc) };
            let plen = (desc.path_len as usize).min(256);
            if plen == 0 || !vmm::is_user_range_accessible(desc.path_ptr, plen, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let pbytes = unsafe { core::slice::from_raw_parts(desc.path_ptr as *const u8, plen) };
            let Ok(path_str) = core::str::from_utf8(pbytes) else {
                f.rax = SYSCALL_ERR;
                return frame;
            };

            match arg0 {
                video_op::PROBE => {
                    match crate::video::probe_video_vfs(path_str) {
                        Ok(info) => {
                            desc.width = info.width;
                            desc.height = info.height;
                            desc.orig_width = info.width;
                            desc.orig_height = info.height;
                            desc.fps = info.fps;
                            desc.frame_count = info.frame_count;
                            desc.duration_ms = info.duration_ms;
                            desc.playable = if info.playable { 1 } else { 0 };
                            let cb = info.codec.as_bytes();
                            let cl = cb.len().min(16);
                            desc.codec.fill(0);
                            desc.codec[..cl].copy_from_slice(&cb[..cl]);
                            desc.codec_len = cl as u32;
                            unsafe {
                                core::ptr::write_unaligned(arg1 as *mut VideoOpDesc, desc);
                            }
                            f.rax = 0;
                        }
                        Err(_) => {
                            f.rax = SYSCALL_ERR;
                        }
                    }
                }
                video_op::DECODE_FRAME => {
                    let max_w = desc.max_w.clamp(16, 1280);
                    let max_h = desc.max_h.clamp(16, 720);
                    match crate::video::decode_video_frame_vfs(
                        path_str,
                        desc.frame_idx as usize,
                        max_w,
                        max_h,
                    ) {
                        Ok(img) => {
                            let need_px = (img.width as usize).saturating_mul(img.height as usize);
                            let byte_len = need_px.saturating_mul(4);
                            if (need_px as u64) > desc.out_pixels_cap
                                || desc.out_pixels_ptr == 0
                                || !vmm::is_user_range_accessible(desc.out_pixels_ptr, byte_len, true)
                            {
                                f.rax = SYSCALL_ERR;
                                return frame;
                            }
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    img.pixels.as_ptr(),
                                    desc.out_pixels_ptr as *mut u32,
                                    need_px,
                                );
                            }
                            desc.width = img.width;
                            desc.height = img.height;
                            desc.orig_width = img.orig_width;
                            desc.orig_height = img.orig_height;
                            unsafe {
                                core::ptr::write_unaligned(arg1 as *mut VideoOpDesc, desc);
                            }
                            f.rax = 0;
                        }
                        Err(_) => {
                            f.rax = SYSCALL_ERR;
                        }
                    }
                }
                _ => {
                    f.rax = SYSCALL_ERR;
                }
            }
            frame
        }
        SYS_AUDIO_OP => {
            if arg0 != audio_op::GET_ENDPOINTS
                && arg0 != audio_op::GET_MIXER
                && arg0 != audio_op::PLAY_STATE
                && !require_cap(crate::security::AppCapabilities::AUDIO, "SYS_AUDIO_OP")
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            if !vmm::is_user_range_accessible(arg1, size_of::<AudioOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const AudioOpDesc) };
            let copy_tag = |src: &str, dst: &mut [u8]| -> u32 {
                let b = src.as_bytes();
                let n = b.len().min(dst.len());
                dst.fill(0);
                dst[..n].copy_from_slice(&b[..n]);
                n as u32
            };
            match arg0 {
                audio_op::PLAY_TONE => {
                    crate::drivers::audio::play_tone(desc.freq_hz, desc.duration_ms_req as u64);
                    f.rax = 0;
                }
                audio_op::PROBE | audio_op::PLAY_FILE => {
                    let plen = (desc.path_len as usize).min(256);
                    if plen == 0 || !vmm::is_user_range_accessible(desc.path_ptr, plen, false) {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }
                    let pbytes =
                        unsafe { core::slice::from_raw_parts(desc.path_ptr as *const u8, plen) };
                    let Ok(path_str) = core::str::from_utf8(pbytes) else {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    };
                    let res = if arg0 == audio_op::PROBE {
                        crate::audio::probe_audio_vfs(path_str).map(|i| (i, 0u64))
                    } else {
                        crate::audio::play_audio_vfs(path_str)
                    };
                    match res {
                        Ok((info, frames)) => {
                            desc.sample_rate = info.sample_rate;
                            desc.channels = info.channels as u32;
                            desc.bits_per_sample = info.bits_per_sample as u32;
                            desc.bitrate_kbps = info.bitrate_kbps;
                            desc.duration_ms = info.duration_ms;
                            desc.frames_played = frames;
                            desc.playable = if info.playable { 1 } else { 0 };
                            desc.format_len = copy_tag(info.format.as_str(), &mut desc.format);
                            desc.codec_len = copy_tag(info.codec, &mut desc.codec);
                            desc.title_len = copy_tag(&info.title, &mut desc.title);
                            desc.artist_len = copy_tag(&info.artist, &mut desc.artist);
                            unsafe {
                                core::ptr::write_unaligned(arg1 as *mut AudioOpDesc, desc);
                            }
                            f.rax = 0;
                        }
                        Err(_) => {
                            f.rax = SYSCALL_ERR;
                        }
                    }
                }
                audio_op::GET_ENDPOINTS => {
                    let s = crate::drivers::audio::snapshot();
                    desc.param0 = (if s.hp_plugged { 1 } else { 0 })
                        | (if s.mic_present { 2 } else { 0 })
                        | (if s.mic_muted { 4 } else { 0 })
                        | (if s.mic_recording { 8 } else { 0 })
                        | (if s.spk_present { 16 } else { 0 });
                    desc.param1 = (if s.active_output_is_hp { 2 } else { 1 })
                        | ((s.output_mode as u32) << 8);
                    desc.param2 = (s.mic_volume as u32) | ((s.mic_peak_level as u32) << 8);
                    desc.param3 = (s.volume as u32) | ((if s.muted { 1 } else { 0 }) << 8);
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut AudioOpDesc, desc);
                    }
                    f.rax = 0;
                }
                audio_op::GET_MIXER => {
                    let tbl = crate::drivers::audio::format_mixer_table();
                    let cap = (desc.out_cap as usize).min(4096);
                    let take = tbl.len().min(cap);
                    if take > 0 && !vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                        f.rax = SYSCALL_ERR;
                    } else {
                        if take > 0 {
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    tbl.as_ptr(),
                                    desc.out_ptr as *mut u8,
                                    take,
                                );
                            }
                        }
                        desc.out_len = take as u64;
                        unsafe {
                            core::ptr::write_unaligned(arg1 as *mut AudioOpDesc, desc);
                        }
                        f.rax = 0;
                    }
                }
                audio_op::SET_APP_VOL => {
                    let id = desc.param0;
                    let mut ok = true;
                    if desc.param1 <= 100 {
                        ok &= crate::drivers::audio::set_channel_volume(id, desc.param1 as u8);
                    }
                    if desc.param2 == 0 || desc.param2 == 1 {
                        ok &= crate::drivers::audio::set_channel_muted(id, desc.param2 != 0);
                    }
                    f.rax = if ok { 0 } else { SYSCALL_ERR };
                }
                audio_op::SET_OUTPUT => {
                    let mode = crate::drivers::audio::AudioOutputMode::from_u8(desc.param0 as u8);
                    crate::drivers::audio::set_output_mode(mode);
                    f.rax = 0;
                }
                audio_op::SET_MIC => {
                    if desc.param0 <= 100 {
                        crate::drivers::audio::set_mic_volume(desc.param0 as u8);
                    }
                    if desc.param1 == 0 || desc.param1 == 1 {
                        crate::drivers::audio::set_mic_muted(desc.param1 != 0);
                    }
                    f.rax = 0;
                }
                audio_op::MIC_START => {
                    crate::drivers::audio::start_mic_recording();
                    f.rax = 0;
                }
                audio_op::MIC_STOP => {
                    crate::drivers::audio::stop_mic_recording();
                    f.rax = 0;
                }
                audio_op::MIC_SAVE_WAV => {
                    let opt_path = if desc.path_len > 0 && desc.path_ptr != 0 {
                        let plen = (desc.path_len as usize).min(256);
                        if vmm::is_user_range_accessible(desc.path_ptr, plen, false) {
                            let pb = unsafe {
                                core::slice::from_raw_parts(desc.path_ptr as *const u8, plen)
                            };
                            core::str::from_utf8(pb).ok().map(String::from)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    match crate::drivers::audio::save_mic_recording_wav(opt_path.as_deref()) {
                        Ok((saved, bytes_len)) => {
                            let cap = (desc.out_cap as usize).min(256);
                            let take = saved.len().min(cap);
                            if take > 0 && vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                                unsafe {
                                    core::ptr::copy_nonoverlapping(
                                        saved.as_ptr(),
                                        desc.out_ptr as *mut u8,
                                        take,
                                    );
                                }
                                desc.out_len = take as u64;
                            } else {
                                desc.out_len = 0;
                            }
                            desc.frames_played = bytes_len as u64;
                            unsafe {
                                core::ptr::write_unaligned(arg1 as *mut AudioOpDesc, desc);
                            }
                            f.rax = 0;
                        }
                        Err(_) => {
                            f.rax = SYSCALL_ERR;
                        }
                    }
                }
                audio_op::STOP => {
                    let pid = crate::task::current_pid();
                    crate::drivers::audio::stop_app_playback(pid);
                    f.rax = 0;
                }
                audio_op::SET_PAUSE => {
                    let pid = crate::task::current_pid();
                    let ok = crate::drivers::audio::set_app_paused(pid, desc.param0 != 0);
                    f.rax = if ok { 0 } else { SYSCALL_ERR };
                }
                audio_op::PLAY_STATE => {
                    let pid = crate::task::current_pid();
                    let (active, paused, rem_ms) = crate::drivers::audio::app_playback_state(pid);
                    desc.param0 = (if active { 1 } else { 0 }) | (if paused { 2 } else { 0 });
                    desc.duration_ms = rem_ms as u64;
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut AudioOpDesc, desc);
                    }
                    f.rax = 0;
                }
                _ => {
                    f.rax = SYSCALL_ERR;
                }
            }
            frame
        }
        SYS_WIN_CTL => {
            let pid = crate::task::current_pid();
            f.rax = match crate::ui::ipc::push_win_ctl(pid, arg0, arg1, arg2) {
                Ok(()) => 0,
                Err(_) => SYSCALL_ERR,
            };
            frame
        }
        SYS_IMAGE_OP => {
            if !vmm::is_user_range_accessible(arg1, size_of::<ImageOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const ImageOpDesc) };
            let plen = (desc.path_len as usize).min(256);
            if plen == 0 || !vmm::is_user_range_accessible(desc.path_ptr, plen, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let pbytes = unsafe { core::slice::from_raw_parts(desc.path_ptr as *const u8, plen) };
            let Ok(path_str) = core::str::from_utf8(pbytes) else {
                f.rax = SYSCALL_ERR;
                return frame;
            };
            let copy_fmt = |src: &str, dst: &mut [u8; 16]| -> u32 {
                let b = src.as_bytes();
                let n = b.len().min(16);
                dst.fill(0);
                dst[..n].copy_from_slice(&b[..n]);
                n as u32
            };

            match arg0 {
                image_op::PROBE => {
                    let mut cache = IMAGE_ANIM_CACHE.lock();
                    let need_load = match cache.as_ref() {
                        Some((p, _)) => p != path_str,
                        None => true,
                    };
                    if need_load {
                        drop(cache);
                        match crate::image::AnimatedImage::load_from_vfs(path_str) {
                            Ok(anim) => {
                                let mut c = IMAGE_ANIM_CACHE.lock();
                                *c = Some((String::from(path_str), anim));
                            }
                            Err(_) => {
                                f.rax = SYSCALL_ERR;
                                return frame;
                            }
                        }
                        cache = IMAGE_ANIM_CACHE.lock();
                    }
                    if let Some((_, anim)) = cache.as_ref() {
                        let first = anim.frames.first();
                        desc.width = anim.width;
                        desc.height = anim.height;
                        desc.orig_width = first.map(|fr| fr.image.orig_width).unwrap_or(anim.width);
                        desc.orig_height = first.map(|fr| fr.image.orig_height).unwrap_or(anim.height);
                        desc.frame_count = anim.frames.len().max(1) as u32;
                        desc.delay_ms = first.map(|fr| fr.delay_ms).unwrap_or(0);
                        desc.has_alpha = first.map(|fr| if fr.image.has_alpha { 1 } else { 0 }).unwrap_or(0);
                        desc.format_len = copy_fmt(anim.format.as_str(), &mut desc.format);
                        unsafe {
                            core::ptr::write_unaligned(arg1 as *mut ImageOpDesc, desc);
                        }
                        f.rax = 0;
                    } else {
                        f.rax = SYSCALL_ERR;
                    }
                }
                image_op::DECODE | image_op::DECODE_ANIM_FRAME => {
                    let max_w = if desc.max_w == 0 { 1600 } else { desc.max_w.clamp(8, 1920) };
                    let max_h = if desc.max_h == 0 { 1000 } else { desc.max_h.clamp(8, 1080) };

                    if arg0 == image_op::DECODE {
                        let Ok(bytes) = crate::fs::read_file(path_str) else {
                            f.rax = SYSCALL_ERR;
                            return frame;
                        };
                        let Ok(img) = crate::image::ImageBuffer::decode_bounded(&bytes, max_w, max_h) else {
                            f.rax = SYSCALL_ERR;
                            return frame;
                        };
                        let need_px = (img.width as usize).saturating_mul(img.height as usize);
                        let byte_len = need_px.saturating_mul(4);
                        if (need_px as u64) > desc.out_pixels_cap
                            || desc.out_pixels_ptr == 0
                            || !vmm::is_user_range_accessible(desc.out_pixels_ptr, byte_len, true)
                        {
                            f.rax = SYSCALL_ERR;
                            return frame;
                        }
                        unsafe {
                            core::ptr::copy_nonoverlapping(
                                img.pixels.as_ptr(),
                                desc.out_pixels_ptr as *mut u32,
                                need_px,
                            );
                        }
                        desc.width = img.width;
                        desc.height = img.height;
                        desc.orig_width = img.orig_width;
                        desc.orig_height = img.orig_height;
                        desc.frame_count = 1;
                        desc.delay_ms = 0;
                        desc.has_alpha = if img.has_alpha { 1 } else { 0 };
                        desc.format_len = copy_fmt(img.format.as_str(), &mut desc.format);
                        unsafe {
                            core::ptr::write_unaligned(arg1 as *mut ImageOpDesc, desc);
                        }
                        f.rax = 0;
                    } else {
                        // DECODE_ANIM_FRAME: uses single-slot cache for zero-reparse GIF/WebP animation.
                        let mut cache = IMAGE_ANIM_CACHE.lock();
                        let need_load = match cache.as_ref() {
                            Some((p, _)) => p != path_str,
                            None => true,
                        };
                        if need_load {
                            drop(cache);
                            match crate::image::AnimatedImage::load_from_vfs(path_str) {
                                Ok(anim) => {
                                    let mut c = IMAGE_ANIM_CACHE.lock();
                                    *c = Some((String::from(path_str), anim));
                                }
                                Err(_) => {
                                    f.rax = SYSCALL_ERR;
                                    return frame;
                                }
                            }
                            cache = IMAGE_ANIM_CACHE.lock();
                        }
                        let Some((_, anim)) = cache.as_ref() else {
                            f.rax = SYSCALL_ERR;
                            return frame;
                        };
                        if anim.frames.is_empty() {
                            f.rax = SYSCALL_ERR;
                            return frame;
                        }
                        let fidx = (desc.frame_idx as usize) % anim.frames.len();
                        let fr = &anim.frames[fidx];
                        let delay_ms = fr.delay_ms;
                        let frame_count = anim.frames.len() as u32;
                        let fmt_str = anim.format.as_str();
                        let scaled = if fr.image.width > max_w || fr.image.height > max_h {
                            let (tw, th) = crate::image::fit_dimensions(
                                fr.image.width,
                                fr.image.height,
                                max_w,
                                max_h,
                            );
                            Some(fr.image.scale_smooth(tw, th))
                        } else {
                            None
                        };
                        let img = scaled.as_ref().unwrap_or(&fr.image);
                        let need_px = (img.width as usize).saturating_mul(img.height as usize);
                        let byte_len = need_px.saturating_mul(4);
                        if (need_px as u64) > desc.out_pixels_cap
                            || desc.out_pixels_ptr == 0
                            || !vmm::is_user_range_accessible(desc.out_pixels_ptr, byte_len, true)
                        {
                            f.rax = SYSCALL_ERR;
                            return frame;
                        }
                        unsafe {
                            core::ptr::copy_nonoverlapping(
                                img.pixels.as_ptr(),
                                desc.out_pixels_ptr as *mut u32,
                                need_px,
                            );
                        }
                        desc.width = img.width;
                        desc.height = img.height;
                        desc.orig_width = img.orig_width;
                        desc.orig_height = img.orig_height;
                        desc.frame_count = frame_count;
                        desc.delay_ms = delay_ms;
                        desc.has_alpha = if img.has_alpha { 1 } else { 0 };
                        desc.format_len = copy_fmt(fmt_str, &mut desc.format);
                        unsafe {
                            core::ptr::write_unaligned(arg1 as *mut ImageOpDesc, desc);
                        }
                        f.rax = 0;
                    }
                }
                _ => {
                    f.rax = SYSCALL_ERR;
                }
            }
            frame
        }
        SYS_NET_OP => {
            if arg0 != net_op::STATUS
                && arg0 != net_op::CRYPTO_VERIFY_PKG
                && arg0 != net_op::TLS_CA_COUNT
                && !require_cap(crate::security::AppCapabilities::NETWORK, "SYS_NET_OP")
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            if !vmm::is_user_range_accessible(arg1, size_of::<NetOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let _busy = if arg0 != net_op::STATUS {
                Some(crate::ui::BusyGuard::enter())
            } else {
                None
            };
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const NetOpDesc) };
            let pid = crate::task::current_pid();
            let copy_info = |src: &str, dst: &mut [u8; 48]| -> u32 {
                let b = src.as_bytes();
                let n = b.len().min(48);
                dst.fill(0);
                dst[..n].copy_from_slice(&b[..n]);
                n as u32
            };

            let result_ok: bool = match arg0 {
                net_op::STATUS => {
                    crate::drivers::net::poll_rx_all();
                    let s = crate::drivers::net::snapshot();
                    desc.ip = s.ip;
                    desc.gateway = s.gateway;
                    desc.dns = s.dns;
                    desc.mac = s.mac;
                    desc.flags = (if s.hardware_present { 1 } else { 0 })
                        | (if s.link_up { 2 } else { 0 })
                        | (if s.dhcp_leased { 4 } else { 0 });
                    desc.aux_i64 = s.speed_mbps as i64;
                    desc.port_or_status = s.active_tcp_sockets as u32;
                    desc.info_len = copy_info(&s.adapter_name, &mut desc.info);
                    true
                }
                net_op::DHCP => {
                    if crate::drivers::net::run_dhcp().is_ok() {
                        let s = crate::drivers::net::snapshot();
                        desc.ip = s.ip;
                        desc.gateway = s.gateway;
                        desc.dns = s.dns;
                        true
                    } else {
                        false
                    }
                }
                net_op::PING => match crate::drivers::net::ping(desc.ip) {
                    Ok(ms) => {
                        desc.timeout_or_rtt = ms as u32;
                        true
                    }
                    Err(_) => false,
                },
                net_op::DNS_RESOLVE => {
                    let hlen = (desc.in_len as usize).min(253);
                    if hlen == 0 || !vmm::is_user_range_accessible(desc.in_ptr, hlen, false) {
                        false
                    } else {
                        let hb = unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, hlen) };
                        if let Ok(host) = core::str::from_utf8(hb) {
                            match crate::drivers::net::dns::resolve(host) {
                                Ok((ip, cached, rtt)) => {
                                    desc.ip = ip;
                                    desc.flags = if cached { 1 } else { 0 };
                                    desc.timeout_or_rtt = rtt as u32;
                                    true
                                }
                                Err(_) => false,
                            }
                        } else {
                            false
                        }
                    }
                }
                net_op::TCP_CONNECT => {
                    let tmo = if desc.timeout_or_rtt == 0 {
                        4000
                    } else {
                        (desc.timeout_or_rtt as u64).clamp(200, 15_000)
                    };
                    match crate::drivers::net::tcp::connect(
                        desc.ip,
                        desc.port_or_status as u16,
                        pid,
                        tmo,
                    ) {
                        Ok(h) => {
                            desc.handle = h;
                            true
                        }
                        Err(_) => false,
                    }
                }
                net_op::TCP_SEND => {
                    let len = (desc.in_len as usize).min(65_536);
                    if len > 0 && !vmm::is_user_range_accessible(desc.in_ptr, len, false) {
                        false
                    } else {
                        let data = if len == 0 {
                            &[][..]
                        } else {
                            unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, len) }
                        };
                        match crate::drivers::net::tcp::send(desc.handle, pid, data) {
                            Ok(n) => {
                                desc.out_len = n as u64;
                                true
                            }
                            Err(_) => false,
                        }
                    }
                }
                net_op::TCP_RECV => {
                    let cap = (desc.out_cap as usize).min(65_536);
                    if cap == 0 || !vmm::is_user_range_accessible(desc.out_ptr, cap, true) {
                        false
                    } else {
                        let tmo = if desc.timeout_or_rtt == 0 {
                            3000
                        } else {
                            (desc.timeout_or_rtt as u64).clamp(10, 15_000)
                        };
                        let mut kbuf = alloc::vec![0u8; cap];
                        match crate::drivers::net::tcp::recv(desc.handle, pid, &mut kbuf, tmo) {
                            Ok(n) => {
                                if n > 0 {
                                    unsafe {
                                        core::ptr::copy_nonoverlapping(
                                            kbuf.as_ptr(),
                                            desc.out_ptr as *mut u8,
                                            n,
                                        );
                                    }
                                }
                                desc.out_len = n as u64;
                                true
                            }
                            Err(_) => false,
                        }
                    }
                }
                net_op::TCP_CLOSE => {
                    crate::drivers::net::tcp::close(desc.handle, pid).is_ok()
                }
                net_op::UDP_EXCHANGE => {
                    let in_len = (desc.in_len as usize).min(1400);
                    let out_cap = (desc.out_cap as usize).min(4096);
                    if (in_len > 0 && !vmm::is_user_range_accessible(desc.in_ptr, in_len, false))
                        || (out_cap > 0 && !vmm::is_user_range_accessible(desc.out_ptr, out_cap, true))
                    {
                        false
                    } else {
                        let payload = if in_len == 0 {
                            &[][..]
                        } else {
                            unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, in_len) }
                        };
                        let tmo = if desc.timeout_or_rtt == 0 {
                            2000
                        } else {
                            (desc.timeout_or_rtt as u64).clamp(100, 10_000)
                        };
                        match crate::drivers::net::udp_exchange(
                            desc.ip,
                            desc.port_or_status as u16,
                            payload,
                            tmo,
                        ) {
                            Ok(reply) => {
                                let take = reply.len().min(out_cap);
                                if take > 0 {
                                    unsafe {
                                        core::ptr::copy_nonoverlapping(
                                            reply.as_ptr(),
                                            desc.out_ptr as *mut u8,
                                            take,
                                        );
                                    }
                                }
                                desc.out_len = take as u64;
                                true
                            }
                            Err(_) => false,
                        }
                    }
                }
                net_op::HTTP_GET => {
                    let ulen = (desc.in_len as usize).min(512);
                    let out_cap = (desc.out_cap as usize).min(512 * 1024);
                    if ulen == 0
                        || !vmm::is_user_range_accessible(desc.in_ptr, ulen, false)
                        || (out_cap > 0 && !vmm::is_user_range_accessible(desc.out_ptr, out_cap, true))
                    {
                        false
                    } else {
                        let ub = unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, ulen) };
                        if let Ok(url) = core::str::from_utf8(ub) {
                            match crate::drivers::net::http::get(url) {
                                Ok(resp) => {
                                    let take = resp.body.len().min(out_cap);
                                    if take > 0 {
                                        unsafe {
                                            core::ptr::copy_nonoverlapping(
                                                resp.body.as_ptr(),
                                                desc.out_ptr as *mut u8,
                                                take,
                                            );
                                        }
                                    }
                                    desc.port_or_status = resp.status as u32;
                                    desc.ip = resp.resolved_ip;
                                    desc.out_len = take as u64;
                                    desc.flags = if resp.tls_cipher.is_some() { 1 << 3 } else { 0 };
                                    desc.info_len = copy_info(
                                        resp.tls_cipher.unwrap_or("HTTP/1.1"),
                                        &mut desc.info,
                                    );
                                    true
                                }
                                Err(_) => false,
                            }
                        } else {
                            false
                        }
                    }
                }
                net_op::NTP_SYNC => {
                    let srv_opt = if desc.in_len > 0
                        && vmm::is_user_range_accessible(desc.in_ptr, (desc.in_len as usize).min(128), false)
                    {
                        let sb = unsafe {
                            core::slice::from_raw_parts(
                                desc.in_ptr as *const u8,
                                (desc.in_len as usize).min(128),
                            )
                        };
                        core::str::from_utf8(sb).ok()
                    } else {
                        None
                    };
                    match crate::drivers::net::ntp::sync_clock(srv_opt) {
                        Ok(res) => {
                            desc.ip = res.server_ip;
                            desc.aux_i64 = res.delta_secs;
                            true
                        }
                        Err(_) => false,
                    }
                }
                net_op::CRYPTO_VERIFY_PKG => {
                    let plen = (desc.in_len as usize).min(256);
                    if plen == 0 || !vmm::is_user_range_accessible(desc.in_ptr, plen, false) {
                        false
                    } else {
                        let pb = unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, plen) };
                        if let Ok(path) = core::str::from_utf8(pb) {
                            if let Ok(bytes) = crate::fs::read_file(path) {
                                match crate::crypto::pkg_sign::verify_artapp_bytes(&bytes) {
                                    Ok(st) => {
                                        desc.aux_i64 = st.status_code() as i64;
                                        desc.info_len = copy_info(st.short_label(), &mut desc.info);
                                        true
                                    }
                                    Err(_) => false,
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    }
                }
                net_op::IPV6_SLAAC => match crate::drivers::net::ipv6::run_slaac() {
                    Ok(msg) => {
                        desc.info_len = copy_info(&msg, &mut desc.info);
                        true
                    }
                    Err(_) => false,
                },
                net_op::IPV6_PING => {
                    let hlen = (desc.in_len as usize).min(128);
                    if hlen == 0 || !vmm::is_user_range_accessible(desc.in_ptr, hlen, false) {
                        false
                    } else {
                        let hb = unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, hlen) };
                        if let Ok(target) = core::str::from_utf8(hb) {
                            let resolved = match crate::drivers::net::ipv6::parse_ipv6(target) {
                                Some(ip6) => Ok(ip6),
                                None => crate::drivers::net::dns::resolve_aaaa(target).map(|(ip6, _, _)| ip6),
                            };
                            match resolved.and_then(crate::drivers::net::ipv6::ping6) {
                                Ok(ms) => {
                                    desc.timeout_or_rtt = ms as u32;
                                    true
                                }
                                Err(_) => false,
                            }
                        } else {
                            false
                        }
                    }
                }
                net_op::DNS_RESOLVE_AAAA => {
                    let hlen = (desc.in_len as usize).min(253);
                    if hlen == 0 || !vmm::is_user_range_accessible(desc.in_ptr, hlen, false) {
                        false
                    } else {
                        let hb = unsafe { core::slice::from_raw_parts(desc.in_ptr as *const u8, hlen) };
                        if let Ok(host) = core::str::from_utf8(hb) {
                            match crate::drivers::net::dns::resolve_aaaa(host) {
                                Ok((ip6, cached, rtt)) => {
                                    let s = crate::drivers::net::ipv6::fmt_ipv6(ip6);
                                    desc.flags = if cached { 1 } else { 0 };
                                    desc.timeout_or_rtt = rtt as u32;
                                    desc.info_len = copy_info(&s, &mut desc.info);
                                    true
                                }
                                Err(_) => false,
                            }
                        } else {
                            false
                        }
                    }
                }
                net_op::TLS_CA_COUNT => {
                    desc.aux_i64 = crate::crypto::x509::root_ca_count() as i64;
                    desc.flags = if crate::drivers::net::tls_strict_verify() { 1 } else { 0 };
                    true
                }
                _ => false,
            };

            if result_ok {
                unsafe {
                    core::ptr::write_unaligned(arg1 as *mut NetOpDesc, desc);
                }
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
            frame
        }
        SYS_DRV_OP => {
            if !vmm::is_user_range_accessible(arg1, size_of::<DrvOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const DrvOpDesc) };
            let pid = crate::task::current_pid();

            let is_mgmt_op = matches!(
                arg0,
                drv_op::LIST_DRIVERS
                    | drv_op::LIST_SERVICES
                    | drv_op::LOAD_DRIVER
                    | drv_op::UNLOAD_DRIVER
                    | drv_op::RESTART_DRIVER
                    | drv_op::INSTALL_DRIVER
            );
            if !is_mgmt_op
                && !require_cap(crate::security::AppCapabilities::DRIVER_HW, "SYS_DRV_OP")
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            if matches!(
                arg0,
                drv_op::LOAD_DRIVER
                    | drv_op::UNLOAD_DRIVER
                    | drv_op::RESTART_DRIVER
                    | drv_op::INSTALL_DRIVER
            ) && !require_cap(crate::security::AppCapabilities::HARDWARE, "SYS_DRV_OP_MGMT")
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }

            let read_in_str = |ptr: u64, len: u64, max: usize| -> Option<String> {
                let n = (len as usize).min(max);
                if n == 0 {
                    return Some(String::new());
                }
                if !vmm::is_user_range_accessible(ptr, n, false) {
                    return None;
                }
                let b = unsafe { core::slice::from_raw_parts(ptr as *const u8, n) };
                core::str::from_utf8(b).ok().map(String::from)
            };

            let ok = match arg0 {
                drv_op::REGISTER => {
                    if let Some(dev_name) = read_in_str(desc.in_ptr, desc.in_len, 96) {
                        let ex_len = (desc.extra_len as usize).min(44);
                        let bus_addr = core::str::from_utf8(&desc.extra[..ex_len]).unwrap_or("");
                        crate::drivers::artdrv::op_register(
                            pid,
                            &dev_name,
                            desc.value_or_class,
                            bus_addr,
                        )
                        .is_ok()
                    } else {
                        false
                    }
                }
                drv_op::UNREGISTER => {
                    crate::drivers::artdrv::on_pid_exit(pid, false);
                    true
                }
                drv_op::SET_STATUS => {
                    if let Some(st) = read_in_str(desc.in_ptr, desc.in_len, 128) {
                        crate::drivers::artdrv::op_set_status(pid, &st, desc.flags_or_aux as u64)
                            .is_ok()
                    } else {
                        false
                    }
                }
                drv_op::PCI_ENUM => match crate::drivers::artdrv::op_pci_enum(pid) {
                    Ok(devs) => {
                        let elem_sz = size_of::<DrvPciDevice>();
                        let max_slots = (desc.out_cap as usize) / elem_sz;
                        let count = devs.len().min(max_slots);
                        let bytes = count * elem_sz;
                        if bytes > 0 && !vmm::is_user_range_accessible(desc.out_ptr, bytes, true) {
                            false
                        } else {
                            for (i, d) in devs.iter().take(count).enumerate() {
                                unsafe {
                                    core::ptr::write_unaligned(
                                        (desc.out_ptr as usize + i * elem_sz) as *mut DrvPciDevice,
                                        *d,
                                    );
                                }
                            }
                            desc.out_len = count as u64;
                            true
                        }
                    }
                    Err(_) => false,
                },
                drv_op::PCI_CFG_READ => match crate::drivers::artdrv::op_pci_cfg_read(
                    pid,
                    desc.bus,
                    desc.device,
                    desc.function,
                    desc.port_or_offset as u8,
                ) {
                    Ok(v) => {
                        desc.value_or_class = v;
                        true
                    }
                    Err(_) => false,
                },
                drv_op::PCI_CFG_WRITE => crate::drivers::artdrv::op_pci_cfg_write(
                    pid,
                    desc.bus,
                    desc.device,
                    desc.function,
                    desc.port_or_offset as u8,
                    desc.value_or_class,
                )
                .is_ok(),
                drv_op::PCI_ENABLE_BUSMASTER => crate::drivers::artdrv::op_pci_enable_busmaster(
                    pid,
                    desc.bus,
                    desc.device,
                    desc.function,
                )
                .is_ok(),
                drv_op::MAP_BAR => match crate::drivers::artdrv::op_map_bar(
                    pid,
                    desc.bus,
                    desc.device,
                    desc.function,
                    desc.bar_or_width,
                    desc.byte_len as usize,
                ) {
                    Ok((va, pa, sz)) => {
                        desc.virt_addr = va;
                        desc.phys_addr = pa;
                        desc.byte_len = sz as u64;
                        true
                    }
                    Err(_) => false,
                },
                drv_op::DMA_ALLOC => {
                    match crate::drivers::artdrv::op_dma_alloc(pid, desc.byte_len as usize) {
                        Ok((va, pa, sz)) => {
                            desc.virt_addr = va;
                            desc.phys_addr = pa;
                            desc.byte_len = sz as u64;
                            true
                        }
                        Err(_) => false,
                    }
                }
                drv_op::DMA_FREE => crate::drivers::artdrv::op_dma_free(pid, desc.virt_addr).is_ok(),
                drv_op::IO_READ => match crate::drivers::artdrv::op_io_read(
                    pid,
                    desc.port_or_offset as u16,
                    desc.bar_or_width,
                ) {
                    Ok(v) => {
                        desc.value_or_class = v;
                        true
                    }
                    Err(_) => false,
                },
                drv_op::IO_WRITE => crate::drivers::artdrv::op_io_write(
                    pid,
                    desc.port_or_offset as u16,
                    desc.bar_or_width,
                    desc.value_or_class,
                )
                .is_ok(),
                drv_op::GET_FIRMWARE => match crate::drivers::artdrv::op_get_firmware(pid) {
                    Ok(fw) => {
                        let cap = (desc.out_cap as usize).min(512 * 1024);
                        let take = fw.len().min(cap);
                        if take > 0 && !vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                            false
                        } else {
                            if take > 0 {
                                unsafe {
                                    core::ptr::copy_nonoverlapping(
                                        fw.as_ptr(),
                                        desc.out_ptr as *mut u8,
                                        take,
                                    );
                                }
                            }
                            desc.out_len = take as u64;
                            desc.byte_len = fw.len() as u64;
                            true
                        }
                    }
                    Err(_) => false,
                },
                drv_op::PUBLISH_EVENT => {
                    if let Some(msg) = read_in_str(desc.in_ptr, desc.in_len, 160) {
                        crate::drivers::artdrv::op_publish_event(pid, &msg).is_ok()
                    } else {
                        false
                    }
                }
                drv_op::LIST_DRIVERS => {
                    let inv = crate::drivers::artdrv::format_driver_inventory();
                    let cap = (desc.out_cap as usize).min(16 * 1024);
                    let take = inv.len().min(cap);
                    if take > 0 && !vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                        false
                    } else {
                        if take > 0 {
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    inv.as_ptr(),
                                    desc.out_ptr as *mut u8,
                                    take,
                                );
                            }
                        }
                        desc.out_len = take as u64;
                        true
                    }
                }
                drv_op::LOAD_DRIVER => {
                    if let Some(target) = read_in_str(desc.in_ptr, desc.in_len, 256) {
                        let res = if let Some(r) = crate::ui::shell_svc::start_by_id(&target) {
                            r
                        } else if let Some(r) = crate::task::artand::start_by_id(&target) {
                            r
                        } else {
                            crate::drivers::artdrv::load_driver(&target, desc.flags_or_aux != 0)
                        };
                        match res {
                            Ok(new_pid) => {
                                desc.out_len = new_pid;
                                true
                            }
                            Err(_) => false,
                        }
                    } else {
                        false
                    }
                }
                drv_op::UNLOAD_DRIVER => {
                    if let Some(target) = read_in_str(desc.in_ptr, desc.in_len, 128) {
                        if let Some(r) = crate::ui::shell_svc::stop_by_id(&target) {
                            r.is_ok()
                        } else if let Some(r) = crate::task::artand::stop_by_id(&target) {
                            r.is_ok()
                        } else {
                            crate::drivers::artdrv::unload_driver(&target).is_ok()
                        }
                    } else {
                        false
                    }
                }
                drv_op::INSTALL_DRIVER => {
                    if let Some(src) = read_in_str(desc.in_ptr, desc.in_len, 256) {
                        crate::drivers::artdrv::install_driver(&src).is_ok()
                    } else {
                        false
                    }
                }
                drv_op::GET_PCI_IO_BAR => match crate::drivers::artdrv::op_get_pci_io_bar(
                    pid,
                    desc.bus,
                    desc.device,
                    desc.function,
                    desc.bar_or_width,
                ) {
                    Ok(port) => {
                        desc.port_or_offset = port as u32;
                        true
                    }
                    Err(_) => false,
                },
                drv_op::PUBLISH_STATE => {
                    let in_str = if desc.in_len > 0 {
                        read_in_str(desc.in_ptr, desc.in_len, 128).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let ex_len = (desc.extra_len as usize).min(44);
                    let extra_str = core::str::from_utf8(&desc.extra[..ex_len]).unwrap_or("");
                    crate::drivers::artdrv::op_publish_state(pid, &desc, &in_str, extra_str).is_ok()
                }
                drv_op::POLL_WORK => {
                    let cap = (desc.out_cap as usize).min(65_536);
                    if cap > 0 && desc.out_ptr != 0 {
                        if !vmm::is_user_range_accessible(desc.out_ptr, cap, true) {
                            false
                        } else {
                            let slice = unsafe {
                                core::slice::from_raw_parts_mut(desc.out_ptr as *mut u8, cap)
                            };
                            crate::drivers::artdrv::op_poll_work(pid, &mut desc, Some(slice))
                                .is_ok()
                        }
                    } else {
                        crate::drivers::artdrv::op_poll_work(pid, &mut desc, None).is_ok()
                    }
                }
                drv_op::COMPLETE_WORK => {
                    let in_len = (desc.in_len as usize).min(65_536);
                    if in_len > 0 && desc.in_ptr != 0 {
                        if !vmm::is_user_range_accessible(desc.in_ptr, in_len, false) {
                            false
                        } else {
                            let bytes = unsafe {
                                core::slice::from_raw_parts(desc.in_ptr as *const u8, in_len)
                            };
                            crate::drivers::artdrv::op_complete_work(pid, &desc, Some(bytes))
                                .is_ok()
                        }
                    } else {
                        crate::drivers::artdrv::op_complete_work(pid, &desc, None).is_ok()
                    }
                }
                drv_op::RESTART_DRIVER => {
                    if let Some(target) = read_in_str(desc.in_ptr, desc.in_len, 128) {
                        let res = if let Some(r) = crate::ui::shell_svc::restart_by_id(&target) {
                            r
                        } else if let Some(r) = crate::task::artand::restart_by_id(&target) {
                            r
                        } else {
                            crate::drivers::artdrv::restart_driver(&target)
                        };
                        match res {
                            Ok(new_pid) => {
                                desc.out_len = new_pid;
                                true
                            }
                            Err(_) => false,
                        }
                    } else {
                        false
                    }
                }
                drv_op::LIST_SERVICES => {
                    let tbl = crate::drivers::artdrv::format_services_table();
                    let cap = (desc.out_cap as usize).min(16 * 1024);
                    let take = tbl.len().min(cap);
                    if take > 0 && !vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                        false
                    } else {
                        if take > 0 {
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    tbl.as_ptr(),
                                    desc.out_ptr as *mut u8,
                                    take,
                                );
                            }
                        }
                        desc.out_len = take as u64;
                        true
                    }
                }
                _ => false,
            };

            if ok {
                unsafe {
                    core::ptr::write_unaligned(arg1 as *mut DrvOpDesc, desc);
                }
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
            frame
        }
        SYS_SHELL_OP => {
            // Any Ring 3 application may register/unregister its own System Tray icon;
            // `OPEN_PATH` requires `PROCESS_SPAWN` (used by Desktop and File Manager);
            // all other shell operations require the privileged `SYSTEM_SHELL` capability.
            let is_tray =
                arg0 == shell_op::TRAY_REGISTER || arg0 == shell_op::TRAY_UNREGISTER;
            if !is_tray {
                if arg0 == shell_op::OPEN_PATH {
                    if !require_cap(
                        crate::security::AppCapabilities::PROCESS_CTRL,
                        "SYS_SHELL_OP::OPEN_PATH",
                    ) {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }
                } else if !require_cap(
                    crate::security::AppCapabilities::SYSTEM_SHELL,
                    "SYS_SHELL_OP",
                ) {
                    f.rax = SYSCALL_ERR;
                    return frame;
                }
            }
            let need = size_of::<ShellOpDesc>();
            if !vmm::is_user_range_accessible(arg1, need, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const ShellOpDesc) };
            let (pid, _, exec_path, _) = crate::task::current_task_meta();
            let read_in_str = |ptr: u64, len: u64, max: usize| -> Option<String> {
                let n = (len as usize).min(max);
                if n == 0 || !vmm::is_user_range_accessible(ptr, n, false) {
                    return None;
                }
                let b = unsafe { core::slice::from_raw_parts(ptr as *const u8, n) };
                core::str::from_utf8(b).ok().map(String::from)
            };
            let write_out_str = |d: &mut ShellOpDesc, text: &str, max_cap: usize| -> bool {
                let cap = (d.out_cap as usize).min(max_cap);
                let take = text.len().min(cap);
                if take > 0 && !vmm::is_user_range_accessible(d.out_ptr, take, true) {
                    return false;
                }
                if take > 0 {
                    unsafe {
                        core::ptr::copy_nonoverlapping(text.as_ptr(), d.out_ptr as *mut u8, take);
                    }
                }
                d.out_len = take as u64;
                true
            };

            let ok = match arg0 {
                shell_op::GET_WORK_AREA => {
                    let (wa, sw, sh, ws) = crate::ui::shell_svc::geometry();
                    desc.a = wa.x;
                    desc.b = wa.y;
                    desc.c = wa.w;
                    desc.d = wa.h;
                    desc.aux0 = sw as u64;
                    desc.aux1 = sh as u64;
                    desc.aux2 = ws as u64;
                    true
                }
                shell_op::GET_ACTIVE_USER => {
                    let u = crate::security::active_user();
                    let line = format!("{}|{}/Desktop|{}", u.username, u.home_dir, u.display_name);
                    write_out_str(&mut desc, &line, 512)
                }
                shell_op::OPEN_PATH => {
                    if let Some(p) = read_in_str(desc.in_ptr, desc.in_len, 384) {
                        crate::ui::shell_svc::queue_action(
                            crate::ui::shell_svc::ShellPendingAction::OpenPath(p),
                        );
                        true
                    } else {
                        false
                    }
                }
                shell_op::OPEN_DESKTOP_MENU => {
                    crate::ui::shell_svc::queue_action(
                        crate::ui::shell_svc::ShellPendingAction::OpenDesktopMenu {
                            x: desc.a,
                            y: desc.b,
                            on_shortcut: (desc.c & 1) != 0,
                            can_edit: (desc.c & 2) != 0,
                            can_open_with: (desc.c & 4) != 0,
                        },
                    );
                    true
                }
                shell_op::REGISTER_DESKTOP => {
                    if exec_path.eq_ignore_ascii_case(crate::ui::shell_svc::DESKTOP_SHELL_PATH) {
                        crate::ui::shell_svc::register_desktop_pid(pid).is_ok()
                    } else {
                        serial_println!(
                            "[SECURITY] Denied PID={} ('{}') REGISTER_DESKTOP from untrusted path",
                            pid,
                            exec_path
                        );
                        false
                    }
                }
                shell_op::GET_DESKTOP_GEN => {
                    let (fs_gen, user_gen, reset_gen) = crate::ui::shell_svc::generations();
                    desc.aux0 = fs_gen;
                    desc.aux1 = user_gen;
                    desc.aux2 = reset_gen;
                    true
                }
                shell_op::LIST_INSTALLED_APPS => {
                    let mut out = String::new();
                    for pkg in crate::task::artapp::installed_apps() {
                        if pkg.manifest.category.eq_ignore_ascii_case("Shell")
                            || pkg.manifest.category.eq_ignore_ascii_case("Diagnostic")
                            || pkg.manifest.category.eq_ignore_ascii_case("CLI")
                            || pkg.manifest.id == "artan.installer"
                            || pkg.manifest.id == crate::ui::shell_svc::DESKTOP_SHELL_ID
                            || pkg.manifest.id == crate::ui::shell_svc::PANEL_SHELL_ID
                        {
                            continue;
                        }
                        let name = pkg.localized_name().replace('|', "/");
                        let id = pkg.manifest.id.replace('|', "/");
                        let cat = pkg.manifest.category.replace('|', "/");
                        let descr = pkg.localized_description().replace('|', "/");
                        out.push_str(&format!("{}|{}|{}|{}|{}\n", pkg.path, name, id, cat, descr));
                    }
                    write_out_str(&mut desc, &out, 16384)
                }
                shell_op::TRIGGER_ACTION => {
                    crate::ui::shell_svc::queue_action(
                        crate::ui::shell_svc::ShellPendingAction::TriggerAction(desc.a),
                    );
                    true
                }
                shell_op::LIST_WINDOWS => {
                    let mut out = String::new();
                    for line in crate::ui::window_snapshot_lines() {
                        out.push_str(&line);
                        out.push('\n');
                    }
                    write_out_str(&mut desc, &out, 8192)
                }
                shell_op::CONTROL_WINDOW => {
                    crate::ui::shell_svc::queue_action(
                        crate::ui::shell_svc::ShellPendingAction::ControlWindow {
                            win_id: desc.a as u32,
                            op: desc.b,
                        },
                    );
                    true
                }
                shell_op::GET_SHELL_STATE => {
                    let snap = crate::ui::shell_svc::format_shell_state_snapshot();
                    write_out_str(&mut desc, &snap, 16384)
                }
                shell_op::SET_REGIONS => {
                    let count = (desc.in_len as usize).min(16);
                    let byte_len = count.saturating_mul(size_of::<ShellRegion>());
                    if count > 0 && !vmm::is_user_range_accessible(desc.in_ptr, byte_len, false) {
                        false
                    } else {
                        let mut regs = alloc::vec::Vec::with_capacity(count);
                        for i in 0..count {
                            let ptr = (desc.in_ptr as *const ShellRegion).wrapping_add(i);
                            regs.push(unsafe { core::ptr::read_unaligned(ptr) });
                        }
                        crate::ui::shell_svc::set_panel_regions(&regs, desc.a != 0, desc.b != 0);
                        true
                    }
                }
                shell_op::SHELL_MUTATE => {
                    if let Some(cmd) = read_in_str(desc.in_ptr, desc.in_len, 512) {
                        crate::ui::shell_svc::queue_action(
                            crate::ui::shell_svc::ShellPendingAction::ShellMutate(cmd),
                        );
                        true
                    } else {
                        false
                    }
                }
                shell_op::SEARCH_FILES => {
                    let q = read_in_str(desc.in_ptr, desc.in_len, 128).unwrap_or_default();
                    let found = crate::ui::shell_svc::search_user_files(&q);
                    write_out_str(&mut desc, &found, 4096)
                }
                shell_op::REGISTER_SHELL => {
                    if exec_path.eq_ignore_ascii_case(crate::ui::shell_svc::PANEL_SHELL_PATH) {
                        crate::ui::shell_svc::register_panel_pid(pid).is_ok()
                    } else {
                        serial_println!(
                            "[SECURITY] Denied PID={} ('{}') REGISTER_SHELL from untrusted path",
                            pid,
                            exec_path
                        );
                        false
                    }
                }
                shell_op::TRAY_REGISTER => {
                    if crate::ui::ipc::window_belongs_to(pid, desc.aux0) {
                        let raw = read_in_str(desc.in_ptr, desc.in_len, 160).unwrap_or_default();
                        let (icon, tip) = raw.split_once('|').unwrap_or((raw.as_str(), ""));
                        crate::ui::shell_svc::register_tray_icon(
                            pid,
                            desc.aux0,
                            icon.trim(),
                            tip.trim(),
                        );
                        true
                    } else {
                        false
                    }
                }
                shell_op::TRAY_UNREGISTER => {
                    crate::ui::shell_svc::unregister_tray_icon(pid, desc.aux0);
                    true
                }
                shell_op::HIT_TEST_WINDOW => {
                    desc.a = if crate::ui::shell_svc::has_visible_window_at(desc.a, desc.b) {
                        1
                    } else {
                        0
                    };
                    true
                }
                _ => false,
            };

            if ok {
                unsafe {
                    core::ptr::write_unaligned(arg1 as *mut ShellOpDesc, desc);
                }
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
            frame
        }
        SYS_DIALOG => {
            let need = size_of::<SysDialogDesc>();
            if !vmm::is_user_range_accessible(arg1, need, true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const SysDialogDesc) };
            let pid = crate::task::current_pid();
            let read_str = |ptr: u64, len: u64, max: usize| -> String {
                let n = (len as usize).min(max);
                if n == 0 || !vmm::is_user_range_accessible(ptr, n, false) {
                    return String::new();
                }
                let b = unsafe { core::slice::from_raw_parts(ptr as *const u8, n) };
                core::str::from_utf8(b).map(String::from).unwrap_or_default()
            };
            let ok = match arg0 {
                dialog_op::OPEN => {
                    if !crate::ui::ipc::window_belongs_to(pid, desc.win_handle) {
                        false
                    } else {
                        use crate::ui::dialog::{DialogRequest, DialogTone, FileDialogMode};
                        let tone = match desc.tone {
                            1 => DialogTone::Warning,
                            2 => DialogTone::Error,
                            3 => DialogTone::Question,
                            4 => DialogTone::Security,
                            _ => DialogTone::Info,
                        };
                        let title = read_str(desc.title_ptr, desc.title_len, 160);
                        let body = read_str(desc.body_ptr, desc.body_len, 512);
                        let init = read_str(desc.init_ptr, desc.init_len, 4096);
                        let tag = format!("app_{}", desc.tag);
                        let req = match desc.kind {
                            dialog_kind::CONFIRM => DialogRequest::Confirm {
                                tag,
                                tone,
                                title,
                                body,
                                ok_label: if init.is_empty() {
                                    crate::i18n::tr("common.ok", "OK")
                                } else {
                                    init
                                },
                            },
                            dialog_kind::INPUT => DialogRequest::Input {
                                tag,
                                tone,
                                title,
                                prompt: body,
                                initial: init,
                                password: desc.color_rgb != 0,
                                ok_label: crate::i18n::tr("common.ok", "OK"),
                            },
                            dialog_kind::FILE_OPEN => DialogRequest::File {
                                tag,
                                mode: FileDialogMode::Open,
                                title,
                                initial_dir: if body.is_empty() {
                                    crate::security::active_user().home_dir
                                } else {
                                    body
                                },
                                initial_name: init,
                            },
                            dialog_kind::FILE_SAVE => DialogRequest::File {
                                tag,
                                mode: FileDialogMode::SaveAs,
                                title,
                                initial_dir: if body.is_empty() {
                                    crate::security::active_user().home_dir
                                } else {
                                    body
                                },
                                initial_name: init,
                            },
                            dialog_kind::ADMIN_AUTH => DialogRequest::AdminAuth {
                                tag,
                                title: if title.is_empty() {
                                    crate::i18n::tr("uac.title", "Administrator Authentication")
                                } else {
                                    title
                                },
                                prompt: if body.is_empty() {
                                    if crate::security::admin_auth_mode()
                                        == crate::security::AdminAuthMode::Confirm
                                    {
                                        crate::i18n::tr(
                                            "uac.confirm_prompt",
                                            "Allow this operation to proceed with administrator privileges?",
                                        )
                                    } else {
                                        crate::i18n::tr(
                                            "uac.prompt",
                                            "Enter Administrator password to continue:",
                                        )
                                    }
                                } else {
                                    body
                                },
                                app_name: init,
                            },
                            dialog_kind::COLOR_PICKER => DialogRequest::ColorPicker {
                                tag,
                                title: if title.is_empty() {
                                    crate::i18n::tr("dialog.color_picker", "Select Color")
                                } else {
                                    title
                                },
                                initial_rgb: desc.color_rgb & 0x00FF_FFFF,
                            },
                            dialog_kind::PROPERTIES => DialogRequest::Properties {
                                tag,
                                path: body,
                            },
                            dialog_kind::OPEN_WITH => DialogRequest::OpenWith {
                                tag,
                                path: body,
                            },
                            dialog_kind::DELETE_CONFIRM => DialogRequest::DeleteConfirm {
                                tag,
                                title,
                                body,
                                paths: init
                                    .lines()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(String::from)
                                    .collect(),
                                permanent: desc.color_rgb != 0,
                            },
                            _ => DialogRequest::Message {
                                tag,
                                tone,
                                title,
                                body,
                            },
                        };
                        crate::ui::request_remote_dialog(req, desc.win_handle, desc.tag);
                        true
                    }
                }
                dialog_op::TAKE_RESULT => {
                    if let Some((tag, accepted, color_rgb, text)) =
                        crate::ui::ipc::take_dialog_result(pid, desc.win_handle)
                    {
                        desc.tag = tag;
                        desc.accepted = if accepted { 1 } else { 0 };
                        desc.color_rgb = color_rgb;
                        let cap = (desc.out_cap as usize).min(1024);
                        let take = text.len().min(cap);
                        if take > 0 && vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    text.as_ptr(),
                                    desc.out_ptr as *mut u8,
                                    take,
                                );
                            }
                            desc.out_len = take as u64;
                        } else {
                            desc.out_len = 0;
                        }
                        true
                    } else {
                        false
                    }
                }
                dialog_op::TAKE_OPEN_ARGS => {
                    if let Some(args) = crate::ui::ipc::take_open_args(pid, desc.win_handle) {
                        let cap = (desc.out_cap as usize).min(1024);
                        let take = args.len().min(cap);
                        if take > 0 && vmm::is_user_range_accessible(desc.out_ptr, take, true) {
                            unsafe {
                                core::ptr::copy_nonoverlapping(
                                    args.as_ptr(),
                                    desc.out_ptr as *mut u8,
                                    take,
                                );
                            }
                            desc.out_len = take as u64;
                        } else {
                            desc.out_len = 0;
                        }
                        true
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if ok {
                unsafe {
                    core::ptr::write_unaligned(arg1 as *mut SysDialogDesc, desc);
                }
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
            frame
        }
        SYS_INPUT_POLL => {
            if !vmm::is_user_range_accessible(arg1, size_of::<RawInputState>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let pid = crate::task::current_pid();
            if !crate::ui::ipc::window_belongs_to(pid, arg0) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let state = if crate::ui::ipc::focused_ipc_handle() == Some(arg0) {
                let (keys_lo, keys_hi) = crate::drivers::keyboard::raw_key_state();
                let (mouse_dx, mouse_dy) = crate::drivers::mouse::take_raw_deltas();
                RawInputState {
                    keys_lo,
                    keys_hi,
                    mouse_dx,
                    mouse_dy,
                    mouse_buttons: crate::drivers::mouse::buttons_mask() as u32,
                    pointer_locked: if crate::drivers::mouse::is_pointer_locked() {
                        1
                    } else {
                        0
                    },
                }
            } else {
                RawInputState::default()
            };
            unsafe {
                core::ptr::write_unaligned(arg1 as *mut RawInputState, state);
            }
            f.rax = 0;
            frame
        }
        SYS_FS_OP => {
            if !vmm::is_user_range_accessible(arg1, size_of::<FsOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const FsOpDesc) };

            // Async file operation job control / status / submit may have `path_len == 0`
            match arg0 {
                fs_op::JOB_STATUS => {
                    desc.node_kind = crate::fs::fileops::active_count();
                    desc.total_size = crate::fs::fileops::completed_gen();
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut FsOpDesc, desc);
                    }
                    f.rax = 0;
                    return frame;
                }
                fs_op::JOB_CTL => {
                    let (_, caller_app_id, _) = crate::task::current_task_security();
                    let trusted_shell = caller_app_id == "artan.shell"
                        || caller_app_id == "artan.filemanager"
                        || caller_app_id == "artan.desktop";
                    if !trusted_shell
                        && !require_cap(
                            crate::security::AppCapabilities::STORAGE_WRITE,
                            "SYS_FS_OP::JOB_CTL",
                        )
                    {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }
                    f.rax = if crate::fs::fileops::control_job(desc.offset, desc.flags) {
                        0
                    } else {
                        SYSCALL_ERR
                    };
                    return frame;
                }
                fs_op::JOB_SUBMIT => {
                    let Some(kind) = crate::fs::fileops::FileOpKind::from_u32(desc.flags) else {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    };
                    let blen = (desc.buf_len as usize).min(16384);
                    if blen == 0 || !vmm::is_user_range_accessible(desc.buf_ptr, blen, false) {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }
                    let src_bytes =
                        unsafe { core::slice::from_raw_parts(desc.buf_ptr as *const u8, blen) };
                    let Ok(src_str) = core::str::from_utf8(src_bytes) else {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    };
                    let sources: alloc::vec::Vec<String> = src_str
                        .lines()
                        .map(|l| l.trim())
                        .filter(|l| !l.is_empty())
                        .map(String::from)
                        .collect();
                    if sources.is_empty() {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }

                    let dlen = (desc.path_len as usize).min(256);
                    let dest_dir = if dlen > 0 {
                        if !vmm::is_user_range_accessible(desc.path_ptr, dlen, false) {
                            f.rax = SYSCALL_ERR;
                            return frame;
                        }
                        let db = unsafe {
                            core::slice::from_raw_parts(desc.path_ptr as *const u8, dlen)
                        };
                        let Ok(ds) = core::str::from_utf8(db) else {
                            f.rax = SYSCALL_ERR;
                            return frame;
                        };
                        String::from(ds)
                    } else {
                        String::new()
                    };

                    if matches!(
                        kind,
                        crate::fs::fileops::FileOpKind::Copy
                            | crate::fs::fileops::FileOpKind::Move
                            | crate::fs::fileops::FileOpKind::Trash
                    ) {
                        if dest_dir.is_empty()
                            || !require_write_path(&dest_dir, "SYS_FS_OP::JOB_SUBMIT")
                        {
                            f.rax = SYSCALL_ERR;
                            return frame;
                        }
                    }
                    if matches!(
                        kind,
                        crate::fs::fileops::FileOpKind::Move
                            | crate::fs::fileops::FileOpKind::Delete
                            | crate::fs::fileops::FileOpKind::Trash
                    ) {
                        for s in &sources {
                            if !require_write_path(s, "SYS_FS_OP::JOB_SUBMIT") {
                                f.rax = SYSCALL_ERR;
                                return frame;
                            }
                        }
                    }

                    match crate::fs::fileops::submit_job(kind, sources, dest_dir) {
                        Ok(job_id) => {
                            desc.offset = job_id;
                            unsafe {
                                core::ptr::write_unaligned(arg1 as *mut FsOpDesc, desc);
                            }
                            f.rax = job_id;
                        }
                        Err(_) => f.rax = SYSCALL_ERR,
                    }
                    return frame;
                }
                _ => {}
            }

            let p1_len = (desc.path_len as usize).min(256);
            if p1_len == 0 || !vmm::is_user_range_accessible(desc.path_ptr, p1_len, false) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let p1_bytes = unsafe { core::slice::from_raw_parts(desc.path_ptr as *const u8, p1_len) };
            let Ok(path1) = core::str::from_utf8(p1_bytes) else {
                f.rax = SYSCALL_ERR;
                return frame;
            };

            match arg0 {
                fs_op::STAT => match crate::fs::stat(path1, false) {
                    Ok(meta) => {
                        desc.total_size = meta.size;
                        desc.node_kind = match meta.kind {
                            VfsNodeKind::File => 1,
                            VfsNodeKind::Directory => 2,
                            VfsNodeKind::Symlink => 3,
                        };
                        desc.mode = meta.mode as u32;
                        desc.offset = match crate::fs::modified_timestamp(path1) {
                            Some((yr, mo, da, hr, mi, _sc)) => {
                                ((yr as u64) << 32)
                                    | ((mo as u64) << 24)
                                    | ((da as u64) << 16)
                                    | ((hr as u64) << 8)
                                    | (mi as u64)
                            }
                            None => 0,
                        };
                        unsafe {
                            core::ptr::write_unaligned(arg1 as *mut FsOpDesc, desc);
                        }
                        f.rax = 0;
                    }
                    Err(_) => f.rax = SYSCALL_ERR,
                },
                fs_op::RENAME => {
                    let p2_len = (desc.path2_len as usize).min(256);
                    if p2_len == 0
                        || !vmm::is_user_range_accessible(desc.path2_ptr, p2_len, false)
                    {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }
                    let p2_bytes = unsafe {
                        core::slice::from_raw_parts(desc.path2_ptr as *const u8, p2_len)
                    };
                    let Ok(path2) = core::str::from_utf8(p2_bytes) else {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    };
                    if !require_write_path(path1, "SYS_FS_OP::RENAME")
                        || !require_write_path(path2, "SYS_FS_OP::RENAME")
                    {
                        f.rax = SYSCALL_ERR;
                    } else if crate::fs::rename(path1, path2).is_ok() {
                        f.rax = 0;
                    } else {
                        f.rax = SYSCALL_ERR;
                    }
                }
                fs_op::READ_RANGE => {
                    if is_sensitive_auth_path(path1) && !crate::security::can_write_system() {
                        CAP_DENIALS.fetch_add(1, Ordering::Relaxed);
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }
                    let cap = (desc.buf_len as usize).min(4 * 1024 * 1024);
                    if cap > 0 && !vmm::is_user_range_accessible(desc.buf_ptr, cap, true) {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }
                    let out_slice = if cap > 0 {
                        unsafe { core::slice::from_raw_parts_mut(desc.buf_ptr as *mut u8, cap) }
                    } else {
                        &mut []
                    };
                    match crate::fs::read_file_range(path1, desc.offset as usize, out_slice) {
                        Ok((n, total)) => {
                            desc.buf_len = n as u64;
                            desc.total_size = total as u64;
                            unsafe {
                                core::ptr::write_unaligned(arg1 as *mut FsOpDesc, desc);
                            }
                            f.rax = n as u64;
                        }
                        Err(_) => f.rax = SYSCALL_ERR,
                    }
                }
                fs_op::WRITE_CHUNK => {
                    let len = (desc.buf_len as usize).min(4 * 1024 * 1024);
                    if len > 0 && !vmm::is_user_range_accessible(desc.buf_ptr, len, false) {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }
                    if !require_write_path(path1, "SYS_FS_OP::WRITE_CHUNK") {
                        f.rax = SYSCALL_ERR;
                        return frame;
                    }
                    let in_slice = if len > 0 {
                        unsafe { core::slice::from_raw_parts(desc.buf_ptr as *const u8, len) }
                    } else {
                        &[]
                    };
                    let trunc = (desc.flags & 1) != 0;
                    match crate::fs::write_file_chunk(
                        path1,
                        desc.offset as usize,
                        in_slice,
                        desc.total_size as usize,
                        trunc,
                    ) {
                        Ok(()) => f.rax = len as u64,
                        Err(_) => f.rax = SYSCALL_ERR,
                    }
                }
                _ => f.rax = SYSCALL_ERR,
            }
            frame
        }
        SYS_CAMERA_OP => {
            if arg0 != camera_op::STATUS {
                let (_, _, caps) = crate::task::current_task_security();
                if !caps.has(crate::security::AppCapabilities::CAMERA)
                    && !caps.has(crate::security::AppCapabilities::VIDEO_CAPTURE)
                    && !require_cap(crate::security::AppCapabilities::CAMERA, "SYS_CAMERA_OP")
                {
                    f.rax = SYSCALL_ERR;
                    return frame;
                }
            }
            if !vmm::is_user_range_accessible(arg1, size_of::<CameraOpDesc>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let mut desc = unsafe { core::ptr::read_unaligned(arg1 as *const CameraOpDesc) };
            let write_text = |d: &mut CameraOpDesc, s: &str| {
                let cap = (d.out_text_cap as usize).min(256);
                let take = s.len().min(cap);
                if take > 0 && vmm::is_user_range_accessible(d.out_text_ptr, take, true) {
                    unsafe {
                        core::ptr::copy_nonoverlapping(
                            s.as_ptr(),
                            d.out_text_ptr as *mut u8,
                            take,
                        );
                    }
                    d.out_text_len = take as u64;
                } else {
                    d.out_text_len = 0;
                }
            };
            let ok = match arg0 {
                camera_op::STATUS => {
                    let s = crate::drivers::camera::snapshot();
                    desc.width = s.width;
                    desc.height = s.height;
                    desc.fps = s.fps;
                    desc.frame_seq = s.frame_seq;
                    desc.filter_id = s.filter_id;
                    desc.res_mode = s.res_mode;
                    desc.rec_frames = s.rec_frames;
                    desc.rec_elapsed_ms = s.rec_elapsed_ms;
                    desc.flags = (if s.driver_ready { 1 } else { 0 })
                        | (if s.hw_uvc { 2 } else { 0 })
                        | (if s.streaming { 4 } else { 0 })
                        | (if s.recording { 8 } else { 0 })
                        | (if s.mirror_x { 16 } else { 0 });
                    let dn = s.device_name.as_bytes();
                    let n = dn.len().min(desc.device_name.len());
                    desc.device_name.fill(0);
                    desc.device_name[..n].copy_from_slice(&dn[..n]);
                    desc.device_name_len = n as u32;
                    write_text(&mut desc, &s.last_saved_path);
                    true
                }
                camera_op::OPEN => {
                    crate::drivers::camera::open_session();
                    true
                }
                camera_op::CLOSE => {
                    crate::drivers::camera::close_session();
                    true
                }
                camera_op::GRAB_FRAME => {
                    let cap_px = (desc.out_pixels_cap as usize).min(640 * 480);
                    let byte_len = cap_px.saturating_mul(4);
                    if cap_px == 0
                        || desc.out_pixels_ptr == 0
                        || !vmm::is_user_range_accessible(desc.out_pixels_ptr, byte_len, true)
                    {
                        false
                    } else {
                        let out_slice = unsafe {
                            core::slice::from_raw_parts_mut(desc.out_pixels_ptr as *mut u32, cap_px)
                        };
                        match crate::drivers::camera::grab_processed_frame(out_slice) {
                            Ok((w, h, seq)) => {
                                desc.width = w;
                                desc.height = h;
                                desc.frame_seq = seq;
                                true
                            }
                            Err(_) => false,
                        }
                    }
                }
                camera_op::CAPTURE_PHOTO => match crate::drivers::camera::capture_photo() {
                    Ok(path) => {
                        write_text(&mut desc, &path);
                        true
                    }
                    Err(_) => false,
                },
                camera_op::START_VIDEO => crate::drivers::camera::start_video().is_ok(),
                camera_op::STOP_VIDEO => match crate::drivers::camera::stop_video() {
                    Ok(path) => {
                        write_text(&mut desc, &path);
                        true
                    }
                    Err(_) => false,
                },
                camera_op::SET_CONFIG => {
                    crate::drivers::camera::set_config(
                        desc.res_mode,
                        (desc.flags & 16) != 0,
                        desc.filter_id,
                    );
                    true
                }
                _ => false,
            };
            if ok {
                unsafe {
                    core::ptr::write_unaligned(arg1 as *mut CameraOpDesc, desc);
                }
                f.rax = 0;
            } else {
                f.rax = SYSCALL_ERR;
            }
            frame
        }
        SYS_LOCATION_OP => {
            if !vmm::is_user_range_accessible(arg1, size_of::<LocationFix>(), true) {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let app_id = crate::task::current_task_app_id();
            let res = match arg0 {
                loc_op::GET_FIX => crate::drivers::location::query_fix_for_app(&app_id, false),
                loc_op::REFRESH => crate::drivers::location::query_fix_for_app(&app_id, true),
                loc_op::STATUS => Ok(crate::drivers::location::status_for_app(&app_id)),
                _ => Err("Unknown location op"),
            };
            match res {
                Ok(fix) => {
                    unsafe {
                        core::ptr::write_unaligned(arg1 as *mut LocationFix, fix);
                    }
                    f.rax = 0;
                }
                Err(_) => f.rax = SYSCALL_ERR,
            }
            frame
        }
        unknown => {
            serial_println!(
                "[SYSCALL] Unknown syscall {} from PID={}",
                unknown,
                crate::task::current_pid()
            );
            f.rax = SYSCALL_ERR;
            frame
        }
    }
}
