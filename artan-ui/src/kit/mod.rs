//! # Unified Artan UI Component Kit (`artan-ui/src/kit/mod.rs`)
//!
//! Single source of truth for Artan UI components shared across both Ring 0
//! kernel desktop overlays and all Ring 3 `.artapp` applications.

pub mod button;
pub mod card;
pub mod category_card;
pub mod contextmenu;
pub mod dialog;
pub mod imageview;
pub mod label;
pub mod layout;
pub mod listview;
pub mod modal;
pub mod progressbar;
pub mod scrollview;
pub mod segmented;
pub mod settingrow;
pub mod sidebar;
pub mod snapflyout;
pub mod tabbar;
pub mod tableview;
pub mod textbox;
pub mod textinput;
pub mod textview;
pub mod toast;
pub mod toggle;

pub use button::{
    draw_button, draw_button_styled, Button, ButtonVariant, BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT,
    BUTTON_HEIGHT_LARGE,
};
pub use card::{draw_card, draw_divider, Divider};
pub use category_card::{draw_category_card, CategoryCard, CATEGORY_CARD_HEIGHT};
pub use contextmenu::{draw_context_menu_animated, ContextMenuRow, ContextMenuState, MenuEntry};
pub use dialog::{draw_dialog_scrim, draw_dialog_shell, DialogTone};
pub use imageview::draw_image_view;
pub use label::{draw_label, Label};
pub use layout::{Layout, LayoutDirection};
pub use listview::{ListAction, ListItem, ListView, LIST_ITEM_HEIGHT};
pub use modal::{ModalDialog, ModalKind, ModalResult};
pub use progressbar::draw_progress_bar;
pub use scrollview::ScrollState;
pub use segmented::{draw_segmented_control, SegmentedControl, SEGMENTED_HEIGHT};
pub use settingrow::{
    draw_section_header, draw_setting_row, SectionHeader, SettingRow,
    SETTING_ROW_HEIGHT, SETTING_ROW_PADDING,
};
pub use sidebar::{
    draw_sidebar_item, draw_sidebar_panel, draw_sidebar_section, Sidebar,
    SIDEBAR_ITEM_HEIGHT, SIDEBAR_SECTION_HEIGHT, SIDEBAR_WIDTH,
};
pub use snapflyout::{
    compute_snap_flyout_bounds, draw_snap_flyout, draw_snap_preview, snap_flyout_tiles, SnapTile,
    SnapZone, SNAP_FLYOUT_H, SNAP_FLYOUT_W, SNAP_TILE_COUNT,
};
pub use tabbar::{draw_tab_bar, interact_tab_bar, tab_item_rect, TabBar, TAB_BAR_HEIGHT};
pub use tableview::{draw_table_header, draw_table_row, TableColumn, TABLE_ROW_HEIGHT};
pub use textbox::TextBox;
pub use textinput::TextInput;
pub use textview::{draw_text_view, TextView};
pub use toast::{draw_notification_card, draw_toast_card, ToastTone};
pub use toggle::{draw_toggle, ToggleSwitch, TOGGLE_HEIGHT};
