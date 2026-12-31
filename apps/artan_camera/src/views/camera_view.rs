use alloc::format;

use libartan::uptime_ms;
use libartan_ui::{
    draw_icon, draw_outline_icon, draw_segmented_control, Canvas, Color, CsdState, IconId, Rect,
    Theme, UiState, WidgetId, CSD_HEADER_H,
};

use crate::app::CameraApp;
use crate::id;
use crate::models::camera_model::{GridOverlay, FILTER_SWATCHES, RES_LABELS, RES_SHORT};
use crate::views::settings_view;

fn draw_header_icon_btn(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: WidgetId,
    rect: Rect,
    icon: IconId,
    toggled: bool,
) {
    let hovered = ui.is_hovered(wid);
    let active = ui.is_active(wid);
    let bg = if toggled {
        theme.accent.with_alpha(if theme.is_light { 42 } else { 58 })
    } else if active {
        theme.accent.with_alpha(if theme.is_light { 36 } else { 44 })
    } else if hovered {
        if theme.is_light {
            Color::rgba(0, 0, 0, 16)
        } else {
            Color::rgba(255, 255, 255, 28)
        }
    } else {
        Color::TRANSPARENT
    };
    if bg.a() > 0 {
        canvas.fill_rounded_rect(rect, 8, bg);
    }
    if toggled {
        canvas.stroke_rounded_rect(rect, 8, theme.accent.with_alpha(140));
    }
    let fg = if toggled {
        theme.accent
    } else if hovered || active {
        theme.text_primary
    } else {
        theme.text_primary.mix(theme.text_muted, 54)
    };
    draw_outline_icon(
        canvas,
        icon,
        rect.x + (rect.w - 16) / 2,
        rect.y + (rect.h - 16) / 2,
        16,
        fg,
        255,
    );
}

fn draw_hud_pill(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: WidgetId,
    rect: Rect,
    icon: Option<IconId>,
    label: &str,
    active_state: bool,
) {
    let hov = ui.is_hovered(wid);
    let pressed = ui.is_active(wid);
    let bg = if active_state {
        theme.accent.with_alpha(if pressed { 235 } else if hov { 220 } else { 196 })
    } else if pressed {
        Color::rgba(22, 30, 46, 224)
    } else if hov {
        Color::rgba(28, 38, 58, 206)
    } else {
        Color::rgba(14, 18, 28, 174)
    };
    let rim = if active_state {
        Color::rgba(255, 255, 255, 110)
    } else if hov {
        theme.accent.with_alpha(165)
    } else {
        Color::rgba(255, 255, 255, 44)
    };
    canvas.fill_rounded_rect(rect, 9, bg);
    canvas.stroke_rounded_rect(rect, 9, rim);

    let fg = Color::rgb(248, 250, 255);
    if let Some(ic) = icon {
        draw_outline_icon(canvas, ic, rect.x + 8, rect.y + (rect.h - 14) / 2, 14, fg, 245);
        canvas.draw_text_px(
            rect.x + 26,
            rect.y + (rect.h - 13) / 2,
            label,
            fg,
            12,
            (rect.w - 32).max(12),
        );
    } else {
        let tw = Canvas::measure_text_px(label, 12);
        let tx = rect.x + ((rect.w - tw) / 2).max(6);
        canvas.draw_text_px(
            tx,
            rect.y + (rect.h - 13) / 2,
            label,
            fg,
            12,
            (rect.w - 10).max(12),
        );
    }
}

impl CameraApp {
    fn draw_header(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bar = Rect::new(0, 0, w, CSD_HEADER_H);
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(126)
        } else {
            theme.bg.mix(theme.surface_alt, 38).with_alpha(96)
        };
        canvas.fill_rect(bar, bg);
        canvas.fill_rect(
            Rect::new(0, CSD_HEADER_H - 1, w, 1),
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );

        // App icon + Title
        draw_icon(canvas, theme, IconId::CameraApp, 14, 11, 22, 255);
        let title = self.loc.tr("camera.title", "Camera");
        canvas.draw_text(44, 14, &title, theme.text_primary, 160);

        // Live hardware & resolution badge pill
        let title_w = Canvas::measure_text(&title, 1);
        let res_lbl = RES_LABELS[(self.prefs.res_mode as usize).min(2)];
        let (dot_col, pill_txt) = match &self.status {
            Some(s) if s.recording => (
                theme.danger_red,
                format!("REC · {} · {} FPS", res_lbl, s.fps),
            ),
            Some(s) if s.driver_ready && s.hw_uvc => (
                theme.ok_green,
                format!("UVC · {} · {} FPS", res_lbl, s.fps),
            ),
            Some(s) if s.driver_ready => (
                theme.accent,
                format!("{} · {} FPS", res_lbl, s.fps),
            ),
            _ => (
                theme.warn_amber,
                format!(
                    "{} · {}",
                    self.loc.tr("camera.standby", "Standby"),
                    res_lbl
                ),
            ),
        };
        let px = 44 + title_w + 14;
        let pw = (Canvas::measure_text_px(&pill_txt, 12) + 26).clamp(96, 220);
        let set_btn = self.header_settings_btn();
        if px + pw < set_btn.x - 12 {
            let pr = Rect::new(px, 10, pw, 24);
            let pbg = if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(170)
            } else {
                theme.surface_alt.with_alpha(128)
            };
            let prim = if theme.is_light {
                theme.border.with_alpha(76)
            } else {
                Color::rgba(255, 255, 255, 26)
            };
            canvas.fill_rounded_rect(pr, 8, pbg);
            canvas.stroke_rounded_rect(pr, 8, prim);
            canvas.fill_circle(pr.x + 11, pr.y + 12, 3, dot_col);
            canvas.draw_text_px(
                pr.x + 20,
                pr.y + 5,
                &pill_txt,
                theme.text_primary,
                12,
                pr.w - 24,
            );
        }

        // Settings gear toggle button + divider + CSD controls
        draw_header_icon_btn(
            canvas,
            theme,
            &self.ui,
            id::HDR_BTN_SETTINGS,
            set_btn,
            IconId::Settings,
            self.settings_open,
        );
        canvas.fill_rect(
            Rect::new(w - 112, 13, 1, 18),
            if theme.is_light {
                theme.border.with_alpha(86)
            } else {
                Color::rgba(255, 255, 255, 32)
            },
        );
        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }

    fn draw_composition_overlay(&self, canvas: &mut Canvas<'_>, frame: Rect) {
        if frame.w < 40 || frame.h < 40 {
            return;
        }
        let line_c = Color::rgba(255, 255, 255, 86);
        let shadow_c = Color::rgba(0, 0, 0, 56);
        match self.prefs.grid_overlay {
            GridOverlay::Off => {}
            GridOverlay::RuleOfThirds => {
                for k in 1..3 {
                    let gx = frame.x + (frame.w * k) / 3;
                    let gy = frame.y + (frame.h * k) / 3;
                    canvas.fill_rect(Rect::new(gx + 1, frame.y + 4, 1, frame.h - 8), shadow_c);
                    canvas.fill_rect(Rect::new(gx, frame.y + 4, 1, frame.h - 8), line_c);
                    canvas.fill_rect(Rect::new(frame.x + 4, gy + 1, frame.w - 8, 1), shadow_c);
                    canvas.fill_rect(Rect::new(frame.x + 4, gy, frame.w - 8, 1), line_c);
                }
            }
            GridOverlay::Crosshair => {
                let cx = frame.x + frame.w / 2;
                let cy = frame.y + frame.h / 2;
                let arm = 22;
                canvas.fill_rect(Rect::new(cx - arm, cy, arm * 2 + 1, 1), line_c);
                canvas.fill_rect(Rect::new(cx, cy - arm, 1, arm * 2 + 1), line_c);
                canvas.stroke_rounded_rect(Rect::new(cx - 14, cy - 14, 28, 28), 14, line_c);

                // Subtle corner focus reticles
                let m = 18;
                let len = 18;
                let corners = [
                    (frame.x + m, frame.y + m, 1, 1),
                    (frame.right() - m, frame.y + m, -1, 1),
                    (frame.x + m, frame.bottom() - m, 1, -1),
                    (frame.right() - m, frame.bottom() - m, -1, -1),
                ];
                for (px, py, dx, dy) in corners {
                    let hx = if dx > 0 { px } else { px - len };
                    let vy = if dy > 0 { py } else { py - len };
                    canvas.fill_rect(Rect::new(hx, py, len, 2), line_c);
                    canvas.fill_rect(Rect::new(px, vy, 2, len), line_c);
                }
            }
            GridOverlay::GoldenRatio => {
                let xs = [
                    frame.x + (frame.w * 382) / 1000,
                    frame.x + (frame.w * 618) / 1000,
                ];
                let ys = [
                    frame.y + (frame.h * 382) / 1000,
                    frame.y + (frame.h * 618) / 1000,
                ];
                for gx in xs {
                    canvas.fill_rect(Rect::new(gx + 1, frame.y + 4, 1, frame.h - 8), shadow_c);
                    canvas.fill_rect(Rect::new(gx, frame.y + 4, 1, frame.h - 8), line_c);
                }
                for gy in ys {
                    canvas.fill_rect(Rect::new(frame.x + 4, gy + 1, frame.w - 8, 1), shadow_c);
                    canvas.fill_rect(Rect::new(frame.x + 4, gy, frame.w - 8, 1), line_c);
                }
            }
        }
    }

    fn draw_viewfinder(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let vf = self.viewfinder_rect();
        let (inner, dst, vis) = self.compute_frame_rects(vf);

        // Dark cinematic studio viewfinder enclosure
        let frame_bg = if theme.is_light {
            Color::rgb(16, 20, 30)
        } else {
            Color::rgb(10, 14, 22)
        };
        canvas.fill_rounded_rect(vf, 14, frame_bg);

        // Blit scaled camera stream (clipped cleanly to `inner`)
        if self.frame_w > 0 && self.frame_h > 0 && !self.pixels.is_empty() {
            canvas.blit_argb32_scaled_clipped(
                dst,
                inner,
                self.frame_w as i32,
                self.frame_h as i32,
                &self.pixels,
                false,
            );
        }

        // Aligned composition overlay
        self.draw_composition_overlay(canvas, vis);

        // Crisp enclosure border on top of frame edges
        canvas.stroke_rounded_rect(
            vf,
            14,
            if theme.is_light {
                theme.border.with_alpha(120)
            } else {
                Color::rgba(255, 255, 255, 34)
            },
        );

        // Top-Left Live REC / HUD Telemetry Pill
        let recording = self.is_recording();
        if recording {
            if let Some(st) = &self.status {
                let secs = st.rec_elapsed_ms / 1000;
                let txt = format!("REC {:02}:{:02} · {}f", secs / 60, secs % 60, st.rec_frames);
                let bw = (Canvas::measure_text_px(&txt, 12) + 32).clamp(112, 180);
                let badge = Rect::new(vf.x + 12, vf.y + 12, bw, 30);
                canvas.fill_rounded_rect(badge, 10, theme.danger_red.with_alpha(228));
                canvas.stroke_rounded_rect(badge, 10, Color::rgba(255, 255, 255, 90));
                let pulse_on = ((uptime_ms() / 450) & 1) == 0;
                if pulse_on {
                    canvas.fill_circle(badge.x + 14, badge.y + 15, 4, Color::rgb(255, 255, 255));
                }
                canvas.draw_text_px(
                    badge.x + 24,
                    badge.y + 8,
                    &txt,
                    Color::rgb(255, 255, 255),
                    12,
                    badge.w - 30,
                );
            }
        } else if self.prefs.show_hud {
            let (dot_col, hud_txt) = match &self.status {
                Some(s) if s.driver_ready => (
                    if s.hw_uvc { theme.ok_green } else { theme.accent },
                    format!("{}x{} · {} FPS", s.width, s.height, s.fps),
                ),
                _ => (
                    theme.warn_amber,
                    self.loc.tr("camera.no_driver", "Awaiting camera driver"),
                ),
            };
            let hud_w = (Canvas::measure_text_px(&hud_txt, 12) + 30).clamp(110, 224);
            let chips = self.hud_chip_rects();
            let max_hud_w = (chips[0].x - vf.x - 20).max(0);
            if max_hud_w >= 88 {
                let badge = Rect::new(vf.x + 12, vf.y + 12, hud_w.min(max_hud_w), 30);
                canvas.fill_rounded_rect(badge, 9, Color::rgba(14, 18, 28, 174));
                canvas.stroke_rounded_rect(badge, 9, Color::rgba(255, 255, 255, 42));
                canvas.fill_circle(badge.x + 12, badge.y + 15, 4, dot_col);
                canvas.draw_text_px(
                    badge.x + 22,
                    badge.y + 8,
                    &hud_txt,
                    Color::rgb(245, 248, 255),
                    12,
                    badge.w - 28,
                );
            }
        }

        // Top-Right Floating Studio Quick Pills
        let chips = self.hud_chip_rects();
        let t_lbl = self.timer_short_label();
        let g_lbl = self.grid_short_label();
        let m_lbl = self.loc.tr("camera.mirror", "Mirror");
        let s_lbl = self.scale_short_label();
        let f_lbl = self.filter_name(self.prefs.filter_id);

        draw_hud_pill(
            canvas,
            theme,
            &self.ui,
            id::HUD_BTN_TIMER,
            chips[0],
            Some(IconId::Clock),
            &t_lbl,
            self.prefs.timer_preset.delay_ms() > 0,
        );
        draw_hud_pill(
            canvas,
            theme,
            &self.ui,
            id::HUD_BTN_GRID,
            chips[1],
            Some(IconId::GridView),
            &g_lbl,
            self.prefs.grid_overlay != GridOverlay::Off,
        );
        draw_hud_pill(
            canvas,
            theme,
            &self.ui,
            id::HUD_BTN_MIRROR,
            chips[2],
            None,
            &m_lbl,
            self.prefs.mirror_x,
        );
        draw_hud_pill(
            canvas,
            theme,
            &self.ui,
            id::HUD_BTN_SCALE,
            chips[3],
            None,
            &s_lbl,
            self.prefs.scale_mode == crate::models::camera_model::ScaleMode::Fill,
        );
        draw_hud_pill(
            canvas,
            theme,
            &self.ui,
            id::HUD_BTN_FILTER,
            chips[4],
            Some(IconId::Sparkles),
            &f_lbl,
            self.filter_strip_open || self.prefs.filter_id > 0,
        );

        // Floating Live Filter Strip (Bottom of Viewfinder)
        if self.filter_strip_open {
            let (bar, fchips) = self.filter_strip_rects();
            canvas.fill_rounded_rect(bar, 12, Color::rgba(12, 16, 26, 206));
            canvas.stroke_rounded_rect(bar, 12, Color::rgba(255, 255, 255, 44));
            for (idx, r) in fchips.iter().enumerate() {
                let wid = id::ID_FILTER_CHIP_BASE + idx as WidgetId;
                let active = self.prefs.filter_id as usize == idx;
                let hov = self.ui.is_hovered(wid);
                let cbg = if active {
                    theme.accent.with_alpha(214)
                } else if hov {
                    Color::rgba(255, 255, 255, 34)
                } else {
                    Color::TRANSPARENT
                };
                if cbg.a() > 0 {
                    canvas.fill_rounded_rect(*r, 8, cbg);
                }
                let (_, mid_rgb, _) = FILTER_SWATCHES[idx];
                canvas.fill_circle(r.x + 12, r.y + r.h / 2, 4, Color(0xFF00_0000 | mid_rgb));
                let fname = self.filter_name(idx as u32);
                canvas.draw_text_px(
                    r.x + 21,
                    r.y + (r.h - 12) / 2,
                    &fname,
                    Color::rgb(248, 250, 255),
                    12,
                    (r.w - 25).max(16),
                );
            }
        }

        // Transient Saved Toast Confirmation Pill
        if !self.toast_msg.is_empty() && uptime_ms() < self.toast_until_ms {
            let tw = (Canvas::measure_text_px(&self.toast_msg, 12) + 38).clamp(150, vf.w - 32);
            let ty = if self.filter_strip_open {
                vf.bottom() - 92
            } else {
                vf.bottom() - 46
            };
            let tr = Rect::new(vf.x + (vf.w - tw) / 2, ty, tw, 32);
            canvas.fill_rounded_rect(tr, 10, Color::rgba(14, 24, 34, 224));
            canvas.stroke_rounded_rect(tr, 10, theme.ok_green.with_alpha(175));
            draw_outline_icon(
                canvas,
                IconId::CheckCircle,
                tr.x + 10,
                tr.y + 9,
                14,
                theme.ok_green,
                255,
            );
            canvas.draw_text_px(
                tr.x + 29,
                tr.y + 9,
                &self.toast_msg,
                Color::rgb(245, 250, 255),
                12,
                tr.w - 38,
            );
        }

        // Centered Countdown Ring Overlay
        if self.countdown_end_ms > 0 {
            let rem_ms = self.countdown_end_ms.saturating_sub(uptime_ms());
            let sec = (rem_ms / 1000) + 1;
            let pill = Rect::new(vf.x + vf.w / 2 - 46, vf.y + vf.h / 2 - 46, 92, 92);
            canvas.fill_rounded_rect(pill, 46, Color::rgba(10, 14, 24, 212));
            canvas.stroke_rounded_rect(pill, 46, theme.accent);
            canvas.stroke_rounded_rect(pill.inset(3, 3), 43, theme.accent.with_alpha(110));
            canvas.draw_text_centered(
                Rect::new(pill.x, pill.y + 12, pill.w, 50),
                &format!("{}", sec),
                Color::rgb(255, 255, 255),
                2,
            );
            let esc_lbl = self.loc.tr("camera.cancel_hint", "Esc: Cancel");
            let ew = (Canvas::measure_text_px(&esc_lbl, 11) + 16).max(74);
            let er = Rect::new(vf.x + (vf.w - ew) / 2, pill.bottom() + 8, ew, 22);
            canvas.fill_rounded_rect(er, 8, Color::rgba(10, 14, 24, 185));
            canvas.draw_text_centered(er, &esc_lbl, Color::rgba(226, 234, 248, 220), 1);
        }

        // White shutter flash pulse
        if self.flash_alpha > 0 {
            canvas.fill_rounded_rect(vf, 14, Color::rgba(255, 255, 255, self.flash_alpha));
        }
    }

    fn draw_bottom_dock(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let dock = self.bottom_bar_rect();
        let dock_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(188)
        } else {
            theme.surface.with_alpha(206)
        };
        let dock_rim = if theme.is_light {
            theme.border.with_alpha(92)
        } else {
            Color::rgba(255, 255, 255, 32)
        };
        canvas.fill_rounded_rect(dock, 16, dock_bg);
        canvas.stroke_rounded_rect(dock, 16, dock_rim);

        // 1. Left Zone: Gallery Card with Real Thumbnail Preview
        let gal = self.gallery_rect();
        let gal_hov = self.ui.is_hovered(id::BTN_GALLERY);
        let gal_act = self.ui.is_active(id::BTN_GALLERY);
        let gal_bg = if gal_act {
            theme.accent.with_alpha(44)
        } else if gal_hov {
            if theme.is_light {
                Color::rgba(0, 0, 0, 12)
            } else {
                Color::rgba(255, 255, 255, 22)
            }
        } else {
            Color::TRANSPARENT
        };
        if gal_bg.a() > 0 {
            canvas.fill_rounded_rect(gal, 12, gal_bg);
        }

        let thumb_box = Rect::new(gal.x + 2, gal.y + 2, 52, 52);
        canvas.fill_rounded_rect(
            thumb_box,
            10,
            if theme.is_light {
                theme.surface_alt.with_alpha(210)
            } else {
                Color::rgb(20, 26, 38)
            },
        );
        if self.thumb_w > 0 && self.thumb_h > 0 && !self.thumb_pixels.is_empty() {
            let ti = thumb_box.inset(2, 2);
            canvas.blit_argb32_scaled_clipped(
                ti,
                ti,
                self.thumb_w as i32,
                self.thumb_h as i32,
                &self.thumb_pixels,
                false,
            );
            if self.thumb_is_video {
                let vdot = Rect::new(thumb_box.right() - 16, thumb_box.bottom() - 16, 13, 13);
                canvas.fill_rounded_rect(vdot, 6, theme.danger_red);
                canvas.fill_circle(vdot.x + 6, vdot.y + 6, 2, Color::rgb(255, 255, 255));
            }
        } else {
            draw_icon(
                canvas,
                theme,
                IconId::PhotosApp,
                thumb_box.x + 14,
                thumb_box.y + 14,
                24,
                220,
            );
        }
        canvas.stroke_rounded_rect(
            thumb_box,
            10,
            if gal_hov {
                theme.accent
            } else if theme.is_light {
                theme.border.with_alpha(108)
            } else {
                Color::rgba(255, 255, 255, 42)
            },
        );

        let tx = thumb_box.right() + 10;
        let tw = (gal.right() - tx - 4).max(20);
        if !self.last_saved.is_empty() {
            let title_lbl = if self.capture_count > 1 {
                format!(
                    "{} ({})",
                    self.loc.tr("camera.gallery", "Open Last"),
                    self.capture_count
                )
            } else {
                self.loc.tr("camera.gallery", "Open Last")
            };
            let base_name = self
                .last_saved
                .rsplit('/')
                .next()
                .unwrap_or(&self.last_saved);
            canvas.draw_text_px(tx, gal.y + 10, &title_lbl, theme.text_primary, 13, tw);
            canvas.draw_text_px(tx, gal.y + 30, base_name, theme.text_muted, 11, tw);
        } else {
            let gal_lbl = self.loc.tr("camera.open_photos", "Photos");
            let sub_lbl = self.loc.tr("camera.no_captures", "No captures yet");
            canvas.draw_text_px(tx, gal.y + 10, &gal_lbl, theme.text_primary, 13, tw);
            canvas.draw_text_px(tx, gal.y + 30, &sub_lbl, theme.text_muted, 11, tw);
        }

        // 2. Center-Left: Photo | Video Segmented Control
        let photo_lbl = self.loc.tr("camera.photo", "Photo");
        let video_lbl = self.loc.tr("camera.video", "Video");
        draw_segmented_control(
            canvas,
            theme,
            &self.ui,
            id::ID_SEG_MODE_BASE,
            self.mode_seg_rect(),
            &[photo_lbl.as_str(), video_lbl.as_str()],
            Some(if self.video_mode { 1 } else { 0 }),
        );

        // 3. Center: Iconic Studio Circular Shutter / Record Button
        let sh = self.shutter_rect();
        let cx = sh.x + sh.w / 2;
        let cy = sh.y + sh.h / 2;
        let sh_hov = self.ui.is_hovered(id::BTN_SHUTTER);
        let sh_act = self.ui.is_active(id::BTN_SHUTTER);
        let outer_ring = if self.countdown_end_ms > 0 {
            theme.warn_amber
        } else if self.is_recording() {
            theme.danger_red
        } else if sh_hov {
            theme.accent
        } else {
            theme.text_primary
        };
        canvas.stroke_rounded_rect(sh, 29, outer_ring);
        canvas.stroke_rounded_rect(sh.inset(1, 1), 28, outer_ring.with_alpha(150));

        if self.countdown_end_ms > 0 {
            let r = if sh_act { 19 } else { 21 };
            canvas.fill_circle(cx, cy, r, theme.warn_amber);
            canvas.fill_rounded_rect(Rect::new(cx - 8, cy - 8, 16, 16), 3, Color::rgb(255, 255, 255));
        } else if self.video_mode {
            if self.is_recording() {
                canvas.fill_circle(cx, cy, 24, theme.danger_red.with_alpha(48));
                let sz = if sh_act { 18 } else { 21 };
                canvas.fill_rounded_rect(
                    Rect::new(cx - sz / 2, cy - sz / 2, sz, sz),
                    6,
                    theme.danger_red,
                );
            } else {
                let r = if sh_act { 18 } else if sh_hov { 22 } else { 20 };
                canvas.fill_circle(cx, cy, r, theme.danger_red);
            }
        } else {
            let r = if sh_act { 18 } else if sh_hov { 22 } else { 21 };
            let fill = if sh_hov {
                theme.accent
            } else if theme.is_light {
                Color::rgb(30, 41, 59)
            } else {
                Color::rgb(245, 248, 255)
            };
            canvas.fill_circle(cx, cy, r, fill);
        }

        // 4. Center-Right: Resolution Quick Selector (`240p | 360p | 480p`)
        draw_segmented_control(
            canvas,
            theme,
            &self.ui,
            id::ID_SEG_RES_BASE,
            self.res_seg_rect(),
            &RES_SHORT,
            Some((self.prefs.res_mode as usize).min(2)),
        );

        // 5. Far Right: Open Captures Folder Pill
        let fbtn = self.folder_btn_rect();
        let fhov = self.ui.is_hovered(id::BTN_FOLDER);
        let fact = self.ui.is_active(id::BTN_FOLDER);
        let fbg = if fact {
            theme.accent.with_alpha(44)
        } else if fhov {
            if theme.is_light {
                Color::rgba(0, 0, 0, 14)
            } else {
                Color::rgba(255, 255, 255, 26)
            }
        } else if theme.is_light {
            Color::rgba(0, 0, 0, 8)
        } else {
            Color::rgba(255, 255, 255, 14)
        };
        let frim = if fhov {
            theme.accent.with_alpha(140)
        } else if theme.is_light {
            theme.border.with_alpha(72)
        } else {
            Color::rgba(255, 255, 255, 24)
        };
        canvas.fill_rounded_rect(fbtn, 9, fbg);
        canvas.stroke_rounded_rect(fbtn, 9, frim);

        if fbtn.w >= 88 {
            draw_outline_icon(
                canvas,
                IconId::Folder,
                fbtn.x + 10,
                fbtn.y + (fbtn.h - 15) / 2,
                15,
                theme.text_primary,
                255,
            );
            let flbl = if self.video_mode {
                self.loc.tr("camera.folder_videos", "Videos")
            } else {
                self.loc.tr("camera.folder_pictures", "Pictures")
            };
            canvas.draw_text_px(
                fbtn.x + 30,
                fbtn.y + (fbtn.h - 13) / 2,
                &flbl,
                theme.text_primary,
                12,
                fbtn.w - 36,
            );
        } else {
            draw_outline_icon(
                canvas,
                IconId::Folder,
                fbtn.x + (fbtn.w - 16) / 2,
                fbtn.y + (fbtn.h - 16) / 2,
                16,
                theme.text_primary,
                255,
            );
        }
    }

    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        self.draw_header(canvas, theme);

        if self.settings_open {
            let area = self.settings_area();
            settings_view::render_settings(
                canvas,
                theme,
                &self.ui,
                area,
                &self.prefs,
                self.settings_cat,
                &self.num_poll_ms,
                self.status.as_ref(),
                &mut self.settings_scroll,
                &self.loc,
            );
            return;
        }

        self.draw_viewfinder(canvas, theme);
        self.draw_bottom_dock(canvas, theme);
    }
}
