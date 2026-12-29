//! # Ring 3 Window Server IPC & Shared-Memory Bridge (`kernel/src/ui/ipc.rs`)
//!
//! Connects isolated Ring 3 GUI applications (`CPL = 3`) to the Artan UI
//! Window Manager (`PID 0`) via Shared Memory (`SHM`) framebuffers and
//! non-blocking `WinEvent` queues.
//!
//! ## Zero-Leak Lifecycle
//! - Every `RemoteWindowSlot` holds a kernel reference on its currently active
//!   `shm_id` (`shm::retain_kernel`).
//! - When a Ring 3 process resizes and swaps to a new `shm_id`, the old `shm_id`
//!   kernel reference is released immediately.
//! - When a Ring 3 process exits or crashes, [`on_pid_exit`] marks all its
//!   windows closed so [`crate::ui::apps::remote_window::RemoteWindowApp`] tears
//!   down cleanly on the very next desktop tick and frees all SHM frames.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use artan_shared::{clipboard_mime, win_event, SharedThemeInfo, WinEvent};

use crate::memory::shm;
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::image::ImageBuffer;
use crate::ui::theme::ArtanTheme;

/// Maximum queued input events per Ring 3 window before dropping stale motion events.
const MAX_EVENTS_PER_WINDOW: usize = 128;

/// Maximum concurrent Ring 3 GUI windows.
const MAX_IPC_WINDOWS: usize = 32;

/// Maximum bytes held by the system clipboard or cross-app drag-and-drop payload (`64 KiB`).
pub const MAX_CLIPBOARD_BYTES: usize = 64 * 1024;

// ============================================================================
// Phase 17A: Unified System Clipboard & Cross-App Drag-and-Drop IPC
// ============================================================================

struct SystemClipboard {
    data: String,
    mime: u32,
    revision: u64,
}

impl SystemClipboard {
    const fn new() -> Self {
        Self {
            data: String::new(),
            mime: clipboard_mime::TEXT_UTF8,
            revision: 0,
        }
    }
}

static SYSTEM_CLIPBOARD: IrqSpinLock<SystemClipboard> = IrqSpinLock::new(SystemClipboard::new());

/// Stores `text` with `mime` in the unified Artan OS system clipboard (shared by Ring 0 UI & Ring 3 apps).
pub fn clipboard_set(text: &str, mime: u32) {
    {
        let mut cb = SYSTEM_CLIPBOARD.lock();
        cb.data.clear();
        let mut end = text.len().min(MAX_CLIPBOARD_BYTES);
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        cb.data.push_str(&text[..end]);
        cb.mime = mime;
        cb.revision = cb.revision.saturating_add(1);
    }
    let mut tbl = IPC_WINDOWS.lock();
    let ev = WinEvent {
        kind: win_event::CLIPBOARD_CHANGED,
        a: mime as i32,
        ..WinEvent::default()
    };
    for slot in tbl.slots.iter_mut() {
        if !slot.closed_by_client && !slot.closed_by_wm && slot.events.len() < MAX_EVENTS_PER_WINDOW
        {
            slot.events.push_back(ev);
        }
    }
}

/// Clears the system clipboard.
pub fn clipboard_clear() {
    clipboard_set("", clipboard_mime::TEXT_UTF8);
}

/// Returns `(payload, mime, revision)` from the unified system clipboard.
pub fn clipboard_get() -> (String, u32, u64) {
    let cb = SYSTEM_CLIPBOARD.lock();
    (cb.data.clone(), cb.mime, cb.revision)
}

struct DndSession {
    active: bool,
    source_handle: u64,
    payload: String,
    label: String,
    icon_hint: String,
    mime: u32,
}

impl DndSession {
    const fn empty() -> Self {
        Self {
            active: false,
            source_handle: 0,
            payload: String::new(),
            label: String::new(),
            icon_hint: String::new(),
            mime: clipboard_mime::TEXT_UTF8,
        }
    }
}

static ACTIVE_DND: IrqSpinLock<DndSession> = IrqSpinLock::new(DndSession::empty());

/// Starts a cross-app drag-and-drop session from `source_handle` (`0` = kernel DesktopSurface).
pub fn dnd_begin(source_handle: u64, payload: &str, mime: u32) {
    if payload.is_empty() {
        return;
    }
    let mut end = payload.len().min(MAX_CLIPBOARD_BYTES);
    while end > 0 && !payload.is_char_boundary(end) {
        end -= 1;
    }
    let trimmed = &payload[..end];
    let first_line = trimmed.lines().next().unwrap_or(trimmed).trim();
    let mut icon_hint = String::new();
    let short_name = if mime == clipboard_mime::APP_SHORTCUT {
        let mut parts = first_line.split('|');
        let path_part = parts.next().unwrap_or(first_line);
        let name_part = parts.next().unwrap_or("");
        if let Some(ic) = parts.next() {
            icon_hint.push_str(ic.trim());
        }
        if !name_part.trim().is_empty() {
            name_part.trim()
        } else {
            path_part.rsplit('/').next().unwrap_or(path_part)
        }
    } else if mime == clipboard_mime::FILE_PATHS || mime == clipboard_mime::FILE_CUT {
        first_line.rsplit('/').next().unwrap_or(first_line)
    } else {
        first_line
    };
    let line_count = trimmed.lines().filter(|l| !l.trim().is_empty()).count();
    let mut label = String::new();
    for ch in short_name.chars().take(24) {
        label.push(ch);
    }
    if short_name.chars().count() > 24 {
        label.push_str("...");
    }
    if (mime == clipboard_mime::FILE_PATHS || mime == clipboard_mime::FILE_CUT) && line_count > 1 {
        let _ = core::fmt::write(&mut label, format_args!(" (+{})", line_count - 1));
    }

    let mut dnd = ACTIVE_DND.lock();
    dnd.active = true;
    dnd.source_handle = source_handle;
    dnd.payload.clear();
    dnd.payload.push_str(trimmed);
    dnd.label = label;
    dnd.icon_hint = icon_hint;
    dnd.mime = mime;
    HAS_PENDING_PRESENT.store(true, Ordering::Release);
    serial_println!(
        "[DND] Started drag from handle={} mime={} label='{}'",
        source_handle,
        mime,
        dnd.label
    );
}

#[inline]
pub fn dnd_is_active() -> bool {
    ACTIVE_DND.lock().active
}

/// Returns `(label, mime, icon_hint)` for the active drag ghost badge rendered by `ArtanDesktop`.
pub fn dnd_active_badge() -> Option<(String, u32, String)> {
    let dnd = ACTIVE_DND.lock();
    if dnd.active {
        Some((dnd.label.clone(), dnd.mime, dnd.icon_hint.clone()))
    } else {
        None
    }
}

/// Returns the active drag MIME type if a cross-app drag session is in flight.
pub fn dnd_active_mime() -> Option<u32> {
    let dnd = ACTIVE_DND.lock();
    if dnd.active {
        Some(dnd.mime)
    } else {
        None
    }
}

/// Cancels any active cross-app drag-and-drop session.
pub fn dnd_cancel() -> bool {
    let mut dnd = ACTIVE_DND.lock();
    if !dnd.active {
        return false;
    }
    dnd.active = false;
    dnd.payload.clear();
    dnd.label.clear();
    dnd.icon_hint.clear();
    true
}

/// Completes the active drag-and-drop session by delivering its payload onto `target_handle`.
pub fn dnd_deliver_drop(target_handle: u64, local_x: i32, local_y: i32) -> bool {
    let (payload, mime, source) = {
        let mut dnd = ACTIVE_DND.lock();
        if !dnd.active {
            return false;
        }
        dnd.active = false;
        let p = core::mem::take(&mut dnd.payload);
        dnd.label.clear();
        dnd.icon_hint.clear();
        (p, dnd.mime, dnd.source_handle)
    };
    if target_handle == 0 || target_handle == source || payload.is_empty() {
        return false;
    }

    let mut tbl = IPC_WINDOWS.lock();
    let Some(slot) = tbl.slots.iter_mut().find(|s| s.handle == target_handle) else {
        return false;
    };
    if slot.closed_by_client || slot.closed_by_wm {
        return false;
    }
    let plen = payload.len() as i32;
    slot.pending_drop = Some((payload, mime));
    slot.events.push_back(WinEvent {
        kind: win_event::DND_DROP,
        a: local_x,
        b: local_y,
        c: mime as i32,
        d: plen,
        _pad: 0,
    });
    if source != 0 && (mime == clipboard_mime::FILE_PATHS || mime == clipboard_mime::FILE_CUT) {
        if let Some(src_slot) = tbl.slots.iter_mut().find(|s| s.handle == source) {
            if !src_slot.closed_by_client && !src_slot.closed_by_wm {
                src_slot.events.push_back(WinEvent {
                    kind: win_event::SHELL_CMD,
                    a: artan_shared::shell_cmd::DND_SOURCE_REFRESH,
                    ..WinEvent::default()
                });
            }
        }
    }
    HAS_PENDING_PRESENT.store(true, Ordering::Release);
    serial_println!(
        "[DND] Delivered drop ({} B, mime={}) -> handle={} at ({}, {})",
        plen,
        mime,
        target_handle,
        local_x,
        local_y
    );
    true
}

/// Returns `true` if `handle` is currently open and owned by `owner_pid`.
pub fn window_belongs_to(owner_pid: u64, handle: u64) -> bool {
    let tbl = IPC_WINDOWS.lock();
    tbl.slots
        .iter()
        .any(|s| s.handle == handle && s.owner_pid == owner_pid && !s.closed_by_wm)
}

static FOCUSED_IPC_HANDLE: AtomicU64 = AtomicU64::new(0);

/// Updates the lock-free snapshot of the focused Ring 3 window handle (`None` = kernel/desktop).
#[inline]
pub fn set_focused_ipc_handle(handle: Option<u64>) {
    FOCUSED_IPC_HANDLE.store(handle.unwrap_or(0), Ordering::Release);
}

/// Returns the currently focused Ring 3 window handle (for focus-scoped `SYS_INPUT_POLL`).
#[inline]
pub fn focused_ipc_handle() -> Option<u64> {
    let h = FOCUSED_IPC_HANDLE.load(Ordering::Acquire);
    if h == 0 { None } else { Some(h) }
}

/// Delivers an asynchronous native System Dialog result back to the requesting Ring 3 window.
pub fn push_dialog_result(
    handle: u64,
    tag: u32,
    accepted: bool,
    color_rgb: u32,
    text: String,
) {
    let mut tbl = IPC_WINDOWS.lock();
    let Some(slot) = tbl.slots.iter_mut().find(|s| s.handle == handle) else {
        return;
    };
    if slot.closed_by_client || slot.closed_by_wm {
        return;
    }
    let plen = text.len() as i32;
    slot.pending_dialog_result = Some((tag, accepted, color_rgb, text));
    slot.events.push_back(WinEvent {
        kind: win_event::DIALOG_RESULT,
        a: if accepted { 1 } else { 0 },
        b: tag as i32,
        c: color_rgb as i32,
        d: plen,
        _pad: 0,
    });
    HAS_PENDING_PRESENT.store(true, Ordering::Release);
}

/// Consumes the pending System Dialog result owned by `owner_pid`'s `handle` (`SYS_DIALOG::TAKE_RESULT`).
pub fn take_dialog_result(owner_pid: u64, handle: u64) -> Option<(u32, bool, u32, String)> {
    let mut tbl = IPC_WINDOWS.lock();
    let slot = tbl
        .slots
        .iter_mut()
        .find(|s| s.handle == handle && s.owner_pid == owner_pid)?;
    slot.pending_dialog_result.take()
}

/// Returns `(owner_pid, handle)` for the first open window matching `app_id` (case-insensitive).
pub fn find_window_by_app_id(app_id: &str) -> Option<(u64, u64)> {
    if app_id.is_empty() {
        return None;
    }
    let tbl = IPC_WINDOWS.lock();
    tbl.slots
        .iter()
        .find(|s| {
            !s.closed_by_client
                && !s.closed_by_wm
                && s.app_id.eq_ignore_ascii_case(app_id)
        })
        .map(|s| (s.owner_pid, s.handle))
}

/// Delivers fresh launch arguments (`win_event::OPEN_ARGS`) to an already-open single-instance window.
pub fn push_open_args_by_app_id(app_id: &str, args: String) -> Option<(u64, u64)> {
    if app_id.is_empty() {
        return None;
    }
    let mut tbl = IPC_WINDOWS.lock();
    let slot = tbl.slots.iter_mut().find(|s| {
        !s.closed_by_client
            && !s.closed_by_wm
            && s.app_id.eq_ignore_ascii_case(app_id)
    })?;
    let plen = args.len() as i32;
    slot.pending_open_args = Some(args);
    slot.events.push_back(WinEvent {
        kind: win_event::OPEN_ARGS,
        a: plen,
        b: 0,
        c: 0,
        d: 0,
        _pad: 0,
    });
    HAS_PENDING_PRESENT.store(true, Ordering::Release);
    Some((slot.owner_pid, slot.handle))
}

/// Consumes pending deep-link launch arguments (`SYS_DIALOG::TAKE_OPEN_ARGS`).
pub fn take_open_args(owner_pid: u64, handle: u64) -> Option<String> {
    let mut tbl = IPC_WINDOWS.lock();
    let slot = tbl
        .slots
        .iter_mut()
        .find(|s| s.handle == handle && s.owner_pid == owner_pid)?;
    slot.pending_open_args.take()
}

/// Consumes the pending dropped payload owned by `owner_pid`'s `handle` (`SYS_DND_TAKE_DROP`).
pub fn dnd_take_drop(owner_pid: u64, handle: u64) -> Option<(String, u32)> {
    let mut tbl = IPC_WINDOWS.lock();
    let slot = tbl
        .slots
        .iter_mut()
        .find(|s| s.handle == handle && s.owner_pid == owner_pid)?;
    slot.pending_drop.take()
}

/// Metadata handed off to `ArtanDesktop` when a Ring 3 app opens a new window.
pub struct PendingRemoteSpawn {
    pub handle: u64,
    pub owner_pid: u64,
    pub title: String,
    pub app_id: String,
    pub width: i32,
    pub height: i32,
    pub min_width: i32,
    pub min_height: i32,
    pub flags: u32,
    pub custom_icon: Option<ImageBuffer>,
}

struct RemoteWindowSlot {
    handle: u64,
    owner_pid: u64,
    title: String,
    app_id: String,
    initial_w: u32,
    initial_h: u32,
    min_w: u32,
    min_h: u32,
    flags: u32,
    shm_id: u64,
    buf_w: u32,
    buf_h: u32,
    present_seq: u64,
    pending_dirty: Option<(u32, u32, u32, u32)>,
    needs_full_sync: bool,
    title_dirty: bool,
    pending_spawn: bool,
    closed_by_client: bool,
    closed_by_wm: bool,
    events: VecDeque<WinEvent>,
    pending_drop: Option<(String, u32)>,
    pending_dialog_result: Option<(u32, bool, u32, String)>,
    pending_open_args: Option<String>,
    cursor_kind: u32,
    custom_icon: Option<ImageBuffer>,
}

/// Asynchronous window-control command queued by a Ring 3 application (`SYS_WIN_CTL`).
#[derive(Debug, Clone, Copy)]
pub struct WinCtlReq {
    pub handle: u64,
    pub op: u64,
    pub arg: u64,
}

static PENDING_WIN_CTL: IrqSpinLock<Vec<WinCtlReq>> = IrqSpinLock::new(Vec::new());
static HAS_CURSOR_UPDATE: AtomicBool = AtomicBool::new(false);

/// Returns `true` and clears the flag if any Ring 3 window changed its cursor shape.
#[inline]
pub fn take_cursor_flag() -> bool {
    HAS_CURSOR_UPDATE.swap(false, Ordering::AcqRel)
}

/// Queues a `SYS_WIN_CTL` window-management request (drag, minimize, maximize, close, cursor).
pub fn push_win_ctl(owner_pid: u64, handle: u64, op: u64, arg: u64) -> Result<(), &'static str> {
    if op == artan_shared::win_ctl::SET_CURSOR {
        let mut tbl = IPC_WINDOWS.lock();
        let slot = tbl
            .slots
            .iter_mut()
            .find(|s| s.handle == handle && s.owner_pid == owner_pid && !s.closed_by_wm)
            .ok_or("IPC: Invalid window handle")?;
        let next = arg as u32;
        if slot.cursor_kind != next {
            slot.cursor_kind = next;
            HAS_CURSOR_UPDATE.store(true, Ordering::Release);
        }
        return Ok(());
    }

    // Verify ownership before enqueueing WM command.
    {
        let tbl = IPC_WINDOWS.lock();
        if !tbl
            .slots
            .iter()
            .any(|s| s.handle == handle && s.owner_pid == owner_pid && !s.closed_by_wm)
        {
            return Err("IPC: Invalid window handle");
        }
    }

    let mut q = PENDING_WIN_CTL.lock();
    if q.len() < 64 {
        q.push(WinCtlReq { handle, op, arg });
    }
    HAS_PENDING_PRESENT.store(true, Ordering::Release);
    Ok(())
}

/// Drains all queued `SYS_WIN_CTL` requests for execution on `PID 0` inside `WindowManager`.
pub fn take_pending_win_ctl() -> Vec<WinCtlReq> {
    let mut q = PENDING_WIN_CTL.lock();
    if q.is_empty() {
        return Vec::new();
    }
    core::mem::take(&mut *q)
}

/// Returns the active [`artan_shared::cursor_kind`] requested by Ring 3 window `handle`.
pub fn window_cursor_kind(handle: u64) -> u32 {
    let tbl = IPC_WINDOWS.lock();
    tbl.slots
        .iter()
        .find(|s| s.handle == handle)
        .map(|s| s.cursor_kind)
        .unwrap_or(artan_shared::cursor_kind::ARROW)
}

struct IpcWindowTable {
    slots: Vec<RemoteWindowSlot>,
    next_handle: u64,
}

impl IpcWindowTable {
    const fn new() -> Self {
        Self {
            slots: Vec::new(),
            next_handle: 1,
        }
    }
}

static IPC_WINDOWS: IrqSpinLock<IpcWindowTable> = IrqSpinLock::new(IpcWindowTable::new());

/// Fast lock-free wakeup flag set whenever a Ring 3 window presents a new frame or updates title.
static HAS_PENDING_PRESENT: AtomicBool = AtomicBool::new(false);

/// Returns `true` and clears the flag if any Ring 3 window presented a new frame since the last poll.
#[inline]
pub fn take_present_flag() -> bool {
    HAS_PENDING_PRESENT.swap(false, Ordering::AcqRel)
}

/// Per-PID optional custom PNG icon registered by the `.artapp` loader (Phase 14D) before spawn.
static PID_ICONS: IrqSpinLock<Vec<(u64, ImageBuffer)>> = IrqSpinLock::new(Vec::new());

/// Persistent `app_id -> ImageBuffer` map populated by `.artapp` packages for race-free window icon binding.
static APP_ID_ICONS: IrqSpinLock<Vec<(String, ImageBuffer)>> = IrqSpinLock::new(Vec::new());

/// Cached `SharedThemeInfo` synchronized by `ArtanDesktop` on boot and every Light/Dark theme switch.
static ACTIVE_SHARED_THEME: IrqSpinLock<SharedThemeInfo> = IrqSpinLock::new(SharedThemeInfo {
    is_light: 0,
    bg: 0x0B1020,
    surface: 0x131B2E,
    surface_alt: 0x1C263B,
    border: 0x334155,
    border_focus: 0x38BDF8,
    accent: 0x38BDF8,
    accent_hover: 0x7DD3FC,
    text_primary: 0xF1F5F9,
    text_muted: 0x94A3B8,
    ok_green: 0x22C55E,
    warn_amber: 0xF59E0B,
    danger_red: 0xEF4444,
    launcher_blur: 8,
    launcher_alpha: 214,
});

/// Registers a decoded `.artapp` PNG icon for `pid` so its first created window displays it automatically.
#[allow(dead_code)]
pub fn register_pid_icon(pid: u64, icon: ImageBuffer) {
    let mut icons = PID_ICONS.lock();
    icons.retain(|(p, _)| *p != pid);
    icons.push((pid, icon));
}

/// Registers an embedded `.artapp` PNG icon keyed by `app_id` (race-free across Ring 3 scheduling).
pub fn register_app_id_icon(app_id: &str, icon: ImageBuffer) {
    let mut tbl = APP_ID_ICONS.lock();
    if let Some(existing) = tbl.iter_mut().find(|(id, _)| id == app_id) {
        existing.1 = icon;
        return;
    }
    if tbl.len() >= 64 {
        tbl.remove(0);
    }
    tbl.push((String::from(app_id), icon));
}

fn lookup_app_id_icon(app_id: &str) -> Option<ImageBuffer> {
    APP_ID_ICONS
        .lock()
        .iter()
        .find(|(id, _)| id == app_id)
        .map(|(_, img)| img.clone())
}

fn take_pid_icon(pid: u64) -> Option<ImageBuffer> {
    let mut icons = PID_ICONS.lock();
    if let Some(pos) = icons.iter().position(|(p, _)| *p == pid) {
        Some(icons.remove(pos).1)
    } else {
        None
    }
}

/// Publishes the active Artan UI theme into `ACTIVE_SHARED_THEME` and notifies all Ring 3 GUI windows.
pub fn publish_theme(theme: &ArtanTheme, notify_windows: bool) {
    let fx = crate::ui::effects::config();
    let ps = crate::ui::effects::is_power_saver_active();
    let info = SharedThemeInfo {
        is_light: if theme.is_light() { 1 } else { 0 },
        bg: theme.canvas.0,
        surface: theme.surface.0,
        surface_alt: theme.surface_alt.0,
        border: theme.border_inactive.0,
        border_focus: theme.border_active.0,
        accent: theme.accent.0,
        accent_hover: theme.dir_cyan.0,
        text_primary: theme.text_primary.0,
        text_muted: theme.text_muted.0,
        ok_green: theme.ok_green.0,
        warn_amber: theme.warn_amber.0,
        danger_red: theme.danger_red.0,
        launcher_blur: if ps { 0 } else { fx.launcher_blur as u32 },
        launcher_alpha: if ps { 255 } else { fx.launcher_alpha as u32 },
    };
    *ACTIVE_SHARED_THEME.lock() = info;

    if notify_windows {
        let mut tbl = IPC_WINDOWS.lock();
        let ev = WinEvent {
            kind: win_event::THEME_CHANGED,
            a: info.is_light as i32,
            ..WinEvent::default()
        };
        for slot in tbl.slots.iter_mut() {
            if !slot.closed_by_client && !slot.closed_by_wm {
                if slot.events.len() < MAX_EVENTS_PER_WINDOW {
                    slot.events.push_back(ev);
                }
            }
        }
    }
}

/// Synchronizes updated Launcher blur/opacity FX into `ACTIVE_SHARED_THEME` and notifies open Ring 3 windows.
pub fn refresh_shared_fx() {
    let fx = crate::ui::effects::config();
    let ps = crate::ui::effects::is_power_saver_active();
    let is_light = {
        let mut info = ACTIVE_SHARED_THEME.lock();
        info.launcher_blur = if ps { 0 } else { fx.launcher_blur as u32 };
        info.launcher_alpha = if ps { 255 } else { fx.launcher_alpha as u32 };
        info.is_light as i32
    };
    let mut tbl = IPC_WINDOWS.lock();
    let ev = WinEvent {
        kind: win_event::THEME_CHANGED,
        a: is_light,
        ..WinEvent::default()
    };
    for slot in tbl.slots.iter_mut() {
        if !slot.closed_by_client && !slot.closed_by_wm {
            if slot.events.len() < MAX_EVENTS_PER_WINDOW {
                slot.events.push_back(ev);
            }
        }
    }
}

/// Returns the active [`SharedThemeInfo`] snapshot for `SYS_GET_THEME`.
pub fn current_shared_theme() -> SharedThemeInfo {
    *ACTIVE_SHARED_THEME.lock()
}

/// Broadcasts `WIN_EVENT_FONT_CHANGED` to all open Ring 3 windows so they clear glyph caches and redraw.
pub fn notify_font_changed() {
    let mut tbl = IPC_WINDOWS.lock();
    let ev = WinEvent {
        kind: win_event::FONT_CHANGED,
        ..WinEvent::default()
    };
    for slot in tbl.slots.iter_mut() {
        if !slot.closed_by_client && !slot.closed_by_wm && slot.events.len() < MAX_EVENTS_PER_WINDOW {
            slot.events.push_back(ev);
        }
    }
}

/// Broadcasts `WIN_EVENT_LANG_CHANGED` to all open Ring 3 windows so they reload `.artloc` catalogs and redraw.
pub fn notify_lang_changed() {
    let mut tbl = IPC_WINDOWS.lock();
    let ev = WinEvent {
        kind: win_event::LANG_CHANGED,
        ..WinEvent::default()
    };
    for slot in tbl.slots.iter_mut() {
        if !slot.closed_by_client && !slot.closed_by_wm && slot.events.len() < MAX_EVENTS_PER_WINDOW {
            slot.events.push_back(ev);
        }
    }
    HAS_PENDING_PRESENT.store(true, Ordering::Release);
}

/// Creates a new Ring 3 desktop window entry queued for spawning on `PID 0` (`SYS_WIN_CREATE`).
#[allow(clippy::too_many_arguments)]
pub fn create_window(
    owner_pid: u64,
    title: String,
    app_id: String,
    width: u32,
    height: u32,
    min_w: u32,
    min_h: u32,
    shm_id: u64,
    flags: u32,
) -> Result<u64, &'static str> {
    let min_h_floor = if (flags
        & (artan_shared::win_flags::BORDERLESS
            | artan_shared::win_flags::HIDE_TITLEBAR
            | artan_shared::win_flags::LAYER_BACKGROUND
            | artan_shared::win_flags::LAYER_PANEL
            | artan_shared::win_flags::LAYER_OVERLAY))
        != 0
    {
        32
    } else {
        120
    };
    let w = width.clamp(160, 1920);
    let h = height.clamp(min_h_floor, 1080);
    let mw = min_w.clamp(160, w);
    let mh = min_h.clamp(min_h_floor, h);

    if shm_id != 0 && !shm::retain_kernel(owner_pid, shm_id) {
        return Err("IPC: Invalid or unauthorized shm_id");
    }

    let custom_icon = take_pid_icon(owner_pid).or_else(|| lookup_app_id_icon(&app_id));

    let mut tbl = IPC_WINDOWS.lock();
    if tbl.slots.len() >= MAX_IPC_WINDOWS {
        drop(tbl);
        if shm_id != 0 {
            shm::release_kernel(shm_id);
        }
        return Err("IPC: Window table full");
    }

    let handle = tbl.next_handle;
    tbl.next_handle += 1;
    serial_println!(
        "[IPC] SYS_WIN_CREATE PID={} handle={} title='{}' {}x{} shm={}",
        owner_pid,
        handle,
        title,
        w,
        h,
        shm_id
    );
    tbl.slots.push(RemoteWindowSlot {
        handle,
        owner_pid,
        title,
        app_id,
        initial_w: w,
        initial_h: h,
        min_w: mw,
        min_h: mh,
        flags,
        shm_id,
        buf_w: w,
        buf_h: h,
        present_seq: if shm_id != 0 { 1 } else { 0 },
        pending_dirty: None,
        needs_full_sync: true,
        title_dirty: false,
        pending_spawn: true,
        closed_by_client: false,
        closed_by_wm: false,
        events: VecDeque::new(),
        pending_drop: None,
        pending_dialog_result: None,
        pending_open_args: None,
        cursor_kind: artan_shared::cursor_kind::ARROW,
        custom_icon,
    });
    Ok(handle)
}

/// Presents full updated SHM pixels from a Ring 3 application (`SYS_WIN_PRESENT`).
pub fn present_window(
    owner_pid: u64,
    handle: u64,
    shm_id: u64,
    width: u32,
    height: u32,
) -> Result<(), &'static str> {
    present_window_inner(owner_pid, handle, shm_id, width, height, None)
}

/// Presents a dirty sub-rectangle `(dx, dy, dw, dh)` of SHM pixels (`SYS_WIN_PRESENT_RECT`).
#[allow(clippy::too_many_arguments)]
pub fn present_window_rect(
    owner_pid: u64,
    handle: u64,
    shm_id: u64,
    width: u32,
    height: u32,
    dx: u32,
    dy: u32,
    dw: u32,
    dh: u32,
) -> Result<(), &'static str> {
    let dirty = if dw > 0 && dh > 0 {
        Some((dx, dy, dw, dh))
    } else {
        None
    };
    present_window_inner(owner_pid, handle, shm_id, width, height, dirty)
}

fn union_dirty_rect(
    cur: Option<(u32, u32, u32, u32)>,
    add: (u32, u32, u32, u32),
) -> (u32, u32, u32, u32) {
    match cur {
        None => add,
        Some((ax, ay, aw, ah)) => {
            let x0 = ax.min(add.0);
            let y0 = ay.min(add.1);
            let x1 = ax.saturating_add(aw).max(add.0.saturating_add(add.2));
            let y1 = ay.saturating_add(ah).max(add.1.saturating_add(add.3));
            (x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0))
        }
    }
}

fn present_window_inner(
    owner_pid: u64,
    handle: u64,
    shm_id: u64,
    width: u32,
    height: u32,
    dirty_opt: Option<(u32, u32, u32, u32)>,
) -> Result<(), &'static str> {
    let w = width.clamp(1, 1920);
    let h = height.clamp(1, 1080);

    // Check if shm_id changed; retain new SHM before taking IPC lock to avoid lock nesting.
    let old_shm = {
        let tbl = IPC_WINDOWS.lock();
        let slot = tbl
            .slots
            .iter()
            .find(|s| s.handle == handle && s.owner_pid == owner_pid && !s.closed_by_wm)
            .ok_or("IPC: Window not found")?;
        slot.shm_id
    };

    let swapped = shm_id != 0 && shm_id != old_shm;
    if swapped && !shm::retain_kernel(owner_pid, shm_id) {
        return Err("IPC: Unauthorized shm_id in present");
    }

    let mut release_old = 0u64;
    {
        let mut tbl = IPC_WINDOWS.lock();
        let Some(slot) = tbl
            .slots
            .iter_mut()
            .find(|s| s.handle == handle && s.owner_pid == owner_pid && !s.closed_by_wm)
        else {
            drop(tbl);
            if swapped {
                shm::release_kernel(shm_id);
            }
            return Err("IPC: Window closed");
        };

        let resized = slot.buf_w != w || slot.buf_h != h;
        if swapped {
            release_old = slot.shm_id;
            slot.shm_id = shm_id;
        }
        slot.buf_w = w;
        slot.buf_h = h;
        if resized || dirty_opt.is_none() {
            slot.needs_full_sync = true;
            slot.pending_dirty = None;
        } else if let Some(d) = dirty_opt {
            if !slot.needs_full_sync {
                slot.pending_dirty = Some(union_dirty_rect(slot.pending_dirty, d));
            }
        }
        slot.present_seq = slot.present_seq.wrapping_add(1);
    }

    HAS_PENDING_PRESENT.store(true, Ordering::Release);
    if release_old != 0 {
        shm::release_kernel(release_old);
    }
    Ok(())
}

/// Polls the next queued [`WinEvent`] for a Ring 3 application (`SYS_WIN_POLL_EVENT`).
pub fn poll_event(owner_pid: u64, handle: u64) -> Result<Option<WinEvent>, &'static str> {
    let mut tbl = IPC_WINDOWS.lock();
    let slot = tbl
        .slots
        .iter_mut()
        .find(|s| s.handle == handle && s.owner_pid == owner_pid)
        .ok_or("IPC: Invalid window handle")?;

    if let Some(ev) = slot.events.pop_front() {
        return Ok(Some(ev));
    }
    if slot.closed_by_wm {
        return Ok(Some(WinEvent {
            kind: win_event::CLOSE_REQ,
            ..WinEvent::default()
        }));
    }
    Ok(None)
}

/// Updates the title-bar caption of a Ring 3 window (`SYS_WIN_SET_TITLE`).
pub fn set_title(owner_pid: u64, handle: u64, new_title: String) -> Result<(), &'static str> {
    let mut tbl = IPC_WINDOWS.lock();
    let slot = tbl
        .slots
        .iter_mut()
        .find(|s| s.handle == handle && s.owner_pid == owner_pid)
        .ok_or("IPC: Invalid window handle")?;
    slot.title = new_title;
    slot.title_dirty = true;
    HAS_PENDING_PRESENT.store(true, Ordering::Release);
    Ok(())
}

/// Marks a window closed from the Ring 3 client side (`SYS_WIN_CLOSE`).
pub fn close_from_client(owner_pid: u64, handle: u64) -> Result<(), &'static str> {
    let mut tbl = IPC_WINDOWS.lock();
    let slot = tbl
        .slots
        .iter_mut()
        .find(|s| s.handle == handle && s.owner_pid == owner_pid)
        .ok_or("IPC: Invalid window handle")?;
    slot.closed_by_client = true;
    Ok(())
}

/// Marks all remote windows owned by `pid` as closed when the process exits or crashes.
pub fn on_pid_exit(pid: u64) {
    PID_ICONS.lock().retain(|(p, _)| *p != pid);
    let mut release_shms = Vec::new();
    {
        let mut tbl = IPC_WINDOWS.lock();
        let mut i = 0usize;
        while i < tbl.slots.len() {
            if tbl.slots[i].owner_pid == pid {
                tbl.slots[i].closed_by_client = true;
                // If never spawned into WindowManager yet, remove immediately!
                if tbl.slots[i].pending_spawn || tbl.slots[i].closed_by_wm {
                    let s = tbl.slots.remove(i);
                    if s.shm_id != 0 {
                        release_shms.push(s.shm_id);
                    }
                    continue;
                }
            }
            i += 1;
        }
    }
    for sid in release_shms {
        shm::release_kernel(sid);
    }
}

/// Drains all newly created Ring 3 windows awaiting host creation inside `WindowManager` (`PID 0`).
pub fn take_pending_spawns() -> Vec<PendingRemoteSpawn> {
    let mut out = Vec::new();
    let mut tbl = IPC_WINDOWS.lock();
    for slot in tbl.slots.iter_mut() {
        if slot.pending_spawn && !slot.closed_by_client {
            slot.pending_spawn = false;
            out.push(PendingRemoteSpawn {
                handle: slot.handle,
                owner_pid: slot.owner_pid,
                title: slot.title.clone(),
                app_id: slot.app_id.clone(),
                width: slot.initial_w as i32,
                height: slot.initial_h as i32,
                min_width: slot.min_w as i32,
                min_height: slot.min_h as i32,
                flags: slot.flags,
                custom_icon: slot.custom_icon.take(),
            });
        }
    }
    out
}

/// Drains and discards any pending Ring 3 window spawns (called during Sign Out / Switch User teardown).
pub fn discard_pending_spawns() {
    let mut tbl = IPC_WINDOWS.lock();
    for slot in tbl.slots.iter_mut() {
        slot.pending_spawn = false;
        slot.closed_by_wm = true;
    }
    HAS_PENDING_PRESENT.store(false, Ordering::Release);
}

/// Pushes an input or lifecycle [`WinEvent`] from `PID 0` to the Ring 3 window's event queue.
pub fn push_event(handle: u64, ev: WinEvent) {
    let mut tbl = IPC_WINDOWS.lock();
    let Some(slot) = tbl.slots.iter_mut().find(|s| s.handle == handle) else {
        return;
    };
    if slot.closed_by_client || slot.closed_by_wm {
        return;
    }

    // Coalesce consecutive MOUSE_MOVE, RESIZE, or WORK_AREA_CHANGED events so fast dragging never overflows the queue.
    if ev.kind == win_event::MOUSE_MOVE
        || ev.kind == win_event::RESIZE
        || ev.kind == win_event::WORK_AREA_CHANGED
    {
        if let Some(last) = slot.events.back_mut() {
            if last.kind == ev.kind {
                *last = ev;
                return;
            }
        }
    }

    if slot.events.len() >= MAX_EVENTS_PER_WINDOW {
        // Drop oldest motion event if possible; otherwise drop front.
        if let Some(pos) = slot.events.iter().position(|e| e.kind == win_event::MOUSE_MOVE) {
            slot.events.remove(pos);
        } else {
            slot.events.pop_front();
        }
    }
    slot.events.push_back(ev);
}

/// Synchronizes presented SHM pixels (full or dirty-rect), title updates, and close flags for a hosted `RemoteWindowApp`.
///
/// Returns `(pixels_updated, updated_title, should_close)`.
pub fn sync_present(
    handle: u64,
    last_seq: &mut u64,
    dst_w: &mut u32,
    dst_h: &mut u32,
    dst_pixels: &mut Vec<u32>,
) -> (bool, Option<String>, bool) {
    let (shm_id, bw, bh, seq, needs_full, dirty_opt, title_update, closed) = {
        let mut tbl = IPC_WINDOWS.lock();
        let Some(slot) = tbl.slots.iter_mut().find(|s| s.handle == handle) else {
            return (false, None, true);
        };
        let title = if slot.title_dirty {
            slot.title_dirty = false;
            Some(slot.title.clone())
        } else {
            None
        };
        let nf = slot.needs_full_sync;
        let dr = slot.pending_dirty.take();
        slot.needs_full_sync = false;
        (
            slot.shm_id,
            slot.buf_w,
            slot.buf_h,
            slot.present_seq,
            nf,
            dr,
            title,
            slot.closed_by_client,
        )
    };

    if closed {
        return (false, title_update, true);
    }

    let mut updated = false;
    if seq != *last_seq && shm_id != 0 && bw > 0 && bh > 0 {
        let need = (bw as usize).saturating_mul(bh as usize);
        let size_match = dst_pixels.len() == need && *dst_w == bw && *dst_h == bh;
        let copied = if size_match && !needs_full {
            if let Some((dx, dy, dw, dh)) = dirty_opt {
                shm::copy_u32_rect(shm_id, dst_pixels, bw, bh, dx, dy, dw, dh)
            } else {
                shm::copy_u32_pixels(shm_id, dst_pixels)
            }
        } else {
            if dst_pixels.len() != need {
                dst_pixels.resize(need, 0);
            }
            shm::copy_u32_pixels(shm_id, dst_pixels)
        };
        if copied {
            *dst_w = bw;
            *dst_h = bh;
            *last_seq = seq;
            updated = true;
        }
    }

    (updated, title_update, false)
}

/// Synchronizes presented SHM pixels for `artan.shell`, copying ONLY the declared `regions`
/// sub-rectangles when they cover less than 75% of the full screen buffer (cutting panel
/// clock/dock/tray SHM bandwidth by ~7×!).
pub fn sync_present_regions(
    handle: u64,
    last_seq: &mut u64,
    dst_w: &mut u32,
    dst_h: &mut u32,
    dst_pixels: &mut Vec<u32>,
    regions: &[artan_shared::ShellRegion],
) -> (bool, Option<String>, bool) {
    let (shm_id, bw, bh, seq, dirty_opt, needs_full, title_update, closed) = {
        let mut tbl = IPC_WINDOWS.lock();
        let Some(slot) = tbl.slots.iter_mut().find(|s| s.handle == handle) else {
            return (false, None, true);
        };
        let title = if slot.title_dirty {
            slot.title_dirty = false;
            Some(slot.title.clone())
        } else {
            None
        };
        let nf = slot.needs_full_sync;
        let dr = slot.pending_dirty.take();
        slot.needs_full_sync = false;
        (
            slot.shm_id,
            slot.buf_w,
            slot.buf_h,
            slot.present_seq,
            dr,
            nf,
            title,
            slot.closed_by_client,
        )
    };

    if closed {
        return (false, title_update, true);
    }

    let mut updated = false;
    if seq != *last_seq && shm_id != 0 && bw > 0 && bh > 0 {
        let need = (bw as usize).saturating_mul(bh as usize);
        let size_match = dst_pixels.len() == need && *dst_w == bw && *dst_h == bh;
        let copied = if let Some((dx, dy, dw, dh)) = dirty_opt.filter(|_| size_match && !needs_full) {
            shm::copy_u32_rect(shm_id, dst_pixels, bw, bh, dx, dy, dw, dh)
        } else if size_match && !regions.is_empty() {
            let mut area: usize = 0;
            for r in regions {
                if r.w > 0 && r.h > 0 {
                    area = area.saturating_add((r.w as usize).saturating_mul(r.h as usize));
                }
            }
            if area > 0 && area < (need.saturating_mul(3)) / 4 {
                let mut ok = true;
                for r in regions {
                    if r.w <= 0 || r.h <= 0 {
                        continue;
                    }
                    let rx = r.x.max(0) as u32;
                    let ry = r.y.max(0) as u32;
                    let rx1 = r.x.saturating_add(r.w).max(0) as u32;
                    let ry1 = r.y.saturating_add(r.h).max(0) as u32;
                    if rx1 > rx && ry1 > ry {
                        if !shm::copy_u32_rect(
                            shm_id,
                            dst_pixels,
                            bw,
                            bh,
                            rx,
                            ry,
                            rx1 - rx,
                            ry1 - ry,
                        ) {
                            ok = false;
                            break;
                        }
                    }
                }
                ok
            } else {
                shm::copy_u32_pixels(shm_id, dst_pixels)
            }
        } else {
            if dst_pixels.len() != need {
                dst_pixels.resize(need, 0);
            }
            shm::copy_u32_pixels(shm_id, dst_pixels)
        };
        if copied {
            *dst_w = bw;
            *dst_h = bh;
            *last_seq = seq;
            updated = true;
        }
    }

    (updated, title_update, false)
}

/// Checks whether a window opts into client-side close confirmation (`win_flags::CONFIRM_CLOSE`).
/// Returns `false` if the close was deferred to the Ring 3 client via `CLOSE_REQ` (keep window alive),
/// or `true` if `WindowManager` should proceed with immediate destruction.
pub fn request_client_close(handle: u64) -> bool {
    let mut tbl = IPC_WINDOWS.lock();
    let Some(slot) = tbl.slots.iter_mut().find(|s| s.handle == handle) else {
        return true;
    };
    if (slot.flags & artan_shared::win_flags::CONFIRM_CLOSE) != 0 && !slot.closed_by_client {
        if slot.events.len() < MAX_EVENTS_PER_WINDOW {
            slot.events.push_back(WinEvent {
                kind: win_event::CLOSE_REQ,
                ..WinEvent::default()
            });
        }
        return false;
    }
    true
}

/// Called when `WindowManager` destroys a `RemoteWindowApp` (user clicked `×` or process exited).
/// Sends `CLOSE_REQ`, removes the IPC slot, and releases the kernel SHM reference.
pub fn mark_wm_closed(handle: u64) {
    let mut release_shm = 0u64;
    {
        let mut tbl = IPC_WINDOWS.lock();
        if let Some(pos) = tbl.slots.iter().position(|s| s.handle == handle) {
            let slot = &mut tbl.slots[pos];
            slot.closed_by_wm = true;
            if slot.closed_by_client {
                let removed = tbl.slots.remove(pos);
                release_shm = removed.shm_id;
            } else {
                // Keep slot briefly with CLOSE_REQ so client sees it on next poll; release SHM now!
                release_shm = slot.shm_id;
                slot.shm_id = 0;
                slot.events.push_back(WinEvent {
                    kind: win_event::CLOSE_REQ,
                    ..WinEvent::default()
                });
            }
        }
    }
    if release_shm != 0 {
        shm::release_kernel(release_shm);
    }
}
