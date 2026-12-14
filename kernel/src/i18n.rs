//! # Artan OS Localization & `.artloc` Language Engine (`kernel/src/i18n.rs`)
//!
//! Live multi-language localization subsystem backed by UTF-8 `.artloc` v1
//! catalogs in `/System/Languages/*.artloc` and persisted in
//! `/Data/System/locale.cfg`.
//!
//! ## Features
//! - Dynamically discovers all `/System/Languages/*.artloc` packs at boot and on demand.
//! - Resolves keys through active locale `.artloc` -> `@fallback` (`en-US.artloc`) -> caller default.
//! - Supports `{placeholder}` formatting via `artan_shared::artloc::format_placeholders`.
//! - Broadcasts `WIN_EVENT_LANG_CHANGED` to all Ring 3 GUI windows and triggers an
//!   immediate desktop redraw on every live language switch.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering};

use artan_shared::artloc::{
    self, format_placeholders, is_artloc_path, locale_eq, locale_matches_base, parse_entries,
    parse_header, unescape_into, DEFAULT_LOCALE, SYSTEM_LANGUAGES_DIR,
};

use crate::fs::{self, VfsNodeKind};
use crate::serial_println;
use crate::sync::IrqSpinLock;

pub const LOCALE_CFG_PATH: &str = "/Data/System/locale.cfg";

/// Metadata descriptor for a discovered system `.artloc` language pack.
#[derive(Debug, Clone)]
pub struct LocaleDescriptor {
    pub code: String,
    pub name: String,
    pub english_name: String,
    pub fallback: String,
}

/// Legacy quick-access enum preserved for compact callers (`tr-TR` / `en-US`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    Turkish = 0,
    English = 1,
}

#[allow(dead_code)]
impl Language {
    pub const fn code(self) -> &'static str {
        match self {
            Self::Turkish => "tr-TR",
            Self::English => "en-US",
        }
    }

    pub const fn short_slug(self) -> &'static str {
        match self {
            Self::Turkish => "tr",
            Self::English => "en",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Turkish => "Türkçe (tr-TR)",
            Self::English => "English (en-US)",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        let t = s.trim();
        if locale_eq(t, "tr")
            || locale_eq(t, "tr-TR")
            || t.eq_ignore_ascii_case("turkce")
            || t.eq_ignore_ascii_case("turkish")
            || t == "0"
        {
            Some(Self::Turkish)
        } else if locale_eq(t, "en")
            || locale_eq(t, "en-US")
            || t.eq_ignore_ascii_case("english")
            || t == "1"
        {
            Some(Self::English)
        } else {
            None
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Turkish,
            _ => Self::English,
        }
    }
}

struct I18nState {
    active_code: String,
    active_name: String,
    active_entries: Vec<(String, String)>,
    fallback_entries: Vec<(String, String)>,
    available: Vec<LocaleDescriptor>,
}

impl I18nState {
    const fn new() -> Self {
        Self {
            active_code: String::new(),
            active_name: String::new(),
            active_entries: Vec::new(),
            fallback_entries: Vec::new(),
            available: Vec::new(),
        }
    }
}

static ACTIVE_LANG_HINT: AtomicU8 = AtomicU8::new(Language::English as u8);
static STATE: IrqSpinLock<I18nState> = IrqSpinLock::new(I18nState::new());

/// Scans `/System/Languages/` for all `.artloc` language packs and parses their metadata headers.
fn scan_system_locales() -> Vec<LocaleDescriptor> {
    let mut found = Vec::new();
    if let Ok(entries) = fs::list_dir(SYSTEM_LANGUAGES_DIR) {
        for ent in entries {
            if ent.kind != VfsNodeKind::File || !is_artloc_path(&ent.name) {
                continue;
            }
            let path = format!("{}/{}", SYSTEM_LANGUAGES_DIR, ent.name);
            let stem = &ent.name[..ent.name.len().saturating_sub(artloc::ARTLOC_EXTENSION.len())];
            let mut desc = LocaleDescriptor {
                code: String::from(stem),
                name: String::from(stem),
                english_name: String::from(stem),
                fallback: String::from(DEFAULT_LOCALE),
            };
            if let Ok(bytes) = fs::read_file(&path) {
                if let Ok(text) = core::str::from_utf8(&bytes) {
                    let hdr = parse_header(text);
                    if !hdr.locale.is_empty() {
                        desc.code = String::from(hdr.locale);
                    }
                    if !hdr.name.is_empty() {
                        desc.name = String::from(hdr.name);
                    }
                    if !hdr.english_name.is_empty() {
                        desc.english_name = String::from(hdr.english_name);
                    } else {
                        desc.english_name = desc.name.clone();
                    }
                    if !hdr.fallback.is_empty() {
                        desc.fallback = String::from(hdr.fallback);
                    }
                }
            }
            found.push(desc);
        }
    }
    found.sort_by(|a, b| a.code.cmp(&b.code));
    if found.is_empty() {
        found.push(LocaleDescriptor {
            code: String::from(DEFAULT_LOCALE),
            name: String::from("English"),
            english_name: String::from("English (US)"),
            fallback: String::from(DEFAULT_LOCALE),
        });
    }
    found
}

/// Loads and parses a `.artloc` catalog from `/System/Languages/<code>.artloc` into dotted `(key, value)` pairs.
fn load_artloc_table(code: &str) -> (String, String, Vec<(String, String)>) {
    let path = format!("{}/{}{}", SYSTEM_LANGUAGES_DIR, code, artloc::ARTLOC_EXTENSION);
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut display_name = String::from(code);
    let mut fallback = String::from(DEFAULT_LOCALE);

    if let Ok(bytes) = fs::read_file(&path) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            let hdr = parse_header(text);
            if !hdr.name.is_empty() {
                display_name = String::from(hdr.name);
            }
            if !hdr.fallback.is_empty() {
                fallback = String::from(hdr.fallback);
            }
            parse_entries(text, |section, key, raw_val| {
                let full_key = if section.is_empty() {
                    String::from(key)
                } else {
                    format!("{}.{}", section, key)
                };
                let mut val = String::with_capacity(raw_val.len());
                let _ = unescape_into(raw_val, &mut val);
                if let Some(existing) = entries.iter_mut().find(|(k, _)| *k == full_key) {
                    existing.1 = val;
                } else {
                    entries.push((full_key, val));
                }
            });
        }
    }

    (display_name, fallback, entries)
}

fn resolve_locale_code<'a>(query: &str, available: &'a [LocaleDescriptor]) -> Option<&'a LocaleDescriptor> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    // Check explicit shorthand aliases first (`tr`, `turkce`, `en`, `english`).
    let normalized = if let Some(l) = Language::from_str(q) {
        l.code()
    } else {
        q
    };
    if let Some(exact) = available.iter().find(|d| locale_eq(&d.code, normalized)) {
        return Some(exact);
    }
    available
        .iter()
        .find(|d| locale_matches_base(&d.code, normalized))
}

fn update_lang_hint(code: &str) {
    let hint = if locale_matches_base(code, "tr") {
        Language::Turkish
    } else {
        Language::English
    };
    ACTIVE_LANG_HINT.store(hint as u8, Ordering::Relaxed);
}

/// Initializes localization from `/Data/System/locale.cfg` and `/System/Languages/*.artloc`.
pub fn init() {
    let available = scan_system_locales();
    let mut requested = String::from(DEFAULT_LOCALE);

    if let Ok(bytes) = fs::read_file(LOCALE_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    if k.trim() == "lang" || k.trim() == "locale" {
                        let val = v.trim();
                        if !val.is_empty() {
                            requested = String::from(val);
                        }
                    }
                }
            }
        }
    }

    let resolved = resolve_locale_code(&requested, &available)
        .or_else(|| resolve_locale_code(DEFAULT_LOCALE, &available))
        .unwrap_or(&available[0])
        .clone();

    let (active_name, fallback_code, active_entries) = load_artloc_table(&resolved.code);
    let fallback_entries = if locale_eq(&resolved.code, &fallback_code) {
        Vec::new()
    } else {
        load_artloc_table(&fallback_code).2
    };

    update_lang_hint(&resolved.code);
    let count = active_entries.len();
    let avail_count = available.len();
    {
        let mut st = STATE.lock();
        st.active_code = resolved.code.clone();
        st.active_name = active_name;
        st.active_entries = active_entries;
        st.fallback_entries = fallback_entries;
        st.available = available;
    }

    serial_println!(
        "[I18N] Active locale='{}' ({} .artloc keys loaded, {} packs discovered in {}).",
        resolved.code,
        count,
        avail_count,
        SYSTEM_LANGUAGES_DIR
    );
}

/// Returns the active UI language hint (lock-free).
#[inline]
#[allow(dead_code)]
pub fn lang() -> Language {
    Language::from_u8(ACTIVE_LANG_HINT.load(Ordering::Relaxed))
}

/// Returns `true` when English (`en-*`) is active.
#[inline]
#[allow(dead_code)]
pub fn is_english() -> bool {
    lang() == Language::English
}

/// Returns the active BCP-47 locale code (e.g. `"en-US"`, `"tr-TR"`).
pub fn active_code() -> String {
    let st = STATE.lock();
    if st.active_code.is_empty() {
        String::from(DEFAULT_LOCALE)
    } else {
        st.active_code.clone()
    }
}

/// Returns the native display name of the active locale (e.g. `"English"`, `"Türkçe"`).
pub fn active_name() -> String {
    let st = STATE.lock();
    if st.active_name.is_empty() {
        String::from("English")
    } else {
        st.active_name.clone()
    }
}

/// Returns the number of loaded translation keys in the active `.artloc` catalog.
pub fn active_key_count() -> usize {
    STATE.lock().active_entries.len()
}

/// Re-scans `/System/Languages/*.artloc` and returns all installed language packs.
pub fn available_locales() -> Vec<LocaleDescriptor> {
    let scanned = scan_system_locales();
    STATE.lock().available = scanned.clone();
    scanned
}

/// Switches the active system language by locale code or alias (e.g. `"tr-TR"`, `"tr"`, `"en-US"`),
/// persists `/Data/System/locale.cfg`, notifies all Ring 3 windows (`WIN_EVENT_LANG_CHANGED`),
/// and schedules an immediate desktop compositor redraw.
pub fn set_locale(code_or_alias: &str) -> Result<LocaleDescriptor, &'static str> {
    let available = scan_system_locales();
    let target = resolve_locale_code(code_or_alias, &available)
        .ok_or("Locale pack not found in /System/Languages/*.artloc")?
        .clone();

    let (active_name, fallback_code, active_entries) = load_artloc_table(&target.code);
    let fallback_entries = if locale_eq(&target.code, &fallback_code) {
        Vec::new()
    } else {
        load_artloc_table(&fallback_code).2
    };

    update_lang_hint(&target.code);
    let count = active_entries.len();
    {
        let mut st = STATE.lock();
        st.active_code = target.code.clone();
        st.active_name = active_name;
        st.active_entries = active_entries;
        st.fallback_entries = fallback_entries;
        st.available = available;
    }

    let body = format!(
        "# Artan OS System Locale (.artloc)\nlang={}\n",
        target.code
    );
    let _ = fs::write_file(LOCALE_CFG_PATH, body.as_bytes());
    crate::ui::ipc::notify_lang_changed();
    crate::ui::request_redraw();
    serial_println!(
        "[I18N] Switched active locale -> '{}' ({}, {} keys).",
        target.code,
        target.name,
        count
    );
    Ok(target)
}

/// Switches active language using the legacy [`Language`] enum.
#[allow(dead_code)]
pub fn set_lang(lang: Language) {
    let _ = set_locale(lang.code());
}

/// Cycles to the next discovered `.artloc` language pack in `/System/Languages/`.
pub fn cycle_locale() -> LocaleDescriptor {
    let available = available_locales();
    let cur = active_code();
    let idx = available
        .iter()
        .position(|d| locale_eq(&d.code, &cur))
        .unwrap_or(0);
    let next = &available[(idx + 1) % available.len()];
    set_locale(&next.code).unwrap_or_else(|_| next.clone())
}

/// Looks up a dotted `.artloc` key in the active locale catalog, falling back to `@fallback` (`en-US.artloc`).
/// Returns `None` if neither system catalog defines the key.
pub fn tr_opt(key: &str) -> Option<String> {
    let st = STATE.lock();
    for (k, v) in &st.active_entries {
        if k == key {
            return Some(v.clone());
        }
    }
    for (k, v) in &st.fallback_entries {
        if k == key {
            return Some(v.clone());
        }
    }
    None
}

/// Looks up a dotted `.artloc` key in the active system catalog, falling back to `en-US.artloc` and then `default_val`.
pub fn tr(key: &str, default_val: &str) -> String {
    tr_opt(key).unwrap_or_else(|| String::from(default_val))
}

/// Looks up a dotted `.artloc` template and formats `{placeholder}` arguments.
pub fn tr_fmt(key: &str, default_val: &str, args: &[(&str, &str)]) -> String {
    let tpl = tr(key, default_val);
    let mut out = String::with_capacity(tpl.len() + 16);
    let _ = format_placeholders(&tpl, args, &mut out);
    out
}

/// Convenience bilingual helper picking between Turkish and English literals directly.
#[allow(dead_code)]
#[inline]
pub fn pick<'a>(tr_text: &'a str, en_text: &'a str) -> &'a str {
    if is_english() {
        en_text
    } else {
        tr_text
    }
}
