//! # Artan System Monitor — Standalone Ring 3 `.artapp` Application
//!
//! Displays live physical RAM, kernel heap, CPU/syscall telemetry, and a
//! scrollable `44px` [`ListView`] of running Ring 0 / Ring 3 tasks with
//! one-click Ring 3 process termination.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{get_sysinfo, getpid, kill_task, list_tasks, SystemInfoSnapshot};
use libartan_ui::{
    draw_button, draw_label, draw_progress_bar, AppHandler, ArtanApp, ArtanWindow, ButtonVariant,
    Canvas, Color, IconId, ListAction, ListItem, ListView, PointerEvent, Rect, TextAlign,
    TextTone, Theme, UiState, WidgetId, WindowConfig, BUTTON_HEIGHT,
};

libartan::entry_point!(run);

const ID_END_TASK: WidgetId = 10;

struct TaskRow {
    pid: u64,
    ring: String,
    ticks: String,
    state: String,
    name: String,
}

struct MonitorWindow {
    ui: UiState,
    loc: LocaleCatalog,
    snap: SystemInfoSnapshot,
    tasks: Vec<TaskRow>,
    task_list: ListView,
    selected_pid: Option<u64>,
    last_sample_ms: u64,
    prev_ctx: u64,
    ctx_per_sec: u64,
    status_msg: String,
    width: i32,
    height: i32,
}

impl MonitorWindow {
    fn new() -> Self {
        let mut s = Self {
            ui: UiState::new(),
            loc: LocaleCatalog::for_current_app("artan.monitor"),
            snap: SystemInfoSnapshot::default(),
            tasks: Vec::new(),
            task_list: ListView::new().with_empty_text("No active tasks"),
            selected_pid: None,
            last_sample_ms: 0,
            prev_ctx: 0,
            ctx_per_sec: 0,
            status_msg: String::new(),
            width: 520,
            height: 460,
        };
        s.refresh(libartan::uptime_ms());
        s
    }

    fn sync_list_items(&mut self, theme: &Theme) {
        let items: Vec<ListItem> = self
            .tasks
            .iter()
            .map(|t| {
                let is_r3 = t.ring == "R3";
                let icon = if is_r3 { IconId::Terminal } else { IconId::Cpu };
                let ring_lbl = if is_r3 { "Ring 3 App" } else { "Ring 0 Kernel" };
                let sub = format!("PID {:02}  |  {}", t.pid, ring_lbl);
                let badge = format!("{} ticks  |  {}", t.ticks, t.state);
                let item = ListItem::new(t.name.clone(), badge)
                    .with_subtitle(sub)
                    .with_icon(icon);
                if is_r3 {
                    item.with_title_color(theme.ok_green)
                } else {
                    item
                }
            })
            .collect();
        self.task_list.set_items(items);
        if let Some(pid) = self.selected_pid {
            self.task_list.selected = self.tasks.iter().position(|t| t.pid == pid);
        } else {
            self.task_list.selected = None;
        }
    }

    fn refresh(&mut self, now_ms: u64) {
        if let Some(sn) = get_sysinfo() {
            let dt = now_ms.saturating_sub(self.last_sample_ms);
            if self.last_sample_ms > 0 && dt >= 250 {
                let dc = sn.context_switches.saturating_sub(self.prev_ctx);
                self.ctx_per_sec = (dc * 1000) / dt.max(1);
            }
            self.prev_ctx = sn.context_switches;
            self.last_sample_ms = now_ms;
            self.snap = sn;
        }

        self.tasks.clear();
        let raw = list_tasks();
        for line in raw.lines() {
            let mut parts = line.split('|');
            if let (Some(pid_s), Some(ring), Some(ticks), Some(state), Some(name)) = (
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
                parts.next(),
            ) {
                if let Ok(pid) = pid_s.trim().parse::<u64>() {
                    self.tasks.push(TaskRow {
                        pid,
                        ring: String::from(ring),
                        ticks: String::from(ticks),
                        state: String::from(state),
                        name: String::from(name),
                    });
                }
            }
        }
        let theme = libartan_ui::current_theme();
        self.sync_list_items(&theme);
    }

    fn list_rect(&self) -> Rect {
        Rect::new(10, 108, (self.width - 20).max(200), (self.height - 156).max(88))
    }

    fn end_btn_rect(&self) -> Rect {
        Rect::new(self.width - 156, self.height - 40, 146, BUTTON_HEIGHT)
    }

    fn select_idx(&mut self, idx: usize) {
        if let Some(t) = self.tasks.get(idx) {
            self.selected_pid = Some(t.pid);
            self.status_msg = format!("Selected PID {} ({})", t.pid, t.name);
        }
    }

    fn dispatch_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;

        let list_r = self.list_rect();
        match self.task_list.interact(list_r, ev) {
            ListAction::Selected(idx) | ListAction::Activated(idx) => {
                self.select_idx(idx);
                acted = true;
            }
            ListAction::Redraw => acted = true,
            _ => {}
        }

        if self.ui.interact(ID_END_TASK, self.end_btn_rect(), ev) {
            if let Some(pid) = self.selected_pid {
                if pid == getpid() {
                    self.status_msg = String::from("Cannot terminate self");
                } else if kill_task(pid) {
                    self.status_msg = format!("Terminated PID {}", pid);
                    self.selected_pid = None;
                    self.refresh(libartan::uptime_ms());
                } else {
                    self.status_msg = format!("PID {} is protected (Ring 0)", pid);
                }
                acted = true;
            }
        }

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for MonitorWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        win.setTitle(&self.loc.tr("monitor.title", "System Monitor"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("monitor.title", "System Monitor"));
    }

    fn onThemeChanged(&mut self, _win: &mut ArtanWindow) {
        let theme = libartan_ui::current_theme();
        self.sync_list_items(&theme);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, uptime_ms: u64) -> bool {
        if uptime_ms.saturating_sub(self.last_sample_ms) >= 500 || self.tasks.is_empty() {
            self.refresh(uptime_ms);
            return true;
        }
        false
    }

    fn onMouseMove(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.dispatch_pointer(PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        let r = self.list_rect();
        self.task_list.on_scroll(r, delta_y)
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        let r = self.list_rect();
        if let libartan_ui::WidgetEvent::Selected(idx) = self.task_list.handle_key(r, ch) {
            self.select_idx(idx);
            return true;
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();

        let ram_used_mib = self.snap.used_ram_kib / 1024;
        let ram_tot_mib = (self.snap.total_ram_kib / 1024).max(1);
        let ram_pct = ((self.snap.used_ram_kib * 100) / self.snap.total_ram_kib.max(1)).min(100) as u8;

        let ram_used_s = format!("{}", ram_used_mib);
        let ram_tot_s = format!("{}", ram_tot_mib);
        let ram_pct_s = format!("{}", ram_pct);
        let ram_lbl = self.loc.tr_fmt(
            "monitor.ram_usage",
            "Physical RAM : {used} / {total} MiB ({pct}%)",
            &[("used", &ram_used_s), ("total", &ram_tot_s), ("pct", &ram_pct_s)],
        );
        draw_label(canvas, theme, Rect::new(12, 4, w - 24, 18), &ram_lbl, TextTone::Primary, TextAlign::Left);
        draw_progress_bar(canvas, theme, Rect::new(12, 24, w - 24, 12), ram_pct, theme.accent);

        let heap_pct =
            ((self.snap.heap_used_kib * 100) / self.snap.heap_total_kib.max(1)).min(100) as u8;
        let hu_s = format!("{}", self.snap.heap_used_kib);
        let ht_s = format!("{}", self.snap.heap_total_kib);
        let ha_s = format!("{}", self.snap.heap_allocs);
        let heap_lbl = self.loc.tr_fmt(
            "monitor.heap_usage",
            "Kernel Heap  : {used} / {total} KiB ({allocs} allocs)",
            &[("used", &hu_s), ("total", &ht_s), ("allocs", &ha_s)],
        );
        draw_label(canvas, theme, Rect::new(12, 41, w - 24, 18), &heap_lbl, TextTone::Primary, TextAlign::Left);
        draw_progress_bar(
            canvas,
            theme,
            Rect::new(12, 61, w - 24, 12),
            heap_pct,
            theme.ok_green,
        );

        let stats_lbl = format!(
            "CPU:{}c  |  Ctx:{}/s  |  Sys:{}  |  DiskW:{}  |  Tasks:{}",
            self.snap.cpu_cores, self.ctx_per_sec, self.snap.syscall_count, self.snap.disk_writes, self.tasks.len()
        );
        draw_label(canvas, theme, Rect::new(12, 82, w - 24, 18), &stats_lbl, TextTone::Muted, TextAlign::Left);

        // Unified Artan UI 44px ListView for active processes
        let list_r = self.list_rect();
        self.task_list.draw(canvas, theme, list_r, true);

        let msg = if self.status_msg.is_empty() {
            "Select a Ring 3 process to terminate"
        } else {
            &self.status_msg
        };
        draw_label(
            canvas,
            theme,
            Rect::new(12, h - 36, (w - 178).max(120), 24),
            msg,
            TextTone::Muted,
            TextAlign::Left,
        );
        let kill_lbl = self.loc.tr("monitor.kill_btn", "End Task");
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_END_TASK,
            self.end_btn_rect(),
            &kill_lbl,
            ButtonVariant::Danger,
            1,
        );
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.monitor",
            title: "System Monitor",
            width: 520,
            height: 460,
            min_width: 400,
            min_height: 320,
        },
        MonitorWindow::new(),
    )
}
