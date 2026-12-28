use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{
    cursor_kind, exec_shell, image_decode, image_decode_anim_frame, notify, notify_tone, uptime_ms,
};
use libartan_ui::{
    ArtanWindow, Color, GridAction, GridItem, IconId, MenuEntry, ModalResult, PointerEvent,
};

use crate::app::PhotosApp;
use crate::id;
use crate::models::photo_model::*;

impl PhotosApp {
    pub(crate) fn user_pictures_dir() -> String {
        crate::data::photo_store::default_pictures_dir()
    }

    pub(crate) fn scan_folder(dir: &str) -> Vec<String> {
        crate::data::photo_store::list_images(dir)
    }

    pub(crate) fn ensure_grid_thumbs(&mut self) {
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

    pub(crate) fn open_target(&mut self, target: &str) {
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
            self.load_current(0, true);
            return;
        }

        let dir_items = Self::scan_folder(clean);
        if !dir_items.is_empty() {
            self.gallery = dir_items;
            self.cur_idx = 0;
            self.load_current(0, true);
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
        self.load_current(0, true);
    }

    pub(crate) fn rebuild_transform(&mut self) {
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

    pub(crate) fn load_current(&mut self, frame_idx: u32, reset_view: bool) {
        let Some(path) = self.gallery.get(self.cur_idx).cloned() else {
            self.meta = None;
            return;
        };
        if reset_view {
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

    pub(crate) fn step_gallery(&mut self, delta: isize) {
        if self.gallery.is_empty() {
            return;
        }
        let len = self.gallery.len() as isize;
        self.cur_idx = ((self.cur_idx as isize + delta).rem_euclid(len)) as usize;
        self.load_current(0, true);
    }

    pub(crate) fn apply_as_wallpaper(&mut self) {
        if let Some(p) = self.gallery.get(self.cur_idx).cloned() {
            let out = exec_shell(&format!("wallpaper set {}", p));
            self.status = out.lines().next().unwrap_or("Wallpaper updated").trim().into();
            let _ = notify(
                &self.loc.tr("photos.title", "Photos"),
                &self.loc.tr("photos.wallpaper_done", "Desktop wallpaper updated"),
                notify_tone::SUCCESS,
            );
        }
    }

    pub(crate) fn open_dialog(&mut self, win: &ArtanWindow) {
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


    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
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
        if self.ui.interact(id::BTN_PREV, btns[0], ev) {
            self.step_gallery(-1);
            dirty = true;
        }
        if self.ui.interact(id::BTN_NEXT, btns[1], ev) {
            self.step_gallery(1);
            dirty = true;
        }
        if self.ui.interact(id::BTN_ZOUT, btns[2], ev) {
            self.zoom_pct = (self.zoom_pct - 25).clamp(25, 400);
            dirty = true;
        }
        if self.ui.interact(id::BTN_ZFIT, btns[3], ev) {
            self.zoom_pct = 100;
            self.pan_x = 0;
            self.pan_y = 0;
            dirty = true;
        }
        if self.ui.interact(id::BTN_ZIN, btns[4], ev) {
            self.zoom_pct = (self.zoom_pct + 25).clamp(25, 400);
            dirty = true;
        }
        if self.ui.interact(id::BTN_ROT, btns[5], ev) {
            self.rot_steps = (self.rot_steps + 1) % 4;
            self.rebuild_transform();
            dirty = true;
        }
        if self.ui.interact(id::BTN_FLIP, btns[6], ev) {
            self.flip_h = !self.flip_h;
            self.rebuild_transform();
            dirty = true;
        }
        if self.ui.interact(id::BTN_GRID, btns[7], ev) {
            self.grid_mode = !self.grid_mode;
            if self.grid_mode {
                self.ensure_grid_thumbs();
            }
            dirty = true;
        }
        if self.ui.interact(id::BTN_SLIDE, btns[8], ev) {
            self.slideshow = !self.slideshow;
            self.next_slide_ms = uptime_ms() + 3500;
            dirty = true;
        }
        if self.ui.interact(id::BTN_WP, btns[9], ev) {
            self.apply_as_wallpaper();
            dirty = true;
        }
        if self.ui.interact(id::BTN_OPEN, btns[10], ev) {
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
                        self.load_current(0, true);
                    }
                    dirty = true;
                }
                GridAction::Activated(idx) => {
                    if idx < self.gallery.len() {
                        self.cur_idx = idx;
                        self.load_current(0, true);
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
