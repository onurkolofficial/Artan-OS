use alloc::format;

use libartan_ui::{
    draw_button, draw_card, draw_image_view, ButtonVariant, Canvas, Color, CsdState, Rect, Theme,
};

use crate::app::VideoApp;
use crate::id;
use crate::models::video_model::SPEED_LABELS;

impl VideoApp {
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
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

        let title = self.loc.tr("video.title", "Video Player");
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
        draw_button(canvas, theme, &self.ui, id::BTN_PLAY, btns[0], &l_play, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_PREV_F, btns[1], "|<", ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_NEXT_F, btns[2], ">|", ButtonVariant::Standard, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_LOOP,
            btns[3],
            &l_loop,
            if self.looping { ButtonVariant::Operator } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_SPEED,
            btns[4],
            SPEED_LABELS[self.speed_idx],
            ButtonVariant::Subtle,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_PLAYLIST,
            btns[5],
            "List",
            if self.show_playlist { ButtonVariant::Operator } else { ButtonVariant::Standard },
            1,
        );
        draw_button(canvas, theme, &self.ui, id::BTN_FS, btns[6], "F11", ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_OPEN, btns[7], &l_open, ButtonVariant::Standard, 1);

        self.modal.draw(canvas, theme, &self.ui);
        self.ctx_menu.draw(canvas, theme);
    }
}
