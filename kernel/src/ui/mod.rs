//! # Artan UI Graphical User Interface Subsystem (`kernel/src/ui/mod.rs`)
//!
//! Drives the main interrupt-driven (`sti; hlt`) event loop of the Artan UI
//! Desktop Environment with:
//! - Persistent `DesktopConfig` (Light/Dark theme, 3-mode panels, and VFS wallpapers),
//! - Frosted-glass Artan Start Menu + Wallpaper & Appearance Manager,
//! - Dynamic 3-control, 8-way resizable `WindowManager` + `DesktopApp` lifecycle,
//! - Fast `O(1)` cursor sprite restoration (`scene_cache`) & scanline diff blitter (`present_diff`).

pub mod animation;
pub mod apps;
pub mod boot_splash;
pub mod bridge;
pub mod compositor;
pub mod constants;
pub mod context_menu;
pub mod desktop;
pub mod dialog;
pub mod dock_preview;
pub mod effects;
pub mod file_assoc;
pub mod icons;
pub mod ipc;
pub mod lifecycle;
pub mod live_welcome;
pub mod lock_screen;
pub mod notifications;
pub mod osd;
pub mod panel;
pub mod shell_svc;
pub mod snap_flyout;
pub mod start_menu;
pub mod task_switcher;
pub mod theme;
pub mod window;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, AtomicU8, Ordering};

use artan_shared::FramebufferInfo;

use crate::arch;
use crate::drivers::{keyboard, mouse, timer};
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::task;
use crate::video;
use crate::ui::compositor::Compositor;
use crate::ui::desktop::{ArtanDesktop, TickDirty};
use crate::ui::lifecycle::{BuiltinAppKind, FocusTarget};
use crate::ui::panel::{DockAlignment, DockDisplayMode, DockWidthMode, PanelMode};
use crate::ui::start_menu::{
    LauncherDisplayMode, LauncherIconSize, LauncherSortMode, LauncherViewMode,
};
use crate::ui::theme::ThemeMode;
use crate::ui::window::WindowDiagnostic;

/// Pending wallpaper path requested from shell (`Some("")` resets procedural Artan UI backdrop).
static PENDING_WALLPAPER: IrqSpinLock<Option<String>> = IrqSpinLock::new(None);

/// Pending panel layout switch requested from shell (`panel top|bottom|both`).
static PENDING_PANEL_MODE: IrqSpinLock<Option<PanelMode>> = IrqSpinLock::new(None);

/// Pending floating panel toggle requested from shell (`panel float [on|off]`).
static PENDING_PANEL_FLOATING: IrqSpinLock<Option<bool>> = IrqSpinLock::new(None);

/// Pending Dockbar display mode switch requested from shell (`panel dock [icon|title]`).
static PENDING_DOCK_MODE: IrqSpinLock<Option<DockDisplayMode>> = IrqSpinLock::new(None);

/// Pending Dockbar width mode switch requested from shell (`panel dockwidth [full|content]`).
static PENDING_DOCK_WIDTH: IrqSpinLock<Option<DockWidthMode>> = IrqSpinLock::new(None);

/// Pending Dockbar alignment switch requested from shell (`panel dockalign [left|center|right]`).
static PENDING_DOCK_ALIGN: IrqSpinLock<Option<DockAlignment>> = IrqSpinLock::new(None);

/// Pending Light/Dark theme switch requested from shell (`theme light|dark|toggle`).
static PENDING_THEME_MODE: IrqSpinLock<Option<ThemeMode>> = IrqSpinLock::new(None);

/// Pending custom accent color update (`Some(Some(rgb24))` = custom, `Some(None)` = theme default).
static PENDING_ACCENT_COLOR: IrqSpinLock<Option<Option<u32>>> = IrqSpinLock::new(None);

/// Pending Start Menu toggle requested from shell (`start`).
static PENDING_START_TOGGLE: AtomicBool = AtomicBool::new(false);

/// Pending Start Menu explicit open/close & layout switches requested from shell (`start ...`).
#[derive(Clone, Copy)]
pub struct PendingLauncherUpdate {
    pub open: Option<bool>,
    pub display: Option<LauncherDisplayMode>,
    pub view: Option<LauncherViewMode>,
    pub sort: Option<LauncherSortMode>,
    pub icon_size: Option<LauncherIconSize>,
}

static PENDING_LAUNCHER_UPDATE: IrqSpinLock<Option<PendingLauncherUpdate>> = IrqSpinLock::new(None);

/// Pending Calendar popup toggle requested from shell (`calendar` / `takvim`).
static PENDING_CALENDAR_TOGGLE: AtomicBool = AtomicBool::new(false);

/// Pending Quick Settings popup toggle requested from shell (`quick` / `hizli`).
static PENDING_QUICK_TOGGLE: AtomicBool = AtomicBool::new(false);

/// Pending Quick Settings layout update `(fullscreen, columns)` requested from shell (`quick fullscreen|cols`).
static PENDING_QUICK_CONFIG: IrqSpinLock<Option<(Option<bool>, Option<u8>)>> = IrqSpinLock::new(None);

/// Pending Notification Center drawer toggle requested from shell (`notify toggle`).
static PENDING_NOTIFY_TOGGLE: AtomicBool = AtomicBool::new(false);

/// Pending Screenshot capture (`0=none`, `1=full`, `2=region`) requested from shell (`screenshot`).
static PENDING_SCREENSHOT: AtomicU8 = AtomicU8::new(0);

/// Pending request to open or focus `/System/Apps/capture.artapp` with optional args (`capture` / `video play`).
static PENDING_OPEN_CAPTURE: IrqSpinLock<Option<String>> = IrqSpinLock::new(None);

/// Pending display resolution switch requested from shell / Settings (`display mode WxH`).
static PENDING_DISPLAY_MODE: IrqSpinLock<Option<(u32, u32)>> = IrqSpinLock::new(None);

/// Pending DPI display scaling switch (`100`, `125`, `150`, `175`, `200`; `0` = none).
static PENDING_DISPLAY_SCALE: AtomicU16 = AtomicU16::new(0);

/// Pending built-in app window spawn requests from shell (`open terminal|filemanager|monitor|settings`).
static PENDING_APP_SPAWNS: IrqSpinLock<Vec<BuiltinAppKind>> = IrqSpinLock::new(Vec::new());

/// Flag set by shell `sync` to run `onSaveState` on all open desktop windows.
static PENDING_SAVE_STATES: AtomicBool = AtomicBool::new(false);

/// Pending Phase 9 modal dialog requested from shell or Ring 3 apps (`SYS_DIALOG::OPEN`).
static PENDING_DIALOG: IrqSpinLock<Option<(dialog::DialogRequest, Option<(u64, u32)>)>> =
    IrqSpinLock::new(None);

/// Pending single-instance window focus requests (`app_id`) queued by `spawn_artapp_from_vfs`.
static PENDING_FOCUS_APP: IrqSpinLock<Vec<String>> = IrqSpinLock::new(Vec::new());

/// Tracks whether the graphical Artan Desktop compositor loop is currently running.
static DESKTOP_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Returns `true` once the interactive Artan Desktop UI loop is running.
#[inline]
pub fn is_desktop_active() -> bool {
    DESKTOP_ACTIVE.load(Ordering::Acquire)
}

/// Pending Phase 10 Lock Screen request from shell (`lock`).
static PENDING_LOCK_SESSION: AtomicBool = AtomicBool::new(false);

/// Pending Switch User request from shell / Settings (`switchuser`).
static PENDING_SWITCH_USER: AtomicBool = AtomicBool::new(false);

/// Pending full Sign Out request from shell / Settings (`logout`).
static PENDING_SIGN_OUT: AtomicBool = AtomicBool::new(false);

/// Pending session reload after CLI `su <user>` switch.
static PENDING_SESSION_RELOAD: AtomicBool = AtomicBool::new(false);

/// Pending frosted Welcome Greeting transition after authenticating a new user session.
static PENDING_SESSION_WELCOME: AtomicBool = AtomicBool::new(false);

/// Flag requesting an immediate desktop redraw (e.g., live `.artloc` language change).
static PENDING_REDRAW: AtomicBool = AtomicBool::new(false);

/// Flag requesting persistence of updated per-surface Effects FX settings into `desktop.cfg`.
static PENDING_SAVE_EFFECTS: AtomicBool = AtomicBool::new(false);

/// Live lock-free mirrors for panel status capsule indicator visibility (persisted via `DesktopConfig`).
static PANEL_SHOW_KBD: AtomicBool = AtomicBool::new(false);
static PANEL_SHOW_BAT_PCT: AtomicBool = AtomicBool::new(true);
static PENDING_SAVE_PANEL_INDICATORS: AtomicBool = AtomicBool::new(false);

/// Flag requesting live transition into the Ring 0 Kernel Recovery Environment (`recovery`).
static PENDING_RECOVERY_ENTER: AtomicBool = AtomicBool::new(false);

/// Pending live Boot Splash / System Update / Welcome / Power preview mode (`1=boot`, `2=update`, `3=welcome`, `4=shutdown`, `5=reboot`).
static PENDING_BOOTSCREEN_PREVIEW: AtomicU8 = AtomicU8::new(0);

/// Pending graceful shutdown (`1`) or reboot (`2`) requested from shell (`shutdown` / `reboot`).
static PENDING_POWER_ACTION: AtomicU8 = AtomicU8::new(0);

/// Pending Virtual Workspace switch (`1..=4`, `0` = none) requested from shell (`ws <1-4>`).
static PENDING_WS_SWITCH: AtomicU8 = AtomicU8::new(0);

/// Pending move-focused-window-to-workspace (`1..=4`, `0` = none) requested from shell (`ws move <1-4>`).
static PENDING_WS_MOVE: AtomicU8 = AtomicU8::new(0);

/// Pending snap/restore/pin command for the focused window (`snap ...`).
#[derive(Clone, Copy)]
pub enum PendingSnapCmd {
    Zone(window::SnapZone),
    Restore,
    TogglePin,
}

static PENDING_SNAP_CMD: IrqSpinLock<Option<PendingSnapCmd>> = IrqSpinLock::new(None);

/// Active workspace snapshot readable from shell (`ws`).
static ACTIVE_WS_SNAPSHOT: AtomicU8 = AtomicU8::new(0);

// ============================================================================
// Lock-Free App-Launch & Background Activity Cursor Spinner Tracker
// ============================================================================

static DESKTOP_LOOP_ACTIVE: AtomicBool = AtomicBool::new(false);
static BUSY_UNTIL_TICK: AtomicU64 = AtomicU64::new(0);
static LAUNCHING_PID: AtomicU64 = AtomicU64::new(0);
static LAUNCHING_TIMEOUT_TICK: AtomicU64 = AtomicU64::new(0);
static ACTIVE_BG_OPS: AtomicU32 = AtomicU32::new(0);

#[inline]
fn extend_busy_until(target_tick: u64) {
    let mut cur = BUSY_UNTIL_TICK.load(Ordering::Relaxed);
    while target_tick > cur {
        match BUSY_UNTIL_TICK.compare_exchange_weak(
            cur,
            target_tick,
            Ordering::Release,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(actual) => cur = actual,
        }
    }
}

/// Signals that a Ring 3 application (`pid`) is starting up so the cursor displays a smooth
/// spinning ring (`CursorShape::AppStarting`) until its window appears (with a minimum visible pulse).
pub fn notify_app_launching(pid: u64) {
    if !DESKTOP_LOOP_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let now = timer::ticks();
    LAUNCHING_PID.store(pid, Ordering::Release);
    LAUNCHING_TIMEOUT_TICK.store(now.saturating_add(260), Ordering::Release);
    extend_busy_until(now.saturating_add(90));
}

/// Signals that `pid` has created its window, letting the spinning cursor finish smoothly.
pub fn notify_app_window_ready(pid: u64) {
    if LAUNCHING_PID.load(Ordering::Acquire) == pid {
        LAUNCHING_PID.store(0, Ordering::Release);
        let now = timer::ticks();
        let tail = now.saturating_add(35);
        let cur = BUSY_UNTIL_TICK.load(Ordering::Acquire);
        if cur > tail {
            let _ = BUSY_UNTIL_TICK.compare_exchange(cur, tail, Ordering::Release, Ordering::Relaxed);
        }
    }
}

/// Pulses the background-working cursor spinner for at least `duration_ms` milliseconds.
pub fn notify_background_busy(duration_ms: u64) {
    if !DESKTOP_LOOP_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let ticks = (duration_ms / 10).max(20);
    extend_busy_until(timer::ticks().saturating_add(ticks));
}

/// RAII guard that shows the animated busy cursor while a background kernel/syscall operation runs.
pub struct BusyGuard {
    active: bool,
}

impl BusyGuard {
    pub fn enter() -> Self {
        if DESKTOP_LOOP_ACTIVE.load(Ordering::Acquire) {
            ACTIVE_BG_OPS.fetch_add(1, Ordering::AcqRel);
            Self { active: true }
        } else {
            Self { active: false }
        }
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        if self.active {
            ACTIVE_BG_OPS.fetch_sub(1, Ordering::AcqRel);
            extend_busy_until(timer::ticks().saturating_add(35));
        }
    }
}

/// Returns `true` while an application is starting or a background task is active.
pub fn is_cursor_busy(now_ticks: u64) -> bool {
    if ACTIVE_BG_OPS.load(Ordering::Acquire) > 0 {
        return true;
    }
    if now_ticks < BUSY_UNTIL_TICK.load(Ordering::Acquire) {
        return true;
    }
    let pid = LAUNCHING_PID.load(Ordering::Acquire);
    if pid != 0 {
        if now_ticks < LAUNCHING_TIMEOUT_TICK.load(Ordering::Acquire) && task::is_pid_running(pid) {
            return true;
        }
        LAUNCHING_PID.store(0, Ordering::Release);
    }
    false
}

struct AsyncPngJob {
    pixels: Vec<u32>,
    rw: usize,
    rh: usize,
    fmt: artan_shared::PixelFormat,
}

static PENDING_PNG_JOBS: IrqSpinLock<Vec<AsyncPngJob>> = IrqSpinLock::new(Vec::new());
static PNG_WORKER_RUNNING: AtomicBool = AtomicBool::new(false);

fn enqueue_async_screenshot(
    pixels: Vec<u32>,
    rw: usize,
    rh: usize,
    fmt: artan_shared::PixelFormat,
) {
    {
        let mut q = PENDING_PNG_JOBS.lock();
        if q.len() < 4 {
            q.push(AsyncPngJob { pixels, rw, rh, fmt });
        } else {
            return;
        }
    }
    notify_background_busy(400);
    if PNG_WORKER_RUNNING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        let _ = task::spawn_kernel_thread("png_save", screenshot_worker_entry);
    }
}

fn screenshot_worker_entry() {
    let _busy = BusyGuard::enter();
    loop {
        let job_opt = {
            let mut q = PENDING_PNG_JOBS.lock();
            if q.is_empty() {
                PNG_WORKER_RUNNING.store(false, Ordering::Release);
                None
            } else {
                Some(q.remove(0))
            }
        };
        let Some(job) = job_opt else {
            break;
        };
        let cfg = video::output_config();
        let (img_bytes_opt, ext) = match cfg.image_format {
            artan_shared::capture_img_fmt::JPEG => (
                crate::image::jpeg_encode::encode_framebuffer_jpeg(
                    &job.pixels,
                    job.rw,
                    job.fmt,
                    0,
                    0,
                    job.rw,
                    job.rh,
                    job.rw,
                    cfg.jpeg_quality,
                )
                .map(|(b, _, _)| b),
                "jpg",
            ),
            artan_shared::capture_img_fmt::BMP => (
                crate::image::bmp::encode_framebuffer_bmp(
                    &job.pixels,
                    job.rw,
                    job.fmt,
                    0,
                    0,
                    job.rw,
                    job.rh,
                ),
                "bmp",
            ),
            _ => (
                crate::image::png_encode::encode_framebuffer_png(
                    &job.pixels,
                    job.rw,
                    job.fmt,
                    0,
                    0,
                    job.rw,
                    job.rh,
                ),
                "png",
            ),
        };
        let Some(img_bytes) = img_bytes_opt else {
            notifications::push(
                "Screenshot",
                &crate::i18n::tr("screenshot.failed_title", "Screenshot Failed"),
                "Could not encode screenshot image",
                notifications::NotifyTone::Error,
            );
            continue;
        };

        let home = crate::security::active_user().home_dir;
        let pic_dir = if cfg.image_dir.is_empty() {
            format!("{}/Pictures", home)
        } else {
            cfg.image_dir
        };
        video::ensure_dir_recursive(&pic_dir);
        let dt = crate::drivers::rtc::now_local();
        let mut out_path = format!(
            "{}/screenshot_{:04}{:02}{:02}_{:02}{:02}{:02}.{}",
            pic_dir, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, ext
        );
        if crate::fs::read_file(&out_path).is_ok() {
            for n in 1..=99u32 {
                let cand = format!(
                    "{}/screenshot_{:04}{:02}{:02}_{:02}{:02}{:02}_{}.{}",
                    pic_dir, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, n, ext
                );
                if crate::fs::read_file(&cand).is_err() {
                    out_path = cand;
                    break;
                }
            }
        }
        match crate::fs::write_file(&out_path, &img_bytes) {
            Ok(()) => {
                serial_println!(
                    "[SCREENSHOT] Saved '{}' ({} B, async).",
                    out_path,
                    img_bytes.len()
                );
                video::record_saved_file(&out_path, false);
                let short_label = out_path.rsplit('/').next().unwrap_or(&out_path);
                notifications::push(
                    "Pictures",
                    &crate::i18n::tr("screenshot.saved_title", "Screenshot Saved"),
                    &format!("{} ({} KiB)", short_label, (img_bytes.len() + 512) / 1024),
                    notifications::NotifyTone::Success,
                );
            }
            Err(err) => {
                serial_println!("[SCREENSHOT] Save failed '{}': {}", out_path, err);
                notifications::push(
                    "Screenshot",
                    &crate::i18n::tr("screenshot.failed_title", "Screenshot Failed"),
                    err,
                    notifications::NotifyTone::Error,
                );
            }
        }
        request_redraw();
    }
}

/// Pending `.artapp` desktop shortcuts created by the Artan App Installer (`SYS_INSTALL_APP`).
static PENDING_SHORTCUTS: IrqSpinLock<Vec<(String, String, icons::AppIcon, String)>> =
    IrqSpinLock::new(Vec::new());

/// Latest formatted window-manager diagnostic lines for shell `wm` / `windows` inspection.
static WINDOW_SNAPSHOT: IrqSpinLock<Vec<String>> = IrqSpinLock::new(Vec::new());

/// Latest active focus target summary (`"Desktop"` or `"Window#N"`).
static FOCUS_SUMMARY: IrqSpinLock<String> = IrqSpinLock::new(String::new());

/// Schedules an immediate full desktop redraw (used on live language/system state updates).
pub fn request_redraw() {
    PENDING_REDRAW.store(true, Ordering::Release);
}

/// Schedules persisting per-surface Effects FX settings into the active user's `desktop.cfg`.
pub fn request_save_effects() {
    PENDING_SAVE_EFFECTS.store(true, Ordering::Release);
}

/// Schedules a live handoff into the Ring 0 Kernel Recovery Environment (`Phase 15A`).
pub fn request_enter_recovery() {
    PENDING_RECOVERY_ENTER.store(true, Ordering::Release);
}

/// Schedules a live preview of Boot (`1`), Update (`2`), Welcome (`3`), Shutdown (`4`), or Reboot (`5`).
pub fn request_bootscreen_preview(mode: u8) {
    PENDING_BOOTSCREEN_PREVIEW.store(mode, Ordering::Release);
}

/// Schedules a live hardware display resolution switch (`Phase 16D`, e.g. `1600x900` or `1920x1080`).
pub fn request_display_mode(width: u32, height: u32) {
    *PENDING_DISPLAY_MODE.lock() = Some((width, height));
}

/// Schedules a live DPI display scaling change (`100`, `125`, `150`, `175`, or `200` percent).
pub fn request_display_scale(pct: u16) {
    PENDING_DISPLAY_SCALE.store(
        crate::drivers::display::normalize_scale_pct(pct),
        Ordering::Release,
    );
}

/// Schedules a clean desktop shutdown (`save_all_states` -> `"Shutting down..."` -> ACPI power-off).
pub fn request_power_shutdown() {
    PENDING_POWER_ACTION.store(1, Ordering::Release);
}

/// Schedules a clean desktop reboot (`save_all_states` -> `"Restarting..."` -> hardware reset).
pub fn request_power_reboot() {
    PENDING_POWER_ACTION.store(2, Ordering::Release);
}

/// Schedules a live & persistent desktop wallpaper update (`None` = procedural Artan UI, `Some(path)` = VFS image).
pub fn request_wallpaper_change(path: Option<&str>) {
    let mut slot = PENDING_WALLPAPER.lock();
    *slot = Some(match path {
        Some(p) => String::from(p),
        None => String::new(),
    });
}

/// Peeks at any queued wallpaper change not yet flushed to `DesktopConfig` (`Some(None)` = procedural).
pub fn pending_wallpaper_override() -> Option<Option<String>> {
    let slot = PENDING_WALLPAPER.lock();
    slot.as_ref().map(|s| {
        if s.is_empty() {
            None
        } else {
            Some(s.clone())
        }
    })
}

/// Peeks at any queued theme mode switch not yet drained by the compositor loop.
pub fn pending_theme_mode_override() -> Option<ThemeMode> {
    *PENDING_THEME_MODE.lock()
}

/// Peeks at any queued custom accent color update not yet drained by the compositor loop.
pub fn pending_accent_override() -> Option<Option<u32>> {
    *PENDING_ACCENT_COLOR.lock()
}

/// Peeks at any queued panel layout switch not yet drained by the compositor loop.
pub fn pending_panel_mode_override() -> Option<PanelMode> {
    *PENDING_PANEL_MODE.lock()
}

/// Peeks at any queued floating panel toggle not yet drained by the compositor loop.
pub fn pending_panel_floating_override() -> Option<bool> {
    *PENDING_PANEL_FLOATING.lock()
}

/// Peeks at any queued Dockbar display mode switch not yet drained by the compositor loop.
pub fn pending_dock_mode_override() -> Option<DockDisplayMode> {
    *PENDING_DOCK_MODE.lock()
}

/// Peeks at any queued Dockbar width mode switch not yet drained by the compositor loop.
pub fn pending_dock_width_override() -> Option<DockWidthMode> {
    *PENDING_DOCK_WIDTH.lock()
}

/// Peeks at any queued Dockbar alignment switch not yet drained by the compositor loop.
pub fn pending_dock_align_override() -> Option<DockAlignment> {
    *PENDING_DOCK_ALIGN.lock()
}

/// Peeks at any queued Quick Settings layout change not yet drained by the compositor loop.
pub fn pending_quick_config_override() -> Option<(Option<bool>, Option<u8>)> {
    *PENDING_QUICK_CONFIG.lock()
}

/// Peeks at any queued DPI display scaling change not yet drained by the compositor loop.
pub fn pending_display_scale_override() -> Option<u16> {
    let v = PENDING_DISPLAY_SCALE.load(Ordering::Acquire);
    if v == 0 { None } else { Some(v) }
}

/// Peeks at any queued Start Launcher layout update not yet drained by the compositor loop.
pub fn pending_launcher_override() -> Option<PendingLauncherUpdate> {
    *PENDING_LAUNCHER_UPDATE.lock()
}

/// Schedules a live & persistent panel layout switch (`TopOnly`, `BottomOnly`, `TopAndBottom`).
pub fn request_panel_mode(mode: PanelMode) {
    *PENDING_PANEL_MODE.lock() = Some(mode);
}

/// Schedules toggling floating inset panel mode (`true` = floating with margins, `false` = edge-docked).
pub fn request_panel_floating(floating: bool) {
    *PENDING_PANEL_FLOATING.lock() = Some(floating);
}

/// Schedules switching Dockbar display mode (`IconAndTitle` vs `IconOnly`).
pub fn request_dock_mode(mode: DockDisplayMode) {
    *PENDING_DOCK_MODE.lock() = Some(mode);
}

/// Schedules switching Dockbar width mode (`FullWidth` vs `ContentWidth`).
pub fn request_dock_width(mode: DockWidthMode) {
    *PENDING_DOCK_WIDTH.lock() = Some(mode);
}

/// Schedules switching Dockbar alignment (`Left`, `Center`, `Right`).
pub fn request_dock_align(align: DockAlignment) {
    *PENDING_DOCK_ALIGN.lock() = Some(align);
}

/// Schedules a live & persistent system theme switch (`ThemeMode::Dark` vs `ThemeMode::Light`).
pub fn request_theme_mode(mode: ThemeMode) {
    *PENDING_THEME_MODE.lock() = Some(mode);
}

/// Schedules toggling the Artan Start Menu overlay.
pub fn request_toggle_start_menu() {
    PENDING_START_TOGGLE.store(true, Ordering::Relaxed);
}

/// Schedules explicit Start Menu open/close and/or layout mode changes (`start ...`).
pub fn request_launcher_update(upd: PendingLauncherUpdate) {
    let mut slot = PENDING_LAUNCHER_UPDATE.lock();
    match slot.as_mut() {
        Some(existing) => {
            if upd.open.is_some() {
                existing.open = upd.open;
            }
            if upd.display.is_some() {
                existing.display = upd.display;
            }
            if upd.view.is_some() {
                existing.view = upd.view;
            }
            if upd.sort.is_some() {
                existing.sort = upd.sort;
            }
            if upd.icon_size.is_some() {
                existing.icon_size = upd.icon_size;
            }
        }
        None => {
            *slot = Some(upd);
        }
    }
}

/// Schedules toggling the Artan frosted Calendar popup.
pub fn request_toggle_calendar() {
    PENDING_CALENDAR_TOGGLE.store(true, Ordering::Relaxed);
}

/// Schedules toggling the Artan frosted Quick Settings Control Center popup.
pub fn request_toggle_quick_settings() {
    PENDING_QUICK_TOGGLE.store(true, Ordering::Relaxed);
}

/// Schedules updating Quick Settings panel height (`fullscreen`) and tile grid `columns` (`1..=3`).
pub fn request_quick_config(fullscreen: Option<bool>, columns: Option<u8>) {
    let mut slot = PENDING_QUICK_CONFIG.lock();
    match slot.as_mut() {
        Some((fs, cols)) => {
            if fullscreen.is_some() {
                *fs = fullscreen;
            }
            if columns.is_some() {
                *cols = columns;
            }
        }
        None => {
            *slot = Some((fullscreen, columns));
        }
    }
}

/// Schedules toggling the Phase 17B Notification Center drawer.
pub fn request_toggle_notifications() {
    PENDING_NOTIFY_TOGGLE.store(true, Ordering::Relaxed);
}

/// Schedules a Phase 17D PNG screenshot (`region=false` = full screen, `region=true` = interactive drag).
pub fn request_screenshot(region: bool) {
    PENDING_SCREENSHOT.store(if region { 2 } else { 1 }, Ordering::Release);
}

/// Schedules opening or focusing `/System/Apps/capture.artapp` with optional arguments (`""`, `"--region"`, or video path).
pub fn request_open_capture(args: &str) {
    *PENDING_OPEN_CAPTURE.lock() = Some(String::from(args));
}

/// Schedules spawning a new window hosting `kind` (`open <app>`).
pub fn request_spawn_app(kind: BuiltinAppKind) {
    PENDING_APP_SPAWNS.lock().push(kind);
}

/// Requests invoking `onSaveState` across all open windows on the next UI tick.
pub fn request_save_all_states() {
    PENDING_SAVE_STATES.store(true, Ordering::Relaxed);
}

/// Schedules focusing/restoring an already-open single-instance application window by `app_id`.
pub fn request_focus_app(app_id: &str) {
    if !app_id.is_empty() {
        PENDING_FOCUS_APP.lock().push(String::from(app_id));
    }
}

/// Schedules opening an Artan UI modal dialog on `Layer 5` (Phase 9).
pub fn request_dialog(req: dialog::DialogRequest) {
    *PENDING_DIALOG.lock() = Some((req, None));
}

/// Schedules opening a native System Dialog on behalf of Ring 3 window `win_handle`.
pub fn request_remote_dialog(req: dialog::DialogRequest, win_handle: u64, user_tag: u32) {
    *PENDING_DIALOG.lock() = Some((req, Some((win_handle, user_tag))));
}

/// Schedules a live custom accent color update (`None` resets to theme default).
pub fn request_accent_color(rgb: Option<u32>) {
    *PENDING_ACCENT_COLOR.lock() = Some(rgb);
}

/// Schedules adding a desktop shortcut for a newly installed `.artapp` package.
pub fn request_add_artapp_shortcut(id: String, label: String, icon: icons::AppIcon, path: String) {
    PENDING_SHORTCUTS.lock().push((id, label, icon, path));
}

/// Schedules locking the desktop session behind the wallpaper-only Lock Screen.
pub fn request_lock_session() {
    PENDING_LOCK_SESSION.store(true, Ordering::Release);
}

/// Schedules opening the Switch User prompt on the full-screen Lock Screen.
pub fn request_switch_user() {
    PENDING_SWITCH_USER.store(true, Ordering::Release);
}

/// Schedules signing out the current user session (closes all apps -> full-screen Sign-In screen).
pub fn request_sign_out() {
    PENDING_SIGN_OUT.store(true, Ordering::Release);
}

/// Schedules reloading per-user desktop configuration after a CLI `su` account switch.
pub fn request_session_reload() {
    PENDING_SESSION_RELOAD.store(true, Ordering::Release);
}

/// Schedules displaying the Artan OS frosted Welcome Greeting Screen for a newly signed-in session.
pub fn request_session_welcome() {
    PENDING_SESSION_WELCOME.store(true, Ordering::Release);
}

/// Schedules switching active Virtual Workspace (`0..4`) from shell (`ws <1-4>`).
pub fn request_switch_workspace(ws: u8) {
    PENDING_WS_SWITCH.store(ws.min(3) + 1, Ordering::Release);
}

/// Returns whether the keyboard layout badge is visible in the panel status capsule.
#[inline]
pub fn panel_show_kbd() -> bool {
    PANEL_SHOW_KBD.load(Ordering::Acquire)
}

/// Returns whether the battery percentage text is visible in the panel status capsule.
#[inline]
pub fn panel_show_battery_pct() -> bool {
    PANEL_SHOW_BAT_PCT.load(Ordering::Acquire)
}

/// Synchronizes live panel indicator atomics from a freshly loaded `DesktopConfig` without re-saving.
pub fn sync_panel_indicators_from_config(show_kbd: bool, show_bat_pct: bool) {
    PANEL_SHOW_KBD.store(show_kbd, Ordering::Release);
    PANEL_SHOW_BAT_PCT.store(show_bat_pct, Ordering::Release);
}

/// Immediately updates panel keyboard indicator visibility, notifies the shell, and queues persistence.
pub fn set_panel_show_kbd(show: bool) {
    PANEL_SHOW_KBD.store(show, Ordering::Release);
    PENDING_SAVE_PANEL_INDICATORS.store(true, Ordering::Release);
    shell_svc::notify_panel_state_changed();
    request_redraw();
}

/// Immediately updates panel battery percentage visibility, notifies the shell, and queues persistence.
pub fn set_panel_show_battery_pct(show: bool) {
    PANEL_SHOW_BAT_PCT.store(show, Ordering::Release);
    PENDING_SAVE_PANEL_INDICATORS.store(true, Ordering::Release);
    shell_svc::notify_panel_state_changed();
    request_redraw();
}

/// Schedules moving the focused window to Virtual Workspace (`0..4`) from shell (`ws move <1-4>`).
pub fn request_move_focused_workspace(ws: u8) {
    PENDING_WS_MOVE.store(ws.min(3) + 1, Ordering::Release);
}

/// Schedules snapping, restoring, or toggling Always-on-Top on the focused window (`snap ...`).
pub fn request_snap_cmd(cmd: PendingSnapCmd) {
    *PENDING_SNAP_CMD.lock() = Some(cmd);
}

/// Returns the active Virtual Workspace index (`0..4`) cached for shell diagnostics.
pub fn active_workspace_index() -> u8 {
    ACTIVE_WS_SNAPSHOT.load(Ordering::Relaxed)
}

/// Returns a formatted snapshot of all currently open windows for the `wm` / `windows` shell command.
pub fn window_snapshot_lines() -> Vec<String> {
    WINDOW_SNAPSHOT.lock().clone()
}

/// Returns a short description of the currently focused surface (`"Desktop"` vs `"Window#1"`).
pub fn focus_summary() -> String {
    let s = FOCUS_SUMMARY.lock().clone();
    if s.is_empty() {
        String::from("Desktop")
    } else {
        s
    }
}

fn publish_window_snapshot(diags: &[WindowDiagnostic], focus: FocusTarget) {
    let mut lines = Vec::with_capacity(diags.len());
    for d in diags {
        let pin_tag = if d.always_on_top { " [PIN]" } else { "" };
        let snap_tag = match d.snap_zone {
            Some(z) => format!(" [{}]", z.label()),
            None => String::new(),
        };
        lines.push(format!(
            "  #{:<2} [WS{}] {:<15} ({:>4},{:>3} {:>3}x{:<3}) {:<9} {}{}{}",
            d.id,
            d.workspace + 1,
            d.title,
            d.rect.x,
            d.rect.y,
            d.rect.w,
            d.rect.h,
            d.win_state.as_str(),
            d.app_state.as_str(),
            pin_tag,
            snap_tag
        ));
    }
    *WINDOW_SNAPSHOT.lock() = lines;
    *FOCUS_SUMMARY.lock() = match focus {
        FocusTarget::Desktop => String::from("Desktop"),
        FocusTarget::Window(id) => format!("Window#{}", id),
    };
}

fn apply_shell_ui_requests(desktop: &mut ArtanDesktop, comp: &mut Compositor) -> bool {
    let mut dirty = false;

    if let Some(req) = PENDING_WALLPAPER.lock().take() {
        if req.is_empty() {
            desktop.set_wallpaper(None);
        } else {
            desktop.set_wallpaper(Some(req));
        }
        dirty = true;
    }

    if let Some(tmode) = PENDING_THEME_MODE.lock().take() {
        desktop.set_theme_mode(tmode, comp.has_custom_wallpaper());
        dirty = true;
    }

    if let Some(pmode) = PENDING_PANEL_MODE.lock().take() {
        desktop.set_panel_mode(pmode);
        dirty = true;
    }

    if let Some(pfloat) = PENDING_PANEL_FLOATING.lock().take() {
        desktop.set_panel_floating(pfloat);
        dirty = true;
    }

    if let Some(dmode) = PENDING_DOCK_MODE.lock().take() {
        desktop.set_dock_display_mode(dmode);
        dirty = true;
    }

    if let Some(dw) = PENDING_DOCK_WIDTH.lock().take() {
        desktop.set_dock_width_mode(dw);
        dirty = true;
    }

    if let Some(da) = PENDING_DOCK_ALIGN.lock().take() {
        desktop.set_dock_alignment(da);
        dirty = true;
    }

    if PENDING_START_TOGGLE.swap(false, Ordering::Relaxed) {
        desktop.toggle_start_menu();
        dirty = true;
    }

    if let Some(upd) = PENDING_LAUNCHER_UPDATE.lock().take() {
        let mut cfg = desktop.launcher_config();
        let mut changed = false;
        if let Some(d) = upd.display {
            cfg.display = d;
            changed = true;
        }
        if let Some(v) = upd.view {
            cfg.view = v;
            changed = true;
        }
        if let Some(s) = upd.sort {
            cfg.sort = s;
            changed = true;
        }
        if let Some(sz) = upd.icon_size {
            cfg.icon_size = sz;
            changed = true;
        }
        if changed {
            desktop.set_launcher_config(cfg);
            dirty = true;
        }
        if let Some(open) = upd.open {
            desktop.set_start_menu_open(open);
            dirty = true;
        }
    }

    if PENDING_CALENDAR_TOGGLE.swap(false, Ordering::Relaxed) {
        desktop.toggle_calendar_popup();
        dirty = true;
    }

    if PENDING_QUICK_TOGGLE.swap(false, Ordering::Relaxed) {
        desktop.toggle_quick_settings();
        dirty = true;
    }

    if let Some((qs_fs, qs_cols)) = PENDING_QUICK_CONFIG.lock().take() {
        desktop.set_quick_settings_config(qs_fs, qs_cols);
        dirty = true;
    }

    if PENDING_NOTIFY_TOGGLE.swap(false, Ordering::Relaxed) {
        desktop.toggle_notifications();
        dirty = true;
    }

    let ss_req = PENDING_SCREENSHOT.swap(0, Ordering::AcqRel);
    if ss_req == 1 {
        desktop.request_screenshot(false);
        dirty = true;
    } else if ss_req == 2 {
        desktop.request_screenshot(true);
        dirty = true;
    }

    if let Some(cap_args) = PENDING_OPEN_CAPTURE.lock().take() {
        desktop.open_capture_app(&cap_args);
        dirty = true;
    }

    let spawns: Vec<BuiltinAppKind> = {
        let mut q = PENDING_APP_SPAWNS.lock();
        if q.is_empty() {
            Vec::new()
        } else {
            core::mem::take(&mut *q)
        }
    };
    for kind in spawns {
        desktop.spawn_builtin(kind);
        dirty = true;
    }

    if PENDING_SAVE_STATES.swap(false, Ordering::Relaxed) {
        desktop.save_all_states();
    }

    if let Some((req, remote)) = PENDING_DIALOG.lock().take() {
        if let Some((handle, user_tag)) = remote {
            desktop.show_remote_dialog(req, handle, user_tag);
        } else {
            desktop.show_dialog(req);
        }
        dirty = true;
    }

    let focus_apps: Vec<String> = {
        let mut q = PENDING_FOCUS_APP.lock();
        if q.is_empty() {
            Vec::new()
        } else {
            core::mem::take(&mut *q)
        }
    };
    for app_id in focus_apps {
        if desktop.focus_app_by_id(&app_id) {
            dirty = true;
        }
    }

    if let Some(accent) = PENDING_ACCENT_COLOR.lock().take() {
        desktop.set_accent_color(accent);
        dirty = true;
    }

    if PENDING_LOCK_SESSION.swap(false, Ordering::AcqRel) {
        desktop.lock_session();
        dirty = true;
    }

    if PENDING_SWITCH_USER.swap(false, Ordering::AcqRel) {
        desktop.switch_user_session();
        dirty = true;
    }

    if PENDING_SIGN_OUT.swap(false, Ordering::AcqRel) {
        desktop.sign_out_session();
        dirty = true;
    }

    if PENDING_SESSION_RELOAD.swap(false, Ordering::AcqRel) {
        desktop.reload_session_for_active_user(false);
        dirty = true;
    }

    if PENDING_SAVE_EFFECTS.swap(false, Ordering::AcqRel) {
        desktop.sync_and_save_effects();
        dirty = true;
    }

    if PENDING_SAVE_PANEL_INDICATORS.swap(false, Ordering::AcqRel) {
        desktop.sync_and_save_panel_indicators();
        dirty = true;
    }

    if PENDING_REDRAW.swap(false, Ordering::AcqRel) {
        dirty = true;
    }

    let ws_sw = PENDING_WS_SWITCH.swap(0, Ordering::AcqRel);
    if ws_sw > 0 {
        desktop.switch_workspace(ws_sw - 1);
        dirty = true;
    }

    let ws_mv = PENDING_WS_MOVE.swap(0, Ordering::AcqRel);
    if ws_mv > 0 {
        desktop.move_focused_to_workspace(ws_mv - 1, true);
        dirty = true;
    }

    if let Some(cmd) = PENDING_SNAP_CMD.lock().take() {
        let changed = match cmd {
            PendingSnapCmd::Zone(z) => desktop.apply_snap_to_focused(Some(z), false),
            PendingSnapCmd::Restore => desktop.apply_snap_to_focused(None, false),
            PendingSnapCmd::TogglePin => desktop.apply_snap_to_focused(None, true),
        };
        if changed {
            dirty = true;
        }
    }
    ACTIVE_WS_SNAPSHOT.store(desktop.active_workspace(), Ordering::Relaxed);

    let shortcuts = {
        let mut q = PENDING_SHORTCUTS.lock();
        if q.is_empty() {
            Vec::new()
        } else {
            core::mem::take(&mut *q)
        }
    };
    for (id, label, icon, path) in shortcuts {
        desktop.add_artapp_shortcut(id, label, icon, path);
        dirty = true;
    }

    if desktop.sync_compositor(comp) {
        dirty = true;
    }

    dirty
}

/// Launches the Artan UI graphical desktop environment and enters the main UI loop.
pub fn run_desktop(mut fb_info: FramebufferInfo) -> ! {
    // Register Ring 0 kernel runtime bridge for the unified `artan-ui` framework.
    bridge::init_runtime();

    // Apply saved preferred resolution on startup if hardware modesetting is available.
    if !crate::recovery::is_safe_mode() && crate::drivers::display::supports_modesetting() {
        if let Some((pw, ph)) = crate::drivers::display::saved_preferred_mode() {
            if pw != fb_info.width || ph != fb_info.height {
                if let Ok(new_fb) = crate::drivers::display::set_mode(pw, ph) {
                    fb_info = new_fb;
                }
            }
        }
    }

    let (log_w, log_h) = crate::drivers::display::logical_dimensions(fb_info.width, fb_info.height);
    mouse::set_bounds(log_w, log_h);

    let mut desktop = ArtanDesktop::new(log_w as i32, log_h as i32);
    let mut comp = Compositor::new(fb_info, desktop.theme_mode());
    let _ = desktop.sync_compositor(&mut comp);
    publish_window_snapshot(&desktop.diagnostics(), desktop.focus_target());

    // Render initial desktop frame immediately prior to enabling interrupts.
    let initial_mouse = mouse::state();
    let initial_shape = desktop.cursor_shape_at(initial_mouse.x, initial_mouse.y);
    desktop.render_scene(&mut comp, timer::ticks());
    comp.commit_scene_and_draw_cursor(initial_mouse.x, initial_mouse.y, initial_shape);
    comp.present_diff();

    let mut prev_cx = initial_mouse.x;
    let mut prev_cy = initial_mouse.y;
    let mut prev_shape = initial_shape;

    DESKTOP_LOOP_ACTIVE.store(true, Ordering::Release);
    arch::enable_interrupts();
    serial_println!(
        "[UI] Artan UI Desktop active ({}x{}, StartMenu + DualTheme + Animations).",
        fb_info.width,
        fb_info.height
    );

    let mut last_periodic_tick = 0u64;
    let mut last_scene_tick = 0u64;
    let mut last_cursor_anim_tick = 0u64;
    let mut last_usb_hotplug_tick = 0u64;
    let mut deferred_drag_dirty = false;
    let mut was_animating = false;
    DESKTOP_ACTIVE.store(true, Ordering::Release);

    loop {
        task::reap_zombies();

        // Phase 15A: Live handoff to Ring 0 Kernel Recovery Environment when requested (`recovery` / Settings).
        if PENDING_RECOVERY_ENTER.swap(false, Ordering::AcqRel) {
            let outcome = crate::recovery::run_environment(fb_info);
            if outcome == crate::recovery::RecoveryOutcome::SafeDesktop {
                desktop.apply_safe_mode_live();
            }
            let _ = desktop.sync_compositor(&mut comp);
            comp.invalidate_shadow();
            let cur = mouse::state();
            let cur_shape = desktop.cursor_shape_at(cur.x, cur.y);
            desktop.render_scene(&mut comp, timer::ticks());
            comp.commit_scene_and_draw_cursor(cur.x, cur.y, cur_shape);
            comp.present_diff();
            prev_cx = cur.x;
            prev_cy = cur.y;
            prev_shape = cur_shape;
            last_scene_tick = timer::ticks();
            continue;
        }

        // Graceful shell-requested shutdown / reboot executed cleanly on PID 0 with full timer interrupts.
        let pwr_act = PENDING_POWER_ACTION.swap(0, Ordering::AcqRel);
        if pwr_act == 1 {
            desktop.save_all_states();
            arch::power::shutdown();
        } else if pwr_act == 2 {
            desktop.save_all_states();
            arch::power::reboot();
        }

        // Phase 16D: Apply runtime hardware display resolution switch cleanly (`display mode WxH`).
        if let Some((req_w, req_h)) = PENDING_DISPLAY_MODE.lock().take() {
            match crate::drivers::display::set_mode(req_w, req_h) {
                Ok(new_fb) => {
                    fb_info = new_fb;
                    let (lw, lh) = crate::drivers::display::logical_dimensions(fb_info.width, fb_info.height);
                    mouse::set_bounds(lw, lh);
                    comp.resize(fb_info, desktop.theme_mode());
                    desktop.resize(lw as i32, lh as i32, &mut comp);
                    notifications::push(
                        "Display",
                        "Display Resolution Updated",
                        &format!("{}x{} @ 60Hz", fb_info.width, fb_info.height),
                        notifications::NotifyTone::Success,
                    );
                    let cur = mouse::state();
                    let cur_shape = desktop.cursor_shape_at(cur.x, cur.y);
                    desktop.render_scene(&mut comp, timer::ticks());
                    comp.commit_scene_and_draw_cursor(cur.x, cur.y, cur_shape);
                    comp.present_diff();
                    prev_cx = cur.x;
                    prev_cy = cur.y;
                    prev_shape = cur_shape;
                    last_scene_tick = timer::ticks();
                    continue;
                }
                Err(err) => {
                    notifications::push(
                        "Display",
                        "Display Modeset Failed",
                        err,
                        notifications::NotifyTone::Error,
                    );
                }
            }
        }

        // Apply live DPI display scaling change (`display scale 100|125|150|175|200`).
        let req_scale = PENDING_DISPLAY_SCALE.swap(0, Ordering::AcqRel);
        if req_scale != 0 {
            let applied = crate::drivers::display::set_scale_pct(req_scale);
            let (lw, lh) = crate::drivers::display::logical_dimensions(fb_info.width, fb_info.height);
            mouse::set_bounds(lw, lh);
            comp.resize(fb_info, desktop.theme_mode());
            desktop.resize(lw as i32, lh as i32, &mut comp);
            notifications::push(
                "Display",
                "Display Scaling Updated",
                &format!("{}% ({}x{} logical)", applied, lw, lh),
                notifications::NotifyTone::Success,
            );
            let cur = mouse::state();
            let cur_shape = desktop.cursor_shape_at(cur.x, cur.y);
            desktop.render_scene(&mut comp, timer::ticks());
            comp.commit_scene_and_draw_cursor(cur.x, cur.y, cur_shape);
            comp.present_diff();
            prev_cx = cur.x;
            prev_cy = cur.y;
            prev_shape = cur_shape;
            last_scene_tick = timer::ticks();
            continue;
        }

        // Phase 15B: Live preview of Boot Splash, System Update screen, Welcome, or Power screens (`bootscreen`).
        let preview_mode = PENDING_BOOTSCREEN_PREVIEW.swap(0, Ordering::AcqRel);
        if preview_mode != 0 {
            boot_splash::run_live_preview(fb_info, preview_mode);
            comp.invalidate_shadow();
            let cur = mouse::state();
            let cur_shape = desktop.cursor_shape_at(cur.x, cur.y);
            desktop.render_scene(&mut comp, timer::ticks());
            comp.commit_scene_and_draw_cursor(cur.x, cur.y, cur_shape);
            comp.present_diff();
            prev_cx = cur.x;
            prev_cy = cur.y;
            prev_shape = cur_shape;
            last_scene_tick = timer::ticks();
            continue;
        }

        let mut scene_dirty = false;
        let mut cursor_moved = false;
        let now_ticks = timer::ticks();

        // 1. Apply pending shell / UI requests and compositor wallpaper syncs.
        if apply_shell_ui_requests(&mut desktop, &mut comp) {
            scene_dirty = true;
        }
        if notifications::take_dirty() {
            shell_svc::notify_panel_state_changed();
            scene_dirty = true;
        }

        // 1b. Poll Ring 3 application crash reports, persist logs to `/Data/Logs/crashes/`, and show UI dialog.
        if let Some(report) = crate::crash::poll_pending_crash() {
            desktop.on_app_crash(report);
            scene_dirty = true;
        }

        // 1c. Spawn any newly created Ring 3 GUI windows (`SYS_WIN_CREATE`).
        for pending in ipc::take_pending_spawns() {
            desktop.spawn_remote_window(pending);
            publish_window_snapshot(&desktop.diagnostics(), desktop.focus_target());
            scene_dirty = true;
        }

        // 1c-2. Process Ring 3 `SYS_WIN_CTL` window actions (free-area drag, CSD minimize/maximize/close/menu).
        let ctl_reqs = ipc::take_pending_win_ctl();
        if !ctl_reqs.is_empty() {
            let cur_m = mouse::state();
            for req in ctl_reqs {
                if desktop.handle_win_ctl(req, cur_m) {
                    scene_dirty = true;
                }
            }
            if scene_dirty {
                publish_window_snapshot(&desktop.diagnostics(), desktop.focus_target());
            }
        }
        if ipc::take_cursor_flag() {
            cursor_moved = true;
        }

        // 1d. Fast-path frame sync whenever a Ring 3 GUI app or Hybrid Desktop Shell presents / emits actions.
        if ipc::take_present_flag() || shell_svc::has_pending_actions() {
            if desktop.handle_tick(now_ticks) {
                scene_dirty = true;
            }
        }

        // 2. Ring 3 `terminal.artapp` drains `task::take_console_output()` via `SYS_POLL_CONSOLE`.

        // 2b. Poll USB 3.x xHCI Event Ring & drain async hot-plug USB Mass Storage mounts (every 250ms).
        crate::drivers::usb_xhci::poll();
        if now_ticks.saturating_sub(last_usb_hotplug_tick) >= 25 {
            last_usb_hotplug_tick = now_ticks;
            if crate::fs::poll_hotplug_usb_mounts() {
                scene_dirty = true;
            }
        }

        // 3. Process all queued PS/2 & USB HID keyboard events.
        while let Some(ch) = keyboard::pop_char() {
            if desktop.handle_key(ch) {
                scene_dirty = true;
            }
            if ch == '\n' {
                if apply_shell_ui_requests(&mut desktop, &mut comp) {
                    scene_dirty = true;
                }
                publish_window_snapshot(&desktop.diagnostics(), desktop.focus_target());
            }
        }

        // 4. Process all queued PS/2 mouse motion, Start Menu clicks, resizing, and desktop focus.
        let mut mouse_scene_dirty = false;
        while let Some(mstate) = mouse::pop_event() {
            if desktop.handle_mouse(mstate, now_ticks) {
                mouse_scene_dirty = true;
            }
            cursor_moved = true;
        }

        if desktop.sync_compositor(&mut comp) {
            mouse_scene_dirty = true;
        }

        if mouse_scene_dirty {
            publish_window_snapshot(&desktop.diagnostics(), desktop.focus_target());
            if desktop.is_dragging() && now_ticks.saturating_sub(last_scene_tick) < 1 {
                deferred_drag_dirty = true;
            } else {
                scene_dirty = true;
                deferred_drag_dirty = false;
            }
        }
        if deferred_drag_dirty && now_ticks.saturating_sub(last_scene_tick) >= 1 {
            scene_dirty = true;
            deferred_drag_dirty = false;
        }

        // 5. Poll periodic `100 ms` state first (may start dock-preview or app animations), then
        //    advance smooth 60–100 FPS (`10 ms`) animations and ALWAYS render one final settled
        //    frame (`t = 1.0`) when animations transition `active -> settled` so closing context
        //    menus, popups, dialogs, hover fades, and window ghosts vanish cleanly!
        if now_ticks.saturating_sub(last_periodic_tick) >= 10 {
            last_periodic_tick = now_ticks;
            match desktop.handle_tick_kind(now_ticks) {
                TickDirty::Full => scene_dirty = true,
                TickDirty::None => {}
            }
        }

        let animating_now = desktop.has_active_animations(now_ticks);
        if animating_now && now_ticks.saturating_sub(last_scene_tick) >= 1 {
            scene_dirty = true;
        } else if !animating_now && was_animating {
            scene_dirty = true;
        }
        was_animating = animating_now;

        // Flicker-free Welcome Greeting transition immediately after authenticating a new user session.
        if PENDING_SESSION_WELCOME.swap(false, Ordering::AcqRel) {
            boot_splash::show_session_welcome(fb_info);
            let _ = desktop.sync_compositor(&mut comp);
            comp.invalidate_shadow();
            let cur = mouse::state();
            let cur_shape = desktop.cursor_shape_at(cur.x, cur.y);
            desktop.render_scene(&mut comp, timer::ticks());
            comp.commit_scene_and_draw_cursor(cur.x, cur.y, cur_shape);
            comp.present_diff();
            prev_cx = cur.x;
            prev_cy = cur.y;
            prev_shape = cur_shape;
            last_scene_tick = timer::ticks();
            continue;
        }

        // Execute pending Capture Service commands (`SYS_CAPTURE_CTL`, Top Bar `● REC`, or `screenshot` CLI).
        let mut screenshot_job: Option<(Option<theme::Rect>, bool)> = desktop
            .take_pending_screenshot()
            .map(|r| (r, false));

        match video::take_pending_request() {
            video::CaptureRequest::None => {}
            video::CaptureRequest::TakeScreenshot {
                region,
                hide_capture_win,
            } => {
                screenshot_job = Some((region, hide_capture_win));
            }
            video::CaptureRequest::StartRecording { region, fps } => {
                video::begin_recording(region, fps, now_ticks);
                desktop.publish_panel_state(true);
                notifications::push(
                    "Capture",
                    &crate::i18n::tr("capture.rec_started_title", "Screen Recording Started"),
                    &crate::i18n::tr(
                        "capture.rec_started_body",
                        "Click REC in panel or press F9 / PrintScreen to stop recording",
                    ),
                    notifications::NotifyTone::Info,
                );
                scene_dirty = true;
            }
            video::CaptureRequest::StopRecording => {
                if crate::drivers::audio::is_mic_recording() {
                    let _ = crate::drivers::audio::save_mic_recording_wav(None);
                }
                match video::finish_and_save_recording() {
                    Ok((out_path, frames, bytes_len)) => {
                        let short_label = out_path.rsplit('/').next().unwrap_or(&out_path);
                        let kb = (bytes_len + 512) / 1024;
                        notifications::push(
                            "Videos",
                            &crate::i18n::tr("capture.rec_saved_title", "Screen Recording Saved"),
                            &format!("{} ({} f, {} KB)", short_label, frames, kb),
                            notifications::NotifyTone::Success,
                        );
                    }
                    Err(err) => {
                        notifications::push(
                            "Capture",
                            &crate::i18n::tr("capture.rec_failed_title", "Recording Failed"),
                            err,
                            notifications::NotifyTone::Error,
                        );
                    }
                }
                desktop.publish_panel_state(true);
                scene_dirty = true;
            }
            video::CaptureRequest::SelectRegion {
                after_action,
                fps,
                hide_capture_win,
            } => {
                desktop.begin_region_selection(after_action, fps, hide_capture_win);
                scene_dirty = true;
            }
        }

        if let Some((region_opt, hide_capture_win)) = screenshot_job {
            let cur = mouse::state();
            let cur_shape = desktop.cursor_shape_at(cur.x, cur.y);
            if hide_capture_win {
                desktop.set_capture_hide_self(true);
            }
            desktop.render_scene(&mut comp, now_ticks);
            comp.commit_scene_and_draw_cursor(cur.x, cur.y, cur_shape);
            if hide_capture_win {
                desktop.set_capture_hide_self(false);
            }
            // Snapshot raw pixels (~2 ms) and encode/save compressed PNG asynchronously on a worker thread
            // so the desktop UI NEVER freezes while taking a screenshot!
            if let Some((snap_px, rw, rh, fmt)) = comp.snapshot_region_pixels(region_opt) {
                desktop.trigger_shutter_flash(now_ticks);
                enqueue_async_screenshot(snap_px, rw, rh, fmt);
            } else {
                notifications::push(
                    "Screenshot",
                    &crate::i18n::tr("screenshot.failed_title", "Screenshot Failed"),
                    "Could not capture framebuffer region",
                    notifications::NotifyTone::Error,
                );
            }
            scene_dirty = true;
        }

        // Periodic RIFF AVI / MJPEG frame capture whenever Screen Recording is active.
        if let Some(rec_region) = video::due_recording_frame(now_ticks) {
            let cfg = video::output_config();
            if let Some((jpg, ew, eh)) =
                comp.capture_jpeg(rec_region, cfg.video_max_w, cfg.jpeg_quality.min(92))
            {
                let hit_cap = video::push_recorded_frame(jpg, ew, eh, now_ticks);
                if hit_cap {
                    video::queue_request(video::CaptureRequest::StopRecording);
                }
            }
            // Refresh Top Bar pulsing `● REC` dot cleanly
            scene_dirty = true;
        }

        let cursor_anim_due = (prev_shape.is_animated() || is_cursor_busy(now_ticks))
            && now_ticks.saturating_sub(last_cursor_anim_tick) >= 2;

        if scene_dirty {
            let cur = mouse::state();
            let cur_shape = desktop.cursor_shape_at(cur.x, cur.y);
            desktop.render_scene(&mut comp, now_ticks);
            comp.commit_scene_and_draw_cursor(cur.x, cur.y, cur_shape);
            comp.present_dirty();
            prev_cx = cur.x;
            prev_cy = cur.y;
            prev_shape = cur_shape;
            last_scene_tick = now_ticks;
            last_cursor_anim_tick = now_ticks;
        } else if cursor_moved || cursor_anim_due {
            let cur = mouse::state();
            let cur_shape = desktop.cursor_shape_at(cur.x, cur.y);
            if cur.x != prev_cx
                || cur.y != prev_cy
                || cur_shape != prev_shape
                || cur_shape.is_animated()
            {
                comp.move_cursor_fast(prev_cx, prev_cy, prev_shape, cur.x, cur.y, cur_shape);
                comp.present_dirty();
                prev_cx = cur.x;
                prev_cy = cur.y;
                prev_shape = cur_shape;
                last_cursor_anim_tick = now_ticks;
            }
        }

        arch::enable_interrupts_and_halt();
    }
}
