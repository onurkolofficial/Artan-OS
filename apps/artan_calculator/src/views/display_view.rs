//! # Calculator Header & Display View (`views/display_view.rs`)

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, ButtonVariant, Canvas, PointerEvent, Rect, Theme, UiState, WidgetId,
};

use crate::controllers::calc_controller::{CalcAction, CalcController};

const ID_BTN_HISTORY: WidgetId = 10;

pub fn history_btn_rect(header: Rect) -> Rect {
    Rect::new(header.right() - 88, header.y, 88, header.h)
}

pub fn handle_pointer(header: Rect, ui: &mut UiState, ev: PointerEvent) -> Option<CalcAction> {
    if ui.interact(ID_BTN_HISTORY, history_btn_rect(header), ev) {
        Some(CalcAction::ToggleHistory)
    } else {
        None
    }
}

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    loc: &LocaleCatalog,
    header: Rect,
    display: Rect,
    ctrl: &CalcController,
) {
    // Mode badge + History toggle button (localized via embedded app `.artloc` bundle!)
    let mode_lbl = loc.tr("calc.mode.standard", "Standard");
    canvas.draw_text(
        header.x + 2,
        header.y + 5,
        &mode_lbl,
        theme.text_primary,
        header.w - 140,
    );
    if ctrl.engine.has_memory() {
        let badge_r = Rect::new(header.x + 86, header.y + 2, 26, header.h - 4);
        canvas.fill_rounded_rect(badge_r, 6, theme.accent.with_alpha(48));
        canvas.stroke_rounded_rect(badge_r, 6, theme.accent.with_alpha(160));
        canvas.draw_text_centered(badge_r, "M", theme.accent, 1);
    }

    let hist_var = if ctrl.show_history {
        ButtonVariant::Operator
    } else {
        ButtonVariant::Subtle
    };
    let hist_lbl = loc.tr("calc.history", "History");
    draw_button(
        canvas,
        theme,
        ui,
        ID_BTN_HISTORY,
        history_btn_rect(header),
        &hist_lbl,
        hist_var,
        1,
    );

    // Main recessed Artan 1.0 Display Card
    draw_card(canvas, theme, display, 10);

    // Expression breadcrumb (top-right muted)
    let expr_r = Rect::new(display.x + 8, display.y + 6, display.w - 16, 20);
    let expr = ctrl.engine.expression_text();
    if !expr.is_empty() {
        canvas.draw_text_right(expr_r, expr, theme.text_muted, 1, 4);
    }

    // Main result value (large crisp 2x scale unless long error message)
    let val = ctrl.engine.display_value();
    let val_r = Rect::new(
        display.x + 8,
        display.y + 26,
        display.w - 16,
        (display.h - 32).max(24),
    );
    let scale = if val.len() <= 13 && val_r.h >= 36 { 2 } else { 1 };
    let val_col = if val.starts_with("Cannot") || val == "Overflow" || val == "Invalid input" {
        theme.danger_red
    } else {
        theme.text_primary
    };
    canvas.draw_text_right(val_r, val, val_col, scale, 4);
}
