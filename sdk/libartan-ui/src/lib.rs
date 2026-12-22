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
    draw_category_card, draw_context_menu_animated, draw_dialog_scrim, draw_dialog_shell,
    draw_divider, draw_icon, draw_image_view, draw_label, draw_notification_card,
    draw_progress_bar, draw_section_header, draw_segmented_control, draw_setting_row,
    draw_sidebar_item, draw_sidebar_panel, draw_sidebar_section, draw_snap_flyout,
    draw_snap_preview, draw_tab_bar, draw_table_header, draw_table_row, draw_text_view,
    draw_toast_card, draw_toggle, interact_tab_bar, lerp_i32, lerp_u8, modulate_alpha,
    snap_flyout_tiles, tab_item_rect, Button, ButtonVariant, CategoryCard, ContextMenuRow,
    ContextMenuState, DialogTone, Divider, Easing, HoverTransition, IconId, Label, Layout,
    LayoutDirection, ListAction, ListItem, ListView, MenuEntry, ModalDialog, ModalKind,
    ModalResult, MouseInput, NoopCursorHost, PointerEvent, RectTween, ScalarTween, ScrollState,
    SectionHeader, SegmentedControl, SettingRow, Sidebar, SnapTile, SnapZone, TabBar, TableColumn,
    TextAlign, TextBox, TextInput, TextTone, TextView, ThemeMode, ToastTone, ToggleSwitch,
    UiContext, UiCursorHost, UiPainter, UiState, WidgetEvent, WidgetId, BUTTON_HEIGHT,
    BUTTON_HEIGHT_COMPACT, BUTTON_HEIGHT_LARGE, CATEGORY_CARD_HEIGHT, LIST_ITEM_HEIGHT,
    SEGMENTED_HEIGHT, SETTING_ROW_HEIGHT, SETTING_ROW_PADDING, SIDEBAR_ITEM_HEIGHT,
    SIDEBAR_SECTION_HEIGHT, SIDEBAR_WIDTH, TABLE_ROW_HEIGHT, TAB_BAR_HEIGHT, TOGGLE_HEIGHT,
};
pub use canvas::{clear_font_cache, Canvas, Color, Rect};
pub use chrome::{CsdAction, CsdState, DragRegionState, CSD_HEADER_H};
