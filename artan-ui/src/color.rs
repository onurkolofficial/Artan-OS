//! # Artan UI Unified Color, Geometry & Theme System (`artan-ui/src/color.rs`)
//!
//! Pure-integer ARGB32 color primitives, axis-aligned rectangles, [`ThemeMode`]
//! (`Dark` / `Light`), and semantic [`Theme`] palettes shared identically across
//! Ring 0 kernel overlays and Ring 3 `.artapp` applications.

use artan_shared::SharedThemeInfo;

/// System-wide Artan UI color scheme mode (`Dark` vs `Light`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark = 0,
    Light = 1,
}

impl ThemeMode {
    #[inline]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark Theme",
            Self::Light => "Light Theme",
        }
    }
}

/// 32-bit `0xAARRGGBB` straight-alpha color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Color(pub u32);

impl Color {
    pub const TRANSPARENT: Self = Self(0x0000_0000);

    #[inline]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self(((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32))
    }

    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }

    #[inline]
    pub const fn from_rgb24(rgb24: u32) -> Self {
        Self(0xFF00_0000 | (rgb24 & 0x00FF_FFFF))
    }

    #[inline]
    pub const fn to_rgb24(self) -> u32 {
        self.0 & 0x00FF_FFFF
    }

    #[inline]
    pub const fn with_alpha(self, a: u8) -> Self {
        Self(((a as u32) << 24) | (self.0 & 0x00FF_FFFF))
    }

    #[inline]
    pub const fn scale_alpha(self, factor: u8) -> Self {
        let a = ((self.a() as u32 * factor as u32 + 127) / 255) as u8;
        self.with_alpha(a)
    }

    #[inline]
    pub const fn r(self) -> u8 {
        ((self.0 >> 16) & 0xFF) as u8
    }

    #[inline]
    pub const fn g(self) -> u8 {
        ((self.0 >> 8) & 0xFF) as u8
    }

    #[inline]
    pub const fn b(self) -> u8 {
        (self.0 & 0xFF) as u8
    }

    #[inline]
    pub const fn a(self) -> u8 {
        ((self.0 >> 24) & 0xFF) as u8
    }

    /// Linearly mixes `self` toward `other` by factor `t` (`0..=255`), preserving `self`'s alpha.
    #[inline]
    pub const fn mix(self, other: Self, t: u8) -> Self {
        let f = t as u32;
        let inv = 255 - f;
        let nr = (self.r() as u32 * inv + other.r() as u32 * f + 127) / 255;
        let ng = (self.g() as u32 * inv + other.g() as u32 * f + 127) / 255;
        let nb = (self.b() as u32 * inv + other.b() as u32 * f + 127) / 255;
        Self::rgba(nr as u8, ng as u8, nb as u8, self.a())
    }

    #[inline]
    pub const fn lighten(self, amount: u8) -> Self {
        self.mix(Self::rgb(255, 255, 255), amount)
    }

    #[inline]
    pub const fn darken(self, amount: u8) -> Self {
        self.mix(Self::rgb(0, 0, 0), amount)
    }

    /// Scales RGB channel brightness by `num / den`, preserving alpha.
    #[inline]
    pub const fn scale_brightness(self, num: u32, den: u32) -> Self {
        let d = if den == 0 { 1 } else { den };
        let r = (self.r() as u32 * num) / d;
        let g = (self.g() as u32 * num) / d;
        let b = (self.b() as u32 * num) / d;
        Self::rgba(
            if r > 255 { 255 } else { r as u8 },
            if g > 255 { 255 } else { g as u8 },
            if b > 255 { 255 } else { b as u8 },
            self.a(),
        )
    }
}

/// Axis-aligned integer rectangle in local or screen pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    #[inline]
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    #[inline]
    pub const fn right(&self) -> i32 {
        self.x + self.w
    }

    #[inline]
    pub const fn bottom(&self) -> i32 {
        self.y + self.h
    }

    #[inline]
    pub const fn offset(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: self.w,
            h: self.h,
        }
    }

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

    #[inline]
    pub const fn contains(&self, px: i32, py: i32) -> bool {
        self.w > 0
            && self.h > 0
            && px >= self.x
            && px < self.x + self.w
            && py >= self.y
            && py < self.y + self.h
    }

    #[inline]
    pub const fn intersect(self, other: Self) -> Self {
        let x0 = if self.x > other.x { self.x } else { other.x };
        let y0 = if self.y > other.y { self.y } else { other.y };
        let r0 = self.x + self.w;
        let r1 = other.x + other.w;
        let b0 = self.y + self.h;
        let b1 = other.y + other.h;
        let x1 = if r0 < r1 { r0 } else { r1 };
        let y1 = if b0 < b1 { b0 } else { b1 };
        let w = x1 - x0;
        let h = y1 - y0;
        Self {
            x: x0,
            y: y0,
            w: if w > 0 { w } else { 0 },
            h: if h > 0 { h } else { 0 },
        }
    }
}

/// Active Artan UI Light/Dark semantic color palette shared across Ring 0 and Ring 3.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub is_light: bool,
    pub bg: Color,
    pub surface: Color,
    pub surface_alt: Color,
    pub border: Color,
    pub border_focus: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub text_primary: Color,
    pub text_muted: Color,
    pub ok_green: Color,
    pub warn_amber: Color,
    pub danger_red: Color,
    pub shadow_focused: u8,
    pub shadow_unfocused: u8,
    pub launcher_blur: u8,
    pub launcher_alpha: u8,
}

impl Theme {
    pub const fn dark_default() -> Self {
        Self {
            is_light: false,
            bg: Color::rgb(11, 14, 24),
            surface: Color::rgb(22, 27, 42),
            surface_alt: Color::rgb(34, 42, 62),
            border: Color::rgb(66, 78, 104),
            border_focus: Color::rgb(56, 189, 248),
            accent: Color::rgb(56, 189, 248),
            accent_hover: Color::rgb(125, 211, 252),
            text_primary: Color::rgb(241, 245, 252),
            text_muted: Color::rgb(148, 163, 184),
            ok_green: Color::rgb(52, 211, 153),
            warn_amber: Color::rgb(251, 191, 36),
            danger_red: Color::rgb(239, 68, 68),
            shadow_focused: 168,
            shadow_unfocused: 108,
            launcher_blur: 8,
            launcher_alpha: 214,
        }
    }

    pub const fn light_default() -> Self {
        Self {
            is_light: true,
            bg: Color::rgb(250, 252, 255),
            surface: Color::rgb(241, 245, 251),
            surface_alt: Color::rgb(222, 229, 240),
            border: Color::rgb(178, 190, 208),
            border_focus: Color::rgb(37, 99, 235),
            accent: Color::rgb(37, 99, 235),
            accent_hover: Color::rgb(59, 130, 246),
            text_primary: Color::rgb(15, 23, 42),
            text_muted: Color::rgb(100, 116, 139),
            ok_green: Color::rgb(16, 148, 92),
            warn_amber: Color::rgb(217, 119, 6),
            danger_red: Color::rgb(220, 38, 38),
            shadow_focused: 96,
            shadow_unfocused: 60,
            launcher_blur: 8,
            launcher_alpha: 226,
        }
    }

    #[inline]
    pub const fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self::dark_default(),
            ThemeMode::Light => Self::light_default(),
        }
    }

    #[inline]
    pub const fn mode(&self) -> ThemeMode {
        if self.is_light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        }
    }

    pub fn from_shared(info: SharedThemeInfo) -> Self {
        let is_light = info.is_light != 0;
        Self {
            is_light,
            bg: Color::from_rgb24(info.bg),
            surface: Color::from_rgb24(info.surface),
            surface_alt: Color::from_rgb24(info.surface_alt),
            border: Color::from_rgb24(info.border),
            border_focus: Color::from_rgb24(info.border_focus),
            accent: Color::from_rgb24(info.accent),
            accent_hover: Color::from_rgb24(info.accent_hover),
            text_primary: Color::from_rgb24(info.text_primary),
            text_muted: Color::from_rgb24(info.text_muted),
            ok_green: Color::from_rgb24(info.ok_green),
            warn_amber: Color::from_rgb24(info.warn_amber),
            danger_red: Color::from_rgb24(info.danger_red),
            shadow_focused: if is_light { 96 } else { 168 },
            shadow_unfocused: if is_light { 60 } else { 108 },
            launcher_blur: (info.launcher_blur as u8).min(16),
            launcher_alpha: if info.launcher_alpha == 0 {
                214
            } else {
                (info.launcher_alpha as u8).clamp(96, 255)
            },
        }
    }
}
