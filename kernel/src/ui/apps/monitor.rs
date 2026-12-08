//! # Sistem Izleyici / System Monitor Application (`kernel/src/ui/apps/monitor.rs`)
//!
//! Real-time hardware & kernel telemetry dashboard implementing [`DesktopApp`].
//! Scales meter gauges and the live scheduler task table dynamically to any resized
//! or maximized window geometry.

#![allow(non_snake_case)]

use alloc::format;
use alloc::string::String;
use core::fmt::Write;

use crate::arch::syscall;
use crate::drivers::{ahci, timer};
use crate::framebuffer::RgbColor;
use crate::memory::{heap, pmm};
use crate::task;
use crate::ui::compositor::Compositor;
use crate::ui::effects;
use crate::ui::lifecycle::{AppContext, DesktopApp};
use crate::ui::panel;
use crate::ui::theme::{ArtanTheme, Rect};

/// Live `Sistem Izleyici` desktop application.
pub struct MonitorApp {
    instance_index: u32,
    last_sample_tick: u64,
    last_ctx_switches: u64,
    ctx_per_sec: u64,
}

impl MonitorApp {
    /// Creates a new `MonitorApp` instance.
    pub fn new(instance_index: u32) -> Self {
        Self {
            instance_index,
            last_sample_tick: 0,
            last_ctx_switches: 0,
            ctx_per_sec: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_meter_bar(
        comp: &mut Compositor,
        theme: &ArtanTheme,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        used: usize,
        total: usize,
        fill_color: RgbColor,
    ) {
        comp.fill_rounded_rect_alpha(x, y, w, h, 3, theme.canvas, 212);
        comp.stroke_rect(x, y, w, h, theme.border_inactive);
        let inner_w = (w - 4).max(0);
        let filled = (((used as u64) * (inner_w as u64)) / (total.max(1) as u64)) as i32;
        comp.fill_rounded_rect_alpha(
            x + 2,
            y + 2,
            filled.clamp(2, inner_w.max(2)),
            h - 4,
            2,
            fill_color,
            235,
        );
    }
}

impl DesktopApp for MonitorApp {
    fn app_id(&self) -> &'static str {
        "artan.monitor"
    }

    fn default_title(&self) -> &str {
        "Sistem Izleyici"
    }

    fn min_size(&self) -> (i32, i32) {
        (360, 246)
    }

    fn onCreate(&mut self, ctx: &mut AppContext) {
        if self.instance_index > 1 {
            ctx.set_title(format!("Sistem Izleyici #{}", self.instance_index));
        }
        self.last_sample_tick = timer::ticks();
        self.last_ctx_switches = task::stats().context_switches;
    }

    fn onTick(&mut self, _ctx: &mut AppContext, tick: u64) -> bool {
        let dt = tick.saturating_sub(self.last_sample_tick);
        if dt >= 100 {
            let now_ctx = task::stats().context_switches;
            self.ctx_per_sec = (now_ctx.saturating_sub(self.last_ctx_switches) * 100) / dt.max(1);
            self.last_ctx_switches = now_ctx;
            self.last_sample_tick = tick;
        }
        false
    }

    fn onRender(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        rect: Rect,
        _is_focused: bool,
        _tick: u64,
    ) {
        let x = rect.x;
        let y = rect.y;
        let w = rect.w;
        let h = rect.h;

        let p = pmm::stats();
        let hstat = heap::stats();
        let st = task::stats();
        let fx = effects::config();

        let used_mib = (p.used_frames * 4096) / (1024 * 1024);
        let total_mib = ((p.usable_frames * 4096) / (1024 * 1024)).max(1);
        let ram_label = format!("Fiziksel RAM: {} / {} MiB kullaniliyor", used_mib, total_mib);
        comp.draw_text_clipped(x + 4, y + 2, &ram_label, theme.text_primary, w - 8);
        Self::draw_meter_bar(
            comp,
            theme,
            x + 4,
            y + 22,
            w - 8,
            14,
            p.used_frames,
            p.usable_frames.max(1),
            theme.accent,
        );

        let heap_used_kib = hstat.used_bytes / 1024;
        let heap_tot_kib = (hstat.total_bytes / 1024).max(1);
        let heap_label = format!(
            "Cekirdek Heap: {} / {} KiB ({} aktif)",
            heap_used_kib, heap_tot_kib, hstat.active_allocations
        );
        comp.draw_text_clipped(x + 4, y + 44, &heap_label, theme.text_primary, w - 8);
        Self::draw_meter_bar(
            comp,
            theme,
            x + 4,
            y + 64,
            w - 8,
            14,
            hstat.used_bytes,
            hstat.total_bytes.max(1),
            theme.ok_green,
        );

        let io = ahci::io_stats();
        let pmode = panel::current_mode().label_tr();
        let stats_line = format!(
            "Panel:{} | Blur:{}px | Ctx:{} ({}/sn) | Sys:{} | DiskW:{}s",
            pmode,
            fx.blur_radius,
            st.context_switches,
            self.ctx_per_sec,
            syscall::total_syscalls(),
            io.sectors_written
        );
        comp.draw_text_clipped(x + 4, y + 88, &stats_line, theme.text_muted, w - 8);

        let box_y = y + 112;
        let box_h = (h - 116).max(68);
        comp.fill_rounded_rect_alpha(x + 4, box_y, w - 8, box_h, 4, theme.canvas, 206);
        comp.stroke_rect(x + 4, box_y, w - 8, box_h, theme.border_inactive);
        comp.draw_text_clipped(
            x + 12,
            box_y + 4,
            "PID  RING  GOREV            TIK     DURUM",
            theme.dir_cyan,
            w - 24,
        );

        let max_rows = ((box_h - 26) / 19).max(1) as usize;
        let tasks = task::snapshot_tasks();
        for (idx, t) in tasks.iter().take(max_rows).enumerate() {
            let st_str = match t.state {
                task::TaskState::Running => "Running",
                task::TaskState::Ready => "Ready",
                task::TaskState::Sleeping { .. } => "Sleeping",
                task::TaskState::Exited(_) => "Exited",
            };
            let mut row = String::new();
            let _ = write!(
                row,
                "{:02}   R{}    {:<15}  {:<6}  {}",
                t.pid, t.ring, t.name, t.cpu_ticks, st_str
            );
            comp.draw_text_clipped(
                x + 12,
                box_y + 24 + (idx as i32) * 19,
                &row,
                theme.text_primary,
                w - 24,
            );
        }
    }
}
