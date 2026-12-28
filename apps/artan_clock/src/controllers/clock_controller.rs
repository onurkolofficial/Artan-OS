use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    audio_play_tone, create_dir, cursor_kind, read_file_vec, uptime_ms, write_file,
};
use libartan_ui::{
    ArtanWindow, CsdAction, IconId, ListAction, ListItem, PointerEvent, Rect, BUTTON_HEIGHT,
    BUTTON_HEIGHT_COMPACT, CSD_HEADER_H, TOGGLE_HEIGHT,
};

use crate::app::ClockApp;
use crate::data::alarm_store::ALARMS_PATH;
use crate::id;
use crate::models::clock_model::{AlarmEntry, ClockTab};

impl ClockApp {
    pub(crate) fn set_tab(&mut self, tab: usize) {
        self.tab = tab;
        self.router.push(ClockTab::from_index(tab));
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
                format!("Lap {:02}", idx + 1),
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

    pub(crate) fn play_chime() {
        let _ = audio_play_tone(880, 140);
        let _ = audio_play_tone(1174, 180);
    }

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if let CsdAction::TabSelected(i) =
            self.csd.interact_tabs(win, &mut self.ui, ev, 4, false, false)
        {
            self.set_tab(i);
            let _ = self.ui.finish(ev);
            return true;
        }

        let mut dirty = false;
        let mut active_rects: Vec<Rect> = Vec::new();
        let body = Rect::new(14, CSD_HEADER_H + 12, self.win_w - 28, self.win_h - CSD_HEADER_H - 24);

        match self.tab {
            1 => {
                // Stopwatch controls
                let b_y = body.y + 92;
                let cx = body.x + body.w / 2;
                let r_tog = Rect::new(cx - 146, b_y, 92, 32);
                let r_lap = Rect::new(cx - 46, b_y, 92, 32);
                let r_rst = Rect::new(cx + 54, b_y, 92, 32);
                active_rects.extend_from_slice(&[r_tog, r_lap, r_rst]);
                if self.ui.interact(id::SW_TOGGLE, r_tog, ev) {
                    if self.sw_running {
                        self.sw_accum_ms = self.sw_elapsed_ms();
                        self.sw_running = false;
                    } else {
                        self.sw_start_ms = uptime_ms();
                        self.sw_running = true;
                    }
                    dirty = true;
                }
                if self.ui.interact(id::SW_LAP, r_lap, ev) && self.sw_running {
                    let tot = self.sw_elapsed_ms();
                    let prev = self.sw_laps.last().map(|x| x.0).unwrap_or(0);
                    self.sw_laps.push((tot, tot.saturating_sub(prev)));
                    self.sync_sw_list();
                    dirty = true;
                }
                if self.ui.interact(id::SW_RESET, r_rst, ev) {
                    self.sw_running = false;
                    self.sw_accum_ms = 0;
                    self.sw_laps.clear();
                    self.sync_sw_list();
                    dirty = true;
                }
                let list_r = Rect::new(body.x + 14, b_y + 46, body.w - 28, (body.bottom() - b_y - 58).max(80));
                active_rects.push(list_r);
                if self.sw_list.interact(list_r, ev) != ListAction::None {
                    dirty = true;
                }
            }
            2 => {
                // Timer controls
                let py = body.y + 132;
                let cx = body.x + body.w / 2;
                let presets = [
                    (id::TM_P1, 60_000u64, Rect::new(cx - 248, py, 58, BUTTON_HEIGHT_COMPACT)),
                    (id::TM_P3, 180_000, Rect::new(cx - 184, py, 58, BUTTON_HEIGHT_COMPACT)),
                    (id::TM_P5, 300_000, Rect::new(cx - 120, py, 58, BUTTON_HEIGHT_COMPACT)),
                    (id::TM_P10, 600_000, Rect::new(cx - 56, py, 58, BUTTON_HEIGHT_COMPACT)),
                    (id::TM_SUB10S, 10_000, Rect::new(cx + 12, py, 60, BUTTON_HEIGHT_COMPACT)),
                    (id::TM_ADD10S, 10_000, Rect::new(cx + 78, py, 60, BUTTON_HEIGHT_COMPACT)),
                    (id::TM_ADD1M, 60_000, Rect::new(cx + 144, py, 60, BUTTON_HEIGHT_COMPACT)),
                ];
                for &(id, val, r) in &presets {
                    active_rects.push(r);
                    if self.ui.interact(id, r, ev) {
                        if id == id::TM_SUB10S {
                            self.tm_remain_ms = self.tm_remain_ms.saturating_sub(val);
                            self.tm_total_ms = self.tm_total_ms.max(self.tm_remain_ms);
                        } else if id == id::TM_ADD10S || id == id::TM_ADD1M {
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
                let r_tog = Rect::new(cx - 104, py + 48, 98, BUTTON_HEIGHT);
                let r_rst = Rect::new(cx + 6, py + 48, 98, BUTTON_HEIGHT);
                active_rects.extend_from_slice(&[r_tog, r_rst]);
                if self.ui.interact(id::TM_TOGGLE, r_tog, ev) {
                    if self.tm_remain_ms == 0 {
                        self.tm_remain_ms = self.tm_total_ms;
                    }
                    self.tm_running = !self.tm_running;
                    self.tm_last_ms = uptime_ms();
                    dirty = true;
                }
                if self.ui.interact(id::TM_RESET, r_rst, ev) {
                    self.tm_running = false;
                    self.tm_remain_ms = self.tm_total_ms;
                    dirty = true;
                }
            }
            3 => {
                // Alarms composer + rows
                let top = Rect::new(body.x + 12, body.y + 12, body.w - 24, 54);
                let r_hd = Rect::new(top.x + 12, top.y + 12, 30, BUTTON_HEIGHT_COMPACT);
                let r_hi = Rect::new(top.x + 78, top.y + 12, 30, BUTTON_HEIGHT_COMPACT);
                let r_md = Rect::new(top.x + 124, top.y + 12, 30, BUTTON_HEIGHT_COMPACT);
                let r_mi = Rect::new(top.x + 190, top.y + 12, 30, BUTTON_HEIGHT_COMPACT);
                let r_test = Rect::new(top.right() - 188, top.y + 12, 66, BUTTON_HEIGHT_COMPACT);
                let r_add = Rect::new(top.right() - 114, top.y + 11, 102, BUTTON_HEIGHT);
                active_rects.extend_from_slice(&[r_hd, r_hi, r_md, r_mi, r_test, r_add]);
                if self.ui.interact(id::AL_TEST, r_test, ev) {
                    Self::play_chime();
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
                if self.ui.interact(id::AL_M_DEC, r_md, ev) {
                    let step = if libartan_ui::shift_held() { 5 } else { 1 };
                    self.new_min = (self.new_min + 60 - step) % 60;
                    dirty = true;
                }
                if self.ui.interact(id::AL_M_INC, r_mi, ev) {
                    let step = if libartan_ui::shift_held() { 5 } else { 1 };
                    self.new_min = (self.new_min + step) % 60;
                    dirty = true;
                }
                if self.ui.interact(id::AL_ADD, r_add, ev) && self.alarms.len() < 8 {
                    self.alarms.push(AlarmEntry {
                        hour: self.new_hour,
                        minute: self.new_min,
                        enabled: true,
                        last_fired_day_min: 0,
                    });
                    self.save_alarms();
                    dirty = true;
                }

                let mut del_idx = None;
                let mut y = top.bottom() + 14;
                for i in 0..self.alarms.len() {
                    let row = Rect::new(body.x + 12, y, body.w - 24, TOGGLE_HEIGHT + 4);
                    let tog_r = Rect::new(row.x + 4, row.y + 2, row.w - 86, TOGGLE_HEIGHT);
                    let del_r = Rect::new(row.right() - 72, row.y + (row.h - BUTTON_HEIGHT_COMPACT) / 2, 64, BUTTON_HEIGHT_COMPACT);
                    active_rects.extend_from_slice(&[tog_r, del_r]);
                    if self.ui.interact(id::alarm_toggle(i), tog_r, ev) {
                        self.alarms[i].enabled = !self.alarms[i].enabled;
                        self.save_alarms();
                        dirty = true;
                    }
                    if self.ui.interact(id::alarm_del(i), del_r, ev) {
                        del_idx = Some(i);
                    }
                    y += TOGGLE_HEIGHT + 10;
                }
                if let Some(di) = del_idx {
                    self.alarms.remove(di);
                    self.save_alarms();
                    dirty = true;
                }
            }
            _ => {}
        }

        // Empty body area allows free-area window dragging!
        if self.drag.interact(win, body, ev, &active_rects, false) {
            let _ = self.ui.finish(ev);
            return true;
        }

        win.setCursor(if self.ui.hovered.is_some() {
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
                "{} {:02}:{:02}",
                title, self.now_dt.hour, self.now_dt.minute
            )
        }
    }
}
