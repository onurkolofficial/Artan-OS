//! # Artan OS Developer SDK (`sdk/libartan`)
//!
//! Pure `#![no_std]` + `alloc` foundation for standalone Ring 3 Artan OS
//! applications (`*.elf` / `*.artapp`).
//!
//! Provides:
//! - Complete Artan OS syscall wrappers (Console, VFS, Time, Crash Report,
//!   Dynamic Heap `SYS_BRK`, Shared Memory `SYS_SHM_*`, Window Server IPC
//!   `SYS_WIN_*`, Theme & System Telemetry).
//! - Dynamic coalescing Ring 3 heap allocator (`#[global_allocator]`).
//! - Persistent [`settings::AppSettings`] configuration store.
//! - [`entry_point!`] macro wiring `_start`, `#[global_allocator]`, and
//!   automatic `SYS_REPORT_CRASH` panic reporting.

#![no_std]

extern crate alloc;

pub mod alloc_heap;
pub mod locale;
pub mod logger;
pub mod settings;

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

pub use artan_shared::syscall::{
    SYSCALL_ERR, SYS_BRK, SYS_CLIPBOARD_GET, SYS_CLIPBOARD_SET, SYS_DND_BEGIN, SYS_DND_TAKE_DROP,
    SYS_EXEC_SHELL, SYS_EXIT, SYS_GETPID, SYS_GET_DATETIME, SYS_GET_EXEC_PATH, SYS_GET_GLYPH,
    SYS_GET_LOCALE, SYS_GET_SYSINFO, SYS_GET_THEME, SYS_INSTALL_APP, SYS_KILL_TASK, SYS_LIST_DIR,
    SYS_LIST_LOCALES, SYS_LIST_TASKS, SYS_MKDIR, SYS_POLL_CONSOLE, SYS_QUERY_HW, SYS_READ_FILE,
    SYS_REMOVE, SYS_REPORT_CRASH, SYS_SHM_CREATE, SYS_SHM_MAP, SYS_SHM_UNMAP, SYS_SLEEP_MS,
    SYS_SPAWN_APP, SYS_SYNC, SYS_SYS_CONFIG, SYS_TRANSLATE, SYS_UPTIME_MS, SYS_WIN_CLOSE,
    SYS_WIN_CREATE, SYS_WIN_POLL_EVENT, SYS_WIN_PRESENT, SYS_WIN_SET_TITLE, SYS_WRITE,
    SYS_WRITE_FILE, SYS_YIELD,
};
pub use artan_shared::{
    clipboard_mime, win_event, RtcDateTime, SharedGlyphMetrics, SharedThemeInfo,
    SystemInfoSnapshot, WinCreateDesc, WinEvent,
};

/// Invokes a 0-argument Artan OS system call (`rax = num`).
#[inline]
pub fn syscall0(num: u64) -> u64 {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") num => ret,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags)
        );
    }
    ret
}

/// Invokes a 1-argument Artan OS system call (`rax = num, rdi = a0`).
#[inline]
pub fn syscall1(num: u64, a0: u64) -> u64 {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") num => ret,
            in("rdi") a0,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags)
        );
    }
    ret
}

/// Invokes a 2-argument Artan OS system call (`rax = num, rdi = a0, rsi = a1`).
#[inline]
pub fn syscall2(num: u64, a0: u64, a1: u64) -> u64 {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") num => ret,
            in("rdi") a0,
            in("rsi") a1,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags)
        );
    }
    ret
}

/// Invokes a 3-argument Artan OS system call (`rdi = a0, rsi = a1, rdx = a2`).
#[inline]
pub fn syscall3(num: u64, a0: u64, a1: u64, a2: u64) -> u64 {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") num => ret,
            in("rdi") a0,
            in("rsi") a1,
            in("rdx") a2,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags)
        );
    }
    ret
}

/// Invokes a 4-argument Artan OS system call (`rdi = a0, rsi = a1, rdx = a2, r10 = a3`).
#[inline]
pub fn syscall4(num: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> u64 {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") num => ret,
            in("rdi") a0,
            in("rsi") a1,
            in("rdx") a2,
            in("r10") a3,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack, preserves_flags)
        );
    }
    ret
}

// ============================================================================
// Console, Process & Crash Reporting
// ============================================================================

/// Writes UTF-8 string `s` to the Artan OS console via `SYS_WRITE`.
pub fn write_str(s: &str) {
    let bytes = s.as_bytes();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let chunk = (bytes.len() - offset).min(256);
        let _ = syscall2(
            SYS_WRITE,
            unsafe { bytes.as_ptr().add(offset) } as u64,
            chunk as u64,
        );
        offset += chunk;
    }
}

#[inline]
pub fn yield_now() {
    let _ = syscall0(SYS_YIELD);
}

#[inline]
pub fn sleep_ms(ms: u64) {
    let _ = syscall1(SYS_SLEEP_MS, ms);
}

#[inline]
pub fn getpid() -> u64 {
    syscall0(SYS_GETPID)
}

#[inline]
pub fn uptime_ms() -> u64 {
    syscall0(SYS_UPTIME_MS)
}

/// Reports a panic or fatal crash summary to the Artan OS Crash Service (`SYS_REPORT_CRASH`).
pub fn report_crash(msg: &str) {
    let bytes = msg.as_bytes();
    let len = bytes.len().min(512);
    let _ = syscall2(SYS_REPORT_CRASH, bytes.as_ptr() as u64, len as u64);
}

/// Terminates the calling Ring 3 process with `exit_code`.
pub fn exit(exit_code: i32) -> ! {
    let _ = syscall1(SYS_EXIT, exit_code as i64 as u64);
    loop {
        core::hint::spin_loop();
    }
}

// ============================================================================
// Memory & Shared Memory (`SYS_BRK`, `SYS_SHM_*`)
// ============================================================================

/// Adjusts or queries the process heap break via `SYS_BRK`.
pub fn brk(new_brk: u64) -> Option<u64> {
    let r = syscall1(SYS_BRK, new_brk);
    if r == SYSCALL_ERR { None } else { Some(r) }
}

/// Allocates a shared-memory region of `size_bytes` via `SYS_SHM_CREATE`.
pub fn shm_create(size_bytes: usize) -> Option<u64> {
    let r = syscall1(SYS_SHM_CREATE, size_bytes as u64);
    if r == SYSCALL_ERR { None } else { Some(r) }
}

/// Maps `shm_id` into the calling process's virtual address space via `SYS_SHM_MAP`.
pub fn shm_map(shm_id: u64) -> Option<*mut u8> {
    let r = syscall1(SYS_SHM_MAP, shm_id);
    if r == SYSCALL_ERR || r == 0 {
        None
    } else {
        Some(r as *mut u8)
    }
}

/// Unmaps and releases the caller's handle on `shm_id` via `SYS_SHM_UNMAP`.
pub fn shm_unmap(shm_id: u64) -> bool {
    syscall1(SYS_SHM_UNMAP, shm_id) == 0
}

// ============================================================================
// Window Server IPC (`SYS_WIN_*`, `SYS_GET_THEME`, `SYS_GET_SYSINFO`)
// ============================================================================

/// Creates a managed Artan UI Desktop window backed by `shm_id` via `SYS_WIN_CREATE`.
pub fn win_create(
    title: &str,
    app_id: &str,
    width: u32,
    height: u32,
    min_width: u32,
    min_height: u32,
    shm_id: u64,
) -> Option<u64> {
    let desc = WinCreateDesc {
        title_ptr: title.as_ptr() as u64,
        title_len: title.len() as u64,
        app_id_ptr: app_id.as_ptr() as u64,
        app_id_len: app_id.len() as u64,
        width,
        height,
        min_width,
        min_height,
        shm_id,
        flags: 0,
        _pad: 0,
    };
    let r = syscall1(SYS_WIN_CREATE, (&desc as *const WinCreateDesc) as u64);
    if r == SYSCALL_ERR || r == 0 { None } else { Some(r) }
}

/// Presents updated SHM pixels for `win_handle` via `SYS_WIN_PRESENT`.
pub fn win_present(win_handle: u64, shm_id: u64, width: u32, height: u32) -> bool {
    syscall4(
        SYS_WIN_PRESENT,
        win_handle,
        shm_id,
        width as u64,
        height as u64,
    ) == 0
}

/// Polls the next queued [`WinEvent`] for `win_handle` via `SYS_WIN_POLL_EVENT`.
/// Returns `Ok(Some(ev))`, `Ok(None)` when empty, or `Err(())` if closed/invalid.
pub fn win_poll_event(win_handle: u64) -> Result<Option<WinEvent>, ()> {
    let mut ev = WinEvent::default();
    let r = syscall2(SYS_WIN_POLL_EVENT, win_handle, (&mut ev as *mut WinEvent) as u64);
    match r {
        1 => Ok(Some(ev)),
        0 => Ok(None),
        _ => Err(()),
    }
}

/// Updates the title bar caption of `win_handle` via `SYS_WIN_SET_TITLE`.
pub fn win_set_title(win_handle: u64, title: &str) -> bool {
    syscall3(
        SYS_WIN_SET_TITLE,
        win_handle,
        title.as_ptr() as u64,
        title.len() as u64,
    ) == 0
}

/// Closes `win_handle` cleanly via `SYS_WIN_CLOSE`.
pub fn win_close(win_handle: u64) -> bool {
    syscall1(SYS_WIN_CLOSE, win_handle) == 0
}

/// Reads the live Artan UI Light/Dark palette via `SYS_GET_THEME`.
pub fn get_theme() -> Option<SharedThemeInfo> {
    let mut info = SharedThemeInfo {
        is_light: 0,
        bg: 0x0B1020,
        surface: 0x161B2A,
        surface_alt: 0x222A3E,
        border: 0x424E68,
        border_focus: 0x38BDF8,
        accent: 0x38BDF8,
        accent_hover: 0x7DD3FC,
        text_primary: 0xF1F5FC,
        text_muted: 0x94A3B8,
        ok_green: 0x34D399,
        warn_amber: 0xFBBF24,
        danger_red: 0xEF4444,
    };
    if syscall1(SYS_GET_THEME, (&mut info as *mut SharedThemeInfo) as u64) == 0 {
        Some(info)
    } else {
        None
    }
}

/// Reads live system telemetry via `SYS_GET_SYSINFO`.
pub fn get_sysinfo() -> Option<SystemInfoSnapshot> {
    let mut snap = SystemInfoSnapshot::default();
    if syscall1(SYS_GET_SYSINFO, (&mut snap as *mut SystemInfoSnapshot) as u64) == 0 {
        Some(snap)
    } else {
        None
    }
}

/// Lists active scheduler tasks (`PID|RING|TICKS|STATE|NAME\n`) via `SYS_LIST_TASKS`.
pub fn list_tasks() -> alloc::string::String {
    let mut buf = vec![0u8; 8192];
    let n = syscall2(SYS_LIST_TASKS, buf.as_mut_ptr() as u64, buf.len() as u64);
    if n == SYSCALL_ERR {
        return alloc::string::String::new();
    }
    buf.truncate(n as usize);
    alloc::string::String::from_utf8(buf).unwrap_or_default()
}

/// Terminates a Ring 3 process by `pid` via `SYS_KILL_TASK`.
pub fn kill_task(pid: u64) -> bool {
    syscall1(SYS_KILL_TASK, pid) == 0
}

/// Queries hardware inventory text by category (`0=CPU/Power`, `1=Net/BT/Audio`, `2=Display/GPU`, `3=Storage/USB/PCI`).
pub fn query_hw(category: u64) -> alloc::string::String {
    let mut buf = vec![0u8; 8192];
    let n = syscall3(SYS_QUERY_HW, category, buf.as_mut_ptr() as u64, buf.len() as u64);
    if n == SYSCALL_ERR {
        return alloc::string::String::new();
    }
    buf.truncate(n as usize);
    alloc::string::String::from_utf8(buf).unwrap_or_default()
}

/// Launches a Ring 3 `.artapp` or `.elf` binary from `path` with optional `args` via `SYS_SPAWN_APP`.
pub fn spawn_app(path: &str, args: &str) -> Option<u64> {
    let r = syscall4(
        SYS_SPAWN_APP,
        path.as_ptr() as u64,
        path.len() as u64,
        args.as_ptr() as u64,
        args.len() as u64,
    );
    if r == SYSCALL_ERR { None } else { Some(r) }
}

/// Queries the active system/desktop configuration key=value text via `SYS_SYS_CONFIG`.
pub fn sys_config() -> alloc::string::String {
    let mut buf = vec![0u8; 2048];
    let n = syscall2(SYS_SYS_CONFIG, buf.as_mut_ptr() as u64, buf.len() as u64);
    if n == SYSCALL_ERR {
        return alloc::string::String::new();
    }
    buf.truncate(n as usize);
    alloc::string::String::from_utf8(buf).unwrap_or_default()
}

/// Executes a shell command via `SYS_EXEC_SHELL` and returns the captured output.
pub fn exec_shell(cmd: &str) -> alloc::string::String {
    let mut buf = vec![0u8; 16 * 1024];
    let n = syscall4(
        SYS_EXEC_SHELL,
        cmd.as_ptr() as u64,
        cmd.len() as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    );
    if n == SYSCALL_ERR {
        return alloc::string::String::new();
    }
    buf.truncate(n as usize);
    alloc::string::String::from_utf8(buf).unwrap_or_default()
}

/// Drains asynchronous Ring 3 console output via `SYS_POLL_CONSOLE`.
pub fn poll_console() -> alloc::string::String {
    let mut buf = vec![0u8; 4096];
    let n = syscall2(SYS_POLL_CONSOLE, buf.as_mut_ptr() as u64, buf.len() as u64);
    if n == SYSCALL_ERR || n == 0 {
        return alloc::string::String::new();
    }
    buf.truncate(n as usize);
    alloc::string::String::from_utf8(buf).unwrap_or_default()
}

/// Rasterizes a single glyph from Artan OS's active system font (TrueType `.ttf` or bitmap) via `SYS_GET_GLYPH`.
///
/// `alpha_buf` must be at least 4096 bytes.
pub fn get_glyph(ch: char, px_height: i32, alpha_buf: &mut [u8; 4096]) -> Option<SharedGlyphMetrics> {
    let mut metrics = SharedGlyphMetrics::default();
    let r = syscall4(
        SYS_GET_GLYPH,
        ch as u32 as u64,
        px_height as u64,
        (&mut metrics as *mut SharedGlyphMetrics) as u64,
        alpha_buf.as_mut_ptr() as u64,
    );
    if r == 0 {
        Some(metrics)
    } else {
        None
    }
}

/// Installs a `.artapp` or setup installer `.artapp` package into `/Artan/Apps/` via `SYS_INSTALL_APP`.
pub fn install_app(pkg_path: &str, create_shortcut: bool) -> bool {
    let flags = if create_shortcut { 1u64 } else { 0u64 };
    syscall3(
        SYS_INSTALL_APP,
        pkg_path.as_ptr() as u64,
        pkg_path.len() as u64,
        flags,
    ) == 0
}

/// Returns the active Artan OS system locale code (e.g. `"en-US"` or `"tr-TR"`) via `SYS_GET_LOCALE`.
pub fn get_locale() -> alloc::string::String {
    let mut buf = [0u8; 64];
    let n = syscall2(SYS_GET_LOCALE, buf.as_mut_ptr() as u64, buf.len() as u64);
    if n == SYSCALL_ERR || n == 0 {
        return alloc::string::String::from("en-US");
    }
    let len = (n as usize).min(buf.len());
    alloc::string::String::from(core::str::from_utf8(&buf[..len]).unwrap_or("en-US"))
}

/// Looks up a dotted `.artloc` translation key in Artan OS's system catalog via `SYS_TRANSLATE`.
/// Returns `None` if the key does not exist in the active or fallback system `.artloc` files.
pub fn translate_system(key: &str) -> Option<alloc::string::String> {
    if key.is_empty() {
        return None;
    }
    let mut buf = vec![0u8; 1024];
    let n = syscall4(
        SYS_TRANSLATE,
        key.as_ptr() as u64,
        key.len() as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    );
    if n == SYSCALL_ERR {
        return None;
    }
    buf.truncate((n as usize).min(buf.len()));
    alloc::string::String::from_utf8(buf).ok()
}

/// Lists all discovered `/System/Languages/*.artloc` packs as `code|name|english_name\n` via `SYS_LIST_LOCALES`.
pub fn list_locales_raw() -> alloc::string::String {
    let mut buf = vec![0u8; 2048];
    let n = syscall2(SYS_LIST_LOCALES, buf.as_mut_ptr() as u64, buf.len() as u64);
    if n == SYSCALL_ERR || n == 0 {
        return alloc::string::String::new();
    }
    buf.truncate((n as usize).min(buf.len()));
    alloc::string::String::from_utf8(buf).unwrap_or_default()
}

/// Returns the VFS executable / `.artapp` package path of the calling Ring 3 process via `SYS_GET_EXEC_PATH`.
pub fn exec_path() -> alloc::string::String {
    let mut buf = [0u8; 256];
    let n = syscall2(SYS_GET_EXEC_PATH, buf.as_mut_ptr() as u64, buf.len() as u64);
    if n == SYSCALL_ERR || n == 0 {
        return alloc::string::String::new();
    }
    let len = (n as usize).min(buf.len());
    alloc::string::String::from(core::str::from_utf8(&buf[..len]).unwrap_or(""))
}

// ============================================================================
// Filesystem & RTC Time
// ============================================================================

pub fn read_file(path: &str, out_buf: &mut [u8]) -> Option<usize> {
    let res = syscall4(
        SYS_READ_FILE,
        path.as_ptr() as u64,
        path.len() as u64,
        out_buf.as_mut_ptr() as u64,
        out_buf.len() as u64,
    );
    if res == SYSCALL_ERR { None } else { Some(res as usize) }
}

/// Convenience helper reading up to `512 KiB` from `path` into a heap-allocated `Vec<u8>`.
pub fn read_file_vec(path: &str) -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 512 * 1024];
    let n = read_file(path, &mut buf)?;
    buf.truncate(n);
    Some(buf)
}

pub fn write_file(path: &str, data: &[u8]) -> Option<usize> {
    let res = syscall4(
        SYS_WRITE_FILE,
        path.as_ptr() as u64,
        path.len() as u64,
        data.as_ptr() as u64,
        data.len() as u64,
    );
    if res == SYSCALL_ERR { None } else { Some(res as usize) }
}

pub fn list_dir(path: &str, out_buf: &mut [u8]) -> Option<usize> {
    let res = syscall4(
        SYS_LIST_DIR,
        path.as_ptr() as u64,
        path.len() as u64,
        out_buf.as_mut_ptr() as u64,
        out_buf.len() as u64,
    );
    if res == SYSCALL_ERR { None } else { Some(res as usize) }
}

pub fn create_dir(path: &str) -> bool {
    syscall2(SYS_MKDIR, path.as_ptr() as u64, path.len() as u64) == 0
}

pub fn remove(path: &str) -> bool {
    syscall2(SYS_REMOVE, path.as_ptr() as u64, path.len() as u64) == 0
}

pub fn sync() -> bool {
    syscall0(SYS_SYNC) == 0
}

pub fn datetime() -> Option<RtcDateTime> {
    let mut dt = RtcDateTime {
        year: 2026,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
        weekday: 4,
        tz_offset_mins: 0,
        _pad: 0,
    };
    if syscall1(SYS_GET_DATETIME, (&mut dt as *mut RtcDateTime) as u64) == 0 {
        Some(dt)
    } else {
        None
    }
}

// ============================================================================
// Phase 17A: System Clipboard & Cross-App Drag-and-Drop IPC
// ============================================================================

/// Writes UTF-8 text into the Artan OS system clipboard (`SYS_CLIPBOARD_SET`).
pub fn clipboard_set(text: &str) -> bool {
    clipboard_set_with_mime(text, clipboard_mime::TEXT_UTF8)
}

/// Writes `data` with explicit `mime` (`clipboard_mime::TEXT_UTF8` or `FILE_PATHS`) to the system clipboard.
pub fn clipboard_set_with_mime(data: &str, mime: u32) -> bool {
    let bytes = data.as_bytes();
    syscall3(
        SYS_CLIPBOARD_SET,
        bytes.as_ptr() as u64,
        bytes.len() as u64,
        mime as u64,
    ) == 0
}

/// Reads the current system clipboard contents as UTF-8 text (`SYS_CLIPBOARD_GET`).
pub fn clipboard_get() -> alloc::string::String {
    clipboard_get_with_mime().0
}

/// Reads `(payload, mime)` from the Artan OS system clipboard (`SYS_CLIPBOARD_GET`).
pub fn clipboard_get_with_mime() -> (alloc::string::String, u32) {
    let mut buf = vec![0u8; 16 * 1024];
    let mut mime: u32 = clipboard_mime::TEXT_UTF8;
    let n = syscall3(
        SYS_CLIPBOARD_GET,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
        (&mut mime as *mut u32) as u64,
    );
    if n == SYSCALL_ERR || n == 0 {
        return (alloc::string::String::new(), mime);
    }
    let len = (n as usize).min(buf.len());
    buf.truncate(len);
    (
        alloc::string::String::from_utf8(buf).unwrap_or_default(),
        mime,
    )
}

/// Starts a cross-app drag-and-drop operation originating from `win_handle` (`SYS_DND_BEGIN`).
pub fn dnd_begin(win_handle: u64, payload: &str, mime: u32) -> bool {
    let bytes = payload.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    syscall4(
        SYS_DND_BEGIN,
        win_handle,
        bytes.as_ptr() as u64,
        bytes.len() as u64,
        mime as u64,
    ) == 0
}

/// Consumes a dropped payload delivered to `win_handle` after `win_event::DND_DROP` (`SYS_DND_TAKE_DROP`).
pub fn dnd_take_drop(win_handle: u64) -> Option<(alloc::string::String, u32)> {
    let mut buf = vec![0u8; 16 * 1024];
    let mut mime: u32 = clipboard_mime::TEXT_UTF8;
    let n = syscall4(
        SYS_DND_TAKE_DROP,
        win_handle,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
        (&mut mime as *mut u32) as u64,
    );
    if n == SYSCALL_ERR || n == 0 {
        return None;
    }
    let len = (n as usize).min(buf.len());
    buf.truncate(len);
    Some((
        alloc::string::String::from_utf8(buf).unwrap_or_default(),
        mime,
    ))
}

// ============================================================================
// Formatting, Panic Buffer & Entry-Point Macro
// ============================================================================

pub struct ConsoleOut;

impl fmt::Write for ConsoleOut {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        write_str(s);
        Ok(())
    }
}

/// Zero-alloc fixed stack string buffer used by the Ring 3 `#[panic_handler]`.
pub struct StackMsgBuf {
    buf: [u8; 320],
    len: usize,
}

impl StackMsgBuf {
    pub const fn new() -> Self {
        Self {
            buf: [0u8; 320],
            len: 0,
        }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("panic")
    }
}

impl fmt::Write for StackMsgBuf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let bytes = s.as_bytes();
        let avail = self.buf.len().saturating_sub(self.len);
        let mut take = bytes.len().min(avail);
        while take > 0 && !s.is_char_boundary(take) {
            take -= 1;
        }
        self.buf[self.len..self.len + take].copy_from_slice(&bytes[..take]);
        self.len += take;
        Ok(())
    }
}

#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => {{
        use ::core::fmt::Write;
        let _ = write!($crate::ConsoleOut, $($arg)*);
    }};
}

#[macro_export]
macro_rules! println {
    () => {
        $crate::print!("\n");
    };
    ($($arg:tt)*) => {{
        use ::core::fmt::Write;
        let _ = write!($crate::ConsoleOut, $($arg)*);
        let _ = write!($crate::ConsoleOut, "\n");
    }};
}

/// Declares `_start`, the `SYS_BRK`-backed `#[global_allocator]`, and `SYS_REPORT_CRASH` panic handler.
#[macro_export]
macro_rules! entry_point {
    ($main_fn:path) => {
        #[global_allocator]
        static __ARTAN_USER_ALLOCATOR: $crate::alloc_heap::UserAllocator =
            $crate::alloc_heap::UserAllocator::new();

        #[link_section = ".text._start"]
        #[no_mangle]
        pub extern "sysv64" fn _start(arg_ptr: *const u8, arg_len: usize) -> ! {
            let args = if arg_ptr.is_null() || arg_len == 0 {
                ""
            } else {
                let raw = unsafe { ::core::slice::from_raw_parts(arg_ptr, arg_len) };
                ::core::str::from_utf8(raw).unwrap_or("")
            };
            let code: i32 = $main_fn(args);
            $crate::exit(code);
        }

        #[panic_handler]
        fn panic(info: &::core::panic::PanicInfo) -> ! {
            use ::core::fmt::Write;
            let mut buf = $crate::StackMsgBuf::new();
            if let Some(loc) = info.location() {
                let _ = write!(buf, "{}:{}: {}", loc.file(), loc.line(), info.message());
            } else {
                let _ = write!(buf, "{}", info.message());
            }
            $crate::report_crash(buf.as_str());
            $crate::println!("[App Panic] {}", buf.as_str());
            $crate::exit(-1);
        }
    };
}
