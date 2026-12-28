//! # System Monitor UI Element Identifiers (`src/id.rs`)

use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    TOP_BAR             = "monitor.top_bar",
    SIDEBAR             = "monitor.sidebar",
    SIDE_SETTINGS       = "monitor.side.settings",
    CONTENT             = "monitor.content",
    PROC_FILTER         = "monitor.proc.filter",
    TAB_TABLE           = "monitor.tab.table",
    STARTUP_LIST        = "monitor.startup.list",
    BTN_END_TASK        = "monitor.btn.end_task",
    BTN_END_APP         = "monitor.btn.end_app",
    BTN_APP_REFRESH     = "monitor.btn.app_refresh",
    BTN_SVC_START       = "monitor.btn.svc_start",
    BTN_SVC_STOP        = "monitor.btn.svc_stop",
    BTN_SVC_RESTART     = "monitor.btn.svc_restart",
    BTN_SVC_REFRESH     = "monitor.btn.svc_refresh",
    BTN_STARTUP_TOGGLE  = "monitor.btn.startup_toggle",
    BTN_STARTUP_REFRESH = "monitor.btn.startup_refresh",
}

#[inline]
pub const fn side_tab(idx: usize) -> WidgetId {
    ui_id_indexed("monitor.side.tab", idx)
}
