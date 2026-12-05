//! # 8042 PS/2 Auxiliary Mouse Driver (`kernel/src/drivers/mouse.rs`)
//!
//! Initializes the second 8042 PS/2 port (`IRQ12`, CPU vector `44`), enables
//! automatic 3-byte packet streaming, maintains packet byte synchronization,
//! and tracks bounded screen cursor coordinates and mouse button states.

use core::sync::atomic::{AtomicI32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use crate::io::{inb, outb};

/// 8042 PS/2 data and status/command I/O ports.
const PS2_DATA_PORT: u16 = 0x60;
const PS2_STATUS_CMD_PORT: u16 = 0x64;

/// Capacity of the lock-free mouse event ring buffer (power of two).
const MOUSE_QUEUE_CAP: usize = 64;

/// Current screen bounds used to clamp cursor motion.
static SCREEN_W: AtomicI32 = AtomicI32::new(1280);
static SCREEN_H: AtomicI32 = AtomicI32::new(720);

/// Live cursor coordinates in screen pixels.
static MOUSE_X: AtomicI32 = AtomicI32::new(640);
static MOUSE_Y: AtomicI32 = AtomicI32::new(360);

/// Live button bitmask (`bit 0` = Left, `bit 1` = Right, `bit 2` = Middle).
static MOUSE_BUTTONS: AtomicU8 = AtomicU8::new(0);

/// Packet assembly state updated inside `IRQ12`.
static PACKET_STEP: AtomicU8 = AtomicU8::new(0);
static PACKET_B0: AtomicU8 = AtomicU8::new(0);
static PACKET_B1: AtomicU8 = AtomicU8::new(0);

/// Lock-free SPSC ring buffer preserving exact chronological button & motion transitions.
static mut MOUSE_QUEUE: [MouseState; MOUSE_QUEUE_CAP] = [MouseState {
    x: 640,
    y: 360,
    left: false,
    right: false,
    middle: false,
}; MOUSE_QUEUE_CAP];
static MOUSE_WRITE_IDX: AtomicUsize = AtomicUsize::new(0);
static MOUSE_READ_IDX: AtomicUsize = AtomicUsize::new(0);

/// Total decoded 3-byte mouse packets since boot.
static MOUSE_PACKETS: AtomicU64 = AtomicU64::new(0);

/// Snapshot of mouse cursor position and button states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseState {
    pub x: i32,
    pub y: i32,
    pub left: bool,
    pub right: bool,
    pub middle: bool,
}

unsafe fn wait_input_ready() -> bool {
    for _ in 0..100_000 {
        if (inb(PS2_STATUS_CMD_PORT) & 0x02) == 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

unsafe fn wait_output_ready() -> bool {
    for _ in 0..100_000 {
        if (inb(PS2_STATUS_CMD_PORT) & 0x01) != 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

/// Sends a command byte directly to the auxiliary PS/2 mouse via prefix `0xD4` and returns its ACK byte.
unsafe fn write_mouse_cmd(cmd: u8) -> u8 {
    if wait_input_ready() {
        outb(PS2_STATUS_CMD_PORT, 0xD4);
        if wait_input_ready() {
            outb(PS2_DATA_PORT, cmd);
            if wait_output_ready() {
                return inb(PS2_DATA_PORT);
            }
        }
    }
    0
}

/// Configures the screen bounds and centers the initial cursor position.
pub fn set_bounds(width: u32, height: u32) {
    let w = (width as i32).max(1);
    let h = (height as i32).max(1);
    SCREEN_W.store(w, Ordering::Relaxed);
    SCREEN_H.store(h, Ordering::Relaxed);
    MOUSE_X.store(w / 2, Ordering::Relaxed);
    MOUSE_Y.store(h / 2, Ordering::Relaxed);
}

/// Initializes the 8042 auxiliary mouse port, enables `IRQ12`, and starts packet streaming.
pub fn init() {
    unsafe {
        // 1. Enable auxiliary mouse port on the 8042 controller (`0xA8`) and flush stale data.
        if wait_input_ready() {
            outb(PS2_STATUS_CMD_PORT, 0xA8);
        }
        for _ in 0..16 {
            if (inb(PS2_STATUS_CMD_PORT) & 0x01) == 0 {
                break;
            }
            let _ = inb(PS2_DATA_PORT);
        }

        // 2. Read Controller Configuration Byte (`0x20`) and enable `IRQ1` + `IRQ12` + Mouse Clock.
        let mut cfg_before = 0u8;
        let mut cfg_after = 0u8;
        if wait_input_ready() {
            outb(PS2_STATUS_CMD_PORT, 0x20);
            if wait_output_ready() {
                cfg_before = inb(PS2_DATA_PORT);
                cfg_after = (cfg_before | (1 << 0) | (1 << 1) | (1 << 6)) & !((1 << 4) | (1 << 5));
                if wait_input_ready() {
                    outb(PS2_STATUS_CMD_PORT, 0x60);
                    if wait_input_ready() {
                        outb(PS2_DATA_PORT, cfg_after);
                    }
                }
            }
        }

        // 3. Reset mouse defaults (`0xF6`) and enable packet data reporting (`0xF4`).
        let ack_f6 = write_mouse_cmd(0xF6);
        let ack_f4 = write_mouse_cmd(0xF4);
        crate::serial_println!(
            "[MOUSE] 8042 cfg 0x{:02x}->0x{:02x}, ack(F6)=0x{:02x}, ack(F4)=0x{:02x}",
            cfg_before,
            cfg_after,
            ack_f6,
            ack_f4
        );

        // 4. Drain any residual bytes sitting in the 8042 output buffer prior to `STI`.
        for _ in 0..32 {
            if (inb(PS2_STATUS_CMD_PORT) & 0x01) == 0 {
                break;
            }
            let _ = inb(PS2_DATA_PORT);
        }
    }
}

/// Invoked on `IRQ12` (vector `44`) to drain ready 8042 auxiliary mouse bytes.
pub fn on_irq12() {
    for _ in 0..8 {
        let status = unsafe { inb(PS2_STATUS_CMD_PORT) };
        if (status & 0x01) == 0 {
            break;
        }
        let byte = unsafe { inb(PS2_DATA_PORT) };
        if (status & 0x20) == 0 {
            crate::drivers::keyboard::process_scancode_byte(byte);
        } else {
            process_packet_byte(byte);
        }
    }
}

/// Assembles 3-byte standard PS/2 mouse packets and updates clamped cursor coordinates.
pub fn process_packet_byte(byte: u8) {
    let step = PACKET_STEP.load(Ordering::Relaxed);
    match step {
        0 => {
            // Byte 0 bit 3 (`0x08`) must always be 1; ignore misaligned or overflowed headers.
            if (byte & 0x08) != 0 && (byte & 0xC0) == 0 {
                PACKET_B0.store(byte, Ordering::Relaxed);
                PACKET_STEP.store(1, Ordering::Relaxed);
            }
        }
        1 => {
            PACKET_B1.store(byte, Ordering::Relaxed);
            PACKET_STEP.store(2, Ordering::Relaxed);
        }
        _ => {
            PACKET_STEP.store(0, Ordering::Relaxed);
            let b0 = PACKET_B0.load(Ordering::Relaxed);
            let b1 = PACKET_B1.load(Ordering::Relaxed);
            let b2 = byte;

            let dx: i32 = if (b0 & 0x10) != 0 {
                (b1 as i32) - 256
            } else {
                b1 as i32
            };
            let raw_dy: i32 = if (b0 & 0x20) != 0 {
                (b2 as i32) - 256
            } else {
                b2 as i32
            };
            // PS/2 +Y points upward; invert for top-down screen coordinates.
            let dy = -raw_dy;

            let max_x = SCREEN_W.load(Ordering::Relaxed) - 1;
            let max_y = SCREEN_H.load(Ordering::Relaxed) - 1;

            let new_x = (MOUSE_X.load(Ordering::Relaxed) + dx).clamp(0, max_x);
            let new_y = (MOUSE_Y.load(Ordering::Relaxed) + dy).clamp(0, max_y);

            let btns = b0 & 0x07;
            MOUSE_X.store(new_x, Ordering::Relaxed);
            MOUSE_Y.store(new_y, Ordering::Relaxed);
            MOUSE_BUTTONS.store(btns, Ordering::Relaxed);
            MOUSE_PACKETS.fetch_add(1, Ordering::Relaxed);

            let ev = MouseState {
                x: new_x,
                y: new_y,
                left: (btns & 0x01) != 0,
                right: (btns & 0x02) != 0,
                middle: (btns & 0x04) != 0,
            };
            let write = MOUSE_WRITE_IDX.load(Ordering::Relaxed);
            let next = (write + 1) & (MOUSE_QUEUE_CAP - 1);
            if next != MOUSE_READ_IDX.load(Ordering::Acquire) {
                unsafe {
                    MOUSE_QUEUE[write] = ev;
                }
                MOUSE_WRITE_IDX.store(next, Ordering::Release);
            }
        }
    }
}

/// Pops the next chronological mouse event from the `IRQ12` queue, if any.
#[inline]
pub fn pop_event() -> Option<MouseState> {
    let read = MOUSE_READ_IDX.load(Ordering::Relaxed);
    if read == MOUSE_WRITE_IDX.load(Ordering::Acquire) {
        return None;
    }
    let ev = unsafe { MOUSE_QUEUE[read] };
    MOUSE_READ_IDX.store((read + 1) & (MOUSE_QUEUE_CAP - 1), Ordering::Release);
    Some(ev)
}

/// Returns the current cursor coordinates and button states.
#[inline]
pub fn state() -> MouseState {
    let btns = MOUSE_BUTTONS.load(Ordering::Relaxed);
    MouseState {
        x: MOUSE_X.load(Ordering::Relaxed),
        y: MOUSE_Y.load(Ordering::Relaxed),
        left: (btns & 0x01) != 0,
        right: (btns & 0x02) != 0,
        middle: (btns & 0x04) != 0,
    }
}

/// Returns the total number of decoded 3-byte mouse packets since boot.
#[inline]
pub fn packet_count() -> u64 {
    MOUSE_PACKETS.load(Ordering::Relaxed)
}
