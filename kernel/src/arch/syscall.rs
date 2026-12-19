//! # x86_64 System Call Interface (`kernel/src/arch/syscall.rs`)
//!
//! Configures the architectural `SYSCALL`/`SYSRET` MSRs (`IA32_EFER.SCE`,
//! `IA32_STAR`, `IA32_LSTAR`, `IA32_FMASK`) and implements the low-level
//! Ring 3 -> Ring 0 entry trampoline (`syscall_entry`) and Rust dispatcher.
//!
//! ## Artan OS Syscall ABI v1 (`extern "sysv64"` register convention)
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
    SYSCALL_ERR, SYS_BRK, SYS_CLIPBOARD_GET, SYS_CLIPBOARD_SET, SYS_DND_BEGIN, SYS_DND_TAKE_DROP,
    SYS_EXEC_SHELL, SYS_EXIT, SYS_GETPID, SYS_GET_DATETIME, SYS_GET_EXEC_PATH, SYS_GET_GLYPH,
    SYS_GET_LOCALE, SYS_GET_SYSINFO, SYS_GET_THEME, SYS_INSTALL_APP, SYS_KILL_TASK, SYS_LIST_DIR,
    SYS_LIST_LOCALES, SYS_LIST_TASKS, SYS_MKDIR, SYS_POLL_CONSOLE, SYS_QUERY_HW, SYS_READ_FILE,
    SYS_REMOVE, SYS_REPORT_CRASH, SYS_SHM_CREATE, SYS_SHM_MAP, SYS_SHM_UNMAP, SYS_SLEEP_MS,
    SYS_SPAWN_APP, SYS_SYNC, SYS_SYS_CONFIG, SYS_TRANSLATE, SYS_UPTIME_MS, SYS_WIN_CLOSE,
    SYS_WIN_CREATE, SYS_WIN_POLL_EVENT, SYS_WIN_PRESENT, SYS_WIN_SET_TITLE, SYS_WRITE,
    SYS_WRITE_FILE, SYS_YIELD,
};
use artan_shared::{
    RtcDateTime, SharedGlyphMetrics, SharedThemeInfo, SystemInfoSnapshot, WinCreateDesc, WinEvent,
};

use crate::arch::gdt::KERNEL_CODE_SELECTOR;
use crate::arch::idt::InterruptFrame;
use crate::drivers::{rtc, timer};
use crate::fs::VfsNodeKind;
use crate::memory::vmm;
use crate::serial_println;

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

/// Clear Trap (`TF`), Interrupt (`IF`), and Direction (`DF`) flags upon entering Ring 0.
const SYSCALL_RFLAGS_MASK: u64 = (1 << 8) | (1 << 9) | (1 << 10);

/// Maximum bytes accepted in a single `SYS_WRITE` call.
const MAX_SYS_WRITE_LEN: usize = 512;

/// Kernel stack top of the currently running task, loaded on `syscall` entry.
#[no_mangle]
static mut SYSCALL_KERNEL_RSP: u64 = 0;

/// Scratch slot holding User `RSP` briefly while `IF == 0` at `syscall_entry`.
#[no_mangle]
static mut SYSCALL_USER_RSP_SCRATCH: u64 = 0;

/// Total count of Ring 3 system calls serviced since boot.
static SYSCALL_COUNT: AtomicU64 = AtomicU64::new(0);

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
        // Interrupts are disabled here by hardware via IA32_FMASK (IF=0, DF=0, TF=0).
        mov [rip + SYSCALL_USER_RSP_SCRATCH], rsp
        mov rsp, [rip + SYSCALL_KERNEL_RSP]

        // Push synthetic `iretq`-compatible frame header matching `InterruptFrame`:
        push 0x1b                                       // ss  (USER_DATA_SELECTOR)
        push qword ptr [rip + SYSCALL_USER_RSP_SCRATCH] // rsp (User RSP)
        push r11                                        // rflags (saved by syscall)
        push 0x23                                       // cs  (USER_CODE_SELECTOR)
        push rcx                                        // rip (saved by syscall)
        push 0                                          // error_code
        push 0x80                                       // vector (syscall marker)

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

/// Programs `IA32_EFER.SCE`, `IA32_STAR`, `IA32_LSTAR`, and `IA32_FMASK` on the BSP.
pub fn init() {
    unsafe {
        // 1. Enable `syscall` / `sysret` instructions in IA32_EFER.
        let efer = rdmsr(MSR_EFER);
        wrmsr(MSR_EFER, efer | EFER_SCE);

        // 2. Configure STAR (must set RPL=3 -> `0x0013` in bits 48..63 for real AMD64 CPUs!):
        //    - Bits 32..47 = 0x0008 (SYSCALL loads CS=0x08, SS=0x10)
        //    - Bits 48..63 = 0x0013 (SYSRETQ loads SS=0x0013+8=0x1B, CS=(0x0013+16)|3=0x23)
        let star: u64 = ((0x0013u64) << 48) | ((KERNEL_CODE_SELECTOR as u64) << 32);
        wrmsr(MSR_STAR, star);

        // 3. Point LSTAR at our assembly `syscall_entry` trampoline and set FMASK.
        wrmsr(MSR_LSTAR, syscall_entry as *const () as u64);
        wrmsr(MSR_FMASK, SYSCALL_RFLAGS_MASK);
    }
}

/// Updates the kernel stack top loaded into `RSP` on the next Ring 3 `syscall`.
#[inline]
pub fn set_kernel_rsp(rsp0: u64) {
    unsafe {
        SYSCALL_KERNEL_RSP = rsp0;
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
        SYS_YIELD => {
            f.rax = 0;
            crate::task::schedule_yield(frame)
        }
        SYS_SLEEP_MS => {
            let ticks = ((arg0.saturating_add(9)) / 10).max(1);
            f.rax = 0;
            crate::task::sleep_current_task(frame, ticks)
        }
        SYS_GETPID => {
            f.rax = crate::task::current_pid();
            frame
        }
        SYS_UPTIME_MS => {
            f.rax = timer::ticks() * (1000 / timer::TIMER_HZ);
            frame
        }
        SYS_READ_FILE => {
            let path_len = (arg1 as usize).min(256);
            let out_cap = (arg3 as usize).min(1024 * 1024);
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
            let data_len = (arg3 as usize).min(1024 * 1024);
            if !vmm::is_user_range_accessible(arg0, path_len, false)
                || !vmm::is_user_range_accessible(arg2, data_len, false)
            {
                f.rax = SYSCALL_ERR;
                return frame;
            }
            let path_bytes = unsafe { core::slice::from_raw_parts(arg0 as *const u8, path_len) };
            let data_bytes = unsafe { core::slice::from_raw_parts(arg2 as *const u8, data_len) };
            match core::str::from_utf8(path_bytes) {
                Ok(path_str) => match crate::fs::write_file(path_str, data_bytes) {
                    Ok(()) => f.rax = data_len as u64,
                    Err(_) => f.rax = SYSCALL_ERR,
                },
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
                Ok(path_str) => match crate::fs::create_dir(path_str) {
                    Ok(()) => f.rax = 0,
                    Err(_) => f.rax = SYSCALL_ERR,
                },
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
                Ok(path_str) => match crate::fs::remove(path_str) {
                    Ok(()) => f.rax = 0,
                    Err(_) => f.rax = SYSCALL_ERR,
                },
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
                out.push_str(&format!(
                    "{}|R{}|{}|{}|{}\n",
                    t.pid, t.ring, t.cpu_ticks, st, t.name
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
            f.rax = if crate::task::kill_pid(arg0) {
                0
            } else {
                SYSCALL_ERR
            };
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
                    // Tab 0: CPU & Power
                    let c = crate::drivers::cpu::info();
                    let bat = crate::drivers::battery::snapshot();
                    out.push_str(&format!("CPU Vendor: {}\n", c.vendor));
                    out.push_str(&format!("CPU Brand: {}\n", c.brand));
                    out.push_str(&format!(
                        "Cores: {} logical | APIC={} | AVX={} | SSE2={}\n",
                        c.logical_cores, c.has_apic, c.has_avx, c.has_sse2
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
                    let vol = crate::drivers::audio::volume();
                    let muted = crate::drivers::audio::is_muted();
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
                    out.push_str(&format!(
                        "Audio: Intel HDA | Volume={}% | Muted={}\n",
                        vol,
                        if muted { "Yes" } else { "No" }
                    ));
                }
                2 => {
                    // Tab 2: Display & GPU
                    let d = crate::drivers::display::snapshot();
                    out.push_str(&format!(
                        "Display: {}x{} @ {}Hz | Brightness={}% | NightLight={}\n",
                        d.width,
                        d.height,
                        d.refresh_hz,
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
                    out.push_str(&format!(
                        "Input: PS/2 Keyboard ({}) + IntelliMouse Wheel\n",
                        crate::drivers::keyboard::layout().display_name()
                    ));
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
                            "[USB] {} ({}) v{}.{:02x} {} ports @{}\n",
                            u.kind, u.vendor, u.hci_version.0, u.hci_version.1, u.max_ports, u.pci_addr
                        ));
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
            let theme = crate::ui::theme::current_theme_mode();
            let pmode = crate::ui::panel::current_mode();
            let pfloat = crate::ui::panel::is_floating();
            let dmode = crate::ui::panel::current_dock_mode();
            let dwidth = crate::ui::panel::current_dock_width();
            let dalign = crate::ui::panel::current_dock_align();
            let user = crate::security::active_user();
            let pwr = crate::drivers::battery::snapshot();
            let out = format!(
                "theme={}\npanel={}\nfloating={}\ndock={}\ndock_width={}\ndock_align={}\nblur={}\nalpha={}\npanel_blur={}\npanel_alpha={}\nwindow_blur={}\nwindow_alpha={}\nlauncher_blur={}\nlauncher_alpha={}\nshadow={}\nradius={}\npower_profile={}\npower_saver={}\nlang={}\nlang_name={}\nkbd={}\nfont={}\nuser={}\nrole={}\nboot_login={}\nsession={}\nvolume={}\nbrightness={}\ncwd={}\n",
                theme.as_cfg_str(),
                pmode.as_cfg_str(),
                pfloat,
                dmode.as_cfg_str(),
                dwidth.as_cfg_str(),
                dalign.as_cfg_str(),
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
                pwr.profile.slug(),
                pwr.profile == crate::drivers::battery::PowerProfile::PowerSaver,
                crate::i18n::active_code(),
                crate::i18n::active_name(),
                crate::drivers::keyboard::layout().display_name(),
                crate::font::active_font_name(),
                user.username,
                user.role.label(),
                crate::security::require_login_on_boot(),
                crate::security::session_state().as_str(),
                crate::drivers::audio::volume(),
                crate::drivers::display::snapshot().brightness,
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
            let cmd_len = (arg1 as usize).min(512);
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
        SYS_EXIT => {
            let exit_code = arg0 as i32;
            crate::task::exit_current_task_from_frame(frame, exit_code)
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
