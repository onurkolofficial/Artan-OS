use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{
    clipboard_set, cursor_kind, exec_shell, image_decode, image_decode_anim_frame, notify,
    notify_tone, stat_path, uptime_ms,
};
use libartan_ui::{
    ArtanWindow, Color, GridAction, GridItem, GridView, IconId, MenuEntry, ModalResult,
    PointerEvent, Rect,
};

use crate::app::PhotosApp;
use crate::data::photo_store::{default_pictures_dir, probe_file_stats, resolve_startup_dir};
use crate::id;
use crate::models::photo_model::*;
use crate::views::settings_view;

impl PhotosApp {
    pub(crate) fn scan_folder(dir: &str) -> Vec<String> {
        crate::data::photo_store::list_images(dir)
    }

    pub(crate) fn rebuild_grid_widget(&mut self) {
        let (cw, ch) = self.prefs.grid_cell_dims();
        let empty = self.loc.tr("photos.grid_empty", "No images in folder");
        self.grid = GridView::new()
            .with_cell_size(cw, ch, 10)
            .with_empty_text(&empty);
        self.thumbs_built = false;
    }

    pub(crate) fn save_prefs(&mut self) {
        let prev_thumb = self.last_thumb_size_idx;
        self.prefs.save(&mut self.settings_store);
        if self.prefs.thumb_size_idx != prev_thumb {
            self.last_thumb_size_idx = self.prefs.thumb_size_idx;
            self.rebuild_grid_widget();
        }
    }

    pub(crate) fn toggle_settings(&mut self) {
        if self.settings_open {
            if settings_view::commit_numbers(
                &mut self.prefs,
                &mut self.num_zoom_step,
                &mut self.num_slide_secs,
            ) {
                self.save_prefs();
            }
            self.sel_default_dir.open = false;
            self.settings_open = false;
        } else {
            self.sel_default_dir.selected = self.prefs.default_dir_idx;
            self.sel_default_dir.open = false;
            self.num_zoom_step.set_value(self.prefs.zoom_step_pct);
            self.num_zoom_step.focused = false;
            self.num_slide_secs.set_value(self.prefs.slideshow_secs);
            self.num_slide_secs.focused = false;
            self.settings_scroll.offset = 0;
            self.ctx_menu.close();
            self.settings_open = true;
        }
    }

    pub(crate) fn enter_home(&mut self) {
        self.slideshow = false;
        self.settings_open = false;
        self.home_mode = true;
        self.ctx_menu.close();
        self.load_home_summary();
        self.rebuild_layout();
    }

    pub(crate) fn load_home_summary(&mut self) {
        let pic_dir = default_pictures_dir();
        let ss_dir = format!("{}/Screenshots", pic_dir);
        self.home_dirs = [
            pic_dir.clone(),
            String::from("/System/ui/Wallpapers"),
            ss_dir,
            String::from("/System/ui/Images"),
        ];

        let mut scanned: [Vec<String>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for i in 0..4 {
            scanned[i] = Self::scan_folder(&self.home_dirs[i]);
            self.home_counts[i] = scanned[i].len();
        }

        // Pick preview photos from preferred startup folder, falling back to first non-empty standard folder
        let pref_idx = self.prefs.default_dir_idx.min(3);
        let mut preview = scanned[pref_idx].clone();
        if preview.is_empty() {
            for s in &scanned {
                if !s.is_empty() {
                    preview = s.clone();
                    break;
                }
            }
        }

        self.home_items = preview.into_iter().take(16).collect();
        let mut items = Vec::new();
        let mut buf = vec![0u32; 128 * 80];
        for (i, path) in self.home_items.iter().enumerate() {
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
                    items.push(GridItem::thumb(
                        i as u32,
                        short,
                        m.width,
                        m.height,
                        buf[..n].to_vec(),
                    ));
                    continue;
                }
            }
            items.push(GridItem::swatch(i as u32, short, Color::rgb(46, 56, 78)));
        }
        self.home_grid.set_items(items);
        self.home_grid.selected = None;
    }

    pub(crate) fn open_folder_view(&mut self, dir: &str, as_grid: bool) {
        self.thumbs_built = false;
        self.home_mode = false;
        self.settings_open = false;
        self.gallery = Self::scan_folder(dir);
        self.cur_idx = 0;
        self.grid_mode = as_grid && !self.gallery.is_empty();
        self.load_current(0, true);
        self.rebuild_layout();
    }

    pub(crate) fn ensure_grid_thumbs(&mut self) {
        if self.thumbs_built {
            return;
        }
        self.thumbs_built = true;
        let mut items = Vec::new();
        let mut buf = vec![0u32; 128 * 80];
        for (i, path) in self.gallery.iter().take(48).enumerate() {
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
                    items.push(GridItem::thumb(
                        i as u32,
                        short,
                        m.width,
                        m.height,
                        buf[..n].to_vec(),
                    ));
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

    /// Opens an explicit image file or folder strictly scoped to that folder's own images.
    pub(crate) fn open_target(&mut self, target: &str) {
        let clean = target.trim();
        if clean.is_empty() {
            self.enter_home();
            return;
        }

        self.thumbs_built = false;
        self.home_mode = false;
        self.settings_open = false;

        let is_dir = stat_path(clean).map(|s| s.is_dir).unwrap_or(false);
        if is_dir {
            let dir_items = Self::scan_folder(clean);
            self.gallery = dir_items;
            self.cur_idx = 0;
            self.grid_mode = self.prefs.start_in_grid && !self.gallery.is_empty();
            self.load_current(0, true);
            self.rebuild_layout();
            return;
        }

        // Opened as a specific image file: load ONLY images inside its own parent folder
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
        self.grid_mode = false;
        self.load_current(0, true);
        self.rebuild_layout();
    }

    pub(crate) fn refresh_folder(&mut self) {
        if let Some(cur) = self.gallery.get(self.cur_idx).cloned() {
            self.open_target(&cur);
        }
    }

    pub(crate) fn rebuild_transform(&mut self) {
        let Some(m) = &self.meta else {
            self.xform_pixels.clear();
            self.xform_w = 0;
            self.xform_h = 0;
            return;
        };
        if self.rot_steps == 0 && !self.flip_h && !self.flip_v {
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
            let sy = if self.flip_v { sh - 1 - y } else { y };
            for x in 0..sw {
                let sx = if self.flip_h { sw - 1 - x } else { x };
                let px = self.pixels[sy * sw + sx];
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
            self.file_stats = None;
            return;
        };
        if reset_view {
            self.zoom_pct = 100;
            self.pan_x = 0;
            self.pan_y = 0;
            self.rot_steps = 0;
            self.flip_h = false;
            self.flip_v = false;
            self.xform_pixels.clear();
            self.info_scroll.offset = 0;
            self.file_stats = probe_file_stats(&path);
        }
        match image_decode_anim_frame(&path, frame_idx, MAX_DECODE_W, MAX_DECODE_H, &mut self.pixels)
        {
            Some(m) => {
                self.anim_frame = frame_idx % m.frame_count.max(1);
                let delay = if m.delay_ms >= 20 {
                    m.delay_ms as u64
                } else {
                    100
                };
                self.next_anim_ms = uptime_ms() + delay;
                self.status = path;
                self.xform_w = m.width;
                self.xform_h = m.height;
                self.meta = Some(m);
                if self.rot_steps != 0 || self.flip_h || self.flip_v {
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
            self.status = out
                .lines()
                .next()
                .unwrap_or("Wallpaper updated")
                .trim()
                .into();
            if self.prefs.notify_wallpaper {
                let _ = notify(
                    &self.loc.tr("photos.title", "Photos"),
                    &self
                        .loc
                        .tr("photos.wallpaper_done", "Desktop wallpaper updated"),
                    notify_tone::SUCCESS,
                );
            }
        }
    }

    pub(crate) fn copy_current_path(&self) {
        if let Some(p) = self.gallery.get(self.cur_idx) {
            let _ = clipboard_set(p);
            let _ = notify(
                &self.loc.tr("photos.title", "Photos"),
                &self
                    .loc
                    .tr("photos.path_copied", "Image path copied to clipboard"),
                notify_tone::INFO,
            );
        }
    }

    pub(crate) fn toggle_slideshow(&mut self) {
        self.slideshow = !self.slideshow;
        let ms = (self.prefs.slideshow_secs.clamp(1, 30) as u64) * 1000;
        self.next_slide_ms = uptime_ms() + ms;
    }

    pub(crate) fn open_dialog(&mut self, win: &ArtanWindow) {
        let title = self.loc.tr("photos.open_title", "Open Image");
        let start = resolve_startup_dir(self.prefs.default_dir_idx);
        if !win.openFileDialog(TAG_OPEN, &title, &start) {
            let cur = self
                .gallery
                .get(self.cur_idx)
                .cloned()
                .unwrap_or(start);
            let body = self
                .loc
                .tr("photos.open_prompt", "Enter image file or folder path:");
            self.modal.open_prompt(
                TAG_OPEN,
                &title,
                &body,
                &cur,
                "/System/ui/Wallpapers",
                &title,
            );
        }
    }

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(act) = picked {
                match act {
                    CTX_WP => self.apply_as_wallpaper(),
                    CTX_ROTATE_CW => {
                        self.rot_steps = (self.rot_steps + 1) % 4;
                        self.rebuild_transform();
                    }
                    CTX_ROTATE_CCW => {
                        self.rot_steps = (self.rot_steps + 3) % 4;
                        self.rebuild_transform();
                    }
                    CTX_FLIP_H => {
                        self.flip_h = !self.flip_h;
                        self.rebuild_transform();
                    }
                    CTX_FLIP_V => {
                        self.flip_v = !self.flip_v;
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
                    CTX_INFO => {
                        self.show_info = !self.show_info;
                        self.rebuild_layout();
                    }
                    CTX_FS => {
                        let _ = win.toggleFullscreen();
                    }
                    CTX_COPY_PATH => self.copy_current_path(),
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

        let hdr_btns = self.header_buttons();
        if !self.fullscreen && self.csd.interact_header(win, &mut self.ui, ev, &hdr_btns) {
            let _ = self.ui.finish(ev);
            win.setCursor(cursor_kind::ARROW);
            return true;
        }

        let mut dirty = false;
        let mut over_ibeam = false;
        let (mx, my) = ev.coords();

        if !self.fullscreen {
            if self.ui.interact(id::HDR_BTN_HOME, hdr_btns[0], ev) {
                self.enter_home();
                dirty = true;
            } else if self.ui.interact(id::HDR_BTN_OPEN, hdr_btns[1], ev) {
                self.open_dialog(win);
                dirty = true;
            } else if self.ui.interact(id::HDR_BTN_GRID, hdr_btns[2], ev) {
                self.settings_open = false;
                if self.home_mode {
                    let dir = resolve_startup_dir(self.prefs.default_dir_idx);
                    self.open_folder_view(&dir, true);
                } else {
                    self.grid_mode = !self.grid_mode;
                    if self.grid_mode {
                        self.ensure_grid_thumbs();
                    }
                }
                dirty = true;
            } else if self.ui.interact(id::HDR_BTN_INFO, hdr_btns[3], ev) {
                if !self.home_mode {
                    self.settings_open = false;
                    self.show_info = !self.show_info;
                    self.rebuild_layout();
                    dirty = true;
                }
            } else if self.ui.interact(id::HDR_BTN_FS, hdr_btns[4], ev) {
                if !self.home_mode {
                    self.settings_open = false;
                    let _ = win.toggleFullscreen();
                    dirty = true;
                }
            } else if self.ui.interact(id::HDR_BTN_SETTINGS, hdr_btns[5], ev) {
                self.toggle_settings();
                dirty = true;
            }
        }

        if !dirty && self.settings_open && !self.fullscreen {
            let area = self.settings_area();
            let res = settings_view::handle_settings_pointer(
                area,
                &mut self.ui,
                &mut self.prefs,
                &mut self.settings_cat,
                &mut self.sel_default_dir,
                &mut self.num_zoom_step,
                &mut self.num_slide_secs,
                &mut self.settings_scroll,
                ev,
            );
            dirty |= res.dirty;
            over_ibeam = res.over_ibeam;
            if res.prefs_changed {
                self.save_prefs();
            }
            if res.close_settings {
                self.settings_open = false;
            }
        } else if !dirty && self.home_mode && !self.fullscreen {
            let (_hero, btn_open, cards, grid_r) = self.home_layout();
            if self.ui.interact(id::BTN_HOME_OPEN, btn_open, ev) {
                self.open_dialog(win);
                dirty = true;
            }
            for idx in 0..4 {
                if self.ui.interact(id::home_card(idx), cards[idx], ev) {
                    let dir = self.home_dirs[idx].clone();
                    self.open_folder_view(&dir, true);
                    dirty = true;
                    break;
                }
            }
            if !dirty && !self.home_items.is_empty() {
                let (g_dirty, g_act) = self.home_grid.interact(grid_r, ev);
                match g_act {
                    GridAction::Selected(idx) | GridAction::Activated(idx) => {
                        if let Some(p) = self.home_items.get(idx).cloned() {
                            self.open_target(&p);
                        }
                        dirty = true;
                    }
                    _ => {
                        if g_dirty {
                            dirty = true;
                        }
                    }
                }
            }
        } else if !dirty {
            let vp = self.viewport_rect();
            if let PointerEvent::Down { x, y, button: 2 } = ev {
                if vp.contains(x, y) {
                    let l_wp = self.loc.tr("photos.ctx.wp", "Set as Desktop Wallpaper");
                    let l_cw = self.loc.tr("photos.ctx.rot_cw", "Rotate 90° Clockwise");
                    let l_ccw = self
                        .loc
                        .tr("photos.ctx.rot_ccw", "Rotate 90° Counter-Clockwise");
                    let l_fh = self.loc.tr("photos.ctx.flip_h", "Flip Horizontal");
                    let l_fv = self.loc.tr("photos.ctx.flip_v", "Flip Vertical");
                    let l_fit = self.loc.tr("photos.ctx.fit", "Reset Zoom to Fit");
                    let l_grd = if self.grid_mode {
                        self.loc.tr("photos.ctx.single", "Single Photo View")
                    } else {
                        self.loc.tr("photos.ctx.grid", "Gallery Grid View")
                    };
                    let l_inf = self.loc.tr("photos.ctx.info", "Photo Info");
                    let l_fs = self.loc.tr("photos.ctx.fs", "Toggle Fullscreen (F11)");
                    let l_cp = self.loc.tr("photos.info.copy_path", "Copy File Path");
                    let l_op = self.loc.tr("photos.ctx.open", "Open Image...");

                    self.ctx_menu.show(
                        x,
                        y,
                        self.win_w,
                        self.win_h,
                        vec![
                            MenuEntry::item(CTX_WP, &l_wp).with_icon(IconId::Display),
                            MenuEntry::item(CTX_ROTATE_CW, &l_cw)
                                .with_icon(IconId::RotateRight)
                                .with_divider(),
                            MenuEntry::item(CTX_ROTATE_CCW, &l_ccw).with_icon(IconId::RotateLeft),
                            MenuEntry::item(CTX_FLIP_H, &l_fh).with_icon(IconId::FlipHorizontal),
                            MenuEntry::item(CTX_FLIP_V, &l_fv).with_icon(IconId::FlipVertical),
                            MenuEntry::item(CTX_FIT, &l_fit),
                            MenuEntry::item(CTX_GRID, &l_grd)
                                .with_icon(IconId::GridView)
                                .with_divider(),
                            MenuEntry::item(CTX_INFO, &l_inf).with_icon(IconId::Info),
                            MenuEntry::item(CTX_FS, &l_fs).with_icon(IconId::Fullscreen),
                            MenuEntry::item(CTX_COPY_PATH, &l_cp)
                                .with_icon(IconId::Copy)
                                .with_divider(),
                            MenuEntry::item(CTX_OPEN, &l_op).with_icon(IconId::Folder),
                        ],
                    );
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }

            if self.fullscreen {
                if self.ui.interact(id::BTN_FS_EXIT, self.fs_exit_btn_rect(), ev) {
                    let _ = win.toggleFullscreen();
                    dirty = true;
                }
            } else {
                // Bottom Studio Dock interaction
                let (dock, _, btns) = self.dock_rects();
                let step = self.prefs.zoom_step_pct.clamp(5, 50);
                if self.ui.interact(id::BTN_PREV, btns[0], ev) {
                    self.step_gallery(-1);
                    dirty = true;
                }
                if self.ui.interact(id::BTN_NEXT, btns[1], ev) {
                    self.step_gallery(1);
                    dirty = true;
                }
                if self.ui.interact(id::BTN_ZOUT, btns[2], ev) {
                    self.zoom_pct = (self.zoom_pct - step).clamp(25, 400);
                    if self.zoom_pct <= 100 {
                        self.pan_x = 0;
                        self.pan_y = 0;
                    }
                    dirty = true;
                }
                if self.ui.interact(id::BTN_ZFIT, btns[3], ev) {
                    self.zoom_pct = 100;
                    self.pan_x = 0;
                    self.pan_y = 0;
                    dirty = true;
                }
                if self.ui.interact(id::BTN_ZIN, btns[4], ev) {
                    self.zoom_pct = (self.zoom_pct + step).clamp(25, 400);
                    dirty = true;
                }
                if self.ui.interact(id::BTN_ROT_CCW, btns[5], ev) {
                    self.rot_steps = (self.rot_steps + 3) % 4;
                    self.rebuild_transform();
                    dirty = true;
                }
                if self.ui.interact(id::BTN_ROT_CW, btns[6], ev) {
                    self.rot_steps = (self.rot_steps + 1) % 4;
                    self.rebuild_transform();
                    dirty = true;
                }
                if self.ui.interact(id::BTN_FLIP_H, btns[7], ev) {
                    self.flip_h = !self.flip_h;
                    self.rebuild_transform();
                    dirty = true;
                }
                if self.ui.interact(id::BTN_FLIP_V, btns[8], ev) {
                    self.flip_v = !self.flip_v;
                    self.rebuild_transform();
                    dirty = true;
                }
                if self.ui.interact(id::BTN_SLIDE, btns[9], ev) {
                    self.toggle_slideshow();
                    dirty = true;
                }
                if self.ui.interact(id::BTN_WP, btns[10], ev) {
                    self.apply_as_wallpaper();
                    dirty = true;
                }

                // Right Photo Info Inspector interaction
                let ir = self.info_rect();
                if ir.w > 0 && ir.h > 0 {
                    let ivp = self.info_viewport_rect();
                    let sb = Rect::new(ivp.right() - 6, ivp.y + 4, 4, (ivp.h - 8).max(16));
                    if self.info_scroll.interact_scrollbar(sb, ev) {
                        dirty = true;
                    }
                    if self
                        .ui
                        .interact(id::BTN_INSP_COPY, self.info_copy_btn_rect(), ev)
                    {
                        self.copy_current_path();
                        dirty = true;
                    }
                    if self
                        .ui
                        .interact(id::BTN_INSP_WP, self.info_wp_btn_rect(), ev)
                    {
                        self.apply_as_wallpaper();
                        dirty = true;
                    }
                }

                if !dirty && self.drag.interact(win, dock, ev, &btns, false) {
                    let _ = self.ui.finish(ev);
                    return true;
                }

                // Main Stage (Grid vs Lightbox vs Empty)
                if self.grid_mode {
                    if self
                        .ui
                        .interact(id::BTN_GRID_REFRESH, self.grid_refresh_btn_rect(), ev)
                    {
                        self.refresh_folder();
                        dirty = true;
                    }
                    self.ensure_grid_thumbs();
                    let gb = self.grid_body_rect();
                    let (g_dirty, g_act) = self.grid.interact(gb, ev);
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
                } else if self.meta.is_none() {
                    if self
                        .ui
                        .interact(id::BTN_EMPTY_OPEN, self.empty_open_btn_rect(), ev)
                    {
                        self.open_dialog(win);
                        dirty = true;
                    }
                } else {
                    let mut nav_hit = false;
                    if self.gallery.len() > 1 {
                        let pr = self.nav_prev_rect();
                        let nr = self.nav_next_rect();
                        if self.ui.interact(id::BTN_NAV_PREV, pr, ev) {
                            self.step_gallery(-1);
                            dirty = true;
                            nav_hit = true;
                        } else if self.ui.interact(id::BTN_NAV_NEXT, nr, ev) {
                            self.step_gallery(1);
                            dirty = true;
                            nav_hit = true;
                        } else if pr.contains(mx, my) || nr.contains(mx, my) {
                            nav_hit = true;
                        }
                    }

                    if !nav_hit {
                        match ev {
                            PointerEvent::Down { x, y, button: 1 } if vp.contains(x, y) => {
                                let now = uptime_ms();
                                if now.saturating_sub(self.last_vp_click_ms) <= 380 {
                                    self.last_vp_click_ms = 0;
                                    self.zoom_pct = if self.zoom_pct > 100 { 100 } else { 200 };
                                    self.pan_x = 0;
                                    self.pan_y = 0;
                                    self.panning = false;
                                    dirty = true;
                                } else {
                                    self.last_vp_click_ms = now;
                                    if self.zoom_pct > 100 {
                                        self.panning = true;
                                        self.pan_last = (x, y);
                                    }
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
                }
            }
        }

        win.setCursor(if over_ibeam {
            cursor_kind::IBEAM
        } else if self.ui.hovered.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        let vis = self.ui.finish(ev);
        dirty || vis
    }
}
