//! # Full-Window Scrollable Calculation History View (`src/views/history_view.rs`)
//!
//! Covers the entire calculator body when open; clicking any recorded operation
//! immediately closes History and restores both its expression and result onto
//! the calculator display.

use alloc::format;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, ButtonVariant, Canvas, PointerEvent, Rect, ScrollState,
    Theme, UiState, ViewTree,
};

use crate::controllers::calc_controller::CalcAction;
use crate::id;
use crate::layouts::calc_layout::{CalcLayout, HISTORY_ITEM_GAP, HISTORY_ITEM_H};
use crate::models::calc_model::CalcModel;

fn total_content_h(count: usize) -> i32 {
    if count == 0 {
        0
    } else {
        8 + (count as i32) * (HISTORY_ITEM_H + HISTORY_ITEM_GAP) + 8
    }
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = a.right().min(b.right());
    let y2 = a.bottom().min(b.bottom());
    Rect::new(x1, y1, (x2 - x1).max(0), (y2 - y1).max(0))
}

pub fn on_scroll(
    tree: &ViewTree,
    layout: &CalcLayout,
    scroll: &mut ScrollState,
    history_len: usize,
    delta_y: i32,
) -> bool {
    if !tree.isVisible(id::HISTORY_DRAWER) {
        return false;
    }
    let vp = layout.history_viewport;
    scroll.set_bounds(total_content_h(history_len), vp.h);
    scroll.scroll_wheel(delta_y, HISTORY_ITEM_H)
}

pub fn handle_pointer(
    tree: &ViewTree,
    layout: &CalcLayout,
    ui: &mut UiState,
    scroll: &mut ScrollState,
    history_len: usize,
    ev: PointerEvent,
) -> (bool, Option<CalcAction>) {
    if !tree.isVisible(id::HISTORY_DRAWER) {
        return (false, None);
    }
    if tree.interact(ui, id::BTN_HIST_BACK, ev) {
        return (true, Some(CalcAction::CloseHistory));
    }
    if tree.interact(ui, id::BTN_CLEAR_HISTORY, ev) {
        return (true, Some(CalcAction::ClearHistory));
    }

    let vp = layout.history_viewport;
    scroll.set_bounds(total_content_h(history_len), vp.h);
    let track = Rect::new(vp.right() - 7, vp.y + 4, 6, (vp.h - 8).max(16));
    if scroll.interact_scrollbar(track, ev) {
        return (true, None);
    }

    let item_w = (vp.w - 16).max(80);
    for idx in 0..history_len {
        let ry = vp.y + 6 + (idx as i32) * (HISTORY_ITEM_H + HISTORY_ITEM_GAP) - scroll.offset;
        let r = Rect::new(vp.x + 4, ry, item_w, HISTORY_ITEM_H);
        let vis = intersect_rect(r, vp);
        if vis.w > 0 && vis.h > 14 && ui.interact(id::history_item(idx), vis, ev) {
            return (true, Some(CalcAction::SelectHistory(idx)));
        }
    }
    (false, None)
}

#[allow(clippy::too_many_arguments)]
pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    layout: &CalcLayout,
    scroll: &mut ScrollState,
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
    draw_card(canvas, theme, area, 12);

    if let Some(back_btn) = tree.getById(id::BTN_HIST_BACK) {
        let back_lbl = loc.tr("calc.history.back", "< Back");
        draw_button(
            canvas,
            theme,
            ui,
            back_btn.id,
            back_btn.rect,
            &back_lbl,
            ButtonVariant::Standard,
            1,
        );
    }

    let title = format!("{} ({})", loc.tr("calc.history", "History"), model.history.len());
    canvas.draw_text_centered(
        Rect::new(area.x + 88, area.y + 8, (area.w - 176).max(60), 28),
        &title,
        theme.text_primary,
        1,
    );

    if let Some(clear_btn) = tree.getById(id::BTN_CLEAR_HISTORY) {
        let clear_lbl = loc.tr("common.clear", "Clear");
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
    draw_divider(canvas, theme, area.x + 10, area.y + 42, (area.w - 20).max(20));

    let vp = layout.history_viewport;
    if model.history.is_empty() {
        let empty_lbl = loc.tr("calc.history.empty", "No calculations yet");
        canvas.draw_text_centered(vp, &empty_lbl, theme.text_muted, 1);
        return;
    }

    scroll.set_bounds(total_content_h(model.history.len()), vp.h);
    let item_w = (vp.w - 16).max(80);
    canvas.set_clip(Some(vp));
    for (idx, rec) in model.history.iter().enumerate() {
        let ry = vp.y + 6 + (idx as i32) * (HISTORY_ITEM_H + HISTORY_ITEM_GAP) - scroll.offset;
        if ry + HISTORY_ITEM_H < vp.y || ry > vp.bottom() {
            continue;
        }
        let r = Rect::new(vp.x + 4, ry, item_w, HISTORY_ITEM_H);
        let wid = id::history_item(idx);
        if ui.is_hovered(wid) {
            canvas.fill_rounded_rect(r, 9, theme.accent.with_alpha(if theme.is_light { 34 } else { 44 }));
            canvas.stroke_rounded_rect(r, 9, theme.accent.with_alpha(165));
        } else {
            canvas.fill_rounded_rect(
                r,
                9,
                if theme.is_light {
                    theme.surface_alt.with_alpha(120)
                } else {
                    theme.bg.with_alpha(145)
                },
            );
            canvas.stroke_rounded_rect(r, 9, theme.border.with_alpha(58));
        }
        let expr_line = if rec.expression.ends_with('=') {
            rec.expression.clone()
        } else {
            format!("{} =", rec.expression)
        };
        let expr_r = Rect::new(r.x + 10, r.y + 5, r.w - 20, 18);
        let res_r = Rect::new(r.x + 10, r.y + 25, r.w - 20, 22);
        canvas.draw_text_right(expr_r, &expr_line, theme.text_muted, 1, 2);
        canvas.draw_text_right(res_r, &rec.result, theme.accent, 1, 2);
    }
    canvas.set_clip(None);

    let track = Rect::new(vp.right() - 7, vp.y + 4, 6, (vp.h - 8).max(16));
    scroll.draw_scrollbar(canvas, theme, track);
}
