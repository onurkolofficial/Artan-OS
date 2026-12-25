//! # Artan Photos (`photos.artapp` — Artan UI CSD)
//!
//! Modern 8-format Ring 3 photo gallery & lightbox (`PNG`, `JPEG`, animated `GIF`, `WebP`,
//! `BMP`, `ICO`, `TGA`, `PNM`) powered by `SYS_IMAGE_OP` and Artan UI:
//! - Instant **Gallery Grid (`GridView`) <-> Single Photo Lightbox** toggle
//! - Pure-integer **Rotate 90° CW** and **Horizontal Flip** view transforms
//! - Mouse-wheel & button zoom (`25%..400%`), drag panning, slideshow, `F11` Fullscreen
//! - Working **Set Wallpaper** (`wallpaper set <path>`), native File Open dialog, and right-click `ContextMenuState`.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{
    cursor_kind, exec_shell, image_decode, image_decode_anim_frame, is_image_extension,
    list_dir_entries, notify, notify_tone, sys_config, uptime_ms, ImageMeta,
};
use libartan_ui::{
    draw_button, draw_divider, draw_image_view, keys, AppHandler, ArtanApp, ArtanWindow,
    ButtonVariant, Canvas, Color, ContextMenuState, CsdState, DragRegionState, GridAction,
    GridItem, GridView, IconId, MenuEntry, ModalDialog, ModalResult, PointerEvent, Rect, Theme,
    UiState, WidgetId, WindowConfig, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
};

libartan::entry_point!(main);

const ID_PREV: WidgetId = 10;
const ID_NEXT: WidgetId = 11;
const ID_ZOUT: WidgetId = 12;
const ID_ZFIT: WidgetId = 13;
const ID_ZIN: WidgetId = 14;
const ID_ROTATE: WidgetId = 15;
const ID_FLIP: WidgetId = 16;
const ID_GRID: WidgetId = 17;
const ID_SLIDE: WidgetId = 18;
const ID_WP: WidgetId = 19;
const ID_OPEN: WidgetId = 20;

const TAG_OPEN: u32 = 1;

const CTX_WP: u32 = 1;
const CTX_ROTATE: u32 = 2;
const CTX_FLIP: u32 = 3;
const CTX_FIT: u32 = 4;
const CTX_GRID: u32 = 5;
const CTX_FS: u32 = 6;
const CTX_OPEN: u32 = 7;

const MAX_DECODE_W: u32 = 1280;
const MAX_DECODE_H: u32 = 800;

struct PhotosApp {
    loc: LocaleCatalog,
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    ctx_menu: ContextMenuState,
    modal: ModalDialog,
    gallery: Vec<String>,
    grid: GridView,
    grid_mode: bool,
    thumbs_built: bool,
    cur_idx: usize,
    pixels: Vec<u32>,
    xform_pixels: Vec<u32>,
    xform_w: u32,
    xform_h: u32,
    rot_steps: u8, // 0..=3 (90 deg CW increments)
    flip_h: bool,
    meta: Option<ImageMeta>,
    anim_frame: u32,
    next_anim_ms: u64,
    slideshow: bool,
    next_slide_ms: u64,
    zoom_pct: i32,
    pan_x: i32,
    pan_y: i32,
    panning: bool,
    pan_last: (i32, i32),
    status: String,
    win_w: i32,
    win_h: i32,
    fullscreen: bool,
    init_arg: String,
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
        }
    }

    fn user_pictures_dir() -> String {
        let cfg = sys_config();
        for line in cfg.lines() {
            if let Some(u) = line.strip_prefix("user=") {
                let name = u.trim();
                if !name.is_empty() {
                    return format!("/Artan/Users/{}/Pictures", name);
                }
            }
        }
        String::from("/Artan/Users/artan/Pictures")
    }

    fn scan_folder(dir: &str) -> Vec<String> {
        let mut out = Vec::new();
        for ent in list_dir_entries(dir) {
            if !ent.is_dir && is_image_extension(&ent.name) {
                let full = if dir == "/" {
                    format!("/{}", ent.name)
                } else {
                    format!("{}/{}", dir.trim_end_matches('/'), ent.name)
                };
                out.push(full);
            }
        }
        out.sort();
        out
    }

    fn ensure_grid_thumbs(&mut self) {
        if self.thumbs_built {
            return;
        }
        self.thumbs_built = true;
        let mut items = Vec::new();
        let mut buf = vec![0u32; 128 * 80];
        for (i, path) in self.gallery.iter().take(24).enumerate() {
            let short = path
                .rsplit('/')
                .next()
                .unwrap_or(path.as_str())
                .split('.')
                .next()
                .unwrap_or("Image");
            if let Some(m) = image_decode(path, 128, 80, &mut buf) {
                let n = (m.width as usize) * (m.height as usize);
                if n > 0 && n <= buf.len() {
                    items.push(GridItem::thumb(i as u32, short, m.width, m.height, buf[..n].to_vec()));
                    continue;
                }
            }
            items.push(GridItem::swatch(i as u32, short, Color::rgb(46, 56, 78)));
        }
        self.grid.set_items(items);
        self.grid.selected = if self.gallery.is_empty() {
            None
        } else {
            Some(self.cur_idx.min(self.gallery.len() - 1))
        };
    }

    fn open_target(&mut self, target: &str) {
        self.thumbs_built = false;
        let clean = target.trim();
        if clean.is_empty() {
            let pic_dir = Self::user_pictures_dir();
            let mut g = Self::scan_folder(&pic_dir);
            if g.is_empty() {
                g = Self::scan_folder("/System/ui/Wallpapers");
            }
            if g.is_empty() {
                g = Self::scan_folder("/System/ui/Images");
            }
            self.gallery = g;
            self.cur_idx = 0;
            self.load_current(0);
            return;
        }

        let dir_items = Self::scan_folder(clean);
        if !dir_items.is_empty() {
            self.gallery = dir_items;
            self.cur_idx = 0;
            self.load_current(0);
            return;
        }

        let parent = clean
            .rsplit_once('/')
            .map(|(p, _)| if p.is_empty() { "/" } else { p })
            .unwrap_or("/");
        let mut siblings = Self::scan_folder(parent);
        if !siblings.iter().any(|p| p == clean) {
            siblings.insert(0, String::from(clean));
        }
        let idx = siblings.iter().position(|p| p == clean).unwrap_or(0);
        self.gallery = siblings;
        self.cur_idx = idx;
        self.load_current(0);
    }

    fn rebuild_transform(&mut self) {
        let Some(m) = &self.meta else {
            self.xform_pixels.clear();
            self.xform_w = 0;
            self.xform_h = 0;
            return;
        };
        if self.rot_steps == 0 && !self.flip_h {
            self.xform_pixels.clear();
            self.xform_w = m.width;
            self.xform_h = m.height;
            return;
        }
        let sw = m.width as usize;
        let sh = m.height as usize;
        if sw == 0 || sh == 0 || sw * sh > self.pixels.len() {
            return;
        }
        let (dw, dh) = if self.rot_steps % 2 == 1 {
            (sh, sw)
        } else {
            (sw, sh)
        };
        self.xform_pixels.resize(dw * dh, 0);
        for y in 0..sh {
            for x in 0..sw {
                let sx = if self.flip_h { sw - 1 - x } else { x };
                let px = self.pixels[y * sw + sx];
                let (dx, dy) = match self.rot_steps % 4 {
                    1 => (sh - 1 - y, x),
                    2 => (sw - 1 - x, sh - 1 - y),
                    3 => (y, sw - 1 - x),
                    _ => (x, y),
                };
                self.xform_pixels[dy * dw + dx] = px;
            }
        }
        self.xform_w = dw as u32;
        self.xform_h = dh as u32;
    }

    fn load_current(&mut self, frame_idx: u32) {
        let Some(path) = self.gallery.get(self.cur_idx).cloned() else {
            self.meta = None;
            return;
        };
        if frame_idx == 0 {
            self.zoom_pct = 100;
            self.pan_x = 0;
            self.pan_y = 0;
            self.rot_steps = 0;
            self.flip_h = false;
            self.xform_pixels.clear();
        }
        match image_decode_anim_frame(&path, frame_idx, MAX_DECODE_W, MAX_DECODE_H, &mut self.pixels)
        {
            Some(m) => {
                self.anim_frame = frame_idx % m.frame_count.max(1);
                let delay = if m.delay_ms >= 20 { m.delay_ms as u64 } else { 100 };
                self.next_anim_ms = uptime_ms() + delay;
                self.status = path;
                self.xform_w = m.width;
                self.xform_h = m.height;
                self.meta = Some(m);
                if self.rot_steps != 0 || self.flip_h {
                    self.rebuild_transform();
                }
            }
            None => {
                self.status = format!("Failed to decode {}", path);
                self.meta = None;
            }
        }
        self.grid.selected = Some(self.cur_idx);
    }

    fn step_gallery(&mut self, delta: isize) {
        if self.gallery.is_empty() {
            return;
        }
        let len = self.gallery.len() as isize;
        self.cur_idx = ((self.cur_idx as isize + delta).rem_euclid(len)) as usize;
        self.load_current(0);
    }

    fn apply_as_wallpaper(&mut self) {
        if let Some(p) = self.gallery.get(self.cur_idx).cloned() {
            let out = exec_shell(&format!("wallpaper set {}", p));
            self.status = out.lines().next().unwrap_or("Wallpaper updated").trim().into();
            let _ = notify(
                &self.loc.tr("photos.title", "Artan Photos"),
                &self.loc.tr("photos.wallpaper_done", "Desktop wallpaper updated"),
                notify_tone::SUCCESS,
            );
        }
    }

    fn open_dialog(&mut self, win: &ArtanWindow) {
        let title = self.loc.tr("photos.open", "Open Image");
        if !win.openFileDialog(TAG_OPEN, &title, "/System/ui/Wallpapers") {
            let cur = self
                .gallery
                .get(self.cur_idx)
                .cloned()
                .unwrap_or_else(|| String::from("/System/ui/Wallpapers"));
            let body = self.loc.tr("photos.open_prompt", "Enter image file or folder path:");
            self.modal
                .open_prompt(TAG_OPEN, &title, &body, &cur, "/System/ui/Wallpapers", &title);
        }
    }

    fn toolbar_rects(&self) -> (Rect, [Rect; 11]) {
        let bar = Rect::new(0, CSD_HEADER_H, self.win_w, 44);
        let y = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let open_r = Rect::new((self.win_w - 72).max(620), y, 60, BUTTON_HEIGHT_COMPACT);
        let wp_r = Rect::new(open_r.x - 114, y, 108, BUTTON_HEIGHT_COMPACT);
        let out = [
            Rect::new(12, y, 48, BUTTON_HEIGHT_COMPACT),  // Prev
            Rect::new(64, y, 48, BUTTON_HEIGHT_COMPACT),  // Next
            Rect::new(120, y, 28, BUTTON_HEIGHT_COMPACT), // -
            Rect::new(152, y, 42, BUTTON_HEIGHT_COMPACT), // Fit
            Rect::new(198, y, 28, BUTTON_HEIGHT_COMPACT), // +
            Rect::new(234, y, 56, BUTTON_HEIGHT_COMPACT), // Rot
            Rect::new(294, y, 48, BUTTON_HEIGHT_COMPACT), // Flip
            Rect::new(350, y, 62, BUTTON_HEIGHT_COMPACT), // Grid
            Rect::new(418, y, 76, BUTTON_HEIGHT_COMPACT), // Slideshow
            wp_r,                                         // Set Wallpaper
            open_r,                                       // Open
        ];
        (bar, out)
    }

    fn viewport_rect(&self) -> Rect {
        if self.fullscreen {
            Rect::new(0, 0, self.win_w.max(1), self.win_h.max(1))
        } else {
            Rect::new(
                12,
                CSD_HEADER_H + 50,
                (self.win_w - 24).max(160),
                (self.win_h - CSD_HEADER_H - 84).max(120),
            )
        }
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(act) = picked {
                match act {
                    CTX_WP => self.apply_as_wallpaper(),
                    CTX_ROTATE => {
                        self.rot_steps = (self.rot_steps + 1) % 4;
                        self.rebuild_transform();
                    }
                    CTX_FLIP => {
                        self.flip_h = !self.flip_h;
                        self.rebuild_transform();
                    }
                    CTX_FIT => {
                        self.zoom_pct = 100;
                        self.pan_x = 0;
                        self.pan_y = 0;
                    }
                    CTX_GRID => {
                        self.grid_mode = !self.grid_mode;
                        if self.grid_mode {
                            self.ensure_grid_thumbs();
                        }
                    }
                    CTX_FS => {
                        let _ = win.toggleFullscreen();
                    }
                    CTX_OPEN => self.open_dialog(win),
                    _ => {}
                }
                let _ = self.ui.finish(ev);
                return true;
            }
            if consumed {
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        if self.modal.open {
            let res = self.modal.interact(self.win_w, self.win_h, &mut self.ui, ev);
            let vis = self.ui.finish(ev);
            if let ModalResult::Confirmed(TAG_OPEN, val) = res {
                self.open_target(&val);
                return true;
            }
            return vis || matches!(res, ModalResult::Cancelled);
        }

        if !self.fullscreen && self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let vp = self.viewport_rect();
        if let PointerEvent::Down { x, y, button: 2 } = ev {
            if vp.contains(x, y) {
                self.ctx_menu.show(
                    x,
                    y,
                    self.win_w,
                    self.win_h,
                    vec![
                        MenuEntry::item(CTX_WP, "Set as Desktop Wallpaper").with_icon(IconId::Display),
                        MenuEntry::item(CTX_ROTATE, "Rotate 90° Clockwise").with_divider(),
                        MenuEntry::item(CTX_FLIP, "Flip Horizontal"),
                        MenuEntry::item(CTX_FIT, "Reset Zoom to Fit"),
                        MenuEntry::item(CTX_GRID, if self.grid_mode { "Single Photo View" } else { "Gallery Grid View" }).with_divider(),
                        MenuEntry::item(CTX_FS, "Toggle Fullscreen (F11)"),
                        MenuEntry::item(CTX_OPEN, "Open Image...").with_icon(IconId::Folder),
                    ],
                );
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        if self.fullscreen {
            let vis = self.ui.finish(ev);
            return vis;
        }

        let (tbar, btns) = self.toolbar_rects();
        let mut dirty = false;
        if self.ui.interact(ID_PREV, btns[0], ev) {
            self.step_gallery(-1);
            dirty = true;
        }
        if self.ui.interact(ID_NEXT, btns[1], ev) {
            self.step_gallery(1);
            dirty = true;
        }
        if self.ui.interact(ID_ZOUT, btns[2], ev) {
            self.zoom_pct = (self.zoom_pct - 25).clamp(25, 400);
            dirty = true;
        }
        if self.ui.interact(ID_ZFIT, btns[3], ev) {
            self.zoom_pct = 100;
            self.pan_x = 0;
            self.pan_y = 0;
            dirty = true;
        }
        if self.ui.interact(ID_ZIN, btns[4], ev) {
            self.zoom_pct = (self.zoom_pct + 25).clamp(25, 400);
            dirty = true;
        }
        if self.ui.interact(ID_ROTATE, btns[5], ev) {
            self.rot_steps = (self.rot_steps + 1) % 4;
            self.rebuild_transform();
            dirty = true;
        }
        if self.ui.interact(ID_FLIP, btns[6], ev) {
            self.flip_h = !self.flip_h;
            self.rebuild_transform();
            dirty = true;
        }
        if self.ui.interact(ID_GRID, btns[7], ev) {
            self.grid_mode = !self.grid_mode;
            if self.grid_mode {
                self.ensure_grid_thumbs();
            }
            dirty = true;
        }
        if self.ui.interact(ID_SLIDE, btns[8], ev) {
            self.slideshow = !self.slideshow;
            self.next_slide_ms = uptime_ms() + 3500;
            dirty = true;
        }
        if self.ui.interact(ID_WP, btns[9], ev) {
            self.apply_as_wallpaper();
            dirty = true;
        }
        if self.ui.interact(ID_OPEN, btns[10], ev) {
            self.open_dialog(win);
            dirty = true;
        }
        if !dirty && self.drag.interact(win, tbar, ev, &btns, true) {
            let _ = self.ui.finish(ev);
            return true;
        }

        if self.grid_mode {
            self.ensure_grid_thumbs();
            let (g_dirty, g_act) = self.grid.interact(vp, ev);
            match g_act {
                GridAction::Selected(idx) => {
                    if idx < self.gallery.len() {
                        self.cur_idx = idx;
                        self.load_current(0);
                    }
                    dirty = true;
                }
                GridAction::Activated(idx) => {
                    if idx < self.gallery.len() {
                        self.cur_idx = idx;
                        self.load_current(0);
                        self.grid_mode = false;
                    }
                    dirty = true;
                }
                _ => {
                    if g_dirty {
                        dirty = true;
                    }
                }
            }
        } else {
            match ev {
                PointerEvent::Down { x, y, button: 1 } if vp.contains(x, y) => {
                    if self.zoom_pct > 100 {
                        self.panning = true;
                        self.pan_last = (x, y);
                    } else {
                        win.beginWindowDrag();
                    }
                }
                PointerEvent::Move { x, y } if self.panning => {
                    self.pan_x += x - self.pan_last.0;
                    self.pan_y += y - self.pan_last.1;
                    self.pan_last = (x, y);
                    dirty = true;
                }
                PointerEvent::Up { button: 1, .. } if self.panning => {
                    self.panning = false;
                }
                _ => {}
            }
        }

        win.setCursor(if self.ui.hovered.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        let vis = self.ui.finish(ev);
        dirty || vis
    }
}

impl AppHandler for PhotosApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        let arg = self.init_arg.clone();
        self.open_target(&arg);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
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
        win.setTitle(&self.loc.tr("photos.title", "Artan Photos"));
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

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            if let ModalResult::Confirmed(TAG_OPEN, val) = res {
                self.open_target(&val);
                return true;
            }
            return dirty || matches!(res, ModalResult::Cancelled);
        }
        match ch {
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
                self.load_current(next_f);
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
        let active_px: &[u32] = if self.rot_steps == 0 && !self.flip_h {
            &self.pixels
        } else {
            &self.xform_pixels
        };
        let (disp_w, disp_h) = if self.rot_steps == 0 && !self.flip_h {
            self.meta.as_ref().map(|m| (m.width, m.height)).unwrap_or((0, 0))
        } else {
            (self.xform_w, self.xform_h)
        };

        if self.fullscreen {
            canvas.clear(Color::rgb(0, 0, 0));
            let vp = self.viewport_rect();
            if let Some(m) = &self.meta {
                draw_image_view(
                    canvas,
                    theme,
                    vp,
                    disp_w,
                    disp_h,
                    active_px,
                    m.has_alpha,
                    self.zoom_pct,
                    self.pan_x,
                    self.pan_y,
                );
            }
            self.ctx_menu.draw(canvas, theme);
            return;
        }
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("photos.title", "Artan Photos");
        let badge = self
            .meta
            .as_ref()
            .map(|m| {
                let rot_tag = if self.rot_steps > 0 {
                    format!(" · {}°", (self.rot_steps as u32) * 90)
                } else {
                    String::new()
                };
                if m.frame_count > 1 {
                    format!("{} ({}f){}", m.format, m.frame_count, rot_tag)
                } else {
                    format!("{}{}", m.format, rot_tag)
                }
            })
            .unwrap_or_default();
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        let (tbar, btns) = self.toolbar_rects();
        let l_prev = self.loc.tr("photos.prev", "Prev");
        let l_next = self.loc.tr("photos.next", "Next");
        let l_fit = self.loc.tr("photos.fit", "Fit");
        let l_slide = if self.slideshow {
            self.loc.tr("photos.stop", "Stop")
        } else {
            self.loc.tr("photos.slideshow", "Slideshow")
        };
        let l_wp = self.loc.tr("photos.set_wallpaper", "Set Wallpaper");
        let l_open = self.loc.tr("photos.open", "Open");

        draw_button(canvas, theme, &self.ui, ID_PREV, btns[0], &l_prev, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_NEXT, btns[1], &l_next, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_ZOUT, btns[2], "-", ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, ID_ZFIT, btns[3], &l_fit, ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, ID_ZIN, btns[4], "+", ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, ID_ROTATE, btns[5], "Rot 90", ButtonVariant::Subtle, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_FLIP,
            btns[6],
            "Flip",
            if self.flip_h { ButtonVariant::Operator } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_GRID,
            btns[7],
            if self.grid_mode { "Photo" } else { "Grid" },
            if self.grid_mode { ButtonVariant::Operator } else { ButtonVariant::Standard },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_SLIDE,
            btns[8],
            &l_slide,
            if self.slideshow { ButtonVariant::Operator } else { ButtonVariant::Standard },
            1,
        );
        draw_button(canvas, theme, &self.ui, ID_WP, btns[9], &l_wp, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, ID_OPEN, btns[10], &l_open, ButtonVariant::Standard, 1);
        draw_divider(canvas, theme, 8, tbar.bottom() - 1, self.win_w - 16);

        let vp = self.viewport_rect();
        if self.grid_mode {
            self.ensure_grid_thumbs();
            self.grid.draw(canvas, theme, vp);
        } else if let Some(m) = &self.meta {
            draw_image_view(
                canvas,
                theme,
                vp,
                disp_w,
                disp_h,
                active_px,
                m.has_alpha,
                self.zoom_pct,
                self.pan_x,
                self.pan_y,
            );
        } else {
            canvas.fill_rounded_rect(vp, 10, theme.bg.with_alpha(190));
            let empty = self.loc.tr("photos.empty", "No images found — click Open or drop an image file here.");
            canvas.draw_text_centered(vp, &empty, theme.text_muted, 1);
        }

        // Info Footer
        let fy = self.win_h - 24;
        let fname = self
            .gallery
            .get(self.cur_idx)
            .map(|p| p.as_str())
            .unwrap_or(&self.status);
        canvas.draw_text(14, fy, fname, theme.text_muted, (self.win_w - 280).max(80));
        let info = if let Some(m) = &self.meta {
            format!(
                "{}/{}  |  {}x{}  |  {}%",
                self.cur_idx + 1,
                self.gallery.len().max(1),
                m.orig_width,
                m.orig_height,
                self.zoom_pct
            )
        } else {
            String::from("0/0")
        };
        canvas.draw_text_right(Rect::new(0, fy - 2, self.win_w, 20), &info, theme.text_muted, 1, 14);

        self.modal.draw(canvas, theme, &self.ui);
        self.ctx_menu.draw(canvas, theme);
    }
}

fn main(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.photos");
    let title = loc.tr("photos.title", "Artan Photos");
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
