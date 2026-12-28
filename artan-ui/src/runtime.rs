//! # Artan UI Platform Runtime Bridge (`artan-ui/src/runtime.rs`)
//!
//! Lock-free, IRQ-safe platform hook table registered once by the active execution
//! environment so every widget in `artan-ui::kit` works identically in Ring 0
//! (kernel compositor overlays) and Ring 3 (isolated `.artapp` processes) without
//! ever issuing raw syscalls or depending on kernel internals.

use alloc::string::String;
use core::sync::atomic::{AtomicPtr, Ordering};

/// Platform service callbacks provided by the host (Ring 0 Kernel or Ring 3 `libartan-ui`).
#[derive(Clone, Copy)]
pub struct UiRuntime {
    pub measure_text: fn(&str, i32) -> i32,
    pub clipboard_get: fn() -> String,
    pub clipboard_set: fn(&str),
    pub uptime_ms: fn() -> u64,
    pub shift_held: fn() -> bool,
    pub ctrl_held: fn() -> bool,
}

fn fallback_measure_text(text: &str, scale: i32) -> i32 {
    let s = scale.max(1);
    (text.chars().count() as i32) * 8 * s
}

fn fallback_clipboard_get() -> String {
    String::new()
}

fn fallback_clipboard_set(_text: &str) {}

fn fallback_uptime_ms() -> u64 {
    0
}

fn fallback_shift_held() -> bool {
    false
}

fn fallback_ctrl_held() -> bool {
    false
}

static FALLBACK_RUNTIME: UiRuntime = UiRuntime {
    measure_text: fallback_measure_text,
    clipboard_get: fallback_clipboard_get,
    clipboard_set: fallback_clipboard_set,
    uptime_ms: fallback_uptime_ms,
    shift_held: fallback_shift_held,
    ctrl_held: fallback_ctrl_held,
};

static ACTIVE_RUNTIME: AtomicPtr<UiRuntime> = AtomicPtr::new(core::ptr::null_mut());

/// Registers the host's static [`UiRuntime`] bridge (safe from Ring 0 or Ring 3).
pub fn register_runtime(rt: &'static UiRuntime) {
    ACTIVE_RUNTIME.store(rt as *const UiRuntime as *mut UiRuntime, Ordering::Release);
}

#[inline]
fn active() -> &'static UiRuntime {
    let ptr = ACTIVE_RUNTIME.load(Ordering::Acquire);
    if ptr.is_null() {
        &FALLBACK_RUNTIME
    } else {
        unsafe { &*ptr }
    }
}

/// Measures UTF-8 text width in pixels using the active host TrueType/bitmap font.
#[inline]
pub fn measure_text(text: &str, scale: i32) -> i32 {
    (active().measure_text)(text, scale.max(1))
}

/// Measures a single Unicode character's pixel advance at `scale = 1`.
#[inline]
pub fn measure_char(ch: char) -> i32 {
    let mut buf = [0u8; 4];
    measure_text(ch.encode_utf8(&mut buf), 1)
}

/// Reads UTF-8 text from the unified Artan OS system clipboard.
#[inline]
pub fn clipboard_get() -> String {
    (active().clipboard_get)()
}

/// Writes UTF-8 text into the unified Artan OS system clipboard.
#[inline]
pub fn clipboard_set(text: &str) {
    (active().clipboard_set)(text)
}

/// Returns monotonic host uptime in milliseconds (for multi-click detection & caret blink).
#[inline]
pub fn uptime_ms() -> u64 {
    (active().uptime_ms)()
}

/// Returns `true` if either Shift key is currently held on the host keyboard.
#[inline]
pub fn shift_held() -> bool {
    (active().shift_held)()
}

/// Returns `true` if either Ctrl key is currently held on the host keyboard.
#[inline]
pub fn ctrl_held() -> bool {
    (active().ctrl_held)()
}

/// Returns `true` if `ch` is a printable UI character (excluding ASCII controls and PUA shortcuts).
#[inline]
pub const fn is_printable_ui_char(ch: char) -> bool {
    let code = ch as u32;
    !ch.is_control() && !(code >= 0xE000 && code <= 0xF8FF)
}
