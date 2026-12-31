//! # Archive Manager Stable Semantic Widget IDs (`src/id.rs`)

use libartan_ui::artan_ids;

artan_ids! {
    // CSD Header
    TOP_BAR            = "archive.top_bar",
    BTN_HDR_UNLOCK     = "archive.hdr.unlock",
    BTN_HDR_SETTINGS   = "archive.hdr.settings",

    // Action Toolbar
    TOOLBAR            = "archive.toolbar",
    BTN_OPEN           = "archive.btn.open",
    BTN_NEW_ARCHIVE    = "archive.btn.new",
    BTN_EXTRACT_ALL    = "archive.btn.extract_all",
    BTN_EXTRACT_ONE    = "archive.btn.extract_one",
    BTN_TEST           = "archive.btn.test",
    BTN_VIEW_MODE      = "archive.btn.view_mode",
    FILTER_INPUT       = "archive.filter_input",

    // Virtual Folder Breadcrumb Sub-bar
    SUB_BAR            = "archive.sub_bar",
    BTN_UP_DIR         = "archive.btn.up_dir",
    ARCHIVE_BREADCRUMB = "archive.breadcrumb",

    // Welcome / Empty State
    WELCOME_CARD       = "archive.welcome.card",
    WELCOME_OPEN       = "archive.welcome.open",
    WELCOME_CREATE     = "archive.welcome.create",

    // Open Archive Workspace
    INFO_SIDEBAR       = "archive.info_sidebar",
    BTN_SIDE_UNLOCK    = "archive.sidebar.unlock",
    MAIN_TABLE         = "archive.table",
    PREVIEW_PANE       = "archive.preview",
    STATUS_BAR         = "archive.status_bar",

    // Categorized In-App Settings
    SET_BACK           = "archive.set.back",
    SET_RESET          = "archive.set.reset",
    SET_CAT_GENERAL    = "archive.set.cat_general",
    SET_CAT_COMPRESSION = "archive.set.cat_compression",
    SET_CAT_SHORTCUTS  = "archive.set.cat_shortcuts",
    SET_TOG_AUTO_OPEN  = "archive.set.tog_auto_open",
    SET_TOG_PREVIEW    = "archive.set.tog_preview",
    SET_TOG_KEEP_PATHS = "archive.set.tog_keep_paths",
}

// Dedicated contiguous widget ID ranges for SegmentedControl & NumberInput widgets
pub const SEG_BROWSE_MODE_BASE: u32 = 0x5E00_0100;
pub const NUM_ROW_HEIGHT_BASE: u32 = 0x5E00_0200;
pub const SEG_DEF_FMT_BASE: u32 = 0x5E00_0300;
pub const SEG_ZIP_COMP_BASE: u32 = 0x5E00_0400;
pub const SEG_ZIP_CIPHER_BASE: u32 = 0x5E00_0500;
