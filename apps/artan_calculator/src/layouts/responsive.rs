//! # Responsive Calculator Geometry (`layouts/responsive.rs`)
//!
//! Computes adaptive layout bounds for the Display, Memory Strip, Keypad Grid,
//! and optional side-by-side or full-pane History Drawer as the window resizes.

use libartan_ui::Rect;

#[derive(Debug, Clone, Copy)]
pub struct CalcLayout {
    pub header_rect: Rect,
    pub display_rect: Rect,
    pub memory_rect: Rect,
    pub keypad_rect: Rect,
    pub history_rect: Option<Rect>,
    pub side_by_side_history: bool,
}

impl CalcLayout {
    pub fn compute(width: i32, height: i32, show_history: bool) -> Self {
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

        let header_rect = Rect::new(pad, pad, inner_w, header_h);
        let body_y = pad + header_h + 6;
        let body_h = (inner_h - header_h - 6).max(120);

        let display_h = (body_h / 4).clamp(72, 108);
        let memory_h = 28;
        let display_rect = Rect::new(pad, body_y, main_w, display_h);
        let memory_rect = Rect::new(pad, display_rect.bottom() + 6, main_w, memory_h);
        let keypad_y = memory_rect.bottom() + 6;
        let keypad_h = (body_y + body_h - keypad_y).max(80);
        let keypad_rect = Rect::new(pad, keypad_y, main_w, keypad_h);

        let history_rect = if side_by_side {
            Some(Rect::new(pad + main_w + 8, body_y, history_w, body_h))
        } else if show_history {
            Some(Rect::new(pad, keypad_y, main_w, keypad_h))
        } else {
            None
        };

        Self {
            header_rect,
            display_rect,
            memory_rect,
            keypad_rect,
            history_rect,
            side_by_side_history: side_by_side,
        }
    }
}
