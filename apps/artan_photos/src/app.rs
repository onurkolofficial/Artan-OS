use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan::ImageMeta;
use libartan_ui::{
    ctrl_held, keys, AppHandler, ArtanApp, ArtanWindow, Canvas, ContextMenuState, CsdState,
    DragRegionState, GridView, ModalDialog, ModalResult, NumberInput, PointerEvent, ScrollState,
    SelectBox, Theme, UiState, ViewTree, WindowConfig,
};

use crate::layouts::photo_layout::PhotoLayout;
use crate::models::photo_model::*;
use crate::views::settings_view;

pub(crate) struct PhotosApp {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) modal: ModalDialog,
    pub(crate) settings_store: AppSettings,
    pub(crate) prefs: PhotosPrefs,
    pub(crate) settings_open: bool,
    pub(crate) settings_cat: PhotosSettingsCat,
    pub(crate) settings_scroll: ScrollState,
    pub(crate) sel_default_dir: SelectBox,
    pub(crate) num_zoom_step: NumberInput,
    pub(crate) num_slide_secs: NumberInput,
    pub(crate) last_thumb_size_idx: usize,
    pub(crate) home_mode: bool,
    pub(crate) home_counts: [usize; 4],
    pub(crate) home_dirs: [String; 4],
    pub(crate) home_items: Vec<String>,
    pub(crate) home_grid: GridView,
    pub(crate) gallery: Vec<String>,
    pub(crate) grid: GridView,
    pub(crate) grid_mode: bool,
    pub(crate) show_info: bool,
    pub(crate) info_scroll: ScrollState,
    pub(crate) thumbs_built: bool,
    pub(crate) cur_idx: usize,
    pub(crate) pixels: Vec<u32>,
    pub(crate) xform_pixels: Vec<u32>,
    pub(crate) xform_w: u32,
    pub(crate) xform_h: u32,
    pub(crate) rot_steps: u8,
    pub(crate) flip_h: bool,
    pub(crate) flip_v: bool,
    pub(crate) meta: Option<ImageMeta>,
    pub(crate) file_stats: Option<PhotoFileStats>,
    pub(crate) anim_frame: u32,
    pub(crate) next_anim_ms: u64,
    pub(crate) slideshow: bool,
    pub(crate) next_slide_ms: u64,
    pub(crate) zoom_pct: i32,
    pub(crate) pan_x: i32,
    pub(crate) pan_y: i32,
    pub(crate) panning: bool,
    pub(crate) pan_last: (i32, i32),
    pub(crate) last_vp_click_ms: u64,
    pub(crate) status: String,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
    pub(crate) fullscreen: bool,
    pub(crate) init_arg: String,
    pub(crate) tree: ViewTree,
}

impl PhotosApp {
    fn new(arg: &str) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.photos");
        let settings_store = AppSettings::load("artan.photos");
        let prefs = PhotosPrefs::load(&settings_store);
        let (cw, ch) = prefs.grid_cell_dims();
        let empty_grid = loc.tr("photos.grid_empty", "No images in folder");
        let sel_default_dir = SelectBox::new(prefs.default_dir_idx);
        let num_zoom_step = NumberInput::new(prefs.zoom_step_pct, 5, 50)
            .with_step(5)
            .with_suffix("%");
        let num_slide_secs = NumberInput::new(prefs.slideshow_secs, 1, 30)
            .with_step(1)
            .with_suffix("s");
        let init_home = arg.trim().is_empty();
        let init_info = prefs.open_info_on_start;
        let thumb_idx = prefs.thumb_size_idx;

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
            settings_cat: PhotosSettingsCat::Viewing,
            settings_scroll: ScrollState::new(),
            sel_default_dir,
            num_zoom_step,
            num_slide_secs,
            last_thumb_size_idx: thumb_idx,
            home_mode: init_home,
            home_counts: [0; 4],
            home_dirs: [String::new(), String::new(), String::new(), String::new()],
            home_items: Vec::new(),
            home_grid: GridView::new()
                .with_cell_size(144, 108, 10)
                .with_empty_text(&empty_grid),
            gallery: Vec::new(),
            grid: GridView::new()
                .with_cell_size(cw, ch, 10)
                .with_empty_text(&empty_grid),
            grid_mode: false,
            show_info: init_info,
            info_scroll: ScrollState::new(),
            thumbs_built: false,
            cur_idx: 0,
            pixels: vec![0u32; (MAX_DECODE_W as usize) * (MAX_DECODE_H as usize)],
            xform_pixels: Vec::new(),
            xform_w: 0,
            xform_h: 0,
            rot_steps: 0,
            flip_h: false,
            flip_v: false,
            meta: None,
            file_stats: None,
            anim_frame: 0,
            next_anim_ms: 0,
            slideshow: false,
            next_slide_ms: 0,
            zoom_pct: 100,
            pan_x: 0,
            pan_y: 0,
            panning: false,
            pan_last: (0, 0),
            last_vp_click_ms: 0,
            status: String::new(),
            win_w: 900,
            win_h: 580,
            fullscreen: false,
            init_arg: String::from(arg.trim()),
            tree: ViewTree::new(),
        }
    }

    pub(crate) fn rebuild_layout(&mut self) {
        PhotoLayout::build(
            &mut self.tree,
            self.win_w,
            self.win_h,
            self.show_info && !self.home_mode,
            self.fullscreen,
        );
    }
}

impl AppHandler for PhotosApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        self.rebuild_layout();
        win.setTitle(&self.loc.tr("photos.title", "Photos"));
        let arg = self.init_arg.clone();
        if arg.is_empty() {
            self.enter_home();
        } else {
            self.open_target(&arg);
        }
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
        self.rebuild_layout();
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

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        if self.modal.open {
            return false;
        }
        if self.settings_open && !self.fullscreen {
            let area = self.settings_area();
            let (dirty, changed) = settings_view::scroll_settings_wheel(
                area,
                self.settings_cat,
                &mut self.prefs,
                &mut self.sel_default_dir,
                &mut self.num_zoom_step,
                &mut self.num_slide_secs,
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
            let (_, _, _, grid_r) = self.home_layout();
            if grid_r.contains(x, y) {
                return self.home_grid.scroll_wheel(grid_r, delta_y);
            }
            return false;
        }
        if !self.fullscreen && self.show_info {
            let ivp = self.info_viewport_rect();
            if ivp.w > 0 && ivp.contains(x, y) {
                return self.info_scroll.scroll_wheel(delta_y, 32);
            }
        }
        if self.grid_mode {
            let gb = self.grid_body_rect();
            return self.grid.scroll_wheel(gb, delta_y);
        }
        let step_amt = self.prefs.zoom_step_pct.clamp(5, 50);
        let step = if delta_y < 0 { step_amt } else { -step_amt };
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

        if ctrl_held() && ch == ',' && !self.fullscreen {
            self.toggle_settings();
            return true;
        }

        if self.settings_open && !self.fullscreen {
            if self.sel_default_dir.open {
                let (consumed, changed) = settings_view::handle_settings_key(
                    &mut self.prefs,
                    self.settings_cat,
                    &mut self.sel_default_dir,
                    &mut self.num_zoom_step,
                    &mut self.num_slide_secs,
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
                &mut self.sel_default_dir,
                &mut self.num_zoom_step,
                &mut self.num_slide_secs,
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

        let step = self.prefs.zoom_step_pct.clamp(5, 50);
        match ch {
            keys::ESC if self.fullscreen => {
                let _ = win.toggleFullscreen();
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
                self.zoom_pct = (self.zoom_pct + step).clamp(25, 400);
                true
            }
            '-' => {
                self.zoom_pct = (self.zoom_pct - step).clamp(25, 400);
                if self.zoom_pct <= 100 {
                    self.pan_x = 0;
                    self.pan_y = 0;
                }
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
            'e' | 'E' => {
                self.rot_steps = (self.rot_steps + 3) % 4;
                self.rebuild_transform();
                true
            }
            'h' | 'H' => {
                self.flip_h = !self.flip_h;
                self.rebuild_transform();
                true
            }
            'v' | 'V' => {
                self.flip_v = !self.flip_v;
                self.rebuild_transform();
                true
            }
            'g' | 'G' if !self.fullscreen => {
                self.grid_mode = !self.grid_mode;
                if self.grid_mode {
                    self.ensure_grid_thumbs();
                }
                true
            }
            'i' | 'I' if !self.fullscreen => {
                self.show_info = !self.show_info;
                self.rebuild_layout();
                true
            }
            ' ' => {
                self.toggle_slideshow();
                true
            }
            _ => false,
        }
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        if self.settings_open || self.home_mode {
            return false;
        }
        let mut dirty = false;
        if let Some(m) = &self.meta {
            if m.frame_count > 1 && now_ms >= self.next_anim_ms && !self.grid_mode {
                let next_f = (self.anim_frame + 1) % m.frame_count;
                self.load_current(next_f, false);
                dirty = true;
            }
        }
        if self.slideshow && self.gallery.len() > 1 && now_ms >= self.next_slide_ms {
            let interval = (self.prefs.slideshow_secs.clamp(1, 30) as u64) * 1000;
            self.next_slide_ms = now_ms + interval;
            if !self.prefs.slideshow_loop && self.cur_idx + 1 >= self.gallery.len() {
                self.slideshow = false;
            } else {
                self.step_gallery(1);
            }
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
            width: 900,
            height: 580,
            min_width: 680,
            min_height: 440,
        },
        PhotosApp::new(args),
    )
}
