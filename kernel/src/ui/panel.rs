//! # Artan UI 1.0 Panel & Dockbar Subsystem (`kernel/src/ui/panel.rs`)
//!
//! Renders and hit-tests the sleek Artan 1.0 frosted-glass floating panels across
//! all three persistent layout modes (`TopOnly`, `BottomOnly`, `TopAndBottom`):
//! - **Left:** Minimalist `Artan` brand launcher pill + active app indicator.
//! - **Center (Top Bar):** Centered `HH:MM:SS · GG.AA.YYYY` clock pill (opens Calendar popup).
//! - **Right:** Rounded System Tray pill with live Net/BT/Audio/Battery/Keyboard status
//!   (opens Quick Settings popup) + compact layout toggle badge.
//! - **Bottom Dock (Dual Mode):** Centered floating app dock with glowing cyan `#38BDF8`
//!   active indicator dots underneath running windows and selectable `IconOnly` / `IconAndTitle`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::drivers::{audio, battery, bluetooth, keyboard, net, rtc};
use crate::fs;
use crate::serial_println;
use crate::ui::animation::{blend_rgb_u8, lerp_u8, HoverTransition};
use crate::ui::compositor::Compositor;
use crate::ui::constants::{matches_any, parse_bool_flag, APPS, CFG_KEY, PANEL};
use crate::ui::effects::GlassStyle;
use crate::ui::icons::{self, AppIcon, IconId};
use crate::image::ImageBuffer;
use crate::ui::lifecycle::{AppState, BuiltinAppKind, WindowId};
use crate::ui::theme::{ArtanTheme, Rect};

/// Height of the single Top bar when `PanelMode::TopOnly` is active.
pub const TOP_ONLY_BAR_H: i32 = 48;

/// Height of the sleek Top status bar when `PanelMode::TopAndBottom` is active.
pub const DUAL_TOP_BAR_H: i32 = 42;

/// Height of the spacious Bottom dockbar when `PanelMode::BottomOnly` or `PanelMode::TopAndBottom` is active.
pub const BOTTOM_BAR_H: i32 = 54;

/// Outer horizontal/vertical margin around floating panels.
pub const PANEL_FLOAT_MARGIN_X: i32 = 12;
pub const PANEL_FLOAT_MARGIN_Y: i32 = 8;

/// Persistent desktop layout configuration path on the FAT16 system disk.
pub const DESKTOP_CFG_PATH: &str = crate::constants::PATH.CFG.DESKTOP;

static ACTIVE_PANEL_MODE: AtomicU8 = AtomicU8::new(2);
static PANEL_FLOATING: AtomicBool = AtomicBool::new(true);
static ACTIVE_DOCK_MODE: AtomicU8 = AtomicU8::new(1);
static ACTIVE_DOCK_WIDTH: AtomicU8 = AtomicU8::new(0);
static ACTIVE_DOCK_ALIGN: AtomicU8 = AtomicU8::new(1);

/// Dockbar width behavior (`FullWidth` vs `ContentWidth` hugging icons).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DockWidthMode {
    FullWidth = 0,
    ContentWidth = 1,
}

impl DockWidthMode {
    pub fn from_name(raw: &str) -> Option<Self> {
        if matches_any(raw, PANEL.SIZE.FULL_ALIASES) {
            Some(Self::FullWidth)
        } else if matches_any(raw, PANEL.SIZE.CONTENT_ALIASES) {
            Some(Self::ContentWidth)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::FullWidth => PANEL.SIZE.FULL,
            Self::ContentWidth => PANEL.SIZE.CONTENT,
        }
    }

    #[allow(dead_code)]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::FullWidth => "Full Width",
            Self::ContentWidth => "Fit Content",
        }
    }
}

pub fn current_dock_width() -> DockWidthMode {
    match ACTIVE_DOCK_WIDTH.load(Ordering::Relaxed) {
        1 => DockWidthMode::ContentWidth,
        _ => DockWidthMode::FullWidth,
    }
}

/// Dockbar horizontal alignment (`Left`, `Center`, `Right`):
/// - In `FullWidth` mode: aligns dock items inside the full-width bar.
/// - In `ContentWidth` mode: positions the compact content-width dockbar itself on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DockAlignment {
    Left = 0,
    Center = 1,
    Right = 2,
}

impl DockAlignment {
    pub fn from_name(raw: &str) -> Option<Self> {
        if matches_any(raw, PANEL.ALIGN.LEFT_ALIASES) {
            Some(Self::Left)
        } else if matches_any(raw, PANEL.ALIGN.CENTER_ALIASES) {
            Some(Self::Center)
        } else if matches_any(raw, PANEL.ALIGN.RIGHT_ALIASES) {
            Some(Self::Right)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::Left => PANEL.ALIGN.LEFT,
            Self::Center => PANEL.ALIGN.CENTER,
            Self::Right => PANEL.ALIGN.RIGHT,
        }
    }

    #[allow(dead_code)]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }
}

pub fn current_dock_align() -> DockAlignment {
    match ACTIVE_DOCK_ALIGN.load(Ordering::Relaxed) {
        0 => DockAlignment::Left,
        2 => DockAlignment::Right,
        _ => DockAlignment::Center,
    }
}

/// Dockbar window presentation mode (Phase 8A).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DockDisplayMode {
    IconAndTitle = 0,
    IconOnly = 1,
}

impl DockDisplayMode {
    pub fn from_name(raw: &str) -> Option<Self> {
        if matches_any(raw, PANEL.DOCK.ICON_ONLY_ALIASES) {
            Some(Self::IconOnly)
        } else if matches_any(raw, PANEL.DOCK.ICON_TITLE_ALIASES) {
            Some(Self::IconAndTitle)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::IconAndTitle => PANEL.DOCK.ICON_TITLE,
            Self::IconOnly => PANEL.DOCK.ICON_ONLY,
        }
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::IconAndTitle => "Icon & Title",
            Self::IconOnly => "Icon Only",
        }
    }
}

pub fn current_dock_mode() -> DockDisplayMode {
    match ACTIVE_DOCK_MODE.load(Ordering::Relaxed) {
        1 => DockDisplayMode::IconOnly,
        _ => DockDisplayMode::IconAndTitle,
    }
}

/// Three selectable panel layout modes for the Artan UI Desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PanelMode {
    TopOnly = 0,
    BottomOnly = 1,
    TopAndBottom = 2,
}

impl PanelMode {
    pub fn from_name(raw: &str) -> Option<Self> {
        if matches_any(raw, PANEL.LAYOUT.TOP_ALIASES) {
            Some(Self::TopOnly)
        } else if matches_any(raw, PANEL.LAYOUT.BOTTOM_ALIASES) {
            Some(Self::BottomOnly)
        } else if matches_any(raw, PANEL.LAYOUT.BOTH_ALIASES) {
            Some(Self::TopAndBottom)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::TopOnly => PANEL.LAYOUT.TOP,
            Self::BottomOnly => PANEL.LAYOUT.BOTTOM,
            Self::TopAndBottom => PANEL.LAYOUT.BOTH,
        }
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::TopOnly => "Top Only",
            Self::BottomOnly => "Bottom Only",
            Self::TopAndBottom => "Top & Bottom",
        }
    }

    pub const fn short_badge(&self) -> &'static str {
        match self {
            Self::TopOnly => "Top",
            Self::BottomOnly => "Bot",
            Self::TopAndBottom => "Dual",
        }
    }

    pub const fn cycle_next(&self) -> Self {
        match self {
            Self::TopOnly => Self::BottomOnly,
            Self::BottomOnly => Self::TopAndBottom,
            Self::TopAndBottom => Self::TopOnly,
        }
    }
}

pub fn current_mode() -> PanelMode {
    match ACTIVE_PANEL_MODE.load(Ordering::Relaxed) {
        1 => PanelMode::BottomOnly,
        2 => PanelMode::TopAndBottom,
        _ => PanelMode::TopOnly,
    }
}

pub fn is_floating() -> bool {
    PANEL_FLOATING.load(Ordering::Relaxed)
}

#[derive(Clone)]
pub struct PanelWindowEntry {
    pub id: WindowId,
    pub app_id: String,
    pub title: String,
    pub icon: AppIcon,
    pub is_focused: bool,
    pub is_minimized: bool,
    pub app_state: AppState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelHit {
    Outside,
    PanelBackground,
    BrandButton,
    Workspace(u8),
    QuickLaunch(BuiltinAppKind),
    WindowPill(WindowId),
    CyclePanelMode,
    Clock,
    QuickTray,
    NotificationBell,
    StopRecording,
}

const DEFAULT_PINNED_APPS: [BuiltinAppKind; 4] = [
    BuiltinAppKind::FileManager,
    BuiltinAppKind::Terminal,
    BuiltinAppKind::Appearance,
    BuiltinAppKind::DeviceManager,
];

/// Returns canonical `(app_id, icon)` metadata for a dockbar-pinned built-in application.
pub const fn pinned_app_meta(kind: BuiltinAppKind) -> Option<(&'static str, IconId)> {
    match kind {
        BuiltinAppKind::FileManager => Some((APPS.ID.FILE_MANAGER, IconId::FileManager)),
        BuiltinAppKind::Terminal => Some((APPS.ID.TERMINAL, IconId::Terminal)),
        BuiltinAppKind::Appearance => Some((APPS.ID.SETTINGS, IconId::Settings)),
        BuiltinAppKind::DeviceManager => Some((APPS.ID.DEVICES, IconId::DeviceManager)),
        _ => None,
    }
}

/// Default pinned Dockbar icon order.
pub fn default_dock_order() -> Vec<BuiltinAppKind> {
    DEFAULT_PINNED_APPS.to_vec()
}

/// Normalizes a dockbar pinned order list, deduplicating entries and appending any missing defaults.
pub fn normalize_dock_order(order: &[BuiltinAppKind]) -> Vec<BuiltinAppKind> {
    let mut out = Vec::with_capacity(DEFAULT_PINNED_APPS.len());
    for &kind in order {
        if pinned_app_meta(kind).is_some() && !out.contains(&kind) {
            out.push(kind);
        }
    }
    for &def in &DEFAULT_PINNED_APPS {
        if !out.contains(&def) {
            out.push(def);
        }
    }
    out
}

/// Parses a comma-separated `dock_order=` config line (e.g. `artan.terminal,artan.filemanager,...`).
pub fn parse_dock_order(raw: &str) -> Vec<BuiltinAppKind> {
    let mut parsed = Vec::new();
    for tok in raw.split(',') {
        if let Some(kind) = BuiltinAppKind::from_name(tok) {
            if pinned_app_meta(kind).is_some() {
                parsed.push(kind);
            }
        }
    }
    normalize_dock_order(&parsed)
}

/// Formats a pinned Dockbar icon order list into a comma-separated config string.
pub fn format_dock_order(order: &[BuiltinAppKind]) -> String {
    let norm = normalize_dock_order(order);
    let mut out = String::new();
    for (i, kind) in norm.iter().enumerate() {
        if let Some((app_id, _)) = pinned_app_meta(*kind) {
            if i > 0 {
                out.push(',');
            }
            out.push_str(app_id);
        }
    }
    out
}

/// Identifies which item is currently being dragged left/right inside the Dockbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DockDragTarget {
    Pinned(BuiltinAppKind),
    Unpinned(WindowId),
}

#[derive(Debug, Clone, Copy)]
struct DockDragState {
    target: DockDragTarget,
    click_hit: PanelHit,
    start_x: i32,
    grab_offset_x: i32,
    current_x: i32,
    active: bool,
    reordered: bool,
}

/// Outcome returned by [`PanelManager::update_dock_drag`] on mouse move or button release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockDragUpdate {
    /// Drag/press is still in progress (`dirty` indicates redraw needed; `started_drag` fires once at threshold).
    InProgress { dirty: bool, started_drag: bool },
    /// Left button was released before passing the drag threshold -> perform normal dockbar click!
    Click(PanelHit),
    /// Drag completed cleanly on release (`pinned_changed` indicates persistent `dock_order` changed).
    Dropped { pinned_changed: bool },
}

const DOCK_DRAG_THRESHOLD_PX: i32 = 6;

#[derive(Clone, Copy)]
struct DockSlot {
    rect: Rect,
    pinned: Option<(BuiltinAppKind, IconId)>,
    win_idx: Option<usize>,
    has_leading_sep: bool,
}

struct ComputedPanelLayout {
    surfaces: Vec<(Rect, bool)>,
    top_bar: Option<Rect>,
    brand_rect: Rect,
    ws_pill: Rect,
    ws_btns: [Rect; 4],
    dock_slots: Vec<DockSlot>,
    mode_btn: Rect,
    tray_rect: Rect,
    bell_rect: Rect,
    clock_rect: Rect,
    clock_str: String,
}

fn build_workspace_rects(x: i32, bar_y: i32, bar_h: i32) -> (Rect, [Rect; 4]) {
    let pill_h = 28;
    let pill_w = 116;
    let py = bar_y + (bar_h - pill_h) / 2;
    let pill = Rect::new(x, py, pill_w, pill_h);
    let btn_w = 26;
    let btn_h = 22;
    let by = py + (pill_h - btn_h) / 2;
    let mut btns = [Rect::new(0, 0, 0, 0); 4];
    for i in 0..4 {
        btns[i] = Rect::new(x + 4 + (i as i32) * (btn_w + 1), by, btn_w, btn_h);
    }
    (pill, btns)
}

pub struct PanelManager {
    mode: PanelMode,
    floating: bool,
    dock_mode: DockDisplayMode,
    dock_width: DockWidthMode,
    dock_align: DockAlignment,
    pinned_order: Vec<BuiltinAppKind>,
    unpinned_order: Vec<WindowId>,
    drag: Option<DockDragState>,
    drag_backup_pinned: Vec<BuiltinAppKind>,
    drag_backup_unpinned: Vec<WindowId>,
    hover: HoverTransition<PanelHit>,
}

impl PanelManager {
    pub fn new(
        initial_floating: bool,
        initial_dock_mode: DockDisplayMode,
        initial_dock_width: DockWidthMode,
        initial_dock_align: DockAlignment,
        initial_pinned_order: &[BuiltinAppKind],
    ) -> Self {
        let mut mode = PanelMode::TopAndBottom;
        let mut floating = initial_floating;
        let mut dock_mode = initial_dock_mode;
        let mut dock_width = initial_dock_width;
        let mut dock_align = initial_dock_align;
        let mut pinned_order = normalize_dock_order(initial_pinned_order);
        if let Ok(bytes) = fs::read_file(DESKTOP_CFG_PATH) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                for line in txt.lines() {
                    let t = line.trim();
                    if let Some(val) = t.strip_prefix(CFG_KEY.PANEL_MODE) {
                        if let Some(parsed) = PanelMode::from_name(val) {
                            mode = parsed;
                        }
                    } else if let Some(val) = t.strip_prefix(CFG_KEY.PANEL_FLOATING) {
                        if let Some(f) = parse_bool_flag(val) {
                            floating = f;
                        }
                    } else if let Some(val) = t.strip_prefix(CFG_KEY.DOCK_MODE) {
                        if let Some(dm) = DockDisplayMode::from_name(val) {
                            dock_mode = dm;
                        }
                    } else if let Some(val) = t.strip_prefix(CFG_KEY.DOCK_WIDTH) {
                        if let Some(dw) = DockWidthMode::from_name(val) {
                            dock_width = dw;
                        }
                    } else if let Some(val) = t.strip_prefix(CFG_KEY.DOCK_ALIGN) {
                        if let Some(da) = DockAlignment::from_name(val) {
                            dock_align = da;
                        }
                    } else if let Some(val) = t.strip_prefix(CFG_KEY.DOCK_ORDER) {
                        if initial_pinned_order.is_empty() {
                            pinned_order = parse_dock_order(val);
                        }
                    }
                }
            }
        }
        ACTIVE_PANEL_MODE.store(mode as u8, Ordering::Relaxed);
        PANEL_FLOATING.store(floating, Ordering::Relaxed);
        ACTIVE_DOCK_MODE.store(dock_mode as u8, Ordering::Relaxed);
        ACTIVE_DOCK_WIDTH.store(dock_width as u8, Ordering::Relaxed);
        ACTIVE_DOCK_ALIGN.store(dock_align as u8, Ordering::Relaxed);
        serial_println!(
            "[PANEL] Initialized layout mode='{}' ({}, floating={}, dock='{}', width='{}', align='{}').",
            mode.as_cfg_str(),
            mode.label(),
            floating,
            dock_mode.as_cfg_str(),
            dock_width.as_cfg_str(),
            dock_align.as_cfg_str()
        );
        Self {
            mode,
            floating,
            dock_mode,
            dock_width,
            dock_align,
            pinned_order,
            unpinned_order: Vec::new(),
            drag: None,
            drag_backup_pinned: Vec::new(),
            drag_backup_unpinned: Vec::new(),
            hover: HoverTransition::new(8, 11),
        }
    }

    /// Updates smooth panel/dockbar hover transitions (`true` if hovered target changed).
    pub fn set_hover(&mut self, hit: PanelHit, now_tick: u64) -> bool {
        let target = match hit {
            PanelHit::Outside | PanelHit::PanelBackground => None,
            other => Some(other),
        };
        self.hover.set(target, now_tick)
    }

    /// Smoothly fades out any active panel or dockbar hover highlight.
    pub fn clear_hover(&mut self, now_tick: u64) -> bool {
        self.hover.clear(now_tick)
    }

    /// Returns `true` while any panel or dockbar hover fade/lift tween is in flight.
    #[inline]
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.hover.is_active(now_tick)
    }

    /// Returns the active pinned Dockbar application order.
    #[inline]
    pub fn pinned_order(&self) -> &[BuiltinAppKind] {
        &self.pinned_order
    }

    /// Replaces the pinned Dockbar application order (e.g. on user profile switch).
    pub fn set_pinned_order(&mut self, order: &[BuiltinAppKind]) {
        self.pinned_order = normalize_dock_order(order);
        self.drag = None;
    }

    /// Returns `true` if a Dockbar icon press or active left/right drag is in progress.
    #[inline]
    pub const fn has_dock_drag(&self) -> bool {
        self.drag.is_some()
    }

    /// Returns `true` once the pointer crossed the drag threshold and is actively reordering a Dockbar icon.
    #[inline]
    pub const fn is_dock_dragging(&self) -> bool {
        match self.drag {
            Some(d) => d.active,
            None => false,
        }
    }

    /// Cancels any active Dockbar icon drag cleanly (restoring pre-drag order on Esc / Right-Click).
    pub fn cancel_dock_drag(&mut self) -> bool {
        if let Some(d) = self.drag.take() {
            if d.reordered {
                match d.target {
                    DockDragTarget::Pinned(_) if !self.drag_backup_pinned.is_empty() => {
                        self.pinned_order = self.drag_backup_pinned.clone();
                    }
                    DockDragTarget::Unpinned(_) => {
                        self.unpinned_order = self.drag_backup_unpinned.clone();
                    }
                    _ => {}
                }
            }
            self.drag_backup_pinned.clear();
            self.drag_backup_unpinned.clear();
            true
        } else {
            false
        }
    }

    /// Starts tracking a potential click or horizontal drag on a Dockbar icon/pill.
    pub fn begin_dock_drag(
        &mut self,
        hit: PanelHit,
        mx: i32,
        screen_w: i32,
        screen_h: i32,
        windows: &[PanelWindowEntry],
    ) -> bool {
        let layout = self.compute_layout(screen_w, screen_h, windows);
        let mut found: Option<(DockDragTarget, Rect)> = None;
        for slot in &layout.dock_slots {
            match hit {
                PanelHit::QuickLaunch(kind) => {
                    if let Some((pk, _)) = slot.pinned {
                        if pk == kind {
                            found = Some((DockDragTarget::Pinned(kind), slot.rect));
                            break;
                        }
                    }
                }
                PanelHit::WindowPill(wid) => {
                    if let Some(idx) = slot.win_idx {
                        if let Some(w) = windows.get(idx) {
                            if w.id == wid {
                                if let Some((pk, _)) = slot.pinned {
                                    found = Some((DockDragTarget::Pinned(pk), slot.rect));
                                } else {
                                    found = Some((DockDragTarget::Unpinned(wid), slot.rect));
                                }
                                break;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        let Some((target, rect)) = found else {
            return false;
        };

        // Ensure `unpinned_order` is synced with all currently visible unpinned windows before reordering.
        if matches!(target, DockDragTarget::Unpinned(_)) {
            self.sync_unpinned_order(windows);
        }
        self.drag_backup_pinned = self.pinned_order.clone();
        self.drag_backup_unpinned = self.unpinned_order.clone();

        self.drag = Some(DockDragState {
            target,
            click_hit: hit,
            start_x: mx,
            grab_offset_x: (mx - rect.x).clamp(0, rect.w.max(1)),
            current_x: mx,
            active: false,
            reordered: false,
        });
        true
    }

    /// Synchronizes `self.unpinned_order` with live unclaimed running windows.
    fn sync_unpinned_order(&mut self, windows: &[PanelWindowEntry]) {
        let mut claimed = alloc::vec![false; windows.len()];
        for &kind in &self.pinned_order {
            let Some((pin_id, _)) = pinned_app_meta(kind) else {
                continue;
            };
            let matched = windows
                .iter()
                .enumerate()
                .find(|&(i, w)| !claimed[i] && w.is_focused && w.app_id.eq_ignore_ascii_case(pin_id))
                .or_else(|| {
                    windows
                        .iter()
                        .enumerate()
                        .find(|&(i, w)| !claimed[i] && w.app_id.eq_ignore_ascii_case(pin_id))
                })
                .map(|(i, _)| i);
            if let Some(idx) = matched {
                claimed[idx] = true;
            }
        }

        let live_unpinned: Vec<WindowId> = windows
            .iter()
            .enumerate()
            .filter(|&(i, _)| !claimed[i])
            .map(|(_, w)| w.id)
            .collect();

        self.unpinned_order.retain(|wid| live_unpinned.contains(wid));
        for wid in live_unpinned {
            if !self.unpinned_order.contains(&wid) {
                self.unpinned_order.push(wid);
            }
        }
    }

    /// Advances an ongoing Dockbar press/drag on mouse motion or left-button release.
    pub fn update_dock_drag(
        &mut self,
        mx: i32,
        left_held: bool,
        screen_w: i32,
        screen_h: i32,
        windows: &[PanelWindowEntry],
    ) -> DockDragUpdate {
        let Some(mut drag) = self.drag else {
            return DockDragUpdate::Dropped { pinned_changed: false };
        };

        if !left_held {
            self.drag = None;
            if !drag.active {
                return DockDragUpdate::Click(drag.click_hit);
            }
            let pinned_changed = drag.reordered && matches!(drag.target, DockDragTarget::Pinned(_));
            if pinned_changed {
                serial_println!(
                    "[PANEL] Dockbar pinned order updated -> '{}'.",
                    format_dock_order(&self.pinned_order)
                );
            }
            return DockDragUpdate::Dropped { pinned_changed };
        }

        let mut dirty = false;
        let mut started_drag = false;

        if mx != drag.current_x {
            drag.current_x = mx;
            if drag.active {
                dirty = true;
            }
        }

        if !drag.active && (mx - drag.start_x).abs() >= DOCK_DRAG_THRESHOLD_PX {
            drag.active = true;
            started_drag = true;
            dirty = true;
        }

        if drag.active {
            // Iteratively swap with left/right siblings inside the same group (strictly hysteresis-safe!).
            for _ in 0..8 {
                let layout = self.compute_layout(screen_w, screen_h, windows);
                let mut cur_slot_idx: Option<usize> = None;
                for (si, slot) in layout.dock_slots.iter().enumerate() {
                    if Self::slot_matches_target(slot, windows, drag.target) {
                        cur_slot_idx = Some(si);
                        break;
                    }
                }
                let Some(si) = cur_slot_idx else {
                    break;
                };

                let cur_rect = layout.dock_slots[si].rect;
                let drag_center_x = (drag.current_x - drag.grab_offset_x) + cur_rect.w / 2;

                // Check right neighbor in same group
                if si + 1 < layout.dock_slots.len() {
                    let next_slot = layout.dock_slots[si + 1];
                    if Self::same_drag_group(drag.target, &next_slot) {
                        let next_center = next_slot.rect.x + next_slot.rect.w / 2;
                        if drag_center_x > next_center {
                            if self.swap_target_with_neighbor(drag.target, true, windows) {
                                drag.reordered = true;
                                dirty = true;
                                continue;
                            }
                        }
                    }
                }

                // Check left neighbor in same group
                if si > 0 {
                    let prev_slot = layout.dock_slots[si - 1];
                    if Self::same_drag_group(drag.target, &prev_slot) {
                        let prev_center = prev_slot.rect.x + prev_slot.rect.w / 2;
                        if drag_center_x < prev_center {
                            if self.swap_target_with_neighbor(drag.target, false, windows) {
                                drag.reordered = true;
                                dirty = true;
                                continue;
                            }
                        }
                    }
                }

                break;
            }
        }

        self.drag = Some(drag);
        DockDragUpdate::InProgress { dirty, started_drag }
    }

    fn slot_matches_target(
        slot: &DockSlot,
        windows: &[PanelWindowEntry],
        target: DockDragTarget,
    ) -> bool {
        match target {
            DockDragTarget::Pinned(kind) => slot.pinned.map_or(false, |(pk, _)| pk == kind),
            DockDragTarget::Unpinned(wid) => {
                slot.pinned.is_none()
                    && slot
                        .win_idx
                        .and_then(|idx| windows.get(idx))
                        .map_or(false, |w| w.id == wid)
            }
        }
    }

    const fn same_drag_group(target: DockDragTarget, slot: &DockSlot) -> bool {
        match target {
            DockDragTarget::Pinned(_) => slot.pinned.is_some(),
            DockDragTarget::Unpinned(_) => slot.pinned.is_none() && slot.win_idx.is_some(),
        }
    }

    fn swap_target_with_neighbor(
        &mut self,
        target: DockDragTarget,
        move_right: bool,
        windows: &[PanelWindowEntry],
    ) -> bool {
        match target {
            DockDragTarget::Pinned(kind) => {
                let Some(pos) = self.pinned_order.iter().position(|&k| k == kind) else {
                    return false;
                };
                if move_right && pos + 1 < self.pinned_order.len() {
                    self.pinned_order.swap(pos, pos + 1);
                    return true;
                } else if !move_right && pos > 0 {
                    self.pinned_order.swap(pos, pos - 1);
                    return true;
                }
                false
            }
            DockDragTarget::Unpinned(wid) => {
                self.sync_unpinned_order(windows);
                let Some(pos) = self.unpinned_order.iter().position(|&id| id == wid) else {
                    return false;
                };
                if move_right && pos + 1 < self.unpinned_order.len() {
                    self.unpinned_order.swap(pos, pos + 1);
                    return true;
                } else if !move_right && pos > 0 {
                    self.unpinned_order.swap(pos, pos - 1);
                    return true;
                }
                false
            }
        }
    }

    #[inline]
    pub const fn mode(&self) -> PanelMode {
        self.mode
    }

    #[inline]
    pub const fn floating(&self) -> bool {
        self.floating
    }

    #[inline]
    pub const fn dock_mode(&self) -> DockDisplayMode {
        self.dock_mode
    }

    #[inline]
    pub const fn dock_width(&self) -> DockWidthMode {
        self.dock_width
    }

    #[inline]
    pub const fn dock_align(&self) -> DockAlignment {
        self.dock_align
    }

    pub fn set_mode(&mut self, mode: PanelMode) -> bool {
        if self.mode == mode {
            return false;
        }
        self.mode = mode;
        ACTIVE_PANEL_MODE.store(mode as u8, Ordering::Relaxed);
        serial_println!("[PANEL] Layout mode -> '{}'.", mode.as_cfg_str());
        true
    }

    pub fn set_floating(&mut self, floating: bool) -> bool {
        if self.floating == floating {
            return false;
        }
        self.floating = floating;
        PANEL_FLOATING.store(floating, Ordering::Relaxed);
        serial_println!("[PANEL] Floating -> {}.", floating);
        true
    }

    pub fn set_dock_mode(&mut self, dock_mode: DockDisplayMode) -> bool {
        if self.dock_mode == dock_mode {
            return false;
        }
        self.dock_mode = dock_mode;
        ACTIVE_DOCK_MODE.store(dock_mode as u8, Ordering::Relaxed);
        serial_println!("[PANEL] Dock display mode -> '{}'.", dock_mode.as_cfg_str());
        true
    }

    pub fn set_dock_width(&mut self, dock_width: DockWidthMode) -> bool {
        if self.dock_width == dock_width {
            return false;
        }
        self.dock_width = dock_width;
        ACTIVE_DOCK_WIDTH.store(dock_width as u8, Ordering::Relaxed);
        serial_println!("[PANEL] Dock width mode -> '{}'.", dock_width.as_cfg_str());
        true
    }

    pub fn set_dock_align(&mut self, dock_align: DockAlignment) -> bool {
        if self.dock_align == dock_align {
            return false;
        }
        self.dock_align = dock_align;
        ACTIVE_DOCK_ALIGN.store(dock_align as u8, Ordering::Relaxed);
        serial_println!("[PANEL] Dock alignment -> '{}'.", dock_align.as_cfg_str());
        true
    }

    /// Returns the live screen rectangle of the System Tray / Quick Settings pill for popup centering.
    pub fn tray_rect(&self, screen_w: i32, screen_h: i32) -> Rect {
        self.compute_layout(screen_w, screen_h, &[]).tray_rect
    }

    /// Returns the full horizontal strip containing the live clock panel bar (including floating shadow pad)
    /// for Phase 16D partial dirty-rect clock repaints.
    pub fn clock_bar_dirty_rect(&self, screen_w: i32, screen_h: i32) -> Rect {
        let fy = if self.floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        let shadow_pad = if self.floating { 12 } else { 2 };
        match self.mode {
            PanelMode::TopOnly => Rect::new(0, 0, screen_w, (TOP_ONLY_BAR_H + fy + shadow_pad).min(screen_h)),
            PanelMode::TopAndBottom => Rect::new(0, 0, screen_w, (DUAL_TOP_BAR_H + fy + shadow_pad).min(screen_h)),
            PanelMode::BottomOnly => {
                let h = (BOTTOM_BAR_H + fy + shadow_pad).min(screen_h);
                Rect::new(0, (screen_h - h).max(0), screen_w, h)
            }
        }
    }

    pub fn work_area(&self, screen_w: i32, screen_h: i32) -> Rect {
        let f_pad = if self.floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        match self.mode {
            PanelMode::TopOnly => {
                let top = TOP_ONLY_BAR_H + f_pad;
                Rect::new(0, top, screen_w, (screen_h - top).max(120))
            }
            PanelMode::BottomOnly => {
                let bot = BOTTOM_BAR_H + f_pad;
                Rect::new(0, 0, screen_w, (screen_h - bot).max(120))
            }
            PanelMode::TopAndBottom => {
                let top = DUAL_TOP_BAR_H + f_pad;
                let bot = BOTTOM_BAR_H + f_pad;
                Rect::new(0, top, screen_w, (screen_h - top - bot).max(120))
            }
        }
    }

    fn compute_layout(
        &self,
        screen_w: i32,
        screen_h: i32,
        windows: &[PanelWindowEntry],
    ) -> ComputedPanelLayout {
        let dt = rtc::now_local();
        let clock_str = format!("{}  ·  {}", rtc::format_time(dt), rtc::format_date(dt));
        let clock_w = Compositor::measure_text_px(&clock_str) + 24;

        let mode_lbl = self.mode.short_badge();
        let mode_w = Compositor::measure_text_px(mode_lbl) + 22;

        let tray_w = 190;
        let bar_x = if self.floating { PANEL_FLOAT_MARGIN_X } else { 0 };
        let bar_w = (screen_w - bar_x * 2).max(400);
        let bar_right = bar_x + bar_w;
        let fy = if self.floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        let icon_only = self.dock_mode == DockDisplayMode::IconOnly;

        match self.mode {
            PanelMode::TopAndBottom => {
                // Sleek Artan 1.0 Top Status Bar (`42px`)
                let top_h = DUAL_TOP_BAR_H;
                let top_y = fy;
                let ctl_h = 30;
                let pad_y = top_y + (top_h - ctl_h) / 2;

                let brand_rect = Rect::new(bar_x + 10, pad_y, 90, ctl_h);
                let (ws_pill, ws_btns) = build_workspace_rects(brand_rect.right() + 8, top_y, top_h);
                let clock_rect = Rect::new((screen_w - clock_w) / 2, pad_y, clock_w, ctl_h);

                let bell_w = 30;
                let bell_x = bar_right - bell_w - 10;
                let bell_rect = Rect::new(bell_x, pad_y, bell_w, ctl_h);
                let mode_x = bell_x - mode_w - 6;
                let mode_btn = Rect::new(mode_x, pad_y, mode_w, ctl_h);
                let tray_x = mode_x - tray_w - 8;
                let tray_rect = Rect::new(tray_x, pad_y, tray_w, ctl_h);

                // Spacious Bottom Dockbar (`54px`) supporting FullWidth & ContentWidth + Left/Center/Right!
                let bot_h = BOTTOM_BAR_H;
                let bot_y = screen_h - bot_h - fy;
                let dock_h = bot_h - 14;
                let dock_y = bot_y + 5;

                let avail_w = (bar_w - 28).max(120);
                let (mut dock_slots, total_w) = build_dock_slots(
                    &self.pinned_order,
                    &self.unpinned_order,
                    windows,
                    icon_only,
                    avail_w,
                    dock_y,
                    dock_h,
                    true,
                );

                let (dock_surface, dock_rounded, start_x) = match self.dock_width {
                    DockWidthMode::FullWidth => {
                        let sx = match self.dock_align {
                            DockAlignment::Left => bar_x + 14,
                            DockAlignment::Center => bar_x + ((bar_w - total_w) / 2).max(14),
                            DockAlignment::Right => (bar_right - total_w - 14).max(bar_x + 14),
                        };
                        (Rect::new(bar_x, bot_y, bar_w, bot_h), self.floating, sx)
                    }
                    DockWidthMode::ContentWidth => {
                        let edge_x = if self.floating { PANEL_FLOAT_MARGIN_X } else { 10 };
                        let dock_w = (total_w + 24).clamp(64, (screen_w - edge_x * 2).max(64));
                        let dock_x = match self.dock_align {
                            DockAlignment::Left => edge_x,
                            DockAlignment::Center => (screen_w - dock_w) / 2,
                            DockAlignment::Right => (screen_w - dock_w - edge_x).max(edge_x),
                        };
                        let sx = dock_x + (dock_w - total_w) / 2;
                        (Rect::new(dock_x, bot_y, dock_w, bot_h), true, sx)
                    }
                };
                for slot in &mut dock_slots {
                    slot.rect.x += start_x;
                }

                let top_rect = Rect::new(bar_x, top_y, bar_w, top_h);
                let mut surfaces = Vec::with_capacity(2);
                surfaces.push((top_rect, self.floating));
                surfaces.push((dock_surface, dock_rounded));

                ComputedPanelLayout {
                    surfaces,
                    top_bar: Some(top_rect),
                    brand_rect,
                    ws_pill,
                    ws_btns,
                    dock_slots,
                    mode_btn,
                    tray_rect,
                    bell_rect,
                    clock_rect,
                    clock_str,
                }
            }
            PanelMode::TopOnly | PanelMode::BottomOnly => {
                let is_top = self.mode == PanelMode::TopOnly;
                let bar_h = if is_top { TOP_ONLY_BAR_H } else { BOTTOM_BAR_H };
                let bar_y = if is_top { fy } else { screen_h - bar_h - fy };
                let pill_h = 32;
                let pill_y = bar_y + (bar_h - pill_h) / 2;
                let dock_h = bar_h - 14;
                let dock_y = bar_y + (bar_h - dock_h) / 2;
                let bell_w = 32;

                match self.dock_width {
                    DockWidthMode::FullWidth => {
                        let brand_rect = Rect::new(bar_x + 10, pill_y, 90, pill_h);
                        let (ws_pill, ws_btns) =
                            build_workspace_rects(brand_rect.right() + 8, bar_y, bar_h);
                        let bell_x = bar_right - bell_w - 10;
                        let bell_rect = Rect::new(bell_x, pill_y, bell_w, pill_h);
                        let clock_x = (bell_x - clock_w - 6).max(bar_x + 520);
                        let clock_rect = Rect::new(clock_x, pill_y, clock_w, pill_h);
                        let mode_x = clock_x - mode_w - 8;
                        let mode_btn = Rect::new(mode_x, pill_y, mode_w, pill_h);
                        let tray_x = mode_x - tray_w - 8;
                        let tray_rect = Rect::new(tray_x, pill_y, tray_w, pill_h);

                        let rec_reserve = if crate::video::is_recording() { 114 } else { 0 };
                        let zone_l = ws_pill.right() + 12;
                        let zone_r = (tray_x - 14 - rec_reserve).max(zone_l);
                        let zone_w = (zone_r - zone_l).max(0);
                        let (mut dock_slots, total_w) = build_dock_slots(
                            &self.pinned_order,
                            &self.unpinned_order,
                            windows,
                            icon_only,
                            zone_w,
                            dock_y,
                            dock_h,
                            false,
                        );

                        let start_x = match self.dock_align {
                            DockAlignment::Left => zone_l,
                            DockAlignment::Center => {
                                let ideal = (screen_w - total_w) / 2;
                                ideal.clamp(zone_l, (zone_r - total_w).max(zone_l))
                            }
                            DockAlignment::Right => (zone_r - total_w).max(zone_l),
                        };
                        for slot in &mut dock_slots {
                            slot.rect.x += start_x;
                        }

                        let full_bar = Rect::new(bar_x, bar_y, bar_w, bar_h);
                        let mut surfaces = Vec::with_capacity(1);
                        surfaces.push((full_bar, self.floating));

                        ComputedPanelLayout {
                            surfaces,
                            top_bar: if is_top { Some(full_bar) } else { None },
                            brand_rect,
                            ws_pill,
                            ws_btns,
                            dock_slots,
                            mode_btn,
                            tray_rect,
                            bell_rect,
                            clock_rect,
                            clock_str,
                        }
                    }
                    DockWidthMode::ContentWidth => {
                        // Sleek 3-island segmented floating dock: [Artan | 1 2 3 4]  [Content-Width Dock]  [Tray|Mode|Clock|Bell]
                        let edge_x = if self.floating { PANEL_FLOAT_MARGIN_X } else { 10 };
                        let brand_rect = Rect::new(edge_x + 8, pill_y, 90, pill_h);
                        let (ws_pill, ws_btns) =
                            build_workspace_rects(brand_rect.right() + 6, bar_y, bar_h);
                        let brand_island =
                            Rect::new(edge_x, bar_y, (ws_pill.right() - edge_x) + 10, bar_h);

                        let status_inner_w = tray_w + 8 + mode_w + 8 + clock_w + 6 + bell_w;
                        let status_island_w = status_inner_w + 18;
                        let status_island_x =
                            (screen_w - edge_x - status_island_w).max(brand_island.right() + 60);
                        let status_island = Rect::new(status_island_x, bar_y, status_island_w, bar_h);

                        let tray_rect = Rect::new(status_island_x + 9, pill_y, tray_w, pill_h);
                        let mode_btn = Rect::new(tray_rect.right() + 8, pill_y, mode_w, pill_h);
                        let clock_rect = Rect::new(mode_btn.right() + 8, pill_y, clock_w, pill_h);
                        let bell_rect = Rect::new(clock_rect.right() + 6, pill_y, bell_w, pill_h);

                        let mid_l = brand_island.right() + 12;
                        let mid_r = (status_island.x - 12).max(mid_l);
                        let mid_w = (mid_r - mid_l).max(0);
                        let (mut dock_slots, total_w) = build_dock_slots(
                            &self.pinned_order,
                            &self.unpinned_order,
                            windows,
                            icon_only,
                            (mid_w - 22).max(0),
                            dock_y,
                            dock_h,
                            false,
                        );
                        let dock_w = (total_w + 22).min(mid_w).max(54.min(mid_w));
                        let dock_x = match self.dock_align {
                            DockAlignment::Left => mid_l,
                            DockAlignment::Center => {
                                ((screen_w - dock_w) / 2).clamp(mid_l, (mid_r - dock_w).max(mid_l))
                            }
                            DockAlignment::Right => (mid_r - dock_w).max(mid_l),
                        };
                        let dock_island = Rect::new(dock_x, bar_y, dock_w, bar_h);
                        let start_x = dock_x + (dock_w - total_w) / 2;
                        for slot in &mut dock_slots {
                            slot.rect.x += start_x;
                        }

                        let mut surfaces = Vec::with_capacity(3);
                        surfaces.push((brand_island, true));
                        if dock_island.w >= 32 {
                            surfaces.push((dock_island, true));
                        }
                        surfaces.push((status_island, true));

                        ComputedPanelLayout {
                            surfaces,
                            top_bar: None,
                            brand_rect,
                            ws_pill,
                            ws_btns,
                            dock_slots,
                            mode_btn,
                            tray_rect,
                            bell_rect,
                            clock_rect,
                            clock_str,
                        }
                    }
                }
            }
        }
    }

    pub fn hit_test(
        &self,
        mx: i32,
        my: i32,
        screen_w: i32,
        screen_h: i32,
        windows: &[PanelWindowEntry],
    ) -> PanelHit {
        let layout = self.compute_layout(screen_w, screen_h, windows);
        let in_surface = layout.surfaces.iter().any(|&(r, _)| r.contains(mx, my));
        if !in_surface {
            return PanelHit::Outside;
        }
        if layout.brand_rect.contains(mx, my) {
            return PanelHit::BrandButton;
        }
        for (i, r) in layout.ws_btns.iter().enumerate() {
            if r.contains(mx, my) {
                return PanelHit::Workspace(i as u8);
            }
        }
        if layout.clock_rect.contains(mx, my) {
            return PanelHit::Clock;
        }
        if layout.tray_rect.contains(mx, my) {
            return PanelHit::QuickTray;
        }
        if layout.bell_rect.contains(mx, my) {
            return PanelHit::NotificationBell;
        }
        if crate::video::is_recording() {
            let rec_r = Rect::new(layout.tray_rect.x - 112, layout.tray_rect.y, 104, layout.tray_rect.h);
            if rec_r.contains(mx, my) {
                return PanelHit::StopRecording;
            }
        }
        if layout.mode_btn.contains(mx, my) {
            return PanelHit::CyclePanelMode;
        }
        for slot in &layout.dock_slots {
            if slot.rect.contains(mx, my) {
                if let Some(idx) = slot.win_idx {
                    if let Some(w) = windows.get(idx) {
                        return PanelHit::WindowPill(w.id);
                    }
                } else if let Some((kind, _)) = slot.pinned {
                    return PanelHit::QuickLaunch(kind);
                }
            }
        }
        PanelHit::PanelBackground
    }

    pub fn all_pill_rects(
        &self,
        screen_w: i32,
        screen_h: i32,
        windows: &[PanelWindowEntry],
    ) -> Vec<(WindowId, Rect)> {
        let layout = self.compute_layout(screen_w, screen_h, windows);
        let mut out = Vec::new();
        for slot in &layout.dock_slots {
            if let Some(idx) = slot.win_idx {
                if let Some(w) = windows.get(idx) {
                    out.push((w.id, slot.rect));
                }
            }
        }
        out
    }

    pub fn pill_at(
        &self,
        mx: i32,
        my: i32,
        screen_w: i32,
        screen_h: i32,
        windows: &[PanelWindowEntry],
    ) -> Option<(WindowId, Rect)> {
        let layout = self.compute_layout(screen_w, screen_h, windows);
        for slot in &layout.dock_slots {
            if slot.rect.contains(mx, my) {
                if let Some(idx) = slot.win_idx {
                    if let Some(w) = windows.get(idx) {
                        return Some((w.id, slot.rect));
                    }
                }
            }
        }
        None
    }

    /// Renders active top and/or bottom Artan 1.0 frosted-glass floating panels.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        brand_icon: Option<&ImageBuffer>,
        windows: &[PanelWindowEntry],
        active_workspace: u8,
        ws_counts: [u8; 4],
        start_menu_open: bool,
        calendar_open: bool,
        quick_open: bool,
        notify_open: bool,
        hovered_pill: Option<WindowId>,
        now_tick: u64,
    ) {
        self.render_internal(
            comp,
            theme,
            brand_icon,
            windows,
            active_workspace,
            ws_counts,
            start_menu_open,
            calendar_open,
            quick_open,
            notify_open,
            hovered_pill,
            now_tick,
            false,
        );
    }

    /// Phase 16D fast path: renders ONLY the bar containing the live RTC clock (skipping the separate
    /// bottom dockbar in `TopAndBottom` mode so partial dirty-rect repaints never double-blur the dock).
    #[allow(clippy::too_many_arguments)]
    pub fn render_clock_bar_only(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        brand_icon: Option<&ImageBuffer>,
        windows: &[PanelWindowEntry],
        active_workspace: u8,
        ws_counts: [u8; 4],
        start_menu_open: bool,
        calendar_open: bool,
        quick_open: bool,
        notify_open: bool,
        hovered_pill: Option<WindowId>,
        now_tick: u64,
    ) {
        self.render_internal(
            comp,
            theme,
            brand_icon,
            windows,
            active_workspace,
            ws_counts,
            start_menu_open,
            calendar_open,
            quick_open,
            notify_open,
            hovered_pill,
            now_tick,
            self.mode == PanelMode::TopAndBottom,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn render_internal(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        brand_icon: Option<&ImageBuffer>,
        windows: &[PanelWindowEntry],
        active_workspace: u8,
        ws_counts: [u8; 4],
        start_menu_open: bool,
        calendar_open: bool,
        quick_open: bool,
        notify_open: bool,
        hovered_pill: Option<WindowId>,
        now_tick: u64,
        top_bar_only: bool,
    ) {
        let sw = comp.width();
        let sh = comp.height();
        let layout = self.compute_layout(sw, sh, windows);

        // 1. Frosted glass panel bar(s) / segmented islands
        let surface_slice = if top_bar_only && !layout.surfaces.is_empty() {
            &layout.surfaces[..1]
        } else {
            &layout.surfaces[..]
        };
        for &(surf, rounded) in surface_slice {
            let glass = GlassStyle::panel_bar(
                theme.panel_tint,
                theme.border_inactive,
                theme.is_light(),
                rounded,
            );
            if rounded {
                comp.draw_soft_shadow(
                    surf.x,
                    surf.y,
                    surf.w,
                    surf.h,
                    glass.corner_radius,
                    8,
                    theme.shadow_unfocused,
                );
            }
            comp.draw_glass_surface(surf.x, surf.y, surf.w, surf.h, glass);
        }

        // 2. Minimalist borderless `Artan` brand launcher pill
        let br = layout.brand_rect;
        let brand_t = self.hover.strength(PanelHit::BrandButton, now_tick);
        if start_menu_open {
            comp.fill_rounded_rect_alpha(br.x, br.y, br.w, br.h, br.h / 2, theme.accent, 52);
        } else if brand_t > 4 {
            comp.fill_rounded_rect_alpha(
                br.x,
                br.y,
                br.w,
                br.h,
                br.h / 2,
                theme.surface_alt,
                lerp_u8(0, 178, brand_t),
            );
        }
        let brand_txt_x = if let Some(icon) = brand_icon {
            let iy = br.y + (br.h - icon.height as i32) / 2;
            comp.blit_image(icon, br.x + 8, iy, 255);
            br.x + 32
        } else {
            br.x + 12
        };
        comp.draw_text_clipped(
            brand_txt_x,
            br.y + (br.h - 16) / 2,
            "Artan",
            theme.text_primary,
            br.right() - brand_txt_x - 4,
        );

        // 2b. Phase 17C: Artan 1.0 Virtual Workspace Switcher Pill `( (1) 2 3 4 )`
        let wsp = layout.ws_pill;
        comp.fill_rounded_rect_alpha(
            wsp.x,
            wsp.y,
            wsp.w,
            wsp.h,
            wsp.h / 2,
            theme.surface_alt,
            if theme.is_light() { 188 } else { 158 },
        );
        for i in 0..4usize {
            let r = layout.ws_btns[i];
            let is_active = active_workspace as usize == i;
            let hov_t = self.hover.strength(PanelHit::Workspace(i as u8), now_tick);
            if is_active {
                comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, r.h / 2, theme.accent, 240);
            } else if hov_t > 4 {
                comp.fill_rounded_rect_alpha(
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    r.h / 2,
                    theme.surface,
                    lerp_u8(0, 200, hov_t),
                );
            }
            let digit = match i {
                0 => "1",
                1 => "2",
                2 => "3",
                _ => "4",
            };
            let dw = Compositor::measure_text_px(digit);
            let fg = if is_active {
                crate::framebuffer::RgbColor::new(255, 255, 255)
            } else {
                blend_rgb_u8(theme.text_muted, theme.text_primary, hov_t)
            };
            comp.draw_text_clipped(r.x + (r.w - dw) / 2, r.y + (r.h - 16) / 2, digit, fg, r.w);
            // Tiny presence dot beneath inactive workspaces containing open windows
            if !is_active && ws_counts[i] > 0 {
                comp.fill_rounded_rect_alpha(
                    r.x + (r.w - 4) / 2,
                    r.bottom() - 3,
                    4,
                    2,
                    1,
                    theme.accent,
                    200,
                );
            }
        }

        // 3. In `TopAndBottom` mode, show subtle borderless active app capsule on Top Bar
        if self.mode == PanelMode::TopAndBottom {
            if let Some(top) = layout.top_bar {
                let badge_x = layout.ws_pill.right() + 10;
                let max_w = (layout.clock_rect.x - badge_x - 16).max(0);
                if max_w > 60 {
                    let active_txt = windows
                        .iter()
                        .find(|w| w.is_focused)
                        .map(|w| w.title.as_str())
                        .unwrap_or("Desktop");
                    let pill_w = (Compositor::measure_text_px(active_txt) + 24).min(max_w);
                    let ph = 28;
                    let py = top.y + (top.h - ph) / 2;
                    comp.fill_rounded_rect_alpha(
                        badge_x,
                        py,
                        pill_w,
                        ph,
                        ph / 2,
                        theme.surface_alt,
                        if theme.is_light() { 175 } else { 155 },
                    );
                    comp.draw_text_clipped(
                        badge_x + 12,
                        py + (ph - 16) / 2,
                        active_txt,
                        theme.text_primary,
                        pill_w - 20,
                    );
                }
            }
        }

        // 4. Unified Pinned + Running Dockbar slots (skipped during top-bar-only clock fast path)
        if !top_bar_only {
        let active_drag = self.drag.filter(|d| d.active);
        let mut floating_drag_slot: Option<(DockSlot, i32, i32)> = None;

        // Compute horizontal drag clamping range for the active drag group
        let (group_min_x, group_max_x) = if let Some(d) = active_drag {
            let mut min_x = i32::MAX;
            let mut max_x = i32::MIN;
            for s in &layout.dock_slots {
                if Self::same_drag_group(d.target, s) {
                    min_x = min_x.min(s.rect.x);
                    max_x = max_x.max(s.rect.right());
                }
            }
            if min_x < max_x {
                (min_x - 8, max_x + 8)
            } else {
                (0, sw)
            }
        } else {
            (0, sw)
        };

        for &slot in &layout.dock_slots {
            if slot.has_leading_sep {
                let sep_x = slot.rect.x - 6;
                comp.fill_rect_alpha(
                    sep_x,
                    slot.rect.y + 8,
                    1,
                    (slot.rect.h - 16).max(10),
                    theme.border_inactive,
                    120,
                );
            }

            if let Some(d) = active_drag {
                if Self::slot_matches_target(&slot, windows, d.target) {
                    // Render soft glowing drop-zone placeholder in the target slot!
                    let r = slot.rect;
                    comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 11, theme.accent, 28);
                    comp.stroke_rounded_rect_alpha(r.x, r.y, r.w, r.h, 11, theme.accent, 96);
                    floating_drag_slot = Some((slot, d.current_x, d.grab_offset_x));
                    continue;
                }
            }

            self.render_dock_slot(
                comp,
                theme,
                slot,
                slot.rect,
                windows,
                hovered_pill,
                now_tick,
                false,
            );
        }

        // 4b. Floating lifted Dockbar icon drawn cleanly on top of all neighboring icons during drag!
        if let Some((slot, cur_x, grab_off_x)) = floating_drag_slot {
            let r = slot.rect;
            let drag_x = (cur_x - grab_off_x).clamp(group_min_x, (group_max_x - r.w).max(group_min_x));
            let lift_dy = if self.mode == PanelMode::TopOnly { 4 } else { -4 };
            let float_rect = Rect::new(drag_x, r.y + lift_dy, r.w, r.h);
            comp.draw_soft_shadow(
                float_rect.x,
                float_rect.y,
                float_rect.w,
                float_rect.h,
                11,
                8,
                theme.shadow_focused,
            );
            self.render_dock_slot(
                comp,
                theme,
                slot,
                float_rect,
                windows,
                None,
                now_tick,
                true,
            );
        }
        } // end !top_bar_only

        // 6. Centered/Right borderless Clock Pill
        let cr = layout.clock_rect;
        let clock_t = self.hover.strength(PanelHit::Clock, now_tick);
        if calendar_open {
            comp.fill_rounded_rect_alpha(cr.x, cr.y, cr.w, cr.h, cr.h / 2, theme.accent, 48);
        } else if clock_t > 4 {
            comp.fill_rounded_rect_alpha(
                cr.x,
                cr.y,
                cr.w,
                cr.h,
                cr.h / 2,
                theme.surface_alt,
                lerp_u8(0, 178, clock_t),
            );
        }
        let clock_fg = if calendar_open {
            theme.accent
        } else {
            blend_rgb_u8(theme.text_primary, theme.accent, clock_t)
        };
        let cw = Compositor::measure_text_px(&layout.clock_str);
        comp.draw_text_clipped(
            cr.x + (cr.w - cw) / 2,
            cr.y + (cr.h - 16) / 2,
            &layout.clock_str,
            clock_fg,
            cr.w - 8,
        );

        // 7. Sleek Borderless System Tray Capsule (`Net | BT | Audio | Battery %100 | KBD`)
        let tr = layout.tray_rect;
        let tray_t = self.hover.strength(PanelHit::QuickTray, now_tick);
        let tray_r = tr.h / 2;
        let tray_idle_a = if theme.is_light() { 195u8 } else { 168u8 };
        let (tray_col, tray_alpha) = if quick_open {
            (theme.accent, 54u8)
        } else if tray_t > 4 {
            (
                blend_rgb_u8(theme.surface_alt, theme.accent, (tray_t as u16 * 120 / 255) as u8),
                lerp_u8(tray_idle_a, 206, tray_t),
            )
        } else {
            (theme.surface_alt, tray_idle_a)
        };
        comp.fill_rounded_rect_alpha(tr.x, tr.y, tr.w, tr.h, tray_r, tray_col, tray_alpha);
        let iy = tr.y + (tr.h - 15) / 2;
        let ns = net::snapshot();
        icons::draw_icon(
            comp,
            theme,
            if ns.wifi_enabled {
                IconId::Wifi
            } else if ns.link_up {
                IconId::Network
            } else {
                IconId::WifiOff
            },
            tr.x + 12,
            iy,
            15,
            if ns.link_up || ns.wifi_enabled { 245 } else { 150 },
        );
        let bts = bluetooth::snapshot();
        icons::draw_icon(
            comp,
            theme,
            if bts.powered {
                IconId::Bluetooth
            } else {
                IconId::BluetoothOff
            },
            tr.x + 32,
            iy,
            15,
            if bts.powered { 245 } else { 150 },
        );
        icons::draw_icon(
            comp,
            theme,
            if audio::is_muted() { IconId::AudioMuted } else { IconId::Audio },
            tr.x + 52,
            iy,
            15,
            245,
        );
        let bs = battery::snapshot();
        icons::draw_icon(
            comp,
            theme,
            if bs.charging {
                IconId::BatteryCharging
            } else {
                IconId::Battery
            },
            tr.x + 72,
            iy,
            15,
            245,
        );
        let tray_txt = format!("%{}  {}", bs.percent, keyboard::layout().short_badge());
        comp.draw_text_clipped(
            tr.x + 93,
            tr.y + (tr.h - 16) / 2,
            &tray_txt,
            theme.text_primary,
            tr.w - 102,
        );

        // 7a. Live Screen Recording `● REC MM:SS` Stop Pill when recording is active
        if crate::video::is_recording() {
            let rr = Rect::new(tr.x - 112, tr.y, 104, tr.h);
            let rec_t = self.hover.strength(PanelHit::StopRecording, now_tick);
            let bg = blend_rgb_u8(
                crate::framebuffer::RgbColor::new(196, 36, 52),
                crate::framebuffer::RgbColor::new(230, 56, 72),
                rec_t,
            );
            comp.fill_rounded_rect_alpha(rr.x, rr.y, rr.w, rr.h, rr.h / 2, bg, 232);
            let pulse_on = ((now_tick / 35) & 1) == 0;
            comp.fill_rounded_rect_alpha(
                rr.x + 10,
                rr.y + (rr.h - 8) / 2,
                8,
                8,
                4,
                crate::framebuffer::RgbColor::new(255, 255, 255),
                if pulse_on { 255 } else { 110 },
            );
            let secs = crate::video::recording_elapsed_secs();
            let rec_lbl = format!("REC {:02}:{:02}", (secs / 60).min(99), secs % 60);
            comp.draw_text_clipped(
                rr.x + 24,
                rr.y + (rr.h - 16) / 2,
                &rec_lbl,
                crate::framebuffer::RgbColor::new(255, 255, 255),
                rr.w - 28,
            );
        }

        // 8. Compact borderless Panel Mode switcher capsule
        let mr = layout.mode_btn;
        let mode_t = self.hover.strength(PanelHit::CyclePanelMode, now_tick);
        let mode_col = blend_rgb_u8(theme.surface_alt, theme.accent, (mode_t as u16 * 125 / 255) as u8);
        let mode_a = lerp_u8(165, 208, mode_t);
        comp.fill_rounded_rect_alpha(mr.x, mr.y, mr.w, mr.h, mr.h / 2, mode_col, mode_a);
        let ml = self.mode.short_badge();
        let mlw = Compositor::measure_text_px(ml);
        comp.draw_text_clipped(
            mr.x + (mr.w - mlw) / 2,
            mr.y + (mr.h - 16) / 2,
            ml,
            theme.accent,
            mr.w - 6,
        );

        // 9. Phase 17B: Artan 1.0 Notification Center Bell Capsule with Unread / DND badge dot
        let blr = layout.bell_rect;
        let bell_t = self.hover.strength(PanelHit::NotificationBell, now_tick);
        if notify_open {
            comp.fill_rounded_rect_alpha(blr.x, blr.y, blr.w, blr.h, blr.h / 2, theme.accent, 54);
        } else if bell_t > 4 {
            comp.fill_rounded_rect_alpha(
                blr.x,
                blr.y,
                blr.w,
                blr.h,
                blr.h / 2,
                theme.surface_alt,
                lerp_u8(0, 195, bell_t),
            );
        }
        let bell_alpha = if crate::ui::notifications::is_dnd() { 135 } else { 255 };
        icons::draw_icon(
            comp,
            theme,
            IconId::Bell,
            blr.x + (blr.w - 16) / 2,
            blr.y + (blr.h - 16) / 2,
            16,
            bell_alpha,
        );
        let unread = crate::ui::notifications::unread_count();
        if crate::ui::notifications::is_dnd() {
            comp.fill_rounded_rect_alpha(blr.right() - 9, blr.y + 5, 6, 6, 3, theme.warn_amber, 240);
        } else if unread > 0 {
            comp.fill_rounded_rect_alpha(blr.right() - 9, blr.y + 5, 6, 6, 3, theme.accent, 250);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_dock_slot(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        slot: DockSlot,
        prect: Rect,
        windows: &[PanelWindowEntry],
        hovered_pill: Option<WindowId>,
        now_tick: u64,
        is_floating_drag: bool,
    ) {
        let lift_sign = if self.mode == PanelMode::TopOnly { 1 } else { -1 };

        if let Some(idx) = slot.win_idx {
            let Some(win) = windows.get(idx) else {
                return;
            };
            let hov_t = if is_floating_drag {
                0
            } else {
                let base_t = self.hover.strength(PanelHit::WindowPill(win.id), now_tick);
                if hovered_pill == Some(win.id) {
                    base_t.max(196)
                } else {
                    base_t
                }
            };
            let icon_lift = (((hov_t as i32 * 2) + 127) / 255) * lift_sign;

            if is_floating_drag {
                comp.fill_rounded_rect_alpha(prect.x, prect.y, prect.w, prect.h, 11, theme.surface_alt, 238);
                comp.stroke_rounded_rect_alpha(prect.x, prect.y, prect.w, prect.h, 11, theme.accent, 170);
            } else if win.is_focused {
                let bg = blend_rgb_u8(
                    theme.surface_alt,
                    theme.accent,
                    (hov_t as u16 * 56 / 255) as u8,
                );
                let a = lerp_u8(202, 234, hov_t);
                comp.fill_rounded_rect_alpha(prect.x, prect.y, prect.w, prect.h, 11, bg, a);
            } else {
                let base_a = if self.dock_mode == DockDisplayMode::IconAndTitle {
                    145u8
                } else {
                    95u8
                };
                let bg = blend_rgb_u8(
                    theme.surface_recessed,
                    theme.accent,
                    (hov_t as u16 * 110 / 255) as u8,
                );
                let a = lerp_u8(base_a, 198, hov_t);
                comp.fill_rounded_rect_alpha(prect.x, prect.y, prect.w, prect.h, 11, bg, a);
            }

            // Glowing active pill / subtle dot neatly underneath running app slot
            let dot_col = if win.is_focused {
                theme.accent
            } else if win.is_minimized {
                theme.warn_amber
            } else {
                theme.text_muted
            };
            let dot_w = if win.is_focused {
                18
            } else {
                6 + ((hov_t as i32 * 6 + 127) / 255)
            };
            let dot_y = if self.mode == PanelMode::TopAndBottom {
                prect.bottom() + 2
            } else {
                prect.bottom() - 2
            };
            comp.fill_rounded_rect_alpha(
                prect.x + (prect.w - dot_w) / 2,
                dot_y,
                dot_w,
                3,
                1,
                dot_col,
                250,
            );

            if self.dock_mode == DockDisplayMode::IconOnly {
                let isz = (prect.h - 12).clamp(20, 26);
                let ix = prect.x + (prect.w - isz) / 2;
                let iy = prect.y + (prect.h - isz) / 2 + icon_lift;
                icons::draw_app_icon(
                    comp,
                    theme,
                    win.icon,
                    ix,
                    iy,
                    isz,
                    if win.is_minimized { 185 } else { 255 },
                );
            } else {
                let isz = 18;
                let ix = prect.x + 10;
                let iy = prect.y + (prect.h - isz) / 2 + icon_lift / 2;
                icons::draw_app_icon(
                    comp,
                    theme,
                    win.icon,
                    ix,
                    iy,
                    isz,
                    if win.is_minimized { 185 } else { 255 },
                );
                let fg = if win.is_minimized {
                    theme.text_muted
                } else {
                    theme.text_primary
                };
                comp.draw_text_clipped(
                    prect.x + 34,
                    prect.y + (prect.h - 16) / 2,
                    &win.title,
                    fg,
                    (prect.w - 42).max(0),
                );
            }
        } else if let Some((kind, ic)) = slot.pinned {
            let hov_t = if is_floating_drag {
                0
            } else {
                self.hover.strength(PanelHit::QuickLaunch(kind), now_tick)
            };
            let icon_lift = (((hov_t as i32 * 2) + 127) / 255) * lift_sign;
            if is_floating_drag {
                comp.fill_rounded_rect_alpha(prect.x, prect.y, prect.w, prect.h, 11, theme.surface_alt, 238);
                comp.stroke_rounded_rect_alpha(prect.x, prect.y, prect.w, prect.h, 11, theme.accent, 170);
            } else if hov_t > 4 {
                comp.fill_rounded_rect_alpha(
                    prect.x,
                    prect.y,
                    prect.w,
                    prect.h,
                    11,
                    theme.surface_alt,
                    lerp_u8(0, 178, hov_t),
                );
            }
            let isz = (prect.h - 12).clamp(20, 26);
            let ix = prect.x + (prect.w - isz) / 2;
            let iy = prect.y + (prect.h - isz) / 2 + icon_lift;
            icons::draw_icon(comp, theme, ic, ix, iy, isz, 255);
        }
    }
}

/// Builds unified pinned + running Dockbar slots anchored at relative `x = 0`, returning `(slots, total_width)`.
#[allow(clippy::too_many_arguments)]
fn build_dock_slots(
    pinned_order: &[BuiltinAppKind],
    unpinned_order: &[WindowId],
    windows: &[PanelWindowEntry],
    icon_only: bool,
    avail_w: i32,
    y: i32,
    h: i32,
    is_dual_bottom: bool,
) -> (Vec<DockSlot>, i32) {
    let mut claimed = alloc::vec![false; windows.len()];
    let mut raw: Vec<(Option<(BuiltinAppKind, IconId)>, Option<usize>, bool)> = Vec::new();

    // 1. Pinned apps in user-chosen left-to-right order: bind focused/first matching running window onto its pinned slot!
    for &kind in pinned_order {
        let Some((pin_id, ic)) = pinned_app_meta(kind) else {
            continue;
        };
        let matched = windows
            .iter()
            .enumerate()
            .find(|&(i, w)| !claimed[i] && w.is_focused && w.app_id.eq_ignore_ascii_case(pin_id))
            .or_else(|| {
                windows
                    .iter()
                    .enumerate()
                    .find(|&(i, w)| !claimed[i] && w.app_id.eq_ignore_ascii_case(pin_id))
            })
            .map(|(i, _)| i);

        if let Some(idx) = matched {
            claimed[idx] = true;
            raw.push((Some((kind, ic)), Some(idx), false));
        } else {
            raw.push((Some((kind, ic)), None, false));
        }
    }

    // 2. Unpinned running windows (ordered by user's drag order in `unpinned_order`, then open order) after a hairline divider.
    let mut unpinned_indices: Vec<usize> = (0..windows.len()).filter(|&i| !claimed[i]).collect();
    unpinned_indices.sort_by_key(|&idx| {
        let wid = windows[idx].id;
        unpinned_order
            .iter()
            .position(|&id| id == wid)
            .unwrap_or(usize::MAX)
    });
    for (pos, idx) in unpinned_indices.into_iter().enumerate() {
        raw.push((None, Some(idx), pos == 0));
    }

    let gap = 8;
    let sep_extra = 10;
    let idle_w = if is_dual_bottom { 42 } else { 40 };
    let active_max_w = if icon_only {
        if is_dual_bottom { 44 } else { 42 }
    } else {
        158
    };
    let active_min_w = if icon_only { 36 } else { 72 };

    let mut fixed_w = 0i32;
    let mut active_count = 0i32;
    for (i, &(_, win_idx, has_sep)) in raw.iter().enumerate() {
        if i > 0 {
            fixed_w += gap;
        }
        if has_sep {
            fixed_w += sep_extra;
        }
        if win_idx.is_some() {
            active_count += 1;
        } else {
            fixed_w += idle_w;
        }
    }

    let active_w = if active_count > 0 {
        let rem = (avail_w - fixed_w).max(active_min_w);
        (rem / active_count).clamp(active_min_w, active_max_w)
    } else {
        active_max_w
    };

    let mut out = Vec::with_capacity(raw.len());
    let mut cx = 0i32;
    for (i, (pinned, win_idx, has_sep)) in raw.into_iter().enumerate() {
        if i > 0 {
            cx += gap;
        }
        if has_sep {
            cx += sep_extra;
        }
        let w = if win_idx.is_some() { active_w } else { idle_w };
        if cx + w > avail_w && !out.is_empty() {
            break;
        }
        out.push(DockSlot {
            rect: Rect::new(cx, y, w, h),
            pinned,
            win_idx,
            has_leading_sep: has_sep,
        });
        cx += w;
    }

    let total_w = out.last().map(|s| s.rect.right()).unwrap_or(0);
    (out, total_w)
}
