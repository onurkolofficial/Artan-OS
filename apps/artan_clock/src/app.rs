use alloc::format;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan::{datetime, notify, notify_tone, RtcDateTime};
use libartan_ui::{
    ctrl_held, keys, AppHandler, AppRouter, ArtanApp, ArtanWindow, Canvas, CsdState,
    DragRegionState, ListView, NumberInput, PointerEvent, Rect, ScrollState, Theme, UiState,
    ViewTree, WindowConfig,
};

use crate::id;
use crate::layouts::clock_layout::ClockLayout;
use crate::models::clock_model::{AlarmEntry, ClockPrefs, ClockSettingsCat, ClockTab};
use crate::views::settings_view;

pub(crate) struct ClockApp {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) settings_store: AppSettings,
    pub(crate) prefs: ClockPrefs,
    pub(crate) settings_open: bool,
    pub(crate) settings_cat: ClockSettingsCat,
    pub(crate) settings_scroll: ScrollState,
    pub(crate) num_timer_mins: NumberInput,
    pub(crate) num_alarm_step: NumberInput,
    pub(crate) tab: usize,
    pub(crate) now_dt: RtcDateTime,
    // Stopwatch
    pub(crate) sw_running: bool,
    pub(crate) sw_accum_ms: u64,
    pub(crate) sw_start_ms: u64,
    pub(crate) sw_laps: Vec<(u64, u64)>,
    pub(crate) sw_list: ListView,
    // Timer
    pub(crate) tm_total_ms: u64,
    pub(crate) tm_remain_ms: u64,
    pub(crate) tm_running: bool,
    pub(crate) tm_last_ms: u64,
    // Alarms
    pub(crate) alarms: Vec<AlarmEntry>,
    pub(crate) alarms_scroll: ScrollState,
    pub(crate) new_hour: u8,
    pub(crate) new_min: u8,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
    pub(crate) router: AppRouter<ClockTab>,
    pub(crate) tree: ViewTree,
}

impl ClockApp {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.clock");
        let settings_store = AppSettings::load("artan.clock");
        let prefs = ClockPrefs::load(&settings_store);
        let now_dt = datetime().unwrap_or(RtcDateTime {
            year: 2026,
            month: 12,
            day: 31,
            hour: 12,
            minute: 0,
            second: 0,
            weekday: 4,
            tz_offset_mins: 180,
            _pad: 0,
        });
        let init_tab = prefs.default_tab.min(3);
        let init_tm_ms = (prefs.default_timer_mins.clamp(1, 120) as u64) * 60_000;
        let num_timer_mins = NumberInput::new(prefs.default_timer_mins, 1, 120)
            .with_step(1)
            .with_suffix("m");
        let num_alarm_step = NumberInput::new(prefs.alarm_min_step, 1, 15)
            .with_step(1)
            .with_suffix("m");
        let empty_laps = loc.tr(
            "clock.no_laps",
            "Press Lap while running to record split times.",
        );

        let mut app = Self {
            loc,
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            settings_store,
            prefs,
            settings_open: false,
            settings_cat: ClockSettingsCat::Display,
            settings_scroll: ScrollState::new(),
            num_timer_mins,
            num_alarm_step,
            tab: init_tab,
            now_dt,
            sw_running: false,
            sw_accum_ms: 0,
            sw_start_ms: 0,
            sw_laps: Vec::new(),
            sw_list: ListView::new().with_empty_text(&empty_laps),
            tm_total_ms: init_tm_ms,
            tm_remain_ms: init_tm_ms,
            tm_running: false,
            tm_last_ms: 0,
            alarms: Vec::new(),
            alarms_scroll: ScrollState::new(),
            new_hour: (now_dt.hour + 1) % 24,
            new_min: 0,
            win_w: 780,
            win_h: 520,
            router: AppRouter::new(ClockTab::from_index(init_tab)),
            tree: ViewTree::new(),
        };
        app.load_alarms();
        app
    }

    pub(crate) fn rebuild_layout(&mut self) {
        ClockLayout::build(&mut self.tree, self.win_w, self.win_h);
    }
}

impl AppHandler for ClockApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        self.rebuild_layout();
        win.setTitle(&self.loc.tr("clock.title", "Clock"));
        self.sync_tray(win);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
        self.rebuild_layout();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("clock.title", "Clock"));
        self.sync_tray(win);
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

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        if self.settings_open {
            let area = self.settings_area();
            let (dirty, changed) = settings_view::scroll_settings_wheel(
                area,
                self.settings_cat,
                &mut self.prefs,
                &mut self.num_timer_mins,
                &mut self.num_alarm_step,
                &mut self.settings_scroll,
                x,
                y,
                delta_y,
            );
            if changed {
                self.save_prefs();
            }
            return dirty;
        }
        let body = self.tree.rectOf(id::CONTENT);
        if self.tab == 1 {
            let list_r = Rect::new(
                body.x + 14,
                body.y + 138,
                body.w - 28,
                (body.h - 150).max(80),
            );
            return self.sw_list.on_scroll(list_r, delta_y);
        }
        if self.tab == 3 && body.contains(x, y) {
            return self.alarms_scroll.scroll_wheel(delta_y, 38);
        }
        false
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if ctrl_held() && ch == ',' {
            self.toggle_settings();
            return true;
        }
        if self.settings_open {
            if ch == keys::ESC {
                self.toggle_settings();
                return true;
            }
            let (consumed, changed) = settings_view::handle_settings_key(
                &mut self.prefs,
                self.settings_cat,
                &mut self.num_timer_mins,
                &mut self.num_alarm_step,
                ch,
            );
            if changed {
                self.save_prefs();
            }
            return consumed;
        }

        match ch {
            '1' => {
                self.set_tab(0);
                true
            }
            '2' => {
                self.set_tab(1);
                true
            }
            '3' => {
                self.set_tab(2);
                true
            }
            '4' => {
                self.set_tab(3);
                true
            }
            ' ' => {
                if self.tab == 1 {
                    self.toggle_sw();
                    return true;
                }
                if self.tab == 2 {
                    self.toggle_timer();
                    return true;
                }
                false
            }
            'l' | 'L' if self.tab == 1 && self.sw_running => {
                self.record_lap();
                true
            }
            _ => false,
        }
    }

    fn onTick(&mut self, win: &mut ArtanWindow, now_ms: u64) -> bool {
        let mut dirty = false;
        let mut tray_dirty = false;
        if let Some(dt) = datetime() {
            if dt.second != self.now_dt.second || dt.minute != self.now_dt.minute {
                if dt.minute != self.now_dt.minute {
                    tray_dirty = true;
                }
                self.now_dt = dt;
                if !self.settings_open && (self.tab == 0 || self.prefs.show_seconds) {
                    dirty = true;
                }
                let day_min =
                    (dt.day as u32) * 1440 + (dt.hour as u32) * 60 + (dt.minute as u32);
                let mut fired: Vec<(u8, u8)> = Vec::new();
                for a in &mut self.alarms {
                    if a.enabled
                        && a.hour == dt.hour
                        && a.minute == dt.minute
                        && a.last_fired_day_min != day_min
                    {
                        a.last_fired_day_min = day_min;
                        fired.push((a.hour, a.minute));
                    }
                }
                for (h, m) in fired {
                    if self.prefs.play_chime {
                        self.play_chime();
                    }
                    if self.prefs.desktop_notify {
                        let _ = notify(
                            &self.loc.tr("clock.title", "Clock"),
                            &format!(
                                "{} {}",
                                self.loc.tr("clock.alarm_ring", "Alarm Ringing!"),
                                self.format_hm(h, m)
                            ),
                            notify_tone::WARNING,
                        );
                    }
                    dirty = true;
                }
            }
        }
        if self.sw_running && !self.settings_open {
            dirty = true;
        }
        if self.tm_running {
            let dt_ms = now_ms.saturating_sub(self.tm_last_ms);
            self.tm_last_ms = now_ms;
            if dt_ms >= self.tm_remain_ms {
                self.tm_remain_ms = 0;
                self.tm_running = false;
                tray_dirty = true;
                if self.prefs.play_chime {
                    self.play_chime();
                }
                if self.prefs.desktop_notify {
                    let _ = notify(
                        &self.loc.tr("clock.title", "Clock"),
                        &self.loc.tr("clock.timer_done", "Countdown Timer Finished!"),
                        notify_tone::SUCCESS,
                    );
                }
            } else {
                let prev_s = self.tm_remain_ms / 1000;
                self.tm_remain_ms -= dt_ms;
                if self.tm_remain_ms / 1000 != prev_s {
                    tray_dirty = true;
                }
            }
            dirty = true;
        }
        if tray_dirty && self.prefs.show_tray_icon {
            let tip = self.tray_tooltip();
            let _ = win.registerTrayIcon("clock", &tip);
        }
        dirty
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.rebuild_layout();
        self.render_main(canvas, theme);
    }
}

pub fn run(_args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.clock");
    let title = loc.tr("clock.title", "Clock");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.clock",
            title: &title,
            width: 780,
            height: 520,
            min_width: 640,
            min_height: 440,
        },
        ClockApp::new(),
    )
}
