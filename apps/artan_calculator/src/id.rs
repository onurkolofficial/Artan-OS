//! # Calculator UI Element Identifiers (`src/id.rs`)

use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    HEADER            = "calc.header",
    BTN_HISTORY       = "calc.btn_history",
    DISPLAY_CARD      = "calc.display_card",
    MEM_STRIP         = "calc.mem_strip",
    KEYPAD_GRID       = "calc.keypad_grid",
    HISTORY_DRAWER    = "calc.history_drawer",
    BTN_CLEAR_HISTORY = "calc.btn_clear_history",

    MEM_MC            = "calc.mem.mc",
    MEM_MR            = "calc.mem.mr",
    MEM_ADD           = "calc.mem.add",
    MEM_SUB           = "calc.mem.sub",

    KEY_PERCENT       = "calc.key.percent",
    KEY_CE            = "calc.key.ce",
    KEY_C             = "calc.key.c",
    KEY_BACKSPACE     = "calc.key.backspace",
    KEY_RECIP         = "calc.key.recip",
    KEY_SQR           = "calc.key.sqr",
    KEY_SQRT          = "calc.key.sqrt",
    KEY_DIV           = "calc.key.div",
    KEY_7             = "calc.key.7",
    KEY_8             = "calc.key.8",
    KEY_9             = "calc.key.9",
    KEY_MUL           = "calc.key.mul",
    KEY_4             = "calc.key.4",
    KEY_5             = "calc.key.5",
    KEY_6             = "calc.key.6",
    KEY_SUB           = "calc.key.sub",
    KEY_1             = "calc.key.1",
    KEY_2             = "calc.key.2",
    KEY_3             = "calc.key.3",
    KEY_ADD           = "calc.key.add",
    KEY_SIGN          = "calc.key.sign",
    KEY_0             = "calc.key.0",
    KEY_DOT           = "calc.key.dot",
    KEY_EQ            = "calc.key.eq",
}

#[inline]
pub const fn history_item(idx: usize) -> WidgetId {
    ui_id_indexed("calc.history.item", idx)
}
