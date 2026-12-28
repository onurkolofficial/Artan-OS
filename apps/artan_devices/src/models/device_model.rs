use alloc::string::String;

use libartan_ui::IconId;

pub const CTX_COPY_LINE: u32 = 1;
pub const CTX_COPY_ALL: u32 = 2;
pub const CTX_REFRESH: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceTab {
    CpuPower,
    NetAudio,
    DisplayGpu,
    StoragePci,
    Drivers,
}

impl DeviceTab {
    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::NetAudio,
            2 => Self::DisplayGpu,
            3 => Self::StoragePci,
            4 => Self::Drivers,
            _ => Self::CpuPower,
        }
    }
}

pub struct DeviceEntry {
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub raw: String,
    pub service_id: Option<String>,
    pub icon: IconId,
    pub accented: bool,
}
