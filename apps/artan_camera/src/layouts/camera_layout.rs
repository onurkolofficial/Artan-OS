use libartan_ui::{Rect, ViewTree, CSD_HEADER_H};

use crate::app::CameraApp;
use crate::id;

pub struct CameraLayout;

impl CameraLayout {
    pub fn build(tree: &mut ViewTree, win_w: i32, win_h: i32) {
        tree.beginLayout();
        let vf = Rect::new(14, CSD_HEADER_H + 50, (win_w - 28).max(200), (win_h - CSD_HEADER_H - 144).max(140));
        tree.register(id::VIEWFINDER, vf);
        tree.register(id::BOTTOM_BAR, Rect::new(14, win_h - 84, (win_w - 28).max(200), 72));
    }
}

impl CameraApp {
    pub(crate) fn top_toolbar_rects(&self) -> [Rect; 5] {
        let y = CSD_HEADER_H + 10;
        let mut x = 18;
        let ws = [86, 126, 86, 86, 114];
        let mut out = [Rect::default(); 5];
        for i in 0..5 {
            out[i] = Rect::new(x, y, ws[i], 34);
            x += ws[i] + 8;
        }
        out
    }

    pub(crate) fn viewfinder_rect(&self) -> Rect {
        let top = CSD_HEADER_H + 54;
        let bot = self.height - 96;
        Rect::new(18, top, (self.width - 36).max(160), (bot - top).max(140))
    }

    pub(crate) fn bottom_bar_rect(&self) -> Rect {
        Rect::new(18, self.height - 84, (self.width - 36).max(200), 70)
    }

    pub(crate) fn shutter_rect(&self) -> Rect {
        let b = self.bottom_bar_rect();
        Rect::new(b.x + b.w / 2 - 28, b.y + (b.h - 56) / 2, 56, 56)
    }

    pub(crate) fn mode_seg_rect(&self) -> Rect {
        let sh = self.shutter_rect();
        let gal = self.gallery_rect();
        let avail = (sh.x - 10) - (gal.right() + 10);
        let seg_w = avail.clamp(120, 168);
        Rect::new(sh.x - seg_w - 10, sh.y + 10, seg_w, 36)
    }

    pub(crate) fn gallery_rect(&self) -> Rect {
        let b = self.bottom_bar_rect();
        Rect::new(b.x + 10, b.y + (b.h - 38) / 2, 112, 38)
    }

}
