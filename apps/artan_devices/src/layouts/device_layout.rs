use libartan_ui::{Rect, ViewTree, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H};

use crate::id;

pub struct DeviceLayout;

impl DeviceLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {
        tree.beginLayout();
        let bar = Rect::new(0, CSD_HEADER_H, width, 46);
        let y = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let copy_r = Rect::new(width - 118, y, 104, BUTTON_HEIGHT_COMPACT);
        let ref_r = Rect::new(copy_r.x - 94, y, 86, BUTTON_HEIGHT_COMPACT);
        let filt_r = Rect::new(14, y, (ref_r.x - 24).max(120), BUTTON_HEIGHT_COMPACT);
        tree.register(id::TOOLBAR, bar);
        tree.register(id::SEARCH_INPUT, filt_r).focusable();
        tree.register(id::BTN_REFRESH, ref_r).focusable();
        tree.register(id::BTN_COPY, copy_r).focusable();

        let top = CSD_HEADER_H + 54;
        let list_r = Rect::new(14, top, (width - 28).max(160), (height - top - 146).max(120));
        let insp_r = Rect::new(14, height - 138, (width - 28).max(160), 110);
        tree.register(id::DEVICE_LIST, list_r);
        tree.register(id::INSPECTOR, insp_r);

        let ay = insp_r.bottom() - BUTTON_HEIGHT_COMPACT - 8;
        let aw = ((insp_r.w - 36) / 3).clamp(92, 160);
        let act_ids = [id::BTN_ACT_1, id::BTN_ACT_2, id::BTN_ACT_3];
        for i in 0..3 {
            tree.register(act_ids[i], Rect::new(insp_r.x + 12 + (i as i32) * (aw + 6), ay, aw, BUTTON_HEIGHT_COMPACT)).focusable();
        }
    }
}
