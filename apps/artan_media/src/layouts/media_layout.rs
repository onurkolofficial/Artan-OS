use libartan_ui::{Rect, ViewTree, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H};

use crate::app::MediaApp;
use crate::id;

pub struct MediaLayout;

impl MediaLayout {
    pub fn build(tree: &mut ViewTree, win_w: i32, win_h: i32) {
        tree.beginLayout();
        let hero = Rect::new(12, CSD_HEADER_H + 8, (win_w - 24).max(200), 160);
        tree.register(id::HERO_CARD, hero);
        let top = CSD_HEADER_H + 178 + 44 + 40;
        tree.register(id::TRACK_LIST, Rect::new(12, top, (win_w - 24).max(200), (win_h - top - 30).max(80)));
    }
}

impl MediaApp {
    pub(crate) fn hero_rect(&self) -> Rect {
        Rect::new(14, CSD_HEADER_H + 10, (self.win_w - 28).max(240), 178)
    }

    pub(crate) fn control_rects(&self) -> ([Rect; 9], Rect) {
        let top = self.hero_rect();
        let by = top.bottom() - 40;
        let sl_w = if top.w >= 680 { 120 } else { 90 };
        let vol_slider = Rect::new(top.right() - 10 - sl_w, by - 2, sl_w, 32);
        let btns = [
            Rect::new(top.x + 10, by, 68, BUTTON_HEIGHT_COMPACT),  // Play / Pause
            Rect::new(top.x + 82, by, 48, BUTTON_HEIGHT_COMPACT),  // Stop
            Rect::new(top.x + 134, by, 34, BUTTON_HEIGHT_COMPACT), // Prev
            Rect::new(top.x + 172, by, 34, BUTTON_HEIGHT_COMPACT), // Next
            Rect::new(top.x + 210, by, 50, BUTTON_HEIGHT_COMPACT), // Repeat
            Rect::new(top.x + 264, by, 50, BUTTON_HEIGHT_COMPACT), // Shuffle
            Rect::new(top.x + 318, by, 54, BUTTON_HEIGHT_COMPACT), // Chime
            Rect::new(vol_slider.x - 50, by, 44, BUTTON_HEIGHT_COMPACT), // Mute
            Rect::new(top.right() - 134, top.y + 12, 58, BUTTON_HEIGHT_COMPACT), // Open
        ];
        (btns, vol_slider)
    }

    pub(crate) fn scan_btn_rect(&self) -> Rect {
        let top = self.hero_rect();
        Rect::new(top.right() - 70, top.y + 12, 56, BUTTON_HEIGHT_COMPACT)
    }

    pub(crate) fn filter_rect(&self) -> Rect {
        let top = self.hero_rect();
        Rect::new(14, top.bottom() + 10, (self.win_w - 28).max(200), 30)
    }

    pub(crate) fn list_rect(&self) -> Rect {
        let fr = self.filter_rect();
        Rect::new(14, fr.bottom() + 8, (self.win_w - 28).max(200), (self.win_h - fr.bottom() - 36).max(96))
    }

}
