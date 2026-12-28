use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{uptime_ms, VideoMeta};
use libartan_ui::{
    keys, AppHandler, ArtanApp, ArtanWindow, Canvas, ContextMenuState, CsdState, DragRegionState,
    ListView, ModalDialog, ModalResult, PointerEvent, Theme, UiState, ViewTree, WindowConfig,
};

use crate::layouts::video_layout::VideoLayout;
use crate::models::video_model::*;

pub(crate) struct VideoApp {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) modal: ModalDialog,
    pub(crate) playlist: Vec<String>,
    pub(crate) list_view: ListView,
    pub(crate) show_playlist: bool,
    pub(crate) cur_idx: usize,
    pub(crate) meta: Option<VideoMeta>,
    pub(crate) frame_pixels: Vec<u32>,
    pub(crate) frame_w: u32,
    pub(crate) frame_h: u32,
    pub(crate) cur_frame: u32,
    pub(crate) playing: bool,
    pub(crate) looping: bool,
    pub(crate) speed_idx: usize, // 0 = 0.5x, 1 = 1x, 2 = 2x
    pub(crate) next_frame_ms: u64,
    pub(crate) scrubbing: bool,
    pub(crate) fullscreen: bool,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
    pub(crate) init_arg: String,
    pub(crate) tree: ViewTree,
}

impl VideoApp {
    fn new(arg: &str) -> Self {
        Self {
            loc: LocaleCatalog::for_current_app("artan.video"),
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            playlist: Vec::new(),
            list_view: ListView::new().with_empty_text("No videos in folder"),
            show_playlist: false,
            cur_idx: 0,
            meta: None,
            frame_pixels: vec![0u32; (MAX_FRAME_W as usize) * (MAX_FRAME_H as usize)],
            frame_w: 0,
            frame_h: 0,
            cur_frame: 0,
            playing: false,
            looping: true,
            speed_idx: 1,
            next_frame_ms: 0,
            scrubbing: false,
            fullscreen: false,
            win_w: 840,
            win_h: 560,
            init_arg: String::from(arg.trim()),
            tree: ViewTree::new(),
        }
    }


    pub(crate) fn rebuild_layout(&mut self) {
        VideoLayout::build(&mut self.tree, self.win_w, self.win_h, self.show_playlist, self.fullscreen);
    }
}

impl AppHandler for VideoApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        self.rebuild_layout();
        let arg = self.init_arg.clone();
        self.open_path(&arg);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
        self.rebuild_layout();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("video.title", "Video Player"));
    }

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if accepted && tag == TAG_OPEN && !value.trim().is_empty() {
            self.open_path(value);
            return true;
        }
        false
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
        let dr = self.drawer_rect();
        if dr.w > 0 && dr.contains(x, y) {
            return self.list_view.on_scroll(dr, delta_y);
        }
        false
    }

    fn onDrop(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _mime: u32, payload: &str) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            self.open_path(first);
            return true;
        }
        false
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            if let ModalResult::Confirmed(TAG_OPEN, val) = res {
                self.open_path(&val);
                return true;
            }
            return dirty || matches!(res, ModalResult::Cancelled);
        }
        match ch {
            ' ' => {
                if self.meta.as_ref().map(|m| m.playable).unwrap_or(false) {
                    self.playing = !self.playing;
                    self.next_frame_ms = uptime_ms() + self.frame_interval_ms();
                    return true;
                }
                false
            }
            'l' | 'L' => {
                self.looping = !self.looping;
                true
            }
            'p' | 'P' => {
                self.show_playlist = !self.show_playlist;
                true
            }
            keys::LEFT => {
                self.playing = false;
                let total = self.meta.as_ref().map(|m| m.frame_count).unwrap_or(1).max(1);
                self.decode_frame(if self.cur_frame == 0 { total - 1 } else { self.cur_frame - 1 });
                true
            }
            keys::RIGHT => {
                self.playing = false;
                self.decode_frame(self.cur_frame + 1);
                true
            }
            _ => false,
        }
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        if !self.playing {
            return false;
        }
        let Some(m) = &self.meta else {
            return false;
        };
        if !m.playable || m.frame_count <= 1 || now_ms < self.next_frame_ms {
            return false;
        }
        let next_f = self.cur_frame + 1;
        if next_f >= m.frame_count {
            if self.looping {
                self.decode_frame(0);
            } else {
                self.playing = false;
            }
        } else {
            self.decode_frame(next_f);
        }
        self.next_frame_ms = now_ms + self.frame_interval_ms();
        true
    }

    fn onFullscreenChanged(&mut self, _win: &mut ArtanWindow, fullscreen: bool) -> bool {
        self.fullscreen = fullscreen;
        true
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.render_main(canvas, theme);
    }
}

pub fn run(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.video");
    let title = loc.tr("video.title", "Video Player");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.video",
            title: &title,
            width: 840,
            height: 560,
            min_width: 600,
            min_height: 400,
        },
        VideoApp::new(args),
    )
}
