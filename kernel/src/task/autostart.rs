//! # Artan OS Autostart Application Manager (`kernel/src/task/autostart.rs`)
//!
//! Manages persistent startup application entries stored under
//! `/Data/System/autostart.cfg`. By default all startup entries ship
//! **disabled** so the desktop boots cleanly without automatically opening
//! windows, while preserving full autostart infrastructure so users and future
//! applications can enable, disable, add, or remove startup apps cleanly.
//!
//! ## Config File Format (`/Data/System/autostart.cfg`)
//! ```text
//! # enabled|disabled ; <package_path> ; <optional_args> ; <display_label>
//! disabled;/System/Apps/terminal.artapp;;Artan Terminal
//! disabled;/System/Apps/monitor.artapp;;System Monitor
//! disabled;/System/Apps/filemanager.artapp;;File Manager
//! ```

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::fs;
use crate::serial_println;

/// Persistent autostart registry path on the Artan OS FAT16 system disk.
pub const AUTOSTART_CFG_PATH: &str = crate::constants::PATH.CFG.AUTOSTART;

/// Single registered startup application entry.
#[derive(Debug, Clone)]
pub struct AutostartEntry {
    pub enabled: bool,
    pub path: String,
    pub args: String,
    pub label: String,
}

fn default_entries() -> Vec<AutostartEntry> {
    let app = &crate::constants::PATH.APP;
    vec![
        AutostartEntry {
            enabled: false,
            path: String::from(app.TERMINAL),
            args: String::new(),
            label: String::from("Artan Terminal"),
        },
        AutostartEntry {
            enabled: false,
            path: String::from(app.MONITOR),
            args: String::new(),
            label: String::from("System Monitor"),
        },
        AutostartEntry {
            enabled: false,
            path: String::from(app.FILE_MANAGER),
            args: String::new(),
            label: String::from("File Manager"),
        },
    ]
}

fn matches_target(entry: &AutostartEntry, query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return false;
    }
    if entry.path.eq_ignore_ascii_case(q) || entry.label.eq_ignore_ascii_case(q) {
        return true;
    }
    let fname = entry.path.rsplit('/').next().unwrap_or(&entry.path);
    let stem = fname
        .strip_suffix(".artapp")
        .or_else(|| fname.strip_suffix(".ARTAPP"))
        .unwrap_or(fname);
    fname.eq_ignore_ascii_case(q) || stem.eq_ignore_ascii_case(q)
}

/// Loads all startup entries from `/Data/System/autostart.cfg` (or default disabled presets if absent).
pub fn load_entries() -> Vec<AutostartEntry> {
    let Ok(bytes) = fs::read_file(AUTOSTART_CFG_PATH) else {
        return default_entries();
    };
    let Ok(text) = core::str::from_utf8(&bytes) else {
        return default_entries();
    };

    let mut list = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.splitn(4, ';');
        let Some(state_s) = parts.next() else {
            continue;
        };
        let Some(path_s) = parts.next() else {
            continue;
        };
        let args_s = parts.next().unwrap_or("");
        let label_s = parts.next().unwrap_or("");

        let path = path_s.trim();
        if path.is_empty() {
            continue;
        }
        let enabled = state_s
            .trim()
            .eq_ignore_ascii_case(crate::constants::SYSTEM.AUTOSTART.ENABLED)
            || crate::constants::parse_bool_flag(state_s).unwrap_or(false);

        let label = if label_s.trim().is_empty() {
            let fname = path.rsplit('/').next().unwrap_or(path);
            String::from(fname.strip_suffix(".artapp").unwrap_or(fname))
        } else {
            String::from(label_s.trim())
        };

        list.push(AutostartEntry {
            enabled,
            path: String::from(path),
            args: String::from(args_s.trim()),
            label,
        });
    }
    list
}

/// Persists `entries` to `/Data/System/autostart.cfg` and flushes to disk.
pub fn save_entries(entries: &[AutostartEntry]) -> bool {
    let mut out = String::from(
        "# Artan OS Autostart Applications Configuration\n\
         # Format: enabled|disabled ; <package_path> ; <optional_args> ; <label>\n",
    );
    let st_c = &crate::constants::SYSTEM.AUTOSTART;
    for e in entries {
        let st = if e.enabled { st_c.ENABLED } else { st_c.DISABLED };
        out.push_str(&format!("{};{};{};{}\n", st, e.path, e.args, e.label));
    }
    let _ = fs::create_dir("/Data");
    let _ = fs::create_dir("/Data/System");
    if fs::write_file(AUTOSTART_CFG_PATH, out.as_bytes()).is_ok() {
        let _ = fs::sync();
        true
    } else {
        false
    }
}

/// Launches all currently enabled `.artapp` entries from `/Data/System/autostart.cfg`.
/// Returns the number of successfully spawned applications.
pub fn launch_enabled_entries() -> usize {
    let entries = load_entries();
    let mut launched = 0usize;
    for entry in &entries {
        if !entry.enabled {
            continue;
        }
        match crate::task::artapp::spawn_artapp_from_vfs(&entry.path, &entry.args) {
            Ok((pid, _)) => {
                launched += 1;
                serial_println!(
                    "[AUTOSTART] Launched '{}' ({}) -> PID={}.",
                    entry.label,
                    entry.path,
                    pid
                );
            }
            Err(err) => {
                serial_println!(
                    "[AUTOSTART] Warning: failed to launch '{}' ({}): {}",
                    entry.label,
                    entry.path,
                    err
                );
            }
        }
    }
    serial_println!(
        "[AUTOSTART] Session startup complete: {} launched / {} registered in {}.",
        launched,
        entries.len(),
        AUTOSTART_CFG_PATH
    );
    launched
}

/// Enables or disables an existing autostart entry matching `target` (path, short name, or label).
pub fn set_enabled(target: &str, enabled: bool) -> Result<AutostartEntry, &'static str> {
    let mut entries = load_entries();
    let Some(entry) = entries.iter_mut().find(|e| matches_target(e, target)) else {
        return Err("Autostart entry not found");
    };
    entry.enabled = enabled;
    let updated = entry.clone();
    if !save_entries(&entries) {
        return Err("Failed to persist autostart.cfg");
    }
    Ok(updated)
}

/// Adds or updates a `.artapp` startup entry in `/Data/System/autostart.cfg`.
pub fn add_entry(
    path: &str,
    args: &str,
    label: Option<&str>,
    enabled: bool,
) -> Result<AutostartEntry, &'static str> {
    let clean_path = path.trim();
    if clean_path.is_empty() || !clean_path.starts_with('/') {
        return Err("Autostart path must be an absolute VFS path (e.g. /System/Apps/calculator.artapp)");
    }
    let resolved_label = match label {
        Some(l) if !l.trim().is_empty() => String::from(l.trim()),
        _ => {
            if let Some(pkg) = crate::task::artapp::installed_apps()
                .into_iter()
                .find(|p| p.path.eq_ignore_ascii_case(clean_path))
            {
                pkg.manifest.name
            } else {
                let fname = clean_path.rsplit('/').next().unwrap_or(clean_path);
                String::from(fname.strip_suffix(".artapp").unwrap_or(fname))
            }
        }
    };

    let mut entries = load_entries();
    if let Some(existing) = entries
        .iter_mut()
        .find(|e| e.path.eq_ignore_ascii_case(clean_path))
    {
        existing.enabled = enabled;
        existing.args = String::from(args.trim());
        existing.label = resolved_label;
        let out = existing.clone();
        if !save_entries(&entries) {
            return Err("Failed to persist autostart.cfg");
        }
        return Ok(out);
    }

    let entry = AutostartEntry {
        enabled,
        path: String::from(clean_path),
        args: String::from(args.trim()),
        label: resolved_label,
    };
    entries.push(entry.clone());
    if !save_entries(&entries) {
        return Err("Failed to persist autostart.cfg");
    }
    Ok(entry)
}

/// Removes an autostart entry matching `target`.
pub fn remove_entry(target: &str) -> Result<String, &'static str> {
    let mut entries = load_entries();
    let Some(pos) = entries.iter().position(|e| matches_target(e, target)) else {
        return Err("Autostart entry not found");
    };
    let removed = entries.remove(pos);
    if !save_entries(&entries) {
        return Err("Failed to persist autostart.cfg");
    }
    Ok(removed.label)
}
