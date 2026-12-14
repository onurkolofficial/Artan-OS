//! # Artan OS Ring 3 Localization SDK (`sdk/libartan/src/locale.rs`)
//!
//! First-class developer API for `.artloc` v1 localization in standalone
//! Ring 3 Artan OS applications (`*.artapp`).
//!
//! ## Capabilities for App Developers
//! 1. **Reuse System Translations Directly** — query any key from Artan OS's
//!    active `/System/Languages/<code>.artloc` catalog via [`tr_sys`] / [`tr_sys_fmt`]
//!    or through [`LocaleCatalog::tr`].
//! 2. **Define Custom Keys in Code** — call [`LocaleCatalog::set_for`] or
//!    [`LocaleCatalog::set`] to declare app-specific strings right in Rust.
//! 3. **Bundle Per-App `.artloc` Files inside `.artapp`** — place `locales/en-US.artloc`,
//!    `locales/tr-TR.artloc`, etc. in your app folder; `build-app.ps1` / `artapp-pack`
//!    automatically packs them into `section_kind::LOCALES` (`5`), and
//!    [`LocaleCatalog::for_current_app`] extracts and hot-reloads them automatically!
//! 4. **Load External `.artloc` Files or Directories** — load runtime overrides from
//!    VFS via [`LocaleCatalog::load_artloc_file`] or [`LocaleCatalog::load_artloc_dir`].
//! 5. **Live Language Switching** — handle `AppHandler::onLanguageChanged` in
//!    `libartan-ui` and call `self.loc.reload()` to re-translate your live window!

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

pub use artan_shared::artloc::{locale_eq, locale_matches_base};
use artan_shared::artapp::{find_section, section_kind};
use artan_shared::artloc::{
    find_bundle_locale, format_placeholders, parse_entries, unescape_into, ARTLOC_EXTENSION,
    DEFAULT_LOCALE,
};

use crate::{exec_path, get_locale, list_locales_raw, read_file_vec, translate_system};

/// Metadata describing an installed system `.artloc` language pack.
#[derive(Debug, Clone)]
pub struct LocaleInfo {
    /// BCP-47 locale tag (e.g. `"en-US"`, `"tr-TR"`).
    pub code: String,
    /// Native display name (e.g. `"Türkçe"`, `"English"`).
    pub name: String,
    /// English display name (e.g. `"Turkish"`, `"English (US)"`).
    pub english_name: String,
}

/// Returns the active system locale code (e.g. `"en-US"` or `"tr-TR"`).
pub fn active_locale() -> String {
    let code = get_locale();
    if code.is_empty() {
        String::from(DEFAULT_LOCALE)
    } else {
        code
    }
}

/// Returns all system `.artloc` language packs installed under `/System/Languages/`.
pub fn available_locales() -> Vec<LocaleInfo> {
    let raw = list_locales_raw();
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        let mut parts = t.splitn(3, '|');
        let code = parts.next().unwrap_or("").trim();
        let name = parts.next().unwrap_or(code).trim();
        let en_name = parts.next().unwrap_or(name).trim();
        if !code.is_empty() {
            out.push(LocaleInfo {
                code: String::from(code),
                name: String::from(name),
                english_name: String::from(en_name),
            });
        }
    }
    out
}

/// Looks up a dotted key directly from the Artan OS system `.artloc` catalog
/// (active locale -> system `en-US.artloc` -> `default_val`).
pub fn tr_sys(key: &str, default_val: &str) -> String {
    translate_system(key).unwrap_or_else(|| String::from(default_val))
}

/// Looks up a dotted key from the Artan OS system `.artloc` catalog and formats `{placeholder}` tokens.
pub fn tr_sys_fmt(key: &str, default_val: &str, args: &[(&str, &str)]) -> String {
    let tpl = tr_sys(key, default_val);
    let mut out = String::with_capacity(tpl.len() + 16);
    let _ = format_placeholders(&tpl, args, &mut out);
    out
}

/// Formats `{placeholder}` arguments into an already-resolved template string.
pub fn format_str(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let _ = format_placeholders(template, args, &mut out);
    out
}

fn parse_into_table(src: &str, dst: &mut Vec<(String, String)>) {
    parse_entries(src, |section, key, raw_val| {
        let full_key = if section.is_empty() {
            String::from(key)
        } else {
            format!("{}.{}", section, key)
        };
        let mut val = String::with_capacity(raw_val.len());
        let _ = unescape_into(raw_val, &mut val);
        upsert(dst, full_key, val);
    });
}

fn upsert(table: &mut Vec<(String, String)>, key: String, val: String) {
    if let Some(ent) = table.iter_mut().find(|(k, _)| *k == key) {
        ent.1 = val;
    } else {
        table.push((key, val));
    }
}

fn find_in<'a>(table: &'a [(String, String)], key: &str) -> Option<&'a str> {
    table
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// Application localization catalog unifying custom developer keys, embedded `.artapp`
/// `.artloc` bundles, external `.artloc` files, and Artan OS system translations.
pub struct LocaleCatalog {
    app_id: String,
    active_code: String,
    /// Optional raw UTF-8 `.artloc` bundle extracted from the app's `.artapp` `LOCALES` section.
    embedded_bundle: Option<String>,
    /// Additional inline `.artloc` sources registered via `load_artloc_str`.
    inline_sources: Vec<String>,
    /// External VFS `.artloc` file paths registered via `load_artloc_file`.
    file_sources: Vec<String>,
    /// External VFS directories containing `<code>.artloc` packs (`load_artloc_dir`).
    dir_sources: Vec<String>,
    /// Developer custom keys registered per-locale via `set_for(locale, key, val)`.
    custom_localized: Vec<(String, String, String)>,
    /// Developer custom fallback keys registered via `set(key, val)`.
    custom_universal: Vec<(String, String)>,
    /// Materialized active-locale entries parsed from embedded + external + inline sources.
    active_entries: Vec<(String, String)>,
    /// Materialized `en-US` fallback entries parsed from embedded + external + inline sources.
    fallback_entries: Vec<(String, String)>,
}

impl LocaleCatalog {
    /// Creates an empty catalog that transparently delegates to Artan OS system `.artloc` keys
    /// plus any custom keys or `.artloc` files added by the developer.
    pub fn new() -> Self {
        Self {
            app_id: String::new(),
            active_code: active_locale(),
            embedded_bundle: None,
            inline_sources: Vec::new(),
            file_sources: Vec::new(),
            dir_sources: Vec::new(),
            custom_localized: Vec::new(),
            custom_universal: Vec::new(),
            active_entries: Vec::new(),
            fallback_entries: Vec::new(),
        }
    }

    /// Creates a catalog for the currently running `.artapp` process (`app_id`).
    ///
    /// Automatically:
    /// - Queries `SYS_GET_EXEC_PATH` and extracts the embedded `section_kind::LOCALES` `.artloc`
    ///   bundle from the running `.artapp` package (if present).
    /// - Checks `/Data/Artan/locales/<app_id>/` for optional user/developer `.artloc` overrides.
    /// - Resolves shared system keys (`common.*`, `dialog.*`, etc.) automatically via `SYS_TRANSLATE`.
    pub fn for_current_app(app_id: &str) -> Self {
        let pkg = exec_path();
        Self::from_artapp_path(app_id, &pkg)
    }

    /// Creates a catalog loading an explicit `.artapp` package path's `section_kind::LOCALES` bundle.
    pub fn from_artapp_path(app_id: &str, pkg_path: &str) -> Self {
        let mut cat = Self::new();
        cat.app_id = String::from(app_id);

        if !app_id.is_empty() {
            cat.dir_sources
                .push(format!("/Data/Artan/locales/{}", app_id));
        }

        if !pkg_path.is_empty() {
            if let Some(bytes) = read_file_vec(pkg_path) {
                if let Some(loc_sec) = find_section(&bytes, section_kind::LOCALES) {
                    if let Ok(text) = core::str::from_utf8(loc_sec) {
                        cat.embedded_bundle = Some(String::from(text));
                    }
                }
            }
        }

        cat.reload();
        cat
    }

    /// Returns the currently active BCP-47 locale code (e.g. `"en-US"`, `"tr-TR"`).
    #[inline]
    pub fn locale(&self) -> &str {
        &self.active_code
    }

    /// Registers a developer custom key across all locales (overrides system keys, overridden by `set_for`).
    pub fn set(&mut self, key: &str, value: &str) -> &mut Self {
        upsert(
            &mut self.custom_universal,
            String::from(key),
            String::from(value),
        );
        self
    }

    /// Registers a developer custom translation key for a specific locale (e.g. `"tr-TR"` or `"en-US"`).
    pub fn set_for(&mut self, locale_code: &str, key: &str, value: &str) -> &mut Self {
        if let Some(ent) = self
            .custom_localized
            .iter_mut()
            .find(|(loc, k, _)| locale_eq(loc, locale_code) && k == key)
        {
            ent.2 = String::from(value);
        } else {
            self.custom_localized.push((
                String::from(locale_code),
                String::from(key),
                String::from(value),
            ));
        }
        self
    }

    /// Parses and registers an inline `.artloc` string (single-locale or `@@locale=` multi-locale bundle).
    pub fn load_artloc_str(&mut self, artloc_src: &str) -> &mut Self {
        self.inline_sources.push(String::from(artloc_src));
        self.rebuild_materialized();
        self
    }

    /// Loads a standalone `.artloc` file from VFS and remembers it across [`Self::reload`] calls.
    pub fn load_artloc_file(&mut self, vfs_path: &str) -> bool {
        let ok = read_file_vec(vfs_path).is_some();
        if !self.file_sources.iter().any(|p| p == vfs_path) {
            self.file_sources.push(String::from(vfs_path));
        }
        self.rebuild_materialized();
        ok
    }

    /// Registers a VFS directory containing `<code>.artloc` files (e.g. `/Artan/Apps/myapp/locales`).
    /// On every [`Self::reload`], loads `<dir>/<active_locale>.artloc` and `<dir>/en-US.artloc`.
    pub fn load_artloc_dir(&mut self, dir_path: &str) -> &mut Self {
        let clean = dir_path.trim_end_matches('/');
        if !self.dir_sources.iter().any(|d| d == clean) {
            self.dir_sources.push(String::from(clean));
        }
        self.rebuild_materialized();
        self
    }

    /// Re-queries the active OS locale (`SYS_GET_LOCALE`) and reloads all embedded & external `.artloc` sources.
    /// Call this inside `AppHandler::onLanguageChanged`.
    pub fn reload(&mut self) {
        self.active_code = active_locale();
        self.rebuild_materialized();
    }

    fn rebuild_materialized(&mut self) {
        self.active_entries.clear();
        self.fallback_entries.clear();

        let active = self.active_code.clone();
        let load_fallback = !locale_eq(&active, DEFAULT_LOCALE);

        // 1. Embedded `.artapp` `section_kind::LOCALES` bundle
        if let Some(ref bundle) = self.embedded_bundle {
            if let Some(slice) = find_bundle_locale(bundle, &active) {
                parse_into_table(slice, &mut self.active_entries);
            }
            if load_fallback {
                if let Some(slice) = find_bundle_locale(bundle, DEFAULT_LOCALE) {
                    parse_into_table(slice, &mut self.fallback_entries);
                }
            }
        }

        // 2. Inline `.artloc` strings (`load_artloc_str`)
        for src in &self.inline_sources {
            if let Some(slice) = find_bundle_locale(src, &active) {
                parse_into_table(slice, &mut self.active_entries);
            }
            if load_fallback {
                if let Some(slice) = find_bundle_locale(src, DEFAULT_LOCALE) {
                    parse_into_table(slice, &mut self.fallback_entries);
                }
            }
        }

        // 3. Explicit external `.artloc` files (`load_artloc_file`)
        for path in &self.file_sources {
            if let Some(bytes) = read_file_vec(path) {
                if let Ok(text) = core::str::from_utf8(&bytes) {
                    if let Some(slice) = find_bundle_locale(text, &active) {
                        parse_into_table(slice, &mut self.active_entries);
                    }
                    if load_fallback {
                        if let Some(slice) = find_bundle_locale(text, DEFAULT_LOCALE) {
                            parse_into_table(slice, &mut self.fallback_entries);
                        }
                    }
                }
            }
        }

        // 4. Directory `.artloc` packs (`/Data/Artan/locales/<app_id>/<code>.artloc` & `load_artloc_dir`)
        for dir in &self.dir_sources {
            let active_file = format!("{}/{}{}", dir, active, ARTLOC_EXTENSION);
            if let Some(bytes) = read_file_vec(&active_file) {
                if let Ok(text) = core::str::from_utf8(&bytes) {
                    parse_into_table(text, &mut self.active_entries);
                }
            }
            if load_fallback {
                let fb_file = format!("{}/{}{}", dir, DEFAULT_LOCALE, ARTLOC_EXTENSION);
                if let Some(bytes) = read_file_vec(&fb_file) {
                    if let Ok(text) = core::str::from_utf8(&bytes) {
                        parse_into_table(text, &mut self.fallback_entries);
                    }
                }
            }
        }
    }

    fn lookup_custom_for(&self, target_locale: &str, key: &str) -> Option<&str> {
        // Exact locale match first, then primary-language subtag match.
        if let Some((_, _, v)) = self
            .custom_localized
            .iter()
            .find(|(loc, k, _)| k == key && locale_eq(loc, target_locale))
        {
            return Some(v.as_str());
        }
        self.custom_localized
            .iter()
            .find(|(loc, k, _)| k == key && locale_matches_base(loc, target_locale))
            .map(|(_, _, v)| v.as_str())
    }

    /// Resolves `key` using the full 6-tier Artan OS localization hierarchy:
    /// 1. Developer custom code translation for the active locale (`set_for`)
    /// 2. App's active `.artloc` sources (external overrides -> inline -> `.artapp` embedded bundle)
    /// 3. Developer universal custom key (`set`)
    /// 4. Artan OS system `.artloc` catalog (`SYS_TRANSLATE`: active locale -> system `en-US.artloc`)
    /// 5. App's `en-US` fallback translation (`set_for("en-US", ...)` / app `en-US.artloc`)
    /// 6. Caller's inline `fallback` string
    pub fn tr(&self, key: &str, fallback: &str) -> String {
        if let Some(v) = self.lookup_custom_for(&self.active_code, key) {
            return String::from(v);
        }
        if let Some(v) = find_in(&self.active_entries, key) {
            return String::from(v);
        }
        if let Some(v) = find_in(&self.custom_universal, key) {
            return String::from(v);
        }
        if let Some(v) = translate_system(key) {
            return v;
        }
        if let Some(v) = self.lookup_custom_for(DEFAULT_LOCALE, key) {
            return String::from(v);
        }
        if let Some(v) = find_in(&self.fallback_entries, key) {
            return String::from(v);
        }
        String::from(fallback)
    }

    /// Resolves `key` through [`Self::tr`] and substitutes `{placeholder}` tokens from `args`.
    pub fn tr_fmt(&self, key: &str, fallback: &str, args: &[(&str, &str)]) -> String {
        let tpl = self.tr(key, fallback);
        format_str(&tpl, args)
    }

    /// Explicit helper to query ONLY the Artan OS system `.artloc` catalog, bypassing app keys.
    pub fn tr_sys(&self, key: &str, fallback: &str) -> String {
        tr_sys(key, fallback)
    }

    /// Returns the number of loaded app-level active `.artloc` entries (excluding system keys).
    pub fn app_entry_count(&self) -> usize {
        self.active_entries.len() + self.custom_localized.len() + self.custom_universal.len()
    }
}

impl Default for LocaleCatalog {
    fn default() -> Self {
        Self::new()
    }
}
