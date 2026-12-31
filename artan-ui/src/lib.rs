//! # Artan UI — Unified Cross-Ring Component & Design Framework (`artan-ui`)
//!
//! Pure-integer `#![no_std]` + `alloc` UI framework (zero syscalls, zero floats)
//! shared directly by:
//! - **Ring 0 Kernel (`kernel/src/ui`):** System shell features built with Artan UI
//!   (`LockScreen`, `StartMenu`, `QuickSettings`, `DialogManager`, `NotificationCenter`,
//!   `ContextMenu`, `SnapFlyout`, `TaskSwitcher`, `DockPreview`) via `bridge.rs`.
//! - **Ring 3 SDK (`sdk/libartan-ui`):** All standalone `.artapp` applications.

#![no_std]

extern crate alloc;

pub mod animation;
pub mod color;
pub mod icons;
pub mod id;
pub mod keys;
pub mod kit;
pub mod painter;
pub mod runtime;
pub mod state;
pub mod view_tree;

pub use animation::{
    blend_color_u8, lerp_i32, lerp_u8, modulate_alpha, scaled_centered_rect, Easing,
    HoverTransition, RectTween, ScalarTween, Q16_ONE,
};
pub use color::{Color, Rect, Theme, ThemeMode};
pub use icons::{
    draw_icon, draw_outline_icon, icon_asset_spec, icon_from_name, outline_icon_asset_name, IconId,
};
pub use id::{ui_id, ui_id_indexed, IntoUiId};
pub use kit::{
    compute_snap_flyout_bounds, compute_tooltip_rect, draw_button, draw_button_styled, draw_card,
    draw_checkbox, draw_checkbox_compact, draw_context_menu_animated, draw_dialog_scrim,
    draw_dialog_shell, draw_divider, draw_image_view, draw_label, draw_notification_card,
    draw_option_list, draw_option_row, draw_osd_pill, draw_pixel_chevron, draw_progress_bar,
    draw_radio, draw_section_header, draw_segmented_control, draw_sidebar_footer_divider,
    draw_sidebar_item, draw_sidebar_item_styled, draw_sidebar_panel, draw_sidebar_panel_styled,
    draw_sidebar_section, draw_sidebar_section_styled, draw_slider, draw_snap_flyout,
    draw_snap_preview, draw_sort_triangle, draw_spinner, draw_stacked_bar, draw_subpage_nav_row,
    draw_tab_bar, draw_table_header,
    draw_table_row, draw_text_view, draw_tile, draw_toast_card, draw_toggle, draw_tooltip,
    hsv_to_rgb24, interact_option_list, interact_tab_bar, option_list_height,
    option_list_row_rect, rgb24_to_hsv, snap_flyout_tiles, tab_item_rect, BarSegment, Breadcrumb,
    BreadcrumbAction, BreadcrumbItem, Button, ButtonVariant, Checkbox, ColorPicker, ContextMenuRow,
    ContextMenuState, DialogTone, Divider, GridAction, GridItem, GridView, Label, Layout,
    LayoutDirection, ListAction, ListItem, ListView, MenuEntry, ModalDialog, ModalKind,
    ModalResult, NumberInput, OptionListItem, OptionRow, OsdKind, RadioButton, ScrollState, SectionHeader,
    SegmentedControl, SelectBox, Sidebar, SidebarStyle, Slider, SnapTile, SnapZone, SortDirection,
    SplitOrientation, SplitPane, SubPage, SubPageAction, TabBar, TabStrip, TabStripAction,
    TabStripItem, TabStripLayout, TableAction, TableColSpec,
    TableColumn, TableRowData, TableView, TextBox, TextInput, TextView, Tile, ToastTone,
    ToggleSwitch, Tooltip, TooltipPlacement, ARTAN_ACCENT_SWATCHES, BREADCRUMB_HEIGHT,
    BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT, BUTTON_HEIGHT_LARGE, CHECKBOX_HEIGHT,
    CONTEXT_MENU_ITEM_HEIGHT, CONTEXT_MENU_SEP_HEIGHT, LIST_ITEM_HEIGHT, NUMBER_INPUT_HEIGHT, OPTION_LIST_ROW_HEIGHT,
    OPTION_ROW_HEIGHT, OPTION_ROW_PADDING, OSD_HEIGHT, OSD_WIDTH, RADIO_HEIGHT, SEGMENTED_HEIGHT,
    SELECT_BOX_HEIGHT, SELECT_BOX_ITEM_HEIGHT,
    SIDEBAR_ITEM_HEIGHT, SIDEBAR_SECTION_HEIGHT, SIDEBAR_WIDTH, SLIDER_HEIGHT, SNAP_FLYOUT_H,
    SNAP_FLYOUT_W, SNAP_TILE_COUNT, SUBPAGE_HEADER_HEIGHT, TABLE_COMPACT_ROW_HEIGHT,
    TABLE_HEADER_HEIGHT, TABLE_ROW_HEIGHT, TAB_BAR_HEIGHT, TAB_STRIP_GAP, TAB_STRIP_MAX_W,
    TAB_STRIP_MIN_W, TILE_HEIGHT, TOGGLE_HEIGHT,
    TOOLTIP_DELAY_MS, TOOLTIP_PAD_X, TOOLTIP_PAD_Y, TOOLTIP_RADIUS,
};
pub use painter::{NoopCursorHost, UiCursorHost, UiPainter};
pub use runtime::{register_runtime, UiRuntime};
pub use state::{
    MouseInput, PointerEvent, TextAlign, TextTone, UiContext, UiState, WidgetEvent, WidgetId,
};
pub use view_tree::{AppRouter, ElementNode, ViewTree};
