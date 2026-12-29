//! # File Manager VFS, Path & Geometry Helpers (`src/data/fs_service.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::sys_config;
use libartan_ui::Rect;

pub fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

pub fn normalized_rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect::new(x0.min(x1), y0.min(y1), (x0 - x1).abs(), (y0 - y1).abs())
}

pub fn is_same_or_descendant(src: &str, target_dir: &str) -> bool {
    let s = src.trim_end_matches('/');
    let t = target_dir.trim_end_matches('/');
    if s.is_empty() || t.is_empty() {
        return false;
    }
    if t.eq_ignore_ascii_case(s) {
        return true;
    }
    if t.len() > s.len() && t.as_bytes().get(s.len()) == Some(&b'/') {
        return t[..s.len()].eq_ignore_ascii_case(s);
    }
    false
}

pub fn parent_dir_of(path: &str) -> &str {
    let clean = path.trim_end_matches('/');
    match clean.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &clean[..i],
    }
}

pub fn is_hidden_system_volume(name: &str) -> bool {
    name.eq_ignore_ascii_case("ARTAN_EFI")
        || name.eq_ignore_ascii_case("EFI")
        || name.eq_ignore_ascii_case("ESP")
        || name.eq_ignore_ascii_case("EFI_SYSTEM")
}

pub fn normalize_vfs_path(path: &str) -> String {
    let cleaned = path.trim().replace('\\', "/");
    let mut parts: Vec<&str> = Vec::new();
    for seg in cleaned.split('/') {
        let s = seg.trim();
        if s.is_empty() || s == "." {
            continue;
        }
        if s == ".." {
            parts.pop();
        } else {
            parts.push(s);
        }
    }
    if parts.is_empty() {
        String::from("/")
    } else {
        format!("/{}", parts.join("/"))
    }
}

pub fn active_user_home_and_admin() -> (String, bool) {
    let mut home = String::from("/Artan/Users/artan");
    let mut admin_active = false;
    let raw = sys_config();
    for line in raw.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key == "user" && !val.is_empty() {
                home = format!("/Artan/Users/{}", val);
            } else if key == "admin_active" {
                admin_active = val.eq_ignore_ascii_case("true");
            }
        }
    }
    (home, admin_active)
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        let kb10 = (bytes * 10) / 1024;
        if kb10 % 10 == 0 {
            format!("{} KB", kb10 / 10)
        } else {
            format!("{}.{} KB", kb10 / 10, kb10 % 10)
        }
    } else {
        let mb10 = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MB", mb10 / 10, mb10 % 10)
    }
}

pub fn parse_size_fallback(label: &str) -> u64 {
    let s = label.trim();
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    let n = digits.parse::<u64>().unwrap_or(0);
    if s.ends_with("MB") || s.ends_with("MiB") {
        n.saturating_mul(1024 * 1024)
    } else if s.ends_with("KB") || s.ends_with("KiB") {
        n.saturating_mul(1024)
    } else {
        n
    }
}

