use libartan_ui::artan_ids;

artan_ids! {
    TOP_BAR            = "term.top_bar",
    ADMIN_BADGE        = "term.admin_badge",
    TAB_STRIP          = "term.tab_strip",
    BTN_SETTINGS       = "term.btn.settings",
    BTN_CLEAR          = "term.btn.clear",
    TERM_AREA          = "term.area",
    SET_BACK           = "term.set.back",
    SET_RESET          = "term.set.reset",
    SET_CAT_APPEARANCE = "term.set.cat.appearance",
    SET_CAT_BEHAVIOR   = "term.set.cat.behavior",
    SET_CAT_COLORS     = "term.set.cat.colors",
    SET_CURSOR_BLINK   = "term.set.cursor_blink",
    SET_COPY_ON_SEL    = "term.set.copy_on_sel",
    SET_AUTO_SCROLL    = "term.set.auto_scroll",
    SET_CLEAR_HIST     = "term.set.clear_hist",
    SET_PRESET_0       = "term.set.preset.0",
    SET_PRESET_1       = "term.set.preset.1",
    SET_PRESET_2       = "term.set.preset.2",
    SET_PRESET_3       = "term.set.preset.3",
    SET_PRESET_4       = "term.set.preset.4",
    SET_PRESET_5       = "term.set.preset.5",
    SET_COL_TEXT       = "term.set.col.text",
    SET_COL_PROMPT     = "term.set.col.prompt",
    SET_COL_ADMIN      = "term.set.col.admin",
    SET_COL_SEL        = "term.set.col.sel",
    SET_COL_BG         = "term.set.col.bg",
}

/// Dedicated contiguous WidgetId bases for NumberInput and SegmentedControl widgets.
pub const NUM_FONT_BASE: u32 = 0x5B00_0100;
pub const NUM_SCROLLBACK_BASE: u32 = 0x5B00_0200;
pub const SEG_CURSOR_BASE: u32 = 0x5B00_0300;
pub const SEG_PATH_BASE: u32 = 0x5B00_0400;
pub const SEG_OPACITY_BASE: u32 = 0x5B00_0500;
