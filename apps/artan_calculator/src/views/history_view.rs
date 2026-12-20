//! # Clickable Calculation History Drawer (`views/history_view.rs`)

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, ButtonVariant, Canvas, PointerEvent, Rect, Theme,
    UiState, WidgetId, BUTTON_HEIGHT_COMPACT,
};

use crate::controllers::calc_controller::{CalcAction, CalcController};

const ID_BTN_CLEAR_HIST: WidgetId = 300;
const ID_HIST_ITEM_BASE: WidgetId = 310;
const ITEM_H: i32 = 42;

fn clear_btn_rect(area: Rect) -> Rect {
    Rect::new(area.right() - 78, area.y + 6, 70, BUTTON_HEIGHT_COMPACT)
}

fn item_rect(area: Rect, idx: usize) -> Rect {
    Rect::new(
        area.x + 8,
        area.y + 46 + (idx as i32) * (ITEM_H + 4),
        area.w - 16,
        ITEM_H,
    )
}

pub fn handle_pointer(
    area: Rect,
    ctrl: &CalcController,
    ui: &mut UiState,
    ev: PointerEvent,
) -> (Option<CalcAction>, Option<usize>) {
    if ui.interact(ID_BTN_CLEAR_HIST, clear_btn_rect(area), ev) {
        return (Some(CalcAction::ClearHistory), None);
    }

    let max_visible = ((area.h - 52) / (ITEM_H + 4)).max(0) as usize;
    for (idx, _) in ctrl.history.items().iter().take(max_visible).enumerate() {
        let r = item_rect(area, idx);
        if ui.interact(ID_HIST_ITEM_BASE + idx as WidgetId, r, ev) {
            return (None, Some(idx));
        }
    }

    (None, None)
}

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    loc: &LocaleCatalog,
    area: Rect,
    ctrl: &CalcController,
) {
    draw_card(canvas, theme, area, 10);
    // Custom app `.artloc` key (`calc.history`) + shared OS system `.artloc` key (`common.clear`)!
    let title = loc.tr("calc.history", "History");
    let clear_lbl = loc.tr("common.clear", "Clear");
    canvas.draw_text(area.x + 10, area.y + 13, &title, theme.text_primary, area.w - 96);
    draw_button(
        canvas,
        theme,
        ui,
        ID_BTN_CLEAR_HIST,
        clear_btn_rect(area),
        &clear_lbl,
        ButtonVariant::Subtle,
        1,
    );
    draw_divider(canvas, theme, area.x + 8, area.y + 41, area.w - 16);

    let items = ctrl.history.items();
    if items.is_empty() {
        let empty_lbl = loc.tr("calc.history.empty", "No calculations yet");
        canvas.draw_text_centered(
            Rect::new(area.x + 8, area.y + 40, area.w - 16, area.h - 48),
            &empty_lbl,
            theme.text_muted,
            1,
        );
        return;
    }

    let max_visible = ((area.h - 52) / (ITEM_H + 4)).max(0) as usize;
    for (idx, rec) in items.iter().take(max_visible).enumerate() {
        let r = item_rect(area, idx);
        let id = ID_HIST_ITEM_BASE + idx as WidgetId;
        if ui.is_hovered(id) {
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
