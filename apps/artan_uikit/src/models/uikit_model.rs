pub const TAG_DLG_FILE: u32 = 1;
pub const TAG_DLG_CONFIRM: u32 = 2;
pub const TAG_DLG_MSG: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowcaseTab {
    Controls,
    Views,
    Dialogs,
    ThemeMetrics,
}

impl ShowcaseTab {
    pub const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Views,
            2 => Self::Dialogs,
            3 => Self::ThemeMetrics,
            _ => Self::Controls,
        }
    }
}
