use alloc::format;

use libartan::uptime_ms;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_progress_bar, draw_slider, ButtonVariant, Canvas,
    Color, CsdState, Rect, Theme,
};

use crate::app::MediaApp;
use crate::id;

impl MediaApp {
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("media.title", "Media Player");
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
            if self.paused {
                self.elapsed_ms_frozen.min(self.play_dur_ms)
            } else {
                uptime_ms().saturating_sub(self.play_start_ms).min(self.play_dur_ms)
            }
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
        let l_play = if self.playing && !self.paused {
            self.loc.tr("media.pause", "Pause")
        } else {
            self.loc.tr("media.play", "Play")
        };
        let l_stop = self.loc.tr("media.stop", "Stop");
        let l_open = self.loc.tr("media.open", "Open");
        let l_mute = self.loc.tr("media.mute", "Mute");
        let l_loop = self.loc.tr("media.loop", "Loop");
        let l_shuf = self.loc.tr("media.shuffle", "Shuf");
        let l_chime = self.loc.tr("media.chime", "Chime");
        let l_scan = self.loc.tr("media.scan", "Scan");
        draw_button(canvas, theme, &self.ui, id::BTN_PLAY, btns[0], &l_play, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_STOP, btns[1], &l_stop, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_PREV, btns[2], "|<", ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_NEXT, btns[3], ">|", ButtonVariant::Standard, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_REPEAT,
            btns[4],
            &l_loop,
            if self.repeat { ButtonVariant::Operator } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_SHUFFLE,
            btns[5],
            &l_shuf,
            if self.shuffle { ButtonVariant::Operator } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(canvas, theme, &self.ui, id::BTN_TONE, btns[6], &l_chime, ButtonVariant::Subtle, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_MUTE,
            btns[7],
            &l_mute,
            if self.muted { ButtonVariant::Danger } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(canvas, theme, &self.ui, id::BTN_OPEN, btns[8], &l_open, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_SCAN, r_scan, &l_scan, ButtonVariant::Subtle, 1);
        draw_slider(
            canvas,
            theme,
            &self.ui,
            id::VOL_SLIDER,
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
