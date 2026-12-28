use libartan_ui::{Rect, ViewTree, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H};

use crate::id;

pub struct ArchiveLayout;

impl ArchiveLayout {
    pub fn build(tree: &mut ViewTree, win_w: i32, win_h: i32) {
        tree.beginLayout();
        let bar = Rect::new(0, CSD_HEADER_H, win_w, 46);
        let y = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let widths = [62, 102, 106, 98, 98];
        let ids = [
            id::BTN_OPEN,
            id::BTN_EXTRACT_ALL,
            id::BTN_EXTRACT_ONE,
            id::BTN_NEW_ZIP,
            id::BTN_NEW_TAR,
        ];
        tree.register(id::TOOLBAR, bar);
        let mut x = 10;
        for i in 0..5 {
            tree.register(ids[i], Rect::new(x, y, widths[i], BUTTON_HEIGHT_COMPACT)).focusable();
            x += widths[i] + 6;
        }
        let top = CSD_HEADER_H + 54;
        let body_h = (win_h - top - 34).max(120);
        let list_w = ((win_w - 28) * 58 / 100).max(200);
        let list_r = Rect::new(10, top, list_w, body_h);
        let prev_r = Rect::new(list_r.right() + 8, top, (win_w - list_r.right() - 18).max(120), body_h);
        tree.register(id::ARCHIVE_LIST, list_r);
        tree.register(id::PREVIEW_PANE, prev_r);
    }
}
