//! # x86_64 Port I/O Primitives (`kernel/src/io.rs`)
//!
//! Thin, inline wrappers around the `in` and `out` x86 instructions used by
//! legacy and chipset peripherals (16550 UART, 8259A PIC, 8254 PIT, 8042 PS/2).

/// Writes an 8-bit value to the specified 16-bit x86 I/O port.
///
/// # Safety
/// Writing to an arbitrary hardware port can alter device state or system behavior.
#[inline]
pub unsafe fn outb(port: u16, value: u8) {
    core::arch::asm!(
        "out dx, al",
        in("dx") port,
        in("al") value,
        options(nomem, nostack, preserves_flags)
    );
}

/// Reads an 8-bit value from the specified 16-bit x86 I/O port.
///
/// # Safety
/// Reading from an arbitrary hardware port may clear device status latches.
#[inline]
pub unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    core::arch::asm!(
        "in al, dx",
        out("al") value,
        in("dx") port,
        options(nomem, nostack, preserves_flags)
    );
    value
}

/// Introduces a short (~1-4 microsecond) I/O bus delay by writing to unused port `0x80`.
///
/// Required when sequencing initialization commands to older ISA peripherals
/// such as the dual 8259A Programmable Interrupt Controllers.
///
/// # Safety
/// Port `0x80` is the standard POST diagnostic port on PC-compatible hardware.
#[inline]
pub unsafe fn io_wait() {
    outb(0x80, 0);
}

/// Reads a 16-bit word from the specified 16-bit x86 I/O port (`in ax, dx`).
///
/// Used by Legacy ATA / PIIX4 IDE 16-bit PIO data transfers.
#[inline]
pub unsafe fn inw(port: u16) -> u16 {
    let value: u16;
    core::arch::asm!(
        "in ax, dx",
        out("ax") value,
        in("dx") port,
        options(nomem, nostack, preserves_flags)
    );
    value
}

/// Writes a 16-bit word to the specified 16-bit x86 I/O port (`out dx, ax`).
///
/// Used by ACPI PM1a control registers (system poweroff) and Legacy ATA/IDE PIO writes.
#[inline]
pub unsafe fn outw(port: u16, value: u16) {
    core::arch::asm!(
        "out dx, ax",
        in("dx") port,
        in("ax") value,
        options(nomem, nostack, preserves_flags)
    );
}

/// Writes a 32-bit doubleword to the specified 16-bit x86 I/O port (`out dx, eax`).
///
/// Used primarily for PCI Configuration Mechanism #1 (`0xCF8` / `0xCFC`).
#[inline]
pub unsafe fn outl(port: u16, value: u32) {
    core::arch::asm!(
        "out dx, eax",
        in("dx") port,
        in("eax") value,
        options(nomem, nostack, preserves_flags)
    );
}

/// Reads a 32-bit doubleword from the specified 16-bit x86 I/O port (`in eax, dx`).
///
/// Used primarily for PCI Configuration Mechanism #1 (`0xCF8` / `0xCFC`).
#[inline]
pub unsafe fn inl(port: u16) -> u32 {
    let value: u32;
    core::arch::asm!(
        "in eax, dx",
        out("eax") value,
        in("dx") port,
        options(nomem, nostack, preserves_flags)
    );
    value
}
