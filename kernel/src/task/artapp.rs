//! # Native `*.artapp` Binary Package Loader & App Registry (`kernel/src/task/artapp.rs`)
//!
//! Validates CRC32-verified single-file `*.artapp` containers (Phase 14D),
//! extracts embedded metadata (`Manifest`) and PNG icons (`IconPng`) without
//! loading the executable, discovers installed packages across `/Artan/Apps`
//! and `/System/Apps`, and spawns isolated Ring 3 processes with their
//! embedded PNG icons bound automatically to their Artan UI window!

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use artan_shared::artapp::{
    find_section, get_section_entry, section_kind, verify_package, ArtAppHeader, ArtAppSection,
    ARTAPP_FLAG_INSTALLER,
};
use artan_shared::artloc::{find_bundle_locale, lookup_raw, unescape_into, DEFAULT_LOCALE};

use crate::fs::{self, VfsNodeKind};
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::task::elf_loader;
use crate::ui::icons::{self, AppIcon, IconId};
use crate::image::ImageBuffer;
use crate::ui::ipc;

/// Declarative context-menu extension declared in an `.artapp` manifest (`ctx_menu=...`).
#[derive(Debug, Clone)]
pub struct ContextMenuDecl {
    pub id: String,
    pub target: String,
    pub icon: String,
    pub label_key: String,
    pub label: String,
    pub args_template: String,
}

/// Parsed UTF-8 `key=value` manifest embedded inside a `.artapp` package's `Manifest` section.
#[derive(Debug, Clone)]
pub struct ArtAppManifest {
    pub id: String,
    pub name: String,
    pub name_key: String,
    pub version: String,
    pub category: String,
    pub author: String,
    pub description: String,
    pub description_key: String,
    pub entry: String,
    pub min_os_version: String,
    pub permissions: String,
    pub single_instance: bool,
    pub help_summary: String,
    pub help_usage: String,
    pub help_details: String,
    pub help_examples: Vec<String>,
    pub ctx_menu_group: String,
    pub ctx_menu_group_key: String,
    pub ctx_menu_icon: String,
    pub ctx_menus: Vec<ContextMenuDecl>,
}

impl ArtAppManifest {
    pub fn parse(raw: &str, fallback_name: &str) -> Self {
        let mut m = Self {
            id: String::new(),
            name: String::from(fallback_name),
            name_key: String::new(),
            version: String::from(artan_shared::ARTAN_OS_VERSION),
            category: String::from("Apps"),
            author: String::from("Artan Developer"),
            description: String::from("Standalone Ring 3 Artan OS application"),
            description_key: String::new(),
            entry: String::from(fallback_name),
            min_os_version: String::from(artan_shared::ARTAN_OS_VERSION),
            permissions: String::new(),
            single_instance: false,
            help_summary: String::new(),
            help_usage: String::new(),
            help_details: String::new(),
            help_examples: Vec::new(),
            ctx_menu_group: String::new(),
            ctx_menu_group_key: String::new(),
            ctx_menu_icon: String::new(),
            ctx_menus: Vec::new(),
        };

        for line in raw.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = t.split_once('=') {
                let val = v.trim();
                match k.trim() {
                    "id" => m.id = String::from(val),
                    "name" => m.name = String::from(val),
                    "name_key" => m.name_key = String::from(val),
                    "version" => m.version = String::from(val),
                    "category" => m.category = String::from(val),
                    "author" => m.author = String::from(val),
                    "description" => m.description = String::from(val),
                    "description_key" => m.description_key = String::from(val),
                    "entry" => m.entry = String::from(val),
                    "min_os_version" => m.min_os_version = String::from(val),
                    "permissions" => m.permissions = String::from(val),
                    "single_instance" => {
                        m.single_instance = val.eq_ignore_ascii_case("true") || val == "1";
                    }
                    "help_summary" => m.help_summary = String::from(val),
                    "help_usage" => m.help_usage = String::from(val),
                    "help_details" => m.help_details = String::from(val),
                    "help_examples" => {
                        m.help_examples = val
                            .split('|')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(String::from)
                            .collect();
                    }
                    "ctx_menu_group" => m.ctx_menu_group = String::from(val),
                    "ctx_menu_group_key" => m.ctx_menu_group_key = String::from(val),
                    "ctx_menu_icon" => m.ctx_menu_icon = String::from(val),
                    "ctx_menu" => {
                        // Format: id|target|icon|label_key|fallback_label|args_template
                        let parts: Vec<&str> = val.splitn(6, '|').collect();
                        if parts.len() == 6 {
                            let id = parts[0].trim();
                            let label = parts[4].trim();
                            if !id.is_empty() && !label.is_empty() {
                                m.ctx_menus.push(ContextMenuDecl {
                                    id: String::from(id),
                                    target: String::from(parts[1].trim()),
                                    icon: String::from(parts[2].trim()),
                                    label_key: String::from(parts[3].trim()),
                                    label: String::from(label),
                                    args_template: String::from(parts[5].trim()),
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        if m.id.is_empty() {
            m.id = format!("artan.{}", fallback_name.to_ascii_lowercase());
        }
        m
    }
}

/// Cached descriptor for a discovered `*.artapp` package on VFS storage.
#[derive(Debug, Clone)]
pub struct InstalledArtApp {
    pub path: String,
    pub manifest: ArtAppManifest,
    pub icon_id: Option<u32>,
    pub locales_bundle: Option<String>,
    pub file_size: usize,
    pub signature: crate::crypto::pkg_sign::SignatureStatus,
}

impl InstalledArtApp {
    pub fn app_icon(&self) -> AppIcon {
        if let Some(id) = self.icon_id {
            AppIcon::Dynamic {
                id,
                fallback: IconId::ArtanLogo,
            }
        } else {
            AppIcon::Pack(IconId::ArtanLogo)
        }
    }

    /// Resolves a dotted `.artloc` key for this package in the active OS language:
    /// 1. App's embedded `section_kind::LOCALES` bundle (active locale)
    /// 2. System `/System/Languages/*.artloc` catalog (active locale -> `en-US`)
    /// 3. App's embedded `section_kind::LOCALES` bundle (`en-US` fallback)
    pub fn lookup_locale(&self, key: &str) -> Option<String> {
        if key.is_empty() {
            return None;
        }
        let active = crate::i18n::active_code();
        if let Some(ref bundle) = self.locales_bundle {
            if let Some(block) = find_bundle_locale(bundle, &active) {
                if let Some(raw) = lookup_raw(block, key) {
                    let mut out = String::with_capacity(raw.len());
                    let _ = unescape_into(raw, &mut out);
                    return Some(out);
                }
            }
        }
        if let Some(sys_val) = crate::i18n::tr_opt(key) {
            return Some(sys_val);
        }
        if let Some(ref bundle) = self.locales_bundle {
            if let Some(block) = find_bundle_locale(bundle, DEFAULT_LOCALE) {
                if let Some(raw) = lookup_raw(block, key) {
                    let mut out = String::with_capacity(raw.len());
                    let _ = unescape_into(raw, &mut out);
                    return Some(out);
                }
            }
        }
        None
    }

    /// Returns the live-localized display name for Start Menu, Desktop Shortcuts, and Launcher.
    pub fn localized_name(&self) -> String {
        if !self.manifest.name_key.is_empty() {
            if let Some(v) = self.lookup_locale(&self.manifest.name_key) {
                return v;
            }
        }
        // Standard convention: third-party apps can also define `[app]\nname=...` inside embedded `.artloc`.
        if self.locales_bundle.is_some() {
            if let Some(v) = self.lookup_locale("app.name") {
                return v;
            }
        }
        self.manifest.name.clone()
    }

    /// Returns the live-localized subtitle/description for Start Menu and App Info.
    pub fn localized_description(&self) -> String {
        if !self.manifest.description_key.is_empty() {
            if let Some(v) = self.lookup_locale(&self.manifest.description_key) {
                return v;
            }
        }
        if self.locales_bundle.is_some() {
            if let Some(v) = self.lookup_locale("app.description") {
                return v;
            }
        }
        self.manifest.description.clone()
    }
}

/// Full inspection result returned by [`inspect_artapp`] (`artapp info <path>`).
pub struct ArtAppInspection {
    pub header: ArtAppHeader,
    pub manifest: ArtAppManifest,
    pub sections: Vec<ArtAppSection>,
    pub icon_info: Option<(u32, u32)>,
    pub signature: crate::crypto::pkg_sign::SignatureStatus,
}

static INSTALLED_APPS: IrqSpinLock<Vec<InstalledArtApp>> = IrqSpinLock::new(Vec::new());

/// Returns `true` if `path` ends with `.artapp` (case-insensitive).
#[inline]
pub fn is_artapp_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".artapp")
}

/// Inspects and CRC32-verifies a `.artapp` container on VFS without executing it.
pub fn inspect_artapp(vfs_path: &str) -> Result<ArtAppInspection, &'static str> {
    let bytes = fs::read_file(vfs_path)?;
    let header = verify_package(&bytes)?;

    let fallback = vfs_path
        .rsplit('/')
        .next()
        .unwrap_or(vfs_path)
        .trim_end_matches(".artapp")
        .trim_end_matches(".ARTAPP");

    let manifest = if let Some(m_bytes) = find_section(&bytes, section_kind::MANIFEST) {
        let text = core::str::from_utf8(m_bytes).unwrap_or("");
        ArtAppManifest::parse(text, fallback)
    } else {
        ArtAppManifest::parse("", fallback)
    };

    let mut sections = Vec::with_capacity(header.section_count as usize);
    for i in 0..(header.section_count as usize) {
        if let Some(sec) = get_section_entry(&bytes, i) {
            sections.push(sec);
        }
    }

    let icon_info = find_section(&bytes, section_kind::ICON_PNG)
        .and_then(|png| ImageBuffer::decode_bounded(png, 64, 64).ok())
        .map(|img| (img.orig_width, img.orig_height));
    let signature = crate::crypto::pkg_sign::verify_artapp_bytes(&bytes)
        .unwrap_or(crate::crypto::pkg_sign::SignatureStatus::InvalidTampered);

    Ok(ArtAppInspection {
        header,
        manifest,
        sections,
        icon_info,
        signature,
    })
}

/// Scans `/Artan/Apps` and `/System/Apps` for valid `*.artapp` packages, caching
/// their manifests and decoded PNG icons for Start Menu, File Manager, and Launcher.
pub fn scan_installed_apps() -> usize {
    let mut discovered: Vec<InstalledArtApp> = Vec::new();
    let dirs = ["/Artan/Apps", "/System/Apps"];

    for dir in dirs {
        let Ok(entries) = fs::list_dir(dir) else {
            continue;
        };
        for ent in entries {
            if ent.kind != VfsNodeKind::File || !is_artapp_path(&ent.name) {
                continue;
            }
            let full_path = format!("{}/{}", dir, ent.name);
            let Ok(bytes) = fs::read_file(&full_path) else {
                continue;
            };
            let Ok(sig_status) = crate::crypto::pkg_sign::verify_artapp_bytes(&bytes) else {
                serial_println!("[ARTAPP] Skipping invalid/corrupt package '{}'.", full_path);
                continue;
            };
            if sig_status.is_tampered() {
                serial_println!(
                    "[ARTAPP] REJECTED tampered Ed25519 signature on '{}'.",
                    full_path
                );
                continue;
            }

            let fallback = ent
                .name
                .trim_end_matches(".artapp")
                .trim_end_matches(".ARTAPP");
            let manifest = if let Some(m_bytes) = find_section(&bytes, section_kind::MANIFEST) {
                ArtAppManifest::parse(core::str::from_utf8(m_bytes).unwrap_or(""), fallback)
            } else {
                ArtAppManifest::parse("", fallback)
            };

            let icon_id = find_section(&bytes, section_kind::ICON_PNG)
                .and_then(|png| ImageBuffer::decode_bounded(png, 64, 64).ok())
                .map(|img| {
                    ipc::register_app_id_icon(&manifest.id, img.clone());
                    icons::register_dynamic_icon(img)
                });

            let locales_bundle = find_section(&bytes, section_kind::LOCALES)
                .and_then(|b| core::str::from_utf8(b).ok())
                .map(String::from);

            serial_println!(
                "[ARTAPP] Discovered '{}' (id='{}', v{}, {} B, icon={}, locales={}, sig='{}')",
                manifest.name,
                manifest.id,
                manifest.version,
                bytes.len(),
                icon_id.is_some(),
                locales_bundle.is_some(),
                sig_status.short_label()
            );

            discovered.push(InstalledArtApp {
                path: full_path,
                manifest,
                icon_id,
                locales_bundle,
                file_size: bytes.len(),
                signature: sig_status,
            });
        }
    }

    let count = discovered.len();
    *INSTALLED_APPS.lock() = discovered;
    count
}

/// Returns a snapshot of all discovered `*.artapp` packages.
pub fn installed_apps() -> Vec<InstalledArtApp> {
    INSTALLED_APPS.lock().clone()
}

/// Verifies, extracts, and launches a `*.artapp` package from `vfs_path` in Ring 3!
///
/// If the package carries `ARTAPP_FLAG_INSTALLER`, automatically launches the graphical
/// Artan App Installer Wizard (`/System/Apps/installer.artapp`) with `vfs_path` as its argument.
pub fn spawn_artapp_from_vfs(
    vfs_path: &str,
    cmdline_args: &str,
) -> Result<(u64, u64), &'static str> {
    let bytes = fs::read_file(vfs_path)?;
    let hdr = verify_package(&bytes)?;

    // Setup/Installer `.artapp` package -> launch the native graphical Artan App Installer!
    if (hdr.flags & ARTAPP_FLAG_INSTALLER) != 0 && vfs_path != "/System/Apps/installer.artapp" {
        serial_println!(
            "[ARTAPP] Detected installer package '{}' -> launching Artan App Installer.",
            vfs_path
        );
        return spawn_artapp_from_vfs("/System/Apps/installer.artapp", vfs_path);
    }

    let elf_slice =
        find_section(&bytes, section_kind::ELF64).ok_or("ARTAPP: Missing ELF64 executable section")?;

    let fallback = vfs_path
        .rsplit('/')
        .next()
        .unwrap_or(vfs_path)
        .trim_end_matches(".artapp")
        .trim_end_matches(".ARTAPP");

    let manifest = if let Some(m_bytes) = find_section(&bytes, section_kind::MANIFEST) {
        ArtAppManifest::parse(core::str::from_utf8(m_bytes).unwrap_or(""), fallback)
    } else {
        ArtAppManifest::parse("", fallback)
    };

    // Single-instance enforcement: focus existing active window and forward fresh CLI args instead of spawning a duplicate!
    let is_single = manifest.single_instance
        || manifest.id.eq_ignore_ascii_case("artan.settings")
        || manifest.id.eq_ignore_ascii_case("artan.monitor");
    if is_single {
        if let Some((existing_pid, _handle)) = ipc::find_window_by_app_id(&manifest.id) {
            let trimmed_args = cmdline_args.trim();
            if !trimmed_args.is_empty() {
                let _ = ipc::push_open_args_by_app_id(&manifest.id, String::from(trimmed_args));
            }
            crate::ui::request_focus_app(&manifest.id);
            serial_println!(
                "[ARTAPP] Single-instance '{}' already active (PID={}) -> focused existing window (args='{}').",
                manifest.id,
                existing_pid,
                trimmed_args
            );
            return Ok((existing_pid, 0));
        }
    }

    // Register embedded PNG icon by app_id BEFORE spawning so the very first SYS_WIN_CREATE binds it race-free!
    if let Some(png_bytes) = find_section(&bytes, section_kind::ICON_PNG) {
        if let Ok(img) = ImageBuffer::decode_bounded(png_bytes, 64, 64) {
            ipc::register_app_id_icon(&manifest.id, img);
        }
    }

    let caps = crate::security::AppCapabilities::from_manifest_permissions(&manifest.permissions);
    let (pid, entry) = elf_loader::spawn_elf_from_bytes_sandboxed(
        &manifest.name,
        &manifest.id,
        vfs_path,
        elf_slice,
        cmdline_args,
        caps,
    )?;

    if manifest.id != "artan.desktop" && manifest.id != "artan.shell" {
        crate::ui::notify_app_launching(pid);
    }

    serial_println!(
        "[ARTAPP] Launched '{}' v{} from '{}' -> PID={} entry=0x{:X} caps=[{}]",
        manifest.name,
        manifest.version,
        vfs_path,
        pid,
        entry,
        caps.describe()
    );

    Ok((pid, entry))
}

/// Installs a `.artapp` or installer `.artapp` (`ARTAPP_FLAG_INSTALLER`) package into `/Artan/Apps/`,
/// refreshes the live Start Menu registry, and optionally creates a Desktop Shortcut.
pub fn install_artapp_package(
    src_vfs_path: &str,
    create_shortcut: bool,
) -> Result<String, &'static str> {
    let outer_bytes = fs::read_file(src_vfs_path)?;
    let outer_hdr = verify_package(&outer_bytes)?;

    // Extract inner runnable `.artapp` if this is a setup/installer container; otherwise install directly.
    let inner_slice: &[u8] = if (outer_hdr.flags & ARTAPP_FLAG_INSTALLER) != 0 {
        let payload = find_section(&outer_bytes, section_kind::INSTALL_PAYLOAD)
            .ok_or("INSTALL: Missing inner runnable .artapp payload")?;
        let _ = verify_package(payload)?;
        payload
    } else {
        &outer_bytes
    };

    let fallback = src_vfs_path
        .rsplit('/')
        .next()
        .unwrap_or("app")
        .trim_end_matches(".artapp")
        .trim_end_matches(".ARTAPP")
        .trim_end_matches("-setup");
    let manifest = if let Some(m_bytes) = find_section(inner_slice, section_kind::MANIFEST) {
        ArtAppManifest::parse(core::str::from_utf8(m_bytes).unwrap_or(""), fallback)
    } else {
        ArtAppManifest::parse("", fallback)
    };

    let clean_entry: String = manifest
        .entry
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let slug = if clean_entry.is_empty() {
        String::from("app")
    } else {
        clean_entry
    };
    let dest_path = format!("/Artan/Apps/{}.artapp", slug);

    let _ = fs::create_dir("/Artan");
    let _ = fs::create_dir("/Artan/Apps");
    fs::write_file(&dest_path, inner_slice)?;
    let _ = fs::sync();

    let count = scan_installed_apps();
    serial_println!(
        "[INSTALL] Installed '{}' v{} -> '{}' (registry now has {} apps, shortcut={}).",
        manifest.name,
        manifest.version,
        dest_path,
        count,
        create_shortcut
    );

    if create_shortcut {
        let icon = installed_apps()
            .into_iter()
            .find(|a| a.path == dest_path)
            .map(|a| a.app_icon())
            .unwrap_or(AppIcon::Pack(IconId::ArtanLogo));
        crate::ui::request_add_artapp_shortcut(
            manifest.id.clone(),
            manifest.name.clone(),
            icon,
            dest_path.clone(),
        );
    }

    Ok(dest_path)
}

/// Returns `true` for core OS / shell / management applications that cannot be uninstalled.
pub fn is_system_critical_app(app_id: &str) -> bool {
    let id = app_id.trim();
    id.eq_ignore_ascii_case("artan.settings")
        || id.eq_ignore_ascii_case("artan.filemanager")
        || id.eq_ignore_ascii_case("artan.terminal")
        || id.eq_ignore_ascii_case("artan.monitor")
        || id.eq_ignore_ascii_case("artan.devices")
        || id.eq_ignore_ascii_case("artan.installer")
        || id.eq_ignore_ascii_case("artan.store")
        || id.eq_ignore_ascii_case("artan.desktop")
        || id.eq_ignore_ascii_case("artan.shell")
}

/// Uninstalls a non-critical `.artapp` package by `app_id` (or VFS path), terminates any running
/// instance, removes matching Desktop `.artcut` shortcuts, and refreshes the live app registry.
pub fn uninstall_artapp(app_id_or_path: &str) -> Result<String, &'static str> {
    let target = app_id_or_path.trim();
    if target.is_empty() {
        return Err("Missing application ID");
    }
    let pkg = {
        let tbl = INSTALLED_APPS.lock();
        tbl.iter()
            .find(|a| {
                a.manifest.id.eq_ignore_ascii_case(target)
                    || a.path.eq_ignore_ascii_case(target)
            })
            .cloned()
    }
    .ok_or("Application package not found")?;

    if is_system_critical_app(&pkg.manifest.id) {
        return Err("System critical application cannot be uninstalled");
    }

    let _ = crate::task::stop_tasks_by_app_id(&pkg.manifest.id);

    crate::security::with_system_write(|| fs::remove(&pkg.path))?;

    // Remove matching `.artcut` shortcut from the active user's Desktop if present.
    let desk_dir = format!("{}/Desktop", crate::security::active_user().home_dir);
    if let Ok(entries) = fs::list_dir(&desk_dir) {
        for ent in entries {
            if ent.kind == VfsNodeKind::File && ent.name.to_ascii_lowercase().ends_with(".artcut") {
                let fpath = format!("{}/{}", desk_dir, ent.name);
                if let Ok(bytes) = fs::read_file(&fpath) {
                    if let Ok(txt) = core::str::from_utf8(&bytes) {
                        let matches_app = txt.lines().any(|ln| {
                            if let Some((k, v)) = ln.split_once('=') {
                                let kt = k.trim();
                                let vt = v.trim();
                                (kt.eq_ignore_ascii_case("target") && vt.eq_ignore_ascii_case(&pkg.path))
                                    || (kt.eq_ignore_ascii_case("id")
                                        && vt.eq_ignore_ascii_case(&pkg.manifest.id))
                            } else {
                                false
                            }
                        });
                        if matches_app {
                            let _ = fs::remove(&fpath);
                        }
                    }
                }
            }
        }
    }

    let _ = fs::sync();
    let count = scan_installed_apps();
    crate::ui::shell_svc::notify_panel_state_changed();
    let _ = crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::RELOAD_DESKTOP);
    serial_println!(
        "[ARTAPP] Uninstalled '{}' (id='{}', path='{}'; registry now has {} apps).",
        pkg.manifest.name,
        pkg.manifest.id,
        pkg.path,
        count
    );
    Ok(pkg.localized_name())
}

// ============================================================================
// Unified SDK Context-Menu Extension Registry (Manifest + Dynamic .cfg)
// ============================================================================

#[derive(Debug, Clone)]
pub struct ResolvedContextMenuEntry {
    pub app_id: String,
    pub app_path: String,
    pub group_label: String,
    pub group_icon: String,
    pub item_id: String,
    pub target: String,
    pub item_icon: String,
    pub label: String,
    pub args_template: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedContextMenuGroup {
    pub app_id: String,
    pub group_label: String,
    pub group_icon: String,
    pub items: Vec<ResolvedContextMenuEntry>,
}

fn is_archive_path(path: &str) -> bool {
    let low = path.to_ascii_lowercase();
    low.ends_with(".zip")
        || low.ends_with(".tar")
        || low.ends_with(".tar.gz")
        || low.ends_with(".tgz")
        || low.ends_with(".gz")
        || low.ends_with(".iso")
        || low.ends_with(".rar")
        || low.ends_with(".cpio")
}

/// Evaluates whether a context-menu target spec (`any`, `file`, `dir`, `archive`,
/// `ext:.foo,.bar`, with optional `:single` suffix) matches the current selection.
pub fn ctx_target_matches(target: &str, selected: &[(String, bool)]) -> bool {
    if selected.is_empty() {
        return false;
    }
    let clean = target.trim().to_ascii_lowercase();
    let (base, single_only) = if let Some(b) = clean.strip_suffix(":single") {
        (b, true)
    } else {
        (clean.as_str(), false)
    };
    if single_only && selected.len() != 1 {
        return false;
    }
    if base.is_empty() || base == "any" {
        return true;
    }
    if base == "file" {
        return selected.iter().all(|(_, is_dir)| !*is_dir);
    }
    if base == "dir" {
        return selected.iter().all(|(_, is_dir)| *is_dir);
    }
    if base == "archive" {
        return selected
            .iter()
            .all(|(p, is_dir)| !*is_dir && is_archive_path(p));
    }
    if let Some(exts) = base.strip_prefix("ext:") {
        let allowed: Vec<&str> = exts
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if allowed.is_empty() {
            return false;
        }
        return selected.iter().all(|(p, is_dir)| {
            if *is_dir {
                return false;
            }
            let low = p.to_ascii_lowercase();
            allowed.iter().any(|e| low.ends_with(e))
        });
    }
    false
}

fn quote_cli_arg(s: &str) -> String {
    if s.is_empty() || s.chars().any(|c| c.is_whitespace() || c == '"') {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('"');
        for ch in s.chars() {
            if ch == '"' || ch == '\\' {
                out.push('\\');
            }
            out.push(ch);
        }
        out.push('"');
        out
    } else {
        String::from(s)
    }
}

/// Expands `{path}`, `{paths}`, and `{dir}` placeholders in a context-menu args template.
pub fn format_ctx_args(template: &str, paths: &[String]) -> String {
    let first = paths.first().map(|s| s.as_str()).unwrap_or("");
    let parent = match first.trim_end_matches('/').rfind('/') {
        Some(0) | None => "/",
        Some(i) => &first[..i],
    };
    let q_first = quote_cli_arg(first);
    let q_dir = quote_cli_arg(parent);
    let mut q_all = String::new();
    for (i, p) in paths.iter().enumerate() {
        if i > 0 {
            q_all.push(' ');
        }
        q_all.push_str(&quote_cli_arg(p));
    }
    template
        .replace("{paths}", &q_all)
        .replace("{path}", &q_first)
        .replace("{dir}", &q_dir)
}

/// Lists all localized context-menu extension entries declared in installed `.artapp`
/// manifests plus any dynamic registrations under `/Data/System/context_menus/*.cfg`.
pub fn list_context_menu_entries() -> Vec<ResolvedContextMenuEntry> {
    let mut out = Vec::new();
    for pkg in installed_apps() {
        if pkg.manifest.ctx_menus.is_empty() {
            continue;
        }
        let group_label = if !pkg.manifest.ctx_menu_group_key.is_empty() {
            pkg.lookup_locale(&pkg.manifest.ctx_menu_group_key)
                .unwrap_or_else(|| {
                    if pkg.manifest.ctx_menu_group.is_empty() {
                        pkg.localized_name()
                    } else {
                        pkg.manifest.ctx_menu_group.clone()
                    }
                })
        } else {
            pkg.manifest.ctx_menu_group.clone()
        };
        let group_icon = if pkg.manifest.ctx_menu_icon.is_empty() {
            String::from("package")
        } else {
            pkg.manifest.ctx_menu_icon.clone()
        };
        for decl in &pkg.manifest.ctx_menus {
            let label = if !decl.label_key.is_empty() {
                pkg.lookup_locale(&decl.label_key)
                    .unwrap_or_else(|| decl.label.clone())
            } else {
                decl.label.clone()
            };
            out.push(ResolvedContextMenuEntry {
                app_id: pkg.manifest.id.clone(),
                app_path: pkg.path.clone(),
                group_label: group_label.clone(),
                group_icon: group_icon.clone(),
                item_id: decl.id.clone(),
                target: decl.target.clone(),
                item_icon: decl.icon.clone(),
                label,
                args_template: decl.args_template.clone(),
            });
        }
    }

    // Dynamic SDK registrations under `/Data/System/context_menus/*.cfg`
    if let Ok(entries) = fs::list_dir("/Data/System/context_menus") {
        for ent in entries {
            if ent.kind != VfsNodeKind::File || !ent.name.to_ascii_lowercase().ends_with(".cfg") {
                continue;
            }
            let cfg_path = format!("/Data/System/context_menus/{}", ent.name);
            let Ok(bytes) = fs::read_file(&cfg_path) else {
                continue;
            };
            let Ok(txt) = core::str::from_utf8(&bytes) else {
                continue;
            };
            let mut app_id = String::new();
            let mut app_path = String::new();
            let mut group = String::new();
            let mut group_icon = String::from("package");
            for line in txt.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = t.split_once('=') {
                    let val = v.trim();
                    match k.trim() {
                        "app_id" => app_id = String::from(val),
                        "app_path" => app_path = String::from(val),
                        "group" => group = String::from(val),
                        "group_icon" => group_icon = String::from(val),
                        "item" => {
                            let parts: Vec<&str> = val.splitn(5, '|').collect();
                            if parts.len() == 5 && !app_path.is_empty() {
                                out.push(ResolvedContextMenuEntry {
                                    app_id: if app_id.is_empty() {
                                        ent.name.clone()
                                    } else {
                                        app_id.clone()
                                    },
                                    app_path: app_path.clone(),
                                    group_label: group.clone(),
                                    group_icon: group_icon.clone(),
                                    item_id: String::from(parts[0].trim()),
                                    target: String::from(parts[1].trim()),
                                    item_icon: String::from(parts[2].trim()),
                                    label: String::from(parts[3].trim()),
                                    args_template: String::from(parts[4].trim()),
                                });
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    out
}

/// Filters and groups matching registered context-menu extensions for `selected` `(path, is_dir)`.
pub fn matching_context_menu_groups(selected: &[(String, bool)]) -> Vec<ResolvedContextMenuGroup> {
    let mut groups: Vec<ResolvedContextMenuGroup> = Vec::new();
    for entry in list_context_menu_entries() {
        if !ctx_target_matches(&entry.target, selected) {
            continue;
        }
        if let Some(g) = groups
            .iter_mut()
            .find(|g| g.app_id == entry.app_id && g.group_label == entry.group_label)
        {
            g.items.push(entry);
        } else {
            groups.push(ResolvedContextMenuGroup {
                app_id: entry.app_id.clone(),
                group_label: entry.group_label.clone(),
                group_icon: entry.group_icon.clone(),
                items: alloc::vec![entry],
            });
        }
    }
    groups
}
