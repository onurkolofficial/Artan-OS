//! # Artan OS SDK Context-Menu Extension Registry (`sdk/libartan/src/ctx_menu.rs`)
//!
//! Allows any Artan OS application to declare or dynamically register right-click
//! context-menu actions and cascading side-opening submenus across File Manager
//! and Desktop.
//!
//! ## Declarative Registration (`app.manifest`)
//! ```ini
//! ctx_menu_group=Archive Manager
//! ctx_menu_group_key=archive.title
//! ctx_menu_icon=package
//! ctx_menu=pack_zip|any|package|archive.ctx_ext.pack_zip|Compress to ZIP (.zip)|--pack-zip {paths}
//! ctx_menu=extract_here|archive:single|package|archive.ctx_ext.extract_here|Extract Here|--extract-here {path}
//! ```
//!
//! ## Dynamic Runtime Registration
//! Apps can also register/unregister custom context-menu entries at runtime via
//! [`register_context_menu`] / [`unregister_context_menu`] under `/Data/System/context_menus/`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use artan_shared::{shell_op, ShellOpDesc};

use crate::{
    create_dir, is_archive_extension, remove, sync, syscall2, write_file, SYS_SHELL_OP,
};

#[derive(Debug, Clone)]
pub struct AppContextMenuItem {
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
pub struct AppContextMenuGroup {
    pub app_id: String,
    pub app_path: String,
    pub group_label: String,
    pub group_icon: String,
    pub items: Vec<AppContextMenuItem>,
}

/// Fetches all localized application context-menu extensions from the kernel registry.
pub fn list_context_menu_extensions() -> Vec<AppContextMenuItem> {
    let mut buf = vec![0u8; 16 * 1024];
    let mut desc = ShellOpDesc {
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: buf.len() as u64,
        ..ShellOpDesc::default()
    };
    let mut out = Vec::new();
    if syscall2(
        SYS_SHELL_OP,
        shell_op::LIST_CONTEXT_MENUS,
        (&mut desc as *mut ShellOpDesc) as u64,
    ) != 0
    {
        return out;
    }
    let n = (desc.out_len as usize).min(buf.len());
    let Ok(txt) = core::str::from_utf8(&buf[..n]) else {
        return out;
    };
    for line in txt.lines() {
        let parts: Vec<&str> = line.splitn(9, '|').collect();
        if parts.len() == 9 && !parts[1].is_empty() && !parts[7].is_empty() {
            out.push(AppContextMenuItem {
                app_id: String::from(parts[0]),
                app_path: String::from(parts[1]),
                group_label: String::from(parts[2]),
                group_icon: String::from(parts[3]),
                item_id: String::from(parts[4]),
                target: String::from(parts[5]),
                item_icon: String::from(parts[6]),
                label: String::from(parts[7]),
                args_template: String::from(parts[8]),
            });
        }
    }
    out
}

/// Evaluates whether `target` (`any`, `file`, `dir`, `archive`, `ext:.a,.b`, with optional
/// `:single` suffix) matches the selected `(vfs_path, is_dir)` entries.
pub fn target_matches(target: &str, selected: &[(String, bool)]) -> bool {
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
            .all(|(p, is_dir)| !*is_dir && is_archive_extension(p));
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

/// Queries matching registered context-menu items grouped by `(app_id, group_label)`.
pub fn query_context_menu_groups(selected: &[(String, bool)]) -> Vec<AppContextMenuGroup> {
    let mut groups: Vec<AppContextMenuGroup> = Vec::new();
    for item in list_context_menu_extensions() {
        if !target_matches(&item.target, selected) {
            continue;
        }
        if let Some(g) = groups
            .iter_mut()
            .find(|g| g.app_id == item.app_id && g.group_label == item.group_label)
        {
            g.items.push(item);
        } else {
            groups.push(AppContextMenuGroup {
                app_id: item.app_id.clone(),
                app_path: item.app_path.clone(),
                group_label: item.group_label.clone(),
                group_icon: item.group_icon.clone(),
                items: vec![item],
            });
        }
    }
    groups
}

/// Quotes a single CLI argument when it contains whitespace or double-quotes.
pub fn quote_cli_arg(s: &str) -> String {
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

/// Expands `{path}`, `{paths}`, and `{dir}` placeholders in a context-menu `args_template`.
pub fn format_context_args(template: &str, paths: &[String]) -> String {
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

/// Splits a shell-style CLI argument string while respecting double-quoted paths with spaces.
pub fn parse_cli_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    let mut has_token = false;

    for ch in raw.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            has_token = true;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            has_token = true;
            continue;
        }
        if ch.is_whitespace() && !in_quotes {
            if has_token {
                out.push(core::mem::take(&mut cur));
                has_token = false;
            }
            continue;
        }
        cur.push(ch);
        has_token = true;
    }
    if has_token {
        out.push(cur);
    }
    out
}

/// Dynamically registers context-menu entries for an application under
/// `/Data/System/context_menus/<app_id>.cfg`.
/// Each entry tuple is `(item_id, target, item_icon, label, args_template)`.
pub fn register_context_menu(
    app_id: &str,
    app_path: &str,
    group_label: &str,
    group_icon: &str,
    items: &[(&str, &str, &str, &str, &str)],
) -> bool {
    let clean_id = app_id.trim();
    if clean_id.is_empty() || app_path.trim().is_empty() || items.is_empty() {
        return false;
    }
    let _ = create_dir("/Data");
    let _ = create_dir("/Data/System");
    let _ = create_dir("/Data/System/context_menus");
    let mut cfg = format!(
        "app_id={}\napp_path={}\ngroup={}\ngroup_icon={}\n",
        clean_id,
        app_path.trim(),
        group_label.trim(),
        group_icon.trim()
    );
    for (id, target, icon, label, args) in items {
        cfg.push_str(&format!(
            "item={}|{}|{}|{}|{}\n",
            id.trim(),
            target.trim(),
            icon.trim(),
            label.trim(),
            args.trim()
        ));
    }
    let path = format!("/Data/System/context_menus/{}.cfg", clean_id);
    if write_file(&path, cfg.as_bytes()).is_some() {
        let _ = sync();
        true
    } else {
        false
    }
}

/// Removes a previously registered dynamic context-menu configuration file.
pub fn unregister_context_menu(app_id: &str) -> bool {
    let clean_id = app_id.trim();
    if clean_id.is_empty() {
        return false;
    }
    let path = format!("/Data/System/context_menus/{}.cfg", clean_id);
    let ok = remove(&path);
    if ok {
        let _ = sync();
    }
    ok
}
