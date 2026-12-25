//! # Artan Media Studio (`media.artapp` — Artan UI CSD)
//!
//! Modern Ring 3 multi-format audio player & playlist manager built on `SYS_AUDIO_OP`,
//! Intel HDA / AC'97 DMA audio, and Artan UI:
//! - 12-band animated spectrum visualizer + live elapsed/duration timeline bar
//! - Smooth `Slider` Master Volume (`0..100%`), Mute, Repeat & Shuffle controls
//! - Native `Layer 5` File Open dialog (`win.openFileDialog`), dynamic active-user Music folder
//! - Filter `TextInput`, `44px` `ListView` playlist, and right-click `ContextMenuState`.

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
    audio_play_file, audio_play_tone, audio_probe, clipboard_set, cursor_kind, exec_shell,
    is_audio_extension, list_dir_entries, sys_config, uptime_ms, AudioMeta,
};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_progress_bar, draw_slider, AppHandler, ArtanApp,
    ArtanWindow, ButtonVariant, Canvas, Color, ContextMenuState, CsdState, DragRegionState,
    IconId, ListAction, ListItem, ListView, MenuEntry, ModalDialog, ModalResult, PointerEvent,
    Rect, Slider, TextInput, Theme, UiState, WidgetEvent, WidgetId, WindowConfig,
    BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
};

libartan::entry_point!(main);

const ID_PLAY: WidgetId = 10;
const ID_PREV: WidgetId = 11;
const ID_NEXT: WidgetId = 12;
const ID_TONE: WidgetId = 13;
const ID_MUTE: WidgetId = 14;
const ID_REPEAT: WidgetId = 15;
const ID_SHUFFLE: WidgetId = 16;
const ID_OPEN: WidgetId = 17;
const ID_SCAN: WidgetId = 18;
const ID_VOL_SLIDER: WidgetId = 19;

const TAG_OPEN: u32 = 1;

const CTX_PLAY: u32 = 1;
const CTX_COPY_PATH: u32 = 2;
const CTX_REMOVE: u32 = 3;
const CTX_RESCAN: u32 = 4;

struct TrackItem {
    path: String,
    name: String,
    meta: Option<AudioMeta>,
}

struct MediaApp {
    loc: LocaleCatalog,
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    ctx_menu: ContextMenuState,
    modal: ModalDialog,
    filter: TextInput,
    list: ListView,
    tracks: Vec<TrackItem>,
    visible_indices: Vec<usize>,
    selected: usize,
    volume: u8,
    muted: bool,
    repeat: bool,
    shuffle: bool,
    status: String,
    eq_phase: u32,
    eq_active_ticks: u32,
    play_start_ms: u64,
    play_dur_ms: u64,
    last_vol_apply_ms: u64,
    win_w: i32,
    win_h: i32,
    init_arg: String,
}

impl MediaApp {
    fn new(arg: &str) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.media");
        let mut filter = TextInput::new(&loc.tr("media.filter", "Filter tracks by title or codec..."))
            .with_max_len(48);
        filter.leading_icon = Some("search");
        filter.show_clear_btn = true;
        Self {
            loc,
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            filter,
            list: ListView::new().with_empty_text("No audio tracks found — click Open or drop a file"),
            tracks: Vec::new(),
            visible_indices: Vec::new(),
            selected: 0,
            volume: 80,
            muted: false,
            repeat: false,
            shuffle: false,
            status: String::new(),
            eq_phase: 0,
            eq_active_ticks: 0,
            play_start_ms: 0,
            play_dur_ms: 0,
            last_vol_apply_ms: 0,
            win_w: 780,
            win_h: 560,
            init_arg: String::from(arg.trim()),
        }
    }

    fn user_music_dir() -> String {
        let cfg = sys_config();
        for line in cfg.lines() {
            if let Some(u) = line.strip_prefix("user=") {
                let name = u.trim();
                if !name.is_empty() {
                    return format!("/Artan/Users/{}/Music", name);
                }
            }
        }
        String::from("/Artan/Users/artan/Music")
    }

    fn scan_dir(dir: &str) -> Vec<String> {
        let mut out = Vec::new();
        for ent in list_dir_entries(dir) {
            if !ent.is_dir && is_audio_extension(&ent.name) {
                out.push(format!("{}/{}", dir.trim_end_matches('/'), ent.name));
            }
        }
        out.sort();
        out
    }

    fn load_playlist(&mut self, target: &str) {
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

    fn sync_list(&mut self) {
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

    fn play_selected(&mut self) {
        let Some(track) = self.tracks.get(self.selected) else {
            return;
        };
        let path = track.path.clone();
        let playable = track.meta.as_ref().map(|m| m.playable).unwrap_or(false);
        let dur = track.meta.as_ref().map(|m| m.duration_ms).unwrap_or(0);
        if playable {
            if let Some(frames) = audio_play_file(&path) {
                self.status = format!(
                    "{} ({} frames)",
                    self.loc.tr("media.playing", "Playing via Hardware DMA Audio"),
                    frames
                );
                self.eq_active_ticks = 32;
                self.play_start_ms = uptime_ms();
                self.play_dur_ms = dur.max(1500);
            } else {
                self.status = format!("Audio playback failed: {}", path);
            }
        } else {
            self.status = self.loc.tr("media.meta_only", "Container metadata probed.");
        }
        self.sync_list();
    }

    fn step_track(&mut self, delta: isize) {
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

    fn sync_audio_state(&mut self) {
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

    fn fmt_dur(ms: u64) -> String {
        let s = ms / 1000;
        format!("{:02}:{:02}", s / 60, s % 60)
    }

    fn hero_rect(&self) -> Rect {
        Rect::new(14, CSD_HEADER_H + 10, (self.win_w - 28).max(240), 178)
    }

    fn control_rects(&self) -> ([Rect; 8], Rect) {
        let top = self.hero_rect();
        let by = top.bottom() - 40;
        let sl_w = 152;
        let vol_slider = Rect::new(top.right() - 14 - sl_w, by - 2, sl_w, 32);
        let btns = [
            Rect::new(top.x + 14, by, 90, BUTTON_HEIGHT_COMPACT),  // Play
            Rect::new(top.x + 110, by, 44, BUTTON_HEIGHT_COMPACT), // Prev
            Rect::new(top.x + 160, by, 44, BUTTON_HEIGHT_COMPACT), // Next
            Rect::new(top.x + 212, by, 60, BUTTON_HEIGHT_COMPACT), // Repeat
            Rect::new(top.x + 278, by, 62, BUTTON_HEIGHT_COMPACT), // Shuffle
            Rect::new(top.x + 348, by, 72, BUTTON_HEIGHT_COMPACT), // Chime
            Rect::new(vol_slider.x - 58, by, 50, BUTTON_HEIGHT_COMPACT), // Mute
            Rect::new(top.right() - 134, top.y + 12, 58, BUTTON_HEIGHT_COMPACT), // Open
        ];
        (btns, vol_slider)
    }

    fn scan_btn_rect(&self) -> Rect {
        let top = self.hero_rect();
        Rect::new(top.right() - 70, top.y + 12, 56, BUTTON_HEIGHT_COMPACT)
    }

    fn filter_rect(&self) -> Rect {
        let top = self.hero_rect();
        Rect::new(14, top.bottom() + 10, (self.win_w - 28).max(200), 30)
    }

    fn list_rect(&self) -> Rect {
        let fr = self.filter_rect();
        Rect::new(14, fr.bottom() + 8, (self.win_w - 28).max(200), (self.win_h - fr.bottom() - 36).max(96))
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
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
            ID_VOL_SLIDER,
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

        if self.ui.interact(ID_PLAY, btns[0], ev) {
            self.play_selected();
            dirty = true;
        }
        if self.ui.interact(ID_PREV, btns[1], ev) {
            self.step_track(-1);
            dirty = true;
        }
        if self.ui.interact(ID_NEXT, btns[2], ev) {
            self.step_track(1);
            dirty = true;
        }
        if self.ui.interact(ID_REPEAT, btns[3], ev) {
            self.repeat = !self.repeat;
            dirty = true;
        }
        if self.ui.interact(ID_SHUFFLE, btns[4], ev) {
            self.shuffle = !self.shuffle;
            dirty = true;
        }
        if self.ui.interact(ID_TONE, btns[5], ev) {
            let _ = audio_play_tone(523, 150);
            let _ = audio_play_tone(659, 150);
            let _ = audio_play_tone(784, 200);
            self.eq_active_ticks = 18;
            self.status = String::from("Played C-Major Hardware DMA Test Chord");
            dirty = true;
        }
        if self.ui.interact(ID_MUTE, btns[6], ev) {
            self.muted = !self.muted;
            let _ = exec_shell(if self.muted { "audio mute on" } else { "audio mute off" });
            dirty = true;
        }
        if self.ui.interact(ID_OPEN, btns[7], ev) {
            let title = self.loc.tr("media.open", "Open Audio File");
            let start = Self::user_music_dir();
            if !win.openFileDialog(TAG_OPEN, &title, &start) {
                let body = self.loc.tr("media.open_prompt", "Enter VFS audio file or folder path:");
                self.modal.open_prompt(TAG_OPEN, &title, &body, &start, "/Artan/Users/...", &title);
            }
            dirty = true;
        }
        if self.ui.interact(ID_SCAN, r_scan, ev) {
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

impl AppHandler for MediaApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        self.sync_audio_state();
        let arg = self.init_arg.clone();
        self.load_playlist(&arg);
        if !arg.is_empty() && !self.tracks.is_empty() {
            self.play_selected();
        }
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.filter.placeholder = self.loc.tr("media.filter", "Filter tracks by title or codec...");
        win.setTitle(&self.loc.tr("media.title", "Artan Media Player"));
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
            self.load_playlist(value);
            if !self.tracks.is_empty() {
                self.play_selected();
            }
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

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        let lr = self.list_rect();
        self.list.on_scroll(lr, delta_y)
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            if let ModalResult::Confirmed(TAG_OPEN, val) = res {
                self.load_playlist(&val);
                return true;
            }
            return dirty || matches!(res, ModalResult::Cancelled);
        }
        if self.filter.focused {
            let fr = self.filter_rect();
            match self.filter.handle_key_ex(Some(fr), ch) {
                WidgetEvent::TextChanged => {
                    self.sync_list();
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }
        false
    }

    fn onDrop(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _mime: u32, payload: &str) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            self.load_playlist(first);
            self.play_selected();
            return true;
        }
        false
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        if self.eq_active_ticks > 0 {
            self.eq_active_ticks -= 1;
            self.eq_phase = self.eq_phase.wrapping_add(1);
            if self.eq_active_ticks == 0 && self.repeat && !self.tracks.is_empty() {
                self.play_selected();
            }
            return true;
        }
        if self.play_dur_ms > 0 && now_ms.saturating_sub(self.play_start_ms) < self.play_dur_ms {
            return true;
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("media.title", "Artan Media Player");
        let badge = format!(
            "{} tracks  |  Vol {}%{}",
            self.tracks.len(),
            self.volume,
            if self.muted { " (Muted)" } else { "" }
        );
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        // Now Playing Studio Hero Card
        let top_card = self.hero_rect();
        draw_card(canvas, theme, top_card, 14);

        // 12-Band Animated Spectrum Tile
        let art = Rect::new(top_card.x + 14, top_card.y + 14, 108, 86);
        canvas.fill_rounded_rect(art, 12, theme.accent.with_alpha(38));
        canvas.stroke_rounded_rect(art, 12, theme.accent.with_alpha(110));
        for b in 0..12i32 {
            let h = if self.eq_active_ticks > 0 {
                let p = ((self.eq_phase as i32 * 5 + b * 11) % 18) - 9;
                (16 + (9 - p.abs()) * 6).clamp(10, 68)
            } else {
                12 + ((b * 13) % 24)
            };
            let bar_col = if b % 3 == 0 {
                theme.accent
            } else {
                theme.accent.mix(theme.ok_green, 80)
            };
            canvas.fill_rounded_rect(
                Rect::new(art.x + 7 + b * 8, art.bottom() - 8 - h, 5, h),
                2,
                bar_col,
            );
        }

        // Track Metadata
        let tx = art.right() + 16;
        let tw = (top_card.right() - tx - 144).max(120);
        let mut dur_ms = 0u64;
        if let Some(tr) = self.tracks.get(self.selected) {
            let display_title = tr
                .meta
                .as_ref()
                .filter(|m| !m.title.is_empty())
                .map(|m| m.title.as_str())
                .unwrap_or(tr.name.as_str());
            canvas.draw_text_scaled(tx, top_card.y + 14, display_title, theme.text_primary, 1, tw);
            if let Some(m) = &tr.meta {
                dur_ms = m.duration_ms;
                let sub = if !m.artist.is_empty() {
                    format!("{}  |  {} ({})", m.artist, m.format, m.codec)
                } else {
                    format!("{}  |  {}", m.format, m.codec)
                };
                canvas.draw_text(tx, top_card.y + 38, &sub, theme.accent, tw);
                let tech = format!(
                    "{} Hz  |  {} ch  |  {} kbps  |  {}",
                    m.sample_rate,
                    m.channels,
                    m.bitrate_kbps,
                    Self::fmt_dur(m.duration_ms)
                );
                canvas.draw_text_px(tx, top_card.y + 60, &tech, theme.text_muted, 13, tw);
            }
            if !self.status.is_empty() {
                canvas.draw_text_px(tx, top_card.y + 82, &self.status, theme.ok_green, 13, tw);
            }
        } else {
            let empty = self.loc.tr("media.empty", "No audio files found — click Open to browse.");
            canvas.draw_text(tx, top_card.y + 38, &empty, theme.text_muted, tw);
        }

        // Elapsed / Total Timeline Bar
        let tl_y = top_card.y + 112;
        let elapsed_ms = if self.play_dur_ms > 0 {
            uptime_ms().saturating_sub(self.play_start_ms).min(self.play_dur_ms)
        } else {
            0
        };
        let pct = if self.play_dur_ms > 0 {
            ((elapsed_ms * 100) / self.play_dur_ms.max(1)).min(100) as u8
        } else {
            0
        };
        let t_left = Self::fmt_dur(elapsed_ms);
        let t_right = Self::fmt_dur(dur_ms.max(self.play_dur_ms));
        canvas.draw_text_px(top_card.x + 14, tl_y - 2, &t_left, theme.text_muted, 13, 48);
        draw_progress_bar(
            canvas,
            theme,
            Rect::new(top_card.x + 64, tl_y + 2, (top_card.w - 128).max(80), 8),
            pct,
            theme.accent,
        );
        canvas.draw_text_right(
            Rect::new(top_card.right() - 60, tl_y - 3, 46, 18),
            &t_right,
            theme.text_muted,
            1,
            0,
        );

        let (btns, vol_slider) = self.control_rects();
        let r_scan = self.scan_btn_rect();
        let l_play = self.loc.tr("media.play", "Play");
        let l_open = self.loc.tr("media.open", "Open");
        let l_mute = self.loc.tr("media.mute", "Mute");
        draw_button(canvas, theme, &self.ui, ID_PLAY, btns[0], &l_play, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, ID_PREV, btns[1], "|<", ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_NEXT, btns[2], ">|", ButtonVariant::Standard, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_REPEAT,
            btns[3],
            "Loop",
            if self.repeat { ButtonVariant::Operator } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_SHUFFLE,
            btns[4],
            "Shuf",
            if self.shuffle { ButtonVariant::Operator } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(canvas, theme, &self.ui, ID_TONE, btns[5], "Chime", ButtonVariant::Subtle, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_MUTE,
            btns[6],
            &l_mute,
            if self.muted { ButtonVariant::Danger } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(canvas, theme, &self.ui, ID_OPEN, btns[7], &l_open, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_SCAN, r_scan, "Scan", ButtonVariant::Subtle, 1);
        draw_slider(
            canvas,
            theme,
            &self.ui,
            ID_VOL_SLIDER,
            vol_slider,
            if self.muted { 0 } else { self.volume as i32 },
            0,
            100,
            "%",
        );

        // Filter Input + 44px ListView Playlist
        let fr = self.filter_rect();
        let f_hov = fr.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.filter
            .draw_styled(canvas, theme, fr, self.filter.focused, f_hov, true);

        let lr = self.list_rect();
        self.list.draw(canvas, theme, lr, true);

        draw_divider(canvas, theme, 14, self.win_h - 24, self.win_w - 28);
        let foot = format!("{} track(s) in library", self.visible_indices.len());
        canvas.draw_text_px(16, self.win_h - 19, &foot, theme.text_muted, 13, self.win_w - 32);

        self.modal.draw(canvas, theme, &self.ui);
        self.ctx_menu.draw(canvas, theme);
    }
}

fn main(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.media");
    let title = loc.tr("media.title", "Artan Media Player");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.media",
            title: &title,
            width: 780,
            height: 560,
            min_width: 620,
            min_height: 420,
        },
        MediaApp::new(args),
    )
}
