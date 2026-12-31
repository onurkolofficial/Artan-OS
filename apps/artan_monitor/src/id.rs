//! # System Monitor UI Element Identifiers (`src/id.rs`)

use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    TOP_BAR              = "monitor.top_bar",
    SIDEBAR              = "monitor.sidebar",
    SIDE_SETTINGS        = "monitor.side.settings",
    CONTENT              = "monitor.content",
    PROC_FILTER          = "monitor.proc.filter",
    TAB_TABLE            = "monitor.tab.table",
    STARTUP_LIST         = "monitor.startup.list",
    BTN_NEW_TASK         = "monitor.btn.new_task",
    BTN_END_TASK         = "monitor.btn.end_task",
    BTN_END_APP          = "monitor.btn.end_app",
    BTN_APP_REFRESH      = "monitor.btn.app_refresh",
    BTN_SVC_START        = "monitor.btn.svc_start",
    BTN_SVC_STOP         = "monitor.btn.svc_stop",
    BTN_SVC_RESTART      = "monitor.btn.svc_restart",
    BTN_SVC_REFRESH      = "monitor.btn.svc_refresh",
    BTN_STARTUP_TOGGLE   = "monitor.btn.startup_toggle",
    BTN_STARTUP_REFRESH  = "monitor.btn.startup_refresh",

    SET_BACK             = "monitor.set.back",
    SET_RESET            = "monitor.set.reset",
    SET_CAT_GENERAL      = "monitor.set.cat.general",
    SET_CAT_APPEARANCE   = "monitor.set.cat.appearance",
    SET_CAT_SHORTCUTS    = "monitor.set.cat.shortcuts",
    SET_TOG_TOPBAR_PILLS = "monitor.set.tog.topbar_pills",
    SET_TOG_KERNEL_TASKS = "monitor.set.tog.kernel_tasks",
    SET_TOG_SVC_TASKS    = "monitor.set.tog.svc_tasks",
    SET_TOG_CHART_GRID   = "monitor.set.tog.chart_grid",
    SET_BTN_OPEN_SYS_SET = "monitor.set.btn.open_sys_set",
}

/// Contiguous WidgetId bases for NumberInput and SegmentedControl widgets inside Monitor Settings.
pub const NUM_REFRESH_MS_BASE: u32 = 0x5D00_0100;
pub const SEG_START_TAB_BASE: u32 = 0x5D00_0200;
pub const NUM_ROW_HEIGHT_BASE: u32 = 0x5D00_0300;

#[inline]
pub const fn side_tab(idx: usize) -> WidgetId {
    ui_id_indexed("monitor.side.tab", idx)
}
