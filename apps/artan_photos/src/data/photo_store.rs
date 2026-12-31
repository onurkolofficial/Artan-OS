use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{is_image_extension, list_dir_entries, stat_path, sys_config};

use crate::models::photo_model::PhotoFileStats;

pub fn default_pictures_dir() -> String {
    let cfg = sys_config();
    for line in cfg.lines() {
        if let Some(u) = line.strip_prefix("user=") {
            let name = u.trim();
            if !name.is_empty() {
                return format!("/Artan/Users/{}/Pictures", name);
            }
        }
    }
    String::from("/Artan/Users/artan/Pictures")
}

pub fn resolve_startup_dir(idx: usize) -> String {
    match idx {
        1 => String::from("/System/ui/Wallpapers"),
        2 => String::from("/System/ui/Images"),
        3 => format!("{}/Screenshots", default_pictures_dir()),
        _ => default_pictures_dir(),
    }
}

pub fn list_images(dir: &str) -> Vec<String> {
    let mut out = Vec::new();
    for e in list_dir_entries(dir) {
        if !e.is_dir && is_image_extension(&e.name) {
            let p = if dir == "/" {
                format!("/{}", e.name)
            } else {
                format!("{}/{}", dir.trim_end_matches('/'), e.name)
            };
            out.push(p);
        }
    }
    out.sort();
    out
}

pub fn probe_file_stats(path: &str) -> Option<PhotoFileStats> {
    let st = stat_path(path)?;
    Some(PhotoFileStats {
        size: st.size,
        mtime: st.mtime,
    })
}

pub fn format_bytes(size: u64) -> String {
    if size < 1024 {
        format!("{} B", size)
    } else if size < 1024 * 1024 {
        let kb10 = (size * 10) / 1024;
        format!("{}.{} KB", kb10 / 10, kb10 % 10)
    } else {
        let mb10 = (size * 10) / (1024 * 1024);
        format!("{}.{} MB", mb10 / 10, mb10 % 10)
    }
}
