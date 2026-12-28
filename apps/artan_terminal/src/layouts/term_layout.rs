use libartan_ui::{Rect, ViewTree, CSD_HEADER_H};

use crate::id;

pub struct TermLayout;

impl TermLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {
        tree.beginLayout();
        tree.register(id::TOP_BAR, Rect::new(0, 0, width.max(0), CSD_HEADER_H));
        let btn_y = (CSD_HEADER_H - 28) / 2;
        tree.register(id::BTN_COPY, Rect::new((width - 236).max(120), btn_y, 54, 28)).focusable();
        tree.register(id::BTN_CLEAR, Rect::new((width - 176).max(180), btn_y, 56, 28)).focusable();
        tree.register(id::TERM_AREA, Rect::new(10, CSD_HEADER_H + 8, (width - 20).max(120), (height - CSD_HEADER_H - 16).max(80))).focusable();
    }
}
