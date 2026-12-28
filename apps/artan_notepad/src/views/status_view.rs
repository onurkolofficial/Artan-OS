//! # Notepad Status Bar View (`src/views/status_view.rs`)

use alloc::format;

use libartan_ui::{Canvas, Rect, Theme, ViewTree};

use crate::id;
use crate::models::notepad_model::NotepadModel;

pub fn render(canvas: &mut Canvas<'_>, theme: &Theme, tree: &ViewTree, model: &NotepadModel) {
    let Some(bar) = tree.getById(id::STATUS_BAR) else {
        return;
    };
    let sy = bar.rect.y + 4;
    let path_txt = model
        .cur()
        .path
        .as_deref()
        .unwrap_or(model.status.as_str());
    canvas.draw_text(
        14,
        sy,
        path_txt,
        theme.text_muted,
        (bar.rect.w - 250).max(80),
    );
    let stats = format!(
        "Ln {}, Col {}  |  {} lines  |  UTF-8",
        model.cur().editor.cur_line + 1,
        model.cur().editor.cur_col + 1,
        model.cur().editor.line_count()
    );
    canvas.draw_text_right(
        Rect::new(0, sy - 2, bar.rect.w, 20),
        &stats,
        theme.text_muted,
        1,
        14,
    );
}
