//! # Bootloader Serial Logger (`boot/src/serial.rs`)
//!
//! Minimal 16550 UART driver on COM1 (`0x3F8`) so `artan-boot` can emit
//! diagnostic logs to QEMU's `-serial stdio` output during early boot.

use core::fmt;

/// I/O base port of COM1 serial controller.
const COM1_PORT: u16 = 0x3F8;

/// Writes a single byte to an x86 I/O port.
#[inline]
unsafe fn outb(port: u16, val: u8) {
    core::arch::asm!(
        "out dx, al",
        in("dx") port,
        in("al") val,
        options(nomem, nostack, preserves_flags)
    );
}

/// Reads a single byte from an x86 I/O port.
#[inline]
unsafe fn inb(port: u16) -> u8 {
    let val: u8;
    core::arch::asm!(
        "in al, dx",
        out("al") val,
        in("dx") port,
        options(nomem, nostack, preserves_flags)
    );
    val
}

/// Zero-sized writer wrapping the COM1 serial port for formatted bootloader logging.
pub struct BootSerial;

impl BootSerial {
    /// Initializes COM1 at 115200 baud, 8N1 (8 data bits, no parity, 1 stop bit).
    pub fn init() {
        unsafe {
            outb(COM1_PORT + 1, 0x00); // Disable all interrupts
            outb(COM1_PORT + 3, 0x80); // Enable DLAB (set baud rate divisor)
            outb(COM1_PORT + 0, 0x01); // Divisor low byte: 115200 baud
            outb(COM1_PORT + 1, 0x00); // Divisor high byte
            outb(COM1_PORT + 3, 0x03); // 8 bits, no parity, one stop bit
            outb(COM1_PORT + 2, 0xC7); // Enable FIFO, clear buffers, 14-byte threshold
            outb(COM1_PORT + 4, 0x0B); // IRQs enabled, RTS/DSR set
        }
    }

    /// Blocks briefly until the UART transmit holding register is empty and sends one byte.
    ///
    /// Bounded against missing/disabled COM1 ports (e.g. default VirtualBox VMs) so boot never hangs.
    pub fn write_byte(byte: u8) {
        unsafe {
            let lsr = inb(COM1_PORT + 5);
            if lsr == 0xFF {
                return;
            }
            for _ in 0..10_000 {
                if (inb(COM1_PORT + 5) & 0x20) != 0 {
                    outb(COM1_PORT, byte);
                    return;
                }
                core::hint::spin_loop();
            }
        }
    }
}

impl fmt::Write for BootSerial {
    /// Writes a UTF-8 string to COM1, normalizing `\n` into `\r\n` for terminals.
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            if b == b'\n' {
                Self::write_byte(b'\r');
            }
            Self::write_byte(b);
        }
        Ok(())
    }
}

/// Formats and prints a line to COM1 during UEFI bootloader execution.
#[macro_export]
macro_rules! boot_log {
    ($($arg:tt)*) => {{
        use core::fmt::Write;
        let _ = write!($crate::serial::BootSerial, $($arg)*);
        let _ = write!($crate::serial::BootSerial, "\n");
    }};
}
