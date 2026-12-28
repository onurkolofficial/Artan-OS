use alloc::format;
use alloc::string::String;

use libartan_ui::{ArtanWindow, Rect, ViewTree, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H};

use crate::app::VideoApp;
use crate::id;
use crate::models::video_model::TAG_OPEN;

pub struct VideoLayout;

impl VideoLayout {
    pub fn build(tree: &mut ViewTree, win_w: i32, win_h: i32, show_playlist: bool, fullscreen: bool) {
        tree.beginLayout();
        let vp = if fullscreen {
            Rect::new(0, 0, win_w, (win_h - 72).max(120))
        } else {
            let drawer_w = if show_playlist { 210 } else { 0 };
            Rect::new(10, CSD_HEADER_H + 8, (win_w - 20 - drawer_w).max(180), (win_h - CSD_HEADER_H - 92).max(120))
        };
        tree.register(id::VIEWPORT, vp);
        tree.setVisible(id::DRAWER, show_playlist && !fullscreen);
    }
}

impl VideoApp {
    pub(crate) fn viewport_rect(&self) -> Rect {
        if self.fullscreen {
            Rect::new(0, 0, self.win_w.max(1), self.win_h.max(1))
        } else {
            let dw = self.drawer_width();
            let gap = if dw > 0 { 10 } else { 0 };
            Rect::new(
                14,
                CSD_HEADER_H + 10,
                (self.win_w - 28 - dw - gap).max(160),
                (self.win_h - CSD_HEADER_H - 108).max(120),
            )
        }
    }

    pub(crate) fn drawer_rect(&self) -> Rect {
        let dw = self.drawer_width();
        if dw <= 0 {
            return Rect::new(0, 0, 0, 0);
        }
        let vp = self.viewport_rect();
        Rect::new(vp.right() + 10, vp.y, dw, vp.h)
    }

    pub(crate) fn scrubber_rect(&self) -> Rect {
        Rect::new(16, self.win_h - 82, (self.win_w - 32).max(120), 14)
    }

    pub(crate) fn transport_rects(&self) -> (Rect, [Rect; 8]) {
        let bar = Rect::new(0, self.win_h - 56, self.win_w, 48);
        let y = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let open_r = Rect::new((self.win_w - 76).max(460), y, 62, BUTTON_HEIGHT_COMPACT);
        let fs_r = Rect::new(open_r.x - 56, y, 50, BUTTON_HEIGHT_COMPACT);
        let pl_r = Rect::new(fs_r.x - 76, y, 70, BUTTON_HEIGHT_COMPACT);
        let btns = [
            Rect::new(14, y, 74, BUTTON_HEIGHT_COMPACT),  // Play / Pause
            Rect::new(94, y, 38, BUTTON_HEIGHT_COMPACT),  // |<
            Rect::new(138, y, 38, BUTTON_HEIGHT_COMPACT), // >|
            Rect::new(184, y, 56, BUTTON_HEIGHT_COMPACT), // Loop
            Rect::new(246, y, 50, BUTTON_HEIGHT_COMPACT), // Speed
            pl_r,                                         // Playlist
            fs_r,                                         // F11
            open_r,                                       // Open
        ];
        (bar, btns)
    }

    pub(crate) fn scrub_at(&mut self, mx: i32) {
        let total = self.meta.as_ref().map(|m| m.frame_count).unwrap_or(0);
        if total <= 1 {
            return;
        }
        let sc = self.scrubber_rect();
        let rel = (mx - sc.x).clamp(0, sc.w.max(1));
        let target = ((rel as u64 * (total - 1) as u64) / sc.w.max(1) as u64) as u32;
        self.decode_frame(target);
    }

    pub(crate) fn open_dialog(&mut self, win: &ArtanWindow) {
        let title = self.loc.tr("video.open", "Open Video");
        let start = Self::user_videos_dir();
        if !win.openFileDialog(TAG_OPEN, &title, &start) {
            let def = self.playlist.get(self.cur_idx).cloned().unwrap_or(start);
            let body = self.loc.tr("video.open_prompt", "Enter VFS video file path:");
            self.modal
                .open_prompt(TAG_OPEN, &title, &body, &def, "/Artan/Users/...", &title);
        }
    }

    pub(crate) fn fmt_timecode(frame: u32, fps: u32) -> String {
        let secs = frame / fps.max(1);
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

}
