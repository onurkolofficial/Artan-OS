//! # 8042 PS/2 Keyboard Driver & Multi-Layout Decoder (`kernel/src/drivers/keyboard.rs`)
//!
//! Initializes the first PS/2 port, decodes IBM PC Scancode Set 1 make/break
//! events with `Shift`, `Alt`, `AltGr`, and `CapsLock`, and supports live-switchable
//! Phase 12 keyboard input layouts:
//! - **US QWERTY** (`Us`)
//! - **Türkçe Q** (`TrQ`) — emitting full UTF-8 Turkish glyphs (`ç, ğ, ı, İ, ö, ş, ü`)
//! - **Türkçe F** (`TrF`) — official TS 2117 ergonomic Turkish F layout!
//!
//! Press `Alt+Shift` at any time (or use Settings / `kbd <trq|trf|us>`) to switch live.

use alloc::format;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use crate::constants::{matches_any, DRIVER, PATH};
use crate::io::{inb, outb};
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

/// 8042 PS/2 data port (read/write).
const PS2_DATA_PORT: u16 = 0x60;

/// 8042 PS/2 status (read) and command (write) port.
const PS2_STATUS_CMD_PORT: u16 = 0x64;

/// Persistent keyboard layout configuration path.
pub const INPUT_CFG_PATH: &str = PATH.CFG.INPUT;

/// Extended non-ASCII navigation & shortcut key codes emitted by PS/2 scancodes for Artan UI widgets.
pub const KEY_CTRL_A: char = '\x01';
pub const KEY_CTRL_C: char = '\x03';
pub const KEY_CTRL_X: char = '\x04';
pub const KEY_CTRL_V: char = '\x05';
pub const KEY_CTRL_L: char = '\x0C';
pub const KEY_UP: char = '\x11';
pub const KEY_DOWN: char = '\x12';
pub const KEY_LEFT: char = '\x13';
pub const KEY_RIGHT: char = '\x14';
pub const KEY_HOME: char = '\x15';
pub const KEY_END: char = '\x16';
pub const KEY_ALT_TAB: char = '\x18';
pub const KEY_ALT_SHIFT_TAB: char = '\x19';
pub const KEY_ALT_RELEASE: char = '\x1A';
pub const KEY_F8: char = '\x1C';
pub const KEY_F9: char = '\x1D';
pub const KEY_DELETE: char = '\x7F';

/// Phase 17C: Virtual Workspace (`1..=4`) & Window Snapping shortcut codes (`Super+...` / `Alt+1..4` / `Ctrl+Alt+Arrow`).
pub const KEY_WS_1: char = '\u{E011}';
pub const KEY_WS_2: char = '\u{E012}';
pub const KEY_WS_3: char = '\u{E013}';
pub const KEY_WS_4: char = '\u{E014}';
pub const KEY_WS_MOVE_1: char = '\u{E015}';
pub const KEY_WS_MOVE_2: char = '\u{E016}';
pub const KEY_WS_MOVE_3: char = '\u{E017}';
pub const KEY_WS_MOVE_4: char = '\u{E018}';
pub const KEY_SNAP_LEFT: char = '\u{E019}';
pub const KEY_SNAP_RIGHT: char = '\u{E01A}';
pub const KEY_SNAP_UP: char = '\u{E01B}';
pub const KEY_SNAP_DOWN: char = '\u{E01C}';
/// Phase 17D: PrintScreen (`Full`) & `Shift+PrintScreen` (`Region`) screenshot triggers.
pub const KEY_PRINTSCREEN: char = '\u{E01D}';
/// Edge-to-edge F11 Fullscreen toggle key (`Set 1 = 0x57`, `USB HID = 0x44`).
pub const KEY_F11: char = '\u{E01F}';

/// Lock-free 128-bit raw Set 1 scancode pressed bitmask for games (`SYS_INPUT_POLL`).
static KEY_STATE_LO: AtomicU64 = AtomicU64::new(0);
static KEY_STATE_HI: AtomicU64 = AtomicU64::new(0);

/// Returns `(keys_lo, keys_hi)` 128-bit bitmask of currently held Set 1 scancodes (`0x00..=0x7F`).
#[inline]
pub fn raw_key_state() -> (u64, u64) {
    (
        KEY_STATE_LO.load(Ordering::Relaxed),
        KEY_STATE_HI.load(Ordering::Relaxed),
    )
}
pub const KEY_SHIFT_PRINTSCREEN: char = '\u{E01E}';
/// Phase 19A: Standard editor/app Ctrl+Key shortcuts (Unicode PUA — zero collision with ASCII/Nav).
pub const KEY_CTRL_S: char = '\u{E020}';
pub const KEY_CTRL_F: char = '\u{E021}';
pub const KEY_CTRL_Z: char = '\u{E022}';
pub const KEY_CTRL_Y: char = '\u{E023}';
pub const KEY_CTRL_O: char = '\u{E024}';
pub const KEY_CTRL_N: char = '\u{E025}';
pub const KEY_CTRL_W: char = '\u{E026}';
pub const KEY_CTRL_H: char = '\u{E027}';
/// Standard file/desktop action function keys (`F2` Inline Rename, `F5` Refresh).
pub const KEY_F2: char = '\u{E028}';
pub const KEY_F5: char = '\u{E029}';
pub const KEY_CTRL_T: char = '\u{E02A}';
pub const KEY_PAGE_UP: char = '\u{E02B}';
pub const KEY_PAGE_DOWN: char = '\u{E02C}';
pub const KEY_ALT_F4: char = '\u{E02D}';
pub const KEY_SUPER_TAP: char = '\u{E02E}';
pub const KEY_SUPER_L: char = '\u{E02F}';
pub const KEY_SUPER_D: char = '\u{E035}';
/// Hardware `Fn+` / Multimedia Volume & Brightness hotkey codes (Unicode PUA).
pub const KEY_VOL_MUTE: char = '\u{E030}';
pub const KEY_VOL_DOWN: char = '\u{E031}';
pub const KEY_VOL_UP: char = '\u{E032}';
pub const KEY_BRIGHT_DOWN: char = '\u{E033}';
pub const KEY_BRIGHT_UP: char = '\u{E034}';

/// Supported Phase 12 keyboard layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum KeyboardLayout {
    Us = 0,
    TrQ = 1,
    TrF = 2,
}

impl KeyboardLayout {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Us => DRIVER.KEYBOARD.LAYOUT.US,
            Self::TrQ => DRIVER.KEYBOARD.LAYOUT.TR_Q,
            Self::TrF => DRIVER.KEYBOARD.LAYOUT.TR_F,
        }
    }

    pub const fn short_badge(self) -> &'static str {
        match self {
            Self::Us => DRIVER.KEYBOARD.LAYOUT.US_BADGE,
            Self::TrQ => DRIVER.KEYBOARD.LAYOUT.TR_Q_BADGE,
            Self::TrF => DRIVER.KEYBOARD.LAYOUT.TR_F_BADGE,
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Us => DRIVER.KEYBOARD.LAYOUT.US_NAME,
            Self::TrQ => DRIVER.KEYBOARD.LAYOUT.TR_Q_NAME,
            Self::TrF => DRIVER.KEYBOARD.LAYOUT.TR_F_NAME,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        if matches_any(s, DRIVER.KEYBOARD.LAYOUT.US_ALIASES) {
            Some(Self::Us)
        } else if matches_any(s, DRIVER.KEYBOARD.LAYOUT.TR_Q_ALIASES) {
            Some(Self::TrQ)
        } else if matches_any(s, DRIVER.KEYBOARD.LAYOUT.TR_F_ALIASES) {
            Some(Self::TrF)
        } else {
            None
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::TrQ,
            2 => Self::TrF,
            _ => Self::Us,
        }
    }

    pub const fn cycle_next(self) -> Self {
        match self {
            Self::Us => Self::TrQ,
            Self::TrQ => Self::TrF,
            Self::TrF => Self::Us,
        }
    }
}

/// Capacity of the lock-free keyboard input ring buffer (must be a power of two).
const KEY_BUFFER_SIZE: usize = 256;

/// Lock-free SPSC ring buffer holding full Unicode scalar (`char as u32`) events from `IRQ1`.
static mut KEY_BUFFER: [u32; KEY_BUFFER_SIZE] = [0; KEY_BUFFER_SIZE];
static WRITE_IDX: AtomicUsize = AtomicUsize::new(0);
static READ_IDX: AtomicUsize = AtomicUsize::new(0);

/// Active keyboard layout (`Us` default for seamless ASCII boot commands; switchable live).
static ACTIVE_LAYOUT: AtomicU8 = AtomicU8::new(KeyboardLayout::Us as u8);

/// Modifier key states updated exclusively inside the `IRQ1` handler.
static SHIFT_HELD: AtomicBool = AtomicBool::new(false);
static CTRL_HELD: AtomicBool = AtomicBool::new(false);
static ALT_HELD: AtomicBool = AtomicBool::new(false);
static ALTGR_HELD: AtomicBool = AtomicBool::new(false);
static SUPER_HELD: AtomicBool = AtomicBool::new(false);
static SUPER_COMBO_USED: AtomicBool = AtomicBool::new(false);
static CAPS_LOCK: AtomicBool = AtomicBool::new(false);
static EXTENDED_PREFIX: AtomicBool = AtomicBool::new(false);

/// Modifier bitmask flags propagated across Ring 0 -> Ring 3 IPC events.
pub const MOD_SHIFT: u8 = 1 << 0;
pub const MOD_CTRL: u8 = 1 << 1;
pub const MOD_ALT: u8 = 1 << 2;
pub const MOD_SUPER: u8 = 1 << 3;

/// Returns a lock-free bitmask of currently held modifier keys (`MOD_SHIFT|MOD_CTRL|MOD_ALT|MOD_SUPER`).
#[inline]
pub fn modifiers_mask() -> u8 {
    let mut m = 0u8;
    if SHIFT_HELD.load(Ordering::Relaxed) {
        m |= MOD_SHIFT;
    }
    if CTRL_HELD.load(Ordering::Relaxed) {
        m |= MOD_CTRL;
    }
    if ALT_HELD.load(Ordering::Relaxed) {
        m |= MOD_ALT;
    }
    if SUPER_HELD.load(Ordering::Relaxed) {
        m |= MOD_SUPER;
    }
    m
}

/// Returns `true` if either Shift key is currently held down.
#[inline]
pub fn is_shift_held() -> bool {
    SHIFT_HELD.load(Ordering::Relaxed)
}

/// Returns `true` if either Ctrl key is currently held down.
#[allow(dead_code)]
#[inline]
pub fn is_ctrl_held() -> bool {
    CTRL_HELD.load(Ordering::Relaxed)
}

/// Total number of raw scancode interrupts processed since boot.
static KEY_IRQS: AtomicU64 = AtomicU64::new(0);

/// Returns the active [`KeyboardLayout`] (lock-free).
#[inline]
pub fn layout() -> KeyboardLayout {
    KeyboardLayout::from_u8(ACTIVE_LAYOUT.load(Ordering::Relaxed))
}

/// Sets the active keyboard layout and persists it to `/Data/System/input.cfg`.
pub fn set_layout(l: KeyboardLayout) {
    ACTIVE_LAYOUT.store(l as u8, Ordering::Relaxed);
    let body = format!(
        "# Artan OS Keyboard Layout (Phase 12)\n{}={}\n",
        DRIVER.KEYBOARD.KEY.LAYOUT,
        l.slug()
    );
    let _ = fs::write_file(INPUT_CFG_PATH, body.as_bytes());
    serial_println!("[KBD] Layout switched -> {} ({}).", l.display_name(), l.slug());
}

/// Loads persisted keyboard layout from `/Data/System/input.cfg`.
pub fn load_config() {
    if let Ok(bytes) = fs::read_file(INPUT_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    if k.trim() == DRIVER.KEYBOARD.KEY.LAYOUT {
                        if let Some(parsed) = KeyboardLayout::from_str(v) {
                            ACTIVE_LAYOUT.store(parsed as u8, Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    }
    serial_println!("[KBD] Active layout: {}", layout().display_name());
}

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
        for _ in 0..64 {
            if (inb(PS2_STATUS_CMD_PORT) & 0x01) == 0 {
                break;
            }
            let _ = inb(PS2_DATA_PORT);
        }

        if wait_input_ready() {
            outb(PS2_STATUS_CMD_PORT, 0x20);
            if wait_output_ready() {
                let mut config = inb(PS2_DATA_PORT);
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

/// Invoked by the `IRQ1` handler to drain ready 8042 bytes and enqueue Unicode characters.
pub fn on_irq1() {
    for _ in 0..8 {
        let status = unsafe { inb(PS2_STATUS_CMD_PORT) };
        if (status & 0x01) == 0 {
            break;
        }
        let byte = unsafe { inb(PS2_DATA_PORT) };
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

    if scancode == 0xE0 {
        EXTENDED_PREFIX.store(true, Ordering::Relaxed);
        return;
    }
    if EXTENDED_PREFIX.swap(false, Ordering::Relaxed) {
        // Update 128-bit live held-key bitmask for low-latency games (`SYS_INPUT_POLL`).
    let is_break = (scancode & 0x80) != 0;
    let base_code = scancode & 0x7F;
    if base_code < 64 {
        let bit = 1u64 << base_code;
        if is_break {
            KEY_STATE_LO.fetch_and(!bit, Ordering::Relaxed);
        } else {
            KEY_STATE_LO.fetch_or(bit, Ordering::Relaxed);
        }
    } else {
        let bit = 1u64 << (base_code - 64);
        if is_break {
            KEY_STATE_HI.fetch_and(!bit, Ordering::Relaxed);
        } else {
            KEY_STATE_HI.fetch_or(bit, Ordering::Relaxed);
        }
    }

    if !is_break && SUPER_HELD.load(Ordering::Relaxed) {
        SUPER_COMBO_USED.store(true, Ordering::Relaxed);
    }

    match scancode {
            // Right Ctrl pressed (`0xE0 0x1D`) / released (`0xE0 0x9D`)
            0x1D => {
                CTRL_HELD.store(true, Ordering::Relaxed);
            }
            0x9D => {
                CTRL_HELD.store(false, Ordering::Relaxed);
            }
            // Right Alt (AltGr) pressed (`0xE0 0x38`) / released (`0xE0 0xB8`)
            0x38 => {
                ALTGR_HELD.store(true, Ordering::Relaxed);
            }
            0xB8 => {
                ALTGR_HELD.store(false, Ordering::Relaxed);
            }
            // Left/Right Super (Windows/Meta) key (`0xE0 0x5B`/`0x5C` make, `0xE0 0xDB`/`0xDC` break)
            0x5B | 0x5C => {
                if !SUPER_HELD.swap(true, Ordering::Relaxed) {
                    SUPER_COMBO_USED.store(false, Ordering::Relaxed);
                }
            }
            0xDB | 0xDC => {
                let was_held = SUPER_HELD.swap(false, Ordering::Relaxed);
                if was_held && !SUPER_COMBO_USED.swap(false, Ordering::Relaxed) {
                    push_char(KEY_SUPER_TAP);
                }
            }
            code if (code & 0x80) == 0 => {
                if SUPER_HELD.load(Ordering::Relaxed) {
                    SUPER_COMBO_USED.store(true, Ordering::Relaxed);
                }
                let snap_mod = SUPER_HELD.load(Ordering::Relaxed)
                    || (CTRL_HELD.load(Ordering::Relaxed) && ALT_HELD.load(Ordering::Relaxed));
                let nav = match code {
                    0x48 => Some(if snap_mod { KEY_SNAP_UP } else { KEY_UP }),
                    0x50 => Some(if snap_mod { KEY_SNAP_DOWN } else { KEY_DOWN }),
                    0x4B => Some(if snap_mod { KEY_SNAP_LEFT } else { KEY_LEFT }),
                    0x4D => Some(if snap_mod { KEY_SNAP_RIGHT } else { KEY_RIGHT }),
                    0x47 => Some(KEY_HOME),
                    0x4F => Some(KEY_END),
                    0x49 => Some(KEY_PAGE_UP),
                    0x51 => Some(KEY_PAGE_DOWN),
                    0x53 => Some(KEY_DELETE),
                    0x20 => Some(KEY_VOL_MUTE),
                    0x2E => Some(KEY_VOL_DOWN),
                    0x30 => Some(KEY_VOL_UP),
                    0x6E => Some(KEY_BRIGHT_UP),
                    0x6F => Some(KEY_BRIGHT_DOWN),
                    0x37 => Some(if SHIFT_HELD.load(Ordering::Relaxed) {
                        KEY_SHIFT_PRINTSCREEN
                    } else {
                        KEY_PRINTSCREEN
                    }),
                    0x35 => Some('/'),
                    0x1C => Some('\n'),
                    _ => None,
                };
                if let Some(ch) = nav {
                    push_char(ch);
                }
            }
            _ => {}
        }
        return;
    }

    // Update 128-bit live held-key bitmask for low-latency games (`SYS_INPUT_POLL`).
    let is_break = (scancode & 0x80) != 0;
    let base_code = scancode & 0x7F;
    if base_code < 64 {
        let bit = 1u64 << base_code;
        if is_break {
            KEY_STATE_LO.fetch_and(!bit, Ordering::Relaxed);
        } else {
            KEY_STATE_LO.fetch_or(bit, Ordering::Relaxed);
        }
    } else {
        let bit = 1u64 << (base_code - 64);
        if is_break {
            KEY_STATE_HI.fetch_and(!bit, Ordering::Relaxed);
        } else {
            KEY_STATE_HI.fetch_or(bit, Ordering::Relaxed);
        }
    }

    if !is_break && SUPER_HELD.load(Ordering::Relaxed) {
        SUPER_COMBO_USED.store(true, Ordering::Relaxed);
    }

    match scancode {
        // Left Ctrl (0x1D) pressed / (0x9D) released
        0x1D => {
            CTRL_HELD.store(true, Ordering::Relaxed);
        }
        0x9D => {
            CTRL_HELD.store(false, Ordering::Relaxed);
        }
        // Left Shift (0x2A) or Right Shift (0x36) pressed
        0x2A | 0x36 => {
            SHIFT_HELD.store(true, Ordering::Relaxed);
            if ALT_HELD.load(Ordering::Relaxed) {
                let next = layout().cycle_next();
                ACTIVE_LAYOUT.store(next as u8, Ordering::Relaxed);
            }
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
                push_char(KEY_ALT_RELEASE);
            }
        }
        // Universal VM/Laptop Fn+ fallback: Alt/Super + F1/F2/F3 (Mute/Vol-/Vol+) & F6/F7 (Bright-/Bright+)
        0x3B if ALT_HELD.load(Ordering::Relaxed) || SUPER_HELD.load(Ordering::Relaxed) => {
            push_char(KEY_VOL_MUTE);
        }
        0x3C if ALT_HELD.load(Ordering::Relaxed) || SUPER_HELD.load(Ordering::Relaxed) => {
            push_char(KEY_VOL_DOWN);
        }
        0x3D if ALT_HELD.load(Ordering::Relaxed) || SUPER_HELD.load(Ordering::Relaxed) => {
            push_char(KEY_VOL_UP);
        }
        0x40 if ALT_HELD.load(Ordering::Relaxed) || SUPER_HELD.load(Ordering::Relaxed) => {
            push_char(KEY_BRIGHT_DOWN);
        }
        0x41 if ALT_HELD.load(Ordering::Relaxed) || SUPER_HELD.load(Ordering::Relaxed) => {
            push_char(KEY_BRIGHT_UP);
        }
        // Alt+F4 (0x3E) -> close focused window
        0x3E if ALT_HELD.load(Ordering::Relaxed) => {
            push_char(KEY_ALT_F4);
        }
        // Super+L (0x26) -> Lock Session; Super+D (0x20) -> Show Desktop
        0x26 if SUPER_HELD.load(Ordering::Relaxed) => {
            push_char(KEY_SUPER_L);
        }
        0x20 if SUPER_HELD.load(Ordering::Relaxed) => {
            push_char(KEY_SUPER_D);
        }
        // Function keys F2 (0x3C = Inline Rename), F5 (0x3F = Refresh), F8 (Safe Boot), F9 (Recovery)
        0x3C => {
            push_char(KEY_F2);
        }
        0x3F => {
            push_char(KEY_F5);
        }
        0x42 => {
            push_char(KEY_F8);
        }
        0x43 => {
            push_char(KEY_F9);
        }
        // F11 (0x57) -> toggle edge-to-edge Fullscreen mode on focused window
        0x57 => {
            push_char(KEY_F11);
        }
        // Caps Lock (0x3A) pressed -> toggle state
        0x3A => {
            let prev = CAPS_LOCK.load(Ordering::Relaxed);
            CAPS_LOCK.store(!prev, Ordering::Relaxed);
        }
        // Numpad arithmetic operators (`*`, `-`, `+`) work identically across all keyboard layouts.
        0x37 => {
            push_char('*');
        }
        0x4A => {
            push_char('-');
        }
        0x4E => {
            push_char('+');
        }
        // Ignore key-release (break) codes (`bit 7 == 1`)
        0x80..=0xFF => {}
        // Tab (0x0F) while Alt is held -> emit `Alt+Tab` / `Alt+Shift+Tab` switcher control codes
        0x0F if ALT_HELD.load(Ordering::Relaxed) => {
            if SHIFT_HELD.load(Ordering::Relaxed) {
                push_char(KEY_ALT_SHIFT_TAB);
            } else {
                push_char(KEY_ALT_TAB);
            }
        }
        // Phase 17C: `Super+1..4` or `Alt+1..4` switches Virtual Workspace (`+Shift` moves active window).
        0x02..=0x05
            if SUPER_HELD.load(Ordering::Relaxed)
                || (ALT_HELD.load(Ordering::Relaxed) && !CTRL_HELD.load(Ordering::Relaxed)) =>
        {
            let shift = SHIFT_HELD.load(Ordering::Relaxed);
            let ch = match (scancode - 0x02, shift) {
                (0, false) => KEY_WS_1,
                (1, false) => KEY_WS_2,
                (2, false) => KEY_WS_3,
                (3, false) => KEY_WS_4,
                (0, true) => KEY_WS_MOVE_1,
                (1, true) => KEY_WS_MOVE_2,
                (2, true) => KEY_WS_MOVE_3,
                _ => KEY_WS_MOVE_4,
            };
            push_char(ch);
        }
        // Translate key-press (make) code according to the active keyboard layout
        make_code => {
            let shift = SHIFT_HELD.load(Ordering::Relaxed);
            let caps = CAPS_LOCK.load(Ordering::Relaxed);
            let altgr = ALTGR_HELD.load(Ordering::Relaxed);
            let decoded = match layout() {
                KeyboardLayout::Us => decode_set1_us(make_code, shift, caps),
                KeyboardLayout::TrQ => decode_set1_tr_q(make_code, shift, caps, altgr),
                KeyboardLayout::TrF => decode_set1_tr_f(make_code, shift, caps, altgr),
            };
            if let Some(ch) = decoded {
                if CTRL_HELD.load(Ordering::Relaxed) {
                    match ch {
                        'a' | 'A' => push_char(KEY_CTRL_A),
                        'c' | 'C' => push_char(KEY_CTRL_C),
                        'x' | 'X' => push_char(KEY_CTRL_X),
                        'v' | 'V' => push_char(KEY_CTRL_V),
                        's' | 'S' => push_char(KEY_CTRL_S),
                        'f' | 'F' => push_char(KEY_CTRL_F),
                        'z' | 'Z' => push_char(KEY_CTRL_Z),
                        'y' | 'Y' => push_char(KEY_CTRL_Y),
                        'o' | 'O' => push_char(KEY_CTRL_O),
                        'n' | 'N' => push_char(KEY_CTRL_N),
                        'w' | 'W' => push_char(KEY_CTRL_W),
                        'h' | 'H' => push_char(KEY_CTRL_H),
                        't' | 'T' => push_char(KEY_CTRL_T),
                        'l' | 'L' => push_char(KEY_CTRL_L),
                        _ => {}
                    }
                } else {
                    push_char(ch);
                }
            }
        }
    }
}

/// Interrupt-safe lock protecting the MPSC keyboard ring buffer against races between
/// PS/2 `IRQ1` interrupts and Ring 3 USB HID keyboard report injection (`SYS_USB_HID_INPUT`).
static KEY_QUEUE_LOCK: IrqSpinLock<()> = IrqSpinLock::new(());

/// Pushes one Unicode `char` into the ring buffer if space is available.
fn push_char(ch: char) {
    let _guard = KEY_QUEUE_LOCK.lock();
    let write = WRITE_IDX.load(Ordering::Relaxed);
    let next = (write + 1) & (KEY_BUFFER_SIZE - 1);
    if next != READ_IDX.load(Ordering::Acquire) {
        unsafe {
            KEY_BUFFER[write] = ch as u32;
        }
        WRITE_IDX.store(next, Ordering::Release);
    }
}

/// Pops the next decoded Unicode character from the keyboard buffer, if any.
pub fn pop_char() -> Option<char> {
    let _guard = KEY_QUEUE_LOCK.lock();
    let read = READ_IDX.load(Ordering::Relaxed);
    if read == WRITE_IDX.load(Ordering::Acquire) {
        return None;
    }
    let raw = unsafe { KEY_BUFFER[read] };
    READ_IDX.store((read + 1) & (KEY_BUFFER_SIZE - 1), Ordering::Release);
    char::from_u32(raw)
}

/// Returns the total count of `IRQ1` keyboard interrupts processed since boot.
#[inline]
pub fn irq_count() -> u64 {
    KEY_IRQS.load(Ordering::Relaxed)
}

/// Processes a standard 8-byte USB HID Boot Keyboard report (`Phase 16B`), routing through
/// Artan OS's active TR-Q / TR-F / US layout, modifiers, and global desktop shortcuts!
pub fn inject_usb_hid_report(prev_mods: u8, prev_keys: &[u8; 6], report: &[u8; 8]) {
    let mods = report[0];
    // Sync modifier transitions (`bit0=LCtrl, bit1=LShift, bit2=LAlt, bit3=LGui, bit4=RCtrl, bit5=RShift, bit6=RAlt, bit7=RGui`)
    let changed_mods = mods ^ prev_mods;
    if (changed_mods & 0x11) != 0 {
        CTRL_HELD.store((mods & 0x11) != 0, Ordering::Relaxed);
    }
    if (changed_mods & 0x22) != 0 {
        SHIFT_HELD.store((mods & 0x22) != 0, Ordering::Relaxed);
    }
    if (changed_mods & 0x04) != 0 {
        let now_alt = (mods & 0x04) != 0;
        let was_alt = ALT_HELD.swap(now_alt, Ordering::Relaxed);
        if was_alt && !now_alt {
            push_char(KEY_ALT_RELEASE);
        }
    }
    if (changed_mods & 0x40) != 0 {
        ALTGR_HELD.store((mods & 0x40) != 0, Ordering::Relaxed);
    }
    if (changed_mods & 0x88) != 0 {
        let now_super = (mods & 0x88) != 0;
        let was_super = SUPER_HELD.swap(now_super, Ordering::Relaxed);
        if now_super && !was_super {
            SUPER_COMBO_USED.store(false, Ordering::Relaxed);
        } else if was_super && !now_super && !SUPER_COMBO_USED.swap(false, Ordering::Relaxed) {
            push_char(KEY_SUPER_TAP);
        }
    }

    // Emit newly pressed USB HID Usage IDs (present in `report[2..8]` and absent from `prev_keys`)
    for &usage in &report[2..8] {
        if usage < 4 || prev_keys.contains(&usage) {
            continue;
        }
        KEY_IRQS.fetch_add(1, Ordering::Relaxed);
        if let Some((extended, scancode)) = usb_hid_usage_to_set1(usage) {
            if extended {
                process_scancode_byte(0xE0);
            }
            process_scancode_byte(scancode);
        }
    }
}

/// Maps standard USB HID Keyboard/Keypad Page (0x07) Usage IDs -> `(is_extended_e0, set1_make_code)`.
fn usb_hid_usage_to_set1(u: u8) -> Option<(bool, u8)> {
    let pair = match u {
        0x04 => (false, 0x1E), // A
        0x05 => (false, 0x30), // B
        0x06 => (false, 0x2E), // C
        0x07 => (false, 0x20), // D
        0x08 => (false, 0x12), // E
        0x09 => (false, 0x21), // F
        0x0A => (false, 0x22), // G
        0x0B => (false, 0x23), // H
        0x0C => (false, 0x17), // I
        0x0D => (false, 0x24), // J
        0x0E => (false, 0x25), // K
        0x0F => (false, 0x26), // L
        0x10 => (false, 0x32), // M
        0x11 => (false, 0x31), // N
        0x12 => (false, 0x18), // O
        0x13 => (false, 0x19), // P
        0x14 => (false, 0x10), // Q
        0x15 => (false, 0x13), // R
        0x16 => (false, 0x1F), // S
        0x17 => (false, 0x14), // T
        0x18 => (false, 0x16), // U
        0x19 => (false, 0x2F), // V
        0x1A => (false, 0x11), // W
        0x1B => (false, 0x2D), // X
        0x1C => (false, 0x15), // Y
        0x1D => (false, 0x2C), // Z
        0x1E..=0x27 => (false, 0x02 + (u - 0x1E)), // 1..0
        0x28 => (false, 0x1C), // Enter
        0x29 => (false, 0x01), // Esc
        0x2A => (false, 0x0E), // Backspace
        0x2B => (false, 0x0F), // Tab
        0x2C => (false, 0x39), // Space
        0x2D => (false, 0x0C), // -
        0x2E => (false, 0x0D), // =
        0x2F => (false, 0x1A), // [
        0x30 => (false, 0x1B), // ]
        0x31 => (false, 0x2B), // \
        0x33 => (false, 0x27), // ;
        0x34 => (false, 0x28), // '
        0x35 => (false, 0x29), // `
        0x36 => (false, 0x33), // ,
        0x37 => (false, 0x34), // .
        0x38 => (false, 0x35), // /
        0x39 => (false, 0x3A), // CapsLock
        0x3A => (false, 0x3B), // F1
        0x3B => (false, 0x3C), // F2
        0x3C => (false, 0x3D), // F3
        0x3D => (false, 0x3E), // F4
        0x3E => (false, 0x3F), // F5
        0x3F => (false, 0x40), // F6
        0x40 => (false, 0x41), // F7
        0x41 => (false, 0x42), // F8
        0x42 => (false, 0x43), // F9
        0x43 => (false, 0x44), // F10
        0x44 => (false, 0x57), // F11
        0x45 => (false, 0x58), // F12
        0x46 => (true, 0x37),  // PrintScreen
        0x4A => (true, 0x47),  // Home
        0x4B => (true, 0x49),  // PageUp
        0x4C => (true, 0x53),  // Delete
        0x4D => (true, 0x4F),  // End
        0x4E => (true, 0x51),  // PageDown
        0x4F => (true, 0x4D),  // Right
        0x50 => (true, 0x4B),  // Left
        0x51 => (true, 0x50),  // Down
        0x52 => (true, 0x48),  // Up
        0x54 => (true, 0x35),  // KP /
        0x55 => (false, 0x37), // KP *
        0x56 => (false, 0x4A), // KP -
        0x57 => (false, 0x4E), // KP +
        0x58 => (true, 0x1C),  // KP Enter
        0x64 => (false, 0x56), // Non-US \ / < >
        0x7F => (true, 0x20),  // Keyboard Mute
        0x80 => (true, 0x30),  // Keyboard Volume Up
        0x81 => (true, 0x2E),  // Keyboard Volume Down
        _ => return None,
    };
    Some(pair)
}

/// Translates an IBM PC Set 1 make code using US QWERTY layout rules.
fn decode_set1_us(code: u8, shift: bool, caps: bool) -> Option<char> {
    let upper = shift ^ caps;
    let ch = match code {
        0x01 => '\x1B',
        0x02 => if shift { '!' } else { '1' },
        0x03 => if shift { '@' } else { '2' },
        0x04 => if shift { '#' } else { '3' },
        0x05 => if shift { '$' } else { '4' },
        0x06 => if shift { '%' } else { '5' },
        0x07 => if shift { '^' } else { '6' },
        0x08 => if shift { '&' } else { '7' },
        0x09 => if shift { '*' } else { '8' },
        0x0A => if shift { '(' } else { '9' },
        0x0B => if shift { ')' } else { '0' },
        0x0C => if shift { '_' } else { '-' },
        0x0D => if shift { '+' } else { '=' },
        0x0E => '\x08',
        0x0F => '\t',
        0x10 => if upper { 'Q' } else { 'q' },
        0x11 => if upper { 'W' } else { 'w' },
        0x12 => if upper { 'E' } else { 'e' },
        0x13 => if upper { 'R' } else { 'r' },
        0x14 => if upper { 'T' } else { 't' },
        0x15 => if upper { 'Y' } else { 'y' },
        0x16 => if upper { 'U' } else { 'u' },
        0x17 => if upper { 'I' } else { 'i' },
        0x18 => if upper { 'O' } else { 'o' },
        0x19 => if upper { 'P' } else { 'p' },
        0x1A => if shift { '{' } else { '[' },
        0x1B => if shift { '}' } else { ']' },
        0x1C => '\n',
        0x1E => if upper { 'A' } else { 'a' },
        0x1F => if upper { 'S' } else { 's' },
        0x20 => if upper { 'D' } else { 'd' },
        0x21 => if upper { 'F' } else { 'f' },
        0x22 => if upper { 'G' } else { 'g' },
        0x23 => if upper { 'H' } else { 'h' },
        0x24 => if upper { 'J' } else { 'j' },
        0x25 => if upper { 'K' } else { 'k' },
        0x26 => if upper { 'L' } else { 'l' },
        0x27 => if shift { ':' } else { ';' },
        0x28 => if shift { '"' } else { '\'' },
        0x29 => if shift { '~' } else { '`' },
        0x2B => if shift { '|' } else { '\\' },
        0x2C => if upper { 'Z' } else { 'z' },
        0x2D => if upper { 'X' } else { 'x' },
        0x2E => if upper { 'C' } else { 'c' },
        0x2F => if upper { 'V' } else { 'v' },
        0x30 => if upper { 'B' } else { 'b' },
        0x31 => if upper { 'N' } else { 'n' },
        0x32 => if upper { 'M' } else { 'm' },
        0x33 => if shift { '<' } else { ',' },
        0x34 => if shift { '>' } else { '.' },
        0x35 => if shift { '?' } else { '/' },
        0x39 => ' ',
        _ => return None,
    };
    Some(ch)
}

/// Translates an IBM PC Set 1 make code using standard **Türkçe Q** layout rules (with AltGr).
fn decode_set1_tr_q(code: u8, shift: bool, caps: bool, altgr: bool) -> Option<char> {
    if altgr {
        let ag = match code {
            0x02 => Some('>'),
            0x03 => Some('£'),
            0x04 => Some('#'),
            0x05 => Some('$'),
            0x08 => Some('{'),
            0x09 => Some('['),
            0x0A => Some(']'),
            0x0B => Some('}'),
            0x0C => Some('\\'),
            0x0D => Some('|'),
            0x10 => Some('@'),
            0x12 => Some('€'),
            0x14 => Some('₺'),
            0x1B => Some('~'),
            0x56 => Some('|'),
            _ => None,
        };
        if ag.is_some() {
            return ag;
        }
    }
    let upper = shift ^ caps;
    let ch = match code {
        0x01 => '\x1B',
        0x02 => if shift { '!' } else { '1' },
        0x03 => if shift { '\'' } else { '2' },
        0x04 => if shift { '^' } else { '3' },
        0x05 => if shift { '+' } else { '4' },
        0x06 => if shift { '%' } else { '5' },
        0x07 => if shift { '&' } else { '6' },
        0x08 => if shift { '/' } else { '7' },
        0x09 => if shift { '(' } else { '8' },
        0x0A => if shift { ')' } else { '9' },
        0x0B => if shift { '=' } else { '0' },
        0x0C => if shift { '?' } else { '*' },
        0x0D => if shift { '_' } else { '-' },
        0x0E => '\x08',
        0x0F => '\t',
        0x10 => if upper { 'Q' } else { 'q' },
        0x11 => if upper { 'W' } else { 'w' },
        0x12 => if upper { 'E' } else { 'e' },
        0x13 => if upper { 'R' } else { 'r' },
        0x14 => if upper { 'T' } else { 't' },
        0x15 => if upper { 'Y' } else { 'y' },
        0x16 => if upper { 'U' } else { 'u' },
        0x17 => if upper { 'I' } else { 'ı' },
        0x18 => if upper { 'O' } else { 'o' },
        0x19 => if upper { 'P' } else { 'p' },
        0x1A => if upper { 'Ğ' } else { 'ğ' },
        0x1B => if upper { 'Ü' } else { 'ü' },
        0x1C => '\n',
        0x1E => if upper { 'A' } else { 'a' },
        0x1F => if upper { 'S' } else { 's' },
        0x20 => if upper { 'D' } else { 'd' },
        0x21 => if upper { 'F' } else { 'f' },
        0x22 => if upper { 'G' } else { 'g' },
        0x23 => if upper { 'H' } else { 'h' },
        0x24 => if upper { 'J' } else { 'j' },
        0x25 => if upper { 'K' } else { 'k' },
        0x26 => if upper { 'L' } else { 'l' },
        0x27 => if upper { 'Ş' } else { 'ş' },
        0x28 => if upper { 'İ' } else { 'i' },
        0x29 => if shift { 'é' } else { '"' },
        0x2B => if shift { ';' } else { ',' },
        0x2C => if upper { 'Z' } else { 'z' },
        0x2D => if upper { 'X' } else { 'x' },
        0x2E => if upper { 'C' } else { 'c' },
        0x2F => if upper { 'V' } else { 'v' },
        0x30 => if upper { 'B' } else { 'b' },
        0x31 => if upper { 'N' } else { 'n' },
        0x32 => if upper { 'M' } else { 'm' },
        0x33 => if upper { 'Ö' } else { 'ö' },
        0x34 => if upper { 'Ç' } else { 'ç' },
        0x35 => if shift { ':' } else { '.' },
        0x56 => if shift { '>' } else { '<' },
        0x39 => ' ',
        _ => return None,
    };
    Some(ch)
}

/// Translates an IBM PC Set 1 make code using official TS 2117 **Türkçe F** layout rules.
fn decode_set1_tr_f(code: u8, shift: bool, caps: bool, altgr: bool) -> Option<char> {
    if altgr {
        let ag = match code {
            0x04 => Some('#'),
            0x05 => Some('$'),
            0x08 => Some('{'),
            0x09 => Some('['),
            0x0A => Some(']'),
            0x0B => Some('}'),
            0x0C => Some('\\'),
            0x0D => Some('|'),
            0x10 => Some('@'),
            0x12 => Some('€'),
            0x14 => Some('₺'),
            _ => None,
        };
        if ag.is_some() {
            return ag;
        }
    }
    let upper = shift ^ caps;
    let ch = match code {
        0x01 => '\x1B',
        0x02 => if shift { '!' } else { '1' },
        0x03 => if shift { '"' } else { '2' },
        0x04 => if shift { '^' } else { '3' },
        0x05 => if shift { '$' } else { '4' },
        0x06 => if shift { '%' } else { '5' },
        0x07 => if shift { '&' } else { '6' },
        0x08 => if shift { '\'' } else { '7' },
        0x09 => if shift { '(' } else { '8' },
        0x0A => if shift { ')' } else { '9' },
        0x0B => if shift { '=' } else { '0' },
        0x0C => if shift { '?' } else { '/' },
        0x0D => if shift { '_' } else { '-' },
        0x0E => '\x08',
        0x0F => '\t',
        // Top alpha row: F G Ğ I O D R N H P Q W
        0x10 => if upper { 'F' } else { 'f' },
        0x11 => if upper { 'G' } else { 'g' },
        0x12 => if upper { 'Ğ' } else { 'ğ' },
        0x13 => if upper { 'I' } else { 'ı' },
        0x14 => if upper { 'O' } else { 'o' },
        0x15 => if upper { 'D' } else { 'd' },
        0x16 => if upper { 'R' } else { 'r' },
        0x17 => if upper { 'N' } else { 'n' },
        0x18 => if upper { 'H' } else { 'h' },
        0x19 => if upper { 'P' } else { 'p' },
        0x1A => if upper { 'Q' } else { 'q' },
        0x1B => if upper { 'W' } else { 'w' },
        0x1C => '\n',
        // Home row: U İ E A Ü T K M L Y Ş
        0x1E => if upper { 'U' } else { 'u' },
        0x1F => if upper { 'İ' } else { 'i' },
        0x20 => if upper { 'E' } else { 'e' },
        0x21 => if upper { 'A' } else { 'a' },
        0x22 => if upper { 'Ü' } else { 'ü' },
        0x23 => if upper { 'T' } else { 't' },
        0x24 => if upper { 'K' } else { 'k' },
        0x25 => if upper { 'M' } else { 'm' },
        0x26 => if upper { 'L' } else { 'l' },
        0x27 => if upper { 'Y' } else { 'y' },
        0x28 => if upper { 'Ş' } else { 'ş' },
        0x29 => if shift { '*' } else { '+' },
        0x2B => if upper { 'X' } else { 'x' },
        // Bottom row: J Ö V C Ç Z S B . ,
        0x2C => if upper { 'J' } else { 'j' },
        0x2D => if upper { 'Ö' } else { 'ö' },
        0x2E => if upper { 'V' } else { 'v' },
        0x2F => if upper { 'C' } else { 'c' },
        0x30 => if upper { 'Ç' } else { 'ç' },
        0x31 => if upper { 'Z' } else { 'z' },
        0x32 => if upper { 'S' } else { 's' },
        0x33 => if upper { 'B' } else { 'b' },
        0x34 => if shift { ':' } else { '.' },
        0x35 => if shift { ';' } else { ',' },
        0x56 => if shift { '>' } else { '<' },
        0x39 => ' ',
        _ => return None,
    };
    Some(ch)
}
