//! # Kernel VFS Icon Asset Loader & AppIcon Cache (`kernel/src/ui/icons.rs`)
//!
//! Re-exports [`artan_ui::IconId`] and delegates all icon rendering directly to
//! [`artan_ui::draw_icon`] via [`KernelPainter`], keeping only Ring 0 VFS/dynamic
//! PNG decoding & scaling cache in the kernel.

pub use artan_ui::IconId;

use alloc::string::String;
use alloc::vec::Vec;

use crate::framebuffer::RgbColor;
use crate::image::ImageBuffer;
use crate::sync::IrqSpinLock;
use crate::ui::bridge::{to_ui_theme, KernelPainter};
use crate::ui::compositor::Compositor;
use crate::ui::theme::ArtanTheme;

/// Canonical directory containing external Artan UI vector pack PNG icons.
pub const ICONS_DIR: &str = "/System/ui/Icons";

/// Application icon specification supported by every Artan OS [`crate::ui::lifecycle::DesktopApp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum AppIcon {
    /// Theme-aware icon from the unified [`artan_ui::IconId`] pack.
    Pack(IconId),
    /// External VFS image asset (`PNG`, `JPEG`, `GIF`, `WebP`, `BMP`, `ICO`, `TGA`, `PNM`).
    Image {
        path: &'static str,
        fallback: IconId,
    },
    /// Dynamically registered decoded PNG/JPEG icon (embedded inside a `.artapp` package).
    Dynamic {
        id: u32,
        fallback: IconId,
    },
}

impl AppIcon {
    #[inline]
    #[allow(dead_code)]
    pub const fn image(path: &'static str, fallback: IconId) -> Self {
        Self::Image { path, fallback }
    }
}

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

/// Registers a decoded in-memory [`ImageBuffer`] (e.g. from `.artapp` `IconPng` section).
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

/// Renders an icon from `/System/ui/Icons/<name>.png` at `(x, y)` with optional multiplicative tint.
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

/// Renders an [`AppIcon`] (image file, embedded `.artapp` PNG, or unified [`IconId`] pack glyph).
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

/// Renders a theme-aware Artan UI icon by delegating directly to [`artan_ui::draw_icon`].
pub fn draw_icon(
    comp: &mut Compositor,
    theme: &ArtanTheme,
    id: IconId,
    x: i32,
    y: i32,
    size: i32,
    alpha: u8,
) {
    let ui_theme = to_ui_theme(theme);
    let mut painter = KernelPainter(comp);
    artan_ui::draw_icon(&mut painter, &ui_theme, id, x, y, size, alpha);
}
