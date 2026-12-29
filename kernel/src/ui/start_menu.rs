//! # Artan UI Start Menu / Application Launcher Configuration (`kernel/src/ui/start_menu.rs`)
//!
//! Stores canonical configuration enums (`LauncherDisplayMode`, `LauncherViewMode`,
//! `LauncherSortMode`, `LauncherIconSize`, `LauncherConfig`) and live atomic mirrors
//! synced to the Ring 3 `artan.shell` Start Launcher.

use core::sync::atomic::{AtomicU8, Ordering};

use crate::ui::constants::{matches_any, LAUNCHER};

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

/// Mirrors the active [`LauncherConfig`] into lock-free atomics for shell/IPC readers.
pub fn sync_launcher_atomics(cfg: LauncherConfig) {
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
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

    #[allow(dead_code)]
    pub const fn cycle_next(&self) -> Self {
        match self {
            Self::Small => Self::Medium,
            Self::Medium => Self::Large,
            Self::Large => Self::Small,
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
