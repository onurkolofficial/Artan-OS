use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{IconId, TextInput};

pub const CELL_W: i32 = 86;
pub const CELL_H: i32 = 90;
pub const GRID_PAD: i32 = 16;
pub const DOUBLE_CLICK_MS: u64 = 420;

#[derive(Clone)]
pub struct ShortcutItem {
    pub id: String,
    pub label: String,
    pub label_key: Option<String>,
    pub source_file: String,
    pub target_path: String,
    pub icon: IconId,
    pub col: usize,
    pub row: usize,
    pub selected: bool,
}

pub enum DragState {
    Marquee {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        additive: bool,
        base_selected: Vec<usize>,
    },
    MoveIcons {
        anchor_idx: usize,
        indices: Vec<usize>,
        start_mx: i32,
        start_my: i32,
        mx: i32,
        my: i32,
        moved: bool,
        collapse_on_release: bool,
        drop_folder_idx: Option<usize>,
    },
}

pub struct DesktopInlineRename {
    pub idx: usize,
    pub input: TextInput,
}
