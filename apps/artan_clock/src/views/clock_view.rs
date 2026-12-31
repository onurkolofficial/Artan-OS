use alloc::format;

use libartan_ui::{
    draw_button, draw_card, draw_icon, draw_outline_icon, draw_progress_bar,
    draw_sidebar_footer_divider, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, draw_toggle, ButtonVariant, Canvas, Color, CsdState, IconId, Rect,
    SidebarStyle, Theme, UiState, WidgetId, BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
    TOGGLE_HEIGHT,
};

use crate::app::ClockApp;
use crate::data::alarm_store::WORLD_CITIES;
use crate::id;
use crate::models::clock_model::SIDEBAR_W;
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

impl ClockApp {
    fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(126)
        } else {
            theme.bg.mix(theme.surface_alt, 38).with_alpha(96)
        };
        canvas.fill_rect(Rect::new(0, 0, w, CSD_HEADER_H), bg);
        canvas.fill_rect(
            Rect::new(0, CSD_HEADER_H - 1, w, 1),
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );

        draw_icon(canvas, theme, IconId::ClockApp, 14, 11, 22, 255);
        let title = self.loc.tr("clock.title", "Clock");
        canvas.draw_text(44, 14, &title, theme.text_primary, 160);

        // Live time or running timer pill in header
        let pill_txt = if self.tm_running && self.tm_remain_ms > 0 {
            let s = (self.tm_remain_ms + 999) / 1000;
            format!(
                "{}: {:02}:{:02}",
                self.loc.tr("clock.tab.timer", "Timer"),
                s / 60,
                s % 60
            )
        } else {
            self.format_hms(self.now_dt.hour, self.now_dt.minute, self.now_dt.second)
        };
        let dot_col = if self.tm_running {
            theme.warn_amber
        } else if self.sw_running {
            theme.ok_green
        } else {
            theme.accent
        };
        let title_w = Canvas::measure_text(&title, 1);
        let px = 44 + title_w + 14;
        let pw = (Canvas::measure_text_px(&pill_txt, 12) + 26).clamp(84, 180);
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

    fn draw_sidebar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let side = self.tree.rectOf(id::SIDEBAR);
        draw_sidebar_panel_styled(canvas, theme, side, SidebarStyle::Docked);

        let hdr = self.loc.tr("clock.sidebar.heading", "CLOCK");
        draw_sidebar_section_styled(
            canvas,
            theme,
            Rect::new(side.x + 2, CSD_HEADER_H + 8, SIDEBAR_W - 12, 24),
            &hdr,
            SidebarStyle::Docked,
        );

        let items = [
            (IconId::Globe, self.loc.tr("clock.tab.world", "World Clock")),
            (
                IconId::Clock,
                self.loc.tr("clock.tab.stopwatch", "Stopwatch"),
            ),
            (IconId::Sliders, self.loc.tr("clock.tab.timer", "Timer")),
            (IconId::Bell, self.loc.tr("clock.tab.alarms", "Alarms")),
        ];
        for (i, (ic, lbl)) in items.iter().enumerate() {
            draw_sidebar_item_styled(
                canvas,
                theme,
                &self.ui,
                id::side_tab(i),
                self.sidebar_tab_rect(i),
                lbl,
                *ic,
                self.tab == i,
                false,
                SidebarStyle::Docked,
            );
        }

        let set_r = self.sidebar_settings_rect();
        draw_sidebar_footer_divider(canvas, theme, side, set_r.y - 8);
        let set_lbl = self.loc.tr("clock.sidebar.settings", "Settings");
        draw_sidebar_item_styled(
            canvas,
            theme,
            &self.ui,
            id::SIDE_SETTINGS,
            set_r,
            &set_lbl,
            IconId::Settings,
            false,
            false,
            SidebarStyle::Docked,
        );
    }

    fn draw_world_clock(&self, canvas: &mut Canvas<'_>, theme: &Theme, body: Rect) {
        let time_s = self.format_hms(self.now_dt.hour, self.now_dt.minute, self.now_dt.second);
        let date_s = format!(
            "{:04}-{:02}-{:02}  (UTC{:+})",
            self.now_dt.year,
            self.now_dt.month,
            self.now_dt.day,
            self.now_dt.tz_offset_mins / 60
        );

        let grid_area = if self.prefs.show_analog_dial && body.w >= 500 {
            let left = Rect::new(body.x, body.y, 218, body.h);
            draw_card(canvas, theme, left, 12);
            self.draw_analog_dial(canvas, theme, left.x + left.w / 2, left.y + 104, 72);
            canvas.draw_text_centered(
                Rect::new(left.x + 6, left.y + 194, left.w - 12, 36),
                &time_s,
                theme.text_primary,
                2,
            );
            canvas.draw_text_centered(
                Rect::new(left.x + 6, left.y + 236, left.w - 12, 24),
                &date_s,
                theme.text_muted,
                1,
            );
            let rx = left.right() + 12;
            Rect::new(rx, body.y, (body.right() - rx).max(160), body.h)
        } else if self.prefs.show_analog_dial {
            let top = Rect::new(body.x, body.y, body.w, 124);
            draw_card(canvas, theme, top, 12);
            self.draw_analog_dial(canvas, theme, top.x + 66, top.y + 62, 46);
            canvas.draw_text_centered(
                Rect::new(top.x + 124, top.y + 24, (top.w - 136).max(80), 40),
                &time_s,
                theme.text_primary,
                2,
            );
            canvas.draw_text_centered(
                Rect::new(top.x + 124, top.y + 72, (top.w - 136).max(80), 24),
                &date_s,
                theme.text_muted,
                1,
            );
            Rect::new(
                body.x,
                top.bottom() + 10,
                body.w,
                (body.bottom() - top.bottom() - 10).max(120),
            )
        } else {
            let top = Rect::new(body.x, body.y, body.w, 96);
            draw_card(canvas, theme, top, 12);
            canvas.draw_text_centered(
                Rect::new(top.x + 12, top.y + 14, top.w - 24, 42),
                &time_s,
                theme.text_primary,
                3,
            );
            canvas.draw_text_centered(
                Rect::new(top.x + 12, top.y + 62, top.w - 24, 22),
                &date_s,
                theme.text_muted,
                1,
            );
            Rect::new(
                body.x,
                top.bottom() + 10,
                body.w,
                (body.bottom() - top.bottom() - 10).max(120),
            )
        };

        let cw = (grid_area.w - 10) / 2;
        let ch = ((grid_area.h - 20) / 3).max(62);
        let utc_mins = (self.now_dt.hour as i32) * 60 + (self.now_dt.minute as i32)
            - (self.now_dt.tz_offset_mins as i32);
        let local_lbl = self.loc.tr("clock.local", "Local");
        for (i, &(city, off_m)) in WORLD_CITIES.iter().enumerate() {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            let card = Rect::new(
                grid_area.x + col * (cw + 10),
                grid_area.y + row * (ch + 10),
                cw,
                ch,
            );
            draw_card(canvas, theme, card, 10);
            let cm = (utc_mins + off_m).rem_euclid(1440);
            let chour = (cm / 60) as u8;
            let cmin = (cm % 60) as u8;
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
            canvas.draw_text(
                card.x + 34,
                card.y + 11,
                city,
                theme.text_primary,
                card.w - 44,
            );
            let diff_h = (off_m - (self.now_dt.tz_offset_mins as i32)) / 60;
            let off_lbl = if diff_h == 0 {
                format!("UTC{:+} · {}", off_m / 60, local_lbl)
            } else {
                format!("UTC{:+} · {:+}h", off_m / 60, diff_h)
            };
            canvas.draw_text_px(
                card.x + 12,
                card.y + 34,
                &off_lbl,
                theme.text_muted,
                12,
                card.w - 24,
            );
            let ct = self.format_hm(chour, cmin);
            canvas.draw_text_right(
                Rect::new(card.x, card.y + card.h - 36, card.w, 30),
                &ct,
                theme.accent,
                if self.prefs.use_24h { 2 } else { 1 },
                12,
            );
        }
    }

    fn draw_stopwatch(&mut self, canvas: &mut Canvas<'_>, theme: &Theme, body: Rect) {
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
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::SW_TOGGLE,
            Rect::new(cx - 146, b_y, 92, 32),
            &l_tog,
            ButtonVariant::Primary,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::SW_LAP,
            Rect::new(cx - 46, b_y, 92, 32),
            &l_lap,
            ButtonVariant::Operator,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::SW_RESET,
            Rect::new(cx + 54, b_y, 92, 32),
            &l_rst,
            ButtonVariant::Standard,
            1,
        );

        let list_r = Rect::new(
            body.x + 14,
            b_y + 46,
            body.w - 28,
            (body.bottom() - b_y - 58).max(80),
        );
        self.sw_list.draw(canvas, theme, list_r, true);
    }

    fn draw_timer(&self, canvas: &mut Canvas<'_>, theme: &Theme, body: Rect) {
        draw_card(canvas, theme, body, 12);
        let total_s = (self.tm_remain_ms + 999) / 1000;
        let mm = total_s / 60;
        let ss = total_s % 60;
        let disp = format!("{:02}:{:02}", mm, ss);
        canvas.draw_text_centered(
            Rect::new(body.x, body.y + 26, body.w, 58),
            &disp,
            if self.tm_remain_ms == 0 {
                theme.ok_green
            } else {
                theme.text_primary
            },
            3,
        );
        let pct = if self.tm_total_ms > 0 {
            ((self.tm_remain_ms * 100) / self.tm_total_ms).min(100) as u8
        } else {
            0
        };
        let bar_pad = (body.w / 8).clamp(24, 60);
        draw_progress_bar(
            canvas,
            theme,
            Rect::new(body.x + bar_pad, body.y + 100, (body.w - bar_pad * 2).max(120), 14),
            pct,
            theme.accent,
        );

        let py1 = body.y + 134;
        let py2 = py1 + BUTTON_HEIGHT_COMPACT + 10;
        let py3 = py2 + BUTTON_HEIGHT_COMPACT + 16;
        let cx = body.x + body.w / 2;

        draw_button(
            canvas,
            theme,
            &self.ui,
            id::TM_P1,
            Rect::new(cx - 129, py1, 60, BUTTON_HEIGHT_COMPACT),
            "1m",
            ButtonVariant::Subtle,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::TM_P3,
            Rect::new(cx - 63, py1, 60, BUTTON_HEIGHT_COMPACT),
            "3m",
            ButtonVariant::Subtle,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::TM_P5,
            Rect::new(cx + 3, py1, 60, BUTTON_HEIGHT_COMPACT),
            "5m",
            ButtonVariant::Subtle,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::TM_P10,
            Rect::new(cx + 69, py1, 60, BUTTON_HEIGHT_COMPACT),
            "10m",
            ButtonVariant::Subtle,
            1,
        );

        draw_button(
            canvas,
            theme,
            &self.ui,
            id::TM_SUB10S,
            Rect::new(cx - 102, py2, 64, BUTTON_HEIGHT_COMPACT),
            "-10s",
            ButtonVariant::Standard,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::TM_ADD10S,
            Rect::new(cx - 32, py2, 64, BUTTON_HEIGHT_COMPACT),
            "+10s",
            ButtonVariant::Standard,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::TM_ADD1M,
            Rect::new(cx + 38, py2, 64, BUTTON_HEIGHT_COMPACT),
            "+1m",
            ButtonVariant::Standard,
            1,
        );

        let l_tog = if self.tm_running {
            self.loc.tr("clock.pause", "Pause")
        } else {
            self.loc.tr("clock.start", "Start")
        };
        let l_rst = self.loc.tr("clock.reset", "Reset");
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::TM_TOGGLE,
            Rect::new(cx - 104, py3, 98, BUTTON_HEIGHT),
            &l_tog,
            ButtonVariant::Primary,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::TM_RESET,
            Rect::new(cx + 6, py3, 98, BUTTON_HEIGHT),
            &l_rst,
            ButtonVariant::Standard,
            1,
        );
    }

    fn draw_alarms(&mut self, canvas: &mut Canvas<'_>, theme: &Theme, body: Rect) {
        draw_card(canvas, theme, body, 12);
        let top = Rect::new(body.x + 12, body.y + 12, body.w - 24, 54);
        canvas.fill_rounded_rect(top, 10, theme.bg.with_alpha(150));

        draw_button(
            canvas,
            theme,
            &self.ui,
            id::AL_H_DEC,
            Rect::new(top.x + 10, top.y + 12, 28, BUTTON_HEIGHT_COMPACT),
            "-",
            ButtonVariant::Standard,
            1,
        );
        canvas.draw_text_centered(
            Rect::new(top.x + 38, top.y + 11, 32, 32),
            &format!("{:02}", self.new_hour),
            theme.text_primary,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::AL_H_INC,
            Rect::new(top.x + 70, top.y + 12, 28, BUTTON_HEIGHT_COMPACT),
            "+",
            ButtonVariant::Standard,
            1,
        );
        canvas.draw_text_centered(
            Rect::new(top.x + 98, top.y + 11, 12, 32),
            ":",
            theme.accent,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::AL_M_DEC,
            Rect::new(top.x + 110, top.y + 12, 28, BUTTON_HEIGHT_COMPACT),
            "-",
            ButtonVariant::Standard,
            1,
        );
        canvas.draw_text_centered(
            Rect::new(top.x + 138, top.y + 11, 32, 32),
            &format!("{:02}", self.new_min),
            theme.text_primary,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::AL_M_INC,
            Rect::new(top.x + 170, top.y + 12, 28, BUTTON_HEIGHT_COMPACT),
            "+",
            ButtonVariant::Standard,
            1,
        );

        let l_test = self.loc.tr("clock.test_chime", "Test");
        let l_add = self.loc.tr("clock.add_alarm", "Add Alarm");
        let add_w = 96;
        let test_w = 58;
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::AL_TEST,
            Rect::new(top.right() - add_w - test_w - 16, top.y + 12, test_w, BUTTON_HEIGHT_COMPACT),
            &l_test,
            ButtonVariant::Standard,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::AL_ADD,
            Rect::new(top.right() - add_w - 8, top.y + 11, add_w, BUTTON_HEIGHT),
            &l_add,
            ButtonVariant::Primary,
            1,
        );

        let viewport = Rect::new(
            body.x + 12,
            top.bottom() + 12,
            body.w - 24,
            (body.bottom() - top.bottom() - 24).max(40),
        );
        if self.alarms.is_empty() {
            let msg = self.loc.tr("clock.no_alarms", "No alarms configured yet.");
            canvas.draw_text_centered(viewport, &msg, theme.text_muted, 1);
            return;
        }

        let row_step = TOGGLE_HEIGHT + 12;
        let total_h = (self.alarms.len() as i32) * row_step;
        self.alarms_scroll.set_bounds(total_h, viewport.h);
        let sb_track = Rect::new(viewport.right() - 7, viewport.y + 2, 5, (viewport.h - 4).max(16));
        let row_w = (viewport.w - 12).max(120);

        canvas.set_clip(Some(viewport));
        let l_del = self.loc.tr("clock.delete", "Delete");
        let mut y = viewport.y - self.alarms_scroll.offset;
        for (i, a) in self.alarms.iter().enumerate() {
            let row = Rect::new(viewport.x, y, row_w, TOGGLE_HEIGHT + 4);
            if row.bottom() >= viewport.y && row.y <= viewport.bottom() {
                canvas.fill_rounded_rect(row, 11, theme.surface_alt.with_alpha(96));
                let lbl = format!("Alarm  {}", self.format_hm(a.hour, a.minute));
                draw_toggle(
                    canvas,
                    theme,
                    &self.ui,
                    id::alarm_toggle(i),
                    Rect::new(row.x + 4, row.y + 2, (row.w - 86).max(60), TOGGLE_HEIGHT),
                    &lbl,
                    a.enabled,
                );
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    id::alarm_del(i),
                    Rect::new(
                        row.right() - 72,
                        row.y + (row.h - BUTTON_HEIGHT_COMPACT) / 2,
                        64,
                        BUTTON_HEIGHT_COMPACT,
                    ),
                    &l_del,
                    ButtonVariant::Danger,
                    1,
                );
            }
            y += row_step;
        }
        canvas.set_clip(None);
        self.alarms_scroll.draw_scrollbar(canvas, theme, sb_track);
    }

    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        self.draw_topbar(canvas, theme);

        if self.settings_open {
            let area = self.settings_area();
            settings_view::render_settings(
                canvas,
                theme,
                &self.ui,
                area,
                &self.prefs,
                self.settings_cat,
                &self.num_timer_mins,
                &self.num_alarm_step,
                &mut self.settings_scroll,
                &self.loc,
            );
            return;
        }

        self.draw_sidebar(canvas, theme);
        let body = self.tree.rectOf(id::CONTENT);
        match self.tab {
            0 => self.draw_world_clock(canvas, theme, body),
            1 => self.draw_stopwatch(canvas, theme, body),
            2 => self.draw_timer(canvas, theme, body),
            _ => self.draw_alarms(canvas, theme, body),
        }
    }
}
