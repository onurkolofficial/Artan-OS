//! # Calculator UI Element Identifiers (`src/id.rs`)

use libartan_ui::{artan_ids, ui_id_indexed, WidgetId};

artan_ids! {
    HEADER            = "calc.header",
    MODE_SEG          = "calc.mode_seg",
    BTN_HISTORY       = "calc.btn_history",
    DISPLAY_CARD      = "calc.display_card",
    MEM_STRIP         = "calc.mem_strip",
    KEYPAD_GRID       = "calc.keypad_grid",
    HISTORY_DRAWER    = "calc.history_drawer",
    BTN_HIST_BACK     = "calc.btn_hist_back",
    BTN_CLEAR_HISTORY = "calc.btn_clear_history",

    MEM_MC            = "calc.mem.mc",
    MEM_MR            = "calc.mem.mr",
    MEM_ADD           = "calc.mem.add",
    MEM_SUB           = "calc.mem.sub",
    BTN_ANGLE_MODE    = "calc.mem.angle",

    // Standard keypad keys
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

    // Advanced / Scientific keys
    KEY_SIN           = "calc.key.sin",
    KEY_COS           = "calc.key.cos",
    KEY_TAN           = "calc.key.tan",
    KEY_PI            = "calc.key.pi",
    KEY_E             = "calc.key.e",
    KEY_POW           = "calc.key.pow",
    KEY_LOG           = "calc.key.log",
    KEY_LN            = "calc.key.ln",
    KEY_FACT          = "calc.key.fact",
    KEY_ABS           = "calc.key.abs",
    KEY_POW10         = "calc.key.pow10",
    KEY_MOD           = "calc.key.mod",
}

pub const ID_MODE_SEG_BASE: WidgetId = 0x6300_0100;

#[inline]
pub const fn history_item(idx: usize) -> WidgetId {
    ui_id_indexed("calc.history.item", idx)
}
