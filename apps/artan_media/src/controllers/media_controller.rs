use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{
    audio_play_file, audio_play_tone, audio_probe, audio_set_paused, audio_stop, clipboard_set,
    cursor_kind, exec_shell, sys_config, uptime_ms,
};
use libartan_ui::{
    ArtanWindow, IconId, ListAction, ListItem, MenuEntry, ModalResult, PointerEvent, Slider,
};

use crate::app::MediaApp;
use crate::id;
use crate::models::media_model::*;

impl MediaApp {
    pub(crate) fn user_music_dir() -> String {
        crate::data::library_store::user_music_dir()
    }

    pub(crate) fn scan_dir(dir: &str) -> Vec<String> {
        crate::data::library_store::scan_audio_dir(dir)
    }

    pub(crate) fn load_playlist(&mut self, target: &str) {
        let clean = target.trim();
        let default_dir = Self::user_music_dir();
        let mut paths = if clean.is_empty() {
            Self::scan_dir(&default_dir)
        } else {
            let d = Self::scan_dir(clean);
            if !d.is_empty() {
                d
            } else {
                let parent = clean
                    .rsplit_once('/')
                    .map(|(p, _)| if p.is_empty() { "/" } else { p })
                    .unwrap_or("/");
                let mut sib = Self::scan_dir(parent);
                if !sib.iter().any(|p| p == clean) {
                    sib.insert(0, String::from(clean));
                }
                sib
            }
        };
        if paths.is_empty() && default_dir != "/Artan/Users/artan/Music" {
            paths = Self::scan_dir("/Artan/Users/artan/Music");
        }
        self.tracks.clear();
        for p in paths {
            let name = String::from(p.rsplit('/').next().unwrap_or(&p));
            let meta = audio_probe(&p);
            self.tracks.push(TrackItem { path: p, name, meta });
        }
        if !clean.is_empty() {
            self.selected = self
                .tracks
                .iter()
                .position(|t| t.path == clean)
                .unwrap_or(0);
        } else {
            self.selected = 0;
        }
        self.sync_list();
    }

    pub(crate) fn sync_list(&mut self) {
        let q = self.filter.text.trim().to_ascii_lowercase();
        self.visible_indices.clear();
        let mut items = Vec::new();
        for (i, tr) in self.tracks.iter().enumerate() {
            let title = tr
                .meta
                .as_ref()
                .filter(|m| !m.title.is_empty())
                .map(|m| m.title.as_str())
                .unwrap_or(tr.name.as_str());
            let fmt_str = tr.meta.as_ref().map(|m| m.format.as_str()).unwrap_or("AUDIO");
            if !q.is_empty()
                && !title.to_ascii_lowercase().contains(&q)
                && !tr.name.to_ascii_lowercase().contains(&q)
                && !fmt_str.to_ascii_lowercase().contains(&q)
            {
                continue;
            }
            self.visible_indices.push(i);
            let sub = if let Some(m) = &tr.meta {
                if !m.artist.is_empty() {
                    format!("{}  |  {} {} Hz {} ch", m.artist, m.codec, m.sample_rate, m.channels)
                } else {
                    format!("{}  |  {} Hz  |  {} kbps", m.codec, m.sample_rate, m.bitrate_kbps)
                }
            } else {
                tr.path.clone()
            };
            let badge = if let Some(m) = &tr.meta {
                format!("{}  {}", fmt_str, Self::fmt_dur(m.duration_ms))
            } else {
                String::from("--:--")
            };
            let mut item = ListItem::new(title, badge)
                .with_subtitle(sub)
                .with_icon(IconId::Audio);
            if i == self.selected {
                item = item.accented();
            }
            items.push(item);
        }
        self.list.set_items(items);
        self.list.selected = self.visible_indices.iter().position(|&idx| idx == self.selected);
    }

    pub(crate) fn play_selected(&mut self) {
        let Some(track) = self.tracks.get(self.selected) else {
            return;
        };
        let path = track.path.clone();
        let playable = track.meta.as_ref().map(|m| m.playable).unwrap_or(false);
        let dur = track.meta.as_ref().map(|m| m.duration_ms).unwrap_or(0);
        if playable {
            let _ = audio_stop();
            if let Some(frames) = audio_play_file(&path) {
                self.status = format!(
                    "{} ({} frames)",
                    self.loc.tr("media.playing", "Playing via Hardware DMA Audio"),
                    frames
                );
                self.playing = true;
                self.paused = false;
                self.elapsed_ms_frozen = 0;
                self.eq_active_ticks = 1;
                self.play_start_ms = uptime_ms();
                self.play_dur_ms = dur.max(1500);
            } else {
                self.playing = false;
                self.paused = false;
                self.status = format!("Audio playback failed: {}", path);
            }
        } else {
            self.status = self.loc.tr("media.meta_only", "Container metadata probed.");
        }
        self.sync_list();
    }

    pub(crate) fn toggle_play_pause(&mut self) {
        if self.playing && self.play_dur_ms > 0 {
            let now = uptime_ms();
            if self.paused {
                let _ = audio_set_paused(false);
                self.paused = false;
                self.play_start_ms = now.saturating_sub(self.elapsed_ms_frozen);
                self.status = self.loc.tr("media.resumed", "Resumed playback");
            } else {
                self.elapsed_ms_frozen = now.saturating_sub(self.play_start_ms).min(self.play_dur_ms);
                let _ = audio_set_paused(true);
                self.paused = true;
                self.status = self.loc.tr("media.paused", "Playback paused");
            }
        } else {
            self.play_selected();
        }
    }

    pub(crate) fn stop_playback(&mut self) {
        let _ = audio_stop();
        self.playing = false;
        self.paused = false;
        self.play_dur_ms = 0;
        self.elapsed_ms_frozen = 0;
        self.eq_active_ticks = 0;
        self.status = self.loc.tr("media.stopped", "Playback stopped");
    }

    pub(crate) fn step_track(&mut self, delta: isize) {
        if self.tracks.is_empty() {
            return;
        }
        if self.shuffle && self.tracks.len() > 1 {
            let next = ((uptime_ms() as usize).wrapping_mul(31) + self.selected + 1) % self.tracks.len();
            self.selected = next;
        } else {
            let len = self.tracks.len() as isize;
            self.selected = ((self.selected as isize + delta).rem_euclid(len)) as usize;
        }
        self.sync_list();
    }

    pub(crate) fn sync_audio_state(&mut self) {
        let cfg = sys_config();
        for line in cfg.lines() {
            if let Some(v) = line.strip_prefix("volume=") {
                if let Ok(vol) = v.trim().parse::<u8>() {
                    self.volume = vol.min(100);
                }
            } else if let Some(m) = line.strip_prefix("audio_muted=") {
                self.muted = m.trim() == "true";
            }
        }
    }

    pub(crate) fn fmt_dur(ms: u64) -> String {
        let s = ms / 1000;
        format!("{:02}:{:02}", s / 60, s % 60)
    }


    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(act) = picked {
                match act {
                    CTX_PLAY => self.play_selected(),
                    CTX_COPY_PATH => {
                        if let Some(tr) = self.tracks.get(self.selected) {
                            let _ = clipboard_set(&tr.path);
                            self.status = format!("Copied path: {}", tr.path);
                        }
                    }
                    CTX_REMOVE => {
                        if self.selected < self.tracks.len() {
                            self.tracks.remove(self.selected);
                            if self.selected >= self.tracks.len() && !self.tracks.is_empty() {
                                self.selected = self.tracks.len() - 1;
                            }
                            self.sync_list();
                        }
                    }
                    CTX_RESCAN => self.load_playlist(""),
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
                self.load_playlist(&val);
                return true;
            }
            return vis || matches!(res, ModalResult::Cancelled);
        }

        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let top_card = self.hero_rect();
        let (btns, vol_slider) = self.control_rects();
        let r_scan = self.scan_btn_rect();
        let mut dirty = false;

        let sl = Slider::new(
            id::VOL_SLIDER,
            vol_slider,
            if self.muted { 0 } else { self.volume as i32 },
            0,
            100,
        )
        .suffix("%");
        if let Some(next) = sl.interact(&mut self.ui, ev) {
            self.volume = next.clamp(0, 100) as u8;
            if self.volume > 0 && self.muted {
                self.muted = false;
                let _ = exec_shell("audio mute off");
            }
            let now = uptime_ms();
            let is_up = matches!(ev, PointerEvent::Up { .. });
            if is_up || now.saturating_sub(self.last_vol_apply_ms) >= 75 {
                self.last_vol_apply_ms = now;
                let _ = exec_shell(&format!("audio volume {}", self.volume));
            }
            dirty = true;
        }

        if self.ui.interact(id::BTN_PLAY, btns[0], ev) {
            self.toggle_play_pause();
            dirty = true;
        }
        if self.ui.interact(id::BTN_STOP, btns[1], ev) {
            self.stop_playback();
            dirty = true;
        }
        if self.ui.interact(id::BTN_PREV, btns[2], ev) {
            self.step_track(-1);
            if self.playing {
                self.play_selected();
            }
            dirty = true;
        }
        if self.ui.interact(id::BTN_NEXT, btns[3], ev) {
            self.step_track(1);
            if self.playing {
                self.play_selected();
            }
            dirty = true;
        }
        if self.ui.interact(id::BTN_REPEAT, btns[4], ev) {
            self.repeat = !self.repeat;
            dirty = true;
        }
        if self.ui.interact(id::BTN_SHUFFLE, btns[5], ev) {
            self.shuffle = !self.shuffle;
            dirty = true;
        }
        if self.ui.interact(id::BTN_TONE, btns[6], ev) {
            let _ = audio_play_tone(523, 150);
            let _ = audio_play_tone(659, 150);
            let _ = audio_play_tone(784, 200);
            self.eq_active_ticks = 18;
            self.status = self.loc.tr("media.chime_played", "Played C-Major Hardware DMA Test Chord");
            dirty = true;
        }
        if self.ui.interact(id::BTN_MUTE, btns[7], ev) {
            self.muted = !self.muted;
            let _ = exec_shell(if self.muted { "audio mute on" } else { "audio mute off" });
            dirty = true;
        }
        if self.ui.interact(id::BTN_OPEN, btns[8], ev) {
            let title = self.loc.tr("media.open", "Open Audio File");
            let start = Self::user_music_dir();
            if !win.openFileDialog(TAG_OPEN, &title, &start) {
                let body = self.loc.tr("media.open_prompt", "Enter VFS audio file or folder path:");
                self.modal.open_prompt(TAG_OPEN, &title, &body, &start, "/Artan/Users/...", &title);
            }
            dirty = true;
        }
        if self.ui.interact(id::BTN_SCAN, r_scan, ev) {
            self.load_playlist("");
            dirty = true;
        }

        let mut excl = btns.to_vec();
        excl.push(vol_slider);
        excl.push(r_scan);
        if !dirty && self.drag.interact(win, top_card, ev, &excl, false) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let fr = self.filter_rect();
        let (f_dirty, _) = self.filter.interact(fr, ev);
        if f_dirty {
            self.sync_list();
            dirty = true;
        }

        let lr = self.list_rect();
        if let PointerEvent::Down { x, y, button: 2 } = ev {
            if lr.contains(x, y) {
                self.ctx_menu.show(
                    x,
                    y,
                    self.win_w,
                    self.win_h,
                    vec![
                        MenuEntry::item(CTX_PLAY, "Play Selected Track").with_icon(IconId::Audio),
                        MenuEntry::item(CTX_COPY_PATH, "Copy Track Path").with_icon(IconId::Notes),
                        MenuEntry::item(CTX_RESCAN, "Rescan Music Folder")
                            .with_icon(IconId::Folder)
                            .with_divider(),
                        MenuEntry::danger(CTX_REMOVE, "Remove from Queue"),
                    ],
                );
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        match self.list.interact(lr, ev) {
            ListAction::Selected(vis_idx) => {
                if let Some(&orig) = self.visible_indices.get(vis_idx) {
                    self.selected = orig;
                    self.sync_list();
                }
                dirty = true;
            }
            ListAction::Activated(vis_idx) => {
                if let Some(&orig) = self.visible_indices.get(vis_idx) {
                    self.selected = orig;
                    self.play_selected();
                }
                dirty = true;
            }
            ListAction::Redraw => dirty = true,
            _ => {}
        }

        let (mx, my) = ev.coords();
        win.setCursor(if fr.contains(mx, my) {
            cursor_kind::IBEAM
        } else if self.ui.hovered.is_some() || lr.contains(mx, my) {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        let vis = self.ui.finish(ev);
        dirty || vis
    }
}
