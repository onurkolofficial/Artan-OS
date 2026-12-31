use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{
    clipboard_set, cursor_kind, notify, notify_tone, stat_path, uptime_ms, video_decode_frame,
    video_probe,
};
use libartan_ui::{
    ArtanWindow, IconId, ListAction, ListItem, MenuEntry, ModalResult, PointerEvent, Rect,
};

use crate::app::VideoApp;
use crate::data::video_store::{active_user_home, probe_file_stats};
use crate::id;
use crate::models::video_model::*;
use crate::views::settings_view;

impl VideoApp {
    pub(crate) fn user_videos_dir() -> String {
        crate::data::video_store::default_videos_dir()
    }

    pub(crate) fn scan_dir(dir: &str) -> Vec<String> {
        crate::data::video_store::list_videos(dir)
    }

    pub(crate) fn save_prefs(&mut self) {
        self.prefs.save(&mut self.settings_store);
        self.speed_idx = self.prefs.default_speed_idx.min(SPEED_LABELS.len() - 1);
        self.scale_mode = VideoScaleMode::from_usize(self.prefs.scale_mode);
        self.looping = self.prefs.default_loop;
    }

    pub(crate) fn toggle_settings(&mut self) {
        if self.settings_open {
            if settings_view::commit_numbers(&mut self.prefs, &mut self.num_seek_step) {
                self.save_prefs();
            }
            self.sel_speed.open = false;
            self.settings_open = false;
        } else {
            self.sel_speed.selected = self.prefs.default_speed_idx;
            self.sel_speed.open = false;
            self.num_seek_step.set_value(self.prefs.seek_step_frames);
            self.num_seek_step.focused = false;
            self.settings_scroll.offset = 0;
            self.ctx_menu.close();
            self.settings_open = true;
        }
    }

    pub(crate) fn enter_home(&mut self) {
        self.playing = false;
        self.settings_open = false;
        self.home_mode = true;
        self.ctx_menu.close();
        self.load_home_summary();
        self.rebuild_layout();
    }

    pub(crate) fn load_home_summary(&mut self) {
        let home = active_user_home();
        self.home_dirs = [
            format!("{}/Videos", home),
            format!("{}/Desktop", home),
            format!("{}/Downloads", home),
        ];
        self.home_videos.clear();
        for i in 0..3 {
            let list = Self::scan_dir(&self.home_dirs[i]);
            self.home_counts[i] = list.len();
            for p in list {
                if !self.home_videos.iter().any(|x| x == &p) {
                    self.home_videos.push(p);
                }
            }
        }
        let items: Vec<ListItem> = self
            .home_videos
            .iter()
            .map(|p| {
                let name = p.rsplit('/').next().unwrap_or(p.as_str());
                let ext = name
                    .rsplit('.')
                    .next()
                    .unwrap_or("VID")
                    .to_ascii_uppercase();
                ListItem::new(name, ext)
                    .with_subtitle(p.clone())
                    .with_icon(IconId::FileVideo)
            })
            .collect();
        self.home_list.set_items(items);
        self.home_list.selected = None;
    }

    pub(crate) fn open_folder(&mut self, dir: &str) {
        self.home_mode = false;
        self.settings_open = false;
        self.playlist = Self::scan_dir(dir);
        self.cur_idx = 0;
        self.load_current();
        self.rebuild_layout();
    }

    pub(crate) fn toggle_side_panel(&mut self, panel: VideoSidePanel) {
        if self.side_panel == panel {
            self.side_panel = VideoSidePanel::None;
        } else {
            self.side_panel = panel;
            self.info_scroll.offset = 0;
        }
        self.rebuild_layout();
    }

    pub(crate) fn sync_playlist_view(&mut self) {
        let items: Vec<ListItem> = self
            .playlist
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let name = p.rsplit('/').next().unwrap_or(p.as_str());
                let ext = name
                    .rsplit('.')
                    .next()
                    .unwrap_or("VID")
                    .to_ascii_uppercase();
                let mut item = ListItem::new(name, ext)
                    .with_subtitle(p.clone())
                    .with_icon(IconId::FileVideo);
                if i == self.cur_idx {
                    item = item.accented();
                }
                item
            })
            .collect();
        self.list_view.set_items(items);
        self.list_view.selected = if self.playlist.is_empty() {
            None
        } else {
            Some(self.cur_idx.min(self.playlist.len() - 1))
        };
    }

    /// Opens an explicit video file or folder strictly scoped to that folder's own videos.
    pub(crate) fn open_path(&mut self, path: &str) {
        let clean = path.trim();
        if clean.is_empty() {
            self.enter_home();
            return;
        }
        self.home_mode = false;
        self.settings_open = false;

        let is_dir = stat_path(clean).map(|s| s.is_dir).unwrap_or(false);
        if is_dir {
            self.playlist = Self::scan_dir(clean);
            self.cur_idx = 0;
            self.load_current();
            self.rebuild_layout();
            return;
        }

        // Specific video file: load ONLY videos inside its own parent folder
        let parent = clean
            .rsplit_once('/')
            .map(|(p, _)| if p.is_empty() { "/" } else { p })
            .unwrap_or("/");
        let mut list = Self::scan_dir(parent);
        if !list.iter().any(|p| p == clean) {
            list.insert(0, String::from(clean));
        }
        self.cur_idx = list.iter().position(|p| p == clean).unwrap_or(0);
        self.playlist = list;
        self.load_current();
        self.rebuild_layout();
    }

    pub(crate) fn refresh_playlist(&mut self) {
        if let Some(cur_path) = self.playlist.get(self.cur_idx).cloned() {
            self.open_path(&cur_path);
        }
    }

    pub(crate) fn step_playlist(&mut self, delta: isize) {
        if self.playlist.len() <= 1 {
            return;
        }
        let len = self.playlist.len() as isize;
        self.cur_idx = ((self.cur_idx as isize + delta).rem_euclid(len)) as usize;
        self.load_current();
    }

    pub(crate) fn load_current(&mut self) {
        self.playing = false;
        self.cur_frame = 0;
        self.frame_w = 0;
        self.frame_h = 0;
        self.file_stats = None;
        self.info_scroll.offset = 0;
        self.sync_playlist_view();
        let Some(path) = self.playlist.get(self.cur_idx).cloned() else {
            self.meta = None;
            return;
        };
        self.file_stats = probe_file_stats(&path);
        let Some(m) = video_probe(&path) else {
            self.meta = None;
            return;
        };
        let playable = m.playable && m.frame_count > 0;
        self.meta = Some(m);
        if playable {
            self.decode_frame(0);
            if self.prefs.autoplay {
                self.playing = true;
                self.next_frame_ms = uptime_ms() + self.frame_interval_ms();
            }
        }
    }

    pub(crate) fn frame_interval_ms(&self) -> u64 {
        let fps = self.meta.as_ref().map(|m| m.fps).unwrap_or(8).clamp(1, 30) as u64;
        let base = (1000 / fps).max(33);
        let (num, den) = SPEED_FACTORS[self.speed_idx.min(SPEED_FACTORS.len() - 1)];
        ((base * num) / den.max(1)).max(16)
    }

    pub(crate) fn decode_frame(&mut self, idx: u32) {
        let Some(path) = self.playlist.get(self.cur_idx).cloned() else {
            return;
        };
        let total = self.meta.as_ref().map(|m| m.frame_count).unwrap_or(1).max(1);
        let f = idx % total;
        if let Some((dw, dh)) =
            video_decode_frame(&path, f, MAX_FRAME_W, MAX_FRAME_H, &mut self.frame_pixels)
        {
            self.cur_frame = f;
            self.frame_w = dw;
            self.frame_h = dh;
        }
    }

    pub(crate) fn step_frames(&mut self, delta: i32) {
        let total = self.meta.as_ref().map(|m| m.frame_count).unwrap_or(0);
        if total <= 1 {
            return;
        }
        self.playing = false;
        let t = total as i64;
        let next = (self.cur_frame as i64 + delta as i64).rem_euclid(t) as u32;
        self.decode_frame(next);
    }

    pub(crate) fn toggle_play(&mut self) {
        if self.meta.as_ref().map(|m| m.playable).unwrap_or(false) {
            self.playing = !self.playing;
            self.next_frame_ms = uptime_ms() + self.frame_interval_ms();
        }
    }

    pub(crate) fn copy_current_path(&self) {
        if let Some(p) = self.playlist.get(self.cur_idx) {
            let _ = clipboard_set(p);
            let _ = notify(
                &self.loc.tr("video.title", "Video Player"),
                &self.loc.tr("video.path_copied", "Video path copied to clipboard"),
                notify_tone::INFO,
            );
        }
    }

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(act) = picked {
                match act {
                    CTX_PLAY => self.toggle_play(),
                    CTX_LOOP => self.looping = !self.looping,
                    CTX_SPEED => self.speed_idx = (self.speed_idx + 1) % SPEED_LABELS.len(),
                    CTX_SCALE => {
                        self.scale_mode = match self.scale_mode {
                            VideoScaleMode::Fit => VideoScaleMode::Fill,
                            VideoScaleMode::Fill => VideoScaleMode::Fit,
                        };
                    }
                    CTX_PLAYLIST => self.toggle_side_panel(VideoSidePanel::Playlist),
                    CTX_INFO => self.toggle_side_panel(VideoSidePanel::Info),
                    CTX_FULLSCREEN => {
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
                self.open_path(&val);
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
            } else if self.ui.interact(id::HDR_BTN_INFO, hdr_btns[2], ev) {
                if !self.home_mode {
                    self.settings_open = false;
                    self.toggle_side_panel(VideoSidePanel::Info);
                    dirty = true;
                }
            } else if self.ui.interact(id::HDR_BTN_PLAYLIST, hdr_btns[3], ev) {
                if !self.home_mode {
                    self.settings_open = false;
                    self.toggle_side_panel(VideoSidePanel::Playlist);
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
                &mut self.sel_speed,
                &mut self.num_seek_step,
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
            let (_hero, btn_open, cards, list_r) = self.home_layout();
            if self.ui.interact(id::BTN_HOME_OPEN, btn_open, ev) {
                self.open_dialog(win);
                dirty = true;
            }
            for idx in 0..3 {
                if self.ui.interact(id::home_card(idx), cards[idx], ev) {
                    let dir = self.home_dirs[idx].clone();
                    self.open_folder(&dir);
                    dirty = true;
                    break;
                }
            }
            if !dirty && !self.home_videos.is_empty() {
                match self.home_list.interact(list_r, ev) {
                    ListAction::Selected(idx) | ListAction::Activated(idx) => {
                        if let Some(p) = self.home_videos.get(idx).cloned() {
                            self.open_path(&p);
                        }
                        dirty = true;
                    }
                    ListAction::Redraw => dirty = true,
                    _ => {}
                }
            }
        } else if !dirty {
            let vp = self.viewport_rect();
            if let PointerEvent::Down { x, y, button: 2 } = ev {
                if vp.contains(x, y) {
                    let l_play = if self.playing {
                        self.loc.tr("video.ctx.pause", "Pause Video")
                    } else {
                        self.loc.tr("video.ctx.play", "Play Video")
                    };
                    let l_loop = if self.looping {
                        self.loc.tr("video.ctx.loop_off", "Disable Loop")
                    } else {
                        self.loc.tr("video.ctx.loop_on", "Enable Loop")
                    };
                    let l_spd = self.loc.tr("video.ctx.speed", "Cycle Playback Speed");
                    let l_sc = self.loc.tr("video.ctx.scale", "Toggle Fit / Fill");
                    let l_pl = self.loc.tr("video.ctx.playlist", "Toggle Playlist");
                    let l_inf = self.loc.tr("video.ctx.info", "Media Info");
                    let l_fs = self.loc.tr("video.ctx.fullscreen", "Toggle Fullscreen (F11)");
                    let l_op = self.loc.tr("video.ctx.open", "Open Video File...");
                    self.ctx_menu.show(
                        x,
                        y,
                        self.win_w,
                        self.win_h,
                        vec![
                            MenuEntry::item(CTX_PLAY, &l_play).with_icon(if self.playing {
                                IconId::Pause
                            } else {
                                IconId::Play
                            }),
                            MenuEntry::item(CTX_LOOP, &l_loop).with_icon(IconId::Repeat),
                            MenuEntry::item(CTX_SPEED, &l_spd),
                            MenuEntry::item(CTX_SCALE, &l_sc),
                            MenuEntry::item(CTX_PLAYLIST, &l_pl)
                                .with_icon(IconId::ListView)
                                .with_divider(),
                            MenuEntry::item(CTX_INFO, &l_inf).with_icon(IconId::Info),
                            MenuEntry::item(CTX_FULLSCREEN, &l_fs).with_icon(IconId::Fullscreen),
                            MenuEntry::item(CTX_OPEN, &l_op)
                                .with_icon(IconId::Folder)
                                .with_divider(),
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
                } else if let PointerEvent::Down { button: 1, .. } = ev {
                    self.toggle_play();
                    dirty = true;
                }
            } else {
                if self.meta.is_none() {
                    if self
                        .ui
                        .interact(id::BTN_EMPTY_OPEN, self.empty_open_btn_rect(), ev)
                    {
                        self.open_dialog(win);
                        dirty = true;
                    }
                } else if let PointerEvent::Down { x, y, button: 1 } = ev {
                    if vp.contains(x, y)
                        && self.meta.as_ref().map(|m| m.playable).unwrap_or(false)
                    {
                        self.toggle_play();
                        dirty = true;
                    }
                }

                let dr = self.drawer_rect();
                if dr.w > 0 && dr.h > 0 {
                    match self.side_panel {
                        VideoSidePanel::Playlist => {
                            if self.ui.interact(
                                id::BTN_DRAWER_REFRESH,
                                self.drawer_refresh_rect(),
                                ev,
                            ) {
                                self.refresh_playlist();
                                dirty = true;
                            }
                            let lr = self.drawer_list_rect();
                            match self.list_view.interact(lr, ev) {
                                ListAction::Selected(idx) | ListAction::Activated(idx) => {
                                    if idx < self.playlist.len() && idx != self.cur_idx {
                                        self.cur_idx = idx;
                                        self.load_current();
                                    }
                                    dirty = true;
                                }
                                ListAction::Redraw => dirty = true,
                                _ => {}
                            }
                        }
                        VideoSidePanel::Info => {
                            let ivp = self.info_viewport_rect();
                            let sb = Rect::new(ivp.right() - 6, ivp.y + 4, 4, (ivp.h - 8).max(16));
                            if self.info_scroll.interact_scrollbar(sb, ev) {
                                dirty = true;
                            }
                            if self
                                .ui
                                .interact(id::BTN_INFO_COPY, self.info_copy_btn_rect(), ev)
                            {
                                self.copy_current_path();
                                dirty = true;
                            }
                        }
                        VideoSidePanel::None => {}
                    }
                }

                let sc = self.scrubber_rect();
                match ev {
                    PointerEvent::Down { x, y, button: 1 } if sc.contains(x, y) => {
                        self.scrubbing = true;
                        self.scrub_at(x);
                        dirty = true;
                    }
                    PointerEvent::Move { x, .. } if self.scrubbing => {
                        self.scrub_at(x);
                        dirty = true;
                    }
                    PointerEvent::Up { button: 1, .. } if self.scrubbing => {
                        self.scrubbing = false;
                    }
                    _ => {}
                }

                let (dock, btns) = self.transport_rects();
                let step = self.prefs.seek_step_frames.clamp(1, 30);
                if self.ui.interact(id::BTN_PREV_VID, btns[0], ev) {
                    self.step_playlist(-1);
                    dirty = true;
                }
                if self.ui.interact(id::BTN_PREV_F, btns[1], ev) {
                    self.step_frames(-step);
                    dirty = true;
                }
                if self.ui.interact(id::BTN_PLAY, btns[2], ev) {
                    self.toggle_play();
                    dirty = true;
                }
                if self.ui.interact(id::BTN_NEXT_F, btns[3], ev) {
                    self.step_frames(step);
                    dirty = true;
                }
                if self.ui.interact(id::BTN_NEXT_VID, btns[4], ev) {
                    self.step_playlist(1);
                    dirty = true;
                }
                if self.ui.interact(id::BTN_LOOP, btns[5], ev) {
                    self.looping = !self.looping;
                    dirty = true;
                }
                if self.ui.interact(id::BTN_SPEED, btns[6], ev) {
                    self.speed_idx = (self.speed_idx + 1) % SPEED_LABELS.len();
                    dirty = true;
                }
                if self.ui.interact(id::BTN_SCALE, btns[7], ev) {
                    self.scale_mode = match self.scale_mode {
                        VideoScaleMode::Fit => VideoScaleMode::Fill,
                        VideoScaleMode::Fill => VideoScaleMode::Fit,
                    };
                    dirty = true;
                }

                if !dirty && !sc.contains(mx, my) && self.drag.interact(win, dock, ev, &btns, false)
                {
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }
        }

        let sc = self.scrubber_rect();
        let over_hand = self.ui.hovered.is_some()
            || (!self.fullscreen && !self.settings_open && !self.home_mode && sc.contains(mx, my));
        win.setCursor(if over_ibeam {
            cursor_kind::IBEAM
        } else if over_hand {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        let vis = self.ui.finish(ev);
        dirty || vis
    }
}
