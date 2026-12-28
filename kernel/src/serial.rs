//! # Kernel Serial Port Driver (`kernel/src/serial.rs`)
//!
//! Provides a 16550 UART driver on COM1 (`0x3F8`) for early kernel logging
//! and diagnostics over QEMU `-serial stdio`.

use core::fmt;

use crate::io::{inb, outb};
use crate::sync::IrqSpinLock;

static SERIAL_LOCK: IrqSpinLock<SerialPort> = IrqSpinLock::new(SerialPort);

/// Formats `args` atomically to COM1 across all SMP cores.
#[doc(hidden)]
pub fn _print(args: fmt::Arguments) {
    use fmt::Write;
    let mut guard = SERIAL_LOCK.lock();
    let _ = guard.write_fmt(args);
}

/// Formats `args` followed by a newline atomically to COM1 across all SMP cores.
#[doc(hidden)]
pub fn _println(args: fmt::Arguments) {
    use fmt::Write;
    let mut guard = SERIAL_LOCK.lock();
    let _ = guard.write_fmt(args);
    let _ = guard.write_str("\n");
}

/// Standard x86 I/O port base for COM1.
const COM1_PORT: u16 = 0x3F8;

/// Stateless handle to the COM1 serial transmitter.
pub struct SerialPort;

impl SerialPort {
    /// Initializes COM1 at 115200 baud, 8N1 with FIFO enabled.
    pub fn init() {
        unsafe {
            outb(COM1_PORT + 1, 0x00); // Disable interrupts
            outb(COM1_PORT + 3, 0x80); // Enable DLAB
            outb(COM1_PORT + 0, 0x01); // 115200 baud (divisor = 1)
            outb(COM1_PORT + 1, 0x00);
            outb(COM1_PORT + 3, 0x03); // 8 bits, no parity, 1 stop bit
            outb(COM1_PORT + 2, 0xC7); // Enable & clear FIFO
            outb(COM1_PORT + 4, 0x0B); // Set RTS/DSR
        }
    }

    /// Waits briefly for the UART transmit buffer to be empty and emits a single byte.
    ///
    /// Bounded against disabled/absent COM1 hardware (e.g. default VirtualBox VMs).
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

impl fmt::Write for SerialPort {
    /// Writes a UTF-8 string to COM1, expanding `\n` to `\r\n`.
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

/// Formats and writes text to COM1 without appending a newline.
#[macro_export]
macro_rules! serial_print {
    ($($arg:tt)*) => {{
        $crate::serial::_print(core::format_args!($($arg)*));
    }};
}

/// Formats and writes a line of text to COM1.
#[macro_export]
macro_rules! serial_println {
    () => {
        $crate::serial::_print(core::format_args!("\n"));
    };
    ($($arg:tt)*) => {{
        $crate::serial::_println(core::format_args!($($arg)*));
    }};
}
