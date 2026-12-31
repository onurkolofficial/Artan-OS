//! # Notepad UI Element Identifiers (`src/id.rs`)

use libartan_ui::artan_ids;

artan_ids! {
    HEADER          = "notepad.header",
    TAB_STRIP       = "notepad.tab_strip",
    BTN_MENU_FILE   = "notepad.menu.file",
    BTN_MENU_EDIT   = "notepad.menu.edit",
    BTN_RICH_TOGGLE = "notepad.btn.rich_toggle",
    BTN_FORMAT_BAR  = "notepad.btn.format_bar",
    BTN_FIND        = "notepad.btn.find",
    BTN_SETTINGS    = "notepad.btn.settings",

    FORMAT_BAR      = "notepad.format_bar",
    FMT_BOLD        = "notepad.fmt.bold",
    FMT_ITALIC      = "notepad.fmt.italic",
    FMT_UNDERLINE   = "notepad.fmt.underline",
    FMT_STRIKE      = "notepad.fmt.strike",
    FMT_HEADING     = "notepad.fmt.heading",
    FMT_LINK        = "notepad.fmt.link",
    FMT_ALIGN_L     = "notepad.fmt.align_l",
    FMT_ALIGN_C     = "notepad.fmt.align_c",
    FMT_ALIGN_R     = "notepad.fmt.align_r",
    FMT_BULLET      = "notepad.fmt.bullet",
    FMT_NUMBERED    = "notepad.fmt.numbered",
    FMT_CHECKLIST   = "notepad.fmt.checklist",
    FMT_CODE        = "notepad.fmt.code",
    FMT_RICH_PILL   = "notepad.fmt.rich_pill",
    FMT_MD_PREVIEW  = "notepad.fmt.md_preview",

    FIND_BAR        = "notepad.find_bar",
    INPUT_FIND      = "notepad.input.find",
    INPUT_REPLACE   = "notepad.input.replace",
    BTN_FIND_PREV   = "notepad.btn.find_prev",
    BTN_FIND_NEXT   = "notepad.btn.find_next",
    BTN_REPLACE_ONE = "notepad.btn.replace_one",
    BTN_REPLACE_ALL = "notepad.btn.replace_all",
    CHK_CASE        = "notepad.chk.case",
    BTN_FIND_CLOSE  = "notepad.btn.find_close",

    SETTINGS_PANEL     = "notepad.settings.panel",
    SETTINGS_SIDEBAR   = "notepad.settings.sidebar",
    SET_CAT_APPEARANCE = "notepad.settings.cat.appearance",
    SET_CAT_FORMAT     = "notepad.settings.cat.format",
    SET_CAT_EDITOR     = "notepad.settings.cat.editor",
    SET_CAT_SHORTCUTS  = "notepad.settings.cat.shortcuts",
    SET_BACK_BTN       = "notepad.settings.back",
    SET_TOG_LINE_NUMS  = "notepad.settings.tog.line_nums",
    SET_TOG_WORD_WRAP  = "notepad.settings.tog.word_wrap",
    SET_TOG_STATUS_BAR = "notepad.settings.tog.status_bar",
    SET_TOG_FMT_BAR    = "notepad.settings.tog.fmt_bar",
    SET_TOG_RICH_RENDER = "notepad.settings.tog.rich_render",
    SET_TOG_MD_PREVIEW = "notepad.settings.tog.md_preview",
    SET_TOG_CASE_SENS  = "notepad.settings.tog.case_sens",
    SET_TOG_AUTO_INDENT = "notepad.settings.tog.auto_indent",

    EDITOR_AREA     = "notepad.editor_area",
    STATUS_BAR      = "notepad.status_bar",
}

/// Contiguous WidgetId bases for SegmentedControl and NumberInput widgets inside Settings.
pub const SEG_ALIGN_BASE: u32 = 0x5A00_0200;
pub const NUM_FONT_SIZE_BASE: u32 = 0x5A00_0400;
pub const NUM_TAB_SIZE_BASE: u32 = 0x5A00_0500;
