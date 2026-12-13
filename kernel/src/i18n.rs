//! # Artan OS Localization & Language Engine (`kernel/src/i18n.rs`)
//!
//! Phase 12 live bilingual localization engine backed by `/System/Languages/*.txt`
//! (`tr-TR.txt` and `en-US.txt`) and persisted in `/Data/System/locale.cfg`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering};

use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const LOCALE_CFG_PATH: &str = "/Data/System/locale.cfg";

/// Supported Artan OS UI languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Language {
    Turkish = 0,
    English = 1,
}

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
        match s.trim() {
            "tr" | "tr-TR" | "TR" | "turkce" | "Turkish" | "0" => Some(Self::Turkish),
            "en" | "en-US" | "EN" | "english" | "English" | "1" => Some(Self::English),
            _ => None,
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::English,
            _ => Self::Turkish,
        }
    }
}

static ACTIVE_LANG: AtomicU8 = AtomicU8::new(Language::English as u8);
static TRANSLATIONS: IrqSpinLock<Vec<(String, String)>> = IrqSpinLock::new(Vec::new());

/// Initializes localization from `/Data/System/locale.cfg` and `/System/Languages/<code>.txt`.
pub fn init() {
    let mut lang = Language::English;
    if let Ok(bytes) = fs::read_file(LOCALE_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    if k.trim() == "lang" {
                        if let Some(parsed) = Language::from_str(v) {
                            lang = parsed;
                        }
                    }
                }
            }
        }
    }
    ACTIVE_LANG.store(lang as u8, Ordering::Relaxed);
    reload_table(lang);
    serial_println!(
        "[I18N] Active locale='{}' ({} catalog entries).",
        lang.code(),
        TRANSLATIONS.lock().len()
    );
}

fn reload_table(lang: Language) {
    let path = format!("/System/Languages/{}.txt", lang.code());
    let mut entries = Vec::new();
    if let Ok(bytes) = fs::read_file(&path) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            for line in text.lines() {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = trimmed.split_once('=') {
                    entries.push((String::from(k.trim()), String::from(v.trim())));
                }
            }
        }
    }
    *TRANSLATIONS.lock() = entries;
}

/// Returns the active UI language (lock-free).
#[inline]
pub fn lang() -> Language {
    Language::from_u8(ACTIVE_LANG.load(Ordering::Relaxed))
}

/// Returns `true` when English (`en-US`) is active.
#[inline]
pub fn is_english() -> bool {
    lang() == Language::English
}

/// Switches active language live, reloads the catalog, and persists `/Data/System/locale.cfg`.
pub fn set_lang(lang: Language) {
    ACTIVE_LANG.store(lang as u8, Ordering::Relaxed);
    reload_table(lang);
    let body = format!("# Artan OS Locale (Phase 12)\nlang={}\n", lang.code());
    let _ = fs::write_file(LOCALE_CFG_PATH, body.as_bytes());
    serial_println!("[I18N] Switched locale -> '{}'.", lang.code());
}

/// Looks up a translation key from `/System/Languages/<active>.txt`, falling back to `default_val`.
pub fn tr(key: &str, default_val: &str) -> String {
    let table = TRANSLATIONS.lock();
    for (k, v) in table.iter() {
        if k == key {
            return v.clone();
        }
    }
    String::from(default_val)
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
