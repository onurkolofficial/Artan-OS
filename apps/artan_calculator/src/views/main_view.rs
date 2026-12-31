//! # Calculator Main View Orchestrator (`src/views/main_view.rs`)

use libartan::locale::LocaleCatalog;
use libartan_ui::{Canvas, Color, PointerEvent, ScrollState, Theme, UiState, ViewTree};

use crate::controllers::calc_controller::CalcAction;
use crate::layouts::calc_layout::CalcLayout;
use crate::models::calc_model::CalcModel;
use crate::views::{display_view, history_view, keypad_view};

pub fn handle_pointer(
    tree: &ViewTree,
    layout: &CalcLayout,
    ui: &mut UiState,
    history_scroll: &mut ScrollState,
    history_len: usize,
    ev: PointerEvent,
) -> (bool, Option<CalcAction>) {
    if let Some(act) = display_view::handle_pointer(tree, ui, ev) {
        return (true, Some(act));
    }
    let (h_dirty, h_act) =
        history_view::handle_pointer(tree, layout, ui, history_scroll, history_len, ev);
    if h_act.is_some() || h_dirty {
        return (h_dirty, h_act);
    }
    let k_act = keypad_view::handle_pointer(tree, ui, ev);
    (k_act.is_some(), k_act)
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    layout: &CalcLayout,
    history_scroll: &mut ScrollState,
    loc: &LocaleCatalog,
    model: &CalcModel,
) {
    canvas.clear(Color::TRANSPARENT);
    display_view::render(canvas, theme, ui, tree, loc, model);
    keypad_view::render(canvas, theme, ui, tree, model);
    history_view::render(canvas, theme, ui, tree, layout, history_scroll, loc, model);
}
