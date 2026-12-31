//! # Responsive Standard / Advanced & Full-Window History Layout (`src/layouts/calc_layout.rs`)

use libartan_ui::{Rect, ViewTree, WidgetId, BUTTON_HEIGHT_COMPACT};

use crate::id;

pub const STD_ROWS: usize = 6;
pub const STD_COLS: usize = 4;

pub const ADV_ROWS: usize = 7;
pub const ADV_COLS: usize = 5;

pub const HISTORY_ITEM_H: i32 = 52;
pub const HISTORY_ITEM_GAP: i32 = 6;

pub const MEM_IDS: [WidgetId; 4] = [id::MEM_MC, id::MEM_MR, id::MEM_ADD, id::MEM_SUB];

pub const STD_KEYPAD_IDS: [WidgetId; STD_ROWS * STD_COLS] = [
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

pub const ADV_KEYPAD_IDS: [WidgetId; ADV_ROWS * ADV_COLS] = [
    id::KEY_SIN,
    id::KEY_COS,
    id::KEY_TAN,
    id::KEY_PI,
    id::KEY_E,
    id::KEY_POW,
    id::KEY_LOG,
    id::KEY_LN,
    id::KEY_FACT,
    id::KEY_BACKSPACE,
    id::KEY_SQR,
    id::KEY_SQRT,
    id::KEY_RECIP,
    id::KEY_C,
    id::KEY_DIV,
    id::KEY_POW10,
    id::KEY_7,
    id::KEY_8,
    id::KEY_9,
    id::KEY_MUL,
    id::KEY_ABS,
    id::KEY_4,
    id::KEY_5,
    id::KEY_6,
    id::KEY_SUB,
    id::KEY_MOD,
    id::KEY_1,
    id::KEY_2,
    id::KEY_3,
    id::KEY_ADD,
    id::KEY_PERCENT,
    id::KEY_SIGN,
    id::KEY_0,
    id::KEY_DOT,
    id::KEY_EQ,
];

const ALL_SCI_ONLY_IDS: [WidgetId; 12] = [
    id::KEY_SIN,
    id::KEY_COS,
    id::KEY_TAN,
    id::KEY_PI,
    id::KEY_E,
    id::KEY_POW,
    id::KEY_LOG,
    id::KEY_LN,
    id::KEY_FACT,
    id::KEY_ABS,
    id::KEY_POW10,
    id::KEY_MOD,
];

#[derive(Debug, Clone, Copy)]
pub struct CalcLayout {
    pub history_viewport: Rect,
}

impl CalcLayout {
    pub fn build(
        tree: &mut ViewTree,
        width: i32,
        height: i32,
        show_history: bool,
        scientific_mode: bool,
    ) -> Self {
        tree.beginLayout();

        let pad = 8;
        let header_h = 30;
        let inner_w = (width - pad * 2).max(160);
        let inner_h = (height - pad * 2).max(160);

        let header = Rect::new(pad, pad, inner_w, header_h);
        let hist_w = 88;
        let seg_w = (inner_w - hist_w - 34).clamp(132, 184);
        let mode_seg = Rect::new(header.x, header.y, seg_w, header_h);
        let btn_hist = Rect::new(header.right() - hist_w, header.y, hist_w, header_h);
        tree.register(id::HEADER, header);
        tree.register(id::MODE_SEG, mode_seg);
        tree.register(id::BTN_HISTORY, btn_hist).focusable();

        let body_y = pad + header_h + 8;
        let body_h = (inner_h - header_h - 8).max(120);

        let show_calc = !show_history;
        tree.setVisible(id::DISPLAY_CARD, show_calc);
        tree.setVisible(id::MEM_STRIP, show_calc);
        tree.setVisible(id::KEYPAD_GRID, show_calc);

        if show_calc {
            let display_h = if scientific_mode {
                (body_h / 5).clamp(66, 94)
            } else {
                (body_h / 4).clamp(74, 108)
            };
            let memory_h = 28;
            let display = Rect::new(pad, body_y, inner_w, display_h);
            let mem_strip = Rect::new(pad, display.bottom() + 6, inner_w, memory_h);
            let keypad_y = mem_strip.bottom() + 6;
            let keypad_h = (body_y + body_h - keypad_y).max(100);
            let keypad = Rect::new(pad, keypad_y, inner_w, keypad_h);

            tree.register(id::DISPLAY_CARD, display);
            tree.register(id::MEM_STRIP, mem_strip);
            tree.register(id::KEYPAD_GRID, keypad);

            let mem_cols = if scientific_mode { 5 } else { 4 };
            for (col, &mid) in MEM_IDS.iter().enumerate() {
                let r = cell_rect(mem_strip, mem_cols, 1, col, 0, 5);
                tree.setVisible(mid, true);
                tree.register(mid, r).focusable();
            }
            tree.setVisible(id::BTN_ANGLE_MODE, scientific_mode);
            if scientific_mode {
                let r = cell_rect(mem_strip, 5, 1, 4, 0, 5);
                tree.register(id::BTN_ANGLE_MODE, r).focusable();
            }

            if scientific_mode {
                tree.setVisible(id::KEY_CE, false);
                for row in 0..ADV_ROWS {
                    for col in 0..ADV_COLS {
                        let kid = ADV_KEYPAD_IDS[row * ADV_COLS + col];
                        tree.setVisible(kid, true);
                        let r = cell_rect(keypad, ADV_COLS, ADV_ROWS, col, row, 4);
                        tree.register(kid, r).focusable();
                    }
                }
            } else {
                for &sid in &ALL_SCI_ONLY_IDS {
                    tree.setVisible(sid, false);
                }
                for row in 0..STD_ROWS {
                    for col in 0..STD_COLS {
                        let kid = STD_KEYPAD_IDS[row * STD_COLS + col];
                        tree.setVisible(kid, true);
                        let r = cell_rect(keypad, STD_COLS, STD_ROWS, col, row, 5);
                        tree.register(kid, r).focusable();
                    }
                }
            }
        } else {
            for &mid in &MEM_IDS {
                tree.setVisible(mid, false);
            }
            tree.setVisible(id::BTN_ANGLE_MODE, false);
            for &kid in &STD_KEYPAD_IDS {
                tree.setVisible(kid, false);
            }
            for &sid in &ALL_SCI_ONLY_IDS {
                tree.setVisible(sid, false);
            }
        }

        // Full-window History Panel occupying the entire body area
        tree.setVisible(id::HISTORY_DRAWER, show_history);
        tree.setVisible(id::BTN_HIST_BACK, show_history);
        tree.setVisible(id::BTN_CLEAR_HISTORY, show_history);
        let history_viewport = if show_history {
            let h_rect = Rect::new(pad, body_y, inner_w, body_h);
            tree.register(id::HISTORY_DRAWER, h_rect).with_z(5);
            let back_r = Rect::new(h_rect.x + 8, h_rect.y + 8, 74, BUTTON_HEIGHT_COMPACT);
            let clear_r = Rect::new(h_rect.right() - 80, h_rect.y + 8, 72, BUTTON_HEIGHT_COMPACT);
            tree.register(id::BTN_HIST_BACK, back_r).focusable().with_z(6);
            tree.register(id::BTN_CLEAR_HISTORY, clear_r)
                .focusable()
                .with_z(6);
            Rect::new(
                h_rect.x + 6,
                h_rect.y + 46,
                (h_rect.w - 12).max(80),
                (h_rect.h - 52).max(40),
            )
        } else {
            Rect::default()
        };

        Self { history_viewport }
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
