use libartan_ui::{Rect, ViewTree, CSD_HEADER_H, SIDEBAR_ITEM_HEIGHT};

use crate::app::ClockApp;
use crate::id;
use crate::models::clock_model::SIDEBAR_W;

pub struct ClockLayout;

impl ClockLayout {
    pub fn build(tree: &mut ViewTree, win_w: i32, win_h: i32) {
        tree.beginLayout();
        let body_h = (win_h - CSD_HEADER_H).max(0);
        tree.register(id::SIDEBAR, Rect::new(0, CSD_HEADER_H, SIDEBAR_W, body_h));
        tree.register(
            id::CONTENT,
            Rect::new(
                SIDEBAR_W + 12,
                CSD_HEADER_H + 12,
                (win_w - SIDEBAR_W - 24).max(240),
                (body_h - 24).max(200),
            ),
        );
    }
}

impl ClockApp {
    pub(crate) fn header_settings_btn(&self) -> Rect {
        Rect::new(self.win_w - 146, 8, 30, 28)
    }

    pub(crate) fn settings_area(&self) -> Rect {
        Rect::new(
            14,
            CSD_HEADER_H + 10,
            (self.win_w - 28).max(400),
            (self.win_h - CSD_HEADER_H - 22).max(240),
        )
    }

    pub(crate) fn sidebar_tab_rect(&self, idx: usize) -> Rect {
        let side = self.tree.rectOf(id::SIDEBAR);
        Rect::new(
            side.x + 8,
            CSD_HEADER_H + 38 + (idx as i32) * (SIDEBAR_ITEM_HEIGHT + 6),
            SIDEBAR_W - 16,
            SIDEBAR_ITEM_HEIGHT,
        )
    }

    pub(crate) fn sidebar_settings_rect(&self) -> Rect {
        let side = self.tree.rectOf(id::SIDEBAR);
        Rect::new(
            side.x + 8,
            side.bottom() - SIDEBAR_ITEM_HEIGHT - 12,
            SIDEBAR_W - 16,
            SIDEBAR_ITEM_HEIGHT,
        )
    }
}
