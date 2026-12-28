//! # Notepad Main Editor View (`src/views/editor_view.rs`)

use alloc::vec::Vec;

use libartan_ui::{Canvas, Color, CsdState, Theme, UiState, ViewTree};

use crate::controllers::notepad_controller::NotepadController;
use crate::id;
use crate::views::{find_bar_view, status_view, toolbar_view};

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    ctrl: &mut NotepadController,
) {
    canvas.clear(Color::TRANSPARENT);

    // 1. Chrome-style CSD Tab Bar
    let labels_owned = ctrl.model.tab_labels();
    let labels_ref: Vec<&str> = labels_owned.iter().map(|s| s.as_str()).collect();
    CsdState::draw_tabs(
        canvas,
        theme,
        ui,
        &labels_ref,
        ctrl.model.active_tab,
        true,
        true,
    );

    // 2. Toolbar & optional Find/Replace bar
    toolbar_view::render(canvas, theme, ui, tree, &ctrl.loc, &ctrl.model);
    find_bar_view::render(canvas, theme, ui, tree, &ctrl.loc, &ctrl.model);

    // 3. Multi-line TextBox inside registered EDITOR_AREA
    let er = tree.rectOf(id::EDITOR_AREA);
    ctrl.model.cur_mut().editor.draw(canvas, theme, er);

    // 4. Status Bar
    status_view::render(canvas, theme, tree, &ctrl.model);

    // 5. Overlays (Context Menu + fallback Modal Dialog)
    ctrl.ctx_menu.draw(canvas, theme);
    ctrl.modal.draw(canvas, theme, ui);
}
