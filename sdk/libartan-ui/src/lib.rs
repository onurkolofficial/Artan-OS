//! # Artan UI Ring 3 Application Runtime (`sdk/libartan-ui`)
//!
//! Connects standalone Ring 3 `.artapp` applications to the unified cross-ring
//! [`artan_ui`] framework (animation engine, theme tokens, vector icon pack, and
//! all modular components in `artan-ui/src/kit/`), providing SHM [`Canvas`]
//! rendering, [`ArtanWindow`] lifecycle management, and Client-Side Window Chrome ([`chrome`]).

#![no_std]

extern crate alloc;

pub mod app;
pub mod canvas;
pub mod chrome;
pub mod font8x16;
pub mod mvc;

/// Unified Artan UI modules shared identically with Ring 0 kernel UI.
pub use artan_ui::{animation, icons, id, keys, kit, view_tree};
pub use artan_ui::kit as widgets;

pub use app::{
    alt_held, ctrl_held, current_theme, modifiers_mask, shift_held, AppHandler, ArtanApp,
    ArtanWindow, Theme, WindowConfig,
};
pub use artan_ui::{
    blend_color_u8, compute_snap_flyout_bounds, compute_tooltip_rect, draw_button,
    draw_button_styled, draw_card, draw_checkbox, draw_checkbox_compact,
    draw_context_menu_animated, draw_dialog_scrim, draw_dialog_shell, draw_divider, draw_icon,
    draw_image_view, draw_label, draw_notification_card, draw_option_list, draw_option_row,
    draw_osd_pill, draw_outline_icon, draw_pixel_chevron, draw_progress_bar, draw_radio,
    draw_section_header, draw_segmented_control, draw_sidebar_footer_divider, draw_sidebar_item, draw_sidebar_item_styled, draw_sidebar_panel,
    draw_sidebar_panel_styled, draw_sidebar_section, draw_sidebar_section_styled, draw_slider,
    draw_snap_flyout, draw_snap_preview, draw_sort_triangle, draw_spinner, draw_stacked_bar,
    draw_subpage_nav_row, draw_tab_bar,
    draw_table_header, draw_table_row, draw_text_view, draw_tile, draw_toast_card, draw_toggle,
    draw_tooltip, hsv_to_rgb24, icon_from_name, interact_option_list, interact_tab_bar, lerp_i32, lerp_u8,
    modulate_alpha, option_list_height, option_list_row_rect, outline_icon_asset_name,
    rgb24_to_hsv, snap_flyout_tiles, tab_item_rect, BarSegment, Breadcrumb,
    BreadcrumbAction, BreadcrumbItem, Button, ButtonVariant, Checkbox, ColorPicker, ContextMenuRow,
    ContextMenuState, DialogTone, Divider, Easing, GridAction, GridItem, GridView,
    HoverTransition, IconId, Label, Layout, LayoutDirection, ListAction, ListItem, ListView,
    MenuEntry, ModalDialog, ModalKind, ModalResult, MouseInput, NoopCursorHost, NumberInput, OptionListItem,
    OptionRow, OsdKind, PointerEvent, RadioButton, RectTween, ScalarTween, ScrollState,
    SectionHeader, SegmentedControl, SelectBox, Sidebar, SidebarStyle, Slider, SnapTile, SnapZone,
    SortDirection, SplitOrientation, SplitPane, SubPage, SubPageAction, TabBar, TabStrip,
    TabStripAction, TabStripItem, TabStripLayout, TableAction,
    TableColSpec, TableColumn, TableRowData, TableView, TextAlign, TextBox, TextInput, TextTone,
    TextView, ThemeMode, Tile, ToastTone, ToggleSwitch, Tooltip, TooltipPlacement, UiContext,
    UiCursorHost, UiPainter, UiState, WidgetEvent, WidgetId, ARTAN_ACCENT_SWATCHES,
    BREADCRUMB_HEIGHT, BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT, BUTTON_HEIGHT_LARGE, CHECKBOX_HEIGHT,
    CONTEXT_MENU_ITEM_HEIGHT, CONTEXT_MENU_SEP_HEIGHT, LIST_ITEM_HEIGHT, NUMBER_INPUT_HEIGHT, OPTION_LIST_ROW_HEIGHT,
    OPTION_ROW_HEIGHT, OPTION_ROW_PADDING, OSD_HEIGHT, OSD_WIDTH, RADIO_HEIGHT, SEGMENTED_HEIGHT,
    SELECT_BOX_HEIGHT, SELECT_BOX_ITEM_HEIGHT, SIDEBAR_ITEM_HEIGHT, SIDEBAR_SECTION_HEIGHT, SIDEBAR_WIDTH,
    SLIDER_HEIGHT, SNAP_FLYOUT_H, SNAP_FLYOUT_W, SNAP_TILE_COUNT, SUBPAGE_HEADER_HEIGHT,
    TABLE_COMPACT_ROW_HEIGHT, TABLE_HEADER_HEIGHT, TABLE_ROW_HEIGHT, TAB_BAR_HEIGHT,
    TAB_STRIP_GAP, TAB_STRIP_MAX_W, TAB_STRIP_MIN_W, TILE_HEIGHT,
    TOGGLE_HEIGHT, TOOLTIP_DELAY_MS, TOOLTIP_PAD_X, TOOLTIP_PAD_Y, TOOLTIP_RADIUS,
};
pub use canvas::{clear_font_cache, Canvas, Color, Rect};
pub use chrome::{CsdAction, CsdState, DragRegionState, CSD_HEADER_H};
pub use mvc::{
    artan_ids, slot_id, ui_id, ui_id_indexed, AppRouter, CsdToolbarLayout, ElementNode, IntoUiId,
    SidebarDetailLayout, SplitWorkspaceLayout, TabWorkspaceLayout, ViewTree,
};
