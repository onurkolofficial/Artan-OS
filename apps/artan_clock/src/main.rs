//! # Artan Clock (`clock.artapp`)
//!
//! World Clock (pure-integer analog dial + 6 cities), millisecond Lap Stopwatch,
//! Countdown Timer, and persistent Chime Alarms built on Artan UI CSD.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{
    audio_play_tone, create_dir, cursor_kind, datetime, notify, notify_tone, read_file_vec,
    uptime_ms, write_file, RtcDateTime,
};
use libartan_ui::{
    draw_button, draw_card, draw_icon, draw_progress_bar, draw_toggle, AppHandler, ArtanApp,
    ArtanWindow, ButtonVariant, Canvas, Color, CsdAction, CsdState, DragRegionState, IconId,
    ListAction, ListItem, ListView, PointerEvent, Rect, Theme, UiState, WidgetId, WindowConfig,
    BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H, TOGGLE_HEIGHT,
};

libartan::entry_point!(main);

const ALARMS_PATH: &str = "/Data/Apps/artan.clock/alarms.cfg";

const ID_SW_TOGGLE: WidgetId = 100;
const ID_SW_LAP: WidgetId = 101;
const ID_SW_RESET: WidgetId = 102;

const ID_TM_TOGGLE: WidgetId = 200;
const ID_TM_RESET: WidgetId = 201;
const ID_TM_P1: WidgetId = 202;
const ID_TM_P3: WidgetId = 203;
const ID_TM_P5: WidgetId = 204;
const ID_TM_P10: WidgetId = 205;
const ID_TM_ADD10S: WidgetId = 206;
const ID_TM_ADD1M: WidgetId = 207;
const ID_TM_SUB10S: WidgetId = 208;

const ID_AL_H_DEC: WidgetId = 300;
const ID_AL_H_INC: WidgetId = 301;
const ID_AL_M_DEC: WidgetId = 302;
const ID_AL_M_INC: WidgetId = 303;
const ID_AL_ADD: WidgetId = 304;
const ID_AL_TEST: WidgetId = 305;
const ID_AL_TOGGLE_BASE: WidgetId = 320;
const ID_AL_DEL_BASE: WidgetId = 360;

/// 60-step fixed-point (`* 1000`) `(sin, -cos)` table for clock hand endpoints (index 0 = 12 o'clock).
const DIAL_LUT: [(i32, i32); 60] = [
    (0, -1000), (105, -995), (208, -978), (309, -951), (407, -914), (500, -866),
    (588, -809), (669, -743), (743, -669), (809, -588), (866, -500), (914, -407),
    (951, -309), (978, -208), (995, -105), (1000, 0), (995, 105), (978, 208),
    (951, 309), (914, 407), (866, 500), (809, 588), (743, 669), (669, 743),
    (588, 809), (500, 866), (407, 914), (309, 951), (208, 978), (105, 995),
    (0, 1000), (-105, 995), (-208, 978), (-309, 951), (-407, 914), (-500, 866),
    (-588, 809), (-669, 743), (-743, 669), (-809, 588), (-866, 500), (-914, 407),
    (-951, 309), (-978, 208), (-995, 105), (-1000, 0), (-995, -105), (-978, -208),
    (-951, -309), (-914, -407), (-866, -500), (-809, -588), (-743, -669), (-669, -743),
    (-588, -809), (-500, -866), (-407, -914), (-309, -951), (-208, -978), (-105, -995),
];

const WORLD_CITIES: &[(&str, i32)] = &[
    ("Istanbul", 180),
    ("London", 0),
    ("Berlin", 60),
    ("New York", -300),
    ("Tokyo", 540),
    ("San Francisco", -480),
];

#[derive(Clone)]
struct AlarmEntry {
    hour: u8,
    minute: u8,
    enabled: bool,
    last_fired_day_min: u32,
}

struct ClockApp {
    loc: LocaleCatalog,
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    tab: usize,
    now_dt: RtcDateTime,
    // Stopwatch
    sw_running: bool,
    sw_accum_ms: u64,
    sw_start_ms: u64,
    sw_laps: Vec<(u64, u64)>,
    sw_list: ListView,
    // Timer
    tm_total_ms: u64,
    tm_remain_ms: u64,
    tm_running: bool,
    tm_last_ms: u64,
    // Alarms
    alarms: Vec<AlarmEntry>,
    new_hour: u8,
    new_min: u8,
    win_w: i32,
    win_h: i32,
}

impl ClockApp {
    fn new() -> Self {
        let now_dt = datetime().unwrap_or(RtcDateTime {
            year: 2026,
            month: 12,
            day: 20,
            hour: 12,
            minute: 0,
            second: 0,
            weekday: 7,
            tz_offset_mins: 180,
            _pad: 0,
        });
        let mut app = Self {
            loc: LocaleCatalog::for_current_app("artan.clock"),
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            tab: 0,
            now_dt,
            sw_running: false,
            sw_accum_ms: 0,
            sw_start_ms: 0,
            sw_laps: Vec::new(),
            sw_list: ListView::new().with_empty_text("Press Lap while running to record split times"),
            tm_total_ms: 60_000,
            tm_remain_ms: 60_000,
            tm_running: false,
            tm_last_ms: 0,
            alarms: Vec::new(),
            new_hour: (now_dt.hour + 1) % 24,
            new_min: 0,
            win_w: 660,
            win_h: 470,
        };
        app.load_alarms();
        app
    }

    fn load_alarms(&mut self) {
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

    fn save_alarms(&self) {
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

    fn sw_elapsed_ms(&self) -> u64 {
        if self.sw_running {
            self.sw_accum_ms + uptime_ms().saturating_sub(self.sw_start_ms)
        } else {
            self.sw_accum_ms
        }
    }

    fn fmt_ms(ms: u64) -> String {
        let mins = ms / 60_000;
        let secs = (ms / 1000) % 60;
        let cs = (ms / 10) % 100;
        format!("{:02}:{:02}.{:02}", mins, secs, cs)
    }

    fn sync_sw_list(&mut self) {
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

    fn play_chime() {
        let _ = audio_play_tone(880, 140);
        let _ = audio_play_tone(1174, 180);
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if let CsdAction::TabSelected(i) =
            self.csd.interact_tabs(win, &mut self.ui, ev, 4, false, false)
        {
            self.tab = i;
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
                if self.ui.interact(ID_SW_TOGGLE, r_tog, ev) {
                    if self.sw_running {
                        self.sw_accum_ms = self.sw_elapsed_ms();
                        self.sw_running = false;
                    } else {
                        self.sw_start_ms = uptime_ms();
                        self.sw_running = true;
                    }
                    dirty = true;
                }
                if self.ui.interact(ID_SW_LAP, r_lap, ev) && self.sw_running {
                    let tot = self.sw_elapsed_ms();
                    let prev = self.sw_laps.last().map(|x| x.0).unwrap_or(0);
                    self.sw_laps.push((tot, tot.saturating_sub(prev)));
                    self.sync_sw_list();
                    dirty = true;
                }
                if self.ui.interact(ID_SW_RESET, r_rst, ev) {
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
                    (ID_TM_P1, 60_000u64, Rect::new(cx - 248, py, 58, BUTTON_HEIGHT_COMPACT)),
                    (ID_TM_P3, 180_000, Rect::new(cx - 184, py, 58, BUTTON_HEIGHT_COMPACT)),
                    (ID_TM_P5, 300_000, Rect::new(cx - 120, py, 58, BUTTON_HEIGHT_COMPACT)),
                    (ID_TM_P10, 600_000, Rect::new(cx - 56, py, 58, BUTTON_HEIGHT_COMPACT)),
                    (ID_TM_SUB10S, 10_000, Rect::new(cx + 12, py, 60, BUTTON_HEIGHT_COMPACT)),
                    (ID_TM_ADD10S, 10_000, Rect::new(cx + 78, py, 60, BUTTON_HEIGHT_COMPACT)),
                    (ID_TM_ADD1M, 60_000, Rect::new(cx + 144, py, 60, BUTTON_HEIGHT_COMPACT)),
                ];
                for &(id, val, r) in &presets {
                    active_rects.push(r);
                    if self.ui.interact(id, r, ev) {
                        if id == ID_TM_SUB10S {
                            self.tm_remain_ms = self.tm_remain_ms.saturating_sub(val);
                            self.tm_total_ms = self.tm_total_ms.max(self.tm_remain_ms);
                        } else if id == ID_TM_ADD10S || id == ID_TM_ADD1M {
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
                if self.ui.interact(ID_TM_TOGGLE, r_tog, ev) {
                    if self.tm_remain_ms == 0 {
                        self.tm_remain_ms = self.tm_total_ms;
                    }
                    self.tm_running = !self.tm_running;
                    self.tm_last_ms = uptime_ms();
                    dirty = true;
                }
                if self.ui.interact(ID_TM_RESET, r_rst, ev) {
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
                if self.ui.interact(ID_AL_TEST, r_test, ev) {
                    Self::play_chime();
                    dirty = true;
                }
                if self.ui.interact(ID_AL_H_DEC, r_hd, ev) {
                    self.new_hour = (self.new_hour + 23) % 24;
                    dirty = true;
                }
                if self.ui.interact(ID_AL_H_INC, r_hi, ev) {
                    self.new_hour = (self.new_hour + 1) % 24;
                    dirty = true;
                }
                if self.ui.interact(ID_AL_M_DEC, r_md, ev) {
                    self.new_min = (self.new_min + 55) % 60;
                    dirty = true;
                }
                if self.ui.interact(ID_AL_M_INC, r_mi, ev) {
                    self.new_min = (self.new_min + 5) % 60;
                    dirty = true;
                }
                if self.ui.interact(ID_AL_ADD, r_add, ev) && self.alarms.len() < 8 {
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
                    if self.ui.interact(ID_AL_TOGGLE_BASE + i as WidgetId, tog_r, ev) {
                        self.alarms[i].enabled = !self.alarms[i].enabled;
                        self.save_alarms();
                        dirty = true;
                    }
                    if self.ui.interact(ID_AL_DEL_BASE + i as WidgetId, del_r, ev) {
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

    fn draw_analog_dial(&self, canvas: &mut Canvas<'_>, theme: &Theme, cx: i32, cy: i32, rad: i32) {
        canvas.fill_circle(
            cx,
            cy,
            rad,
            if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(152)
            } else {
                theme.bg.with_alpha(120)
            },
        );
        canvas.stroke_circle(
            cx,
            cy,
            rad,
            if theme.is_light {
                theme.border.with_alpha(135)
            } else {
                Color::rgba(255, 255, 255, 44)
            },
        );
        // 12 hour markers
        for h in 0..12 {
            let (sx, sy) = DIAL_LUT[h * 5];
            let x0 = cx + (sx * (rad - 10)) / 1000;
            let y0 = cy + (sy * (rad - 10)) / 1000;
            let x1 = cx + (sx * (rad - 3)) / 1000;
            let y1 = cy + (sy * (rad - 3)) / 1000;
            canvas.draw_line(
                x0,
                y0,
                x1,
                y1,
                if h % 3 == 0 { 2 } else { 1 },
                if h % 3 == 0 { theme.accent } else { theme.text_muted },
            );
        }

        // Hour hand
        let h_idx = (((self.now_dt.hour as usize % 12) * 5) + (self.now_dt.minute as usize / 12)) % 60;
        let (hx, hy) = DIAL_LUT[h_idx];
        canvas.draw_line(
            cx,
            cy,
            cx + (hx * (rad * 52 / 100)) / 1000,
            cy + (hy * (rad * 52 / 100)) / 1000,
            3,
            theme.text_primary,
        );

        // Minute hand
        let (mx, my) = DIAL_LUT[(self.now_dt.minute as usize) % 60];
        canvas.draw_line(
            cx,
            cy,
            cx + (mx * (rad * 74 / 100)) / 1000,
            cy + (my * (rad * 74 / 100)) / 1000,
            2,
            theme.text_primary,
        );

        // Second hand
        let (sx, sy) = DIAL_LUT[(self.now_dt.second as usize) % 60];
        canvas.draw_line(
            cx,
            cy,
            cx + (sx * (rad * 84 / 100)) / 1000,
            cy + (sy * (rad * 84 / 100)) / 1000,
            1,
            theme.accent,
        );
        canvas.fill_circle(cx, cy, 4, theme.accent);
    }
}

impl AppHandler for ClockApp {
    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("clock.title", "Artan Clock"));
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

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        if self.tab == 1 {
            let body = Rect::new(14, CSD_HEADER_H + 12, self.win_w - 28, self.win_h - CSD_HEADER_H - 24);
            let list_r = Rect::new(body.x + 14, body.y + 138, body.w - 28, (body.h - 150).max(80));
            return self.sw_list.on_scroll(list_r, delta_y);
        }
        false
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        let mut dirty = false;
        if let Some(dt) = datetime() {
            if dt.second != self.now_dt.second || dt.minute != self.now_dt.minute {
                self.now_dt = dt;
                if self.tab == 0 {
                    dirty = true;
                }
                // Check alarms once per minute
                let day_min = (dt.day as u32) * 1440 + (dt.hour as u32) * 60 + (dt.minute as u32);
                for a in &mut self.alarms {
                    if a.enabled
                        && a.hour == dt.hour
                        && a.minute == dt.minute
                        && a.last_fired_day_min != day_min
                    {
                        a.last_fired_day_min = day_min;
                        Self::play_chime();
                        let _ = notify(
                            &self.loc.tr("clock.title", "Artan Clock"),
                            &format!(
                                "{} {:02}:{:02}",
                                self.loc.tr("clock.alarm_ring", "Alarm Ringing!"),
                                a.hour,
                                a.minute
                            ),
                            notify_tone::WARNING,
                        );
                        dirty = true;
                    }
                }
            }
        }
        if self.sw_running {
            dirty = true;
        }
        if self.tm_running {
            let dt_ms = now_ms.saturating_sub(self.tm_last_ms);
            self.tm_last_ms = now_ms;
            if dt_ms >= self.tm_remain_ms {
                self.tm_remain_ms = 0;
                self.tm_running = false;
                Self::play_chime();
                let _ = notify(
                    &self.loc.tr("clock.title", "Artan Clock"),
                    &self.loc.tr("clock.timer_done", "Countdown Timer Finished!"),
                    notify_tone::SUCCESS,
                );
            } else {
                self.tm_remain_ms -= dt_ms;
            }
            dirty = true;
        }
        dirty
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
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
                draw_button(canvas, theme, &self.ui, ID_SW_TOGGLE, Rect::new(cx - 146, b_y, 92, 32), &l_tog, ButtonVariant::Primary, 1);
                draw_button(canvas, theme, &self.ui, ID_SW_LAP, Rect::new(cx - 46, b_y, 92, 32), &l_lap, ButtonVariant::Operator, 1);
                draw_button(canvas, theme, &self.ui, ID_SW_RESET, Rect::new(cx + 54, b_y, 92, 32), &l_rst, ButtonVariant::Standard, 1);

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
                draw_button(canvas, theme, &self.ui, ID_TM_P1, Rect::new(cx - 248, py, 58, BUTTON_HEIGHT_COMPACT), "1m", ButtonVariant::Subtle, 1);
                draw_button(canvas, theme, &self.ui, ID_TM_P3, Rect::new(cx - 184, py, 58, BUTTON_HEIGHT_COMPACT), "3m", ButtonVariant::Subtle, 1);
                draw_button(canvas, theme, &self.ui, ID_TM_P5, Rect::new(cx - 120, py, 58, BUTTON_HEIGHT_COMPACT), "5m", ButtonVariant::Subtle, 1);
                draw_button(canvas, theme, &self.ui, ID_TM_P10, Rect::new(cx - 56, py, 58, BUTTON_HEIGHT_COMPACT), "10m", ButtonVariant::Subtle, 1);
                draw_button(canvas, theme, &self.ui, ID_TM_SUB10S, Rect::new(cx + 12, py, 60, BUTTON_HEIGHT_COMPACT), "-10s", ButtonVariant::Standard, 1);
                draw_button(canvas, theme, &self.ui, ID_TM_ADD10S, Rect::new(cx + 78, py, 60, BUTTON_HEIGHT_COMPACT), "+10s", ButtonVariant::Standard, 1);
                draw_button(canvas, theme, &self.ui, ID_TM_ADD1M, Rect::new(cx + 144, py, 60, BUTTON_HEIGHT_COMPACT), "+1m", ButtonVariant::Standard, 1);

                let l_tog = if self.tm_running {
                    self.loc.tr("clock.pause", "Pause")
                } else {
                    self.loc.tr("clock.start", "Start")
                };
                let l_rst = self.loc.tr("clock.reset", "Reset");
                draw_button(canvas, theme, &self.ui, ID_TM_TOGGLE, Rect::new(cx - 104, py + 48, 98, BUTTON_HEIGHT), &l_tog, ButtonVariant::Primary, 1);
                draw_button(canvas, theme, &self.ui, ID_TM_RESET, Rect::new(cx + 6, py + 48, 98, BUTTON_HEIGHT), &l_rst, ButtonVariant::Standard, 1);
            }
            _ => {
                // Alarms
                draw_card(canvas, theme, body, 12);
                let top = Rect::new(body.x + 12, body.y + 12, body.w - 24, 54);
                canvas.fill_rounded_rect(top, 10, theme.bg.with_alpha(150));
                draw_button(canvas, theme, &self.ui, ID_AL_H_DEC, Rect::new(top.x + 12, top.y + 12, 30, BUTTON_HEIGHT_COMPACT), "-", ButtonVariant::Standard, 1);
                canvas.draw_text_centered(Rect::new(top.x + 42, top.y + 11, 34, 32), &format!("{:02}", self.new_hour), theme.text_primary, 1);
                draw_button(canvas, theme, &self.ui, ID_AL_H_INC, Rect::new(top.x + 78, top.y + 12, 30, BUTTON_HEIGHT_COMPACT), "+", ButtonVariant::Standard, 1);
                canvas.draw_text_centered(Rect::new(top.x + 108, top.y + 11, 14, 32), ":", theme.accent, 1);
                draw_button(canvas, theme, &self.ui, ID_AL_M_DEC, Rect::new(top.x + 124, top.y + 12, 30, BUTTON_HEIGHT_COMPACT), "-", ButtonVariant::Standard, 1);
                canvas.draw_text_centered(Rect::new(top.x + 154, top.y + 11, 34, 32), &format!("{:02}", self.new_min), theme.text_primary, 1);
                draw_button(canvas, theme, &self.ui, ID_AL_M_INC, Rect::new(top.x + 190, top.y + 12, 30, BUTTON_HEIGHT_COMPACT), "+", ButtonVariant::Standard, 1);
                let l_test = self.loc.tr("clock.test_chime", "Test");
                draw_button(canvas, theme, &self.ui, ID_AL_TEST, Rect::new(top.right() - 188, top.y + 12, 66, BUTTON_HEIGHT_COMPACT), &l_test, ButtonVariant::Standard, 1);
                let l_add = self.loc.tr("clock.add_alarm", "Add Alarm");
                draw_button(canvas, theme, &self.ui, ID_AL_ADD, Rect::new(top.right() - 114, top.y + 11, 102, BUTTON_HEIGHT), &l_add, ButtonVariant::Primary, 1);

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
                            ID_AL_TOGGLE_BASE + i as WidgetId,
                            Rect::new(row.x + 4, row.y + 2, row.w - 86, TOGGLE_HEIGHT),
                            &lbl,
                            a.enabled,
                        );
                        draw_button(
                            canvas,
                            theme,
                            &self.ui,
                            ID_AL_DEL_BASE + i as WidgetId,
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

fn main(_args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.clock");
    let title = loc.tr("clock.title", "Artan Clock");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.clock",
            title: &title,
            width: 660,
            height: 470,
            min_width: 540,
            min_height: 380,
        },
        ClockApp::new(),
    )
}
