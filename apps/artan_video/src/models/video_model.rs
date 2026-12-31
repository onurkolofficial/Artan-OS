use alloc::format;

use libartan::settings::AppSettings;

pub const TAG_OPEN: u32 = 1;

pub const CTX_PLAY: u32 = 1;
pub const CTX_LOOP: u32 = 2;
pub const CTX_SPEED: u32 = 3;
pub const CTX_SCALE: u32 = 4;
pub const CTX_PLAYLIST: u32 = 5;
pub const CTX_INFO: u32 = 6;
pub const CTX_FULLSCREEN: u32 = 7;
pub const CTX_OPEN: u32 = 8;

pub const MAX_FRAME_W: u32 = 768;
pub const MAX_FRAME_H: u32 = 480;

pub const SPEED_LABELS: [&str; 7] = ["0.25x", "0.5x", "0.75x", "1.0x", "1.25x", "1.5x", "2.0x"];
/// Integer `(numerator, denominator)` interval multipliers corresponding to `SPEED_LABELS`.
pub const SPEED_FACTORS: [(u64, u64); 7] = [
    (4, 1), // 0.25x -> 4x interval
    (2, 1), // 0.5x  -> 2x interval
    (4, 3), // 0.75x -> 4/3 interval
    (1, 1), // 1.0x
    (4, 5), // 1.25x
    (2, 3), // 1.5x
    (1, 2), // 2.0x
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoSidePanel {
    None,
    Playlist,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoScaleMode {
    Fit = 0,
    Fill = 1,
}

impl VideoScaleMode {
    pub const fn from_usize(v: usize) -> Self {
        match v {
            1 => Self::Fill,
            _ => Self::Fit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoSettingsCat {
    Playback,
    Display,
    Shortcuts,
}

#[derive(Debug, Clone, Copy)]
pub struct VideoFileStats {
    pub size: u64,
    pub mtime: Option<(u16, u8, u8, u8, u8)>,
}

#[derive(Debug, Clone)]
pub struct VideoPrefs {
    pub default_speed_idx: usize,
    pub autoplay: bool,
    pub default_loop: bool,
    pub auto_advance: bool,
    pub seek_step_frames: i32,
    pub scale_mode: usize,
    pub show_osd: bool,
    pub open_playlist_on_start: bool,
    pub show_frame_counter: bool,
}

impl VideoPrefs {
    pub fn defaults() -> Self {
        Self {
            default_speed_idx: 3, // 1.0x
            autoplay: true,
            default_loop: true,
            auto_advance: false,
            seek_step_frames: 1,
            scale_mode: 0, // Fit
            show_osd: true,
            open_playlist_on_start: false,
            show_frame_counter: true,
        }
    }

    pub fn load(store: &AppSettings) -> Self {
        let d = Self::defaults();
        Self {
            default_speed_idx: store
                .get_i32("default_speed_idx", d.default_speed_idx as i32)
                .clamp(0, (SPEED_LABELS.len() - 1) as i32) as usize,
            autoplay: store.get_bool("autoplay", d.autoplay),
            default_loop: store.get_bool("default_loop", d.default_loop),
            auto_advance: store.get_bool("auto_advance", d.auto_advance),
            seek_step_frames: store
                .get_i32("seek_step_frames", d.seek_step_frames)
                .clamp(1, 30),
            scale_mode: store.get_i32("scale_mode", d.scale_mode as i32).clamp(0, 1) as usize,
            show_osd: store.get_bool("show_osd", d.show_osd),
            open_playlist_on_start: store
                .get_bool("open_playlist_on_start", d.open_playlist_on_start),
            show_frame_counter: store.get_bool("show_frame_counter", d.show_frame_counter),
        }
    }

    pub fn save(&self, store: &mut AppSettings) {
        store.set(
            "default_speed_idx",
            format!("{}", self.default_speed_idx.min(SPEED_LABELS.len() - 1)),
        );
        store.set("autoplay", if self.autoplay { "true" } else { "false" });
        store.set(
            "default_loop",
            if self.default_loop { "true" } else { "false" },
        );
        store.set(
            "auto_advance",
            if self.auto_advance { "true" } else { "false" },
        );
        store.set(
            "seek_step_frames",
            format!("{}", self.seek_step_frames.clamp(1, 30)),
        );
        store.set("scale_mode", format!("{}", self.scale_mode.min(1)));
        store.set("show_osd", if self.show_osd { "true" } else { "false" });
        store.set(
            "open_playlist_on_start",
            if self.open_playlist_on_start {
                "true"
            } else {
                "false"
            },
        );
        store.set(
            "show_frame_counter",
            if self.show_frame_counter {
                "true"
            } else {
                "false"
            },
        );
        let _ = store.save();
    }
}
