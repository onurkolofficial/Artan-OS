use alloc::format;

use libartan::uptime_ms;
use libartan_ui::{
    draw_button, draw_image_view, draw_segmented_control, ButtonVariant, Canvas, Color, CsdState,
    Rect, Theme,
};

use crate::app::CameraApp;
use crate::id;
use crate::models::camera_model::RES_LABELS;

impl CameraApp {
    pub(crate) fn draw_viewfinder(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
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

    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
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

        draw_button(canvas, theme, &self.ui, id::BTN_RES, btns[0], badge, ButtonVariant::Standard, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_TIMER,
            btns[1],
            &timer_lbl,
            if self.timer_mode > 0 { ButtonVariant::Primary } else { ButtonVariant::Standard },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_GRID,
            btns[2],
            &grid_lbl,
            if self.show_grid { ButtonVariant::Primary } else { ButtonVariant::Standard },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_MIRROR,
            btns[3],
            &mirror_lbl,
            if self.mirror_x { ButtonVariant::Primary } else { ButtonVariant::Standard },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_FILTER,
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

        // Left: Open Last Capture (do not duplicate status_msg which renders on the right)
        if !self.last_saved.is_empty() {
            let gl = self.loc.tr("camera.gallery", "Open Last");
            draw_button(canvas, theme, &self.ui, id::BTN_GALLERY, self.gallery_rect(), &gl, ButtonVariant::Standard, 1);
        } else {
            let empty_lbl = self.loc.tr("camera.no_captures", "No captures yet");
            let gr = self.gallery_rect();
            canvas.draw_text_px(
                gr.x + 4,
                gr.y + (gr.h - 14) / 2,
                &empty_lbl,
                theme.text_muted,
                12,
                gr.w - 4,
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
            id::SEG_MODE,
            self.mode_seg_rect(),
            &labels,
            Some(if self.video_mode { 1 } else { 0 }),
        );

        // Center Circular Shutter / Record Button
        let sh = self.shutter_rect();
        let cx = sh.x + sh.w / 2;
        let cy = sh.y + sh.h / 2;
        let hovered = self.ui.is_hovered(id::BTN_SHUTTER);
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
