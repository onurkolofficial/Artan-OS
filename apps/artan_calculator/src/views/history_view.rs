//! # Clickable Calculation History Drawer View (`src/views/history_view.rs`)

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, ButtonVariant, Canvas, PointerEvent, Rect, Theme,
    UiState, ViewTree,
};

use crate::controllers::calc_controller::CalcAction;
use crate::id;
use crate::layouts::calc_layout::CalcLayout;
use crate::models::calc_model::CalcModel;

pub fn handle_pointer(
    tree: &ViewTree,
    layout: &CalcLayout,
    ui: &mut UiState,
    ev: PointerEvent,
) -> Option<CalcAction> {
    if !tree.isVisible(id::HISTORY_DRAWER) {
        return None;
    }
    if tree.interact(ui, id::BTN_CLEAR_HISTORY, ev) {
        return Some(CalcAction::ClearHistory);
    }
    for idx in 0..layout.visible_history_rows {
        if tree.interact(ui, id::history_item(idx), ev) {
            return Some(CalcAction::SelectHistory {
                index: idx,
                close_overlay: !layout.side_by_side_history,
            });
        }
    }
    None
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
    let Some(drawer) = tree.getById(id::HISTORY_DRAWER) else {
        return;
    };
    if !drawer.visible {
        return;
    }
    let area = drawer.rect;
    draw_card(canvas, theme, area, 10);

    let title = loc.tr("calc.history", "History");
    let clear_lbl = loc.tr("common.clear", "Clear");
    canvas.draw_text(area.x + 10, area.y + 13, &title, theme.text_primary, area.w - 96);

    if let Some(clear_btn) = tree.getById(id::BTN_CLEAR_HISTORY) {
        draw_button(
            canvas,
            theme,
            ui,
            clear_btn.id,
            clear_btn.rect,
            &clear_lbl,
            ButtonVariant::Subtle,
            1,
        );
    }
    draw_divider(canvas, theme, area.x + 8, area.y + 41, area.w - 16);

    if model.history.is_empty() {
        let empty_lbl = loc.tr("calc.history.empty", "No calculations yet");
        canvas.draw_text_centered(
            Rect::new(area.x + 8, area.y + 40, area.w - 16, area.h - 48),
            &empty_lbl,
            theme.text_muted,
            1,
        );
        return;
    }

    for (idx, rec) in model
        .history
        .iter()
        .take(layout.visible_history_rows)
        .enumerate()
    {
        let Some(node) = tree.getById(id::history_item(idx)) else {
            continue;
        };
        let r = node.rect;
        if ui.is_hovered(node.id) {
            canvas.fill_rounded_rect(r, 7, theme.surface_alt.with_alpha(225));
            canvas.stroke_rounded_rect(r, 7, theme.accent.with_alpha(150));
        } else {
            canvas.fill_rounded_rect(r, 7, theme.bg.with_alpha(140));
        }
        let expr_r = Rect::new(r.x + 6, r.y + 3, r.w - 12, 16);
        let res_r = Rect::new(r.x + 6, r.y + 21, r.w - 12, 18);
        canvas.draw_text_right(expr_r, &rec.expression, theme.text_muted, 1, 2);
        canvas.draw_text_right(res_r, &rec.result, theme.accent, 1, 2);
    }
}
