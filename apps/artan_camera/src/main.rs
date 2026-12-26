//! # Artan Camera (`camera.artapp`)
//!
//! Modern Ring 3 CSD Camera studio application powered by `/System/Drivers/camera_uvc.artdrv`
//! and `SYS_CAMERA_OP (56)`:
//! - Live aspect-fit viewfinder preview (`320×240` / `480×360` / `640×480`),
//! - Photo (`.png` -> `~/Pictures/`) & Video (`.avi` MJPEG -> `~/Videos/`) modes,
//! - Countdown timer (`Off / 3s / 5s`), 3×3 composition grid, mirror toggle,
//! - 5 live integer color filters (`Normal`, `Grayscale`, `Warm`, `Cool`, `Sepia`),
//! - Quick-open last saved capture in Artan Photos or Artan Video Player.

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
    camera_capture_photo, camera_close, camera_grab_frame, camera_open, camera_set_config,
    camera_start_video, camera_status, camera_stop_video, spawn_app, uptime_ms, CameraStatus,
};
use libartan_ui::{
    draw_button, draw_image_view, draw_segmented_control, AppHandler, ArtanApp, ArtanWindow,
    ButtonVariant, Canvas, Color, CsdState, PointerEvent, Rect, SegmentedControl, Theme, UiState,
    WidgetId, WindowConfig, CSD_HEADER_H,
};

libartan::entry_point!(run);

const ID_BTN_RES: WidgetId = 10;
const ID_BTN_TIMER: WidgetId = 11;
const ID_BTN_GRID: WidgetId = 12;
const ID_BTN_MIRROR: WidgetId = 13;
const ID_BTN_FILTER: WidgetId = 14;
const ID_SEG_MODE: WidgetId = 20;
const ID_BTN_SHUTTER: WidgetId = 30;
const ID_BTN_GALLERY: WidgetId = 31;

const RES_LABELS: [&str; 3] = ["320x240", "480x360", "640x480"];

struct CameraApp {
    ui: UiState,
    csd: CsdState,
    loc: LocaleCatalog,
    width: i32,
    height: i32,
    video_mode: bool,
    res_mode: u32,
    timer_mode: u8, // 0=Off, 1=3s, 2=5s
    show_grid: bool,
    mirror_x: bool,
    filter_id: u32,
    frame_w: u32,
    frame_h: u32,
    frame_seq: u32,
    pixels: Vec<u32>,
    status: Option<CameraStatus>,
    last_saved: String,
    status_msg: String,
    flash_alpha: u8,
    countdown_end_ms: u64,
    last_poll_ms: u64,
}

impl CameraApp {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.camera");
        let ready = loc.tr("camera.ready", "Camera ready");
        Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            loc,
            width: 840,
            height: 560,
            video_mode: false,
            res_mode: 0,
            timer_mode: 0,
            show_grid: false,
            mirror_x: false,
            filter_id: 0,
            frame_w: 320,
            frame_h: 240,
            frame_seq: 0,
            pixels: vec![0xFF10_1828; 640 * 480],
            status: None,
            last_saved: String::new(),
            status_msg: ready,
            flash_alpha: 0,
            countdown_end_ms: 0,
            last_poll_ms: 0,
        }
    }

    fn filter_name(&self) -> String {
        match self.filter_id {
            1 => self.loc.tr("camera.filter_gray", "Grayscale"),
            2 => self.loc.tr("camera.filter_warm", "Warm"),
            3 => self.loc.tr("camera.filter_cool", "Cool"),
            4 => self.loc.tr("camera.filter_sepia", "Sepia"),
            _ => self.loc.tr("camera.filter_normal", "Normal"),
        }
    }

    fn timer_label(&self) -> String {
        match self.timer_mode {
            1 => self.loc.tr("camera.timer_3s", "3s"),
            2 => self.loc.tr("camera.timer_5s", "5s"),
            _ => self.loc.tr("camera.timer_off", "Timer: Off"),
        }
    }

    fn is_recording(&self) -> bool {
        self.status.as_ref().map(|s| s.recording).unwrap_or(false)
    }

    fn top_toolbar_rects(&self) -> [Rect; 5] {
        let y = CSD_HEADER_H + 10;
        let mut x = 18;
        let ws = [86, 126, 86, 86, 114];
        let mut out = [Rect::default(); 5];
        for i in 0..5 {
            out[i] = Rect::new(x, y, ws[i], 34);
            x += ws[i] + 8;
        }
        out
    }

    fn viewfinder_rect(&self) -> Rect {
        let top = CSD_HEADER_H + 54;
        let bot = self.height - 96;
        Rect::new(18, top, (self.width - 36).max(160), (bot - top).max(140))
    }

    fn bottom_bar_rect(&self) -> Rect {
        Rect::new(18, self.height - 84, (self.width - 36).max(200), 70)
    }

    fn shutter_rect(&self) -> Rect {
        let b = self.bottom_bar_rect();
        Rect::new(b.x + b.w / 2 - 28, b.y + (b.h - 56) / 2, 56, 56)
    }

    fn mode_seg_rect(&self) -> Rect {
        let sh = self.shutter_rect();
        Rect::new(sh.x - 196, sh.y + 10, 180, 36)
    }

    fn gallery_rect(&self) -> Rect {
        let b = self.bottom_bar_rect();
        Rect::new(b.x + 12, b.y + (b.h - 38) / 2, 136, 38)
    }

    fn sync_config(&self) {
        let _ = camera_set_config(self.res_mode, self.mirror_x, self.filter_id);
    }

    fn execute_capture_now(&mut self) {
        if self.video_mode {
            if self.is_recording() {
                if let Some(path) = camera_stop_video() {
                    self.last_saved = path.clone();
                    self.status_msg = format!("{}: {}", self.loc.tr("camera.saved", "Saved"), path);
                }
            } else if camera_start_video() {
                self.status_msg = self.loc.tr("camera.rec_started", "Video recording started");
            }
        } else if let Some(path) = camera_capture_photo() {
            self.last_saved = path.clone();
            self.status_msg = format!("{}: {}", self.loc.tr("camera.saved", "Saved"), path);
            self.flash_alpha = 210;
        }
        self.status = camera_status();
    }

    fn trigger_shutter(&mut self) {
        if self.is_recording() {
            self.execute_capture_now();
            return;
        }
        if self.countdown_end_ms > 0 {
            self.countdown_end_ms = 0;
            return;
        }
        let delay_ms = match self.timer_mode {
            1 => 3000,
            2 => 5000,
            _ => 0,
        };
        if delay_ms > 0 {
            self.countdown_end_ms = uptime_ms() + delay_ms;
        } else {
            self.execute_capture_now();
        }
    }

    fn open_last_capture(&self) {
        if self.last_saved.is_empty() {
            return;
        }
        if self.last_saved.ends_with(".avi") {
            let _ = spawn_app("/System/Apps/video.artapp", &self.last_saved);
        } else {
            let _ = spawn_app("/System/Apps/photos.artapp", &self.last_saved);
        }
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let mut dirty = false;
        let btns = self.top_toolbar_rects();
        if self.ui.interact(ID_BTN_RES, btns[0], ev) {
            self.res_mode = (self.res_mode + 1) % 3;
            self.sync_config();
            dirty = true;
        }
        if self.ui.interact(ID_BTN_TIMER, btns[1], ev) {
            self.timer_mode = (self.timer_mode + 1) % 3;
            dirty = true;
        }
        if self.ui.interact(ID_BTN_GRID, btns[2], ev) {
            self.show_grid = !self.show_grid;
            dirty = true;
        }
        if self.ui.interact(ID_BTN_MIRROR, btns[3], ev) {
            self.mirror_x = !self.mirror_x;
            self.sync_config();
            dirty = true;
        }
        if self.ui.interact(ID_BTN_FILTER, btns[4], ev) {
            self.filter_id = (self.filter_id + 1) % 5;
            self.sync_config();
            dirty = true;
        }

        let seg_r = self.mode_seg_rect();
        let sh_r = self.shutter_rect();
        let gal_r = self.gallery_rect();

        let seg = SegmentedControl::new(ID_SEG_MODE, 2);
        if let Some(idx) = seg.interact(&mut self.ui, seg_r, ev) {
            if !self.is_recording() {
                self.video_mode = idx == 1;
                dirty = true;
            }
        }

        if self.ui.interact(ID_BTN_SHUTTER, sh_r, ev) {
            self.trigger_shutter();
            dirty = true;
        }

        if !self.last_saved.is_empty() && self.ui.interact(ID_BTN_GALLERY, gal_r, ev)
        {
            self.open_last_capture();
            dirty = true;
        }

        self.ui.finish(ev) || dirty
    }

    fn draw_viewfinder(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let vf = self.viewfinder_rect();
        draw_image_view(
            canvas,
            theme,
            vf,
            self.frame_w,
            self.frame_h,
            &self.pixels,
            false,
            100,
            0,
            0,
        );

        // Optional 3x3 Rule-of-Thirds composition grid
        if self.show_grid {
            let gc = Color::rgba(255, 255, 255, 92);
            for k in 1..3 {
                let gx = vf.x + (vf.w * k) / 3;
                let gy = vf.y + (vf.h * k) / 3;
                canvas.fill_rect(Rect::new(gx, vf.y + 4, 1, vf.h - 8), gc);
                canvas.fill_rect(Rect::new(vf.x + 4, gy, vf.w - 8, 1), gc);
            }
        }

        // Live REC badge overlay
        if let Some(st) = &self.status {
            if st.recording {
                let secs = st.rec_elapsed_ms / 1000;
                let badge = Rect::new(vf.x + 14, vf.y + 14, 108, 28);
                canvas.fill_rounded_rect(badge, 14, theme.danger_red.with_alpha(220));
                canvas.fill_circle(badge.x + 14, badge.y + 14, 5, Color::rgb(255, 255, 255));
                let txt = format!("REC {:02}:{:02}", secs / 60, secs % 60);
                canvas.draw_text(badge.x + 26, badge.y + 6, &txt, Color::rgb(255, 255, 255), 76);
            }
        }

        // Countdown overlay
        if self.countdown_end_ms > 0 {
            let rem_ms = self.countdown_end_ms.saturating_sub(uptime_ms());
            let sec = (rem_ms / 1000) + 1;
            let pill = Rect::new(vf.x + vf.w / 2 - 42, vf.y + vf.h / 2 - 42, 84, 84);
            canvas.fill_rounded_rect(pill, 42, Color::rgba(10, 14, 24, 195));
            canvas.stroke_rounded_rect(pill, 42, theme.accent);
            canvas.draw_text_centered(pill, &format!("{}", sec), Color::rgb(255, 255, 255), 2);
        }

        // White shutter flash pulse
        if self.flash_alpha > 0 {
            canvas.fill_rounded_rect(vf, 12, Color::rgba(255, 255, 255, self.flash_alpha));
        }
    }
}

impl AppHandler for CameraApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        let title = self.loc.tr("camera.title", "Camera");
        win.setTitle(&title);
        let _ = camera_open();
        self.sync_config();
        self.status = camera_status();
    }

    fn onClose(&mut self) {
        if self.is_recording() {
            let _ = camera_stop_video();
        }
        let _ = camera_close();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc = LocaleCatalog::for_current_app("artan.camera");
        let title = self.loc.tr("camera.title", "Camera");
        win.setTitle(&title);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, w: i32, h: i32) {
        self.width = w.max(480);
        self.height = h.max(360);
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        let mut dirty = false;
        if self.flash_alpha > 0 {
            self.flash_alpha = self.flash_alpha.saturating_sub(28);
            dirty = true;
        }
        if self.countdown_end_ms > 0 {
            if now_ms >= self.countdown_end_ms {
                self.countdown_end_ms = 0;
                self.execute_capture_now();
            }
            dirty = true;
        }
        if now_ms.saturating_sub(self.last_poll_ms) >= 65 {
            self.last_poll_ms = now_ms;
            if let Some((w, h, seq)) = camera_grab_frame(&mut self.pixels) {
                self.frame_w = w;
                self.frame_h = h;
                if seq != self.frame_seq || self.frame_seq == 0 {
                    self.frame_seq = seq;
                    dirty = true;
                }
            }
            self.status = camera_status();
            if self.is_recording() {
                dirty = true;
            }
        }
        dirty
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

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if ch == ' ' || ch == '\r' || ch == '\n' {
            self.trigger_shutter();
            return true;
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("camera.title", "Camera");
        let badge = RES_LABELS[(self.res_mode as usize).min(2)];
        CsdState::draw_header(canvas, theme, &self.ui, &title, badge);

        // Top toolbar pills
        let btns = self.top_toolbar_rects();
        let timer_lbl = self.timer_label();
        let grid_lbl = self.loc.tr("camera.grid", "Grid");
        let mirror_lbl = self.loc.tr("camera.mirror", "Mirror");
        let filter_lbl = self.filter_name();

        draw_button(canvas, theme, &self.ui, ID_BTN_RES, btns[0], badge, ButtonVariant::Standard, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_BTN_TIMER,
            btns[1],
            &timer_lbl,
            if self.timer_mode > 0 { ButtonVariant::Primary } else { ButtonVariant::Standard },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_BTN_GRID,
            btns[2],
            &grid_lbl,
            if self.show_grid { ButtonVariant::Primary } else { ButtonVariant::Standard },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_BTN_MIRROR,
            btns[3],
            &mirror_lbl,
            if self.mirror_x { ButtonVariant::Primary } else { ButtonVariant::Standard },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_BTN_FILTER,
            btns[4],
            &filter_lbl,
            if self.filter_id > 0 { ButtonVariant::Primary } else { ButtonVariant::Standard },
            1,
        );

        // Live Viewfinder
        self.draw_viewfinder(canvas, theme);

        // Bottom Studio Control Dock
        let dock = self.bottom_bar_rect();
        canvas.fill_rounded_rect(dock, 14, theme.surface.with_alpha(220));
        canvas.stroke_rounded_rect(dock, 14, theme.border.with_alpha(95));

        // Left: Open Last Capture
        if !self.last_saved.is_empty() {
            let gl = self.loc.tr("camera.gallery", "Open Last");
            draw_button(canvas, theme, &self.ui, ID_BTN_GALLERY, self.gallery_rect(), &gl, ButtonVariant::Standard, 1);
        } else {
            canvas.draw_text_px(
                dock.x + 16,
                dock.y + (dock.h - 14) / 2,
                &self.status_msg,
                theme.text_muted,
                13,
                190,
            );
        }

        // Mode Segmented Control (Photo | Video)
        let photo_lbl = self.loc.tr("camera.photo", "Photo");
        let video_lbl = self.loc.tr("camera.video", "Video");
        let labels = [photo_lbl.as_str(), video_lbl.as_str()];
        draw_segmented_control(
            canvas,
            theme,
            &self.ui,
            ID_SEG_MODE,
            self.mode_seg_rect(),
            &labels,
            Some(if self.video_mode { 1 } else { 0 }),
        );

        // Center Circular Shutter / Record Button
        let sh = self.shutter_rect();
        let cx = sh.x + sh.w / 2;
        let cy = sh.y + sh.h / 2;
        let hovered = self.ui.is_hovered(ID_BTN_SHUTTER);
        canvas.stroke_rounded_rect(sh, 28, if hovered { theme.accent } else { theme.text_primary });
        if self.video_mode {
            if self.is_recording() {
                canvas.fill_rounded_rect(Rect::new(cx - 11, cy - 11, 22, 22), 5, theme.danger_red);
            } else {
                canvas.fill_circle(cx, cy, 20, theme.danger_red);
            }
        } else {
            canvas.fill_circle(cx, cy, 21, if hovered { theme.accent } else { Color::rgb(245, 248, 255) });
        }

        // Right: Live Camera Hardware Status
        let dev_txt = match &self.status {
            Some(s) if s.driver_ready => format!("{} ({} FPS)", s.device_name, s.fps),
            _ => self.loc.tr("camera.no_driver", "Awaiting camera driver"),
        };
        let rx = sh.right() + 20;
        let rw = (dock.right() - rx - 14).max(80);
        canvas.draw_text_px(rx, dock.y + 18, &dev_txt, theme.text_primary, 13, rw);
        canvas.draw_text_px(rx, dock.y + 38, &self.status_msg, theme.text_muted, 12, rw);
    }
}

fn run(_args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.camera");
    let title = loc.tr("camera.title", "Camera");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.camera",
            title: &title,
            width: 840,
            height: 560,
            min_width: 680,
            min_height: 480,
        },
        CameraApp::new(),
    )
}
