use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{cursor_kind, uptime_ms, video_decode_frame, video_probe};
use libartan_ui::{
    ArtanWindow, IconId, ListAction, ListItem, MenuEntry, ModalResult, PointerEvent,
};

use crate::app::VideoApp;
use crate::id;
use crate::models::video_model::*;

impl VideoApp {
    pub(crate) fn user_videos_dir() -> String {
        crate::data::video_store::default_videos_dir()
    }

    pub(crate) fn scan_dir(dir: &str) -> Vec<String> {
        crate::data::video_store::list_videos(dir)
    }

    pub(crate) fn sync_playlist_view(&mut self) {
        let items: Vec<ListItem> = self
            .playlist
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let name = p.rsplit('/').next().unwrap_or(p.as_str());
                let ext = name.rsplit('.').next().unwrap_or("VID").to_ascii_uppercase();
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

    pub(crate) fn open_path(&mut self, path: &str) {
        let clean = path.trim();
        if clean.is_empty() {
            let def = Self::user_videos_dir();
            let mut list = Self::scan_dir(&def);
            if list.is_empty() && def != "/Artan/Users/artan/Videos" {
                list = Self::scan_dir("/Artan/Users/artan/Videos");
            }
            self.playlist = list;
            self.cur_idx = 0;
            self.load_current();
            return;
        }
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
    }

    pub(crate) fn load_current(&mut self) {
        self.playing = false;
        self.cur_frame = 0;
        self.frame_w = 0;
        self.frame_h = 0;
        self.sync_playlist_view();
        let Some(path) = self.playlist.get(self.cur_idx).cloned() else {
            self.meta = None;
            return;
        };
        let Some(m) = video_probe(&path) else {
            self.meta = None;
            return;
        };
        let playable = m.playable && m.frame_count > 0;
        self.meta = Some(m);
        if playable {
            self.decode_frame(0);
            self.playing = true;
            self.next_frame_ms = uptime_ms() + self.frame_interval_ms();
        }
    }

    pub(crate) fn frame_interval_ms(&self) -> u64 {
        let fps = self.meta.as_ref().map(|m| m.fps).unwrap_or(8).clamp(1, 30) as u64;
        let base = (1000 / fps).max(33);
        match self.speed_idx {
            0 => base * 2,
            2 => (base / 2).max(20),
            _ => base,
        }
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

    pub(crate) fn drawer_width(&self) -> i32 {
        if self.show_playlist && !self.fullscreen && self.win_w >= 640 {
            224
        } else {
            0
        }
    }


    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(act) = picked {
                match act {
                    CTX_PLAY => {
                        if self.meta.as_ref().map(|m| m.playable).unwrap_or(false) {
                            self.playing = !self.playing;
                            self.next_frame_ms = uptime_ms() + self.frame_interval_ms();
                        }
                    }
                    CTX_LOOP => self.looping = !self.looping,
                    CTX_SPEED => self.speed_idx = (self.speed_idx + 1) % SPEED_LABELS.len(),
                    CTX_PLAYLIST => self.show_playlist = !self.show_playlist,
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
                        MenuEntry::item(
                            CTX_PLAY,
                            if self.playing { "Pause Video" } else { "Play Video" },
                        )
                        .with_icon(IconId::FileVideo),
                        MenuEntry::item(
                            CTX_LOOP,
                            if self.looping { "Disable Loop" } else { "Enable Loop" },
                        ),
                        MenuEntry::item(CTX_SPEED, "Cycle Playback Speed"),
                        MenuEntry::item(CTX_PLAYLIST, "Toggle Playlist Drawer").with_divider(),
                        MenuEntry::item(CTX_FULLSCREEN, "Toggle Fullscreen (F11)").with_icon(IconId::Display),
                        MenuEntry::item(CTX_OPEN, "Open Video File...").with_icon(IconId::Folder),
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

        let mut dirty = false;
        let dr = self.drawer_rect();
        if dr.w > 0 && dr.h > 0 {
            match self.list_view.interact(dr, ev) {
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

        let (tbar, btns) = self.transport_rects();
        if self.ui.interact(id::BTN_PLAY, btns[0], ev) {
            if self.meta.as_ref().map(|m| m.playable).unwrap_or(false) {
                self.playing = !self.playing;
                self.next_frame_ms = uptime_ms() + self.frame_interval_ms();
                dirty = true;
            }
        }
        if self.ui.interact(id::BTN_PREV_F, btns[1], ev) {
            self.playing = false;
            let total = self.meta.as_ref().map(|m| m.frame_count).unwrap_or(1).max(1);
            let prev = if self.cur_frame == 0 { total - 1 } else { self.cur_frame - 1 };
            self.decode_frame(prev);
            dirty = true;
        }
        if self.ui.interact(id::BTN_NEXT_F, btns[2], ev) {
            self.playing = false;
            self.decode_frame(self.cur_frame + 1);
            dirty = true;
        }
        if self.ui.interact(id::BTN_LOOP, btns[3], ev) {
            self.looping = !self.looping;
            dirty = true;
        }
        if self.ui.interact(id::BTN_SPEED, btns[4], ev) {
            self.speed_idx = (self.speed_idx + 1) % SPEED_LABELS.len();
            dirty = true;
        }
        if self.ui.interact(id::BTN_PLAYLIST, btns[5], ev) {
            self.show_playlist = !self.show_playlist;
            dirty = true;
        }
        if self.ui.interact(id::BTN_FS, btns[6], ev) {
            let _ = win.toggleFullscreen();
            dirty = true;
        }
        if self.ui.interact(id::BTN_OPEN, btns[7], ev) {
            self.open_dialog(win);
            dirty = true;
        }

        if !dirty && self.drag.interact(win, tbar, ev, &btns, false) {
            let _ = self.ui.finish(ev);
            return true;
        }

        win.setCursor(
            if self.ui.hovered.is_some() || sc.contains(ev.coords().0, ev.coords().1) {
                cursor_kind::HAND
            } else {
                cursor_kind::ARROW
            },
        );

        let vis = self.ui.finish(ev);
        dirty || vis
    }
}
