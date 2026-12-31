//! # Artan Guide & UI Studio Semantic Widget IDs (`src/id.rs`)

use libartan_ui::artan_ids;

artan_ids! {
    // Unified 44px CSD Top Navigation Chrome
    TOP_BAR      = "uikit.top_bar",
    BTN_BACK     = "uikit.btn.back",
    BTN_FWD      = "uikit.btn.fwd",
    BTN_HOME     = "uikit.btn.home",
    TOP_SEARCH   = "uikit.top_search",

    // Home Welcome & Subpage Workspace
    HOME_HERO     = "uikit.home.hero",
    HOME_VIEWPORT = "uikit.home.viewport",
    SIDEBAR       = "uikit.sidebar",
    CONTENT       = "uikit.content",
    STATUS_BAR    = "uikit.status_bar",

    // Interactive Artan UI Studio Widgets
    BTN_PRIMARY  = "uikit.btn.primary",
    BTN_OPER     = "uikit.btn.oper",
    BTN_STD      = "uikit.btn.std",
    BTN_DANGER   = "uikit.btn.danger",
    BREADCRUMB   = "uikit.breadcrumb",
    TOG_GLASS    = "uikit.tog.glass",
    CHK_BLUR     = "uikit.chk.blur",
    RADIO_0      = "uikit.radio.0",
    RADIO_1      = "uikit.radio.1",
    RADIO_2      = "uikit.radio.2",
    SLIDER_DEMO  = "uikit.slider.demo",
    COLOR_PICKER = "uikit.color_picker",
    DLG_FILE     = "uikit.dlg.file",
    DLG_CONFIRM  = "uikit.dlg.confirm",
    DLG_MSG      = "uikit.dlg.msg",
    DLG_PW       = "uikit.dlg.pw",
}

// Dedicated contiguous widget ID bases (no collisions across dynamic cards & multi-part widgets)
pub const ID_HOME_CARD_BASE: u32 = 0x6200_0100;
pub const ID_SIDEBAR_ITEM_BASE: u32 = 0x6200_0200;
pub const ID_LAUNCH_APP_BASE: u32 = 0x6200_0300;
pub const ID_SEG_DEMO_BASE: u32 = 0x6200_0400;
pub const ID_NUM_DEMO_BASE: u32 = 0x6200_0500;
