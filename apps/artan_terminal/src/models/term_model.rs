use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::ScrollState;

pub const MAX_TABS: usize = 32;
pub const MAX_INPUT_BYTES: usize = 512;

pub const CTX_COPY: u32 = 1;
pub const CTX_PASTE: u32 = 2;
pub const CTX_SELECT_ALL: u32 = 3;
pub const CTX_CLEAR: u32 = 4;
pub const CTX_SETTINGS: u32 = 5;

pub const TAG_TERM_ADMIN: u32 = 1;
pub const TAG_COLOR_TEXT: u32 = 10;
pub const TAG_COLOR_PROMPT: u32 = 11;
pub const TAG_COLOR_ADMIN: u32 = 12;
pub const TAG_COLOR_SEL: u32 = 13;
pub const TAG_COLOR_BG: u32 = 14;

/// Character coordinate inside a terminal tab (`row == lines.len()` is the active input row).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TermPos {
    pub row: usize,
    pub col: usize,
}

/// Pending UAC-authenticated action triggered by `su` or `sudo` inside Terminal.
#[derive(Debug, Clone)]
pub enum PendingAdminAction {
    ElevateTab(usize),
    RunSudoCmd { tab_idx: usize, cmd: String },
}

/// Line tone codes:
/// - `0`: standard output text
/// - `1`: normal `$` prompt / info highlight
/// - `2`: success green
/// - `3`: warning / error amber
/// - `4`: elevated `#` administrator prompt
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
    pub is_admin: bool,
    pub sel_anchor: Option<TermPos>,
    pub sel_head: Option<TermPos>,
    pub selecting: bool,
    pub last_click_ms: u64,
    pub last_click_pos: Option<TermPos>,
    pub click_streak: u8,
}

impl TermTab {
    pub fn new(cwd: String, is_admin: bool) -> Self {
        Self {
            scroll: ScrollState::new(),
            lines: Vec::new(),
            input: String::new(),
            cursor: 0,
            block_lines: Vec::new(),
            block_depth: 0,
            hist_idx: None,
            cwd,
            is_admin,
            sel_anchor: None,
            sel_head: None,
            selecting: false,
            last_click_ms: 0,
            last_click_pos: None,
            click_streak: 0,
        }
    }

    pub fn normalized_selection(&self) -> Option<(TermPos, TermPos)> {
        let a = self.sel_anchor?;
        let b = self.sel_head?;
        if a == b {
            return None;
        }
        if a <= b {
            Some((a, b))
        } else {
            Some((b, a))
        }
    }

    pub fn clear_selection(&mut self) {
        self.sel_anchor = None;
        self.sel_head = None;
        self.selecting = false;
    }
}
