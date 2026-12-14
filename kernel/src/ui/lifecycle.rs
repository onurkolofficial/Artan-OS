//! # Artan OS Desktop Application Lifecycle (`kernel/src/ui/lifecycle.rs`)
//!
//! Defines the formal state machine and event-driven callback contract (`DesktopApp`)
//! shared by all graphical applications running inside the Artan UI Window Manager.
//!
//! ## Lifecycle Callback Order
//! 1. `onCreate`    — Instance allocated and bound to a unique `WindowId` (restore state).
//! 2. `onResize`    — Initial client-area dimensions assigned (and updated on every resize/maximize).
//! 3. `onStart`     — Window enters the visible desktop workspace (initial show or unminimize).
//! 4. `onResume`    — Window gains active keyboard/mouse focus (`AppState::Resumed`).
//! 5. `onPause`     — Window loses focus to another window or is minimized (`AppState::Paused`).
//! 6. `onSaveState` — Invoked before closing (or on explicit sync) to persist session data under `/Data/Artan`.
//! 7. `onClose`     — Final cleanup hook returning `true` to confirm window destruction (`AppState::Closed`).

#![allow(non_snake_case)]

use alloc::string::String;
use alloc::vec::Vec;

use crate::ui::compositor::Compositor;
use crate::ui::icons::{AppIcon, IconId};
use crate::ui::panel::{DockAlignment, DockDisplayMode, DockWidthMode, PanelMode};
use crate::ui::start_menu::LauncherConfig;
use crate::ui::theme::{ArtanTheme, Rect, ThemeMode};

/// Monotonically increasing unique identifier assigned to each desktop window.
pub type WindowId = u32;

/// Built-in Artan UI desktop application types that can be spawned dynamically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinAppKind {
    Terminal,
    FileManager,
    SystemMonitor,
    Appearance,
    UiKitDemo,
    DeviceManager,
}

impl BuiltinAppKind {
    /// Returns the default [`AppIcon`] representing this built-in application.
    pub const fn icon(&self) -> AppIcon {
        match self {
            Self::Terminal => AppIcon::Pack(IconId::Terminal),
            Self::FileManager => AppIcon::Pack(IconId::FileManager),
            Self::SystemMonitor => AppIcon::Pack(IconId::SystemMonitor),
            Self::Appearance => AppIcon::Pack(IconId::Settings),
            Self::UiKitDemo => AppIcon::Pack(IconId::UiKit),
            Self::DeviceManager => AppIcon::Pack(IconId::DeviceManager),
        }
    }

    /// Parses a shell or launcher identifier into a [`BuiltinAppKind`].
    pub fn from_name(name: &str) -> Option<Self> {
        let s = name.trim();
        if s.eq_ignore_ascii_case("terminal")
            || s.eq_ignore_ascii_case("term")
            || s.eq_ignore_ascii_case("kabuk")
        {
            Some(Self::Terminal)
        } else if s.eq_ignore_ascii_case("filemanager")
            || s.eq_ignore_ascii_case("files")
            || s.eq_ignore_ascii_case("fm")
            || s.eq_ignore_ascii_case("dosya")
            || s.eq_ignore_ascii_case("dosyalar")
            || s.eq_ignore_ascii_case("yonetici")
            || s.eq_ignore_ascii_case("dosyayoneticisi")
        {
            Some(Self::FileManager)
        } else if s.eq_ignore_ascii_case("monitor")
            || s.eq_ignore_ascii_case("sysmon")
            || s.eq_ignore_ascii_case("sistem")
            || s.eq_ignore_ascii_case("izleyici")
        {
            Some(Self::SystemMonitor)
        } else if s.eq_ignore_ascii_case("settings")
            || s.eq_ignore_ascii_case("appearance")
            || s.eq_ignore_ascii_case("gorunum")
            || s.eq_ignore_ascii_case("ayarlar")
            || s.eq_ignore_ascii_case("wallpaper")
            || s.eq_ignore_ascii_case("duvarkagidi")
            || s.eq_ignore_ascii_case("tema")
        {
            Some(Self::Appearance)
        } else if s.eq_ignore_ascii_case("uikit")
            || s.eq_ignore_ascii_case("ui")
            || s.eq_ignore_ascii_case("kit")
            || s.eq_ignore_ascii_case("bilesenler")
            || s.eq_ignore_ascii_case("components")
            || s.eq_ignore_ascii_case("demo")
            || s.eq_ignore_ascii_case("vitrin")
        {
            Some(Self::UiKitDemo)
        } else if s.eq_ignore_ascii_case("devices")
            || s.eq_ignore_ascii_case("donanim")
            || s.eq_ignore_ascii_case("aygitlar")
            || s.eq_ignore_ascii_case("hardware")
            || s.eq_ignore_ascii_case("drivers")
            || s.eq_ignore_ascii_case("suruculer")
        {
            Some(Self::DeviceManager)
        } else {
            None
        }
    }
}

/// Runtime lifecycle phase of a hosted [`DesktopApp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppState {
    Created,
    Started,
    Resumed,
    Paused,
    Closed,
}

impl AppState {
    /// Short human-readable lifecycle state name for diagnostics and panel badges.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Created => "onCreate",
            Self::Started => "onStart",
            Self::Resumed => "onResume",
            Self::Paused => "onPause",
            Self::Closed => "onClose",
        }
    }
}

/// High-level coordinator requests emitted by applications via [`AppContext`].
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum DesktopAction {
    /// Spawns a system application window via its standalone Ring 3 `.artapp` package.
    SpawnApp(BuiltinAppKind),
    /// Launches a native Ring 3 `*.artapp` single-file binary package with embedded icon & manifest.
    LaunchArtApp { path: String, args: String },
    /// Switches the desktop panel arrangement (`TopOnly`, `BottomOnly`, `TopAndBottom`).
    SetPanelMode(PanelMode),
    /// Toggles floating inset panel mode (rounded corners + edge margins + soft shadow) on or off.
    SetPanelFloating(bool),
    /// Switches Dockbar window display between `IconAndTitle` and `IconOnly` (Phase 8A).
    SetDockDisplayMode(DockDisplayMode),
    /// Switches Dockbar width between `FullWidth` and `ContentWidth` (fit icons).
    SetDockWidthMode(DockWidthMode),
    /// Switches Dockbar horizontal alignment (`Left`, `Center`, `Right`).
    SetDockAlignment(DockAlignment),
    /// Switches the system color theme (`ThemeMode::Dark` vs `ThemeMode::Light`).
    SetThemeMode(ThemeMode),
    /// Updates and persists Start Menu / Launcher preferences (Panel/FullScreen, List/Grid, Sort, Icon Size).
    SetLauncherConfig(LauncherConfig),
    /// Applies and persists a desktop wallpaper (`None` = procedural Artan UI backdrop, `Some(path)` = VFS image).
    SetWallpaper(Option<String>),
    /// Flushes disk state and powers off the machine via ACPI.
    PowerShutdown,
    /// Flushes disk state and reboots the machine.
    PowerReboot,
    /// Requests closing the calling window cleanly through the lifecycle pipeline.
    CloseSelf(WindowId),
    /// Opens an Artan UI modal dialog (`Message`, `Confirm`, `Input`, or `File`) on `Layer 5` (Phase 9).
    ShowDialog(crate::ui::dialog::DialogRequest),
    /// Locks the current user session behind the wallpaper-only Lock Screen (open apps paused & hidden).
    LockSession,
    /// Opens the Lock Screen pre-targeted at switching to another user account.
    SwitchUser,
    /// Saves states, closes all open windows & Ring 3 apps, and signs out to the Sign-In screen.
    SignOut,
}

/// Client-relative mouse event delivered to `DesktopApp::onMouse`.
#[derive(Debug, Clone, Copy)]
pub struct AppMouseEvent {
    /// X coordinate relative to the window's client content area (`0..client_w`).
    pub x: i32,
    /// Y coordinate relative to the window's client content area (`0..client_h`).
    pub y: i32,
    /// Width of the client content area in pixels.
    pub client_w: i32,
    /// Height of the client content area in pixels.
    pub client_h: i32,
    /// `true` on the exact frame the left mouse button transitions from up to down.
    pub left_pressed: bool,
    /// `true` while the left mouse button remains held down.
    pub left_held: bool,
    /// `true` on the exact frame the left mouse button transitions from down to up.
    pub left_released: bool,
    /// `true` on the exact frame the right mouse button transitions from up to down.
    #[allow(dead_code)]
    pub right_pressed: bool,
    /// Vertical IntelliMouse scroll-wheel delta (`>0` down, `<0` up, `0` none).
    pub scroll_y: i8,
}

/// Execution context passed into every [`DesktopApp`] lifecycle and input callback,
/// allowing apps to update their window title or enqueue desktop-level actions cleanly.
pub struct AppContext {
    pub window_id: WindowId,
    pub updated_title: Option<String>,
    pub actions: Vec<DesktopAction>,
}

impl AppContext {
    /// Creates an empty callback context bound to `window_id`.
    pub fn new(window_id: WindowId) -> Self {
        Self {
            window_id,
            updated_title: None,
            actions: Vec::new(),
        }
    }

    /// Requests updating the host window's title-bar caption.
    pub fn set_title(&mut self, title: impl Into<String>) {
        self.updated_title = Some(title.into());
    }

    /// Enqueues a high-level action for [`crate::ui::desktop::ArtanDesktop`] to process.
    pub fn emit(&mut self, action: DesktopAction) {
        self.actions.push(action);
    }
}

/// Formal lifecycle and event interface implemented by every Artan UI desktop application.
pub trait DesktopApp {
    /// Stable programmatic identifier (e.g. `"artan.terminal"`, `"artan.filemanager"`).
    fn app_id(&self) -> &str;

    /// Initial window title displayed before any dynamic `ctx.set_title(...)` override.
    fn default_title(&self) -> &str;

    /// Application icon rendered on the far left of the window title bar, Dockbar, Start Menu & Alt+Tab (Phase 8).
    fn app_icon(&self) -> AppIcon {
        AppIcon::Pack(IconId::ArtanLogo)
    }

    /// Minimum outer window `(width, height)` enforced during interactive edge/corner resizing.
    fn min_size(&self) -> (i32, i32) {
        (360, 220)
    }

    /// Invoked once when the application is instantiated and bound to `ctx.window_id`.
    fn onCreate(&mut self, _ctx: &mut AppContext) {}

    /// Invoked when the window becomes visible on the workspace (initial open or restore from minimize).
    fn onStart(&mut self, _ctx: &mut AppContext) {}

    /// Invoked when the window becomes the active focused foreground window.
    fn onResume(&mut self, _ctx: &mut AppContext) {}

    /// Invoked when the window loses focus or is minimized to the panel taskbar.
    fn onPause(&mut self, _ctx: &mut AppContext) {}

    /// Invoked prior to closing (or during explicit state sync) to persist state to `/Data/Artan/*`.
    fn onSaveState(&mut self, _ctx: &mut AppContext) {}

    /// Invoked when the user clicks Close (`×`). Return `true` to allow closing, `false` to cancel.
    fn onClose(&mut self, _ctx: &mut AppContext) -> bool {
        true
    }

    /// Invoked whenever the window's inner client area `(width, height)` changes.
    fn onResize(&mut self, _ctx: &mut AppContext, _width: i32, _height: i32) {}

    /// Delivers a keyboard character to the currently focused (`Resumed`) window.
    /// Returns `true` if the visual state changed and requires recomposition.
    fn onKey(&mut self, _ctx: &mut AppContext, _ch: char) -> bool {
        false
    }

    /// Delivers a client-area mouse event; returns `true` if visual state changed.
    fn onMouse(&mut self, _ctx: &mut AppContext, _event: AppMouseEvent) -> bool {
        false
    }

    /// Periodic `100 ms` timer pulse; returns `true` if the window needs redrawing.
    fn onTick(&mut self, _ctx: &mut AppContext, _tick: u64) -> bool {
        false
    }

    /// Renders the application's client area inside `rect`.
    fn onRender(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        rect: Rect,
        is_focused: bool,
        tick: u64,
    );
}
