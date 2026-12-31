use alloc::format;

use libartan::settings::AppSettings;

pub const RES_LABELS: [&str; 3] = ["320x240", "480x360", "640x480"];
pub const RES_SHORT: [&str; 3] = ["240p", "360p", "480p"];

/// Preview RGB triple `(primary, mid, accent)` for each of the 5 kernel color filters:
/// 0=Normal, 1=Grayscale, 2=Warm, 3=Cool, 4=Sepia.
pub const FILTER_SWATCHES: [(u32, u32, u32); 5] = [
    (0x3B82F6, 0x10B981, 0xF59E0B),
    (0x374151, 0x9CA3AF, 0xE5E7EB),
    (0xEA580C, 0xF59E0B, 0xFDE68A),
    (0x1D4ED8, 0x06B6D4, 0xA5F3FC),
    (0x78350F, 0xB45309, 0xD6B48A),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraSettingsCat {
    Capture,
    Viewfinder,
    Effects,
    Device,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GridOverlay {
    Off = 0,
    RuleOfThirds = 1,
    Crosshair = 2,
    GoldenRatio = 3,
}

impl GridOverlay {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::RuleOfThirds,
            2 => Self::Crosshair,
            3 => Self::GoldenRatio,
            _ => Self::Off,
        }
    }

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn next(self) -> Self {
        Self::from_idx((self.idx() + 1) % 4)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaleMode {
    Fit = 0,
    Fill = 1,
}

impl ScaleMode {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Fill,
            _ => Self::Fit,
        }
    }

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Fit => Self::Fill,
            Self::Fill => Self::Fit,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerPreset {
    Off = 0,
    Sec3 = 1,
    Sec5 = 2,
    Sec10 = 3,
}

impl TimerPreset {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Sec3,
            2 => Self::Sec5,
            3 => Self::Sec10,
            _ => Self::Off,
        }
    }

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn next(self) -> Self {
        Self::from_idx((self.idx() + 1) % 4)
    }

    pub fn delay_ms(self) -> u64 {
        match self {
            Self::Off => 0,
            Self::Sec3 => 3_000,
            Self::Sec5 => 5_000,
            Self::Sec10 => 10_000,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CameraPrefs {
    pub res_mode: u32,
    pub default_video: bool,
    pub timer_preset: TimerPreset,
    pub mirror_x: bool,
    pub filter_id: u32,
    pub scale_mode: ScaleMode,
    pub grid_overlay: GridOverlay,
    pub show_hud: bool,
    pub show_filter_strip: bool,
    pub shutter_flash: bool,
    pub shutter_sound: bool,
    pub auto_open_capture: bool,
    pub poll_interval_ms: i32,
}

impl CameraPrefs {
    pub fn defaults() -> Self {
        Self {
            res_mode: 2,
            default_video: false,
            timer_preset: TimerPreset::Off,
            mirror_x: false,
            filter_id: 0,
            scale_mode: ScaleMode::Fit,
            grid_overlay: GridOverlay::Off,
            show_hud: true,
            show_filter_strip: false,
            shutter_flash: true,
            shutter_sound: true,
            auto_open_capture: false,
            poll_interval_ms: 50,
        }
    }

    pub fn load(store: &AppSettings) -> Self {
        let d = Self::defaults();
        Self {
            res_mode: store.get_i32("res_mode", d.res_mode as i32).clamp(0, 2) as u32,
            default_video: store.get_bool("default_video", d.default_video),
            timer_preset: TimerPreset::from_idx(
                store
                    .get_i32("timer_preset", d.timer_preset.idx() as i32)
                    .clamp(0, 3) as usize,
            ),
            mirror_x: store.get_bool("mirror_x", d.mirror_x),
            filter_id: store.get_i32("filter_id", d.filter_id as i32).clamp(0, 4) as u32,
            scale_mode: ScaleMode::from_idx(
                store
                    .get_i32("scale_mode", d.scale_mode.idx() as i32)
                    .clamp(0, 1) as usize,
            ),
            grid_overlay: GridOverlay::from_idx(
                store
                    .get_i32("grid_overlay", d.grid_overlay.idx() as i32)
                    .clamp(0, 3) as usize,
            ),
            show_hud: store.get_bool("show_hud", d.show_hud),
            show_filter_strip: store.get_bool("show_filter_strip", d.show_filter_strip),
            shutter_flash: store.get_bool("shutter_flash", d.shutter_flash),
            shutter_sound: store.get_bool("shutter_sound", d.shutter_sound),
            auto_open_capture: store.get_bool("auto_open_capture", d.auto_open_capture),
            poll_interval_ms: store
                .get_i32("poll_interval_ms", d.poll_interval_ms)
                .clamp(33, 200),
        }
    }

    pub fn save(&self, store: &mut AppSettings) {
        store.set("res_mode", format!("{}", self.res_mode.min(2)));
        store.set(
            "default_video",
            if self.default_video { "true" } else { "false" },
        );
        store.set("timer_preset", format!("{}", self.timer_preset.idx()));
        store.set("mirror_x", if self.mirror_x { "true" } else { "false" });
        store.set("filter_id", format!("{}", self.filter_id.min(4)));
        store.set("scale_mode", format!("{}", self.scale_mode.idx()));
        store.set("grid_overlay", format!("{}", self.grid_overlay.idx()));
        store.set("show_hud", if self.show_hud { "true" } else { "false" });
        store.set(
            "show_filter_strip",
            if self.show_filter_strip { "true" } else { "false" },
        );
        store.set(
            "shutter_flash",
            if self.shutter_flash { "true" } else { "false" },
        );
        store.set(
            "shutter_sound",
            if self.shutter_sound { "true" } else { "false" },
        );
        store.set(
            "auto_open_capture",
            if self.auto_open_capture { "true" } else { "false" },
        );
        store.set(
            "poll_interval_ms",
            format!("{}", self.poll_interval_ms.clamp(33, 200)),
        );
        let _ = store.save();
    }
}
