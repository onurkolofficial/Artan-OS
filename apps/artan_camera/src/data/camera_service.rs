use alloc::format;
use alloc::string::String;

use libartan::{
    audio_play_tone, camera_set_config, camera_status, create_dir, spawn_app, sys_config,
    CameraStatus,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShutterSound {
    Photo,
    VideoStart,
    VideoStop,
    CountdownTick,
}

pub fn query_status() -> Option<CameraStatus> {
    camera_status()
}

pub fn apply_config(res_idx: u32, mirror: bool, filter: u32) {
    let _ = camera_set_config(res_idx, mirror, filter);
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

pub fn pictures_dir() -> String {
    format!("{}/Pictures", active_user_home())
}

pub fn videos_dir() -> String {
    format!("{}/Videos", active_user_home())
}

pub fn open_folder(path: &str) {
    let _ = create_dir(path);
    let _ = spawn_app("/System/Apps/filemanager.artapp", path);
}

pub fn play_sound(kind: ShutterSound) {
    let (freq, dur) = match kind {
        ShutterSound::Photo => (1280, 45),
        ShutterSound::VideoStart => (880, 55),
        ShutterSound::VideoStop => (640, 55),
        ShutterSound::CountdownTick => (960, 30),
    };
    let _ = audio_play_tone(freq, dur);
}
