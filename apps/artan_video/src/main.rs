//! # Artan Cinema Video Player (`video.artapp` — Artan UI CSD)
//!
//! Modern Ring 3 multi-format video player built on `SYS_VIDEO_OP` and Artan UI:
//! - Native `Layer 5` File Open dialog (`win.openFileDialog`) + active-user `/Videos` discovery
//! - Collapsible Playlist Drawer (`ListView`), Playback Speed (`0.5x` / `1x` / `2x`), Fullscreen (`F11`)
//! - Interactive timeline scrubber with `MM:SS` timecode & frame counter HUD
//! - Right-click `ContextMenuState`, keyboard shortcuts (`Space`, `Left`/`Right`, `L`, `P`), and Drag-and-Drop.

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
    cursor_kind, is_video_extension, list_dir_entries, sys_config, uptime_ms, video_decode_frame,
    video_probe, VideoMeta,
};
use libartan_ui::{
    draw_button, draw_card, draw_image_view, keys, AppHandler, ArtanApp, ArtanWindow,
    ButtonVariant, Canvas, Color, ContextMenuState, CsdState, DragRegionState, IconId, ListAction,
    ListItem, ListView, MenuEntry, ModalDialog, ModalResult, PointerEvent, Rect, Theme, UiState,
    WidgetId, WindowConfig, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
};

libartan::entry_point!(main);

const ID_PLAY: WidgetId = 10;
const ID_PREV_F: WidgetId = 11;
const ID_NEXT_F: WidgetId = 12;
const ID_LOOP: WidgetId = 13;
const ID_SPEED: WidgetId = 14;
const ID_PLAYLIST: WidgetId = 15;
const ID_FULLSCREEN: WidgetId = 16;
const ID_OPEN: WidgetId = 17;

const TAG_OPEN: u32 = 1;

const CTX_PLAY: u32 = 1;
const CTX_LOOP: u32 = 2;
const CTX_SPEED: u32 = 3;
const CTX_PLAYLIST: u32 = 4;
const CTX_FULLSCREEN: u32 = 5;
const CTX_OPEN: u32 = 6;

const MAX_FRAME_W: u32 = 768;
const MAX_FRAME_H: u32 = 480;

const SPEED_LABELS: [&str; 3] = ["0.5x", "1x", "2x"];

struct VideoApp {
    loc: LocaleCatalog,
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    ctx_menu: ContextMenuState,
    modal: ModalDialog,
    playlist: Vec<String>,
    list_view: ListView,
    show_playlist: bool,
    cur_idx: usize,
    meta: Option<VideoMeta>,
    frame_pixels: Vec<u32>,
    frame_w: u32,
    frame_h: u32,
    cur_frame: u32,
    playing: bool,
    looping: bool,
    speed_idx: usize, // 0 = 0.5x, 1 = 1x, 2 = 2x
    next_frame_ms: u64,
    scrubbing: bool,
    fullscreen: bool,
    win_w: i32,
    win_h: i32,
    init_arg: String,
}

impl VideoApp {
    fn new(arg: &str) -> Self {
        Self {
            loc: LocaleCatalog::for_current_app("artan.video"),
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            playlist: Vec::new(),
            list_view: ListView::new().with_empty_text("No videos in folder"),
            show_playlist: false,
            cur_idx: 0,
            meta: None,
            frame_pixels: vec![0u32; (MAX_FRAME_W as usize) * (MAX_FRAME_H as usize)],
            frame_w: 0,
            frame_h: 0,
            cur_frame: 0,
            playing: false,
            looping: true,
            speed_idx: 1,
            next_frame_ms: 0,
            scrubbing: false,
            fullscreen: false,
            win_w: 840,
            win_h: 560,
            init_arg: String::from(arg.trim()),
        }
    }

    fn user_videos_dir() -> String {
        let cfg = sys_config();
        for line in cfg.lines() {
            if let Some(u) = line.strip_prefix("user=") {
                let name = u.trim();
                if !name.is_empty() {
                    return format!("/Artan/Users/{}/Videos", name);
                }
            }
        }
        String::from("/Artan/Users/artan/Videos")
    }

    fn scan_dir(dir: &str) -> Vec<String> {
        let mut out = Vec::new();
        for ent in list_dir_entries(dir) {
            if !ent.is_dir && is_video_extension(&ent.name) {
                out.push(format!("{}/{}", dir.trim_end_matches('/'), ent.name));
            }
        }
        out.sort();
        out
    }

    fn sync_playlist_view(&mut self) {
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

    fn open_path(&mut self, path: &str) {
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

    fn load_current(&mut self) {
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

    fn frame_interval_ms(&self) -> u64 {
        let fps = self.meta.as_ref().map(|m| m.fps).unwrap_or(8).clamp(1, 30) as u64;
        let base = (1000 / fps).max(33);
        match self.speed_idx {
            0 => base * 2,
            2 => (base / 2).max(20),
            _ => base,
        }
    }

    fn decode_frame(&mut self, idx: u32) {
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

    fn drawer_width(&self) -> i32 {
        if self.show_playlist && !self.fullscreen && self.win_w >= 640 {
            224
        } else {
            0
        }
    }

    fn viewport_rect(&self) -> Rect {
        if self.fullscreen {
            Rect::new(0, 0, self.win_w.max(1), self.win_h.max(1))
        } else {
            let dw = self.drawer_width();
            let gap = if dw > 0 { 10 } else { 0 };
            Rect::new(
                14,
                CSD_HEADER_H + 10,
                (self.win_w - 28 - dw - gap).max(160),
                (self.win_h - CSD_HEADER_H - 108).max(120),
            )
        }
    }

    fn drawer_rect(&self) -> Rect {
        let dw = self.drawer_width();
        if dw <= 0 {
            return Rect::new(0, 0, 0, 0);
        }
        let vp = self.viewport_rect();
        Rect::new(vp.right() + 10, vp.y, dw, vp.h)
    }

    fn scrubber_rect(&self) -> Rect {
        Rect::new(16, self.win_h - 82, (self.win_w - 32).max(120), 14)
    }

    fn transport_rects(&self) -> (Rect, [Rect; 8]) {
        let bar = Rect::new(0, self.win_h - 56, self.win_w, 48);
        let y = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let open_r = Rect::new((self.win_w - 76).max(460), y, 62, BUTTON_HEIGHT_COMPACT);
        let fs_r = Rect::new(open_r.x - 56, y, 50, BUTTON_HEIGHT_COMPACT);
        let pl_r = Rect::new(fs_r.x - 76, y, 70, BUTTON_HEIGHT_COMPACT);
        let btns = [
            Rect::new(14, y, 74, BUTTON_HEIGHT_COMPACT),  // Play / Pause
            Rect::new(94, y, 38, BUTTON_HEIGHT_COMPACT),  // |<
            Rect::new(138, y, 38, BUTTON_HEIGHT_COMPACT), // >|
            Rect::new(184, y, 56, BUTTON_HEIGHT_COMPACT), // Loop
            Rect::new(246, y, 50, BUTTON_HEIGHT_COMPACT), // Speed
            pl_r,                                         // Playlist
            fs_r,                                         // F11
            open_r,                                       // Open
        ];
        (bar, btns)
    }

    fn scrub_at(&mut self, mx: i32) {
        let total = self.meta.as_ref().map(|m| m.frame_count).unwrap_or(0);
        if total <= 1 {
            return;
        }
        let sc = self.scrubber_rect();
        let rel = (mx - sc.x).clamp(0, sc.w.max(1));
        let target = ((rel as u64 * (total - 1) as u64) / sc.w.max(1) as u64) as u32;
        self.decode_frame(target);
    }

    fn open_dialog(&mut self, win: &ArtanWindow) {
        let title = self.loc.tr("video.open", "Open Video");
        let start = Self::user_videos_dir();
        if !win.openFileDialog(TAG_OPEN, &title, &start) {
            let def = self.playlist.get(self.cur_idx).cloned().unwrap_or(start);
            let body = self.loc.tr("video.open_prompt", "Enter VFS video file path:");
            self.modal
                .open_prompt(TAG_OPEN, &title, &body, &def, "/Artan/Users/...", &title);
        }
    }

    fn fmt_timecode(frame: u32, fps: u32) -> String {
        let secs = frame / fps.max(1);
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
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
        if self.ui.interact(ID_PLAY, btns[0], ev) {
            if self.meta.as_ref().map(|m| m.playable).unwrap_or(false) {
                self.playing = !self.playing;
                self.next_frame_ms = uptime_ms() + self.frame_interval_ms();
                dirty = true;
            }
        }
        if self.ui.interact(ID_PREV_F, btns[1], ev) {
            self.playing = false;
            let total = self.meta.as_ref().map(|m| m.frame_count).unwrap_or(1).max(1);
            let prev = if self.cur_frame == 0 { total - 1 } else { self.cur_frame - 1 };
            self.decode_frame(prev);
            dirty = true;
        }
        if self.ui.interact(ID_NEXT_F, btns[2], ev) {
            self.playing = false;
            self.decode_frame(self.cur_frame + 1);
            dirty = true;
        }
        if self.ui.interact(ID_LOOP, btns[3], ev) {
            self.looping = !self.looping;
            dirty = true;
        }
        if self.ui.interact(ID_SPEED, btns[4], ev) {
            self.speed_idx = (self.speed_idx + 1) % SPEED_LABELS.len();
            dirty = true;
        }
        if self.ui.interact(ID_PLAYLIST, btns[5], ev) {
            self.show_playlist = !self.show_playlist;
            dirty = true;
        }
        if self.ui.interact(ID_FULLSCREEN, btns[6], ev) {
            let _ = win.toggleFullscreen();
            dirty = true;
        }
        if self.ui.interact(ID_OPEN, btns[7], ev) {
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

impl AppHandler for VideoApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        let arg = self.init_arg.clone();
        self.open_path(&arg);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("video.title", "Artan Video Player"));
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
        let dr = self.drawer_rect();
        if dr.w > 0 && dr.contains(x, y) {
            return self.list_view.on_scroll(dr, delta_y);
        }
        false
    }

    fn onDrop(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _mime: u32, payload: &str) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            self.open_path(first);
            return true;
        }
        false
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            if let ModalResult::Confirmed(TAG_OPEN, val) = res {
                self.open_path(&val);
                return true;
            }
            return dirty || matches!(res, ModalResult::Cancelled);
        }
        match ch {
            ' ' => {
                if self.meta.as_ref().map(|m| m.playable).unwrap_or(false) {
                    self.playing = !self.playing;
                    self.next_frame_ms = uptime_ms() + self.frame_interval_ms();
                    return true;
                }
                false
            }
            'l' | 'L' => {
                self.looping = !self.looping;
                true
            }
            'p' | 'P' => {
                self.show_playlist = !self.show_playlist;
                true
            }
            keys::LEFT => {
                self.playing = false;
                let total = self.meta.as_ref().map(|m| m.frame_count).unwrap_or(1).max(1);
                self.decode_frame(if self.cur_frame == 0 { total - 1 } else { self.cur_frame - 1 });
                true
            }
            keys::RIGHT => {
                self.playing = false;
                self.decode_frame(self.cur_frame + 1);
                true
            }
            _ => false,
        }
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        if !self.playing {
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
        true
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        if self.fullscreen {
            canvas.clear(Color::rgb(0, 0, 0));
            let vp = self.viewport_rect();
            if let Some(m) = &self.meta {
                if m.playable && self.frame_w > 0 && self.frame_h > 0 {
                    draw_image_view(
                        canvas,
                        theme,
                        vp,
                        self.frame_w,
                        self.frame_h,
                        &self.frame_pixels,
                        false,
                        100,
                        0,
                        0,
                    );
                }
            }
            self.ctx_menu.draw(canvas, theme);
            return;
        }
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("video.title", "Artan Video Player");
        let badge = self
            .meta
            .as_ref()
            .map(|m| format!("{} · {}x{} · {}", m.codec, m.width, m.height, SPEED_LABELS[self.speed_idx]))
            .unwrap_or_default();
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        let vp = self.viewport_rect();
        if let Some(m) = &self.meta {
            if m.playable && self.frame_w > 0 && self.frame_h > 0 {
                draw_image_view(
                    canvas,
                    theme,
                    vp,
                    self.frame_w,
                    self.frame_h,
                    &self.frame_pixels,
                    false,
                    100,
                    0,
                    0,
                );
            } else {
                draw_card(canvas, theme, vp, 12);
                let fname = self
                    .playlist
                    .get(self.cur_idx)
                    .and_then(|p| p.rsplit('/').next())
                    .unwrap_or("Video");
                canvas.draw_text_centered(Rect::new(vp.x, vp.y + 60, vp.w, 32), fname, theme.text_primary, 2);
                let spec = format!(
                    "{}  |  {}x{}  |  {} fps  |  {}.{:02}s",
                    m.codec,
                    m.width,
                    m.height,
                    m.fps,
                    m.duration_ms / 1000,
                    (m.duration_ms % 1000) / 10
                );
                canvas.draw_text_centered(Rect::new(vp.x, vp.y + 110, vp.w, 24), &spec, theme.accent, 1);
                let note = self.loc.tr("video.meta_only", "Container metadata probed.");
                canvas.draw_text_centered(Rect::new(vp.x, vp.y + 148, vp.w, 24), &note, theme.text_muted, 1);
            }
        } else {
            draw_card(canvas, theme, vp, 12);
            let empty = self.loc.tr("video.empty", "No video loaded — record with PrtSc Capture or click Open.");
            canvas.draw_text_centered(vp, &empty, theme.text_muted, 1);
        }

        // Collapsible Playlist Drawer
        let dr = self.drawer_rect();
        if dr.w > 0 && dr.h > 0 {
            self.list_view.draw(canvas, theme, dr, true);
        }

        // Timeline Scrubber + Timecode HUD
        let sc = self.scrubber_rect();
        canvas.fill_rounded_rect(
            sc,
            7,
            theme.bg.with_alpha(if theme.is_light { 96 } else { 126 }),
        );
        let (total, fps) = self
            .meta
            .as_ref()
            .map(|m| (m.frame_count, m.fps.max(1)))
            .unwrap_or((0, 8));
        if total > 1 {
            let fill_w = ((sc.w as u64 * self.cur_frame as u64) / (total - 1) as u64) as i32;
            canvas.fill_rounded_rect(Rect::new(sc.x, sc.y, fill_w.max(10).min(sc.w), sc.h), 7, theme.accent);
        }

        let hud_y = sc.y - 18;
        let tc = format!(
            "{} / {}   |   Frame {} / {}",
            Self::fmt_timecode(self.cur_frame, fps),
            Self::fmt_timecode(total, fps),
            self.cur_frame + if total > 0 { 1 } else { 0 },
            total
        );
        canvas.draw_text_px(16, hud_y, &tc, theme.text_muted, 13, self.win_w - 32);

        // Transport bar
        let (_, btns) = self.transport_rects();
        let l_play = if self.playing {
            self.loc.tr("video.pause", "Pause")
        } else {
            self.loc.tr("video.play", "Play")
        };
        let l_loop = self.loc.tr("video.loop", "Loop");
        let l_open = self.loc.tr("video.open", "Open");
        draw_button(canvas, theme, &self.ui, ID_PLAY, btns[0], &l_play, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, ID_PREV_F, btns[1], "|<", ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_NEXT_F, btns[2], ">|", ButtonVariant::Standard, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_LOOP,
            btns[3],
            &l_loop,
            if self.looping { ButtonVariant::Operator } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_SPEED,
            btns[4],
            SPEED_LABELS[self.speed_idx],
            ButtonVariant::Subtle,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_PLAYLIST,
            btns[5],
            "List",
            if self.show_playlist { ButtonVariant::Operator } else { ButtonVariant::Standard },
            1,
        );
        draw_button(canvas, theme, &self.ui, ID_FULLSCREEN, btns[6], "F11", ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, ID_OPEN, btns[7], &l_open, ButtonVariant::Standard, 1);

        self.modal.draw(canvas, theme, &self.ui);
        self.ctx_menu.draw(canvas, theme);
    }
}

fn main(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.video");
    let title = loc.tr("video.title", "Artan Video Player");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.video",
            title: &title,
            width: 840,
            height: 560,
            min_width: 600,
            min_height: 400,
        },
        VideoApp::new(args),
    )
}
