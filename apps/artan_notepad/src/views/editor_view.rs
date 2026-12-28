//! # Notepad Main Editor View (`src/views/editor_view.rs`)

use libartan_ui::{Canvas, Color, Theme, UiState, ViewTree};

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

    // 1. Unified 44px CSD Header (Icon, File/Edit menus, Document Tabs, Find, Settings, Controls)
    toolbar_view::render_header(canvas, theme, ui, tree, &ctrl.loc, &ctrl.model);

    // 2. Collapsible Find/Replace bar (only shown when active)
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
