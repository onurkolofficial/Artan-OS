//! # Calculator Header & Display View (`src/views/display_view.rs`)

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, ButtonVariant, Canvas, PointerEvent, Rect, Theme, UiState, ViewTree,
};

use crate::controllers::calc_controller::CalcAction;
use crate::id;
use crate::models::calc_model::CalcModel;

pub fn handle_pointer(tree: &ViewTree, ui: &mut UiState, ev: PointerEvent) -> Option<CalcAction> {
    if tree.interact(ui, id::BTN_HISTORY, ev) {
        Some(CalcAction::ToggleHistory)
    } else {
        None
    }
}

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    loc: &LocaleCatalog,
    model: &CalcModel,
) {
    if let Some(hdr) = tree.getById(id::HEADER) {
        let mode_lbl = loc.tr("calc.mode.standard", "Standard");
        canvas.draw_text(
            hdr.rect.x + 2,
            hdr.rect.y + 5,
            &mode_lbl,
            theme.text_primary,
            hdr.rect.w - 140,
        );
        if model.has_memory() {
            let badge_r = Rect::new(hdr.rect.x + 86, hdr.rect.y + 2, 26, hdr.rect.h - 4);
            canvas.fill_rounded_rect(badge_r, 6, theme.accent.with_alpha(48));
            canvas.stroke_rounded_rect(badge_r, 6, theme.accent.with_alpha(160));
            canvas.draw_text_centered(badge_r, "M", theme.accent, 1);
        }
    }

    if let Some(btn) = tree.getById(id::BTN_HISTORY) {
        let hist_var = if model.show_history {
            ButtonVariant::Operator
        } else {
            ButtonVariant::Subtle
        };
        let hist_lbl = loc.tr("calc.history", "History");
        draw_button(canvas, theme, ui, btn.id, btn.rect, &hist_lbl, hist_var, 1);
    }

    let Some(disp_node) = tree.getById(id::DISPLAY_CARD) else {
        return;
    };
    let display = disp_node.rect;
    draw_card(canvas, theme, display, 10);

    let expr_r = Rect::new(display.x + 8, display.y + 6, display.w - 16, 20);
    let expr = model.expression_text();
    if !expr.is_empty() {
        canvas.draw_text_right(expr_r, expr, theme.text_muted, 1, 4);
    }

    let val = model.display_value();
    let val_r = Rect::new(
        display.x + 8,
        display.y + 26,
        display.w - 16,
        (display.h - 32).max(24),
    );
    let scale = if val.len() <= 13 && val_r.h >= 36 { 2 } else { 1 };
    let val_col = if model.is_error() {
        theme.danger_red
    } else {
        theme.text_primary
    };
    canvas.draw_text_right(val_r, val, val_col, scale, 4);
}
