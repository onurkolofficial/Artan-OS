//! # System Power Management: Shutdown & Reboot (`kernel/src/arch/power.rs`)
//!
//! Flushes persistent VFS storage and triggers clean machine power-off or warm/cold
//! hardware reset across QEMU (`q35` ICH9 `0x604`, PIIX4 `0xB004`), VirtualBox (`0x4004`),
//! and bare-metal `x86_64` chipsets (`0x64` 8042 reset + `0xCF9` PCI reset control).

use crate::fs;
use crate::io::{inb, io_wait, outb, outw};
use crate::serial_println;

/// Displays the minimal "Shutting down..." transition, flushes dirty disk sectors, and powers off cleanly (`S5` soft-off).
pub fn shutdown() -> ! {
    serial_println!("[POWER] Flushing VFS cache and displaying Shutting down screen...");
    let _ = fs::sync();
    crate::ui::boot_splash::show_power_screen(crate::ui::boot_splash::PowerScreenKind::Shutdown);
    let _ = fs::sync();
    serial_println!("[POWER] Initiating hardware ACPI power-off.");
    shutdown_immediate();
}

/// Immediately powers off the machine without touching VFS/locks (safe for Kernel Recovery Screen).
pub fn shutdown_immediate() -> ! {
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack, preserves_flags));

        // 1. QEMU Q35 (ICH9 LPC) & modern QEMU ACPI PM1a_CNT_BLK (`SLP_TYP = 0`, `SLP_EN = 1 << 13`).
        outw(0x0604, 0x2000);
        io_wait();

        // 2. Older QEMU / Bochs PIIX4 ACPI poweroff port.
        outw(0xB004, 0x2000);
        io_wait();

        // 3. VirtualBox ACPI PM1a poweroff port.
        outw(0x4004, 0x3400);
        io_wait();
    }

    serial_println!("[POWER] System halted. Safe to turn off power.");
    loop {
        unsafe {
            core::arch::asm!("cli; hlt", options(nomem, nostack, preserves_flags));
        }
    }
}

/// Displays the minimal "Restarting..." transition, flushes dirty disk sectors, and resets the CPU / chipset.
pub fn reboot() -> ! {
    serial_println!("[POWER] Flushing VFS cache and displaying Restarting screen...");
    let _ = fs::sync();
    crate::ui::boot_splash::show_power_screen(crate::ui::boot_splash::PowerScreenKind::Reboot);
    let _ = fs::sync();
    serial_println!("[POWER] Initiating hardware system reset...");
    reboot_immediate();
}

/// Immediately resets the CPU / chipset without acquiring VFS locks (safe for Kernel Recovery Screen).
pub fn reboot_immediate() -> ! {
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack, preserves_flags));

        // 1. Standard 8042 PS/2 Keyboard Controller CPU Reset line (`0xFE` to command port `0x64`).
        for _ in 0..1024 {
            if (inb(0x64) & 0x02) == 0 {
                break;
            }
            io_wait();
        }
        outb(0x64, 0xFE);
        io_wait();

        // 2. Intel ICH9 / Q35 PCI Reset Control Register (`0xCF9`: `SYS_RST | RST_CPU = 0x06`).
        let cur = inb(0x0CF9) & !0x06;
        outb(0x0CF9, cur | 0x02);
        io_wait();
        outb(0x0CF9, cur | 0x06);
        io_wait();

        // 3. Guaranteed fallback: load null 0-limit IDTR and trigger `int3` -> CPU Triple Fault reset.
        #[repr(C, packed)]
        struct NullIdtr {
            limit: u16,
            base: u64,
        }
        let null_idtr = NullIdtr { limit: 0, base: 0 };
        core::arch::asm!(
            "lidt [{}]",
            "int3",
            in(reg) &null_idtr,
            options(nostack)
        );
    }

    loop {
        unsafe {
            core::arch::asm!("cli; hlt", options(nomem, nostack, preserves_flags));
        }
    }
}
