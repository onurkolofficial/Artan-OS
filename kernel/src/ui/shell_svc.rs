//! # Hybrid Desktop & Panel Shell Service Manager, Layer-Shell Host & Watchdog (`kernel/src/ui/shell_svc.rs`)
//!
//! Implements **Phase 22 (Stage A + Stage B) — Hybrid Desktop Shell Architecture**:
//! - Keeps the high-speed software [`Compositor`], real-time frosted-glass blur/shadows,
//!   `WindowManager`, `BootSplash`, and security-critical `LockScreen` in Ring 0.
//! - Hosts TWO isolated, Ed25519-signed, `[SVC]`-protected Ring 3 shell processes:
//!   1. **`artan.desktop` (`/System/Apps/desktop.artapp`)** — **Layer 1 (`LAYER_BACKGROUND`)**:
//!      Desktop Workspace (`.artcut` + `/Desktop` sync, marquee selection, multi-icon drag).
//!   2. **`artan.shell` (`/System/Apps/shell.artapp`)** — **Layer 3 & 4 (`LAYER_PANEL` / `LAYER_OVERLAY`)**:
//!      Top Panel, Dockbar (with drag-reorder), 2-mode Start Menu + Spotlight, Quick Settings,
//!      Calendar popup, and Notification Center / live Toasts with real Ring 0 frosted-glass blur
//!      (`ShellRegion`) and subrect-clipped SHM blitting!
//! - Runs independent rate-limited **Shell Watchdogs** for BOTH services: if either Ring 3 shell
//!   crashes or faults, the kernel and every open application window remain 100% alive while the
//!   crashed shell automatically restarts within ~150 ms.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use artan_shared::{
    shell_cmd, shell_region_flags, shell_region_style, win_event, ShellRegion, WinEvent,
};

use crate::drivers::{audio, battery, bluetooth, display, keyboard, mouse::MouseState, net, rtc, timer};
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::ui::compositor::Compositor;
use crate::ui::effects::GlassStyle;
use crate::ui::ipc;
use crate::ui::notifications::{self, NotifyTone};
use crate::ui::panel::{DockAlignment, DockDisplayMode, DockWidthMode, PanelMode};
use crate::ui::start_menu::LauncherConfig;
use crate::ui::theme::{ArtanTheme, Rect};

pub const DESKTOP_SHELL_ID: &str = "artan.desktop";
pub const DESKTOP_SHELL_NAME: &str = "Artan Desktop Workspace Shell";
pub const DESKTOP_SHELL_PATH: &str = "/System/Apps/desktop.artapp";

pub const PANEL_SHELL_ID: &str = "artan.shell";
pub const PANEL_SHELL_NAME: &str = "Artan Panel, Dock & Launcher Shell";
pub const PANEL_SHELL_PATH: &str = "/System/Apps/shell.artapp";

const WATCHDOG_MAX_RAPID_RESTARTS: u32 = 5;
const WATCHDOG_WINDOW_TICKS: u64 = 1000;
const WATCHDOG_RESPAWN_DELAY_TICKS: u64 = 15;
const MAX_SHELL_REGIONS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellServiceState {
    Stopped,
    Starting,
    Running,
    Restarting,
    Crashed,
}

impl ShellServiceState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Stopped => "Stopped",
            Self::Starting => "Starting",
            Self::Running => "Running",
            Self::Restarting => "Restarting",
            Self::Crashed => "Crashed",
        }
    }
}

/// Asynchronous request emitted by Ring 3 Layer-Shell services via `SYS_SHELL_OP` for `PID 0`.
#[derive(Debug, Clone)]
pub enum ShellPendingAction {
    OpenPath(String),
    OpenDesktopMenu {
        x: i32,
        y: i32,
        on_shortcut: bool,
        can_edit: bool,
        can_open_with: bool,
    },
    TriggerAction(i32),
    ControlWindow {
        win_id: u32,
        op: i32,
    },
    ShellMutate(String),
}

/// Compact window snapshot mirrored for `artan.shell` Dockbar & Top Panel.
#[derive(Debug, Clone)]
pub struct ShellWinEntry {
    pub id: u32,
    pub workspace: u8,
    pub focused: bool,
    pub minimized: bool,
    pub app_id: String,
    pub title: String,
}

/// Cached desktop configuration & window snapshot published by `ArtanDesktop` for `GET_SHELL_STATE`.
#[derive(Clone)]
pub struct ShellStateCache {
    pub panel_mode: PanelMode,
    pub floating: bool,
    pub dock_mode: DockDisplayMode,
    pub dock_width: DockWidthMode,
    pub dock_align: DockAlignment,
    pub dock_order: Vec<String>,
    pub launcher: LauncherConfig,
    pub qs_fullscreen: bool,
    pub qs_columns: u8,
    pub active_ws: u8,
    pub ws_counts: [usize; 4],
    pub focused_title: String,
    pub is_light: bool,
    pub windows: Vec<ShellWinEntry>,
}

impl ShellStateCache {
    const fn empty() -> Self {
        Self {
            panel_mode: PanelMode::TopAndBottom,
            floating: true,
            dock_mode: DockDisplayMode::IconOnly,
            dock_width: DockWidthMode::FullWidth,
            dock_align: DockAlignment::Center,
            dock_order: Vec::new(),
            launcher: LauncherConfig {
                display: crate::ui::start_menu::LauncherDisplayMode::Panel,
                view: crate::ui::start_menu::LauncherViewMode::List,
                sort: crate::ui::start_menu::LauncherSortMode::Alphabet,
                icon_size: crate::ui::start_menu::LauncherIconSize::Medium,
            },
            qs_fullscreen: false,
            qs_columns: 2,
            active_ws: 0,
            ws_counts: [0; 4],
            focused_title: String::new(),
            is_light: false,
            windows: Vec::new(),
        }
    }
}

struct HostedShellProc {
    id: &'static str,
    name: &'static str,
    path: &'static str,
    layer_label: &'static str,
    pid: Option<u64>,
    handle: Option<u64>,
    state: ShellServiceState,
    manual_stop: bool,
    restarts: u32,
    recent_crashes: u32,
    crash_window_tick: u64,
    respawn_at_tick: Option<u64>,
    buf_w: u32,
    buf_h: u32,
    last_present_seq: u64,
    pixels: Vec<u32>,
    last_mx: i32,
    last_my: i32,
    status_line: String,
}

impl HostedShellProc {
    const fn new(
        id: &'static str,
        name: &'static str,
        path: &'static str,
        layer_label: &'static str,
    ) -> Self {
        Self {
            id,
            name,
            path,
            layer_label,
            pid: None,
            handle: None,
            state: ShellServiceState::Stopped,
            manual_stop: false,
            restarts: 0,
            recent_crashes: 0,
            crash_window_tick: 0,
            respawn_at_tick: None,
            buf_w: 0,
            buf_h: 0,
            last_present_seq: 0,
            pixels: Vec::new(),
            last_mx: -1,
            last_my: -1,
            status_line: String::new(),
        }
    }
}

/// Registered Ring 3 application icon shown in the panel System Tray capsule area.
#[derive(Debug, Clone)]
pub struct AppTrayEntry {
    pub pid: u64,
    pub win_handle: u64,
    pub icon_name: String,
    pub tooltip: String,
}

struct ShellServiceInner {
    desktop: HostedShellProc,
    panel: HostedShellProc,
    work_area: Rect,
    screen_w: i32,
    screen_h: i32,
    active_ws: u8,
    panel_regions: Vec<ShellRegion>,
    panel_modal_open: bool,
    panel_pointer_capture: bool,
    state_cache: ShellStateCache,
    pending_actions: Vec<ShellPendingAction>,
    tray_icons: Vec<AppTrayEntry>,
    visible_win_rects: Vec<Rect>,
}

impl ShellServiceInner {
    const fn new() -> Self {
        Self {
            desktop: HostedShellProc::new(
                DESKTOP_SHELL_ID,
                DESKTOP_SHELL_NAME,
                DESKTOP_SHELL_PATH,
                "layer:1",
            ),
            panel: HostedShellProc::new(
                PANEL_SHELL_ID,
                PANEL_SHELL_NAME,
                PANEL_SHELL_PATH,
                "layer:3-4",
            ),
            work_area: Rect::new(0, 44, 1280, 628),
            screen_w: 1280,
            screen_h: 720,
            active_ws: 0,
            panel_regions: Vec::new(),
            panel_modal_open: false,
            panel_pointer_capture: false,
            state_cache: ShellStateCache::empty(),
            pending_actions: Vec::new(),
            tray_icons: Vec::new(),
            visible_win_rects: Vec::new(),
        }
    }
}

/// Updates the cached screen-space rectangles of visible non-minimized windows on the active workspace.
pub fn set_visible_window_rects(rects: Vec<Rect>) {
    SHELL_SVC.lock().visible_win_rects = rects;
}

/// Returns `true` if screen coordinate `(sx, sy)` hits any visible non-minimized Layer 2 app window.
pub fn has_visible_window_at(sx: i32, sy: i32) -> bool {
    SHELL_SVC
        .lock()
        .visible_win_rects
        .iter()
        .any(|r| r.contains(sx, sy))
}

/// Registers or updates an application System Tray icon in the Ring 3 panel bar.
pub fn register_tray_icon(pid: u64, win_handle: u64, icon_name: &str, tooltip: &str) {
    {
        let mut s = SHELL_SVC.lock();
        if let Some(existing) = s.tray_icons.iter_mut().find(|t| t.win_handle == win_handle && t.pid == pid) {
            existing.icon_name = String::from(icon_name);
            existing.tooltip = String::from(tooltip);
        } else if s.tray_icons.len() < 8 {
            s.tray_icons.push(AppTrayEntry {
                pid,
                win_handle,
                icon_name: String::from(icon_name),
                tooltip: String::from(tooltip),
            });
        }
    }
    notify_panel_state_changed();
}

/// Removes an application System Tray icon by window handle.
pub fn unregister_tray_icon(pid: u64, win_handle: u64) {
    {
        let mut s = SHELL_SVC.lock();
        s.tray_icons.retain(|t| !(t.pid == pid && (win_handle == 0 || t.win_handle == win_handle)));
    }
    notify_panel_state_changed();
}

/// Activates a registered System Tray icon (sends `TRAY_ACTIVATED` event to owner window).
pub fn activate_tray_icon(win_handle: u64) {
    ipc::push_event(
        win_handle,
        WinEvent {
            kind: win_event::SHELL_CMD,
            a: shell_cmd::TRAY_ACTIVATED,
            ..WinEvent::default()
        },
    );
}

static SHELL_SVC: IrqSpinLock<ShellServiceInner> = IrqSpinLock::new(ShellServiceInner::new());
static USER_GEN: AtomicU64 = AtomicU64::new(1);
static RESET_GEN: AtomicU64 = AtomicU64::new(0);
static STATE_GEN: AtomicU64 = AtomicU64::new(1);
static HAS_PENDING_ACTION: AtomicBool = AtomicBool::new(false);

/// Updates cached desktop `WorkArea` & screen geometry, notifying both Layer 1 (`desktop.artapp`)
/// and Layer 3/4 (`shell.artapp`) when dimensions change.
pub fn set_geometry(work_area: Rect, screen_w: i32, screen_h: i32, active_ws: u8) {
    let (desk_h, panel_h) = {
        let mut s = SHELL_SVC.lock();
        let wa_changed = s.work_area != work_area;
        let scr_changed = s.screen_w != screen_w || s.screen_h != screen_h;
        s.work_area = work_area;
        s.screen_w = screen_w;
        s.screen_h = screen_h;
        s.active_ws = active_ws;
        (
            if wa_changed { s.desktop.handle } else { None },
            if scr_changed || wa_changed { s.panel.handle } else { None },
        )
    };
    if let Some(h) = desk_h {
        ipc::push_event(
            h,
            WinEvent {
                kind: win_event::WORK_AREA_CHANGED,
                a: work_area.x,
                b: work_area.y,
                c: work_area.w,
                d: work_area.h,
                _pad: 0,
            },
        );
    }
    if let Some(h) = panel_h {
        ipc::push_event(
            h,
            WinEvent {
                kind: win_event::WORK_AREA_CHANGED,
                a: 0,
                b: 0,
                c: screen_w,
                d: screen_h,
                _pad: 0,
            },
        );
        ipc::push_event(
            h,
            WinEvent {
                kind: win_event::SHELL_CMD,
                a: shell_cmd::STATE_CHANGED,
                ..WinEvent::default()
            },
        );
    }
}

/// Publishes the latest panel/dock/workspace/window state snapshot for `artan.shell` (`GET_SHELL_STATE`).
pub fn publish_shell_state(cache: ShellStateCache, notify_panel: bool) {
    let panel_h = {
        let mut s = SHELL_SVC.lock();
        s.active_ws = cache.active_ws;
        s.state_cache = cache;
        if notify_panel { s.panel.handle } else { None }
    };
    STATE_GEN.fetch_add(1, Ordering::AcqRel);
    if let Some(h) = panel_h {
        ipc::push_event(
            h,
            WinEvent {
                kind: win_event::SHELL_CMD,
                a: shell_cmd::STATE_CHANGED,
                ..WinEvent::default()
            },
        );
    }
}

/// Wakes `artan.shell` immediately to re-fetch state (e.g. notification arrived or audio/display changed).
pub fn notify_panel_state_changed() {
    STATE_GEN.fetch_add(1, Ordering::AcqRel);
    if let Some(h) = SHELL_SVC.lock().panel.handle {
        ipc::push_event(
            h,
            WinEvent {
                kind: win_event::SHELL_CMD,
                a: shell_cmd::STATE_CHANGED,
                ..WinEvent::default()
            },
        );
    }
}

/// Returns live cached `(qs_fullscreen, qs_columns)` for `SYS_SYS_CONFIG`.
pub fn quick_settings_config() -> (bool, u8) {
    let s = SHELL_SVC.lock();
    (s.state_cache.qs_fullscreen, s.state_cache.qs_columns.clamp(1, 3))
}

/// Formats complete live shell state for `SYS_SHELL_OP (GET_SHELL_STATE)`.
pub fn format_shell_state_snapshot() -> String {
    let now_tick = timer::ticks();
    let cache = SHELL_SVC.lock().state_cache.clone();
    let net_s = net::snapshot();
    let bt_s = bluetooth::snapshot();
    let bat_s = battery::snapshot();
    let user = crate::security::active_user();
    let (rec_active, rec_secs) = if crate::video::is_recording() {
        let st = crate::video::snapshot_status();
        (1u8, st.elapsed_ms / 1000)
    } else {
        (0u8, 0u32)
    };
    let clean = |v: &str| v.replace('|', "/").replace('\n', " ").replace('\r', "");

    let mut dock_order_str = String::new();
    for (i, id) in cache.dock_order.iter().enumerate() {
        if i > 0 {
            dock_order_str.push(',');
        }
        dock_order_str.push_str(id);
    }

    let mut out = String::new();
    out.push_str(&format!(
        "CFG|{}|{}|{}|{}|{}|{}|{},{},{},{}|{}|{},{},{},{}|{}|{}|{}|{}\n",
        cache.panel_mode.as_cfg_str(),
        if cache.floating { 1 } else { 0 },
        cache.dock_mode.as_cfg_str(),
        cache.dock_width.as_cfg_str(),
        cache.dock_align.as_cfg_str(),
        dock_order_str,
        cache.launcher.display.as_cfg_str(),
        cache.launcher.view.as_cfg_str(),
        cache.launcher.sort.as_cfg_str(),
        cache.launcher.icon_size.as_cfg_str(),
        cache.active_ws,
        cache.ws_counts[0],
        cache.ws_counts[1],
        cache.ws_counts[2],
        cache.ws_counts[3],
        if cache.is_light { 1 } else { 0 },
        clean(&cache.focused_title),
        if cache.qs_fullscreen { 1 } else { 0 },
        cache.qs_columns.clamp(1, 3),
    ));

    let role_str = if user.role == crate::security::UserRole::Admin {
        "admin"
    } else {
        "standard"
    };
    let wifi_sig: u8 = if net_s.wifi_enabled {
        if net_s.link_up { 88 } else { 52 }
    } else if net_s.link_up {
        100
    } else {
        0
    };
    let pwr_prof = match bat_s.profile {
        battery::PowerProfile::Performance => "perf",
        battery::PowerProfile::PowerSaver => "save",
        battery::PowerProfile::Balanced => "bal",
    };
    let ip_str = format!(
        "{}.{}.{}.{}",
        net_s.ip[0], net_s.ip[1], net_s.ip[2], net_s.ip[3]
    );
    let wifi_ssid = if net_s.wifi_ssid.is_empty() {
        String::from("Artan-5G")
    } else {
        clean(&net_s.wifi_ssid)
    };
    let mirror_on = display::topology().layout == display::DisplayLayoutMode::Mirror;
    let aud_s = audio::snapshot();
    out.push_str(&format!(
        "SYS|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
        if net_s.wifi_enabled { 1 } else { 0 },
        if net_s.link_up { 1 } else { 0 },
        if bt_s.powered { 1 } else { 0 },
        aud_s.volume,
        if aud_s.muted { 1 } else { 0 },
        bat_s.percent,
        if bat_s.ac_online { 1 } else { 0 },
        if battery::is_power_saver() { 1 } else { 0 },
        display::brightness(),
        if display::night_light() { 1 } else { 0 },
        keyboard::layout().short_badge(),
        if crate::recovery::is_safe_mode() { 1 } else { 0 },
        rec_active,
        rec_secs,
        if notifications::is_dnd() { 1 } else { 0 },
        notifications::unread_count(),
        clean(&user.username),
        clean(&user.display_name),
        role_str,
        wifi_sig,
        pwr_prof,
        wifi_ssid,
        ip_str,
        if net::airplane_mode() { 1 } else { 0 },
        if net::hotspot_enabled() { 1 } else { 0 },
        if mirror_on { 1 } else { 0 },
        if aud_s.hp_plugged { 1 } else { 0 },
        if aud_s.active_output_is_hp { 1 } else { 0 },
        aud_s.output_mode.as_str(),
        if aud_s.mic_present { 1 } else { 0 },
        if aud_s.mic_muted { 1 } else { 0 },
        aud_s.mic_volume,
        if aud_s.mic_recording { 1 } else { 0 },
        aud_s.mic_peak_level,
        if crate::drivers::camera::is_active() { 1u8 } else { 0u8 },
        rtc::date_format().slug(),
        rtc::time_format().slug(),
        if rtc::show_seconds() { 1u8 } else { 0u8 },
        if crate::ui::panel_show_kbd() { 1u8 } else { 0u8 },
        if crate::ui::panel_show_battery_pct() { 1u8 } else { 0u8 },
        if crate::drivers::location::is_enabled() { 1u8 } else { 0u8 },
        if crate::drivers::location::is_actively_used() { 1u8 } else { 0u8 },
    ));

    for (mid, mname, mvol, mmuted, mact) in audio::mixer_snapshot() {
        out.push_str(&format!(
            "MX|{}|{}|{}|{}|{}\n",
            mid,
            clean(&mname),
            mvol,
            if mmuted { 1 } else { 0 },
            if mact { 1 } else { 0 },
        ));
    }

    for t in &SHELL_SVC.lock().tray_icons {
        out.push_str(&format!(
            "TR|{}|{}|{}\n",
            t.win_handle,
            clean(&t.icon_name),
            clean(&t.tooltip),
        ));
    }

    for w in &cache.windows {
        out.push_str(&format!(
            "W|{}|{}|{}|{}|{}|{}\n",
            w.id,
            w.workspace,
            if w.focused { 1 } else { 0 },
            if w.minimized { 1 } else { 0 },
            clean(&w.app_id),
            clean(&w.title),
        ));
    }

    for (tid, tone, pct, title, body) in notifications::active_toasts_snapshot(now_tick) {
        let tc = match tone {
            NotifyTone::Success => 1,
            NotifyTone::Warning => 2,
            NotifyTone::Error => 3,
            NotifyTone::Info => 0,
        };
        out.push_str(&format!(
            "T|{}|{}|{}|{}|{}\n",
            tid,
            tc,
            pct,
            clean(&title),
            clean(&body),
        ));
    }

    for n in notifications::history_snapshot().iter().take(16) {
        let tc = match n.tone {
            NotifyTone::Success => 1,
            NotifyTone::Warning => 2,
            NotifyTone::Error => 3,
            NotifyTone::Info => 0,
        };
        out.push_str(&format!(
            "N|{}|{}|{}|{}|{}|{}|{}\n",
            n.id,
            tc,
            if n.read { 1 } else { 0 },
            clean(&n.time_str),
            clean(&n.source),
            clean(&n.title),
            clean(&n.body),
        ));
    }

    for fop in crate::fs::fileops::snapshot().iter().take(6) {
        out.push_str(&format!(
            "FOP|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
            fop.id,
            fop.kind,
            fop.state,
            fop.pct,
            fop.done_bytes,
            fop.total_bytes,
            fop.done_items,
            fop.total_items,
            clean(&fop.current_name),
            clean(&fop.dest_label),
        ));
    }

    out
}

/// Spotlight file/folder search inside active user's home directory for `SYS_SHELL_OP (SEARCH_FILES)`.
pub fn search_user_files(query: &str) -> String {
    let q = query.trim().to_ascii_lowercase();
    if q.len() < 2 {
        return String::new();
    }
    let home = crate::security::active_user().home_dir;
    let subdirs = ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music"];
    let mut out = String::new();
    let mut found = 0usize;
    for sub in &subdirs {
        if found >= 8 {
            break;
        }
        let dir = format!("{}/{}", home, sub);
        if let Ok(entries) = crate::fs::list_dir(&dir) {
            for ent in entries {
                if found >= 8 {
                    break;
                }
                if ent.name.to_ascii_lowercase().contains(&q) {
                    let full = format!("{}/{}", dir, ent.name);
                    let tag = if ent.kind == crate::fs::VfsNodeKind::Directory { "D" } else { "F" };
                    out.push_str(&format!(
                        "{}|{}|{}\n",
                        tag,
                        full.replace('|', "/"),
                        ent.name.replace('|', "/")
                    ));
                    found += 1;
                }
            }
        }
    }
    out
}

/// Updates Layer 3/4 frosted-glass & input regions submitted by `artan.shell` (`SET_REGIONS`).
pub fn set_panel_regions(regions: &[ShellRegion], modal_open: bool, pointer_capture: bool) {
    {
        let mut s = SHELL_SVC.lock();
        s.panel_regions.clear();
        for r in regions.iter().take(MAX_SHELL_REGIONS) {
            if r.w > 0 && r.h > 0 {
                s.panel_regions.push(*r);
            }
        }
        s.panel_modal_open = modal_open;
        s.panel_pointer_capture = pointer_capture;
    }
    crate::ui::request_redraw();
}

/// Returns `(work_area, screen_w, screen_h, active_ws)` for `SYS_SHELL_OP (GET_WORK_AREA)`.
pub fn geometry() -> (Rect, i32, i32, u8) {
    let s = SHELL_SVC.lock();
    (s.work_area, s.screen_w, s.screen_h, s.active_ws)
}

/// Returns `(fs_desktop_gen, user_gen, reset_gen)` for O(1) Ring 3 desktop folder synchronization.
pub fn generations() -> (u64, u64, u64) {
    (
        crate::fs::desktop_dir_generation(),
        USER_GEN.load(Ordering::Acquire),
        RESET_GEN.load(Ordering::Acquire),
    )
}

pub fn bump_user_gen() {
    USER_GEN.fetch_add(1, Ordering::AcqRel);
    send_shell_cmd(shell_cmd::RELOAD_DESKTOP);
    notify_panel_state_changed();
}

pub fn request_reset_shortcuts() {
    RESET_GEN.fetch_add(1, Ordering::AcqRel);
    send_shell_cmd(shell_cmd::RESET_SHORTCUTS);
}

fn start_proc(is_panel: bool) -> Result<u64, &'static str> {
    let (id, path) = {
        let mut s = SHELL_SVC.lock();
        let (id, path) = {
            let p = if is_panel { &mut s.panel } else { &mut s.desktop };
            if let Some(pid) = p.pid {
                if crate::task::is_pid_running(pid) {
                    return Err(if is_panel {
                        "SHELL: artan.shell is already running"
                    } else {
                        "SHELL: artan.desktop is already running"
                    });
                }
            }
            // Reset shell surface state BEFORE spawning so an AP core executing the new Ring 3
            // process cannot have its `register_*` / `attach_*` / `SET_REGIONS` clobbered!
            p.pid = None;
            p.handle = None;
            p.state = ShellServiceState::Starting;
            p.manual_stop = false;
            p.respawn_at_tick = None;
            p.buf_w = 0;
            p.buf_h = 0;
            p.last_present_seq = 0;
            p.pixels.clear();
            p.status_line = format!("Starting {}", p.layer_label);
            (p.id, p.path)
        };
        if is_panel {
            s.panel_regions.clear();
            s.panel_modal_open = false;
            s.panel_pointer_capture = false;
        }
        (id, path)
    };

    let (pid, _) = match crate::task::artapp::spawn_artapp_from_vfs(path, "") {
        Ok(v) => v,
        Err(e) => {
            let mut s = SHELL_SVC.lock();
            let p = if is_panel { &mut s.panel } else { &mut s.desktop };
            p.state = ShellServiceState::Crashed;
            p.status_line = format!("Start failed: {}", e);
            return Err(e);
        }
    };
    {
        let mut s = SHELL_SVC.lock();
        let p = if is_panel { &mut s.panel } else { &mut s.desktop };
        p.pid = Some(pid);
        if p.state == ShellServiceState::Starting {
            p.status_line = format!("Starting {} (PID {})", p.layer_label, pid);
        }
    }
    serial_println!("[SHELL-SVC] Started '{}' ('{}', PID={}).", id, path, pid);
    crate::ui::request_redraw();
    Ok(pid)
}

fn stop_proc(is_panel: bool) -> Result<(), &'static str> {
    let (id, old_pid, old_handle) = {
        let mut s = SHELL_SVC.lock();
        let (id, pid, handle) = {
            let p = if is_panel { &mut s.panel } else { &mut s.desktop };
            let pid = p.pid.take();
            let handle = p.handle.take();
            p.manual_stop = true;
            p.respawn_at_tick = None;
            p.state = ShellServiceState::Stopped;
            p.buf_w = 0;
            p.buf_h = 0;
            p.last_present_seq = 0;
            p.pixels.clear();
            p.status_line = String::from("Stopped by Services Manager");
            (p.id, pid, handle)
        };
        if is_panel {
            s.panel_regions.clear();
            s.panel_modal_open = false;
            s.panel_pointer_capture = false;
        }
        (id, pid, handle)
    };
    if let Some(h) = old_handle {
        ipc::mark_wm_closed(h);
    }
    if let Some(pid) = old_pid {
        let _ = crate::task::kill_pid_force(pid);
        serial_println!("[SHELL-SVC] Stopped '{}' (PID={}).", id, pid);
        crate::ui::request_redraw();
        Ok(())
    } else {
        Err(if is_panel {
            "SHELL: artan.shell is not running"
        } else {
            "SHELL: artan.desktop is not running"
        })
    }
}

pub fn start_desktop_shell() -> Result<u64, &'static str> {
    start_proc(false)
}

pub fn stop_desktop_shell() -> Result<(), &'static str> {
    stop_proc(false)
}

pub fn restart_desktop_shell() -> Result<u64, &'static str> {
    let _ = stop_proc(false);
    {
        let mut s = SHELL_SVC.lock();
        s.desktop.restarts = s.desktop.restarts.saturating_add(1);
    }
    let pid = start_proc(false)?;
    crate::ui::request_redraw();
    Ok(pid)
}

pub fn start_panel_shell() -> Result<u64, &'static str> {
    start_proc(true)
}

pub fn stop_panel_shell() -> Result<(), &'static str> {
    stop_proc(true)
}

pub fn restart_panel_shell() -> Result<u64, &'static str> {
    let _ = stop_proc(true);
    {
        let mut s = SHELL_SVC.lock();
        s.panel.restarts = s.panel.restarts.saturating_add(1);
    }
    let pid = start_proc(true)?;
    crate::ui::request_redraw();
    Ok(pid)
}

/// Starts both Hybrid Ring 3 shells (`artan.desktop` + `artan.shell`).
pub fn start_all_shells() {
    let _ = start_desktop_shell();
    let _ = start_panel_shell();
}

pub fn on_session_teardown() {
    let _ = stop_desktop_shell();
    let _ = stop_panel_shell();
}

pub fn on_user_session_started() {
    USER_GEN.fetch_add(1, Ordering::AcqRel);
    start_all_shells();
}

pub fn register_desktop_pid(pid: u64) -> Result<(), &'static str> {
    let mut s = SHELL_SVC.lock();
    let wa = s.work_area;
    s.desktop.pid = Some(pid);
    s.desktop.state = ShellServiceState::Running;
    s.desktop.manual_stop = false;
    s.desktop.status_line = format!(
        "Layer 1 Hybrid Shell | {}x{} | restarts={}",
        wa.w, wa.h, s.desktop.restarts
    );
    serial_println!(
        "[SHELL-SVC] Registered '{}' (PID={}, WorkArea={}x{}).",
        DESKTOP_SHELL_ID,
        pid,
        wa.w,
        wa.h
    );
    Ok(())
}

pub fn register_panel_pid(pid: u64) -> Result<(), &'static str> {
    let mut s = SHELL_SVC.lock();
    let (sw, sh) = (s.screen_w, s.screen_h);
    s.panel.pid = Some(pid);
    s.panel.state = ShellServiceState::Running;
    s.panel.manual_stop = false;
    s.panel.status_line = format!(
        "Layer 3/4 Panel+Launcher | {}x{} | restarts={}",
        sw, sh, s.panel.restarts
    );
    serial_println!(
        "[SHELL-SVC] Registered '{}' (PID={}, Screen={}x{}).",
        PANEL_SHELL_ID,
        pid,
        sw,
        sh
    );
    Ok(())
}

pub fn attach_background_surface(owner_pid: u64, handle: u64) -> bool {
    let (old_handle, wa) = {
        let mut s = SHELL_SVC.lock();
        let wa = s.work_area;
        let old = s.desktop.handle.replace(handle);
        s.desktop.pid = Some(owner_pid);
        s.desktop.state = ShellServiceState::Running;
        s.desktop.buf_w = 0;
        s.desktop.buf_h = 0;
        s.desktop.last_present_seq = 0;
        s.desktop.pixels.clear();
        s.desktop.status_line = format!(
            "Layer 1 Active ({}x{}) | restarts={}",
            wa.w, wa.h, s.desktop.restarts
        );
        (old, wa)
    };
    if let Some(oh) = old_handle {
        if oh != handle {
            ipc::mark_wm_closed(oh);
        }
    }
    ipc::push_event(
        handle,
        WinEvent {
            kind: win_event::WORK_AREA_CHANGED,
            a: wa.x,
            b: wa.y,
            c: wa.w,
            d: wa.h,
            _pad: 0,
        },
    );
    serial_println!(
        "[SHELL-SVC] Attached Layer 1 background surface handle={} (PID={}, {}x{}).",
        handle,
        owner_pid,
        wa.w,
        wa.h
    );
    let _ = sync_one_proc(false);
    crate::ui::request_redraw();
    true
}

pub fn attach_panel_surface(owner_pid: u64, handle: u64) -> bool {
    let (old_handle, sw, sh) = {
        let mut s = SHELL_SVC.lock();
        let (sw, sh) = (s.screen_w, s.screen_h);
        let old = s.panel.handle.replace(handle);
        s.panel.pid = Some(owner_pid);
        s.panel.state = ShellServiceState::Running;
        s.panel.buf_w = 0;
        s.panel.buf_h = 0;
        s.panel.last_present_seq = 0;
        s.panel.pixels.clear();
        s.panel.status_line = format!(
            "Layer 3/4 Active ({}x{}) | restarts={}",
            sw, sh, s.panel.restarts
        );
        (old, sw, sh)
    };
    if let Some(oh) = old_handle {
        if oh != handle {
            ipc::mark_wm_closed(oh);
        }
    }
    ipc::push_event(
        handle,
        WinEvent {
            kind: win_event::WORK_AREA_CHANGED,
            a: 0,
            b: 0,
            c: sw,
            d: sh,
            _pad: 0,
        },
    );
    ipc::push_event(
        handle,
        WinEvent {
            kind: win_event::SHELL_CMD,
            a: shell_cmd::STATE_CHANGED,
            ..WinEvent::default()
        },
    );
    serial_println!(
        "[SHELL-SVC] Attached Layer 3/4 panel+overlay surface handle={} (PID={}, {}x{}).",
        handle,
        owner_pid,
        sw,
        sh
    );
    let _ = sync_one_proc(true);
    crate::ui::request_redraw();
    true
}

pub fn is_protected_shell_pid(pid: u64) -> Option<(String, String)> {
    let s = SHELL_SVC.lock();
    if s.desktop.pid == Some(pid)
        && matches!(
            s.desktop.state,
            ShellServiceState::Starting | ShellServiceState::Running
        )
    {
        return Some((String::from(DESKTOP_SHELL_ID), String::from(DESKTOP_SHELL_NAME)));
    }
    if s.panel.pid == Some(pid)
        && matches!(
            s.panel.state,
            ShellServiceState::Starting | ShellServiceState::Running
        )
    {
        return Some((String::from(PANEL_SHELL_ID), String::from(PANEL_SHELL_NAME)));
    }
    None
}

/// Resolves whether `target` matches `artan.desktop` (`Some(false)`) or `artan.shell` (`Some(true)`).
pub fn resolve_shell_service(target: &str) -> Option<bool> {
    let t = target.trim();
    if t.eq_ignore_ascii_case(DESKTOP_SHELL_ID) || t.eq_ignore_ascii_case("desktop") {
        return Some(false);
    }
    if t.eq_ignore_ascii_case(PANEL_SHELL_ID)
        || t.eq_ignore_ascii_case("panel")
        || t.eq_ignore_ascii_case("shell")
    {
        return Some(true);
    }
    if let Ok(pid) = t.parse::<u64>() {
        let s = SHELL_SVC.lock();
        if s.desktop.pid == Some(pid) {
            return Some(false);
        }
        if s.panel.pid == Some(pid) {
            return Some(true);
        }
    }
    None
}

pub fn start_by_id(target: &str) -> Option<Result<u64, &'static str>> {
    resolve_shell_service(target).map(start_proc)
}

pub fn stop_by_id(target: &str) -> Option<Result<(), &'static str>> {
    resolve_shell_service(target).map(stop_proc)
}

pub fn restart_by_id(target: &str) -> Option<Result<u64, &'static str>> {
    resolve_shell_service(target).map(|is_panel| {
        if is_panel {
            restart_panel_shell()
        } else {
            restart_desktop_shell()
        }
    })
}

pub fn is_managed_shell_path(path: &str) -> bool {
    path.eq_ignore_ascii_case(DESKTOP_SHELL_PATH) || path.eq_ignore_ascii_case(PANEL_SHELL_PATH)
}

pub fn on_pid_exit(pid: u64, crashed: bool) {
    let tray_removed = {
        let mut s = SHELL_SVC.lock();
        let before = s.tray_icons.len();
        s.tray_icons.retain(|t| t.pid != pid);
        s.tray_icons.len() != before
    };
    if tray_removed {
        notify_panel_state_changed();
    }

    let now = timer::ticks();
    let result = {
        let mut s = SHELL_SVC.lock();
        let is_panel = if s.desktop.pid == Some(pid) {
            false
        } else if s.panel.pid == Some(pid) {
            true
        } else {
            return;
        };

        let (id, name, old_h, should_recover, too_many, restart_num) = {
            let p = if is_panel { &mut s.panel } else { &mut s.desktop };
            p.pid = None;
            let old_h = p.handle.take();
            p.buf_w = 0;
            p.buf_h = 0;
            p.last_present_seq = 0;
            p.pixels.clear();

            if p.manual_stop {
                p.state = ShellServiceState::Stopped;
                (p.id, p.name, old_h, false, false, p.restarts)
            } else {
                if now.saturating_sub(p.crash_window_tick) > WATCHDOG_WINDOW_TICKS {
                    p.crash_window_tick = now;
                    p.recent_crashes = 0;
                }
                p.recent_crashes = p.recent_crashes.saturating_add(1);
                if p.recent_crashes > WATCHDOG_MAX_RAPID_RESTARTS {
                    p.state = ShellServiceState::Crashed;
                    p.respawn_at_tick = None;
                    p.status_line = String::from("Crashed repeatedly (Watchdog paused)");
                    (p.id, p.name, old_h, false, true, p.restarts)
                } else {
                    p.restarts = p.restarts.saturating_add(1);
                    p.state = ShellServiceState::Restarting;
                    p.respawn_at_tick = Some(now.saturating_add(WATCHDOG_RESPAWN_DELAY_TICKS));
                    p.status_line = format!("Auto-recovering via Watchdog (restart #{})", p.restarts);
                    (p.id, p.name, old_h, true, false, p.restarts)
                }
            }
        };
        if is_panel {
            s.panel_regions.clear();
            s.panel_modal_open = false;
            s.panel_pointer_capture = false;
        }
        (is_panel, id, name, old_h, should_recover, too_many, restart_num)
    };

    let (is_panel, id, name, old_h, should_recover, too_many, restart_num) = result;
    if let Some(h) = old_h {
        ipc::mark_wm_closed(h);
    }
    crate::ui::request_redraw();

    if should_recover {
        serial_println!(
            "[SHELL-WATCHDOG] '{}' PID={} exited (crashed={}) -> auto-restarting in 150ms (restart #{}, open windows preserved).",
            id,
            pid,
            crashed,
            restart_num
        );
        let (title_key, title_fb, body_key, body_fb) = if is_panel {
            (
                "shell.panel_recovered_title",
                "Panel & Launcher Recovered",
                "shell.panel_recovered_body",
                "Artan Panel & Launcher Shell restarted automatically. Open windows and desktop were preserved.",
            )
        } else {
            (
                "shell.recovered_title",
                "Desktop Shell Recovered",
                "shell.recovered_body",
                "Artan Desktop Shell restarted automatically after an unexpected exit. Your open windows were preserved.",
            )
        };
        notifications::push(
            "Shell Watchdog",
            &crate::i18n::tr(title_key, title_fb),
            &crate::i18n::tr(body_key, body_fb),
            NotifyTone::Warning,
        );
    } else if too_many {
        serial_println!(
            "[SHELL-WATCHDOG] '{}' ({}) crashed {} times in 10s -> pausing automatic restart.",
            id,
            name,
            WATCHDOG_MAX_RAPID_RESTARTS
        );
        notifications::push(
            "Shell Watchdog",
            "Shell Service Paused",
            &format!("Too many rapid restarts for '{}'. Restart from Services.", id),
            NotifyTone::Error,
        );
    }
}

fn sync_one_proc(is_panel: bool) -> bool {
    let handle_opt = {
        let s = SHELL_SVC.lock();
        if is_panel { s.panel.handle } else { s.desktop.handle }
    };
    let Some(h) = handle_opt else {
        return false;
    };

    let (mut last_seq, mut bw, mut bh, mut px) = {
        let mut s = SHELL_SVC.lock();
        let p = if is_panel { &mut s.panel } else { &mut s.desktop };
        (
            p.last_present_seq,
            p.buf_w,
            p.buf_h,
            core::mem::take(&mut p.pixels),
        )
    };

    let (updated, _title, closed) = ipc::sync_present(h, &mut last_seq, &mut bw, &mut bh, &mut px);

    let mut s = SHELL_SVC.lock();
    let p = if is_panel { &mut s.panel } else { &mut s.desktop };
    if p.handle == Some(h) {
        p.last_present_seq = last_seq;
        p.buf_w = bw;
        p.buf_h = bh;
        p.pixels = px;
        if closed {
            p.handle = None;
            p.buf_w = 0;
            p.buf_h = 0;
            p.pixels.clear();
            if is_panel {
                s.panel_regions.clear();
                s.panel_modal_open = false;
                s.panel_pointer_capture = false;
            }
            return true;
        }
        return updated;
    }
    false
}

pub fn tick_watchdog_and_sync(now_tick: u64) -> bool {
    let mut dirty = false;

    for is_panel in [false, true] {
        let should_respawn = {
            let mut s = SHELL_SVC.lock();
            let p = if is_panel { &mut s.panel } else { &mut s.desktop };
            if let Some(at) = p.respawn_at_tick {
                if now_tick >= at && !p.manual_stop && p.pid.is_none() {
                    p.respawn_at_tick = None;
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if should_respawn {
            let id = if is_panel { PANEL_SHELL_ID } else { DESKTOP_SHELL_ID };
            match start_proc(is_panel) {
                Ok(new_pid) => {
                    serial_println!(
                        "[SHELL-WATCHDOG] Recovered '{}' cleanly -> new PID={}.",
                        id,
                        new_pid
                    );
                    dirty = true;
                }
                Err(err) => {
                    serial_println!("[SHELL-WATCHDOG] Auto-restart '{}' failed: {}", id, err);
                    let mut s = SHELL_SVC.lock();
                    let p = if is_panel { &mut s.panel } else { &mut s.desktop };
                    p.state = ShellServiceState::Crashed;
                    p.status_line = format!("Restart failed: {}", err);
                }
            }
        }
        if sync_one_proc(is_panel) {
            dirty = true;
        }
    }

    dirty
}

pub fn is_desktop_shell_active() -> bool {
    let s = SHELL_SVC.lock();
    s.desktop.handle.is_some() && matches!(s.desktop.state, ShellServiceState::Running)
}

/// Returns the active Ring 3 IPC window handle of Layer 1 `artan.desktop` (for drag-and-drop delivery).
pub fn desktop_handle() -> Option<u64> {
    let s = SHELL_SVC.lock();
    if matches!(s.desktop.state, ShellServiceState::Running) {
        s.desktop.handle
    } else {
        None
    }
}

/// Returns `true` when Ring 3 `artan.shell` owns Layers 3 & 4 (suppressing the legacy Ring 0 panel).
///
/// The legacy Ring 0 fallback panel ONLY activates in Safe Mode or if `artan.shell` permanently
/// failed (`Crashed`). When `artan.shell` is Running, Starting, Restarting, OR intentionally
/// Stopped by the user via Services Manager (`manual_stop`), Ring 0 MUST NOT draw the old panel.
pub fn is_panel_managed_by_ring3() -> bool {
    if crate::recovery::is_safe_mode() {
        return false;
    }
    let s = SHELL_SVC.lock();
    matches!(
        s.panel.state,
        ShellServiceState::Running
            | ShellServiceState::Starting
            | ShellServiceState::Restarting
    ) || s.panel.manual_stop
}

/// Returns `true` once `artan.shell` has bound its Layer 3/4 surface AND presented at least one frame!
pub fn is_panel_shell_ready() -> bool {
    let s = SHELL_SVC.lock();
    s.panel.handle.is_some()
        && matches!(s.panel.state, ShellServiceState::Running)
        && s.panel.buf_w > 0
        && s.panel.buf_h > 0
        && !s.panel.pixels.is_empty()
}

pub fn has_panel_modal_overlay() -> bool {
    let s = SHELL_SVC.lock();
    s.panel.handle.is_some() && s.panel_modal_open
}

pub fn is_panel_pointer_captured() -> bool {
    let s = SHELL_SVC.lock();
    s.panel.handle.is_some() && s.panel_pointer_capture
}

pub fn panel_contains_point(mx: i32, my: i32) -> bool {
    let s = SHELL_SVC.lock();
    if s.panel.handle.is_none() || s.panel.pixels.is_empty() {
        return false;
    }
    s.panel_regions.iter().any(|r| {
        (r.flags & shell_region_flags::INPUT) != 0
            && mx >= r.x
            && my >= r.y
            && mx < r.x + r.w
            && my < r.y + r.h
    })
}

/// Blits Layer 1 Ring 3 `desktop.artapp` transparent ARGB32 surface directly above wallpaper.
pub fn render_layer1(comp: &mut Compositor, work_area: Rect) -> bool {
    let s = SHELL_SVC.lock();
    if !matches!(
        s.desktop.state,
        ShellServiceState::Running | ShellServiceState::Starting | ShellServiceState::Restarting
    ) {
        return false;
    }
    if s.desktop.buf_w > 0 && s.desktop.buf_h > 0 && !s.desktop.pixels.is_empty() {
        comp.blit_argb_buffer_rounded(
            work_area.x,
            work_area.y,
            work_area.w,
            work_area.h,
            s.desktop.buf_w as i32,
            s.desktop.buf_h as i32,
            &s.desktop.pixels,
            0,
        );
    }
    true
}

/// Subtracts `cut` from `r`, pushing up to 4 disjoint non-overlapping sub-rectangles into `out`.
fn subtract_rect(r: Rect, cut: Rect, out: &mut Vec<Rect>) {
    let rx1 = r.x.saturating_add(r.w);
    let ry1 = r.y.saturating_add(r.h);
    let cx0 = cut.x.max(r.x);
    let cy0 = cut.y.max(r.y);
    let cx1 = cut.x.saturating_add(cut.w).min(rx1);
    let cy1 = cut.y.saturating_add(cut.h).min(ry1);
    if cx1 <= cx0 || cy1 <= cy0 {
        if r.w > 0 && r.h > 0 {
            out.push(r);
        }
        return;
    }
    if cy0 > r.y {
        out.push(Rect::new(r.x, r.y, r.w, cy0 - r.y));
    }
    if cy1 < ry1 {
        out.push(Rect::new(r.x, cy1, r.w, ry1 - cy1));
    }
    if cx0 > r.x {
        out.push(Rect::new(r.x, cy0, cx0 - r.x, cy1 - cy0));
    }
    if cx1 < rx1 {
        out.push(Rect::new(cx1, cy0, rx1 - cx1, cy1 - cy0));
    }
}

/// Renders Layer 3/4 Ring 3 `artan.shell` Panels, Dockbar, Launcher, Popups & Toasts:
/// Pass 1 applies live Ring 0 frosted-glass backdrop blur (`GlassStyle`) + soft shadows under every
/// declared [`ShellRegion`]; Pass 2 blits `artan.shell`'s SHM buffer across the exact disjoint union
/// of all regions so overlapping regions (such as tooltips over Launcher/Panel) are never
/// alpha-blended twice onto the framebuffer.
pub fn render_layer3_4(comp: &mut Compositor, theme: &ArtanTheme, floating: bool) -> bool {
    let s = SHELL_SVC.lock();
    if s.panel.handle.is_none()
        || !matches!(s.panel.state, ShellServiceState::Running)
        || s.panel.buf_w == 0
        || s.panel.buf_h == 0
        || s.panel.pixels.is_empty()
    {
        return false;
    }

    let is_light = theme.is_light();
    let sw = s.panel.buf_w as i32;
    let sh = s.panel.buf_h as i32;

    // Pass 1: Render shadows & frosted-glass backdrops.
    for reg in &s.panel_regions {
        if reg.w <= 0 || reg.h <= 0 {
            continue;
        }
        let rad = reg.radius.max(0);
        if (reg.flags & shell_region_flags::SHADOW) != 0 {
            let spread = match reg.style {
                shell_region_style::PANEL => 6,
                shell_region_style::TOAST => 8,
                _ => 12,
            };
            comp.draw_soft_shadow(reg.x, reg.y, reg.w, reg.h, rad, spread, theme.shadow_focused);
        }
        if (reg.flags & shell_region_flags::GLASS) != 0 {
            let mut style = match reg.style {
                shell_region_style::PANEL => {
                    GlassStyle::panel_bar(theme.panel_tint, theme.border_inactive, is_light, floating)
                }
                shell_region_style::LAUNCHER => {
                    if reg.w >= comp.width() - 4 && reg.h >= comp.height() - 4 {
                        GlassStyle::launcher_fullscreen(theme.canvas, theme.border_inactive, is_light)
                    } else {
                        GlassStyle::launcher_panel(theme.surface, theme.border_active, is_light)
                    }
                }
                shell_region_style::TOAST => {
                    GlassStyle::popup_menu(theme.surface, theme.border_inactive, is_light)
                }
                _ => GlassStyle::popup_menu(theme.surface, theme.border_inactive, is_light),
            };
            style.corner_radius = rad;
            comp.draw_glass_surface(reg.x, reg.y, reg.w, reg.h, style);
        }
    }

    // Pass 2: Blit `s.panel.pixels` across the exact disjoint union of all regions (zero double-alpha).
    let mut blitted: Vec<Rect> = Vec::with_capacity(s.panel_regions.len() * 2);
    let mut pending: Vec<Rect> = Vec::with_capacity(8);
    let mut next_pending: Vec<Rect> = Vec::with_capacity(8);
    for reg in &s.panel_regions {
        if reg.w <= 0 || reg.h <= 0 {
            continue;
        }
        pending.clear();
        pending.push(Rect::new(reg.x, reg.y, reg.w, reg.h));
        for &prev in &blitted {
            next_pending.clear();
            for &piece in &pending {
                subtract_rect(piece, prev, &mut next_pending);
            }
            core::mem::swap(&mut pending, &mut next_pending);
            if pending.is_empty() {
                break;
            }
        }
        for &piece in &pending {
            comp.blit_argb_subrect(sw, sh, &s.panel.pixels, piece);
            blitted.push(piece);
        }
    }
    true
}

fn forward_mouse_to(
    is_panel: bool,
    mouse: MouseState,
    just_pressed: bool,
    just_right_pressed: bool,
    just_released: bool,
    origin_x: i32,
    origin_y: i32,
) -> bool {
    let (handle, lx, ly, moved) = {
        let mut s = SHELL_SVC.lock();
        let p = if is_panel { &mut s.panel } else { &mut s.desktop };
        let Some(h) = p.handle else {
            return false;
        };
        let lx = mouse.x - origin_x;
        let ly = mouse.y - origin_y;
        let moved = lx != p.last_mx || ly != p.last_my;
        p.last_mx = lx;
        p.last_my = ly;
        (h, lx, ly, moved)
    };

    let buttons = (if mouse.left { 1 } else { 0 }) | (if mouse.right { 2 } else { 0 });
    let mods = crate::drivers::keyboard::modifiers_mask() as i32;
    if moved {
        ipc::push_event(
            handle,
            WinEvent {
                kind: win_event::MOUSE_MOVE,
                a: lx,
                b: ly,
                c: buttons,
                d: mods,
                ..WinEvent::default()
            },
        );
    }
    if just_pressed || just_right_pressed {
        ipc::push_event(
            handle,
            WinEvent {
                kind: win_event::MOUSE_DOWN,
                a: lx,
                b: ly,
                c: (if just_pressed { 1 } else { 0 }) | (if just_right_pressed { 2 } else { 0 }),
                d: mods,
                ..WinEvent::default()
            },
        );
    }
    if just_released {
        ipc::push_event(
            handle,
            WinEvent {
                kind: win_event::MOUSE_UP,
                a: lx,
                b: ly,
                c: 1,
                d: mods,
                ..WinEvent::default()
            },
        );
    }
    if mouse.scroll_y != 0 {
        ipc::push_event(
            handle,
            WinEvent {
                kind: win_event::MOUSE_SCROLL,
                a: lx,
                b: ly,
                c: mouse.scroll_y as i32,
                d: buttons,
                ..WinEvent::default()
            },
        );
    }
    true
}

pub fn forward_mouse(
    mouse: MouseState,
    just_pressed: bool,
    just_right_pressed: bool,
    just_released: bool,
    work_area: Rect,
) -> bool {
    forward_mouse_to(false, mouse, just_pressed, just_right_pressed, just_released, work_area.x, work_area.y)
}

pub fn forward_panel_mouse(
    mouse: MouseState,
    just_pressed: bool,
    just_right_pressed: bool,
    just_released: bool,
) -> bool {
    forward_mouse_to(true, mouse, just_pressed, just_right_pressed, just_released, 0, 0)
}

pub fn clear_hover() {
    let handle = {
        let mut s = SHELL_SVC.lock();
        if s.desktop.last_mx == -1 && s.desktop.last_my == -1 {
            return;
        }
        s.desktop.last_mx = -1;
        s.desktop.last_my = -1;
        s.desktop.handle
    };
    if let Some(h) = handle {
        ipc::push_event(
            h,
            WinEvent {
                kind: win_event::MOUSE_MOVE,
                a: -1,
                b: -1,
                c: 0,
                ..WinEvent::default()
            },
        );
    }
}

pub fn clear_panel_hover() {
    let handle = {
        let mut s = SHELL_SVC.lock();
        if s.panel.last_mx == -1 && s.panel.last_my == -1 {
            return;
        }
        s.panel.last_mx = -1;
        s.panel.last_my = -1;
        s.panel.handle
    };
    if let Some(h) = handle {
        ipc::push_event(
            h,
            WinEvent {
                kind: win_event::MOUSE_MOVE,
                a: -1,
                b: -1,
                c: 0,
                ..WinEvent::default()
            },
        );
    }
}

pub fn forward_key(ch: char) -> bool {
    let Some(h) = SHELL_SVC.lock().desktop.handle else {
        return false;
    };
    ipc::push_event(
        h,
        WinEvent {
            kind: win_event::KEY_CHAR,
            a: (ch as u32) as i32,
            c: crate::drivers::keyboard::modifiers_mask() as i32,
            ..WinEvent::default()
        },
    );
    true
}

pub fn forward_panel_key(ch: char) -> bool {
    let Some(h) = SHELL_SVC.lock().panel.handle else {
        return false;
    };
    ipc::push_event(
        h,
        WinEvent {
            kind: win_event::KEY_CHAR,
            a: (ch as u32) as i32,
            c: crate::drivers::keyboard::modifiers_mask() as i32,
            ..WinEvent::default()
        },
    );
    true
}

pub fn send_shell_cmd(cmd: i32) -> bool {
    let Some(h) = SHELL_SVC.lock().desktop.handle else {
        return false;
    };
    ipc::push_event(
        h,
        WinEvent {
            kind: win_event::SHELL_CMD,
            a: cmd,
            ..WinEvent::default()
        },
    );
    true
}

pub fn send_panel_cmd(cmd: i32) -> bool {
    let Some(h) = SHELL_SVC.lock().panel.handle else {
        return false;
    };
    ipc::push_event(
        h,
        WinEvent {
            kind: win_event::SHELL_CMD,
            a: cmd,
            ..WinEvent::default()
        },
    );
    true
}

pub fn cursor_kind() -> u32 {
    if let Some(h) = SHELL_SVC.lock().desktop.handle {
        ipc::window_cursor_kind(h)
    } else {
        artan_shared::cursor_kind::ARROW
    }
}

pub fn panel_cursor_kind() -> u32 {
    if let Some(h) = SHELL_SVC.lock().panel.handle {
        ipc::window_cursor_kind(h)
    } else {
        artan_shared::cursor_kind::ARROW
    }
}

pub fn queue_action(act: ShellPendingAction) {
    let mut s = SHELL_SVC.lock();
    if s.pending_actions.len() < 64 {
        s.pending_actions.push(act);
    }
    HAS_PENDING_ACTION.store(true, Ordering::Release);
    crate::ui::request_redraw();
}

#[inline]
pub fn has_pending_actions() -> bool {
    HAS_PENDING_ACTION.load(Ordering::Acquire)
}

pub fn take_pending_actions() -> Vec<ShellPendingAction> {
    HAS_PENDING_ACTION.store(false, Ordering::Release);
    let mut s = SHELL_SVC.lock();
    if s.pending_actions.is_empty() {
        return Vec::new();
    }
    core::mem::take(&mut s.pending_actions)
}

fn format_one_service_line(p: &HostedShellProc) -> String {
    let pid_num = p.pid.unwrap_or(0);
    let status = if p.status_line.is_empty() {
        format!("Hybrid Shell (restarts={})", p.restarts)
    } else {
        p.status_line.replace('|', "/").replace('\n', " ")
    };
    format!(
        "{}|{}|SYS|Shell|{}|{}|Trusted (Artan Official)|{}|{}\n",
        p.id,
        p.name,
        p.state.label(),
        pid_num,
        p.layer_label,
        status
    )
}

/// Formats both protected Ring 3 shell services (`artan.desktop` + `artan.shell`) for System Monitor & `service list`.
pub fn format_service_lines() -> String {
    let s = SHELL_SVC.lock();
    let mut out = format_one_service_line(&s.desktop);
    out.push_str(&format_one_service_line(&s.panel));
    out
}

pub fn status_summary() -> String {
    let s = SHELL_SVC.lock();
    let fmt_p = |p: &HostedShellProc| {
        format!(
            "  {} ({})\n    State    : {} (PID={}, handle={}) | Surface: {}x{}\n    Watchdog : auto_restart={} | restarts={} | status={}",
            p.id,
            p.path,
            p.state.label(),
            p.pid.map(|v| format!("{}", v)).unwrap_or_else(|| String::from("-")),
            p.handle.map(|v| format!("{}", v)).unwrap_or_else(|| String::from("-")),
            p.buf_w,
            p.buf_h,
            !p.manual_stop,
            p.restarts,
            if p.status_line.is_empty() { "Idle" } else { p.status_line.as_str() }
        )
    };
    format!(
        "Artan OS Hybrid Shell Services (Screen={}x{}, WorkArea={}x{} @ ({},{}), Regions={}):\n{}\n{}",
        s.screen_w,
        s.screen_h,
        s.work_area.w,
        s.work_area.h,
        s.work_area.x,
        s.work_area.y,
        s.panel_regions.len(),
        fmt_p(&s.desktop),
        fmt_p(&s.panel),
    )
}
