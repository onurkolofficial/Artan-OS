use alloc::format;
use alloc::string::String;

use libartan_ui::{ArtanWindow, Rect, ViewTree, CSD_HEADER_H};

use crate::app::VideoApp;
use crate::id;
use crate::models::video_model::{VideoSidePanel, TAG_OPEN};

pub struct VideoLayout;

impl VideoLayout {
    pub fn build(
        tree: &mut ViewTree,
        win_w: i32,
        win_h: i32,
        show_drawer: bool,
        fullscreen: bool,
    ) {
        tree.beginLayout();
        let vp = if fullscreen {
            Rect::new(0, 0, win_w.max(1), win_h.max(1))
        } else {
            let drawer_w = if show_drawer && win_w >= 680 { 254 } else { 0 };
            Rect::new(
                12,
                CSD_HEADER_H + 10,
                (win_w - 24 - drawer_w).max(180),
                (win_h - CSD_HEADER_H - 102).max(140),
            )
        };
        tree.register(id::VIEWPORT, vp);
        tree.setVisible(id::DRAWER, show_drawer && !fullscreen && win_w >= 680);
    }
}

impl VideoApp {
    pub(crate) fn header_settings_btn(&self) -> Rect {
        Rect::new(self.win_w - 146, 8, 30, 28)
    }

    pub(crate) fn header_fs_btn(&self) -> Rect {
        Rect::new(self.win_w - 180, 8, 30, 28)
    }

    pub(crate) fn header_playlist_btn(&self) -> Rect {
        Rect::new(self.win_w - 214, 8, 30, 28)
    }

    pub(crate) fn header_info_btn(&self) -> Rect {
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
            self.header_info_btn(),
            self.header_playlist_btn(),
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

    /// Returns `(hero_banner, btn_open, [3 library folder cards], videos_list_rect)`.
    pub(crate) fn home_layout(&self) -> (Rect, Rect, [Rect; 3], Rect) {
        let area = self.settings_area();
        let hero = Rect::new(area.x, area.y, area.w, 74);
        let open_w = 148;
        let btn_open = Rect::new(hero.right() - open_w - 14, hero.y + 21, open_w, 32);

        let cards_y = hero.bottom() + 12;
        let gap = 10;
        let cw = (area.w - gap * 2) / 3;
        let ch = 70;
        let mut cards = [Rect::default(); 3];
        for i in 0..3 {
            cards[i] = Rect::new(area.x + (i as i32) * (cw + gap), cards_y, cw, ch);
        }

        let list_y = cards_y + ch + 34;
        let list_r = Rect::new(area.x, list_y, area.w, (area.bottom() - list_y).max(100));
        (hero, btn_open, cards, list_r)
    }

    pub(crate) fn drawer_width(&self) -> i32 {
        if self.side_panel != VideoSidePanel::None
            && !self.fullscreen
            && !self.home_mode
            && self.win_w >= 680
        {
            244
        } else {
            0
        }
    }

    pub(crate) fn viewport_rect(&self) -> Rect {
        if self.fullscreen {
            Rect::new(0, 0, self.win_w.max(1), self.win_h.max(1))
        } else {
            let dw = self.drawer_width();
            let gap = if dw > 0 { 10 } else { 0 };
            Rect::new(
                12,
                CSD_HEADER_H + 10,
                (self.win_w - 24 - dw - gap).max(160),
                (self.win_h - CSD_HEADER_H - 104).max(140),
            )
        }
    }

    pub(crate) fn drawer_rect(&self) -> Rect {
        let dw = self.drawer_width();
        if dw <= 0 {
            return Rect::default();
        }
        let vp = self.viewport_rect();
        Rect::new(vp.right() + 10, vp.y, dw, vp.h)
    }

    pub(crate) fn drawer_list_rect(&self) -> Rect {
        let dr = self.drawer_rect();
        if dr.w <= 0 {
            return Rect::default();
        }
        Rect::new(dr.x + 8, dr.y + 44, (dr.w - 16).max(60), (dr.h - 52).max(60))
    }

    pub(crate) fn drawer_refresh_rect(&self) -> Rect {
        let dr = self.drawer_rect();
        Rect::new(dr.right() - 34, dr.y + 8, 26, 26)
    }

    pub(crate) fn info_viewport_rect(&self) -> Rect {
        let dr = self.drawer_rect();
        if dr.w <= 0 {
            return Rect::default();
        }
        Rect::new(dr.x + 4, dr.y + 44, (dr.w - 8).max(60), (dr.h - 92).max(40))
    }

    pub(crate) fn info_copy_btn_rect(&self) -> Rect {
        let dr = self.drawer_rect();
        Rect::new(dr.x + 12, dr.bottom() - 40, (dr.w - 24).max(80), 28)
    }

    pub(crate) fn empty_open_btn_rect(&self) -> Rect {
        let vp = self.viewport_rect();
        Rect::new(vp.x + (vp.w - 164) / 2, vp.y + vp.h / 2 + 34, 164, 34)
    }

    pub(crate) fn fs_exit_btn_rect(&self) -> Rect {
        Rect::new(self.win_w - 156, 14, 142, 32)
    }

    /// Bottom frosted transport dock card (`h = 72`).
    pub(crate) fn dock_rect(&self) -> Rect {
        Rect::new(12, self.win_h - 84, (self.win_w - 24).max(320), 72)
    }

    /// Scrubber hit area inside the top strip of the transport dock.
    pub(crate) fn scrubber_rect(&self) -> Rect {
        let dock = self.dock_rect();
        let left_pad = 58;
        let right_pad = if self.prefs.show_frame_counter { 142 } else { 58 };
        Rect::new(
            dock.x + left_pad,
            dock.y + 7,
            (dock.w - left_pad - right_pad).max(100),
            18,
        )
    }

    /// Returns `(dock_rect, [prev_vid, prev_f, play, next_f, next_vid, loop, speed, scale])`.
    pub(crate) fn transport_rects(&self) -> (Rect, [Rect; 8]) {
        let dock = self.dock_rect();
        let y = dock.y + 33;
        let h = 30;

        // Left playback cluster (SVG outline icon buttons)
        let prev_vid = Rect::new(dock.x + 12, y, 34, h);
        let prev_f = Rect::new(prev_vid.right() + 6, y, 34, h);
        let play = Rect::new(prev_f.right() + 8, y, 92, h);
        let next_f = Rect::new(play.right() + 8, y, 34, h);
        let next_vid = Rect::new(next_f.right() + 6, y, 34, h);

        // Right utility cluster (SVG icon buttons + speed badge)
        let scale = Rect::new(dock.right() - 46, y, 34, h);
        let speed = Rect::new(scale.x - 62, y, 56, h);
        let lp = Rect::new(speed.x - 40, y, 34, h);

        (
            dock,
            [prev_vid, prev_f, play, next_f, next_vid, lp, speed, scale],
        )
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
        let title = self.loc.tr("video.open_title", "Open Video");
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
