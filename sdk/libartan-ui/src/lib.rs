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

/// Unified Artan UI modules shared identically with Ring 0 kernel UI.
pub use artan_ui::{animation, icons, keys, kit};
pub use artan_ui::kit as widgets;

pub use app::{current_theme, AppHandler, ArtanApp, ArtanWindow, Theme, WindowConfig};
pub use artan_ui::{
    blend_color_u8, compute_snap_flyout_bounds, draw_button, draw_button_styled, draw_card,
    draw_context_menu_animated, draw_dialog_scrim, draw_dialog_shell, draw_divider, draw_icon,
    draw_image_view, draw_label, draw_notification_card, draw_option_row, draw_progress_bar,
    draw_section_header, draw_segmented_control, draw_sidebar_item, draw_sidebar_panel,
    draw_sidebar_section, draw_slider, draw_snap_flyout, draw_snap_preview, draw_tab_bar,
    draw_table_header, draw_table_row, draw_text_view, draw_tile, draw_toast_card, draw_toggle,
    hsv_to_rgb24, interact_tab_bar, lerp_i32, lerp_u8, modulate_alpha, rgb24_to_hsv,
    snap_flyout_tiles, tab_item_rect, Button, ButtonVariant, ColorPicker, ContextMenuRow,
    ContextMenuState, DialogTone, Divider, Easing, GridAction, GridItem, GridView, HoverTransition,
    IconId, Label, Layout, LayoutDirection, ListAction, ListItem, ListView, MenuEntry, ModalDialog,
    ModalKind, ModalResult, MouseInput, NoopCursorHost, OptionRow, PointerEvent, RectTween,
    ScalarTween, ScrollState, SectionHeader, SegmentedControl, SelectBox, Sidebar, Slider,
    SnapTile, SnapZone, TabBar, TableColumn, TextAlign, TextBox, TextInput, TextTone, TextView,
    ThemeMode, Tile, ToastTone, ToggleSwitch, UiContext, UiCursorHost, UiPainter, UiState,
    WidgetEvent, WidgetId, ARTAN_ACCENT_SWATCHES, BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT,
    BUTTON_HEIGHT_LARGE, CONTEXT_MENU_ITEM_HEIGHT, CONTEXT_MENU_SEP_HEIGHT, LIST_ITEM_HEIGHT,
    OPTION_ROW_HEIGHT, OPTION_ROW_PADDING, SEGMENTED_HEIGHT, SELECT_BOX_HEIGHT,
    SELECT_BOX_ITEM_HEIGHT, SIDEBAR_ITEM_HEIGHT, SIDEBAR_SECTION_HEIGHT, SIDEBAR_WIDTH,
    SLIDER_HEIGHT, TABLE_ROW_HEIGHT, TAB_BAR_HEIGHT, TILE_HEIGHT, TOGGLE_HEIGHT,
};
pub use canvas::{clear_font_cache, Canvas, Color, Rect};
pub use chrome::{CsdAction, CsdState, DragRegionState, CSD_HEADER_H};
