//! # Artan OS Application Store & Developer Portal Client (`kernel/src/store.rs`)
//!
//! Connects Artan OS to an Artan Cloud Store server (Google Cloud Run / HTTPS / local QEMU):
//! - Public catalog discovery, search, category & developer filtering,
//! - App details, release history, streaming `.artapp` download, SHA-256 + Ed25519 verification,
//!   and direct installation into `/Artan/Apps/` via `task::artapp::install_artapp_package`,
//! - Public Developer Profile pages (`fetch_developers`, `fetch_developer_page`),
//! - Developer Account authentication (`register`, `login`, `logout`, persistent Bearer token in
//!   `/Data/Apps/artan.store/dev_session.cfg`), profile editing, streaming `.artapp` upload &
//!   publishing (`http::post_file`), and app management (`my_apps`, `unpublish`, `delete`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

use artan_shared::artupd::compare_versions;

use crate::crypto::hex_decode_32;
use crate::crypto::pkg_sign::{self, SignatureStatus};
use crate::crypto::sha256::ct_eq;
use crate::drivers::net::http;
use crate::fs;
use crate::security;
use crate::serial_println;
use crate::task::artapp;

/// Persistent Store server configuration file (admin-protected).
pub const STORE_CFG_PATH: &str = "/Data/System/store.cfg";
/// Temporary download staging folder for `.artapp` store installations.
pub const STORE_TEMP_DIR: &str = "/Data/Temp/Store";
/// Staged download target path before verification and installation.
pub const STORE_TEMP_PKG: &str = "/Data/Temp/Store/pkg.artapp";
/// Persistent app data directory for the Store app & developer session.
pub const DEV_SESSION_DIR: &str = "/Data/Apps/artan.store";
/// Saved developer login token & identity (`handle`, `display_name`, `email`, `verified`, `token`).
pub const DEV_SESSION_PATH: &str = "/Data/Apps/artan.store/dev_session.cfg";
/// Default Artan Store URL (GitHub Pages static repository; compatible with custom Artan Cloud servers).
pub const DEFAULT_STORE_URL: &str = "https://onurkolofficial.github.io/Artan-OS";

const GITHUB_READONLY_ERR: &str =
    "GitHub static Store is read-only; publish via GitHub PR/Releases or switch to an Artan Cloud server";

const MAX_STORE_PKG_BYTES: usize = 16 * 1024 * 1024;

/// Store server configuration persisted in `/Data/System/store.cfg`.
#[derive(Debug, Clone)]
pub struct StoreConfig {
    pub server_url: String,
}

impl Default for StoreConfig {
    fn default() -> Self {
        Self {
            server_url: String::from(DEFAULT_STORE_URL),
        }
    }
}

/// Summary row for an application in the Store catalog, Developer Page, or Developer Console.
#[derive(Debug, Clone)]
pub struct StoreAppSummary {
    pub app_id: String,
    pub name: String,
    pub version: String,
    pub category: String,
    pub dev_handle: String,
    pub dev_name: String,
    pub dev_verified: bool,
    pub downloads: u64,
    pub size: u64,
    pub sig_status: String,
    pub summary: String,
    pub published: bool,
    pub installed_version: String,
    pub update_available: bool,
}

/// Single release history entry returned by `GET /v1/store/apps/<id>?format=kv`.
#[derive(Debug, Clone)]
pub struct StoreReleaseItem {
    pub version: String,
    pub size: u64,
    pub released_at: String,
    pub changelog: String,
}

/// Full detail record for one Store application.
#[derive(Debug, Clone)]
pub struct StoreAppDetail {
    pub app_id: String,
    pub name: String,
    pub version: String,
    pub category: String,
    pub summary: String,
    pub description: String,
    pub changelog: String,
    pub min_os_version: String,
    pub permissions: String,
    pub website: String,
    pub dev_handle: String,
    pub dev_name: String,
    pub dev_verified: bool,
    pub package_url: String,
    pub package_size: u64,
    pub package_sha256: String,
    pub signature_status: String,
    pub downloads: u64,
    pub has_icon: bool,
    pub updated_at: String,
    pub installed_version: String,
    pub update_available: bool,
    pub releases: Vec<StoreReleaseItem>,
}

/// Public or authenticated Developer profile plus published applications.
#[derive(Debug, Clone, Default)]
pub struct DeveloperProfile {
    pub handle: String,
    pub display_name: String,
    pub email: String,
    pub verified: bool,
    pub bio: String,
    pub website: String,
    pub country: String,
    pub ed25519_pubkey: String,
    pub created_at: String,
    pub app_count: u32,
    pub total_downloads: u64,
    pub apps: Vec<StoreAppSummary>,
}

/// Active developer session saved locally on disk.
#[derive(Debug, Clone, Default)]
pub struct DevSession {
    pub logged_in: bool,
    pub handle: String,
    pub display_name: String,
    pub email: String,
    pub verified: bool,
    pub token: String,
}

fn sanitize_val(s: &str) -> String {
    let mut out = String::new();
    for ch in s.trim().chars() {
        if ch == '\r' || ch == '\n' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

/// Percent-encodes UTF-8 strings for HTTP query parameters and `X-Artan-*` headers.
pub fn percent_encode(s: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(*b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push('%');
            out.push(HEX[(*b >> 4) as usize] as char);
            out.push(HEX[(*b & 0x0F) as usize] as char);
        }
    }
    out
}

fn ensure_dir_all(dir_path: &str) -> Result<(), &'static str> {
    let trimmed = dir_path.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Ok(());
    }
    let mut cur = String::new();
    for part in trimmed.split('/') {
        if part.is_empty() {
            continue;
        }
        cur.push('/');
        cur.push_str(part);
        if fs::stat(&cur, true).is_err() {
            fs::create_dir(&cur)?;
        }
    }
    Ok(())
}

/// Returns `true` when `url` targets a static GitHub Pages / Raw GitHub host.
pub fn is_static_host(url: &str) -> bool {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let authority = rest.split('/').next().unwrap_or(rest);
    let host = authority.split(':').next().unwrap_or(authority);
    let low = host.to_ascii_lowercase();
    low.ends_with(".github.io")
        || low == "github.io"
        || low == "raw.githubusercontent.com"
        || low == "github.com"
}

fn get_dual(base: &str, dynamic_url: &str, static_url: &str) -> Result<http::HttpResponse, String> {
    if is_static_host(base) {
        return http::get(static_url).map_err(String::from);
    }
    let resp = http::get(dynamic_url).map_err(String::from)?;
    if matches!(resp.status, 404 | 405) {
        return http::get(static_url).map_err(String::from);
    }
    Ok(resp)
}

fn extract_origin(url: &str) -> String {
    let trimmed = url.trim().trim_end_matches('/');
    let (scheme, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        ("https://", r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        ("http://", r)
    } else {
        ("https://", trimmed)
    };
    let authority = rest.split('/').next().unwrap_or(rest);
    format!("{}{}", scheme, authority)
}

fn resolve_url(base: &str, path_or_url: &str) -> String {
    let p = path_or_url.trim();
    if p.starts_with("http://") || p.starts_with("https://") {
        String::from(p)
    } else if p.starts_with('/') {
        format!("{}{}", extract_origin(base), p)
    } else {
        format!("{}/{}", base.trim_end_matches('/'), p)
    }
}

fn extract_kv_error(body: &[u8], fallback: &'static str) -> String {
    if let Ok(text) = core::str::from_utf8(body) {
        for line in text.lines() {
            if let Some(err) = line.trim().strip_prefix("error=") {
                let clean = err.trim();
                if !clean.is_empty() {
                    return String::from(clean);
                }
            }
        }
    }
    String::from(fallback)
}

/// Loads Store server URL from `/Data/System/store.cfg` (falling back to `update.cfg` or default).
pub fn load_config() -> StoreConfig {
    let mut cfg = StoreConfig::default();
    if let Ok(raw) = fs::read_file(STORE_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&raw) {
            for line in text.lines() {
                if let Some(v) = line.trim().strip_prefix("server_url=") {
                    let clean = v.trim().trim_end_matches('/');
                    if !clean.is_empty() {
                        cfg.server_url = String::from(clean);
                        return cfg;
                    }
                }
            }
        }
    }
    // Fall back to configured OTA Cloud Run server if user already configured `update.cfg`.
    let upd_cfg = crate::update::load_config();
    if !upd_cfg.server_url.is_empty() {
        cfg.server_url = upd_cfg.server_url;
    }
    cfg
}

/// Persists Store server URL into `/Data/System/store.cfg` (requires Administrator privileges).
pub fn save_config(cfg: &StoreConfig) -> Result<(), &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required");
    }
    let clean_url = cfg.server_url.trim().trim_end_matches('/');
    if clean_url.is_empty()
        || (!clean_url.starts_with("https://") && !clean_url.starts_with("http://"))
    {
        return Err("Store server URL must start with https:// or http://");
    }
    let body = format!(
        "# Artan OS Application Store Configuration\nserver_url={}\n",
        sanitize_val(clean_url)
    );
    security::with_system_write(|| {
        ensure_dir_all("/Data/System")?;
        fs::write_file(STORE_CFG_PATH, body.as_bytes())?;
        let _ = fs::sync();
        Ok(())
    })
}

/// Loads the saved Developer account session from `/Data/Apps/artan.store/dev_session.cfg`.
pub fn load_dev_session() -> DevSession {
    let mut s = DevSession::default();
    let Ok(raw) = fs::read_file(DEV_SESSION_PATH) else {
        return s;
    };
    let Ok(text) = core::str::from_utf8(&raw) else {
        return s;
    };
    for line in text.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            let val = v.trim();
            match k.trim() {
                "handle" => s.handle = String::from(val),
                "display_name" => s.display_name = String::from(val),
                "email" => s.email = String::from(val),
                "verified" => s.verified = val == "1" || val.eq_ignore_ascii_case("true"),
                "token" => s.token = String::from(val),
                _ => {}
            }
        }
    }
    s.logged_in = !s.token.is_empty() && !s.handle.is_empty();
    s
}

fn save_dev_session(s: &DevSession) -> Result<(), &'static str> {
    let body = format!(
        "# Artan OS Developer Portal Session\nhandle={}\ndisplay_name={}\nemail={}\nverified={}\ntoken={}\n",
        sanitize_val(&s.handle),
        sanitize_val(&s.display_name),
        sanitize_val(&s.email),
        if s.verified { "1" } else { "0" },
        sanitize_val(&s.token),
    );
    ensure_dir_all(DEV_SESSION_DIR)?;
    fs::write_file(DEV_SESSION_PATH, body.as_bytes())?;
    let _ = fs::sync();
    Ok(())
}

/// Clears the saved local Developer session file.
pub fn clear_dev_session() {
    let _ = fs::remove(DEV_SESSION_PATH);
    let _ = fs::sync();
}

fn find_installed_version(app_id: &str) -> String {
    for app in artapp::installed_apps() {
        if app.manifest.id.eq_ignore_ascii_case(app_id) {
            return app.manifest.version;
        }
    }
    String::new()
}

fn parse_app_row(line: &str) -> Option<StoreAppSummary> {
    let rest = line.trim().strip_prefix("APP|")?;
    let cols: Vec<&str> = rest.split('|').collect();
    if cols.len() < 11 {
        return None;
    }
    let app_id = String::from(cols[0]);
    let version = String::from(cols[2]);
    let installed_version = find_installed_version(&app_id);
    let update_available = !installed_version.is_empty()
        && compare_versions(&version, &installed_version) == Ordering::Greater;
    let published = if cols.len() >= 12 {
        cols[11] != "0"
    } else {
        true
    };
    Some(StoreAppSummary {
        app_id,
        name: String::from(cols[1]),
        version,
        category: String::from(cols[3]),
        dev_handle: String::from(cols[4]),
        dev_name: String::from(cols[5]),
        dev_verified: cols[6] == "1",
        downloads: cols[7].parse::<u64>().unwrap_or(0),
        size: cols[8].parse::<u64>().unwrap_or(0),
        sig_status: String::from(cols[9]),
        summary: String::from(cols[10]),
        published,
        installed_version,
        update_available,
    })
}

/// Fetches the public Store application catalog with optional search, category, and developer filters.
pub fn fetch_catalog(
    query: &str,
    category: &str,
    developer: &str,
) -> Result<Vec<StoreAppSummary>, String> {
    let cfg = load_config();
    let base = cfg.server_url.trim_end_matches('/');
    let dyn_url = format!(
        "{}/v1/store/catalog?format=kv&q={}&category={}&developer={}",
        base,
        percent_encode(query.trim()),
        percent_encode(category.trim()),
        percent_encode(developer.trim())
    );
    let static_url = format!("{}/v1/store/catalog.kv", base);
    let resp = get_dual(&cfg.server_url, &dyn_url, &static_url)?;
    if resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Store catalog request failed"));
    }
    let text = core::str::from_utf8(&resp.body).map_err(|_| String::from("Invalid UTF-8 catalog"))?;
    let q_low = query.trim().to_ascii_lowercase();
    let cat_trim = category.trim();
    let dev_trim = developer.trim();
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(item) = parse_app_row(line) {
            if !cat_trim.is_empty()
                && !cat_trim.eq_ignore_ascii_case("all")
                && !item.category.eq_ignore_ascii_case(cat_trim)
            {
                continue;
            }
            if !dev_trim.is_empty() && !item.dev_handle.eq_ignore_ascii_case(dev_trim) {
                continue;
            }
            if !q_low.is_empty() {
                let matched = item.app_id.to_ascii_lowercase().contains(&q_low)
                    || item.name.to_ascii_lowercase().contains(&q_low)
                    || item.summary.to_ascii_lowercase().contains(&q_low)
                    || item.dev_handle.to_ascii_lowercase().contains(&q_low)
                    || item.dev_name.to_ascii_lowercase().contains(&q_low)
                    || item.category.to_ascii_lowercase().contains(&q_low);
                if !matched {
                    continue;
                }
            }
            out.push(item);
        }
    }
    Ok(out)
}

/// Fetches detailed metadata and release history for a single Store application.
pub fn fetch_app_detail(app_id: &str) -> Result<StoreAppDetail, String> {
    let cfg = load_config();
    let base = cfg.server_url.trim_end_matches('/');
    let enc = percent_encode(app_id.trim());
    let dyn_url = format!("{}/v1/store/apps/{}?format=kv", base, enc);
    let static_url = format!("{}/v1/store/apps/{}.kv", base, enc);
    let resp = get_dual(&cfg.server_url, &dyn_url, &static_url)?;
    if resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Application not found in Store"));
    }
    let text = core::str::from_utf8(&resp.body).map_err(|_| String::from("Invalid UTF-8 detail"))?;

    let mut d = StoreAppDetail {
        app_id: String::new(),
        name: String::new(),
        version: String::new(),
        category: String::new(),
        summary: String::new(),
        description: String::new(),
        changelog: String::new(),
        min_os_version: String::new(),
        permissions: String::new(),
        website: String::new(),
        dev_handle: String::new(),
        dev_name: String::new(),
        dev_verified: false,
        package_url: String::new(),
        package_size: 0,
        package_sha256: String::new(),
        signature_status: String::new(),
        downloads: 0,
        has_icon: false,
        updated_at: String::new(),
        installed_version: String::new(),
        update_available: false,
        releases: Vec::new(),
    };

    for line in text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("RELEASE|") {
            let cols: Vec<&str> = rest.split('|').collect();
            if cols.len() >= 4 {
                d.releases.push(StoreReleaseItem {
                    version: String::from(cols[0]),
                    size: cols[1].parse::<u64>().unwrap_or(0),
                    released_at: String::from(cols[2]),
                    changelog: String::from(cols[3]),
                });
            }
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let val = v.trim();
            match k.trim() {
                "app_id" => d.app_id = String::from(val),
                "name" => d.name = String::from(val),
                "version" => d.version = String::from(val),
                "category" => d.category = String::from(val),
                "summary" => d.summary = String::from(val),
                "description" => d.description = String::from(val),
                "changelog" => d.changelog = String::from(val),
                "min_os_version" => d.min_os_version = String::from(val),
                "permissions" => d.permissions = String::from(val),
                "website" => d.website = String::from(val),
                "developer_handle" => d.dev_handle = String::from(val),
                "developer_name" => d.dev_name = String::from(val),
                "developer_verified" => d.dev_verified = val == "1" || val.eq_ignore_ascii_case("true"),
                "package_url" => d.package_url = resolve_url(&cfg.server_url, val),
                "package_size" => d.package_size = val.parse::<u64>().unwrap_or(0),
                "package_sha256" => d.package_sha256 = String::from(val),
                "signature_status" => d.signature_status = String::from(val),
                "downloads" => d.downloads = val.parse::<u64>().unwrap_or(0),
                "has_icon" => d.has_icon = val == "1" || val.eq_ignore_ascii_case("true"),
                "updated_at" => d.updated_at = String::from(val),
                _ => {}
            }
        }
    }

    if d.app_id.is_empty() {
        return Err(String::from("Malformed Store application detail"));
    }
    d.installed_version = find_installed_version(&d.app_id);
    d.update_available = !d.installed_version.is_empty()
        && compare_versions(&d.version, &d.installed_version) == Ordering::Greater;
    Ok(d)
}

/// Lists registered Store developers.
pub fn fetch_developers() -> Result<Vec<DeveloperProfile>, String> {
    let cfg = load_config();
    let base = cfg.server_url.trim_end_matches('/');
    let dyn_url = format!("{}/v1/store/developers?format=kv", base);
    let static_url = format!("{}/v1/store/developers.kv", base);
    let resp = get_dual(&cfg.server_url, &dyn_url, &static_url)?;
    if resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Failed to list developers"));
    }
    let text = core::str::from_utf8(&resp.body).map_err(|_| String::from("Invalid UTF-8"))?;
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("DEV|") else {
            continue;
        };
        let cols: Vec<&str> = rest.split('|').collect();
        if cols.len() >= 8 {
            out.push(DeveloperProfile {
                handle: String::from(cols[0]),
                display_name: String::from(cols[1]),
                email: String::new(),
                verified: cols[2] == "1",
                country: String::from(cols[3]),
                app_count: cols[4].parse::<u32>().unwrap_or(0),
                total_downloads: cols[5].parse::<u64>().unwrap_or(0),
                bio: String::from(cols[6]),
                website: String::from(cols[7]),
                ed25519_pubkey: String::new(),
                created_at: String::new(),
                apps: Vec::new(),
            });
        }
    }
    Ok(out)
}

/// Fetches a public Developer Profile Page along with all published apps by `handle`.
pub fn fetch_developer_page(handle: &str) -> Result<DeveloperProfile, String> {
    let cfg = load_config();
    let base = cfg.server_url.trim_end_matches('/');
    let enc = percent_encode(handle.trim());
    let dyn_url = format!("{}/v1/store/developers/{}?format=kv", base, enc);
    let static_url = format!("{}/v1/store/developers/{}.kv", base, enc);
    let resp = get_dual(&cfg.server_url, &dyn_url, &static_url)?;
    if resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Developer not found"));
    }
    let text = core::str::from_utf8(&resp.body).map_err(|_| String::from("Invalid UTF-8"))?;
    let mut p = DeveloperProfile::default();
    for line in text.lines() {
        let t = line.trim();
        if let Some(app) = parse_app_row(t) {
            p.apps.push(app);
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let val = v.trim();
            match k.trim() {
                "handle" => p.handle = String::from(val),
                "display_name" => p.display_name = String::from(val),
                "verified" => p.verified = val == "1" || val.eq_ignore_ascii_case("true"),
                "bio" => p.bio = String::from(val),
                "website" => p.website = String::from(val),
                "country" => p.country = String::from(val),
                "ed25519_pubkey" => p.ed25519_pubkey = String::from(val),
                "created_at" => p.created_at = String::from(val),
                "app_count" => p.app_count = val.parse::<u32>().unwrap_or(0),
                "total_downloads" => p.total_downloads = val.parse::<u64>().unwrap_or(0),
                _ => {}
            }
        }
    }
    if p.handle.is_empty() {
        return Err(String::from("Developer not found"));
    }
    Ok(p)
}

/// Downloads a Store `.artapp`, verifies SHA-256 + CRC-32 + Ed25519 integrity, and installs it into `/Artan/Apps/`.
pub fn install_store_app(
    app_id: &str,
    create_shortcut: bool,
) -> Result<(String, String, String), String> {
    let detail = fetch_app_detail(app_id)?;
    if detail.package_url.is_empty() || detail.package_sha256.len() != 64 {
        return Err(String::from("Store package metadata incomplete"));
    }
    let expected_sha = hex_decode_32(&detail.package_sha256)
        .ok_or_else(|| String::from("Invalid Store package SHA-256"))?;

    ensure_dir_all(STORE_TEMP_DIR).map_err(String::from)?;
    serial_println!(
        "[STORE] Downloading '{}' v{} from {}",
        detail.app_id,
        detail.version,
        detail.package_url
    );
    let dl = http::download_to_file(&detail.package_url, STORE_TEMP_PKG, MAX_STORE_PKG_BYTES)
        .map_err(String::from)?;

    if !ct_eq(&dl.sha256, &expected_sha) {
        let _ = fs::remove(STORE_TEMP_PKG);
        return Err(String::from("Downloaded .artapp SHA-256 mismatch"));
    }

    let bytes = fs::read_file(STORE_TEMP_PKG).map_err(String::from)?;
    let sig_status = pkg_sign::verify_artapp_bytes(&bytes).map_err(|e| {
        let _ = fs::remove(STORE_TEMP_PKG);
        String::from(e)
    })?;
    if sig_status.is_tampered() {
        let _ = fs::remove(STORE_TEMP_PKG);
        return Err(String::from("Package rejected: INVALID Ed25519 signature"));
    }

    let dest = artapp::install_artapp_package(STORE_TEMP_PKG, create_shortcut).map_err(|e| {
        let _ = fs::remove(STORE_TEMP_PKG);
        String::from(e)
    })?;
    let _ = fs::remove(STORE_TEMP_PKG);
    let sig_label = String::from(sig_status.short_label());

    serial_println!(
        "[STORE] Installed '{}' v{} -> '{}' ({})",
        detail.app_id,
        detail.version,
        dest,
        sig_label
    );
    Ok((dest, detail.version, sig_label))
}

/// Uninstalls an application by `app_id` via the kernel `.artapp` manager.
pub fn uninstall_store_app(app_id: &str) -> Result<String, String> {
    artapp::uninstall_artapp(app_id).map_err(String::from)
}

fn parse_auth_session_kv(body: &[u8]) -> Result<DevSession, String> {
    let text = core::str::from_utf8(body).map_err(|_| String::from("Invalid UTF-8 auth response"))?;
    let mut s = DevSession::default();
    for line in text.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            let val = v.trim();
            match k.trim() {
                "token" => s.token = String::from(val),
                "handle" => s.handle = String::from(val),
                "display_name" => s.display_name = String::from(val),
                "email" => s.email = String::from(val),
                "verified" => s.verified = val == "1" || val.eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
    }
    if s.token.is_empty() || s.handle.is_empty() {
        return Err(String::from("Incomplete developer session returned by server"));
    }
    s.logged_in = true;
    Ok(s)
}

/// Registers a new Developer account and saves the returned Bearer session locally.
pub fn dev_register(
    handle: &str,
    display_name: &str,
    email: &str,
    password: &str,
    bio: &str,
    website: &str,
    country: &str,
) -> Result<DevSession, String> {
    let cfg = load_config();
    if is_static_host(&cfg.server_url) {
        return Err(String::from(GITHUB_READONLY_ERR));
    }
    let url = format!("{}/v1/dev/register?format=kv", cfg.server_url.trim_end_matches('/'));
    let payload = format!(
        "handle={}\ndisplay_name={}\nemail={}\npassword={}\nbio={}\nwebsite={}\ncountry={}\n",
        sanitize_val(handle),
        sanitize_val(display_name),
        sanitize_val(email),
        sanitize_val(password),
        sanitize_val(bio),
        sanitize_val(website),
        sanitize_val(country),
    );
    let resp = http::request(
        "POST",
        &url,
        &[("Content-Type", "text/plain; charset=utf-8")],
        payload.as_bytes(),
    )
    .map_err(String::from)?;
    if resp.status != 201 && resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Developer registration failed"));
    }
    let sess = parse_auth_session_kv(&resp.body)?;
    save_dev_session(&sess).map_err(String::from)?;
    serial_println!("[STORE] Registered developer '@{}' ({}).", sess.handle, sess.display_name);
    Ok(sess)
}

/// Signs in an existing Developer account (`handle` or `email`) and saves the Bearer session.
pub fn dev_login(identifier: &str, password: &str) -> Result<DevSession, String> {
    let cfg = load_config();
    if is_static_host(&cfg.server_url) {
        return Err(String::from(GITHUB_READONLY_ERR));
    }
    let url = format!("{}/v1/dev/login?format=kv", cfg.server_url.trim_end_matches('/'));
    let payload = format!(
        "identifier={}\npassword={}\n",
        sanitize_val(identifier),
        sanitize_val(password),
    );
    let resp = http::request(
        "POST",
        &url,
        &[("Content-Type", "text/plain; charset=utf-8")],
        payload.as_bytes(),
    )
    .map_err(String::from)?;
    if resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Developer sign-in failed"));
    }
    let sess = parse_auth_session_kv(&resp.body)?;
    save_dev_session(&sess).map_err(String::from)?;
    serial_println!("[STORE] Signed in developer '@{}'.", sess.handle);
    Ok(sess)
}

/// Signs out the active Developer session on server and disk.
pub fn dev_logout() -> Result<(), String> {
    let sess = load_dev_session();
    if sess.logged_in {
        let cfg = load_config();
        if !is_static_host(&cfg.server_url) {
            let url = format!("{}/v1/dev/logout?format=kv", cfg.server_url.trim_end_matches('/'));
            let auth = format!("Bearer {}", sess.token);
            let _ = http::request("POST", &url, &[("Authorization", &auth)], &[]);
        }
    }
    clear_dev_session();
    serial_println!("[STORE] Developer signed out.");
    Ok(())
}

/// Fetches the authenticated Developer's profile and statistics.
pub fn dev_me() -> Result<DeveloperProfile, String> {
    let cfg = load_config();
    if is_static_host(&cfg.server_url) {
        return Err(String::from(GITHUB_READONLY_ERR));
    }
    let sess = load_dev_session();
    if !sess.logged_in {
        return Err(String::from("Not signed in to a developer account"));
    }
    let url = format!("{}/v1/dev/me?format=kv", cfg.server_url.trim_end_matches('/'));
    let auth = format!("Bearer {}", sess.token);
    let resp = http::request("GET", &url, &[("Authorization", &auth)], &[]).map_err(String::from)?;
    if resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Developer session invalid or expired"));
    }
    let text = core::str::from_utf8(&resp.body).map_err(|_| String::from("Invalid UTF-8"))?;
    let mut p = DeveloperProfile::default();
    for line in text.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            let val = v.trim();
            match k.trim() {
                "handle" => p.handle = String::from(val),
                "display_name" => p.display_name = String::from(val),
                "email" => p.email = String::from(val),
                "verified" => p.verified = val == "1" || val.eq_ignore_ascii_case("true"),
                "bio" => p.bio = String::from(val),
                "website" => p.website = String::from(val),
                "country" => p.country = String::from(val),
                "ed25519_pubkey" => p.ed25519_pubkey = String::from(val),
                "created_at" => p.created_at = String::from(val),
                "app_count" => p.app_count = val.parse::<u32>().unwrap_or(0),
                "total_downloads" => p.total_downloads = val.parse::<u64>().unwrap_or(0),
                _ => {}
            }
        }
    }
    Ok(p)
}

/// Updates one or more fields of the authenticated Developer's profile.
pub fn dev_update_profile(
    display_name: Option<&str>,
    bio: Option<&str>,
    website: Option<&str>,
    country: Option<&str>,
    ed25519_pubkey: Option<&str>,
) -> Result<DeveloperProfile, String> {
    let cfg = load_config();
    if is_static_host(&cfg.server_url) {
        return Err(String::from(GITHUB_READONLY_ERR));
    }
    let sess = load_dev_session();
    if !sess.logged_in {
        return Err(String::from("Not signed in to a developer account"));
    }
    let url = format!("{}/v1/dev/profile?format=kv", cfg.server_url.trim_end_matches('/'));
    let mut payload = String::new();
    if let Some(v) = display_name {
        payload.push_str(&format!("display_name={}\n", sanitize_val(v)));
    }
    if let Some(v) = bio {
        payload.push_str(&format!("bio={}\n", sanitize_val(v)));
    }
    if let Some(v) = website {
        payload.push_str(&format!("website={}\n", sanitize_val(v)));
    }
    if let Some(v) = country {
        payload.push_str(&format!("country={}\n", sanitize_val(v)));
    }
    if let Some(v) = ed25519_pubkey {
        payload.push_str(&format!("ed25519_pubkey={}\n", sanitize_val(v)));
    }
    let auth = format!("Bearer {}", sess.token);
    let resp = http::request(
        "POST",
        &url,
        &[
            ("Authorization", &auth),
            ("Content-Type", "text/plain; charset=utf-8"),
        ],
        payload.as_bytes(),
    )
    .map_err(String::from)?;
    if resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Profile update failed"));
    }
    let updated = dev_me()?;
    let mut next_sess = sess;
    if !updated.display_name.is_empty() {
        next_sess.display_name = updated.display_name.clone();
    }
    next_sess.verified = updated.verified;
    let _ = save_dev_session(&next_sess);
    Ok(updated)
}

/// Lists all applications owned by the signed-in Developer (published & unlisted).
pub fn dev_my_apps() -> Result<Vec<StoreAppSummary>, String> {
    let cfg = load_config();
    if is_static_host(&cfg.server_url) {
        return Err(String::from(GITHUB_READONLY_ERR));
    }
    let sess = load_dev_session();
    if !sess.logged_in {
        return Err(String::from("Not signed in to a developer account"));
    }
    let url = format!("{}/v1/dev/apps?format=kv", cfg.server_url.trim_end_matches('/'));
    let auth = format!("Bearer {}", sess.token);
    let resp = http::request("GET", &url, &[("Authorization", &auth)], &[]).map_err(String::from)?;
    if resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Failed to list developer apps"));
    }
    let text = core::str::from_utf8(&resp.body).map_err(|_| String::from("Invalid UTF-8"))?;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(item) = parse_app_row(line) {
            out.push(item);
        }
    }
    Ok(out)
}

/// Validates a local `.artapp` package and streams it directly to Artan Cloud to publish under the
/// signed-in Developer account.
pub fn dev_publish_app(
    vfs_path: &str,
    summary: &str,
    description: &str,
    category: &str,
    changelog: &str,
) -> Result<(String, String, String), String> {
    let cfg = load_config();
    if is_static_host(&cfg.server_url) {
        return Err(String::from(GITHUB_READONLY_ERR));
    }
    let sess = load_dev_session();
    if !sess.logged_in {
        return Err(String::from("Not signed in to a developer account"));
    }
    // Pre-validate `.artapp` container integrity and Ed25519 signature locally before uploading.
    let raw = fs::read_file(vfs_path).map_err(String::from)?;
    let sig_check = pkg_sign::verify_artapp_bytes(&raw).map_err(String::from)?;
    if matches!(sig_check, SignatureStatus::InvalidTampered) {
        return Err(String::from("Refused upload: .artapp has an INVALID Ed25519 signature"));
    }
    drop(raw);

    let url = format!(
        "{}/v1/dev/apps/publish?format=kv",
        cfg.server_url.trim_end_matches('/')
    );
    let auth = format!("Bearer {}", sess.token);
    let enc_sum = percent_encode(summary);
    let enc_desc = percent_encode(description);
    let enc_cat = percent_encode(category);
    let enc_chg = percent_encode(changelog);

    serial_println!(
        "[STORE] Uploading '{}' as developer '@{}' -> {}",
        vfs_path,
        sess.handle,
        url
    );
    let resp = http::post_file(
        &url,
        vfs_path,
        &[
            ("Authorization", &auth),
            ("X-Artan-Summary", &enc_sum),
            ("X-Artan-Description", &enc_desc),
            ("X-Artan-Category", &enc_cat),
            ("X-Artan-Changelog", &enc_chg),
        ],
        MAX_STORE_PKG_BYTES,
    )
    .map_err(String::from)?;

    if resp.status != 201 && resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Publish failed"));
    }
    let text = core::str::from_utf8(&resp.body).map_err(|_| String::from("Invalid UTF-8"))?;
    let mut app_id = String::new();
    let mut ver = String::new();
    let mut sig = String::new();
    for line in text.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            match k.trim() {
                "app_id" => app_id = String::from(v.trim()),
                "version" => ver = String::from(v.trim()),
                "signature_status" => sig = String::from(v.trim()),
                _ => {}
            }
        }
    }
    serial_println!(
        "[STORE] Published '{}' v{} ({}) under '@{}'.",
        app_id,
        ver,
        sig,
        sess.handle
    );
    Ok((app_id, ver, sig))
}

/// Unpublishes an owned application from the public Store catalog.
pub fn dev_unpublish_app(app_id: &str) -> Result<(), String> {
    let cfg = load_config();
    if is_static_host(&cfg.server_url) {
        return Err(String::from(GITHUB_READONLY_ERR));
    }
    let sess = load_dev_session();
    if !sess.logged_in {
        return Err(String::from("Not signed in to a developer account"));
    }
    let url = format!(
        "{}/v1/dev/apps/{}/unpublish?format=kv",
        cfg.server_url.trim_end_matches('/'),
        percent_encode(app_id.trim())
    );
    let auth = format!("Bearer {}", sess.token);
    let resp = http::request("POST", &url, &[("Authorization", &auth)], &[]).map_err(String::from)?;
    if resp.status != 200 {
        return Err(extract_kv_error(&resp.body, "Unpublish failed"));
    }
    Ok(())
}
