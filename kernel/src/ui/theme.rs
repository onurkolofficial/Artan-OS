//! # Artan UI Geometry Primitives, Light/Dark Themes & Persistent Appearance (`kernel/src/ui/theme.rs`)
//!
//! Defines:
//! - Shared 2D rectangle geometry (`Rect`).
//! - Selectable [`ThemeMode`] (`Dark` vs `Light`).
//! - Semantic [`ArtanTheme`] palette tokens adapting every panel, window, terminal,
//!   file manager, and popup cleanly between dark smoked glass and bright milk-glass.
//! - Persistent [`DesktopConfig`] stored in `/Data/System/desktop.cfg` (and mirrored to
//!   `/System/ui/Themes/artan-ui.cfg`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering};

use crate::framebuffer::RgbColor;
use crate::fs;
use crate::ui::constants::{matches_any, parse_bool_flag, CFG_KEY, THEME};
use crate::ui::effects::EffectsConfig;
use crate::ui::lifecycle::BuiltinAppKind;
use crate::ui::panel::{
    default_dock_order, format_dock_order, parse_dock_order, DockAlignment, DockDisplayMode,
    DockWidthMode, PanelMode, DESKTOP_CFG_PATH,
};
use crate::ui::start_menu::{
    LauncherConfig, LauncherDisplayMode, LauncherIconSize, LauncherSortMode, LauncherViewMode,
};

/// Path to the active Artan UI theme descriptor under `/System/ui/Themes`.
pub const ARTAN_THEME_CFG_PATH: &str = "/System/ui/Themes/artan-ui.cfg";

/// Atomic mirror of the active [`ThemeMode`] (`0 = Dark`, `1 = Light`) for lock-free shell queries.
static ACTIVE_THEME_MODE: AtomicU8 = AtomicU8::new(0);

/// Parses a `#RRGGBB` or `RRGGBB` hex color string into `0x00RRGGBB` using pure integer math.
pub fn parse_hex_rgb24(raw: &str) -> Option<u32> {
    let s = raw.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    u32::from_str_radix(s, 16).ok().map(|v| v & 0x00FF_FFFF)
}

/// Axis-aligned 2D rectangle in screen or client coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// Creates a new rectangle `(x, y, w, h)`.
    #[inline]
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    /// Exclusive right edge (`x + w`).
    #[inline]
    pub const fn right(&self) -> i32 {
        self.x + self.w
    }

    /// Exclusive bottom edge (`y + h`).
    #[inline]
    pub const fn bottom(&self) -> i32 {
        self.y + self.h
    }

    /// Returns a rectangle inset inward by `(dx, dy)` on each side (clamped to non-negative size).
    #[inline]
    pub const fn inset(&self, dx: i32, dy: i32) -> Self {
        let nw = self.w - dx * 2;
        let nh = self.h - dy * 2;
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: if nw > 0 { nw } else { 0 },
            h: if nh > 0 { nh } else { 0 },
        }
    }

    /// Returns `true` if `(px, py)` lies inside `[x, x + w) x [y, y + h)`.
    #[inline]
    pub const fn contains(&self, px: i32, py: i32) -> bool {
        self.w > 0
            && self.h > 0
            && px >= self.x
            && px < self.x + self.w
            && py >= self.y
            && py < self.y + self.h
    }
}

/// System-wide color scheme mode (`Dark` vs `Light`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark = 0,
    Light = 1,
}

impl ThemeMode {
    /// Parses canonical configuration keys or CLI arguments (`dark`, `light`, `Artan UI Dark/Light`).
    pub fn from_name(raw: &str) -> Option<Self> {
        if matches_any(raw, THEME.MODE.DARK_ALIASES) {
            Some(Self::Dark)
        } else if matches_any(raw, THEME.MODE.LIGHT_ALIASES) {
            Some(Self::Light)
        } else {
            None
        }
    }

    /// Canonical key written to `/Data/System/desktop.cfg`.
    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::Dark => THEME.MODE.DARK,
            Self::Light => THEME.MODE.LIGHT,
        }
    }

    /// Human-readable theme name.
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Dark => "Dark Theme",
            Self::Light => "Light Theme",
        }
    }

    /// Toggles between `Dark` and `Light`.
    pub const fn toggle(&self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

/// Returns the currently active [`ThemeMode`].
pub fn current_theme_mode() -> ThemeMode {
    if ACTIVE_THEME_MODE.load(Ordering::Relaxed) == 1 {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    }
}

/// Default normal-mode system wallpaper path (`/System/ui/Wallpapers/wallpaper_05.jpg`).
pub const DEFAULT_WALLPAPER_PATH: &str = "/System/ui/Wallpapers/wallpaper_05.jpg";

/// Persistent desktop appearance snapshot stored in `/Data/System/desktop.cfg`.
#[derive(Clone)]
pub struct DesktopConfig {
    pub panel_mode: PanelMode,
    pub panel_floating: bool,
    pub dock_mode: DockDisplayMode,
    pub dock_width: DockWidthMode,
    pub dock_align: DockAlignment,
    /// User-chosen left-to-right order of pinned Dockbar icons.
    pub dock_order: Vec<BuiltinAppKind>,
    pub theme_mode: ThemeMode,
    /// Optional user-selected custom accent color (`0x00RRGGBB`). `None` uses theme default.
    pub accent_rgb: Option<u32>,
    /// Start Menu / Launcher layout preferences (Panel/FullScreen, List/Grid, A-Z/Flat, icon size).
    pub launcher: LauncherConfig,
    /// Quick Settings overlay height mode (`true` = full work-area height, `false` = fit content).
    pub qs_fullscreen: bool,
    /// Quick Settings tile grid column count (`1`, `2`, or `3`).
    pub qs_columns: u8,
    /// Show keyboard layout indicator badge inside the panel status capsule (default: `false`).
    pub panel_show_kbd: bool,
    /// Show battery percentage text inside the panel status capsule (default: `true`).
    pub panel_show_battery_pct: bool,
    /// Per-surface frosted-glass blur & opacity settings (Panels, Windows, Launcher).
    pub effects: EffectsConfig,
    /// `None` = procedural Artan UI backdrop, `Some(path)` = VFS wallpaper image path.
    pub wallpaper_path: Option<String>,
}

impl DesktopConfig {
    /// Guaranteed-safe desktop configuration used in Phase 15A Safe Boot Mode (no custom wallpaper, non-floating panel).
    pub fn safe_defaults() -> Self {
        Self {
            panel_mode: PanelMode::BottomOnly,
            panel_floating: false,
            dock_mode: DockDisplayMode::IconOnly,
            dock_width: DockWidthMode::FullWidth,
            dock_align: DockAlignment::Center,
            dock_order: default_dock_order(),
            theme_mode: ThemeMode::Dark,
            accent_rgb: None,
            launcher: LauncherConfig::default(),
            qs_fullscreen: false,
            qs_columns: 2,
            panel_show_kbd: false,
            panel_show_battery_pct: true,
            effects: EffectsConfig {
                blur_radius: 0,
                panel_blur: 0,
                panel_alpha: 245,
                window_blur: 0,
                window_alpha: 245,
                launcher_blur: 0,
                launcher_alpha: 245,
                shadow_spread: 0,
                corner_radius: 10,
            },
            wallpaper_path: None,
        }
    }

    /// Loads persistent desktop settings for the currently active user (`/Artan/Users/<user>/desktop.cfg`),
    /// falling back to system defaults (`/Data/System/desktop.cfg` / `artan-ui.cfg`).
    pub fn load() -> Self {
        let user = crate::security::active_user();
        Self::load_for_user(&user.username)
    }

    /// Loads persistent desktop settings for `username`, inheriting system defaults when unconfigured.
    pub fn load_for_user(username: &str) -> Self {
        let mut cfg = Self {
            panel_mode: PanelMode::TopAndBottom,
            panel_floating: true,
            dock_mode: DockDisplayMode::IconOnly,
            dock_width: DockWidthMode::FullWidth,
            dock_align: DockAlignment::Center,
            dock_order: default_dock_order(),
            theme_mode: ThemeMode::Dark,
            accent_rgb: None,
            launcher: LauncherConfig::default(),
            qs_fullscreen: false,
            qs_columns: 2,
            panel_show_kbd: false,
            panel_show_battery_pct: true,
            effects: EffectsConfig::default(),
            wallpaper_path: if fs::exists(DEFAULT_WALLPAPER_PATH) {
                Some(String::from(DEFAULT_WALLPAPER_PATH))
            } else {
                None
            },
        };

        let user_cfg_path = format!("/Artan/Users/{}/desktop.cfg", username);
        let paths = [ARTAN_THEME_CFG_PATH, DESKTOP_CFG_PATH, user_cfg_path.as_str()];
        for path in paths {
            if let Ok(bytes) = fs::read_file(path) {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    for line in txt.lines() {
                        let t = line.trim();
                        if let Some(v) = t.strip_prefix(CFG_KEY.PANEL_MODE) {
                            if let Some(pm) = PanelMode::from_name(v) {
                                cfg.panel_mode = pm;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.PANEL_FLOATING) {
                            if let Some(f) = parse_bool_flag(v) {
                                cfg.panel_floating = f;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.DOCK_MODE) {
                            if let Some(dm) = DockDisplayMode::from_name(v) {
                                cfg.dock_mode = dm;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.DOCK_WIDTH) {
                            if let Some(dw) = DockWidthMode::from_name(v) {
                                cfg.dock_width = dw;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.DOCK_ALIGN) {
                            if let Some(da) = DockAlignment::from_name(v) {
                                cfg.dock_align = da;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.DOCK_ORDER) {
                            cfg.dock_order = parse_dock_order(v);
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.THEME_MODE) {
                            if let Some(tm) = ThemeMode::from_name(v) {
                                cfg.theme_mode = tm;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.THEME) {
                            if let Some(tm) = ThemeMode::from_name(v) {
                                cfg.theme_mode = tm;
                            }
                        } else if let Some(v) = t.strip_prefix("accent=") {
                            let av = v.trim();
                            if av.eq_ignore_ascii_case("default") || av.is_empty() {
                                cfg.accent_rgb = None;
                            } else if let Some(rgb) = parse_hex_rgb24(av) {
                                cfg.accent_rgb = Some(rgb);
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.LAUNCHER_MODE) {
                            if let Some(m) = LauncherDisplayMode::from_name(v) {
                                cfg.launcher.display = m;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.LAUNCHER_VIEW) {
                            if let Some(vw) = LauncherViewMode::from_name(v) {
                                cfg.launcher.view = vw;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.LAUNCHER_SORT) {
                            if let Some(st) = LauncherSortMode::from_name(v) {
                                cfg.launcher.sort = st;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.LAUNCHER_ICON_SIZE) {
                            if let Some(sz) = LauncherIconSize::from_name(v) {
                                cfg.launcher.icon_size = sz;
                            }
                        } else if let Some(v) = t.strip_prefix("qs_fullscreen=") {
                            if let Some(f) = parse_bool_flag(v) {
                                cfg.qs_fullscreen = f;
                            }
                        } else if let Some(v) = t.strip_prefix("qs_columns=") {
                            if let Ok(n) = v.trim().parse::<u8>() {
                                cfg.qs_columns = n.clamp(1, 3);
                            }
                        } else if let Some(v) = t.strip_prefix("panel_show_kbd=") {
                            if let Some(f) = parse_bool_flag(v) {
                                cfg.panel_show_kbd = f;
                            }
                        } else if let Some(v) = t.strip_prefix("panel_show_battery_pct=") {
                            if let Some(f) = parse_bool_flag(v) {
                                cfg.panel_show_battery_pct = f;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.FX_PANEL_BLUR) {
                            if let Ok(n) = v.trim().parse::<u8>() {
                                cfg.effects.panel_blur = n.min(16);
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.FX_PANEL_ALPHA) {
                            if let Ok(n) = v.trim().parse::<u8>() {
                                cfg.effects.panel_alpha = n.clamp(96, 255);
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.FX_WINDOW_BLUR) {
                            if let Ok(n) = v.trim().parse::<u8>() {
                                cfg.effects.window_blur = n.min(16);
                                cfg.effects.blur_radius = cfg.effects.window_blur;
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.FX_WINDOW_ALPHA) {
                            if let Ok(n) = v.trim().parse::<u8>() {
                                cfg.effects.window_alpha = n.clamp(96, 255);
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.FX_LAUNCHER_BLUR) {
                            if let Ok(n) = v.trim().parse::<u8>() {
                                cfg.effects.launcher_blur = n.min(16);
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.FX_LAUNCHER_ALPHA) {
                            if let Ok(n) = v.trim().parse::<u8>() {
                                cfg.effects.launcher_alpha = n.clamp(96, 255);
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.FX_SHADOW) {
                            if let Ok(n) = v.trim().parse::<u8>() {
                                cfg.effects.shadow_spread = n.min(16);
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.FX_RADIUS) {
                            if let Ok(n) = v.trim().parse::<u8>() {
                                cfg.effects.corner_radius = n.min(16);
                            }
                        } else if let Some(v) = t.strip_prefix(CFG_KEY.WALLPAPER) {
                            let w = v.trim();
                            if w.is_empty() || matches_any(w, THEME.WALLPAPER.PROCEDURAL_ALIASES) {
                                cfg.wallpaper_path = None;
                            } else if fs::read_file(w).is_ok() {
                                cfg.wallpaper_path = Some(String::from(w));
                            }
                        }
                    }
                }
            }
        }
        cfg
    }

    /// Saves preferences for the currently active user (`/Artan/Users/<user>/desktop.cfg`),
    /// and mirrors them to `/Data/System/desktop.cfg` & `/System/ui/Themes/artan-ui.cfg` when Admin.
    pub fn save(&self) -> bool {
        if crate::recovery::is_safe_mode() {
            return false;
        }
        let user = crate::security::active_user();
        self.save_for_user(&user.username)
    }

    /// Saves `panel_mode`, `theme_mode`, and `wallpaper` for `username` (and system defaults if Admin).
    pub fn save_for_user(&self, username: &str) -> bool {
        if crate::recovery::is_safe_mode() {
            return false;
        }
        let wp_val = self.wallpaper_path.as_deref().unwrap_or(THEME.WALLPAPER.PROCEDURAL);
        let accent_val = match self.accent_rgb {
            Some(rgb) => format!("#{:06X}", rgb & 0x00FF_FFFF),
            None => String::from("default"),
        };

        let dock_order_str = format_dock_order(&self.dock_order);
        let fx = self.effects;
        let desktop_payload = format!(
            "panel_mode={}\npanel_floating={}\ndock_mode={}\ndock_width={}\ndock_align={}\ndock_order={}\ntheme_mode={}\naccent={}\nlauncher_mode={}\nlauncher_view={}\nlauncher_sort={}\nlauncher_icon_size={}\nqs_fullscreen={}\nqs_columns={}\npanel_show_kbd={}\npanel_show_battery_pct={}\nfx_panel_blur={}\nfx_panel_alpha={}\nfx_window_blur={}\nfx_window_alpha={}\nfx_launcher_blur={}\nfx_launcher_alpha={}\nfx_shadow={}\nfx_radius={}\nwallpaper={}\n",
            self.panel_mode.as_cfg_str(),
            self.panel_floating,
            self.dock_mode.as_cfg_str(),
            self.dock_width.as_cfg_str(),
            self.dock_align.as_cfg_str(),
            dock_order_str,
            self.theme_mode.as_cfg_str(),
            accent_val,
            self.launcher.display.as_cfg_str(),
            self.launcher.view.as_cfg_str(),
            self.launcher.sort.as_cfg_str(),
            self.launcher.icon_size.as_cfg_str(),
            self.qs_fullscreen,
            self.qs_columns.clamp(1, 3),
            self.panel_show_kbd,
            self.panel_show_battery_pct,
            fx.panel_blur,
            fx.panel_alpha,
            fx.window_blur,
            fx.window_alpha,
            fx.launcher_blur,
            fx.launcher_alpha,
            fx.shadow_spread,
            fx.corner_radius,
            wp_val
        );

        let user_dir = format!("/Artan/Users/{}", username);
        if !fs::dir_exists(&user_dir) {
            let _ = fs::create_dir(&user_dir);
        }
        let user_cfg_path = format!("{}/desktop.cfg", user_dir);
        let ok_user = fs::write_file(&user_cfg_path, desktop_payload.as_bytes()).is_ok();

        let mut ok_sys = false;
        if crate::security::can_write_system() {
            ok_sys = fs::write_file(DESKTOP_CFG_PATH, desktop_payload.as_bytes()).is_ok();

            let theme_payload = match self.theme_mode {
                ThemeMode::Dark => format!(
                    "theme=Artan UI Dark\ntheme_mode=dark\naccent=#1F6FEB\nsurface=#141A26\ncanvas=#0A0E16\npanel_mode={}\npanel_floating={}\ndock_mode={}\ndock_width={}\ndock_align={}\nwallpaper={}\n",
                    self.panel_mode.as_cfg_str(),
                    self.panel_floating,
                    self.dock_mode.as_cfg_str(),
                    self.dock_width.as_cfg_str(),
                    self.dock_align.as_cfg_str(),
                    wp_val
                ),
                ThemeMode::Light => format!(
                    "theme=Artan UI Light\ntheme_mode=light\naccent=#0969DA\nsurface=#F0F4FA\ncanvas=#FAFCFF\npanel_mode={}\npanel_floating={}\ndock_mode={}\ndock_width={}\ndock_align={}\nwallpaper={}\n",
                    self.panel_mode.as_cfg_str(),
                    self.panel_floating,
                    self.dock_mode.as_cfg_str(),
                    self.dock_width.as_cfg_str(),
                    self.dock_align.as_cfg_str(),
                    wp_val
                ),
            };
            let _ = fs::write_file(ARTAN_THEME_CFG_PATH, theme_payload.as_bytes());
        }

        ok_user || ok_sys
    }
}

/// Complete semantic color palette for the Artan UI Desktop Environment.
#[derive(Clone, Copy)]
pub struct ArtanTheme {
    pub mode: ThemeMode,
    pub accent: RgbColor,
    pub panel_tint: RgbColor,
    pub surface: RgbColor,
    pub surface_alt: RgbColor,
    pub surface_recessed: RgbColor,
    pub canvas: RgbColor,
    pub border_active: RgbColor,
    pub border_inactive: RgbColor,
    pub title_inactive: RgbColor,
    pub title_inactive_text: RgbColor,
    #[allow(dead_code)]
    pub control_btn_bg: RgbColor,
    #[allow(dead_code)]
    pub control_btn_fg: RgbColor,
    pub text_primary: RgbColor,
    pub text_muted: RgbColor,
    pub ok_green: RgbColor,
    pub dir_cyan: RgbColor,
    pub warn_amber: RgbColor,
    pub danger_red: RgbColor,
    pub shadow_focused: u8,
    pub shadow_unfocused: u8,
}

/// Converts an [`artan_ui::Color`] into a kernel [`RgbColor`].
#[inline]
const fn ui_rgb(c: artan_ui::Color) -> RgbColor {
    RgbColor::new(c.r(), c.g(), c.b())
}

impl ArtanTheme {
    /// Constructs an [`ArtanTheme`] directly from the unified [`artan_ui::Theme`] palette
    /// so Ring 0 shell surfaces and Ring 3 `.artapp` applications always share one single source of truth.
    const fn from_ui_theme(t: artan_ui::Theme) -> Self {
        if t.is_light {
            Self {
                mode: ThemeMode::Light,
                accent: ui_rgb(t.accent),
                panel_tint: RgbColor::new(224, 230, 240),
                surface: ui_rgb(t.surface),
                surface_alt: ui_rgb(t.surface_alt),
                surface_recessed: RgbColor::new(230, 236, 246),
                canvas: ui_rgb(t.bg),
                border_active: ui_rgb(t.border_focus),
                border_inactive: ui_rgb(t.border),
                title_inactive: RgbColor::new(226, 232, 242),
                title_inactive_text: RgbColor::new(51, 65, 85),
                control_btn_bg: RgbColor::new(206, 216, 230),
                control_btn_fg: RgbColor::new(30, 41, 59),
                text_primary: ui_rgb(t.text_primary),
                text_muted: ui_rgb(t.text_muted),
                ok_green: ui_rgb(t.ok_green),
                dir_cyan: ui_rgb(t.accent),
                warn_amber: ui_rgb(t.warn_amber),
                danger_red: ui_rgb(t.danger_red),
                shadow_focused: t.shadow_focused,
                shadow_unfocused: t.shadow_unfocused,
            }
        } else {
            Self {
                mode: ThemeMode::Dark,
                accent: ui_rgb(t.accent),
                panel_tint: RgbColor::new(16, 20, 32),
                surface: ui_rgb(t.surface),
                surface_alt: ui_rgb(t.surface_alt),
                surface_recessed: RgbColor::new(15, 19, 30),
                canvas: ui_rgb(t.bg),
                border_active: ui_rgb(t.border_focus),
                border_inactive: ui_rgb(t.border),
                title_inactive: RgbColor::new(18, 22, 35),
                title_inactive_text: RgbColor::new(186, 198, 218),
                control_btn_bg: RgbColor::new(40, 48, 70),
                control_btn_fg: RgbColor::new(226, 234, 248),
                text_primary: ui_rgb(t.text_primary),
                text_muted: ui_rgb(t.text_muted),
                ok_green: ui_rgb(t.ok_green),
                dir_cyan: ui_rgb(t.accent),
                warn_amber: ui_rgb(t.warn_amber),
                danger_red: ui_rgb(t.danger_red),
                shadow_focused: t.shadow_focused,
                shadow_unfocused: t.shadow_unfocused,
            }
        }
    }

    /// Constructs the signature **Artan UI Dark** obsidian-indigo frosted-glass palette (`#38BDF8` accent).
    pub const fn dark_preset() -> Self {
        Self::from_ui_theme(artan_ui::Theme::dark_default())
    }

    /// Constructs the **Artan UI Light** frosted silver-glass palette (`#2563EB` accent).
    pub const fn light_preset() -> Self {
        Self::from_ui_theme(artan_ui::Theme::light_default())
    }

    /// Builds an [`ArtanTheme`] for `mode` and updates the global atomic indicator.
    pub fn for_mode(mode: ThemeMode) -> Self {
        Self::for_mode_with_accent(mode, None)
    }

    /// Builds an [`ArtanTheme`] for `mode` with an optional custom accent color (`0x00RRGGBB`).
    pub fn for_mode_with_accent(mode: ThemeMode, accent: Option<u32>) -> Self {
        ACTIVE_THEME_MODE.store(mode as u8, Ordering::Relaxed);
        let mut t = match mode {
            ThemeMode::Dark => Self::dark_preset(),
            ThemeMode::Light => Self::light_preset(),
        };
        if let Some(rgb) = accent {
            let c = RgbColor::new(
                ((rgb >> 16) & 0xFF) as u8,
                ((rgb >> 8) & 0xFF) as u8,
                (rgb & 0xFF) as u8,
            );
            t.accent = c;
            t.border_active = c;
            t.dir_cyan = c;
        }
        t
    }

    /// Returns `true` when [`ThemeMode::Light`] is active.
    #[inline]
    pub const fn is_light(&self) -> bool {
        matches!(self.mode, ThemeMode::Light)
    }
}

/// Scales an RGB color's brightness by `num / den`.
#[inline]
pub fn scale_color(c: RgbColor, num: u32, den: u32) -> RgbColor {
    let r = (((c.0 >> 16) & 0xFF) * num / den).min(255) as u8;
    let g = (((c.0 >> 8) & 0xFF) * num / den).min(255) as u8;
    let b = ((c.0 & 0xFF) * num / den).min(255) as u8;
    RgbColor::new(r, g, b)
}
