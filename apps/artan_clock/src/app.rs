use alloc::format;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{datetime, notify, notify_tone, RtcDateTime};
use libartan_ui::{
    AppHandler, AppRouter, ArtanApp, ArtanWindow, Canvas, CsdState, DragRegionState, ListView,
    PointerEvent, Rect, Theme, UiState, ViewTree, WindowConfig, CSD_HEADER_H,
};

use crate::layouts::clock_layout::ClockLayout;
use crate::models::clock_model::{AlarmEntry, ClockTab};

pub(crate) struct ClockApp {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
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
    pub(crate) new_hour: u8,
    pub(crate) new_min: u8,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
    pub(crate) router: AppRouter<ClockTab>,
    pub(crate) tree: ViewTree,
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
            router: AppRouter::new(ClockTab::World),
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
        let tip = self.tray_tooltip();
        let _ = win.registerTrayIcon("clock", &tip);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
        self.rebuild_layout();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("clock.title", "Clock"));
        let tip = self.tray_tooltip();
        let _ = win.registerTrayIcon("clock", &tip);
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

    fn onTick(&mut self, win: &mut ArtanWindow, now_ms: u64) -> bool {
        let mut dirty = false;
        let mut tray_dirty = false;
        if let Some(dt) = datetime() {
            if dt.second != self.now_dt.second || dt.minute != self.now_dt.minute {
                if dt.minute != self.now_dt.minute {
                    tray_dirty = true;
                }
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
                            &self.loc.tr("clock.title", "Clock"),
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
                tray_dirty = true;
                Self::play_chime();
                let _ = notify(
                    &self.loc.tr("clock.title", "Clock"),
                    &self.loc.tr("clock.timer_done", "Countdown Timer Finished!"),
                    notify_tone::SUCCESS,
                );
            } else {
                let prev_s = self.tm_remain_ms / 1000;
                self.tm_remain_ms -= dt_ms;
                if self.tm_remain_ms / 1000 != prev_s {
                    tray_dirty = true;
                }
            }
            dirty = true;
        }
        if tray_dirty {
            let tip = self.tray_tooltip();
            let _ = win.registerTrayIcon("clock", &tip);
        }
        dirty
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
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
            width: 660,
            height: 470,
            min_width: 540,
            min_height: 380,
        },
        ClockApp::new(),
    )
}
