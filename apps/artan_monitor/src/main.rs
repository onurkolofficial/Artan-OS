//! # Artan System Monitor — Standalone Ring 3 `.artapp` Application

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
    draw_button, draw_card, draw_progress_bar, AppHandler, ArtanApp, ArtanWindow, ButtonVariant,
    Canvas, Color, PointerEvent, Rect, Theme, UiState, WidgetId, WindowConfig,
};

libartan::entry_point!(run);

const ID_END_TASK: WidgetId = 10;
const ID_ROW_BASE: WidgetId = 100;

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
    selected_pid: Option<u64>,
    last_sample_ms: u64,
    last_ctx: u64,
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
            selected_pid: None,
            last_sample_ms: 0,
            last_ctx: 0,
            ctx_per_sec: 0,
            status_msg: String::new(),
            width: 460,
            height: 296,
        };
        s.refresh(0);
        s
    }

    fn refresh(&mut self, now_ms: u64) {
        if let Some(info) = get_sysinfo() {
            let dt = now_ms.saturating_sub(self.last_sample_ms);
            if dt >= 900 && self.last_sample_ms > 0 {
                let dc = info.context_switches.saturating_sub(self.last_ctx);
                self.ctx_per_sec = (dc * 1000) / dt.max(1);
                self.last_ctx = info.context_switches;
                self.last_sample_ms = now_ms;
            } else if self.last_sample_ms == 0 {
                self.last_ctx = info.context_switches;
                self.last_sample_ms = now_ms;
            }
            self.snap = info;
        }

        let raw = list_tasks();
        self.tasks.clear();
        for line in raw.lines() {
            let mut it = line.split('|');
            if let (Some(pid_s), Some(ring), Some(ticks), Some(state), Some(name)) =
                (it.next(), it.next(), it.next(), it.next(), it.next())
            {
                if let Ok(pid) = pid_s.parse::<u64>() {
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
    }

    fn table_rect(&self) -> Rect {
        Rect::new(8, 102, (self.width - 16).max(200), (self.height - 134).max(76))
    }

    fn end_btn_rect(&self) -> Rect {
        Rect::new(self.width - 102, self.height - 28, 94, 22)
    }

    fn dispatch_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;

        let tbl = self.table_rect();
        let max_rows = ((tbl.h - 22) / 17).max(0) as usize;
        for (i, t) in self.tasks.iter().take(max_rows).enumerate() {
            let r = Rect::new(tbl.x + 4, tbl.y + 20 + (i as i32) * 17, tbl.w - 8, 16);
            if self.ui.interact(ID_ROW_BASE + i as WidgetId, r, ev) {
                self.selected_pid = Some(t.pid);
                self.status_msg = format!("Selected PID {} ({})", t.pid, t.name);
                acted = true;
            }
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
        win.setTitle(&self.loc.tr("monitor.title", "System Monitor"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("monitor.title", "System Monitor"));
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
        canvas.draw_text(10, 4, &ram_lbl, theme.text_primary, w - 20);
        draw_progress_bar(canvas, theme, Rect::new(10, 22, w - 20, 12), ram_pct, theme.accent);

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
        canvas.draw_text(10, 39, &heap_lbl, theme.text_primary, w - 20);
        draw_progress_bar(
            canvas,
            theme,
            Rect::new(10, 57, w - 20, 12),
            heap_pct,
            theme.ok_green,
        );

        let stats_lbl = format!(
            "CPU:{}c | Ctx:{}/s | Sys:{} | DiskW:{}",
            self.snap.cpu_cores, self.ctx_per_sec, self.snap.syscall_count, self.snap.disk_writes
        );
        canvas.draw_text(10, 77, &stats_lbl, theme.text_muted, w - 20);

        let tbl = self.table_rect();
        draw_card(canvas, theme, tbl, 8);
        canvas.draw_text(tbl.x + 8, tbl.y + 3, "PID  RING  TASK", theme.accent, tbl.w - 130);
        canvas.draw_text_right(
            Rect::new(tbl.x, tbl.y + 3, tbl.w, 16),
            "TICKS   STATE",
            theme.accent,
            1,
            8,
        );

        let max_rows = ((tbl.h - 22) / 17).max(0) as usize;
        for (i, t) in self.tasks.iter().take(max_rows).enumerate() {
            let r = Rect::new(tbl.x + 4, tbl.y + 20 + (i as i32) * 17, tbl.w - 8, 16);
            let is_sel = self.selected_pid == Some(t.pid);
            let is_hov = self.ui.is_hovered(ID_ROW_BASE + i as WidgetId);
            if is_sel {
                canvas.fill_rounded_rect(r, 4, theme.accent.with_alpha(64));
                canvas.stroke_rounded_rect(r, 4, theme.accent.with_alpha(190));
            } else if is_hov {
                canvas.fill_rounded_rect(r, 4, theme.surface_alt.with_alpha(165));
            }
            let left_txt = format!("{:02}   {}   {}", t.pid, t.ring, t.name);
            let right_txt = format!("{}  {}", t.ticks, t.state);
            let col = if t.ring == "R3" {
                theme.ok_green
            } else {
                theme.text_primary
            };
            canvas.draw_text(r.x + 4, r.y, &left_txt, col, r.w - 120);
            canvas.draw_text_right(r, &right_txt, theme.text_muted, 1, 4);
        }

        let msg = if self.status_msg.is_empty() {
            "Select Ring 3 task"
        } else {
            &self.status_msg
        };
        canvas.draw_text(10, h - 24, msg, theme.text_muted, w - 120);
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
            width: 460,
            height: 296,
            min_width: 360,
            min_height: 240,
        },
        MonitorWindow::new(),
    )
}
