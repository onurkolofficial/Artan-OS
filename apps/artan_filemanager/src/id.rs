//! # File Manager UI Element Identifiers (`src/id.rs`)

use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    TOP_BAR        = "fm.top_bar",
    ADMIN_BADGE    = "fm.admin_badge",
    TAB_STRIP      = "fm.tab_strip",
    TOOLBAR        = "fm.toolbar",
    BTN_BACK       = "fm.btn.back",
    BTN_FWD        = "fm.btn.fwd",
    BTN_UP         = "fm.btn.up",
    BTN_REFRESH    = "fm.btn.refresh",
    BTN_TABLE_VIEW = "fm.btn.table_view",
    BTN_GRID_VIEW  = "fm.btn.grid_view",
    BTN_MORE_MENU  = "fm.btn.more_menu",
    BTN_EMPTY_TRASH = "fm.btn.empty_trash",
    PATH_BAR       = "fm.path_bar",
    SEARCH_INPUT   = "fm.search_input",
    SIDEBAR        = "fm.sidebar",
    MAIN_PANE      = "fm.main_pane",
    GRID_VIEWPORT  = "fm.grid_viewport",
    FOOTER         = "fm.footer",

    SET_BACK           = "fm.set.back",
    SET_RESET          = "fm.set.reset",
    SET_CAT_APPEARANCE = "fm.set.cat.appearance",
    SET_CAT_FILES      = "fm.set.cat.files",
    SET_CAT_SORTING    = "fm.set.cat.sorting",
    SET_CAT_SHORTCUTS  = "fm.set.cat.shortcuts",
    SET_TOG_THUMBS     = "fm.set.tog.thumbs",
    SET_TOG_HIDDEN     = "fm.set.tog.hidden",
    SET_TOG_DIRS_FIRST = "fm.set.tog.dirs_first",
    SET_TOG_CONFIRM_TRASH = "fm.set.tog.confirm_trash",
    SET_BTN_CLEAR_CACHE = "fm.set.btn.clear_cache",
}

/// Contiguous WidgetId bases for SegmentedControl and NumberInput widgets inside Settings.
pub const SEG_VIEW_MODE_BASE: u32 = 0x5C00_0100;
pub const NUM_GRID_TILE_BASE: u32 = 0x5C00_0200;
pub const NUM_ROW_HEIGHT_BASE: u32 = 0x5C00_0300;
pub const SEG_STARTUP_BASE: u32 = 0x5C00_0400;
pub const SEG_SORT_COL_BASE: u32 = 0x5C00_0500;
pub const SEG_SORT_DIR_BASE: u32 = 0x5C00_0600;
pub const NUM_CACHE_LIMIT_BASE: u32 = 0x5C00_0700;

#[inline]
pub const fn place_id(idx: usize) -> WidgetId {
    ui_id_indexed("fm.side.place", idx)
}

#[inline]
pub const fn drive_id(idx: usize) -> WidgetId {
    ui_id_indexed("fm.side.drive", idx)
}

#[inline]
pub const fn system_id(idx: usize) -> WidgetId {
    ui_id_indexed("fm.side.system", idx)
}
