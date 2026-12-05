//! # Embedded Ring 3 Self-Test Programs (`kernel/src/task/user.rs`)
//!
//! Spawns small built-in assembly Ring 3 test processes inside their own
//! isolated per-process `CR3` address spaces for boot-time `syscall`/`sysretq`
//! verification and interactive `#GP` privilege-isolation testing (`ring3fault`).

use alloc::vec::Vec;
use core::arch::global_asm;

use artan_shared::HHDM_OFFSET;

use crate::memory::{
    pmm,
    vmm::{self, PAGE_NO_EXECUTE, PAGE_PRESENT, PAGE_SIZE, PAGE_USER, PAGE_WRITABLE},
};
use crate::task::register_user_process;

/// Virtual load address of embedded Ring 3 self-test code inside its private `CR3`.
const TEST_CODE_VIRT: u64 = 0x0000_0000_0040_0000;

/// Virtual base address of the `16 KiB` Ring 3 stack inside its private `CR3`.
const TEST_STACK_BASE: u64 = 0x0000_0000_0041_0000;
const TEST_STACK_PAGES: u64 = 4;

// Position-independent Ring 3 self-test programs.
global_asm!(
    r#"
    .section .rodata

    // Program 1: Ring 3 Syscall/Sysretq Demo (`SYS_GETPID`, `SYS_WRITE`, `SYS_YIELD`, `SYS_EXIT`)
    .balign 16
    .global user_prog_demo_start
    .global user_prog_demo_end
    user_prog_demo_start:
        mov eax, 4
        syscall
        mov r12, rax

        sub rsp, 64
        lea rsi, [rip + 1f]
        mov rdi, rsp
        mov ecx, 45
        rep movsb

        mov rax, r12
        xor edx, edx
        mov ecx, 10
        div rcx
        add al, 0x30
        add dl, 0x30
        mov [rsp + 39], al
        mov [rsp + 40], dl

        mov eax, 1
        mov rdi, rsp
        mov esi, 45
        syscall

        mov eax, 2
        syscall

        add rsp, 64
        mov eax, 60
        xor edi, edi
        syscall
        ud2

    1:
        .ascii "[Ring3] Hello via SYSCALL/SYSRETQ! PID=00 ok\n"
    user_prog_demo_end:

    // Program 2: Ring 3 Privilege Guard Test (`SYS_WRITE` then privileged `cli` -> `#GP`)
    .balign 16
    .global user_prog_fault_start
    .global user_prog_fault_end
    user_prog_fault_start:
        mov eax, 1
        lea rdi, [rip + 2f]
        mov esi, 46
        syscall

        cli
        ud2

    2:
        .ascii "[Ring3] Attempting privileged CLI at CPL=3...\n"
    user_prog_fault_end:
"#
);

extern "C" {
    static user_prog_demo_start: u8;
    static user_prog_demo_end: u8;
    static user_prog_fault_start: u8;
    static user_prog_fault_end: u8;
}

fn rollback_frames(frames: &[u64]) {
    for &phys in frames {
        let _ = pmm::free_frame(phys);
    }
}

/// Maps `code_bytes` into a private `CR3` address space and registers the Ring 3 process.
fn spawn_user_blob(name: &str, code_bytes: &[u8]) -> Result<u64, &'static str> {
    if code_bytes.is_empty() || code_bytes.len() > (PAGE_SIZE as usize) {
        return Err("Ring 3 test blob must fit in one 4 KiB page");
    }

    let mut owned_frames: Vec<u64> = Vec::new();
    let user_cr3 = vmm::create_user_address_space(&mut owned_frames)?;

    let code_phys = match pmm::alloc_frame_zeroed() {
        Some(f) => f,
        None => {
            rollback_frames(&owned_frames);
            return Err("Out of frames for Ring 3 code");
        }
    };
    owned_frames.push(code_phys);

    unsafe {
        let dst = (HHDM_OFFSET + code_phys) as *mut u8;
        core::ptr::copy_nonoverlapping(code_bytes.as_ptr(), dst, code_bytes.len());
    }

    if let Err(e) = vmm::map_user_page_in(
        user_cr3,
        TEST_CODE_VIRT,
        code_phys,
        PAGE_PRESENT | PAGE_USER,
        &mut owned_frames,
    ) {
        rollback_frames(&owned_frames);
        return Err(e);
    }

    let stack_flags = PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER | PAGE_NO_EXECUTE;
    for p in 0..TEST_STACK_PAGES {
        let virt = TEST_STACK_BASE + p * PAGE_SIZE;
        let phys = match pmm::alloc_frame_zeroed() {
            Some(f) => f,
            None => {
                rollback_frames(&owned_frames);
                return Err("Out of frames for Ring 3 stack");
            }
        };
        owned_frames.push(phys);
        if let Err(e) = vmm::map_user_page_in(user_cr3, virt, phys, stack_flags, &mut owned_frames)
        {
            rollback_frames(&owned_frames);
            return Err(e);
        }
    }

    let stack_top = (TEST_STACK_BASE + TEST_STACK_PAGES * PAGE_SIZE) - 8;
    Ok(register_user_process(
        name,
        TEST_CODE_VIRT,
        stack_top,
        0,
        0,
        user_cr3,
        owned_frames,
    ))
}

/// Spawns the built-in Ring 3 `syscall`/`sysretq` demonstration process.
pub fn spawn_demo_user_process(name: &str) -> Result<u64, &'static str> {
    let bytes = unsafe {
        let start = &user_prog_demo_start as *const u8;
        let end = &user_prog_demo_end as *const u8;
        core::slice::from_raw_parts(start, end.offset_from(start) as usize)
    };
    spawn_user_blob(name, bytes)
}

/// Spawns the built-in Ring 3 `#GP` privilege-violation test process.
pub fn spawn_fault_user_process(name: &str) -> Result<u64, &'static str> {
    let bytes = unsafe {
        let start = &user_prog_fault_start as *const u8;
        let end = &user_prog_fault_end as *const u8;
        core::slice::from_raw_parts(start, end.offset_from(start) as usize)
    };
    spawn_user_blob(name, bytes)
}
