use alloc::format;
use alloc::string::String;

use libartan::{create_dir, datetime, spawn_app, sys_config, CaptureStatusDesc};

pub fn status_sig(st: &CaptureStatusDesc) -> (u32, u32, u32, u32, u32) {
    (
        st.recording,
        st.selecting_region,
        st.frame_count,
        st.elapsed_ms / 250,
        st.last_path_len,
    )
}

pub fn active_user_home() -> String {
    let mut home = String::from("/Artan/Users/artan");
    let raw = sys_config();
    for line in raw.lines() {
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == "user" {
                let val = v.trim();
                if !val.is_empty() {
                    home = format!("/Artan/Users/{}", val);
                }
            }
        }
    }
    home
}

pub fn default_image_dir() -> String {
    format!("{}/Pictures", active_user_home())
}

pub fn default_video_dir() -> String {
    format!("{}/Videos", active_user_home())
}

pub fn default_audio_dir() -> String {
    format!("{}/Music", active_user_home())
}

pub fn resolve_dir(custom: &str, fallback: &str) -> String {
    let trimmed = custom.trim().trim_end_matches('/');
    if trimmed.starts_with('/') && !trimmed.contains("..") {
        String::from(trimmed)
    } else {
        String::from(fallback)
    }
}

pub fn ensure_dir_recursive(path: &str) {
    let trimmed = path.trim().trim_end_matches('/');
    if !trimmed.starts_with('/') {
        return;
    }
    let mut cur = String::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() {
            continue;
        }
        cur.push('/');
        cur.push_str(seg);
        let _ = create_dir(&cur);
    }
}

pub fn open_folder(path: &str) {
    ensure_dir_recursive(path);
    let _ = spawn_app("/System/Apps/filemanager.artapp", path);
}

pub fn build_voice_wav_path(custom_dir: &str) -> Option<String> {
    let trimmed = custom_dir.trim().trim_end_matches('/');
    if trimmed.is_empty() || !trimmed.starts_with('/') || trimmed.contains("..") {
        return None;
    }
    ensure_dir_recursive(trimmed);
    let dt = datetime()?;
    Some(format!(
        "{}/voice_{:04}{:02}{:02}_{:02}{:02}{:02}.wav",
        trimmed, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    ))
}
