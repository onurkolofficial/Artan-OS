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
//!    with per-process `CR3` isolation and `.artapp` package discovery.
//! 7. **Artan UI Desktop (`ui`):** Enter the double-buffered Artan UI Window Manager.

#![no_std]
#![no_main]

extern crate alloc;

mod arch;
pub mod audio;
pub mod backup;
pub mod constants;
mod crash;
pub mod crypto;
mod drivers;
mod font;
mod framebuffer;
mod fs;
pub mod help;
mod i18n;
pub mod image;
mod io;
mod memory;
pub mod os_detector;
mod recovery;
pub mod script;
mod security;
mod serial;
mod shell;
pub mod store;
mod sync;
mod task;
mod ttf;
mod ui;
pub mod update;
pub mod video;

use core::panic::PanicInfo;

use artan_shared::BootInfo;

use crate::serial::SerialPort;

/// Kernel entry point invoked by `artan-boot` using the System V AMD64 ABI.
#[no_mangle]
pub extern "sysv64" fn kernel_main(boot_info: *const BootInfo) -> ! {
    SerialPort::init();
    serial_println!(
        "[KERNEL] Artan OS {} (Kernel {}, x86_64) entered!",
        artan_shared::ARTAN_OS_VERSION,
        artan_shared::ARTAN_KERNEL_VERSION
    );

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

    // Register GOP framebuffer and UEFI boot environment flags immediately.
    crash::register_framebuffer(info.framebuffer);
    ui::boot_splash::register_framebuffer(info.framebuffer);
    ui::live_welcome::record_boot_info(info.boot_flags, info.other_os_count);
    serial_println!(
        "[BOOT] BootInfo v{} flags=0x{:X} other_os={} live_ram={}KiB",
        info.version,
        info.boot_flags,
        info.other_os_count,
        info.live_disk_len / 1024
    );

    // 1. CPU Descriptor Tables & System Call MSRs.
    let _bp_count = arch::init();

    // 2. Memory Subsystem: PMM + 4-level VMM + Coalescing Kernel Heap (`alloc`).
    let mem_report = memory::init(info);

    // 2a. Early-Boot Embedded Artan Sans TrueType font so Frame #1 of Boot Splash renders
    //     in the real modern system typeface with zero bitmap-to-TTF jump!
    font::init_early();

    // 2b. Phase 15B: Launch early graphical Boot Splash Animation immediately on GOP framebuffer!
    let mut active_fb = info.framebuffer;
    let mut splash = ui::boot_splash::BootSplash::begin(active_fb);
    splash.set_stage(18, "Initializing hardware & storage...");

    // 3. Hardware Peripherals: PIT, PS/2 Keyboard/Mouse, PIC, PCI, AHCI, Net, Audio, CPU/ACPI, GPU, USB.
    drivers::init(info);

    // 3b. Unmask 100 Hz PIT IRQ0 and activate the lock-free 50 FPS background boot spinner so the
    //     rotating ring NEVER freezes during VFS mount, `.artapp`, or `.artdrv` loading!
    arch::enable_interrupts();
    splash.enable_irq_spinner();
    splash.set_stage(36, "Mounting Artan OS filesystem...");

    // 4. Unified Artan OS Root VFS (`/Boot`, `/Artan`, `/Data`, `/System`).
    let fs_report = fs::init();
    let run_boot_selftests = fs::boot_selftests_enabled();
    if run_boot_selftests {
        let _crypto_report = crypto::run_self_tests();
    }
    splash.load_brand_assets();
    drivers::display::load_config();

    // 5. Phase 15A: Resolve Boot Mode (`/Data/System/boot_mode.cfg` or early `F8`/`F9` hotkeys)
    //    and apply saved display resolution BEFORE Boot Animation, System Update & Welcome screens
    //    so every boot/welcome transition renders natively without stride distortion.
    let boot_mode = recovery::init_boot_mode();
    splash.sync_boot_mode(boot_mode);
    if boot_mode == recovery::BootMode::Normal
        && !splash.safe_mode_requested()
        && !splash.recovery_requested()
        && drivers::display::supports_modesetting()
    {
        if let Some((pw, ph)) = drivers::display::saved_preferred_mode() {
            if pw != active_fb.width || ph != active_fb.height {
                splash.disable_irq_spinner();
                if let Ok(new_fb) = drivers::display::set_mode(pw, ph) {
                    active_fb = new_fb;
                    splash.resize(active_fb);
                }
                splash.enable_irq_spinner();
            }
        }
    }

    security::init();
    ui::notifications::init();
    font::init();
    i18n::init();
    if backup::execute_pending_op_at_boot(&mut splash) {
        // Reload restored/factory configuration cleanly before starting Ring 3 scheduler & Desktop.
        security::init();
        font::init();
        i18n::init();
        drivers::display::load_config();
    }
    splash.set_stage(
        56,
        &i18n::tr("boot.stage.sys", "Loading fonts & localization..."),
    );
    drivers::rtc::load_config();
    drivers::keyboard::load_config();
    drivers::net::load_config();
    crypto::x509::init_root_store();
    drivers::audio::load_config();
    drivers::bluetooth::load_config();
    drivers::location::load_config();
    drivers::battery::load_config();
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

    splash.set_stage(
        74,
        &i18n::tr("boot.stage.apps", "Indexing .artapp packages..."),
    );

    // 6. Preemptive Scheduler, Ring 0 worker (`PID 1`), and `.artapp` package discovery.
    task::init();
    if run_boot_selftests {
        let _ = script::self_test();
    }
    task::artand::init_and_start();
    splash.set_stage(
        86,
        &i18n::tr("boot.stage.ready", "Preparing Artan UI Desktop..."),
    );

    // 7. Complete animated pure-black Boot Splash (crisp 350 ms finish after continuous 50 FPS loading,
    //    listening live for F8 Safe Mode / F9 Recovery), run offline System Update if queued, or jump to Recovery!
    if boot_mode != recovery::BootMode::Recovery && !splash.recovery_requested() {
        splash.animate_boot_completion(35);
    }

    if boot_mode == recovery::BootMode::Recovery || splash.recovery_requested() {
        drop(splash);
        let outcome = recovery::run_environment(active_fb);
        if outcome == recovery::RecoveryOutcome::NormalDesktop
            && drivers::display::supports_modesetting()
        {
            if let Some((pw, ph)) = drivers::display::saved_preferred_mode() {
                if pw != active_fb.width || ph != active_fb.height {
                    if let Ok(new_fb) = drivers::display::set_mode(pw, ph) {
                        active_fb = new_fb;
                    }
                }
            }
        }
        let mut welcome = ui::boot_splash::BootSplash::new_blank(active_fb);
        welcome.sync_boot_mode(if outcome == recovery::RecoveryOutcome::SafeDesktop {
            recovery::BootMode::Safe
        } else {
            recovery::BootMode::Normal
        });
        welcome.show_welcome_screen(45);
        drop(welcome);
    } else {
        if splash.safe_mode_requested() {
            recovery::set_safe_mode(true);
        }
        if let Some(upd) = ui::boot_splash::check_pending_update() {
            splash.run_update_sequence(&upd, true);
        }
        if ui::live_welcome::should_show_live_welcome() {
            drop(splash);
            ui::live_welcome::run_live_welcome(active_fb, false);
            if !security::require_login_on_boot() {
                let mut welcome = ui::boot_splash::BootSplash::new_blank(active_fb);
                welcome.show_welcome_screen(35);
            }
        } else {
            if !security::require_login_on_boot() {
                splash.show_welcome_screen(45);
            }
            drop(splash);
        }
    }

    // 7b. Mount any USB Mass Storage drives enumerated during early boot before opening Desktop.
    let _ = fs::poll_hotplug_usb_mounts();

    // 8. Launch the double-buffered Artan UI Graphical Desktop (`PID 0`).
    ui::run_desktop(active_fb);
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
    serial_panic_println!("[KERNEL] PANIC: {}", info);
    crash::show_kernel_panic_screen(info);
}
