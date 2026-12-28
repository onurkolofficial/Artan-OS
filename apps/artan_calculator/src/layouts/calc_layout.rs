//! # Responsive Calculator Layout (`src/layouts/calc_layout.rs`)
//!
//! Computes all adaptive geometry once and registers every UI element into
//! [`ViewTree`] so views access elements solely through `tree.getById(...)`.

use libartan_ui::{Rect, ViewTree, WidgetId, BUTTON_HEIGHT_COMPACT};

use crate::id;

pub const GRID_ROWS: usize = 6;
pub const GRID_COLS: usize = 4;
pub const HISTORY_ITEM_H: i32 = 42;

pub const MEM_IDS: [WidgetId; 4] = [id::MEM_MC, id::MEM_MR, id::MEM_ADD, id::MEM_SUB];

pub const KEYPAD_IDS: [WidgetId; GRID_ROWS * GRID_COLS] = [
    id::KEY_PERCENT,
    id::KEY_CE,
    id::KEY_C,
    id::KEY_BACKSPACE,
    id::KEY_RECIP,
    id::KEY_SQR,
    id::KEY_SQRT,
    id::KEY_DIV,
    id::KEY_7,
    id::KEY_8,
    id::KEY_9,
    id::KEY_MUL,
    id::KEY_4,
    id::KEY_5,
    id::KEY_6,
    id::KEY_SUB,
    id::KEY_1,
    id::KEY_2,
    id::KEY_3,
    id::KEY_ADD,
    id::KEY_SIGN,
    id::KEY_0,
    id::KEY_DOT,
    id::KEY_EQ,
];

#[derive(Debug, Clone, Copy)]
pub struct CalcLayout {
    pub side_by_side_history: bool,
    pub visible_history_rows: usize,
}

impl CalcLayout {
    pub fn build(
        tree: &mut ViewTree,
        width: i32,
        height: i32,
        show_history: bool,
        history_len: usize,
    ) -> Self {
        tree.beginLayout();

        let pad = 8;
        let header_h = 26;
        let inner_w = (width - pad * 2).max(160);
        let inner_h = (height - pad * 2).max(160);

        let side_by_side = show_history && width >= 490;
        let history_w = if side_by_side {
            (inner_w / 3).clamp(150, 220)
        } else {
            0
        };
        let main_w = if side_by_side {
            inner_w - history_w - 8
        } else {
            inner_w
        };

        let header = Rect::new(pad, pad, inner_w, header_h);
        let btn_hist = Rect::new(header.right() - 88, header.y, 88, header.h);
        tree.register(id::HEADER, header);
        tree.register(id::BTN_HISTORY, btn_hist).focusable();

        let body_y = pad + header_h + 6;
        let body_h = (inner_h - header_h - 6).max(120);
        let display_h = (body_h / 4).clamp(72, 108);
        let memory_h = 28;

        let display = Rect::new(pad, body_y, main_w, display_h);
        let mem_strip = Rect::new(pad, display.bottom() + 6, main_w, memory_h);
        let keypad_y = mem_strip.bottom() + 6;
        let keypad_h = (body_y + body_h - keypad_y).max(80);
        let keypad = Rect::new(pad, keypad_y, main_w, keypad_h);

        tree.register(id::DISPLAY_CARD, display);
        tree.register(id::MEM_STRIP, mem_strip);

        for (col, &mid) in MEM_IDS.iter().enumerate() {
            let r = cell_rect(mem_strip, 4, 1, col, 0, 5);
            tree.register(mid, r).focusable();
        }

        let show_keypad = !show_history || side_by_side;
        tree.setVisible(id::KEYPAD_GRID, show_keypad);
        tree.register(id::KEYPAD_GRID, keypad);
        for row in 0..GRID_ROWS {
            for col in 0..GRID_COLS {
                let kid = KEYPAD_IDS[row * GRID_COLS + col];
                tree.setVisible(kid, show_keypad);
                let r = cell_rect(keypad, GRID_COLS, GRID_ROWS, col, row, 5);
                tree.register(kid, r).focusable();
            }
        }

        let mut visible_history_rows = 0usize;
        tree.setVisible(id::HISTORY_DRAWER, show_history);
        tree.setVisible(id::BTN_CLEAR_HISTORY, show_history);
        if show_history {
            let h_rect = if side_by_side {
                Rect::new(pad + main_w + 8, body_y, history_w, body_h)
            } else {
                keypad
            };
            tree.register(id::HISTORY_DRAWER, h_rect).with_z(5);
            let clear_r = Rect::new(h_rect.right() - 78, h_rect.y + 6, 70, BUTTON_HEIGHT_COMPACT);
            tree.register(id::BTN_CLEAR_HISTORY, clear_r)
                .focusable()
                .with_z(6);

            let max_rows = ((h_rect.h - 52) / (HISTORY_ITEM_H + 4)).max(0) as usize;
            visible_history_rows = history_len.min(max_rows);
            for idx in 0..visible_history_rows {
                let item_r = Rect::new(
                    h_rect.x + 8,
                    h_rect.y + 46 + (idx as i32) * (HISTORY_ITEM_H + 4),
                    h_rect.w - 16,
                    HISTORY_ITEM_H,
                );
                tree.register(id::history_item(idx), item_r)
                    .focusable()
                    .with_z(6)
                    .with_tag(idx as u32);
            }
        }

        Self {
            side_by_side_history: side_by_side,
            visible_history_rows,
        }
    }
}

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
