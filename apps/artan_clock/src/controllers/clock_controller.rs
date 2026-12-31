use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    audio_play_tone, create_dir, cursor_kind, read_file_vec, uptime_ms, write_file,
};
use libartan_ui::{
    ArtanWindow, IconId, ListAction, ListItem, PointerEvent, Rect, BUTTON_HEIGHT,
    BUTTON_HEIGHT_COMPACT, TOGGLE_HEIGHT,
};

use crate::app::ClockApp;
use crate::data::alarm_store::ALARMS_PATH;
use crate::id;
use crate::models::clock_model::{AlarmEntry, ClockTab};
use crate::views::settings_view;

impl ClockApp {
    pub(crate) fn set_tab(&mut self, tab: usize) {
        self.tab = tab.min(3);
        self.router.push(ClockTab::from_index(self.tab));
    }

    pub(crate) fn format_hm(&self, hour: u8, min: u8) -> String {
        if self.prefs.use_24h {
            format!("{:02}:{:02}", hour, min)
        } else {
            let ampm = if hour >= 12 { "PM" } else { "AM" };
            let h12 = match hour % 12 {
                0 => 12,
                h => h,
            };
            format!("{:02}:{:02} {}", h12, min, ampm)
        }
    }

    pub(crate) fn format_hms(&self, hour: u8, min: u8, sec: u8) -> String {
        if !self.prefs.show_seconds {
            return self.format_hm(hour, min);
        }
        if self.prefs.use_24h {
            format!("{:02}:{:02}:{:02}", hour, min, sec)
        } else {
            let ampm = if hour >= 12 { "PM" } else { "AM" };
            let h12 = match hour % 12 {
                0 => 12,
                h => h,
            };
            format!("{:02}:{:02}:{:02} {}", h12, min, sec, ampm)
        }
    }

    pub(crate) fn save_prefs(&mut self) {
        self.prefs.save(&mut self.settings_store);
        if !self.tm_running && self.tm_remain_ms == self.tm_total_ms {
            let ms = (self.prefs.default_timer_mins.clamp(1, 120) as u64) * 60_000;
            self.tm_total_ms = ms;
            self.tm_remain_ms = ms;
        }
    }

    pub(crate) fn sync_tray(&self, win: &ArtanWindow) {
        if self.prefs.show_tray_icon {
            let tip = self.tray_tooltip();
            let _ = win.registerTrayIcon("clock", &tip);
        } else {
            let _ = win.unregisterTrayIcon();
        }
    }

    pub(crate) fn toggle_settings(&mut self) {
        if self.settings_open {
            if settings_view::commit_numbers(
                &mut self.prefs,
                &mut self.num_timer_mins,
                &mut self.num_alarm_step,
            ) {
                self.save_prefs();
            }
            self.settings_open = false;
        } else {
            self.num_timer_mins.set_value(self.prefs.default_timer_mins);
            self.num_timer_mins.focused = false;
            self.num_alarm_step.set_value(self.prefs.alarm_min_step);
            self.num_alarm_step.focused = false;
            self.settings_scroll.offset = 0;
            self.settings_open = true;
        }
    }

    pub(crate) fn load_alarms(&mut self) {
        self.alarms.clear();
        if let Some(bytes) = read_file_vec(ALARMS_PATH) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                for line in txt.lines() {
                    let parts: Vec<&str> = line.trim().split(':').collect();
                    if parts.len() == 3 {
                        if let (Ok(h), Ok(m)) = (parts[0].parse::<u8>(), parts[1].parse::<u8>()) {
                            self.alarms.push(AlarmEntry {
                                hour: h % 24,
                                minute: m % 60,
                                enabled: parts[2] == "1",
                                last_fired_day_min: 0,
                            });
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn save_alarms(&self) {
        let _ = create_dir("/Data/Apps/artan.clock");
        let mut out = String::new();
        for a in &self.alarms {
            out.push_str(&format!(
                "{:02}:{:02}:{}\n",
                a.hour,
                a.minute,
                if a.enabled { 1 } else { 0 }
            ));
        }
        let _ = write_file(ALARMS_PATH, out.as_bytes());
    }

    pub(crate) fn sw_elapsed_ms(&self) -> u64 {
        if self.sw_running {
            self.sw_accum_ms + uptime_ms().saturating_sub(self.sw_start_ms)
        } else {
            self.sw_accum_ms
        }
    }

    pub(crate) fn fmt_ms(ms: u64) -> String {
        let mins = ms / 60_000;
        let secs = (ms / 1000) % 60;
        let cs = (ms / 10) % 100;
        format!("{:02}:{:02}.{:02}", mins, secs, cs)
    }

    pub(crate) fn sync_sw_list(&mut self) {
        let best_split = self.sw_laps.iter().map(|&(_, sp)| sp).min();
        let mut items = Vec::with_capacity(self.sw_laps.len());
        for (idx, &(tot, split)) in self.sw_laps.iter().enumerate().rev() {
            let mut item = ListItem::new(
                format!("{} {:02}", self.loc.tr("clock.lap", "Lap"), idx + 1),
                format!("+{}", Self::fmt_ms(split)),
            )
            .with_subtitle(format!("Total: {}", Self::fmt_ms(tot)))
            .with_icon(IconId::Clock);
            if Some(split) == best_split && self.sw_laps.len() > 1 {
                item = item.accented();
            }
            items.push(item);
        }
        self.sw_list.set_items(items);
    }

    pub(crate) fn play_chime(&self) {
        let [(f1, d1), (f2, d2)] = self.prefs.chime_tone.tones();
        let _ = audio_play_tone(f1, d1);
        let _ = audio_play_tone(f2, d2);
    }

    pub(crate) fn toggle_sw(&mut self) {
        if self.sw_running {
            self.sw_accum_ms = self.sw_elapsed_ms();
            self.sw_running = false;
        } else {
            self.sw_start_ms = uptime_ms();
            self.sw_running = true;
        }
    }

    pub(crate) fn record_lap(&mut self) {
        if !self.sw_running {
            return;
        }
        let tot = self.sw_elapsed_ms();
        let prev = self.sw_laps.last().map(|x| x.0).unwrap_or(0);
        self.sw_laps.push((tot, tot.saturating_sub(prev)));
        self.sync_sw_list();
    }

    pub(crate) fn toggle_timer(&mut self) {
        if self.tm_remain_ms == 0 {
            self.tm_remain_ms = self.tm_total_ms;
        }
        self.tm_running = !self.tm_running;
        self.tm_last_ms = uptime_ms();
    }

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        let set_btn = self.header_settings_btn();
        if self.csd.interact_header(win, &mut self.ui, ev, &[set_btn]) {
            let _ = self.ui.finish(ev);
            win.setCursor(cursor_kind::ARROW);
            return true;
        }

        let mut dirty = false;
        let mut over_ibeam = false;
        let (mx, my) = ev.coords();

        if self.ui.interact(id::HDR_BTN_SETTINGS, set_btn, ev) {
            self.toggle_settings();
            dirty = true;
        } else if self.settings_open {
            let area = self.settings_area();
            let res = settings_view::handle_settings_pointer(
                area,
                &mut self.ui,
                &mut self.prefs,
                &mut self.settings_cat,
                &mut self.num_timer_mins,
                &mut self.num_alarm_step,
                &mut self.settings_scroll,
                ev,
            );
            dirty |= res.dirty;
            over_ibeam = res.over_ibeam;
            if res.prefs_changed {
                self.save_prefs();
            }
            if res.tray_changed {
                self.sync_tray(win);
            }
            if res.test_chime {
                self.play_chime();
            }
            if res.close_settings {
                self.settings_open = false;
            }
        } else {
            // Left Sidebar navigation
            for i in 0..4 {
                if self.ui.interact(id::side_tab(i), self.sidebar_tab_rect(i), ev) {
                    self.set_tab(i);
                    dirty = true;
                }
            }
            if self
                .ui
                .interact(id::SIDE_SETTINGS, self.sidebar_settings_rect(), ev)
            {
                self.toggle_settings();
                dirty = true;
            }

            let mut active_rects: Vec<Rect> = Vec::new();
            let body = self.tree.rectOf(id::CONTENT);

            match self.tab {
                1 => {
                    let b_y = body.y + 92;
                    let cx = body.x + body.w / 2;
                    let r_tog = Rect::new(cx - 146, b_y, 92, 32);
                    let r_lap = Rect::new(cx - 46, b_y, 92, 32);
                    let r_rst = Rect::new(cx + 54, b_y, 92, 32);
                    active_rects.extend_from_slice(&[r_tog, r_lap, r_rst]);
                    if self.ui.interact(id::SW_TOGGLE, r_tog, ev) {
                        self.toggle_sw();
                        dirty = true;
                    }
                    if self.ui.interact(id::SW_LAP, r_lap, ev) && self.sw_running {
                        self.record_lap();
                        dirty = true;
                    }
                    if self.ui.interact(id::SW_RESET, r_rst, ev) {
                        self.sw_running = false;
                        self.sw_accum_ms = 0;
                        self.sw_laps.clear();
                        self.sync_sw_list();
                        dirty = true;
                    }
                    let list_r = Rect::new(
                        body.x + 14,
                        b_y + 46,
                        body.w - 28,
                        (body.bottom() - b_y - 58).max(80),
                    );
                    active_rects.push(list_r);
                    if self.sw_list.interact(list_r, ev) != ListAction::None {
                        dirty = true;
                    }
                }
                2 => {
                    let py1 = body.y + 134;
                    let py2 = py1 + BUTTON_HEIGHT_COMPACT + 10;
                    let py3 = py2 + BUTTON_HEIGHT_COMPACT + 16;
                    let cx = body.x + body.w / 2;
                    let presets = [
                        (id::TM_P1, 60_000u64, Rect::new(cx - 129, py1, 60, BUTTON_HEIGHT_COMPACT)),
                        (id::TM_P3, 180_000, Rect::new(cx - 63, py1, 60, BUTTON_HEIGHT_COMPACT)),
                        (id::TM_P5, 300_000, Rect::new(cx + 3, py1, 60, BUTTON_HEIGHT_COMPACT)),
                        (id::TM_P10, 600_000, Rect::new(cx + 69, py1, 60, BUTTON_HEIGHT_COMPACT)),
                        (id::TM_SUB10S, 10_000, Rect::new(cx - 102, py2, 64, BUTTON_HEIGHT_COMPACT)),
                        (id::TM_ADD10S, 10_000, Rect::new(cx - 32, py2, 64, BUTTON_HEIGHT_COMPACT)),
                        (id::TM_ADD1M, 60_000, Rect::new(cx + 38, py2, 64, BUTTON_HEIGHT_COMPACT)),
                    ];
                    for &(wid, val, r) in &presets {
                        active_rects.push(r);
                        if self.ui.interact(wid, r, ev) {
                            if wid == id::TM_SUB10S {
                                self.tm_remain_ms = self.tm_remain_ms.saturating_sub(val);
                                self.tm_total_ms = self.tm_total_ms.max(self.tm_remain_ms);
                            } else if wid == id::TM_ADD10S || wid == id::TM_ADD1M {
                                self.tm_remain_ms = self.tm_remain_ms.saturating_add(val);
                                self.tm_total_ms = self.tm_total_ms.max(self.tm_remain_ms);
                            } else {
                                self.tm_running = false;
                                self.tm_total_ms = val;
                                self.tm_remain_ms = val;
                            }
                            dirty = true;
                        }
                    }
                    let r_tog = Rect::new(cx - 104, py3, 98, BUTTON_HEIGHT);
                    let r_rst = Rect::new(cx + 6, py3, 98, BUTTON_HEIGHT);
                    active_rects.extend_from_slice(&[r_tog, r_rst]);
                    if self.ui.interact(id::TM_TOGGLE, r_tog, ev) {
                        self.toggle_timer();
                        dirty = true;
                    }
                    if self.ui.interact(id::TM_RESET, r_rst, ev) {
                        self.tm_running = false;
                        self.tm_remain_ms = self.tm_total_ms;
                        dirty = true;
                    }
                }
                3 => {
                    let top = Rect::new(body.x + 12, body.y + 12, body.w - 24, 54);
                    let add_w = 96;
                    let test_w = 58;
                    let r_hd = Rect::new(top.x + 10, top.y + 12, 28, BUTTON_HEIGHT_COMPACT);
                    let r_hi = Rect::new(top.x + 70, top.y + 12, 28, BUTTON_HEIGHT_COMPACT);
                    let r_md = Rect::new(top.x + 110, top.y + 12, 28, BUTTON_HEIGHT_COMPACT);
                    let r_mi = Rect::new(top.x + 170, top.y + 12, 28, BUTTON_HEIGHT_COMPACT);
                    let r_test = Rect::new(
                        top.right() - add_w - test_w - 16,
                        top.y + 12,
                        test_w,
                        BUTTON_HEIGHT_COMPACT,
                    );
                    let r_add = Rect::new(top.right() - add_w - 8, top.y + 11, add_w, BUTTON_HEIGHT);
                    active_rects.extend_from_slice(&[r_hd, r_hi, r_md, r_mi, r_test, r_add]);

                    if self.ui.interact(id::AL_TEST, r_test, ev) {
                        self.play_chime();
                        dirty = true;
                    }
                    if self.ui.interact(id::AL_H_DEC, r_hd, ev) {
                        self.new_hour = (self.new_hour + 23) % 24;
                        dirty = true;
                    }
                    if self.ui.interact(id::AL_H_INC, r_hi, ev) {
                        self.new_hour = (self.new_hour + 1) % 24;
                        dirty = true;
                    }
                    let step = if libartan_ui::shift_held() {
                        5u8
                    } else {
                        self.prefs.alarm_min_step.clamp(1, 15) as u8
                    };
                    if self.ui.interact(id::AL_M_DEC, r_md, ev) {
                        self.new_min = (self.new_min + 60 - step) % 60;
                        dirty = true;
                    }
                    if self.ui.interact(id::AL_M_INC, r_mi, ev) {
                        self.new_min = (self.new_min + step) % 60;
                        dirty = true;
                    }
                    if self.ui.interact(id::AL_ADD, r_add, ev) && self.alarms.len() < 16 {
                        self.alarms.push(AlarmEntry {
                            hour: self.new_hour,
                            minute: self.new_min,
                            enabled: true,
                            last_fired_day_min: 0,
                        });
                        self.save_alarms();
                        dirty = true;
                    }

                    let viewport = Rect::new(
                        body.x + 12,
                        top.bottom() + 12,
                        body.w - 24,
                        (body.bottom() - top.bottom() - 24).max(40),
                    );
                    let row_step = TOGGLE_HEIGHT + 12;
                    let total_h = (self.alarms.len() as i32) * row_step;
                    self.alarms_scroll.set_bounds(total_h, viewport.h);
                    let sb_track =
                        Rect::new(viewport.right() - 7, viewport.y + 2, 5, (viewport.h - 4).max(16));
                    if self.alarms_scroll.interact_scrollbar(sb_track, ev) {
                        dirty = true;
                    }
                    active_rects.push(sb_track);

                    if viewport.contains(mx, my) && !sb_track.contains(mx, my) {
                        let row_w = (viewport.w - 12).max(120);
                        let mut del_idx = None;
                        let mut y = viewport.y - self.alarms_scroll.offset;
                        for i in 0..self.alarms.len() {
                            let row = Rect::new(viewport.x, y, row_w, TOGGLE_HEIGHT + 4);
                            if row.bottom() >= viewport.y && row.y <= viewport.bottom() {
                                let tog_r = Rect::new(
                                    row.x + 4,
                                    row.y + 2,
                                    (row.w - 86).max(60),
                                    TOGGLE_HEIGHT,
                                );
                                let del_r = Rect::new(
                                    row.right() - 72,
                                    row.y + (row.h - BUTTON_HEIGHT_COMPACT) / 2,
                                    64,
                                    BUTTON_HEIGHT_COMPACT,
                                );
                                active_rects.extend_from_slice(&[tog_r, del_r]);
                                if self.ui.interact(id::alarm_toggle(i), tog_r, ev) {
                                    self.alarms[i].enabled = !self.alarms[i].enabled;
                                    self.save_alarms();
                                    dirty = true;
                                }
                                if self.ui.interact(id::alarm_del(i), del_r, ev) {
                                    del_idx = Some(i);
                                }
                            }
                            y += row_step;
                        }
                        if let Some(di) = del_idx {
                            self.alarms.remove(di);
                            self.save_alarms();
                            dirty = true;
                        }
                    }
                }
                _ => {}
            }

            if self.drag.interact(win, body, ev, &active_rects, false) {
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        let over_hand = set_btn.contains(mx, my) || self.ui.hovered.is_some();
        win.setCursor(if over_ibeam {
            cursor_kind::IBEAM
        } else if over_hand {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        let vis = self.ui.finish(ev);
        dirty || vis
    }

    pub(crate) fn tray_tooltip(&self) -> String {
        let title = self.loc.tr("clock.title", "Clock");
        if self.tm_running && self.tm_remain_ms > 0 {
            let s = (self.tm_remain_ms + 999) / 1000;
            return format!(
                "{} — {}: {:02}:{:02}",
                title,
                self.loc.tr("clock.tab.timer", "Timer"),
                s / 60,
                s % 60
            );
        }
        let active_alarms = self.alarms.iter().filter(|a| a.enabled).count();
        if active_alarms > 0 {
            format!(
                "{} — {} ({})",
                title,
                self.loc.tr("clock.tab.alarms", "Alarms"),
                active_alarms
            )
        } else {
            format!(
                "{} {}",
                title,
                self.format_hm(self.now_dt.hour, self.now_dt.minute)
            )
        }
    }
}
