use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan::VideoMeta;
use libartan_ui::{
    ctrl_held, keys, AppHandler, ArtanApp, ArtanWindow, Canvas, ContextMenuState, CsdState,
    DragRegionState, ListView, ModalDialog, ModalResult, NumberInput, PointerEvent, ScrollState,
    SelectBox, Theme, UiState, ViewTree, WindowConfig,
};

use crate::layouts::video_layout::VideoLayout;
use crate::models::video_model::*;
use crate::views::settings_view;

pub(crate) struct VideoApp {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) modal: ModalDialog,
    pub(crate) settings_store: AppSettings,
    pub(crate) prefs: VideoPrefs,
    pub(crate) settings_open: bool,
    pub(crate) settings_cat: VideoSettingsCat,
    pub(crate) settings_scroll: ScrollState,
    pub(crate) sel_speed: SelectBox,
    pub(crate) num_seek_step: NumberInput,
    pub(crate) home_mode: bool,
    pub(crate) home_counts: [usize; 3],
    pub(crate) home_dirs: [String; 3],
    pub(crate) home_videos: Vec<String>,
    pub(crate) home_list: ListView,
    pub(crate) playlist: Vec<String>,
    pub(crate) list_view: ListView,
    pub(crate) side_panel: VideoSidePanel,
    pub(crate) info_scroll: ScrollState,
    pub(crate) cur_idx: usize,
    pub(crate) meta: Option<VideoMeta>,
    pub(crate) file_stats: Option<VideoFileStats>,
    pub(crate) frame_pixels: Vec<u32>,
    pub(crate) frame_w: u32,
    pub(crate) frame_h: u32,
    pub(crate) cur_frame: u32,
    pub(crate) playing: bool,
    pub(crate) looping: bool,
    pub(crate) speed_idx: usize,
    pub(crate) scale_mode: VideoScaleMode,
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
        let loc = LocaleCatalog::for_current_app("artan.video");
        let settings_store = AppSettings::load("artan.video");
        let prefs = VideoPrefs::load(&settings_store);
        let empty_pl = loc.tr("video.playlist_empty", "No videos in folder");
        let sel_speed = SelectBox::new(prefs.default_speed_idx);
        let num_seek_step = NumberInput::new(prefs.seek_step_frames, 1, 30)
            .with_step(1)
            .with_suffix("f");
        let init_panel = if prefs.open_playlist_on_start {
            VideoSidePanel::Playlist
        } else {
            VideoSidePanel::None
        };
        let init_home = arg.trim().is_empty();
        let init_speed = prefs.default_speed_idx;
        let init_loop = prefs.default_loop;
        let init_scale = VideoScaleMode::from_usize(prefs.scale_mode);

        Self {
            loc,
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            settings_store,
            prefs,
            settings_open: false,
            settings_cat: VideoSettingsCat::Playback,
            settings_scroll: ScrollState::new(),
            sel_speed,
            num_seek_step,
            home_mode: init_home,
            home_counts: [0; 3],
            home_dirs: [String::new(), String::new(), String::new()],
            home_videos: Vec::new(),
            home_list: ListView::new().with_empty_text(&empty_pl).with_row_height(46),
            playlist: Vec::new(),
            list_view: ListView::new().with_empty_text(&empty_pl),
            side_panel: init_panel,
            info_scroll: ScrollState::new(),
            cur_idx: 0,
            meta: None,
            file_stats: None,
            frame_pixels: vec![0u32; (MAX_FRAME_W as usize) * (MAX_FRAME_H as usize)],
            frame_w: 0,
            frame_h: 0,
            cur_frame: 0,
            playing: false,
            looping: init_loop,
            speed_idx: init_speed,
            scale_mode: init_scale,
            next_frame_ms: 0,
            scrubbing: false,
            fullscreen: false,
            win_w: 880,
            win_h: 580,
            init_arg: String::from(arg.trim()),
            tree: ViewTree::new(),
        }
    }

    pub(crate) fn rebuild_layout(&mut self) {
        VideoLayout::build(
            &mut self.tree,
            self.win_w,
            self.win_h,
            self.side_panel != VideoSidePanel::None && !self.home_mode,
            self.fullscreen,
        );
    }
}

impl AppHandler for VideoApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        self.rebuild_layout();
        win.setTitle(&self.loc.tr("video.title", "Video Player"));
        let arg = self.init_arg.clone();
        if arg.is_empty() {
            self.enter_home();
        } else {
            self.open_path(&arg);
        }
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
        if self.settings_open && !self.fullscreen {
            let area = self.settings_area();
            let (dirty, changed) = settings_view::scroll_settings_wheel(
                area,
                self.settings_cat,
                &mut self.prefs,
                &mut self.sel_speed,
                &mut self.num_seek_step,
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
        if self.home_mode && !self.fullscreen {
            let (_, _, _, list_r) = self.home_layout();
            if list_r.contains(x, y) {
                return self.home_list.on_scroll(list_r, delta_y);
            }
            return false;
        }
        if self.fullscreen {
            return false;
        }
        match self.side_panel {
            VideoSidePanel::Playlist => {
                let lr = self.drawer_list_rect();
                if lr.w > 0 && lr.contains(x, y) {
                    return self.list_view.on_scroll(lr, delta_y);
                }
            }
            VideoSidePanel::Info => {
                let ivp = self.info_viewport_rect();
                if ivp.w > 0 && ivp.contains(x, y) {
                    return self.info_scroll.scroll_wheel(delta_y, 32);
                }
            }
            VideoSidePanel::None => {}
        }
        false
    }

    fn onDrop(
        &mut self,
        _win: &mut ArtanWindow,
        _x: i32,
        _y: i32,
        _mime: u32,
        payload: &str,
    ) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            self.open_path(first);
            return true;
        }
        false
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            if let ModalResult::Confirmed(TAG_OPEN, val) = res {
                self.open_path(&val);
                return true;
            }
            return dirty || matches!(res, ModalResult::Cancelled);
        }

        if ctrl_held() && ch == ',' && !self.fullscreen {
            self.toggle_settings();
            return true;
        }

        if self.settings_open && !self.fullscreen {
            if self.sel_speed.open {
                let (consumed, changed) = settings_view::handle_settings_key(
                    &mut self.prefs,
                    self.settings_cat,
                    &mut self.sel_speed,
                    &mut self.num_seek_step,
                    ch,
                );
                if changed {
                    self.save_prefs();
                }
                if consumed {
                    return true;
                }
            }
            if ch == keys::ESC {
                self.toggle_settings();
                return true;
            }
            let (consumed, changed) = settings_view::handle_settings_key(
                &mut self.prefs,
                self.settings_cat,
                &mut self.sel_speed,
                &mut self.num_seek_step,
                ch,
            );
            if changed {
                self.save_prefs();
            }
            return consumed;
        }

        if ch == keys::CTRL_O {
            self.open_dialog(win);
            return true;
        }

        if self.home_mode {
            return false;
        }

        let step = self.prefs.seek_step_frames.clamp(1, 30);
        match ch {
            keys::ESC if self.fullscreen => {
                let _ = win.toggleFullscreen();
                true
            }
            ' ' => {
                self.toggle_play();
                true
            }
            'l' | 'L' => {
                self.looping = !self.looping;
                true
            }
            's' | 'S' => {
                self.speed_idx = (self.speed_idx + 1) % SPEED_LABELS.len();
                true
            }
            'f' | 'F' => {
                self.scale_mode = match self.scale_mode {
                    VideoScaleMode::Fit => VideoScaleMode::Fill,
                    VideoScaleMode::Fill => VideoScaleMode::Fit,
                };
                true
            }
            'p' | 'P' if !self.fullscreen => {
                self.toggle_side_panel(VideoSidePanel::Playlist);
                true
            }
            'i' | 'I' if !self.fullscreen => {
                self.toggle_side_panel(VideoSidePanel::Info);
                true
            }
            keys::LEFT => {
                self.step_frames(-step);
                true
            }
            keys::RIGHT => {
                self.step_frames(step);
                true
            }
            keys::PAGE_UP => {
                self.step_playlist(-1);
                true
            }
            keys::PAGE_DOWN => {
                self.step_playlist(1);
                true
            }
            _ => false,
        }
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        if !self.playing || self.settings_open || self.home_mode {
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
            } else if self.prefs.auto_advance && self.playlist.len() > 1 {
                self.step_playlist(1);
                return true;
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
        self.rebuild_layout();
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
            width: 880,
            height: 580,
            min_width: 640,
            min_height: 440,
        },
        VideoApp::new(args),
    )
}
