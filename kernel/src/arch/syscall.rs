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
    SYSCALL_ERR, SYS_EXIT, SYS_GETPID, SYS_GET_DATETIME, SYS_LIST_DIR, SYS_MKDIR, SYS_READ_FILE,
    SYS_REMOVE, SYS_SLEEP_MS, SYS_SYNC, SYS_UPTIME_MS, SYS_WRITE, SYS_WRITE_FILE, SYS_YIELD,
};
use artan_shared::RtcDateTime;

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
            let out_cap = (arg3 as usize).min(64 * 1024);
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
            let data_len = (arg3 as usize).min(64 * 1024);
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
