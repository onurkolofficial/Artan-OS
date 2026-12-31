//! # Artan OS Signed OTA System Update Engine (`kernel/src/update.rs`)
//!
//! Manages end-to-end Over-The-Air (OTA) and offline local `.artupd` system updates:
//! - Persistent configuration in `/Data/System/update.cfg` (Cloud Run URL, channel, auto-backup),
//! - Cryptographic verification of signed remote manifests (`ARTAN-UPDATE-ED25519-V1`) and
//!   `.artupd` binary containers (`ARTUPD-ED25519-V1`, IEEE CRC-32, per-file SHA-256, RFC 8032 Ed25519),
//! - Zero-RAM-bloat streaming downloads via `drivers::net::http::download_to_file`,
//! - Offline Ring 0 boot-time installation via `backup::PendingOpKind::SystemUpdate`,
//!   with automatic pre-update restore point creation on `ARTAN_RECOVERY` and automatic
//!   rollback if any write fails mid-update.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

use artan_shared::artupd::{
    compare_versions, cstr_trim, entry_action, entry_payload, get_entry, target_vol,
    verify_container, ARTUPD_FLAG_INCLUDES_KERNEL,
};
use artan_shared::ARTAN_OS_VERSION;

use crate::backup::{self, BackupScope, PendingOpKind};
use crate::crypto::hex_decode_32;
use crate::crypto::pkg_sign::{self, SignatureStatus};
use crate::crypto::sha256::{ct_eq, Sha256};
use crate::drivers::net::http::{self, DownloadProgress};
use crate::drivers::rtc;
use crate::fs;
use crate::os_detector;
use crate::recovery::{TONE_ACCENT, TONE_ERR, TONE_OK, TONE_TEXT, TONE_WARN};
use crate::security;
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::ui::boot_splash::BootSplash;

/// Persistent OTA configuration file (admin-protected).
pub const UPDATE_CFG_PATH: &str = "/Data/System/update.cfg";
/// Staging directory for downloaded `.artupd` packages & cached manifest checks.
pub const UPDATE_DIR: &str = "/Data/System/Updates";
/// Verified staged update package queued for offline Ring 0 installation.
pub const STAGED_PKG_PATH: &str = "/Data/System/Updates/staged.artupd";
/// Human/machine-readable metadata for [`STAGED_PKG_PATH`].
pub const STAGED_META_PATH: &str = "/Data/System/Updates/staged.cfg";
/// Persisted summary of the most recent remote manifest check.
pub const LAST_CHECK_PATH: &str = "/Data/System/Updates/last_check.cfg";
/// Canonical applied OS release tracker updated after every successful OTA install.
pub const OS_RELEASE_PATH: &str = "/Data/System/os_release.cfg";
/// Structured pipe-delimited update history log.
pub const UPDATE_HISTORY_PATH: &str = "/Data/Logs/update_history.log";
/// Single-update detailed summary log (shared with `boot_splash`).
pub const LAST_UPDATE_LOG_PATH: &str = "/Data/Logs/last_update.log";
/// Default configurable GitHub Pages / Artan Cloud update endpoint.
pub const DEFAULT_SERVER_URL: &str = "https://onurkolofficial.github.io/Artan-OS";

const MAX_UPDATE_PKG_BYTES: usize = 24 * 1024 * 1024;

/// Persistent OTA update settings stored in `/Data/System/update.cfg`.
#[derive(Debug, Clone)]
pub struct UpdateConfig {
    pub server_url: String,
    pub channel: String,
    pub auto_check: bool,
    pub auto_backup: bool,
    pub allow_custom_keys: bool,
}

impl Default for UpdateConfig {
    fn default() -> Self {
        Self {
            server_url: String::from(DEFAULT_SERVER_URL),
            channel: String::from("stable"),
            auto_check: true,
            auto_backup: true,
            allow_custom_keys: false,
        }
    }
}

/// Verified remote manifest metadata returned by [`check_for_updates`].
#[derive(Debug, Clone)]
pub struct UpdateManifestInfo {
    pub version: String,
    pub min_version: String,
    pub channel: String,
    pub released_at: String,
    pub package_url: String,
    pub package_size: u64,
    pub package_sha256: String,
    pub includes_kernel: bool,
    pub summary: String,
    pub notes: String,
    pub signature_label: String,
    pub update_available: bool,
    pub compatible: bool,
}

/// Verified `.artupd` package staged on disk awaiting reboot installation.
#[derive(Debug, Clone)]
pub struct StagedUpdateInfo {
    pub version: String,
    pub channel: String,
    pub summary: String,
    pub file_count: u32,
    pub total_bytes: u64,
    pub sha256: String,
    pub signature_label: String,
    pub includes_kernel: bool,
    pub pkg_path: String,
}

/// Single applied OS update entry from `/Data/Logs/update_history.log`.
#[derive(Debug, Clone)]
pub struct UpdateHistoryEntry {
    pub timestamp: String,
    pub from_version: String,
    pub to_version: String,
    pub channel: String,
    pub file_count: u32,
    pub summary: String,
}

/// Consolidated OTA status snapshot for CLI & Settings UI.
#[derive(Debug, Clone)]
pub struct UpdateStatus {
    pub current_version: String,
    pub config: UpdateConfig,
    pub last_check: Option<UpdateManifestInfo>,
    pub staged: Option<StagedUpdateInfo>,
    pub pending_boot_op: bool,
    pub progress: DownloadProgress,
}

static LAST_CHECK: IrqSpinLock<Option<UpdateManifestInfo>> = IrqSpinLock::new(None);

fn format_now_iso() -> String {
    let dt = rtc::now_local();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    )
}

fn sanitize_value(s: &str) -> String {
    let mut out = String::new();
    for ch in s.trim().chars() {
        if ch == '\n' || ch == '\r' || ch == '|' {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_bool(val: &str, default: bool) -> bool {
    let v = val.trim();
    if v.eq_ignore_ascii_case("true")
        || v == "1"
        || v.eq_ignore_ascii_case("yes")
        || v.eq_ignore_ascii_case("on")
    {
        true
    } else if v.eq_ignore_ascii_case("false")
        || v == "0"
        || v.eq_ignore_ascii_case("no")
        || v.eq_ignore_ascii_case("off")
    {
        false
    } else {
        default
    }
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

fn ensure_parent_dirs(file_path: &str) -> Result<(), &'static str> {
    let trimmed = file_path.trim().trim_end_matches('/');
    if let Some(idx) = trimmed.rfind('/') {
        if idx > 0 {
            ensure_dir_all(&trimmed[..idx])?;
        }
    }
    Ok(())
}

fn is_signature_accepted(sig: &SignatureStatus, cfg: &UpdateConfig) -> bool {
    match sig {
        SignatureStatus::TrustedOfficial => true,
        SignatureStatus::TrustedCustom(_) => cfg.allow_custom_keys,
        _ => false,
    }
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

fn resolve_package_url(server_url: &str, raw_pkg_url: &str) -> String {
    let p = raw_pkg_url.trim();
    if p.starts_with("http://") || p.starts_with("https://") {
        String::from(p)
    } else if p.starts_with('/') {
        format!("{}{}", extract_origin(server_url), p)
    } else {
        format!("{}/{}", server_url.trim_end_matches('/'), p)
    }
}

/// Returns the active Artan OS version (accounting for applied OTA releases in `/Data/System/os_release.cfg`).
pub fn current_os_version() -> String {
    if let Ok(raw) = fs::read_file(OS_RELEASE_PATH) {
        if let Ok(text) = core::str::from_utf8(&raw) {
            for line in text.lines() {
                if let Some(v) = line.trim().strip_prefix("version=") {
                    let clean = v.trim();
                    if !clean.is_empty()
                        && compare_versions(clean, ARTAN_OS_VERSION) != Ordering::Less
                    {
                        return String::from(clean);
                    }
                }
            }
        }
    }
    String::from(ARTAN_OS_VERSION)
}

/// Loads OTA settings from `/Data/System/update.cfg` (falling back to safe defaults).
pub fn load_config() -> UpdateConfig {
    let mut cfg = UpdateConfig::default();
    if let Ok(raw) = fs::read_file(UPDATE_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&raw) {
            for line in text.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = t.split_once('=') {
                    let key = k.trim();
                    let val = v.trim();
                    match key {
                        "server_url" if !val.is_empty() => {
                            cfg.server_url = String::from(val.trim_end_matches('/'));
                        }
                        "channel"
                            if val.eq_ignore_ascii_case("stable")
                                || val.eq_ignore_ascii_case("beta") =>
                        {
                            cfg.channel = String::from(if val.eq_ignore_ascii_case("beta") {
                                "beta"
                            } else {
                                "stable"
                            });
                        }
                        "auto_check" => cfg.auto_check = parse_bool(val, true),
                        "auto_backup" => cfg.auto_backup = parse_bool(val, true),
                        "allow_custom_keys" => cfg.allow_custom_keys = parse_bool(val, false),
                        _ => {}
                    }
                }
            }
        }
    }
    cfg
}

/// Persists OTA configuration to `/Data/System/update.cfg` (requires Administrator privileges).
pub fn save_config(cfg: &UpdateConfig) -> Result<(), &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required");
    }
    let clean_url = cfg.server_url.trim().trim_end_matches('/');
    if clean_url.is_empty()
        || (!clean_url.starts_with("https://") && !clean_url.starts_with("http://"))
    {
        return Err("Update server URL must start with https:// or http://");
    }
    let clean_ch = if cfg.channel.eq_ignore_ascii_case("beta") {
        "beta"
    } else {
        "stable"
    };
    let body = format!(
        "# Artan OS System Update Configuration\nserver_url={}\nchannel={}\nauto_check={}\nauto_backup={}\nallow_custom_keys={}\n",
        sanitize_value(clean_url),
        clean_ch,
        cfg.auto_check,
        cfg.auto_backup,
        cfg.allow_custom_keys
    );
    security::with_system_write(|| {
        ensure_dir_all("/Data/System")?;
        fs::write_file(UPDATE_CFG_PATH, body.as_bytes())?;
        let _ = fs::sync();
        Ok(())
    })
}

fn read_staged_meta() -> Option<StagedUpdateInfo> {
    if fs::stat(STAGED_PKG_PATH, true).is_err() {
        return None;
    }
    let raw = fs::read_file(STAGED_META_PATH).ok()?;
    let text = core::str::from_utf8(&raw).ok()?;
    let mut info = StagedUpdateInfo {
        version: String::new(),
        channel: String::from("stable"),
        summary: String::new(),
        file_count: 0,
        total_bytes: 0,
        sha256: String::new(),
        signature_label: String::new(),
        includes_kernel: false,
        pkg_path: String::from(STAGED_PKG_PATH),
    };
    for line in text.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            match k.trim() {
                "version" => info.version = String::from(v.trim()),
                "channel" => info.channel = String::from(v.trim()),
                "summary" => info.summary = String::from(v.trim()),
                "file_count" => info.file_count = v.trim().parse::<u32>().unwrap_or(0),
                "total_bytes" => info.total_bytes = v.trim().parse::<u64>().unwrap_or(0),
                "sha256" => info.sha256 = String::from(v.trim()),
                "signature" => info.signature_label = String::from(v.trim()),
                "includes_kernel" => info.includes_kernel = parse_bool(v, false),
                _ => {}
            }
        }
    }
    if info.version.is_empty() {
        return None;
    }
    Some(info)
}

fn read_cached_check() -> Option<UpdateManifestInfo> {
    if let Some(cached) = LAST_CHECK.lock().clone() {
        return Some(cached);
    }
    let raw = fs::read_file(LAST_CHECK_PATH).ok()?;
    let text = core::str::from_utf8(&raw).ok()?;
    let mut info = UpdateManifestInfo {
        version: String::new(),
        min_version: String::new(),
        channel: String::from("stable"),
        released_at: String::new(),
        package_url: String::new(),
        package_size: 0,
        package_sha256: String::new(),
        includes_kernel: false,
        summary: String::new(),
        notes: String::new(),
        signature_label: String::new(),
        update_available: false,
        compatible: true,
    };
    for line in text.lines() {
        if let Some((k, v)) = line.trim().split_once('=') {
            match k.trim() {
                "version" => info.version = String::from(v.trim()),
                "min_version" => info.min_version = String::from(v.trim()),
                "channel" => info.channel = String::from(v.trim()),
                "released_at" => info.released_at = String::from(v.trim()),
                "package_url" => info.package_url = String::from(v.trim()),
                "package_size" => info.package_size = v.trim().parse::<u64>().unwrap_or(0),
                "package_sha256" => info.package_sha256 = String::from(v.trim()),
                "includes_kernel" => info.includes_kernel = parse_bool(v, false),
                "summary" => info.summary = String::from(v.trim()),
                "notes" => info.notes = String::from(v.trim()),
                "signature" => info.signature_label = String::from(v.trim()),
                _ => {}
            }
        }
    }
    if info.version.is_empty() {
        return None;
    }
    let cur = current_os_version();
    info.update_available = compare_versions(&info.version, &cur) == Ordering::Greater;
    info.compatible = info.min_version.is_empty()
        || compare_versions(&cur, &info.min_version) != Ordering::Less;
    Some(info)
}

fn persist_last_check(info: &UpdateManifestInfo) {
    let body = format!(
        "# Artan OS Cached Update Manifest Check\nversion={}\nmin_version={}\nchannel={}\nreleased_at={}\npackage_url={}\npackage_size={}\npackage_sha256={}\nincludes_kernel={}\nsummary={}\nnotes={}\nsignature={}\n",
        sanitize_value(&info.version),
        sanitize_value(&info.min_version),
        sanitize_value(&info.channel),
        sanitize_value(&info.released_at),
        sanitize_value(&info.package_url),
        info.package_size,
        sanitize_value(&info.package_sha256),
        info.includes_kernel,
        sanitize_value(&info.summary),
        sanitize_value(&info.notes),
        sanitize_value(&info.signature_label),
    );
    let _ = security::with_system_write(|| {
        ensure_dir_all(UPDATE_DIR)?;
        fs::write_file(LAST_CHECK_PATH, body.as_bytes())
    });
}

/// Returns a complete OTA status snapshot.
pub fn status() -> UpdateStatus {
    let current_version = current_os_version();
    let config = load_config();
    let last_check = read_cached_check();
    let staged = read_staged_meta();
    let pending_boot_op = backup::read_pending_op()
        .map(|op| op.kind == PendingOpKind::SystemUpdate)
        .unwrap_or(false);
    let progress = http::download_progress();
    UpdateStatus {
        current_version,
        config,
        last_check,
        staged,
        pending_boot_op,
        progress,
    }
}

/// Queries the configured update server for a signed manifest, verifies its Ed25519 signature,
/// and compares it against the active Artan OS version.
pub fn check_for_updates() -> Result<UpdateManifestInfo, &'static str> {
    let cfg = load_config();
    let cur = current_os_version();
    let base = cfg.server_url.trim_end_matches('/');
    let static_url = format!("{}/v1/updates/{}/manifest.cfg", base, cfg.channel);
    let dynamic_url = format!(
        "{}/v1/updates/manifest?channel={}&version={}&arch=x86_64",
        base, cfg.channel, cur
    );

    let resp = if is_static_host(&cfg.server_url) {
        serial_println!("[UPDATE] Checking static manifest at {}", static_url);
        http::get(&static_url)?
    } else {
        serial_println!("[UPDATE] Checking manifest at {}", dynamic_url);
        let primary = http::get(&dynamic_url)?;
        if matches!(primary.status, 404 | 405) {
            serial_println!(
                "[UPDATE] Dynamic endpoint returned {}; trying static manifest at {}",
                primary.status,
                static_url
            );
            http::get(&static_url)?
        } else {
            primary
        }
    };
    if resp.status == 404 {
        return Err("No update release published for this channel");
    }
    if resp.status != 200 {
        return Err("Update server returned non-200 HTTP status");
    }
    let body = core::str::from_utf8(&resp.body).map_err(|_| "Update manifest is not valid UTF-8")?;

    let sig_status = pkg_sign::verify_update_manifest(body);
    if !is_signature_accepted(&sig_status, &cfg) {
        serial_println!(
            "[UPDATE] REJECTED manifest: signature status = {}",
            sig_status.short_label()
        );
        return Err("Update manifest Ed25519 signature invalid or untrusted");
    }

    let mut version = String::new();
    let mut min_version = String::new();
    let mut channel = cfg.channel.clone();
    let mut released_at = String::new();
    let mut raw_pkg_url = String::new();
    let mut package_size: u64 = 0;
    let mut package_sha256 = String::new();
    let mut includes_kernel = false;
    let mut summary = String::new();
    let mut notes = String::new();

    for line in body.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let val = v.trim();
            match k.trim() {
                "version" => version = String::from(val),
                "min_version" => min_version = String::from(val),
                "channel" => channel = String::from(val),
                "released_at" => released_at = String::from(val),
                "package_url" => raw_pkg_url = String::from(val),
                "package_size" => package_size = val.parse::<u64>().unwrap_or(0),
                "package_sha256" => package_sha256 = String::from(val),
                "includes_kernel" => includes_kernel = parse_bool(val, false),
                "summary" => summary = String::from(val),
                "notes" => notes = String::from(val),
                _ => {}
            }
        }
    }

    if version.is_empty() || raw_pkg_url.is_empty() || package_sha256.len() != 64 {
        return Err("Update manifest missing required fields");
    }

    let package_url = resolve_package_url(&cfg.server_url, &raw_pkg_url);
    let update_available = compare_versions(&version, &cur) == Ordering::Greater;
    let compatible = min_version.is_empty() || compare_versions(&cur, &min_version) != Ordering::Less;

    let info = UpdateManifestInfo {
        version,
        min_version,
        channel,
        released_at,
        package_url,
        package_size,
        package_sha256,
        includes_kernel,
        summary,
        notes,
        signature_label: String::from(sig_status.short_label()),
        update_available,
        compatible,
    };

    *LAST_CHECK.lock() = Some(info.clone());
    if security::can_write_system() {
        persist_last_check(&info);
    }

    serial_println!(
        "[UPDATE] Manifest verified ({}): latest={} current={} available={} compatible={}",
        info.signature_label,
        info.version,
        cur,
        info.update_available,
        info.compatible
    );
    Ok(info)
}

fn validate_entry_path(vol: u8, path: &str) -> Result<(), &'static str> {
    if path.is_empty() || path.contains("..") || path.contains('\\') || path.contains('\0') {
        return Err("ARTUPD: Unsafe entry path rejected");
    }
    match vol {
        target_vol::ROOT_VFS => {
            if path.starts_with("/System/")
                || path.starts_with("/Boot/")
                || path.starts_with("/Data/System/")
            {
                Ok(())
            } else {
                Err("ARTUPD: Root VFS entry outside allowed system directories")
            }
        }
        target_vol::EFI_ESP => {
            let rel = path.trim_start_matches('/');
            if rel.starts_with("Boot/") || rel.starts_with("EFI/BOOT/") {
                Ok(())
            } else {
                Err("ARTUPD: EFI ESP entry outside allowed boot paths")
            }
        }
        _ => Err("ARTUPD: Unknown target volume"),
    }
}

fn verify_package_buffer(
    bytes: &[u8],
    cfg: &UpdateConfig,
    cur_ver: &str,
) -> Result<(StagedUpdateInfo, artan_shared::artupd::ArtUpdHeader), &'static str> {
    let hdr = verify_container(bytes)?;
    let sig_status = pkg_sign::verify_artupd_bytes(bytes)?;
    if !is_signature_accepted(&sig_status, cfg) {
        return Err("Update package Ed25519 signature invalid or untrusted");
    }

    let version = String::from(cstr_trim(&hdr.target_version));
    let min_ver = cstr_trim(&hdr.min_version);
    let channel = String::from(cstr_trim(&hdr.channel));
    let summary = String::from(cstr_trim(&hdr.summary));

    if version.is_empty() {
        return Err("ARTUPD: Empty target_version");
    }
    if !min_ver.is_empty() && compare_versions(cur_ver, min_ver) == Ordering::Less {
        return Err("Current Artan OS version is older than package min_version");
    }

    let mut file_count: u32 = 0;
    let mut needs_esp = false;
    for i in 0..(hdr.entry_count as usize) {
        let entry = get_entry(bytes, i).ok_or("ARTUPD: Missing entry")?;
        if entry.action == entry_action::SIGNATURE {
            continue;
        }
        if entry.action != entry_action::WRITE_FILE && entry.action != entry_action::DELETE_FILE {
            return Err("ARTUPD: Unsupported entry action");
        }
        let p = cstr_trim(&entry.path);
        validate_entry_path(entry.target_vol, p)?;
        if entry.target_vol == target_vol::EFI_ESP {
            needs_esp = true;
        }
        file_count = file_count.saturating_add(1);
    }

    if needs_esp && os_detector::find_active_esp_mount().is_none() {
        return Err("ARTUPD: Package updates EFI boot files but ARTAN_EFI is not mounted");
    }

    let mut h = Sha256::new();
    h.update(bytes);
    let digest = h.finalize();

    let info = StagedUpdateInfo {
        version,
        channel: if channel.is_empty() {
            String::from("stable")
        } else {
            channel
        },
        summary,
        file_count,
        total_bytes: bytes.len() as u64,
        sha256: crate::crypto::hex_encode(&digest),
        signature_label: String::from(sig_status.short_label()),
        includes_kernel: (hdr.flags & ARTUPD_FLAG_INCLUDES_KERNEL) != 0 || needs_esp,
        pkg_path: String::from(STAGED_PKG_PATH),
    };
    Ok((info, hdr))
}

fn write_staged_meta(info: &StagedUpdateInfo) -> Result<(), &'static str> {
    let body = format!(
        "# Artan OS Staged System Update\nversion={}\nchannel={}\nsummary={}\nfile_count={}\ntotal_bytes={}\nsha256={}\nsignature={}\nincludes_kernel={}\n",
        sanitize_value(&info.version),
        sanitize_value(&info.channel),
        sanitize_value(&info.summary),
        info.file_count,
        info.total_bytes,
        sanitize_value(&info.sha256),
        sanitize_value(&info.signature_label),
        info.includes_kernel,
    );
    fs::write_file(STAGED_META_PATH, body.as_bytes())
}

/// Streams the latest verified `.artupd` package from the configured server to
/// `/Data/System/Updates/staged.artupd`, verifies its SHA-256 and Ed25519 signature, and stages it.
pub fn download_update() -> Result<StagedUpdateInfo, &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required");
    }
    let cfg = load_config();
    let manifest = match read_cached_check() {
        Some(m) => m,
        None => check_for_updates()?,
    };
    if !manifest.compatible {
        return Err("Update requires a newer minimum Artan OS version");
    }

    let expected_sha =
        hex_decode_32(&manifest.package_sha256).ok_or("Manifest package_sha256 invalid")?;

    serial_println!(
        "[UPDATE] Downloading v{} from {} -> {}",
        manifest.version,
        manifest.package_url,
        STAGED_PKG_PATH
    );

    let dl = security::with_system_write(|| {
        ensure_dir_all(UPDATE_DIR)?;
        http::download_to_file(&manifest.package_url, STAGED_PKG_PATH, MAX_UPDATE_PKG_BYTES)
    })?;

    serial_println!(
        "[UPDATE] Download complete: HTTP {} ({} bytes from {}.{}.{}.{}, tls={}, cert_ok={}, ca='{}', sha256={})",
        dl.status,
        dl.bytes_written,
        dl.resolved_ip[0],
        dl.resolved_ip[1],
        dl.resolved_ip[2],
        dl.resolved_ip[3],
        dl.tls_cipher.unwrap_or("plain"),
        dl.cert_verified,
        dl.verified_root_ca,
        dl.sha256_hex
    );

    if !ct_eq(&dl.sha256, &expected_sha) {
        let _ = security::with_system_write(|| fs::remove(STAGED_PKG_PATH));
        return Err("Downloaded package SHA-256 does not match signed manifest");
    }

    let cur_ver = current_os_version();
    let bytes = fs::read_file(STAGED_PKG_PATH)?;
    let (info, _) = match verify_package_buffer(&bytes, &cfg, &cur_ver) {
        Ok(res) => res,
        Err(e) => {
            let _ = security::with_system_write(|| fs::remove(STAGED_PKG_PATH));
            return Err(e);
        }
    };

    if info.version != manifest.version {
        let _ = security::with_system_write(|| fs::remove(STAGED_PKG_PATH));
        return Err("Package header version does not match signed manifest version");
    }

    security::with_system_write(|| {
        write_staged_meta(&info)?;
        let _ = fs::sync();
        Ok(())
    })?;

    serial_println!(
        "[UPDATE] Staged v{} ({} files, {} bytes, {})",
        info.version,
        info.file_count,
        info.total_bytes,
        info.signature_label
    );
    Ok(info)
}

/// Stages a local/USB `.artupd` package after full CRC-32, SHA-256, and Ed25519 verification.
pub fn stage_local_package(vfs_path: &str) -> Result<StagedUpdateInfo, &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required");
    }
    let cfg = load_config();
    let cur_ver = current_os_version();
    let bytes = fs::read_file(vfs_path)?;
    let (info, _) = verify_package_buffer(&bytes, &cfg, &cur_ver)?;

    security::with_system_write(|| {
        ensure_dir_all(UPDATE_DIR)?;
        fs::write_file(STAGED_PKG_PATH, &bytes)?;
        write_staged_meta(&info)?;
        let _ = fs::sync();
        Ok(())
    })?;

    serial_println!(
        "[UPDATE] Staged local package '{}' -> v{} ({})",
        vfs_path,
        info.version,
        info.signature_label
    );
    Ok(info)
}

/// Queues the verified staged package in `ARTAN_RECOVERY:/pending_op.cfg` for offline Ring 0
/// boot installation (and optionally triggers an immediate reboot).
pub fn schedule_staged_install(reboot: bool) -> Result<String, &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required");
    }
    let cfg = load_config();
    let cur_ver = current_os_version();
    let bytes = fs::read_file(STAGED_PKG_PATH).map_err(|_| "No staged update package found")?;
    let (info, _) = verify_package_buffer(&bytes, &cfg, &cur_ver)?;

    let note = if info.summary.is_empty() {
        format!("Artan OS {}", info.version)
    } else {
        format!("{} - {}", info.version, info.summary)
    };
    backup::schedule_pending_op(PendingOpKind::SystemUpdate, STAGED_PKG_PATH, &note)?;

    if reboot {
        let _ = fs::sync();
        let _ = fs::recovery_sync();
        crate::arch::power::reboot_immediate();
    }
    Ok(info.version)
}

/// Cancels any queued `SystemUpdate` boot operation and removes the staged `.artupd` package.
pub fn cancel_staged_update() -> Result<(), &'static str> {
    if !security::can_write_system() {
        return Err("Administrator privileges required");
    }
    if let Some(op) = backup::read_pending_op() {
        if op.kind == PendingOpKind::SystemUpdate {
            backup::clear_pending_op()?;
        }
    }
    security::with_system_write(|| {
        let _ = fs::remove(STAGED_PKG_PATH);
        let _ = fs::remove(STAGED_META_PATH);
        let _ = fs::sync();
    });
    Ok(())
}

fn append_update_history(
    ts: &str,
    from_ver: &str,
    to_ver: &str,
    channel: &str,
    file_count: u32,
    summary: &str,
) {
    let _ = ensure_dir_all("/Data/Logs");
    let mut existing = fs::read_file(UPDATE_HISTORY_PATH)
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_default();
    if existing.len() > 32 * 1024 {
        let cut = existing.len() - 16 * 1024;
        if let Some(nl) = existing[cut..].find('\n') {
            existing = String::from(&existing[cut + nl + 1..]);
        }
    }
    let line = format!(
        "{}|{}|{}|{}|{}|{}\n",
        sanitize_value(ts),
        sanitize_value(from_ver),
        sanitize_value(to_ver),
        sanitize_value(channel),
        file_count,
        sanitize_value(summary),
    );
    existing.push_str(&line);
    let _ = fs::write_file(UPDATE_HISTORY_PATH, existing.as_bytes());
}

/// Reads applied system update history from `/Data/Logs/update_history.log` (newest first).
pub fn list_history() -> Vec<UpdateHistoryEntry> {
    let mut out = Vec::new();
    let Ok(raw) = fs::read_file(UPDATE_HISTORY_PATH) else {
        return out;
    };
    let Ok(text) = core::str::from_utf8(&raw) else {
        return out;
    };
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = t.split('|').collect();
        if parts.len() >= 6 {
            out.push(UpdateHistoryEntry {
                timestamp: String::from(parts[0]),
                from_version: String::from(parts[1]),
                to_version: String::from(parts[2]),
                channel: String::from(parts[3]),
                file_count: parts[4].parse::<u32>().unwrap_or(0),
                summary: String::from(parts[5]),
            });
        }
    }
    out.reverse();
    out
}

/// Applies a verified `.artupd` package in Ring 0 (invoked offline during early boot by
/// `backup::execute_pending_op_at_boot`, or directly via `update install --now`).
///
/// Automatically creates a `System` restore point on `ARTAN_RECOVERY` before mutating any file
/// (when `auto_backup=true`) and rolls back automatically if any write fails.
pub fn apply_staged_update_now(
    pkg_path: &str,
    mut splash: Option<&mut BootSplash>,
) -> Result<Vec<(u8, String)>, &'static str> {
    let mut log = Vec::new();
    let cfg = load_config();
    let old_ver = current_os_version();

    let title = crate::i18n::tr("boot.op.update.title", "Applying System Update...");
    let st_verify = crate::i18n::tr(
        "boot.update.stage.verify",
        "Verifying update package integrity...",
    );
    if let Some(sp) = splash.as_deref_mut() {
        sp.render_offline_op(&title, pkg_path, &st_verify, 22);
    }

    let bytes = fs::read_file(pkg_path).map_err(|_| "Staged update package not found")?;
    let (info, hdr) = verify_package_buffer(&bytes, &cfg, &old_ver)?;

    log.push((
        TONE_ACCENT,
        format!(
            "Verified update package v{} ({}, {} entries, {}).",
            info.version, info.channel, info.file_count, info.signature_label
        ),
    ));

    // Pre-update automatic system restore point on ARTAN_RECOVERY for rollback safety.
    let mut rollback_snap_id: Option<String> = None;
    if cfg.auto_backup && fs::recovery_available() {
        if let Some(sp) = splash.as_deref_mut() {
            sp.render_offline_op(
                &title,
                &format!("v{} -> v{}", old_ver, info.version),
                "Creating pre-update restore point...",
                30,
            );
        }
        let snap_name = format!("pre_update_{}", old_ver);
        match security::with_system_write(|| backup::create_snapshot(&snap_name, BackupScope::SystemConfig))
        {
            Ok(snap) => {
                log.push((
                    TONE_OK,
                    format!(
                        "[OK] Created pre-update restore point '{}' ({}).",
                        snap.id, snap.name
                    ),
                ));
                rollback_snap_id = Some(snap.id);
            }
            Err(e) => {
                log.push((
                    TONE_WARN,
                    format!("[WARN] Pre-update snapshot skipped: {}", e),
                ));
            }
        }
    }

    let esp_mount = os_detector::find_active_esp_mount();
    let total_entries = (hdr.entry_count as usize).max(1);
    let mut applied_files: u32 = 0;

    let apply_res: Result<(), &'static str> = security::with_system_write(|| {
        for i in 0..(hdr.entry_count as usize) {
            let entry = get_entry(&bytes, i).ok_or("ARTUPD: Missing entry")?;
            if entry.action == entry_action::SIGNATURE {
                continue;
            }
            let raw_path = cstr_trim(&entry.path);
            let pct = (34 + ((i * 50) / total_entries)).min(84) as u8;
            if let Some(sp) = splash.as_deref_mut() {
                sp.render_offline_op(
                    &title,
                    &format!("v{} ({})", info.version, info.summary),
                    &format!("Updating {}...", raw_path),
                    pct,
                );
            }

            let target_path = match entry.target_vol {
                target_vol::ROOT_VFS => String::from(raw_path),
                target_vol::EFI_ESP => {
                    let Some(ref esp) = esp_mount else {
                        return Err("ARTUPD: Active EFI ESP mount unavailable");
                    };
                    format!(
                        "{}/{}",
                        esp.trim_end_matches('/'),
                        raw_path.trim_start_matches('/')
                    )
                }
                _ => return Err("ARTUPD: Unsupported target volume"),
            };

            match entry.action {
                entry_action::WRITE_FILE => {
                    let payload = entry_payload(&bytes, &entry)?;
                    ensure_parent_dirs(&target_path)?;
                    fs::write_file(&target_path, payload)?;
                    applied_files = applied_files.saturating_add(1);
                    log.push((
                        TONE_TEXT,
                        format!("  [WRITE] {} ({} B)", target_path, payload.len()),
                    ));
                }
                entry_action::DELETE_FILE => {
                    let _ = fs::remove(&target_path);
                    applied_files = applied_files.saturating_add(1);
                    log.push((TONE_TEXT, format!("  [DEL]   {}", target_path)));
                }
                _ => return Err("ARTUPD: Invalid entry action"),
            }
        }
        Ok(())
    });

    if let Err(err) = apply_res {
        log.push((TONE_ERR, format!("[ERR] Update failed mid-apply: {}", err)));
        if let Some(ref snap_id) = rollback_snap_id {
            if let Some(sp) = splash.as_deref_mut() {
                sp.render_offline_op(
                    &title,
                    "Rolling back system files...",
                    snap_id,
                    90,
                );
            }
            let _ = security::with_system_write(|| backup::restore_snapshot_now(snap_id));
            log.push((
                TONE_WARN,
                format!("[ROLLBACK] Restored pre-update snapshot '{}'.", snap_id),
            ));
        }
        security::with_system_write(|| {
            let _ = fs::remove(STAGED_PKG_PATH);
            let _ = fs::remove(STAGED_META_PATH);
            let _ = fs::sync();
        });
        return Err(err);
    }

    let ts = format_now_iso();
    security::with_system_write(|| {
        let _ = ensure_dir_all("/Data/System");
        let _ = ensure_dir_all("/Data/Logs");
        let rel_body = format!(
            "# Artan OS Installed Release\nversion={}\nprevious={}\nchannel={}\nupdated_at={}\n",
            sanitize_value(&info.version),
            sanitize_value(&old_ver),
            sanitize_value(&info.channel),
            ts
        );
        let _ = fs::write_file(OS_RELEASE_PATH, rel_body.as_bytes());

        let last_log = format!(
            "Artan OS System Update Applied\nfrom_version={}\nversion={}\nchannel={}\nfiles={}\nsummary={}\nsignature={}\ntimestamp={}\n",
            old_ver,
            info.version,
            info.channel,
            applied_files,
            info.summary,
            info.signature_label,
            ts
        );
        let _ = fs::write_file(LAST_UPDATE_LOG_PATH, last_log.as_bytes());
        append_update_history(
            &ts,
            &old_ver,
            &info.version,
            &info.channel,
            applied_files,
            &info.summary,
        );

        let _ = fs::remove(STAGED_PKG_PATH);
        let _ = fs::remove(STAGED_META_PATH);
        let _ = fs::sync();
    });

    log.push((
        TONE_OK,
        format!(
            "[OK] Artan OS updated {} -> {} ({} file(s) applied).",
            old_ver, info.version, applied_files
        ),
    ));
    serial_println!(
        "[UPDATE] Offline system update complete: {} -> {} ({} files).",
        old_ver,
        info.version,
        applied_files
    );
    Ok(log)
}
