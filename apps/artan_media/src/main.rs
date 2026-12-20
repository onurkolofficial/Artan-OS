//! # Artan Media Player (`media.artapp`)
//!
//! Multi-format Ring 3 audio player & playlist manager built on `SYS_AUDIO_OP`
//! (`.wav`, `.flac`, `.aiff`, `.au`, `.artau`, `.ogg`, `.mp3`, `.opus`, `.m4a`, `.aac`),
//! Phase 16D Intel HDA / AC'97 DMA audio, and Artan UI CSD.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{
    audio_play_file, audio_play_tone, audio_probe, cursor_kind, exec_shell, is_audio_extension,
    list_dir_entries, AudioMeta,
};
use libartan_ui::{
    draw_button, draw_card, draw_progress_bar, draw_table_header, draw_table_row, AppHandler,
    ArtanApp, ArtanWindow, ButtonVariant, Canvas, Color, CsdState, DragRegionState, ModalDialog,
    ModalResult, PointerEvent, Rect, ScrollState, TableColumn, Theme, UiState, WidgetId,
    WindowConfig, BUTTON_HEIGHT, CSD_HEADER_H,
};

libartan::entry_point!(main);

const ID_PLAY: WidgetId = 10;
const ID_PREV: WidgetId = 11;
const ID_NEXT: WidgetId = 12;
const ID_TONE: WidgetId = 13;
const ID_VOLDN: WidgetId = 14;
const ID_VOLUP: WidgetId = 15;
const ID_MUTE: WidgetId = 16;
const ID_OPEN: WidgetId = 17;
const ID_SCAN: WidgetId = 18;
const ID_ROW_BASE: WidgetId = 100;
const TAG_OPEN: u32 = 1;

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
    modal: ModalDialog,
    tracks: Vec<TrackItem>,
    selected: usize,
    scroll: ScrollState,
    volume: u8,
    muted: bool,
    status: String,
    eq_phase: u32,
    eq_active_ticks: u32,
    win_w: i32,
    win_h: i32,
    init_arg: String,
}

impl MediaApp {
    fn new(arg: &str) -> Self {
        Self {
            loc: LocaleCatalog::for_current_app("artan.media"),
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            modal: ModalDialog::new(),
            tracks: Vec::new(),
            selected: 0,
            scroll: ScrollState::new(),
            volume: 80,
            muted: false,
            status: String::new(),
            eq_phase: 0,
            eq_active_ticks: 0,
            win_w: 720,
            win_h: 500,
            init_arg: String::from(arg.trim()),
        }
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
        let mut paths = if clean.is_empty() {
            Self::scan_dir("/Artan/Users/artan/Music")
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
        if paths.is_empty() {
            // Also check /Artan/Users/guest/Music if present
            paths = Self::scan_dir("/Artan/Users/guest/Music");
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
    }

    fn play_selected(&mut self) {
        let Some(track) = self.tracks.get(self.selected) else {
            return;
        };
        let path = track.path.clone();
        let playable = track.meta.as_ref().map(|m| m.playable).unwrap_or(false);
        if playable {
            if let Some(frames) = audio_play_file(&path) {
                self.status = format!(
                    "{} ({} frames)",
                    self.loc.tr("media.playing", "Playing via Hardware DMA Audio"),
                    frames
                );
                self.eq_active_ticks = 22;
            } else {
                self.status = format!("Audio playback failed: {}", path);
            }
        } else {
            self.status = self.loc.tr("media.meta_only", "Metadata probed.");
        }
    }

    fn sync_audio_state(&mut self) {
        let out = exec_shell("audio");
        for line in out.lines() {
            if let Some(pos) = line.find("Volume") {
                for tok in line[pos..].split(|c: char| !c.is_ascii_digit()) {
                    if let Ok(v) = tok.parse::<u8>() {
                        if v <= 100 {
                            self.volume = v;
                            break;
                        }
                    }
                }
            }
            if line.contains("Muted: Yes") || line.contains("Muted=Yes") {
                self.muted = true;
            } else if line.contains("Muted: No") || line.contains("Muted=No") {
                self.muted = false;
            }
        }
    }

    fn fmt_dur(ms: u64) -> String {
        let s = ms / 1000;
        format!("{:02}:{:02}", s / 60, s % 60)
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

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

        let top_card = Rect::new(14, CSD_HEADER_H + 10, self.win_w - 28, 156);
        let by = top_card.bottom() - 44;
        let btns = [
            Rect::new(top_card.x + 14, by, 98, BUTTON_HEIGHT),  // Play
            Rect::new(top_card.x + 118, by, 54, BUTTON_HEIGHT), // Prev
            Rect::new(top_card.x + 178, by, 54, BUTTON_HEIGHT), // Next
            Rect::new(top_card.x + 240, by, 84, BUTTON_HEIGHT), // Test Tone
            Rect::new(top_card.right() - 252, by, 30, BUTTON_HEIGHT), // Vol -
            Rect::new(top_card.right() - 216, by, 30, BUTTON_HEIGHT), // Vol +
            Rect::new(top_card.right() - 182, by, 54, BUTTON_HEIGHT), // Mute
            Rect::new(top_card.right() - 122, by, 54, BUTTON_HEIGHT), // Open
            Rect::new(top_card.right() - 62, by, 48, BUTTON_HEIGHT),  // Scan
        ];

        let mut dirty = false;
        if self.ui.interact(ID_PLAY, btns[0], ev) {
            self.play_selected();
            dirty = true;
        }
        if self.ui.interact(ID_PREV, btns[1], ev) && !self.tracks.is_empty() {
            self.selected = (self.selected + self.tracks.len() - 1) % self.tracks.len();
            dirty = true;
        }
        if self.ui.interact(ID_NEXT, btns[2], ev) && !self.tracks.is_empty() {
            self.selected = (self.selected + 1) % self.tracks.len();
            dirty = true;
        }
        if self.ui.interact(ID_TONE, btns[3], ev) {
            let _ = audio_play_tone(523, 180);
            let _ = audio_play_tone(659, 180);
            let _ = audio_play_tone(784, 220);
            self.eq_active_ticks = 16;
            self.status = String::from("Played C-Major Hardware DMA Test Chord");
            dirty = true;
        }
        if self.ui.interact(ID_VOLDN, btns[4], ev) {
            self.volume = self.volume.saturating_sub(10);
            let _ = exec_shell(&format!("audio volume {}", self.volume));
            dirty = true;
        }
        if self.ui.interact(ID_VOLUP, btns[5], ev) {
            self.volume = (self.volume + 10).min(100);
            let _ = exec_shell(&format!("audio volume {}", self.volume));
            dirty = true;
        }
        if self.ui.interact(ID_MUTE, btns[6], ev) {
            self.muted = !self.muted;
            let _ = exec_shell(if self.muted { "audio mute on" } else { "audio mute off" });
            dirty = true;
        }
        if self.ui.interact(ID_OPEN, btns[7], ev) {
            let title = self.loc.tr("media.open", "Open");
            let body = self.loc.tr("media.open_prompt", "Enter VFS audio file or folder path:");
            self.modal.open_prompt(
                TAG_OPEN,
                &title,
                &body,
                "/Artan/Users/artan/Music",
                "/Artan/Users/artan/Music/...",
                &title,
            );
            dirty = true;
        }
        if self.ui.interact(ID_SCAN, btns[8], ev) {
            self.load_playlist("");
            dirty = true;
        }

        // Free-area drag on top card empty backdrop!
        if self.drag.interact(win, top_card, ev, &btns, false) {
            let _ = self.ui.finish(ev);
            return true;
        }

        // Playlist rows + scrollbar
        let list_card = Rect::new(
            14,
            top_card.bottom() + 10,
            self.win_w - 28,
            (self.win_h - top_card.bottom() - 22).max(100),
        );
        let rows_y0 = list_card.y + 38;
        let rows_h = (list_card.bottom() - rows_y0 - 8).max(28);
        self.scroll.set_bounds((self.tracks.len() as i32) * 30, rows_h);
        let sb_track = Rect::new(list_card.right() - 12, rows_y0, 8, rows_h);
        if self.scroll.interact_scrollbar(sb_track, ev) {
            dirty = true;
        }
        let mut clicked_row = None;
        for i in 0..self.tracks.len() {
            let ry = rows_y0 + (i as i32) * 30 - self.scroll.offset;
            if ry + 28 < rows_y0 || ry > list_card.bottom() - 8 {
                continue;
            }
            let rr = Rect::new(list_card.x + 8, ry, list_card.w - 24, 28);
            if self.ui.interact(ID_ROW_BASE + i as WidgetId, rr, ev) {
                clicked_row = Some(i);
            }
        }
        if let Some(i) = clicked_row {
            let same = self.selected == i;
            self.selected = i;
            if same {
                self.play_selected();
            }
            dirty = true;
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
        win.setTitle(&self.loc.tr("media.title", "Artan Media Player"));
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
        self.scroll.scroll_wheel(delta_y, 30)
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

    fn onTick(&mut self, _win: &mut ArtanWindow, _uptime_ms: u64) -> bool {
        if self.eq_active_ticks > 0 {
            self.eq_active_ticks -= 1;
            self.eq_phase = self.eq_phase.wrapping_add(1);
            return true;
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("media.title", "Artan Media Player");
        let badge = format!(
            "Vol {}%{}",
            self.volume,
            if self.muted { " (Muted)" } else { "" }
        );
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        // Now Playing Card
        let top_card = Rect::new(14, CSD_HEADER_H + 10, self.win_w - 28, 156);
        draw_card(canvas, theme, top_card, 12);

        // Animated Equalizer Album Tile
        let art = Rect::new(top_card.x + 14, top_card.y + 14, 84, 84);
        canvas.fill_rounded_rect(art, 12, theme.accent.with_alpha(45));
        canvas.stroke_rounded_rect(art, 12, theme.accent.with_alpha(120));
        for b in 0..6i32 {
            let h = if self.eq_active_ticks > 0 {
                let p = ((self.eq_phase as i32 * 7 + b * 13) % 16) - 8;
                (20 + (8 - p.abs()) * 6).clamp(12, 64)
            } else {
                14 + ((b * 9) % 22)
            };
            canvas.fill_rounded_rect(
                Rect::new(art.x + 11 + b * 11, art.bottom() - 10 - h, 7, h),
                3,
                theme.accent,
            );
        }

        // Track Metadata
        let tx = art.right() + 16;
        let tw = (top_card.right() - tx - 14).max(120);
        if let Some(tr) = self.tracks.get(self.selected) {
            let display_title = tr
                .meta
                .as_ref()
                .filter(|m| !m.title.is_empty())
                .map(|m| m.title.as_str())
                .unwrap_or(tr.name.as_str());
            canvas.draw_text_scaled(tx, top_card.y + 16, display_title, theme.text_primary, 1, tw);
            if let Some(m) = &tr.meta {
                let sub = if !m.artist.is_empty() {
                    format!("{}  |  {} ({})", m.artist, m.format, m.codec)
                } else {
                    format!("{}  |  {}", m.format, m.codec)
                };
                canvas.draw_text(tx, top_card.y + 40, &sub, theme.accent, tw);
                let tech = format!(
                    "{} Hz  |  {} ch  |  {} kbps  |  {}",
                    m.sample_rate,
                    m.channels,
                    m.bitrate_kbps,
                    Self::fmt_dur(m.duration_ms)
                );
                canvas.draw_text(tx, top_card.y + 62, &tech, theme.text_muted, tw);
            }
            if !self.status.is_empty() {
                canvas.draw_text(tx, top_card.y + 84, &self.status, theme.ok_green, tw);
            }
        } else {
            let empty = self.loc.tr("media.empty", "No audio files found.");
            canvas.draw_text(tx, top_card.y + 38, &empty, theme.text_muted, tw);
        }

        // Volume capsule bar
        draw_progress_bar(
            canvas,
            theme,
            Rect::new(top_card.right() - 150, top_card.y + 18, 134, 10),
            if self.muted { 0 } else { self.volume },
            if self.muted { theme.danger_red } else { theme.accent },
        );

        let by = top_card.bottom() - 44;
        let l_play = self.loc.tr("media.play", "Play Track");
        let l_prev = self.loc.tr("media.prev", "Prev");
        let l_next = self.loc.tr("media.next", "Next");
        let l_tone = self.loc.tr("media.tone", "Test Tone");
        let l_mute = self.loc.tr("media.mute", "Mute");
        let l_open = self.loc.tr("media.open", "Open");
        draw_button(canvas, theme, &self.ui, ID_PLAY, Rect::new(top_card.x + 14, by, 98, BUTTON_HEIGHT), &l_play, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, ID_PREV, Rect::new(top_card.x + 118, by, 54, BUTTON_HEIGHT), &l_prev, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_NEXT, Rect::new(top_card.x + 178, by, 54, BUTTON_HEIGHT), &l_next, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_TONE, Rect::new(top_card.x + 240, by, 84, BUTTON_HEIGHT), &l_tone, ButtonVariant::Operator, 1);
        draw_button(canvas, theme, &self.ui, ID_VOLDN, Rect::new(top_card.right() - 252, by, 30, BUTTON_HEIGHT), "-", ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, ID_VOLUP, Rect::new(top_card.right() - 216, by, 30, BUTTON_HEIGHT), "+", ButtonVariant::Subtle, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_MUTE,
            Rect::new(top_card.right() - 182, by, 54, BUTTON_HEIGHT),
            &l_mute,
            if self.muted { ButtonVariant::Danger } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(canvas, theme, &self.ui, ID_OPEN, Rect::new(top_card.right() - 122, by, 54, BUTTON_HEIGHT), &l_open, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_SCAN, Rect::new(top_card.right() - 62, by, 48, BUTTON_HEIGHT), "Scan", ButtonVariant::Subtle, 1);

        // Playlist Table Card
        let list_card = Rect::new(
            14,
            top_card.bottom() + 10,
            self.win_w - 28,
            (self.win_h - top_card.bottom() - 22).max(100),
        );
        draw_card(canvas, theme, list_card, 12);
        let cols = [
            TableColumn { label: "Track", width: (list_card.w - 240).max(140), right_align: false },
            TableColumn { label: "Format", width: 84, right_align: false },
            TableColumn { label: "Status", width: 76, right_align: false },
            TableColumn { label: "Time", width: 64, right_align: true },
        ];
        draw_table_header(canvas, theme, Rect::new(list_card.x + 8, list_card.y + 8, list_card.w - 16, 26), &cols);

        let rows_y0 = list_card.y + 38;
        let rows_h = (list_card.bottom() - rows_y0 - 8).max(28);
        self.scroll.set_bounds((self.tracks.len() as i32) * 30, rows_h);
        for (i, tr) in self.tracks.iter().enumerate() {
            let ry = rows_y0 + (i as i32) * 30 - self.scroll.offset;
            if ry + 28 < rows_y0 || ry > list_card.bottom() - 8 {
                continue;
            }
            let fmt_s = tr.meta.as_ref().map(|m| m.format.as_str()).unwrap_or("Audio");
            let st_s = if tr.meta.as_ref().map(|m| m.playable).unwrap_or(false) { "DMA" } else { "Meta" };
            let dur_s = tr.meta.as_ref().map(|m| Self::fmt_dur(m.duration_ms)).unwrap_or_else(|| String::from("--:--"));
            draw_table_row(
                canvas,
                theme,
                Rect::new(list_card.x + 8, ry, list_card.w - 24, 28),
                &cols,
                &[&tr.name, fmt_s, st_s, &dur_s],
                i == self.selected,
                self.ui.is_hovered(ID_ROW_BASE + i as WidgetId),
                None,
            );
        }
        self.scroll
            .draw_scrollbar(canvas, theme, Rect::new(list_card.right() - 12, rows_y0, 8, rows_h));

        self.modal.draw(canvas, theme, &self.ui);
    }
}

fn main(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.media");
    let title = loc.tr("media.title", "Artan Media Player");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.media",
            title: &title,
            width: 720,
            height: 500,
            min_width: 560,
            min_height: 380,
        },
        MediaApp::new(args),
    )
}
