//! # Notepad Toolbar View (`src/views/toolbar_view.rs`)

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_divider, ButtonVariant, Canvas, PointerEvent, Theme, UiState, ViewTree,
};

use crate::controllers::notepad_controller::NotepadAction;
use crate::id;
use crate::models::notepad_model::NotepadModel;

pub fn handle_pointer(
    tree: &ViewTree,
    ui: &mut UiState,
    ev: PointerEvent,
) -> Option<NotepadAction> {
    if tree.interact(ui, id::BTN_NEW, ev) {
        return Some(NotepadAction::NewTab);
    }
    if tree.interact(ui, id::BTN_OPEN, ev) {
        return Some(NotepadAction::PromptOpen);
    }
    if tree.interact(ui, id::BTN_SAVE, ev) {
        return Some(NotepadAction::SaveCurrent);
    }
    if tree.interact(ui, id::BTN_SAVE_AS, ev) {
        return Some(NotepadAction::PromptSaveAs);
    }
    if tree.interact(ui, id::BTN_UNDO, ev) {
        return Some(NotepadAction::Undo);
    }
    if tree.interact(ui, id::BTN_REDO, ev) {
        return Some(NotepadAction::Redo);
    }
    if tree.interact(ui, id::BTN_FIND, ev) {
        return Some(NotepadAction::ToggleFind);
    }
    if tree.interact(ui, id::BTN_LINE_NUMS, ev) {
        return Some(NotepadAction::ToggleLineNumbers);
    }
    if tree.interact(ui, id::BTN_WORD_WRAP, ev) {
        return Some(NotepadAction::ToggleWordWrap);
    }
    None
}

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    loc: &LocaleCatalog,
    model: &NotepadModel,
) {
    let l_new = loc.tr("notepad.new", "New");
    let l_open = loc.tr("notepad.open", "Open");
    let l_save = loc.tr("notepad.save", "Save");
    let l_saveas = loc.tr("notepad.save_as", "Save As");
    let l_undo = loc.tr("notepad.undo", "Undo");
    let l_redo = loc.tr("notepad.redo", "Redo");
    let l_find = loc.tr("notepad.find", "Find");
    let l_ln = loc.tr("notepad.line_nums", "Ln #");
    let l_wrap = loc.tr("notepad.wrap", "Wrap");

    let show_ln = model.cur().editor.show_line_numbers;
    let word_wrap = model.cur().editor.word_wrap;

    let specs = [
        (id::BTN_NEW, l_new.as_str(), ButtonVariant::Standard),
        (id::BTN_OPEN, l_open.as_str(), ButtonVariant::Standard),
        (id::BTN_SAVE, l_save.as_str(), ButtonVariant::Primary),
        (id::BTN_SAVE_AS, l_saveas.as_str(), ButtonVariant::Standard),
        (id::BTN_UNDO, l_undo.as_str(), ButtonVariant::Subtle),
        (id::BTN_REDO, l_redo.as_str(), ButtonVariant::Subtle),
        (
            id::BTN_FIND,
            l_find.as_str(),
            if model.show_find {
                ButtonVariant::Operator
            } else {
                ButtonVariant::Subtle
            },
        ),
        (
            id::BTN_LINE_NUMS,
            l_ln.as_str(),
            if show_ln {
                ButtonVariant::Operator
            } else {
                ButtonVariant::Subtle
            },
        ),
        (
            id::BTN_WORD_WRAP,
            l_wrap.as_str(),
            if word_wrap {
                ButtonVariant::Operator
            } else {
                ButtonVariant::Subtle
            },
        ),
    ];

    for (wid, label, variant) in specs {
        if let Some(node) = tree.getById(wid) {
            draw_button(canvas, theme, ui, node.id, node.rect, label, variant, 1);
        }
    }

    if let Some(tbar) = tree.getById(id::TOOLBAR) {
        draw_divider(canvas, theme, 8, tbar.rect.bottom() - 1, tbar.rect.w - 16);
    }
}
