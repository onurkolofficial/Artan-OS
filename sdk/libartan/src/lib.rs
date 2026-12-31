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
pub mod ctx_menu;
pub mod locale;
pub mod logger;
pub mod net;
pub mod settings;

use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

pub use artan_shared::syscall::{
    SYSCALL_ERR, SYSCALL_ERR_PROTECTED, SYS_AUDIO_OP, SYS_BRK, SYS_CAMERA_OP, SYS_CAPTURE_CTL,
    SYS_CLIPBOARD_GET, SYS_CLIPBOARD_SET,
    SYS_DND_BEGIN, SYS_DND_TAKE_DROP, SYS_DIALOG, SYS_EXEC_SHELL, SYS_EXIT, SYS_FS_OP, SYS_GETPID,
    SYS_GET_DATETIME, SYS_GET_EXEC_PATH, SYS_GET_GLYPH, SYS_GET_LOCALE, SYS_GET_SYSINFO,
    SYS_GET_THEME, SYS_INPUT_POLL, SYS_INSTALL_APP, SYS_KILL_TASK, SYS_LIST_DIR, SYS_LIST_LOCALES,
    SYS_LIST_TASKS, SYS_LOCATION_OP, SYS_MKDIR, SYS_NOTIFY, SYS_POLL_CONSOLE, SYS_QUERY_HW,
    SYS_READ_FILE,
    SYS_REMOVE, SYS_REPORT_CRASH, SYS_SHELL_OP, SYS_SHM_CREATE, SYS_SHM_MAP, SYS_SHM_UNMAP,
    SYS_SLEEP_MS, SYS_SPAWN_APP, SYS_SYNC, SYS_SYS_CONFIG, SYS_TRANSLATE, SYS_UPTIME_MS,
    SYS_VIDEO_OP, SYS_WIN_CLOSE, SYS_WIN_CREATE, SYS_WIN_CTL, SYS_WIN_POLL_EVENT, SYS_WIN_PRESENT,
    SYS_WIN_PRESENT_RECT, SYS_WIN_SET_TITLE, SYS_DRV_OP, SYS_IMAGE_OP, SYS_NET_OP, SYS_WRITE,
    SYS_WRITE_FILE, SYS_YIELD,
};
pub use artan_shared::{
    artcut, artdrv, audio_op, camera_op, capture_cmd, capture_img_fmt, capture_vid_fmt,
    clipboard_mime, cursor_kind, dialog_kind, dialog_op, drv_op, fop_ctl, fop_kind, fop_state,
    fs_op, image_op, loc_op, net_op, notify_tone, shell_action, shell_cmd, shell_op,
    shell_region_flags, shell_region_style, video_op, win_ctl, win_event, win_flags, AudioOpDesc,
    CameraOpDesc, CaptureActionDesc, CaptureConfigDesc, CaptureStatusDesc, DrvOpDesc,
    DrvPciDevice, FsOpDesc, ImageOpDesc, LocationFix, NetOpDesc, NotifyDesc, RawInputState,
    RtcDateTime, SharedGlyphMetrics, SharedThemeInfo, ShellOpDesc, ShellRegion, SysDialogDesc,
    SystemInfoSnapshot, VideoOpDesc, WinCreateDesc, WinEvent, ARTAN_KERNEL_VERSION,
    ARTAN_OS_VERSION,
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

/// Invokes a 6-argument Artan OS system call (`rdi = a0, rsi = a1, rdx = a2, r10 = a3, r8 = a4, r9 = a5`).
#[inline]
pub fn syscall6(num: u64, a0: u64, a1: u64, a2: u64, a3: u64, a4: u64, a5: u64) -> u64 {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") num => ret,
            in("rdi") a0,
            in("rsi") a1,
            in("rdx") a2,
            in("r10") a3,
            in("r8") a4,
            in("r9") a5,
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
    win_create_with_flags(title, app_id, width, height, min_width, min_height, shm_id, 0)
}

/// Creates a managed Ring 3 Artan UI window with explicit [`win_flags`] (`BORDERLESS`, `TOP_CENTER`, `ALWAYS_ON_TOP`, etc.).
#[allow(clippy::too_many_arguments)]
pub fn win_create_with_flags(
    title: &str,
    app_id: &str,
    width: u32,
    height: u32,
    min_width: u32,
    min_height: u32,
    shm_id: u64,
    flags: u32,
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
        flags,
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

/// Presents only a dirty sub-rectangle `(x, y, w, h)` of SHM pixels via `SYS_WIN_PRESENT_RECT`.
#[allow(clippy::too_many_arguments)]
pub fn win_present_rect(
    win_handle: u64,
    shm_id: u64,
    width: u32,
    height: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
) -> bool {
    let xy = ((x as u64) << 32) | (y as u64);
    let wh = ((w as u64) << 32) | (h as u64);
    syscall6(
        SYS_WIN_PRESENT_RECT,
        win_handle,
        shm_id,
        width as u64,
        height as u64,
        xy,
        wh,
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
        launcher_blur: 8,
        launcher_alpha: 214,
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

/// Result of [`kill_task_checked`] distinguishing protected `.artdrv` system services from regular errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KillOutcome {
    Killed,
    ProtectedService,
    Failed,
}

/// Terminates a Ring 3 process by `pid` via `SYS_KILL_TASK`, reporting system service protection clearly.
pub fn kill_task_checked(pid: u64) -> KillOutcome {
    match syscall1(SYS_KILL_TASK, pid) {
        0 => KillOutcome::Killed,
        x if x == SYSCALL_ERR_PROTECTED => KillOutcome::ProtectedService,
        _ => KillOutcome::Failed,
    }
}

/// Terminates a Ring 3 process by `pid` via `SYS_KILL_TASK`.
pub fn kill_task(pid: u64) -> bool {
    kill_task_checked(pid) == KillOutcome::Killed
}

/// Structured driver service record returned by [`list_services`].
#[derive(Debug, Clone)]
pub struct ServiceRecord {
    pub id: alloc::string::String,
    pub name: alloc::string::String,
    pub is_system: bool,
    pub class_name: alloc::string::String,
    pub state: alloc::string::String,
    pub pid: u64,
    pub signature: alloc::string::String,
    pub bus_addr: alloc::string::String,
    pub status: alloc::string::String,
}

/// Lists all discovered `.artdrv` System & 3rd-Party driver services via `SYS_DRV_OP (LIST_SERVICES)`.
pub fn list_services() -> Vec<ServiceRecord> {
    let mut buf = vec![0u8; 16 * 1024];
    let mut desc = DrvOpDesc {
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: buf.len() as u64,
        ..DrvOpDesc::default()
    };
    if syscall2(SYS_DRV_OP, drv_op::LIST_SERVICES, (&mut desc as *mut DrvOpDesc) as u64) == SYSCALL_ERR {
        return Vec::new();
    }
    let n = (desc.out_len as usize).min(buf.len());
    let text = core::str::from_utf8(&buf[..n]).unwrap_or("");
    let mut out = Vec::new();
    for line in text.lines() {
        let mut it = line.split('|');
        if let (
            Some(id),
            Some(name),
            Some(tier),
            Some(cls),
            Some(state),
            Some(pid_s),
            Some(sig),
            Some(bus),
            Some(status),
        ) = (
            it.next(),
            it.next(),
            it.next(),
            it.next(),
            it.next(),
            it.next(),
            it.next(),
            it.next(),
            it.next(),
        ) {
            out.push(ServiceRecord {
                id: alloc::string::String::from(id),
                name: alloc::string::String::from(name),
                is_system: tier == "SYS",
                class_name: alloc::string::String::from(cls),
                state: alloc::string::String::from(state),
                pid: pid_s.parse::<u64>().unwrap_or(0),
                signature: alloc::string::String::from(sig),
                bus_addr: alloc::string::String::from(bus),
                status: alloc::string::String::from(status),
            });
        }
    }
    out
}

/// Starts a stopped `.artdrv` driver service by ID (`hardware.control` capability required).
pub fn start_service(service_id: &str) -> Option<u64> {
    let mut desc = DrvOpDesc {
        in_ptr: service_id.as_ptr() as u64,
        in_len: service_id.len() as u64,
        ..DrvOpDesc::default()
    };
    if syscall2(SYS_DRV_OP, drv_op::LOAD_DRIVER, (&mut desc as *mut DrvOpDesc) as u64) == 0 {
        Some(desc.out_len)
    } else {
        None
    }
}

/// Gracefully stops a running `.artdrv` driver service by ID or PID (`hardware.control` required).
pub fn stop_service(service_id: &str) -> bool {
    let mut desc = DrvOpDesc {
        in_ptr: service_id.as_ptr() as u64,
        in_len: service_id.len() as u64,
        ..DrvOpDesc::default()
    };
    syscall2(SYS_DRV_OP, drv_op::UNLOAD_DRIVER, (&mut desc as *mut DrvOpDesc) as u64) == 0
}

/// Restarts a `.artdrv` driver service by ID or PID (`hardware.control` required).
pub fn restart_service(service_id: &str) -> Option<u64> {
    let mut desc = DrvOpDesc {
        in_ptr: service_id.as_ptr() as u64,
        in_len: service_id.len() as u64,
        ..DrvOpDesc::default()
    };
    if syscall2(SYS_DRV_OP, drv_op::RESTART_DRIVER, (&mut desc as *mut DrvOpDesc) as u64) == 0 {
        Some(desc.out_len)
    } else {
        None
    }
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
    let mut buf = vec![0u8; 4096];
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

/// Convenience helper reading up to `limit` bytes from `path` into a heap-allocated `Vec<u8>`.
pub fn read_file_vec_limit(path: &str, limit: usize) -> Option<Vec<u8>> {
    let cap = limit.clamp(4096, 32 * 1024 * 1024);
    let mut buf = vec![0u8; cap];
    let n = read_file(path, &mut buf)?;
    buf.truncate(n);
    Some(buf)
}

/// Convenience helper reading up to `2 MiB` from `path` into a heap-allocated `Vec<u8>`.
pub fn read_file_vec(path: &str) -> Option<Vec<u8>> {
    read_file_vec_limit(path, 2 * 1024 * 1024)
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

/// Structured directory entry returned by [`list_dir_entries`].
#[derive(Debug, Clone)]
pub struct VfsEntry {
    pub name: alloc::string::String,
    pub is_dir: bool,
    pub size_label: alloc::string::String,
}

/// Lists and parses all directories and files in VFS directory `path` cleanly.
pub fn list_dir_entries(path: &str) -> Vec<VfsEntry> {
    let mut buf = vec![0u8; 32 * 1024];
    let mut out = Vec::new();
    let Some(n) = list_dir(path, &mut buf) else {
        return out;
    };
    let Ok(text) = core::str::from_utf8(&buf[..n]) else {
        return out;
    };
    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("[DIR]") {
            let name = rest.trim().trim_end_matches('/');
            if !name.is_empty() {
                out.push(VfsEntry {
                    name: alloc::string::String::from(name),
                    is_dir: true,
                    size_label: alloc::string::String::from("DIR"),
                });
            }
        } else if let Some(rest) = t.strip_prefix("[FILE]").or_else(|| t.strip_prefix("[LINK]")) {
            let r = rest.trim();
            if let Some(idx) = r.rfind('(') {
                let name = r[..idx].trim();
                let sz = r[idx..].trim_matches(|c| c == '(' || c == ')').trim();
                if !name.is_empty() {
                    out.push(VfsEntry {
                        name: alloc::string::String::from(name),
                        is_dir: false,
                        size_label: alloc::string::String::from(sz),
                    });
                }
            } else if !r.is_empty() {
                out.push(VfsEntry {
                    name: alloc::string::String::from(r),
                    is_dir: false,
                    size_label: alloc::string::String::new(),
                });
            }
        }
    }
    out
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

/// Fast O(1) VFS metadata snapshot returned by [`stat_path`].
#[derive(Debug, Clone, Copy)]
pub struct VfsStat {
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub mode: u32,
    /// Optional local modified timestamp `(year, month, day, hour, minute)`.
    pub mtime: Option<(u16, u8, u8, u8, u8)>,
}

/// Queries VFS metadata for `path` without reading file bytes (`SYS_FS_OP::STAT`).
pub fn stat_path(path: &str) -> Option<VfsStat> {
    if path.is_empty() {
        return None;
    }
    let mut desc = FsOpDesc {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        ..FsOpDesc::default()
    };
    if syscall2(SYS_FS_OP, fs_op::STAT, (&mut desc as *mut FsOpDesc) as u64) == 0 {
        let mtime = if desc.offset != 0 {
            let yr = ((desc.offset >> 32) & 0xFFFF) as u16;
            let mo = ((desc.offset >> 24) & 0xFF) as u8;
            let da = ((desc.offset >> 16) & 0xFF) as u8;
            let hr = ((desc.offset >> 8) & 0xFF) as u8;
            let mi = (desc.offset & 0xFF) as u8;
            if yr >= 1970 && (1..=12).contains(&mo) && (1..=31).contains(&da) {
                Some((yr, mo, da, hr, mi))
            } else {
                None
            }
        } else {
            None
        };
        Some(VfsStat {
            is_dir: desc.node_kind == 2,
            is_symlink: desc.node_kind == 3,
            size: desc.total_size,
            mode: desc.mode,
            mtime,
        })
    } else {
        None
    }
}

/// Returns `true` if `path` exists in VFS (file, directory, or symlink) without reading file data.
#[inline]
pub fn path_exists(path: &str) -> bool {
    stat_path(path).is_some()
}

/// Renames or moves a file/directory (`SYS_FS_OP::RENAME`, O(1) atomic WAL move on AFS).
pub fn rename_path(old_path: &str, new_path: &str) -> bool {
    if old_path.is_empty() || new_path.is_empty() {
        return false;
    }
    let mut desc = FsOpDesc {
        path_ptr: old_path.as_ptr() as u64,
        path_len: old_path.len() as u64,
        path2_ptr: new_path.as_ptr() as u64,
        path2_len: new_path.len() as u64,
        ..FsOpDesc::default()
    };
    syscall2(SYS_FS_OP, fs_op::RENAME, (&mut desc as *mut FsOpDesc) as u64) == 0
}

/// Reads a byte range from `path` starting at `offset` (`SYS_FS_OP::READ_RANGE`).
/// Returns `Some((bytes_read, total_file_size))`.
pub fn read_file_range(path: &str, offset: usize, out: &mut [u8]) -> Option<(usize, usize)> {
    let mut desc = FsOpDesc {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        buf_ptr: out.as_mut_ptr() as u64,
        buf_len: out.len() as u64,
        offset: offset as u64,
        ..FsOpDesc::default()
    };
    let r = syscall2(SYS_FS_OP, fs_op::READ_RANGE, (&mut desc as *mut FsOpDesc) as u64);
    if r == SYSCALL_ERR {
        None
    } else {
        Some((desc.buf_len as usize, desc.total_size as usize))
    }
}

/// Streams a byte chunk into `path` (`SYS_FS_OP::WRITE_CHUNK`).
pub fn write_file_chunk(
    path: &str,
    offset: usize,
    chunk: &[u8],
    total_size: usize,
    truncate_first: bool,
) -> bool {
    let mut desc = FsOpDesc {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        buf_ptr: chunk.as_ptr() as u64,
        buf_len: chunk.len() as u64,
        offset: offset as u64,
        total_size: total_size as u64,
        flags: if truncate_first { 1 } else { 0 },
        ..FsOpDesc::default()
    };
    syscall2(SYS_FS_OP, fs_op::WRITE_CHUNK, (&mut desc as *mut FsOpDesc) as u64) != SYSCALL_ERR
}

/// Submits a non-blocking background file operation job (`fop_kind::COPY | MOVE | DELETE | TRASH`)
/// to the kernel chunked worker (`SYS_FS_OP::JOB_SUBMIT`). Returns `Some(job_id)` on success.
pub fn submit_file_op(kind: u32, sources: &[alloc::string::String], dest_dir: &str) -> Option<u64> {
    let mut joined = alloc::string::String::new();
    for s in sources {
        let t = s.trim();
        if t.is_empty() {
            continue;
        }
        if !joined.is_empty() {
            joined.push('\n');
        }
        joined.push_str(t);
    }
    if joined.is_empty() {
        return None;
    }
    let mut desc = FsOpDesc {
        path_ptr: if dest_dir.is_empty() { 0 } else { dest_dir.as_ptr() as u64 },
        path_len: dest_dir.len() as u64,
        buf_ptr: joined.as_ptr() as u64,
        buf_len: joined.len() as u64,
        flags: kind,
        ..FsOpDesc::default()
    };
    let r = syscall2(SYS_FS_OP, fs_op::JOB_SUBMIT, (&mut desc as *mut FsOpDesc) as u64);
    if r == SYSCALL_ERR || desc.offset == 0 {
        None
    } else {
        Some(desc.offset)
    }
}

/// Sends a control command (`fop_ctl::PAUSE | RESUME | CANCEL | DISMISS`) to a background file operation job.
pub fn control_file_op(job_id: u64, ctl: u32) -> bool {
    if job_id == 0 {
        return false;
    }
    let mut desc = FsOpDesc {
        offset: job_id,
        flags: ctl,
        ..FsOpDesc::default()
    };
    syscall2(SYS_FS_OP, fs_op::JOB_CTL, (&mut desc as *mut FsOpDesc) as u64) == 0
}

/// Queries live background file operations summary (`(active_or_paused_count, completed_generation)`).
pub fn file_op_status() -> Option<(u32, u64)> {
    let mut desc = FsOpDesc::default();
    if syscall2(SYS_FS_OP, fs_op::JOB_STATUS, (&mut desc as *mut FsOpDesc) as u64) == 0 {
        Some((desc.node_kind, desc.total_size))
    } else {
        None
    }
}

/// Registers an app-driven progress card (e.g., `fop_kind::ARCHIVE_CREATE` / `ARCHIVE_EXTRACT` / `CUSTOM`)
/// inside the system bottom-corner File Operations overlay (`SYS_FS_OP::JOB_BEGIN_EXT`).
pub fn begin_file_op_progress(
    kind: u32,
    current_name: &str,
    dest_label: &str,
    total_items: u32,
    total_bytes: u64,
) -> Option<u64> {
    let mut desc = FsOpDesc {
        path_ptr: if dest_label.is_empty() { 0 } else { dest_label.as_ptr() as u64 },
        path_len: dest_label.len() as u64,
        buf_ptr: if current_name.is_empty() { 0 } else { current_name.as_ptr() as u64 },
        buf_len: current_name.len() as u64,
        path2_len: ((total_items.max(1) as u64) << 32),
        total_size: total_bytes,
        flags: kind,
        node_kind: total_items.max(1),
        ..FsOpDesc::default()
    };
    let r = syscall2(
        SYS_FS_OP,
        fs_op::JOB_BEGIN_EXT,
        (&mut desc as *mut FsOpDesc) as u64,
    );
    if r == SYSCALL_ERR || desc.offset == 0 {
        None
    } else {
        Some(desc.offset)
    }
}

/// Updates an app-driven progress card (`SYS_FS_OP::JOB_UPDATE_EXT`).
/// Returns the authoritative live `fop_state::*` (allowing apps to honor Pause/Cancel clicks).
pub fn update_file_op_progress(
    job_id: u64,
    state: u32,
    current_name: &str,
    done_items: u32,
    total_items: u32,
    done_bytes: u64,
    total_bytes: u64,
) -> Option<u32> {
    if job_id == 0 {
        return None;
    }
    let mut desc = FsOpDesc {
        buf_ptr: if current_name.is_empty() { 0 } else { current_name.as_ptr() as u64 },
        buf_len: current_name.len() as u64,
        offset: job_id,
        path2_ptr: done_bytes,
        path2_len: ((total_items as u64) << 32) | (done_items as u64),
        total_size: total_bytes,
        flags: state,
        ..FsOpDesc::default()
    };
    if syscall2(
        SYS_FS_OP,
        fs_op::JOB_UPDATE_EXT,
        (&mut desc as *mut FsOpDesc) as u64,
    ) == 0
    {
        Some(desc.node_kind)
    } else {
        None
    }
}

/// Ergonomic SDK handle for reporting live Ring 3 operation progress into the native
/// bottom-corner File Operations progress overlay, with built-in cooperative Pause/Cancel handling.
pub struct FileOpProgress {
    job_id: u64,
    finished: bool,
}

impl FileOpProgress {
    pub fn start(
        kind: u32,
        current_name: &str,
        dest_label: &str,
        total_items: u32,
        total_bytes: u64,
    ) -> Self {
        let job_id =
            begin_file_op_progress(kind, current_name, dest_label, total_items, total_bytes)
                .unwrap_or(0);
        Self {
            job_id,
            finished: false,
        }
    }

    /// Reports incremental progress; blocks cooperatively while paused on the overlay card.
    /// Returns `false` if the user clicked Cancel (`×`) so the caller should abort cleanly.
    pub fn report(
        &mut self,
        current_name: &str,
        done_items: u32,
        total_items: u32,
        done_bytes: u64,
        total_bytes: u64,
    ) -> bool {
        if self.job_id == 0 || self.finished {
            return true;
        }
        loop {
            match update_file_op_progress(
                self.job_id,
                fop_state::RUNNING,
                current_name,
                done_items,
                total_items,
                done_bytes,
                total_bytes,
            ) {
                Some(fop_state::CANCELLED) => {
                    self.finished = true;
                    return false;
                }
                Some(fop_state::PAUSED) => {
                    sleep_ms(40);
                }
                _ => {
                    yield_now();
                    return true;
                }
            }
        }
    }

    pub fn finish(&mut self, current_name: &str, total_items: u32, total_bytes: u64) {
        if self.job_id != 0 && !self.finished {
            let _ = update_file_op_progress(
                self.job_id,
                fop_state::COMPLETED,
                current_name,
                total_items.max(1),
                total_items.max(1),
                total_bytes,
                total_bytes,
            );
            self.finished = true;
        }
    }

    pub fn cancel(&mut self) {
        if self.job_id != 0 && !self.finished {
            let _ = update_file_op_progress(self.job_id, fop_state::CANCELLED, "", 0, 0, 0, 0);
            self.finished = true;
        }
    }

    pub fn fail(&mut self, current_name: &str) {
        if self.job_id != 0 && !self.finished {
            let _ = update_file_op_progress(
                self.job_id,
                fop_state::FAILED,
                current_name,
                0,
                0,
                0,
                0,
            );
            self.finished = true;
        }
    }
}

/// Queries the current GPS/GNSS coordinate fix (`SYS_LOCATION_OP::GET_FIX`).
/// Returns `None` if system Location Services are off or this app's location access is blocked.
pub fn get_location_fix() -> Option<LocationFix> {
    let mut fix = LocationFix::default();
    if syscall2(
        SYS_LOCATION_OP,
        loc_op::GET_FIX,
        (&mut fix as *mut LocationFix) as u64,
    ) == 0
    {
        Some(fix)
    } else {
        None
    }
}

/// Queries location service enabled/mode status (`SYS_LOCATION_OP::STATUS`).
pub fn location_status() -> Option<LocationFix> {
    let mut fix = LocationFix::default();
    if syscall2(
        SYS_LOCATION_OP,
        loc_op::STATUS,
        (&mut fix as *mut LocationFix) as u64,
    ) == 0
    {
        Some(fix)
    } else {
        None
    }
}

/// Requests a live GNSS fix refresh (`SYS_LOCATION_OP::REFRESH`).
pub fn refresh_location_fix() -> Option<LocationFix> {
    let mut fix = LocationFix::default();
    if syscall2(
        SYS_LOCATION_OP,
        loc_op::REFRESH,
        (&mut fix as *mut LocationFix) as u64,
    ) == 0
    {
        Some(fix)
    } else {
        None
    }
}

/// Cooperative zero-freeze chunked file copy (`256 KiB` chunks with `yield_now()` between chunks).
pub fn copy_file_chunked(src: &str, dst: &str) -> bool {
    if src.is_empty() || dst.is_empty() || src == dst {
        return false;
    }
    let Some(st) = stat_path(src) else {
        return false;
    };
    if st.is_dir {
        return false;
    }
    let total = st.size as usize;
    if total == 0 {
        return write_file(dst, &[]).is_some();
    }
    const CHUNK_BYTES: usize = 256 * 1024;
    let mut buf = vec![0u8; total.min(CHUNK_BYTES)];
    let mut off = 0usize;
    while off < total {
        let want = (total - off).min(buf.len());
        let Some((got, _)) = read_file_range(src, off, &mut buf[..want]) else {
            return false;
        };
        if got == 0 {
            break;
        }
        if !write_file_chunk(dst, off, &buf[..got], total, off == 0) {
            return false;
        }
        off += got;
        if off < total {
            yield_now();
        }
    }
    true
}

fn is_descendant_path(parent: &str, candidate: &str) -> bool {
    let p = parent.trim_end_matches('/');
    let c = candidate.trim_end_matches('/');
    if p.eq_ignore_ascii_case(c) {
        return true;
    }
    c.len() > p.len()
        && c[..p.len()].eq_ignore_ascii_case(p)
        && c.as_bytes()[p.len()] == b'/'
}

/// Recursively removes a file or directory tree (bounded depth `<= 16`).
pub fn remove_tree(path: &str) -> bool {
    fn inner(p: &str, depth: u8) -> bool {
        if depth > 16 || p.is_empty() || p == "/" {
            return false;
        }
        let Some(st) = stat_path(p) else {
            return false;
        };
        if st.is_dir {
            let base = p.trim_end_matches('/');
            for ent in list_dir_entries(base) {
                let child = alloc::format!("{}/{}", base, ent.name);
                if !inner(&child, depth + 1) {
                    return false;
                }
            }
        }
        remove(p)
    }
    inner(path, 0)
}

/// Recursively copies a file or directory tree using cooperative 256 KiB chunked streaming.
pub fn copy_tree(src: &str, dst: &str) -> bool {
    fn inner(s: &str, d: &str, depth: u8) -> bool {
        if depth > 16 || s.is_empty() || d.is_empty() || is_descendant_path(s, d) {
            return false;
        }
        let Some(st) = stat_path(s) else {
            return false;
        };
        if st.is_dir {
            if !create_dir(d) {
                return false;
            }
            let sb = s.trim_end_matches('/');
            let db = d.trim_end_matches('/');
            for ent in list_dir_entries(sb) {
                let cs = alloc::format!("{}/{}", sb, ent.name);
                let cd = alloc::format!("{}/{}", db, ent.name);
                if !inner(&cs, &cd, depth + 1) {
                    return false;
                }
            }
            true
        } else {
            copy_file_chunked(s, d)
        }
    }
    inner(src, dst, 0)
}

/// Moves a file or directory tree (O(1) `rename_path` first, falling back to `copy_tree` + `remove_tree`).
pub fn move_tree(src: &str, dst: &str) -> bool {
    if src.is_empty() || dst.is_empty() || is_descendant_path(src, dst) {
        return false;
    }
    if rename_path(src, dst) {
        return true;
    }
    if copy_tree(src, dst) {
        remove_tree(src)
    } else {
        false
    }
}

/// Computes a collision-free Windows-style destination path (`name`, `name - Copy.ext`, `name - Copy (2).ext`).
pub fn unique_dest_path(dest_dir: &str, name: &str, is_dir: bool) -> alloc::string::String {
    let dir = dest_dir.trim_end_matches('/');
    let join = |leaf: &str| -> alloc::string::String {
        if dir.is_empty() {
            alloc::format!("/{}", leaf)
        } else {
            alloc::format!("{}/{}", dir, leaf)
        }
    };
    let first = join(name);
    if !path_exists(&first) {
        return first;
    }
    let (stem, ext) = if !is_dir {
        match name.rfind('.') {
            Some(dot) if dot > 0 => (&name[..dot], &name[dot..]),
            _ => (name, ""),
        }
    } else {
        (name, "")
    };
    let copy1 = join(&alloc::format!("{} - Copy{}", stem, ext));
    if !path_exists(&copy1) {
        return copy1;
    }
    for n in 2..=999u32 {
        let cand = join(&alloc::format!("{} - Copy ({}){}", stem, n, ext));
        if !path_exists(&cand) {
            return cand;
        }
    }
    copy1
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

/// Writes a list of VFS file/folder paths to the system clipboard with Copy (`FILE_PATHS`) or Cut (`FILE_CUT`).
pub fn clipboard_set_files(paths: &[alloc::string::String], is_cut: bool) -> bool {
    let mut joined = alloc::string::String::new();
    for p in paths {
        let t = p.trim();
        if t.is_empty() {
            continue;
        }
        if !joined.is_empty() {
            joined.push('\n');
        }
        joined.push_str(t);
    }
    if joined.is_empty() {
        return false;
    }
    let mime = if is_cut {
        clipboard_mime::FILE_CUT
    } else {
        clipboard_mime::FILE_PATHS
    };
    clipboard_set_with_mime(&joined, mime)
}

/// Reads copied or cut VFS file/folder paths from the system clipboard (`Some((paths, is_cut))`).
pub fn clipboard_get_files() -> Option<(Vec<alloc::string::String>, bool)> {
    let (raw, mime) = clipboard_get_with_mime();
    let is_cut = match mime {
        clipboard_mime::FILE_PATHS => false,
        clipboard_mime::FILE_CUT => true,
        _ => return None,
    };
    let paths: Vec<alloc::string::String> = raw
        .lines()
        .map(|l| l.trim())
        .filter(|l| l.starts_with('/'))
        .map(alloc::string::String::from)
        .collect();
    if paths.is_empty() {
        None
    } else {
        Some((paths, is_cut))
    }
}

/// Clears the clipboard if it currently holds a pending `FILE_CUT` move operation.
pub fn clipboard_clear_if_cut() {
    let (_, mime) = clipboard_get_with_mime();
    if mime == clipboard_mime::FILE_CUT {
        let _ = clipboard_set_with_mime("", clipboard_mime::TEXT_UTF8);
    }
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

/// Emits a desktop notification toast & Notification Center entry (`SYS_NOTIFY`, Phase 17B).
pub fn notify(title: &str, body: &str, tone: u32) -> bool {
    let desc = NotifyDesc {
        title_ptr: title.as_ptr() as u64,
        title_len: title.len() as u64,
        body_ptr: body.as_ptr() as u64,
        body_len: body.len() as u64,
        tone,
        _pad: 0,
    };
    syscall1(SYS_NOTIFY, (&desc as *const NotifyDesc) as u64) == 0
}

// ============================================================================
// Screen Capture, Screen Video Recorder & Multi-Format Video Decoder API
// ============================================================================

/// Returns `true` if `name` has a recognized Artan OS video file extension.
pub fn is_video_extension(name: &str) -> bool {
    let bytes = name.as_bytes();
    let ends = |ext: &[u8]| -> bool {
        bytes.len() >= ext.len()
            && bytes[bytes.len() - ext.len()..]
                .iter()
                .zip(ext.iter())
                .all(|(a, b)| a.to_ascii_lowercase() == *b)
    };
    ends(b".avi")
        || ends(b".mp4")
        || ends(b".mkv")
        || ends(b".webm")
        || ends(b".mov")
        || ends(b".m4v")
        || ends(b".mjpeg")
        || ends(b".mjpg")
        || ends(b".y4m")
        || ends(b".artvid")
}

/// Queries live status of the kernel Screen Capture & Screen Recorder service.
pub fn capture_status() -> Option<CaptureStatusDesc> {
    let mut st = CaptureStatusDesc::default();
    if syscall2(
        SYS_CAPTURE_CTL,
        capture_cmd::STATUS,
        (&mut st as *mut CaptureStatusDesc) as u64,
    ) == 0
    {
        Some(st)
    } else {
        None
    }
}

/// Triggers a PNG screenshot (`use_region=false` full screen; `true` uses/selects a region).
pub fn capture_take_screenshot(use_region: bool, hide_self: bool) -> bool {
    let act = CaptureActionDesc {
        use_region: if use_region { 1 } else { 0 },
        fps: 8,
        hide_self: if hide_self { 1 } else { 0 },
        auto_action: 1,
        x: 0,
        y: 0,
        w: 0,
        h: 0,
    };
    syscall2(
        SYS_CAPTURE_CTL,
        capture_cmd::TAKE_SCREENSHOT,
        (&act as *const CaptureActionDesc) as u64,
    ) == 0
}

/// Starts a RIFF AVI (MJPEG) screen recording (`use_region=false` full screen; `true` uses/selects a region).
pub fn capture_start_recording(use_region: bool, fps: u32) -> bool {
    let act = CaptureActionDesc {
        use_region: if use_region { 1 } else { 0 },
        fps: fps.clamp(4, 15),
        hide_self: 0,
        auto_action: 2,
        x: 0,
        y: 0,
        w: 0,
        h: 0,
    };
    syscall2(
        SYS_CAPTURE_CTL,
        capture_cmd::START_RECORD,
        (&act as *const CaptureActionDesc) as u64,
    ) == 0
}

/// Stops the active screen recording and saves the `.avi` file to `/Artan/Users/<user>/Videos/`.
pub fn capture_stop_recording() -> bool {
    syscall2(SYS_CAPTURE_CTL, capture_cmd::STOP_RECORD, 0) == 0
}

/// Starts interactive crosshair region selection (`auto_action: 0=store only, 1=screenshot, 2=record`).
pub fn capture_select_region(auto_action: u32, fps: u32, hide_self: bool) -> bool {
    let act = CaptureActionDesc {
        use_region: 1,
        fps: fps.clamp(4, 15),
        hide_self: if hide_self { 1 } else { 0 },
        auto_action,
        x: 0,
        y: 0,
        w: 0,
        h: 0,
    };
    syscall2(
        SYS_CAPTURE_CTL,
        capture_cmd::SELECT_REGION,
        (&act as *const CaptureActionDesc) as u64,
    ) == 0
}

/// Clears any stored screen capture region selection.
pub fn capture_clear_region() -> bool {
    syscall2(SYS_CAPTURE_CTL, capture_cmd::CLEAR_REGION, 0) == 0
}

/// Configures output file formats, encoding quality, video width, and save folders for Screen Capture.
pub fn capture_set_config(
    image_format: u32,
    video_format: u32,
    jpeg_quality: u32,
    video_max_w: u32,
    image_dir: &str,
    video_dir: &str,
) -> bool {
    let ib = image_dir.as_bytes();
    let vb = video_dir.as_bytes();
    let desc = CaptureConfigDesc {
        image_format,
        video_format,
        jpeg_quality,
        video_max_w,
        image_dir_ptr: if ib.is_empty() { 0 } else { ib.as_ptr() as u64 },
        image_dir_len: ib.len() as u64,
        video_dir_ptr: if vb.is_empty() { 0 } else { vb.as_ptr() as u64 },
        video_dir_len: vb.len() as u64,
    };
    syscall2(
        SYS_CAPTURE_CTL,
        capture_cmd::SET_CONFIG,
        (&desc as *const CaptureConfigDesc) as u64,
    ) == 0
}

/// High-level video metadata returned by [`video_probe`].
#[derive(Clone)]
pub struct VideoMeta {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frame_count: u32,
    pub duration_ms: u64,
    pub playable: bool,
    pub codec: alloc::string::String,
}

/// Probes metadata of any VFS video file (`.avi`, `.mjpeg`, `.y4m`, `.artvid`, `.mp4`, `.mov`, `.mkv`, `.webm`).
pub fn video_probe(path: &str) -> Option<VideoMeta> {
    let mut desc = VideoOpDesc {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        ..VideoOpDesc::default()
    };
    if syscall2(
        SYS_VIDEO_OP,
        video_op::PROBE,
        (&mut desc as *mut VideoOpDesc) as u64,
    ) == 0
    {
        let cl = (desc.codec_len as usize).min(16);
        let codec = alloc::string::String::from(
            core::str::from_utf8(&desc.codec[..cl]).unwrap_or("Video"),
        );
        Some(VideoMeta {
            width: desc.width,
            height: desc.height,
            fps: desc.fps,
            frame_count: desc.frame_count,
            duration_ms: desc.duration_ms,
            playable: desc.playable != 0,
            codec,
        })
    } else {
        None
    }
}

/// Decodes frame `frame_idx` of a playable VFS video into `out_pixels` (ARGB32), fitted within `max_w x max_h`.
/// Returns `Some((decoded_w, decoded_h))` on success.
pub fn video_decode_frame(
    path: &str,
    frame_idx: u32,
    max_w: u32,
    max_h: u32,
    out_pixels: &mut [u32],
) -> Option<(u32, u32)> {
    let mut desc = VideoOpDesc {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        frame_idx,
        max_w,
        max_h,
        out_pixels_ptr: out_pixels.as_mut_ptr() as u64,
        out_pixels_cap: out_pixels.len() as u64,
        ..VideoOpDesc::default()
    };
    if syscall2(
        SYS_VIDEO_OP,
        video_op::DECODE_FRAME,
        (&mut desc as *mut VideoOpDesc) as u64,
    ) == 0
    {
        Some((desc.width, desc.height))
    } else {
        None
    }
}

// ============================================================================
// Multi-Format Audio Probing & DMA Playback API (`SYS_AUDIO_OP`)
// ============================================================================

/// Returns `true` if `name` has a recognized Artan OS audio file extension.
pub fn is_audio_extension(name: &str) -> bool {
    let bytes = name.as_bytes();
    let ends = |ext: &[u8]| -> bool {
        bytes.len() >= ext.len()
            && bytes[bytes.len() - ext.len()..]
                .iter()
                .zip(ext.iter())
                .all(|(a, b)| a.to_ascii_lowercase() == *b)
    };
    ends(b".wav")
        || ends(b".mp3")
        || ends(b".mp2")
        || ends(b".ogg")
        || ends(b".oga")
        || ends(b".opus")
        || ends(b".flac")
        || ends(b".aiff")
        || ends(b".aif")
        || ends(b".au")
        || ends(b".snd")
        || ends(b".m4a")
        || ends(b".aac")
        || ends(b".artau")
}

/// Metadata returned by [`audio_probe`].
#[derive(Debug, Clone)]
pub struct AudioMeta {
    pub format: alloc::string::String,
    pub codec: alloc::string::String,
    pub sample_rate: u32,
    pub channels: u32,
    pub bits_per_sample: u32,
    pub bitrate_kbps: u32,
    pub duration_ms: u64,
    pub playable: bool,
    pub title: alloc::string::String,
    pub artist: alloc::string::String,
}

fn parse_audio_meta(desc: &AudioOpDesc) -> AudioMeta {
    let take_str = |buf: &[u8], len: u32, fallback: &str| -> alloc::string::String {
        let n = (len as usize).min(buf.len());
        let s = core::str::from_utf8(&buf[..n]).unwrap_or(fallback);
        alloc::string::String::from(if s.is_empty() { fallback } else { s })
    };
    AudioMeta {
        format: take_str(&desc.format, desc.format_len, "Audio"),
        codec: take_str(&desc.codec, desc.codec_len, "Unknown"),
        sample_rate: desc.sample_rate,
        channels: desc.channels,
        bits_per_sample: desc.bits_per_sample,
        bitrate_kbps: desc.bitrate_kbps,
        duration_ms: desc.duration_ms,
        playable: desc.playable != 0,
        title: take_str(&desc.title, desc.title_len, ""),
        artist: take_str(&desc.artist, desc.artist_len, ""),
    }
}

/// Probes metadata & ID3/Vorbis/RIFF tags of any VFS audio file.
pub fn audio_probe(path: &str) -> Option<AudioMeta> {
    let mut desc = AudioOpDesc {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        ..AudioOpDesc::default()
    };
    if syscall2(
        SYS_AUDIO_OP,
        audio_op::PROBE,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
    {
        Some(parse_audio_meta(&desc))
    } else {
        None
    }
}

/// Decodes and plays any playable VFS audio file (`.wav`, `.flac`, `.aiff`, `.au`, `.artau`, Ogg-FLAC).
/// Returns `Some(frames_played)` on success.
pub fn audio_play_file(path: &str) -> Option<u64> {
    let mut desc = AudioOpDesc {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        ..AudioOpDesc::default()
    };
    if syscall2(
        SYS_AUDIO_OP,
        audio_op::PLAY_FILE,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
    {
        Some(desc.frames_played)
    } else {
        None
    }
}

/// Plays a pure-integer synthesized sine tone via Intel HDA / AC'97 DMA (or PC Speaker fallback).
pub fn audio_play_tone(freq_hz: u32, duration_ms: u32) -> bool {
    let mut desc = AudioOpDesc {
        freq_hz,
        duration_ms_req: duration_ms,
        ..AudioOpDesc::default()
    };
    syscall2(
        SYS_AUDIO_OP,
        audio_op::PLAY_TONE,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
}

/// Live audio endpoint & microphone telemetry returned by [`audio_get_endpoints`].
#[derive(Debug, Clone, Copy, Default)]
pub struct AudioEndpointStatus {
    pub hp_plugged: bool,
    pub mic_present: bool,
    pub mic_muted: bool,
    pub mic_recording: bool,
    pub spk_present: bool,
    pub active_is_hp: bool,
    /// `0=Auto, 1=Speakers, 2=Headphones`
    pub output_mode: u8,
    pub mic_vol: u8,
    pub mic_peak: u8,
    pub master_vol: u8,
    pub master_muted: bool,
}

/// Stops and clears any queued hardware DMA audio playback for the calling app.
pub fn audio_stop() -> bool {
    let mut desc = AudioOpDesc::default();
    syscall2(
        SYS_AUDIO_OP,
        audio_op::STOP,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) != SYSCALL_ERR
}

/// Pauses or resumes hardware DMA audio playback for the calling app's mixer channel.
pub fn audio_set_paused(paused: bool) -> bool {
    let mut desc = AudioOpDesc {
        param0: if paused { 1 } else { 0 },
        ..AudioOpDesc::default()
    };
    syscall2(
        SYS_AUDIO_OP,
        audio_op::SET_PAUSE,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) != SYSCALL_ERR
}

/// Returns `(has_queued_audio, is_paused, remaining_ms)` for the calling app's mixer channel.
pub fn audio_play_state() -> (bool, bool, u32) {
    let mut desc = AudioOpDesc::default();
    if syscall2(
        SYS_AUDIO_OP,
        audio_op::PLAY_STATE,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == SYSCALL_ERR
    {
        return (false, false, 0);
    }
    (
        (desc.param0 & 1) != 0,
        (desc.param0 & 2) != 0,
        desc.duration_ms as u32,
    )
}

/// Queries live headphone jack sense, active audio output, and microphone status.
pub fn audio_get_endpoints() -> Option<AudioEndpointStatus> {
    let mut desc = AudioOpDesc::default();
    if syscall2(
        SYS_AUDIO_OP,
        audio_op::GET_ENDPOINTS,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
    {
        Some(AudioEndpointStatus {
            hp_plugged: (desc.param0 & 1) != 0,
            mic_present: (desc.param0 & 2) != 0,
            mic_muted: (desc.param0 & 4) != 0,
            mic_recording: (desc.param0 & 8) != 0,
            spk_present: (desc.param0 & 16) != 0,
            active_is_hp: (desc.param1 & 0xFF) == 2,
            output_mode: ((desc.param1 >> 8) & 0xFF) as u8,
            mic_vol: (desc.param2 & 0xFF) as u8,
            mic_peak: ((desc.param2 >> 8) & 0xFF) as u8,
            master_vol: (desc.param3 & 0xFF) as u8,
            master_muted: ((desc.param3 >> 8) & 1) != 0,
        })
    } else {
        None
    }
}

/// Queries active per-application audio mixer channels as lines `id|app_name|vol|muted|active\n`.
pub fn audio_get_mixer() -> alloc::string::String {
    let mut buf = vec![0u8; 2048];
    let mut desc = AudioOpDesc {
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: buf.len() as u64,
        ..AudioOpDesc::default()
    };
    if syscall2(
        SYS_AUDIO_OP,
        audio_op::GET_MIXER,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
    {
        let n = (desc.out_len as usize).min(buf.len());
        buf.truncate(n);
        alloc::string::String::from_utf8(buf).unwrap_or_default()
    } else {
        alloc::string::String::new()
    }
}

/// Sets per-application audio mixer volume (`0..=100`, `255` = unchanged) and mute (`0=unmute, 1=mute, 2=unchanged`).
pub fn audio_set_app_vol(channel_id: u32, vol: u8, muted: u8) -> bool {
    let mut desc = AudioOpDesc {
        param0: channel_id,
        param1: vol as u32,
        param2: muted as u32,
        ..AudioOpDesc::default()
    };
    syscall2(
        SYS_AUDIO_OP,
        audio_op::SET_APP_VOL,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
}

/// Sets active audio output route (`0=Auto, 1=Speakers, 2=Headphones`).
pub fn audio_set_output(mode: u8) -> bool {
    let mut desc = AudioOpDesc {
        param0: mode as u32,
        ..AudioOpDesc::default()
    };
    syscall2(
        SYS_AUDIO_OP,
        audio_op::SET_OUTPUT,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
}

/// Sets microphone gain (`0..=100`, `255`=unchanged) and mute (`0=unmute, 1=mute, 2=unchanged`).
pub fn audio_set_mic(vol: u8, muted: u8) -> bool {
    let mut desc = AudioOpDesc {
        param0: vol as u32,
        param1: muted as u32,
        ..AudioOpDesc::default()
    };
    syscall2(
        SYS_AUDIO_OP,
        audio_op::SET_MIC,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
}

/// Starts Intel HDA / virtual microphone PCM recording.
pub fn audio_mic_start() -> bool {
    let mut desc = AudioOpDesc::default();
    syscall2(
        SYS_AUDIO_OP,
        audio_op::MIC_START,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
}

/// Stops active microphone PCM recording (buffered samples remain ready to save via [`audio_mic_save_wav`]).
pub fn audio_mic_stop() -> bool {
    let mut desc = AudioOpDesc::default();
    syscall2(
        SYS_AUDIO_OP,
        audio_op::MIC_STOP,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
}

/// Saves captured microphone audio as a 16 kHz mono PCM16 `.wav` file, returning the saved VFS path.
pub fn audio_mic_save_wav(path_opt: Option<&str>) -> Option<alloc::string::String> {
    let mut out = vec![0u8; 256];
    let (pp, pl) = match path_opt {
        Some(p) => (p.as_ptr() as u64, p.len() as u64),
        None => (0, 0),
    };
    let mut desc = AudioOpDesc {
        path_ptr: pp,
        path_len: pl,
        out_ptr: out.as_mut_ptr() as u64,
        out_cap: out.len() as u64,
        ..AudioOpDesc::default()
    };
    if syscall2(
        SYS_AUDIO_OP,
        audio_op::MIC_SAVE_WAV,
        (&mut desc as *mut AudioOpDesc) as u64,
    ) == 0
    {
        let n = (desc.out_len as usize).min(out.len());
        out.truncate(n);
        alloc::string::String::from_utf8(out).ok()
    } else {
        None
    }
}

// ============================================================================
// Camera Subsystem API (`SYS_CAMERA_OP = 56`)
// ============================================================================

/// Live camera hardware & session status returned by [`camera_status`].
#[derive(Debug, Clone)]
pub struct CameraStatus {
    pub driver_ready: bool,
    pub hw_uvc: bool,
    pub streaming: bool,
    pub recording: bool,
    pub mirror_x: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frame_seq: u32,
    pub filter_id: u32,
    pub res_mode: u32,
    pub rec_frames: u32,
    pub rec_elapsed_ms: u32,
    pub device_name: alloc::string::String,
    pub last_saved_path: alloc::string::String,
}

fn parse_camera_status(desc: &CameraOpDesc, path_buf: &[u8]) -> CameraStatus {
    let dn = (desc.device_name_len as usize).min(desc.device_name.len());
    let dev = core::str::from_utf8(&desc.device_name[..dn]).unwrap_or("Artan Camera");
    let pn = (desc.out_text_len as usize).min(path_buf.len());
    let path = core::str::from_utf8(&path_buf[..pn]).unwrap_or("");
    CameraStatus {
        driver_ready: (desc.flags & 1) != 0,
        hw_uvc: (desc.flags & 2) != 0,
        streaming: (desc.flags & 4) != 0,
        recording: (desc.flags & 8) != 0,
        mirror_x: (desc.flags & 16) != 0,
        width: desc.width,
        height: desc.height,
        fps: desc.fps,
        frame_seq: desc.frame_seq,
        filter_id: desc.filter_id,
        res_mode: desc.res_mode,
        rec_frames: desc.rec_frames,
        rec_elapsed_ms: desc.rec_elapsed_ms,
        device_name: alloc::string::String::from(dev),
        last_saved_path: alloc::string::String::from(path),
    }
}

pub fn camera_status() -> Option<CameraStatus> {
    let mut path_buf = vec![0u8; 256];
    let mut desc = CameraOpDesc {
        out_text_ptr: path_buf.as_mut_ptr() as u64,
        out_text_cap: path_buf.len() as u64,
        ..CameraOpDesc::default()
    };
    if syscall2(
        SYS_CAMERA_OP,
        camera_op::STATUS,
        (&mut desc as *mut CameraOpDesc) as u64,
    ) == 0
    {
        Some(parse_camera_status(&desc, &path_buf))
    } else {
        None
    }
}

pub fn camera_open() -> bool {
    let mut desc = CameraOpDesc::default();
    syscall2(
        SYS_CAMERA_OP,
        camera_op::OPEN,
        (&mut desc as *mut CameraOpDesc) as u64,
    ) == 0
}

pub fn camera_close() -> bool {
    let mut desc = CameraOpDesc::default();
    syscall2(
        SYS_CAMERA_OP,
        camera_op::CLOSE,
        (&mut desc as *mut CameraOpDesc) as u64,
    ) == 0
}

/// Copies the latest processed ARGB32 frame into `out_pixels`, returning `Some((width, height, seq))`.
pub fn camera_grab_frame(out_pixels: &mut [u32]) -> Option<(u32, u32, u32)> {
    let mut desc = CameraOpDesc {
        out_pixels_ptr: out_pixels.as_mut_ptr() as u64,
        out_pixels_cap: out_pixels.len() as u64,
        ..CameraOpDesc::default()
    };
    if syscall2(
        SYS_CAMERA_OP,
        camera_op::GRAB_FRAME,
        (&mut desc as *mut CameraOpDesc) as u64,
    ) == 0
    {
        Some((desc.width, desc.height, desc.frame_seq))
    } else {
        None
    }
}

/// Captures a PNG photo from the active camera stream into `~/Pictures/`, returning the saved VFS path.
pub fn camera_capture_photo() -> Option<alloc::string::String> {
    let mut buf = vec![0u8; 256];
    let mut desc = CameraOpDesc {
        out_text_ptr: buf.as_mut_ptr() as u64,
        out_text_cap: buf.len() as u64,
        ..CameraOpDesc::default()
    };
    if syscall2(
        SYS_CAMERA_OP,
        camera_op::CAPTURE_PHOTO,
        (&mut desc as *mut CameraOpDesc) as u64,
    ) == 0
    {
        let n = (desc.out_text_len as usize).min(buf.len());
        buf.truncate(n);
        alloc::string::String::from_utf8(buf).ok()
    } else {
        None
    }
}

pub fn camera_start_video() -> bool {
    let mut desc = CameraOpDesc::default();
    syscall2(
        SYS_CAMERA_OP,
        camera_op::START_VIDEO,
        (&mut desc as *mut CameraOpDesc) as u64,
    ) == 0
}

/// Stops camera AVI recording and saves to `~/Videos/`, returning the saved VFS path.
pub fn camera_stop_video() -> Option<alloc::string::String> {
    let mut buf = vec![0u8; 256];
    let mut desc = CameraOpDesc {
        out_text_ptr: buf.as_mut_ptr() as u64,
        out_text_cap: buf.len() as u64,
        ..CameraOpDesc::default()
    };
    if syscall2(
        SYS_CAMERA_OP,
        camera_op::STOP_VIDEO,
        (&mut desc as *mut CameraOpDesc) as u64,
    ) == 0
    {
        let n = (desc.out_text_len as usize).min(buf.len());
        buf.truncate(n);
        alloc::string::String::from_utf8(buf).ok()
    } else {
        None
    }
}

pub fn camera_set_config(res_mode: u32, mirror_x: bool, filter_id: u32) -> bool {
    let mut desc = CameraOpDesc {
        res_mode,
        flags: if mirror_x { 16 } else { 0 },
        filter_id,
        ..CameraOpDesc::default()
    };
    syscall2(
        SYS_CAMERA_OP,
        camera_op::SET_CONFIG,
        (&mut desc as *mut CameraOpDesc) as u64,
    ) == 0
}

// ============================================================================
// Phase 19A: Window Controls (CSD / Free-Area Drag / Cursors) & 8-Format Image API
// ============================================================================

/// Issues a raw `SYS_WIN_CTL` command for window `handle`.
pub fn win_ctl_cmd(handle: u64, op: u64, arg: u64) -> bool {
    syscall3(SYS_WIN_CTL, handle, op, arg) == 0
}

/// Starts native compositor window dragging from the current pointer position (`win_ctl::BEGIN_DRAG`).
pub fn win_begin_drag(handle: u64) -> bool {
    win_ctl_cmd(handle, win_ctl::BEGIN_DRAG, 0)
}

/// Minimizes `handle` to the Dockbar.
pub fn win_minimize(handle: u64) -> bool {
    win_ctl_cmd(handle, win_ctl::MINIMIZE, 0)
}

/// Toggles `handle` between Normal and Maximized window states.
pub fn win_toggle_maximize(handle: u64) -> bool {
    win_ctl_cmd(handle, win_ctl::TOGGLE_MAXIMIZE, 0)
}

/// Requests clean teardown of `handle` through the Window Manager.
pub fn win_request_close_wm(handle: u64) -> bool {
    win_ctl_cmd(handle, win_ctl::CLOSE, 0)
}

/// Sets the dynamic pointer cursor shape (`cursor_kind::*`) while hovering `handle`.
pub fn win_set_cursor(handle: u64, kind: u32) -> bool {
    win_ctl_cmd(handle, win_ctl::SET_CURSOR, kind as u64)
}

/// Toggles Always-on-Top window pinning for `handle`.
pub fn win_toggle_always_on_top(handle: u64) -> bool {
    win_ctl_cmd(handle, win_ctl::TOGGLE_ALWAYS_ON_TOP, 0)
}

/// Opens the native Window Actions context menu at the current pointer position.
pub fn win_open_window_menu(handle: u64) -> bool {
    win_ctl_cmd(handle, win_ctl::OPEN_WINDOW_MENU, 0)
}

/// Toggles edge-to-edge F11 Fullscreen mode for `handle`.
pub fn win_toggle_fullscreen(handle: u64) -> bool {
    win_ctl_cmd(handle, win_ctl::TOGGLE_FULLSCREEN, 0)
}

/// Enables or disables focus-scoped relative Pointer Lock for low-latency games.
pub fn win_set_pointer_lock(handle: u64, locked: bool) -> bool {
    win_ctl_cmd(handle, win_ctl::SET_POINTER_LOCK, if locked { 1 } else { 0 })
}

/// Registers or updates an application System Tray icon beside Quick Settings.
pub fn tray_register(win_handle: u64, icon_name: &str, tooltip: &str) -> bool {
    let payload = alloc::format!("{}|{}", icon_name, tooltip);
    let mut desc = ShellOpDesc {
        aux0: win_handle,
        in_ptr: payload.as_ptr() as u64,
        in_len: payload.len() as u64,
        ..ShellOpDesc::default()
    };
    syscall2(SYS_SHELL_OP, shell_op::TRAY_REGISTER, (&mut desc as *mut ShellOpDesc) as u64) == 0
}

/// Removes an application System Tray icon owned by `win_handle`.
pub fn tray_unregister(win_handle: u64) -> bool {
    let mut desc = ShellOpDesc {
        aux0: win_handle,
        ..ShellOpDesc::default()
    };
    syscall2(SYS_SHELL_OP, shell_op::TRAY_UNREGISTER, (&mut desc as *mut ShellOpDesc) as u64) == 0
}

/// Opens a native `Layer 5` System Dialog (`dialog_kind::*`) on behalf of `win_handle`.
#[allow(clippy::too_many_arguments)]
pub fn dialog_open(
    win_handle: u64,
    kind: u32,
    tone: u32,
    tag: u32,
    color_rgb: u32,
    title: &str,
    body: &str,
    init: &str,
) -> bool {
    let mut desc = SysDialogDesc {
        win_handle,
        kind,
        tone,
        tag,
        color_rgb,
        title_ptr: title.as_ptr() as u64,
        title_len: title.len() as u64,
        body_ptr: body.as_ptr() as u64,
        body_len: body.len() as u64,
        init_ptr: init.as_ptr() as u64,
        init_len: init.len() as u64,
        ..SysDialogDesc::default()
    };
    syscall2(SYS_DIALOG, dialog_op::OPEN, (&mut desc as *mut SysDialogDesc) as u64) == 0
}

/// Consumes the result of a closed native System Dialog (`(tag, accepted, color_rgb, value)`).
pub fn dialog_take_result(win_handle: u64) -> Option<(u32, bool, u32, alloc::string::String)> {
    let mut buf = vec![0u8; 1024];
    let mut desc = SysDialogDesc {
        win_handle,
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: buf.len() as u64,
        ..SysDialogDesc::default()
    };
    if syscall2(SYS_DIALOG, dialog_op::TAKE_RESULT, (&mut desc as *mut SysDialogDesc) as u64) != 0 {
        return None;
    }
    let n = (desc.out_len as usize).min(buf.len());
    buf.truncate(n);
    let val = alloc::string::String::from_utf8(buf).unwrap_or_default();
    Some((desc.tag, desc.accepted != 0, desc.color_rgb, val))
}

/// Consumes fresh deep-link launch arguments delivered to an already-open single-instance window (`win_event::OPEN_ARGS`).
pub fn window_take_open_args(win_handle: u64) -> Option<alloc::string::String> {
    let mut buf = vec![0u8; 1024];
    let mut desc = SysDialogDesc {
        win_handle,
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: buf.len() as u64,
        ..SysDialogDesc::default()
    };
    if syscall2(
        SYS_DIALOG,
        dialog_op::TAKE_OPEN_ARGS,
        (&mut desc as *mut SysDialogDesc) as u64,
    ) != 0
    {
        return None;
    }
    let n = (desc.out_len as usize).min(buf.len());
    buf.truncate(n);
    Some(alloc::string::String::from_utf8(buf).unwrap_or_default())
}

/// Polls low-latency raw keyboard bitmask + relative mouse deltas (focused window only).
pub fn input_poll(win_handle: u64) -> Option<RawInputState> {
    let mut st = RawInputState::default();
    if syscall2(SYS_INPUT_POLL, win_handle, (&mut st as *mut RawInputState) as u64) == 0 {
        Some(st)
    } else {
        None
    }
}

/// Returns `true` if `name` has a supported Artan OS image file extension (8 formats).
pub fn is_image_extension(name: &str) -> bool {
    let bytes = name.as_bytes();
    let ends = |ext: &[u8]| -> bool {
        bytes.len() >= ext.len()
            && bytes[bytes.len() - ext.len()..]
                .iter()
                .zip(ext.iter())
                .all(|(a, b)| a.to_ascii_lowercase() == *b)
    };
    ends(b".png")
        || ends(b".jpg")
        || ends(b".jpeg")
        || ends(b".gif")
        || ends(b".webp")
        || ends(b".bmp")
        || ends(b".ico")
        || ends(b".cur")
        || ends(b".tga")
        || ends(b".pbm")
        || ends(b".pgm")
        || ends(b".ppm")
        || ends(b".pnm")
}

/// Returns `true` if `name` has a recognized plain-text / config / code file extension.
pub fn is_text_extension(name: &str) -> bool {
    let bytes = name.as_bytes();
    let ends = |ext: &[u8]| -> bool {
        bytes.len() >= ext.len()
            && bytes[bytes.len() - ext.len()..]
                .iter()
                .zip(ext.iter())
                .all(|(a, b)| a.to_ascii_lowercase() == *b)
    };
    ends(b".txt")
        || ends(b".cfg")
        || ends(b".md")
        || ends(b".log")
        || ends(b".rs")
        || ends(b".toml")
        || ends(b".json")
        || ends(b".ini")
        || ends(b".csv")
        || ends(b".artloc")
        || ends(b".manifest")
        || ends(b".afnt")
        || ends(b".py")
        || ends(b".js")
        || ends(b".c")
        || ends(b".h")
        || ends(b".sh")
        || ends(b".xml")
        || ends(b".html")
        || ends(b".css")
        || ends(b".yaml")
        || ends(b".yml")
}

/// Returns `true` if `name` is a script (`.artsc`), shortcut (`.artcut`), or plain-text document
/// that should expose the `"Edit"` context menu item to open in Notepad.
pub fn is_editable_text_or_script(name: &str) -> bool {
    let bytes = name.as_bytes();
    let ends = |ext: &[u8]| -> bool {
        bytes.len() >= ext.len()
            && bytes[bytes.len() - ext.len()..]
                .iter()
                .zip(ext.iter())
                .all(|(a, b)| a.to_ascii_lowercase() == *b)
    };
    ends(b".artsc") || ends(b".artcut") || is_text_extension(name)
}

/// Returns `true` if `name` has a recognized archive extension (`.zip`, `.tar`).
pub fn is_archive_extension(name: &str) -> bool {
    let bytes = name.as_bytes();
    let ends = |ext: &[u8]| -> bool {
        bytes.len() >= ext.len()
            && bytes[bytes.len() - ext.len()..]
                .iter()
                .zip(ext.iter())
                .all(|(a, b)| a.to_ascii_lowercase() == *b)
    };
    ends(b".zip")
        || ends(b".tar")
        || ends(b".tgz")
        || ends(b".tar.gz")
        || ends(b".gz")
        || ends(b".iso")
        || ends(b".rar")
        || ends(b".cpio")
}

/// Decoded image metadata returned by [`image_probe`], [`image_decode`], and [`image_decode_anim_frame`].
#[derive(Debug, Clone)]
pub struct ImageMeta {
    pub width: u32,
    pub height: u32,
    pub orig_width: u32,
    pub orig_height: u32,
    pub frame_count: u32,
    pub delay_ms: u32,
    pub has_alpha: bool,
    pub format: alloc::string::String,
}

fn parse_image_meta(desc: &ImageOpDesc) -> ImageMeta {
    let fl = (desc.format_len as usize).min(16);
    let fmt = core::str::from_utf8(&desc.format[..fl]).unwrap_or("Image");
    ImageMeta {
        width: desc.width,
        height: desc.height,
        orig_width: desc.orig_width,
        orig_height: desc.orig_height,
        frame_count: desc.frame_count.max(1),
        delay_ms: desc.delay_ms,
        has_alpha: desc.has_alpha != 0,
        format: alloc::string::String::from(fmt),
    }
}

/// Probes dimensions, format, alpha, and animation frame count of any 8-format VFS image.
pub fn image_probe(path: &str) -> Option<ImageMeta> {
    let mut desc = ImageOpDesc {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        ..ImageOpDesc::default()
    };
    if syscall2(
        SYS_IMAGE_OP,
        image_op::PROBE,
        (&mut desc as *mut ImageOpDesc) as u64,
    ) == 0
    {
        Some(parse_image_meta(&desc))
    } else {
        None
    }
}

/// Decodes a static VFS image (fitted inside `max_w x max_h`) into `out_pixels` (ARGB32).
pub fn image_decode(
    path: &str,
    max_w: u32,
    max_h: u32,
    out_pixels: &mut [u32],
) -> Option<ImageMeta> {
    let mut desc = ImageOpDesc {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        max_w,
        max_h,
        out_pixels_ptr: out_pixels.as_mut_ptr() as u64,
        out_pixels_cap: out_pixels.len() as u64,
        ..ImageOpDesc::default()
    };
    if syscall2(
        SYS_IMAGE_OP,
        image_op::DECODE,
        (&mut desc as *mut ImageOpDesc) as u64,
    ) == 0
    {
        Some(parse_image_meta(&desc))
    } else {
        None
    }
}

/// Decodes frame `frame_idx` of a static or animated GIF/WebP image into `out_pixels` (ARGB32).
pub fn image_decode_anim_frame(
    path: &str,
    frame_idx: u32,
    max_w: u32,
    max_h: u32,
    out_pixels: &mut [u32],
) -> Option<ImageMeta> {
    let mut desc = ImageOpDesc {
        path_ptr: path.as_ptr() as u64,
        path_len: path.len() as u64,
        frame_idx,
        max_w,
        max_h,
        out_pixels_ptr: out_pixels.as_mut_ptr() as u64,
        out_pixels_cap: out_pixels.len() as u64,
        ..ImageOpDesc::default()
    };
    if syscall2(
        SYS_IMAGE_OP,
        image_op::DECODE_ANIM_FRAME,
        (&mut desc as *mut ImageOpDesc) as u64,
    ) == 0
    {
        Some(parse_image_meta(&desc))
    } else {
        None
    }
}

// ============================================================================
// Phase 22: Hybrid Desktop Shell & Layer-Shell IPC (`SYS_SHELL_OP = 52`)
// ============================================================================

/// Desktop `WorkArea` and screen geometry snapshot returned by [`shell_get_work_area`].
#[derive(Debug, Clone, Copy, Default)]
pub struct WorkAreaInfo {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub screen_width: i32,
    pub screen_height: i32,
    pub active_workspace: u8,
}

/// Active desktop user account metadata returned by [`shell_get_active_user`].
#[derive(Debug, Clone, Default)]
pub struct ActiveUserInfo {
    pub username: alloc::string::String,
    pub desktop_dir: alloc::string::String,
    pub display_name: alloc::string::String,
}

/// Installed `.artapp` metadata returned by [`shell_list_installed_apps`].
#[derive(Debug, Clone)]
pub struct InstalledAppInfo {
    pub path: alloc::string::String,
    pub name: alloc::string::String,
    pub icon: alloc::string::String,
    pub category: alloc::string::String,
    pub description: alloc::string::String,
}

pub fn shell_get_work_area() -> Option<WorkAreaInfo> {
    let mut desc = ShellOpDesc::default();
    if syscall2(SYS_SHELL_OP, shell_op::GET_WORK_AREA, (&mut desc as *mut ShellOpDesc) as u64) == 0
    {
        Some(WorkAreaInfo {
            x: desc.a,
            y: desc.b,
            width: desc.c,
            height: desc.d,
            screen_width: desc.aux0 as i32,
            screen_height: desc.aux1 as i32,
            active_workspace: desc.aux2 as u8,
        })
    } else {
        None
    }
}

pub fn shell_get_active_user() -> Option<ActiveUserInfo> {
    let mut buf = vec![0u8; 512];
    let mut desc = ShellOpDesc {
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: buf.len() as u64,
        ..ShellOpDesc::default()
    };
    if syscall2(SYS_SHELL_OP, shell_op::GET_ACTIVE_USER, (&mut desc as *mut ShellOpDesc) as u64)
        != 0
    {
        return None;
    }
    let n = (desc.out_len as usize).min(buf.len());
    let text = core::str::from_utf8(&buf[..n]).ok()?;
    let mut parts = text.split('|');
    let username = alloc::string::String::from(parts.next().unwrap_or("artan"));
    let desktop_dir = alloc::string::String::from(parts.next().unwrap_or("/Artan/Users/artan/Desktop"));
    let display_name = alloc::string::String::from(parts.next().unwrap_or("Artan Administrator"));
    Some(ActiveUserInfo {
        username,
        desktop_dir,
        display_name,
    })
}

pub fn shell_register_desktop() -> bool {
    let mut desc = ShellOpDesc::default();
    syscall2(
        SYS_SHELL_OP,
        shell_op::REGISTER_DESKTOP,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) == 0
}

pub fn shell_open_path(path: &str) -> bool {
    let mut desc = ShellOpDesc {
        in_ptr: path.as_ptr() as u64,
        in_len: path.len() as u64,
        ..ShellOpDesc::default()
    };
    syscall2(SYS_SHELL_OP, shell_op::OPEN_PATH, (&mut desc as *mut ShellOpDesc) as u64) == 0
}

pub fn shell_open_desktop_menu(
    screen_x: i32,
    screen_y: i32,
    on_shortcut: bool,
    can_edit: bool,
    can_open_with: bool,
) -> bool {
    shell_open_desktop_menu_with_paths(screen_x, screen_y, on_shortcut, can_edit, can_open_with, &[])
}

pub fn shell_open_desktop_menu_with_paths(
    screen_x: i32,
    screen_y: i32,
    on_shortcut: bool,
    can_edit: bool,
    can_open_with: bool,
    selected_paths: &[alloc::string::String],
) -> bool {
    let flags = (if on_shortcut { 1 } else { 0 })
        | (if can_edit { 2 } else { 0 })
        | (if can_open_with { 4 } else { 0 });
    let mut joined = alloc::string::String::new();
    for p in selected_paths {
        let t = p.trim();
        if t.is_empty() {
            continue;
        }
        if !joined.is_empty() {
            joined.push('\n');
        }
        joined.push_str(t);
    }
    let mut desc = ShellOpDesc {
        a: screen_x,
        b: screen_y,
        c: flags,
        in_ptr: if joined.is_empty() { 0 } else { joined.as_ptr() as u64 },
        in_len: joined.len() as u64,
        ..ShellOpDesc::default()
    };
    syscall2(
        SYS_SHELL_OP,
        shell_op::OPEN_DESKTOP_MENU,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) == 0
}

/// Returns `(fs_desktop_gen, user_gen, reset_gen)` for O(1) Desktop folder change detection.
pub fn shell_get_desktop_gen() -> Option<(u64, u64, u64)> {
    let mut desc = ShellOpDesc::default();
    if syscall2(
        SYS_SHELL_OP,
        shell_op::GET_DESKTOP_GEN,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) == 0
    {
        Some((desc.aux0, desc.aux1, desc.aux2))
    } else {
        None
    }
}

pub fn shell_list_installed_apps() -> Vec<InstalledAppInfo> {
    let mut buf = vec![0u8; 16 * 1024];
    let mut desc = ShellOpDesc {
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: buf.len() as u64,
        ..ShellOpDesc::default()
    };
    let mut out = Vec::new();
    if syscall2(
        SYS_SHELL_OP,
        shell_op::LIST_INSTALLED_APPS,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) != 0
    {
        return out;
    }
    let n = (desc.out_len as usize).min(buf.len());
    if let Ok(txt) = core::str::from_utf8(&buf[..n]) {
        for line in txt.lines() {
            let mut it = line.split('|');
            if let (Some(p), Some(name), Some(icon)) = (it.next(), it.next(), it.next()) {
                let category = alloc::string::String::from(it.next().unwrap_or("Apps"));
                let description = alloc::string::String::from(it.next().unwrap_or(""));
                out.push(InstalledAppInfo {
                    path: alloc::string::String::from(p),
                    name: alloc::string::String::from(name),
                    icon: alloc::string::String::from(icon),
                    category,
                    description,
                });
            }
        }
    }
    out
}

pub fn shell_register_panel() -> bool {
    let mut desc = ShellOpDesc::default();
    syscall2(
        SYS_SHELL_OP,
        shell_op::REGISTER_SHELL,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) == 0
}

pub fn shell_get_state_raw() -> alloc::string::String {
    let mut buf = vec![0u8; 16 * 1024];
    let mut desc = ShellOpDesc {
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: buf.len() as u64,
        ..ShellOpDesc::default()
    };
    if syscall2(
        SYS_SHELL_OP,
        shell_op::GET_SHELL_STATE,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) != 0
    {
        return alloc::string::String::new();
    }
    let n = (desc.out_len as usize).min(buf.len());
    buf.truncate(n);
    alloc::string::String::from_utf8(buf).unwrap_or_default()
}

pub fn shell_set_regions(
    regions: &[ShellRegion],
    modal_open: bool,
    pointer_capture: bool,
) -> bool {
    let mut desc = ShellOpDesc {
        a: if modal_open { 1 } else { 0 },
        b: if pointer_capture { 1 } else { 0 },
        in_ptr: regions.as_ptr() as u64,
        in_len: regions.len() as u64,
        ..ShellOpDesc::default()
    };
    syscall2(
        SYS_SHELL_OP,
        shell_op::SET_REGIONS,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) == 0
}

pub fn shell_mutate(cmd: &str) -> bool {
    let mut desc = ShellOpDesc {
        in_ptr: cmd.as_ptr() as u64,
        in_len: cmd.len() as u64,
        ..ShellOpDesc::default()
    };
    syscall2(
        SYS_SHELL_OP,
        shell_op::SHELL_MUTATE,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) == 0
}

/// Spotlight file search inside active user's home directory (`(is_dir, full_path, name)`).
pub fn shell_search_files(query: &str) -> Vec<(bool, alloc::string::String, alloc::string::String)> {
    let mut buf = vec![0u8; 4096];
    let mut desc = ShellOpDesc {
        in_ptr: query.as_ptr() as u64,
        in_len: query.len() as u64,
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: buf.len() as u64,
        ..ShellOpDesc::default()
    };
    let mut out = Vec::new();
    if syscall2(
        SYS_SHELL_OP,
        shell_op::SEARCH_FILES,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) != 0
    {
        return out;
    }
    let n = (desc.out_len as usize).min(buf.len());
    if let Ok(txt) = core::str::from_utf8(&buf[..n]) {
        for line in txt.lines() {
            let mut it = line.split('|');
            if let (Some(kind), Some(path), Some(name)) = (it.next(), it.next(), it.next()) {
                out.push((
                    kind == "D",
                    alloc::string::String::from(path),
                    alloc::string::String::from(name),
                ));
            }
        }
    }
    out
}

pub fn shell_trigger_action(action_code: i32) -> bool {
    let mut desc = ShellOpDesc {
        a: action_code,
        ..ShellOpDesc::default()
    };
    syscall2(
        SYS_SHELL_OP,
        shell_op::TRIGGER_ACTION,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) == 0
}

/// Returns `true` if screen point `(screen_x, screen_y)` lies over any visible app window.
pub fn shell_has_window_at(screen_x: i32, screen_y: i32) -> bool {
    let mut desc = ShellOpDesc {
        a: screen_x,
        b: screen_y,
        ..ShellOpDesc::default()
    };
    if syscall2(
        SYS_SHELL_OP,
        shell_op::HIT_TEST_WINDOW,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) == 0
    {
        desc.a != 0
    } else {
        false
    }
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
