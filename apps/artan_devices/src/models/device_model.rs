use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::settings::AppSettings;
use libartan_ui::IconId;

pub const SIDEBAR_W: i32 = 204;

pub const CTX_COPY_LINE: u32 = 1;
pub const CTX_COPY_ALL: u32 = 2;
pub const CTX_REFRESH: u32 = 3;
pub const CTX_OPEN_DETAIL: u32 = 4;
pub const CTX_DRV_START: u32 = 10;
pub const CTX_DRV_STOP: u32 = 11;
pub const CTX_DRV_RESTART: u32 = 12;

pub const DISPLAY_MODES: &[&str] = &[
    "1024x768",
    "1280x720",
    "1280x800",
    "1366x768",
    "1440x900",
    "1600x900",
    "1920x1080",
];

pub const KBD_SLUGS: &[&str] = &["trq", "trf", "us"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceSection {
    Overview = 0,
    Cpu = 1,
    Power = 2,
    Network = 3,
    Bluetooth = 4,
    Audio = 5,
    Display = 6,
    Gpu = 7,
    Camera = 8,
    Storage = 9,
    Usb = 10,
    Pci = 11,
    Drivers = 12,
}

impl DeviceSection {
    pub const COUNT: usize = 13;

    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Cpu,
            2 => Self::Power,
            3 => Self::Network,
            4 => Self::Bluetooth,
            5 => Self::Audio,
            6 => Self::Display,
            7 => Self::Gpu,
            8 => Self::Camera,
            9 => Self::Storage,
            10 => Self::Usb,
            11 => Self::Pci,
            12 => Self::Drivers,
            _ => Self::Overview,
        }
    }

    pub const fn icon(self) -> IconId {
        match self {
            Self::Overview => IconId::SystemMonitor,
            Self::Cpu => IconId::Cpu,
            Self::Power => IconId::Battery,
            Self::Network => IconId::Network,
            Self::Bluetooth => IconId::Bluetooth,
            Self::Audio => IconId::Audio,
            Self::Display => IconId::Display,
            Self::Gpu => IconId::Gpu,
            Self::Camera => IconId::Camera,
            Self::Storage => IconId::Disk,
            Self::Usb => IconId::Usb,
            Self::Pci => IconId::Layers,
            Self::Drivers => IconId::Package,
        }
    }

    pub const fn locale_key(self) -> (&'static str, &'static str) {
        match self {
            Self::Overview => ("devices.tab.overview", "Overview"),
            Self::Cpu => ("devices.tab.cpu", "Processor"),
            Self::Power => ("devices.tab.power", "Power"),
            Self::Network => ("devices.tab.network", "Network"),
            Self::Bluetooth => ("devices.tab.bluetooth", "Bluetooth"),
            Self::Audio => ("devices.tab.audio", "Audio"),
            Self::Display => ("devices.tab.display", "Display"),
            Self::Gpu => ("devices.tab.gpu", "GPU"),
            Self::Camera => ("devices.tab.camera", "Camera"),
            Self::Storage => ("devices.tab.storage", "Storage"),
            Self::Usb => ("devices.tab.usb", "USB & Input"),
            Self::Pci => ("devices.tab.pci", "PCI Bus"),
            Self::Drivers => ("devices.tab.drivers", "Drivers"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardwareKind {
    Cpu,
    Power,
    Network,
    Bluetooth,
    Audio,
    Display,
    Gpu,
    Camera,
    Storage,
    Usb,
    Input,
    Pci,
    Driver,
}

#[derive(Debug, Clone)]
pub struct DetailLiveState {
    /// `0 = Power Saver, 1 = Balanced, 2 = Performance`
    pub power_profile: usize,
    pub wifi_enabled: bool,
    pub bt_enabled: bool,
    /// `0..=100`
    pub audio_vol: i32,
    pub audio_muted: bool,
    /// `0 = Auto, 1 = Speakers, 2 = Headphones`
    pub audio_output: usize,
    pub mic_enabled: bool,
    /// `0..=100`
    pub mic_vol: i32,
    /// `40..=100` (kernel minimum brightness is 40)
    pub disp_brightness: i32,
    pub disp_night: bool,
    /// Index into `DISPLAY_MODES`
    pub disp_mode_idx: usize,
    /// Index into `KBD_SLUGS` (`trq`, `trf`, `us`)
    pub kbd_idx: usize,
    /// Live supplementary telemetry lines probed for this device
    pub extra_lines: Vec<String>,
}

impl Default for DetailLiveState {
    fn default() -> Self {
        Self {
            power_profile: 1,
            wifi_enabled: true,
            bt_enabled: true,
            audio_vol: 75,
            audio_muted: false,
            audio_output: 0,
            mic_enabled: true,
            mic_vol: 80,
            disp_brightness: 100,
            disp_night: false,
            disp_mode_idx: 5,
            kbd_idx: 0,
            extra_lines: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceSettingsCat {
    General,
    Display,
    Shortcuts,
}

#[derive(Debug, Clone)]
pub struct DevicePrefs {
    /// `0..DeviceSection::COUNT` (`0=Overview`, `1=Cpu`, ..., `12=Drivers`)
    pub startup_section_idx: usize,
    pub auto_refresh: bool,
    pub refresh_secs: i32,
    pub notify_on_copy: bool,
    pub show_raw_line: bool,
    pub compact_rows: bool,
    pub show_badges: bool,
    pub export_all_categories: bool,
}

impl DevicePrefs {
    pub fn defaults() -> Self {
        Self {
            startup_section_idx: 0,
            auto_refresh: false,
            refresh_secs: 5,
            notify_on_copy: true,
            show_raw_line: true,
            compact_rows: false,
            show_badges: true,
            export_all_categories: false,
        }
    }

    pub fn startup_section(&self) -> DeviceSection {
        DeviceSection::from_index(self.startup_section_idx)
    }

    pub fn load(store: &AppSettings) -> Self {
        let d = Self::defaults();
        let max_idx = (DeviceSection::COUNT - 1) as i32;
        Self {
            startup_section_idx: store
                .get_i32("startup_section", d.startup_section_idx as i32)
                .clamp(0, max_idx) as usize,
            auto_refresh: store.get_bool("auto_refresh", d.auto_refresh),
            refresh_secs: store
                .get_i32("refresh_secs", d.refresh_secs)
                .clamp(1, 30),
            notify_on_copy: store.get_bool("notify_on_copy", d.notify_on_copy),
            show_raw_line: store.get_bool("show_raw_line", d.show_raw_line),
            compact_rows: store.get_bool("compact_rows", d.compact_rows),
            show_badges: store.get_bool("show_badges", d.show_badges),
            export_all_categories: store
                .get_bool("export_all_categories", d.export_all_categories),
        }
    }

    pub fn save(&self, store: &mut AppSettings) {
        let max_idx = DeviceSection::COUNT - 1;
        store.set(
            "startup_section",
            format!("{}", self.startup_section_idx.min(max_idx)),
        );
        store.set(
            "auto_refresh",
            if self.auto_refresh { "true" } else { "false" },
        );
        store.set(
            "refresh_secs",
            format!("{}", self.refresh_secs.clamp(1, 30)),
        );
        store.set(
            "notify_on_copy",
            if self.notify_on_copy { "true" } else { "false" },
        );
        store.set(
            "show_raw_line",
            if self.show_raw_line { "true" } else { "false" },
        );
        store.set(
            "compact_rows",
            if self.compact_rows { "true" } else { "false" },
        );
        store.set(
            "show_badges",
            if self.show_badges { "true" } else { "false" },
        );
        store.set(
            "export_all_categories",
            if self.export_all_categories {
                "true"
            } else {
                "false"
            },
        );
        let _ = store.save();
    }
}

pub struct DeviceEntry {
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub raw: String,
    pub service_id: Option<String>,
    pub running: Option<bool>,
    pub icon: IconId,
    pub kind: HardwareKind,
    pub accented: bool,
    pub props: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct HardwareOverview {
    pub cpu_brand: String,
    pub cpu_cores: String,
    pub battery_summary: String,
    pub net_summary: String,
    pub net_online: bool,
    pub bt_summary: String,
    pub bt_ready: bool,
    pub audio_summary: String,
    pub mic_summary: String,
    pub display_summary: String,
    pub gpu_summary: String,
    pub gpu_count: usize,
    pub camera_summary: String,
    pub camera_ready: bool,
    pub storage_count: usize,
    pub storage_summary: String,
    pub usb_count: usize,
    pub usb_summary: String,
    pub pci_count: usize,
    pub drivers_running: usize,
    pub drivers_total: usize,
    pub total_entries: usize,
}
