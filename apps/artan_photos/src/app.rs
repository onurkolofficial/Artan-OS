use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{uptime_ms, ImageMeta};
use libartan_ui::{
    keys, AppHandler, ArtanApp, ArtanWindow, Canvas, ContextMenuState, CsdState, DragRegionState,
    GridView, ModalDialog, ModalResult, PointerEvent, Theme, UiState, ViewTree, WindowConfig,
};

use crate::layouts::photo_layout::PhotoLayout;
use crate::models::photo_model::*;

pub(crate) struct PhotosApp {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) modal: ModalDialog,
    pub(crate) gallery: Vec<String>,
    pub(crate) grid: GridView,
    pub(crate) grid_mode: bool,
    pub(crate) thumbs_built: bool,
    pub(crate) cur_idx: usize,
    pub(crate) pixels: Vec<u32>,
    pub(crate) xform_pixels: Vec<u32>,
    pub(crate) xform_w: u32,
    pub(crate) xform_h: u32,
    pub(crate) rot_steps: u8, // 0..=3 (90 deg CW increments)
    pub(crate) flip_h: bool,
    pub(crate) meta: Option<ImageMeta>,
    pub(crate) anim_frame: u32,
    pub(crate) next_anim_ms: u64,
    pub(crate) slideshow: bool,
    pub(crate) next_slide_ms: u64,
    pub(crate) zoom_pct: i32,
    pub(crate) pan_x: i32,
    pub(crate) pan_y: i32,
    pub(crate) panning: bool,
    pub(crate) pan_last: (i32, i32),
    pub(crate) status: String,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
    pub(crate) fullscreen: bool,
    pub(crate) init_arg: String,
    pub(crate) tree: ViewTree,
}

impl PhotosApp {
    fn new(arg: &str) -> Self {
        Self {
            loc: LocaleCatalog::for_current_app("artan.photos"),
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            gallery: Vec::new(),
            grid: GridView::new()
                .with_cell_size(144, 106, 10)
                .with_empty_text("No images in folder"),
            grid_mode: false,
            thumbs_built: false,
            cur_idx: 0,
            pixels: vec![0u32; (MAX_DECODE_W as usize) * (MAX_DECODE_H as usize)],
            xform_pixels: Vec::new(),
            xform_w: 0,
            xform_h: 0,
            rot_steps: 0,
            flip_h: false,
            meta: None,
            anim_frame: 0,
            next_anim_ms: 0,
            slideshow: false,
            next_slide_ms: 0,
            zoom_pct: 100,
            pan_x: 0,
            pan_y: 0,
            panning: false,
            pan_last: (0, 0),
            status: String::new(),
            win_w: 880,
            win_h: 580,
            fullscreen: false,
            init_arg: String::from(arg.trim()),
            tree: ViewTree::new(),
        }
    }


    pub(crate) fn rebuild_layout(&mut self) {
        PhotoLayout::build(&mut self.tree, self.win_w, self.win_h, self.fullscreen);
    }
}

impl AppHandler for PhotosApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        self.rebuild_layout();
        let arg = self.init_arg.clone();
        self.open_target(&arg);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
        self.rebuild_layout();
    }

    fn onFullscreenChanged(&mut self, _win: &mut ArtanWindow, fullscreen: bool) -> bool {
        self.fullscreen = fullscreen;
        self.grid_mode = false;
        self.pan_x = 0;
        self.pan_y = 0;
        true
    }

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if accepted && tag == TAG_OPEN && !value.is_empty() {
            self.open_target(value);
            return true;
        }
        false
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("photos.title", "Photos"));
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

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        if self.modal.open {
            return false;
        }
        if self.grid_mode {
            let vp = self.viewport_rect();
            return self.grid.scroll_wheel(vp, delta_y);
        }
        let step = if delta_y < 0 { 25 } else { -25 };
        let next = (self.zoom_pct + step).clamp(25, 400);
        if next != self.zoom_pct {
            self.zoom_pct = next;
            if self.zoom_pct <= 100 {
                self.pan_x = 0;
                self.pan_y = 0;
            }
            return true;
        }
        false
    }

    fn onDrop(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _mime: u32, payload: &str) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            self.open_target(first);
            return true;
        }
        false
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            if let ModalResult::Confirmed(TAG_OPEN, val) = res {
                self.open_target(&val);
                return true;
            }
            return dirty || matches!(res, ModalResult::Cancelled);
        }
        match ch {
            keys::ESC if self.fullscreen => {
                self.fullscreen = false;
                win.toggleFullscreen();
                true
            }
            keys::LEFT => {
                self.step_gallery(-1);
                true
            }
            keys::RIGHT => {
                self.step_gallery(1);
                true
            }
            '+' | '=' => {
                self.zoom_pct = (self.zoom_pct + 25).clamp(25, 400);
                true
            }
            '-' => {
                self.zoom_pct = (self.zoom_pct - 25).clamp(25, 400);
                true
            }
            '0' => {
                self.zoom_pct = 100;
                self.pan_x = 0;
                self.pan_y = 0;
                true
            }
            'r' | 'R' => {
                self.rot_steps = (self.rot_steps + 1) % 4;
                self.rebuild_transform();
                true
            }
            'g' | 'G' => {
                self.grid_mode = !self.grid_mode;
                if self.grid_mode {
                    self.ensure_grid_thumbs();
                }
                true
            }
            ' ' => {
                self.slideshow = !self.slideshow;
                self.next_slide_ms = uptime_ms() + 3500;
                true
            }
            _ => false,
        }
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        let mut dirty = false;
        if let Some(m) = &self.meta {
            if m.frame_count > 1 && now_ms >= self.next_anim_ms && !self.grid_mode {
                let next_f = (self.anim_frame + 1) % m.frame_count;
                self.load_current(next_f, false);
                dirty = true;
            }
        }
        if self.slideshow && self.gallery.len() > 1 && now_ms >= self.next_slide_ms {
            self.next_slide_ms = now_ms + 3500;
            self.step_gallery(1);
            dirty = true;
        }
        dirty
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.render_main(canvas, theme);
    }
}

pub fn run(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.photos");
    let title = loc.tr("photos.title", "Photos");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.photos",
            title: &title,
            width: 880,
            height: 580,
            min_width: 640,
            min_height: 400,
        },
        PhotosApp::new(args),
    )
}
