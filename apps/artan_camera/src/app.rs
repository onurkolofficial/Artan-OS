use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan::{
    camera_close, camera_grab_frame, camera_open, camera_stop_video, CameraStatus,
};
use libartan_ui::{
    ctrl_held, keys, AppHandler, ArtanApp, ArtanWindow, Canvas, CsdState, NumberInput,
    PointerEvent, ScrollState, Theme, UiState, ViewTree, WindowConfig,
};

use crate::data::camera_service::{self, ShutterSound};
use crate::layouts::camera_layout::CameraLayout;
use crate::models::camera_model::{CameraPrefs, CameraSettingsCat};
use crate::views::settings_view;

pub(crate) struct CameraApp {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) loc: LocaleCatalog,
    pub(crate) settings_store: AppSettings,
    pub(crate) prefs: CameraPrefs,
    pub(crate) settings_open: bool,
    pub(crate) settings_cat: CameraSettingsCat,
    pub(crate) settings_scroll: ScrollState,
    pub(crate) num_poll_ms: NumberInput,
    pub(crate) filter_strip_open: bool,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) video_mode: bool,
    pub(crate) frame_w: u32,
    pub(crate) frame_h: u32,
    pub(crate) frame_seq: u32,
    pub(crate) pixels: Vec<u32>,
    pub(crate) thumb_pixels: Vec<u32>,
    pub(crate) thumb_w: u32,
    pub(crate) thumb_h: u32,
    pub(crate) thumb_is_video: bool,
    pub(crate) capture_count: u32,
    pub(crate) status: Option<CameraStatus>,
    pub(crate) last_saved: String,
    pub(crate) toast_msg: String,
    pub(crate) toast_until_ms: u64,
    pub(crate) flash_alpha: u8,
    pub(crate) countdown_end_ms: u64,
    pub(crate) last_countdown_sec: u64,
    pub(crate) last_poll_ms: u64,
    pub(crate) tree: ViewTree,
}

impl CameraApp {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.camera");
        let settings_store = AppSettings::load("artan.camera");
        let prefs = CameraPrefs::load(&settings_store);
        let video_mode = prefs.default_video;
        let filter_strip_open = prefs.show_filter_strip;
        let num_poll_ms = NumberInput::new(prefs.poll_interval_ms, 33, 200)
            .with_step(10)
            .with_suffix("ms");

        Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            loc,
            settings_store,
            prefs,
            settings_open: false,
            settings_cat: CameraSettingsCat::Capture,
            settings_scroll: ScrollState::new(),
            num_poll_ms,
            filter_strip_open,
            width: 880,
            height: 580,
            video_mode,
            frame_w: 320,
            frame_h: 240,
            frame_seq: 0,
            pixels: vec![0xFF10_1828; 640 * 480],
            thumb_pixels: Vec::new(),
            thumb_w: 0,
            thumb_h: 0,
            thumb_is_video: false,
            capture_count: 0,
            status: None,
            last_saved: String::new(),
            toast_msg: String::new(),
            toast_until_ms: 0,
            flash_alpha: 0,
            countdown_end_ms: 0,
            last_countdown_sec: 0,
            last_poll_ms: 0,
            tree: ViewTree::new(),
        }
    }

    pub(crate) fn rebuild_layout(&mut self) {
        CameraLayout::build(&mut self.tree, self.width, self.height);
    }
}

impl AppHandler for CameraApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        let title = self.loc.tr("camera.title", "Camera");
        win.setTitle(&title);
        let _ = camera_open();
        self.sync_config();
        self.status = camera_service::query_status();
    }

    fn onClose(&mut self) {
        if self.is_recording() {
            let _ = camera_stop_video();
        }
        let _ = camera_close();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc = LocaleCatalog::for_current_app("artan.camera");
        let title = self.loc.tr("camera.title", "Camera");
        win.setTitle(&title);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, w: i32, h: i32) {
        self.width = w.max(720);
        self.height = h.max(500);
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        let mut dirty = false;

        if self.flash_alpha > 0 {
            self.flash_alpha = self.flash_alpha.saturating_sub(28);
            dirty = true;
        }

        if !self.toast_msg.is_empty() && now_ms >= self.toast_until_ms {
            self.toast_msg.clear();
            dirty = true;
        }

        if self.countdown_end_ms > 0 {
            if now_ms >= self.countdown_end_ms {
                self.countdown_end_ms = 0;
                self.last_countdown_sec = 0;
                self.execute_capture_now();
            } else {
                let sec = (self.countdown_end_ms.saturating_sub(now_ms) / 1000) + 1;
                if sec != self.last_countdown_sec {
                    self.last_countdown_sec = sec;
                    if self.prefs.shutter_sound {
                        camera_service::play_sound(ShutterSound::CountdownTick);
                    }
                }
            }
            dirty = true;
        }

        let poll_ms = self.prefs.poll_interval_ms.clamp(33, 200) as u64;
        if now_ms.saturating_sub(self.last_poll_ms) >= poll_ms {
            self.last_poll_ms = now_ms;
            if let Some((w, h, seq)) = camera_grab_frame(&mut self.pixels) {
                self.frame_w = w;
                self.frame_h = h;
                if seq != self.frame_seq || self.frame_seq == 0 {
                    self.frame_seq = seq;
                    if !self.settings_open {
                        dirty = true;
                    }
                }
            }
            self.status = camera_service::query_status();
            if self.is_recording() && !self.settings_open {
                dirty = true;
            }
        }
        dirty
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.handle_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        if self.settings_open {
            let area = self.settings_area();
            let (dirty, changed) = settings_view::scroll_settings_wheel(
                area,
                self.settings_cat,
                &mut self.prefs,
                &mut self.num_poll_ms,
                &mut self.settings_scroll,
                x,
                y,
                delta_y,
            );
            if changed {
                self.save_prefs();
            }
            return dirty;
        }
        false
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if ctrl_held() && ch == ',' {
            self.toggle_settings();
            return true;
        }

        if self.settings_open {
            if ch == keys::ESC {
                self.toggle_settings();
                return true;
            }
            let (consumed, changed) = settings_view::handle_settings_key(
                &mut self.prefs,
                self.settings_cat,
                &mut self.num_poll_ms,
                ch,
            );
            if changed {
                self.save_prefs();
            }
            return consumed;
        }

        if ch == keys::ESC {
            if self.countdown_end_ms > 0 {
                self.countdown_end_ms = 0;
                self.last_countdown_sec = 0;
                return true;
            }
            if self.filter_strip_open {
                self.filter_strip_open = false;
                return true;
            }
            return false;
        }

        match ch {
            ' ' | '\r' | '\n' => {
                self.trigger_shutter();
                true
            }
            'm' | 'M' => {
                if !self.is_recording() {
                    self.video_mode = !self.video_mode;
                    return true;
                }
                false
            }
            'g' | 'G' => {
                self.prefs.grid_overlay = self.prefs.grid_overlay.next();
                self.save_prefs();
                true
            }
            'f' | 'F' => {
                self.filter_strip_open = !self.filter_strip_open;
                true
            }
            'r' | 'R' => {
                self.prefs.mirror_x = !self.prefs.mirror_x;
                self.save_prefs();
                true
            }
            't' | 'T' => {
                self.prefs.timer_preset = self.prefs.timer_preset.next();
                self.save_prefs();
                true
            }
            '1'..='5' => {
                self.prefs.filter_id = (ch as u32) - ('1' as u32);
                self.save_prefs();
                true
            }
            _ => false,
        }
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.rebuild_layout();
        self.render_main(canvas, theme);
    }
}

pub fn run(_args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.camera");
    let title = loc.tr("camera.title", "Camera");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.camera",
            title: &title,
            width: 880,
            height: 580,
            min_width: 720,
            min_height: 500,
        },
        CameraApp::new(),
    )
}
