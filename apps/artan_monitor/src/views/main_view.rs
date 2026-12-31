//! # System Monitor Main View Orchestrator (`src/views/main_view.rs`)

use alloc::format;

use libartan_ui::{
    draw_button, draw_label, ButtonVariant, Canvas, Color, Rect, TableColSpec, TextAlign, TextTone,
    Theme,
};

use crate::app::MonitorWindow;
use crate::id;
use crate::models::monitor_model::*;
use crate::views::settings_view;

impl MonitorWindow {
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        self.draw_topbar(canvas, theme);

        if self.settings_open {
            let area = self.settings_area();
            settings_view::render_settings(
                canvas,
                theme,
                &self.ui,
                area,
                &self.prefs,
                self.settings_cat,
                &self.num_refresh_ms,
                &self.num_row_height,
                &mut self.settings_scroll,
                &self.loc,
            );
            if self.modal.open {
                self.modal.draw(canvas, theme, &self.ui);
            }
            self.ctx_menu.draw(canvas, theme);
            return;
        }

        self.draw_sidebar(canvas, theme);

        let c = self.tree.rectOf(id::CONTENT);
        match self.active_tab() {
            TAB_SYSTEM => {
                self.draw_system_dashboard(canvas, theme);
            }
            TAB_APPLICATIONS => {
                let hdr = self.loc.tr_fmt(
                    "monitor.apps.header",
                    "Running User Applications ({count})",
                    &[("count", &format!("{}", self.app_indices.len()))],
                );
                draw_label(
                    canvas,
                    theme,
                    Rect::new(c.x + 16, c.y + 12, c.w - 32, 22),
                    &hdr,
                    TextTone::Primary,
                    TextAlign::Left,
                );
                let tr = self.tree.rectOf(id::TAB_TABLE);
                let lbls = self.app_col_labels();
                let cols = [
                    TableColSpec::flex(&lbls[0]),
                    TableColSpec::new(&lbls[1], 64, true, true),
                    TableColSpec::new(&lbls[2], 86, false, true),
                    TableColSpec::new(&lbls[3], 72, true, true),
                    TableColSpec::new(&lbls[4], 76, true, true),
                    TableColSpec::new(&lbls[5], 72, true, true),
                ];
                self.app_table.draw(canvas, theme, tr, &cols);
                let ref_lbl = self.loc.tr("common.refresh", "Refresh");
                let new_lbl = self.loc.tr("monitor.new_task_btn", "Run New Task");
                let end_lbl = self.loc.tr("monitor.apps.end_btn", "End Application");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_APP_REFRESH,
                    self.tree.rectOf(id::BTN_APP_REFRESH),
                    &ref_lbl,
                    ButtonVariant::Standard,
                    1,
                );
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_NEW_TASK,
                    self.tree.rectOf(id::BTN_NEW_TASK),
                    &new_lbl,
                    ButtonVariant::Primary,
                    1,
                );
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_END_APP,
                    self.tree.rectOf(id::BTN_END_APP),
                    &end_lbl,
                    ButtonVariant::Danger,
                    1,
                );
            }
            TAB_PROCESSES => {
                let r_filter = self.tree.rectOf(id::PROC_FILTER);
                let f_hov = r_filter.contains(self.ui.mouse_x, self.ui.mouse_y);
                self.filter
                    .draw_styled(canvas, theme, r_filter, self.filter.focused, f_hov, true);
                let tr = self.tree.rectOf(id::TAB_TABLE);
                let lbls = self.proc_col_labels();
                let cols = [
                    TableColSpec::flex(&lbls[0]),
                    TableColSpec::new(&lbls[1], 58, true, true),
                    TableColSpec::new(&lbls[2], 68, false, true),
                    TableColSpec::new(&lbls[3], 82, false, true),
                    TableColSpec::new(&lbls[4], 68, true, true),
                    TableColSpec::new(&lbls[5], 72, true, true),
                    TableColSpec::new(&lbls[6], 68, true, true),
                ];
                self.proc_table.draw(canvas, theme, tr, &cols);
                let new_lbl = self.loc.tr("monitor.new_task_btn", "Run New Task");
                let kill_lbl = self.loc.tr("monitor.kill_btn", "End Task");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_NEW_TASK,
                    self.tree.rectOf(id::BTN_NEW_TASK),
                    &new_lbl,
                    ButtonVariant::Primary,
                    1,
                );
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_END_TASK,
                    self.tree.rectOf(id::BTN_END_TASK),
                    &kill_lbl,
                    ButtonVariant::Danger,
                    1,
                );
            }
            TAB_SERVICES => {
                let running = self.services.iter().filter(|s| s.state == "Running").count();
                let hdr = self.loc.tr_fmt(
                    "monitor.svc.header",
                    "Artan System & Hardware Services: {running} running / {total} total (.artdrv)",
                    &[
                        ("running", &format!("{}", running)),
                        ("total", &format!("{}", self.services.len())),
                    ],
                );
                draw_label(
                    canvas,
                    theme,
                    Rect::new(c.x + 16, c.y + 12, c.w - 32, 22),
                    &hdr,
                    TextTone::Primary,
                    TextAlign::Left,
                );
                let sr = self.tree.rectOf(id::TAB_TABLE);
                let lbls = self.svc_col_labels();
                let cols = [
                    TableColSpec::flex(&lbls[0]),
                    TableColSpec::new(&lbls[1], 92, false, true),
                    TableColSpec::new(&lbls[2], 92, false, true),
                    TableColSpec::new(&lbls[3], 64, true, true),
                    TableColSpec::new(&lbls[4], 196, false, true),
                ];
                self.svc_table.draw(canvas, theme, sr, &cols);
                let btns = [self.tree.rectOf(id::BTN_SVC_START), self.tree.rectOf(id::BTN_SVC_STOP), self.tree.rectOf(id::BTN_SVC_RESTART), self.tree.rectOf(id::BTN_SVC_REFRESH)];
                let start_lbl = self.loc.tr("monitor.svc.start", "Start");
                let stop_lbl = self.loc.tr("monitor.svc.stop", "Stop");
                let restart_lbl = self.loc.tr("monitor.svc.restart", "Restart");
                let refresh_lbl = self.loc.tr("monitor.svc.refresh", "Refresh");
                draw_button(canvas, theme, &self.ui, id::BTN_SVC_START, btns[0], &start_lbl, ButtonVariant::Primary, 1);
                draw_button(canvas, theme, &self.ui, id::BTN_SVC_STOP, btns[1], &stop_lbl, ButtonVariant::Danger, 1);
                draw_button(canvas, theme, &self.ui, id::BTN_SVC_RESTART, btns[2], &restart_lbl, ButtonVariant::Standard, 1);
                draw_button(canvas, theme, &self.ui, id::BTN_SVC_REFRESH, btns[3], &refresh_lbl, ButtonVariant::Standard, 1);
            }
            TAB_STARTUP => {
                let hdr = self.loc.tr(
                    "monitor.startup.header",
                    "Session Startup Applications (/Data/System/autostart.cfg)",
                );
                draw_label(
                    canvas,
                    theme,
                    Rect::new(c.x + 16, c.y + 14, c.w - 32, 22),
                    &hdr,
                    TextTone::Primary,
                    TextAlign::Left,
                );
                let lr = self.tree.rectOf(id::STARTUP_LIST);
                self.startup_list.draw(canvas, theme, lr, true);
                let ref_lbl = self.loc.tr("common.refresh", "Refresh");
                let tog_lbl = self.loc.tr("monitor.startup.toggle_btn", "Enable / Disable");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_STARTUP_REFRESH,
                    self.tree.rectOf(id::BTN_STARTUP_REFRESH),
                    &ref_lbl,
                    ButtonVariant::Standard,
                    1,
                );
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_STARTUP_TOGGLE,
                    self.tree.rectOf(id::BTN_STARTUP_TOGGLE),
                    &tog_lbl,
                    ButtonVariant::Primary,
                    1,
                );
            }
            _ => {}
        }

        if self.active_tab() != TAB_SYSTEM && !self.status_msg.is_empty() {
            draw_label(
                canvas,
                theme,
                Rect::new(c.x + 16, self.height - 24, c.w - 32, 18),
                &self.status_msg,
                if self.status_warn {
                    TextTone::Warning
                } else {
                    TextTone::Muted
                },
                TextAlign::Left,
            );
        }

        if self.modal.open {
            self.modal.draw(canvas, theme, &self.ui);
        }
        self.ctx_menu.draw(canvas, theme);
    }
}
