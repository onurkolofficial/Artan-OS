//! # Artan System Monitor — Processes & Protected System Services (`monitor.artapp` — Artan UI CSD)
//!
//! Modern Client-Side Decorated (`HIDE_TITLEBAR`) task and driver-service manager with:
//! - Chrome-style 2-tab CSD header (`Processes` | `Services`) + Free-Area Dragging
//! - Live physical RAM, kernel heap, CPU/syscall telemetry, and `44px` [`ListView`]
//! - **System Service Protection:** `.artdrv` driver services are clearly badged (`[SVC]`);
//!   attempting to directly terminate one triggers kernel protection + an Artan UI warning
//!   dialog offering direct navigation to the **Services** tab
//! - **Service Management (`Services` tab):** Start, Stop, Restart, and inspect all System
//!   and 3rd-Party `.artdrv` hardware services cleanly via `SYS_DRV_OP`.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{
    cursor_kind, get_sysinfo, getpid, kill_task_checked, list_services, list_tasks,
    restart_service, start_service, stop_service, KillOutcome, ServiceRecord, SystemInfoSnapshot,
};
use libartan_ui::{
    draw_button, draw_divider, draw_label, draw_progress_bar, AppHandler, ArtanApp, ArtanWindow,
    ButtonVariant, Canvas, Color, CsdAction, CsdState, DragRegionState, IconId, ListAction,
    ListItem, ListView, ModalDialog, ModalResult, PointerEvent, Rect, TextAlign, TextTone, Theme,
    UiState, WidgetEvent, WidgetId, WindowConfig, BUTTON_HEIGHT, CSD_HEADER_H,
};

libartan::entry_point!(run);

const ID_END_TASK: WidgetId = 10;
const ID_SVC_START: WidgetId = 20;
const ID_SVC_STOP: WidgetId = 21;
const ID_SVC_RESTART: WidgetId = 22;
const ID_SVC_REFRESH: WidgetId = 23;

const TAG_PROTECTED_SVC: u32 = 1;

struct TaskRow {
    pid: u64,
    ring: String,
    ticks: String,
    state: String,
    name: String,
    kind: String, // "SYS" | "SVC" | "APP"
}

struct MonitorWindow {
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    modal: ModalDialog,
    loc: LocaleCatalog,
    tab: usize, // 0 = Processes, 1 = Services
    snap: SystemInfoSnapshot,
    tasks: Vec<TaskRow>,
    services: Vec<ServiceRecord>,
    task_list: ListView,
    svc_list: ListView,
    selected_pid: Option<u64>,
    selected_svc_id: Option<String>,
    pending_jump_pid: Option<u64>,
    last_sample_ms: u64,
    prev_ctx: u64,
    ctx_per_sec: u64,
    status_msg: String,
    status_warn: bool,
    width: i32,
    height: i32,
}

impl MonitorWindow {
    fn new() -> Self {
        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            modal: ModalDialog::new(),
            loc: LocaleCatalog::for_current_app("artan.monitor"),
            tab: 0,
            snap: SystemInfoSnapshot::default(),
            tasks: Vec::new(),
            services: Vec::new(),
            task_list: ListView::new().with_empty_text("No active tasks"),
            svc_list: ListView::new().with_empty_text("No .artdrv services discovered"),
            selected_pid: None,
            selected_svc_id: None,
            pending_jump_pid: None,
            last_sample_ms: 0,
            prev_ctx: 0,
            ctx_per_sec: 0,
            status_msg: String::new(),
            status_warn: false,
            width: 640,
            height: 500,
        };
        s.refresh(libartan::uptime_ms());
        s
    }

    fn tab_labels(&self) -> [String; 2] {
        [
            self.loc.tr("monitor.tab.processes", "Processes"),
            self.loc.tr("monitor.tab.services", "Services"),
        ]
    }

    fn service_icon(cls: &str) -> IconId {
        match cls {
            "Shell" => IconId::ArtanLogo,
            "Network" => IconId::Network,
            "USB" => IconId::Usb,
            "Audio" => IconId::Audio,
            "Bluetooth" => IconId::Bluetooth,
            "Power" => IconId::Battery,
            "Display" => IconId::Display,
            "Storage" => IconId::Disk,
            _ => IconId::DeviceManager,
        }
    }

    fn sync_lists(&mut self, theme: &Theme) {
        let task_items: Vec<ListItem> = self
            .tasks
            .iter()
            .map(|t| {
                let is_svc = t.kind == "SVC";
                let is_r3 = t.ring == "R3";
                let (icon, role_lbl, col) = if is_svc {
                    (
                        IconId::DeviceManager,
                        "System Service [Protected]",
                        Color::rgb(96, 200, 255),
                    )
                } else if is_r3 {
                    (IconId::Terminal, "Ring 3 App", theme.ok_green)
                } else {
                    (IconId::Cpu, "Ring 0 Kernel", theme.text_primary)
                };
                let sub = format!("PID {:02}  |  {}", t.pid, role_lbl);
                let badge = format!("{} ticks  |  {}", t.ticks, t.state);
                let title = if is_svc {
                    format!("[SVC] {}", t.name)
                } else {
                    t.name.clone()
                };
                ListItem::new(title, badge)
                    .with_subtitle(sub)
                    .with_icon(icon)
                    .with_title_color(col)
            })
            .collect();
        self.task_list.set_items(task_items);
        self.task_list.selected = self
            .selected_pid
            .and_then(|pid| self.tasks.iter().position(|t| t.pid == pid));

        let svc_items: Vec<ListItem> = self
            .services
            .iter()
            .map(|s| {
                let tier = if s.is_system { "SYS" } else { "3P" };
                let running = s.state == "Running" || s.state == "Starting";
                let crashed = s.state == "Crashed";
                let col = if running {
                    theme.ok_green
                } else if crashed {
                    theme.warn_amber
                } else {
                    theme.text_muted
                };
                let badge = if s.pid > 0 {
                    format!("{} (PID {})", s.state, s.pid)
                } else {
                    s.state.clone()
                };
                let sub = format!("[{}] {}  |  {}  |  {}", tier, s.id, s.class_name, s.status);
                ListItem::new(s.name.clone(), badge)
                    .with_subtitle(sub)
                    .with_icon(Self::service_icon(&s.class_name))
                    .with_title_color(col)
            })
            .collect();
        self.svc_list.set_items(svc_items);
        self.svc_list.selected = self
            .selected_svc_id
            .as_ref()
            .and_then(|id| self.services.iter().position(|s| s.id == *id));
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
                let kind = parts.next().unwrap_or(if ring == "R0" { "SYS" } else { "APP" });
                if let Ok(pid) = pid_s.trim().parse::<u64>() {
                    self.tasks.push(TaskRow {
                        pid,
                        ring: String::from(ring),
                        ticks: String::from(ticks),
                        state: String::from(state),
                        name: String::from(name),
                        kind: String::from(kind),
                    });
                }
            }
        }

        self.services = list_services();
        let theme = libartan_ui::current_theme();
        self.sync_lists(&theme);
    }

    fn proc_list_rect(&self) -> Rect {
        Rect::new(
            14,
            CSD_HEADER_H + 106,
            (self.width - 28).max(200),
            (self.height - CSD_HEADER_H - 186).max(96),
        )
    }

    fn svc_list_rect(&self) -> Rect {
        Rect::new(
            14,
            CSD_HEADER_H + 38,
            (self.width - 28).max(200),
            (self.height - CSD_HEADER_H - 122).max(120),
        )
    }

    fn end_btn_rect(&self) -> Rect {
        Rect::new(self.width - 168, self.height - 74, 154, BUTTON_HEIGHT)
    }

    fn svc_btn_rects(&self) -> [Rect; 4] {
        let y = self.height - 74;
        let bw = ((self.width - 52) / 4).max(86);
        [
            Rect::new(14, y, bw, BUTTON_HEIGHT),
            Rect::new(22 + bw, y, bw, BUTTON_HEIGHT),
            Rect::new(30 + bw * 2, y, bw, BUTTON_HEIGHT),
            Rect::new(38 + bw * 3, y, bw, BUTTON_HEIGHT),
        ]
    }

    fn try_end_selected_task(&mut self) {
        let Some(pid) = self.selected_pid else {
            return;
        };
        if pid == getpid() {
            self.status_msg = String::from("Cannot terminate System Monitor itself");
            self.status_warn = true;
            return;
        }
        let task_name = self
            .tasks
            .iter()
            .find(|t| t.pid == pid)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| format!("PID {}", pid));

        match kill_task_checked(pid) {
            KillOutcome::Killed => {
                self.status_msg = format!("Terminated '{}' (PID {})", task_name, pid);
                self.status_warn = false;
                self.selected_pid = None;
                self.refresh(libartan::uptime_ms());
            }
            KillOutcome::ProtectedService => {
                let title = self
                    .loc
                    .tr("monitor.svc.protected_title", "System Service Protection");
                let body = self.loc.tr_fmt(
                    "monitor.svc.protected_body",
                    "'{name}' (PID {pid}) is a protected system driver service and cannot be terminated directly. Use the Services tab to Stop or Restart it safely.",
                    &[("name", &task_name), ("pid", &format!("{}", pid))],
                );
                let ok_lbl = self.loc.tr("monitor.svc.open_services", "Open Services");
                self.pending_jump_pid = Some(pid);
                self.modal.open_confirm(TAG_PROTECTED_SVC, &title, &body, &ok_lbl);
                self.modal.cancel_label = self.loc.tr("monitor.svc.cancel", "Cancel");
                self.status_msg = format!("Protected system service: '{}' (use Services tab)", task_name);
                self.status_warn = true;
            }
            KillOutcome::Failed => {
                self.status_msg = format!("PID {} is protected (Ring 0 kernel task)", pid);
                self.status_warn = true;
            }
        }
    }

    fn jump_to_service_by_pid(&mut self, pid: u64) {
        self.tab = 1;
        self.refresh(libartan::uptime_ms());
        if let Some(svc) = self.services.iter().find(|s| s.pid == pid) {
            self.selected_svc_id = Some(svc.id.clone());
            self.status_msg = format!("Selected service '{}' ({})", svc.name, svc.id);
            self.status_warn = false;
            let theme = libartan_ui::current_theme();
            self.sync_lists(&theme);
        }
    }

    fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.modal.open {
            let res = self.modal.interact(self.width, self.height, &mut self.ui, ev);
            let vis = self.ui.finish(ev);
            match res {
                ModalResult::Confirmed(TAG_PROTECTED_SVC, _) => {
                    if let Some(pid) = self.pending_jump_pid.take() {
                        self.jump_to_service_by_pid(pid);
                    } else {
                        self.tab = 1;
                    }
                    return true;
                }
                ModalResult::Cancelled => {
                    self.pending_jump_pid = None;
                    return true;
                }
                _ => return vis,
            }
        }

        if let CsdAction::TabSelected(i) =
            self.csd.interact_tabs(win, &mut self.ui, ev, 2, false, false)
        {
            if self.tab != i {
                self.tab = i;
                self.refresh(libartan::uptime_ms());
            }
            let _ = self.ui.finish(ev);
            return true;
        }

        let (mx, my) = ev.coords();
        let mut acted = false;
        let mut interactive_hit = self.ui.hovered.is_some();

        if self.tab == 0 {
            let lr = self.proc_list_rect();
            if lr.contains(mx, my) {
                interactive_hit = true;
            }
            match self.task_list.interact(lr, ev) {
                ListAction::Selected(idx) | ListAction::Activated(idx) => {
                    if let Some(t) = self.tasks.get(idx) {
                        self.selected_pid = Some(t.pid);
                        self.status_msg = if t.kind == "SVC" {
                            format!("Selected protected service '{}' (PID {})", t.name, t.pid)
                        } else {
                            format!("Selected PID {} ({})", t.pid, t.name)
                        };
                        self.status_warn = false;
                    }
                    acted = true;
                }
                ListAction::Redraw => acted = true,
                _ => {}
            }

            let eb = self.end_btn_rect();
            if eb.contains(mx, my) {
                interactive_hit = true;
            }
            if self.ui.interact(ID_END_TASK, eb, ev) {
                self.try_end_selected_task();
                acted = true;
            }

            let foot = Rect::new(0, self.height - 80, self.width, 80);
            if !acted && self.drag.interact(win, foot, ev, &[eb], false) {
                let _ = self.ui.finish(ev);
                return true;
            }
        } else {
            let sr = self.svc_list_rect();
            if sr.contains(mx, my) {
                interactive_hit = true;
            }
            match self.svc_list.interact(sr, ev) {
                ListAction::Selected(idx) | ListAction::Activated(idx) => {
                    if let Some(s) = self.services.get(idx) {
                        self.selected_svc_id = Some(s.id.clone());
                        self.status_msg = format!("{} ({}) — {}", s.name, s.id, s.state);
                        self.status_warn = false;
                    }
                    acted = true;
                }
                ListAction::Redraw => acted = true,
                _ => {}
            }

            let btns = self.svc_btn_rects();
            for r in &btns {
                if r.contains(mx, my) {
                    interactive_hit = true;
                }
            }
            if self.ui.interact(ID_SVC_START, btns[0], ev) {
                if let Some(id) = self.selected_svc_id.clone() {
                    if let Some(pid) = start_service(&id) {
                        self.status_msg = format!("Started service '{}' (PID {})", id, pid);
                        self.status_warn = false;
                    } else {
                        self.status_msg = format!("Could not start '{}' (already running or no hardware)", id);
                        self.status_warn = true;
                    }
                    self.refresh(libartan::uptime_ms());
                    acted = true;
                }
            }
            if self.ui.interact(ID_SVC_STOP, btns[1], ev) {
                if let Some(id) = self.selected_svc_id.clone() {
                    if stop_service(&id) {
                        self.status_msg = format!("Stopped service '{}' (resources reclaimed)", id);
                        self.status_warn = false;
                    } else {
                        self.status_msg = format!("Service '{}' is not running", id);
                        self.status_warn = true;
                    }
                    self.refresh(libartan::uptime_ms());
                    acted = true;
                }
            }
            if self.ui.interact(ID_SVC_RESTART, btns[2], ev) {
                if let Some(id) = self.selected_svc_id.clone() {
                    if let Some(pid) = restart_service(&id) {
                        self.status_msg = format!("Restarted service '{}' (new PID {})", id, pid);
                        self.status_warn = false;
                    } else {
                        self.status_msg = format!("Failed to restart '{}'", id);
                        self.status_warn = true;
                    }
                    self.refresh(libartan::uptime_ms());
                    acted = true;
                }
            }
            if self.ui.interact(ID_SVC_REFRESH, btns[3], ev) {
                self.refresh(libartan::uptime_ms());
                self.status_msg = format!("Refreshed {} driver service(s)", self.services.len());
                self.status_warn = false;
                acted = true;
            }

            let foot = Rect::new(0, self.height - 80, self.width, 80);
            if !acted && self.drag.interact(win, foot, ev, &btns, false) {
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        win.setCursor(if interactive_hit || self.ui.hovered.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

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
        self.sync_lists(&theme);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, uptime_ms: u64) -> bool {
        if uptime_ms.saturating_sub(self.last_sample_ms) >= 750 || self.tasks.is_empty() {
            self.refresh(uptime_ms);
            return true;
        }
        false
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.dispatch_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        if self.tab == 0 {
            let r = self.proc_list_rect();
            self.task_list.on_scroll(r, delta_y)
        } else {
            let r = self.svc_list_rect();
            self.svc_list.on_scroll(r, delta_y)
        }
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            match res {
                ModalResult::Confirmed(TAG_PROTECTED_SVC, _) => {
                    if let Some(pid) = self.pending_jump_pid.take() {
                        self.jump_to_service_by_pid(pid);
                    } else {
                        self.tab = 1;
                    }
                    return true;
                }
                ModalResult::Cancelled => {
                    self.pending_jump_pid = None;
                    return true;
                }
                _ => return dirty,
            }
        }
        if self.tab == 0 {
            let r = self.proc_list_rect();
            if let WidgetEvent::Selected(idx) = self.task_list.handle_key(r, ch) {
                if let Some(t) = self.tasks.get(idx) {
                    self.selected_pid = Some(t.pid);
                }
                return true;
            }
        } else {
            let r = self.svc_list_rect();
            if let WidgetEvent::Selected(idx) = self.svc_list.handle_key(r, ch) {
                if let Some(s) = self.services.get(idx) {
                    self.selected_svc_id = Some(s.id.clone());
                }
                return true;
            }
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();

        let labels = self.tab_labels();
        let tab_refs = [labels[0].as_str(), labels[1].as_str()];
        CsdState::draw_tabs(canvas, theme, &self.ui, &tab_refs, self.tab, false, false);

        if self.tab == 0 {
            let y0 = CSD_HEADER_H + 6;
            let ram_used_mib = self.snap.used_ram_kib / 1024;
            let ram_tot_mib = (self.snap.total_ram_kib / 1024).max(1);
            let ram_pct =
                ((self.snap.used_ram_kib * 100) / self.snap.total_ram_kib.max(1)).min(100) as u8;
            let ram_lbl = self.loc.tr_fmt(
                "monitor.ram_usage",
                "Physical RAM : {used} / {total} MiB ({pct}%)",
                &[
                    ("used", &format!("{}", ram_used_mib)),
                    ("total", &format!("{}", ram_tot_mib)),
                    ("pct", &format!("{}", ram_pct)),
                ],
            );
            draw_label(canvas, theme, Rect::new(14, y0, w - 28, 18), &ram_lbl, TextTone::Primary, TextAlign::Left);
            draw_progress_bar(canvas, theme, Rect::new(14, y0 + 20, w - 28, 12), ram_pct, theme.accent);

            let heap_pct =
                ((self.snap.heap_used_kib * 100) / self.snap.heap_total_kib.max(1)).min(100) as u8;
            let heap_lbl = self.loc.tr_fmt(
                "monitor.heap_usage",
                "Kernel Heap  : {used} / {total} KiB ({allocs} allocs)",
                &[
                    ("used", &format!("{}", self.snap.heap_used_kib)),
                    ("total", &format!("{}", self.snap.heap_total_kib)),
                    ("allocs", &format!("{}", self.snap.heap_allocs)),
                ],
            );
            draw_label(canvas, theme, Rect::new(14, y0 + 38, w - 28, 18), &heap_lbl, TextTone::Primary, TextAlign::Left);
            draw_progress_bar(canvas, theme, Rect::new(14, y0 + 58, w - 28, 12), heap_pct, theme.ok_green);

            let svc_count = self.tasks.iter().filter(|t| t.kind == "SVC").count();
            let stats_lbl = format!(
                "CPU:{}c  |  Ctx:{}/s  |  Sys:{}  |  Tasks:{}  |  Protected Services:{}",
                self.snap.cpu_cores,
                self.ctx_per_sec,
                self.snap.syscall_count,
                self.tasks.len(),
                svc_count
            );
            draw_label(canvas, theme, Rect::new(14, y0 + 78, w - 28, 18), &stats_lbl, TextTone::Muted, TextAlign::Left);

            let lr = self.proc_list_rect();
            self.task_list.draw(canvas, theme, lr, true);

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
        } else {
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
                Rect::new(14, CSD_HEADER_H + 10, w - 28, 22),
                &hdr,
                TextTone::Primary,
                TextAlign::Left,
            );

            let sr = self.svc_list_rect();
            self.svc_list.draw(canvas, theme, sr, true);

            let btns = self.svc_btn_rects();
            let start_lbl = self.loc.tr("monitor.svc.start", "Start");
            let stop_lbl = self.loc.tr("monitor.svc.stop", "Stop");
            let restart_lbl = self.loc.tr("monitor.svc.restart", "Restart");
            let refresh_lbl = self.loc.tr("monitor.svc.refresh", "Refresh");
            draw_button(canvas, theme, &self.ui, ID_SVC_START, btns[0], &start_lbl, ButtonVariant::Primary, 1);
            draw_button(canvas, theme, &self.ui, ID_SVC_STOP, btns[1], &stop_lbl, ButtonVariant::Danger, 1);
            draw_button(canvas, theme, &self.ui, ID_SVC_RESTART, btns[2], &restart_lbl, ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_SVC_REFRESH, btns[3], &refresh_lbl, ButtonVariant::Standard, 1);
        }

        draw_divider(canvas, theme, 14, h - 26, w - 28);
        let default_hint = if self.tab == 0 {
            self.loc.tr(
                "monitor.proc.hint",
                "Select a Ring 3 app to terminate ([SVC] services are managed under Services)",
            )
        } else {
            self.loc.tr(
                "monitor.svc.hint",
                "Select a driver service to Start, Stop, or Restart safely",
            )
        };
        let foot_msg = if self.status_msg.is_empty() {
            default_hint.as_str()
        } else {
            self.status_msg.as_str()
        };
        draw_label(
            canvas,
            theme,
            Rect::new(16, h - 22, w - 32, 18),
            foot_msg,
            if self.status_warn { TextTone::Warning } else { TextTone::Muted },
            TextAlign::Left,
        );

        if self.modal.open {
            self.modal.draw(canvas, theme, &self.ui);
        }
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.monitor",
            title: "System Monitor",
            width: 640,
            height: 500,
            min_width: 480,
            min_height: 360,
        },
        MonitorWindow::new(),
    )
}
