use libartan_ui::{
    Rect, ViewTree, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H, SIDEBAR_ITEM_HEIGHT,
};

use crate::app::DevicesWindow;
use crate::id;
use crate::models::device_model::{DeviceSection, SIDEBAR_W};

pub struct DeviceLayout;

impl DeviceLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {
        tree.beginLayout();
        let body_h = (height - CSD_HEADER_H).max(0);
        let sidebar = Rect::new(0, CSD_HEADER_H, SIDEBAR_W, body_h);
        let content = Rect::new(
            SIDEBAR_W + 12,
            CSD_HEADER_H + 12,
            (width - SIDEBAR_W - 24).max(320),
            (body_h - 24).max(240),
        );
        tree.register(id::SIDEBAR, sidebar);
        tree.register(id::CONTENT, content);

        // Master-Detail top toolbar inside CONTENT
        let bar = Rect::new(content.x, content.y, content.w, 36);
        let copy_w = 122;
        let copy_r = Rect::new(
            bar.right() - copy_w,
            bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2,
            copy_w,
            BUTTON_HEIGHT_COMPACT,
        );
        let filt_r = Rect::new(
            bar.x,
            bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2,
            (copy_r.x - bar.x - 10).max(120),
            BUTTON_HEIGHT_COMPACT,
        );
        tree.register(id::TOOLBAR, bar);
        tree.register(id::SEARCH_INPUT, filt_r).focusable();
        tree.register(id::BTN_COPY, copy_r).focusable();

        // Master-Detail split panes
        let top = bar.bottom() + 10;
        let avail_h = (content.bottom() - top - 24).max(160);
        let gap = 10;
        let list_w = ((content.w - gap) * 55 / 100).max(220);
        let insp_w = (content.w - gap - list_w).max(220);
        let list_r = Rect::new(content.x, top, list_w, avail_h);
        let insp_r = Rect::new(list_r.right() + gap, top, insp_w, avail_h);
        tree.register(id::DEVICE_LIST, list_r);
        tree.register(id::INSPECTOR, insp_r);

        // Bottom inspector action zone: Open Detail + Copy Entry + 2-up + 1-full contextual actions
        let pad = 12;
        let inner_w = (insp_r.w - pad * 2).max(120);
        let half_w = (inner_w - 6) / 2;
        let btn_h = 28;
        let y3 = insp_r.bottom() - pad - btn_h;
        let y2 = y3 - 6 - btn_h;
        let y1 = y2 - 6 - btn_h;
        let y0 = y1 - 6 - btn_h;

        tree.register(
            id::BTN_OPEN_DETAIL,
            Rect::new(insp_r.x + pad, y0, inner_w, btn_h),
        )
        .focusable();
        tree.register(
            id::BTN_INSP_COPY,
            Rect::new(insp_r.x + pad, y1, inner_w, btn_h),
        )
        .focusable();
        tree.register(id::BTN_ACT_1, Rect::new(insp_r.x + pad, y2, half_w, btn_h))
            .focusable();
        tree.register(
            id::BTN_ACT_2,
            Rect::new(
                insp_r.x + pad + half_w + 6,
                y2,
                inner_w - half_w - 6,
                btn_h,
            ),
        )
        .focusable();
        tree.register(id::BTN_ACT_3, Rect::new(insp_r.x + pad, y3, inner_w, btn_h))
            .focusable();
    }
}

impl DevicesWindow {
    pub(crate) fn header_refresh_btn(&self) -> Rect {
        Rect::new(self.width - 180, 8, 30, 28)
    }

    pub(crate) fn header_settings_btn(&self) -> Rect {
        Rect::new(self.width - 146, 8, 30, 28)
    }

    pub(crate) fn settings_area(&self) -> Rect {
        Rect::new(
            14,
            CSD_HEADER_H + 10,
            (self.width - 28).max(400),
            (self.height - CSD_HEADER_H - 22).max(260),
        )
    }

    pub(crate) fn detail_area(&self) -> Rect {
        self.settings_area()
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

    pub(crate) fn sidebar_viewport(&self) -> Rect {
        let side = self.tree.rectOf(id::SIDEBAR);
        let top = CSD_HEADER_H + 34;
        let bottom = self.sidebar_settings_rect().y - 12;
        Rect::new(side.x, top, SIDEBAR_W, (bottom - top).max(60))
    }

    pub(crate) fn sidebar_sb_track(&self) -> Rect {
        let vp = self.sidebar_viewport();
        Rect::new(vp.right() - 6, vp.y + 4, 4, (vp.h - 8).max(16))
    }

    pub(crate) fn sidebar_content_h() -> i32 {
        4 + (DeviceSection::COUNT as i32) * (SIDEBAR_ITEM_HEIGHT + 4) + 4
    }

    pub(crate) fn sidebar_item_rect(&self, idx: usize) -> Rect {
        let vp = self.sidebar_viewport();
        Rect::new(
            vp.x + 8,
            vp.y + 4 + (idx as i32) * (SIDEBAR_ITEM_HEIGHT + 4) - self.sidebar_scroll.offset,
            SIDEBAR_W - 20,
            SIDEBAR_ITEM_HEIGHT,
        )
    }

    pub(crate) fn inspector_props_viewport(&self) -> Rect {
        let insp = self.tree.rectOf(id::INSPECTOR);
        let y0 = insp.y + 62;
        let y1 = insp.bottom() - 154;
        Rect::new(
            insp.x + 2,
            y0,
            (insp.w - 4).max(80),
            (y1 - y0).max(40),
        )
    }

    /// Returns `(hero_banner, btn_refresh, btn_export, ov_vp, ov_sb, [12 cards], content_h)`.
    pub(crate) fn overview_layout(&self) -> (Rect, Rect, Rect, Rect, Rect, [Rect; 12], i32) {
        let c = self.tree.rectOf(id::CONTENT);
        let banner = Rect::new(c.x, c.y, c.w, 74);
        let exp_w = 122;
        let ref_w = 88;
        let btn_export = Rect::new(banner.right() - exp_w - 14, banner.y + 22, exp_w, 30);
        let btn_refresh = Rect::new(btn_export.x - ref_w - 8, banner.y + 22, ref_w, 30);

        let grid_y = banner.bottom() + 10;
        let vp_h = (c.bottom() - grid_y - 26).max(160);
        let ov_vp = Rect::new(c.x, grid_y, c.w, vp_h);
        let ov_sb = Rect::new(ov_vp.right() - 7, ov_vp.y + 4, 5, (ov_vp.h - 8).max(16));

        let inner_w = (ov_vp.w - 12).max(240);
        let gap_x = 10;
        let gap_y = 10;
        let cw = (inner_w - gap_x) / 2;
        let ch = 84;

        let mut cards = [Rect::default(); 12];
        for i in 0..12 {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            cards[i] = Rect::new(
                ov_vp.x + col * (cw + gap_x),
                ov_vp.y + 2 + row * (ch + gap_y) - self.overview_scroll.offset,
                cw,
                ch,
            );
        }
        let content_h = 2 + 6 * ch + 5 * gap_y + 8;

        (banner, btn_refresh, btn_export, ov_vp, ov_sb, cards, content_h)
    }
}
