use alloc::format;

use libartan_ui::{
    draw_button, draw_card, draw_icon, draw_progress_bar, draw_toggle, ButtonVariant, Canvas,
    Color, CsdState, IconId, Rect, Theme, BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
    TOGGLE_HEIGHT,
};

use crate::app::ClockApp;
use crate::data::alarm_store::WORLD_CITIES;
use crate::id;

impl ClockApp {
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let t0 = self.loc.tr("clock.tab.world", "World Clock");
        let t1 = self.loc.tr("clock.tab.stopwatch", "Stopwatch");
        let t2 = self.loc.tr("clock.tab.timer", "Timer");
        let t3 = self.loc.tr("clock.tab.alarms", "Alarms");
        CsdState::draw_tabs(canvas, theme, &self.ui, &[&t0, &t1, &t2, &t3], self.tab, false, false);

        let body = Rect::new(14, CSD_HEADER_H + 12, self.win_w - 28, self.win_h - CSD_HEADER_H - 24);
        match self.tab {
            0 => {
                // World Clock: Left analog + digital card, Right 6 world cities
                let left = Rect::new(body.x, body.y, 244, body.h);
                draw_card(canvas, theme, left, 12);
                self.draw_analog_dial(canvas, theme, left.x + left.w / 2, left.y + 106, 76);
                let time_s = format!(
                    "{:02}:{:02}:{:02}",
                    self.now_dt.hour, self.now_dt.minute, self.now_dt.second
                );
                canvas.draw_text_centered(
                    Rect::new(left.x, left.y + 200, left.w, 36),
                    &time_s,
                    theme.text_primary,
                    2,
                );
                let date_s = format!(
                    "{:04}-{:02}-{:02}  (UTC{:+})",
                    self.now_dt.year,
                    self.now_dt.month,
                    self.now_dt.day,
                    self.now_dt.tz_offset_mins / 60
                );
                canvas.draw_text_centered(
                    Rect::new(left.x, left.y + 246, left.w, 24),
                    &date_s,
                    theme.text_muted,
                    1,
                );

                // World cities grid (2 columns x 3 rows)
                let rx = left.right() + 12;
                let rw = (body.right() - rx).max(160);
                let cw = (rw - 10) / 2;
                let ch = ((body.h - 20) / 3).max(60);
                let utc_mins = (self.now_dt.hour as i32) * 60 + (self.now_dt.minute as i32)
                    - (self.now_dt.tz_offset_mins as i32);
                for (i, &(city, off_m)) in WORLD_CITIES.iter().enumerate() {
                    let col = (i % 2) as i32;
                    let row = (i / 2) as i32;
                    let card = Rect::new(rx + col * (cw + 10), body.y + row * (ch + 10), cw, ch);
                    draw_card(canvas, theme, card, 10);
                    let cm = (utc_mins + off_m).rem_euclid(1440);
                    let chour = cm / 60;
                    let cmin = cm % 60;
                    let is_day = (6..18).contains(&chour);
                    draw_icon(
                        canvas,
                        theme,
                        if is_day { IconId::Sun } else { IconId::Moon },
                        card.x + 12,
                        card.y + 11,
                        16,
                        245,
                    );
                    canvas.draw_text(card.x + 34, card.y + 11, city, theme.text_primary, card.w - 44);
                    let diff_h = (off_m - (self.now_dt.tz_offset_mins as i32)) / 60;
                    let off_lbl = if diff_h == 0 {
                        format!("UTC{:+} · Local", off_m / 60)
                    } else {
                        format!("UTC{:+} · {:+}h", off_m / 60, diff_h)
                    };
                    canvas.draw_text_px(card.x + 12, card.y + 34, &off_lbl, theme.text_muted, 13, card.w - 24);
                    let ct = format!("{:02}:{:02}", chour, cmin);
                    canvas.draw_text_right(
                        Rect::new(card.x, card.y + card.h - 38, card.w, 32),
                        &ct,
                        theme.accent,
                        2,
                        12,
                    );
                }
            }
            1 => {
                // Stopwatch
                draw_card(canvas, theme, body, 12);
                let elapsed = Self::fmt_ms(self.sw_elapsed_ms());
                canvas.draw_text_centered(
                    Rect::new(body.x, body.y + 22, body.w, 54),
                    &elapsed,
                    theme.text_primary,
                    3,
                );
                let b_y = body.y + 92;
                let cx = body.x + body.w / 2;
                let l_tog = if self.sw_running {
                    self.loc.tr("clock.pause", "Pause")
                } else if self.sw_accum_ms > 0 {
                    self.loc.tr("clock.resume", "Resume")
                } else {
                    self.loc.tr("clock.start", "Start")
                };
                let l_lap = self.loc.tr("clock.lap", "Lap");
                let l_rst = self.loc.tr("clock.reset", "Reset");
                draw_button(canvas, theme, &self.ui, id::SW_TOGGLE, Rect::new(cx - 146, b_y, 92, 32), &l_tog, ButtonVariant::Primary, 1);
                draw_button(canvas, theme, &self.ui, id::SW_LAP, Rect::new(cx - 46, b_y, 92, 32), &l_lap, ButtonVariant::Operator, 1);
                draw_button(canvas, theme, &self.ui, id::SW_RESET, Rect::new(cx + 54, b_y, 92, 32), &l_rst, ButtonVariant::Standard, 1);

                let list_r = Rect::new(body.x + 14, b_y + 46, body.w - 28, (body.bottom() - b_y - 58).max(80));
                self.sw_list.draw(canvas, theme, list_r, true);
            }
            2 => {
                // Countdown Timer
                draw_card(canvas, theme, body, 12);
                let total_s = (self.tm_remain_ms + 999) / 1000;
                let mm = total_s / 60;
                let ss = total_s % 60;
                let disp = format!("{:02}:{:02}", mm, ss);
                canvas.draw_text_centered(
                    Rect::new(body.x, body.y + 26, body.w, 58),
                    &disp,
                    if self.tm_remain_ms == 0 { theme.ok_green } else { theme.text_primary },
                    3,
                );
                let pct = if self.tm_total_ms > 0 {
                    ((self.tm_remain_ms * 100) / self.tm_total_ms).min(100) as u8
                } else {
                    0
                };
                draw_progress_bar(
                    canvas,
                    theme,
                    Rect::new(body.x + 60, body.y + 100, body.w - 120, 14),
                    pct,
                    theme.accent,
                );
                let py = body.y + 132;
                let cx = body.x + body.w / 2;
                draw_button(canvas, theme, &self.ui, id::TM_P1, Rect::new(cx - 248, py, 58, BUTTON_HEIGHT_COMPACT), "1m", ButtonVariant::Subtle, 1);
                draw_button(canvas, theme, &self.ui, id::TM_P3, Rect::new(cx - 184, py, 58, BUTTON_HEIGHT_COMPACT), "3m", ButtonVariant::Subtle, 1);
                draw_button(canvas, theme, &self.ui, id::TM_P5, Rect::new(cx - 120, py, 58, BUTTON_HEIGHT_COMPACT), "5m", ButtonVariant::Subtle, 1);
                draw_button(canvas, theme, &self.ui, id::TM_P10, Rect::new(cx - 56, py, 58, BUTTON_HEIGHT_COMPACT), "10m", ButtonVariant::Subtle, 1);
                draw_button(canvas, theme, &self.ui, id::TM_SUB10S, Rect::new(cx + 12, py, 60, BUTTON_HEIGHT_COMPACT), "-10s", ButtonVariant::Standard, 1);
                draw_button(canvas, theme, &self.ui, id::TM_ADD10S, Rect::new(cx + 78, py, 60, BUTTON_HEIGHT_COMPACT), "+10s", ButtonVariant::Standard, 1);
                draw_button(canvas, theme, &self.ui, id::TM_ADD1M, Rect::new(cx + 144, py, 60, BUTTON_HEIGHT_COMPACT), "+1m", ButtonVariant::Standard, 1);

                let l_tog = if self.tm_running {
                    self.loc.tr("clock.pause", "Pause")
                } else {
                    self.loc.tr("clock.start", "Start")
                };
                let l_rst = self.loc.tr("clock.reset", "Reset");
                draw_button(canvas, theme, &self.ui, id::TM_TOGGLE, Rect::new(cx - 104, py + 48, 98, BUTTON_HEIGHT), &l_tog, ButtonVariant::Primary, 1);
                draw_button(canvas, theme, &self.ui, id::TM_RESET, Rect::new(cx + 6, py + 48, 98, BUTTON_HEIGHT), &l_rst, ButtonVariant::Standard, 1);
            }
            _ => {
                // Alarms
                draw_card(canvas, theme, body, 12);
                let top = Rect::new(body.x + 12, body.y + 12, body.w - 24, 54);
                canvas.fill_rounded_rect(top, 10, theme.bg.with_alpha(150));
                draw_button(canvas, theme, &self.ui, id::AL_H_DEC, Rect::new(top.x + 12, top.y + 12, 30, BUTTON_HEIGHT_COMPACT), "-", ButtonVariant::Standard, 1);
                canvas.draw_text_centered(Rect::new(top.x + 42, top.y + 11, 34, 32), &format!("{:02}", self.new_hour), theme.text_primary, 1);
                draw_button(canvas, theme, &self.ui, id::AL_H_INC, Rect::new(top.x + 78, top.y + 12, 30, BUTTON_HEIGHT_COMPACT), "+", ButtonVariant::Standard, 1);
                canvas.draw_text_centered(Rect::new(top.x + 108, top.y + 11, 14, 32), ":", theme.accent, 1);
                draw_button(canvas, theme, &self.ui, id::AL_M_DEC, Rect::new(top.x + 124, top.y + 12, 30, BUTTON_HEIGHT_COMPACT), "-", ButtonVariant::Standard, 1);
                canvas.draw_text_centered(Rect::new(top.x + 154, top.y + 11, 34, 32), &format!("{:02}", self.new_min), theme.text_primary, 1);
                draw_button(canvas, theme, &self.ui, id::AL_M_INC, Rect::new(top.x + 190, top.y + 12, 30, BUTTON_HEIGHT_COMPACT), "+", ButtonVariant::Standard, 1);
                let l_test = self.loc.tr("clock.test_chime", "Test");
                draw_button(canvas, theme, &self.ui, id::AL_TEST, Rect::new(top.right() - 188, top.y + 12, 66, BUTTON_HEIGHT_COMPACT), &l_test, ButtonVariant::Standard, 1);
                let l_add = self.loc.tr("clock.add_alarm", "Add Alarm");
                draw_button(canvas, theme, &self.ui, id::AL_ADD, Rect::new(top.right() - 114, top.y + 11, 102, BUTTON_HEIGHT), &l_add, ButtonVariant::Primary, 1);

                if self.alarms.is_empty() {
                    let msg = self.loc.tr("clock.no_alarms", "No alarms configured yet.");
                    canvas.draw_text_centered(body, &msg, theme.text_muted, 1);
                } else {
                    let l_del = self.loc.tr("clock.delete", "Delete");
                    let mut y = top.bottom() + 14;
                    for (i, a) in self.alarms.iter().enumerate() {
                        let row = Rect::new(body.x + 12, y, body.w - 24, TOGGLE_HEIGHT + 4);
                        canvas.fill_rounded_rect(row, 11, theme.surface_alt.with_alpha(96));
                        let lbl = format!("Alarm  {:02}:{:02}", a.hour, a.minute);
                        draw_toggle(
                            canvas,
                            theme,
                            &self.ui,
                            id::alarm_toggle(i),
                            Rect::new(row.x + 4, row.y + 2, row.w - 86, TOGGLE_HEIGHT),
                            &lbl,
                            a.enabled,
                        );
                        draw_button(
                            canvas,
                            theme,
                            &self.ui,
                            id::alarm_del(i),
                            Rect::new(row.right() - 72, row.y + (row.h - BUTTON_HEIGHT_COMPACT) / 2, 64, BUTTON_HEIGHT_COMPACT),
                            &l_del,
                            ButtonVariant::Danger,
                            1,
                        );
                        y += TOGGLE_HEIGHT + 10;
                    }
                }
            }
        }
    }
}
