use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{
    camera_close, camera_grab_frame, camera_open, camera_stop_video, CameraStatus,
};
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, CsdState, PointerEvent, Theme, UiState, ViewTree,
    WindowConfig,
};

use crate::layouts::camera_layout::CameraLayout;

pub(crate) struct CameraApp {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) loc: LocaleCatalog,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) video_mode: bool,
    pub(crate) res_mode: u32,
    pub(crate) timer_mode: u8, // 0=Off, 1=3s, 2=5s
    pub(crate) show_grid: bool,
    pub(crate) mirror_x: bool,
    pub(crate) filter_id: u32,
    pub(crate) frame_w: u32,
    pub(crate) frame_h: u32,
    pub(crate) frame_seq: u32,
    pub(crate) pixels: Vec<u32>,
    pub(crate) status: Option<CameraStatus>,
    pub(crate) last_saved: String,
    pub(crate) status_msg: String,
    pub(crate) flash_alpha: u8,
    pub(crate) countdown_end_ms: u64,
    pub(crate) last_poll_ms: u64,
    pub(crate) tree: ViewTree,
}

impl CameraApp {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.camera");
        let ready = loc.tr("camera.ready", "Camera ready");
        Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            loc,
            width: 840,
            height: 560,
            video_mode: false,
            res_mode: 0,
            timer_mode: 0,
            show_grid: false,
            mirror_x: false,
            filter_id: 0,
            frame_w: 320,
            frame_h: 240,
            frame_seq: 0,
            pixels: vec![0xFF10_1828; 640 * 480],
            status: None,
            last_saved: String::new(),
            status_msg: ready,
            flash_alpha: 0,
            countdown_end_ms: 0,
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
        self.status = crate::data::camera_service::query_status();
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
        self.width = w.max(480);
        self.height = h.max(360);
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        let mut dirty = false;
        if self.flash_alpha > 0 {
            self.flash_alpha = self.flash_alpha.saturating_sub(28);
            dirty = true;
        }
        if self.countdown_end_ms > 0 {
            if now_ms >= self.countdown_end_ms {
                self.countdown_end_ms = 0;
                self.execute_capture_now();
            }
            dirty = true;
        }
        if now_ms.saturating_sub(self.last_poll_ms) >= 65 {
            self.last_poll_ms = now_ms;
            if let Some((w, h, seq)) = camera_grab_frame(&mut self.pixels) {
                self.frame_w = w;
                self.frame_h = h;
                if seq != self.frame_seq || self.frame_seq == 0 {
                    self.frame_seq = seq;
                    dirty = true;
                }
            }
            self.status = crate::data::camera_service::query_status();
            if self.is_recording() {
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

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if ch == libartan_ui::keys::ESC && self.countdown_end_ms > 0 {
            self.countdown_end_ms = 0;
            return true;
        }
        if ch == ' ' || ch == '\r' || ch == '\n' {
            self.trigger_shutter();
            return true;
        }
        false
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
            width: 840,
            height: 560,
            min_width: 680,
            min_height: 480,
        },
        CameraApp::new(),
    )
}
