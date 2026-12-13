//! # Persistent Application Settings Store (`sdk/libartan/src/settings.rs`)
//!
//! Lightweight `key=value` persistent settings store modeled on Artan OS's
//! modular app standard. Persists under `/Data/Artan/apps/<app_id>.cfg`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::{create_dir, read_file_vec, sync, write_file};

/// Persistent key-value settings container for a standalone Artan OS application.
pub struct AppSettings {
    path: String,
    entries: Vec<(String, String)>,
}

impl AppSettings {
    /// Loads `/Data/Artan/apps/<app_id>.cfg` from VFS if present, or starts empty.
    pub fn load(app_id: &str) -> Self {
        let path = format!("/Data/Artan/apps/{}.cfg", app_id);
        let mut entries = Vec::new();

        if let Some(bytes) = read_file_vec(&path) {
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

        Self { path, entries }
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

    /// Persists all settings to `/Data/Artan/apps/<app_id>.cfg` and flushes storage.
    pub fn save(&self) -> bool {
        let _ = create_dir("/Data");
        let _ = create_dir("/Data/Artan");
        let _ = create_dir("/Data/Artan/apps");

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
