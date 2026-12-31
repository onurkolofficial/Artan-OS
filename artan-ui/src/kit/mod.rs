//! # Unified Artan UI Component Kit (`artan-ui/src/kit/mod.rs`)
//!
//! Single source of truth for Artan UI components shared across both Ring 0
//! kernel desktop overlays and all Ring 3 `.artapp` applications.

pub mod breadcrumb;
pub mod button;
pub mod card;
pub mod checkbox;
pub mod colorpicker;
pub mod contextmenu;
pub mod dialog;
pub mod gridview;
pub mod imageview;
pub mod label;
pub mod layout;
pub mod listview;
pub mod modal;
pub mod number_input;
pub mod option_list;
pub mod option_row;
pub mod osd;
pub mod progressbar;
pub mod radio;
pub mod scrollview;
pub mod segmented;
pub mod selectbox;
pub mod sidebar;
pub mod slider;
pub mod snapflyout;
pub mod spinner;
pub mod splitpane;
pub mod stackedbar;
pub mod subpage;
pub mod tabbar;
pub mod tabstrip;
pub mod tableview;
pub mod textbox;
pub mod textinput;
pub mod textview;
pub mod tile;
pub mod toast;
pub mod toggle;
pub mod tooltip;

pub use breadcrumb::{Breadcrumb, BreadcrumbAction, BreadcrumbItem, BREADCRUMB_HEIGHT};
pub use button::{
    draw_button, draw_button_styled, Button, ButtonVariant, BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT,
    BUTTON_HEIGHT_LARGE,
};
pub use card::{draw_card, draw_divider, Divider};
pub use checkbox::{draw_checkbox, draw_checkbox_compact, Checkbox, CHECKBOX_HEIGHT};
pub use colorpicker::{hsv_to_rgb24, rgb24_to_hsv, ColorPicker, ARTAN_ACCENT_SWATCHES};
pub use contextmenu::{
    draw_context_menu_animated, ContextMenuRow, ContextMenuState, MenuEntry,
    CONTEXT_MENU_ITEM_HEIGHT, CONTEXT_MENU_SEP_HEIGHT,
};
pub use dialog::{draw_dialog_scrim, draw_dialog_shell, DialogTone};
pub use gridview::{GridAction, GridItem, GridView};
pub use imageview::draw_image_view;
pub use label::{draw_label, Label};
pub use layout::{Layout, LayoutDirection};
pub use listview::{ListAction, ListItem, ListView, LIST_ITEM_HEIGHT};
pub use modal::{ModalDialog, ModalKind, ModalResult};
pub use number_input::{NumberInput, NUMBER_INPUT_HEIGHT};
pub use option_list::{
    draw_option_list, interact_option_list, option_list_height, option_list_row_rect,
    OptionListItem, OPTION_LIST_ROW_HEIGHT,
};
pub use option_row::{
    draw_option_row, draw_section_header, OptionRow, SectionHeader, OPTION_ROW_HEIGHT,
    OPTION_ROW_PADDING,
};
pub use osd::{draw_osd_pill, OsdKind, OSD_HEIGHT, OSD_WIDTH};
pub use progressbar::draw_progress_bar;
pub use radio::{draw_radio, RadioButton, RADIO_HEIGHT};
pub use scrollview::ScrollState;
pub use segmented::{draw_segmented_control, SegmentedControl, SEGMENTED_HEIGHT};
pub use selectbox::{SelectBox, SELECT_BOX_HEIGHT, SELECT_BOX_ITEM_HEIGHT};
pub use sidebar::{
    draw_sidebar_footer_divider, draw_sidebar_item, draw_sidebar_item_styled, draw_sidebar_panel,
    draw_sidebar_panel_styled, draw_sidebar_section, draw_sidebar_section_styled, Sidebar,
    SidebarStyle, SIDEBAR_ITEM_HEIGHT, SIDEBAR_SECTION_HEIGHT, SIDEBAR_WIDTH,
};
pub use slider::{draw_slider, Slider, SLIDER_HEIGHT};
pub use snapflyout::{
    compute_snap_flyout_bounds, draw_snap_flyout, draw_snap_preview, snap_flyout_tiles, SnapTile,
    SnapZone, SNAP_FLYOUT_H, SNAP_FLYOUT_W, SNAP_TILE_COUNT,
};
pub use spinner::draw_spinner;
pub use splitpane::{SplitOrientation, SplitPane};
pub use stackedbar::{draw_stacked_bar, BarSegment};
pub use subpage::{
    draw_pixel_chevron, draw_subpage_nav_row, SubPage, SubPageAction, SUBPAGE_HEADER_HEIGHT,
};
pub use tabbar::{draw_tab_bar, interact_tab_bar, tab_item_rect, TabBar, TAB_BAR_HEIGHT};
pub use tabstrip::{
    TabStrip, TabStripAction, TabStripItem, TabStripLayout, TAB_STRIP_GAP, TAB_STRIP_MAX_W,
    TAB_STRIP_MIN_W,
};
pub use tableview::{
    draw_sort_triangle, draw_table_header, draw_table_row, SortDirection, TableAction,
    TableColSpec, TableColumn, TableRowData, TableView, TABLE_COMPACT_ROW_HEIGHT,
    TABLE_HEADER_HEIGHT, TABLE_ROW_HEIGHT,
};
pub use textbox::TextBox;
pub use textinput::TextInput;
pub use textview::{draw_text_view, TextView};
pub use tile::{draw_tile, Tile, TILE_HEIGHT};
pub use toast::{draw_notification_card, draw_toast_card, ToastTone};
pub use toggle::{draw_toggle, ToggleSwitch, TOGGLE_HEIGHT};
pub use tooltip::{
    compute_tooltip_rect, draw_tooltip, Tooltip, TooltipPlacement, TOOLTIP_DELAY_MS,
    TOOLTIP_PAD_X, TOOLTIP_PAD_Y, TOOLTIP_RADIUS,
};
