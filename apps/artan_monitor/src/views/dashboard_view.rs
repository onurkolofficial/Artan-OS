//! # System Monitor 2x2 Real-Time Telemetry Dashboard View (`src/views/dashboard_view.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{draw_card, draw_icon, Canvas, Color, IconId, Rect, Theme};

use crate::app::MonitorWindow;
use crate::data::system_store::{format_ram_pair, format_tenths_pct};
use crate::id;
use crate::models::monitor_model::HIST_LEN;

impl MonitorWindow {
    #[allow(clippy::too_many_arguments)]
    fn draw_telemetry_card(
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        rect: Rect,
        icon: IconId,
        title: &str,
        subtitle: &str,
        big_value: &str,
        samples_tenths: &[u16],
        peak_pct: u16,
        accent: Color,
        show_grid: bool,
        footer_cols: [(&str, String); 3],
    ) {
        draw_card(canvas, theme, rect, 12);
        canvas.stroke_rounded_rect(
            rect,
            12,
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );

        let ic_box = Rect::new(rect.x + 14, rect.y + 14, 34, 34);
        canvas.fill_rounded_rect(ic_box, 10, accent.with_alpha(44));
        canvas.stroke_rounded_rect(ic_box, 10, accent.with_alpha(96));
        let mut ic_theme = *theme;
        ic_theme.accent = accent;
        draw_icon(canvas, &ic_theme, icon, ic_box.x + 8, ic_box.y + 8, 18, 255);

        let val_w = (Canvas::measure_text(big_value, 2) + 8).min(126);
        let tx = ic_box.right() + 10;
        let max_tw = (rect.right() - 16 - val_w - tx).max(60);
        canvas.draw_text(tx, rect.y + 13, title, theme.text_primary, max_tw);
        canvas.draw_text_px(tx, rect.y + 33, subtitle, theme.text_muted, 12, max_tw);

        let vx = rect.right() - 14 - Canvas::measure_text(big_value, 2);
        canvas.draw_text_scaled(vx.max(tx + 4), rect.y + 16, big_value, accent, 2, val_w);

        let plot_y = rect.y + 58;
        let footer_h = 46;
        let plot_h = (rect.bottom() - footer_h - plot_y - 6).max(60);
        let plot = Rect::new(rect.x + 14, plot_y, (rect.w - 28).max(80), plot_h);
        canvas.fill_rounded_rect(
            plot,
            9,
            if theme.is_light {
                Color::rgb(236, 242, 250).with_alpha(185)
            } else {
                Color::rgba(8, 12, 22, 165)
            },
        );
        canvas.stroke_rounded_rect(
            plot,
            9,
            if theme.is_light {
                theme.border.with_alpha(64)
            } else {
                Color::rgba(255, 255, 255, 16)
            },
        );

        if show_grid {
            let grid_col = if theme.is_light {
                Color::rgba(0, 0, 0, 18)
            } else {
                Color::rgba(255, 255, 255, 16)
            };
            let mid_y = plot.y + plot.h / 2;
            canvas.fill_rect(Rect::new(plot.x + 6, mid_y, plot.w - 12, 1), grid_col);

            canvas.draw_text_px(plot.x + 8, plot.y + 6, "100%", theme.text_muted, 11, 36);
            canvas.draw_text_px(plot.x + 8, mid_y - 6, "50%", theme.text_muted, 11, 36);
            canvas.draw_text_px(plot.x + 8, plot.bottom() - 16, "0%", theme.text_muted, 11, 36);
        }

        let peak_lbl = format!("60s Peak: {}%", peak_pct);
        let pw = Canvas::measure_text_px(&peak_lbl, 11);
        canvas.draw_text_px(
            plot.right() - 8 - pw,
            plot.y + 6,
            &peak_lbl,
            theme.text_muted,
            11,
            pw + 4,
        );

        if !samples_tenths.is_empty() {
            let gx0 = plot.x + 36;
            let gw = (plot.w - 44).max(20);
            let gy_top = plot.y + 18;
            let gh = (plot.h - 26).max(20);
            let base_y = gy_top + gh;
            let count = samples_tenths.len();
            let start_slot = HIST_LEN.saturating_sub(count);
            let mut pts: Vec<(i32, i32)> = Vec::with_capacity(count);

            for (i, &val_t) in samples_tenths.iter().enumerate() {
                let slot = start_slot + i;
                let px = gx0 + ((slot as i64 * gw as i64) / (HIST_LEN - 1) as i64) as i32;
                let clamped = (val_t as i64).min(1000);
                let py = base_y - ((gh as i64 * clamped) / 1000) as i32;
                pts.push((px, py));
            }

            // Seamless column-by-column linearly interpolated vertical gradient area fill (zero 1px gaps)
            let top_a: i32 = if theme.is_light { 48 } else { 64 };
            let bot_a: i32 = 6;
            let fill_col_grad = |canvas: &mut Canvas<'_>, cx: i32, cy: i32| {
                let bh = (base_y - cy).max(0);
                if bh <= 0 {
                    return;
                }
                let bands = 4.min(bh);
                for b in 0..bands {
                    let y0 = cy + (bh * b) / bands;
                    let y1 = cy + (bh * (b + 1)) / bands;
                    let seg_h = (y1 - y0).max(1);
                    let a = (top_a - ((top_a - bot_a) * b) / bands.max(1)).clamp(bot_a, top_a) as u8;
                    canvas.fill_rect(Rect::new(cx, y0, 1, seg_h), accent.with_alpha(a));
                }
            };

            if pts.len() == 1 {
                fill_col_grad(canvas, pts[0].0, pts[0].1);
            } else {
                for seg in pts.windows(2) {
                    let (x0, y0) = seg[0];
                    let (x1, y1) = seg[1];
                    let span = (x1 - x0).max(1);
                    for cx in x0..x1 {
                        let cy = y0 + ((y1 - y0) * (cx - x0)) / span;
                        fill_col_grad(canvas, cx, cy);
                    }
                }
                if let Some(&(ex, ey)) = pts.last() {
                    fill_col_grad(canvas, ex, ey);
                }
                // Crisp SDF anti-aliased curve stroke on top of the gradient fill
                for seg in pts.windows(2) {
                    canvas.draw_line(seg[0].0, seg[0].1, seg[1].0, seg[1].1, 2, accent);
                }
            }

            if let Some(&(ex, ey)) = pts.last() {
                canvas.fill_circle(ex, ey, 6, accent.with_alpha(64));
                canvas.fill_circle(ex, ey, 3, accent);
                canvas.fill_circle(ex, ey, 1, Color::rgb(255, 255, 255));
            }
        }

        let fy = rect.bottom() - footer_h + 6;
        let col_w = ((rect.w - 28) / 3).max(60);
        for (i, (k, v)) in footer_cols.iter().enumerate() {
            let fx = rect.x + 14 + (i as i32) * col_w;
            canvas.draw_text_px(fx, fy, k, theme.text_muted, 11, col_w - 6);
            canvas.draw_text_px(fx, fy + 16, v, theme.text_primary, 13, col_w - 6);
        }
    }

    pub(crate) fn draw_system_dashboard(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let c = self.tree.rectOf(id::CONTENT);
        let pad = 16;
        let gap = 12;
        let cw = ((c.w - pad * 2 - gap) / 2).max(200);
        let ch = ((c.h - pad * 2 - gap) / 2).max(180);
        let x0 = c.x + pad;
        let x1 = x0 + cw + gap;
        let y0 = c.y + pad;
        let y1 = y0 + ch + gap;

        let n = self.hist_count;
        let up_s = self.snap.uptime_ms / 1000;
        let up_str = format!("{:02}:{:02}:{:02}", up_s / 3600, (up_s % 3600) / 60, up_s % 60);

        let show_grid = self.prefs.show_chart_grid;
        let cpu_peak = self.cpu_hist[..n].iter().copied().max().unwrap_or(0) / 10;
        Self::draw_telemetry_card(
            canvas,
            theme,
            Rect::new(x0, y0, cw, ch),
            IconId::Cpu,
            &self.loc.tr("monitor.card.cpu", "CPU"),
            &self.hw.cpu_brand,
            &format_tenths_pct(self.cpu_tenths),
            &self.cpu_hist[..n],
            cpu_peak,
            Color::rgb(56, 189, 248),
            show_grid,
            [
                ("Processes", format!("{}", self.tasks.len())),
                ("Cores", format!("{} SMP", self.snap.cpu_cores)),
                ("Uptime", up_str),
            ],
        );

        let ram_peak = self.ram_hist[..n].iter().copied().max().unwrap_or(0) / 10;
        let used_mb = self.snap.used_ram_kib / 1024;
        let avail_mb = self.snap.total_ram_kib.saturating_sub(self.snap.used_ram_kib) / 1024;
        Self::draw_telemetry_card(
            canvas,
            theme,
            Rect::new(x1, y0, cw, ch),
            IconId::Sliders,
            &self.loc.tr("monitor.card.memory", "Memory"),
            &format_ram_pair(self.snap.used_ram_kib, self.snap.total_ram_kib),
            &format_tenths_pct(self.ram_tenths),
            &self.ram_hist[..n],
            ram_peak,
            Color::rgb(52, 211, 153),
            show_grid,
            [
                ("Used", format!("{} MB", used_mb)),
                ("Available", format!("{} MB", avail_mb)),
                ("Kernel Heap", format!("{} KB", self.snap.heap_used_kib)),
            ],
        );

        let gpu_tenths_hist: Vec<u16> = self.gpu_hist[..n].iter().map(|&v| (v as u16) * 10).collect();
        let gpu_peak = self.gpu_hist[..n].iter().copied().max().unwrap_or(0) as u16;
        Self::draw_telemetry_card(
            canvas,
            theme,
            Rect::new(x0, y1, cw, ch),
            IconId::Gpu,
            &self.loc.tr("monitor.card.gpu", "Graphics Driver"),
            &self.hw.gpu_name,
            &format!("{}%", self.gpu_pct),
            &gpu_tenths_hist,
            gpu_peak,
            Color::rgb(192, 132, 252),
            show_grid,
            [
                ("Resolution", self.hw.display_res.clone()),
                ("Backend", self.hw.display_backend.clone()),
                ("Refresh", self.hw.display_hz.clone()),
            ],
        );

        let disk_tenths_hist: Vec<u16> = self.disk_hist[..n].iter().map(|&v| (v as u16) * 10).collect();
        let disk_peak = self.disk_hist[..n].iter().copied().max().unwrap_or(0) as u16;
        Self::draw_telemetry_card(
            canvas,
            theme,
            Rect::new(x1, y1, cw, ch),
            IconId::Disk,
            &self.loc.tr("monitor.card.disk", "Disk"),
            &self.hw.disk_model,
            &format!("{}%", self.disk_pct),
            &disk_tenths_hist,
            disk_peak,
            Color::rgb(251, 191, 36),
            show_grid,
            [
                ("Filesystem", String::from("AFS (WAL)")),
                ("Writes", format!("{} sect", self.snap.disk_writes)),
                ("Syscalls", format!("{}", self.snap.syscall_count)),
            ],
        );
    }
}


