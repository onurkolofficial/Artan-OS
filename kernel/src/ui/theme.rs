//! # Artan UI Geometry Primitives, Light/Dark Themes & Persistent Appearance (`kernel/src/ui/theme.rs`)
//!
//! Defines:
//! - Shared 2D rectangle geometry (`Rect`).
//! - Selectable [`ThemeMode`] (`Dark` = *Koyu Tema*, `Light` = *Aydınlık Tema*).
//! - Semantic [`ArtanTheme`] palette tokens adapting every panel, window, terminal,
//!   file manager, and popup cleanly between dark smoked glass and bright milk-glass.
//! - Persistent [`DesktopConfig`] stored in `/Data/System/desktop.cfg` (and mirrored to
//!   `/System/ui/Themes/artan-ui.cfg`).

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicU8, Ordering};

use crate::framebuffer::RgbColor;
use crate::fs;
use crate::ui::panel::{PanelMode, DESKTOP_CFG_PATH};

/// Path to the active Artan UI theme descriptor under `/System/ui/Themes`.
pub const ARTAN_THEME_CFG_PATH: &str = "/System/ui/Themes/artan-ui.cfg";

/// Atomic mirror of the active [`ThemeMode`] (`0 = Dark`, `1 = Light`) for lock-free shell queries.
static ACTIVE_THEME_MODE: AtomicU8 = AtomicU8::new(0);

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

/// System-wide color scheme mode (*Koyu Tema* vs *Aydınlık Tema*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark = 0,
    Light = 1,
}

impl ThemeMode {
    /// Parses configuration keys or shell arguments (`dark`/`koyu`, `light`/`aydinlik`/`acik`).
    pub fn from_name(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.eq_ignore_ascii_case("dark")
            || s.eq_ignore_ascii_case("koyu")
            || s.eq_ignore_ascii_case("Artan UI Dark")
        {
            Some(Self::Dark)
        } else if s.eq_ignore_ascii_case("light")
            || s.eq_ignore_ascii_case("aydinlik")
            || s.eq_ignore_ascii_case("acik")
            || s.eq_ignore_ascii_case("Artan UI Light")
        {
            Some(Self::Light)
        } else {
            None
        }
    }

    /// Canonical key written to `/Data/System/desktop.cfg`.
    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }

    /// Human-readable Turkish label.
    pub const fn label_tr(&self) -> &'static str {
        match self {
            Self::Dark => "Koyu Tema",
            Self::Light => "Aydinlik Tema",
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

/// Persistent desktop appearance snapshot stored in `/Data/System/desktop.cfg`.
#[derive(Clone)]
pub struct DesktopConfig {
    pub panel_mode: PanelMode,
    pub panel_floating: bool,
    pub theme_mode: ThemeMode,
    /// `None` = procedural Artan UI backdrop, `Some(path)` = VFS wallpaper image path.
    pub wallpaper_path: Option<String>,
}

impl DesktopConfig {
    /// Loads persistent desktop settings from `/Data/System/desktop.cfg` (falling back to `artan-ui.cfg`).
    pub fn load() -> Self {
        let mut cfg = Self {
            panel_mode: PanelMode::TopOnly,
            panel_floating: true,
            theme_mode: ThemeMode::Dark,
            wallpaper_path: None,
        };

        for path in [ARTAN_THEME_CFG_PATH, DESKTOP_CFG_PATH] {
            if let Ok(bytes) = fs::read_file(path) {
                if let Ok(txt) = core::str::from_utf8(&bytes) {
                    for line in txt.lines() {
                        let t = line.trim();
                        if let Some(v) = t.strip_prefix("panel_mode=") {
                            if let Some(pm) = PanelMode::from_name(v) {
                                cfg.panel_mode = pm;
                            }
                        } else if let Some(v) = t.strip_prefix("panel_floating=") {
                            let f = v.trim();
                            if f.eq_ignore_ascii_case("true")
                                || f == "1"
                                || f.eq_ignore_ascii_case("on")
                            {
                                cfg.panel_floating = true;
                            } else if f.eq_ignore_ascii_case("false")
                                || f == "0"
                                || f.eq_ignore_ascii_case("off")
                            {
                                cfg.panel_floating = false;
                            }
                        } else if let Some(v) = t.strip_prefix("theme_mode=") {
                            if let Some(tm) = ThemeMode::from_name(v) {
                                cfg.theme_mode = tm;
                            }
                        } else if let Some(v) = t.strip_prefix("theme=") {
                            if let Some(tm) = ThemeMode::from_name(v) {
                                cfg.theme_mode = tm;
                            }
                        } else if let Some(v) = t.strip_prefix("wallpaper=") {
                            let w = v.trim();
                            if w.is_empty()
                                || w.eq_ignore_ascii_case("default")
                                || w.eq_ignore_ascii_case("procedural")
                            {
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

    /// Saves `panel_mode`, `theme_mode`, and `wallpaper` to `/Data/System/desktop.cfg`
    /// AND mirrors theme/wallpaper metadata to `/System/ui/Themes/artan-ui.cfg`.
    pub fn save(&self) -> bool {
        let wp_val = self.wallpaper_path.as_deref().unwrap_or("procedural");

        let desktop_payload = format!(
            "panel_mode={}\npanel_floating={}\ntheme_mode={}\nwallpaper={}\n",
            self.panel_mode.as_cfg_str(),
            self.panel_floating,
            self.theme_mode.as_cfg_str(),
            wp_val
        );
        let ok_data = fs::write_file(DESKTOP_CFG_PATH, desktop_payload.as_bytes()).is_ok();

        let theme_payload = match self.theme_mode {
            ThemeMode::Dark => format!(
                "theme=Artan UI Dark\ntheme_mode=dark\naccent=#1F6FEB\nsurface=#141A26\ncanvas=#0A0E16\npanel_mode={}\npanel_floating={}\nwallpaper={}\n",
                self.panel_mode.as_cfg_str(),
                self.panel_floating,
                wp_val
            ),
            ThemeMode::Light => format!(
                "theme=Artan UI Light\ntheme_mode=light\naccent=#0969DA\nsurface=#F0F4FA\ncanvas=#FAFCFF\npanel_mode={}\npanel_floating={}\nwallpaper={}\n",
                self.panel_mode.as_cfg_str(),
                self.panel_floating,
                wp_val
            ),
        };
        let _ = fs::write_file(ARTAN_THEME_CFG_PATH, theme_payload.as_bytes());

        ok_data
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
    pub control_btn_bg: RgbColor,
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

impl ArtanTheme {
    /// Constructs the signature **Artan UI Dark** smoked-glass palette.
    pub const fn dark_preset() -> Self {
        Self {
            mode: ThemeMode::Dark,
            accent: RgbColor::new(31, 111, 235),
            panel_tint: RgbColor::new(13, 18, 28),
            surface: RgbColor::new(20, 26, 38),
            surface_alt: RgbColor::new(36, 48, 68),
            surface_recessed: RgbColor::new(16, 22, 32),
            canvas: RgbColor::new(10, 14, 22),
            border_active: RgbColor::new(88, 156, 255),
            border_inactive: RgbColor::new(56, 68, 88),
            title_inactive: RgbColor::new(28, 36, 50),
            title_inactive_text: RgbColor::new(212, 222, 236),
            control_btn_bg: RgbColor::new(48, 62, 84),
            control_btn_fg: RgbColor::new(240, 246, 255),
            text_primary: RgbColor::new(234, 240, 248),
            text_muted: RgbColor::new(148, 162, 180),
            ok_green: RgbColor::new(72, 204, 102),
            dir_cyan: RgbColor::new(88, 178, 255),
            warn_amber: RgbColor::new(238, 172, 56),
            danger_red: RgbColor::new(198, 56, 70),
            shadow_focused: 150,
            shadow_unfocused: 95,
        }
    }

    /// Constructs the **Artan UI Light** frosted milk-glass palette.
    pub const fn light_preset() -> Self {
        Self {
            mode: ThemeMode::Light,
            accent: RgbColor::new(9, 105, 218),
            panel_tint: RgbColor::new(234, 240, 249),
            surface: RgbColor::new(240, 244, 250),
            surface_alt: RgbColor::new(214, 224, 238),
            surface_recessed: RgbColor::new(224, 232, 243),
            canvas: RgbColor::new(250, 252, 255),
            border_active: RgbColor::new(28, 118, 232),
            border_inactive: RgbColor::new(164, 178, 198),
            title_inactive: RgbColor::new(210, 220, 234),
            title_inactive_text: RgbColor::new(34, 46, 64),
            control_btn_bg: RgbColor::new(190, 204, 222),
            control_btn_fg: RgbColor::new(28, 38, 54),
            text_primary: RgbColor::new(20, 28, 42),
            text_muted: RgbColor::new(86, 100, 120),
            ok_green: RgbColor::new(18, 130, 58),
            dir_cyan: RgbColor::new(9, 105, 218),
            warn_amber: RgbColor::new(176, 98, 6),
            danger_red: RgbColor::new(204, 46, 62),
            shadow_focused: 92,
            shadow_unfocused: 56,
        }
    }

    /// Builds an [`ArtanTheme`] for `mode` and updates the global atomic indicator.
    pub fn for_mode(mode: ThemeMode) -> Self {
        ACTIVE_THEME_MODE.store(mode as u8, Ordering::Relaxed);
        match mode {
            ThemeMode::Dark => Self::dark_preset(),
            ThemeMode::Light => Self::light_preset(),
        }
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
