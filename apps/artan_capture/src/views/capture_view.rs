use alloc::format;

use libartan::uptime_ms;
use libartan_ui::{draw_icon, draw_outline_icon, Canvas, Color, IconId, Rect, Theme};

use crate::app::CaptureBar;
use crate::id;
use crate::models::capture_model::*;

impl CaptureBar {
    pub(crate) fn draw_camera_glyph(canvas: &mut Canvas<'_>, r: Rect, col: Color) {
        let cx = r.x + r.w / 2;
        let cy = r.y + r.h / 2 - 1;
        canvas.fill_rounded_rect(Rect::new(cx - 4, cy - 8, 8, 3), 1, col);
        canvas.stroke_rounded_rect(Rect::new(cx - 9, cy - 5, 18, 12), 3, col);
        canvas.stroke_rounded_rect(Rect::new(cx - 3, cy - 2, 6, 6), 3, col);
    }

    pub(crate) fn draw_camcorder_glyph(canvas: &mut Canvas<'_>, r: Rect, col: Color) {
        let cx = r.x + r.w / 2 - 2;
        let cy = r.y + r.h / 2 - 1;
        canvas.stroke_rounded_rect(Rect::new(cx - 8, cy - 5, 13, 11), 3, col);
        canvas.fill_rect(Rect::new(cx + 6, cy - 2, 2, 5), col);
        canvas.fill_rect(Rect::new(cx + 8, cy - 4, 2, 9), col);
        canvas.fill_rounded_rect(Rect::new(cx - 4, cy - 2, 3, 3), 1, col);
    }

    pub(crate) fn draw_fullscreen_glyph(canvas: &mut Canvas<'_>, x: i32, y: i32, col: Color) {
        canvas.fill_rect(Rect::new(x, y, 5, 2), col);
        canvas.fill_rect(Rect::new(x, y, 2, 5), col);
        canvas.fill_rect(Rect::new(x + 11, y, 5, 2), col);
        canvas.fill_rect(Rect::new(x + 14, y, 2, 5), col);
        canvas.fill_rect(Rect::new(x, y + 12, 5, 2), col);
        canvas.fill_rect(Rect::new(x, y + 9, 2, 5), col);
        canvas.fill_rect(Rect::new(x + 11, y + 12, 5, 2), col);
        canvas.fill_rect(Rect::new(x + 14, y + 9, 2, 5), col);
    }

    pub(crate) fn draw_region_glyph(canvas: &mut Canvas<'_>, x: i32, y: i32, col: Color) {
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

    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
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
                let vfmt = self.prefs.video_ext_upper();
                let meta = self.loc.tr_fmt(
                    "capture.rec.meta_fmt",
                    "{frames}f  |  {kb} KB  ({fmt})",
                    &[("frames", &fs), ("kb", &kbs), ("fmt", vfmt)],
                );
                canvas.draw_text(146, 19, &meta, theme.text_primary, 260);
                if self.prefs.mic_with_video {
                    draw_icon(canvas, theme, IconId::Mic, 418, 18, 18, 255);
                    canvas.fill_circle(442, 27, 4, theme.ok_green);
                }
            }

            let act_r = self.rect_action();
            let hov_s = self.ui.is_hovered(id::BTN_ACTION);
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
            self.draw_settings_button(canvas, theme, true);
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
            (Self::rect_photo(), id::MODE_PHOTO, CaptureMode::Photo, theme.accent),
            (
                Self::rect_video(),
                id::MODE_VIDEO,
                CaptureMode::Video,
                Color::rgb(239, 68, 84),
            ),
            (Self::rect_voice(), id::MODE_VOICE, CaptureMode::Voice, theme.ok_green),
        ];
        for (sr, wid, m, bar_col) in segs {
            let act = self.mode == m;
            let hov = self.ui.is_hovered(wid);
            if act {
                canvas.fill_rounded_rect(
                    sr,
                    8,
                    theme.surface_alt.with_alpha(if theme.is_light { 246 } else { 236 }),
                );
                canvas.fill_rounded_rect(Rect::new(sr.x + 9, sr.bottom() - 3, 18, 3), 2, bar_col);
            } else if hov {
                canvas.fill_rounded_rect(sr, 8, theme.surface_alt.with_alpha(120));
            }
            let fg = if act || hov {
                theme.text_primary
            } else {
                theme.text_muted
            };
            match m {
                CaptureMode::Photo => Self::draw_camera_glyph(canvas, sr, fg),
                CaptureMode::Video => Self::draw_camcorder_glyph(canvas, sr, fg),
                CaptureMode::Voice => {
                    draw_icon(
                        canvas,
                        theme,
                        IconId::Mic,
                        sr.x + 9,
                        sr.y + 7,
                        18,
                        if act || hov { 255 } else { 170 },
                    );
                }
            }
        }

        vsep(canvas, 135);

        if self.mode == CaptureMode::Voice {
            draw_icon(canvas, theme, IconId::Mic, 148, 18, 18, 255);
            let lbl = self.loc.tr("capture.voice.ready", "Intel HDA Microphone (16 kHz WAV)");
            canvas.draw_text(174, 19, &lbl, theme.text_primary, 286);

            let act_r = self.rect_action();
            let act_hov = self.ui.is_hovered(id::BTN_ACTION);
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
            canvas.draw_text(
                act_r.x + 25,
                act_r.y + 10,
                &rec_lbl,
                Color::rgb(255, 255, 255),
                act_r.w - 30,
            );

            vsep(canvas, 574);
            self.draw_settings_button(canvas, theme, false);
            self.draw_close_button(canvas, theme);
            return;
        }

        // 2. Area Selector Pills
        let r_full = Self::rect_full();
        let full_sel = !self.use_region;
        let full_hov = self.ui.is_hovered(id::AREA_FULL);
        if full_sel {
            canvas.fill_rounded_rect(
                r_full,
                10,
                theme.accent.with_alpha(if theme.is_light { 42 } else { 52 }),
            );
            canvas.stroke_rounded_rect(r_full, 10, theme.accent.with_alpha(175));
        } else if full_hov {
            canvas.fill_rounded_rect(r_full, 10, theme.surface_alt.with_alpha(155));
        }
        let full_fg = if full_sel {
            theme.accent
        } else if full_hov {
            theme.text_primary
        } else {
            theme.text_muted
        };
        Self::draw_fullscreen_glyph(canvas, r_full.x + 8, r_full.y + 11, full_fg);
        let full_lbl = self.loc.tr("capture.area.fullscreen", "Full Screen");
        canvas.draw_text(r_full.x + 28, r_full.y + 10, &full_lbl, full_fg, r_full.w - 32);

        let r_reg = Self::rect_region();
        let reg_sel = self.use_region;
        let reg_hov = self.ui.is_hovered(id::AREA_REGION);
        if reg_sel {
            canvas.fill_rounded_rect(
                r_reg,
                10,
                theme.accent.with_alpha(if theme.is_light { 42 } else { 52 }),
            );
            canvas.stroke_rounded_rect(r_reg, 10, theme.accent.with_alpha(175));
        } else if reg_hov {
            canvas.fill_rounded_rect(r_reg, 10, theme.surface_alt.with_alpha(155));
        }
        let reg_fg = if reg_sel {
            theme.accent
        } else if reg_hov {
            theme.text_primary
        } else {
            theme.text_muted
        };
        Self::draw_region_glyph(canvas, r_reg.x + 10, r_reg.y + 11, reg_fg);
        let reg_lbl = self.loc.tr("capture.area.region", "Region");
        canvas.draw_text(r_reg.x + 30, r_reg.y + 10, &reg_lbl, reg_fg, r_reg.w - 34);

        vsep(canvas, 364);

        // 3. Primary Capture / Record Action Pill (+ Mic Toggle & FPS chip in Video mode)
        if self.mode == CaptureMode::Video {
            let r_mic = Self::rect_mic();
            let mic_hov = self.ui.is_hovered(id::BTN_MIC);
            let mic_bg = if self.prefs.mic_with_video {
                theme.ok_green.with_alpha(if mic_hov { 86 } else { 64 })
            } else {
                theme.surface_alt.with_alpha(if mic_hov { 220 } else { 170 })
            };
            canvas.fill_rounded_rect(r_mic, 10, mic_bg);
            draw_icon(
                canvas,
                theme,
                if self.prefs.mic_with_video {
                    IconId::Mic
                } else {
                    IconId::MicOff
                },
                r_mic.x + 9,
                r_mic.y + 9,
                18,
                255,
            );

            let r_fps = Self::rect_fps();
            let fps_hov = self.ui.is_hovered(id::BTN_FPS);
            canvas.fill_rounded_rect(
                r_fps,
                10,
                theme.surface_alt.with_alpha(if fps_hov { 235 } else { 185 }),
            );
            let fps_lbl = format!("{}fps", FPS_CHOICES[self.prefs.fps_idx]);
            canvas.draw_text_centered(r_fps, &fps_lbl, theme.text_primary, 1);

            let act_r = self.rect_action();
            let act_hov = self.ui.is_hovered(id::BTN_ACTION);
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
            canvas.draw_text(
                act_r.x + 25,
                act_r.y + 10,
                &rec_lbl,
                Color::rgb(255, 255, 255),
                act_r.w - 30,
            );
        } else {
            let act_r = self.rect_action();
            let act_hov = self.ui.is_hovered(id::BTN_ACTION);
            let bg = if act_hov {
                theme.accent.lighten(20)
            } else {
                theme.accent
            };
            let fg = if theme.is_light {
                Color::rgb(255, 255, 255)
            } else {
                Color::rgb(8, 16, 28)
            };
            canvas.fill_rounded_rect(act_r, 10, bg);
            let fmt = self.prefs.image_ext_upper();
            let cap_lbl = self
                .loc
                .tr_fmt("capture.btn.capture_fmt", "Capture ({fmt})", &[("fmt", fmt)]);
            canvas.draw_text_centered(act_r, &cap_lbl, fg, 1);
        }

        vsep(canvas, 574);
        self.draw_settings_button(canvas, theme, false);
        self.draw_close_button(canvas, theme);
    }

    pub(crate) fn draw_settings_button(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        disabled: bool,
    ) {
        let sr = Self::rect_settings();
        let hov = !disabled && self.ui.is_hovered(id::BTN_SETTINGS);
        let act = !disabled && self.ui.is_active(id::BTN_SETTINGS);
        if act {
            canvas.fill_rounded_rect(sr, 9, theme.accent.with_alpha(52));
        } else if hov {
            canvas.fill_rounded_rect(
                sr,
                9,
                if theme.is_light {
                    Color::rgba(0, 0, 0, 18)
                } else {
                    Color::rgba(255, 255, 255, 28)
                },
            );
        }
        let fg = if disabled {
            theme.text_muted.with_alpha(96)
        } else if hov || act {
            theme.accent
        } else {
            theme.text_primary.mix(theme.text_muted, 44)
        };
        draw_outline_icon(canvas, IconId::Settings, sr.x + 7, sr.y + 7, 16, fg, 255);
    }

    pub(crate) fn draw_close_button(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let cr = Self::rect_close();
        let hov = self.ui.is_hovered(id::BTN_CLOSE);
        if hov {
            canvas.fill_rounded_rect(cr, 9, Color::rgb(220, 52, 68));
        }
        let fg = if hov {
            Color::rgb(255, 255, 255)
        } else {
            theme.text_muted
        };
        let ox = cr.x + 10;
        let oy = cr.y + 10;
        for i in 0..10 {
            canvas.fill_rect(Rect::new(ox + i, oy + i, 2, 2), fg);
            canvas.fill_rect(Rect::new(ox + 9 - i, oy + i, 2, 2), fg);
        }
    }
}
