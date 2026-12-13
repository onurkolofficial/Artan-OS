//! # Calculator Tactile Keypad & Memory Strip View (`views/keypad_view.rs`)

use libartan_ui::{
    draw_button, ButtonVariant, Canvas, PointerEvent, Rect, Theme, UiState, WidgetId,
};

use crate::controllers::calc_controller::CalcAction;
use crate::core::engine::BinaryOp;

struct KeySpec {
    id: WidgetId,
    label: &'static str,
    action: CalcAction,
    variant: ButtonVariant,
}

const MEM_KEYS: [KeySpec; 4] = [
    KeySpec { id: 100, label: "MC", action: CalcAction::MemClear, variant: ButtonVariant::Subtle },
    KeySpec { id: 101, label: "MR", action: CalcAction::MemRecall, variant: ButtonVariant::Subtle },
    KeySpec { id: 102, label: "M+", action: CalcAction::MemAdd, variant: ButtonVariant::Subtle },
    KeySpec { id: 103, label: "M-", action: CalcAction::MemSub, variant: ButtonVariant::Subtle },
];

/// 6 rows x 4 columns = 24 tactile desktop calculator keys.
const GRID_ROWS: usize = 6;
const GRID_COLS: usize = 4;

const KEYPAD_SPECS: [KeySpec; GRID_ROWS * GRID_COLS] = [
    // Row 0: % | CE | C | <-
    KeySpec { id: 200, label: "%",  action: CalcAction::Percent,    variant: ButtonVariant::Subtle },
    KeySpec { id: 201, label: "CE", action: CalcAction::ClearEntry, variant: ButtonVariant::Subtle },
    KeySpec { id: 202, label: "C",  action: CalcAction::ClearAll,   variant: ButtonVariant::Danger },
    KeySpec { id: 203, label: "←",  action: CalcAction::Backspace,  variant: ButtonVariant::Subtle },
    // Row 1: 1/x | x² | √ | ÷
    KeySpec { id: 204, label: "1/x", action: CalcAction::Reciprocal,          variant: ButtonVariant::Subtle },
    KeySpec { id: 205, label: "x²",  action: CalcAction::Square,              variant: ButtonVariant::Subtle },
    KeySpec { id: 206, label: "√",   action: CalcAction::Sqrt,                variant: ButtonVariant::Subtle },
    KeySpec { id: 207, label: "÷",   action: CalcAction::Op(BinaryOp::Div),   variant: ButtonVariant::Operator },
    // Row 2: 7 | 8 | 9 | ×
    KeySpec { id: 208, label: "7", action: CalcAction::Digit('7'),          variant: ButtonVariant::Standard },
    KeySpec { id: 209, label: "8", action: CalcAction::Digit('8'),          variant: ButtonVariant::Standard },
    KeySpec { id: 210, label: "9", action: CalcAction::Digit('9'),          variant: ButtonVariant::Standard },
    KeySpec { id: 211, label: "×", action: CalcAction::Op(BinaryOp::Mul),   variant: ButtonVariant::Operator },
    // Row 3: 4 | 5 | 6 | -
    KeySpec { id: 212, label: "4", action: CalcAction::Digit('4'),          variant: ButtonVariant::Standard },
    KeySpec { id: 213, label: "5", action: CalcAction::Digit('5'),          variant: ButtonVariant::Standard },
    KeySpec { id: 214, label: "6", action: CalcAction::Digit('6'),          variant: ButtonVariant::Standard },
    KeySpec { id: 215, label: "-", action: CalcAction::Op(BinaryOp::Sub),   variant: ButtonVariant::Operator },
    // Row 4: 1 | 2 | 3 | +
    KeySpec { id: 216, label: "1", action: CalcAction::Digit('1'),          variant: ButtonVariant::Standard },
    KeySpec { id: 217, label: "2", action: CalcAction::Digit('2'),          variant: ButtonVariant::Standard },
    KeySpec { id: 218, label: "3", action: CalcAction::Digit('3'),          variant: ButtonVariant::Standard },
    KeySpec { id: 219, label: "+", action: CalcAction::Op(BinaryOp::Add),   variant: ButtonVariant::Operator },
    // Row 5: ± | 0 | . | =
    KeySpec { id: 220, label: "±", action: CalcAction::ToggleSign, variant: ButtonVariant::Standard },
    KeySpec { id: 221, label: "0", action: CalcAction::Digit('0'), variant: ButtonVariant::Standard },
    KeySpec { id: 222, label: ".", action: CalcAction::Decimal,    variant: ButtonVariant::Standard },
    KeySpec { id: 223, label: "=", action: CalcAction::Equals,     variant: ButtonVariant::Primary },
];

fn cell_rect(area: Rect, cols: usize, rows: usize, col: usize, row: usize, gap: i32) -> Rect {
    let c = cols as i32;
    let r = rows as i32;
    let cell_w = (area.w - gap * (c - 1)).max(c) / c;
    let cell_h = (area.h - gap * (r - 1)).max(r) / r;
    let x = area.x + (col as i32) * (cell_w + gap);
    let y = area.y + (row as i32) * (cell_h + gap);
    let w = if col + 1 == cols { area.right() - x } else { cell_w };
    let h = if row + 1 == rows { area.bottom() - y } else { cell_h };
    Rect::new(x, y, w.max(8), h.max(8))
}

pub fn handle_pointer(
    mem_area: Rect,
    keypad_area: Rect,
    ui: &mut UiState,
    ev: PointerEvent,
) -> Option<CalcAction> {
    let mut triggered = None;

    for (col, spec) in MEM_KEYS.iter().enumerate() {
        let r = cell_rect(mem_area, 4, 1, col, 0, 5);
        if ui.interact(spec.id, r, ev) {
            triggered = Some(spec.action);
        }
    }

    if keypad_area.w <= 0 || keypad_area.h <= 0 {
        return triggered;
    }

    for row in 0..GRID_ROWS {
        for col in 0..GRID_COLS {
            let spec = &KEYPAD_SPECS[row * GRID_COLS + col];
            let r = cell_rect(keypad_area, GRID_COLS, GRID_ROWS, col, row, 5);
            if ui.interact(spec.id, r, ev) {
                triggered = Some(spec.action);
            }
        }
    }

    triggered
}

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    mem_area: Rect,
    keypad_area: Rect,
) {
    for (col, spec) in MEM_KEYS.iter().enumerate() {
        let r = cell_rect(mem_area, 4, 1, col, 0, 5);
        draw_button(canvas, theme, ui, spec.id, r, spec.label, spec.variant, 1);
    }

    if keypad_area.w <= 0 || keypad_area.h <= 0 {
        return;
    }

    for row in 0..GRID_ROWS {
        for col in 0..GRID_COLS {
            let spec = &KEYPAD_SPECS[row * GRID_COLS + col];
            let r = cell_rect(keypad_area, GRID_COLS, GRID_ROWS, col, row, 5);
            draw_button(canvas, theme, ui, spec.id, r, spec.label, spec.variant, 1);
        }
    }
}
