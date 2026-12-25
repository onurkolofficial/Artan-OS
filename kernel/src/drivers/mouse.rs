//! # 8042 PS/2 Auxiliary Mouse & IntelliMouse Scroll Wheel Driver (`kernel/src/drivers/mouse.rs`)
//!
//! Initializes the second 8042 PS/2 port (`IRQ12`, CPU vector `44`), probes the
//! Microsoft **IntelliMouse** magic sequence (`200 -> 100 -> 80`, `Get ID == 0x03`)
//! to unlock 4-byte vertical scroll-wheel packets when supported (falling back
//! seamlessly to 3-byte packets otherwise), and applies configurable sensitivity (`50..=200%`).

use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU16, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use crate::io::{inb, outb};
use crate::sync::IrqSpinLock;

/// Interrupt-safe lock protecting concurrent `MOUSE_QUEUE` producers (PS/2 `IRQ12` + USB xHCI).
static MOUSE_QUEUE_LOCK: IrqSpinLock<()> = IrqSpinLock::new(());

fn enqueue_mouse_event(ev: MouseState) {
    let _guard = MOUSE_QUEUE_LOCK.lock();
    let write = MOUSE_WRITE_IDX.load(Ordering::Relaxed);
    let next = (write + 1) & (MOUSE_QUEUE_CAP - 1);
    if next != MOUSE_READ_IDX.load(Ordering::Acquire) {
        unsafe {
            MOUSE_QUEUE[write] = ev;
        }
        MOUSE_WRITE_IDX.store(next, Ordering::Release);
    }
}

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

/// Raw relative mouse motion accumulators for low-latency games (`SYS_INPUT_POLL`).
static RAW_REL_DX: AtomicI32 = AtomicI32::new(0);
static RAW_REL_DY: AtomicI32 = AtomicI32::new(0);
static POINTER_LOCKED: AtomicBool = AtomicBool::new(false);

/// Enables or disables focus-scoped Pointer Lock (game camera / raw delta mode).
#[inline]
pub fn set_pointer_locked(locked: bool) {
    POINTER_LOCKED.store(locked, Ordering::Release);
    if locked {
        RAW_REL_DX.store(0, Ordering::Relaxed);
        RAW_REL_DY.store(0, Ordering::Relaxed);
    }
}

#[inline]
pub fn is_pointer_locked() -> bool {
    POINTER_LOCKED.load(Ordering::Acquire)
}

/// Drains accumulated raw relative `(dx, dy)` mouse deltas since last game poll.
#[inline]
pub fn take_raw_deltas() -> (i32, i32) {
    (
        RAW_REL_DX.swap(0, Ordering::AcqRel),
        RAW_REL_DY.swap(0, Ordering::AcqRel),
    )
}

/// Returns live button bitmask (`bit0=left`, `bit1=right`, `bit2=middle`).
#[inline]
pub fn buttons_mask() -> u8 {
    MOUSE_BUTTONS.load(Ordering::Relaxed)
}

/// True when the mouse accepted IntelliMouse 4-byte scroll-wheel mode (`Device ID == 0x03`).
static HAS_WHEEL: AtomicBool = AtomicBool::new(false);

/// Pointer sensitivity in percent (`50..=200`, default `100`).
static SENSITIVITY_PCT: AtomicU16 = AtomicU16::new(100);

/// Natural scrolling direction (`true` = invert vertical scroll wheel delta).
static NATURAL_SCROLL: AtomicBool = AtomicBool::new(false);

/// Left-handed primary button mode (`true` = swap physical Left and Right mouse buttons).
static LEFT_HANDED: AtomicBool = AtomicBool::new(false);

/// Packet assembly state updated inside `IRQ12`.
static PACKET_STEP: AtomicU8 = AtomicU8::new(0);
static PACKET_B0: AtomicU8 = AtomicU8::new(0);
static PACKET_B1: AtomicU8 = AtomicU8::new(0);
static PACKET_B2: AtomicU8 = AtomicU8::new(0);

/// Lock-free SPSC ring buffer preserving exact chronological button, motion, & wheel transitions.
static mut MOUSE_QUEUE: [MouseState; MOUSE_QUEUE_CAP] = [MouseState {
    x: 640,
    y: 360,
    left: false,
    right: false,
    middle: false,
    scroll_y: 0,
}; MOUSE_QUEUE_CAP];
static MOUSE_WRITE_IDX: AtomicUsize = AtomicUsize::new(0);
static MOUSE_READ_IDX: AtomicUsize = AtomicUsize::new(0);

/// Total decoded mouse packets since boot.
static MOUSE_PACKETS: AtomicU64 = AtomicU64::new(0);

/// Snapshot of mouse cursor position, button states, and scroll-wheel delta (`+1` down / `-1` up).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MouseState {
    pub x: i32,
    pub y: i32,
    pub left: bool,
    pub right: bool,
    pub middle: bool,
    pub scroll_y: i8,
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

#[inline]
pub fn has_scroll_wheel() -> bool {
    HAS_WHEEL.load(Ordering::Relaxed)
}

#[inline]
pub fn sensitivity_percent() -> u16 {
    SENSITIVITY_PCT.load(Ordering::Relaxed)
}

pub fn set_sensitivity_percent(pct: u16) {
    SENSITIVITY_PCT.store(pct.clamp(50, 200), Ordering::Relaxed);
}

#[inline]
pub fn natural_scroll() -> bool {
    NATURAL_SCROLL.load(Ordering::Relaxed)
}

pub fn set_natural_scroll(enabled: bool) {
    NATURAL_SCROLL.store(enabled, Ordering::Relaxed);
}

#[inline]
pub fn left_handed() -> bool {
    LEFT_HANDED.load(Ordering::Relaxed)
}

pub fn set_left_handed(enabled: bool) {
    LEFT_HANDED.store(enabled, Ordering::Relaxed);
}

#[inline]
fn map_buttons(raw: u8) -> u8 {
    let b = raw & 0x07;
    if LEFT_HANDED.load(Ordering::Relaxed) {
        ((b & 0x01) << 1) | ((b & 0x02) >> 1) | (b & 0x04)
    } else {
        b
    }
}

#[inline]
fn map_scroll(raw: i8) -> i8 {
    let clamped = raw.clamp(-3, 3);
    if NATURAL_SCROLL.load(Ordering::Relaxed) {
        -clamped
    } else {
        clamped
    }
}

/// Initializes the 8042 auxiliary mouse port, probes IntelliMouse wheel mode, and starts streaming.
pub fn init() {
    unsafe {
        if wait_input_ready() {
            outb(PS2_STATUS_CMD_PORT, 0xA8);
        }
        for _ in 0..16 {
            if (inb(PS2_STATUS_CMD_PORT) & 0x01) == 0 {
                break;
            }
            let _ = inb(PS2_DATA_PORT);
        }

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

        // Reset defaults (`0xF6`)
        let ack_f6 = write_mouse_cmd(0xF6);

        // Probe Microsoft IntelliMouse 4-byte scroll-wheel mode: Set Sample Rate 200, 100, 80 -> Get ID (`0xF2`)
        let _ = write_mouse_cmd(0xF3);
        let _ = write_mouse_cmd(200);
        let _ = write_mouse_cmd(0xF3);
        let _ = write_mouse_cmd(100);
        let _ = write_mouse_cmd(0xF3);
        let _ = write_mouse_cmd(80);
        let _ = write_mouse_cmd(0xF2);
        let dev_id = if wait_output_ready() {
            inb(PS2_DATA_PORT)
        } else {
            0
        };
        let wheel = dev_id == 0x03 || dev_id == 0x04;
        HAS_WHEEL.store(wheel, Ordering::Relaxed);

        // Enable packet data reporting (`0xF4`).
        let ack_f4 = write_mouse_cmd(0xF4);
        crate::serial_println!(
            "[MOUSE] 8042 cfg 0x{:02x}->0x{:02x}, ack(F6)=0x{:02x}, ack(F4)=0x{:02x}, id=0x{:02x}, wheel={}",
            cfg_before,
            cfg_after,
            ack_f6,
            ack_f4,
            dev_id,
            wheel
        );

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

fn commit_packet(b0: u8, b1: u8, b2: u8, b3_wheel: Option<u8>) {
    let raw_dx: i32 = if (b0 & 0x10) != 0 {
        (b1 as i32) - 256
    } else {
        b1 as i32
    };
    let raw_dy: i32 = if (b0 & 0x20) != 0 {
        (b2 as i32) - 256
    } else {
        b2 as i32
    };

    let sens = SENSITIVITY_PCT.load(Ordering::Relaxed) as i32;
    let scale = |d: i32| -> i32 {
        if d == 0 || sens == 100 {
            d
        } else {
            let scaled = (d * sens) / 100;
            if scaled == 0 {
                if d > 0 { 1 } else { -1 }
            } else {
                scaled
            }
        }
    };

    let dx = scale(raw_dx);
    let dy = scale(-raw_dy);

    let scroll_y: i8 = match b3_wheel {
        Some(w) => {
            // Standard IntelliMouse uses low 4-bit signed value (`-8..=+7`)
            let nibble = (w & 0x0F) as i8;
            let signed = if (nibble & 0x08) != 0 {
                nibble - 16
            } else {
                nibble
            };
            map_scroll(signed)
        }
        None => 0,
    };

    let max_x = SCREEN_W.load(Ordering::Relaxed) - 1;
    let max_y = SCREEN_H.load(Ordering::Relaxed) - 1;

    RAW_REL_DX.fetch_add(dx, Ordering::Relaxed);
    RAW_REL_DY.fetch_add(dy, Ordering::Relaxed);

    let new_x = (MOUSE_X.load(Ordering::Relaxed) + dx).clamp(0, max_x);
    let new_y = (MOUSE_Y.load(Ordering::Relaxed) + dy).clamp(0, max_y);

    let btns = map_buttons(b0);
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
        scroll_y,
    };
    enqueue_mouse_event(ev);
}

/// Assembles 3-byte (standard) or 4-byte (IntelliMouse wheel) PS/2 packets.
pub fn process_packet_byte(byte: u8) {
    let step = PACKET_STEP.load(Ordering::Relaxed);
    let has_wheel = HAS_WHEEL.load(Ordering::Relaxed);
    match step {
        0 => {
            if (byte & 0x08) != 0 && (byte & 0xC0) == 0 {
                PACKET_B0.store(byte, Ordering::Relaxed);
                PACKET_STEP.store(1, Ordering::Relaxed);
            }
        }
        1 => {
            PACKET_B1.store(byte, Ordering::Relaxed);
            PACKET_STEP.store(2, Ordering::Relaxed);
        }
        2 => {
            if has_wheel {
                PACKET_B2.store(byte, Ordering::Relaxed);
                PACKET_STEP.store(3, Ordering::Relaxed);
            } else {
                PACKET_STEP.store(0, Ordering::Relaxed);
                commit_packet(
                    PACKET_B0.load(Ordering::Relaxed),
                    PACKET_B1.load(Ordering::Relaxed),
                    byte,
                    None,
                );
            }
        }
        _ => {
            PACKET_STEP.store(0, Ordering::Relaxed);
            commit_packet(
                PACKET_B0.load(Ordering::Relaxed),
                PACKET_B1.load(Ordering::Relaxed),
                PACKET_B2.load(Ordering::Relaxed),
                Some(byte),
            );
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
        scroll_y: 0,
    }
}

/// Returns the total number of decoded mouse packets since boot.
#[inline]
pub fn packet_count() -> u64 {
    MOUSE_PACKETS.load(Ordering::Relaxed)
}

/// Injects an absolute pointer report from a **USB HID Tablet** (`Phase 16B`, seamless VM/touchscreen).
/// Maps `(abs_x, abs_y)` in `0..=max_x`, `0..=max_y` onto exact screen pixel coordinates.
pub fn inject_absolute(
    abs_x: u32,
    abs_y: u32,
    max_x: u32,
    max_y: u32,
    buttons: u8,
    scroll_y: i8,
) {
    let sw = SCREEN_W.load(Ordering::Relaxed).max(1) as u64;
    let sh = SCREEN_H.load(Ordering::Relaxed).max(1) as u64;
    let mx = max_x.max(1) as u64;
    let my = max_y.max(1) as u64;

    let px = (((abs_x as u64).min(mx) * (sw - 1) + (mx / 2)) / mx) as i32;
    let py = (((abs_y as u64).min(my) * (sh - 1) + (my / 2)) / my) as i32;
    let btns = map_buttons(buttons);
    let mapped_scroll = map_scroll(scroll_y);

    let prev_x = MOUSE_X.swap(px, Ordering::Relaxed);
    let prev_y = MOUSE_Y.swap(py, Ordering::Relaxed);
    let prev_b = MOUSE_BUTTONS.swap(btns, Ordering::Relaxed);
    RAW_REL_DX.fetch_add(px - prev_x, Ordering::Relaxed);
    RAW_REL_DY.fetch_add(py - prev_y, Ordering::Relaxed);
    if px == prev_x && py == prev_y && btns == prev_b && mapped_scroll == 0 {
        return;
    }

    MOUSE_PACKETS.fetch_add(1, Ordering::Relaxed);
    let ev = MouseState {
        x: px,
        y: py,
        left: (btns & 0x01) != 0,
        right: (btns & 0x02) != 0,
        middle: (btns & 0x04) != 0,
        scroll_y: mapped_scroll,
    };
    enqueue_mouse_event(ev);
}

/// Injects a relative motion/button/wheel report from a **USB HID Mouse** (`Phase 16B`).
pub fn inject_relative(dx: i32, dy: i32, buttons: u8, scroll_y: i8) {
    let sens = SENSITIVITY_PCT.load(Ordering::Relaxed) as i32;
    let scale = |d: i32| -> i32 {
        if d == 0 || sens == 100 {
            d
        } else {
            let s = (d * sens) / 100;
            if s == 0 { if d > 0 { 1 } else { -1 } } else { s }
        }
    };
    let sdx = scale(dx);
    let sdy = scale(dy);
    let max_x = SCREEN_W.load(Ordering::Relaxed) - 1;
    let max_y = SCREEN_H.load(Ordering::Relaxed) - 1;
    let new_x = (MOUSE_X.load(Ordering::Relaxed) + sdx).clamp(0, max_x);
    let new_y = (MOUSE_Y.load(Ordering::Relaxed) + sdy).clamp(0, max_y);
    let btns = map_buttons(buttons);
    let mapped_scroll = map_scroll(scroll_y);

    let prev_x = MOUSE_X.swap(new_x, Ordering::Relaxed);
    let prev_y = MOUSE_Y.swap(new_y, Ordering::Relaxed);
    let prev_b = MOUSE_BUTTONS.swap(btns, Ordering::Relaxed);
    RAW_REL_DX.fetch_add(sdx, Ordering::Relaxed);
    RAW_REL_DY.fetch_add(sdy, Ordering::Relaxed);
    if new_x == prev_x && new_y == prev_y && btns == prev_b && mapped_scroll == 0 {
        return;
    }

    MOUSE_PACKETS.fetch_add(1, Ordering::Relaxed);
    let ev = MouseState {
        x: new_x,
        y: new_y,
        left: (btns & 0x01) != 0,
        right: (btns & 0x02) != 0,
        middle: (btns & 0x04) != 0,
        scroll_y: mapped_scroll,
    };
    enqueue_mouse_event(ev);
}
