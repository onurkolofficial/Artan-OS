//! # Notepad Collapsible Find & Replace Bar View (`src/views/find_bar_view.rs`)

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_checkbox_compact, ButtonVariant, Canvas, PointerEvent, Theme, UiState,
    ViewTree,
};

use crate::controllers::notepad_controller::NotepadAction;
use crate::id;
use crate::models::notepad_model::NotepadModel;

pub struct FindBarPointerResult {
    pub dirty: bool,
    pub over_text_input: bool,
    pub action: Option<NotepadAction>,
}

pub fn handle_pointer(
    tree: &ViewTree,
    ui: &mut UiState,
    model: &mut NotepadModel,
    ev: PointerEvent,
) -> FindBarPointerResult {
    if !model.show_find || !tree.isVisible(id::FIND_BAR) {
        return FindBarPointerResult {
            dirty: false,
            over_text_input: false,
            action: None,
        };
    }

    let f_in = tree.rectOf(id::INPUT_FIND);
    let r_in = tree.rectOf(id::INPUT_REPLACE);
    let (fc, fi) = model.find_input.interact(f_in, ev);
    let (rc, ri) = model.replace_input.interact(r_in, ev);
    let dirty = fc || rc;
    let over_text_input = fi || ri;

    let action = if tree.interact(ui, id::BTN_FIND_PREV, ev) {
        Some(NotepadAction::FindPrev)
    } else if tree.interact(ui, id::BTN_FIND_NEXT, ev) {
        Some(NotepadAction::FindNext)
    } else if tree.interact(ui, id::BTN_REPLACE_ONE, ev) {
        Some(NotepadAction::ReplaceOne)
    } else if tree.interact(ui, id::BTN_REPLACE_ALL, ev) {
        Some(NotepadAction::ReplaceAll)
    } else if tree.interact(ui, id::CHK_CASE, ev) {
        Some(NotepadAction::ToggleCaseSensitive)
    } else if tree.interact(ui, id::BTN_FIND_CLOSE, ev) {
        Some(NotepadAction::CloseFind)
    } else {
        None
    };

    FindBarPointerResult {
        dirty,
        over_text_input,
        action,
    }
}

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    loc: &LocaleCatalog,
    model: &NotepadModel,
) {
    let Some(fbar) = tree.getById(id::FIND_BAR) else {
        return;
    };
    if !fbar.visible || !model.show_find {
        return;
    }

    canvas.fill_rounded_rect(
        fbar.rect,
        8,
        theme.surface_alt.with_alpha(if theme.is_light { 135 } else { 102 }),
    );
    model.find_input.draw(canvas, theme, tree.rectOf(id::INPUT_FIND));
    model
        .replace_input
        .draw(canvas, theme, tree.rectOf(id::INPUT_REPLACE));

    let l_repl = loc.tr("notepad.replace", "Replace");
    let l_all = loc.tr("notepad.all", "All");
    let case_sens = model.cur().editor.case_sensitive;

    if let Some(n) = tree.getById(id::BTN_FIND_PREV) {
        draw_button(canvas, theme, ui, n.id, n.rect, "<", ButtonVariant::Subtle, 1);
    }
    if let Some(n) = tree.getById(id::BTN_FIND_NEXT) {
        draw_button(canvas, theme, ui, n.id, n.rect, ">", ButtonVariant::Operator, 1);
    }
    if let Some(n) = tree.getById(id::BTN_REPLACE_ONE) {
        draw_button(canvas, theme, ui, n.id, n.rect, &l_repl, ButtonVariant::Standard, 1);
    }
    if let Some(n) = tree.getById(id::BTN_REPLACE_ALL) {
        draw_button(canvas, theme, ui, n.id, n.rect, &l_all, ButtonVariant::Standard, 1);
    }
    if let Some(n) = tree.getById(id::CHK_CASE) {
        draw_checkbox_compact(canvas, theme, ui, n.id, n.rect, "Aa", case_sens, false);
    }
    if let Some(n) = tree.getById(id::BTN_FIND_CLOSE) {
        draw_button(canvas, theme, ui, n.id, n.rect, "x", ButtonVariant::Subtle, 1);
    }
}
