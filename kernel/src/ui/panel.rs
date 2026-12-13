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
use crate::ui::compositor::Compositor;
use crate::ui::effects::GlassStyle;
use crate::ui::icons::{self, AppIcon, IconId};
use crate::ui::image::ImageBuffer;
use crate::ui::lifecycle::{AppState, BuiltinAppKind, WindowId};
use crate::ui::theme::{ArtanTheme, Rect};

/// Height of the single Top bar when `PanelMode::TopOnly` is active.
pub const TOP_ONLY_BAR_H: i32 = 40;

/// Height of the compact Top status bar when `PanelMode::TopAndBottom` is active.
pub const DUAL_TOP_BAR_H: i32 = 36;

/// Height of the sleek Bottom dockbar when `PanelMode::BottomOnly` or `PanelMode::TopAndBottom` is active.
pub const BOTTOM_BAR_H: i32 = 46;

/// Outer horizontal/vertical margin around floating panels.
pub const PANEL_FLOAT_MARGIN_X: i32 = 10;
pub const PANEL_FLOAT_MARGIN_Y: i32 = 7;

/// Persistent desktop layout configuration path on the FAT16 system disk.
pub const DESKTOP_CFG_PATH: &str = "/Data/System/desktop.cfg";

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
        let s = raw.trim();
        if s.eq_ignore_ascii_case("full")
            || s.eq_ignore_ascii_case("full_width")
            || s.eq_ignore_ascii_case("fullwidth")
            || s.eq_ignore_ascii_case("tam")
        {
            Some(Self::FullWidth)
        } else if s.eq_ignore_ascii_case("content")
            || s.eq_ignore_ascii_case("content_width")
            || s.eq_ignore_ascii_case("fit")
            || s.eq_ignore_ascii_case("compact")
            || s.eq_ignore_ascii_case("icerik")
        {
            Some(Self::ContentWidth)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::FullWidth => "full",
            Self::ContentWidth => "content",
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
        let s = raw.trim();
        if s.eq_ignore_ascii_case("left") || s.eq_ignore_ascii_case("sol") {
            Some(Self::Left)
        } else if s.eq_ignore_ascii_case("center")
            || s.eq_ignore_ascii_case("middle")
            || s.eq_ignore_ascii_case("orta")
        {
            Some(Self::Center)
        } else if s.eq_ignore_ascii_case("right") || s.eq_ignore_ascii_case("sag") {
            Some(Self::Right)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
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
        let s = raw.trim();
        if s.eq_ignore_ascii_case("icon")
            || s.eq_ignore_ascii_case("icons")
            || s.eq_ignore_ascii_case("icon_only")
            || s.eq_ignore_ascii_case("icononly")
            || s.eq_ignore_ascii_case("simge")
        {
            Some(Self::IconOnly)
        } else if s.eq_ignore_ascii_case("title")
            || s.eq_ignore_ascii_case("icon_title")
            || s.eq_ignore_ascii_case("iconandtitle")
            || s.eq_ignore_ascii_case("baslik")
        {
            Some(Self::IconAndTitle)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::IconAndTitle => "icon_title",
            Self::IconOnly => "icon_only",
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
        let s = raw.trim();
        if s.eq_ignore_ascii_case("top")
            || s.eq_ignore_ascii_case("ust")
            || s.eq_ignore_ascii_case("top_only")
        {
            Some(Self::TopOnly)
        } else if s.eq_ignore_ascii_case("bottom")
            || s.eq_ignore_ascii_case("alt")
            || s.eq_ignore_ascii_case("bottom_only")
        {
            Some(Self::BottomOnly)
        } else if s.eq_ignore_ascii_case("both")
            || s.eq_ignore_ascii_case("ust_alt")
            || s.eq_ignore_ascii_case("top_and_bottom")
            || s.eq_ignore_ascii_case("dual")
        {
            Some(Self::TopAndBottom)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::TopOnly => "top",
            Self::BottomOnly => "bottom",
            Self::TopAndBottom => "both",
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
    QuickLaunch(BuiltinAppKind),
    WindowPill(WindowId),
    CyclePanelMode,
    Clock,
    QuickTray,
}

const PINNED_APPS: [(&str, BuiltinAppKind, IconId); 4] = [
    ("artan.filemanager", BuiltinAppKind::FileManager, IconId::FileManager),
    ("artan.terminal", BuiltinAppKind::Terminal, IconId::Terminal),
    ("artan.settings", BuiltinAppKind::Appearance, IconId::Settings),
    ("artan.devices", BuiltinAppKind::DeviceManager, IconId::DeviceManager),
];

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
    dock_slots: Vec<DockSlot>,
    mode_btn: Rect,
    tray_rect: Rect,
    clock_rect: Rect,
    clock_str: String,
}

pub struct PanelManager {
    mode: PanelMode,
    floating: bool,
    dock_mode: DockDisplayMode,
    dock_width: DockWidthMode,
    dock_align: DockAlignment,
}

impl PanelManager {
    pub fn new(
        initial_floating: bool,
        initial_dock_mode: DockDisplayMode,
        initial_dock_width: DockWidthMode,
        initial_dock_align: DockAlignment,
    ) -> Self {
        let mut mode = PanelMode::TopAndBottom;
        let mut floating = initial_floating;
        let mut dock_mode = initial_dock_mode;
        let mut dock_width = initial_dock_width;
        let mut dock_align = initial_dock_align;
        if let Ok(bytes) = fs::read_file(DESKTOP_CFG_PATH) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                for line in txt.lines() {
                    let t = line.trim();
                    if let Some(val) = t.strip_prefix("panel_mode=") {
                        if let Some(parsed) = PanelMode::from_name(val) {
                            mode = parsed;
                        }
                    } else if let Some(val) = t.strip_prefix("panel_floating=") {
                        let f = val.trim();
                        if f.eq_ignore_ascii_case("true") || f == "1" {
                            floating = true;
                        } else if f.eq_ignore_ascii_case("false") || f == "0" {
                            floating = false;
                        }
                    } else if let Some(val) = t.strip_prefix("dock_mode=") {
                        if let Some(dm) = DockDisplayMode::from_name(val) {
                            dock_mode = dm;
                        }
                    } else if let Some(val) = t.strip_prefix("dock_width=") {
                        if let Some(dw) = DockWidthMode::from_name(val) {
                            dock_width = dw;
                        }
                    } else if let Some(val) = t.strip_prefix("dock_align=") {
                        if let Some(da) = DockAlignment::from_name(val) {
                            dock_align = da;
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
        let mode_w = Compositor::measure_text_px(mode_lbl) + 18;

        let tray_w = 178;
        let bar_x = if self.floating { PANEL_FLOAT_MARGIN_X } else { 0 };
        let bar_w = (screen_w - bar_x * 2).max(400);
        let bar_right = bar_x + bar_w;
        let fy = if self.floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        let icon_only = self.dock_mode == DockDisplayMode::IconOnly;

        match self.mode {
            PanelMode::TopAndBottom => {
                // Sleek Artan 1.0 Top Status Bar (`36px`)
                let top_h = DUAL_TOP_BAR_H;
                let top_y = fy;
                let ctl_h = top_h - 10;
                let pad_y = top_y + 5;

                let brand_rect = Rect::new(bar_x + 8, top_y + 4, 86, top_h - 8);
                let clock_rect = Rect::new((screen_w - clock_w) / 2, pad_y, clock_w, ctl_h);

                let mode_x = bar_right - mode_w - 8;
                let mode_btn = Rect::new(mode_x, pad_y, mode_w, ctl_h);
                let tray_x = mode_x - tray_w - 6;
                let tray_rect = Rect::new(tray_x, pad_y, tray_w, ctl_h);

                // Unified Bottom Dockbar (`46px`) supporting FullWidth & ContentWidth + Left/Center/Right!
                let bot_h = BOTTOM_BAR_H;
                let bot_y = screen_h - bot_h - fy;
                let dock_y = bot_y + 4;
                let dock_h = bot_h - 12;

                let avail_w = (bar_w - 24).max(120);
                let (mut dock_slots, total_w) =
                    build_dock_slots(windows, icon_only, avail_w, dock_y, dock_h, true);

                let (dock_surface, dock_rounded, start_x) = match self.dock_width {
                    DockWidthMode::FullWidth => {
                        let sx = match self.dock_align {
                            DockAlignment::Left => bar_x + 12,
                            DockAlignment::Center => bar_x + ((bar_w - total_w) / 2).max(12),
                            DockAlignment::Right => (bar_right - total_w - 12).max(bar_x + 12),
                        };
                        (Rect::new(bar_x, bot_y, bar_w, bot_h), self.floating, sx)
                    }
                    DockWidthMode::ContentWidth => {
                        let edge_x = if self.floating { PANEL_FLOAT_MARGIN_X } else { 8 };
                        let dock_w = (total_w + 20).clamp(56, (screen_w - edge_x * 2).max(56));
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
                    dock_slots,
                    mode_btn,
                    tray_rect,
                    clock_rect,
                    clock_str,
                }
            }
            PanelMode::TopOnly | PanelMode::BottomOnly => {
                let is_top = self.mode == PanelMode::TopOnly;
                let bar_h = if is_top { TOP_ONLY_BAR_H } else { BOTTOM_BAR_H };
                let bar_y = if is_top { fy } else { screen_h - bar_h - fy };
                let pad_y = bar_y + 5;
                let ctl_h = bar_h - 10;

                match self.dock_width {
                    DockWidthMode::FullWidth => {
                        let brand_rect = Rect::new(bar_x + 8, pad_y, 86, ctl_h);
                        let clock_x = (bar_right - clock_w - 8).max(bar_x + 520);
                        let clock_rect = Rect::new(clock_x, pad_y, clock_w, ctl_h);
                        let mode_x = clock_x - mode_w - 6;
                        let mode_btn = Rect::new(mode_x, pad_y, mode_w, ctl_h);
                        let tray_x = mode_x - tray_w - 6;
                        let tray_rect = Rect::new(tray_x, pad_y, tray_w, ctl_h);

                        let zone_l = brand_rect.right() + 12;
                        let zone_r = (tray_x - 12).max(zone_l);
                        let zone_w = (zone_r - zone_l).max(0);
                        let (mut dock_slots, total_w) =
                            build_dock_slots(windows, icon_only, zone_w, pad_y, ctl_h, false);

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
                            dock_slots,
                            mode_btn,
                            tray_rect,
                            clock_rect,
                            clock_str,
                        }
                    }
                    DockWidthMode::ContentWidth => {
                        // Sleek 3-island segmented floating dock: [Artan]  [Content-Width Dock]  [Tray|Mode|Clock]
                        let edge_x = if self.floating { PANEL_FLOAT_MARGIN_X } else { 8 };
                        let brand_island = Rect::new(edge_x, bar_y, 86 + 14, bar_h);
                        let brand_rect = Rect::new(edge_x + 7, pad_y, 86, ctl_h);

                        let status_inner_w = tray_w + 6 + mode_w + 6 + clock_w;
                        let status_island_w = status_inner_w + 14;
                        let status_island_x =
                            (screen_w - edge_x - status_island_w).max(brand_island.right() + 60);
                        let status_island = Rect::new(status_island_x, bar_y, status_island_w, bar_h);

                        let tray_rect = Rect::new(status_island_x + 7, pad_y, tray_w, ctl_h);
                        let mode_btn = Rect::new(tray_rect.right() + 6, pad_y, mode_w, ctl_h);
                        let clock_rect = Rect::new(mode_btn.right() + 6, pad_y, clock_w, ctl_h);

                        let mid_l = brand_island.right() + 10;
                        let mid_r = (status_island.x - 10).max(mid_l);
                        let mid_w = (mid_r - mid_l).max(0);
                        let (mut dock_slots, total_w) = build_dock_slots(
                            windows,
                            icon_only,
                            (mid_w - 18).max(0),
                            pad_y,
                            ctl_h,
                            false,
                        );
                        let dock_w = (total_w + 18).min(mid_w).max(48.min(mid_w));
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
                            dock_slots,
                            mode_btn,
                            tray_rect,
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
        if layout.clock_rect.contains(mx, my) {
            return PanelHit::Clock;
        }
        if layout.tray_rect.contains(mx, my) {
            return PanelHit::QuickTray;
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
        start_menu_open: bool,
        calendar_open: bool,
        quick_open: bool,
        hovered_pill: Option<WindowId>,
        hovered_hit: PanelHit,
    ) {
        let sw = comp.width();
        let sh = comp.height();
        let layout = self.compute_layout(sw, sh, windows);

        // 1. Frosted glass panel bar(s) / segmented islands
        for &(surf, rounded) in &layout.surfaces {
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

        // 2. Minimalist `Artan` brand launcher pill with hover/open cyan glow
        let br = layout.brand_rect;
        let brand_hov = hovered_hit == PanelHit::BrandButton;
        if start_menu_open {
            comp.fill_rounded_rect_alpha(br.x, br.y, br.w, br.h, 8, theme.accent, 52);
            comp.stroke_rounded_rect_alpha(br.x, br.y, br.w, br.h, 8, theme.accent, 235);
        } else if brand_hov {
            comp.fill_rounded_rect_alpha(br.x, br.y, br.w, br.h, 8, theme.accent, 38);
            comp.stroke_rounded_rect_alpha(br.x, br.y, br.w, br.h, 8, theme.border_active, 205);
        }
        let brand_txt_x = if let Some(icon) = brand_icon {
            let iy = br.y + (br.h - icon.height as i32) / 2;
            comp.blit_image(icon, br.x + 6, iy, 255);
            br.x + 30
        } else {
            br.x + 10
        };
        comp.draw_text_clipped(
            brand_txt_x,
            br.y + (br.h - 16) / 2,
            "Artan",
            theme.text_primary,
            br.right() - brand_txt_x - 4,
        );

        // 3. In `TopAndBottom` mode, show subtle active app pill on Top Bar left of centered clock
        if self.mode == PanelMode::TopAndBottom {
            if let Some(top) = layout.top_bar {
                let badge_x = br.right() + 10;
                let max_w = (layout.clock_rect.x - badge_x - 16).max(0);
                if max_w > 60 {
                    let active_txt = windows
                        .iter()
                        .find(|w| w.is_focused)
                        .map(|w| w.title.as_str())
                        .unwrap_or("Desktop");
                    let pill_w = (Compositor::measure_text_px(active_txt) + 20).min(max_w);
                    comp.fill_rounded_rect_alpha(
                        badge_x,
                        top.y + 6,
                        pill_w,
                        top.h - 12,
                        10,
                        theme.surface_alt,
                        if theme.is_light() { 180 } else { 150 },
                    );
                    comp.draw_text_clipped(
                        badge_x + 10,
                        top.y + (top.h - 16) / 2,
                        active_txt,
                        theme.text_primary,
                        pill_w - 16,
                    );
                }
            }
        }

        // 4. Unified Pinned + Running Dockbar slots (pinned apps highlight in-place without duplication!)
        for slot in &layout.dock_slots {
            if slot.has_leading_sep {
                let sep_x = slot.rect.x - 6;
                comp.fill_rect_alpha(
                    sep_x,
                    slot.rect.y + 6,
                    1,
                    (slot.rect.h - 12).max(8),
                    theme.border_inactive,
                    150,
                );
            }

            let prect = slot.rect;
            if let Some(idx) = slot.win_idx {
                let Some(win) = windows.get(idx) else {
                    continue;
                };
                let is_hovered =
                    hovered_pill == Some(win.id) || hovered_hit == PanelHit::WindowPill(win.id);
                if win.is_focused || is_hovered {
                    comp.fill_rounded_rect_alpha(
                        prect.x,
                        prect.y,
                        prect.w,
                        prect.h,
                        9,
                        if is_hovered && !win.is_focused {
                            theme.accent
                        } else {
                            theme.surface_alt
                        },
                        if win.is_focused {
                            if is_hovered { 235 } else { 210 }
                        } else {
                            52
                        },
                    );
                    comp.stroke_rounded_rect_alpha(
                        prect.x,
                        prect.y,
                        prect.w,
                        prect.h,
                        9,
                        if win.is_focused || is_hovered {
                            theme.border_active
                        } else {
                            theme.border_inactive
                        },
                        if win.is_focused || is_hovered { 230 } else { 150 },
                    );
                } else if self.dock_mode == DockDisplayMode::IconAndTitle {
                    comp.fill_rounded_rect_alpha(
                        prect.x,
                        prect.y,
                        prect.w,
                        prect.h,
                        9,
                        theme.surface_recessed,
                        160,
                    );
                } else {
                    comp.fill_rounded_rect_alpha(
                        prect.x,
                        prect.y,
                        prect.w,
                        prect.h,
                        9,
                        theme.surface_recessed,
                        110,
                    );
                }

                // Glowing active pill / subtle dot neatly underneath running app slot
                let dot_col = if win.is_focused {
                    theme.accent
                } else if win.is_minimized {
                    theme.warn_amber
                } else {
                    theme.text_muted
                };
                let dot_w = if win.is_focused { 16 } else { 6 };
                let dot_y = if self.mode == PanelMode::TopAndBottom {
                    prect.bottom() + 2
                } else {
                    prect.bottom() - 3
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
                    let isz = (prect.h - 10).clamp(18, 22);
                    let ix = prect.x + (prect.w - isz) / 2;
                    let iy = prect.y + (prect.h - isz) / 2;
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
                    let isz = 16;
                    let ix = prect.x + 8;
                    let iy = prect.y + (prect.h - isz) / 2;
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
                        prect.x + 30,
                        prect.y + (prect.h - 16) / 2,
                        &win.title,
                        fg,
                        (prect.w - 36).max(0),
                    );
                }
            } else if let Some((kind, ic)) = slot.pinned {
                // Idle pinned icon (not currently running)
                if hovered_hit == PanelHit::QuickLaunch(kind) {
                    comp.fill_rounded_rect_alpha(prect.x, prect.y, prect.w, prect.h, 9, theme.accent, 48);
                    comp.stroke_rounded_rect_alpha(prect.x, prect.y, prect.w, prect.h, 9, theme.border_active, 215);
                }
                let isz = (prect.h - 10).clamp(18, 24);
                let ix = prect.x + (prect.w - isz) / 2;
                let iy = prect.y + (prect.h - isz) / 2;
                icons::draw_icon(comp, theme, ic, ix, iy, isz, 255);
            }
        }

        // 6. Centered/Right Clock Pill (glows cyan when hovered or CalendarPopup is open!)
        let cr = layout.clock_rect;
        let clock_hov = hovered_hit == PanelHit::Clock;
        if calendar_open {
            comp.fill_rounded_rect_alpha(cr.x, cr.y, cr.w, cr.h, 10, theme.accent, 48);
            comp.stroke_rounded_rect_alpha(cr.x, cr.y, cr.w, cr.h, 10, theme.accent, 235);
        } else if clock_hov {
            comp.fill_rounded_rect_alpha(cr.x, cr.y, cr.w, cr.h, 10, theme.accent, 34);
            comp.stroke_rounded_rect_alpha(cr.x, cr.y, cr.w, cr.h, 10, theme.border_active, 200);
        }
        let clock_fg = if calendar_open || clock_hov {
            theme.accent
        } else {
            theme.text_primary
        };
        let cw = Compositor::measure_text_px(&layout.clock_str);
        comp.draw_text_clipped(
            cr.x + (cr.w - cw) / 2,
            cr.y + (cr.h - 16) / 2,
            &layout.clock_str,
            clock_fg,
            cr.w - 8,
        );

        // 7. Sleek System Tray Status Pill (`Net | BT | Audio | Battery %100 | KBD`)
        let tr = layout.tray_rect;
        let tray_hov = hovered_hit == PanelHit::QuickTray;
        comp.fill_rounded_rect_alpha(
            tr.x,
            tr.y,
            tr.w,
            tr.h,
            12,
            if quick_open || tray_hov { theme.accent } else { theme.surface_alt },
            if quick_open {
                52
            } else if tray_hov {
                40
            } else if theme.is_light() {
                205
            } else {
                175
            },
        );
        comp.stroke_rounded_rect_alpha(
            tr.x,
            tr.y,
            tr.w,
            tr.h,
            12,
            if quick_open || tray_hov { theme.border_active } else { theme.border_inactive },
            if quick_open || tray_hov { 235 } else { 145 },
        );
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
            tr.x + 8,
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
            tr.x + 27,
            iy,
            15,
            if bts.powered { 245 } else { 150 },
        );
        icons::draw_icon(
            comp,
            theme,
            if audio::is_muted() { IconId::AudioMuted } else { IconId::Audio },
            tr.x + 46,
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
            tr.x + 65,
            iy,
            15,
            245,
        );
        let tray_txt = format!("%{}  {}", bs.percent, keyboard::layout().short_badge());
        comp.draw_text_clipped(
            tr.x + 85,
            tr.y + (tr.h - 16) / 2,
            &tray_txt,
            theme.text_primary,
            tr.w - 92,
        );

        // 8. Compact Panel Mode switcher pill
        let mr = layout.mode_btn;
        let mode_hov = hovered_hit == PanelHit::CyclePanelMode;
        comp.fill_rounded_rect_alpha(
            mr.x,
            mr.y,
            mr.w,
            mr.h,
            10,
            if mode_hov { theme.accent } else { theme.surface_alt },
            if mode_hov { 48 } else { 175 },
        );
        comp.stroke_rounded_rect_alpha(
            mr.x,
            mr.y,
            mr.w,
            mr.h,
            10,
            if mode_hov { theme.border_active } else { theme.border_inactive },
            if mode_hov { 235 } else { 130 },
        );
        let ml = self.mode.short_badge();
        let mlw = Compositor::measure_text_px(ml);
        comp.draw_text_clipped(
            mr.x + (mr.w - mlw) / 2,
            mr.y + (mr.h - 16) / 2,
            ml,
            theme.accent,
            mr.w - 6,
        );
    }
}

/// Builds unified pinned + running Dockbar slots anchored at relative `x = 0`, returning `(slots, total_width)`.
fn build_dock_slots(
    windows: &[PanelWindowEntry],
    icon_only: bool,
    avail_w: i32,
    y: i32,
    h: i32,
    is_dual_bottom: bool,
) -> (Vec<DockSlot>, i32) {
    let mut claimed = alloc::vec![false; windows.len()];
    let mut raw: Vec<(Option<(BuiltinAppKind, IconId)>, Option<usize>, bool)> = Vec::new();

    // 1. Pinned apps: bind the focused (or first) matching running window right onto its pinned slot!
    for &(pin_id, kind, ic) in &PINNED_APPS {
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

    // 2. Unpinned running windows (or additional instances of pinned apps) follow cleanly after a hairline divider.
    let mut added_unpinned = false;
    for (idx, _) in windows.iter().enumerate() {
        if !claimed[idx] {
            raw.push((None, Some(idx), !added_unpinned));
            added_unpinned = true;
        }
    }

    let gap = 6;
    let sep_extra = 8;
    let idle_w = if is_dual_bottom { 36 } else { 34 };
    let active_max_w = if icon_only {
        if is_dual_bottom { 38 } else { 36 }
    } else {
        152
    };
    let active_min_w = if icon_only { 32 } else { 68 };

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
