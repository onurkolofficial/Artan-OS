use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    GRID = "desktop.grid",
    RENAME_INPUT = "desktop.rename_input",
}

#[inline]
pub fn cell(idx: usize) -> WidgetId {
    ui_id_indexed("desktop.cell", idx)
}
