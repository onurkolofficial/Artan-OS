//! # Artan UI Notification Service & Per-App Policy (`kernel/src/ui/notifications.rs`)
//!
//! Thread-safe global notification store consumed by Ring 0 subsystems, shell `notify`,
//! Ring 3 apps via `SYS_NOTIFY`, and the Ring 3 `artan.shell` Notification Center & Toast stack.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use artan_shared::notify_tone;

use crate::drivers::{rtc, timer};
use crate::serial_println;
use crate::sync::IrqSpinLock;

const MAX_HISTORY: usize = 24;
const MAX_VISIBLE_TOASTS: usize = 3;
const TOAST_TTL_TICKS: u64 = 450; // 4.5 seconds @ 100 Hz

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
/// the originating application's notifications are blocked) queues a live toast banner.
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
        .retain(|t| now_tick.saturating_sub(t.created_tick) < TOAST_TTL_TICKS);
    let mut out = Vec::new();
    for t in store.toasts.iter().take(MAX_VISIBLE_TOASTS) {
        let elapsed = now_tick.saturating_sub(t.created_tick);
        let rem = TOAST_TTL_TICKS.saturating_sub(elapsed);
        let pct = ((rem * 100) / TOAST_TTL_TICKS).min(100) as u8;
        out.push((t.id, t.tone, pct, t.title.clone(), t.body.clone()));
    }
    out
}
