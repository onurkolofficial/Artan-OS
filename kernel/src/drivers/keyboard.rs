//! # 8042 PS/2 Keyboard Driver (`kernel/src/drivers/keyboard.rs`)
//!
//! Initializes the first PS/2 port, decodes IBM PC Scancode Set 1 make/break
//! events (with Shift and Caps Lock state), and pushes translated ASCII bytes
//! into a lock-free ring buffer consumed by the kernel console.

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::io::{inb, outb};

/// 8042 PS/2 data port (read/write).
const PS2_DATA_PORT: u16 = 0x60;

/// 8042 PS/2 status (read) and command (write) port.
const PS2_STATUS_CMD_PORT: u16 = 0x64;

/// Extended non-ASCII navigation key codes emitted by `0xE0` PS/2 scancodes for Artan UI widgets.
pub const KEY_UP: char = '\x11';
pub const KEY_DOWN: char = '\x12';
pub const KEY_LEFT: char = '\x13';
pub const KEY_RIGHT: char = '\x14';
pub const KEY_HOME: char = '\x15';
pub const KEY_END: char = '\x16';
pub const KEY_ALT_TAB: char = '\x18';
pub const KEY_ALT_SHIFT_TAB: char = '\x19';
pub const KEY_ALT_RELEASE: char = '\x1A';
pub const KEY_DELETE: char = '\x7F';

/// Capacity of the lock-free keyboard input ring buffer (must be a power of two).
const KEY_BUFFER_SIZE: usize = 256;

/// Lock-free SPSC ring buffer holding decoded ASCII characters from `IRQ1`.
static mut KEY_BUFFER: [u8; KEY_BUFFER_SIZE] = [0; KEY_BUFFER_SIZE];
static WRITE_IDX: AtomicUsize = AtomicUsize::new(0);
static READ_IDX: AtomicUsize = AtomicUsize::new(0);

/// Modifier key states updated exclusively inside the `IRQ1` handler.
static SHIFT_HELD: AtomicBool = AtomicBool::new(false);
static ALT_HELD: AtomicBool = AtomicBool::new(false);
static CAPS_LOCK: AtomicBool = AtomicBool::new(false);
static EXTENDED_PREFIX: AtomicBool = AtomicBool::new(false);

/// Total number of raw scancode interrupts processed since boot.
static KEY_IRQS: AtomicU64 = AtomicU64::new(0);

/// Waits (up to a bounded spin count) until the 8042 input buffer is clear to write.
unsafe fn wait_input_ready() -> bool {
    for _ in 0..100_000 {
        if (inb(PS2_STATUS_CMD_PORT) & 0x02) == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// Waits (up to a bounded spin count) until the 8042 output buffer has a byte to read.
unsafe fn wait_output_ready() -> bool {
    for _ in 0..100_000 {
        if (inb(PS2_STATUS_CMD_PORT) & 0x01) != 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// Flushes stale bytes from the 8042 controller and enables Port 1 IRQ + Set 1 translation.
pub fn init() {
    unsafe {
        // 1. Drain any pending bytes left over by UEFI firmware.
        for _ in 0..64 {
            if (inb(PS2_STATUS_CMD_PORT) & 0x01) == 0 {
                break;
            }
            let _ = inb(PS2_DATA_PORT);
        }

        // 2. Read 8042 Controller Configuration Byte (command 0x20).
        if wait_input_ready() {
            outb(PS2_STATUS_CMD_PORT, 0x20);
            if wait_output_ready() {
                let mut config = inb(PS2_DATA_PORT);
                // Bit 0: Enable IRQ1, Bit 4: Enable Port 1 clock (0), Bit 6: Set 1 translation.
                config |= (1 << 0) | (1 << 6);
                config &= !(1 << 4);

                if wait_input_ready() {
                    outb(PS2_STATUS_CMD_PORT, 0x60);
                    if wait_input_ready() {
                        outb(PS2_DATA_PORT, config);
                    }
                }
            }
        }

        // 3. Enable the first PS/2 port explicitly (command 0xAE) and drain any remaining byte.
        if wait_input_ready() {
            outb(PS2_STATUS_CMD_PORT, 0xAE);
        }
        for _ in 0..16 {
            if (inb(PS2_STATUS_CMD_PORT) & 0x01) == 0 {
                break;
            }
            let _ = inb(PS2_DATA_PORT);
        }
    }
}

/// Invoked by the `IRQ1` handler to drain ready 8042 bytes and enqueue ASCII characters.
pub fn on_irq1() {
    for _ in 0..8 {
        let status = unsafe { inb(PS2_STATUS_CMD_PORT) };
        if (status & 0x01) == 0 {
            break;
        }
        let byte = unsafe { inb(PS2_DATA_PORT) };
        // If 8042 `AUXB` (bit 5) indicates an auxiliary mouse byte, forward it cleanly.
        if (status & 0x20) != 0 {
            crate::drivers::mouse::process_packet_byte(byte);
        } else {
            process_scancode_byte(byte);
        }
    }
}

/// Processes a single PS/2 Set 1 keyboard scancode byte.
pub fn process_scancode_byte(scancode: u8) {
    KEY_IRQS.fetch_add(1, Ordering::Relaxed);

    // Handle 0xE0 multi-byte extended scancode prefix.
    if scancode == 0xE0 {
        EXTENDED_PREFIX.store(true, Ordering::Relaxed);
        return;
    }
    if EXTENDED_PREFIX.swap(false, Ordering::Relaxed) {
        match scancode {
            // Right Alt (AltGr) pressed (`0xE0 0x38`) / released (`0xE0 0xB8`)
            0x38 => {
                ALT_HELD.store(true, Ordering::Relaxed);
            }
            0xB8 => {
                if ALT_HELD.swap(false, Ordering::Relaxed) {
                    push_byte(KEY_ALT_RELEASE as u8);
                }
            }
            // Standard navigation make codes (`bit 7 == 0`) for Artan UI widgets.
            code if (code & 0x80) == 0 => {
                let nav_byte = match code {
                    0x48 => Some(KEY_UP as u8),
                    0x50 => Some(KEY_DOWN as u8),
                    0x4B => Some(KEY_LEFT as u8),
                    0x4D => Some(KEY_RIGHT as u8),
                    0x47 => Some(KEY_HOME as u8),
                    0x4F => Some(KEY_END as u8),
                    0x53 => Some(KEY_DELETE as u8),
                    _ => None,
                };
                if let Some(b) = nav_byte {
                    push_byte(b);
                }
            }
            _ => {}
        }
        return;
    }

    match scancode {
        // Left Shift (0x2A) or Right Shift (0x36) pressed
        0x2A | 0x36 => {
            SHIFT_HELD.store(true, Ordering::Relaxed);
        }
        // Left Shift (0xAA) or Right Shift (0xB6) released
        0xAA | 0xB6 => {
            SHIFT_HELD.store(false, Ordering::Relaxed);
        }
        // Left Alt (0x38) pressed / (0xB8) released
        0x38 => {
            ALT_HELD.store(true, Ordering::Relaxed);
        }
        0xB8 => {
            if ALT_HELD.swap(false, Ordering::Relaxed) {
                push_byte(KEY_ALT_RELEASE as u8);
            }
        }
        // Caps Lock (0x3A) pressed -> toggle state
        0x3A => {
            let prev = CAPS_LOCK.load(Ordering::Relaxed);
            CAPS_LOCK.store(!prev, Ordering::Relaxed);
        }
        // Ignore key-release (break) codes (`bit 7 == 1`)
        0x80..=0xFF => {}
        // Tab (0x0F) while Alt is held -> emit `Alt+Tab` / `Alt+Shift+Tab` switcher control codes
        0x0F if ALT_HELD.load(Ordering::Relaxed) => {
            if SHIFT_HELD.load(Ordering::Relaxed) {
                push_byte(KEY_ALT_SHIFT_TAB as u8);
            } else {
                push_byte(KEY_ALT_TAB as u8);
            }
        }
        // Translate key-press (make) code into ASCII
        make_code => {
            let shift = SHIFT_HELD.load(Ordering::Relaxed);
            let caps = CAPS_LOCK.load(Ordering::Relaxed);
            if let Some(ascii) = decode_set1_us(make_code, shift, caps) {
                push_byte(ascii);
            }
        }
    }
}

/// Pushes one ASCII byte into the ring buffer if space is available.
fn push_byte(byte: u8) {
    let write = WRITE_IDX.load(Ordering::Relaxed);
    let next = (write + 1) & (KEY_BUFFER_SIZE - 1);
    if next != READ_IDX.load(Ordering::Acquire) {
        unsafe {
            KEY_BUFFER[write] = byte;
        }
        WRITE_IDX.store(next, Ordering::Release);
    }
}

/// Pops the next decoded ASCII character from the keyboard buffer, if any.
pub fn pop_char() -> Option<char> {
    let read = READ_IDX.load(Ordering::Relaxed);
    if read == WRITE_IDX.load(Ordering::Acquire) {
        return None;
    }
    let byte = unsafe { KEY_BUFFER[read] };
    READ_IDX.store((read + 1) & (KEY_BUFFER_SIZE - 1), Ordering::Release);
    Some(byte as char)
}

/// Returns the total count of `IRQ1` keyboard interrupts processed since boot.
#[inline]
pub fn irq_count() -> u64 {
    KEY_IRQS.load(Ordering::Relaxed)
}

/// Translates an IBM PC Set 1 make code (`0x01..0x39`) using US QWERTY layout rules.
fn decode_set1_us(code: u8, shift: bool, caps: bool) -> Option<u8> {
    let upper_alpha = shift ^ caps;
    let ch = match code {
        0x01 => 0x1B, // Escape
        0x02 => if shift { b'!' } else { b'1' },
        0x03 => if shift { b'@' } else { b'2' },
        0x04 => if shift { b'#' } else { b'3' },
        0x05 => if shift { b'$' } else { b'4' },
        0x06 => if shift { b'%' } else { b'5' },
        0x07 => if shift { b'^' } else { b'6' },
        0x08 => if shift { b'&' } else { b'7' },
        0x09 => if shift { b'*' } else { b'8' },
        0x0A => if shift { b'(' } else { b'9' },
        0x0B => if shift { b')' } else { b'0' },
        0x0C => if shift { b'_' } else { b'-' },
        0x0D => if shift { b'+' } else { b'=' },
        0x0E => 0x08, // Backspace
        0x0F => b'\t',
        0x10 => if upper_alpha { b'Q' } else { b'q' },
        0x11 => if upper_alpha { b'W' } else { b'w' },
        0x12 => if upper_alpha { b'E' } else { b'e' },
        0x13 => if upper_alpha { b'R' } else { b'r' },
        0x14 => if upper_alpha { b'T' } else { b't' },
        0x15 => if upper_alpha { b'Y' } else { b'y' },
        0x16 => if upper_alpha { b'U' } else { b'u' },
        0x17 => if upper_alpha { b'I' } else { b'i' },
        0x18 => if upper_alpha { b'O' } else { b'o' },
        0x19 => if upper_alpha { b'P' } else { b'p' },
        0x1A => if shift { b'{' } else { b'[' },
        0x1B => if shift { b'}' } else { b']' },
        0x1C => b'\n', // Enter
        0x1E => if upper_alpha { b'A' } else { b'a' },
        0x1F => if upper_alpha { b'S' } else { b's' },
        0x20 => if upper_alpha { b'D' } else { b'd' },
        0x21 => if upper_alpha { b'F' } else { b'f' },
        0x22 => if upper_alpha { b'G' } else { b'g' },
        0x23 => if upper_alpha { b'H' } else { b'h' },
        0x24 => if upper_alpha { b'J' } else { b'j' },
        0x25 => if upper_alpha { b'K' } else { b'k' },
        0x26 => if upper_alpha { b'L' } else { b'l' },
        0x27 => if shift { b':' } else { b';' },
        0x28 => if shift { b'"' } else { b'\'' },
        0x29 => if shift { b'~' } else { b'`' },
        0x2B => if shift { b'|' } else { b'\\' },
        0x2C => if upper_alpha { b'Z' } else { b'z' },
        0x2D => if upper_alpha { b'X' } else { b'x' },
        0x2E => if upper_alpha { b'C' } else { b'c' },
        0x2F => if upper_alpha { b'V' } else { b'v' },
        0x30 => if upper_alpha { b'B' } else { b'b' },
        0x31 => if upper_alpha { b'N' } else { b'n' },
        0x32 => if upper_alpha { b'M' } else { b'm' },
        0x33 => if shift { b'<' } else { b',' },
        0x34 => if shift { b'>' } else { b'.' },
        0x35 => if shift { b'?' } else { b'/' },
        0x39 => b' ',
        _ => return None,
    };
    Some(ch)
}
