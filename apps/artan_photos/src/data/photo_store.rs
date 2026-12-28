use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{is_image_extension, list_dir_entries, sys_config};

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
