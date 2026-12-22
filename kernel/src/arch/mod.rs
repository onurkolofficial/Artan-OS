//! # x86_64 Architecture Layer (`kernel/src/arch/mod.rs`)
//!
//! Coordinates CPU descriptor table initialization (GDT, TSS, IDT), exception
//! self-tests, and CPU interrupt flag management (`sti`, `hlt`).

pub mod gdt;
pub mod idt;
pub mod power;
pub mod syscall;

use crate::serial_println;

/// Initializes GDT, TSS, IDT, and SYSCALL/SYSRET MSRs on the bootstrap processor.
///
/// Leaves hardware interrupts disabled (`IF = 0`) so peripheral drivers can be
/// configured before calling [`enable_interrupts`].
pub fn init() -> u64 {
    gdt::init();
    serial_println!("[ARCH] GDT and 64-bit TSS loaded (Double Fault IST1 ready).");

    idt::init();
    serial_println!("[ARCH] 256-entry IDT loaded.");

    let bp_count = idt::verify_breakpoint_exception();
    serial_println!("[ARCH] Breakpoint self-test passed (count={}).", bp_count);

    syscall::init();
    serial_println!("[ARCH] SYSCALL/SYSRET MSRs configured (EFER.SCE, STAR, LSTAR, FMASK).");
    bp_count
}

/// Enables maskable hardware interrupts on the current CPU core (`sti`).
#[inline]
pub fn enable_interrupts() {
    unsafe {
        core::arch::asm!("sti", options(nomem, nostack, preserves_flags));
    }
}

/// Atomically enables interrupts and halts the CPU until the next interrupt arrives.
#[inline]
pub fn enable_interrupts_and_halt() {
    unsafe {
        core::arch::asm!("sti; hlt", options(nomem, nostack, preserves_flags));
    }
}

/// Temporarily enables interrupts (even when invoked from inside a Ring 0 syscall with `IF=0`),
/// halts until the next timer/IRQ tick so Ring 3 `.artdrv` hardware drivers can run DMA I/O,
/// and then restores the caller's previous `RFLAGS.IF` state.
#[inline]
pub fn yield_for_driver_io() {
    let rflags: u64;
    unsafe {
        core::arch::asm!(
            "pushfq; pop {}",
            out(reg) rflags,
            options(nomem, preserves_flags)
        );
    }
    let was_enabled = (rflags & (1 << 9)) != 0;
    unsafe {
        core::arch::asm!("sti; hlt", options(nomem, nostack, preserves_flags));
    }
    if !was_enabled {
        unsafe {
            core::arch::asm!("cli", options(nomem, nostack, preserves_flags));
        }
    }
}
