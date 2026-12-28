//! # Storage Volume Telemetry & Incremental Async Category Scanner (`src/data/storage_scanner.rs`)

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::list_dir_entries;

use crate::app::SettingsWindow;

pub(crate) const STOR_CAT_COUNT: usize = 9;
pub(crate) const STOR_CAT_APPS: usize = 0;
pub(crate) const STOR_CAT_SYSTEM: usize = 1;
pub(crate) const STOR_CAT_IMAGES: usize = 2;
pub(crate) const STOR_CAT_VIDEOS: usize = 3;
pub(crate) const STOR_CAT_AUDIO: usize = 4;
pub(crate) const STOR_CAT_DOCS: usize = 5;
pub(crate) const STOR_CAT_ARCHIVES: usize = 6;
pub(crate) const STOR_CAT_TEMP: usize = 7;
pub(crate) const STOR_CAT_OTHER: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StorageVolumeInfo {
    pub mount_point: String,
    pub label: String,
    pub fs_kind: String,
    pub writable: bool,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub source: String,
}

pub(crate) struct StorageScanState {
    pub mount_point: String,
    pub queue: VecDeque<(String, u8)>,
    pub other_mount_prefixes: Vec<String>,
    pub scanning: bool,
    pub done: bool,
    pub dirs_scanned: u32,
    pub files_scanned: u32,
    pub cat_bytes: [u64; STOR_CAT_COUNT],
    pub cat_files: [u32; STOR_CAT_COUNT],
    pub total_scanned_bytes: u64,
    pub last_tick_ms: u64,
}

impl StorageScanState {
    pub fn new() -> Self {
        Self {
            mount_point: String::new(),
            queue: VecDeque::new(),
            other_mount_prefixes: Vec::new(),
            scanning: false,
            done: false,
            dirs_scanned: 0,
            files_scanned: 0,
            cat_bytes: [0; STOR_CAT_COUNT],
            cat_files: [0; STOR_CAT_COUNT],
            total_scanned_bytes: 0,
            last_tick_ms: 0,
        }
    }
}

pub(crate) fn format_bytes_human(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        let tenths = (bytes * 10) / (1024 * 1024 * 1024);
        format!("{}.{} GiB", tenths / 10, tenths % 10)
    } else if bytes >= 1024 * 1024 {
        let tenths = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MiB", tenths / 10, tenths % 10)
    } else if bytes >= 1024 {
        let tenths = (bytes * 10) / 1024;
        format!("{}.{} KiB", tenths / 10, tenths % 10)
    } else {
        format!("{} B", bytes)
    }
}

fn parse_entry_size_bytes(size_label: &str) -> u64 {
    let s = size_label.trim();
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    let Ok(n) = digits.parse::<u64>() else {
        return 0;
    };
    let rest = s[digits.len()..].trim().to_ascii_lowercase();
    if rest.starts_with("gb") || rest.starts_with("gib") {
        n.saturating_mul(1024 * 1024 * 1024)
    } else if rest.starts_with("mb") || rest.starts_with("mib") {
        n.saturating_mul(1024 * 1024)
    } else if rest.starts_with("kb") || rest.starts_with("kib") {
        n.saturating_mul(1024)
    } else {
        n
    }
}

fn classify_storage_file(full_path: &str, name: &str) -> usize {
    let path_low = full_path.to_ascii_lowercase();
    let name_low = name.to_ascii_lowercase();
    let ext = name_low.rsplit('.').next().unwrap_or("");

    if path_low.contains("/.trash")
        || path_low.starts_with("/data/temp")
        || path_low.starts_with("/data/logs")
        || path_low.starts_with("/system/logs")
        || matches!(ext, "tmp" | "log" | "trashinfo")
    {
        return STOR_CAT_TEMP;
    }
    if ext == "artapp"
        || path_low.starts_with("/system/apps/")
        || path_low.starts_with("/artan/apps/")
        || path_low.starts_with("/data/apps/")
    {
        return STOR_CAT_APPS;
    }
    if matches!(ext, "artdrv" | "elf" | "efi" | "ttf" | "artloc" | "ca" | "fw" | "cur")
        || path_low.starts_with("/boot/")
        || path_low.starts_with("/efi/")
        || path_low.starts_with("/system/drivers/")
        || path_low.starts_with("/system/fonts/")
        || path_low.starts_with("/system/languages/")
        || path_low.starts_with("/system/security/")
        || path_low.starts_with("/system/ui/")
    {
        return STOR_CAT_SYSTEM;
    }
    if matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tga" | "pnm" | "ppm" | "svg"
    ) {
        return STOR_CAT_IMAGES;
    }
    if matches!(
        ext,
        "avi" | "mp4" | "mkv" | "webm" | "mov" | "mjpeg" | "mjpg" | "y4m" | "artvid"
    ) {
        return STOR_CAT_VIDEOS;
    }
    if matches!(
        ext,
        "mp3" | "ogg" | "wav" | "flac" | "opus" | "aac" | "m4a" | "aiff" | "au" | "artau"
    ) {
        return STOR_CAT_AUDIO;
    }
    if matches!(
        ext,
        "txt"
            | "md"
            | "pdf"
            | "doc"
            | "docx"
            | "xls"
            | "xlsx"
            | "csv"
            | "cfg"
            | "json"
            | "toml"
            | "rs"
            | "py"
            | "c"
            | "h"
            | "sh"
            | "ps1"
            | "artcut"
    ) {
        return STOR_CAT_DOCS;
    }
    if matches!(ext, "zip" | "tar" | "gz" | "bz2" | "xz" | "7z") {
        return STOR_CAT_ARCHIVES;
    }
    STOR_CAT_OTHER
}


impl SettingsWindow {
    fn dir_size_bytes(dir: &str, depth: usize) -> u64 {
        if depth >= 4 {
            return 0;
        }
        let mut total = 0u64;
        for ent in list_dir_entries(dir) {
            if ent.is_dir {
                let sub = format!("{}/{}", dir.trim_end_matches('/'), ent.name);
                total = total.saturating_add(Self::dir_size_bytes(&sub, depth + 1));
            } else {
                total = total.saturating_add(parse_entry_size_bytes(&ent.size_label));
            }
        }
        total
    }

    pub(crate) fn refresh_selected_app_sizes(&mut self) {
        if self.selected_app_id.is_empty() {
            self.selected_app_data_bytes = 0;
            self.selected_app_cache_bytes = 0;
            return;
        }
        let id = self.selected_app_id.clone();
        self.selected_app_data_bytes = Self::dir_size_bytes(&format!("/Data/Apps/{}", id), 0);
        let c1 = Self::dir_size_bytes(&format!("/Data/Apps/{}/cache", id), 0);
        let c2 = Self::dir_size_bytes(&format!("/Data/Logs/{}", id), 0);
        self.selected_app_cache_bytes = c1.saturating_add(c2);
    }


    pub(crate) fn selected_storage_volume(&self) -> Option<&StorageVolumeInfo> {
        self.storage_volumes
            .get(self.drive_select.selected)
            .or_else(|| self.storage_volumes.first())
    }

    pub(crate) fn storage_drive_labels(&self) -> Vec<String> {
        self.storage_volumes
            .iter()
            .map(|v| {
                let cap = format_bytes_human(v.total_bytes);
                format!("{} ({}) · {} · {}", v.label, v.mount_point, v.fs_kind, cap)
            })
            .collect()
    }

    pub(crate) fn start_storage_scan(&mut self) {
        let mp = self
            .selected_storage_volume()
            .map(|v| v.mount_point.clone())
            .unwrap_or_else(|| String::from("/"));
        let mut excludes = Vec::new();
        if mp == "/" {
            for v in &self.storage_volumes {
                if v.mount_point != "/" {
                    excludes.push(v.mount_point.clone());
                }
            }
        }
        let mut scan = StorageScanState::new();
        scan.mount_point = mp.clone();
        scan.other_mount_prefixes = excludes;
        scan.queue.push_back((mp, 0));
        scan.scanning = true;
        scan.done = false;
        scan.last_tick_ms = 0;
        self.storage_scan = scan;
        // Run a tiny 2-directory seed batch immediately so the first frame already shows live data.
        self.step_storage_scan(2);
    }

    pub(crate) fn step_storage_scan(&mut self, max_dirs: usize) -> bool {
        if !self.storage_scan.scanning {
            return false;
        }
        let mut processed = 0usize;
        while processed < max_dirs && self.storage_scan.dirs_scanned < 512 {
            let Some((dir, depth)) = self.storage_scan.queue.pop_front() else {
                self.storage_scan.scanning = false;
                self.storage_scan.done = true;
                return true;
            };
            self.storage_scan.dirs_scanned += 1;
            processed += 1;

            let entries = list_dir_entries(&dir);
            for ent in entries {
                if ent.name == "." || ent.name == ".." {
                    continue;
                }
                let child = if dir == "/" {
                    format!("/{}", ent.name)
                } else {
                    format!("{}/{}", dir.trim_end_matches('/'), ent.name)
                };
                if self
                    .storage_scan
                    .other_mount_prefixes
                    .iter()
                    .any(|ex| child.eq_ignore_ascii_case(ex))
                {
                    continue;
                }
                if ent.is_dir {
                    if depth < 12 && self.storage_scan.queue.len() < 512 {
                        self.storage_scan.queue.push_back((child, depth + 1));
                    }
                } else {
                    let sz = parse_entry_size_bytes(&ent.size_label);
                    let cat = classify_storage_file(&child, &ent.name);
                    self.storage_scan.cat_bytes[cat] =
                        self.storage_scan.cat_bytes[cat].saturating_add(sz);
                    self.storage_scan.cat_files[cat] =
                        self.storage_scan.cat_files[cat].saturating_add(1);
                    self.storage_scan.total_scanned_bytes =
                        self.storage_scan.total_scanned_bytes.saturating_add(sz);
                    self.storage_scan.files_scanned =
                        self.storage_scan.files_scanned.saturating_add(1);
                }
            }
        }
        if self.storage_scan.queue.is_empty() || self.storage_scan.dirs_scanned >= 512 {
            self.storage_scan.scanning = false;
            self.storage_scan.done = true;
        }
        true
    }

}
