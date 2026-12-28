use libartan_ui::{Rect, ViewTree, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H};

use crate::app::PhotosApp;
use crate::id;

pub struct PhotoLayout;

impl PhotoLayout {
    pub fn build(tree: &mut ViewTree, win_w: i32, win_h: i32, fullscreen: bool) {
        tree.beginLayout();
        tree.setVisible(id::TOOLBAR, !fullscreen);
        tree.register(id::TOOLBAR, Rect::new(0, CSD_HEADER_H, win_w, 44));
        let vp = if fullscreen {
            Rect::new(0, 0, win_w, win_h)
        } else {
            Rect::new(10, CSD_HEADER_H + 50, (win_w - 20).max(160), (win_h - CSD_HEADER_H - 84).max(120))
        };
        tree.register(id::VIEWPORT, vp);
    }
}

impl PhotosApp {
    pub(crate) fn toolbar_rects(&self) -> (Rect, [Rect; 11]) {
        let bar = Rect::new(0, CSD_HEADER_H, self.win_w, 44);
        let y = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let open_r = Rect::new((self.win_w - 72).max(620), y, 60, BUTTON_HEIGHT_COMPACT);
        let wp_r = Rect::new(open_r.x - 114, y, 108, BUTTON_HEIGHT_COMPACT);
        let out = [
            Rect::new(12, y, 48, BUTTON_HEIGHT_COMPACT),  // Prev
            Rect::new(64, y, 48, BUTTON_HEIGHT_COMPACT),  // Next
            Rect::new(120, y, 28, BUTTON_HEIGHT_COMPACT), // -
            Rect::new(152, y, 42, BUTTON_HEIGHT_COMPACT), // Fit
            Rect::new(198, y, 28, BUTTON_HEIGHT_COMPACT), // +
            Rect::new(234, y, 56, BUTTON_HEIGHT_COMPACT), // Rot
            Rect::new(294, y, 48, BUTTON_HEIGHT_COMPACT), // Flip
            Rect::new(350, y, 62, BUTTON_HEIGHT_COMPACT), // Grid
            Rect::new(418, y, 76, BUTTON_HEIGHT_COMPACT), // Slideshow
            wp_r,                                         // Set Wallpaper
            open_r,                                       // Open
        ];
        (bar, out)
    }

    pub(crate) fn viewport_rect(&self) -> Rect {
        if self.fullscreen {
            Rect::new(0, 0, self.win_w.max(1), self.win_h.max(1))
        } else {
            Rect::new(
                12,
                CSD_HEADER_H + 50,
                (self.win_w - 24).max(160),
                (self.win_h - CSD_HEADER_H - 84).max(120),
            )
        }
    }

}
