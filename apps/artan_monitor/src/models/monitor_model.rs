//! # System Monitor Data Models & Navigation Routes (`src/models/monitor_model.rs`)

use alloc::format;
use alloc::string::String;

use libartan::settings::AppSettings;

pub const SIDEBAR_W: i32 = 192;
pub const HIST_LEN: usize = 60;
pub const AUTOSTART_PATH: &str = "/Data/System/autostart.cfg";

pub const TAB_APPLICATIONS: usize = 0;
pub const TAB_PROCESSES: usize = 1;
pub const TAB_SYSTEM: usize = 2;
pub const TAB_SERVICES: usize = 3;
pub const TAB_STARTUP: usize = 4;

pub const TAG_PROTECTED_SVC: u32 = 1;
pub const TAG_RUN_TASK: u32 = 2;

pub const CTX_END_TASK: u32 = 1;
pub const CTX_GOTO_SVC: u32 = 2;
pub const CTX_COPY_PROC: u32 = 3;
pub const CTX_SVC_START: u32 = 10;
pub const CTX_SVC_STOP: u32 = 11;
pub const CTX_SVC_RESTART: u32 = 12;
pub const CTX_SVC_REFRESH: u32 = 13;

/// Typed route used by `AppRouter<MonitorTab>` for tab navigation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorTab {
    Applications,
    Processes,
    System,
    Services,
    Startup,
}

impl MonitorTab {
    pub const fn index(self) -> usize {
        match self {
            Self::Applications => TAB_APPLICATIONS,
            Self::Processes => TAB_PROCESSES,
            Self::System => TAB_SYSTEM,
            Self::Services => TAB_SERVICES,
            Self::Startup => TAB_STARTUP,
        }
    }

    pub const fn from_index(idx: usize) -> Self {
        match idx {
            TAB_PROCESSES => Self::Processes,
            TAB_SYSTEM => Self::System,
            TAB_SERVICES => Self::Services,
            TAB_STARTUP => Self::Startup,
            _ => Self::Applications,
        }
    }
}

pub struct TaskRow {
    pub pid: u64,
    pub ring: String,
    pub ticks: String,
    pub ticks_num: u64,
    pub mem_kib: u64,
    pub disk_bytes: u64,
    pub cpu_tenths: u16,
    pub mem_tenths: u16,
    pub disk_tenths: u16,
    pub state: String,
    pub name: String,
    pub kind: String,
}

pub struct StartupItem {
    pub name: String,
    pub path: String,
    pub enabled: bool,
}

pub struct HardwareMeta {
    pub cpu_brand: String,
    pub gpu_name: String,
    pub display_res: String,
    pub display_backend: String,
    pub display_hz: String,
    pub disk_model: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorSettingsCat {
    General,
    Appearance,
    Shortcuts,
}

#[derive(Debug, Clone)]
pub struct MonitorPrefs {
    pub refresh_ms: i32,
    pub default_tab: usize,
    pub show_topbar_pills: bool,
    pub row_height: i32,
    pub show_kernel_tasks: bool,
    pub show_service_tasks: bool,
    pub show_chart_grid: bool,
}

impl MonitorPrefs {
    pub fn defaults() -> Self {
        Self {
            refresh_ms: 900,
            default_tab: TAB_APPLICATIONS,
            show_topbar_pills: true,
            row_height: 38,
            show_kernel_tasks: true,
            show_service_tasks: true,
            show_chart_grid: true,
        }
    }

    pub fn load(cfg: &AppSettings) -> Self {
        let mut p = Self::defaults();
        p.refresh_ms = cfg.get_i32("refresh_ms", 900).clamp(250, 5000);
        p.default_tab = cfg.get_i32("default_tab", 0).clamp(0, 3) as usize;
        p.show_topbar_pills = cfg.get_bool("show_topbar_pills", true);
        p.row_height = cfg.get_i32("row_height", 38).clamp(28, 52);
        p.show_kernel_tasks = cfg.get_bool("show_kernel_tasks", true);
        p.show_service_tasks = cfg.get_bool("show_service_tasks", true);
        p.show_chart_grid = cfg.get_bool("show_chart_grid", true);
        p
    }

    pub fn save(&self, cfg: &mut AppSettings) {
        cfg.set("refresh_ms", format!("{}", self.refresh_ms.clamp(250, 5000)));
        cfg.set("default_tab", format!("{}", self.default_tab.min(3)));
        cfg.set(
            "show_topbar_pills",
            if self.show_topbar_pills { "true" } else { "false" },
        );
        cfg.set("row_height", format!("{}", self.row_height.clamp(28, 52)));
        cfg.set(
            "show_kernel_tasks",
            if self.show_kernel_tasks { "true" } else { "false" },
        );
        cfg.set(
            "show_service_tasks",
            if self.show_service_tasks { "true" } else { "false" },
        );
        cfg.set(
            "show_chart_grid",
            if self.show_chart_grid { "true" } else { "false" },
        );
        let _ = cfg.save();
    }
}
