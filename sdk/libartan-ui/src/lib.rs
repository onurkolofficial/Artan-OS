//! # Artan 1.0 UI Standalone Application Toolkit (`sdk/libartan-ui`)

#![no_std]

extern crate alloc;

pub mod app;
pub mod canvas;
pub mod font8x16;
pub mod widgets;

pub use app::{AppHandler, ArtanApp, ArtanWindow, Theme, WindowConfig};
pub use canvas::{clear_font_cache, Canvas, Color, Rect};
pub use widgets::{
    draw_button, draw_card, draw_divider, draw_progress_bar, draw_tab_bar, draw_toggle,
    interact_tab_bar, tab_item_rect, ButtonVariant, PointerEvent, UiState, WidgetId,
};
