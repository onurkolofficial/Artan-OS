use libartan_ui::{Rect, ViewTree, CSD_HEADER_H};

use crate::id;

pub struct TermLayout;

impl TermLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32, admin_badge_w: i32) {
        tree.beginLayout();
        tree.register(id::TOP_BAR, Rect::new(0, 0, width.max(0), CSD_HEADER_H));

        // Right utility 28x28 icon pills: Settings & Clear (matching Notepad's 44px CSD header)
        let btn_y = (CSD_HEADER_H - 28) / 2;
        let clear_r = Rect::new((width - 152).max(160), btn_y, 28, 28);
        let settings_r = Rect::new((clear_r.x - 34).max(126), btn_y, 28, 28);
        tree.register(id::BTN_SETTINGS, settings_r).focusable();
        tree.register(id::BTN_CLEAR, clear_r).focusable();

        // Optional left "Administrator / Yönetici" badge pill when launched via "Run as Administrator"
        let start_x = if admin_badge_w > 0 {
            let badge_r = Rect::new(40, (CSD_HEADER_H - 24) / 2, admin_badge_w, 24);
            tree.register(id::ADMIN_BADGE, badge_r);
            badge_r.right() + 8
        } else {
            44
        };

        // Scrollable multi-tab CSD strip zone (managed by Artan UI `TabStrip`)
        let right_lim = (settings_r.x - 10).max(start_x + 64);
        tree.register(
            id::TAB_STRIP,
            Rect::new(start_x, 0, (right_lim - start_x).max(64), CSD_HEADER_H),
        );

        tree.register(
            id::TERM_AREA,
            Rect::new(
                10,
                CSD_HEADER_H + 8,
                (width - 20).max(120),
                (height - CSD_HEADER_H - 16).max(80),
            ),
        )
        .focusable();
    }
}
