//! # System Monitor Topbar & Docked Sidebar View (`src/views/sidebar_view.rs`)

use alloc::format;

use libartan_ui::{
    draw_icon, draw_sidebar_footer_divider, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, Canvas, Color, CsdState, IconId, Rect, SidebarStyle, Theme,
    CSD_HEADER_H,
};

use crate::app::MonitorWindow;
use crate::data::system_store::{format_ram_pair, format_tenths_pct};
use crate::id;
use crate::models::monitor_model::SIDEBAR_W;

impl MonitorWindow {
    pub(crate) fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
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

        let badge = Rect::new(14, 9, 26, 26);
        canvas.fill_rounded_rect(badge, 8, Color::rgb(139, 92, 246).with_alpha(64));
        draw_icon(canvas, theme, IconId::SystemMonitor, badge.x + 4, badge.y + 4, 18, 255);

        let title = self.loc.tr("monitor.title", "System Monitor");
        canvas.draw_text(48, 14, &title, theme.text_primary, 240);

        let ram_txt = format!(
            "RAM: {}",
            format_ram_pair(self.snap.used_ram_kib, self.snap.total_ram_kib)
        );
        let cpu_txt = format!("CPU: {}", format_tenths_pct(self.cpu_tenths));

        let ram_w = (Canvas::measure_text_px(&ram_txt, 13) + 26).clamp(112, 176);
        let cpu_w = (Canvas::measure_text_px(&cpu_txt, 13) + 26).clamp(92, 136);
        let ram_r = Rect::new(w - 118 - ram_w, 9, ram_w, 26);
        let cpu_r = Rect::new(ram_r.x - 8 - cpu_w, 9, cpu_w, 26);

        let pill_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(170)
        } else {
            theme.surface_alt.with_alpha(128)
        };
        let pill_rim = if theme.is_light {
            theme.border.with_alpha(78)
        } else {
            Color::rgba(255, 255, 255, 28)
        };

        if self.prefs.show_topbar_pills {
            if cpu_r.x > 220 {
                canvas.fill_rounded_rect(cpu_r, 8, pill_bg);
                canvas.stroke_rounded_rect(cpu_r, 8, pill_rim);
                canvas.fill_circle(cpu_r.x + 11, cpu_r.y + 13, 3, Color::rgb(56, 189, 248));
                canvas.draw_text_px(
                    cpu_r.x + 19,
                    cpu_r.y + 6,
                    &cpu_txt,
                    theme.text_primary,
                    13,
                    cpu_r.w - 22,
                );
            }
            if ram_r.x > 220 {
                canvas.fill_rounded_rect(ram_r, 8, pill_bg);
                canvas.stroke_rounded_rect(ram_r, 8, pill_rim);
                canvas.fill_circle(ram_r.x + 11, ram_r.y + 13, 3, Color::rgb(52, 211, 153));
                canvas.draw_text_px(
                    ram_r.x + 19,
                    ram_r.y + 6,
                    &ram_txt,
                    theme.text_primary,
                    13,
                    ram_r.w - 22,
                );
            }
        }

        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }

    pub(crate) fn draw_sidebar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let side = self.tree.rectOf(id::SIDEBAR);
        draw_sidebar_panel_styled(canvas, theme, side, SidebarStyle::Docked);

        let hdr = self.loc.tr("monitor.sidebar.heading", "SYSTEM MONITOR");
        draw_sidebar_section_styled(
            canvas,
            theme,
            Rect::new(side.x + 2, CSD_HEADER_H + 8, SIDEBAR_W - 12, 24),
            &hdr,
            SidebarStyle::Docked,
        );

        let items = [
            (IconId::UiKit, self.loc.tr("monitor.tab.applications", "Applications")),
            (IconId::Cpu, self.loc.tr("monitor.tab.processes", "Processes")),
            (IconId::SystemMonitor, self.loc.tr("monitor.tab.system", "System")),
            (IconId::DeviceManager, self.loc.tr("monitor.tab.services", "Services")),
            (IconId::Rocket, self.loc.tr("monitor.tab.startup", "Startup")),
        ];
        for (i, (ic, lbl)) in items.iter().enumerate() {
            draw_sidebar_item_styled(
                canvas,
                theme,
                &self.ui,
                id::side_tab(i),
                self.tree.rectOf(id::side_tab(i)),
                lbl,
                *ic,
                self.active_tab() == i,
                false,
                SidebarStyle::Docked,
            );
        }

        let set_r = self.tree.rectOf(id::SIDE_SETTINGS);
        draw_sidebar_footer_divider(canvas, theme, side, set_r.y - 8);
        let set_lbl = self.loc.tr("monitor.sidebar.settings", "Settings");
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
}
