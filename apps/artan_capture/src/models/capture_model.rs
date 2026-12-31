use alloc::format;
use alloc::string::String;

use libartan::settings::AppSettings;
use libartan::{capture_img_fmt, capture_set_config, capture_vid_fmt};

pub const BAR_W: i32 = 660;
pub const BAR_H: i32 = 54;
pub const FPS_CHOICES: [u32; 4] = [5, 8, 10, 12];
pub const VIDEO_WIDTH_CHOICES: [u32; 4] = [640, 800, 960, 1280];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    Photo,
    Video,
    Voice,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CaptureSettingsCat {
    Formats,
    Paths,
    Behavior,
}

#[derive(Debug, Clone)]
pub struct CapturePrefs {
    pub image_format: u32,
    pub video_format: u32,
    pub jpeg_quality: i32,
    pub fps_idx: usize,
    pub video_width_idx: usize,
    pub mic_with_video: bool,
    pub hide_bar_on_screenshot: bool,
    pub hide_bar_on_record: bool,
    pub auto_close_after_capture: bool,
    pub image_dir: String,
    pub video_dir: String,
    pub audio_dir: String,
}

impl CapturePrefs {
    pub fn defaults() -> Self {
        Self {
            image_format: capture_img_fmt::PNG,
            video_format: capture_vid_fmt::AVI,
            jpeg_quality: 88,
            fps_idx: 1,
            video_width_idx: 0,
            mic_with_video: false,
            hide_bar_on_screenshot: true,
            hide_bar_on_record: true,
            auto_close_after_capture: true,
            image_dir: String::new(),
            video_dir: String::new(),
            audio_dir: String::new(),
        }
    }

    pub fn load(store: &AppSettings) -> Self {
        let d = Self::defaults();
        Self {
            image_format: store
                .get_i32("image_format", d.image_format as i32)
                .clamp(0, 2) as u32,
            video_format: store
                .get_i32("video_format", d.video_format as i32)
                .clamp(0, 1) as u32,
            jpeg_quality: store
                .get_i32("jpeg_quality", d.jpeg_quality)
                .clamp(50, 98),
            fps_idx: store
                .get_i32("fps_idx", d.fps_idx as i32)
                .clamp(0, (FPS_CHOICES.len() - 1) as i32) as usize,
            video_width_idx: store
                .get_i32("video_width_idx", d.video_width_idx as i32)
                .clamp(0, (VIDEO_WIDTH_CHOICES.len() - 1) as i32)
                as usize,
            mic_with_video: store.get_bool("mic_with_video", d.mic_with_video),
            hide_bar_on_screenshot: store
                .get_bool("hide_bar_on_screenshot", d.hide_bar_on_screenshot),
            hide_bar_on_record: store.get_bool("hide_bar_on_record", d.hide_bar_on_record),
            auto_close_after_capture: store
                .get_bool("auto_close_after_capture", d.auto_close_after_capture),
            image_dir: store.get("image_dir").map(String::from).unwrap_or_default(),
            video_dir: store.get("video_dir").map(String::from).unwrap_or_default(),
            audio_dir: store.get("audio_dir").map(String::from).unwrap_or_default(),
        }
    }

    pub fn save(&self, store: &mut AppSettings) {
        store.set("image_format", format!("{}", self.image_format.min(2)));
        store.set("video_format", format!("{}", self.video_format.min(1)));
        store.set(
            "jpeg_quality",
            format!("{}", self.jpeg_quality.clamp(50, 98)),
        );
        store.set(
            "fps_idx",
            format!("{}", self.fps_idx.min(FPS_CHOICES.len() - 1)),
        );
        store.set(
            "video_width_idx",
            format!("{}", self.video_width_idx.min(VIDEO_WIDTH_CHOICES.len() - 1)),
        );
        store.set(
            "mic_with_video",
            if self.mic_with_video { "true" } else { "false" },
        );
        store.set(
            "hide_bar_on_screenshot",
            if self.hide_bar_on_screenshot {
                "true"
            } else {
                "false"
            },
        );
        store.set(
            "hide_bar_on_record",
            if self.hide_bar_on_record {
                "true"
            } else {
                "false"
            },
        );
        store.set(
            "auto_close_after_capture",
            if self.auto_close_after_capture {
                "true"
            } else {
                "false"
            },
        );
        store.set("image_dir", self.image_dir.trim());
        store.set("video_dir", self.video_dir.trim());
        store.set("audio_dir", self.audio_dir.trim());
        let _ = store.save();
    }

    pub fn sync_to_kernel(&self) {
        let max_w = VIDEO_WIDTH_CHOICES[self.video_width_idx.min(VIDEO_WIDTH_CHOICES.len() - 1)];
        let _ = capture_set_config(
            self.image_format.min(2),
            self.video_format.min(1),
            self.jpeg_quality.clamp(50, 98) as u32,
            max_w,
            self.image_dir.trim(),
            self.video_dir.trim(),
        );
    }

    pub fn image_ext_upper(&self) -> &'static str {
        match self.image_format {
            capture_img_fmt::JPEG => "JPG",
            capture_img_fmt::BMP => "BMP",
            _ => "PNG",
        }
    }

    pub fn video_ext_upper(&self) -> &'static str {
        match self.video_format {
            capture_vid_fmt::MJPEG => "MJPEG",
            _ => "AVI",
        }
    }
}
