//! # Dual 8259A Programmable Interrupt Controller (`kernel/src/drivers/pic.rs`)
//!
//! Remaps legacy ISA hardware IRQs (`IRQ 0..15`) from their BIOS/UEFI defaults
//! onto CPU interrupt vectors `32..=47` so they do not collide with `x86_64`
//! architectural exceptions (`0..=31`).

use crate::io::{inb, io_wait, outb};

/// Master 8259A command and data I/O ports.
const PIC1_CMD: u16 = 0x20;
const PIC1_DATA: u16 = 0x21;

/// Slave 8259A command and data I/O ports.
const PIC2_CMD: u16 = 0xA0;
const PIC2_DATA: u16 = 0xA1;

/// Vector offset assigned to Master PIC (`IRQ 0..7 -> vectors 32..39`).
pub const PIC1_VECTOR_OFFSET: u8 = 32;

/// Vector offset assigned to Slave PIC (`IRQ 8..15 -> vectors 40..47`).
pub const PIC2_VECTOR_OFFSET: u8 = 40;

/// End-of-Interrupt command byte (`OCW2 EOI`).
const PIC_EOI: u8 = 0x20;

/// OCW3 command byte selecting the In-Service Register (`ISR`) on next read.
const PIC_READ_ISR: u8 = 0x0B;

/// Remaps both 8259A PICs to `32..=47` and unmasks only `IRQ0` (Timer) and `IRQ1` (Keyboard).
pub fn init() {
    unsafe {
        // ICW1: Begin initialization sequence in cascade mode with ICW4 expected (0x11).
        outb(PIC1_CMD, 0x11);
        io_wait();
        outb(PIC2_CMD, 0x11);
        io_wait();

        // ICW2: Set vector base offsets (32 for Master, 40 for Slave).
        outb(PIC1_DATA, PIC1_VECTOR_OFFSET);
        io_wait();
        outb(PIC2_DATA, PIC2_VECTOR_OFFSET);
        io_wait();

        // ICW3: Tell Master that Slave is wired to IRQ2 (bit 2 = 0x04),
        //       and tell Slave its cascade identity is 2 (0x02).
        outb(PIC1_DATA, 0x04);
        io_wait();
        outb(PIC2_DATA, 0x02);
        io_wait();

        // ICW4: Select 8086/88 mode (0x01).
        outb(PIC1_DATA, 0x01);
        io_wait();
        outb(PIC2_DATA, 0x01);
        io_wait();

        // Master PIC: unmask IRQ0 (Timer), IRQ1 (Keyboard), and IRQ2 (Slave cascade).
        outb(PIC1_DATA, 0b1111_1000);
        io_wait();
        // Slave PIC: unmask IRQ12 (bit 4 = PS/2 Auxiliary Mouse); mask all others.
        outb(PIC2_DATA, 0b1110_1111);
        io_wait();
    }
}

/// Checks whether `irq` (`7` or `15`) is a spurious 8259A glitch rather than a real interrupt.
///
/// If a Slave spurious `IRQ15` occurs, Master PIC still requires an EOI for cascade `IRQ2`.
pub fn is_spurious_irq(irq: u8) -> bool {
    unsafe {
        if irq == 7 {
            outb(PIC1_CMD, PIC_READ_ISR);
            let isr = inb(PIC1_CMD);
            return (isr & (1 << 7)) == 0;
        }
        if irq == 15 {
            outb(PIC2_CMD, PIC_READ_ISR);
            let isr = inb(PIC2_CMD);
            if (isr & (1 << 7)) == 0 {
                // Acknowledge Master PIC cascade line even on spurious Slave IRQ.
                outb(PIC1_CMD, PIC_EOI);
                return true;
            }
        }
    }
    false
}

/// Masks all 8259A PIC IRQ lines (`0xFF` on Master and Slave) when transitioning
/// to Local APIC + I/O APIC interrupt delivery (Phase 16A).
pub fn disable_for_apic() {
    unsafe {
        outb(PIC1_DATA, 0xFF);
        io_wait();
        outb(PIC2_DATA, 0xFF);
        io_wait();
    }
}

/// Sends an End-of-Interrupt (`EOI`) acknowledgment to the appropriate 8259A controller(s).
#[inline]
pub fn send_eoi(irq: u8) {
    unsafe {
        if irq >= 8 {
            outb(PIC2_CMD, PIC_EOI);
        }
        outb(PIC1_CMD, PIC_EOI);
    }
}
