//! # Persistent Application Data & Settings Store (`sdk/libartan/src/settings.rs`)
//!
//! Lightweight `key=value` persistent settings store following Artan OS's unified
//! application data layout:
//! - Application data directory: `/Data/Apps/{app.id}/`
//! - Application settings file : `/Data/Apps/{app.id}/settings.cfg`

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{create_dir, read_file_vec, sync, write_file};

/// Root directory storing all system and user application data folders (`/Data/Apps/{app.id}/*`).
pub const APPS_DATA_ROOT: &str = "/Data/Apps";

/// Returns the canonical persistent data directory for `app_id` (`/Data/Apps/{app_id}`).
pub fn app_data_dir(app_id: &str) -> String {
    format!("{}/{}", APPS_DATA_ROOT, app_id)
}

/// Ensures `/Data/Apps/{app_id}` exists on the VFS and returns its canonical path.
pub fn ensure_app_data_dir(app_id: &str) -> String {
    let dir = app_data_dir(app_id);
    let _ = create_dir("/Data");
    let _ = create_dir(APPS_DATA_ROOT);
    let _ = create_dir(&dir);
    dir
}

/// Persistent key-value settings container for a standalone Artan OS application.
pub struct AppSettings {
    dir: String,
    path: String,
    entries: Vec<(String, String)>,
}

impl AppSettings {
    /// Loads `/Data/Apps/{app_id}/settings.cfg` from VFS if present (with legacy fallback), or starts empty.
    pub fn load(app_id: &str) -> Self {
        let dir = app_data_dir(app_id);
        let path = format!("{}/settings.cfg", dir);
        let mut entries = Vec::new();

        let bytes_opt = read_file_vec(&path)
            .or_else(|| read_file_vec(&format!("/Data/Artan/apps/{}.cfg", app_id)));
        if let Some(bytes) = bytes_opt {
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

        Self { dir, path, entries }
    }

    /// Returns the application's persistent data directory (`/Data/Apps/{app_id}`).
    pub fn data_dir(&self) -> &str {
        &self.dir
    }

    /// Reads the value associated with `key`, if present.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Reads an integer setting or returns `default`.
    pub fn get_i32(&self, key: &str, default: i32) -> i32 {
        self.get(key)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(default)
    }

    /// Reads a boolean setting (`true`/`1`/`yes`) or returns `default`.
    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        match self.get(key) {
            Some("true") | Some("1") | Some("yes") => true,
            Some("false") | Some("0") | Some("no") => false,
            _ => default,
        }
    }

    /// Sets or updates `key` to `value` in memory.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let v = value.into();
        if let Some(entry) = self.entries.iter_mut().find(|(k, _)| k == key) {
            entry.1 = v;
        } else {
            self.entries.push((String::from(key), v));
        }
    }

    /// Persists all settings to `/Data/Apps/{app_id}/settings.cfg` and flushes storage.
    pub fn save(&self) -> bool {
        let _ = create_dir("/Data");
        let _ = create_dir(APPS_DATA_ROOT);
        let _ = create_dir(&self.dir);

        let mut buf = String::from("# Artan OS Application Settings\n");
        for (k, v) in &self.entries {
            buf.push_str(k);
            buf.push('=');
            buf.push_str(v);
            buf.push('\n');
        }
        if write_file(&self.path, buf.as_bytes()).is_some() {
            let _ = sync();
            true
        } else {
            false
        }
    }
}
