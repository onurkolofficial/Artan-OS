//! # File Manager UI Element Identifiers (`src/id.rs`)

use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    TOP_BAR        = "fm.top_bar",
    TOOLBAR        = "fm.toolbar",
    BTN_BACK       = "fm.btn.back",
    BTN_FWD        = "fm.btn.fwd",
    BTN_UP         = "fm.btn.up",
    BTN_REFRESH    = "fm.btn.refresh",
    BTN_TABLE_VIEW = "fm.btn.table_view",
    BTN_GRID_VIEW  = "fm.btn.grid_view",
    BTN_MORE_MENU  = "fm.btn.more_menu",
    BTN_EMPTY_TRASH = "fm.btn.empty_trash",
    BTN_TAB_NEW    = "fm.btn.tab_new",
    PATH_BAR       = "fm.path_bar",
    SEARCH_INPUT   = "fm.search_input",
    SIDEBAR        = "fm.sidebar",
    MAIN_PANE      = "fm.main_pane",
    GRID_VIEWPORT  = "fm.grid_viewport",
    FOOTER         = "fm.footer",
}

#[inline]
pub const fn tab_id(idx: usize) -> WidgetId {
    ui_id_indexed("fm.tab", idx)
}

#[inline]
pub const fn tab_close_id(idx: usize) -> WidgetId {
    ui_id_indexed("fm.tab.close", idx)
}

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
