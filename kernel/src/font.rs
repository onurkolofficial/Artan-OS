//! # Artan OS Font Subsystem & Full Turkish UTF-8 Typography (`kernel/src/font.rs`)
//!
//! Self-contained `#![no_std]` font engine featuring:
//! - Complete ASCII (`0x20..=0x7E`) + full Turkish UTF-8 glyphs
//!   (`ç, Ç, ğ, Ğ, ı, İ, ö, Ö, ş, Ş, ü, Ü`) + common UI/currency symbols
//!   (`•, °, ₺, €, —, –, ×, ✓, «, », ±, ·`),
//! - Crisp native `8x16` diacritic rendering for the Artan UI [`Compositor`]
//!   (clean vertical separation on cedillas, breves, dots, and umlauts),
//! - Selectable font weight/style profiles (`ArtanSans`, `ArtanMono`, `ArtanBold`)
//!   loaded from `/System/Fonts/*.afnt` and persisted in `/Data/System/font.cfg`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::sync::IrqSpinLock;
use crate::ttf::{RasterGlyph, TrueTypeFont};
use crate::{fs, serial_println};

/// Width of each base glyph in pixels.
pub const GLYPH_WIDTH: usize = 8;

/// Height of each `8x8` base glyph in pixels.
pub const GLYPH_HEIGHT: usize = 8;

/// Height of each native UI `8x16` glyph in pixels.
pub const GLYPH_HEIGHT_16: usize = 16;

/// Persistent active font preference file.
pub const FONT_CONFIG_PATH: &str = crate::constants::PATH.CFG.FONT;

/// System directory containing `.afnt` font profile descriptors.
pub const SYSTEM_FONTS_DIR: &str = crate::constants::PATH.DIR.SYSTEM_FONTS;

/// Available built-in / VFS-configured Artan UI font rendering profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FontProfile {
    /// Clean modern sans-serif smoothing on `8x16` strokes (default).
    ArtanSans = 0,
    /// Classic crisp `1:2` monospace bitmap font for terminals & diagnostics.
    ArtanMono = 1,
    /// High-legibility semi-bold weight for headings and accessibility.
    ArtanBold = 2,
}

impl FontProfile {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::ArtanSans => crate::constants::SYSTEM.FONT.PROFILE.SANS,
            Self::ArtanMono => crate::constants::SYSTEM.FONT.PROFILE.MONO,
            Self::ArtanBold => crate::constants::SYSTEM.FONT.PROFILE.BOLD,
        }
    }

    #[allow(dead_code)]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::ArtanSans => crate::constants::SYSTEM.FONT.PROFILE.SANS_NAME,
            Self::ArtanMono => crate::constants::SYSTEM.FONT.PROFILE.MONO_NAME,
            Self::ArtanBold => crate::constants::SYSTEM.FONT.PROFILE.BOLD_NAME,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        let fp = &crate::constants::SYSTEM.FONT.PROFILE;
        if crate::constants::matches_any(s, fp.SANS_ALIASES) {
            Some(Self::ArtanSans)
        } else if crate::constants::matches_any(s, fp.MONO_ALIASES) {
            Some(Self::ArtanMono)
        } else if crate::constants::matches_any(s, fp.BOLD_ALIASES) {
            Some(Self::ArtanBold)
        } else {
            None
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ArtanMono,
            2 => Self::ArtanBold,
            _ => Self::ArtanSans,
        }
    }

    #[allow(dead_code)]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[allow(dead_code)]
    pub const fn from_index(idx: usize) -> Self {
        match idx {
            1 => Self::ArtanMono,
            2 => Self::ArtanBold,
            _ => Self::ArtanSans,
        }
    }
}

/// Metadata describing an installed font (either built-in bitmap profile or `/System/Fonts/*.ttf`).
#[derive(Debug, Clone)]
pub struct FontDescriptor {
    pub id: String,
    pub display_name: String,
    pub is_ttf: bool,
    pub vfs_path: Option<String>,
}

struct FontManagerState {
    catalog: Vec<FontDescriptor>,
    active_idx: usize,
    active_ttf: Option<TrueTypeFont>,
}

impl FontManagerState {
    const fn new() -> Self {
        Self {
            catalog: Vec::new(),
            active_idx: 0,
            active_ttf: None,
        }
    }
}

/// System-wide UI typography size scale (`Small`, `Medium`, `Large`, `ExtraLarge`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FontSize {
    Small = 0,
    Medium = 1,
    Large = 2,
    ExtraLarge = 3,
}

impl FontSize {
    pub const fn slug(self) -> &'static str {
        let fs = &crate::constants::SYSTEM.FONT.SIZE;
        match self {
            Self::Small => fs.SMALL,
            Self::Medium => fs.MEDIUM,
            Self::Large => fs.LARGE,
            Self::ExtraLarge => fs.XLARGE,
        }
    }

    pub const fn scale_pct(self) -> i32 {
        match self {
            Self::Small => 88,      // 16px -> 14px
            Self::Medium => 100,    // 16px -> 16px (default)
            Self::Large => 113,     // 16px -> 18px
            Self::ExtraLarge => 125,// 16px -> 20px
        }
    }

    #[allow(dead_code)]
    pub const fn base_px(self) -> i32 {
        match self {
            Self::Small => 14,
            Self::Medium => 16,
            Self::Large => 18,
            Self::ExtraLarge => 20,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Small => "Small (14px)",
            Self::Medium => "Medium (16px)",
            Self::Large => "Large (18px)",
            Self::ExtraLarge => "Extra Large (20px)",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        let fs = &crate::constants::SYSTEM.FONT.SIZE;
        if crate::constants::matches_any(s, fs.SMALL_ALIASES) {
            Some(Self::Small)
        } else if crate::constants::matches_any(s, fs.MEDIUM_ALIASES) {
            Some(Self::Medium)
        } else if crate::constants::matches_any(s, fs.LARGE_ALIASES) {
            Some(Self::Large)
        } else if crate::constants::matches_any(s, fs.XLARGE_ALIASES) {
            Some(Self::ExtraLarge)
        } else {
            None
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Small,
            2 => Self::Large,
            3 => Self::ExtraLarge,
            _ => Self::Medium,
        }
    }
}

/// Built-in modern flat soft-rounded **Artan Sans** TrueType font embedded directly in the kernel
/// so early boot splash, recovery, welcome, and power screens render identically to the desktop
/// from frame #1 with zero bitmap-to-TTF font jump.
static EMBEDDED_ARTAN_SANS_TTF: &[u8] = include_bytes!("../../assets/Fonts/ArtanSans.ttf");

static ACTIVE_PROFILE: AtomicU8 = AtomicU8::new(FontProfile::ArtanSans as u8);
static ACTIVE_FONT_SIZE: AtomicU8 = AtomicU8::new(FontSize::Medium as u8);
static TTF_ACTIVE: AtomicBool = AtomicBool::new(false);
static FONT_MGR: IrqSpinLock<FontManagerState> = IrqSpinLock::new(FontManagerState::new());

/// Initializes the embedded **Artan Sans** TrueType face immediately after kernel heap setup
/// (prior to VFS mount and `BootSplash::begin`) so frame #1 uses the real system font.
pub fn init_early() {
    let mut mgr = FONT_MGR.lock();
    if mgr.active_ttf.is_some() {
        return;
    }
    match TrueTypeFont::parse(EMBEDDED_ARTAN_SANS_TTF.to_vec()) {
        Ok(parsed) => {
            mgr.catalog.clear();
            mgr.catalog.push(FontDescriptor {
                id: String::from(crate::constants::SYSTEM.FONT.STEM.ARTAN_SANS),
                display_name: String::from("Artan Sans"),
                is_ttf: true,
                vfs_path: None,
            });
            mgr.active_idx = 0;
            mgr.active_ttf = Some(parsed);
            TTF_ACTIVE.store(true, Ordering::Release);
            drop(mgr);
            serial_println!(
                "[FONT] Early-boot embedded 'Artan Sans' TrueType ready ({} bytes).",
                EMBEDDED_ARTAN_SANS_TTF.len()
            );
        }
        Err(err) => {
            drop(mgr);
            serial_println!("[FONT] Warning: embedded Artan Sans parse failed: {}", err);
        }
    }
}

fn friendly_ttf_name(filename: &str) -> String {
    let stem = filename
        .strip_suffix(".ttf")
        .or_else(|| filename.strip_suffix(".TTF"))
        .unwrap_or(filename);
    if stem.eq_ignore_ascii_case("ArtanSans") {
        String::from("Artan Sans")
    } else if stem.eq_ignore_ascii_case("ArtanSansLight") {
        String::from("Artan Sans Light")
    } else if stem.eq_ignore_ascii_case("ArtanSansMedium") {
        String::from("Artan Sans Medium")
    } else if stem.eq_ignore_ascii_case("ArtanSansSemiBold") {
        String::from("Artan Sans SemiBold")
    } else if stem.eq_ignore_ascii_case("ArtanSansBold") {
        String::from("Artan Sans Bold")
    } else if stem.eq_ignore_ascii_case("LiberationSans") {
        String::from("Liberation Sans (Arial)")
    } else if stem.eq_ignore_ascii_case("LiberationSansBold") {
        String::from("Liberation Sans Bold")
    } else if stem.eq_ignore_ascii_case("LiberationSerif") {
        String::from("Liberation Serif (Times)")
    } else if stem.eq_ignore_ascii_case("LiberationMono") {
        String::from("Liberation Mono (Courier)")
    } else if stem.eq_ignore_ascii_case("Carlito") {
        String::from("Carlito (Tahoma / UI)")
    } else {
        format!("{} (TTF)", stem)
    }
}

fn font_sort_priority(filename: &str) -> u8 {
    let stem = filename
        .strip_suffix(".ttf")
        .or_else(|| filename.strip_suffix(".TTF"))
        .unwrap_or(filename);
    if stem.eq_ignore_ascii_case("ArtanSans") {
        0
    } else if stem.eq_ignore_ascii_case("ArtanSansLight") {
        1
    } else if stem.eq_ignore_ascii_case("ArtanSansMedium") {
        2
    } else if stem.eq_ignore_ascii_case("ArtanSansSemiBold") {
        3
    } else if stem.eq_ignore_ascii_case("ArtanSansBold") {
        4
    } else {
        10
    }
}

fn build_catalog() -> Vec<FontDescriptor> {
    let mut cat = Vec::new();
    let mut has_artan_sans = false;
    // Discover all TrueType `.ttf` files staged under `/System/Fonts` (Artan Sans family first).
    if let Ok(mut entries) = fs::list_dir(SYSTEM_FONTS_DIR) {
        entries.sort_by(|a, b| {
            font_sort_priority(&a.name)
                .cmp(&font_sort_priority(&b.name))
                .then_with(|| a.name.cmp(&b.name))
        });
        for e in entries {
            if e.kind != fs::VfsNodeKind::File {
                continue;
            }
            let is_ttf = e.name.len() > 4 && e.name[e.name.len() - 4..].eq_ignore_ascii_case(".ttf");
            if !is_ttf {
                continue;
            }
            let stem = &e.name[..e.name.len() - 4];
            if stem.eq_ignore_ascii_case("ArtanSans") {
                has_artan_sans = true;
            }
            cat.push(FontDescriptor {
                id: String::from(stem),
                display_name: friendly_ttf_name(&e.name),
                is_ttf: true,
                vfs_path: Some(format!("{}/{}", SYSTEM_FONTS_DIR, e.name)),
            });
        }
    }
    if !has_artan_sans {
        cat.insert(
            0,
            FontDescriptor {
                id: String::from(crate::constants::SYSTEM.FONT.STEM.ARTAN_SANS),
                display_name: String::from("Artan Sans"),
                is_ttf: true,
                vfs_path: None,
            },
        );
    }
    cat
}

fn activate_index_locked(mgr: &mut FontManagerState, idx: usize) -> Result<String, &'static str> {
    let Some(desc) = mgr.catalog.get(idx).cloned() else {
        return Err("Font index out of bounds");
    };
    if desc.is_ttf {
        let bytes = if let Some(path) = &desc.vfs_path {
            match fs::read_file(path) {
                Ok(b) => b,
                Err(_) if desc.id.eq_ignore_ascii_case("ArtanSans") => {
                    EMBEDDED_ARTAN_SANS_TTF.to_vec()
                }
                Err(_) => return Err("Could not read .ttf from VFS"),
            }
        } else {
            EMBEDDED_ARTAN_SANS_TTF.to_vec()
        };
        let parsed = TrueTypeFont::parse(bytes)?;
        mgr.active_ttf = Some(parsed);
        mgr.active_idx = idx;
        TTF_ACTIVE.store(true, Ordering::Release);
        Ok(desc.display_name)
    } else {
        let prof = FontProfile::from_str(&desc.id).unwrap_or(FontProfile::ArtanSans);
        ACTIVE_PROFILE.store(prof as u8, Ordering::Relaxed);
        mgr.active_ttf = None;
        mgr.active_idx = idx;
        TTF_ACTIVE.store(false, Ordering::Release);
        Ok(desc.display_name)
    }
}

/// Initializes the font subsystem, discovers all `/System/Fonts/*.ttf` faces, and loads `/Data/System/font.cfg`.
pub fn init() {
    let mut saved_font: Option<String> = None;
    let mut saved_size: Option<FontSize> = None;
    if let Ok(bytes) = fs::read_file(FONT_CONFIG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim();
                    if key == "font" || key == "profile" {
                        saved_font = Some(String::from(v.trim()));
                    } else if key == "size" {
                        saved_size = FontSize::from_str(v.trim());
                    }
                }
            }
        }
    }
    let eff_size = saved_size.unwrap_or(FontSize::Medium);
    let prev_size = active_font_size();
    ACTIVE_FONT_SIZE.store(eff_size as u8, Ordering::Release);

    let catalog = build_catalog();
    let ttf_count = catalog.iter().filter(|d| d.is_ttf).count();
    let mut mgr = FONT_MGR.lock();
    mgr.catalog = catalog;

    // Pick saved font, or default to **Artan Sans** (`ArtanSans.ttf`), else LiberationSans / index 0.
    let target_idx = saved_font
        .as_deref()
        .and_then(|q| find_matching_idx(&mgr.catalog, q))
        .or_else(|| find_matching_idx(&mgr.catalog, crate::constants::SYSTEM.FONT.STEM.ARTAN_SANS))
        .or_else(|| find_matching_idx(&mgr.catalog, "LiberationSans"))
        .unwrap_or(0);

    // Zero-jump fast path: if early-boot embedded `ArtanSans` is already active and remains the target,
    // preserve the parsed face (clearing glyph cache only if saved size differs from default Medium).
    let already_artan = mgr.active_ttf.is_some()
        && mgr
            .catalog
            .get(target_idx)
            .map_or(false, |d| d.is_ttf && d.id.eq_ignore_ascii_case("ArtanSans"));

    let active_name = if already_artan {
        if eff_size != prev_size {
            if let Some(ref mut ttf) = mgr.active_ttf {
                ttf.clear_cache();
            }
        }
        mgr.active_idx = target_idx;
        TTF_ACTIVE.store(true, Ordering::Release);
        mgr.catalog[target_idx].display_name.clone()
    } else {
        match activate_index_locked(&mut mgr, target_idx) {
            Ok(n) => n,
            Err(err) => {
                serial_println!("[FONT] Warning loading TTF: {}; falling back to embedded Artan Sans.", err);
                let _ = activate_index_locked(&mut mgr, 0);
                String::from("Artan Sans")
            }
        }
    };
    let is_ttf = TTF_ACTIVE.load(Ordering::Acquire);
    drop(mgr);

    serial_println!(
        "[FONT] Active='{}' (size={}, ttf={}) | {} TrueType (.ttf) font(s) in {}. Turkish UTF-8 enabled.",
        active_name,
        eff_size.label(),
        is_ttf,
        ttf_count,
        SYSTEM_FONTS_DIR
    );
}

fn find_matching_idx(catalog: &[FontDescriptor], query: &str) -> Option<usize> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    // 1. Exact ID match (case-insensitive)
    if let Some(i) = catalog.iter().position(|d| d.id.eq_ignore_ascii_case(q)) {
        return Some(i);
    }
    // 2. Family & weight aliases (`artan`, `artan-light`, `artan-medium`, `artan-semibold`, `artan-bold`, `arial`, `times`, `tahoma`, `courier`)
    let f = &crate::constants::SYSTEM.FONT;
    let alias_target = if crate::constants::matches_any(q, f.ALIAS.ARTAN) {
        Some(f.STEM.ARTAN_SANS)
    } else if crate::constants::matches_any(q, f.ALIAS.ARTAN_LIGHT) {
        Some(f.STEM.ARTAN_SANS_LIGHT)
    } else if crate::constants::matches_any(q, f.ALIAS.ARTAN_MEDIUM) {
        Some(f.STEM.ARTAN_SANS_MEDIUM)
    } else if crate::constants::matches_any(q, f.ALIAS.ARTAN_SEMIBOLD) {
        Some(f.STEM.ARTAN_SANS_SEMIBOLD)
    } else if crate::constants::matches_any(q, f.ALIAS.ARTAN_BOLD) {
        Some(f.STEM.ARTAN_SANS_BOLD)
    } else if crate::constants::matches_any(q, f.ALIAS.ARIAL) {
        Some(f.STEM.LIBERATION_SANS)
    } else if crate::constants::matches_any(q, f.ALIAS.ARIAL_BOLD) {
        Some(f.STEM.LIBERATION_SANS_BOLD)
    } else if crate::constants::matches_any(q, f.ALIAS.TIMES) {
        Some(f.STEM.LIBERATION_SERIF)
    } else if crate::constants::matches_any(q, f.ALIAS.TAHOMA) {
        Some(f.STEM.CARLITO)
    } else if crate::constants::matches_any(q, f.ALIAS.COURIER) {
        Some(f.STEM.LIBERATION_MONO)
    } else {
        None
    };
    if let Some(target) = alias_target {
        if let Some(i) = catalog.iter().position(|d| d.id.eq_ignore_ascii_case(target)) {
            return Some(i);
        }
    }
    // 3. Substring match on ID or display name
    let q_low = q.to_ascii_lowercase();
    catalog.iter().position(|d| {
        d.id.to_ascii_lowercase().contains(&q_low)
            || d.display_name.to_ascii_lowercase().contains(&q_low)
    })
}

/// Returns `true` when an anti-aliased TrueType (`.ttf`) font is currently active.
#[inline]
pub fn is_ttf_active() -> bool {
    TTF_ACTIVE.load(Ordering::Acquire)
}

/// Returns the active built-in [`FontProfile`] (used when a built-in bitmap font is selected).
#[inline]
pub fn active_profile() -> FontProfile {
    FontProfile::from_u8(ACTIVE_PROFILE.load(Ordering::Relaxed))
}

/// Switches to a built-in [`FontProfile`] and persists it to `/Data/System/font.cfg`.
#[allow(dead_code)]
pub fn set_profile(profile: FontProfile) {
    let _ = set_font_by_name(profile.slug());
}

/// Returns a snapshot of all discovered `.ttf` and built-in fonts.
pub fn list_font_catalog() -> Vec<FontDescriptor> {
    FONT_MGR.lock().catalog.clone()
}

/// Returns the display name of the currently active font.
pub fn active_font_name() -> String {
    let mgr = FONT_MGR.lock();
    mgr.catalog
        .get(mgr.active_idx)
        .map(|d| d.display_name.clone())
        .unwrap_or_else(|| String::from("Artan Sans"))
}

/// Returns the slug/id of the currently active font.
pub fn active_font_id() -> String {
    let mgr = FONT_MGR.lock();
    mgr.catalog
        .get(mgr.active_idx)
        .map(|d| d.id.clone())
        .unwrap_or_else(|| String::from("sans"))
}

/// Returns the currently active system-wide [`FontSize`].
#[inline]
pub fn active_font_size() -> FontSize {
    FontSize::from_u8(ACTIVE_FONT_SIZE.load(Ordering::Acquire))
}

/// Scales a logical UI font height `requested_px` by the active system [`FontSize`].
#[inline]
pub fn scale_px(requested_px: i32) -> i32 {
    let pct = active_font_size().scale_pct();
    ((requested_px * pct + 50) / 100).clamp(10, 48)
}

fn persist_font_config(font_id: &str, size: FontSize) {
    let body = format!(
        "# Artan OS Font Configuration (TrueType + System Size)\nfont={}\nsize={}\n",
        font_id,
        size.slug()
    );
    let _ = fs::write_file(FONT_CONFIG_PATH, body.as_bytes());
}

/// Switches the system-wide UI font size (`Small`, `Medium`, `Large`, `ExtraLarge`), clears
/// Ring 0 + Ring 3 glyph caches, persists to `/Data/System/font.cfg`, and repaints live!
pub fn set_font_size(size: FontSize) {
    ACTIVE_FONT_SIZE.store(size as u8, Ordering::Release);
    let font_id = {
        let mut mgr = FONT_MGR.lock();
        if let Some(ref mut ttf) = mgr.active_ttf {
            ttf.clear_cache();
        }
        mgr.catalog
            .get(mgr.active_idx)
            .map(|d| d.id.clone())
            .unwrap_or_else(|| String::from(crate::constants::SYSTEM.FONT.STEM.ARTAN_SANS))
    };
    persist_font_config(&font_id, size);
    crate::ui::ipc::notify_font_changed();
    crate::ui::request_redraw();
    serial_println!("[FONT] Switched system font size -> '{}'.", size.label());
}

/// Activates a font by name or alias (`artan`, `artan-light`, `artan-medium`, `artan-semibold`, `artan-bold`, `arial`, `times`, `tahoma`, `courier`, or `.ttf` stem).
pub fn set_font_by_name(query: &str) -> Result<String, &'static str> {
    let mut mgr = FONT_MGR.lock();
    let idx = find_matching_idx(&mgr.catalog, query).ok_or("Font not found")?;
    let id = mgr.catalog[idx].id.clone();
    let name = activate_index_locked(&mut mgr, idx)?;
    drop(mgr);
    persist_font_config(&id, active_font_size());
    crate::ui::ipc::notify_font_changed();
    crate::ui::request_redraw();
    serial_println!("[FONT] Switched font -> '{}' (id='{}').", name, id);
    Ok(name)
}

/// Cycles to the next (`+1`) or previous (`-1`) installed font in `/System/Fonts`.
pub fn cycle_font(delta: isize) -> String {
    let mut mgr = FONT_MGR.lock();
    let len = mgr.catalog.len();
    if len == 0 {
        return String::from("Artan Sans");
    }
    let next = ((mgr.active_idx as isize + delta).rem_euclid(len as isize)) as usize;
    let id = mgr.catalog[next].id.clone();
    let name = activate_index_locked(&mut mgr, next).unwrap_or_else(|_| String::from("Artan Sans"));
    drop(mgr);
    persist_font_config(&id, active_font_size());
    crate::ui::ipc::notify_font_changed();
    crate::ui::request_redraw();
    serial_println!("[FONT] Cycled font -> '{}' (id='{}').", name, id);
    name
}

/// Invokes `f` with a reference to the cached anti-aliased TrueType glyph `(ch, px_height)`
/// automatically scaled by the active system [`FontSize`] and vertically centered in `px_height`.
pub fn with_ttf_glyph<R>(ch: char, px_height: i32, f: impl FnOnce(&RasterGlyph) -> R) -> Option<R> {
    if !is_ttf_active() {
        return None;
    }
    let eff_px = scale_px(px_height);
    let mut mgr = FONT_MGR.lock();
    let ttf = mgr.active_ttf.as_mut()?;
    let glyph = ttf.get_or_rasterize_scaled(ch, px_height, eff_px);
    Some(f(glyph))
}

/// Measures the pixel width of a single Unicode character at `px_height` (`16` = standard UI size).
#[allow(dead_code)]
pub fn measure_char_px(ch: char, px_height: i32) -> i32 {
    if is_ttf_active() {
        let eff_px = scale_px(px_height);
        let mut mgr = FONT_MGR.lock();
        if let Some(ttf) = mgr.active_ttf.as_mut() {
            return ttf.measure_char_scaled(ch, px_height, eff_px);
        }
    }
    let scale = (px_height / 16).max(1);
    9 * scale
}

/// Measures the exact pixel width of a UTF-8 string using the active font (`.ttf` or built-in).
pub fn measure_text_px(text: &str) -> i32 {
    measure_text_at_px(text, 16)
}

/// Measures the exact pixel width of a UTF-8 string at `px_height` pixels.
pub fn measure_text_at_px(text: &str, px_height: i32) -> i32 {
    if is_ttf_active() {
        let eff_px = scale_px(px_height);
        let mut mgr = FONT_MGR.lock();
        if let Some(ttf) = mgr.active_ttf.as_mut() {
            let mut total = 0i32;
            for ch in text.chars() {
                total += ttf.measure_char_scaled(ch, px_height, eff_px);
            }
            return total;
        }
    }
    let scale = (px_height / 16).max(1);
    (text.chars().count() as i32) * 9 * scale
}

/// Lists installed font filenames discovered inside `/System/Fonts`.
#[allow(dead_code)]
pub fn list_installed_fonts() -> Vec<String> {
    list_font_catalog()
        .into_iter()
        .map(|d| d.display_name)
        .collect()
}

/// Returns `true` if `ch` is printable in Artan UI text inputs (`TextBox`, `Terminal`, dialogs).
#[inline]
#[allow(dead_code)]
pub fn is_printable_ui_char(ch: char) -> bool {
    if (' '..='~').contains(&ch) {
        return true;
    }
    matches!(
        ch,
        'ç' | 'Ç'
            | 'ğ'
            | 'Ğ'
            | 'ı'
            | 'İ'
            | 'ö'
            | 'Ö'
            | 'ş'
            | 'Ş'
            | 'ü'
            | 'Ü'
            | '•'
            | '°'
            | '₺'
            | '€'
            | '—'
            | '–'
            | '×'
            | '✓'
            | '«'
            | '»'
            | '±'
            | '·'
            | '£'
            | '§'
    )
}

/// Returns the 8-byte monochrome bitmap for any ASCII, Turkish UTF-8, or supported UI symbol.
pub fn glyph_for(ch: char) -> [u8; 8] {
    let code = ch as u32;
    if (0x20..=0x7E).contains(&code) {
        return FONT_8X8[(code - 0x20) as usize];
    }
    match ch {
        // Turkish uppercase & lowercase 8x8 fallback glyphs (console + scaled mode)
        'Ç' => [0x3C, 0x66, 0xC0, 0xC0, 0x66, 0x3C, 0x18, 0x30],
        'ç' => [0x00, 0x7C, 0xC6, 0xC0, 0xC6, 0x7C, 0x18, 0x30],
        'Ğ' => [0x6C, 0x38, 0x3C, 0xC0, 0xCE, 0x66, 0x3E, 0x00],
        'ğ' => [0x38, 0x00, 0x76, 0xCC, 0xCC, 0x7C, 0x0C, 0xF8],
        'İ' => [0x18, 0x00, 0x3C, 0x18, 0x18, 0x18, 0x3C, 0x00],
        'ı' => [0x00, 0x00, 0x38, 0x18, 0x18, 0x18, 0x3C, 0x00],
        'Ö' => [0x66, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0x7C, 0x00],
        'ö' => [0x66, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0x7C, 0x00],
        'Ş' => [0x7C, 0xC0, 0x7C, 0x06, 0xC6, 0x7C, 0x18, 0x30],
        'ş' => [0x00, 0x7E, 0xC0, 0x7C, 0x06, 0xFC, 0x18, 0x30],
        'Ü' => [0x66, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00],
        'ü' => [0x00, 0x66, 0x00, 0xCC, 0xCC, 0xCC, 0x76, 0x00],
        // Common UI & currency symbols
        '•' => [0x00, 0x00, 0x3C, 0x7E, 0x7E, 0x3C, 0x00, 0x00],
        '·' => [0x00, 0x00, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00],
        '°' => [0x38, 0x6C, 0x6C, 0x38, 0x00, 0x00, 0x00, 0x00],
        '₺' => [0x30, 0x30, 0xFC, 0x30, 0xFC, 0x36, 0x3C, 0x00],
        '€' => [0x3C, 0x66, 0xFC, 0xC0, 0xFC, 0x66, 0x3C, 0x00],
        '£' => [0x38, 0x6C, 0x60, 0xF8, 0x60, 0x60, 0xFE, 0x00],
        '—' | '–' => [0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00, 0x00],
        '×' => [0x00, 0xC6, 0x6C, 0x38, 0x6C, 0xC6, 0x00, 0x00],
        '✓' => [0x00, 0x02, 0x06, 0x0C, 0xD8, 0x70, 0x20, 0x00],
        '«' => [0x00, 0x18, 0x36, 0x6C, 0x36, 0x18, 0x00, 0x00],
        '»' => [0x00, 0x30, 0xD8, 0x6C, 0xD8, 0x30, 0x00, 0x00],
        '±' => [0x18, 0x18, 0x7E, 0x18, 0x18, 0x00, 0x7E, 0x00],
        '§' => [0x3C, 0x66, 0x30, 0x6C, 0x36, 0x0C, 0x66, 0x3C],
        _ => FONT_8X8[(b'?' - 0x20) as usize],
    }
}

/// Returns a crisp `8x16` monochrome bitmap tailored to the active [`FontProfile`],
/// with dedicated high-definition 16-row diacritics for all Turkish letters!
pub fn glyph_16_for(ch: char) -> [u8; 16] {
    let base = match ch {
        'Ç' => [
            0x00, 0x3C, 0x66, 0xC6, 0xC0, 0xC0, 0xC0, 0xC0, 0xC0, 0xC6, 0x66, 0x3C, 0x18, 0x18,
            0x30, 0x00,
        ],
        'ç' => [
            0x00, 0x00, 0x00, 0x00, 0x7C, 0xC6, 0xC0, 0xC0, 0xC0, 0xC6, 0x7C, 0x18, 0x18, 0x30,
            0x00, 0x00,
        ],
        'Ğ' => [
            0x66, 0x3C, 0x00, 0x3C, 0x66, 0xC0, 0xC0, 0xC0, 0xCE, 0xCE, 0xC6, 0x66, 0x3E, 0x00,
            0x00, 0x00,
        ],
        'ğ' => [
            0x00, 0x66, 0x3C, 0x00, 0x76, 0xCC, 0xCC, 0xCC, 0xCC, 0x7C, 0x0C, 0x0C, 0xCC, 0x78,
            0x00, 0x00,
        ],
        'İ' => [
            0x18, 0x18, 0x00, 0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x3C, 0x00,
            0x00, 0x00,
        ],
        'ı' => [
            0x00, 0x00, 0x00, 0x00, 0x38, 0x38, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x3C, 0x00,
            0x00, 0x00,
        ],
        'Ö' => [
            0x66, 0x66, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x7C, 0x00,
            0x00, 0x00,
        ],
        'ö' => [
            0x00, 0x66, 0x66, 0x00, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x7C, 0x00,
            0x00, 0x00,
        ],
        'Ş' => [
            0x00, 0x7C, 0xC6, 0xC0, 0xC0, 0x7C, 0x1E, 0x06, 0x06, 0xC6, 0x7C, 0x18, 0x18, 0x30,
            0x00, 0x00,
        ],
        'ş' => [
            0x00, 0x00, 0x00, 0x00, 0x7E, 0xC0, 0xC0, 0x7C, 0x06, 0xC6, 0xFC, 0x18, 0x18, 0x30,
            0x00, 0x00,
        ],
        'Ü' => [
            0x66, 0x66, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x7C, 0x00,
            0x00, 0x00,
        ],
        'ü' => [
            0x00, 0x66, 0x66, 0x00, 0x00, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0x76, 0x76, 0x00,
            0x00, 0x00,
        ],
        _ => {
            let g8 = glyph_for(ch);
            let mut g16 = [0u8; 16];
            for r in 0..8 {
                g16[r * 2] = g8[r];
                g16[r * 2 + 1] = g8[r];
            }
            g16
        }
    };

    match active_profile() {
        FontProfile::ArtanMono => base,
        FontProfile::ArtanSans => {
            // Subtle sans-serif vertical refinement: soften blocky double-row transitions on curves
            let mut out = base;
            for r in 1..15 {
                let prev = base[r - 1];
                let cur = base[r];
                let next = base[r + 1];
                // Preserve crisp diagonals while removing stray single-row overhang artifacts
                if cur != prev && cur == next && r % 2 == 0 {
                    out[r] = cur | (prev & next);
                }
            }
            out
        }
        FontProfile::ArtanBold => {
            let mut out = [0u8; 16];
            for r in 0..16 {
                out[r] = base[r] | (base[r] >> 1);
            }
            out
        }
    }
}

/// Printable ASCII (`0x20`..'~') 8x8 bitmap font table (95 entries).
/// Bit 7 (`0x80`) corresponds to pixel column 0 (leftmost).
#[rustfmt::skip]
static FONT_8X8: [[u8; 8]; 95] = [
    // 0x20 ' '
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    // 0x21 '!'
    [0x18, 0x3C, 0x3C, 0x18, 0x18, 0x00, 0x18, 0x00],
    // 0x22 '"'
    [0x6C, 0x6C, 0x48, 0x00, 0x00, 0x00, 0x00, 0x00],
    // 0x23 '#'
    [0x6C, 0x6C, 0xFE, 0x6C, 0xFE, 0x6C, 0x6C, 0x00],
    // 0x24 '$'
    [0x18, 0x3E, 0x60, 0x3C, 0x06, 0x7C, 0x18, 0x00],
    // 0x25 '%'
    [0x00, 0xC6, 0xCC, 0x18, 0x30, 0x66, 0xC6, 0x00],
    // 0x26 '&'
    [0x38, 0x6C, 0x38, 0x76, 0xDC, 0xCC, 0x76, 0x00],
    // 0x27 '\''
    [0x18, 0x18, 0x30, 0x00, 0x00, 0x00, 0x00, 0x00],
    // 0x28 '('
    [0x0C, 0x18, 0x30, 0x30, 0x30, 0x18, 0x0C, 0x00],
    // 0x29 ')'
    [0x30, 0x18, 0x0C, 0x0C, 0x0C, 0x18, 0x30, 0x00],
    // 0x2A '*'
    [0x00, 0x66, 0x3C, 0xFF, 0x3C, 0x66, 0x00, 0x00],
    // 0x2B '+'
    [0x00, 0x18, 0x18, 0x7E, 0x18, 0x18, 0x00, 0x00],
    // 0x2C ','
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x30],
    // 0x2D '-'
    [0x00, 0x00, 0x00, 0x7E, 0x00, 0x00, 0x00, 0x00],
    // 0x2E '.'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x00],
    // 0x2F '/'
    [0x06, 0x0C, 0x18, 0x30, 0x60, 0xC0, 0x80, 0x00],
    // 0x30 '0'
    [0x7C, 0xC6, 0xCE, 0xD6, 0xE6, 0xC6, 0x7C, 0x00],
    // 0x31 '1'
    [0x18, 0x38, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x00],
    // 0x32 '2'
    [0x7C, 0xC6, 0x06, 0x1C, 0x30, 0x66, 0xFE, 0x00],
    // 0x33 '3'
    [0x7C, 0xC6, 0x06, 0x3C, 0x06, 0xC6, 0x7C, 0x00],
    // 0x34 '4'
    [0x1C, 0x3C, 0x6C, 0xCC, 0xFE, 0x0C, 0x1E, 0x00],
    // 0x35 '5'
    [0xFE, 0xC0, 0xC0, 0xFC, 0x06, 0xC6, 0x7C, 0x00],
    // 0x36 '6'
    [0x38, 0x60, 0xC0, 0xFC, 0xC6, 0xC6, 0x7C, 0x00],
    // 0x37 '7'
    [0xFE, 0xC6, 0x0C, 0x18, 0x30, 0x30, 0x30, 0x00],
    // 0x38 '8'
    [0x7C, 0xC6, 0xC6, 0x7C, 0xC6, 0xC6, 0x7C, 0x00],
    // 0x39 '9'
    [0x7C, 0xC6, 0xC6, 0x7E, 0x06, 0x0C, 0x78, 0x00],
    // 0x3A ':'
    [0x00, 0x18, 0x18, 0x00, 0x00, 0x18, 0x18, 0x00],
    // 0x3B ';'
    [0x00, 0x18, 0x18, 0x00, 0x00, 0x18, 0x18, 0x30],
    // 0x3C '<'
    [0x0C, 0x18, 0x30, 0x60, 0x30, 0x18, 0x0C, 0x00],
    // 0x3D '='
    [0x00, 0x00, 0x7E, 0x00, 0x00, 0x7E, 0x00, 0x00],
    // 0x3E '>'
    [0x60, 0x30, 0x18, 0x0C, 0x18, 0x30, 0x60, 0x00],
    // 0x3F '?'
    [0x7C, 0xC6, 0x0C, 0x18, 0x18, 0x00, 0x18, 0x00],
    // 0x40 '@'
    [0x7C, 0xC6, 0xDE, 0xDE, 0xDE, 0xC0, 0x78, 0x00],
    // 0x41 'A'
    [0x38, 0x6C, 0xC6, 0xFE, 0xC6, 0xC6, 0xC6, 0x00],
    // 0x42 'B'
    [0xFC, 0x66, 0x66, 0x7C, 0x66, 0x66, 0xFC, 0x00],
    // 0x43 'C'
    [0x3C, 0x66, 0xC0, 0xC0, 0xC0, 0x66, 0x3C, 0x00],
    // 0x44 'D'
    [0xF8, 0x6C, 0x66, 0x66, 0x66, 0x6C, 0xF8, 0x00],
    // 0x45 'E'
    [0xFE, 0x62, 0x68, 0x78, 0x68, 0x62, 0xFE, 0x00],
    // 0x46 'F'
    [0xFE, 0x62, 0x68, 0x78, 0x68, 0x60, 0xF0, 0x00],
    // 0x47 'G'
    [0x3C, 0x66, 0xC0, 0xC0, 0xCE, 0x66, 0x3E, 0x00],
    // 0x48 'H'
    [0xC6, 0xC6, 0xC6, 0xFE, 0xC6, 0xC6, 0xC6, 0x00],
    // 0x49 'I'
    [0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00],
    // 0x4A 'J'
    [0x1E, 0x0C, 0x0C, 0x0C, 0xCC, 0xCC, 0x78, 0x00],
    // 0x4B 'K'
    [0xE6, 0x66, 0x6C, 0x78, 0x6C, 0x66, 0xE6, 0x00],
    // 0x4C 'L'
    [0xF0, 0x60, 0x60, 0x60, 0x62, 0x66, 0xFE, 0x00],
    // 0x4D 'M'
    [0xC6, 0xEE, 0xFE, 0xFE, 0xD6, 0xC6, 0xC6, 0x00],
    // 0x4E 'N'
    [0xC6, 0xE6, 0xF6, 0xDE, 0xCE, 0xC6, 0xC6, 0x00],
    // 0x4F 'O'
    [0x7C, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00],
    // 0x50 'P'
    [0xFC, 0x66, 0x66, 0x7C, 0x60, 0x60, 0xF0, 0x00],
    // 0x51 'Q'
    [0x7C, 0xC6, 0xC6, 0xC6, 0xD6, 0xDE, 0x7C, 0x06],
    // 0x52 'R'
    [0xFC, 0x66, 0x66, 0x7C, 0x6C, 0x66, 0xE6, 0x00],
    // 0x53 'S'
    [0x7C, 0xC6, 0x60, 0x38, 0x0C, 0xC6, 0x7C, 0x00],
    // 0x54 'T'
    [0x7E, 0x5A, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00],
    // 0x55 'U'
    [0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00],
    // 0x56 'V'
    [0xC6, 0xC6, 0xC6, 0xC6, 0x6C, 0x38, 0x10, 0x00],
    // 0x57 'W'
    [0xC6, 0xC6, 0xD6, 0xFE, 0xFE, 0xEE, 0xC6, 0x00],
    // 0x58 'X'
    [0xC6, 0x6C, 0x38, 0x38, 0x6C, 0xC6, 0xC6, 0x00],
    // 0x59 'Y'
    [0x66, 0x66, 0x66, 0x3C, 0x18, 0x18, 0x3C, 0x00],
    // 0x5A 'Z'
    [0xFE, 0xC6, 0x8C, 0x18, 0x32, 0x66, 0xFE, 0x00],
    // 0x5B '['
    [0x3C, 0x30, 0x30, 0x30, 0x30, 0x30, 0x3C, 0x00],
    // 0x5C '\\'
    [0xC0, 0x60, 0x30, 0x18, 0x0C, 0x06, 0x02, 0x00],
    // 0x5D ']'
    [0x3C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x3C, 0x00],
    // 0x5E '^'
    [0x10, 0x38, 0x6C, 0xC6, 0x00, 0x00, 0x00, 0x00],
    // 0x5F '_'
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF],
    // 0x60 '`'
    [0x30, 0x18, 0x0C, 0x00, 0x00, 0x00, 0x00, 0x00],
    // 0x61 'a'
    [0x00, 0x00, 0x78, 0x0C, 0x7C, 0xCC, 0x76, 0x00],
    // 0x62 'b'
    [0xE0, 0x60, 0x7C, 0x66, 0x66, 0x66, 0xDC, 0x00],
    // 0x63 'c'
    [0x00, 0x00, 0x7C, 0xC6, 0xC0, 0xC6, 0x7C, 0x00],
    // 0x64 'd'
    [0x1C, 0x0C, 0x7C, 0xCC, 0xCC, 0xCC, 0x76, 0x00],
    // 0x65 'e'
    [0x00, 0x00, 0x7C, 0xC6, 0xFE, 0xC0, 0x7C, 0x00],
    // 0x66 'f'
    [0x3C, 0x66, 0x60, 0xF8, 0x60, 0x60, 0xF0, 0x00],
    // 0x67 'g'
    [0x00, 0x00, 0x76, 0xCC, 0xCC, 0x7C, 0x0C, 0xF8],
    // 0x68 'h'
    [0xE0, 0x60, 0x6C, 0x76, 0x66, 0x66, 0xE6, 0x00],
    // 0x69 'i'
    [0x18, 0x00, 0x38, 0x18, 0x18, 0x18, 0x3C, 0x00],
    // 0x6A 'j'
    [0x06, 0x00, 0x0E, 0x06, 0x06, 0x66, 0x66, 0x3C],
    // 0x6B 'k'
    [0xE0, 0x60, 0x66, 0x6C, 0x78, 0x6C, 0xE6, 0x00],
    // 0x6C 'l'
    [0x38, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00],
    // 0x6D 'm'
    [0x00, 0x00, 0xEC, 0xFE, 0xD6, 0xC6, 0xC6, 0x00],
    // 0x6E 'n'
    [0x00, 0x00, 0xDC, 0x66, 0x66, 0x66, 0x66, 0x00],
    // 0x6F 'o'
    [0x00, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0x7C, 0x00],
    // 0x70 'p'
    [0x00, 0x00, 0xDC, 0x66, 0x66, 0x7C, 0x60, 0xF0],
    // 0x71 'q'
    [0x00, 0x00, 0x76, 0xCC, 0xCC, 0x7C, 0x0C, 0x1E],
    // 0x72 'r'
    [0x00, 0x00, 0xDC, 0x76, 0x60, 0x60, 0xF0, 0x00],
    // 0x73 's'
    [0x00, 0x00, 0x7E, 0xC0, 0x7C, 0x06, 0xFC, 0x00],
    // 0x74 't'
    [0x30, 0x30, 0xFC, 0x30, 0x30, 0x36, 0x1C, 0x00],
    // 0x75 'u'
    [0x00, 0x00, 0xCC, 0xCC, 0xCC, 0xCC, 0x76, 0x00],
    // 0x76 'v'
    [0x00, 0x00, 0xC6, 0xC6, 0xC6, 0x6C, 0x38, 0x00],
    // 0x77 'w'
    [0x00, 0x00, 0xC6, 0xD6, 0xFE, 0xFE, 0x6C, 0x00],
    // 0x78 'x'
    [0x00, 0x00, 0xC6, 0x6C, 0x38, 0x6C, 0xC6, 0x00],
    // 0x79 'y'
    [0x00, 0x00, 0xC6, 0xC6, 0xC6, 0x7E, 0x06, 0xFC],
    // 0x7A 'z'
    [0x00, 0x00, 0xFE, 0x8C, 0x18, 0x32, 0xFE, 0x00],
    // 0x7B '{'
    [0x1C, 0x30, 0x30, 0xE0, 0x30, 0x30, 0x1C, 0x00],
    // 0x7C '|'
    [0x18, 0x18, 0x18, 0x00, 0x18, 0x18, 0x18, 0x00],
    // 0x7D '}'
    [0xE0, 0x30, 0x30, 0x1C, 0x30, 0x30, 0xE0, 0x00],
    // 0x7E '~'
    [0x76, 0xDC, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
];
