use alloc::format;
use alloc::string::String;

use libartan::{
    camera_capture_photo, camera_start_video, camera_stop_video, spawn_app, uptime_ms,
};
use libartan_ui::{ArtanWindow, PointerEvent, SegmentedControl};

use crate::app::CameraApp;
use crate::id;

impl CameraApp {
    pub(crate) fn filter_name(&self) -> String {
        match self.filter_id {
            1 => self.loc.tr("camera.filter_gray", "Grayscale"),
            2 => self.loc.tr("camera.filter_warm", "Warm"),
            3 => self.loc.tr("camera.filter_cool", "Cool"),
            4 => self.loc.tr("camera.filter_sepia", "Sepia"),
            _ => self.loc.tr("camera.filter_normal", "Normal"),
        }
    }

    pub(crate) fn timer_label(&self) -> String {
        match self.timer_mode {
            1 => self.loc.tr("camera.timer_3s", "3s"),
            2 => self.loc.tr("camera.timer_5s", "5s"),
            _ => self.loc.tr("camera.timer_off", "Timer: Off"),
        }
    }

    pub(crate) fn is_recording(&self) -> bool {
        self.status.as_ref().map(|s| s.recording).unwrap_or(false)
    }


    pub(crate) fn sync_config(&self) {
        crate::data::camera_service::apply_config(self.res_mode, self.mirror_x, self.filter_id);
    }

    pub(crate) fn execute_capture_now(&mut self) {
        if self.video_mode {
            if self.is_recording() {
                if let Some(path) = camera_stop_video() {
                    self.last_saved = path.clone();
                    self.status_msg = format!("{}: {}", self.loc.tr("camera.saved", "Saved"), path);
                }
            } else if camera_start_video() {
                self.status_msg = self.loc.tr("camera.rec_started", "Video recording started");
            }
        } else if let Some(path) = camera_capture_photo() {
            self.last_saved = path.clone();
            self.status_msg = format!("{}: {}", self.loc.tr("camera.saved", "Saved"), path);
            self.flash_alpha = 210;
        }
        self.status = crate::data::camera_service::query_status();
    }

    pub(crate) fn trigger_shutter(&mut self) {
        if self.is_recording() {
            self.execute_capture_now();
            return;
        }
        if self.countdown_end_ms > 0 {
            self.countdown_end_ms = 0;
            return;
        }
        let delay_ms = match self.timer_mode {
            1 => 3000,
            2 => 5000,
            _ => 0,
        };
        if delay_ms > 0 {
            self.countdown_end_ms = uptime_ms() + delay_ms;
        } else {
            self.execute_capture_now();
        }
    }

    pub(crate) fn open_last_capture(&self) {
        if self.last_saved.is_empty() {
            return;
        }
        if self.last_saved.ends_with(".avi") {
            let _ = spawn_app("/System/Apps/video.artapp", &self.last_saved);
        } else {
            let _ = spawn_app("/System/Apps/photos.artapp", &self.last_saved);
        }
    }

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let mut dirty = false;
        let btns = self.top_toolbar_rects();
        if self.ui.interact(id::BTN_RES, btns[0], ev) {
            self.res_mode = (self.res_mode + 1) % 3;
            self.sync_config();
            dirty = true;
        }
        if self.ui.interact(id::BTN_TIMER, btns[1], ev) {
            self.timer_mode = (self.timer_mode + 1) % 3;
            dirty = true;
        }
        if self.ui.interact(id::BTN_GRID, btns[2], ev) {
            self.show_grid = !self.show_grid;
            dirty = true;
        }
        if self.ui.interact(id::BTN_MIRROR, btns[3], ev) {
            self.mirror_x = !self.mirror_x;
            self.sync_config();
            dirty = true;
        }
        if self.ui.interact(id::BTN_FILTER, btns[4], ev) {
            self.filter_id = (self.filter_id + 1) % 5;
            self.sync_config();
            dirty = true;
        }

        let seg_r = self.mode_seg_rect();
        let sh_r = self.shutter_rect();
        let gal_r = self.gallery_rect();

        let seg = SegmentedControl::new(id::SEG_MODE, 2);
        if let Some(idx) = seg.interact(&mut self.ui, seg_r, ev) {
            if !self.is_recording() {
                self.video_mode = idx == 1;
                dirty = true;
            }
        }

        if self.ui.interact(id::BTN_SHUTTER, sh_r, ev) {
            self.trigger_shutter();
            dirty = true;
        }

        if !self.last_saved.is_empty() && self.ui.interact(id::BTN_GALLERY, gal_r, ev)
        {
            self.open_last_capture();
            dirty = true;
        }

        self.ui.finish(ev) || dirty
    }

}
