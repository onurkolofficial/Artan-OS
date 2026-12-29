use alloc::format;

use libartan::settings::AppSettings;
use libartan_ui::{Color, Theme};

const APP_ID: &str = "artan.terminal";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorStyle {
    Bar = 0,
    Block = 1,
    Underline = 2,
}

impl CursorStyle {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Block,
            2 => Self::Underline,
            _ => Self::Bar,
        }
    }

    pub fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorPreset {
    Artan = 0,
    Matrix = 1,
    Amber = 2,
    Nord = 3,
    Dracula = 4,
    Solarized = 5,
}

impl ColorPreset {
    pub const COUNT: usize = 6;

    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Matrix,
            2 => Self::Amber,
            3 => Self::Nord,
            4 => Self::Dracula,
            5 => Self::Solarized,
            _ => Self::Artan,
        }
    }

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Artan => "Artan",
            Self::Matrix => "Matrix",
            Self::Amber => "Amber",
            Self::Nord => "Nord",
            Self::Dracula => "Dracula",
            Self::Solarized => "Solarized",
        }
    }

    /// Preview swatch triple `(bg_rgb, prompt_rgb, text_rgb)` for preset cards.
    pub fn preview_rgb(self, theme: &Theme) -> (u32, u32, u32) {
        match self {
            Self::Artan => (
                theme.bg.0 & 0x00FF_FFFF,
                theme.accent.0 & 0x00FF_FFFF,
                theme.text_primary.0 & 0x00FF_FFFF,
            ),
            Self::Matrix => (0x06130C, 0x10B981, 0x34D399),
            Self::Amber => (0x140F08, 0xF59E0B, 0xFDE68A),
            Self::Nord => (0x1B222D, 0x88C0D0, 0xE5E9F0),
            Self::Dracula => (0x191A26, 0xBD93F9, 0xF8F8F2),
            Self::Solarized => (0x002B36, 0x2AA198, 0xEEE8D5),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BgOpacity {
    Glass = 0,
    Frosted = 1,
    Solid = 2,
}

impl BgOpacity {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Frosted,
            2 => Self::Solid,
            _ => Self::Glass,
        }
    }

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn alpha(self, is_light: bool) -> u8 {
        match (self, is_light) {
            (Self::Glass, true) => 145,
            (Self::Glass, false) => 104,
            (Self::Frosted, true) => 200,
            (Self::Frosted, false) => 176,
            (Self::Solid, _) => 242,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ResolvedTermColors {
    pub bg: Color,
    pub text: Color,
    pub prompt: Color,
    pub admin_prompt: Color,
    pub ok: Color,
    pub warn: Color,
    pub selection: Color,
    pub border: Color,
}

#[derive(Debug, Clone)]
pub struct TermSettings {
    pub font_px: i32,
    pub cursor_style: CursorStyle,
    pub cursor_blink: bool,
    pub short_path: bool,
    pub max_lines: usize,
    pub copy_on_select: bool,
    pub auto_scroll: bool,
    pub preset: ColorPreset,
    pub bg_opacity: BgOpacity,
    pub custom_text: Option<u32>,
    pub custom_prompt: Option<u32>,
    pub custom_admin_prompt: Option<u32>,
    pub custom_selection: Option<u32>,
    pub custom_bg: Option<u32>,
}

impl TermSettings {
    pub fn defaults() -> Self {
        Self {
            font_px: 16,
            cursor_style: CursorStyle::Bar,
            cursor_blink: true,
            short_path: false,
            max_lines: 500,
            copy_on_select: false,
            auto_scroll: true,
            preset: ColorPreset::Artan,
            bg_opacity: BgOpacity::Glass,
            custom_text: None,
            custom_prompt: None,
            custom_admin_prompt: None,
            custom_selection: None,
            custom_bg: None,
        }
    }

    pub fn line_h(&self) -> i32 {
        (self.font_px + 4).clamp(16, 28)
    }

    pub fn font_idx(&self) -> usize {
        match self.font_px {
            ..=14 => 0,
            15..=16 => 1,
            17..=18 => 2,
            _ => 3,
        }
    }

    pub fn set_font_idx(&mut self, idx: usize) {
        self.font_px = match idx {
            0 => 14,
            1 => 16,
            2 => 18,
            _ => 20,
        };
    }

    pub fn scrollback_idx(&self) -> usize {
        match self.max_lines {
            ..=300 => 0,
            301..=700 => 1,
            _ => 2,
        }
    }

    pub fn set_scrollback_idx(&mut self, idx: usize) {
        self.max_lines = match idx {
            0 => 250,
            1 => 500,
            _ => 1000,
        };
    }

    pub fn select_preset(&mut self, preset: ColorPreset) {
        self.preset = preset;
        self.custom_text = None;
        self.custom_prompt = None;
        self.custom_admin_prompt = None;
        self.custom_selection = None;
        self.custom_bg = None;
    }

    pub fn reset_defaults(&mut self) {
        *self = Self::defaults();
    }

    pub fn resolve_colors(&self, theme: &Theme) -> ResolvedTermColors {
        let is_light_base = theme.is_light && self.preset == ColorPreset::Artan && self.custom_bg.is_none();
        let alpha = self.bg_opacity.alpha(is_light_base);

        let (base_bg, base_text, base_prompt, base_admin, base_ok, base_warn, base_sel, base_border) =
            match self.preset {
                ColorPreset::Artan => (
                    if theme.is_light {
                        Color::rgb(255, 255, 255)
                    } else {
                        theme.bg
                    },
                    theme.text_primary,
                    theme.accent,
                    Color::rgb(245, 158, 11),
                    theme.ok_green,
                    theme.warn_amber,
                    theme.accent,
                    if theme.is_light {
                        theme.border.with_alpha(72)
                    } else {
                        Color::rgba(255, 255, 255, 26)
                    },
                ),
                ColorPreset::Matrix => (
                    Color::rgb(6, 19, 12),
                    Color::rgb(167, 243, 208),
                    Color::rgb(16, 185, 129),
                    Color::rgb(248, 113, 113),
                    Color::rgb(52, 211, 153),
                    Color::rgb(251, 191, 36),
                    Color::rgb(16, 185, 129),
                    Color::rgba(52, 211, 153, 46),
                ),
                ColorPreset::Amber => (
                    Color::rgb(20, 15, 8),
                    Color::rgb(254, 243, 199),
                    Color::rgb(245, 158, 11),
                    Color::rgb(239, 68, 68),
                    Color::rgb(132, 204, 22),
                    Color::rgb(251, 146, 60),
                    Color::rgb(245, 158, 11),
                    Color::rgba(245, 158, 11, 48),
                ),
                ColorPreset::Nord => (
                    Color::rgb(27, 34, 45),
                    Color::rgb(229, 233, 240),
                    Color::rgb(136, 192, 208),
                    Color::rgb(208, 135, 112),
                    Color::rgb(163, 190, 140),
                    Color::rgb(235, 203, 139),
                    Color::rgb(94, 129, 172),
                    Color::rgba(136, 192, 208, 42),
                ),
                ColorPreset::Dracula => (
                    Color::rgb(25, 26, 38),
                    Color::rgb(248, 248, 242),
                    Color::rgb(189, 147, 249),
                    Color::rgb(255, 85, 85),
                    Color::rgb(80, 250, 123),
                    Color::rgb(255, 184, 108),
                    Color::rgb(139, 233, 253),
                    Color::rgba(189, 147, 249, 44),
                ),
                ColorPreset::Solarized => (
                    Color::rgb(0, 43, 54),
                    Color::rgb(238, 232, 213),
                    Color::rgb(42, 161, 152),
                    Color::rgb(220, 50, 47),
                    Color::rgb(133, 153, 0),
                    Color::rgb(181, 137, 0),
                    Color::rgb(38, 139, 210),
                    Color::rgba(42, 161, 152, 46),
                ),
            };

        let bg = self
            .custom_bg
            .map(Color::from_rgb24)
            .unwrap_or(base_bg)
            .with_alpha(alpha);
        let text = self.custom_text.map(Color::from_rgb24).unwrap_or(base_text);
        let prompt = self
            .custom_prompt
            .map(Color::from_rgb24)
            .unwrap_or(base_prompt);
        let admin_prompt = self
            .custom_admin_prompt
            .map(Color::from_rgb24)
            .unwrap_or(base_admin);
        let selection = self
            .custom_selection
            .map(Color::from_rgb24)
            .unwrap_or(base_sel)
            .with_alpha(108);

        ResolvedTermColors {
            bg,
            text,
            prompt,
            admin_prompt,
            ok: base_ok,
            warn: base_warn,
            selection,
            border: base_border,
        }
    }

    pub fn load() -> Self {
        let cfg = AppSettings::load(APP_ID);
        let mut s = Self::defaults();
        let fp = cfg.get_i32("font_px", 16);
        s.font_px = match fp {
            ..=14 => 14,
            15..=16 => 16,
            17..=18 => 18,
            _ => 20,
        };
        s.cursor_style = CursorStyle::from_idx(cfg.get_i32("cursor_style", 0).max(0) as usize);
        s.cursor_blink = cfg.get_bool("cursor_blink", true);
        s.short_path = cfg.get_bool("short_path", false);
        let ml = cfg.get_i32("max_lines", 500).clamp(250, 1000) as usize;
        s.max_lines = ml;
        s.copy_on_select = cfg.get_bool("copy_on_select", false);
        s.auto_scroll = cfg.get_bool("auto_scroll", true);
        s.preset = ColorPreset::from_idx(cfg.get_i32("preset", 0).max(0) as usize);
        s.bg_opacity = BgOpacity::from_idx(cfg.get_i32("bg_opacity", 0).max(0) as usize);
        s.custom_text = cfg.get("custom_text").and_then(parse_hex_rgb24);
        s.custom_prompt = cfg.get("custom_prompt").and_then(parse_hex_rgb24);
        s.custom_admin_prompt = cfg.get("custom_admin_prompt").and_then(parse_hex_rgb24);
        s.custom_selection = cfg.get("custom_selection").and_then(parse_hex_rgb24);
        s.custom_bg = cfg.get("custom_bg").and_then(parse_hex_rgb24);
        s
    }

    pub fn save(&self) {
        let mut cfg = AppSettings::load(APP_ID);
        cfg.set("font_px", format!("{}", self.font_px));
        cfg.set("cursor_style", format!("{}", self.cursor_style.idx()));
        cfg.set("cursor_blink", if self.cursor_blink { "true" } else { "false" });
        cfg.set("short_path", if self.short_path { "true" } else { "false" });
        cfg.set("max_lines", format!("{}", self.max_lines));
        cfg.set("copy_on_select", if self.copy_on_select { "true" } else { "false" });
        cfg.set("auto_scroll", if self.auto_scroll { "true" } else { "false" });
        cfg.set("preset", format!("{}", self.preset.idx()));
        cfg.set("bg_opacity", format!("{}", self.bg_opacity.idx()));
        set_opt_hex(&mut cfg, "custom_text", self.custom_text);
        set_opt_hex(&mut cfg, "custom_prompt", self.custom_prompt);
        set_opt_hex(&mut cfg, "custom_admin_prompt", self.custom_admin_prompt);
        set_opt_hex(&mut cfg, "custom_selection", self.custom_selection);
        set_opt_hex(&mut cfg, "custom_bg", self.custom_bg);
        let _ = cfg.save();
    }
}

fn parse_hex_rgb24(raw: &str) -> Option<u32> {
    let clean = raw.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    u32::from_str_radix(clean, 16).ok().map(|v| v & 0x00FF_FFFF)
}

fn set_opt_hex(cfg: &mut AppSettings, key: &str, val: Option<u32>) {
    match val {
        Some(rgb) => cfg.set(key, format!("{:06X}", rgb & 0x00FF_FFFF)),
        None => cfg.set(key, ""),
    }
}
