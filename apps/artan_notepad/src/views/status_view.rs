//! # Notepad Status Bar View (`src/views/status_view.rs`)

use alloc::format;

use libartan::locale::LocaleCatalog;
use libartan_ui::{Canvas, Rect, Theme, ViewTree};

use crate::id;
use crate::models::notepad_model::NotepadModel;

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    tree: &ViewTree,
    loc: &LocaleCatalog,
    model: &NotepadModel,
) {
    let Some(bar) = tree.getById(id::STATUS_BAR) else {
        return;
    };
    if !bar.visible || !model.show_status_bar || model.show_settings {
        return;
    }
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
        (bar.rect.w - 310).max(80),
    );
    let mode = if model.md_preview {
        loc.tr("notepad.mode.md", "MD")
    } else if model.rich_render {
        loc.tr("notepad.mode.rich", "Rich")
    } else {
        loc.tr("notepad.mode.plain", "Plain")
    };
    let stats = format!(
        "Ln {}, Col {}  |  {}  |  UTF-8",
        model.cur().editor.cur_line + 1,
        model.cur().editor.cur_col + 1,
        mode,
    );
    canvas.draw_text_right(
        Rect::new(0, sy - 2, bar.rect.w, 20),
        &stats,
        theme.text_muted,
        1,
        14,
    );
}
