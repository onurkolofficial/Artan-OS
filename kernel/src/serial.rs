//! # Kernel Serial Port Driver & In-Memory `dmesg` Ring Buffer (`kernel/src/serial.rs`)
//!
//! Provides a 16550 UART driver on COM1 (`0x3F8`) for early kernel logging
//! and diagnostics over QEMU `-serial stdio`, backed by a 64 KiB `.bss`
//! timestamped kernel log ring buffer (`klog` / `dmesg`) so bare-metal and
//! non-serial boots retain full kernel diagnostics.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::io::{inb, outb};
use crate::sync::IrqSpinLock;

/// Capacity of the in-memory `dmesg` ring buffer (64 KiB in `.bss`).
const KLOG_CAP: usize = 65_536;

/// Fixed-capacity in-memory circular kernel log buffer (all-zero initialized in `.bss`).
struct KlogRing {
    buf: [u8; KLOG_CAP],
    head: usize,
    len: usize,
    /// `false` at start of a new line (so the whole struct stays zero-initialized in `.bss`).
    in_line: bool,
    total_bytes: u64,
}

impl KlogRing {
    const fn new() -> Self {
        Self {
            buf: [0u8; KLOG_CAP],
            head: 0,
            len: 0,
            in_line: false,
            total_bytes: 0,
        }
    }

    #[inline]
    fn push_byte(&mut self, b: u8) {
        if self.len < KLOG_CAP {
            let idx = (self.head + self.len) % KLOG_CAP;
            self.buf[idx] = b;
            self.len += 1;
        } else {
            self.buf[self.head] = b;
            self.head = (self.head + 1) % KLOG_CAP;
        }
        self.total_bytes = self.total_bytes.saturating_add(1);
    }

    fn push_timestamp(&mut self) {
        let ms = crate::drivers::apic::hpet_ns() / 1_000_000;
        let secs = ms / 1000;
        let rem_ms = ms % 1000;

        // Format `[SSSS.mmm] ` with zero heap allocations.
        let mut tmp = [0u8; 24];
        let mut pos = 0usize;
        tmp[pos] = b'[';
        pos += 1;

        let mut sec_digits = [0u8; 20];
        let mut s_len = 0usize;
        let mut s = secs;
        if s == 0 {
            sec_digits[0] = b'0';
            s_len = 1;
        } else {
            while s > 0 && s_len < sec_digits.len() {
                sec_digits[s_len] = b'0' + (s % 10) as u8;
                s /= 10;
                s_len += 1;
            }
        }
        let pad = 4usize.saturating_sub(s_len);
        for _ in 0..pad {
            if pos < tmp.len() {
                tmp[pos] = b' ';
                pos += 1;
            }
        }
        for i in (0..s_len).rev() {
            if pos < tmp.len() {
                tmp[pos] = sec_digits[i];
                pos += 1;
            }
        }
        if pos + 6 <= tmp.len() {
            tmp[pos] = b'.';
            tmp[pos + 1] = b'0' + ((rem_ms / 100) % 10) as u8;
            tmp[pos + 2] = b'0' + ((rem_ms / 10) % 10) as u8;
            tmp[pos + 3] = b'0' + (rem_ms % 10) as u8;
            tmp[pos + 4] = b']';
            tmp[pos + 5] = b' ';
            pos += 6;
        }
        for &b in &tmp[..pos] {
            self.push_byte(b);
        }
    }

    fn write_str(&mut self, s: &str) {
        for b in s.bytes() {
            if b == b'\r' {
                continue;
            }
            if !self.in_line && b != b'\n' {
                self.push_timestamp();
                self.in_line = true;
            }
            self.push_byte(b);
            if b == b'\n' {
                self.in_line = false;
            }
        }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
        self.in_line = false;
    }
}

struct SerialState {
    port: SerialPort,
    klog: KlogRing,
}

impl SerialState {
    const fn new() -> Self {
        Self {
            port: SerialPort,
            klog: KlogRing::new(),
        }
    }
}

impl fmt::Write for SerialState {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let _ = self.port.write_str(s);
        self.klog.write_str(s);
        Ok(())
    }
}

static SERIAL_LOCK: IrqSpinLock<SerialState> = IrqSpinLock::new(SerialState::new());

/// Formats `args` atomically to COM1 and the in-memory `dmesg` ring across all SMP cores.
#[doc(hidden)]
pub fn _print(args: fmt::Arguments) {
    use fmt::Write;
    let mut guard = SERIAL_LOCK.lock();
    let _ = guard.write_fmt(args);
}

/// Formats `args` followed by a newline atomically to COM1 and the `dmesg` ring across all SMP cores.
#[doc(hidden)]
pub fn _println(args: fmt::Arguments) {
    use fmt::Write;
    let mut guard = SERIAL_LOCK.lock();
    let _ = guard.write_fmt(args);
    let _ = guard.write_str("\n");
}

/// Lock-free emergency COM1 writer used strictly inside `#[panic_handler]` and Ring 0
/// fatal CPU exception handlers so panics while `SERIAL_LOCK` is held never deadlock.
#[doc(hidden)]
pub fn _panic_println(args: fmt::Arguments) {
    use fmt::Write;
    let mut port = SerialPort;
    let _ = port.write_fmt(args);
    let _ = port.write_str("\n");
}

/// Returns a snapshot of the in-memory kernel log ring buffer (`dmesg`).
/// When `max_lines` is `Some(n)`, returns only the last `n` lines.
pub fn klog_snapshot(max_lines: Option<usize>) -> String {
    let (raw, wrapped) = {
        let guard = SERIAL_LOCK.lock();
        let len = guard.klog.len;
        let head = guard.klog.head;
        let wrapped = guard.klog.total_bytes > KLOG_CAP as u64;
        let mut bytes = Vec::with_capacity(len);
        if len > 0 {
            let first_len = len.min(KLOG_CAP - head);
            bytes.extend_from_slice(&guard.klog.buf[head..head + first_len]);
            if len > first_len {
                bytes.extend_from_slice(&guard.klog.buf[..len - first_len]);
            }
        }
        (bytes, wrapped)
    };

    let mut start = 0usize;
    if wrapped {
        if let Some(nl) = raw.iter().position(|&b| b == b'\n') {
            start = nl + 1;
        }
    }

    let text = String::from_utf8_lossy(&raw[start..]);
    if let Some(limit) = max_lines {
        if limit == 0 {
            return String::new();
        }
        let s = text.as_ref();
        let trimmed = s.strip_suffix('\n').unwrap_or(s);
        let mut lines_found = 0usize;
        let mut cut = 0usize;
        for (idx, ch) in trimmed.char_indices().rev() {
            if ch == '\n' {
                lines_found += 1;
                if lines_found >= limit {
                    cut = idx + 1;
                    break;
                }
            }
        }
        return String::from(&s[cut..]);
    }

    String::from(text.as_ref())
}

/// Returns `(used_bytes, capacity_bytes, total_bytes_written)` for the in-memory `dmesg` ring.
pub fn klog_stats() -> (usize, usize, u64) {
    let guard = SERIAL_LOCK.lock();
    (guard.klog.len, KLOG_CAP, guard.klog.total_bytes)
}

/// Clears the buffered contents of the in-memory `dmesg` ring (retaining lifetime byte count).
pub fn klog_clear() {
    let mut guard = SERIAL_LOCK.lock();
    guard.klog.clear();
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

/// Lock-free emergency line writer to COM1 for panic and Ring 0 exception handlers.
#[macro_export]
macro_rules! serial_panic_println {
    () => {
        $crate::serial::_panic_println(core::format_args!(""));
    };
    ($($arg:tt)*) => {{
        $crate::serial::_panic_println(core::format_args!($($arg)*));
    }};
}
