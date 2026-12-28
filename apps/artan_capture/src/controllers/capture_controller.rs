use libartan::{
    audio_mic_save_wav, audio_mic_start, audio_mic_stop, capture_clear_region,
    capture_select_region, capture_start_recording, capture_stop_recording,
    capture_take_screenshot, uptime_ms, CaptureStatusDesc,
};
use libartan_ui::{ArtanWindow, PointerEvent};

use crate::app::CaptureBar;
use crate::id;
use crate::models::capture_model::*;

impl CaptureBar {
    pub(crate) fn sig(st: &CaptureStatusDesc) -> (u32, u32, u32, u32, u32) {
        crate::data::capture_service::status_sig(st)
    }


    pub(crate) fn is_any_recording(&self) -> bool {
        self.status.recording != 0 || self.voice_recording
    }

    pub(crate) fn trigger_primary(&mut self, win: &mut ArtanWindow) {
        let fps = FPS_CHOICES[self.fps_idx];
        if self.voice_recording {
            self.voice_recording = false;
            let _ = audio_mic_stop();
            let _ = audio_mic_save_wav(None);
            win.requestClose();
            return;
        }
        if self.status.recording != 0 {
            let _ = capture_stop_recording();
            if self.mic_with_video {
                let _ = audio_mic_stop();
                let _ = audio_mic_save_wav(None);
            }
            self.close_after_save = true;
            return;
        }
        match self.mode {
            CaptureMode::Photo => {
                if self.use_region {
                    let _ = capture_clear_region();
                    let _ = capture_select_region(1, fps, true);
                    self.close_after_save = true;
                } else {
                    let _ = capture_take_screenshot(false, true);
                    win.requestClose();
                }
            }
            CaptureMode::Video => {
                if self.mic_with_video {
                    let _ = audio_mic_start();
                }
                if self.use_region {
                    let _ = capture_clear_region();
                    let _ = capture_select_region(2, fps, false);
                } else {
                    let _ = capture_start_recording(false, fps);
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
                    if self.mic_with_video {
                        let _ = audio_mic_stop();
                    }
                }
                win.requestClose();
                dirty = true;
            }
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
                self.mic_with_video = !self.mic_with_video;
                dirty = true;
            }
            if self.ui.interact(id::BTN_FPS, Self::rect_fps(), ev) {
                self.fps_idx = (self.fps_idx + 1) % FPS_CHOICES.len();
                dirty = true;
            }
        }
        if self.ui.interact(id::BTN_ACTION, self.rect_action(), ev) {
            self.trigger_primary(win);
            dirty = true;
        }
        if self.ui.interact(id::BTN_CLOSE, Self::rect_close(), ev) {
            win.requestClose();
            dirty = true;
        }

        self.ui.finish(ev) || dirty
    }

}
