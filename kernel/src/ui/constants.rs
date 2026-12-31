//! # Artan UI Canonical Constants & Option Descriptors (`kernel/src/ui/constants.rs`)
//!
//! Centralizes all structured English configuration keys, serialized option values,
//! and CLI aliases across `kernel/src/ui/*` (`PANEL`, `LAUNCHER`, `THEME`, `APPS`, `CFG_KEY`).
//! Keeps config parsing, serialization, and shell interactions consistent with zero
//! scattered magic strings or localized aliases inside core UI logic.

#![allow(non_snake_case, dead_code)]

pub use crate::constants::{matches_any, parse_bool_flag, BOOL as BOOL_VALUE};

// ============================================================================
// Panel & Dockbar Constants (`PANEL.SIZE.*`, `PANEL.ALIGN.*`, `PANEL.DOCK.*`, `PANEL.LAYOUT.*`)
// ============================================================================

pub struct PanelSizeConstants {
    pub FULL: &'static str,
    pub CONTENT: &'static str,
    pub FULL_ALIASES: &'static [&'static str],
    pub CONTENT_ALIASES: &'static [&'static str],
}

pub struct PanelAlignConstants {
    pub LEFT: &'static str,
    pub CENTER: &'static str,
    pub RIGHT: &'static str,
    pub LEFT_ALIASES: &'static [&'static str],
    pub CENTER_ALIASES: &'static [&'static str],
    pub RIGHT_ALIASES: &'static [&'static str],
}

pub struct PanelDockConstants {
    pub ICON_ONLY: &'static str,
    pub ICON_TITLE: &'static str,
    pub ICON_ONLY_ALIASES: &'static [&'static str],
    pub ICON_TITLE_ALIASES: &'static [&'static str],
}

pub struct PanelLayoutConstants {
    pub TOP: &'static str,
    pub BOTTOM: &'static str,
    pub BOTH: &'static str,
    pub TOP_ALIASES: &'static [&'static str],
    pub BOTTOM_ALIASES: &'static [&'static str],
    pub BOTH_ALIASES: &'static [&'static str],
}

pub struct PanelConstants {
    pub SIZE: PanelSizeConstants,
    pub ALIGN: PanelAlignConstants,
    pub DOCK: PanelDockConstants,
    pub LAYOUT: PanelLayoutConstants,
}

pub const PANEL: PanelConstants = PanelConstants {
    SIZE: PanelSizeConstants {
        FULL: "full",
        CONTENT: "content",
        FULL_ALIASES: &["full", "full_width", "fullwidth"],
        CONTENT_ALIASES: &["content", "content_width", "fit", "compact"],
    },
    ALIGN: PanelAlignConstants {
        LEFT: "left",
        CENTER: "center",
        RIGHT: "right",
        LEFT_ALIASES: &["left"],
        CENTER_ALIASES: &["center", "middle"],
        RIGHT_ALIASES: &["right"],
    },
    DOCK: PanelDockConstants {
        ICON_ONLY: "icon_only",
        ICON_TITLE: "icon_title",
        ICON_ONLY_ALIASES: &["icon", "icons", "icon_only", "icononly"],
        ICON_TITLE_ALIASES: &["title", "icon_title", "iconandtitle"],
    },
    LAYOUT: PanelLayoutConstants {
        TOP: "top",
        BOTTOM: "bottom",
        BOTH: "both",
        TOP_ALIASES: &["top", "top_only"],
        BOTTOM_ALIASES: &["bottom", "bottom_only"],
        BOTH_ALIASES: &["both", "top_and_bottom", "dual"],
    },
};

// ============================================================================
// Launcher / Start Menu Constants (`LAUNCHER.MODE.*`, `VIEW.*`, `SORT.*`, `ICON_SIZE.*`)
// ============================================================================

pub struct LauncherModeConstants {
    pub PANEL: &'static str,
    pub FULLSCREEN: &'static str,
    pub PANEL_ALIASES: &'static [&'static str],
    pub FULLSCREEN_ALIASES: &'static [&'static str],
}

pub struct LauncherViewConstants {
    pub LIST: &'static str,
    pub GRID: &'static str,
    pub LIST_ALIASES: &'static [&'static str],
    pub GRID_ALIASES: &'static [&'static str],
}

pub struct LauncherSortConstants {
    pub ALPHABET: &'static str,
    pub FLAT: &'static str,
    pub ALPHABET_ALIASES: &'static [&'static str],
    pub FLAT_ALIASES: &'static [&'static str],
}

pub struct LauncherIconSizeConstants {
    pub SMALL: &'static str,
    pub MEDIUM: &'static str,
    pub LARGE: &'static str,
    pub SMALL_ALIASES: &'static [&'static str],
    pub MEDIUM_ALIASES: &'static [&'static str],
    pub LARGE_ALIASES: &'static [&'static str],
}

pub struct LauncherConstants {
    pub MODE: LauncherModeConstants,
    pub VIEW: LauncherViewConstants,
    pub SORT: LauncherSortConstants,
    pub ICON_SIZE: LauncherIconSizeConstants,
}

pub const LAUNCHER: LauncherConstants = LauncherConstants {
    MODE: LauncherModeConstants {
        PANEL: "panel",
        FULLSCREEN: "fullscreen",
        PANEL_ALIASES: &["panel", "compact"],
        FULLSCREEN_ALIASES: &["fullscreen", "full"],
    },
    VIEW: LauncherViewConstants {
        LIST: "list",
        GRID: "grid",
        LIST_ALIASES: &["list"],
        GRID_ALIASES: &["grid"],
    },
    SORT: LauncherSortConstants {
        ALPHABET: "alphabet",
        FLAT: "flat",
        ALPHABET_ALIASES: &["alphabet", "alpha", "az"],
        FLAT_ALIASES: &["flat"],
    },
    ICON_SIZE: LauncherIconSizeConstants {
        SMALL: "small",
        MEDIUM: "medium",
        LARGE: "large",
        SMALL_ALIASES: &["small", "sm"],
        MEDIUM_ALIASES: &["medium", "md"],
        LARGE_ALIASES: &["large", "lg"],
    },
};

// ============================================================================
// Theme & Wallpaper Constants (`THEME.MODE.*`, `THEME.NAME.*`, `THEME.WALLPAPER.*`)
// ============================================================================

pub struct ThemeModeConstants {
    pub DARK: &'static str,
    pub LIGHT: &'static str,
    pub DARK_ALIASES: &'static [&'static str],
    pub LIGHT_ALIASES: &'static [&'static str],
}

pub struct ThemeNameConstants {
    pub DARK: &'static str,
    pub LIGHT: &'static str,
}

pub struct ThemeWallpaperConstants {
    pub DEFAULT: &'static str,
    pub PROCEDURAL: &'static str,
    pub PROCEDURAL_ALIASES: &'static [&'static str],
}

pub struct ThemeConstants {
    pub MODE: ThemeModeConstants,
    pub NAME: ThemeNameConstants,
    pub WALLPAPER: ThemeWallpaperConstants,
}

pub const THEME: ThemeConstants = ThemeConstants {
    MODE: ThemeModeConstants {
        DARK: "dark",
        LIGHT: "light",
        DARK_ALIASES: &["dark", "Artan UI Dark"],
        LIGHT_ALIASES: &["light", "Artan UI Light"],
    },
    NAME: ThemeNameConstants {
        DARK: "Artan UI Dark",
        LIGHT: "Artan UI Light",
    },
    WALLPAPER: ThemeWallpaperConstants {
        DEFAULT: "default",
        PROCEDURAL: "procedural",
        PROCEDURAL_ALIASES: &["default", "procedural"],
    },
};

// ============================================================================
// Built-in Application Identifiers, Aliases & Categories (`APPS.ID.*`, `APPS.ALIAS.*`, `APPS.CATEGORY.*`)
// ============================================================================

pub struct AppIdConstants {
    pub TERMINAL: &'static str,
    pub FILE_MANAGER: &'static str,
    pub MONITOR: &'static str,
    pub SETTINGS: &'static str,
    pub UIKIT: &'static str,
    pub DEVICES: &'static str,
    pub INSTALLER: &'static str,
}

pub struct AppAliasConstants {
    pub TERMINAL: &'static [&'static str],
    pub FILE_MANAGER: &'static [&'static str],
    pub MONITOR: &'static [&'static str],
    pub SETTINGS: &'static [&'static str],
    pub UIKIT: &'static [&'static str],
    pub DEVICES: &'static [&'static str],
}

pub struct AppCategoryConstants {
    pub SYSTEM: &'static str,
    pub UTILITIES: &'static str,
    pub APPS: &'static str,
    pub DEVELOPER: &'static str,
    pub HARDWARE: &'static str,
    pub SETTINGS: &'static str,
    pub DIAGNOSTIC: &'static str,
    pub CLI: &'static str,
}

pub struct AppConstants {
    pub ID: AppIdConstants,
    pub ALIAS: AppAliasConstants,
    pub CATEGORY: AppCategoryConstants,
}

pub const APPS: AppConstants = AppConstants {
    ID: AppIdConstants {
        TERMINAL: "artan.terminal",
        FILE_MANAGER: "artan.filemanager",
        MONITOR: "artan.monitor",
        SETTINGS: "artan.settings",
        UIKIT: "artan.uikit",
        DEVICES: "artan.devices",
        INSTALLER: "artan.installer",
    },
    ALIAS: AppAliasConstants {
        TERMINAL: &["artan.terminal", "terminal", "term"],
        FILE_MANAGER: &["artan.filemanager", "filemanager", "files", "fm"],
        MONITOR: &["artan.monitor", "monitor", "sysmon"],
        SETTINGS: &["artan.settings", "settings", "appearance", "wallpaper", "theme"],
        UIKIT: &["artan.uikit", "uikit", "ui", "kit", "components", "demo", "guide", "help", "quickstart", "rehber"],
        DEVICES: &["artan.devices", "devices", "hardware", "drivers"],
    },
    CATEGORY: AppCategoryConstants {
        SYSTEM: "System",
        UTILITIES: "Utilities",
        APPS: "Apps",
        DEVELOPER: "Developer",
        HARDWARE: "Hardware",
        SETTINGS: "Settings",
        DIAGNOSTIC: "Diagnostic",
        CLI: "CLI",
    },
};

// ============================================================================
// Persistent `desktop.cfg` Key Prefixes (`CFG_KEY.*`)
// ============================================================================

pub struct ConfigKeyConstants {
    pub PANEL_MODE: &'static str,
    pub PANEL_FLOATING: &'static str,
    pub DOCK_MODE: &'static str,
    pub DOCK_WIDTH: &'static str,
    pub DOCK_ALIGN: &'static str,
    pub DOCK_ORDER: &'static str,
    pub THEME_MODE: &'static str,
    pub THEME: &'static str,
    pub LAUNCHER_MODE: &'static str,
    pub LAUNCHER_VIEW: &'static str,
    pub LAUNCHER_SORT: &'static str,
    pub LAUNCHER_ICON_SIZE: &'static str,
    pub FX_PANEL_BLUR: &'static str,
    pub FX_PANEL_ALPHA: &'static str,
    pub FX_WINDOW_BLUR: &'static str,
    pub FX_WINDOW_ALPHA: &'static str,
    pub FX_LAUNCHER_BLUR: &'static str,
    pub FX_LAUNCHER_ALPHA: &'static str,
    pub FX_SHADOW: &'static str,
    pub FX_RADIUS: &'static str,
    pub WALLPAPER: &'static str,
}

pub const CFG_KEY: ConfigKeyConstants = ConfigKeyConstants {
    PANEL_MODE: "panel_mode=",
    PANEL_FLOATING: "panel_floating=",
    DOCK_MODE: "dock_mode=",
    DOCK_WIDTH: "dock_width=",
    DOCK_ALIGN: "dock_align=",
    DOCK_ORDER: "dock_order=",
    THEME_MODE: "theme_mode=",
    THEME: "theme=",
    LAUNCHER_MODE: "launcher_mode=",
    LAUNCHER_VIEW: "launcher_view=",
    LAUNCHER_SORT: "launcher_sort=",
    LAUNCHER_ICON_SIZE: "launcher_icon_size=",
    FX_PANEL_BLUR: "fx_panel_blur=",
    FX_PANEL_ALPHA: "fx_panel_alpha=",
    FX_WINDOW_BLUR: "fx_window_blur=",
    FX_WINDOW_ALPHA: "fx_window_alpha=",
    FX_LAUNCHER_BLUR: "fx_launcher_blur=",
    FX_LAUNCHER_ALPHA: "fx_launcher_alpha=",
    FX_SHADOW: "fx_shadow=",
    FX_RADIUS: "fx_radius=",
    WALLPAPER: "wallpaper=",
};
