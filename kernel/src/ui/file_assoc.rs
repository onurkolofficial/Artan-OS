//! # Per-User File Extension Association Registry (`kernel/src/ui/file_assoc.rs`)
//!
//! Manages persistent per-user default handlers (`/Artan/Users/<user>/Data/file_associations.cfg`)
//! for opening files with either a native `.artapp` application or a custom terminal command,
//! plus built-in defaults for recognized extensions.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::fs;
use crate::serial_println;

/// Action used to open a file path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileAssocHandler {
    /// Launch a Ring 3 `.artapp` package path (e.g. `"/System/Apps/notepad.artapp"`).
    App(String),
    /// Execute a custom terminal command template in Ring 3 Terminal (`--exec`).
    /// Supports `{file}` placeholder; appends the file path when `{file}` is omitted.
    Command(String),
}

/// Extracts the normalized lowercase extension **including leading dot** (e.g. `".txt"`, `".xyz"`).
///
/// Returns `None` when the filename has no extension (e.g. `"dosya"`, `"README"`),
/// is a dotfile without another extension (e.g. `".bashrc"`), or ends with a trailing dot (`"foo."`).
pub fn extract_extension(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_end_matches('/');
    let name = trimmed.rsplit('/').next().unwrap_or(trimmed);
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 >= name.len() {
        return None;
    }
    Some(name[dot..].to_ascii_lowercase())
}

/// Returns the active user's persistent association config path.
pub fn config_path() -> String {
    format!(
        "{}/Data/file_associations.cfg",
        crate::security::active_user().home_dir
    )
}

/// Loads all saved `(extension, handler)` entries for the active user.
pub fn load_all() -> Vec<(String, FileAssocHandler)> {
    let path = config_path();
    let Ok(bytes) = fs::read_file(&path) else {
        return Vec::new();
    };
    let Ok(text) = core::str::from_utf8(&bytes) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let Some((k, v)) = t.split_once('=') else {
            continue;
        };
        let mut ext = k.trim().to_ascii_lowercase();
        if ext.is_empty() {
            continue;
        }
        if !ext.starts_with('.') {
            ext.insert(0, '.');
        }
        let val = v.trim();
        let handler = if let Some(app) = val.strip_prefix("app:") {
            let a = app.trim();
            if a.is_empty() {
                continue;
            }
            FileAssocHandler::App(String::from(a))
        } else if let Some(cmd) = val.strip_prefix("cmd:") {
            let c = cmd.trim();
            if c.is_empty() {
                continue;
            }
            FileAssocHandler::Command(String::from(c))
        } else {
            continue;
        };
        if let Some(pos) = out.iter().position(|(e, _): &(String, _)| *e == ext) {
            out[pos].1 = handler;
        } else {
            out.push((ext, handler));
        }
    }
    out
}

/// Looks up a user-saved association for `path`'s extension.
pub fn lookup_user_assoc(path: &str) -> Option<FileAssocHandler> {
    let ext = extract_extension(path)?;
    load_all()
        .into_iter()
        .find(|(e, _)| *e == ext)
        .map(|(_, h)| h)
}

/// Persists a user-selected default handler for `ext` (e.g. `".xyz"` or `"xyz"`).
pub fn set_user_assoc(ext: &str, handler: &FileAssocHandler) -> bool {
    let mut norm = ext.trim().to_ascii_lowercase();
    if norm.is_empty() {
        return false;
    }
    if !norm.starts_with('.') {
        norm.insert(0, '.');
    }
    if norm.len() < 2 {
        return false;
    }

    let mut entries = load_all();
    if let Some(pos) = entries.iter().position(|(e, _)| *e == norm) {
        entries[pos].1 = handler.clone();
    } else {
        entries.push((norm.clone(), handler.clone()));
    }

    let data_dir = format!("{}/Data", crate::security::active_user().home_dir);
    let _ = fs::create_dir(&data_dir);

    let mut body = String::from("# Artan OS Per-User File Extension Associations\n");
    for (e, h) in &entries {
        match h {
            FileAssocHandler::App(p) => {
                body.push_str(&format!("{}=app:{}\n", e, p));
            }
            FileAssocHandler::Command(c) => {
                body.push_str(&format!("{}=cmd:{}\n", e, c));
            }
        }
    }

    let cfg = config_path();
    match fs::write_file(&cfg, body.as_bytes()) {
        Ok(()) => {
            let _ = fs::sync();
            serial_println!("[ASSOC] Saved default handler for '{}' -> {:?}", norm, handler);
            true
        }
        Err(err) => {
            serial_println!("[ASSOC] Failed to save '{}': {}", cfg, err);
            false
        }
    }
}

/// Returns the built-in default handler for recognized extensions, or `None` when
/// the file has no extension or an unrecognized extension.
pub fn builtin_default_handler(path: &str) -> Option<FileAssocHandler> {
    let ext = extract_extension(path)?;
    let apps = &crate::constants::PATH.APP;
    if ext == ".artsc" {
        Some(FileAssocHandler::App(String::from(apps.TERMINAL)))
    } else if crate::audio::is_audio_extension(path) {
        Some(FileAssocHandler::App(String::from(apps.MEDIA)))
    } else if crate::video::is_video_extension(path) {
        Some(FileAssocHandler::App(String::from(apps.VIDEO)))
    } else if crate::image::is_supported_extension(path) {
        Some(FileAssocHandler::App(String::from(apps.PHOTOS)))
    } else if matches!(
        ext.as_str(),
        ".zip" | ".tar" | ".tgz" | ".gz" | ".iso" | ".rar" | ".cpio"
    ) {
        Some(FileAssocHandler::App(String::from(apps.ARCHIVE)))
    } else if matches!(
        ext.as_str(),
        ".txt"
            | ".cfg"
            | ".md"
            | ".log"
            | ".rs"
            | ".toml"
            | ".json"
            | ".ini"
            | ".csv"
            | ".artloc"
            | ".manifest"
            | ".afnt"
            | ".py"
            | ".js"
            | ".c"
            | ".h"
            | ".sh"
            | ".xml"
            | ".html"
            | ".css"
            | ".yaml"
            | ".yml"
    ) {
        Some(FileAssocHandler::App(String::from(apps.NOTEPAD)))
    } else {
        None
    }
}

/// Resolves the effective handler for `path`:
/// 1. Saved per-user association (always overrides built-in defaults)
/// 2. Built-in recognized extension default
/// 3. `None` -> caller opens the native **"Open With"** dialog.
pub fn resolve_file_handler(path: &str) -> Option<FileAssocHandler> {
    lookup_user_assoc(path).or_else(|| builtin_default_handler(path))
}

/// Substitutes `{file}` inside `template` (or appends `file_path` when `{file}` is absent).
pub fn format_command_for_file(template: &str, file_path: &str) -> String {
    let tpl = template.trim();
    let quoted = if file_path.contains(' ') || file_path.contains('\t') {
        format!("\"{}\"", file_path)
    } else {
        String::from(file_path)
    };
    if tpl.contains("{file}") {
        tpl.replace("{file}", &quoted)
    } else if tpl.is_empty() {
        quoted
    } else {
        format!("{} {}", tpl, quoted)
    }
}

/// Launches `file_path` using the given [`FileAssocHandler`].
pub fn launch_with_handler(handler: &FileAssocHandler, file_path: &str) -> Result<u64, &'static str> {
    match handler {
        FileAssocHandler::App(app_path) => {
            let low_app = app_path.to_ascii_lowercase();
            let low_file = file_path.to_ascii_lowercase();
            let arg = if low_app.ends_with("/terminal.artapp") && low_file.ends_with(".artsc") {
                format!("--run {}", file_path)
            } else {
                String::from(file_path)
            };
            let (pid, _) = crate::task::artapp::spawn_artapp_from_vfs(app_path, &arg)?;
            Ok(pid)
        }
        FileAssocHandler::Command(cmd_tpl) => {
            let cmd_line = format_command_for_file(cmd_tpl, file_path);
            let arg = format!("--exec {}", cmd_line);
            let (pid, _) = crate::task::artapp::spawn_artapp_from_vfs(
                crate::constants::PATH.APP.TERMINAL,
                &arg,
            )?;
            Ok(pid)
        }
    }
}
