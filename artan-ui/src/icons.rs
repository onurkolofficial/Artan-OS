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
    Vpn,
    Audio,
    AudioMuted,
    Headphones,
    Speaker,
    Mic,
    MicOff,
    Camera,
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
    StoreApp,
    ArchiveApp,
    CameraApp,
    CaptureApp,
    ClockApp,
    MediaApp,
    PhotosApp,
    VideoApp,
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
    FileScript,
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
    Airplane,
    Hotspot,
    Sparkles,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
    ChevronDown,
    Refresh,
    ListView,
    GridView,
    FolderPlus,
    FilePlus,
    Cut,
    Copy,
    Paste,
    Edit,
    Rename,
    Layers,
    Menu,
    Eye,
    Pin,
    Maximize,
    Minimize,
    Restore,
    Close,
    Fullscreen,
    IconSize,
    SortAlpha,
    Code,
    ExternalOpen,
    Location,
    RotateLeft,
    RotateRight,
    FlipHorizontal,
    FlipVertical,
    ZoomIn,
    ZoomOut,
    Play,
    Pause,
    Stop,
    SkipBack,
    SkipForward,
    StepBack,
    StepForward,
    Repeat,
    ExitFullscreen,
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

/// Maps a lowercase manifest or SDK icon identifier string to a semantic [`IconId`].
pub fn icon_from_name(name: &str) -> IconId {
    match name.trim() {
        "archive" | "archive_app" | "zip" => IconId::ArchiveApp,
        "package" | "pkg" | "extract" => IconId::Package,
        "lock" | "encrypt" | "encrypted" | "key" => IconId::Lock,
        "folder" | "dir" => IconId::Folder,
        "folder_plus" => IconId::FolderPlus,
        "file" | "file_text" | "text" => IconId::FileText,
        "file_plus" => IconId::FilePlus,
        "file_code" | "code" => IconId::FileCode,
        "file_image" | "image" => IconId::FileImage,
        "edit" | "pencil" => IconId::Edit,
        "rename" | "ibeam" => IconId::Rename,
        "terminal" | "console" => IconId::Terminal,
        "copy" => IconId::Copy,
        "cut" => IconId::Cut,
        "paste" => IconId::Paste,
        "trash" | "delete" => IconId::Trash,
        "info" | "properties" => IconId::Info,
        "refresh" | "reload" => IconId::Refresh,
        "settings" | "gear" => IconId::Settings,
        "external_open" | "open" => IconId::ExternalOpen,
        "shield" | "admin" => IconId::ShieldAdmin,
        "sparkles" => IconId::Sparkles,
        "download" => IconId::Download,
        "sliders" => IconId::Sliders,
        "search" => IconId::Search,
        _ => IconId::Package,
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
        IconId::StoreApp => ("tile_store", None),
        IconId::ArchiveApp => ("tile_archive", None),
        IconId::CameraApp => ("tile_camera", None),
        IconId::CaptureApp => ("tile_capture", None),
        IconId::ClockApp => ("tile_clock", None),
        IconId::MediaApp => ("tile_media", None),
        IconId::PhotosApp => ("tile_photos", None),
        IconId::VideoApp => ("tile_video", None),
        IconId::Folder => ("folder", Some(folder_gold)),
        IconId::FileText => ("file_text", None),
        IconId::FileBinary => ("package", Some(green)),
        IconId::FileImage => ("image", Some(teal)),
        IconId::FileVideo => ("video", Some(purple)),
        IconId::Capture => ("camera", Some(accent)),
        IconId::FilePdf => ("file_pdf", None),
        IconId::FileCode => ("file_code", None),
        IconId::FileScript => ("file_script", None),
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
        IconId::Vpn => ("shield", Some(accent)),
        IconId::Audio => ("volume_high", Some(fg)),
        IconId::AudioMuted => ("volume_mute", Some(red)),
        IconId::Headphones => ("headphones", Some(fg)),
        IconId::Speaker => ("speaker", Some(fg)),
        IconId::Mic => ("mic", Some(fg)),
        IconId::MicOff => ("mic_off", Some(red)),
        IconId::Camera => ("camera", Some(accent)),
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
        IconId::Airplane => ("airplane", Some(fg)),
        IconId::Hotspot => ("hotspot", Some(accent)),
        IconId::Sparkles => ("sparkles", Some(accent)),
        IconId::ChevronLeft => ("chevron_left", Some(fg)),
        IconId::ChevronRight => ("chevron_right", Some(fg)),
        IconId::ChevronUp => ("chevron_up", Some(fg)),
        IconId::ChevronDown => ("chevron_down", Some(fg)),
        IconId::Refresh => ("refresh_cw", Some(fg)),
        IconId::ListView => ("list", Some(fg)),
        IconId::GridView => ("grid", Some(fg)),
        IconId::FolderPlus => ("folder_plus", Some(folder_gold)),
        IconId::FilePlus => ("file_plus", Some(fg)),
        IconId::Cut => ("cut", Some(fg)),
        IconId::Copy => ("copy", Some(fg)),
        IconId::Paste => ("paste", Some(fg)),
        IconId::Edit => ("edit", Some(fg)),
        IconId::Rename => ("rename", Some(fg)),
        IconId::Layers => ("layers", Some(accent)),
        IconId::Menu => ("menu", Some(fg)),
        IconId::Eye => ("eye", Some(fg)),
        IconId::Pin => ("pin", Some(accent)),
        IconId::Maximize => ("maximize", Some(fg)),
        IconId::Minimize => ("minimize_screen", Some(fg)),
        IconId::Restore => ("window_restore", Some(fg)),
        IconId::Close => ("window_close", Some(red)),
        IconId::Fullscreen => ("fullscreen", Some(fg)),
        IconId::IconSize => ("icon_size", Some(fg)),
        IconId::SortAlpha => ("sort_alpha", Some(fg)),
        IconId::Code => ("code", Some(fg)),
        IconId::ExternalOpen => ("folder_open", Some(fg)),
        IconId::Location => ("location", Some(accent)),
        IconId::RotateLeft => ("rotate_left", Some(fg)),
        IconId::RotateRight => ("rotate_right", Some(fg)),
        IconId::FlipHorizontal => ("split_horizontal", Some(fg)),
        IconId::FlipVertical => ("split_vertical", Some(fg)),
        IconId::ZoomIn => ("zoom_in", Some(fg)),
        IconId::ZoomOut => ("zoom_out", Some(fg)),
        IconId::Play => ("play", Some(fg)),
        IconId::Pause => ("pause", Some(fg)),
        IconId::Stop => ("stop", Some(fg)),
        IconId::SkipBack => ("skip_back", Some(fg)),
        IconId::SkipForward => ("skip_forward", Some(fg)),
        IconId::StepBack => ("backward", Some(fg)),
        IconId::StepForward => ("forward", Some(fg)),
        IconId::Repeat => ("repeat", Some(fg)),
        IconId::ExitFullscreen => ("exit-fullscreen", Some(fg)),
    }
}

/// Maps any [`IconId`] to its pure monochrome white-outline asset name in `/System/ui/Icons/*.png`
/// so context menus and toolbars render uniform SVG-style stroked icons tinted to the active theme.
/// Returns `None` when a dedicated crisp procedural vector outline should be drawn instead.
pub fn outline_icon_asset_name(id: IconId) -> Option<&'static str> {
    match id {
        IconId::ArtanLogo => Some("artan"),
        IconId::Terminal => None,
        IconId::FileManager | IconId::Folder => Some("folder"),
        IconId::FolderPlus => Some("folder_plus"),
        IconId::ExternalOpen => Some("folder_open"),
        IconId::SystemMonitor => Some("activity"),
        IconId::Settings => Some("settings"),
        IconId::UiKit | IconId::Layers => Some("layers"),
        IconId::DeviceManager | IconId::Cpu => Some("cpu"),
        IconId::FileText | IconId::FileDoc | IconId::FilePdf | IconId::FileCode | IconId::FileSheet => {
            Some("document")
        }
        IconId::FileScript => None,
        IconId::FilePlus => Some("file_plus"),
        IconId::FileBinary | IconId::Package => Some("package"),
        IconId::FileImage => Some("image"),
        IconId::FileVideo => Some("video"),
        IconId::Capture => Some("camera"),
        IconId::Notes | IconId::Edit => Some("edit"),
        IconId::Rename => Some("rename"),
        IconId::Cut => Some("cut"),
        IconId::Copy => Some("copy"),
        IconId::Paste => Some("paste"),
        IconId::PowerOff => Some("power"),
        IconId::Reboot | IconId::Refresh => Some("refresh_cw"),
        IconId::Lock => Some("lock"),
        IconId::User => Some("user"),
        IconId::UserSwitch => Some("user_switch"),
        IconId::ShieldAdmin => Some("shield_key"),
        IconId::Network => Some("ethernet"),
        IconId::Globe => Some("globe"),
        IconId::Vpn => Some("shield"),
        IconId::Wifi => Some("wifi"),
        IconId::WifiOff => Some("wifi_off"),
        IconId::Audio => Some("volume_high"),
        IconId::AudioMuted => Some("volume_mute"),
        IconId::Headphones => Some("headphones"),
        IconId::Speaker => Some("speaker"),
        IconId::Mic => Some("mic"),
        IconId::MicOff => Some("mic_off"),
        IconId::Camera => Some("camera"),
        IconId::Bluetooth => Some("bluetooth"),
        IconId::BluetoothOff => Some("bluetooth_off"),
        IconId::Battery => Some("battery"),
        IconId::BatteryCharging => Some("battery_charging"),
        IconId::Display => Some("display"),
        IconId::Disk => Some("harddrive"),
        IconId::Keyboard => Some("keyboard"),
        IconId::Info => Some("info"),
        IconId::Warning => Some("alert_triangle"),
        IconId::Error => Some("alert_circle"),
        IconId::Question => Some("help"),
        IconId::Calculator => Some("calculator"),
        IconId::Installer | IconId::Download => Some("download"),
        IconId::ArchiveApp | IconId::StoreApp => Some("package"),
        IconId::CameraApp | IconId::CaptureApp => Some("camera"),
        IconId::ClockApp => Some("clock"),
        IconId::MediaApp => Some("volume_high"),
        IconId::PhotosApp => Some("image"),
        IconId::VideoApp => Some("video"),
        IconId::Home => Some("home"),
        IconId::Search => Some("search"),
        IconId::Trash => Some("trash"),
        IconId::Sun => Some("sun"),
        IconId::Moon => Some("moon"),
        IconId::Clock => Some("clock"),
        IconId::Gpu => Some("gpu"),
        IconId::Usb => Some("usb"),
        IconId::CheckCircle => Some("check_circle"),
        IconId::LogOut => Some("log_out"),
        IconId::Sliders => Some("sliders"),
        IconId::Palette => Some("palette"),
        IconId::Font => Some("font"),
        IconId::Bell => Some("bell"),
        IconId::Rocket => Some("rocket"),
        IconId::Mouse => Some("mouse"),
        IconId::Touchpad => Some("touchpad"),
        IconId::Airplane => Some("airplane"),
        IconId::Hotspot => Some("hotspot"),
        IconId::Sparkles => Some("star"),
        IconId::ChevronLeft => Some("chevron_left"),
        IconId::ChevronRight => Some("chevron_right"),
        IconId::ChevronUp => Some("chevron_up"),
        IconId::ChevronDown => Some("chevron_down"),
        IconId::ListView => Some("list"),
        IconId::GridView => Some("grid"),
        IconId::Menu => Some("menu"),
        IconId::Eye => Some("eye"),
        IconId::Pin => Some("pin"),
        IconId::Maximize => Some("maximize"),
        IconId::Minimize => Some("minimize_screen"),
        IconId::Restore => Some("window_restore"),
        IconId::Close => Some("window_close"),
        IconId::Fullscreen => Some("fullscreen"),
        IconId::IconSize => Some("icon_size"),
        IconId::SortAlpha => Some("sort_alpha"),
        IconId::Code => Some("code"),
        IconId::Location => None,
        IconId::RotateLeft => Some("rotate_left"),
        IconId::RotateRight => Some("rotate_right"),
        IconId::FlipHorizontal => None,
        IconId::FlipVertical => None,
        IconId::ZoomIn => Some("zoom_in"),
        IconId::ZoomOut => Some("zoom_out"),
        IconId::Play => Some("play"),
        IconId::Pause => Some("pause"),
        IconId::Stop => Some("stop"),
        IconId::SkipBack => Some("skip_back"),
        IconId::SkipForward => Some("skip_forward"),
        IconId::StepBack => Some("backward"),
        IconId::StepForward => Some("forward"),
        IconId::Repeat => Some("repeat"),
        IconId::ExitFullscreen => Some("exit-fullscreen"),
    }
}

/// Renders a monochrome SVG-style stroked outline icon tinted uniformly with `color` and `alpha`.
/// Used across all Ring 0 and Ring 3 context menus and toolbars for theme-harmonious iconography.
pub fn draw_outline_icon<P: UiPainter>(
    painter: &mut P,
    id: IconId,
    x: i32,
    y: i32,
    size: i32,
    color: Color,
    alpha: u8,
) {
    if size <= 4 || alpha == 0 {
        return;
    }
    if let Some(name) = outline_icon_asset_name(id) {
        if painter.draw_named_icon(name, x, y, size, Some(color), alpha) {
            return;
        }
    }

    let c = color.with_alpha(alpha);
    match id {
        IconId::Terminal | IconId::FileScript => {
            // Crisp 1px stroked terminal frame with `>_` prompt inside
            let frame = Rect::new(x + 1, y + 2, (size - 2).max(8), (size - 4).max(8));
            painter.stroke_rounded_rect(frame, 3, c);
            let px = x + 4;
            let py = y + size / 2;
            for k in 0..3 {
                painter.fill_rect(Rect::new(px + k, py - 2 + k, 1, 1), c);
                painter.fill_rect(Rect::new(px + k, py + 2 - k, 1, 1), c);
            }
            painter.fill_rect(Rect::new(px + 5, py + 2, (size / 4).max(3), 1), c);
        }
        IconId::ChevronLeft => {
            let cx = x + size / 2;
            let cy = y + size / 2;
            for k in 0..4 {
                painter.fill_rect(Rect::new(cx + 1 - k, cy - 3 + k, 2, 1), c);
                painter.fill_rect(Rect::new(cx + 1 - k, cy + 3 - k, 2, 1), c);
            }
        }
        IconId::ChevronRight => {
            let cx = x + size / 2;
            let cy = y + size / 2;
            for k in 0..4 {
                painter.fill_rect(Rect::new(cx - 2 + k, cy - 3 + k, 2, 1), c);
                painter.fill_rect(Rect::new(cx - 2 + k, cy + 3 - k, 2, 1), c);
            }
        }
        IconId::ChevronUp => {
            let cx = x + size / 2;
            let cy = y + size / 2;
            for k in 0..4 {
                painter.fill_rect(Rect::new(cx - 3 + k, cy + 1 - k, 1, 2), c);
                painter.fill_rect(Rect::new(cx + 3 - k, cy + 1 - k, 1, 2), c);
            }
        }
        IconId::ChevronDown => {
            let cx = x + size / 2;
            let cy = y + size / 2;
            for k in 0..4 {
                painter.fill_rect(Rect::new(cx - 3 + k, cy - 2 + k, 1, 2), c);
                painter.fill_rect(Rect::new(cx + 3 - k, cy - 2 + k, 1, 2), c);
            }
        }
        IconId::Vpn => {
            let body = Rect::new(x + 3, y + 2, (size - 6).max(6), (size - 6).max(6));
            painter.stroke_rounded_rect(body, 3, c);
            let cx = x + size / 2;
            painter.fill_rect(Rect::new(cx - 1, y + size / 2 - 2, 2, 4), c);
        }
        IconId::Edit => {
            // Crisp diagonal pencil fallback
            let n = (size - 4).max(6);
            for k in 0..n {
                painter.fill_rect(Rect::new(x + 2 + k, y + size - 3 - k, 2, 2), c);
            }
            painter.fill_rect(Rect::new(x + size / 2, y + size - 2, size / 2 - 1, 1), c);
        }
        IconId::Rename => {
            // Crisp I-beam text cursor inside rounded text-box frame
            let box_r = Rect::new(x + 1, y + size / 4, (size - 2).max(8), (size / 2).max(6));
            painter.stroke_rounded_rect(box_r, 2, c);
            let bx = x + (size * 2) / 3;
            painter.fill_rect(Rect::new(bx - 2, y + 1, 5, 1), c);
            painter.fill_rect(Rect::new(bx, y + 2, 1, (size - 4).max(4)), c);
            painter.fill_rect(Rect::new(bx - 2, y + size - 2, 5, 1), c);
        }
        IconId::Location => {
            // Crisp pure-integer stroked GPS Map Pin (teardrop outline + inner center ring)
            let cx = x + size / 2;
            let r_outer = ((size * 5) / 16).clamp(4, 9);
            let cy = y + r_outer + 2;
            let tip_y = (y + size - 2).max(cy + r_outer + 2);
            let r2_hi = r_outer * r_outer + r_outer;
            let r2_lo = (r_outer - 2).max(1) * (r_outer - 2).max(1);
            // Upper circular dome + shoulders (above horizontal equator + slight taper)
            for dy in -r_outer..=(r_outer / 3) {
                for dx in -r_outer..=r_outer {
                    let d2 = dx * dx + dy * dy;
                    if d2 <= r2_hi && d2 >= r2_lo {
                        painter.fill_rect(Rect::new(cx + dx, cy + dy, 1, 1), c);
                    }
                }
            }
            // Smooth converging lower teardrop sides down to bottom pin tip
            let start_y = cy + r_outer / 3;
            let span_y = (tip_y - start_y).max(1);
            for sy in 0..=span_y {
                let half_x = (r_outer * (span_y - sy) + span_y / 2) / span_y;
                let py = start_y + sy;
                if half_x <= 0 {
                    painter.fill_rect(Rect::new(cx, py, 1, 1), c);
                } else {
                    painter.fill_rect(Rect::new(cx - half_x, py, 2, 1), c);
                    painter.fill_rect(Rect::new(cx + half_x - 1, py, 2, 1), c);
                }
            }
            // Inner center dot / small circle
            let inner_r = (r_outer / 3).clamp(1, 3);
            painter.fill_rounded_rect(
                Rect::new(cx - inner_r, cy - inner_r, inner_r * 2 + 1, inner_r * 2 + 1),
                inner_r,
                c,
            );
        }
        IconId::FlipHorizontal => {
            // Crisp vertical mirror axis + solid left triangle & stroked right mirror triangle
            let cx = x + size / 2;
            let top = y + 2;
            let bot = y + size - 2;
            let mut dy = top;
            while dy < bot {
                painter.fill_rect(Rect::new(cx, dy, 1, 2.min(bot - dy)), c);
                dy += 3;
            }
            let hh = ((size - 6) / 2).clamp(3, 7);
            let cy = y + size / 2;
            let tw = (size / 3).clamp(3, 6);
            // Left filled triangle pointing left
            for row in -hh..=hh {
                let w = ((hh - row.abs()) * tw) / hh.max(1);
                if w > 0 {
                    painter.fill_rect(Rect::new(cx - 2 - w, cy + row, w, 1), c);
                }
            }
            // Right stroked triangle pointing right
            painter.fill_rect(Rect::new(cx + 2, cy - hh, 1, hh * 2 + 1), c);
            for row in -hh..=hh {
                let w = ((hh - row.abs()) * tw) / hh.max(1);
                painter.fill_rect(Rect::new(cx + 2 + w, cy + row, 1, 1), c);
            }
        }
        IconId::FlipVertical => {
            // Crisp horizontal mirror axis + solid top triangle & stroked bottom mirror triangle
            let cy = y + size / 2;
            let left = x + 2;
            let right = x + size - 2;
            let mut dx = left;
            while dx < right {
                painter.fill_rect(Rect::new(dx, cy, 2.min(right - dx), 1), c);
                dx += 3;
            }
            let hw = ((size - 6) / 2).clamp(3, 7);
            let cx = x + size / 2;
            let th = (size / 3).clamp(3, 6);
            // Top filled triangle pointing up
            for col in -hw..=hw {
                let h = ((hw - col.abs()) * th) / hw.max(1);
                if h > 0 {
                    painter.fill_rect(Rect::new(cx + col, cy - 2 - h, 1, h), c);
                }
            }
            // Bottom stroked triangle pointing down
            painter.fill_rect(Rect::new(cx - hw, cy + 2, hw * 2 + 1, 1), c);
            for col in -hw..=hw {
                let h = ((hw - col.abs()) * th) / hw.max(1);
                painter.fill_rect(Rect::new(cx + col, cy + 2 + h, 1, 1), c);
            }
        }
        IconId::Play => {
            let hh = ((size - 4) / 2).clamp(3, 7);
            let cx = x + size / 2;
            let cy = y + size / 2;
            let w = hh * 2 - 1;
            let x0 = cx - w / 2 + 1;
            for dy in -hh..=hh {
                let span = ((hh - dy.abs()) * w) / hh.max(1);
                if span > 0 {
                    painter.fill_rect(Rect::new(x0, cy + dy, span.max(1), 1), c);
                }
            }
        }
        IconId::Pause => {
            let hh = ((size - 4) / 2).clamp(3, 7);
            let cx = x + size / 2;
            let cy = y + size / 2;
            let bw = (hh / 2).clamp(2, 4);
            painter.fill_rounded_rect(Rect::new(cx - bw - 1, cy - hh, bw, hh * 2), 1, c);
            painter.fill_rounded_rect(Rect::new(cx + 2, cy - hh, bw, hh * 2), 1, c);
        }
        IconId::Stop => {
            let m = (size / 4).max(3);
            painter.fill_rounded_rect(
                Rect::new(x + m, y + m, (size - m * 2).max(4), (size - m * 2).max(4)),
                2,
                c,
            );
        }
        _ => {
            painter.stroke_rounded_rect(
                Rect::new(x + 2, y + 2, (size - 4).max(4), (size - 4).max(4)),
                3,
                c,
            );
        }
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
        IconId::FileScript => {
            icon_rect(painter, x, y, size, 2, 1, 12, 14, 2, teal, alpha);
            icon_rect(painter, x, y, size, 3, 6, 10, 6, 1, badge_dark, alpha);
            icon_rect(painter, x, y, size, 4, 8, 2, 1, 0, green, alpha);
            icon_rect(painter, x, y, size, 6, 9, 2, 1, 0, green, alpha);
            icon_rect(painter, x, y, size, 4, 10, 2, 1, 0, green, alpha);
            icon_rect(painter, x, y, size, 9, 10, 3, 1, 0, white, alpha);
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
        IconId::Vpn => {
            icon_rect(painter, x, y, size, 3, 2, 10, 8, 2, accent, alpha);
            icon_rect(painter, x, y, size, 5, 10, 6, 4, 2, accent, alpha);
            icon_rect(painter, x, y, size, 7, 5, 2, 5, 0, white, alpha);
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
        IconId::Headphones => {
            icon_rect(painter, x, y, size, 3, 3, 10, 2, 1, fg, alpha);
            icon_rect(painter, x, y, size, 2, 5, 2, 7, 1, fg, alpha);
            icon_rect(painter, x, y, size, 12, 5, 2, 7, 1, fg, alpha);
            icon_rect(painter, x, y, size, 3, 9, 3, 5, 1, accent, alpha);
            icon_rect(painter, x, y, size, 10, 9, 3, 5, 1, accent, alpha);
        }
        IconId::Speaker => {
            icon_rect(painter, x, y, size, 4, 2, 8, 12, 2, fg, alpha);
            icon_rect(painter, x, y, size, 6, 4, 4, 2, 1, theme.surface, alpha);
            icon_rect(painter, x, y, size, 5, 8, 6, 4, 2, accent, alpha);
        }
        IconId::Mic => {
            icon_rect(painter, x, y, size, 6, 2, 4, 7, 2, fg, alpha);
            icon_rect(painter, x, y, size, 4, 7, 8, 3, 1, accent, alpha);
            icon_rect(painter, x, y, size, 7, 10, 2, 3, 0, fg, alpha);
            icon_rect(painter, x, y, size, 5, 13, 6, 1, 0, fg, alpha);
        }
        IconId::MicOff => {
            icon_rect(painter, x, y, size, 6, 2, 4, 7, 2, muted, alpha);
            icon_rect(painter, x, y, size, 4, 7, 8, 3, 1, red, alpha);
            icon_rect(painter, x, y, size, 7, 10, 2, 3, 0, muted, alpha);
            icon_rect(painter, x, y, size, 5, 13, 6, 1, 0, muted, alpha);
        }
        IconId::Camera => {
            icon_rect(painter, x, y, size, 5, 3, 6, 2, 1, accent, alpha);
            icon_rect(painter, x, y, size, 2, 5, 12, 8, 2, accent, alpha);
            icon_rect(painter, x, y, size, 6, 7, 4, 4, 2, white, alpha);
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
        IconId::Airplane => {
            icon_rect(painter, x, y, size, 7, 2, 2, 12, 1, fg, alpha);
            icon_rect(painter, x, y, size, 2, 7, 12, 2, 1, fg, alpha);
            icon_rect(painter, x, y, size, 4, 5, 8, 2, 1, fg, alpha);
            icon_rect(painter, x, y, size, 5, 12, 6, 2, 1, fg, alpha);
        }
        IconId::Hotspot => {
            icon_rect(painter, x, y, size, 2, 4, 12, 2, 1, accent, alpha);
            icon_rect(painter, x, y, size, 4, 7, 8, 2, 1, accent, alpha);
            icon_rect(painter, x, y, size, 6, 10, 4, 4, 2, white, alpha);
        }
        IconId::Sparkles => {
            icon_rect(painter, x, y, size, 7, 2, 2, 12, 1, accent, alpha);
            icon_rect(painter, x, y, size, 2, 7, 12, 2, 1, accent, alpha);
            icon_rect(painter, x, y, size, 5, 5, 6, 6, 2, white, alpha);
        }
        IconId::ArchiveApp => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, amber, alpha);
            icon_rect(painter, x, y, size, 4, 4, 8, 2, 1, white, alpha);
            icon_rect(painter, x, y, size, 4, 7, 8, 5, 1, white, scale_alpha(alpha, 4, 5));
        }
        IconId::StoreApp => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, accent, alpha);
            icon_rect(painter, x, y, size, 5, 3, 6, 3, 2, white, alpha);
            icon_rect(painter, x, y, size, 3, 5, 10, 8, 2, white, alpha);
            icon_rect(painter, x, y, size, 6, 8, 4, 3, 1, accent, alpha);
        }
        IconId::CameraApp => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, accent, alpha);
            icon_rect(painter, x, y, size, 3, 5, 10, 7, 2, white, alpha);
            icon_rect(painter, x, y, size, 6, 7, 4, 4, 2, accent, alpha);
        }
        IconId::CaptureApp => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, red, alpha);
            icon_rect(painter, x, y, size, 4, 4, 8, 8, 2, white, alpha);
            icon_rect(painter, x, y, size, 6, 6, 4, 4, 2, red, alpha);
        }
        IconId::ClockApp => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, purple, alpha);
            icon_rect(painter, x, y, size, 4, 4, 8, 8, 4, white, alpha);
            icon_rect(painter, x, y, size, 7, 5, 2, 4, 0, purple, alpha);
        }
        IconId::MediaApp => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, red, alpha);
            icon_rect(painter, x, y, size, 5, 4, 6, 2, 0, white, alpha);
            icon_rect(painter, x, y, size, 5, 6, 2, 6, 0, white, alpha);
            icon_rect(painter, x, y, size, 9, 6, 2, 5, 0, white, alpha);
        }
        IconId::PhotosApp => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, teal, alpha);
            icon_rect(painter, x, y, size, 3, 4, 10, 8, 2, white, alpha);
            icon_rect(painter, x, y, size, 5, 6, 2, 2, 1, teal, alpha);
        }
        IconId::VideoApp => {
            icon_rect(painter, x, y, size, 1, 1, 14, 14, 3, purple, alpha);
            icon_rect(painter, x, y, size, 3, 4, 10, 8, 2, white, alpha);
            icon_rect(painter, x, y, size, 6, 6, 4, 4, 1, purple, alpha);
        }
        IconId::Location
        | IconId::FlipHorizontal
        | IconId::FlipVertical
        | IconId::RotateLeft
        | IconId::RotateRight
        | IconId::ZoomIn
        | IconId::ZoomOut
        | IconId::Play
        | IconId::Pause
        | IconId::Stop
        | IconId::SkipBack
        | IconId::SkipForward
        | IconId::StepBack
        | IconId::StepForward
        | IconId::Repeat
        | IconId::ExitFullscreen => {
            draw_outline_icon(painter, id, x, y, size, fg, alpha);
        }
        _ => {
            icon_rect(painter, x, y, size, 2, 2, 12, 12, 3, accent, alpha);
            icon_rect(painter, x, y, size, 5, 5, 6, 6, 1, white, alpha);
        }
    }
}
