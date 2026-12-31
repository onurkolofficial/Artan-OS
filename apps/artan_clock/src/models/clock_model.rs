use alloc::format;

use libartan::settings::AppSettings;

pub const SIDEBAR_W: i32 = 196;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockTab {
    World,
    Stopwatch,
    Timer,
    Alarms,
}

impl ClockTab {
    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Stopwatch,
            2 => Self::Timer,
            3 => Self::Alarms,
            _ => Self::World,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockSettingsCat {
    Display,
    Alerts,
    Shortcuts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChimeTone {
    Classic = 0,
    Bright = 1,
    Soft = 2,
}

impl ChimeTone {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Bright,
            2 => Self::Soft,
            _ => Self::Classic,
        }
    }

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn tones(self) -> [(u32, u32); 2] {
        match self {
            Self::Classic => [(880, 140), (1174, 180)],
            Self::Bright => [(1046, 120), (1568, 170)],
            Self::Soft => [(587, 160), (784, 210)],
        }
    }
}

#[derive(Debug, Clone)]
pub struct ClockPrefs {
    pub use_24h: bool,
    pub show_seconds: bool,
    pub show_analog_dial: bool,
    pub show_tray_icon: bool,
    pub default_tab: usize,
    pub default_timer_mins: i32,
    pub play_chime: bool,
    pub chime_tone: ChimeTone,
    pub desktop_notify: bool,
    pub alarm_min_step: i32,
}

impl ClockPrefs {
    pub fn defaults() -> Self {
        Self {
            use_24h: true,
            show_seconds: true,
            show_analog_dial: true,
            show_tray_icon: true,
            default_tab: 0,
            default_timer_mins: 1,
            play_chime: true,
            chime_tone: ChimeTone::Classic,
            desktop_notify: true,
            alarm_min_step: 1,
        }
    }

    pub fn load(store: &AppSettings) -> Self {
        let d = Self::defaults();
        Self {
            use_24h: store.get_bool("use_24h", d.use_24h),
            show_seconds: store.get_bool("show_seconds", d.show_seconds),
            show_analog_dial: store.get_bool("show_analog_dial", d.show_analog_dial),
            show_tray_icon: store.get_bool("show_tray_icon", d.show_tray_icon),
            default_tab: store
                .get_i32("default_tab", d.default_tab as i32)
                .clamp(0, 3) as usize,
            default_timer_mins: store
                .get_i32("default_timer_mins", d.default_timer_mins)
                .clamp(1, 120),
            play_chime: store.get_bool("play_chime", d.play_chime),
            chime_tone: ChimeTone::from_idx(
                store
                    .get_i32("chime_tone", d.chime_tone.idx() as i32)
                    .clamp(0, 2) as usize,
            ),
            desktop_notify: store.get_bool("desktop_notify", d.desktop_notify),
            alarm_min_step: store
                .get_i32("alarm_min_step", d.alarm_min_step)
                .clamp(1, 15),
        }
    }

    pub fn save(&self, store: &mut AppSettings) {
        store.set("use_24h", if self.use_24h { "true" } else { "false" });
        store.set(
            "show_seconds",
            if self.show_seconds { "true" } else { "false" },
        );
        store.set(
            "show_analog_dial",
            if self.show_analog_dial { "true" } else { "false" },
        );
        store.set(
            "show_tray_icon",
            if self.show_tray_icon { "true" } else { "false" },
        );
        store.set("default_tab", format!("{}", self.default_tab.min(3)));
        store.set(
            "default_timer_mins",
            format!("{}", self.default_timer_mins.clamp(1, 120)),
        );
        store.set(
            "play_chime",
            if self.play_chime { "true" } else { "false" },
        );
        store.set("chime_tone", format!("{}", self.chime_tone.idx()));
        store.set(
            "desktop_notify",
            if self.desktop_notify { "true" } else { "false" },
        );
        store.set(
            "alarm_min_step",
            format!("{}", self.alarm_min_step.clamp(1, 15)),
        );
        let _ = store.save();
    }
}

#[derive(Clone)]
pub struct AlarmEntry {
    pub hour: u8,
    pub minute: u8,
    pub enabled: bool,
    pub last_fired_day_min: u32,
}
