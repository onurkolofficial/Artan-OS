use libartan_ui::{Rect, ViewTree, CSD_HEADER_H};

use crate::id;

pub struct ClockLayout;

impl ClockLayout {
    pub fn build(tree: &mut ViewTree, win_w: i32, win_h: i32) {
        tree.beginLayout();
        tree.register(id::BODY, Rect::new(0, CSD_HEADER_H, win_w.max(0), (win_h - CSD_HEADER_H).max(0)));
    }
}
