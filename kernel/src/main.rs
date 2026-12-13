//! # Artan OS Kernel (`artan-kernel`)
//!
//! 64-bit bare-metal kernel for Artan OS targeting `x86_64-unknown-none` and
//! linked into the higher-half virtual address space (`0xFFFFFFFF80000000+`).
//!
//! ## Boot & Initialization Pipeline (Phases 0 -> 5C)
//! 1. **Serial & Handoff:** Initialize COM1 (`0x3F8`) and validate `BootInfo`.
//! 2. **CPU Architecture (`arch`):** Load GDT, 64-bit TSS (`RSP0` + `IST1`),
//!    256-entry IDT (`#BP` verified), and `SYSCALL`/`SYSRETQ` MSRs.
//! 3. **Memory (`memory`):** Initialize Bitmap PMM, 4-level VMM (unmapping low
//!    boot identity entries), and the `32 MiB`-capable Coalescing Kernel Heap.
//! 4. **Peripherals (`drivers`):** Configure `100 Hz` PIT, PS/2 Keyboard (`IRQ1`),
//!    PS/2 Auxiliary Mouse (`IRQ12`), dual 8259A PIC, and PCI AHCI SATA DMA.
//! 5. **Filesystem (`fs`):** Mount the unified Artan OS `/` Overlay VFS
//!    (`/Boot`, `/Artan`, `/Data`, `/System`).
//! 6. **Multitasking (`task`):** Start the preemptive Round-Robin scheduler
//!    with per-process `CR3` isolation and launch `/Artan/Apps/hello.elf`.
//! 7. **Artan UI Desktop (`ui`):** Enter the double-buffered Artan UI Window Manager.

#![no_std]
#![no_main]

extern crate alloc;

mod arch;
mod crash;
mod drivers;
mod font;
mod framebuffer;
mod fs;
mod i18n;
mod io;
mod memory;
mod security;
mod serial;
mod shell;
mod sync;
mod task;
mod ttf;
mod ui;

use core::panic::PanicInfo;

use artan_shared::BootInfo;

use crate::serial::SerialPort;

/// Kernel entry point invoked by `artan-boot` using the System V AMD64 ABI.
#[no_mangle]
pub extern "sysv64" fn kernel_main(boot_info: *const BootInfo) -> ! {
    SerialPort::init();
    serial_println!("[KERNEL] Artan OS 64-bit kernel entered!");

    if boot_info.is_null() {
        serial_println!("[KERNEL] FATAL: BootInfo pointer is null");
        halt_forever();
    }

    let info = unsafe { &*boot_info };
    if !info.is_valid() {
        serial_println!(
            "[KERNEL] FATAL: Invalid BootInfo magic=0x{:x} version={}",
            info.magic,
            info.version
        );
        halt_forever();
    }

    // Register GOP framebuffer immediately for Tier 1 zero-alloc Kernel Recovery Screen.
    crash::register_framebuffer(info.framebuffer);

    // 1. CPU Descriptor Tables & System Call MSRs.
    let _bp_count = arch::init();

    // 2. Memory Subsystem: PMM + 4-level VMM + Coalescing Kernel Heap (`alloc`).
    let mem_report = memory::init(info);

    // 3. Hardware Peripherals: PIT, PS/2 Keyboard/Mouse, PIC, PCI, AHCI, Net, Audio, CPU/ACPI, GPU, USB.
    drivers::init(info);

    // 4. Unified Artan OS Root VFS (`/Boot`, `/Artan`, `/Data`, `/System`).
    let fs_report = fs::init();
    security::init();
    font::init();
    i18n::init();
    drivers::rtc::load_config();
    drivers::keyboard::load_config();
    drivers::net::load_config();
    drivers::audio::load_config();
    drivers::bluetooth::load_config();
    drivers::battery::load_config();
    drivers::display::load_config();
    serial_println!(
        "[BOOTCHK] Mem(free={}, heap={}KiB, low_clr={}, ok={}) | VFS(mounted={}, rw={}, type={}, label='{}', ok={})",
        mem_report.pmm.free_frames,
        mem_report.heap.total_bytes / 1024,
        mem_report.unmapped_low_pml4,
        mem_report.selftest_passed,
        fs_report.fat_mounted,
        fs_report.fat_writable,
        fs_report.fat_kind_str,
        fs_report.fat_label,
        fs_report.selftest_passed
    );

    // 5. Preemptive Scheduler, Ring 0 worker (`PID 1`), and boot Ring 3 ELF64 (`PID 2`).
    task::init();

    // 6. Launch the double-buffered Artan UI Graphical Desktop (`PID 0`).
    ui::run_desktop(info.framebuffer);
}

/// Halts the current CPU core indefinitely with interrupts disabled.
#[inline(always)]
fn halt_forever() -> ! {
    loop {
        unsafe {
            core::arch::asm!("cli; hlt", options(nomem, nostack, preserves_flags));
        }
    }
}

/// Panic handler required for `#![no_std]` kernel binaries.
#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    serial_println!("[KERNEL] PANIC: {}", info);
    crash::show_kernel_panic_screen(info);
}
