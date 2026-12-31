//! # Compile-Time UI Identifiers (`apps/artan_store/src/id.rs`)

use libartan_ui::{artan_ids, WidgetId};

artan_ids! {
    TOP_BAR        = "top_bar",
    DEV_BADGE      = "dev_badge",
    SIDEBAR        = "sidebar",
    SIDE_DISCOVER  = "side_discover",
    SIDE_INSTALLED = "side_installed",
    SIDE_DEVS      = "side_devs",
    SIDE_STUDIO    = "side_studio",
    SIDE_SETTINGS  = "side_settings",
    CONTENT        = "content",
    SEARCH_INPUT   = "search_input",
    BTN_REFRESH    = "btn_refresh",
    VIEWPORT       = "viewport",
    FOOTER         = "footer",
}

pub const fn side_tab(idx: usize) -> WidgetId {
    match idx {
        0 => SIDE_DISCOVER,
        1 => SIDE_INSTALLED,
        2 => SIDE_DEVS,
        3 => SIDE_STUDIO,
        _ => SIDE_SETTINGS,
    }
}
