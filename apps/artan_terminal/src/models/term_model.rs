use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::ScrollState;

pub const MAX_TABS: usize = 32;
pub const MAX_LINES: usize = 320;
pub const LINE_H: i32 = 18;
pub const CTX_COPY: u32 = 1;
pub const CTX_PASTE: u32 = 2;
pub const CTX_CLEAR: u32 = 3;
pub const CTX_MONITOR: u32 = 4;

pub struct TermLine {
    pub text: String,
    pub tone: u8,
}

pub struct TermTab {
    pub scroll: ScrollState,
    pub lines: Vec<TermLine>,
    pub input: String,
    pub cursor: usize,
    pub block_lines: Vec<String>,
    pub block_depth: usize,
    pub hist_idx: Option<usize>,
    pub cwd: String,
}

impl TermTab {
    pub fn new(cwd: String) -> Self {
        Self {
            scroll: ScrollState::new(),
            lines: Vec::new(),
            input: String::new(),
            cursor: 0,
            block_lines: Vec::new(),
            block_depth: 0,
            hist_idx: None,
            cwd,
        }
    }
}
