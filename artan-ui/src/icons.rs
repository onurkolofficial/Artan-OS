//! # Artan UI Unified Theme-Aware Icon Pack (`artan-ui/src/icons.rs`)
//!
//! Single source of truth for semantic Artan UI iconography (`IconId`) shared by
//! Ring 0 kernel surfaces and Ring 3 `.artapp` applications. Renders via
//! `UiPainter::draw_named_icon` (the 232-icon `/System/ui/Icons/*.png` vector pack
//! in Ring 0) with a crisp pure-integer procedural fallback available everywhere.

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;

/// Semantic icons included in the Artan UI Theme-Aware Icon Pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconId {
    ArtanLogo,
    Terminal,
    FileManager,
    SystemMonitor,
    Settings,
    UiKit,
    DeviceManager,
    Folder,
    FileText,
    FileBinary,
    FileImage,
    FileVideo,
    Capture,
    Notes,
    PowerOff,
    Reboot,
    Lock,
    User,
    ShieldAdmin,
    Network,
    Wifi,
    Audio,
    AudioMuted,
    Bluetooth,
    Battery,
    Display,
    Cpu,
    Disk,
    Keyboard,
    Info,
    Warning,
    Error,
    Question,
    Calculator,
    Installer,
    Home,
    Search,
    Trash,
    Sun,
    Moon,
    Clock,
    Package,
    Download,
    FilePdf,
    FileCode,
    FileDoc,
    FileSheet,
    WifiOff,
    BluetoothOff,
    BatteryCharging,
    Gpu,
    Usb,
    CheckCircle,
    LogOut,
    UserSwitch,
    Sliders,
    Palette,
    Font,
    Globe,
    Bell,
    Rocket,
    Mouse,
    Touchpad,
}

#[inline]
const fn sc(origin: i32, coord: i32, size: i32) -> i32 {
    origin + (coord * size + 8) / 16
}

#[inline]
const fn sd(delta: i32, size: i32) -> i32 {
    let v = (delta * size + 8) / 16;
    if v < 1 { 1 } else { v }
}

#[inline]
const fn scale_alpha(alpha: u8, num: u16, den: u16) -> u8 {
    (((alpha as u16) * num) / den) as u8
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn icon_rect<P: UiPainter>(
    painter: &mut P,
    ox: i32,
    oy: i32,
    sz: i32,
    rx: i32,
    ry: i32,
    rw: i32,
    rh: i32,
    rad: i32,
    col: Color,
    alpha: u8,
) {
    let r = Rect::new(sc(ox, rx, sz), sc(oy, ry, sz), sd(rw, sz), sd(rh, sz));
    let c = col.with_alpha(alpha);
    if rad > 0 {
        painter.fill_rounded_rect(r, ((rad * sz) / 16).max(1), c);
    } else {
        painter.fill_rect(r, c);
    }
}

/// Resolves the canonical `/System/ui/Icons/<name>.png` asset name and theme tint for `id`.
pub fn icon_asset_spec(theme: &Theme, id: IconId) -> (&'static str, Option<Color>) {
    let white = Color::rgb(255, 255, 255);
    let fg = theme.text_primary;
    let muted = theme.text_muted;
    let accent = theme.accent;
    let green = theme.ok_green;
    let amber = theme.warn_amber;
    let red = theme.danger_red;
    let folder_gold = if theme.is_light {
        Color::rgb(218, 148, 22)
    } else {
        Color::rgb(242, 184, 58)
    };
    let purple = if theme.is_light {
        Color::rgb(124, 58, 212)
    } else {
        Color::rgb(166, 112, 246)
    };
    let teal = if theme.is_light {
        Color::rgb(12, 134, 148)
    } else {
        Color::rgb(42, 198, 212)
    };

    match id {
        IconId::ArtanLogo => ("artan", Some(accent)),
        IconId::Terminal => ("tile_terminal", None),
        IconId::FileManager => ("tile_filemanager", None),
        IconId::SystemMonitor => ("tile_monitor", None),
        IconId::Settings => ("tile_settings", None),
        IconId::UiKit => ("tile_uikit", None),
        IconId::DeviceManager => ("tile_devices", None),
        IconId::Notes => ("tile_notes", None),
        IconId::Calculator => ("tile_calculator", None),
        IconId::Installer => ("tile_installer", None),
        IconId::Folder => ("folder", Some(folder_gold)),
        IconId::FileText => ("file_text", None),
        IconId::FileBinary => ("package", Some(green)),
        IconId::FileImage => ("image", Some(teal)),
        IconId::FileVideo => ("video", Some(purple)),
        IconId::Capture => ("camera", Some(accent)),
        IconId::FilePdf => ("file_pdf", None),
        IconId::FileCode => ("file_code", None),
        IconId::FileDoc => ("file_doc", None),
        IconId::FileSheet => ("file_sheet", None),
        IconId::PowerOff => ("power", Some(white)),
        IconId::Reboot => ("refresh", Some(fg)),
        IconId::Lock => ("lock", Some(fg)),
        IconId::User => ("user", Some(accent)),
        IconId::ShieldAdmin => ("shield_key", Some(amber)),
        IconId::Network => ("ethernet", Some(accent)),
        IconId::Wifi => ("wifi", Some(fg)),
        IconId::WifiOff => ("wifi_off", Some(muted)),
        IconId::Audio => ("volume_high", Some(fg)),
        IconId::AudioMuted => ("volume_mute", Some(red)),
        IconId::Bluetooth => ("bluetooth", Some(accent)),
        IconId::BluetoothOff => ("bluetooth_off", Some(muted)),
        IconId::Battery => ("battery", Some(green)),
        IconId::BatteryCharging => ("battery_charging", Some(green)),
        IconId::Display => ("display", Some(accent)),
        IconId::Cpu => ("cpu", Some(accent)),
        IconId::Disk => ("harddrive", Some(accent)),
        IconId::Keyboard => ("keyboard", Some(fg)),
        IconId::Info => ("info", Some(accent)),
        IconId::Warning => ("alert_triangle", Some(amber)),
        IconId::Error => ("alert_circle", Some(red)),
        IconId::Question => ("help", Some(purple)),
        IconId::Home => ("home", Some(fg)),
        IconId::Search => ("search", Some(muted)),
        IconId::Trash => ("trash", Some(red)),
        IconId::Sun => ("sun", Some(amber)),
        IconId::Moon => ("moon", Some(accent)),
        IconId::Clock => ("clock", Some(accent)),
        IconId::Package => ("package", Some(accent)),
        IconId::Download => ("download", Some(teal)),
        IconId::Gpu => ("gpu", Some(accent)),
        IconId::Usb => ("usb", Some(fg)),
        IconId::CheckCircle => ("check_circle", Some(green)),
        IconId::LogOut => ("log_out", Some(fg)),
        IconId::UserSwitch => ("user_switch", Some(accent)),
        IconId::Sliders => ("sliders", Some(accent)),
        IconId::Palette => ("palette", Some(purple)),
        IconId::Font => ("font", Some(fg)),
        IconId::Globe => ("globe", Some(accent)),
        IconId::Bell => ("bell", Some(amber)),
        IconId::Rocket => ("rocket", Some(accent)),
        IconId::Mouse => ("mouse", Some(accent)),
        IconId::Touchpad => ("touchpad", Some(accent)),
    }
}

/// Renders a theme-aware Artan UI icon onto any [`UiPainter`] (Ring 0 or Ring 3).
pub fn draw_icon<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    id: IconId,
    x: i32,
    y: i32,
    size: i32,
    alpha: u8,
) {
    if size <= 4 || alpha == 0 {
        return;
    }

    let (svg_name, tint) = icon_asset_spec(theme, id);
    if painter.draw_named_icon(svg_name, x, y, size, tint, alpha) {
        return;
    }

    let white = Color::rgb(255, 255, 255);
    let fg = theme.text_primary;
    let muted = theme.text_muted;
    let accent = theme.accent;
    let green = theme.ok_green;
    let amber = theme.warn_amber;
    let red = theme.danger_red;
    let badge_dark = if theme.is_light {
        Color::rgb(28, 38, 56)
    } else {
        Color::rgb(14, 22, 36)
    };
    let folder_gold = if theme.is_light {
        Color::rgb(218, 148, 22)
    } else {
        Color::rgb(242, 184, 58)
    };
    let folder_top = if theme.is_light {
        Color::rgb(190, 122, 12)
    } else {
        Color::rgb(214, 152, 34)
    };
    let purple = if theme.is_light {
        Color::rgb(124, 58, 212)
    } else {
        Color::rgb(166, 112, 246)
    };
    let teal = if theme.is_light {
        Color::rgb(12, 134, 148)
    } else {
        Color::rgb(42, 198, 212)
    };

    match id {
        IconId::ArtanLogo => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, accent, alpha);
            icon_rect(painter, x, y, size, 7, 3, 2, 2, 0, white, alpha);
            icon_rect(painter, x, y, size, 5, 5, 2, 4, 0, white, alpha);
            icon_rect(painter, x, y, size, 9, 5, 2, 4, 0, white, alpha);
            icon_rect(painter, x, y, size, 4, 9, 8, 2, 0, white, alpha);
            icon_rect(painter, x, y, size, 4, 11, 2, 2, 0, white, alpha);
            icon_rect(painter, x, y, size, 10, 11, 2, 2, 0, white, alpha);
        }
        IconId::Terminal => {
            icon_rect(painter, x, y, size, 1, 2, 14, 12, 3, badge_dark, alpha);
            icon_rect(painter, x, y, size, 2, 3, 12, 2, 0, accent, alpha);
            icon_rect(painter, x, y, size, 3, 7, 2, 1, 0, green, alpha);
            icon_rect(painter, x, y, size, 5, 8, 2, 1, 0, green, alpha);
            icon_rect(painter, x, y, size, 3, 9, 2, 1, 0, green, alpha);
            icon_rect(painter, x, y, size, 8, 10, 4, 2, 0, white, alpha);
        }
        IconId::FileManager | IconId::Folder => {
            icon_rect(painter, x, y, size, 1, 3, 6, 3, 1, folder_top, alpha);
            icon_rect(painter, x, y, size, 1, 5, 14, 9, 2, folder_gold, alpha);
            icon_rect(painter, x, y, size, 2, 7, 12, 1, 0, white, alpha / 3);
        }
        IconId::SystemMonitor => {
            icon_rect(painter, x, y, size, 1, 2, 14, 12, 3, badge_dark, alpha);
            icon_rect(painter, x, y, size, 3, 9, 2, 3, 0, accent, alpha);
            icon_rect(painter, x, y, size, 6, 6, 2, 6, 0, green, alpha);
            icon_rect(painter, x, y, size, 9, 4, 2, 8, 0, amber, alpha);
            icon_rect(painter, x, y, size, 12, 7, 2, 5, 0, accent, alpha);
        }
        IconId::Settings => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, purple, alpha);
            icon_rect(painter, x, y, size, 3, 5, 10, 2, 1, white, scale_alpha(alpha, 2, 3));
            icon_rect(painter, x, y, size, 9, 4, 3, 4, 1, white, alpha);
            icon_rect(painter, x, y, size, 3, 10, 10, 2, 1, white, scale_alpha(alpha, 2, 3));
            icon_rect(painter, x, y, size, 4, 9, 3, 4, 1, white, alpha);
        }
        IconId::UiKit => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, teal, alpha);
            icon_rect(painter, x, y, size, 3, 3, 4, 4, 1, white, alpha);
            icon_rect(painter, x, y, size, 9, 3, 4, 4, 1, white, scale_alpha(alpha, 3, 4));
            icon_rect(painter, x, y, size, 3, 9, 10, 4, 1, white, alpha);
        }
        IconId::DeviceManager | IconId::Cpu => {
            icon_rect(painter, x, y, size, 4, 4, 8, 8, 2, accent, alpha);
            icon_rect(painter, x, y, size, 6, 6, 4, 4, 1, white, alpha);
            for p in [5, 8, 11] {
                icon_rect(painter, x, y, size, p, 1, 1, 3, 0, accent, alpha);
                icon_rect(painter, x, y, size, p, 12, 1, 3, 0, accent, alpha);
                icon_rect(painter, x, y, size, 1, p, 3, 1, 0, accent, alpha);
                icon_rect(painter, x, y, size, 12, p, 3, 1, 0, accent, alpha);
            }
        }
        IconId::FileText => {
            icon_rect(painter, x, y, size, 3, 1, 10, 14, 2, theme.surface_alt, alpha);
            icon_rect(painter, x, y, size, 10, 1, 3, 3, 0, accent, alpha);
            icon_rect(painter, x, y, size, 5, 5, 6, 1, 0, fg, alpha);
            icon_rect(painter, x, y, size, 5, 8, 6, 1, 0, muted, alpha);
            icon_rect(painter, x, y, size, 5, 11, 4, 1, 0, muted, alpha);
        }
        IconId::FileBinary => {
            icon_rect(painter, x, y, size, 2, 2, 12, 12, 3, green, alpha);
            icon_rect(painter, x, y, size, 5, 5, 2, 6, 0, white, alpha);
            icon_rect(painter, x, y, size, 9, 5, 2, 2, 0, white, alpha);
            icon_rect(painter, x, y, size, 9, 9, 2, 2, 0, white, alpha);
        }
        IconId::FileImage => {
            icon_rect(painter, x, y, size, 1, 2, 14, 12, 2, teal, alpha);
            icon_rect(painter, x, y, size, 10, 4, 3, 3, 1, amber, alpha);
            icon_rect(painter, x, y, size, 3, 9, 4, 3, 0, white, alpha);
            icon_rect(painter, x, y, size, 6, 7, 5, 5, 0, white, scale_alpha(alpha, 4, 5));
        }
        IconId::Notes => {
            icon_rect(painter, x, y, size, 2, 1, 12, 14, 2, amber, alpha);
            icon_rect(painter, x, y, size, 4, 5, 8, 1, 0, badge_dark, alpha);
            icon_rect(painter, x, y, size, 4, 8, 8, 1, 0, badge_dark, alpha);
            icon_rect(painter, x, y, size, 4, 11, 5, 1, 0, badge_dark, alpha);
        }
        IconId::PowerOff => {
            icon_rect(painter, x, y, size, 3, 4, 10, 10, 4, red, alpha);
            icon_rect(painter, x, y, size, 5, 6, 6, 6, 3, theme.surface, alpha);
            icon_rect(painter, x, y, size, 7, 2, 2, 7, 1, white, alpha);
        }
        IconId::Reboot => {
            icon_rect(painter, x, y, size, 2, 3, 12, 10, 4, accent, alpha);
            icon_rect(painter, x, y, size, 5, 6, 6, 4, 2, theme.surface, alpha);
            icon_rect(painter, x, y, size, 11, 2, 3, 4, 0, white, alpha);
        }
        IconId::Lock => {
            icon_rect(painter, x, y, size, 5, 2, 6, 5, 2, accent, alpha);
            icon_rect(painter, x, y, size, 7, 4, 2, 3, 0, theme.surface, alpha);
            icon_rect(painter, x, y, size, 3, 7, 10, 7, 2, accent, alpha);
            icon_rect(painter, x, y, size, 7, 9, 2, 3, 0, white, alpha);
        }
        IconId::User => {
            icon_rect(painter, x, y, size, 5, 2, 6, 5, 3, accent, alpha);
            icon_rect(painter, x, y, size, 2, 9, 12, 5, 3, accent, alpha);
        }
        IconId::ShieldAdmin => {
            icon_rect(painter, x, y, size, 3, 2, 10, 8, 2, amber, alpha);
            icon_rect(painter, x, y, size, 5, 10, 6, 4, 2, amber, alpha);
            icon_rect(painter, x, y, size, 7, 5, 2, 5, 0, white, alpha);
        }
        IconId::Network => {
            icon_rect(painter, x, y, size, 2, 2, 5, 4, 1, accent, alpha);
            icon_rect(painter, x, y, size, 9, 2, 5, 4, 1, accent, alpha);
            icon_rect(painter, x, y, size, 4, 6, 8, 2, 0, muted, alpha);
            icon_rect(painter, x, y, size, 7, 8, 2, 3, 0, muted, alpha);
            icon_rect(painter, x, y, size, 5, 11, 6, 3, 1, green, alpha);
        }
        IconId::Wifi => {
            icon_rect(painter, x, y, size, 2, 4, 12, 2, 1, accent, alpha);
            icon_rect(painter, x, y, size, 4, 7, 8, 2, 1, accent, alpha);
            icon_rect(painter, x, y, size, 6, 10, 4, 2, 1, accent, alpha);
            icon_rect(painter, x, y, size, 7, 13, 2, 2, 1, green, alpha);
        }
        IconId::Audio => {
            icon_rect(painter, x, y, size, 2, 6, 4, 4, 1, fg, alpha);
            icon_rect(painter, x, y, size, 6, 4, 3, 8, 1, fg, alpha);
            icon_rect(painter, x, y, size, 11, 5, 2, 6, 1, accent, alpha);
            icon_rect(painter, x, y, size, 14, 3, 1, 10, 0, accent, alpha);
        }
        IconId::AudioMuted => {
            icon_rect(painter, x, y, size, 2, 6, 4, 4, 1, muted, alpha);
            icon_rect(painter, x, y, size, 6, 4, 3, 8, 1, muted, alpha);
            icon_rect(painter, x, y, size, 11, 6, 4, 4, 1, red, alpha);
        }
        IconId::Bluetooth => {
            icon_rect(painter, x, y, size, 6, 2, 2, 12, 0, accent, alpha);
            icon_rect(painter, x, y, size, 8, 3, 4, 3, 1, accent, alpha);
            icon_rect(painter, x, y, size, 8, 10, 4, 3, 1, accent, alpha);
            icon_rect(painter, x, y, size, 3, 5, 3, 2, 0, accent, alpha);
            icon_rect(painter, x, y, size, 3, 9, 3, 2, 0, accent, alpha);
        }
        IconId::Battery => {
            icon_rect(painter, x, y, size, 1, 4, 12, 8, 2, theme.surface_alt, alpha);
            icon_rect(painter, x, y, size, 13, 6, 2, 4, 1, fg, alpha);
            icon_rect(painter, x, y, size, 3, 6, 8, 4, 1, green, alpha);
        }
        IconId::Display => {
            icon_rect(painter, x, y, size, 1, 2, 14, 9, 2, accent, alpha);
            icon_rect(painter, x, y, size, 3, 4, 10, 5, 1, badge_dark, alpha);
            icon_rect(painter, x, y, size, 6, 11, 4, 2, 0, fg, alpha);
            icon_rect(painter, x, y, size, 4, 13, 8, 1, 0, fg, alpha);
        }
        IconId::Disk => {
            icon_rect(painter, x, y, size, 2, 3, 12, 10, 2, theme.surface_alt, alpha);
            icon_rect(painter, x, y, size, 4, 9, 8, 2, 0, accent, alpha);
            icon_rect(painter, x, y, size, 11, 5, 2, 2, 1, green, alpha);
        }
        IconId::Keyboard => {
            icon_rect(painter, x, y, size, 1, 4, 14, 8, 2, theme.surface_alt, alpha);
            for kx in [3, 6, 9, 12] {
                icon_rect(painter, x, y, size, kx, 6, 2, 2, 0, fg, alpha);
            }
            icon_rect(painter, x, y, size, 4, 9, 8, 2, 0, accent, alpha);
        }
        IconId::Info => {
            icon_rect(painter, x, y, size, 2, 2, 12, 12, 6, accent, alpha);
            icon_rect(painter, x, y, size, 7, 4, 2, 2, 1, white, alpha);
            icon_rect(painter, x, y, size, 7, 7, 2, 5, 0, white, alpha);
        }
        IconId::Warning => {
            icon_rect(painter, x, y, size, 2, 2, 12, 12, 3, amber, alpha);
            icon_rect(painter, x, y, size, 7, 4, 2, 5, 0, badge_dark, alpha);
            icon_rect(painter, x, y, size, 7, 10, 2, 2, 1, badge_dark, alpha);
        }
        IconId::Error => {
            icon_rect(painter, x, y, size, 2, 2, 12, 12, 6, red, alpha);
            icon_rect(painter, x, y, size, 5, 7, 6, 2, 0, white, alpha);
        }
        IconId::Question => {
            icon_rect(painter, x, y, size, 2, 2, 12, 12, 6, purple, alpha);
            icon_rect(painter, x, y, size, 6, 4, 4, 2, 0, white, alpha);
            icon_rect(painter, x, y, size, 8, 6, 2, 2, 0, white, alpha);
            icon_rect(painter, x, y, size, 7, 8, 2, 2, 0, white, alpha);
            icon_rect(painter, x, y, size, 7, 11, 2, 2, 1, white, alpha);
        }
        _ => {
            icon_rect(painter, x, y, size, 2, 2, 12, 12, 3, accent, alpha);
            icon_rect(painter, x, y, size, 5, 5, 6, 6, 1, white, alpha);
        }
    }
}
