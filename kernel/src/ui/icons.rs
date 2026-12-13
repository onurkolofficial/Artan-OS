//! # Artan UI Theme-Aware Icon Pack & App Icon Engine (`kernel/src/ui/icons.rs`)
//!
//! Implements **Phase 7F** (Artan UI Theme-Aware Icon Pack) and the core visual
//! primitives of **Phase 8** (Application Icon System):
//! - [`IconId`]: Semantic system & application iconography adapting automatically
//!   to **Dark** and **Light** [`ArtanTheme`] palettes at arbitrary pixel sizes
//!   (`16`, `18`, `20`, `24`, `32`, `40` px) using crisp integer geometry.
//! - [`AppIcon`]: Unified application icon source supporting either an Artan UI
//!   icon pack glyph (`AppIcon::Pack(IconId)`) OR a decoded VFS image file
//!   (`AppIcon::Image("/System/ui/Images/artan-icon.png")`), cached on demand.

use alloc::string::String;
use alloc::vec::Vec;

use crate::framebuffer::RgbColor;
use crate::sync::IrqSpinLock;
use crate::ui::compositor::Compositor;
use crate::ui::image::ImageBuffer;
use crate::ui::theme::ArtanTheme;

/// Canonical directory containing optional external Artan UI icon pack assets.
#[allow(dead_code)]
pub const ICONS_DIR: &str = "/System/ui/Icons";

/// Semantic icons included in the built-in Artan UI Theme-Aware Icon Pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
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
}

/// Application icon specification supported by every Artan OS [`crate::ui::lifecycle::DesktopApp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum AppIcon {
    /// Theme-aware built-in icon from the Artan UI Icon Pack.
    Pack(IconId),
    /// External VFS image asset (`PNG` / `JPEG`), e.g. `"/System/ui/Images/artan-icon.png"`.
    /// Falls back cleanly to `fallback` if the image cannot be decoded.
    Image {
        path: &'static str,
        fallback: IconId,
    },
    /// Dynamically registered decoded PNG/JPEG icon (e.g., embedded inside a `.artapp` package).
    Dynamic {
        id: u32,
        fallback: IconId,
    },
}

impl AppIcon {
    /// Convenience constructor for an image-backed application icon with a pack fallback.
    #[inline]
    #[allow(dead_code)]
    pub const fn image(path: &'static str, fallback: IconId) -> Self {
        Self::Image { path, fallback }
    }
}

/// Cached decoded & scaled icon entry to avoid repeated VFS/PNG decodes per frame.
struct CachedIconEntry {
    path: String,
    size: u32,
    image: Option<ImageBuffer>,
}

static ICON_IMAGE_CACHE: IrqSpinLock<Vec<CachedIconEntry>> = IrqSpinLock::new(Vec::new());

struct DynamicIconEntry {
    id: u32,
    raw: ImageBuffer,
    scaled_cache: Vec<(u32, ImageBuffer)>,
}

static DYNAMIC_ICONS: IrqSpinLock<Vec<DynamicIconEntry>> = IrqSpinLock::new(Vec::new());
static NEXT_DYNAMIC_ICON_ID: core::sync::atomic::AtomicU32 =
    core::sync::atomic::AtomicU32::new(1);

/// Registers a decoded in-memory [`ImageBuffer`] (e.g. from `.artapp` `IconPng` section) and returns its handle.
pub fn register_dynamic_icon(raw: ImageBuffer) -> u32 {
    let id = NEXT_DYNAMIC_ICON_ID.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let mut tbl = DYNAMIC_ICONS.lock();
    if tbl.len() >= 64 {
        tbl.remove(0);
    }
    tbl.push(DynamicIconEntry {
        id,
        raw,
        scaled_cache: Vec::new(),
    });
    id
}

fn get_dynamic_icon_scaled(id: u32, size: u32) -> Option<ImageBuffer> {
    let mut tbl = DYNAMIC_ICONS.lock();
    let entry = tbl.iter_mut().find(|e| e.id == id)?;
    if let Some((_, cached)) = entry.scaled_cache.iter().find(|(s, _)| *s == size) {
        return Some(cached.clone());
    }
    let scaled = entry.raw.scale_smooth(size.max(8), size.max(8));
    if entry.scaled_cache.len() < 8 {
        entry.scaled_cache.push((size, scaled.clone()));
    }
    Some(scaled)
}

/// Looks up or decodes + smooth-scales a VFS image icon into a `size x size` cached buffer.
fn get_or_load_image_icon(path: &str, size: u32) -> Option<ImageBuffer> {
    {
        let cache = ICON_IMAGE_CACHE.lock();
        if let Some(hit) = cache.iter().find(|e| e.size == size && e.path == path) {
            return hit.image.clone();
        }
    }

    let decoded = ImageBuffer::load_from_vfs(path)
        .ok()
        .map(|raw| raw.scale_smooth(size.max(8), size.max(8)));

    let mut cache = ICON_IMAGE_CACHE.lock();
    if cache.len() >= 128 {
        cache.remove(0);
    }
    cache.push(CachedIconEntry {
        path: String::from(path),
        size,
        image: decoded.clone(),
    });
    decoded
}

/// Renders any icon from the `/System/ui/Icons/<name>.png` SVG-rendered vector pack at `(x, y)`.
/// When `tint` is `Some(color)`, applies multiplicative theme tinting while preserving alpha & 3D shading.
/// Returns `true` if the icon asset was found and drawn.
pub fn draw_named_icon(
    comp: &mut Compositor,
    name: &str,
    x: i32,
    y: i32,
    size: i32,
    tint: Option<RgbColor>,
    alpha: u8,
) -> bool {
    if size <= 4 || alpha == 0 || name.is_empty() {
        return false;
    }
    let path = alloc::format!("{}/{}.png", ICONS_DIR, name);
    let Some(img) = get_or_load_image_icon(&path, size as u32) else {
        return false;
    };
    match tint {
        Some(col) => comp.blit_image_tinted(&img, x, y, col, alpha),
        None => comp.blit_image(&img, x, y, alpha),
    }
    true
}

/// Renders an [`AppIcon`] (image file or theme-aware icon pack glyph) at `(x, y)` of size `size x size`.
pub fn draw_app_icon(
    comp: &mut Compositor,
    theme: &ArtanTheme,
    icon: AppIcon,
    x: i32,
    y: i32,
    size: i32,
    alpha: u8,
) {
    if size <= 4 || alpha == 0 {
        return;
    }
    match icon {
        AppIcon::Pack(id) => draw_icon(comp, theme, id, x, y, size, alpha),
        AppIcon::Image { path, fallback } => {
            if let Some(img) = get_or_load_image_icon(path, size as u32) {
                comp.blit_image(&img, x, y, alpha);
            } else {
                draw_icon(comp, theme, fallback, x, y, size, alpha);
            }
        }
        AppIcon::Dynamic { id, fallback } => {
            if let Some(img) = get_dynamic_icon_scaled(id, size as u32) {
                comp.blit_image(&img, x, y, alpha);
            } else {
                draw_icon(comp, theme, fallback, x, y, size, alpha);
            }
        }
    }
}

/// Maps a normalized `0..=16` design coordinate into screen pixels inside `(origin, size)`.
#[inline]
const fn sc(origin: i32, coord: i32, size: i32) -> i32 {
    origin + (coord * size + 8) / 16
}

/// Maps a normalized `0..=16` width/height delta into at least `1` pixel.
#[inline]
const fn sd(delta: i32, size: i32) -> i32 {
    let v = (delta * size + 8) / 16;
    if v < 1 { 1 } else { v }
}

/// Helper filling a scaled rectangle in the `16x16` icon design space.
#[inline]
#[allow(clippy::too_many_arguments)]
fn icon_rect(
    comp: &mut Compositor,
    ox: i32,
    oy: i32,
    sz: i32,
    rx: i32,
    ry: i32,
    rw: i32,
    rh: i32,
    rad: i32,
    col: RgbColor,
    alpha: u8,
) {
    let x = sc(ox, rx, sz);
    let y = sc(oy, ry, sz);
    let w = sd(rw, sz);
    let h = sd(rh, sz);
    if rad > 0 {
        comp.fill_rounded_rect_alpha(x, y, w, h, ((rad * sz) / 16).max(1), col, alpha);
    } else {
        comp.fill_rect_alpha(x, y, w, h, col, alpha);
    }
}

#[inline]
const fn scale_alpha(alpha: u8, num: u16, den: u16) -> u8 {
    (((alpha as u16) * num) / den) as u8
}

/// Renders a theme-aware Artan UI Icon Pack symbol at `(x, y)` scaled cleanly to `size x size`.
pub fn draw_icon(
    comp: &mut Compositor,
    theme: &ArtanTheme,
    id: IconId,
    x: i32,
    y: i32,
    size: i32,
    alpha: u8,
) {
    if size <= 4 || alpha == 0 {
        return;
    }

    let white = RgbColor::new(255, 255, 255);
    let fg = theme.text_primary;
    let muted = theme.text_muted;
    let accent = theme.accent;
    let cyan = theme.dir_cyan;
    let green = theme.ok_green;
    let amber = theme.warn_amber;
    let red = theme.danger_red;
    let badge_dark = if theme.is_light() {
        RgbColor::new(28, 38, 56)
    } else {
        RgbColor::new(14, 22, 36)
    };
    let folder_gold = if theme.is_light() {
        RgbColor::new(218, 148, 22)
    } else {
        RgbColor::new(242, 184, 58)
    };
    let folder_top = if theme.is_light() {
        RgbColor::new(190, 122, 12)
    } else {
        RgbColor::new(214, 152, 34)
    };
    let purple = if theme.is_light() {
        RgbColor::new(124, 58, 212)
    } else {
        RgbColor::new(166, 112, 246)
    };
    let teal = if theme.is_light() {
        RgbColor::new(12, 134, 148)
    } else {
        RgbColor::new(42, 198, 212)
    };

    // Primary path: crisp anti-aliased Artan Vector Pack icons imported from `svgicons.py` (`/System/ui/Icons/*.png`).
    let (svg_name, tint): (&'static str, Option<RgbColor>) = match id {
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
        IconId::FilePdf => ("file_pdf", None),
        IconId::FileCode => ("file_code", None),
        IconId::FileDoc => ("file_doc", None),
        IconId::FileSheet => ("file_sheet", None),
        IconId::PowerOff => ("power", Some(white)),
        IconId::Reboot => ("refresh", Some(fg)),
        IconId::Lock => ("lock", Some(fg)),
        IconId::User => ("user", Some(accent)),
        IconId::ShieldAdmin => ("shield_key", Some(amber)),
        IconId::Network => ("ethernet", Some(cyan)),
        IconId::Wifi => ("wifi", Some(fg)),
        IconId::WifiOff => ("wifi_off", Some(muted)),
        IconId::Audio => ("volume_high", Some(fg)),
        IconId::AudioMuted => ("volume_mute", Some(red)),
        IconId::Bluetooth => ("bluetooth", Some(accent)),
        IconId::BluetoothOff => ("bluetooth_off", Some(muted)),
        IconId::Battery => ("battery", Some(green)),
        IconId::BatteryCharging => ("battery_charging", Some(green)),
        IconId::Display => ("display", Some(accent)),
        IconId::Cpu => ("cpu", Some(cyan)),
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
        IconId::Gpu => ("gpu", Some(cyan)),
        IconId::Usb => ("usb", Some(fg)),
        IconId::CheckCircle => ("check_circle", Some(green)),
        IconId::LogOut => ("log_out", Some(fg)),
        IconId::UserSwitch => ("user_switch", Some(accent)),
        IconId::Sliders => ("sliders", Some(accent)),
        IconId::Palette => ("palette", Some(purple)),
        IconId::Font => ("font", Some(fg)),
        IconId::Globe => ("globe", Some(cyan)),
        IconId::Bell => ("bell", Some(amber)),
        IconId::Rocket => ("rocket", Some(accent)),
    };
    if draw_named_icon(comp, svg_name, x, y, size, tint, alpha) {
        return;
    }

    // Zero-asset procedural fallback if `/System/ui/Icons/*.png` is absent from disk.
    match id {
        IconId::ArtanLogo => {
            icon_rect(comp, x, y, size, 1, 1, 14, 14, 3, accent, alpha);
            // Stylized 'A' chevron peak
            icon_rect(comp, x, y, size, 7, 3, 2, 2, 0, white, alpha);
            icon_rect(comp, x, y, size, 5, 5, 2, 4, 0, white, alpha);
            icon_rect(comp, x, y, size, 9, 5, 2, 4, 0, white, alpha);
            icon_rect(comp, x, y, size, 4, 9, 8, 2, 0, white, alpha);
            icon_rect(comp, x, y, size, 4, 11, 2, 2, 0, white, alpha);
            icon_rect(comp, x, y, size, 10, 11, 2, 2, 0, white, alpha);
        }
        IconId::Terminal => {
            icon_rect(comp, x, y, size, 1, 2, 14, 12, 3, badge_dark, alpha);
            icon_rect(comp, x, y, size, 2, 3, 12, 2, 0, accent, alpha);
            // `>` chevron + `_` cursor
            icon_rect(comp, x, y, size, 3, 7, 2, 1, 0, green, alpha);
            icon_rect(comp, x, y, size, 5, 8, 2, 1, 0, green, alpha);
            icon_rect(comp, x, y, size, 3, 9, 2, 1, 0, green, alpha);
            icon_rect(comp, x, y, size, 8, 10, 4, 2, 0, white, alpha);
        }
        IconId::FileManager | IconId::Folder => {
            icon_rect(comp, x, y, size, 1, 3, 6, 3, 1, folder_top, alpha);
            icon_rect(comp, x, y, size, 1, 5, 14, 9, 2, folder_gold, alpha);
            icon_rect(comp, x, y, size, 2, 7, 12, 1, 0, white, alpha / 3);
        }
        IconId::SystemMonitor => {
            icon_rect(comp, x, y, size, 1, 2, 14, 12, 3, badge_dark, alpha);
            // Live equalizer / telemetry bars
            icon_rect(comp, x, y, size, 3, 9, 2, 3, 0, cyan, alpha);
            icon_rect(comp, x, y, size, 6, 6, 2, 6, 0, green, alpha);
            icon_rect(comp, x, y, size, 9, 4, 2, 8, 0, amber, alpha);
            icon_rect(comp, x, y, size, 12, 7, 2, 5, 0, cyan, alpha);
        }
        IconId::Settings => {
            // Two modern horizontal slider rails with glowing knobs
            icon_rect(comp, x, y, size, 1, 1, 14, 14, 3, purple, alpha);
            icon_rect(comp, x, y, size, 3, 5, 10, 2, 1, white, scale_alpha(alpha, 2, 3));
            icon_rect(comp, x, y, size, 9, 4, 3, 4, 1, white, alpha);
            icon_rect(comp, x, y, size, 3, 10, 10, 2, 1, white, scale_alpha(alpha, 2, 3));
            icon_rect(comp, x, y, size, 4, 9, 3, 4, 1, white, alpha);
        }
        IconId::UiKit => {
            // Modular component tiles
            icon_rect(comp, x, y, size, 1, 1, 14, 14, 3, teal, alpha);
            icon_rect(comp, x, y, size, 3, 3, 4, 4, 1, white, alpha);
            icon_rect(comp, x, y, size, 9, 3, 4, 4, 1, white, scale_alpha(alpha, 3, 4));
            icon_rect(comp, x, y, size, 3, 9, 10, 4, 1, white, alpha);
        }
        IconId::DeviceManager | IconId::Cpu => {
            // Microchip with pins
            icon_rect(comp, x, y, size, 4, 4, 8, 8, 2, accent, alpha);
            icon_rect(comp, x, y, size, 6, 6, 4, 4, 1, white, alpha);
            for p in [5, 8, 11] {
                icon_rect(comp, x, y, size, p, 1, 1, 3, 0, cyan, alpha);
                icon_rect(comp, x, y, size, p, 12, 1, 3, 0, cyan, alpha);
                icon_rect(comp, x, y, size, 1, p, 3, 1, 0, cyan, alpha);
                icon_rect(comp, x, y, size, 12, p, 3, 1, 0, cyan, alpha);
            }
        }
        IconId::FileText => {
            icon_rect(comp, x, y, size, 3, 1, 10, 14, 2, theme.surface_alt, alpha);
            icon_rect(comp, x, y, size, 10, 1, 3, 3, 0, accent, alpha);
            icon_rect(comp, x, y, size, 5, 5, 6, 1, 0, fg, alpha);
            icon_rect(comp, x, y, size, 5, 8, 6, 1, 0, muted, alpha);
            icon_rect(comp, x, y, size, 5, 11, 4, 1, 0, muted, alpha);
        }
        IconId::FileBinary => {
            icon_rect(comp, x, y, size, 2, 2, 12, 12, 3, green, alpha);
            icon_rect(comp, x, y, size, 5, 5, 2, 6, 0, white, alpha);
            icon_rect(comp, x, y, size, 9, 5, 2, 2, 0, white, alpha);
            icon_rect(comp, x, y, size, 9, 9, 2, 2, 0, white, alpha);
        }
        IconId::FileImage => {
            icon_rect(comp, x, y, size, 1, 2, 14, 12, 2, teal, alpha);
            icon_rect(comp, x, y, size, 10, 4, 3, 3, 1, amber, alpha);
            icon_rect(comp, x, y, size, 3, 9, 4, 3, 0, white, alpha);
            icon_rect(comp, x, y, size, 6, 7, 5, 5, 0, white, scale_alpha(alpha, 4, 5));
        }
        IconId::Notes => {
            icon_rect(comp, x, y, size, 2, 1, 12, 14, 2, amber, alpha);
            icon_rect(comp, x, y, size, 4, 5, 8, 1, 0, badge_dark, alpha);
            icon_rect(comp, x, y, size, 4, 8, 8, 1, 0, badge_dark, alpha);
            icon_rect(comp, x, y, size, 4, 11, 5, 1, 0, badge_dark, alpha);
        }
        IconId::PowerOff => {
            icon_rect(comp, x, y, size, 3, 4, 10, 10, 4, red, alpha);
            icon_rect(comp, x, y, size, 5, 6, 6, 6, 3, theme.surface, alpha);
            icon_rect(comp, x, y, size, 7, 2, 2, 7, 1, white, alpha);
        }
        IconId::Reboot => {
            icon_rect(comp, x, y, size, 2, 3, 12, 10, 4, accent, alpha);
            icon_rect(comp, x, y, size, 5, 6, 6, 4, 2, theme.surface, alpha);
            icon_rect(comp, x, y, size, 11, 2, 3, 4, 0, white, alpha);
        }
        IconId::Lock => {
            icon_rect(comp, x, y, size, 5, 2, 6, 5, 2, cyan, alpha);
            icon_rect(comp, x, y, size, 7, 4, 2, 3, 0, theme.surface, alpha);
            icon_rect(comp, x, y, size, 3, 7, 10, 7, 2, accent, alpha);
            icon_rect(comp, x, y, size, 7, 9, 2, 3, 0, white, alpha);
        }
        IconId::User => {
            icon_rect(comp, x, y, size, 5, 2, 6, 5, 3, cyan, alpha);
            icon_rect(comp, x, y, size, 2, 9, 12, 5, 3, accent, alpha);
        }
        IconId::ShieldAdmin => {
            icon_rect(comp, x, y, size, 3, 2, 10, 8, 2, amber, alpha);
            icon_rect(comp, x, y, size, 5, 10, 6, 4, 2, amber, alpha);
            icon_rect(comp, x, y, size, 7, 5, 2, 5, 0, white, alpha);
        }
        IconId::Network => {
            icon_rect(comp, x, y, size, 2, 2, 5, 4, 1, cyan, alpha);
            icon_rect(comp, x, y, size, 9, 2, 5, 4, 1, cyan, alpha);
            icon_rect(comp, x, y, size, 4, 6, 8, 2, 0, muted, alpha);
            icon_rect(comp, x, y, size, 7, 8, 2, 3, 0, muted, alpha);
            icon_rect(comp, x, y, size, 5, 11, 6, 3, 1, green, alpha);
        }
        IconId::Wifi => {
            icon_rect(comp, x, y, size, 2, 4, 12, 2, 1, cyan, alpha);
            icon_rect(comp, x, y, size, 4, 7, 8, 2, 1, cyan, alpha);
            icon_rect(comp, x, y, size, 6, 10, 4, 2, 1, accent, alpha);
            icon_rect(comp, x, y, size, 7, 13, 2, 2, 1, green, alpha);
        }
        IconId::Audio => {
            icon_rect(comp, x, y, size, 2, 6, 4, 4, 1, fg, alpha);
            icon_rect(comp, x, y, size, 6, 4, 3, 8, 1, fg, alpha);
            icon_rect(comp, x, y, size, 11, 5, 2, 6, 1, cyan, alpha);
            icon_rect(comp, x, y, size, 14, 3, 1, 10, 0, accent, alpha);
        }
        IconId::AudioMuted => {
            icon_rect(comp, x, y, size, 2, 6, 4, 4, 1, muted, alpha);
            icon_rect(comp, x, y, size, 6, 4, 3, 8, 1, muted, alpha);
            icon_rect(comp, x, y, size, 11, 6, 4, 4, 1, red, alpha);
        }
        IconId::Bluetooth => {
            icon_rect(comp, x, y, size, 6, 2, 2, 12, 0, accent, alpha);
            icon_rect(comp, x, y, size, 8, 3, 4, 3, 1, cyan, alpha);
            icon_rect(comp, x, y, size, 8, 10, 4, 3, 1, cyan, alpha);
            icon_rect(comp, x, y, size, 3, 5, 3, 2, 0, accent, alpha);
            icon_rect(comp, x, y, size, 3, 9, 3, 2, 0, accent, alpha);
        }
        IconId::Battery => {
            icon_rect(comp, x, y, size, 1, 4, 12, 8, 2, theme.surface_alt, alpha);
            icon_rect(comp, x, y, size, 13, 6, 2, 4, 1, fg, alpha);
            icon_rect(comp, x, y, size, 3, 6, 8, 4, 1, green, alpha);
        }
        IconId::Display => {
            icon_rect(comp, x, y, size, 1, 2, 14, 9, 2, accent, alpha);
            icon_rect(comp, x, y, size, 3, 4, 10, 5, 1, badge_dark, alpha);
            icon_rect(comp, x, y, size, 6, 11, 4, 2, 0, fg, alpha);
            icon_rect(comp, x, y, size, 4, 13, 8, 1, 0, fg, alpha);
        }
        IconId::Disk => {
            icon_rect(comp, x, y, size, 2, 3, 12, 10, 2, theme.surface_alt, alpha);
            icon_rect(comp, x, y, size, 4, 9, 8, 2, 0, accent, alpha);
            icon_rect(comp, x, y, size, 11, 5, 2, 2, 1, green, alpha);
        }
        IconId::Keyboard => {
            icon_rect(comp, x, y, size, 1, 4, 14, 8, 2, theme.surface_alt, alpha);
            for kx in [3, 6, 9, 12] {
                icon_rect(comp, x, y, size, kx, 6, 2, 2, 0, fg, alpha);
            }
            icon_rect(comp, x, y, size, 4, 9, 8, 2, 0, cyan, alpha);
        }
        IconId::Info => {
            icon_rect(comp, x, y, size, 2, 2, 12, 12, 6, accent, alpha);
            icon_rect(comp, x, y, size, 7, 4, 2, 2, 1, white, alpha);
            icon_rect(comp, x, y, size, 7, 7, 2, 5, 0, white, alpha);
        }
        IconId::Warning => {
            icon_rect(comp, x, y, size, 2, 2, 12, 12, 3, amber, alpha);
            icon_rect(comp, x, y, size, 7, 4, 2, 5, 0, badge_dark, alpha);
            icon_rect(comp, x, y, size, 7, 10, 2, 2, 1, badge_dark, alpha);
        }
        IconId::Error => {
            icon_rect(comp, x, y, size, 2, 2, 12, 12, 6, red, alpha);
            icon_rect(comp, x, y, size, 5, 7, 6, 2, 0, white, alpha);
        }
        IconId::Question => {
            icon_rect(comp, x, y, size, 2, 2, 12, 12, 6, purple, alpha);
            icon_rect(comp, x, y, size, 6, 4, 4, 2, 0, white, alpha);
            icon_rect(comp, x, y, size, 8, 6, 2, 2, 0, white, alpha);
            icon_rect(comp, x, y, size, 7, 8, 2, 2, 0, white, alpha);
            icon_rect(comp, x, y, size, 7, 11, 2, 2, 1, white, alpha);
        }
        _ => {
            icon_rect(comp, x, y, size, 2, 2, 12, 12, 3, accent, alpha);
            icon_rect(comp, x, y, size, 5, 5, 6, 6, 1, white, alpha);
        }
    }
}
