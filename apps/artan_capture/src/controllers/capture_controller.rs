use libartan::{
    audio_mic_save_wav, audio_mic_start, audio_mic_stop, capture_clear_region,
    capture_select_region, capture_start_recording, capture_stop_recording,
    capture_take_screenshot, cursor_kind, spawn_app, uptime_ms, CaptureStatusDesc,
};
use libartan_ui::{ArtanWindow, PointerEvent};

use crate::app::CaptureBar;
use crate::data::capture_service;
use crate::id;
use crate::models::capture_model::*;

impl CaptureBar {
    pub(crate) fn sig(st: &CaptureStatusDesc) -> (u32, u32, u32, u32, u32) {
        capture_service::status_sig(st)
    }

    pub(crate) fn is_any_recording(&self) -> bool {
        self.status.recording != 0 || self.voice_recording
    }

    pub(crate) fn reload_prefs(&mut self) -> bool {
        let store = libartan::settings::AppSettings::load("artan.capture");
        let fresh = CapturePrefs::load(&store);
        let changed = fresh.image_format != self.prefs.image_format
            || fresh.video_format != self.prefs.video_format
            || fresh.jpeg_quality != self.prefs.jpeg_quality
            || fresh.fps_idx != self.prefs.fps_idx
            || fresh.video_width_idx != self.prefs.video_width_idx
            || fresh.mic_with_video != self.prefs.mic_with_video
            || fresh.hide_bar_on_screenshot != self.prefs.hide_bar_on_screenshot
            || fresh.hide_bar_on_record != self.prefs.hide_bar_on_record
            || fresh.auto_close_after_capture != self.prefs.auto_close_after_capture
            || fresh.image_dir != self.prefs.image_dir
            || fresh.video_dir != self.prefs.video_dir
            || fresh.audio_dir != self.prefs.audio_dir;
        if changed {
            self.settings = store;
            self.prefs = fresh;
            self.prefs.sync_to_kernel();
        }
        changed
    }

    pub(crate) fn save_prefs(&mut self) {
        self.prefs.save(&mut self.settings);
        self.prefs.sync_to_kernel();
    }

    pub(crate) fn open_settings(&self) {
        let _ = spawn_app("/System/Apps/capture.artapp", "--settings");
    }

    pub(crate) fn trigger_primary(&mut self, win: &mut ArtanWindow) {
        if !self.is_any_recording() {
            let _ = self.reload_prefs();
            self.prefs.sync_to_kernel();
        }
        let fps = FPS_CHOICES[self.prefs.fps_idx.min(FPS_CHOICES.len() - 1)];

        if self.voice_recording {
            self.voice_recording = false;
            let _ = audio_mic_stop();
            let custom_wav = capture_service::build_voice_wav_path(&self.prefs.audio_dir);
            let _ = audio_mic_save_wav(custom_wav.as_deref());
            if self.prefs.auto_close_after_capture {
                win.requestClose();
            }
            return;
        }
        if self.status.recording != 0 {
            let _ = capture_stop_recording();
            if self.prefs.mic_with_video {
                let _ = audio_mic_stop();
                let custom_wav = capture_service::build_voice_wav_path(&self.prefs.audio_dir);
                let _ = audio_mic_save_wav(custom_wav.as_deref());
            }
            self.close_after_save = self.prefs.auto_close_after_capture;
            return;
        }
        match self.mode {
            CaptureMode::Photo => {
                let hide = self.prefs.hide_bar_on_screenshot;
                if self.use_region {
                    let _ = capture_clear_region();
                    let _ = capture_select_region(1, fps, hide);
                    self.close_after_save = self.prefs.auto_close_after_capture;
                } else {
                    let _ = capture_take_screenshot(false, hide);
                    if self.prefs.auto_close_after_capture {
                        self.pending_close_at_ms = Some(uptime_ms() + 220);
                    }
                }
            }
            CaptureMode::Video => {
                if self.prefs.mic_with_video {
                    let _ = audio_mic_start();
                }
                if self.use_region {
                    let _ = capture_clear_region();
                    let _ = capture_select_region(2, fps, self.prefs.hide_bar_on_record);
                } else {
                    let _ = capture_start_recording(false, fps);
                    if self.prefs.hide_bar_on_record {
                        win.requestClose();
                    }
                }
            }
            CaptureMode::Voice => {
                if audio_mic_start() {
                    self.voice_recording = true;
                    self.voice_start_ms = uptime_ms();
                }
            }
        }
    }

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut dirty = false;

        if self.is_any_recording() {
            if self.ui.interact(id::BTN_ACTION, self.rect_action(), ev) {
                self.trigger_primary(win);
                dirty = true;
            }
            if self.ui.interact(id::BTN_CLOSE, Self::rect_close(), ev) {
                if self.voice_recording {
                    self.voice_recording = false;
                    let _ = audio_mic_stop();
                }
                if self.status.recording != 0 {
                    let _ = capture_stop_recording();
                    if self.prefs.mic_with_video {
                        let _ = audio_mic_stop();
                    }
                }
                win.requestClose();
                dirty = true;
            }
            win.setCursor(if self.ui.hovered.is_some() {
                cursor_kind::HAND
            } else {
                cursor_kind::ARROW
            });
            return self.ui.finish(ev) || dirty;
        }

        if self.ui.interact(id::MODE_PHOTO, Self::rect_photo(), ev) {
            self.mode = CaptureMode::Photo;
            dirty = true;
        }
        if self.ui.interact(id::MODE_VIDEO, Self::rect_video(), ev) {
            self.mode = CaptureMode::Video;
            dirty = true;
        }
        if self.ui.interact(id::MODE_VOICE, Self::rect_voice(), ev) {
            self.mode = CaptureMode::Voice;
            dirty = true;
        }
        if self.mode != CaptureMode::Voice {
            if self.ui.interact(id::AREA_FULL, Self::rect_full(), ev) {
                self.use_region = false;
                dirty = true;
            }
            if self.ui.interact(id::AREA_REGION, Self::rect_region(), ev) {
                self.use_region = true;
                dirty = true;
            }
        }
        if self.mode == CaptureMode::Video {
            if self.ui.interact(id::BTN_MIC, Self::rect_mic(), ev) {
                self.prefs.mic_with_video = !self.prefs.mic_with_video;
                self.save_prefs();
                dirty = true;
            }
            if self.ui.interact(id::BTN_FPS, Self::rect_fps(), ev) {
                self.prefs.fps_idx = (self.prefs.fps_idx + 1) % FPS_CHOICES.len();
                self.save_prefs();
                dirty = true;
            }
        }
        if self.ui.interact(id::BTN_ACTION, self.rect_action(), ev) {
            self.trigger_primary(win);
            dirty = true;
        }
        if self.ui.interact(id::BTN_SETTINGS, Self::rect_settings(), ev) {
            self.open_settings();
            dirty = true;
        }
        if self.ui.interact(id::BTN_CLOSE, Self::rect_close(), ev) {
            win.requestClose();
            dirty = true;
        }

        win.setCursor(if self.ui.hovered.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        self.ui.finish(ev) || dirty
    }
}
