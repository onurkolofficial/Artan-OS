//! # Calculator Header, Mode Switcher & Display View (`src/views/display_view.rs`)

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_segmented_control, ButtonVariant, Canvas, PointerEvent, Rect,
    SegmentedControl, Theme, UiState, ViewTree,
};

use crate::controllers::calc_controller::CalcAction;
use crate::id::{self, ID_MODE_SEG_BASE};
use crate::models::calc_model::CalcModel;

pub fn handle_pointer(tree: &ViewTree, ui: &mut UiState, ev: PointerEvent) -> Option<CalcAction> {
    if let Some(seg) = tree.getById(id::MODE_SEG) {
        for i in 0..2 {
            let ir = SegmentedControl::item_rect(seg.rect, 2, i);
            if ui.interact(ID_MODE_SEG_BASE + i as u32, ir, ev) {
                return Some(CalcAction::SetMode(i == 1));
            }
        }
    }
    if tree.interact(ui, id::BTN_HISTORY, ev) {
        return Some(CalcAction::ToggleHistory);
    }
    None
}

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    loc: &LocaleCatalog,
    model: &CalcModel,
) {
    if let Some(seg) = tree.getById(id::MODE_SEG) {
        let l_std = loc.tr("calc.mode.standard", "Standard");
        let l_adv = loc.tr("calc.mode.advanced", "Advanced");
        draw_segmented_control(
            canvas,
            theme,
            ui,
            ID_MODE_SEG_BASE,
            seg.rect,
            &[l_std.as_str(), l_adv.as_str()],
            Some(if model.scientific_mode { 1 } else { 0 }),
        );
        if model.has_memory() {
            if let Some(hist_btn) = tree.getById(id::BTN_HISTORY) {
                let bx = seg.rect.right() + 6;
                if hist_btn.rect.x - bx >= 26 {
                    let badge_r = Rect::new(bx, seg.rect.y + 3, 24, seg.rect.h - 6);
                    canvas.fill_rounded_rect(badge_r, 6, theme.accent.with_alpha(48));
                    canvas.stroke_rounded_rect(badge_r, 6, theme.accent.with_alpha(160));
                    canvas.draw_text_centered(badge_r, "M", theme.accent, 1);
                }
            }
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
    if !disp_node.visible {
        return;
    }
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
