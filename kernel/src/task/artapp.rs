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

use crate::fs::{self, VfsNodeKind};
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::task::elf_loader;
use crate::ui::icons::{self, AppIcon, IconId};
use crate::ui::image::ImageBuffer;
use crate::ui::ipc;

/// Parsed UTF-8 `key=value` manifest embedded inside a `.artapp` package's `Manifest` section.
#[derive(Debug, Clone)]
pub struct ArtAppManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub category: String,
    pub author: String,
    pub description: String,
    pub entry: String,
    pub min_os_version: String,
    pub permissions: String,
}

impl ArtAppManifest {
    pub fn parse(raw: &str, fallback_name: &str) -> Self {
        let mut m = Self {
            id: String::new(),
            name: String::from(fallback_name),
            version: String::from("1.0.0"),
            category: String::from("Apps"),
            author: String::from("Artan Developer"),
            description: String::from("Standalone Ring 3 Artan OS application"),
            entry: String::from(fallback_name),
            min_os_version: String::from("1.0"),
            permissions: String::new(),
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
                    "version" => m.version = String::from(val),
                    "category" => m.category = String::from(val),
                    "author" => m.author = String::from(val),
                    "description" => m.description = String::from(val),
                    "entry" => m.entry = String::from(val),
                    "min_os_version" => m.min_os_version = String::from(val),
                    "permissions" => m.permissions = String::from(val),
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
    pub file_size: usize,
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
}

/// Full inspection result returned by [`inspect_artapp`] (`artapp info <path>`).
pub struct ArtAppInspection {
    pub header: ArtAppHeader,
    pub manifest: ArtAppManifest,
    pub sections: Vec<ArtAppSection>,
    pub icon_info: Option<(u32, u32)>,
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

    Ok(ArtAppInspection {
        header,
        manifest,
        sections,
        icon_info,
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
            if verify_package(&bytes).is_err() {
                serial_println!("[ARTAPP] Skipping invalid/corrupt package '{}'.", full_path);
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

            serial_println!(
                "[ARTAPP] Discovered '{}' (id='{}', v{}, {} B, icon={})",
                manifest.name,
                manifest.id,
                manifest.version,
                bytes.len(),
                icon_id.is_some()
            );

            discovered.push(InstalledArtApp {
                path: full_path,
                manifest,
                icon_id,
                file_size: bytes.len(),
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

    // Register embedded PNG icon by app_id BEFORE spawning so the very first SYS_WIN_CREATE binds it race-free!
    if let Some(png_bytes) = find_section(&bytes, section_kind::ICON_PNG) {
        if let Ok(img) = ImageBuffer::decode_bounded(png_bytes, 64, 64) {
            ipc::register_app_id_icon(&manifest.id, img);
        }
    }

    let (pid, entry) = elf_loader::spawn_elf_from_bytes_with_exec(
        &manifest.name,
        vfs_path,
        elf_slice,
        cmdline_args,
    )?;

    serial_println!(
        "[ARTAPP] Launched '{}' v{} from '{}' -> PID={} entry=0x{:X}",
        manifest.name,
        manifest.version,
        vfs_path,
        pid,
        entry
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
