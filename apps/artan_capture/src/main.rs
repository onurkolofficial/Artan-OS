//! # Artan Capture — Floating Top Screen Capture, Video & Microphone Recorder Bar (`capture.artapp`)
//!
//! Frameless, always-on-top frosted-glass toolbar anchored at the top center of the
//! screen (triggered by `PrintScreen` / `PrtSc`, Start Menu, or `capture` CLI):
//! - Compact 3-segment mode pill (`[ Screenshot (PNG) | Screen Video (AVI) | Voice Mic (WAV) ]`)
//! - Area selector (`Full Screen` vs `Select Region` with live crosshair drag)
//! - Optional **Intel HDA Microphone** toggle during screen recording + dedicated Voice Recorder
//!   mode saving crisp 16 kHz mono `.wav` files into `~/Music/`
//! - Transforms cleanly into a live `REC MM:SS | Stop` pill while recording.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan::{
    audio_get_endpoints, audio_mic_save_wav, audio_mic_start, audio_mic_stop, capture_clear_region,
    capture_select_region, capture_start_recording, capture_status, capture_stop_recording,
    capture_take_screenshot, uptime_ms, win_flags, CaptureStatusDesc,
};
use libartan_ui::{
    draw_icon, AppHandler, ArtanApp, ArtanWindow, Canvas, Color, IconId, PointerEvent, Rect, Theme,
    UiState, WidgetId, WindowConfig,
};

libartan::entry_point!(run);

const BAR_W: i32 = 620;
const BAR_H: i32 = 54;

const ID_MODE_PHOTO: WidgetId = 1;
const ID_MODE_VIDEO: WidgetId = 2;
const ID_MODE_VOICE: WidgetId = 8;
const ID_AREA_FULL: WidgetId = 3;
const ID_AREA_REGION: WidgetId = 4;
const ID_BTN_MIC: WidgetId = 9;
const ID_BTN_FPS: WidgetId = 5;
const ID_BTN_ACTION: WidgetId = 6;
const ID_BTN_CLOSE: WidgetId = 7;

const FPS_CHOICES: [u32; 4] = [5, 8, 10, 12];

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureMode {
    Photo,
    Video,
    Voice,
}

struct CaptureBar {
    ui: UiState,
    loc: LocaleCatalog,
    settings: AppSettings,
    mode: CaptureMode,
    use_region: bool,
    mic_with_video: bool,
    voice_recording: bool,
    voice_start_ms: u64,
    mic_peak: u8,
    fps_idx: usize,
    status: CaptureStatusDesc,
    last_sig: (u32, u32, u32, u32, u32),
    close_after_save: bool,
    pulse_tick: u32,
}

impl CaptureBar {
    fn new(args: &str) -> Self {
        let settings = AppSettings::load("artan.capture");
        let loc = LocaleCatalog::for_current_app("artan.capture");
        let fps_saved = settings
            .get("fps_idx")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1)
            .min(FPS_CHOICES.len() - 1);
        let mic_saved = settings.get("mic_with_video") == Some("true");

        let arg = args.trim();
        let status = capture_status().unwrap_or_default();
        let mode = if arg == "--voice" || arg == "--mic" {
            CaptureMode::Voice
        } else if arg == "--video" || status.recording != 0 {
            CaptureMode::Video
        } else {
            CaptureMode::Photo
        };
        let use_region = arg == "--region";

        Self {
            ui: UiState::new(),
            loc,
            settings,
            mode,
            use_region,
            mic_with_video: mic_saved,
            voice_recording: false,
            voice_start_ms: 0,
            mic_peak: 0,
            fps_idx: fps_saved,
            status,
            last_sig: (0, 0, 0, 0, 0),
            close_after_save: false,
            pulse_tick: 0,
        }
    }

    fn sig(st: &CaptureStatusDesc) -> (u32, u32, u32, u32, u32) {
        (
            st.recording,
            st.selecting_region,
            st.frame_count,
            st.elapsed_ms / 250,
            st.last_path_len,
        )
    }

    fn rect_photo() -> Rect { Rect::new(13, 11, 36, 32) }
    fn rect_video() -> Rect { Rect::new(51, 11, 36, 32) }
    fn rect_voice() -> Rect { Rect::new(89, 11, 36, 32) }
    fn rect_full() -> Rect { Rect::new(143, 9, 104, 36) }
    fn rect_region() -> Rect { Rect::new(253, 9, 104, 36) }
    fn rect_mic() -> Rect { Rect::new(372, 9, 36, 36) }
    fn rect_fps() -> Rect { Rect::new(413, 9, 50, 36) }
    fn rect_action(&self) -> Rect {
        if self.status.recording != 0 || self.voice_recording || self.mode != CaptureMode::Photo {
            Rect::new(469, 9, 98, 36)
        } else {
            Rect::new(372, 9, 195, 36)
        }
    }
    fn rect_close() -> Rect { Rect::new(581, 12, 30, 30) }

    fn is_any_recording(&self) -> bool {
        self.status.recording != 0 || self.voice_recording
    }

    fn trigger_primary(&mut self, win: &mut ArtanWindow) {
        let fps = FPS_CHOICES[self.fps_idx];
        if self.voice_recording {
            self.voice_recording = false;
            let _ = audio_mic_stop();
            let _ = audio_mic_save_wav(None);
            win.requestClose();
            return;
        }
        if self.status.recording != 0 {
            let _ = capture_stop_recording();
            if self.mic_with_video {
                let _ = audio_mic_stop();
                let _ = audio_mic_save_wav(None);
            }
            self.close_after_save = true;
            return;
        }
        match self.mode {
            CaptureMode::Photo => {
                if self.use_region {
                    let _ = capture_clear_region();
                    let _ = capture_select_region(1, fps, true);
                    self.close_after_save = true;
                } else {
                    let _ = capture_take_screenshot(false, true);
                    win.requestClose();
                }
            }
            CaptureMode::Video => {
                if self.mic_with_video {
                    let _ = audio_mic_start();
                }
                if self.use_region {
                    let _ = capture_clear_region();
                    let _ = capture_select_region(2, fps, false);
                } else {
                    let _ = capture_start_recording(false, fps);
                }
            }
            CaptureMode::Voice => {
                if audio_mic_start() {
                    self.voice_recording = true;
                    self.voice_start_ms = uptime_ms();
                }
            }
        }
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut dirty = false;

        if self.is_any_recording() {
            if self.ui.interact(ID_BTN_ACTION, self.rect_action(), ev) {
                self.trigger_primary(win);
                dirty = true;
            }
            if self.ui.interact(ID_BTN_CLOSE, Self::rect_close(), ev) {
                if self.voice_recording {
                    self.voice_recording = false;
                    let _ = audio_mic_stop();
                }
                if self.status.recording != 0 {
                    let _ = capture_stop_recording();
                    if self.mic_with_video {
                        let _ = audio_mic_stop();
                    }
                }
                win.requestClose();
                dirty = true;
            }
            return self.ui.finish(ev) || dirty;
        }

        if self.ui.interact(ID_MODE_PHOTO, Self::rect_photo(), ev) {
            self.mode = CaptureMode::Photo;
            dirty = true;
        }
        if self.ui.interact(ID_MODE_VIDEO, Self::rect_video(), ev) {
            self.mode = CaptureMode::Video;
            dirty = true;
        }
        if self.ui.interact(ID_MODE_VOICE, Self::rect_voice(), ev) {
            self.mode = CaptureMode::Voice;
            dirty = true;
        }
        if self.mode != CaptureMode::Voice {
            if self.ui.interact(ID_AREA_FULL, Self::rect_full(), ev) {
                self.use_region = false;
                dirty = true;
            }
            if self.ui.interact(ID_AREA_REGION, Self::rect_region(), ev) {
                self.use_region = true;
                dirty = true;
            }
        }
        if self.mode == CaptureMode::Video {
            if self.ui.interact(ID_BTN_MIC, Self::rect_mic(), ev) {
                self.mic_with_video = !self.mic_with_video;
                dirty = true;
            }
            if self.ui.interact(ID_BTN_FPS, Self::rect_fps(), ev) {
                self.fps_idx = (self.fps_idx + 1) % FPS_CHOICES.len();
                dirty = true;
            }
        }
        if self.ui.interact(ID_BTN_ACTION, self.rect_action(), ev) {
            self.trigger_primary(win);
            dirty = true;
        }
        if self.ui.interact(ID_BTN_CLOSE, Self::rect_close(), ev) {
            win.requestClose();
            dirty = true;
        }

        self.ui.finish(ev) || dirty
    }

    fn draw_camera_glyph(canvas: &mut Canvas<'_>, r: Rect, col: Color) {
        let cx = r.x + r.w / 2;
        let cy = r.y + r.h / 2 - 1;
        canvas.fill_rounded_rect(Rect::new(cx - 4, cy - 8, 8, 3), 1, col);
        canvas.stroke_rounded_rect(Rect::new(cx - 9, cy - 5, 18, 12), 3, col);
        canvas.stroke_rounded_rect(Rect::new(cx - 3, cy - 2, 6, 6), 3, col);
    }

    fn draw_camcorder_glyph(canvas: &mut Canvas<'_>, r: Rect, col: Color) {
        let cx = r.x + r.w / 2 - 2;
        let cy = r.y + r.h / 2 - 1;
        canvas.stroke_rounded_rect(Rect::new(cx - 8, cy - 5, 13, 11), 3, col);
        canvas.fill_rect(Rect::new(cx + 6, cy - 2, 2, 5), col);
        canvas.fill_rect(Rect::new(cx + 8, cy - 4, 2, 9), col);
        canvas.fill_rounded_rect(Rect::new(cx - 4, cy - 2, 3, 3), 1, col);
    }

    fn draw_fullscreen_glyph(canvas: &mut Canvas<'_>, x: i32, y: i32, col: Color) {
        canvas.fill_rect(Rect::new(x, y, 5, 2), col);
        canvas.fill_rect(Rect::new(x, y, 2, 5), col);
        canvas.fill_rect(Rect::new(x + 11, y, 5, 2), col);
        canvas.fill_rect(Rect::new(x + 14, y, 2, 5), col);
        canvas.fill_rect(Rect::new(x, y + 12, 5, 2), col);
        canvas.fill_rect(Rect::new(x, y + 9, 2, 5), col);
        canvas.fill_rect(Rect::new(x + 11, y + 12, 5, 2), col);
        canvas.fill_rect(Rect::new(x + 14, y + 9, 2, 5), col);
    }

    fn draw_region_glyph(canvas: &mut Canvas<'_>, x: i32, y: i32, col: Color) {
        for dx in [0, 5, 10] {
            canvas.fill_rect(Rect::new(x + dx, y, 3, 2), col);
            canvas.fill_rect(Rect::new(x + dx, y + 12, 3, 2), col);
        }
        for dy in [3, 7] {
            canvas.fill_rect(Rect::new(x, y + dy, 2, 3), col);
            canvas.fill_rect(Rect::new(x + 13, y + dy, 2, 3), col);
        }
        canvas.fill_rect(Rect::new(x + 11, y + 10, 5, 1), col);
        canvas.fill_rect(Rect::new(x + 13, y + 8, 1, 5), col);
    }
}

impl AppHandler for CaptureBar {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        let title = self.loc.tr("capture.title", "Screen Capture");
        win.setTitle(&title);
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc = LocaleCatalog::for_current_app("artan.capture");
        let title = self.loc.tr("capture.title", "Screen Capture");
        win.setTitle(&title);
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left: bool) -> bool {
        self.handle_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        match ch {
            '\x1b' => {
                if self.voice_recording {
                    self.voice_recording = false;
                    let _ = audio_mic_stop();
                }
                if self.status.recording != 0 {
                    let _ = capture_stop_recording();
                }
                win.requestClose();
                true
            }
            '\n' => {
                self.trigger_primary(win);
                true
            }
            '1' if !self.is_any_recording() => {
                self.mode = CaptureMode::Photo;
                true
            }
            '2' if !self.is_any_recording() => {
                self.mode = CaptureMode::Video;
                true
            }
            '3' if !self.is_any_recording() => {
                self.mode = CaptureMode::Voice;
                true
            }
            _ => false,
        }
    }

    fn onTick(&mut self, win: &mut ArtanWindow, _now_ms: u64) -> bool {
        let mut dirty = false;
        if let Some(st) = capture_status() {
            let was_rec = self.status.recording != 0;
            let was_sel = self.status.selecting_region != 0;
            self.status = st;
            let sig = Self::sig(&st);
            if sig != self.last_sig {
                self.last_sig = sig;
                dirty = true;
            }
            if self.close_after_save
                && ((was_rec && st.recording == 0)
                    || (was_sel && st.selecting_region == 0 && st.recording == 0))
            {
                win.requestClose();
                return true;
            }
        }
        if self.is_any_recording() {
            if let Some(ep) = audio_get_endpoints() {
                if ep.mic_peak != self.mic_peak {
                    self.mic_peak = ep.mic_peak;
                    dirty = true;
                }
            }
            self.pulse_tick = self.pulse_tick.wrapping_add(1);
            if self.pulse_tick % 3 == 0 {
                dirty = true;
            }
        }
        dirty
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let vsep = |c: &mut Canvas<'_>, x: i32| {
            c.fill_rect(Rect::new(x, 14, 1, BAR_H - 28), theme.border.with_alpha(110));
        };

        if self.is_any_recording() {
            let secs = if self.voice_recording {
                (uptime_ms().saturating_sub(self.voice_start_ms) / 1000) as u32
            } else {
                self.status.elapsed_ms / 1000
            };
            let rec_pill = Rect::new(12, 10, 112, 34);
            canvas.fill_rounded_rect(rec_pill, 17, Color::rgb(196, 36, 52));
            let dot_a = if (self.pulse_tick & 2) == 0 { 255 } else { 115 };
            canvas.fill_rounded_rect(
                Rect::new(rec_pill.x + 12, rec_pill.y + 13, 8, 8),
                4,
                Color::rgba(255, 255, 255, dot_a),
            );
            let t_txt = format!("REC {:02}:{:02}", (secs / 60).min(99), secs % 60);
            canvas.draw_text(
                rec_pill.x + 26,
                rec_pill.y + 9,
                &t_txt,
                Color::rgb(255, 255, 255),
                82,
            );

            vsep(canvas, 134);

            if self.voice_recording {
                draw_icon(canvas, theme, IconId::Mic, 146, 18, 18, 255);
                let lbl = self.loc.tr("capture.voice.rec", "Recording microphone audio...");
                canvas.draw_text(170, 12, &lbl, theme.text_primary, 286);
                let meter_bg = Rect::new(170, 34, 280, 6);
                canvas.fill_rounded_rect(meter_bg, 3, Color::rgba(255, 255, 255, 36));
                let mw = ((meter_bg.w * self.mic_peak.max(8) as i32) / 100).clamp(6, meter_bg.w);
                canvas.fill_rounded_rect(Rect::new(meter_bg.x, meter_bg.y, mw, 6), 3, theme.ok_green);
            } else {
                let fs = format!("{}", self.status.frame_count);
                let kbs = format!("{}", (self.status.est_bytes + 512) / 1024);
                let meta = self.loc.tr_fmt(
                    "capture.rec.meta",
                    "{frames}f  |  {kb} KB  (AVI)",
                    &[("frames", &fs), ("kb", &kbs)],
                );
                canvas.draw_text(146, 19, &meta, theme.text_primary, 260);
                if self.mic_with_video {
                    draw_icon(canvas, theme, IconId::Mic, 418, 18, 18, 255);
                    canvas.fill_circle(442, 27, 4, theme.ok_green);
                }
            }

            let act_r = self.rect_action();
            let hov_s = self.ui.is_hovered(ID_BTN_ACTION);
            let stop_bg = if hov_s {
                Color::rgb(228, 56, 72)
            } else {
                Color::rgb(196, 38, 54)
            };
            canvas.fill_rounded_rect(act_r, 10, stop_bg);
            canvas.fill_rounded_rect(
                Rect::new(act_r.x + 12, act_r.y + 13, 10, 10),
                2,
                Color::rgb(255, 255, 255),
            );
            let stop_lbl = self.loc.tr("capture.btn.stop", "Stop");
            canvas.draw_text(
                act_r.x + 28,
                act_r.y + 10,
                &stop_lbl,
                Color::rgb(255, 255, 255),
                act_r.w - 34,
            );

            vsep(canvas, 574);
            self.draw_close_button(canvas, theme);
            return;
        }

        // 1. 3-Segment Mode Pill: [ Photo | Video | Voice Mic ]
        let track = Rect::new(10, 8, 118, 38);
        canvas.fill_rounded_rect(
            track,
            11,
            theme.bg.with_alpha(if theme.is_light { 118 } else { 155 }),
        );

        let segs = [
            (Self::rect_photo(), ID_MODE_PHOTO, CaptureMode::Photo, theme.accent),
            (Self::rect_video(), ID_MODE_VIDEO, CaptureMode::Video, Color::rgb(239, 68, 84)),
            (Self::rect_voice(), ID_MODE_VOICE, CaptureMode::Voice, theme.ok_green),
        ];
        for (sr, id, m, bar_col) in segs {
            let act = self.mode == m;
            let hov = self.ui.is_hovered(id);
            if act {
                canvas.fill_rounded_rect(
                    sr,
                    8,
                    theme.surface_alt.with_alpha(if theme.is_light { 246 } else { 236 }),
                );
                canvas.fill_rounded_rect(
                    Rect::new(sr.x + 9, sr.bottom() - 3, 18, 3),
                    2,
                    bar_col,
                );
            } else if hov {
                canvas.fill_rounded_rect(sr, 8, theme.surface_alt.with_alpha(120));
            }
            let fg = if act || hov { theme.text_primary } else { theme.text_muted };
            match m {
                CaptureMode::Photo => Self::draw_camera_glyph(canvas, sr, fg),
                CaptureMode::Video => Self::draw_camcorder_glyph(canvas, sr, fg),
                CaptureMode::Voice => {
                    draw_icon(canvas, theme, IconId::Mic, sr.x + 9, sr.y + 7, 18, if act || hov { 255 } else { 170 });
                }
            }
        }

        vsep(canvas, 135);

        if self.mode == CaptureMode::Voice {
            draw_icon(canvas, theme, IconId::Mic, 148, 18, 18, 255);
            let lbl = self.loc.tr("capture.voice.ready", "Intel HDA Microphone (16 kHz WAV)");
            canvas.draw_text(174, 19, &lbl, theme.text_primary, 286);

            let act_r = self.rect_action();
            let act_hov = self.ui.is_hovered(ID_BTN_ACTION);
            let rec_bg = if act_hov {
                Color::rgb(232, 58, 74)
            } else {
                Color::rgb(206, 40, 56)
            };
            canvas.fill_rounded_rect(act_r, 10, rec_bg);
            canvas.fill_rounded_rect(
                Rect::new(act_r.x + 11, act_r.y + 14, 8, 8),
                4,
                Color::rgb(255, 255, 255),
            );
            let rec_lbl = self.loc.tr("capture.btn.record", "Record");
            canvas.draw_text(act_r.x + 25, act_r.y + 10, &rec_lbl, Color::rgb(255, 255, 255), act_r.w - 30);

            vsep(canvas, 574);
            self.draw_close_button(canvas, theme);
            return;
        }

        // 2. Area Selector Pills
        let r_full = Self::rect_full();
        let full_sel = !self.use_region;
        let full_hov = self.ui.is_hovered(ID_AREA_FULL);
        if full_sel {
            canvas.fill_rounded_rect(r_full, 10, theme.accent.with_alpha(if theme.is_light { 42 } else { 52 }));
            canvas.stroke_rounded_rect(r_full, 10, theme.accent.with_alpha(175));
        } else if full_hov {
            canvas.fill_rounded_rect(r_full, 10, theme.surface_alt.with_alpha(155));
        }
        let full_fg = if full_sel { theme.accent } else if full_hov { theme.text_primary } else { theme.text_muted };
        Self::draw_fullscreen_glyph(canvas, r_full.x + 8, r_full.y + 11, full_fg);
        let full_lbl = self.loc.tr("capture.area.fullscreen", "Full Screen");
        canvas.draw_text(r_full.x + 28, r_full.y + 10, &full_lbl, full_fg, r_full.w - 32);

        let r_reg = Self::rect_region();
        let reg_sel = self.use_region;
        let reg_hov = self.ui.is_hovered(ID_AREA_REGION);
        if reg_sel {
            canvas.fill_rounded_rect(r_reg, 10, theme.accent.with_alpha(if theme.is_light { 42 } else { 52 }));
            canvas.stroke_rounded_rect(r_reg, 10, theme.accent.with_alpha(175));
        } else if reg_hov {
            canvas.fill_rounded_rect(r_reg, 10, theme.surface_alt.with_alpha(155));
        }
        let reg_fg = if reg_sel { theme.accent } else if reg_hov { theme.text_primary } else { theme.text_muted };
        Self::draw_region_glyph(canvas, r_reg.x + 10, r_reg.y + 11, reg_fg);
        let reg_lbl = self.loc.tr("capture.area.region", "Region");
        canvas.draw_text(r_reg.x + 30, r_reg.y + 10, &reg_lbl, reg_fg, r_reg.w - 34);

        vsep(canvas, 364);

        // 3. Primary Capture / Record Action Pill (+ Mic Toggle & FPS chip in Video mode)
        if self.mode == CaptureMode::Video {
            let r_mic = Self::rect_mic();
            let mic_hov = self.ui.is_hovered(ID_BTN_MIC);
            let mic_bg = if self.mic_with_video {
                theme.ok_green.with_alpha(if mic_hov { 86 } else { 64 })
            } else {
                theme.surface_alt.with_alpha(if mic_hov { 220 } else { 170 })
            };
            canvas.fill_rounded_rect(r_mic, 10, mic_bg);
            draw_icon(
                canvas,
                theme,
                if self.mic_with_video { IconId::Mic } else { IconId::MicOff },
                r_mic.x + 9,
                r_mic.y + 9,
                18,
                255,
            );

            let r_fps = Self::rect_fps();
            let fps_hov = self.ui.is_hovered(ID_BTN_FPS);
            canvas.fill_rounded_rect(
                r_fps,
                10,
                theme.surface_alt.with_alpha(if fps_hov { 235 } else { 185 }),
            );
            let fps_lbl = format!("{}fps", FPS_CHOICES[self.fps_idx]);
            canvas.draw_text_centered(r_fps, &fps_lbl, theme.text_primary, 1);

            let act_r = self.rect_action();
            let act_hov = self.ui.is_hovered(ID_BTN_ACTION);
            let rec_bg = if act_hov {
                Color::rgb(232, 58, 74)
            } else {
                Color::rgb(206, 40, 56)
            };
            canvas.fill_rounded_rect(act_r, 10, rec_bg);
            canvas.fill_rounded_rect(
                Rect::new(act_r.x + 11, act_r.y + 14, 8, 8),
                4,
                Color::rgb(255, 255, 255),
            );
            let rec_lbl = self.loc.tr("capture.btn.record", "Record");
            canvas.draw_text(act_r.x + 25, act_r.y + 10, &rec_lbl, Color::rgb(255, 255, 255), act_r.w - 30);
        } else {
            let act_r = self.rect_action();
            let act_hov = self.ui.is_hovered(ID_BTN_ACTION);
            let bg = if act_hov { theme.accent.lighten(20) } else { theme.accent };
            let fg = if theme.is_light { Color::rgb(255, 255, 255) } else { Color::rgb(8, 16, 28) };
            canvas.fill_rounded_rect(act_r, 10, bg);
            let cap_lbl = self.loc.tr("capture.btn.capture", "Capture PNG");
            canvas.draw_text_centered(act_r, &cap_lbl, fg, 1);
        }

        vsep(canvas, 574);
        self.draw_close_button(canvas, theme);
    }

    fn onSaveState(&mut self) {
        self.settings.set("fps_idx", format!("{}", self.fps_idx));
        self.settings.set("mic_with_video", if self.mic_with_video { "true" } else { "false" });
        let _ = self.settings.save();
    }
}

impl CaptureBar {
    fn draw_close_button(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let cr = Self::rect_close();
        let hov = self.ui.is_hovered(ID_BTN_CLOSE);
        if hov {
            canvas.fill_rounded_rect(cr, 9, Color::rgb(220, 52, 68));
        }
        let fg = if hov { Color::rgb(255, 255, 255) } else { theme.text_muted };
        let ox = cr.x + 10;
        let oy = cr.y + 10;
        for i in 0..10 {
            canvas.fill_rect(Rect::new(ox + i, oy + i, 2, 2), fg);
            canvas.fill_rect(Rect::new(ox + 9 - i, oy + i, 2, 2), fg);
        }
    }
}

fn run(args: &str) -> i32 {
    let flags = win_flags::BORDERLESS
        | win_flags::ALWAYS_ON_TOP
        | win_flags::TOP_CENTER
        | win_flags::NO_RESIZE
        | win_flags::SKIP_TASKBAR;
    ArtanApp::run_with_flags(
        WindowConfig {
            app_id: "artan.capture",
            title: "Screen Capture",
            width: BAR_W as u32,
            height: BAR_H as u32,
            min_width: BAR_W as u32,
            min_height: BAR_H as u32,
        },
        flags,
        CaptureBar::new(args),
    )
}
