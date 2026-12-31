use alloc::format;
use alloc::string::String;

use libartan::{
    camera_capture_photo, camera_start_video, camera_stop_video, cursor_kind, spawn_app, uptime_ms,
};
use libartan_ui::{ArtanWindow, PointerEvent, Rect, SegmentedControl, WidgetId};

use crate::app::CameraApp;
use crate::data::camera_service::{self, ShutterSound};
use crate::id;
use crate::models::camera_model::{GridOverlay, ScaleMode, TimerPreset};
use crate::views::settings_view;

fn interact_segmented(
    ui: &mut libartan_ui::UiState,
    id_base: WidgetId,
    rect: Rect,
    count: usize,
    ev: PointerEvent,
) -> Option<usize> {
    for i in 0..count {
        let item_r = SegmentedControl::item_rect(rect, count, i);
        if ui.interact(id_base + i as WidgetId, item_r, ev) {
            return Some(i);
        }
    }
    None
}

impl CameraApp {
    pub(crate) fn filter_name(&self, filter_id: u32) -> String {
        match filter_id {
            1 => self.loc.tr("camera.filter_gray", "Grayscale"),
            2 => self.loc.tr("camera.filter_warm", "Warm"),
            3 => self.loc.tr("camera.filter_cool", "Cool"),
            4 => self.loc.tr("camera.filter_sepia", "Sepia"),
            _ => self.loc.tr("camera.filter_normal", "Normal"),
        }
    }

    pub(crate) fn timer_short_label(&self) -> String {
        match self.prefs.timer_preset {
            TimerPreset::Off => self.loc.tr("camera.off", "Off"),
            TimerPreset::Sec3 => self.loc.tr("camera.timer_3s", "3s"),
            TimerPreset::Sec5 => self.loc.tr("camera.timer_5s", "5s"),
            TimerPreset::Sec10 => self.loc.tr("camera.timer_10s", "10s"),
        }
    }

    pub(crate) fn grid_short_label(&self) -> String {
        match self.prefs.grid_overlay {
            GridOverlay::Off => self.loc.tr("camera.grid", "Grid"),
            GridOverlay::RuleOfThirds => self.loc.tr("camera.grid_thirds", "3x3"),
            GridOverlay::Crosshair => self.loc.tr("camera.grid_crosshair", "Crosshair"),
            GridOverlay::GoldenRatio => self.loc.tr("camera.grid_golden", "Golden"),
        }
    }

    pub(crate) fn scale_short_label(&self) -> String {
        match self.prefs.scale_mode {
            ScaleMode::Fit => self.loc.tr("camera.scale_fit", "Fit"),
            ScaleMode::Fill => self.loc.tr("camera.scale_fill", "Fill"),
        }
    }

    pub(crate) fn is_recording(&self) -> bool {
        self.status.as_ref().map(|s| s.recording).unwrap_or(false)
    }

    pub(crate) fn sync_config(&self) {
        camera_service::apply_config(
            self.prefs.res_mode,
            self.prefs.mirror_x,
            self.prefs.filter_id,
        );
    }

    pub(crate) fn save_prefs(&mut self) {
        self.prefs.save(&mut self.settings_store);
        self.sync_config();
    }

    pub(crate) fn show_toast(&mut self, msg: String) {
        self.toast_msg = msg;
        self.toast_until_ms = uptime_ms().saturating_add(3_500);
    }

    fn snapshot_thumbnail(&mut self, is_video: bool) {
        let count = (self.frame_w as usize).saturating_mul(self.frame_h as usize);
        if count > 0 && count <= self.pixels.len() {
            self.thumb_pixels.clear();
            self.thumb_pixels.extend_from_slice(&self.pixels[..count]);
            self.thumb_w = self.frame_w;
            self.thumb_h = self.frame_h;
            self.thumb_is_video = is_video;
        }
    }

    pub(crate) fn execute_capture_now(&mut self) {
        if self.video_mode {
            if self.is_recording() {
                if let Some(path) = camera_stop_video() {
                    if self.prefs.shutter_sound {
                        camera_service::play_sound(ShutterSound::VideoStop);
                    }
                    self.snapshot_thumbnail(true);
                    self.last_saved = path.clone();
                    self.capture_count = self.capture_count.saturating_add(1);
                    let base = path.rsplit('/').next().unwrap_or(&path);
                    let msg = format!("{}: {}", self.loc.tr("camera.saved", "Saved"), base);
                    self.show_toast(msg);
                    if self.prefs.auto_open_capture {
                        self.open_last_capture();
                    }
                }
            } else if camera_start_video() {
                if self.prefs.shutter_sound {
                    camera_service::play_sound(ShutterSound::VideoStart);
                }
                self.snapshot_thumbnail(true);
                let msg = self.loc.tr("camera.rec_started", "Video recording started");
                self.show_toast(msg);
            }
        } else if let Some(path) = camera_capture_photo() {
            if self.prefs.shutter_sound {
                camera_service::play_sound(ShutterSound::Photo);
            }
            if self.prefs.shutter_flash {
                self.flash_alpha = 215;
            }
            self.snapshot_thumbnail(false);
            self.last_saved = path.clone();
            self.capture_count = self.capture_count.saturating_add(1);
            let base = path.rsplit('/').next().unwrap_or(&path);
            let msg = format!("{}: {}", self.loc.tr("camera.saved", "Saved"), base);
            self.show_toast(msg);
            if self.prefs.auto_open_capture {
                self.open_last_capture();
            }
        }
        self.status = camera_service::query_status();
    }

    pub(crate) fn trigger_shutter(&mut self) {
        if self.is_recording() {
            self.execute_capture_now();
            return;
        }
        if self.countdown_end_ms > 0 {
            self.countdown_end_ms = 0;
            self.last_countdown_sec = 0;
            return;
        }
        let delay_ms = self.prefs.timer_preset.delay_ms();
        if delay_ms > 0 {
            self.countdown_end_ms = uptime_ms().saturating_add(delay_ms);
            self.last_countdown_sec = (delay_ms / 1000) + 1;
        } else {
            self.execute_capture_now();
        }
    }

    pub(crate) fn open_last_capture(&self) {
        if self.last_saved.is_empty() {
            let _ = spawn_app("/System/Apps/photos.artapp", "");
            return;
        }
        if self.last_saved.ends_with(".avi") {
            let _ = spawn_app("/System/Apps/video.artapp", &self.last_saved);
        } else {
            let _ = spawn_app("/System/Apps/photos.artapp", &self.last_saved);
        }
    }

    pub(crate) fn open_active_folder(&self) {
        let dir = if self.video_mode {
            camera_service::videos_dir()
        } else {
            camera_service::pictures_dir()
        };
        camera_service::open_folder(&dir);
    }

    pub(crate) fn toggle_settings(&mut self) {
        if self.settings_open {
            if settings_view::commit_numbers(&mut self.prefs, &mut self.num_poll_ms) {
                self.save_prefs();
            }
            self.settings_open = false;
        } else {
            self.num_poll_ms.set_value(self.prefs.poll_interval_ms);
            self.num_poll_ms.focused = false;
            self.settings_scroll.offset = 0;
            self.settings_open = true;
        }
    }

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        let set_btn = self.header_settings_btn();
        if self.csd.interact_header(win, &mut self.ui, ev, &[set_btn]) {
            let _ = self.ui.finish(ev);
            win.setCursor(cursor_kind::ARROW);
            return true;
        }

        let mut dirty = false;
        let mut over_ibeam = false;
        let (mx, my) = ev.coords();

        if self.ui.interact(id::HDR_BTN_SETTINGS, set_btn, ev) {
            self.toggle_settings();
            dirty = true;
        } else if self.settings_open {
            let area = self.settings_area();
            let res = settings_view::handle_settings_pointer(
                area,
                &mut self.ui,
                &mut self.prefs,
                &mut self.settings_cat,
                &mut self.num_poll_ms,
                &mut self.settings_scroll,
                ev,
            );
            dirty |= res.dirty;
            over_ibeam = res.over_ibeam;
            if let Some(open_strip) = res.filter_strip_default_toggled {
                self.filter_strip_open = open_strip;
            }
            if res.prefs_changed {
                self.save_prefs();
            }
            if res.open_pictures {
                camera_service::open_folder(&camera_service::pictures_dir());
            }
            if res.open_videos {
                camera_service::open_folder(&camera_service::videos_dir());
            }
            if res.close_settings {
                self.settings_open = false;
            }
        } else {
            // Viewfinder floating HUD pills
            let chips = self.hud_chip_rects();
            if self.ui.interact(id::HUD_BTN_TIMER, chips[0], ev) {
                self.prefs.timer_preset = self.prefs.timer_preset.next();
                self.save_prefs();
                dirty = true;
            }
            if self.ui.interact(id::HUD_BTN_GRID, chips[1], ev) {
                self.prefs.grid_overlay = self.prefs.grid_overlay.next();
                self.save_prefs();
                dirty = true;
            }
            if self.ui.interact(id::HUD_BTN_MIRROR, chips[2], ev) {
                self.prefs.mirror_x = !self.prefs.mirror_x;
                self.save_prefs();
                dirty = true;
            }
            if self.ui.interact(id::HUD_BTN_SCALE, chips[3], ev) {
                self.prefs.scale_mode = self.prefs.scale_mode.toggle();
                self.save_prefs();
                dirty = true;
            }
            if self.ui.interact(id::HUD_BTN_FILTER, chips[4], ev) {
                self.filter_strip_open = !self.filter_strip_open;
                dirty = true;
            }

            // Floating Filter Strip
            if self.filter_strip_open {
                let (_bar, fchips) = self.filter_strip_rects();
                for (idx, r) in fchips.iter().enumerate() {
                    if self.ui.interact(id::ID_FILTER_CHIP_BASE + idx as WidgetId, *r, ev) {
                        self.prefs.filter_id = idx as u32;
                        self.save_prefs();
                        dirty = true;
                    }
                }
            }

            // Bottom Studio Control Dock
            let gal_r = self.gallery_rect();
            let mode_r = self.mode_seg_rect();
            let sh_r = self.shutter_rect();
            let res_r = self.res_seg_rect();
            let fld_r = self.folder_btn_rect();

            if self.ui.interact(id::BTN_GALLERY, gal_r, ev) {
                self.open_last_capture();
                dirty = true;
            }

            if let Some(idx) = interact_segmented(&mut self.ui, id::ID_SEG_MODE_BASE, mode_r, 2, ev)
            {
                if !self.is_recording() {
                    self.video_mode = idx == 1;
                    dirty = true;
                }
            }

            if self.ui.interact(id::BTN_SHUTTER, sh_r, ev) {
                self.trigger_shutter();
                dirty = true;
            }

            if let Some(idx) = interact_segmented(&mut self.ui, id::ID_SEG_RES_BASE, res_r, 3, ev) {
                self.prefs.res_mode = (idx as u32).min(2);
                self.save_prefs();
                dirty = true;
            }

            if self.ui.interact(id::BTN_FOLDER, fld_r, ev) {
                self.open_active_folder();
                dirty = true;
            }
        }

        let over_hand = set_btn.contains(mx, my) || self.ui.hovered.is_some();
        let cursor = if over_ibeam {
            cursor_kind::IBEAM
        } else if over_hand {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        };
        win.setCursor(cursor);

        self.ui.finish(ev) || dirty
    }
}
