//! # Artan Video Player (`video.artapp`)
//!
//! Dedicated Ring 3 multi-format video player built on `SYS_VIDEO_OP` and Artan UI CSD.
//! Supports smooth playback, timeline scrubbing, frame-by-frame stepping, and looping for
//! `.avi` (MJPEG/RGB), `.mjpeg`, `.y4m`, and `.artvid`, plus metadata probing for `.mp4`/`.mkv`/`.webm`.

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
    cursor_kind, is_video_extension, list_dir_entries, uptime_ms, video_decode_frame, video_probe,
    VideoMeta,
};
use libartan_ui::{
    draw_button, draw_card, draw_image_view, keys, AppHandler, ArtanApp, ArtanWindow,
    ButtonVariant, Canvas, Color, CsdState, DragRegionState, ModalDialog, ModalResult,
    PointerEvent, Rect, Theme, UiState, WidgetId, WindowConfig, BUTTON_HEIGHT, CSD_HEADER_H,
};

libartan::entry_point!(main);

const ID_PLAY: WidgetId = 10;
const ID_PREV_F: WidgetId = 11;
const ID_NEXT_F: WidgetId = 12;
const ID_LOOP: WidgetId = 13;
const ID_OPEN: WidgetId = 14;
const ID_PREV_VID: WidgetId = 15;
const ID_NEXT_VID: WidgetId = 16;
const TAG_OPEN: u32 = 1;

const MAX_FRAME_W: u32 = 768;
const MAX_FRAME_H: u32 = 480;

struct VideoApp {
    loc: LocaleCatalog,
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    modal: ModalDialog,
    playlist: Vec<String>,
    cur_idx: usize,
    meta: Option<VideoMeta>,
    frame_pixels: Vec<u32>,
    frame_w: u32,
    frame_h: u32,
    cur_frame: u32,
    playing: bool,
    looping: bool,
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
            modal: ModalDialog::new(),
            playlist: Vec::new(),
            cur_idx: 0,
            meta: None,
            frame_pixels: vec![0u32; (MAX_FRAME_W as usize) * (MAX_FRAME_H as usize)],
            frame_w: 0,
            frame_h: 0,
            cur_frame: 0,
            playing: false,
            looping: true,
            next_frame_ms: 0,
            scrubbing: false,
            fullscreen: false,
            win_w: 780,
            win_h: 530,
            init_arg: String::from(arg.trim()),
        }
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

    fn open_path(&mut self, path: &str) {
        let clean = path.trim();
        if clean.is_empty() {
            self.playlist = Self::scan_dir("/Artan/Users/artan/Videos");
            self.cur_idx = 0;
            self.load_current();
            return;
        }
        let parent = clean.rsplit_once('/').map(|(p, _)| if p.is_empty() { "/" } else { p }).unwrap_or("/");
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
        (1000 / fps).max(33)
    }

    fn decode_frame(&mut self, idx: u32) {
        let Some(path) = self.playlist.get(self.cur_idx).cloned() else {
            return;
        };
        let total = self.meta.as_ref().map(|m| m.frame_count).unwrap_or(1).max(1);
        let f = idx % total;
        if let Some((dw, dh)) = video_decode_frame(&path, f, MAX_FRAME_W, MAX_FRAME_H, &mut self.frame_pixels) {
            self.cur_frame = f;
            self.frame_w = dw;
            self.frame_h = dh;
        }
    }

    fn viewport_rect(&self) -> Rect {
        if self.fullscreen {
            Rect::new(0, 0, self.win_w.max(1), self.win_h.max(1))
        } else {
            Rect::new(14, CSD_HEADER_H + 12, (self.win_w - 28).max(160), (self.win_h - CSD_HEADER_H - 110).max(120))
        }
    }

    fn scrubber_rect(&self) -> Rect {
        Rect::new(16, self.win_h - 80, (self.win_w - 32).max(120), 14)
    }

    fn transport_rects(&self) -> (Rect, [Rect; 7]) {
        let bar = Rect::new(0, self.win_h - 58, self.win_w, 50);
        let y = bar.y + (bar.h - BUTTON_HEIGHT) / 2;
        let btns = [
            Rect::new(14, y, 76, BUTTON_HEIGHT),   // Play / Pause
            Rect::new(96, y, 42, BUTTON_HEIGHT),   // |<
            Rect::new(144, y, 42, BUTTON_HEIGHT),  // >|
            Rect::new(196, y, 60, BUTTON_HEIGHT),  // Loop
            Rect::new(266, y, 42, BUTTON_HEIGHT),  // Prev video
            Rect::new(314, y, 42, BUTTON_HEIGHT),  // Next video
            Rect::new((self.win_w - 76).max(370), y, 62, BUTTON_HEIGHT), // Open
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

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.modal.open {
            let res = self.modal.interact(self.win_w, self.win_h, &mut self.ui, ev);
            let vis = self.ui.finish(ev);
            if let ModalResult::Confirmed(TAG_OPEN, val) = res {
                self.open_path(&val);
                return true;
            }
            return vis || matches!(res, ModalResult::Cancelled);
        }

        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let mut dirty = false;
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
        if self.ui.interact(ID_PREV_VID, btns[4], ev) && self.playlist.len() > 1 {
            self.cur_idx = (self.cur_idx + self.playlist.len() - 1) % self.playlist.len();
            self.load_current();
            dirty = true;
        }
        if self.ui.interact(ID_NEXT_VID, btns[5], ev) && self.playlist.len() > 1 {
            self.cur_idx = (self.cur_idx + 1) % self.playlist.len();
            self.load_current();
            dirty = true;
        }
        if self.ui.interact(ID_OPEN, btns[6], ev) {
            let def = self
                .playlist
                .get(self.cur_idx)
                .cloned()
                .unwrap_or_else(|| String::from("/Artan/Users/artan/Videos/"));
            let title = self.loc.tr("video.open", "Open");
            let body = self.loc.tr("video.open_prompt", "Enter VFS video file path:");
            self.modal.open_prompt(TAG_OPEN, &title, &body, &def, "/Artan/Users/artan/Videos/...", &title);
            dirty = true;
        }

        if self.drag.interact(win, tbar, ev, &btns, false) {
            let _ = self.ui.finish(ev);
            return true;
        }

        win.setCursor(if self.ui.hovered.is_some() || sc.contains(ev.coords().0, ev.coords().1) {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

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

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.handle_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Up { x, y, button })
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
            return;
        }
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("video.title", "Artan Video Player");
        let badge = self.meta.as_ref().map(|m| m.codec.clone()).unwrap_or_default();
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
            let empty = self.loc.tr("video.empty", "No video loaded — record one with PrtSc Capture or click Open.");
            canvas.draw_text_centered(vp, &empty, theme.text_muted, 1);
        }

        // Timeline Scrubber
        let sc = self.scrubber_rect();
        canvas.fill_rounded_rect(
            sc,
            7,
            theme.bg.with_alpha(if theme.is_light { 96 } else { 126 }),
        );
        let total = self.meta.as_ref().map(|m| m.frame_count).unwrap_or(0);
        if total > 1 {
            let fill_w = ((sc.w as u64 * self.cur_frame as u64) / (total - 1) as u64) as i32;
            canvas.fill_rounded_rect(Rect::new(sc.x, sc.y, fill_w.max(10).min(sc.w), sc.h), 7, theme.accent);
        }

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
        draw_button(canvas, theme, &self.ui, ID_PREV_VID, btns[4], "<<", ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, ID_NEXT_VID, btns[5], ">>", ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, ID_OPEN, btns[6], &l_open, ButtonVariant::Standard, 1);

        if let Some(m) = &self.meta {
            let stat = format!("Frame {}/{}  |  {} fps", self.cur_frame + 1, m.frame_count.max(1), m.fps);
            canvas.draw_text_right(
                Rect::new(365, self.win_h - 46, (self.win_w - 455).max(80), 28),
                &stat,
                theme.text_muted,
                1,
                8,
            );
        }

        self.modal.draw(canvas, theme, &self.ui);
    }
}

fn main(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.video");
    let title = loc.tr("video.title", "Artan Video Player");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.video",
            title: &title,
            width: 780,
            height: 530,
            min_width: 520,
            min_height: 360,
        },
        VideoApp::new(args),
    )
}
