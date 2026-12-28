//! # Calculator Main View Orchestrator (`src/views/main_view.rs`)

use libartan::locale::LocaleCatalog;
use libartan_ui::{Canvas, Color, PointerEvent, Theme, UiState, ViewTree};

use crate::controllers::calc_controller::CalcAction;
use crate::layouts::calc_layout::CalcLayout;
use crate::models::calc_model::CalcModel;
use crate::views::{display_view, history_view, keypad_view};

pub fn handle_pointer(
    tree: &ViewTree,
    layout: &CalcLayout,
    ui: &mut UiState,
    ev: PointerEvent,
) -> Option<CalcAction> {
    if let Some(act) = display_view::handle_pointer(tree, ui, ev) {
        return Some(act);
    }
    if let Some(act) = history_view::handle_pointer(tree, layout, ui, ev) {
        return Some(act);
    }
    keypad_view::handle_pointer(tree, ui, ev)
}

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    layout: &CalcLayout,
    loc: &LocaleCatalog,
    model: &CalcModel,
) {
    canvas.clear(Color::TRANSPARENT);
    display_view::render(canvas, theme, ui, tree, loc, model);
    keypad_view::render(canvas, theme, ui, tree);
    history_view::render(canvas, theme, ui, tree, layout, loc, model);
}
