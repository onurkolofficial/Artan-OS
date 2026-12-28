//! # Artan UI Start Menu / Application Launcher (`kernel/src/ui/start_menu.rs`)
//!
//! Two-mode frosted-glass application launcher featuring:
//! - **Display Mode:** Floating **Panel Mode** anchored to the Artan button OR **Full Screen Mode**
//!   frosted veil covering the entire display with a centered content column,
//! - **View Mode:** Detailed **List View** (icon, title, subtitle, category badge) OR centered multi-column **Grid View**,
//! - **Sorting / Grouping (List View):** **A-Z Alphabet** with accent initial-letter headers & hairline dividers OR **Flat List**,
//! - **Icon Sizes:** **Small**, **Medium**, and **Large** scaling icons, list row heights, and grid tile/column geometry live,
//! - Live search input with full selection/clipboard support, IntelliMouse wheel & scrollbar scrolling,
//!   and bottom User Profile card with Switch User / Sign Out / Lock / Reboot / Power Off controls.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering};

use artan_ui::{TextInput, UiContext, WidgetEvent, WidgetId};

use crate::drivers::keyboard::{KEY_DOWN, KEY_UP};
use crate::drivers::timer;
use crate::framebuffer::RgbColor;
use crate::security;
use crate::serial_println;
use crate::ui::animation::{
    blend_rgb, blend_rgb_u8, lerp_u8, modulate_alpha, Easing, HoverTransition, ScalarTween,
};
use crate::ui::bridge::{to_mouse_input, to_ui_rect, to_ui_theme, KernelPainter};
use crate::ui::compositor::Compositor;
use crate::ui::constants::{matches_any, APPS, LAUNCHER};
use crate::ui::effects::{self, GlassStyle};
use crate::ui::icons::{self, AppIcon, IconId};
use crate::ui::lifecycle::{AppMouseEvent, DesktopAction};
use crate::ui::panel::{
    PanelMode, BOTTOM_BAR_H, DUAL_TOP_BAR_H, PANEL_FLOAT_MARGIN_X, PANEL_FLOAT_MARGIN_Y,
    TOP_ONLY_BAR_H,
};
use crate::ui::theme::{ArtanTheme, Rect};

const ID_START_SEARCH: WidgetId = 901;

const SEARCH_BAR_H: i32 = 38;
const TOOLBAR_H: i32 = 28;
const FOOTER_H: i32 = 52;
const SCROLLBAR_W: i32 = 5;
const SCROLLBAR_GUTTER: i32 = 12;

static ACTIVE_LAUNCHER_DISPLAY: AtomicU8 = AtomicU8::new(0);
static ACTIVE_LAUNCHER_VIEW: AtomicU8 = AtomicU8::new(0);

/// Returns the active committed Start Launcher display mode (`Panel` or `FullScreen`).
pub fn current_display_mode() -> LauncherDisplayMode {
    if ACTIVE_LAUNCHER_DISPLAY.load(Ordering::Relaxed) == 1 {
        LauncherDisplayMode::FullScreen
    } else {
        LauncherDisplayMode::Panel
    }
}

/// Returns the active committed Start Launcher view layout (`List` or `Grid`).
pub fn current_view_mode() -> LauncherViewMode {
    if ACTIVE_LAUNCHER_VIEW.load(Ordering::Relaxed) == 1 {
        LauncherViewMode::Grid
    } else {
        LauncherViewMode::List
    }
}

fn sync_launcher_atomics(cfg: LauncherConfig) {
    ACTIVE_LAUNCHER_DISPLAY.store(
        if cfg.display == LauncherDisplayMode::FullScreen {
            1
        } else {
            0
        },
        Ordering::Relaxed,
    );
    ACTIVE_LAUNCHER_VIEW.store(
        if cfg.view == LauncherViewMode::Grid {
            1
        } else {
            0
        },
        Ordering::Relaxed,
    );
}

/// Start Menu presentation surface (`Panel` card vs `FullScreen` frosted veil).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherDisplayMode {
    Panel,
    FullScreen,
}

impl LauncherDisplayMode {
    pub fn from_name(raw: &str) -> Option<Self> {
        if matches_any(raw, LAUNCHER.MODE.PANEL_ALIASES) {
            Some(Self::Panel)
        } else if matches_any(raw, LAUNCHER.MODE.FULLSCREEN_ALIASES) {
            Some(Self::FullScreen)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::Panel => LAUNCHER.MODE.PANEL,
            Self::FullScreen => LAUNCHER.MODE.FULLSCREEN,
        }
    }

    pub const fn toggle(&self) -> Self {
        match self {
            Self::Panel => Self::FullScreen,
            Self::FullScreen => Self::Panel,
        }
    }
}

/// Start Menu item layout (`List` detailed rows vs `Grid` multi-column icon tiles).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherViewMode {
    List,
    Grid,
}

impl LauncherViewMode {
    pub fn from_name(raw: &str) -> Option<Self> {
        if matches_any(raw, LAUNCHER.VIEW.LIST_ALIASES) {
            Some(Self::List)
        } else if matches_any(raw, LAUNCHER.VIEW.GRID_ALIASES) {
            Some(Self::Grid)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::List => LAUNCHER.VIEW.LIST,
            Self::Grid => LAUNCHER.VIEW.GRID,
        }
    }

    pub const fn toggle(&self) -> Self {
        match self {
            Self::List => Self::Grid,
            Self::Grid => Self::List,
        }
    }
}

/// Start Menu list organization (`Alphabet` A-Z letter headers vs `Flat` straight sorted list).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherSortMode {
    Alphabet,
    Flat,
}

impl LauncherSortMode {
    pub fn from_name(raw: &str) -> Option<Self> {
        if matches_any(raw, LAUNCHER.SORT.ALPHABET_ALIASES) {
            Some(Self::Alphabet)
        } else if matches_any(raw, LAUNCHER.SORT.FLAT_ALIASES) {
            Some(Self::Flat)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::Alphabet => LAUNCHER.SORT.ALPHABET,
            Self::Flat => LAUNCHER.SORT.FLAT,
        }
    }

    pub const fn toggle(&self) -> Self {
        match self {
            Self::Alphabet => Self::Flat,
            Self::Flat => Self::Alphabet,
        }
    }
}

/// Start Menu icon & density scale (`Small`, `Medium`, `Large`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherIconSize {
    Small,
    Medium,
    Large,
}

impl LauncherIconSize {
    pub fn from_name(raw: &str) -> Option<Self> {
        if matches_any(raw, LAUNCHER.ICON_SIZE.SMALL_ALIASES) {
            Some(Self::Small)
        } else if matches_any(raw, LAUNCHER.ICON_SIZE.MEDIUM_ALIASES) {
            Some(Self::Medium)
        } else if matches_any(raw, LAUNCHER.ICON_SIZE.LARGE_ALIASES) {
            Some(Self::Large)
        } else {
            None
        }
    }

    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::Small => LAUNCHER.ICON_SIZE.SMALL,
            Self::Medium => LAUNCHER.ICON_SIZE.MEDIUM,
            Self::Large => LAUNCHER.ICON_SIZE.LARGE,
        }
    }

    pub const fn cycle_next(&self) -> Self {
        match self {
            Self::Small => Self::Medium,
            Self::Medium => Self::Large,
            Self::Large => Self::Small,
        }
    }

    /// `(icon_px, row_h, row_gap)` for List View.
    const fn list_metrics(self) -> (i32, i32, i32) {
        match self {
            Self::Small => (22, 42, 4),
            Self::Medium => (30, 52, 5),
            Self::Large => (38, 62, 6),
        }
    }

    /// `(icon_px, tile_w, tile_h, gap_x, gap_y)` for Grid View.
    const fn grid_metrics(self) -> (i32, i32, i32, i32, i32) {
        match self {
            Self::Small => (30, 112, 84, 12, 10),
            Self::Medium => (44, 138, 104, 14, 12),
            Self::Large => (56, 156, 122, 16, 14),
        }
    }
}

/// Persistent per-user Start Menu configuration bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LauncherConfig {
    pub display: LauncherDisplayMode,
    pub view: LauncherViewMode,
    pub sort: LauncherSortMode,
    pub icon_size: LauncherIconSize,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            display: LauncherDisplayMode::Panel,
            view: LauncherViewMode::List,
            sort: LauncherSortMode::Alphabet,
            icon_size: LauncherIconSize::Medium,
        }
    }
}

struct StartEntry {
    icon: AppIcon,
    title: String,
    subtitle: String,
    category: String,
    action: DesktopAction,
}

pub enum StartMenuClick {
    ClickedOutside,
    ConsumedInside,
    Action {
        action: DesktopAction,
        close_menu: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartHover {
    Search,
    BtnMode,
    BtnSort,
    BtnSize,
    BtnView,
    Scrollbar,
    Item(usize),
    Power,
    PowerMenuItem(usize),
}

impl StartHover {
    const fn is_footer_tooltip(self) -> bool {
        matches!(self, Self::Power)
    }
}

#[derive(Clone, Copy)]
struct LauncherGeometry {
    outer: Rect,
    search: Rect,
    btn_mode: Rect,
    btn_sort: Option<Rect>,
    btn_size: Rect,
    btn_view: Rect,
    viewport: Rect,
    content_w: i32,
    footer: Rect,
    btn_power: Rect,
}

enum LayoutNode {
    LetterHeader { letter: char, rect: Rect },
    AppRow { entry_idx: usize, rect: Rect },
    AppTile { entry_idx: usize, rect: Rect },
}

pub struct StartMenu {
    open: bool,
    config: LauncherConfig,
    reveal: ScalarTween,
    /// `0` = Panel Mode, `256` = Full-Screen Mode (smoothly morphs container, padding & veil).
    mode_tween: ScalarTween,
    search: TextInput,
    search_ui: UiContext,
    hover: HoverTransition<StartHover>,
    tooltip_tween: ScalarTween,
    last_tooltip_hover: Option<StartHover>,
    scroll_y: i32,
    scrollbar_dragging: bool,
    scrollbar_drag_offset: i32,
    power_menu_open: bool,
}

impl StartMenu {
    pub fn new(initial: LauncherConfig) -> Self {
        sync_launcher_atomics(initial);
        let mut search_ui = UiContext::new();
        search_ui.set_focus(Some(ID_START_SEARCH));
        let mut search = TextInput::new(&crate::i18n::tr(
            "startmenu.search_placeholder",
            "Search applications, settings, or commands...",
        ))
        .with_max_len(48);
        search.show_clear_btn = true;
        search.leading_icon = Some("search");
        let init_mode = if initial.display == LauncherDisplayMode::FullScreen {
            256
        } else {
            0
        };
        Self {
            open: false,
            config: initial,
            reveal: ScalarTween::settled(0),
            mode_tween: ScalarTween::settled(init_mode),
            search,
            search_ui,
            hover: HoverTransition::new(8, 11),
            tooltip_tween: ScalarTween::settled(0),
            last_tooltip_hover: None,
            scroll_y: 0,
            scrollbar_dragging: false,
            scrollbar_drag_offset: 0,
            power_menu_open: false,
        }
    }

    #[inline]
    pub const fn config(&self) -> LauncherConfig {
        self.config
    }

    /// Applies an updated [`LauncherConfig`] (e.g. loaded per user or via shell command).
    /// Smoothly morphs Panel <-> Full-Screen whenever the display mode toggles while open.
    pub fn set_config(&mut self, cfg: LauncherConfig) {
        let now = timer::ticks();
        let display_changed = self.config.display != cfg.display;
        let layout_changed = self.config != cfg;
        self.config = cfg;
        sync_launcher_atomics(cfg);
        if layout_changed {
            self.scroll_y = 0;
            self.scrollbar_dragging = false;
            let _ = self.hover.clear(now);
            self.tooltip_tween.retarget(0, now, 7, Easing::CubicOut);
        }
        if display_changed {
            let target = if cfg.display == LauncherDisplayMode::FullScreen {
                256
            } else {
                0
            };
            if self.open {
                self.mode_tween
                    .retarget(target, now, 20, Easing::QuartOut);
            } else {
                self.mode_tween = ScalarTween::settled(target);
            }
        }
    }

    #[inline]
    pub const fn is_fullscreen(&self) -> bool {
        matches!(self.config.display, LauncherDisplayMode::FullScreen)
    }

    #[inline]
    pub fn is_pointer_dragging(&self) -> bool {
        self.open && (self.search_ui.is_pressed(ID_START_SEARCH) || self.scrollbar_dragging)
    }

    pub fn clear_hover(&mut self, now_tick: u64) -> bool {
        let mut dirty = self.hover.clear(now_tick);
        if self.last_tooltip_hover.is_some() && self.tooltip_tween.value(now_tick) > 0 {
            self.tooltip_tween.retarget(0, now_tick, 7, Easing::CubicOut);
            dirty = true;
        }
        if self.search_ui.hovered.take().is_some() {
            dirty = true;
        }
        dirty
    }

    #[inline]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    #[inline]
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.reveal.is_active(now_tick)
            || self.mode_tween.is_active(now_tick)
            || self.hover.is_active(now_tick)
            || self.tooltip_tween.is_active(now_tick)
            || self.search_ui.is_animating(now_tick)
    }

    pub fn open(&mut self, now_tick: u64) {
        if self.open {
            return;
        }
        let target_mode = if self.config.display == LauncherDisplayMode::FullScreen {
            256
        } else {
            0
        };
        if self.reveal.value(now_tick) <= 4 {
            self.mode_tween = ScalarTween::settled(target_mode);
        }
        self.open = true;
        self.search.clear();
        self.search.placeholder = crate::i18n::tr(
            "startmenu.search_placeholder",
            "Search applications, settings, or commands...",
        );
        self.search_ui.clear_transient();
        self.search_ui.set_focus(Some(ID_START_SEARCH));
        self.hover.snap_clear();
        self.tooltip_tween = ScalarTween::settled(0);
        self.last_tooltip_hover = None;
        self.scroll_y = 0;
        self.scrollbar_dragging = false;
        self.power_menu_open = false;
        self.reveal.retarget(255, now_tick, 14, Easing::CubicOut);
        serial_println!(
            "[START] Menu open=true (mode={}, view={}, sort={}, size={})",
            self.config.display.as_cfg_str(),
            self.config.view.as_cfg_str(),
            self.config.sort.as_cfg_str(),
            self.config.icon_size.as_cfg_str()
        );
    }

    pub fn toggle(&mut self, now_tick: u64) {
        if self.open {
            self.close(now_tick);
        } else {
            self.open(now_tick);
        }
    }

    pub fn close(&mut self, now_tick: u64) {
        if self.open {
            self.open = false;
            self.search.clear();
            self.search_ui.clear_transient();
            let _ = self.hover.clear(now_tick);
            self.tooltip_tween.retarget(0, now_tick, 6, Easing::CubicOut);
            self.scroll_y = 0;
            self.scrollbar_dragging = false;
            self.power_menu_open = false;
            self.reveal.retarget(0, now_tick, 10, Easing::CubicIn);
            serial_println!("[START] Menu closed.");
        }
    }

    /// Case-insensitive Turkish/English alphabetical sort weight for a single Unicode scalar.
    fn sort_weight(ch: char) -> u32 {
        match ch {
            '0'..='9' => 10 + (ch as u32 - '0' as u32),
            'a' | 'A' => 100,
            'b' | 'B' => 110,
            'c' | 'C' => 120,
            'ç' | 'Ç' => 125,
            'd' | 'D' => 130,
            'e' | 'E' => 140,
            'f' | 'F' => 150,
            'g' | 'G' => 160,
            'ğ' | 'Ğ' => 165,
            'h' | 'H' => 170,
            'ı' | 'I' => 180,
            'i' | 'İ' => 185,
            'j' | 'J' => 190,
            'k' | 'K' => 200,
            'l' | 'L' => 210,
            'm' | 'M' => 220,
            'n' | 'N' => 230,
            'o' | 'O' => 240,
            'ö' | 'Ö' => 245,
            'p' | 'P' => 250,
            'q' | 'Q' => 260,
            'r' | 'R' => 270,
            's' | 'S' => 280,
            'ş' | 'Ş' => 285,
            't' | 'T' => 290,
            'u' | 'U' => 300,
            'ü' | 'Ü' => 305,
            'v' | 'V' => 310,
            'w' | 'W' => 320,
            'x' | 'X' => 330,
            'y' | 'Y' => 340,
            'z' | 'Z' => 350,
            other => 1000 + (other as u32),
        }
    }

    fn cmp_titles(a: &str, b: &str) -> core::cmp::Ordering {
        let mut ia = a.trim().chars();
        let mut ib = b.trim().chars();
        loop {
            match (ia.next(), ib.next()) {
                (Some(ca), Some(cb)) => {
                    let ord = Self::sort_weight(ca).cmp(&Self::sort_weight(cb));
                    if ord != core::cmp::Ordering::Equal {
                        return ord;
                    }
                }
                (None, Some(_)) => return core::cmp::Ordering::Less,
                (Some(_), None) => return core::cmp::Ordering::Greater,
                (None, None) => return core::cmp::Ordering::Equal,
            }
        }
    }

    fn fold_for_search(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for ch in s.chars() {
            let folded = match ch {
                'A'..='Z' => (ch as u8 + 32) as char,
                'Ç' => 'ç',
                'Ğ' => 'ğ',
                'İ' => 'i',
                'ı' => 'i',
                'Ö' => 'ö',
                'Ş' => 'ş',
                'Ü' => 'ü',
                other => other,
            };
            out.push(folded);
        }
        out
    }

    fn group_letter(title: &str) -> char {
        let first = match title.trim().chars().next() {
            Some(c) => c,
            None => return '#',
        };
        match first {
            'a'..='z' => {
                if first == 'i' && crate::i18n::active_code().eq_ignore_ascii_case("tr-TR") {
                    'İ'
                } else {
                    (first as u8 - 32) as char
                }
            }
            'A'..='Z' | 'Ç' | 'Ğ' | 'İ' | 'Ö' | 'Ş' | 'Ü' => first,
            'ç' => 'Ç',
            'ğ' => 'Ğ',
            'ı' => 'I',
            'ö' => 'Ö',
            'ş' => 'Ş',
            'ü' => 'Ü',
            _ => '#',
        }
    }

    fn all_entries() -> Vec<StartEntry> {
        let mut list = Vec::new();
        let installed = crate::task::artapp::installed_apps();

        for pkg in &installed {
            if pkg.manifest.category.eq_ignore_ascii_case(APPS.CATEGORY.DIAGNOSTIC)
                || pkg.manifest.category.eq_ignore_ascii_case(APPS.CATEGORY.CLI)
                || pkg.manifest.category.eq_ignore_ascii_case("Shell")
                || pkg.manifest.id == APPS.ID.INSTALLER
                || pkg.manifest.id == crate::ui::shell_svc::DESKTOP_SHELL_ID
                || pkg.manifest.id == crate::ui::shell_svc::PANEL_SHELL_ID
            {
                continue;
            }
            let cat_disp = match pkg.manifest.category.as_str() {
                c if c == APPS.CATEGORY.SYSTEM => crate::i18n::tr("startmenu.cat.system", "System"),
                c if c == APPS.CATEGORY.UTILITIES => crate::i18n::tr("startmenu.cat.utilities", "Utilities"),
                c if c == APPS.CATEGORY.APPS => crate::i18n::tr("startmenu.cat.apps", "Apps"),
                c if c == APPS.CATEGORY.DEVELOPER => crate::i18n::tr("startmenu.cat.developer", "Developer"),
                c if c == APPS.CATEGORY.HARDWARE => crate::i18n::tr("startmenu.cat.hardware", "Hardware"),
                c if c == APPS.CATEGORY.SETTINGS => crate::i18n::tr("startmenu.cat.settings", "Settings"),
                other => String::from(other),
            };
            list.push(StartEntry {
                icon: pkg.app_icon(),
                title: pkg.localized_name(),
                subtitle: pkg.localized_description(),
                category: cat_disp,
                action: DesktopAction::LaunchArtApp {
                    path: pkg.path.clone(),
                    args: String::new(),
                },
            });
        }

        list.sort_by(|a, b| Self::cmp_titles(&a.title, &b.title));
        list
    }

    fn filtered_entries(&self) -> Vec<StartEntry> {
        let all = Self::all_entries();
        let raw_q = self.search.text.trim();
        let q = Self::fold_for_search(raw_q);
        if q.is_empty() {
            return all;
        }

        let mut results = Vec::new();

        // 1. Phase 17D Spotlight: Live Inline Math Evaluator (e.g. `256 * 4`, `(120+80)/5`, `= 42+8`).
        if let Some((expr_clean, ans)) = Self::eval_spotlight_math(raw_q) {
            results.push(StartEntry {
                icon: AppIcon::Pack(IconId::Calculator),
                title: alloc::format!("= {}", ans),
                subtitle: crate::i18n::tr_fmt(
                    "spotlight.math.copy",
                    "{expr}  (Click or Enter to copy)",
                    &[("expr", &expr_clean)],
                ),
                category: crate::i18n::tr("spotlight.cat.calc", "Calculate"),
                action: DesktopAction::CopyToClipboard(ans),
            });
        }

        // 2. Installed `.artapp` applications matching title, description, or category.
        for e in all {
            if Self::fold_for_search(&e.title).contains(&q)
                || Self::fold_for_search(&e.subtitle).contains(&q)
                || Self::fold_for_search(&e.category).contains(&q)
            {
                results.push(e);
            }
        }

        // 3. Spotlight Quick System Actions & Settings shortcuts (when query >= 2 chars).
        if q.chars().count() >= 2 {
            let sys_cat = crate::i18n::tr("spotlight.cat.action", "Action");
            let quick_actions: [(&str, &str, IconId, &str, DesktopAction); 6] = [
                (
                    "capture record video screen ekran kayit goruntu prtsc",
                    "desktop.ctx.capture_app",
                    IconId::CaptureApp,
                    "Screen Capture & Record",
                    DesktopAction::LaunchArtApp {
                        path: String::from("/System/Apps/capture.artapp"),
                        args: String::new(),
                    },
                ),
                (
                    "screenshot capture ekran goruntu png",
                    "spotlight.act.screenshot",
                    IconId::FileImage,
                    "Take Full Screenshot (PNG)",
                    DesktopAction::TakeScreenshot { region: false },
                ),
                (
                    "region area bolge sec ekran goruntu screenshot",
                    "spotlight.act.screenshot_region",
                    IconId::FileImage,
                    "Capture Screen Region (PNG)",
                    DesktopAction::TakeScreenshot { region: true },
                ),
                (
                    "notification bildirim dnd bell",
                    "spotlight.act.notifications",
                    IconId::Bell,
                    "Open Notification Center",
                    DesktopAction::ToggleNotifications,
                ),
                (
                    "lock kilit oturum",
                    "desktop.ctx.lock",
                    IconId::Lock,
                    "Lock Session",
                    DesktopAction::LockSession,
                ),
                (
                    "dark light theme tema koyu aydinlik",
                    "desktop.ctx.toggle_theme",
                    IconId::Palette,
                    "Toggle Dark / Light Theme",
                    DesktopAction::SetThemeMode(crate::ui::theme::current_theme_mode().toggle()),
                ),
            ];
            for (kw, tkey, icon, fallback, act) in &quick_actions {
                let title = crate::i18n::tr(tkey, fallback);
                if kw.contains(&q) || Self::fold_for_search(&title).contains(&q) {
                    results.push(StartEntry {
                        icon: AppIcon::Pack(*icon),
                        title,
                        subtitle: crate::i18n::tr("spotlight.act.hint", "Artan OS System Action"),
                        category: sys_cat.clone(),
                        action: act.clone(),
                    });
                }
            }

            // 4. Spotlight Live VFS User File & Shortcut Search (up to 6 results, zero lag).
            let user_home = crate::security::active_user().home_dir;
            let search_dirs = [
                alloc::format!("{}/Desktop", user_home),
                alloc::format!("{}/Documents", user_home),
                alloc::format!("{}/Music", user_home),
                alloc::format!("{}/Pictures", user_home),
                alloc::format!("{}/Videos", user_home),
                alloc::format!("{}/Downloads", user_home),
            ];
            let file_cat = crate::i18n::tr("spotlight.cat.files", "Files");
            let mut file_hits = 0usize;
            for dir in &search_dirs {
                if file_hits >= 6 {
                    break;
                }
                if let Ok(entries) = crate::fs::list_dir(dir) {
                    for ent in entries {
                        if file_hits >= 6 {
                            break;
                        }
                        if Self::fold_for_search(&ent.name).contains(&q) {
                            let full_path = alloc::format!("{}/{}", dir, ent.name);
                            let low = ent.name.to_ascii_lowercase();
                            let icon = if ent.kind == crate::fs::VfsNodeKind::Directory {
                                IconId::Folder
                            } else if low.ends_with(".png")
                                || low.ends_with(".jpg")
                                || low.ends_with(".jpeg")
                                || low.ends_with(".gif")
                                || low.ends_with(".webp")
                                || low.ends_with(".bmp")
                            {
                                IconId::FileImage
                            } else if crate::video::is_video_extension(&low) {
                                IconId::FileVideo
                            } else if crate::audio::is_audio_extension(&low) {
                                IconId::Audio
                            } else if low.ends_with(".artapp") || low.ends_with(".artcut") {
                                IconId::Package
                            } else {
                                IconId::FileText
                            };
                            results.push(StartEntry {
                                icon: AppIcon::Pack(icon),
                                title: ent.name,
                                subtitle: full_path.clone(),
                                category: file_cat.clone(),
                                action: DesktopAction::OpenVfsPath(full_path),
                            });
                            file_hits += 1;
                        }
                    }
                }
            }
        }

        results
    }

    /// Pure-integer Spotlight expression evaluator (scaled by 100 for 2-decimal precision, zero FP).
    /// Supports `+`, `-`, `*`, `/`, `%`, parentheses, and unary minus. Requires at least one operator.
    fn eval_spotlight_math(raw: &str) -> Option<(String, String)> {
        let s = raw.trim().strip_prefix('=').unwrap_or(raw.trim()).trim();
        if s.is_empty() || s.len() > 64 {
            return None;
        }
        let mut has_digit = false;
        let mut has_op = false;
        for b in s.bytes() {
            match b {
                b'0'..=b'9' => has_digit = true,
                b'+' | b'-' | b'*' | b'/' | b'%' => has_op = true,
                b'(' | b')' | b' ' | b'.' => {}
                _ => return None,
            }
        }
        if !has_digit || !has_op {
            return None;
        }

        struct Parser<'a> {
            bytes: &'a [u8],
            pos: usize,
        }
        impl<'a> Parser<'a> {
            fn skip_ws(&mut self) {
                while self.pos < self.bytes.len() && self.bytes[self.pos] == b' ' {
                    self.pos += 1;
                }
            }
            fn peek(&mut self) -> Option<u8> {
                self.skip_ws();
                self.bytes.get(self.pos).copied()
            }
            fn parse_expr(&mut self) -> Option<i64> {
                let mut v = self.parse_term()?;
                loop {
                    match self.peek() {
                        Some(b'+') => {
                            self.pos += 1;
                            v = v.checked_add(self.parse_term()?)?;
                        }
                        Some(b'-') => {
                            self.pos += 1;
                            v = v.checked_sub(self.parse_term()?)?;
                        }
                        _ => break,
                    }
                }
                Some(v)
            }
            fn parse_term(&mut self) -> Option<i64> {
                let mut v = self.parse_factor()?;
                loop {
                    match self.peek() {
                        Some(b'*') => {
                            self.pos += 1;
                            let r = self.parse_factor()?;
                            v = v.checked_mul(r)? / 100;
                        }
                        Some(b'/') => {
                            self.pos += 1;
                            let r = self.parse_factor()?;
                            if r == 0 {
                                return None;
                            }
                            v = v.checked_mul(100)? / r;
                        }
                        Some(b'%') => {
                            self.pos += 1;
                            let r = self.parse_factor()?;
                            if r == 0 {
                                return None;
                            }
                            v %= r;
                        }
                        _ => break,
                    }
                }
                Some(v)
            }
            fn parse_factor(&mut self) -> Option<i64> {
                match self.peek()? {
                    b'-' => {
                        self.pos += 1;
                        self.parse_factor()?.checked_neg()
                    }
                    b'+' => {
                        self.pos += 1;
                        self.parse_factor()
                    }
                    b'(' => {
                        self.pos += 1;
                        let inner = self.parse_expr()?;
                        if self.peek() != Some(b')') {
                            return None;
                        }
                        self.pos += 1;
                        Some(inner)
                    }
                    b'0'..=b'9' => {
                        let mut int_part: i64 = 0;
                        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                            int_part = int_part
                                .checked_mul(10)?
                                .checked_add((self.bytes[self.pos] - b'0') as i64)?;
                            self.pos += 1;
                        }
                        let mut frac: i64 = 0;
                        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
                            self.pos += 1;
                            let mut scale = 10i64;
                            while self.pos < self.bytes.len()
                                && self.bytes[self.pos].is_ascii_digit()
                            {
                                if scale > 0 {
                                    frac += ((self.bytes[self.pos] - b'0') as i64) * scale;
                                    scale /= 10;
                                }
                                self.pos += 1;
                            }
                        }
                        int_part.checked_mul(100)?.checked_add(frac)
                    }
                    _ => None,
                }
            }
        }

        let mut p = Parser {
            bytes: s.as_bytes(),
            pos: 0,
        };
        let scaled = p.parse_expr()?;
        p.skip_ws();
        if p.pos != p.bytes.len() {
            return None;
        }
        let neg = scaled < 0;
        let abs = scaled.unsigned_abs();
        let whole = abs / 100;
        let rem = abs % 100;
        let formatted = if rem == 0 {
            if neg {
                alloc::format!("-{}", whole)
            } else {
                alloc::format!("{}", whole)
            }
        } else if rem % 10 == 0 {
            if neg {
                alloc::format!("-{}.{}", whole, rem / 10)
            } else {
                alloc::format!("{}.{}", whole, rem / 10)
            }
        } else if neg {
            alloc::format!("-{}.{:02}", whole, rem)
        } else {
            alloc::format!("{}.{:02}", whole, rem)
        };
        Some((String::from(s), formatted))
    }

    fn mode_btn_label(&self) -> (&'static str, String) {
        match self.config.display {
            LauncherDisplayMode::Panel => (
                "fullscreen",
                crate::i18n::tr("startmenu.mode.fullscreen", "Full Screen"),
            ),
            LauncherDisplayMode::FullScreen => (
                "minimize_screen",
                crate::i18n::tr("startmenu.mode.panel", "Panel Mode"),
            ),
        }
    }

    fn sort_btn_label(&self) -> (&'static str, String) {
        match self.config.sort {
            LauncherSortMode::Alphabet => (
                "sort_alpha",
                crate::i18n::tr("startmenu.sort.alphabet", "A-Z Alphabet"),
            ),
            LauncherSortMode::Flat => (
                "sort_flat",
                crate::i18n::tr("startmenu.sort.flat", "Flat List"),
            ),
        }
    }

    fn size_btn_label(&self) -> (&'static str, String) {
        match self.config.icon_size {
            LauncherIconSize::Small => (
                "icon_size",
                crate::i18n::tr("startmenu.size.small", "Small"),
            ),
            LauncherIconSize::Medium => (
                "icon_size",
                crate::i18n::tr("startmenu.size.medium", "Medium"),
            ),
            LauncherIconSize::Large => (
                "icon_size",
                crate::i18n::tr("startmenu.size.large", "Large"),
            ),
        }
    }

    fn view_btn_label(&self) -> (&'static str, String) {
        match self.config.view {
            LauncherViewMode::List => (
                "list",
                crate::i18n::tr("startmenu.view.list", "List"),
            ),
            LauncherViewMode::Grid => (
                "grid",
                crate::i18n::tr("startmenu.view.grid", "Grid"),
            ),
        }
    }

    fn pill_btn_width(label: &str) -> i32 {
        // 8px left pad + 14px icon + 6px gap + text width + 10px right pad
        38 + Compositor::measure_text_px(label)
    }

    fn panel_bounds(
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
    ) -> Rect {
        let x = if floating { PANEL_FLOAT_MARGIN_X } else { 8 };
        let fy = if floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        let w = ((screen_w * 56) / 100).clamp(480, 660).min(screen_w - x * 2);
        let (y, h) = match panel_mode {
            PanelMode::TopOnly => {
                let top = TOP_ONLY_BAR_H + fy + 8;
                let avail = (screen_h - top - 16).max(320);
                (top, 552.min(avail))
            }
            PanelMode::TopAndBottom => {
                let top = DUAL_TOP_BAR_H + fy + 8;
                let bottom_lim = screen_h - BOTTOM_BAR_H - fy - 10;
                let avail = (bottom_lim - top).max(320);
                (top, 560.min(avail))
            }
            PanelMode::BottomOnly => {
                let bottom_lim = screen_h - BOTTOM_BAR_H - fy - 8;
                let avail = (bottom_lim - 16).max(320);
                let h = 552.min(avail);
                ((bottom_lim - h).max(8), h)
            }
        };
        Rect::new(x, y, w, h)
    }

    pub fn bounds(
        &self,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
    ) -> Rect {
        if self.config.display == LauncherDisplayMode::FullScreen {
            return Rect::new(0, 0, screen_w, screen_h);
        }
        Self::panel_bounds(panel_mode, floating, screen_w, screen_h)
    }

    fn compute_geometry(
        &self,
        outer: Rect,
        screen_w: i32,
    ) -> LauncherGeometry {
        let morph = if self.config.display == LauncherDisplayMode::FullScreen {
            256
        } else {
            0
        };
        self.compute_geometry_morphed(outer, screen_w, morph, 0)
    }

    fn compute_geometry_morphed(
        &self,
        outer: Rect,
        screen_w: i32,
        morph_256: i32,
        inner_dy: i32,
    ) -> LauncherGeometry {
        let m = morph_256.clamp(0, 256);
        let fs_side = (screen_w / 10).clamp(24, 140);
        let side_pad = 16 + (((fs_side - 16) * m + 128) >> 8);
        let vert_pad = 14 + (((22 - 14) * m + 128) >> 8);
        let inner = Rect::new(
            outer.x + side_pad,
            outer.y + vert_pad + inner_dy,
            (outer.w - side_pad * 2).max(320),
            (outer.h - vert_pad * 2).max(260),
        );

        let search = Rect::new(inner.x, inner.y, inner.w, SEARCH_BAR_H);
        let toolbar_y = search.bottom() + 10;

        let (_, mode_lbl) = self.mode_btn_label();
        let (_, view_lbl) = self.view_btn_label();
        let (_, size_lbl) = self.size_btn_label();

        let btn_mode_w = Self::pill_btn_width(&mode_lbl);
        let btn_mode = Rect::new(inner.x, toolbar_y, btn_mode_w, TOOLBAR_H);

        let btn_view_w = Self::pill_btn_width(&view_lbl);
        let btn_view = Rect::new(inner.right() - btn_view_w, toolbar_y, btn_view_w, TOOLBAR_H);

        let btn_size_w = Self::pill_btn_width(&size_lbl);
        let btn_size = Rect::new(btn_view.x - 6 - btn_size_w, toolbar_y, btn_size_w, TOOLBAR_H);

        let btn_sort = if self.config.view == LauncherViewMode::List {
            let (_, sort_lbl) = self.sort_btn_label();
            let w = Self::pill_btn_width(&sort_lbl);
            Some(Rect::new(btn_size.x - 6 - w, toolbar_y, w, TOOLBAR_H))
        } else {
            None
        };

        let footer = Rect::new(inner.x, inner.bottom() - FOOTER_H, inner.w, FOOTER_H);
        let vp_top = toolbar_y + TOOLBAR_H + 8;
        let vp_h = (footer.y - 10 - vp_top).max(64);
        let viewport = Rect::new(inner.x, vp_top, inner.w, vp_h);
        let content_w = (viewport.w - SCROLLBAR_GUTTER).max(200);

        let btn_y = footer.y + (FOOTER_H - 34) / 2;
        let btn_power = Rect::new(footer.right() - 44, btn_y, 34, 34);

        LauncherGeometry {
            outer,
            search,
            btn_mode,
            btn_sort,
            btn_size,
            btn_view,
            viewport,
            content_w,
            footer,
            btn_power,
        }
    }

    fn power_menu_rect(geom: &LauncherGeometry, screen_w: i32) -> Rect {
        let popup_w = 214i32.min((geom.outer.w - 16).max(160));
        let popup_h = 211i32;
        let x = (geom.btn_power.right() - popup_w)
            .clamp(geom.outer.x + 8, (screen_w - popup_w - 8).max(8));
        let y = (geom.btn_power.y - popup_h - 8).max(geom.outer.y + 8);
        Rect::new(x, y, popup_w, popup_h)
    }

    fn power_menu_item_rects(menu_r: Rect) -> [Rect; 5] {
        let pad_x = 6;
        let iw = (menu_r.w - pad_x * 2).max(40);
        let row_h = 38;
        let sep_h = 9;
        let y0 = menu_r.y + 6;
        [
            Rect::new(menu_r.x + pad_x, y0, iw, row_h),
            Rect::new(menu_r.x + pad_x, y0 + row_h, iw, row_h),
            Rect::new(menu_r.x + pad_x, y0 + row_h * 2, iw, row_h),
            Rect::new(menu_r.x + pad_x, y0 + row_h * 3 + sep_h, iw, row_h),
            Rect::new(menu_r.x + pad_x, y0 + row_h * 4 + sep_h, iw, row_h),
        ]
    }

    fn search_local_rect(geom: &LauncherGeometry) -> Rect {
        Rect::new(
            geom.search.x - geom.outer.x,
            geom.search.y - geom.outer.y,
            geom.search.w,
            geom.search.h,
        )
    }

    /// Computes virtual content-space layout nodes and total scrollable height for `entries`.
    fn build_layout(&self, entries: &[StartEntry], content_w: i32) -> (Vec<LayoutNode>, i32) {
        let mut nodes = Vec::new();
        if entries.is_empty() {
            return (nodes, 0);
        }

        match self.config.view {
            LauncherViewMode::List => {
                let (_, row_h, row_gap) = self.config.icon_size.list_metrics();
                let mut cur_y = 4i32;

                if self.config.sort == LauncherSortMode::Alphabet {
                    let mut last_letter: Option<char> = None;
                    for (idx, entry) in entries.iter().enumerate() {
                        let letter = Self::group_letter(&entry.title);
                        if last_letter != Some(letter) {
                            if last_letter.is_some() {
                                cur_y += 10;
                            }
                            nodes.push(LayoutNode::LetterHeader {
                                letter,
                                rect: Rect::new(0, cur_y, content_w, 34),
                            });
                            cur_y += 38;
                            last_letter = Some(letter);
                        }
                        nodes.push(LayoutNode::AppRow {
                            entry_idx: idx,
                            rect: Rect::new(0, cur_y, content_w, row_h),
                        });
                        cur_y += row_h + row_gap;
                    }
                } else {
                    for (idx, _) in entries.iter().enumerate() {
                        nodes.push(LayoutNode::AppRow {
                            entry_idx: idx,
                            rect: Rect::new(0, cur_y, content_w, row_h),
                        });
                        cur_y += row_h + row_gap;
                    }
                }
                (nodes, cur_y + 4)
            }
            LauncherViewMode::Grid => {
                let (_, tile_w, tile_h, gap_x, gap_y) = self.config.icon_size.grid_metrics();
                let max_cols = match (self.config.display, self.config.icon_size) {
                    (LauncherDisplayMode::FullScreen, LauncherIconSize::Large) => 5,
                    (LauncherDisplayMode::FullScreen, _) => 6,
                    (LauncherDisplayMode::Panel, LauncherIconSize::Small) => 5,
                    (LauncherDisplayMode::Panel, LauncherIconSize::Medium) => 4,
                    (LauncherDisplayMode::Panel, LauncherIconSize::Large) => 3,
                };
                let cols = ((content_w + gap_x) / (tile_w + gap_x)).clamp(2, max_cols);
                let total_grid_w = cols * tile_w + (cols - 1) * gap_x;
                let start_x = ((content_w - total_grid_w) / 2).max(0);
                let start_y = 6i32;

                for (idx, _) in entries.iter().enumerate() {
                    let col = (idx as i32) % cols;
                    let row = (idx as i32) / cols;
                    let tx = start_x + col * (tile_w + gap_x);
                    let ty = start_y + row * (tile_h + gap_y);
                    nodes.push(LayoutNode::AppTile {
                        entry_idx: idx,
                        rect: Rect::new(tx, ty, tile_w, tile_h),
                    });
                }

                let total_rows = ((entries.len() as i32) + cols - 1) / cols;
                let total_h = start_y + total_rows * tile_h + (total_rows - 1).max(0) * gap_y + 8;
                (nodes, total_h)
            }
        }
    }

    fn scrollbar_rects(viewport: Rect, content_h: i32, scroll_y: i32) -> Option<(Rect, Rect)> {
        let max_scroll = content_h - viewport.h;
        if max_scroll <= 0 || viewport.h <= 32 {
            return None;
        }
        let track = Rect::new(
            viewport.right() - SCROLLBAR_W - 2,
            viewport.y + 2,
            SCROLLBAR_W,
            viewport.h - 4,
        );
        let thumb_h = ((track.h as i64 * viewport.h as i64) / (content_h as i64))
            .clamp(28, track.h as i64) as i32;
        let avail_travel = (track.h - thumb_h).max(1);
        let clamped_scroll = scroll_y.clamp(0, max_scroll);
        let thumb_y = track.y + ((clamped_scroll as i64 * avail_travel as i64) / (max_scroll as i64)) as i32;
        let thumb = Rect::new(track.x, thumb_y, track.w, thumb_h);
        Some((track, thumb))
    }

    fn hit_test_item(
        nodes: &[LayoutNode],
        viewport: Rect,
        scroll_y: i32,
        mx: i32,
        my: i32,
    ) -> Option<usize> {
        if !viewport.contains(mx, my) {
            return None;
        }
        let cx = mx - viewport.x;
        let cy = my - viewport.y + scroll_y;
        for node in nodes {
            match *node {
                LayoutNode::AppRow { entry_idx, rect } | LayoutNode::AppTile { entry_idx, rect } => {
                    if rect.contains(cx, cy) {
                        return Some(entry_idx);
                    }
                }
                LayoutNode::LetterHeader { .. } => {}
            }
        }
        None
    }

    /// Handles typing, selection, scroll keys, and Enter-to-launch inside the Start Menu.
    pub fn handle_key(
        &mut self,
        ch: char,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> Option<DesktopAction> {
        if !self.open {
            return None;
        }
        if ch == KEY_UP || ch == KEY_DOWN {
            let delta = if ch == KEY_DOWN { 1 } else { -1 };
            let _ = self.handle_scroll(delta, panel_mode, floating, screen_w, screen_h);
            return None;
        }

        let outer = self.bounds(panel_mode, floating, screen_w, screen_h);
        let geom = self.compute_geometry(outer, screen_w);
        self.search_ui.set_focus(Some(ID_START_SEARCH));
        let sr_local = to_ui_rect(Self::search_local_rect(&geom));
        match self
            .search
            .handle_key_ctx(ID_START_SEARCH, &mut self.search_ui, sr_local, ch)
        {
            WidgetEvent::Submitted => {
                let first = self.filtered_entries().into_iter().next().map(|e| e.action);
                if let Some(act) = first {
                    self.close(now_tick);
                    return Some(act);
                }
            }
            WidgetEvent::TextChanged => {
                self.scroll_y = 0;
            }
            _ => {}
        }
        None
    }

    /// Scrolls the Start Menu application viewport cleanly using IntelliMouse wheel input.
    pub fn handle_scroll(
        &mut self,
        scroll_delta: i8,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
    ) -> bool {
        if !self.open || scroll_delta == 0 {
            return false;
        }
        let outer = self.bounds(panel_mode, floating, screen_w, screen_h);
        let geom = self.compute_geometry(outer, screen_w);
        let entries = self.filtered_entries();
        let (_, content_h) = self.build_layout(&entries, geom.content_w);
        let max_scroll = (content_h - geom.viewport.h).max(0);
        if max_scroll <= 0 {
            return false;
        }
        let next = (self.scroll_y + (scroll_delta as i32) * 38).clamp(0, max_scroll);
        if next != self.scroll_y {
            self.scroll_y = next;
            return true;
        }
        false
    }

    /// Tracks live pointer hover across search bar, toolbar controls, app items, scrollbar, and footer.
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
        if !self.open {
            return self.clear_hover(now_tick);
        }
        let outer = self.bounds(panel_mode, floating, screen_w, screen_h);
        let geom = self.compute_geometry(outer, screen_w);
        let entries = self.filtered_entries();
        let (nodes, content_h) = self.build_layout(&entries, geom.content_w);
        let max_scroll = (content_h - geom.viewport.h).max(0);
        self.scroll_y = self.scroll_y.clamp(0, max_scroll);

        let mut next: Option<StartHover> = None;
        if outer.contains(mx, my) {
            if self.power_menu_open {
                let menu_r = Self::power_menu_rect(&geom, screen_w);
                let items = Self::power_menu_item_rects(menu_r);
                for (idx, ir) in items.iter().enumerate() {
                    if ir.contains(mx, my) {
                        next = Some(StartHover::PowerMenuItem(idx));
                        break;
                    }
                }
                if next.is_none() && geom.btn_power.contains(mx, my) {
                    next = Some(StartHover::Power);
                }
            } else if geom.search.contains(mx, my) {
                next = Some(StartHover::Search);
            } else if geom.btn_mode.contains(mx, my) {
                next = Some(StartHover::BtnMode);
            } else if geom.btn_sort.map_or(false, |r| r.contains(mx, my)) {
                next = Some(StartHover::BtnSort);
            } else if geom.btn_size.contains(mx, my) {
                next = Some(StartHover::BtnSize);
            } else if geom.btn_view.contains(mx, my) {
                next = Some(StartHover::BtnView);
            } else if geom.btn_power.contains(mx, my) {
                next = Some(StartHover::Power);
            } else if Self::scrollbar_rects(geom.viewport, content_h, self.scroll_y)
                .map_or(false, |(track, _)| {
                    Rect::new(track.x - 4, track.y, track.w + 8, track.h).contains(mx, my)
                })
            {
                next = Some(StartHover::Scrollbar);
            } else if let Some(idx) = Self::hit_test_item(&nodes, geom.viewport, self.scroll_y, mx, my) {
                next = Some(StartHover::Item(idx));
            }
        }

        let mut dirty = false;
        if self.hover.set(next, now_tick) {
            match next {
                Some(h) if h.is_footer_tooltip() && !self.power_menu_open => {
                    self.last_tooltip_hover = Some(h);
                    self.tooltip_tween.retarget(255, now_tick, 9, Easing::CubicOut);
                }
                _ => {
                    if self.last_tooltip_hover.is_some() {
                        self.tooltip_tween.retarget(0, now_tick, 7, Easing::CubicOut);
                    }
                }
            }
            dirty = true;
        }
        self.search_ui.begin_mouse();
        let ev = AppMouseEvent {
            x: mx - outer.x,
            y: my - outer.y,
            client_w: outer.w,
            client_h: outer.h,
            left_pressed: false,
            left_held: false,
            left_released: false,
            right_pressed: false,
            scroll_y: 0,
        };
        let _ = self.search.handle_mouse_ctx(
            ID_START_SEARCH,
            &mut self.search_ui,
            to_ui_rect(Self::search_local_rect(&geom)),
            to_mouse_input(ev),
        );
        if self.search_ui.end_mouse(false) {
            dirty = true;
        }
        dirty
    }

    /// Continues or finishes a search-box text drag or scrollbar thumb drag.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_pointer_drag(
        &mut self,
        mx: i32,
        my: i32,
        left_held: bool,
        left_released: bool,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
    ) -> bool {
        if !self.open {
            self.scrollbar_dragging = false;
            return false;
        }
        let outer = self.bounds(panel_mode, floating, screen_w, screen_h);
        let geom = self.compute_geometry(outer, screen_w);

        if self.scrollbar_dragging {
            if left_released || !left_held {
                self.scrollbar_dragging = false;
                return true;
            }
            let entries = self.filtered_entries();
            let (_, content_h) = self.build_layout(&entries, geom.content_w);
            let max_scroll = (content_h - geom.viewport.h).max(0);
            if let Some((track, thumb)) = Self::scrollbar_rects(geom.viewport, content_h, self.scroll_y) {
                let avail_travel = (track.h - thumb.h).max(1);
                let new_thumb_top = (my - self.scrollbar_drag_offset - track.y).clamp(0, avail_travel);
                let next_scroll = ((new_thumb_top as i64 * max_scroll as i64) / (avail_travel as i64)) as i32;
                if next_scroll != self.scroll_y {
                    self.scroll_y = next_scroll.clamp(0, max_scroll);
                    return true;
                }
            }
            return false;
        }

        self.search_ui.begin_mouse();
        let ev = AppMouseEvent {
            x: mx - outer.x,
            y: my - outer.y,
            client_w: outer.w,
            client_h: outer.h,
            left_pressed: false,
            left_held,
            left_released,
            right_pressed: false,
            scroll_y: 0,
        };
        let _ = self.search.handle_mouse_ctx(
            ID_START_SEARCH,
            &mut self.search_ui,
            to_ui_rect(Self::search_local_rect(&geom)),
            to_mouse_input(ev),
        );
        self.search_ui.end_mouse(left_released)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn handle_click(
        &mut self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        screen_w: i32,
        screen_h: i32,
        _current_theme: &ArtanTheme,
    ) -> StartMenuClick {
        let outer = self.bounds(panel_mode, floating, screen_w, screen_h);
        if !outer.contains(mx, my) {
            return StartMenuClick::ClickedOutside;
        }
        let geom = self.compute_geometry(outer, screen_w);

        // 0. Upward Power Options Popup Menu (intercepts clicks above launcher list)
        if self.power_menu_open {
            let menu_r = Self::power_menu_rect(&geom, screen_w);
            let items = Self::power_menu_item_rects(menu_r);
            let actions = [
                DesktopAction::LockSession,
                DesktopAction::SignOut,
                DesktopAction::SwitchUser,
                DesktopAction::PowerReboot,
                DesktopAction::PowerShutdown,
            ];
            for (idx, ir) in items.iter().enumerate() {
                if ir.contains(mx, my) {
                    self.power_menu_open = false;
                    return StartMenuClick::Action {
                        action: actions[idx].clone(),
                        close_menu: true,
                    };
                }
            }
            if geom.btn_power.contains(mx, my) || !menu_r.contains(mx, my) {
                self.power_menu_open = false;
            }
            return StartMenuClick::ConsumedInside;
        }

        // 1. Search Box
        if geom.search.contains(mx, my) {
            self.search_ui.begin_mouse();
            let ev = AppMouseEvent {
                x: mx - outer.x,
                y: my - outer.y,
                client_w: outer.w,
                client_h: outer.h,
                left_pressed: true,
                left_held: true,
                left_released: false,
                right_pressed: false,
                scroll_y: 0,
            };
            let res = self.search.handle_mouse_ctx(
                ID_START_SEARCH,
                &mut self.search_ui,
                to_ui_rect(Self::search_local_rect(&geom)),
                to_mouse_input(ev),
            );
            let _ = self.search_ui.end_mouse(false);
            if res == WidgetEvent::TextChanged {
                self.scroll_y = 0;
            }
            return StartMenuClick::ConsumedInside;
        }

        // 2. Toolbar Controls (smooth live morph + per-user persistence!)
        if geom.btn_mode.contains(mx, my) {
            let now = timer::ticks();
            self.config.display = self.config.display.toggle();
            let target = if self.config.display == LauncherDisplayMode::FullScreen {
                256
            } else {
                0
            };
            self.mode_tween.retarget(target, now, 20, Easing::QuartOut);
            let _ = self.hover.clear(now);
            self.tooltip_tween.retarget(0, now, 6, Easing::CubicOut);
            self.scroll_y = 0;
            return StartMenuClick::Action {
                action: DesktopAction::SetLauncherConfig(self.config),
                close_menu: false,
            };
        }
        if geom.btn_sort.map_or(false, |r| r.contains(mx, my)) {
            self.config.sort = self.config.sort.toggle();
            self.scroll_y = 0;
            return StartMenuClick::Action {
                action: DesktopAction::SetLauncherConfig(self.config),
                close_menu: false,
            };
        }
        if geom.btn_size.contains(mx, my) {
            self.config.icon_size = self.config.icon_size.cycle_next();
            self.scroll_y = 0;
            return StartMenuClick::Action {
                action: DesktopAction::SetLauncherConfig(self.config),
                close_menu: false,
            };
        }
        if geom.btn_view.contains(mx, my) {
            self.config.view = self.config.view.toggle();
            self.scroll_y = 0;
            return StartMenuClick::Action {
                action: DesktopAction::SetLauncherConfig(self.config),
                close_menu: false,
            };
        }

        // 3. Scrollbar track/thumb interaction
        let entries = self.filtered_entries();
        let (nodes, content_h) = self.build_layout(&entries, geom.content_w);
        let max_scroll = (content_h - geom.viewport.h).max(0);
        self.scroll_y = self.scroll_y.clamp(0, max_scroll);

        if let Some((track, thumb)) = Self::scrollbar_rects(geom.viewport, content_h, self.scroll_y) {
            let hit_track = Rect::new(track.x - 5, track.y, track.w + 10, track.h);
            if hit_track.contains(mx, my) {
                if my >= thumb.y && my < thumb.bottom() {
                    self.scrollbar_dragging = true;
                    self.scrollbar_drag_offset = my - thumb.y;
                } else {
                    let avail_travel = (track.h - thumb.h).max(1);
                    let target_top = (my - track.y - thumb.h / 2).clamp(0, avail_travel);
                    self.scroll_y = ((target_top as i64 * max_scroll as i64) / (avail_travel as i64)) as i32;
                    self.scrollbar_dragging = true;
                    self.scrollbar_drag_offset = thumb.h / 2;
                }
                return StartMenuClick::ConsumedInside;
            }
        }

        // 4. Application List Row / Grid Tile launch
        if let Some(idx) = Self::hit_test_item(&nodes, geom.viewport, self.scroll_y, mx, my) {
            if let Some(entry) = entries.into_iter().nth(idx) {
                return StartMenuClick::Action {
                    action: entry.action,
                    close_menu: true,
                };
            }
        }

        // 5. Bottom User Profile & Single Power Button
        if geom.btn_power.contains(mx, my) {
            self.power_menu_open = !self.power_menu_open;
            self.tooltip_tween.retarget(0, timer::ticks(), 5, Easing::CubicOut);
            return StartMenuClick::ConsumedInside;
        }
        if geom.footer.contains(mx, my) {
            return StartMenuClick::ConsumedInside;
        }

        // In Full Screen mode, clicking empty frosted backdrop space closes the launcher cleanly!
        if self.config.display == LauncherDisplayMode::FullScreen {
            return StartMenuClick::ClickedOutside;
        }

        StartMenuClick::ConsumedInside
    }

    fn draw_toolbar_btn(
        comp: &mut Compositor,
        theme: &ArtanTheme,
        rect: Rect,
        icon_name: &str,
        label: &str,
        hover_t: u8,
        op: u8,
    ) {
        if hover_t > 4 {
            let max_a = if theme.is_light() { 195 } else { 175 };
            let eff_a = modulate_alpha(lerp_u8(0, max_a, hover_t), op);
            if eff_a > 0 {
                comp.fill_rounded_rect_alpha(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    8,
                    theme.surface_alt,
                    eff_a,
                );
            }
        }
        let fg = blend_rgb_u8(theme.text_muted, theme.text_primary, hover_t);
        icons::draw_named_icon(
            comp,
            icon_name,
            rect.x + 8,
            rect.y + (rect.h - 14) / 2,
            14,
            Some(fg),
            op,
        );
        if op >= 96 {
            comp.draw_text_clipped(
                rect.x + 28,
                rect.y + (rect.h - 16) / 2,
                label,
                fg,
                (rect.w - 34).max(16),
            );
        }
    }

    /// Truncates `text` with `..` if it exceeds `max_w` pixels, returning the rendered label.
    fn fit_label_ellipsis(text: &str, max_w: i32) -> String {
        if Compositor::measure_text_px(text) <= max_w {
            return String::from(text);
        }
        let ell = "..";
        let ell_w = Compositor::measure_text_px(ell);
        let budget = (max_w - ell_w).max(8);
        let mut out = String::new();
        for ch in text.chars() {
            let mut next = out.clone();
            next.push(ch);
            if Compositor::measure_text_px(&next) > budget {
                break;
            }
            out = next;
        }
        out.push_str(ell);
        out
    }

    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        panel_mode: PanelMode,
        floating: bool,
        now_tick: u64,
    ) {
        let op_i32 = self.reveal.value(now_tick).clamp(0, 255);
        if op_i32 <= 4 {
            return;
        }
        let op = op_i32 as u8;
        let sw = comp.width();
        let sh = comp.height();
        let m = self.mode_tween.value(now_tick).clamp(0, 256);
        let lerp256 = |a: i32, b: i32| -> i32 { a + (((b - a) * m + 128) >> 8) };

        let panel_r = Self::panel_bounds(panel_mode, floating, sw, sh);
        let fs_r = Rect::new(0, 0, sw, sh);
        let base = Rect::new(
            lerp256(panel_r.x, fs_r.x),
            lerp256(panel_r.y, fs_r.y),
            lerp256(panel_r.w, fs_r.w),
            lerp256(panel_r.h, fs_r.h),
        );

        let panel_slide = (((255 - op_i32) * 14 * (256 - m)) / (255 * 256)).clamp(0, 14);
        let anim_y = match panel_mode {
            PanelMode::BottomOnly => base.y + panel_slide,
            PanelMode::TopOnly | PanelMode::TopAndBottom => base.y - panel_slide,
        };
        let outer = Rect::new(base.x, anim_y, base.w, base.h);
        let inner_dy = (((255 - op_i32) * 12 * m) / (255 * 256)).clamp(0, 12);

        let fx = effects::config();
        let fs_tint = if theme.is_light() {
            RgbColor::new(236, 241, 249)
        } else {
            RgbColor::new(11, 14, 24)
        };

        // 0. Container Surface: Panel Card <-> Full-Screen Frosted Veil smooth morph!
        if m >= 256 {
            let mut fs_glass = GlassStyle::launcher_fullscreen(
                fs_tint,
                theme.border_inactive,
                theme.is_light(),
            );
            fs_glass.tint_alpha = modulate_alpha(fs_glass.tint_alpha, op);
            comp.draw_glass_surface(0, 0, sw, sh, fs_glass);
        } else if m <= 0 {
            let mut glass =
                GlassStyle::launcher_panel(theme.surface, theme.border_inactive, theme.is_light());
            glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
            glass.border_alpha = modulate_alpha(glass.border_alpha, op);
            glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);

            comp.draw_soft_shadow(
                outer.x,
                outer.y,
                outer.w,
                outer.h,
                16,
                (fx.shadow_spread as i32).max(12),
                modulate_alpha(theme.shadow_focused, op),
            );
            comp.draw_glass_surface(outer.x, outer.y, outer.w, outer.h, glass);
        } else {
            // Mid-transition morph: ambient full-screen veil cross-fade + expanding/contracting glass container!
            let ambient_a = modulate_alpha(((m * 116) >> 8).min(255) as u8, op);
            if ambient_a > 2 {
                comp.fill_rect_alpha(0, 0, sw, sh, fs_tint, ambient_a);
            }

            let p_glass =
                GlassStyle::launcher_panel(theme.surface, theme.border_inactive, theme.is_light());
            let f_glass =
                GlassStyle::launcher_fullscreen(fs_tint, theme.border_inactive, theme.is_light());
            let corner_r = ((16 * (256 - m) + 128) >> 8).max(0);
            let mut morph_glass = p_glass;
            morph_glass.tint = blend_rgb(p_glass.tint, f_glass.tint, m);
            morph_glass.tint_alpha = modulate_alpha(
                lerp256(p_glass.tint_alpha as i32, f_glass.tint_alpha as i32).clamp(0, 255) as u8,
                op,
            );
            morph_glass.border_alpha =
                modulate_alpha(((p_glass.border_alpha as i32 * (256 - m)) >> 8) as u8, op);
            morph_glass.highlight_alpha =
                modulate_alpha(((p_glass.highlight_alpha as i32 * (256 - m)) >> 8) as u8, op);
            morph_glass.blur_radius =
                lerp256(p_glass.blur_radius as i32, f_glass.blur_radius as i32).clamp(0, 24) as u8;
            morph_glass.corner_radius = corner_r;

            let sh_alpha = modulate_alpha(((theme.shadow_focused as i32 * (256 - m)) >> 8) as u8, op);
            if sh_alpha > 4 {
                comp.draw_soft_shadow(
                    outer.x,
                    outer.y,
                    outer.w,
                    outer.h,
                    corner_r,
                    (fx.shadow_spread as i32).max(12),
                    sh_alpha,
                );
            }
            comp.draw_glass_surface(outer.x, outer.y, outer.w, outer.h, morph_glass);
        }

        let geom = self.compute_geometry_morphed(outer, sw, m, inner_dy);

        // 1. Sleek Top Search Capsule (`leading_icon = "search"`, unified `artan_ui::TextInput`)
        if op >= 96 {
            let ui_theme = to_ui_theme(theme);
            let mut painter = KernelPainter(comp);
            self.search.render_ctx(
                ID_START_SEARCH,
                &mut painter,
                &ui_theme,
                &self.search_ui,
                to_ui_rect(Self::search_local_rect(&geom)),
                outer.x,
                outer.y,
                true,
                now_tick,
            );
        } else {
            comp.fill_rounded_rect_alpha(
                geom.search.x,
                geom.search.y,
                geom.search.w,
                geom.search.h,
                12,
                theme.canvas,
                modulate_alpha(215, op),
            );
        }

        // 2. Borderless Compact Control Toolbar Strip (`Full Screen/Panel Mode` | `A-Z/Flat` | `Small/Medium/Large` | `List/Grid`)
        let (mode_ic, mode_lbl) = self.mode_btn_label();
        Self::draw_toolbar_btn(
            comp,
            theme,
            geom.btn_mode,
            mode_ic,
            &mode_lbl,
            self.hover.strength(StartHover::BtnMode, now_tick),
            op,
        );

        if let Some(sort_rect) = geom.btn_sort {
            let (sort_ic, sort_lbl) = self.sort_btn_label();
            Self::draw_toolbar_btn(
                comp,
                theme,
                sort_rect,
                sort_ic,
                &sort_lbl,
                self.hover.strength(StartHover::BtnSort, now_tick),
                op,
            );
        }

        let (size_ic, size_lbl) = self.size_btn_label();
        Self::draw_toolbar_btn(
            comp,
            theme,
            geom.btn_size,
            size_ic,
            &size_lbl,
            self.hover.strength(StartHover::BtnSize, now_tick),
            op,
        );

        let (view_ic, view_lbl) = self.view_btn_label();
        Self::draw_toolbar_btn(
            comp,
            theme,
            geom.btn_view,
            view_ic,
            &view_lbl,
            self.hover.strength(StartHover::BtnView, now_tick),
            op,
        );

        // 3. Scrollable Application Viewport (pixel-perfect scissor clipping!)
        let entries = self.filtered_entries();
        let (nodes, content_h) = self.build_layout(&entries, geom.content_w);
        let max_scroll = (content_h - geom.viewport.h).max(0);
        let eff_scroll = self.scroll_y.clamp(0, max_scroll);

        comp.set_clip(Some(geom.viewport));
        if entries.is_empty() {
            if op >= 96 {
                let empty_lbl = crate::i18n::tr("startmenu.no_results", "No matching applications");
                let ew = Compositor::measure_text_px(&empty_lbl);
                comp.draw_text_clipped(
                    geom.viewport.x + (geom.content_w - ew) / 2,
                    geom.viewport.y + (geom.viewport.h - 16) / 2,
                    &empty_lbl,
                    theme.text_muted,
                    geom.content_w,
                );
            }
        } else {
            let (list_icon_px, _, _) = self.config.icon_size.list_metrics();
            let (grid_icon_px, _, _, _, _) = self.config.icon_size.grid_metrics();
            let has_query = !self.search.text.trim().is_empty();

            for node in &nodes {
                match *node {
                    LayoutNode::LetterHeader { letter, rect } => {
                        let sy = geom.viewport.y + rect.y - eff_scroll;
                        if sy + rect.h < geom.viewport.y || sy > geom.viewport.bottom() {
                            continue;
                        }
                        let sx = geom.viewport.x + rect.x;
                        if op >= 96 {
                            let mut lbuf = [0u8; 4];
                            let lstr = letter.encode_utf8(&mut lbuf);
                            comp.draw_text_at_px(sx + 8, sy + 2, lstr, theme.accent, 24, 36);
                        }
                        // Crisp 1px horizontal divider spanning the group header (matching Artan reference)
                        comp.fill_rect_alpha(
                            sx + 4,
                            sy + rect.h - 2,
                            (rect.w - 8).max(8),
                            1,
                            theme.border_inactive,
                            modulate_alpha(if theme.is_light() { 70 } else { 58 }, op),
                        );
                    }
                    LayoutNode::AppRow { entry_idx, rect } => {
                        let sy = geom.viewport.y + rect.y - eff_scroll;
                        if sy + rect.h < geom.viewport.y || sy > geom.viewport.bottom() {
                            continue;
                        }
                        let sx = geom.viewport.x + rect.x;
                        let r = Rect::new(sx, sy, rect.w, rect.h);
                        let entry = &entries[entry_idx];
                        let h_str = self.hover.strength(StartHover::Item(entry_idx), now_tick);
                        let is_top_match = entry_idx == 0 && has_query;

                        if is_top_match {
                            comp.fill_rounded_rect_alpha(
                                r.x,
                                r.y,
                                r.w,
                                r.h,
                                10,
                                theme.surface_alt,
                                modulate_alpha(150, op),
                            );
                        }
                        if h_str > 4 {
                            let max_a = if theme.is_light() { 40 } else { 50 };
                            comp.fill_rounded_rect_alpha(
                                r.x,
                                r.y,
                                r.w,
                                r.h,
                                10,
                                theme.accent,
                                modulate_alpha(lerp_u8(0, max_a, h_str), op),
                            );
                        }

                        let icon_x = r.x + 12;
                        let icon_y = r.y + (r.h - list_icon_px) / 2;
                        icons::draw_app_icon(comp, theme, entry.icon, icon_x, icon_y, list_icon_px, op);

                        if op >= 96 {
                            let cat_w = Compositor::measure_text_px(&entry.category) + 20;
                            let cat_x = r.right() - cat_w - 10;
                            let cat_y = r.y + (r.h - 24) / 2;
                            comp.fill_rounded_rect_alpha(
                                cat_x,
                                cat_y,
                                cat_w,
                                24,
                                11,
                                theme.surface_alt,
                                modulate_alpha(if theme.is_light() { 165 } else { 150 }, op),
                            );
                            comp.draw_text_clipped(
                                cat_x + 10,
                                cat_y + 4,
                                &entry.category,
                                theme.text_primary,
                                cat_w - 14,
                            );

                            let text_x = icon_x + list_icon_px + 14;
                            let text_lim = (cat_x - text_x - 12).max(48);
                            let block_top = r.y + ((r.h - 34) / 2).max(3);
                            comp.draw_text_clipped(
                                text_x,
                                block_top,
                                &entry.title,
                                theme.text_primary,
                                text_lim,
                            );
                            comp.draw_text_clipped(
                                text_x,
                                block_top + 18,
                                &entry.subtitle,
                                theme.text_muted,
                                text_lim,
                            );
                        }
                    }
                    LayoutNode::AppTile { entry_idx, rect } => {
                        let sy = geom.viewport.y + rect.y - eff_scroll;
                        if sy + rect.h < geom.viewport.y || sy > geom.viewport.bottom() {
                            continue;
                        }
                        let sx = geom.viewport.x + rect.x;
                        let r = Rect::new(sx, sy, rect.w, rect.h);
                        let entry = &entries[entry_idx];
                        let h_str = self.hover.strength(StartHover::Item(entry_idx), now_tick);
                        let is_top_match = entry_idx == 0 && has_query;

                        if is_top_match {
                            comp.fill_rounded_rect_alpha(
                                r.x,
                                r.y,
                                r.w,
                                r.h,
                                14,
                                theme.surface_alt,
                                modulate_alpha(150, op),
                            );
                        }
                        if h_str > 4 {
                            let max_a = if theme.is_light() { 40 } else { 54 };
                            comp.fill_rounded_rect_alpha(
                                r.x,
                                r.y,
                                r.w,
                                r.h,
                                14,
                                theme.accent,
                                modulate_alpha(lerp_u8(0, max_a, h_str), op),
                            );
                        }

                        let content_stack_h = grid_icon_px + 8 + 16;
                        let icon_lift = ((h_str as i32 * 2) + 127) / 255;
                        let icon_y = r.y + ((r.h - content_stack_h) / 2).max(8) - icon_lift;
                        let icon_x = r.x + (r.w - grid_icon_px) / 2;
                        icons::draw_app_icon(comp, theme, entry.icon, icon_x, icon_y, grid_icon_px, op);

                        if op >= 96 {
                            let max_lbl_w = (r.w - 10).max(32);
                            let fitted = Self::fit_label_ellipsis(&entry.title, max_lbl_w);
                            let tw = Compositor::measure_text_px(&fitted).min(max_lbl_w);
                            let tx = r.x + (r.w - tw) / 2;
                            let ty = r.y + ((r.h - content_stack_h) / 2).max(8) + grid_icon_px + 8;
                            comp.draw_text_clipped(tx, ty, &fitted, theme.text_primary, max_lbl_w);
                        }
                    }
                }
            }
        }
        comp.set_clip(None);

        // Slim Vertical Scrollbar Thumb (shown cleanly when content overflows viewport)
        if let Some((_track, thumb)) = Self::scrollbar_rects(geom.viewport, content_h, eff_scroll) {
            let sb_t = if self.scrollbar_dragging {
                255
            } else {
                self.hover.strength(StartHover::Scrollbar, now_tick)
            };
            let thumb_col = blend_rgb_u8(theme.text_muted, theme.accent, sb_t);
            let thumb_alpha = lerp_u8(115, 215, sb_t);
            comp.fill_rounded_rect_alpha(
                thumb.x,
                thumb.y,
                thumb.w,
                thumb.h,
                3,
                thumb_col,
                modulate_alpha(thumb_alpha, op),
            );
        }

        // 4. Sleek Borderless Bottom User Profile Card + Circular Session & Power Controls
        let fr = geom.footer;
        comp.fill_rounded_rect_alpha(
            fr.x,
            fr.y,
            fr.w,
            fr.h,
            14,
            theme.surface_recessed,
            modulate_alpha(if theme.is_light() { 220 } else { 212 }, op),
        );

        let user = security::active_user();
        let av_y = fr.y + (fr.h - 34) / 2;
        comp.fill_rounded_rect_alpha(
            fr.x + 12,
            av_y,
            34,
            34,
            17,
            theme.surface_alt,
            modulate_alpha(235, op),
        );
        if op >= 96 {
            let init = user
                .username
                .chars()
                .next()
                .unwrap_or('A')
                .to_ascii_uppercase();
            let mut ibuf = [0u8; 4];
            let istr = init.encode_utf8(&mut ibuf);
            let iw = Compositor::measure_text_px(istr);
            comp.draw_text_clipped(
                fr.x + 12 + (34 - iw) / 2,
                av_y + 9,
                istr,
                theme.accent,
                24,
            );
            let role_txt = if user.role == security::UserRole::Admin {
                crate::i18n::tr("user.role.admin", "Administrator")
            } else {
                crate::i18n::tr("user.role.standard", "Standard User")
            };
            let name_lim = (geom.btn_power.x - (fr.x + 58) - 10).max(80);
            comp.draw_text_clipped(fr.x + 56, fr.y + 8, &user.display_name, theme.text_primary, name_lim);
            comp.draw_text_clipped(fr.x + 56, fr.y + 27, &role_txt, theme.text_muted, name_lim);
        }

        let pwr = geom.btn_power;
        let pwr_t = if self.power_menu_open {
            255
        } else {
            self.hover.strength(StartHover::Power, now_tick)
        };
        let pwr_bg = blend_rgb_u8(theme.danger_red, RgbColor::new(248, 113, 113), pwr_t);
        comp.fill_rounded_rect_alpha(
            pwr.x,
            pwr.y,
            pwr.w,
            pwr.h,
            17,
            pwr_bg,
            modulate_alpha(245, op),
        );
        icons::draw_icon(comp, theme, IconId::PowerOff, pwr.x + 9, pwr.y + 9, 16, op);

        // Upward Power Options Popup Menu anchored above the Power button
        if self.power_menu_open && op >= 96 {
            let menu_r = Self::power_menu_rect(&geom, comp.width());
            let items = Self::power_menu_item_rects(menu_r);
            let specs: [(IconId, String, bool); 5] = [
                (IconId::Lock, crate::i18n::tr("startmenu.lock_tooltip", "Lock"), false),
                (IconId::LogOut, crate::i18n::tr("startmenu.sign_out_tooltip", "Sign Out"), false),
                (IconId::UserSwitch, crate::i18n::tr("startmenu.switch_user_tooltip", "Switch User"), false),
                (IconId::Reboot, crate::i18n::tr("startmenu.reboot_tooltip", "Restart"), false),
                (IconId::PowerOff, crate::i18n::tr("startmenu.power_tooltip", "Shut Down"), true),
            ];
            comp.draw_soft_shadow(menu_r.x, menu_r.y, menu_r.w, menu_r.h, 13, 10, modulate_alpha(120, op));
            let mut mglass = GlassStyle::launcher_panel(theme.surface, theme.border_active, theme.is_light());
            mglass.corner_radius = 13;
            mglass.tint_alpha = modulate_alpha(mglass.tint_alpha, op);
            mglass.border_alpha = modulate_alpha(mglass.border_alpha, op);
            mglass.highlight_alpha = modulate_alpha(mglass.highlight_alpha, op);
            comp.draw_glass_surface(menu_r.x, menu_r.y, menu_r.w, menu_r.h, mglass);
            let sep_y = items[2].bottom() + 4;
            comp.fill_rect_alpha(
                menu_r.x + 12,
                sep_y,
                (menu_r.w - 24).max(8),
                1,
                theme.border_inactive,
                modulate_alpha(100, op),
            );
            for (idx, ir) in items.iter().enumerate() {
                let (icon_id, ref label, is_danger) = specs[idx];
                let h_t = self.hover.strength(StartHover::PowerMenuItem(idx), now_tick);
                if h_t > 6 {
                    let hcol = if is_danger { theme.danger_red } else { theme.accent };
                    comp.fill_rounded_rect_alpha(
                        ir.x,
                        ir.y,
                        ir.w,
                        ir.h,
                        9,
                        hcol,
                        modulate_alpha(lerp_u8(0, 56, h_t), op),
                    );
                }
                icons::draw_icon(comp, theme, icon_id, ir.x + 12, ir.y + (ir.h - 16) / 2, 16, op);
                let txt_col = if is_danger && h_t > 64 {
                    theme.danger_red
                } else {
                    theme.text_primary
                };
                comp.draw_text_clipped(
                    ir.x + 36,
                    ir.y + (ir.h - 16) / 2,
                    label,
                    txt_col,
                    (ir.w - 46).max(40),
                );
            }
        }

        // Smooth fading + rising floating tooltip pill above hovered footer Power button
        let tip_op = modulate_alpha(self.tooltip_tween.value(now_tick).clamp(0, 255) as u8, op);
        if tip_op > 8 && !self.power_menu_open {
            if matches!(self.last_tooltip_hover, Some(StartHover::Power)) {
                let anchor = geom.btn_power;
                let label = crate::i18n::tr("startmenu.power_menu_tooltip", "Power Options");
                let tw = Compositor::measure_text_px(&label) + 18;
                let tx = (anchor.x + (anchor.w - tw) / 2).clamp(fr.x, fr.right() - tw);
                let rise = ((255 - tip_op as i32) * 5) / 255;
                let ty = fr.y - 28 + rise;
                comp.draw_soft_shadow(tx, ty, tw, 24, 8, 6, modulate_alpha(95, tip_op));
                comp.fill_rounded_rect_alpha(
                    tx,
                    ty,
                    tw,
                    24,
                    8,
                    theme.surface_recessed,
                    modulate_alpha(245, tip_op),
                );
                if tip_op >= 96 {
                    comp.draw_text_clipped(tx + 9, ty + 4, &label, theme.text_primary, tw - 14);
                }
            }
        }
    }
}
