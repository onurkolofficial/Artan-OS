//! # File Manager Domain Models & Constants (`src/models/file_model.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::settings::AppSettings;
use libartan::VfsEntry;
use libartan_ui::{IconId, TextInput};

pub const CTX_OPEN: u32 = 1;
pub const CTX_NOTEPAD: u32 = 2;
pub const CTX_NEW_DIR: u32 = 4;
pub const CTX_DELETE: u32 = 5;
pub const CTX_RUN_ADMIN: u32 = 6;
pub const CTX_RESTORE: u32 = 7;
pub const CTX_CUT: u32 = 8;
pub const CTX_COPY: u32 = 9;
pub const CTX_PASTE: u32 = 10;
pub const CTX_RENAME: u32 = 11;
pub const CTX_REFRESH: u32 = 12;
pub const CTX_NEW_TEXT: u32 = 13;
pub const CTX_OPEN_TERMINAL: u32 = 14;
pub const CTX_SORT_NAME: u32 = 15;
pub const CTX_SORT_TYPE: u32 = 16;
pub const CTX_SORT_MOD: u32 = 17;
pub const CTX_SORT_SIZE: u32 = 18;
pub const CTX_TOGGLE_HIDDEN: u32 = 19;
pub const CTX_EMPTY_TRASH: u32 = 20;
pub const CTX_EJECT_DRIVE: u32 = 21;
pub const CTX_PROPERTIES: u32 = 22;
pub const CTX_OPEN_WITH: u32 = 23;
pub const CTX_OPEN_SETTINGS: u32 = 24;
pub const CTX_EXT_BASE: u32 = 10_000;

pub const TAG_NEW_DIR: u32 = 1;
pub const TAG_DELETE: u32 = 2;
pub const TAG_RUN_ADMIN: u32 = 3;
pub const TAG_EMPTY_TRASH: u32 = 4;
pub const TAG_PROPERTIES: u32 = 5;
pub const TAG_OPEN_WITH: u32 = 6;
pub const TAG_ADMIN_WARN: u32 = 7;

pub const MAX_TABS: usize = 32;
pub const TOOLBAR_H: i32 = 44;
pub const SIDEBAR_W: i32 = 176;
pub const FOOTER_H: i32 = 28;

pub struct InternalDrag {
    pub paths: Vec<String>,
    pub label: String,
    pub start_x: i32,
    pub start_y: i32,
    pub cur_x: i32,
    pub cur_y: i32,
    pub active: bool,
}


pub struct FmTab {
    pub cwd: String,
    pub back_stack: Vec<String>,
    pub fwd_stack: Vec<String>,
    pub selected: Option<usize>,
    pub scroll_offset: i32,
}

impl FmTab {
    pub fn new(cwd: String) -> Self {
        Self {
            cwd,
            back_stack: Vec::new(),
            fwd_stack: Vec::new(),
            selected: None,
            scroll_offset: 0,
        }
    }
}

#[derive(Clone)]
pub struct FileRow {
    pub entry: VfsEntry,
    pub type_label: String,
    pub mtime_str: String,
    pub mtime_key: u64,
    pub raw_size: u64,
    pub size_str: String,
    pub icon: IconId,
    pub is_cut: bool,
}

pub struct InlineRenameState {
    pub vis_idx: usize,
    pub orig_name: String,
    pub input: TextInput,
}

#[derive(Clone)]
pub struct SidebarPlace {
    pub label: String,
    pub path: String,
    pub icon: IconId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FmSettingsCat {
    Appearance,
    Files,
    Sorting,
    Shortcuts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupFolderMode {
    Last = 0,
    Home = 1,
    System = 2,
}

impl StartupFolderMode {
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Home,
            2 => Self::System,
            _ => Self::Last,
        }
    }

    pub fn idx(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone)]
pub struct FmPrefs {
    pub default_grid_view: bool,
    pub grid_tile_size: i32,
    pub table_row_height: i32,
    pub show_thumbnails: bool,
    pub show_hidden: bool,
    pub folders_first: bool,
    pub confirm_trash: bool,
    pub startup_mode: StartupFolderMode,
    pub default_sort_col: usize,
    pub default_sort_asc: bool,
    pub thumb_cache_limit: i32,
}

impl FmPrefs {
    pub fn defaults() -> Self {
        Self {
            default_grid_view: false,
            grid_tile_size: 128,
            table_row_height: 38,
            show_thumbnails: true,
            show_hidden: false,
            folders_first: true,
            confirm_trash: true,
            startup_mode: StartupFolderMode::Last,
            default_sort_col: 0,
            default_sort_asc: true,
            thumb_cache_limit: 24,
        }
    }

    pub fn load(cfg: &AppSettings) -> Self {
        let mut p = Self::defaults();
        p.default_grid_view = cfg.get_bool("default_grid_view", false);
        p.grid_tile_size = cfg.get_i32("grid_tile_size", 128).clamp(96, 200);
        p.table_row_height = cfg.get_i32("table_row_height", 38).clamp(28, 52);
        p.show_thumbnails = cfg.get_bool("show_thumbnails", true);
        p.show_hidden = cfg.get_bool("show_hidden", false);
        p.folders_first = cfg.get_bool("folders_first", true);
        p.confirm_trash = cfg.get_bool("confirm_trash", true);
        p.startup_mode =
            StartupFolderMode::from_idx(cfg.get_i32("startup_mode", 0).clamp(0, 2) as usize);
        p.default_sort_col = cfg.get_i32("default_sort_col", 0).clamp(0, 3) as usize;
        p.default_sort_asc = cfg.get_bool("default_sort_asc", true);
        p.thumb_cache_limit = cfg.get_i32("thumb_cache_limit", 24).clamp(8, 64);
        p
    }

    pub fn save(&self, cfg: &mut AppSettings) {
        cfg.set(
            "default_grid_view",
            if self.default_grid_view { "true" } else { "false" },
        );
        cfg.set("grid_tile_size", format!("{}", self.grid_tile_size.clamp(96, 200)));
        cfg.set(
            "table_row_height",
            format!("{}", self.table_row_height.clamp(28, 52)),
        );
        cfg.set(
            "show_thumbnails",
            if self.show_thumbnails { "true" } else { "false" },
        );
        cfg.set("show_hidden", if self.show_hidden { "true" } else { "false" });
        cfg.set(
            "folders_first",
            if self.folders_first { "true" } else { "false" },
        );
        cfg.set(
            "confirm_trash",
            if self.confirm_trash { "true" } else { "false" },
        );
        cfg.set("startup_mode", format!("{}", self.startup_mode.idx()));
        cfg.set("default_sort_col", format!("{}", self.default_sort_col.min(3)));
        cfg.set(
            "default_sort_asc",
            if self.default_sort_asc { "true" } else { "false" },
        );
        cfg.set(
            "thumb_cache_limit",
            format!("{}", self.thumb_cache_limit.clamp(8, 64)),
        );
        let _ = cfg.save();
    }
}

