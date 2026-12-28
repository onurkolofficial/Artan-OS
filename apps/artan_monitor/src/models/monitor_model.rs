//! # System Monitor Data Models & Navigation Routes (`src/models/monitor_model.rs`)

use alloc::string::String;

pub const SIDEBAR_W: i32 = 192;
pub const HIST_LEN: usize = 60;
pub const AUTOSTART_PATH: &str = "/Data/System/autostart.cfg";

pub const TAB_APPLICATIONS: usize = 0;
pub const TAB_PROCESSES: usize = 1;
pub const TAB_SYSTEM: usize = 2;
pub const TAB_SERVICES: usize = 3;
pub const TAB_STARTUP: usize = 4;

pub const TAG_PROTECTED_SVC: u32 = 1;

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
    pub cpu_tenths: u16,
    pub mem_tenths: u16,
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
