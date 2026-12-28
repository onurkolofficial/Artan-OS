//! # Artan UI Notification Center & Live Toast Banners (`kernel/src/ui/notifications.rs`)
//!
//! Phase 17B system notification service and Artan frosted-glass UI:
//! - Thread-safe global [`push`] callable from kernel subsystems, shell `notify`,
//!   and Ring 3 apps via `SYS_NOTIFY`.
//! - Up to `3` live stacked Toast banners sliding cleanly near the panel corner
//!   with tone-colored accents (`Info`, `Success`, `Warning`, `Error`), subtle
//!   expiry progress bars, and click-to-dismiss `×` buttons.
//! - Persistent frosted-glass **Notification Center** drawer wired to the panel's
//!   Bell icon (`PanelHit::NotificationBell`) with **Do Not Disturb** toggle and
//!   one-click **Clear All**.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use artan_ui::{draw_notification_card, draw_toast_card, ToastTone};
use artan_shared::notify_tone;

use crate::drivers::{rtc, timer};
use crate::framebuffer::RgbColor;
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::ui::animation::{
    blend_rgb_u8, lerp_u8, modulate_alpha, Easing, HoverTransition, ScalarTween,
};
use crate::ui::bridge::{to_ui_rect, to_ui_theme, KernelPainter};
use crate::ui::compositor::Compositor;
use crate::ui::effects::GlassStyle;
use crate::ui::icons::{self, IconId};
use crate::ui::panel::{
    PanelMode, BOTTOM_BAR_H, DUAL_TOP_BAR_H, PANEL_FLOAT_MARGIN_X, PANEL_FLOAT_MARGIN_Y,
    TOP_ONLY_BAR_H,
};
use crate::ui::theme::{ArtanTheme, Rect};

const MAX_HISTORY: usize = 24;
const MAX_VISIBLE_TOASTS: usize = 3;
const TOAST_W: i32 = 316;
const TOAST_H: i32 = 68;
const TOAST_GAP: i32 = 8;
const TOAST_TTL_TICKS: u64 = 450; // 4.5 seconds @ 100 Hz
const TOAST_FADE_TICKS: u64 = 18;
const DRAWER_W: i32 = 368;
const DRAWER_H: i32 = 432;

/// Semantic tone of an Artan OS desktop notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyTone {
    Info,
    Success,
    Warning,
    Error,
}

impl NotifyTone {
    pub const fn from_u32(v: u32) -> Self {
        match v {
            notify_tone::SUCCESS => Self::Success,
            notify_tone::WARNING => Self::Warning,
            notify_tone::ERROR => Self::Error,
            _ => Self::Info,
        }
    }
}

/// Persistent notification record shown in the Notification Center drawer.
#[derive(Clone)]
pub struct NotificationItem {
    pub id: u64,
    pub source: String,
    pub title: String,
    pub body: String,
    pub time_str: String,
    pub tone: NotifyTone,
    pub read: bool,
}

/// Active ephemeral toast banner mirroring a freshly arrived notification.
#[derive(Clone)]
struct LiveToast {
    id: u64,
    title: String,
    body: String,
    tone: NotifyTone,
    created_tick: u64,
    dismiss_tick: Option<u64>,
}

struct NotificationStore {
    next_id: u64,
    history: Vec<NotificationItem>,
    toasts: Vec<LiveToast>,
}

impl NotificationStore {
    const fn new() -> Self {
        Self {
            next_id: 1,
            history: Vec::new(),
            toasts: Vec::new(),
        }
    }
}

/// Persistent per-app notification permission policy (`/Data/System/notifications.cfg`).
pub const NOTIFICATIONS_CFG_PATH: &str = "/Data/System/notifications.cfg";

static STORE: IrqSpinLock<NotificationStore> = IrqSpinLock::new(NotificationStore::new());
static BLOCKED_APPS: IrqSpinLock<Vec<String>> = IrqSpinLock::new(Vec::new());
static DND_ENABLED: AtomicBool = AtomicBool::new(false);
static NOTIFY_DIRTY: AtomicBool = AtomicBool::new(false);
static UNREAD_CACHE: AtomicU64 = AtomicU64::new(0);

fn save_blocked_apps_locked(list: &[String]) {
    let mut out = String::from("# Artan OS Per-App Notification Policy (app_id=block)\n");
    for id in list {
        out.push_str(id);
        out.push_str("=block\n");
    }
    crate::security::with_system_write(|| {
        let _ = crate::fs::write_file(NOTIFICATIONS_CFG_PATH, out.as_bytes());
        let _ = crate::fs::sync();
    });
}

/// Loads persisted per-app notification mute rules from `/Data/System/notifications.cfg`.
pub fn init() {
    let mut loaded: Vec<String> = Vec::new();
    if let Ok(bytes) = crate::fs::read_file(NOTIFICATIONS_CFG_PATH) {
        if let Ok(txt) = core::str::from_utf8(&bytes) {
            for line in txt.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = t.split_once('=') {
                    let id = k.trim().to_ascii_lowercase();
                    let val = v.trim();
                    let blocked = val.eq_ignore_ascii_case("block")
                        || val.eq_ignore_ascii_case("deny")
                        || val.eq_ignore_ascii_case("false")
                        || val == "0";
                    if blocked && !id.is_empty() && !loaded.iter().any(|s| s == &id) {
                        loaded.push(id);
                    }
                }
            }
        }
    }
    let count = loaded.len();
    *BLOCKED_APPS.lock() = loaded;
    serial_println!(
        "[NOTIFY] Loaded {} blocked app notification rule(s).",
        count
    );
}

/// Maps well-known kernel-dispatched notification source labels to their canonical `.artapp` IDs.
fn resolve_source_app_id(source: &str) -> Option<&'static str> {
    let low = source.trim().to_ascii_lowercase();
    match low.as_str() {
        "screenshot" | "screen recorder" | "capture" | "artan capture" => Some("artan.capture"),
        "camera" | "artan camera" => Some("artan.camera"),
        "settings" | "system settings" => Some("artan.settings"),
        "files" | "file manager" | "desktop" => Some("artan.filemanager"),
        "terminal" | "shell" => Some("artan.terminal"),
        "clock" | "alarm" | "timer" => Some("artan.clock"),
        "installer" => Some("artan.installer"),
        "photos" => Some("artan.photos"),
        "video" | "video player" => Some("artan.video"),
        "media" | "media player" => Some("artan.media"),
        "archive" | "archive manager" => Some("artan.archive"),
        "notepad" | "notes" => Some("artan.notepad"),
        "system monitor" | "monitor" => Some("artan.monitor"),
        "device manager" | "devices" => Some("artan.devices"),
        "calculator" => Some("artan.calculator"),
        _ => None,
    }
}

/// Returns `true` if `app_id` is currently allowed to display notifications.
pub fn is_app_allowed(app_id: &str) -> bool {
    let clean = app_id.trim();
    if clean.is_empty() {
        return true;
    }
    let blocked = BLOCKED_APPS.lock();
    !blocked.iter().any(|b| b.eq_ignore_ascii_case(clean))
}

/// Enables (`allowed = true`) or blocks (`allowed = false`) notifications for `app_id` and persists the rule.
pub fn set_app_allowed(app_id: &str, allowed: bool) -> Result<(), &'static str> {
    let clean = app_id.trim().to_ascii_lowercase();
    if clean.is_empty() || clean.contains('=') || clean.contains('\n') {
        return Err("Invalid application ID");
    }
    let snapshot = {
        let mut blocked = BLOCKED_APPS.lock();
        if allowed {
            blocked.retain(|b| !b.eq_ignore_ascii_case(&clean));
        } else if !blocked.iter().any(|b| b.eq_ignore_ascii_case(&clean)) {
            blocked.push(clean.clone());
        }
        blocked.clone()
    };
    save_blocked_apps_locked(&snapshot);
    serial_println!(
        "[NOTIFY] Notification policy '{}' -> allow={}.",
        clean,
        allowed
    );
    Ok(())
}

/// Returns a sorted snapshot of all application IDs whose notifications are currently blocked.
pub fn blocked_apps_snapshot() -> Vec<String> {
    let mut list = BLOCKED_APPS.lock().clone();
    list.sort();
    list
}

/// Clears all per-app notification block rules, re-allowing every application.
pub fn reset_app_policies() {
    {
        let mut blocked = BLOCKED_APPS.lock();
        blocked.clear();
    }
    save_blocked_apps_locked(&[]);
    serial_println!("[NOTIFY] Reset all per-app notification permissions (all allowed).");
}

/// Returns `true` if Do Not Disturb mode is currently enabled (silences live toast popups).
#[inline]
pub fn is_dnd() -> bool {
    DND_ENABLED.load(Ordering::Relaxed)
}

/// Enables or disables Do Not Disturb mode.
pub fn set_dnd(enabled: bool) {
    DND_ENABLED.store(enabled, Ordering::Relaxed);
    NOTIFY_DIRTY.store(true, Ordering::Release);
    serial_println!("[NOTIFY] Do Not Disturb -> {}.", enabled);
}

/// Toggles Do Not Disturb mode and returns the new state.
pub fn toggle_dnd() -> bool {
    let next = !is_dnd();
    set_dnd(next);
    next
}

/// Returns the current number of unread notifications (lock-free fast path for panel rendering).
#[inline]
pub fn unread_count() -> usize {
    UNREAD_CACHE.load(Ordering::Relaxed) as usize
}

/// Returns `true` and clears the wakeup flag if a notification arrived since the last UI tick.
#[inline]
pub fn take_dirty() -> bool {
    NOTIFY_DIRTY.swap(false, Ordering::AcqRel)
}

fn recompute_unread(store: &NotificationStore) {
    let n = store.history.iter().filter(|it| !it.read).count() as u64;
    UNREAD_CACHE.store(n, Ordering::Relaxed);
}

fn push_unchecked(source: &str, title: &str, body: &str, tone: NotifyTone) -> u64 {
    let now = timer::ticks();
    let dt = rtc::now_local();
    let time_str = format!("{:02}:{:02}", dt.hour, dt.minute);

    let mut store = STORE.lock();
    let id = store.next_id;
    store.next_id += 1;

    store.history.insert(
        0,
        NotificationItem {
            id,
            source: String::from(source),
            title: String::from(title),
            body: String::from(body),
            time_str,
            tone,
            read: false,
        },
    );
    if store.history.len() > MAX_HISTORY {
        store.history.truncate(MAX_HISTORY);
    }
    recompute_unread(&store);

    if !is_dnd() {
        store.toasts.insert(
            0,
            LiveToast {
                id,
                title: String::from(title),
                body: String::from(body),
                tone,
                created_tick: now,
                dismiss_tick: None,
            },
        );
        if store.toasts.len() > MAX_VISIBLE_TOASTS + 2 {
            store.toasts.truncate(MAX_VISIBLE_TOASTS + 2);
        }
    }
    NOTIFY_DIRTY.store(true, Ordering::Release);
    serial_println!(
        "[NOTIFY] #{} [{}] '{}' — '{}'",
        id,
        source,
        title,
        body
    );
    id
}

/// Pushes a notification on behalf of a specific `.artapp` (`app_id`), suppressing it completely
/// (no toast and no Notification Center entry) when that application's notifications are blocked.
pub fn push_from_app(
    app_id: &str,
    source: &str,
    title: &str,
    body: &str,
    tone: NotifyTone,
) -> u64 {
    let check_id = if !app_id.trim().is_empty() {
        app_id.trim()
    } else if source.contains('.') {
        source.trim()
    } else if let Some(mapped) = resolve_source_app_id(source) {
        mapped
    } else {
        ""
    };
    if !check_id.is_empty() && !is_app_allowed(check_id) {
        serial_println!(
            "[NOTIFY] Suppressed notification from blocked app '{}' ('{}').",
            check_id,
            title
        );
        return 0;
    }
    push_unchecked(source, title, body, tone)
}

/// Pushes a notification into the Artan OS Notification Center and (unless DND is active or
/// the originating application's notifications are blocked) queues a live frosted-glass toast banner.
pub fn push(source: &str, title: &str, body: &str, tone: NotifyTone) -> u64 {
    if source.contains('.') && !is_app_allowed(source) {
        serial_println!(
            "[NOTIFY] Suppressed notification from blocked app '{}' ('{}').",
            source,
            title
        );
        return 0;
    }
    if let Some(mapped) = resolve_source_app_id(source) {
        if !is_app_allowed(mapped) {
            serial_println!(
                "[NOTIFY] Suppressed notification from blocked app '{}' (source='{}', '{}').",
                mapped,
                source,
                title
            );
            return 0;
        }
    }
    push_unchecked(source, title, body, tone)
}

/// Clears all notification history and dismisses active toasts.
pub fn clear_all() {
    let mut store = STORE.lock();
    store.history.clear();
    store.toasts.clear();
    UNREAD_CACHE.store(0, Ordering::Relaxed);
    NOTIFY_DIRTY.store(true, Ordering::Release);
}

/// Marks all stored notifications as read.
pub fn mark_all_read() {
    let mut store = STORE.lock();
    for it in &mut store.history {
        it.read = true;
    }
    UNREAD_CACHE.store(0, Ordering::Relaxed);
}

/// Returns a snapshot of notification history (newest first).
pub fn history_snapshot() -> Vec<NotificationItem> {
    STORE.lock().history.clone()
}

/// Removes a single notification entry by `id` (used by Ring 3 `artan.shell` Notification Center).
pub fn remove_item(id: u64) {
    let mut store = STORE.lock();
    store.history.retain(|it| it.id != id);
    recompute_unread(&store);
    NOTIFY_DIRTY.store(true, Ordering::Release);
}

/// Dismisses an active live toast banner by `id` immediately (used by Ring 3 `artan.shell`).
pub fn dismiss_toast(id: u64) {
    let mut store = STORE.lock();
    store.toasts.retain(|t| t.id != id);
    NOTIFY_DIRTY.store(true, Ordering::Release);
}

/// Dismisses all currently visible live toast banners (e.g. when opening the Notification Drawer).
pub fn dismiss_all_toasts() {
    let mut store = STORE.lock();
    if !store.toasts.is_empty() {
        store.toasts.clear();
        NOTIFY_DIRTY.store(true, Ordering::Release);
    }
}

/// Snapshot of active live toast banners with remaining TTL percentage (`0..=100`), pruning expired entries.
pub fn active_toasts_snapshot(now_tick: u64) -> Vec<(u64, NotifyTone, u8, String, String)> {
    let mut store = STORE.lock();
    store
        .toasts
        .retain(|t| t.dismiss_tick.is_none() && now_tick.saturating_sub(t.created_tick) < TOAST_TTL_TICKS);
    let mut out = Vec::new();
    for t in store.toasts.iter().take(MAX_VISIBLE_TOASTS) {
        let elapsed = now_tick.saturating_sub(t.created_tick);
        let rem = TOAST_TTL_TICKS.saturating_sub(elapsed);
        let pct = ((rem * 100) / TOAST_TTL_TICKS).min(100) as u8;
        out.push((t.id, t.tone, pct, t.title.clone(), t.body.clone()));
    }
    out
}

/// Interactive hover targets inside the Notification Center drawer and live toast stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotifyHover {
    DndToggle,
    ClearAll,
    ItemDismiss(u64),
    ToastDismiss(u64),
}

/// Click outcome returned by [`NotificationCenter::handle_click`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyClick {
    Outside,
    Consumed,
}

/// Stateful Notification Center drawer + Live Toast stack UI (`Layer 4`).
pub struct NotificationCenter {
    open: bool,
    reveal: ScalarTween,
    hover: HoverTransition<NotifyHover>,
    scroll: usize,
}

impl NotificationCenter {
    pub fn new() -> Self {
        Self {
            open: false,
            reveal: ScalarTween::settled(0),
            hover: HoverTransition::new(7, 10),
            scroll: 0,
        }
    }

    #[inline]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self, now_tick: u64) {
        if self.open {
            let _ = self.close(now_tick);
        } else {
            self.open = true;
            self.scroll = 0;
            self.hover.snap_clear();
            mark_all_read();
            // Dismiss visible toasts smoothly when opening the full drawer.
            let mut store = STORE.lock();
            for t in &mut store.toasts {
                if t.dismiss_tick.is_none() {
                    t.dismiss_tick = Some(now_tick);
                }
            }
            drop(store);
            self.reveal.retarget(255, now_tick, 14, Easing::CubicOut);
        }
    }

    pub fn close(&mut self, now_tick: u64) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        let _ = self.hover.clear(now_tick);
        self.reveal.retarget(0, now_tick, 10, Easing::CubicIn);
        true
    }

    /// Computes anchored bounds of the Notification Center drawer.
    pub fn drawer_rect(
        &self,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
    ) -> Rect {
        let fx = if floating { PANEL_FLOAT_MARGIN_X } else { 10 };
        let fy = if floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        let x = (screen_w - DRAWER_W - fx).max(8);
        let h = DRAWER_H.min(screen_h - 110).max(220);
        let y = match panel_mode {
            PanelMode::BottomOnly => (screen_h - BOTTOM_BAR_H - fy - h - 10).max(10),
            PanelMode::TopOnly => TOP_ONLY_BAR_H + fy + 10,
            PanelMode::TopAndBottom => DUAL_TOP_BAR_H + fy + 10,
        };
        Rect::new(x, y, DRAWER_W, h)
    }

    fn toast_rects(
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
        count: usize,
    ) -> Vec<Rect> {
        let fx = if floating { PANEL_FLOAT_MARGIN_X } else { 12 };
        let fy = if floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        let x = (screen_w - TOAST_W - fx).max(8);
        let mut out = Vec::with_capacity(count);
        match panel_mode {
            PanelMode::BottomOnly => {
                let base_y = screen_h - BOTTOM_BAR_H - fy - TOAST_H - 12;
                for i in 0..count {
                    let y = base_y - (i as i32) * (TOAST_H + TOAST_GAP);
                    if y >= 10 {
                        out.push(Rect::new(x, y, TOAST_W, TOAST_H));
                    }
                }
            }
            PanelMode::TopOnly | PanelMode::TopAndBottom => {
                let bar_h = if panel_mode == PanelMode::TopOnly {
                    TOP_ONLY_BAR_H
                } else {
                    DUAL_TOP_BAR_H
                };
                let base_y = bar_h + fy + 12;
                for i in 0..count {
                    let y = base_y + (i as i32) * (TOAST_H + TOAST_GAP);
                    if y + TOAST_H <= screen_h - 16 {
                        out.push(Rect::new(x, y, TOAST_W, TOAST_H));
                    }
                }
            }
        }
        out
    }

    /// Returns `true` while drawer fade, hover fade, or any live toast entry/exit animation is running.
    pub fn is_animating(&self, now_tick: u64) -> bool {
        if self.reveal.is_active(now_tick) || self.hover.is_active(now_tick) {
            return true;
        }
        let store = STORE.lock();
        for t in store.toasts.iter().take(MAX_VISIBLE_TOASTS) {
            let age = now_tick.saturating_sub(t.created_tick);
            if age < 16 {
                return true;
            }
            if let Some(dt) = t.dismiss_tick {
                if now_tick.saturating_sub(dt) < TOAST_FADE_TICKS {
                    return true;
                }
            } else if age >= TOAST_TTL_TICKS.saturating_sub(TOAST_FADE_TICKS) {
                return true;
            }
        }
        false
    }

    /// Returns `true` if any live toast is currently visible on screen (blocks partial clock repaint).
    pub fn has_visible_toasts(&self) -> bool {
        !STORE.lock().toasts.is_empty()
    }

    /// Advances toast TTL expiry and removes fully faded toasts (`true` if redraw required).
    pub fn on_tick(&mut self, now_tick: u64) -> bool {
        let mut dirty = take_dirty();
        let mut store = STORE.lock();
        let before = store.toasts.len();
        for t in &mut store.toasts {
            if t.dismiss_tick.is_none() && now_tick.saturating_sub(t.created_tick) >= TOAST_TTL_TICKS
            {
                t.dismiss_tick = Some(now_tick);
                dirty = true;
            }
        }
        store.toasts.retain(|t| match t.dismiss_tick {
            Some(dt) => now_tick.saturating_sub(dt) < TOAST_FADE_TICKS,
            None => true,
        });
        if store.toasts.len() != before {
            dirty = true;
        }
        if !store.toasts.is_empty() {
            // Keep smooth progress decay bar updated on 100 ms ticks while toasts are visible.
            dirty = true;
        }
        dirty
    }

    /// Returns `true` if `(mx, my)` hits either the open Notification Center drawer or a live toast.
    pub fn contains_point(
        &self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
    ) -> bool {
        if self.open && self.drawer_rect(panel_mode, floating, screen_w, screen_h).contains(mx, my) {
            return true;
        }
        let n = STORE.lock().toasts.len().min(MAX_VISIBLE_TOASTS);
        if n > 0 {
            for r in Self::toast_rects(panel_mode, floating, screen_w, screen_h, n) {
                if r.contains(mx, my) {
                    return true;
                }
            }
        }
        false
    }

    /// Handles scroll wheel inside the open Notification Center drawer.
    pub fn handle_scroll(&mut self, delta_y: i8) -> bool {
        if !self.open {
            return false;
        }
        let total = STORE.lock().history.len();
        let max_s = total.saturating_sub(4);
        let prev = self.scroll;
        if delta_y > 0 {
            self.scroll = (self.scroll + 1).min(max_s);
        } else if delta_y < 0 {
            self.scroll = self.scroll.saturating_sub(1);
        }
        self.scroll != prev
    }

    /// Tracks hover states across drawer header controls, item dismiss buttons, and toast close buttons.
    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_move(
        &mut self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> bool {
        let mut found = None;
        if self.open {
            let dr = self.drawer_rect(panel_mode, floating, screen_w, screen_h);
            if dr.contains(mx, my) {
                let clear_r = Rect::new(dr.right() - 78, dr.y + 12, 64, 24);
                let dnd_r = Rect::new(clear_r.x - 62, dr.y + 12, 56, 24);
                if clear_r.contains(mx, my) {
                    found = Some(NotifyHover::ClearAll);
                } else if dnd_r.contains(mx, my) {
                    found = Some(NotifyHover::DndToggle);
                } else {
                    let hist = history_snapshot();
                    let list_y = dr.y + 52;
                    let card_h = 68;
                    let card_gap = 8;
                    let max_vis = ((dr.bottom() - list_y - 12) / (card_h + card_gap)).max(1) as usize;
                    for (vi, item) in hist.iter().skip(self.scroll).take(max_vis).enumerate() {
                        let cy = list_y + (vi as i32) * (card_h + card_gap);
                        let close_r = Rect::new(dr.right() - 36, cy + 8, 20, 20);
                        if close_r.contains(mx, my) {
                            found = Some(NotifyHover::ItemDismiss(item.id));
                            break;
                        }
                    }
                }
            }
        } else {
            let toasts: Vec<u64> = {
                let s = STORE.lock();
                s.toasts
                    .iter()
                    .take(MAX_VISIBLE_TOASTS)
                    .map(|t| t.id)
                    .collect()
            };
            let rects = Self::toast_rects(panel_mode, floating, screen_w, screen_h, toasts.len());
            for (tid, r) in toasts.into_iter().zip(rects.into_iter()) {
                let cls = Rect::new(r.right() - 28, r.y + 8, 20, 20);
                if cls.contains(mx, my) {
                    found = Some(NotifyHover::ToastDismiss(tid));
                    break;
                }
            }
        }
        self.hover.set(found, now_tick)
    }

    /// Processes a left-click on either the Notification Center drawer or a live toast banner.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_click(
        &mut self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> NotifyClick {
        if self.open {
            let dr = self.drawer_rect(panel_mode, floating, screen_w, screen_h);
            if !dr.contains(mx, my) {
                let _ = self.close(now_tick);
                return NotifyClick::Outside;
            }
            let clear_r = Rect::new(dr.right() - 78, dr.y + 12, 64, 24);
            let dnd_r = Rect::new(clear_r.x - 62, dr.y + 12, 56, 24);
            if clear_r.contains(mx, my) {
                clear_all();
                self.scroll = 0;
                return NotifyClick::Consumed;
            }
            if dnd_r.contains(mx, my) {
                let _ = toggle_dnd();
                return NotifyClick::Consumed;
            }
            let list_y = dr.y + 52;
            let card_h = 68;
            let card_gap = 8;
            let max_vis = ((dr.bottom() - list_y - 12) / (card_h + card_gap)).max(1) as usize;
            let mut remove_id = None;
            {
                let store = STORE.lock();
                for (vi, item) in store
                    .history
                    .iter()
                    .skip(self.scroll)
                    .take(max_vis)
                    .enumerate()
                {
                    let cy = list_y + (vi as i32) * (card_h + card_gap);
                    let close_r = Rect::new(dr.right() - 36, cy + 8, 20, 20);
                    if close_r.contains(mx, my) {
                        remove_id = Some(item.id);
                        break;
                    }
                }
            }
            if let Some(rid) = remove_id {
                let mut store = STORE.lock();
                store.history.retain(|it| it.id != rid);
                recompute_unread(&store);
            }
            return NotifyClick::Consumed;
        }

        // Check live toast click (clicking `×` or anywhere on a toast dismisses it cleanly).
        let toasts: Vec<u64> = {
            let s = STORE.lock();
            s.toasts
                .iter()
                .take(MAX_VISIBLE_TOASTS)
                .map(|t| t.id)
                .collect()
        };
        let rects = Self::toast_rects(panel_mode, floating, screen_w, screen_h, toasts.len());
        for (tid, r) in toasts.into_iter().zip(rects.into_iter()) {
            if r.contains(mx, my) {
                let mut s = STORE.lock();
                if let Some(t) = s.toasts.iter_mut().find(|x| x.id == tid) {
                    t.dismiss_tick = Some(now_tick);
                }
                return NotifyClick::Consumed;
            }
        }
        NotifyClick::Outside
    }

    /// Renders the frosted-glass Notification Center drawer when open or animating closed.
    pub fn render_drawer(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        panel_mode: PanelMode,
        floating: bool,
        now_tick: u64,
    ) {
        let rev = self.reveal.value(now_tick).clamp(0, 255) as u8;
        if rev <= 6 {
            return;
        }
        let base = self.drawer_rect(panel_mode, floating, comp.width(), comp.height());
        let slide = ((255 - rev as i32) * 14) / 255;
        let dy = if panel_mode == PanelMode::BottomOnly {
            slide
        } else {
            -slide
        };
        let r = Rect::new(base.x, base.y + dy, base.w, base.h);

        let mut glass =
            GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
        glass.corner_radius = 14;
        glass.tint_alpha = modulate_alpha(glass.tint_alpha, rev);
        glass.border_alpha = modulate_alpha(glass.border_alpha, rev);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, rev);

        comp.draw_soft_shadow(
            r.x,
            r.y,
            r.w,
            r.h,
            glass.corner_radius,
            12,
            modulate_alpha(theme.shadow_focused, rev),
        );
        comp.draw_glass_surface(r.x, r.y, r.w, r.h, glass);

        // Header: Bell icon + title + DND toggle + Clear button
        icons::draw_icon(comp, theme, IconId::Bell, r.x + 14, r.y + 15, 18, rev);
        let hdr = crate::i18n::tr("notify.title", "Notifications");
        comp.draw_text_clipped(r.x + 38, r.y + 16, &hdr, theme.text_primary, 150);

        let clear_r = Rect::new(r.right() - 78, r.y + 12, 64, 24);
        let clear_t = self.hover.strength(NotifyHover::ClearAll, now_tick);
        let clear_bg = blend_rgb_u8(theme.surface_alt, theme.danger_red, (clear_t as u16 * 140 / 255) as u8);
        comp.fill_rounded_rect_alpha(
            clear_r.x,
            clear_r.y,
            clear_r.w,
            clear_r.h,
            8,
            clear_bg,
            modulate_alpha(lerp_u8(165, 220, clear_t), rev),
        );
        let clr_lbl = crate::i18n::tr("notify.clear", "Clear");
        let cw = Compositor::measure_text_px(&clr_lbl);
        comp.draw_text_clipped(
            clear_r.x + (clear_r.w - cw) / 2,
            clear_r.y + 4,
            &clr_lbl,
            theme.text_primary,
            clear_r.w - 6,
        );

        let dnd_r = Rect::new(clear_r.x - 62, r.y + 12, 56, 24);
        let dnd_on = is_dnd();
        let dnd_t = self.hover.strength(NotifyHover::DndToggle, now_tick);
        let dnd_col = if dnd_on {
            theme.warn_amber
        } else {
            blend_rgb_u8(theme.surface_alt, theme.accent, dnd_t / 2)
        };
        comp.fill_rounded_rect_alpha(
            dnd_r.x,
            dnd_r.y,
            dnd_r.w,
            dnd_r.h,
            8,
            dnd_col,
            modulate_alpha(if dnd_on { 210 } else { lerp_u8(165, 210, dnd_t) }, rev),
        );
        let dnd_lbl = "DND";
        let dw = Compositor::measure_text_px(dnd_lbl);
        comp.draw_text_clipped(
            dnd_r.x + (dnd_r.w - dw) / 2,
            dnd_r.y + 4,
            dnd_lbl,
            if dnd_on {
                RgbColor::new(20, 24, 34)
            } else {
                theme.text_primary
            },
            dnd_r.w - 6,
        );

        comp.fill_rect_alpha(r.x + 12, r.y + 44, r.w - 24, 1, theme.border_inactive, modulate_alpha(120, rev));

        // Notification History Cards
        let hist = history_snapshot();
        if hist.is_empty() {
            let empty_lbl = crate::i18n::tr("notify.empty", "No notifications yet");
            let ew = Compositor::measure_text_px(&empty_lbl);
            icons::draw_icon(
                comp,
                theme,
                IconId::Bell,
                r.x + (r.w - 28) / 2,
                r.y + r.h / 2 - 34,
                28,
                modulate_alpha(130, rev),
            );
            comp.draw_text_clipped(
                r.x + (r.w - ew) / 2,
                r.y + r.h / 2 + 4,
                &empty_lbl,
                theme.text_muted,
                r.w - 24,
            );
            return;
        }

        let list_y = r.y + 52;
        let card_h = 68;
        let card_gap = 8;
        let max_vis = ((r.bottom() - list_y - 12) / (card_h + card_gap)).max(1) as usize;
        let ui_theme = to_ui_theme(theme);
        let mut painter = KernelPainter(comp);
        for (vi, item) in hist.iter().skip(self.scroll).take(max_vis).enumerate() {
            let cy = list_y + (vi as i32) * (card_h + card_gap);
            let cr = Rect::new(r.x + 12, cy, r.w - 24, card_h);
            let detail = if item.source.is_empty() {
                item.body.clone()
            } else {
                format!("{} - {}", item.source, item.body)
            };
            let ct = self.hover.strength(NotifyHover::ItemDismiss(item.id), now_tick);
            let tone = match item.tone {
                NotifyTone::Info => ToastTone::Info,
                NotifyTone::Success => ToastTone::Success,
                NotifyTone::Warning => ToastTone::Warning,
                NotifyTone::Error => ToastTone::Error,
            };
            draw_notification_card(
                &mut painter,
                &ui_theme,
                to_ui_rect(cr),
                tone,
                &item.title,
                &detail,
                &item.time_str,
                rev,
                ct,
            );
        }
    }

    /// Renders active sliding frosted-glass Toast banners via [`artan_ui::draw_toast_card`].
    pub fn render_toasts(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        panel_mode: PanelMode,
        floating: bool,
        now_tick: u64,
    ) {
        if self.open {
            return;
        }
        let toasts: Vec<LiveToast> = {
            let s = STORE.lock();
            s.toasts.iter().take(MAX_VISIBLE_TOASTS).cloned().collect()
        };
        if toasts.is_empty() {
            return;
        }
        let rects = Self::toast_rects(panel_mode, floating, comp.width(), comp.height(), toasts.len());
        let ui_theme = to_ui_theme(theme);
        let mut painter = KernelPainter(comp);
        for (toast, base_r) in toasts.into_iter().zip(rects.into_iter()) {
            let age = now_tick.saturating_sub(toast.created_tick);
            let enter_op = if age < 14 {
                ((age * 255) / 14).min(255) as u8
            } else {
                255u8
            };
            let exit_op = match toast.dismiss_tick {
                Some(dt) => {
                    let el = now_tick.saturating_sub(dt);
                    if el >= TOAST_FADE_TICKS {
                        0u8
                    } else {
                        (((TOAST_FADE_TICKS - el) * 255) / TOAST_FADE_TICKS) as u8
                    }
                }
                None => 255u8,
            };
            let op = modulate_alpha(enter_op, exit_op);
            if op <= 6 {
                continue;
            }
            let slide_x = ((255 - enter_op as i32) * 28) / 255;
            let r = Rect::new(base_r.x + slide_x, base_r.y, base_r.w, base_r.h);
            let ct = self.hover.strength(NotifyHover::ToastDismiss(toast.id), now_tick);
            let rem = TOAST_TTL_TICKS.saturating_sub(age);
            let ttl_pct = ((rem * 100) / TOAST_TTL_TICKS).min(100) as u8;
            let tone = match toast.tone {
                NotifyTone::Info => ToastTone::Info,
                NotifyTone::Success => ToastTone::Success,
                NotifyTone::Warning => ToastTone::Warning,
                NotifyTone::Error => ToastTone::Error,
            };
            draw_toast_card(
                &mut painter,
                &ui_theme,
                to_ui_rect(r),
                tone,
                &toast.title,
                &toast.body,
                op,
                ct,
                ttl_pct,
            );
        }
    }
}
