//! # Artan UI Panel & Dockbar State Subsystem (`kernel/src/ui/panel.rs`)
//!
//! Stores canonical panel & dockbar configuration enums (`PanelMode`, `DockDisplayMode`,
//! `DockWidthMode`, `DockAlignment`), pinned dockbar order helpers, live atomic mirrors,
//! and work-area geometry consumed by the Ring 0 Window Manager and Ring 3 `artan.shell`.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::serial_println;
use crate::ui::constants::{matches_any, APPS, PANEL};
use crate::ui::icons::{AppIcon, IconId};
use crate::ui::lifecycle::{AppState, BuiltinAppKind, WindowId};
use crate::ui::theme::Rect;

/// Height of the single Top bar when `PanelMode::TopOnly` is active.
pub const TOP_ONLY_BAR_H: i32 = 48;

/// Height of the sleek Top status bar when `PanelMode::TopAndBottom` is active.
pub const DUAL_TOP_BAR_H: i32 = 42;

/// Height of the spacious Bottom dockbar when `PanelMode::BottomOnly` or `PanelMode::TopAndBottom` is active.
pub const BOTTOM_BAR_H: i32 = 54;

/// Outer horizontal/vertical margin around floating panels.
#[allow(dead_code)]
pub const PANEL_FLOAT_MARGIN_X: i32 = 12;
pub const PANEL_FLOAT_MARGIN_Y: i32 = 8;

/// Persistent desktop layout configuration path on the system disk.
#[allow(dead_code)]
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
    pub const fn short_badge(&self) -> &'static str {
        match self {
            Self::TopOnly => "Top",
            Self::BottomOnly => "Bot",
            Self::TopAndBottom => "Dual",
        }
    }

    #[allow(dead_code)]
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
#[allow(dead_code)]
pub struct PanelWindowEntry {
    pub id: WindowId,
    pub app_id: String,
    pub title: String,
    pub icon: AppIcon,
    pub is_focused: bool,
    pub is_minimized: bool,
    pub app_state: AppState,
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

/// Slim Ring 0 panel layout & dockbar state holder synchronized with Ring 3 `artan.shell`.
pub struct PanelManager {
    mode: PanelMode,
    floating: bool,
    dock_mode: DockDisplayMode,
    dock_width: DockWidthMode,
    dock_align: DockAlignment,
    pinned_order: Vec<BuiltinAppKind>,
}

impl PanelManager {
    /// Initializes panel state strictly from the resolved `DesktopConfig` fields
    /// (does NOT re-read `desktop.cfg`, so Safe Mode defaults are always respected).
    pub fn new(
        initial_mode: PanelMode,
        initial_floating: bool,
        initial_dock_mode: DockDisplayMode,
        initial_dock_width: DockWidthMode,
        initial_dock_align: DockAlignment,
        initial_pinned_order: &[BuiltinAppKind],
    ) -> Self {
        let pinned_order = normalize_dock_order(initial_pinned_order);
        ACTIVE_PANEL_MODE.store(initial_mode as u8, Ordering::Relaxed);
        PANEL_FLOATING.store(initial_floating, Ordering::Relaxed);
        ACTIVE_DOCK_MODE.store(initial_dock_mode as u8, Ordering::Relaxed);
        ACTIVE_DOCK_WIDTH.store(initial_dock_width as u8, Ordering::Relaxed);
        ACTIVE_DOCK_ALIGN.store(initial_dock_align as u8, Ordering::Relaxed);
        serial_println!(
            "[PANEL] Initialized layout mode='{}' ({}, floating={}, dock='{}', width='{}', align='{}').",
            initial_mode.as_cfg_str(),
            initial_mode.label(),
            initial_floating,
            initial_dock_mode.as_cfg_str(),
            initial_dock_width.as_cfg_str(),
            initial_dock_align.as_cfg_str()
        );
        Self {
            mode: initial_mode,
            floating: initial_floating,
            dock_mode: initial_dock_mode,
            dock_width: initial_dock_width,
            dock_align: initial_dock_align,
            pinned_order,
        }
    }

    #[inline]
    pub fn pinned_order(&self) -> &[BuiltinAppKind] {
        &self.pinned_order
    }

    pub fn set_pinned_order(&mut self, order: &[BuiltinAppKind]) {
        self.pinned_order = normalize_dock_order(order);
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
}
