use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{is_video_extension, list_dir_entries, stat_path, sys_config};

use crate::models::video_model::VideoFileStats;

pub fn active_user_home() -> String {
    let cfg = sys_config();
    for line in cfg.lines() {
        if let Some(u) = line.strip_prefix("user=") {
            let name = u.trim();
            if !name.is_empty() {
                return format!("/Artan/Users/{}", name);
            }
        }
    }
    String::from("/Artan/Users/artan")
}

pub fn default_videos_dir() -> String {
    format!("{}/Videos", active_user_home())
}

pub fn list_videos(dir: &str) -> Vec<String> {
    let mut out = Vec::new();
    for e in list_dir_entries(dir) {
        if !e.is_dir && is_video_extension(&e.name) {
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

pub fn probe_file_stats(path: &str) -> Option<VideoFileStats> {
    let st = stat_path(path)?;
    Some(VideoFileStats {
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
