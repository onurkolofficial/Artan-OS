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

#[derive(Clone)]
pub struct AlarmEntry {
    pub hour: u8,
    pub minute: u8,
    pub enabled: bool,
    pub last_fired_day_min: u32,
}
