use libartan_ui::{Rect, ViewTree, CSD_HEADER_H};

use crate::app::PhotosApp;
use crate::id;

pub struct PhotoLayout;

impl PhotoLayout {
    pub fn build(
        tree: &mut ViewTree,
        win_w: i32,
        win_h: i32,
        show_info: bool,
        fullscreen: bool,
    ) {
        tree.beginLayout();
        let dock = Rect::new(12, win_h - 58, (win_w - 24).max(320), 46);
        tree.setVisible(id::DOCK, !fullscreen);
        tree.register(id::DOCK, dock);
        let vp = if fullscreen {
            Rect::new(0, 0, win_w.max(1), win_h.max(1))
        } else {
            let iw = if show_info && win_w >= 680 { 254 } else { 0 };
            Rect::new(
                12,
                CSD_HEADER_H + 10,
                (win_w - 24 - iw).max(160),
                (win_h - CSD_HEADER_H - 78).max(140),
            )
        };
        tree.register(id::VIEWPORT, vp);
    }
}

impl PhotosApp {
    pub(crate) fn header_settings_btn(&self) -> Rect {
        Rect::new(self.win_w - 146, 8, 30, 28)
    }

    pub(crate) fn header_fs_btn(&self) -> Rect {
        Rect::new(self.win_w - 180, 8, 30, 28)
    }

    pub(crate) fn header_info_btn(&self) -> Rect {
        Rect::new(self.win_w - 214, 8, 30, 28)
    }

    pub(crate) fn header_grid_btn(&self) -> Rect {
        Rect::new(self.win_w - 248, 8, 30, 28)
    }

    pub(crate) fn header_open_btn(&self) -> Rect {
        Rect::new(self.win_w - 282, 8, 30, 28)
    }

    pub(crate) fn header_home_btn(&self) -> Rect {
        Rect::new(self.win_w - 316, 8, 30, 28)
    }

    pub(crate) fn header_buttons(&self) -> [Rect; 6] {
        [
            self.header_home_btn(),
            self.header_open_btn(),
            self.header_grid_btn(),
            self.header_info_btn(),
            self.header_fs_btn(),
            self.header_settings_btn(),
        ]
    }

    pub(crate) fn settings_area(&self) -> Rect {
        Rect::new(
            14,
            CSD_HEADER_H + 10,
            (self.win_w - 28).max(400),
            (self.win_h - CSD_HEADER_H - 22).max(260),
        )
    }

    /// Returns `(hero_banner, btn_open, [4 library folder cards], recent_grid_rect)`.
    pub(crate) fn home_layout(&self) -> (Rect, Rect, [Rect; 4], Rect) {
        let area = self.settings_area();
        let hero = Rect::new(area.x, area.y, area.w, 74);
        let open_w = 148;
        let btn_open = Rect::new(hero.right() - open_w - 14, hero.y + 21, open_w, 32);

        let cards_y = hero.bottom() + 12;
        let gap = 10;
        let cw = (area.w - gap * 3) / 4;
        let ch = 70;
        let mut cards = [Rect::default(); 4];
        for i in 0..4 {
            cards[i] = Rect::new(area.x + (i as i32) * (cw + gap), cards_y, cw, ch);
        }

        let grid_y = cards_y + ch + 34;
        let grid_r = Rect::new(area.x, grid_y, area.w, (area.bottom() - grid_y).max(100));
        (hero, btn_open, cards, grid_r)
    }

    pub(crate) fn info_width(&self) -> i32 {
        if self.show_info && !self.fullscreen && !self.home_mode && self.win_w >= 680 {
            244
        } else {
            0
        }
    }

    pub(crate) fn viewport_rect(&self) -> Rect {
        if self.fullscreen {
            Rect::new(0, 0, self.win_w.max(1), self.win_h.max(1))
        } else {
            let iw = self.info_width();
            let gap = if iw > 0 { 10 } else { 0 };
            Rect::new(
                12,
                CSD_HEADER_H + 10,
                (self.win_w - 24 - iw - gap).max(160),
                (self.win_h - CSD_HEADER_H - 78).max(140),
            )
        }
    }

    pub(crate) fn grid_header_rect(&self) -> Rect {
        let vp = self.viewport_rect();
        Rect::new(vp.x, vp.y, vp.w, 36)
    }

    pub(crate) fn grid_refresh_btn_rect(&self) -> Rect {
        let gh = self.grid_header_rect();
        Rect::new(gh.right() - 34, gh.y + 5, 26, 26)
    }

    pub(crate) fn grid_body_rect(&self) -> Rect {
        let vp = self.viewport_rect();
        Rect::new(vp.x, vp.y + 42, vp.w, (vp.h - 42).max(80))
    }

    pub(crate) fn info_rect(&self) -> Rect {
        let iw = self.info_width();
        if iw <= 0 {
            return Rect::default();
        }
        let vp = self.viewport_rect();
        Rect::new(vp.right() + 10, vp.y, iw, vp.h)
    }

    pub(crate) fn info_viewport_rect(&self) -> Rect {
        let ir = self.info_rect();
        if ir.w <= 0 {
            return Rect::default();
        }
        Rect::new(ir.x + 4, ir.y + 44, (ir.w - 8).max(60), (ir.h - 126).max(40))
    }

    pub(crate) fn info_copy_btn_rect(&self) -> Rect {
        let ir = self.info_rect();
        Rect::new(ir.x + 12, ir.bottom() - 72, (ir.w - 24).max(80), 28)
    }

    pub(crate) fn info_wp_btn_rect(&self) -> Rect {
        let ir = self.info_rect();
        Rect::new(ir.x + 12, ir.bottom() - 38, (ir.w - 24).max(80), 28)
    }

    pub(crate) fn nav_prev_rect(&self) -> Rect {
        let vp = self.viewport_rect();
        Rect::new(vp.x + 14, vp.y + (vp.h - 36) / 2, 36, 36)
    }

    pub(crate) fn nav_next_rect(&self) -> Rect {
        let vp = self.viewport_rect();
        Rect::new(vp.right() - 50, vp.y + (vp.h - 36) / 2, 36, 36)
    }

    pub(crate) fn empty_open_btn_rect(&self) -> Rect {
        let vp = self.viewport_rect();
        Rect::new(vp.x + (vp.w - 180) / 2, vp.y + vp.h / 2 + 34, 180, 34)
    }

    pub(crate) fn fs_exit_btn_rect(&self) -> Rect {
        Rect::new(self.win_w - 156, 14, 142, 32)
    }

    pub(crate) fn dock_rect(&self) -> Rect {
        Rect::new(12, self.win_h - 58, (self.win_w - 24).max(320), 46)
    }

    /// Returns `(dock_rect, counter_rect, [prev, next, zout, zfit, zin, rot_ccw, rot_cw, flip_h, flip_v, slide, wp])`.
    pub(crate) fn dock_rects(&self) -> (Rect, Rect, [Rect; 11]) {
        let dock = self.dock_rect();
        let y = dock.y + 8;
        let h = 30;

        // Left navigation cluster
        let prev = Rect::new(dock.x + 10, y, 32, h);
        let counter = Rect::new(prev.right() + 4, y, 50, h);
        let next = Rect::new(counter.right() + 4, y, 32, h);

        // Right action cluster
        let wp_w = if dock.w >= 760 { 136 } else { 108 };
        let slide_w = if dock.w >= 760 { 88 } else { 72 };
        let wp = Rect::new(dock.right() - wp_w - 10, y, wp_w, h);
        let slide = Rect::new(wp.x - slide_w - 6, y, slide_w, h);

        // Center studio cluster (SVG Icon buttons: ZoomOut / Fit / ZoomIn | RotCCW / RotCW / FlipH / FlipV)
        let zb = 32;
        let zfit_w = 50;
        let tr_w = 32;
        let cluster_w = zb + 4 + zfit_w + 4 + zb + 14 + tr_w * 4 + 4 * 3;
        let avail_x0 = next.right() + 8;
        let avail_x1 = slide.x - 8;
        let cx0 = (avail_x0 + ((avail_x1 - avail_x0 - cluster_w) / 2)).max(avail_x0);

        let zout = Rect::new(cx0, y, zb, h);
        let zfit = Rect::new(zout.right() + 4, y, zfit_w, h);
        let zin = Rect::new(zfit.right() + 4, y, zb, h);
        let rot_ccw = Rect::new(zin.right() + 14, y, tr_w, h);
        let rot_cw = Rect::new(rot_ccw.right() + 4, y, tr_w, h);
        let flip_h = Rect::new(rot_cw.right() + 4, y, tr_w, h);
        let flip_v = Rect::new(flip_h.right() + 4, y, tr_w, h);

        (
            dock,
            counter,
            [
                prev, next, zout, zfit, zin, rot_ccw, rot_cw, flip_h, flip_v, slide, wp,
            ],
        )
    }
}
