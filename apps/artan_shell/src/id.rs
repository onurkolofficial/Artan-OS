use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    TOP_BAR = "shell.top_bar",
    BOTTOM_BAR = "shell.bottom_bar",
    BRAND = "shell.brand",
    WS_CAPSULE = "shell.ws_capsule",
    CLOCK = "shell.clock",
    TRAY = "shell.tray",
    BELL = "shell.bell",
    FILE_OPS_BTN = "shell.file_ops_btn",
}

#[inline]
pub fn dock_slot(idx: usize) -> WidgetId {
    ui_id_indexed("shell.dock", idx)
}
