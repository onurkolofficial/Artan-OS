//! # Notepad Main Editor View (`src/views/editor_view.rs`)

use libartan_ui::{Canvas, Color, Theme, UiState, ViewTree};

use crate::controllers::notepad_controller::NotepadController;
use crate::id;
use crate::views::{
    find_bar_view, format_bar_view, rich_view, settings_view, status_view, toolbar_view,
};

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    ctrl: &mut NotepadController,
) {
    canvas.clear(Color::TRANSPARENT);

    // 1. Unified 44px CSD Header (Icon, File/Edit menus, Document Tabs, Rich, Format, Find, Settings, Controls)
    toolbar_view::render_header(canvas, theme, ui, tree, &ctrl.loc, &ctrl.model);

    if ctrl.model.show_settings {
        // 2a. Categorized Settings Panel
        settings_view::render(canvas, theme, ui, tree, &ctrl.loc, &ctrl.model);
    } else {
        // 2b. Optional Formatting toolbar + collapsible Find/Replace bar
        format_bar_view::render(canvas, theme, ui, tree, &ctrl.loc, &ctrl.model);
        find_bar_view::render(canvas, theme, ui, tree, &ctrl.loc, &ctrl.model);

        // 3. Main editing surface: Markdown Preview, Rich Text Editor, or Plain TextBox
        let er = tree.rectOf(id::EDITOR_AREA);
        if ctrl.model.md_preview {
            rich_view::draw_md_preview(canvas, theme, &mut ctrl.model, er);
        } else if ctrl.model.rich_render {
            rich_view::draw_rich_editor(canvas, theme, &mut ctrl.model, er);
        } else {
            ctrl.model.cur_mut().editor.draw(canvas, theme, er);
        }

        // 4. Status Bar
        status_view::render(canvas, theme, tree, &ctrl.loc, &ctrl.model);
    }

    // 5. Overlays (Context Menu + fallback Modal Dialog)
    ctrl.ctx_menu.draw(canvas, theme);
    ctrl.modal.draw(canvas, theme, ui);
}
