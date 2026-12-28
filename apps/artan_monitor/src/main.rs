//! # Artan System Monitor (`monitor.artapp` — Docked Sidebar + Sortable TableView + 2x2 Dashboard)
//!
//! Modern Client-Side Decorated (`HIDE_TITLEBAR`) task, hardware telemetry, service, and startup manager:
//! - Custom CSD header with live `CPU: X.X%` and `RAM: X.X/Y.Y GB` pills + native window controls
//! - Unified Artan UI `SidebarStyle::Docked` rail (`Applications`, `Processes`, `System`, `Services`,
//!   `Startup`) + bottom `Settings` launcher
//! - Unified Artan UI sortable [`TableView`] across **Applications**, **Processes**, and **Services**
//! - **System Dashboard:** 2x2 real-time 60-sample graph cards (**CPU**, **Memory**, **Graphics Driver**, **Disk**)
//! - **Startup Manager:** Interactive `/Data/System/autostart.cfg` enable/disable toggles.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{
    clipboard_set, cursor_kind, get_sysinfo, getpid, kill_task_checked, list_services, list_tasks,
    query_hw, read_file_vec, restart_service, spawn_app, start_service, stop_service, sync,
    uptime_ms, write_file, KillOutcome, ServiceRecord, SystemInfoSnapshot,
};
use libartan_ui::{
    draw_button, draw_card, draw_icon, draw_label, draw_sidebar_footer_divider,
    draw_sidebar_item_styled, draw_sidebar_panel_styled, draw_sidebar_section_styled, AppHandler,
    ArtanApp, ArtanWindow, ButtonVariant, Canvas, Color, ContextMenuState, CsdState,
    DragRegionState, IconId, ListAction, ListItem, ListView, MenuEntry, ModalDialog, ModalResult,
    PointerEvent, Rect, SidebarStyle, SortDirection, TableAction, TableColSpec, TableRowData,
    TableView, TextAlign, TextInput, TextTone, Theme, UiState, WidgetEvent, WidgetId, WindowConfig,
    BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
};

libartan::entry_point!(run);

const SIDEBAR_W: i32 = 192;
const HIST_LEN: usize = 60;
const AUTOSTART_PATH: &str = "/Data/System/autostart.cfg";

const ID_SIDE_TAB_BASE: WidgetId = 10;
const ID_SIDE_SETTINGS: WidgetId = 20;
const ID_END_TASK: WidgetId = 30;
const ID_END_APP: WidgetId = 32;
const ID_APP_REFRESH: WidgetId = 33;
const ID_SVC_START: WidgetId = 40;
const ID_SVC_STOP: WidgetId = 41;
const ID_SVC_RESTART: WidgetId = 42;
const ID_SVC_REFRESH: WidgetId = 43;
const ID_STARTUP_TOGGLE: WidgetId = 50;
const ID_STARTUP_REFRESH: WidgetId = 51;

const TAB_APPLICATIONS: usize = 0;
const TAB_PROCESSES: usize = 1;
const TAB_SYSTEM: usize = 2;
const TAB_SERVICES: usize = 3;
const TAB_STARTUP: usize = 4;

const TAG_PROTECTED_SVC: u32 = 1;

const CTX_END_TASK: u32 = 1;
const CTX_GOTO_SVC: u32 = 2;
const CTX_COPY_PROC: u32 = 3;
const CTX_SVC_START: u32 = 10;
const CTX_SVC_STOP: u32 = 11;
const CTX_SVC_RESTART: u32 = 12;
const CTX_SVC_REFRESH: u32 = 13;

struct TaskRow {
    pid: u64,
    ring: String,
    ticks: String,
    ticks_num: u64,
    mem_kib: u64,
    cpu_tenths: u16,
    mem_tenths: u16,
    state: String,
    name: String,
    kind: String, // "SYS" | "SVC" | "APP"
}

struct StartupItem {
    name: String,
    path: String,
    enabled: bool,
}

struct HardwareMeta {
    cpu_brand: String,
    gpu_name: String,
    display_res: String,
    display_backend: String,
    display_hz: String,
    disk_model: String,
}

impl HardwareMeta {
    fn probe() -> Self {
        let mut cpu_brand = String::from("x86_64 SMP Processor");
        let hw0 = query_hw(0);
        for line in hw0.lines() {
            if let Some(v) = line.trim().strip_prefix("CPU Brand:") {
                let s = v.trim();
                if !s.is_empty() {
                    cpu_brand = String::from(s);
                }
            }
        }

        let mut gpu_name = String::from("UEFI GOP Framebuffer");
        let mut display_res = String::from("1280x720");
        let mut display_backend = String::from("UEFI GOP");
        let mut display_hz = String::from("60 Hz");
        let hw2 = query_hw(2);
        for line in hw2.lines() {
            let t = line.trim();
            if let Some(v) = t.strip_prefix("GPU:") {
                let s = v.trim();
                if !s.is_empty() {
                    gpu_name = String::from(s);
                }
            } else if let Some(v) = t.strip_prefix("Display:") {
                let first = v.split('|').next().unwrap_or("").trim();
                if let Some((res_part, rest)) = first.split_once('@') {
                    let r = res_part.trim();
                    if !r.is_empty() {
                        display_res = String::from(r);
                    }
                    if let Some((hz, tail)) = rest.split_once('(') {
                        let hz_clean = hz.trim();
                        if !hz_clean.is_empty() {
                            display_hz = String::from(hz_clean);
                        }
                        let bk = tail.trim_end_matches(')').trim();
                        if !bk.is_empty() {
                            display_backend = String::from(bk);
                        }
                    }
                }
            }
        }

        let mut disk_model = String::from("AFS (ARTAN_OS) • AHCI SATA");
        let hw3 = query_hw(3);
        for line in hw3.lines() {
            let t = line.trim();
            if t.starts_with("[AHCI]") || t.starts_with("[NVMe]") || t.starts_with("[ATA]") {
                disk_model = String::from(t);
                break;
            }
        }

        Self {
            cpu_brand,
            gpu_name,
            display_res,
            display_backend,
            display_hz,
            disk_model,
        }
    }
}

fn format_ram_pair(used_kib: u64, total_kib: u64) -> String {
    if total_kib >= 1024 * 1024 {
        let u10 = (used_kib * 10) / (1024 * 1024);
        let t10 = ((total_kib * 10) / (1024 * 1024)).max(1);
        format!("{}.{}/{}.{} GB", u10 / 10, u10 % 10, t10 / 10, t10 % 10)
    } else {
        let u_mb = used_kib / 1024;
        let t_mb = (total_kib / 1024).max(1);
        format!("{}/{} MB", u_mb, t_mb)
    }
}

fn format_tenths_pct(tenths: u16) -> String {
    let clamped = tenths.min(1000);
    format!("{}.{}%", clamped / 10, clamped % 10)
}

struct MonitorWindow {
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    ctx_menu: ContextMenuState,
    modal: ModalDialog,
    filter: TextInput,
    loc: LocaleCatalog,
    tab: usize,
    hw: HardwareMeta,
    snap: SystemInfoSnapshot,
    tasks: Vec<TaskRow>,
    app_indices: Vec<usize>,
    visible_tasks: Vec<usize>,
    services: Vec<ServiceRecord>,
    service_indices: Vec<usize>,
    startup_items: Vec<StartupItem>,
    app_table: TableView,
    proc_table: TableView,
    svc_table: TableView,
    startup_list: ListView,
    selected_app_pid: Option<u64>,
    selected_pid: Option<u64>,
    selected_svc_id: Option<String>,
    selected_startup: Option<usize>,
    pending_jump_pid: Option<u64>,
    last_sample_ms: u64,
    prev_task_ticks: Vec<(u64, u64)>,
    prev_ctx: u64,
    prev_disk_writes: u64,
    prev_active_ticks: u64,
    prev_ui_ticks: u64,
    cpu_tenths: u16,
    ram_tenths: u16,
    gpu_pct: u8,
    disk_pct: u8,
    cpu_hist: [u16; HIST_LEN],
    ram_hist: [u16; HIST_LEN],
    gpu_hist: [u8; HIST_LEN],
    disk_hist: [u8; HIST_LEN],
    hist_count: usize,
    status_msg: String,
    status_warn: bool,
    width: i32,
    height: i32,
}

impl MonitorWindow {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.monitor");
        let mut filter =
            TextInput::new(&loc.tr("monitor.filter", "Filter processes by name or PID..."))
                .with_max_len(40);
        filter.leading_icon = Some("search");
        filter.show_clear_btn = true;
        let hw = HardwareMeta::probe();
        let mut proc_table = TableView::new().with_empty_text("No matching tasks");
        proc_table.set_sort(1, SortDirection::Ascending); // Default sort by PID
        let mut app_table = TableView::new().with_empty_text("No user applications running");
        app_table.set_sort(0, SortDirection::Ascending);
        let mut svc_table = TableView::new().with_empty_text("No .artdrv services discovered");
        svc_table.set_sort(0, SortDirection::Ascending);

        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            filter,
            loc,
            tab: TAB_APPLICATIONS,
            hw,
            snap: SystemInfoSnapshot::default(),
            tasks: Vec::new(),
            app_indices: Vec::new(),
            visible_tasks: Vec::new(),
            services: Vec::new(),
            service_indices: Vec::new(),
            startup_items: Vec::new(),
            app_table,
            proc_table,
            svc_table,
            startup_list: ListView::new().with_empty_text("No startup entries in autostart.cfg"),
            selected_app_pid: None,
            selected_pid: None,
            selected_svc_id: None,
            selected_startup: None,
            pending_jump_pid: None,
            last_sample_ms: 0,
            prev_task_ticks: Vec::new(),
            prev_ctx: 0,
            prev_disk_writes: 0,
            prev_active_ticks: 0,
            prev_ui_ticks: 0,
            cpu_tenths: 0,
            ram_tenths: 0,
            gpu_pct: 0,
            disk_pct: 0,
            cpu_hist: [0; HIST_LEN],
            ram_hist: [0; HIST_LEN],
            gpu_hist: [0; HIST_LEN],
            disk_hist: [0; HIST_LEN],
            hist_count: 0,
            status_msg: String::new(),
            status_warn: false,
            width: 980,
            height: 620,
        };
        s.load_startup_entries();
        s.refresh(uptime_ms());
        s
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

    fn push_history(&mut self, cpu_t: u16, ram_t: u16, gpu: u8, disk: u8) {
        if self.hist_count < HIST_LEN {
            let idx = self.hist_count;
            self.cpu_hist[idx] = cpu_t;
            self.ram_hist[idx] = ram_t;
            self.gpu_hist[idx] = gpu;
            self.disk_hist[idx] = disk;
            self.hist_count += 1;
        } else {
            self.cpu_hist.copy_within(1..HIST_LEN, 0);
            self.ram_hist.copy_within(1..HIST_LEN, 0);
            self.gpu_hist.copy_within(1..HIST_LEN, 0);
            self.disk_hist.copy_within(1..HIST_LEN, 0);
            self.cpu_hist[HIST_LEN - 1] = cpu_t;
            self.ram_hist[HIST_LEN - 1] = ram_t;
            self.gpu_hist[HIST_LEN - 1] = gpu;
            self.disk_hist[HIST_LEN - 1] = disk;
        }
    }

    fn load_startup_entries(&mut self) {
        self.startup_items.clear();
        if let Some(bytes) = read_file_vec(AUTOSTART_PATH) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                for line in txt.lines() {
                    let t = line.trim();
                    if t.is_empty() {
                        continue;
                    }
                    let (enabled, raw_path) = if let Some(rest) = t.strip_prefix("# disabled:") {
                        (false, rest.trim())
                    } else if t.starts_with('#') {
                        let rest = t.trim_start_matches('#').trim();
                        if rest.starts_with('/') && (rest.ends_with(".artapp") || rest.ends_with(".elf")) {
                            (false, rest)
                        } else {
                            continue;
                        }
                    } else if t.starts_with('/') {
                        (true, t)
                    } else {
                        continue;
                    };
                    if raw_path.is_empty() {
                        continue;
                    }
                    let leaf = raw_path.rsplit('/').next().unwrap_or(raw_path);
                    let name = leaf.strip_suffix(".artapp").unwrap_or(leaf);
                    self.startup_items.push(StartupItem {
                        name: String::from(name),
                        path: String::from(raw_path),
                        enabled,
                    });
                }
            }
        }
        if self.startup_items.is_empty() {
            for (name, path) in [
                ("Desktop Shell", "/System/Apps/desktop.artapp"),
                ("Panel & Dock Shell", "/System/Apps/shell.artapp"),
            ] {
                self.startup_items.push(StartupItem {
                    name: String::from(name),
                    path: String::from(path),
                    enabled: true,
                });
            }
        }
    }

    fn save_startup_entries(&mut self) -> bool {
        let mut out = String::from("# Artan OS Session Autostart Configuration\n");
        for item in &self.startup_items {
            if item.enabled {
                out.push_str(&item.path);
                out.push('\n');
            } else {
                out.push_str("# disabled: ");
                out.push_str(&item.path);
                out.push('\n');
            }
        }
        if write_file(AUTOSTART_PATH, out.as_bytes()).is_some() {
            let _ = sync();
            true
        } else {
            false
        }
    }

    fn app_col_labels(&self) -> [String; 5] {
        [
            self.loc.tr("monitor.col.app", "Application"),
            self.loc.tr("monitor.col.pid", "PID"),
            self.loc.tr("monitor.col.state", "State"),
            self.loc.tr("monitor.col.cpu", "CPU"),
            self.loc.tr("monitor.col.mem", "Memory"),
        ]
    }

    fn proc_col_labels(&self) -> [String; 6] {
        [
            self.loc.tr("monitor.col.process", "Process"),
            self.loc.tr("monitor.col.pid", "PID"),
            self.loc.tr("monitor.col.type", "Type"),
            self.loc.tr("monitor.col.state", "State"),
            self.loc.tr("monitor.col.cpu", "CPU"),
            self.loc.tr("monitor.col.mem", "Memory"),
        ]
    }

    fn svc_col_labels(&self) -> [String; 5] {
        [
            self.loc.tr("monitor.col.service", "Service"),
            self.loc.tr("monitor.col.class", "Class"),
            self.loc.tr("monitor.col.state", "State"),
            self.loc.tr("monitor.col.pid", "PID"),
            self.loc.tr("monitor.col.status", "Status"),
        ]
    }

    fn sync_tables(&mut self, theme: &Theme) {
        // 1. Applications Table (Ring 3 user apps)
        self.app_indices.clear();
        for (i, t) in self.tasks.iter().enumerate() {
            if t.kind == "APP" {
                self.app_indices.push(i);
            }
        }
        let app_col = self.app_table.sort_col.unwrap_or(0);
        let app_asc = self.app_table.sort_dir == SortDirection::Ascending;
        self.app_indices.sort_by(|&a, &b| {
            let ta = &self.tasks[a];
            let tb = &self.tasks[b];
            let ord = match app_col {
                1 => ta.pid.cmp(&tb.pid),
                2 => ta.state.cmp(&tb.state),
                3 => ta.cpu_tenths.cmp(&tb.cpu_tenths).then_with(|| ta.ticks_num.cmp(&tb.ticks_num)),
                4 => ta.mem_tenths.cmp(&tb.mem_tenths).then_with(|| ta.mem_kib.cmp(&tb.mem_kib)),
                _ => ta.name.to_ascii_lowercase().cmp(&tb.name.to_ascii_lowercase()),
            };
            if app_asc { ord } else { ord.reverse() }
        });
        let app_rows: Vec<TableRowData> = self
            .app_indices
            .iter()
            .map(|&i| {
                let t = &self.tasks[i];
                TableRowData::new(
                    t.pid,
                    vec![
                        t.name.clone(),
                        format!("{}", t.pid),
                        t.state.clone(),
                        format_tenths_pct(t.cpu_tenths),
                        format_tenths_pct(t.mem_tenths),
                    ],
                )
                .with_icon(IconId::UiKit)
                .with_primary_color(theme.text_primary)
            })
            .collect();
        self.app_table.set_rows(app_rows);
        self.app_table.selected = self.selected_app_pid.and_then(|pid| {
            self.app_indices
                .iter()
                .position(|&i| self.tasks[i].pid == pid)
        });

        // 2. Processes Table (all tasks with live filter & column sorting)
        let q = self.filter.text.trim().to_ascii_lowercase();
        self.visible_tasks.clear();
        for (i, t) in self.tasks.iter().enumerate() {
            if !q.is_empty() {
                let pid_s = format!("{}", t.pid);
                if !t.name.to_ascii_lowercase().contains(&q)
                    && !pid_s.contains(&q)
                    && !t.kind.to_ascii_lowercase().contains(&q)
                {
                    continue;
                }
            }
            self.visible_tasks.push(i);
        }
        let p_col = self.proc_table.sort_col.unwrap_or(1);
        let p_asc = self.proc_table.sort_dir == SortDirection::Ascending;
        self.visible_tasks.sort_by(|&a, &b| {
            let ta = &self.tasks[a];
            let tb = &self.tasks[b];
            let ord = match p_col {
                0 => ta.name.to_ascii_lowercase().cmp(&tb.name.to_ascii_lowercase()),
                2 => ta.kind.cmp(&tb.kind).then_with(|| ta.pid.cmp(&tb.pid)),
                3 => ta.state.cmp(&tb.state).then_with(|| ta.pid.cmp(&tb.pid)),
                4 => ta.cpu_tenths.cmp(&tb.cpu_tenths).then_with(|| ta.ticks_num.cmp(&tb.ticks_num)),
                5 => ta.mem_tenths.cmp(&tb.mem_tenths).then_with(|| ta.mem_kib.cmp(&tb.mem_kib)),
                _ => ta.pid.cmp(&tb.pid),
            };
            if p_asc { ord } else { ord.reverse() }
        });
        let proc_rows: Vec<TableRowData> = self
            .visible_tasks
            .iter()
            .map(|&i| {
                let t = &self.tasks[i];
                let is_svc = t.kind == "SVC";
                let is_r3 = t.ring == "R3";
                let (icon, role_lbl, col) = if is_svc {
                    (IconId::DeviceManager, "Service", Color::rgb(96, 200, 255))
                } else if is_r3 {
                    (IconId::Terminal, "App", theme.ok_green)
                } else {
                    (IconId::Cpu, "Kernel", theme.text_primary)
                };
                let title = if is_svc {
                    format!("[SVC] {}", t.name)
                } else {
                    t.name.clone()
                };
                TableRowData::new(
                    t.pid,
                    vec![
                        title,
                        format!("{}", t.pid),
                        String::from(role_lbl),
                        t.state.clone(),
                        format_tenths_pct(t.cpu_tenths),
                        format_tenths_pct(t.mem_tenths),
                    ],
                )
                .with_icon(icon)
                .with_primary_color(col)
            })
            .collect();
        self.proc_table.set_rows(proc_rows);
        self.proc_table.selected = self.selected_pid.and_then(|pid| {
            self.visible_tasks
                .iter()
                .position(|&i| self.tasks[i].pid == pid)
        });

        // 3. Services Table (sortable .artdrv + shell services)
        self.service_indices = (0..self.services.len()).collect();
        let s_col = self.svc_table.sort_col.unwrap_or(0);
        let s_asc = self.svc_table.sort_dir == SortDirection::Ascending;
        self.service_indices.sort_by(|&a, &b| {
            let sa = &self.services[a];
            let sb = &self.services[b];
            let ord = match s_col {
                1 => sa.class_name.cmp(&sb.class_name),
                2 => sa.state.cmp(&sb.state),
                3 => sa.pid.cmp(&sb.pid),
                4 => sa.status.cmp(&sb.status),
                _ => sa.name.to_ascii_lowercase().cmp(&sb.name.to_ascii_lowercase()),
            };
            if s_asc { ord } else { ord.reverse() }
        });
        let svc_rows: Vec<TableRowData> = self
            .service_indices
            .iter()
            .map(|&i| {
                let s = &self.services[i];
                let running = s.state == "Running" || s.state == "Starting";
                let crashed = s.state == "Crashed";
                let col = if running {
                    theme.ok_green
                } else if crashed {
                    theme.warn_amber
                } else {
                    theme.text_muted
                };
                let pid_lbl = if s.pid > 0 {
                    format!("{}", s.pid)
                } else {
                    String::from("-")
                };
                TableRowData::new(
                    s.pid,
                    vec![
                        s.name.clone(),
                        s.class_name.clone(),
                        s.state.clone(),
                        pid_lbl,
                        s.status.clone(),
                    ],
                )
                .with_icon(Self::service_icon(&s.class_name))
                .with_primary_color(col)
            })
            .collect();
        self.svc_table.set_rows(svc_rows);
        self.svc_table.selected = self.selected_svc_id.as_ref().and_then(|id| {
            self.service_indices
                .iter()
                .position(|&i| self.services[i].id == *id)
        });

        // 4. Startup List
        let st_items: Vec<ListItem> = self
            .startup_items
            .iter()
            .map(|it| {
                let badge = if it.enabled {
                    self.loc.tr("monitor.startup.enabled", "Enabled")
                } else {
                    self.loc.tr("monitor.startup.disabled", "Disabled")
                };
                let col = if it.enabled {
                    theme.ok_green
                } else {
                    theme.text_muted
                };
                ListItem::new(it.name.clone(), badge)
                    .with_subtitle(it.path.clone())
                    .with_icon(IconId::Rocket)
                    .with_title_color(col)
            })
            .collect();
        self.startup_list.set_items(st_items);
        self.startup_list.selected = self.selected_startup;
    }

    fn refresh(&mut self, now_ms: u64) {
        let sn_opt = get_sysinfo();
        let total_ram_kib = sn_opt
            .as_ref()
            .map(|s| s.total_ram_kib)
            .unwrap_or(self.snap.total_ram_kib)
            .max(1);
        let cores = sn_opt
            .as_ref()
            .map(|s| s.cpu_cores as u64)
            .unwrap_or(self.snap.cpu_cores as u64)
            .max(1);
        let dt = now_ms.saturating_sub(self.last_sample_ms);
        let elapsed_ticks = (dt / 10).max(1);
        let have_prev = self.last_sample_ms > 0 && dt >= 250;

        self.tasks.clear();
        let raw = list_tasks();
        let mut active_ticks_sum: u64 = 0;
        let mut ui_ticks_sum: u64 = 0;
        let mut next_prev_ticks: Vec<(u64, u64)> = Vec::new();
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
                let mem_kib = parts
                    .next()
                    .and_then(|s| s.trim().parse::<u64>().ok())
                    .unwrap_or(0);
                if let Ok(pid) = pid_s.trim().parse::<u64>() {
                    let ticks_num = ticks.trim().parse::<u64>().unwrap_or(0);
                    let low = name.to_ascii_lowercase();
                    if !low.contains("idle") {
                        active_ticks_sum = active_ticks_sum.saturating_add(ticks_num);
                    }
                    if low.contains("shell")
                        || low.contains("desktop")
                        || low.contains("gpu")
                        || low.contains("display")
                        || pid == 0
                    {
                        ui_ticks_sum = ui_ticks_sum.saturating_add(ticks_num);
                    }
                    let cpu_tenths = if have_prev {
                        let prev = self
                            .prev_task_ticks
                            .iter()
                            .find(|(p, _)| *p == pid)
                            .map(|(_, t)| *t)
                            .unwrap_or(ticks_num);
                        let delta = ticks_num.saturating_sub(prev);
                        ((delta.saturating_mul(1000)) / (elapsed_ticks * cores)).min(1000) as u16
                    } else {
                        0
                    };
                    let raw_mem = ((mem_kib.saturating_mul(1000)) / total_ram_kib).min(1000) as u16;
                    let mem_tenths = if mem_kib > 0 && raw_mem == 0 { 1 } else { raw_mem };
                    next_prev_ticks.push((pid, ticks_num));
                    self.tasks.push(TaskRow {
                        pid,
                        ring: String::from(ring),
                        ticks: String::from(ticks),
                        ticks_num,
                        mem_kib,
                        cpu_tenths,
                        mem_tenths,
                        state: String::from(state),
                        name: String::from(name),
                        kind: String::from(kind),
                    });
                }
            }
        }
        self.prev_task_ticks = next_prev_ticks;

        if let Some(sn) = sn_opt {
            let ram_tenths =
                ((sn.used_ram_kib.saturating_mul(1000)) / sn.total_ram_kib.max(1)).min(1000) as u16;
            self.ram_tenths = ram_tenths;

            if have_prev {
                let d_ticks = active_ticks_sum.saturating_sub(self.prev_active_ticks);
                let d_ctx = sn.context_switches.saturating_sub(self.prev_ctx);
                let tick_load = (d_ticks.saturating_mul(1000)) / (elapsed_ticks * cores);
                let ctx_ps = (d_ctx.saturating_mul(1000)) / dt;
                let ctx_load = (ctx_ps.saturating_mul(4)).min(650);
                self.cpu_tenths = tick_load.max(ctx_load).clamp(10, 995) as u16;

                let d_ui = ui_ticks_sum.saturating_sub(self.prev_ui_ticks);
                let ui_pct = ((d_ui.saturating_mul(100)) / elapsed_ticks).min(100) as u8;
                let base_gpu = ((self.tasks.len() as u8).saturating_mul(2)).min(24);
                self.gpu_pct = ui_pct.max(base_gpu).min(100);

                let d_wr = sn.disk_writes.saturating_sub(self.prev_disk_writes);
                let io_pct = ((d_wr.saturating_mul(1000)) / dt).min(100) as u8;
                self.disk_pct = io_pct;
            } else {
                self.cpu_tenths = 42;
                self.gpu_pct = 8;
                self.disk_pct = 0;
            }

            self.prev_ctx = sn.context_switches;
            self.prev_disk_writes = sn.disk_writes;
            self.prev_active_ticks = active_ticks_sum;
            self.prev_ui_ticks = ui_ticks_sum;
            self.last_sample_ms = now_ms;
            self.snap = sn;
            self.push_history(self.cpu_tenths, self.ram_tenths, self.gpu_pct, self.disk_pct);
        }

        self.services = list_services();
        let theme = libartan_ui::current_theme();
        self.sync_tables(&theme);
    }

    // ── Layout Geometry ─────────────────────────────────────────────────────

    fn sidebar_rect(&self) -> Rect {
        Rect::new(0, CSD_HEADER_H, SIDEBAR_W, (self.height - CSD_HEADER_H).max(120))
    }

    fn sidebar_item_rect(&self, idx: usize) -> Rect {
        Rect::new(12, CSD_HEADER_H + 38 + (idx as i32) * 42, SIDEBAR_W - 24, 36)
    }

    fn sidebar_settings_rect(&self) -> Rect {
        Rect::new(12, self.height - 48, SIDEBAR_W - 24, 36)
    }

    fn content_rect(&self) -> Rect {
        Rect::new(
            SIDEBAR_W,
            CSD_HEADER_H,
            (self.width - SIDEBAR_W).max(240),
            (self.height - CSD_HEADER_H).max(160),
        )
    }

    fn proc_filter_rect(&self) -> Rect {
        let c = self.content_rect();
        Rect::new(c.x + 16, c.y + 12, (c.w - 32).max(140), BUTTON_HEIGHT_COMPACT)
    }

    fn tab_table_rect(&self, top_pad: i32) -> Rect {
        let c = self.content_rect();
        let y = c.y + top_pad;
        Rect::new(
            c.x,
            y,
            c.w.max(200),
            (self.height - y - 82).max(100),
        )
    }

    fn startup_list_rect(&self) -> Rect {
        let c = self.content_rect();
        let y = c.y + 44;
        Rect::new(
            c.x + 16,
            y,
            (c.w - 32).max(180),
            (self.height - y - 84).max(100),
        )
    }

    fn footer_btn_right(&self) -> Rect {
        Rect::new(self.width - 172, self.height - 74, 156, BUTTON_HEIGHT)
    }

    fn footer_btn_left(&self) -> Rect {
        let c = self.content_rect();
        Rect::new(c.x + 16, self.height - 74, 146, BUTTON_HEIGHT)
    }

    fn svc_btn_rects(&self) -> [Rect; 4] {
        let c = self.content_rect();
        let y = self.height - 74;
        let bw = ((c.w - 56) / 4).max(86);
        [
            Rect::new(c.x + 16, y, bw, BUTTON_HEIGHT),
            Rect::new(c.x + 24 + bw, y, bw, BUTTON_HEIGHT),
            Rect::new(c.x + 32 + bw * 2, y, bw, BUTTON_HEIGHT),
            Rect::new(c.x + 40 + bw * 3, y, bw, BUTTON_HEIGHT),
        ]
    }

    // ── Actions ─────────────────────────────────────────────────────────────

    fn try_end_pid(&mut self, pid_opt: Option<u64>) {
        let Some(pid) = pid_opt else {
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
                if self.selected_pid == Some(pid) {
                    self.selected_pid = None;
                }
                if self.selected_app_pid == Some(pid) {
                    self.selected_app_pid = None;
                }
                self.refresh(uptime_ms());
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
                self.status_msg = format!("Protected system service: '{}'", task_name);
                self.status_warn = true;
            }
            KillOutcome::Failed => {
                self.status_msg = format!("PID {} is protected (Ring 0 kernel task)", pid);
                self.status_warn = true;
            }
        }
    }

    fn jump_to_service_by_pid(&mut self, pid: u64) {
        self.tab = TAB_SERVICES;
        self.refresh(uptime_ms());
        if let Some(svc) = self.services.iter().find(|s| s.pid == pid) {
            self.selected_svc_id = Some(svc.id.clone());
            self.status_msg = format!("Selected service '{}' ({})", svc.name, svc.id);
            self.status_warn = false;
            let theme = libartan_ui::current_theme();
            self.sync_tables(&theme);
        }
    }

    fn svc_action(&mut self, act: u32) {
        match act {
            CTX_SVC_START => {
                if let Some(id) = self.selected_svc_id.clone() {
                    if let Some(pid) = start_service(&id) {
                        self.status_msg = format!("Started service '{}' (PID {})", id, pid);
                        self.status_warn = false;
                    } else {
                        self.status_msg = format!("Could not start '{}'", id);
                        self.status_warn = true;
                    }
                    self.refresh(uptime_ms());
                }
            }
            CTX_SVC_STOP => {
                if let Some(id) = self.selected_svc_id.clone() {
                    if stop_service(&id) {
                        self.status_msg = format!("Stopped service '{}'", id);
                        self.status_warn = false;
                    } else {
                        self.status_msg = format!("Service '{}' is not running", id);
                        self.status_warn = true;
                    }
                    self.refresh(uptime_ms());
                }
            }
            CTX_SVC_RESTART => {
                if let Some(id) = self.selected_svc_id.clone() {
                    if let Some(pid) = restart_service(&id) {
                        self.status_msg = format!("Restarted '{}' (new PID {})", id, pid);
                        self.status_warn = false;
                    } else {
                        self.status_msg = format!("Failed to restart '{}'", id);
                        self.status_warn = true;
                    }
                    self.refresh(uptime_ms());
                }
            }
            CTX_SVC_REFRESH => {
                self.refresh(uptime_ms());
                self.status_msg = format!("Refreshed {} service(s)", self.services.len());
                self.status_warn = false;
            }
            _ => {}
        }
    }

    fn toggle_selected_startup(&mut self) {
        let Some(idx) = self.selected_startup else {
            return;
        };
        if let Some(item) = self.startup_items.get_mut(idx) {
            item.enabled = !item.enabled;
            let name = item.name.clone();
            let en = item.enabled;
            if self.save_startup_entries() {
                self.status_msg = format!(
                    "Startup '{}' -> {}",
                    name,
                    if en { "Enabled" } else { "Disabled" }
                );
                self.status_warn = false;
            } else {
                self.status_msg = String::from("Failed to save autostart.cfg");
                self.status_warn = true;
            }
            let theme = libartan_ui::current_theme();
            self.sync_tables(&theme);
        }
    }

    // ── Pointer Dispatch ────────────────────────────────────────────────────

    fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(act) = picked {
                match act {
                    CTX_END_TASK => self.try_end_pid(self.selected_pid),
                    CTX_GOTO_SVC => {
                        if let Some(pid) = self.selected_pid {
                            self.jump_to_service_by_pid(pid);
                        } else {
                            self.tab = TAB_SERVICES;
                        }
                    }
                    CTX_COPY_PROC => {
                        if let Some(pid) = self.selected_pid {
                            if let Some(t) = self.tasks.iter().find(|t| t.pid == pid) {
                                let info = format!(
                                    "PID={} Name={} Ring={} Kind={} CPU={} Mem={} ({} KiB) Ticks={} State={}",
                                    t.pid,
                                    t.name,
                                    t.ring,
                                    t.kind,
                                    format_tenths_pct(t.cpu_tenths),
                                    format_tenths_pct(t.mem_tenths),
                                    t.mem_kib,
                                    t.ticks,
                                    t.state
                                );
                                let _ = clipboard_set(&info);
                                self.status_msg = format!("Copied info for PID {}", pid);
                                self.status_warn = false;
                            }
                        }
                    }
                    CTX_SVC_START | CTX_SVC_STOP | CTX_SVC_RESTART | CTX_SVC_REFRESH => {
                        self.svc_action(act);
                    }
                    _ => {}
                }
                let _ = self.ui.finish(ev);
                return true;
            }
            if consumed {
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        if self.modal.open {
            let res = self.modal.interact(self.width, self.height, &mut self.ui, ev);
            let vis = self.ui.finish(ev);
            match res {
                ModalResult::Confirmed(TAG_PROTECTED_SVC, _) => {
                    if let Some(pid) = self.pending_jump_pid.take() {
                        self.jump_to_service_by_pid(pid);
                    } else {
                        self.tab = TAB_SERVICES;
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

        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let (mx, my) = ev.coords();
        let mut acted = false;
        let mut over_ibeam = false;
        let mut over_interactive = false;

        let side = self.sidebar_rect();
        if side.contains(mx, my) {
            let mut side_btns = Vec::with_capacity(6);
            for i in 0..5 {
                let r = self.sidebar_item_rect(i);
                side_btns.push(r);
                if self.ui.interact(ID_SIDE_TAB_BASE + i as WidgetId, r, ev) {
                    if self.tab != i {
                        self.tab = i;
                        if i == TAB_STARTUP {
                            self.load_startup_entries();
                        }
                        self.refresh(uptime_ms());
                    }
                    acted = true;
                }
            }
            let set_r = self.sidebar_settings_rect();
            side_btns.push(set_r);
            if self.ui.interact(ID_SIDE_SETTINGS, set_r, ev) {
                let _ = spawn_app("/System/Apps/settings.artapp", "");
                self.status_msg = String::from("Opened System Settings");
                self.status_warn = false;
                acted = true;
            }
            if !acted && self.drag.interact(win, side, ev, &side_btns, false) {
                let _ = self.ui.finish(ev);
                return true;
            }
        } else {
            match self.tab {
                TAB_APPLICATIONS => {
                    let tr = self.tab_table_rect(42);
                    let lbls = self.app_col_labels();
                    let cols = [
                        TableColSpec::flex(&lbls[0]),
                        TableColSpec::new(&lbls[1], 68, true, true),
                        TableColSpec::new(&lbls[2], 92, false, true),
                        TableColSpec::new(&lbls[3], 80, true, true),
                        TableColSpec::new(&lbls[4], 88, true, true),
                    ];
                    match self.app_table.interact(tr, &cols, ev) {
                        TableAction::HeaderClicked(_) => {
                            let theme = libartan_ui::current_theme();
                            self.sync_tables(&theme);
                            acted = true;
                        }
                        TableAction::Selected(vis_idx) | TableAction::Activated(vis_idx) => {
                            if let Some(&orig) = self.app_indices.get(vis_idx) {
                                if let Some(t) = self.tasks.get(orig) {
                                    self.selected_app_pid = Some(t.pid);
                                    self.status_msg = format!("Selected {} (PID {})", t.name, t.pid);
                                    self.status_warn = false;
                                }
                            }
                            acted = true;
                        }
                        TableAction::Redraw | TableAction::SelectionChanged => acted = true,
                        _ => {}
                    }
                    over_interactive =
                        self.app_table.hovered_row.is_some() || self.app_table.hovered_col.is_some();
                    if self.ui.interact(ID_END_APP, self.footer_btn_right(), ev) {
                        self.try_end_pid(self.selected_app_pid);
                        acted = true;
                    }
                    if self.ui.interact(ID_APP_REFRESH, self.footer_btn_left(), ev) {
                        self.refresh(uptime_ms());
                        acted = true;
                    }
                }
                TAB_PROCESSES => {
                    let r_filter = self.proc_filter_rect();
                    if r_filter.contains(mx, my) {
                        over_ibeam = true;
                    }
                    let (f_dirty, _) = self.filter.interact(r_filter, ev);
                    if f_dirty {
                        let theme = libartan_ui::current_theme();
                        self.sync_tables(&theme);
                        acted = true;
                    }
                    let tr = self.tab_table_rect(54);
                    let lbls = self.proc_col_labels();
                    let cols = [
                        TableColSpec::flex(&lbls[0]),
                        TableColSpec::new(&lbls[1], 64, true, true),
                        TableColSpec::new(&lbls[2], 76, false, true),
                        TableColSpec::new(&lbls[3], 88, false, true),
                        TableColSpec::new(&lbls[4], 76, true, true),
                        TableColSpec::new(&lbls[5], 84, true, true),
                    ];
                    match self.proc_table.interact(tr, &cols, ev) {
                        TableAction::HeaderClicked(_) => {
                            let theme = libartan_ui::current_theme();
                            self.sync_tables(&theme);
                            acted = true;
                        }
                        TableAction::Selected(vis_idx) | TableAction::Activated(vis_idx) => {
                            if let Some(&orig) = self.visible_tasks.get(vis_idx) {
                                if let Some(t) = self.tasks.get(orig) {
                                    self.selected_pid = Some(t.pid);
                                    self.status_msg = format!("Selected {} (PID {})", t.name, t.pid);
                                    self.status_warn = false;
                                }
                            }
                            acted = true;
                        }
                        TableAction::RightClicked(vis_idx, cx, cy) => {
                            if let Some(&orig) = self.visible_tasks.get(vis_idx) {
                                if let Some(t) = self.tasks.get(orig) {
                                    self.selected_pid = Some(t.pid);
                                }
                            }
                            self.ctx_menu.show(
                                cx,
                                cy,
                                self.width,
                                self.height,
                                vec![
                                    MenuEntry::item(CTX_GOTO_SVC, "Inspect in Services")
                                        .with_icon(IconId::DeviceManager),
                                    MenuEntry::item(CTX_COPY_PROC, "Copy Process Details")
                                        .with_icon(IconId::Notes),
                                    MenuEntry::danger(CTX_END_TASK, "End Selected Process"),
                                ],
                            );
                            let _ = self.ui.finish(ev);
                            return true;
                        }
                        TableAction::Redraw | TableAction::SelectionChanged => acted = true,
                        _ => {}
                    }
                    over_interactive =
                        self.proc_table.hovered_row.is_some() || self.proc_table.hovered_col.is_some();
                    if self.ui.interact(ID_END_TASK, self.footer_btn_right(), ev) {
                        self.try_end_pid(self.selected_pid);
                        acted = true;
                    }
                }
                TAB_SYSTEM => {
                    let c = self.content_rect();
                    if self.drag.interact(win, c, ev, &[], false) {
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                }
                TAB_SERVICES => {
                    let sr = self.tab_table_rect(42);
                    let lbls = self.svc_col_labels();
                    let cols = [
                        TableColSpec::flex(&lbls[0]),
                        TableColSpec::new(&lbls[1], 92, false, true),
                        TableColSpec::new(&lbls[2], 92, false, true),
                        TableColSpec::new(&lbls[3], 64, true, true),
                        TableColSpec::new(&lbls[4], 196, false, true),
                    ];
                    match self.svc_table.interact(sr, &cols, ev) {
                        TableAction::HeaderClicked(_) => {
                            let theme = libartan_ui::current_theme();
                            self.sync_tables(&theme);
                            acted = true;
                        }
                        TableAction::Selected(vis_idx) | TableAction::Activated(vis_idx) => {
                            if let Some(&orig) = self.service_indices.get(vis_idx) {
                                if let Some(s) = self.services.get(orig) {
                                    self.selected_svc_id = Some(s.id.clone());
                                    self.status_msg = format!("{} ({}) — {}", s.name, s.id, s.state);
                                    self.status_warn = false;
                                }
                            }
                            acted = true;
                        }
                        TableAction::RightClicked(vis_idx, cx, cy) => {
                            if let Some(&orig) = self.service_indices.get(vis_idx) {
                                if let Some(s) = self.services.get(orig) {
                                    self.selected_svc_id = Some(s.id.clone());
                                }
                            }
                            self.ctx_menu.show(
                                cx,
                                cy,
                                self.width,
                                self.height,
                                vec![
                                    MenuEntry::item(CTX_SVC_START, "Start Service")
                                        .with_icon(IconId::ArtanLogo),
                                    MenuEntry::item(CTX_SVC_RESTART, "Restart Service")
                                        .with_icon(IconId::Reboot),
                                    MenuEntry::item(CTX_SVC_REFRESH, "Refresh Services")
                                        .with_icon(IconId::DeviceManager)
                                        .with_divider(),
                                    MenuEntry::danger(CTX_SVC_STOP, "Stop Service"),
                                ],
                            );
                            let _ = self.ui.finish(ev);
                            return true;
                        }
                        TableAction::Redraw | TableAction::SelectionChanged => acted = true,
                        _ => {}
                    }
                    over_interactive =
                        self.svc_table.hovered_row.is_some() || self.svc_table.hovered_col.is_some();
                    let btns = self.svc_btn_rects();
                    if self.ui.interact(ID_SVC_START, btns[0], ev) {
                        self.svc_action(CTX_SVC_START);
                        acted = true;
                    }
                    if self.ui.interact(ID_SVC_STOP, btns[1], ev) {
                        self.svc_action(CTX_SVC_STOP);
                        acted = true;
                    }
                    if self.ui.interact(ID_SVC_RESTART, btns[2], ev) {
                        self.svc_action(CTX_SVC_RESTART);
                        acted = true;
                    }
                    if self.ui.interact(ID_SVC_REFRESH, btns[3], ev) {
                        self.svc_action(CTX_SVC_REFRESH);
                        acted = true;
                    }
                }
                TAB_STARTUP => {
                    let lr = self.startup_list_rect();
                    match self.startup_list.interact(lr, ev) {
                        ListAction::Selected(idx) => {
                            self.selected_startup = Some(idx);
                            acted = true;
                        }
                        ListAction::Activated(idx) => {
                            self.selected_startup = Some(idx);
                            self.toggle_selected_startup();
                            acted = true;
                        }
                        ListAction::Redraw => acted = true,
                        _ => {}
                    }
                    if self.ui.interact(ID_STARTUP_TOGGLE, self.footer_btn_right(), ev) {
                        self.toggle_selected_startup();
                        acted = true;
                    }
                    if self.ui.interact(ID_STARTUP_REFRESH, self.footer_btn_left(), ev) {
                        self.load_startup_entries();
                        let theme = libartan_ui::current_theme();
                        self.sync_tables(&theme);
                        acted = true;
                    }
                }
                _ => {}
            }
        }

        win.setCursor(if over_ibeam {
            cursor_kind::IBEAM
        } else if over_interactive || self.ui.hovered.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });
        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }

    // ── Rendering Helpers ───────────────────────────────────────────────────

    fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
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

        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }

    fn draw_sidebar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let side = self.sidebar_rect();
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
                ID_SIDE_TAB_BASE + i as WidgetId,
                self.sidebar_item_rect(i),
                lbl,
                *ic,
                self.tab == i,
                false,
                SidebarStyle::Docked,
            );
        }

        let set_r = self.sidebar_settings_rect();
        draw_sidebar_footer_divider(canvas, theme, side, set_r.y - 8);
        let set_lbl = self.loc.tr("monitor.sidebar.settings", "Settings");
        draw_sidebar_item_styled(
            canvas,
            theme,
            &self.ui,
            ID_SIDE_SETTINGS,
            set_r,
            &set_lbl,
            IconId::Settings,
            false,
            false,
            SidebarStyle::Docked,
        );
    }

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

    fn draw_system_dashboard(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let c = self.content_rect();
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
            [
                ("Filesystem", String::from("AFS (WAL)")),
                ("Writes", format!("{} sect", self.snap.disk_writes)),
                ("Syscalls", format!("{}", self.snap.syscall_count)),
            ],
        );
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
        self.filter.placeholder = self
            .loc
            .tr("monitor.filter", "Filter processes by name or PID...");
        win.setTitle(&self.loc.tr("monitor.title", "System Monitor"));
    }

    fn onThemeChanged(&mut self, _win: &mut ArtanWindow) {
        let theme = libartan_ui::current_theme();
        self.sync_tables(&theme);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        if now_ms.saturating_sub(self.last_sample_ms) >= 900 || self.tasks.is_empty() {
            self.refresh(now_ms);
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
        match self.tab {
            TAB_APPLICATIONS => self.app_table.on_scroll(self.tab_table_rect(42), delta_y),
            TAB_PROCESSES => self.proc_table.on_scroll(self.tab_table_rect(54), delta_y),
            TAB_SERVICES => self.svc_table.on_scroll(self.tab_table_rect(42), delta_y),
            TAB_STARTUP => self.startup_list.on_scroll(self.startup_list_rect(), delta_y),
            _ => false,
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
                        self.tab = TAB_SERVICES;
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
        if self.tab == TAB_PROCESSES && self.filter.focused {
            let r_filter = self.proc_filter_rect();
            match self.filter.handle_key_ex(Some(r_filter), ch) {
                WidgetEvent::TextChanged => {
                    let theme = libartan_ui::current_theme();
                    self.sync_tables(&theme);
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }
        match self.tab {
            TAB_APPLICATIONS => {
                if let WidgetEvent::Selected(v) =
                    self.app_table.handle_key(self.tab_table_rect(42), ch)
                {
                    if let Some(&orig) = self.app_indices.get(v) {
                        self.selected_app_pid = Some(self.tasks[orig].pid);
                    }
                    return true;
                }
            }
            TAB_PROCESSES => {
                if let WidgetEvent::Selected(v) =
                    self.proc_table.handle_key(self.tab_table_rect(54), ch)
                {
                    if let Some(&orig) = self.visible_tasks.get(v) {
                        self.selected_pid = Some(self.tasks[orig].pid);
                    }
                    return true;
                }
            }
            TAB_SERVICES => {
                if let WidgetEvent::Selected(v) =
                    self.svc_table.handle_key(self.tab_table_rect(42), ch)
                {
                    if let Some(&orig) = self.service_indices.get(v) {
                        self.selected_svc_id = Some(self.services[orig].id.clone());
                    }
                    return true;
                }
            }
            TAB_STARTUP => {
                if let WidgetEvent::Selected(idx) =
                    self.startup_list.handle_key(self.startup_list_rect(), ch)
                {
                    self.selected_startup = Some(idx);
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        self.draw_topbar(canvas, theme);
        self.draw_sidebar(canvas, theme);

        let c = self.content_rect();
        match self.tab {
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
                let tr = self.tab_table_rect(42);
                let lbls = self.app_col_labels();
                let cols = [
                    TableColSpec::flex(&lbls[0]),
                    TableColSpec::new(&lbls[1], 68, true, true),
                    TableColSpec::new(&lbls[2], 92, false, true),
                    TableColSpec::new(&lbls[3], 80, true, true),
                    TableColSpec::new(&lbls[4], 88, true, true),
                ];
                self.app_table.draw(canvas, theme, tr, &cols);
                let ref_lbl = self.loc.tr("common.refresh", "Refresh");
                let end_lbl = self.loc.tr("monitor.apps.end_btn", "End Application");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_APP_REFRESH,
                    self.footer_btn_left(),
                    &ref_lbl,
                    ButtonVariant::Standard,
                    1,
                );
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_END_APP,
                    self.footer_btn_right(),
                    &end_lbl,
                    ButtonVariant::Danger,
                    1,
                );
            }
            TAB_PROCESSES => {
                let r_filter = self.proc_filter_rect();
                let f_hov = r_filter.contains(self.ui.mouse_x, self.ui.mouse_y);
                self.filter
                    .draw_styled(canvas, theme, r_filter, self.filter.focused, f_hov, true);
                let tr = self.tab_table_rect(54);
                let lbls = self.proc_col_labels();
                let cols = [
                    TableColSpec::flex(&lbls[0]),
                    TableColSpec::new(&lbls[1], 64, true, true),
                    TableColSpec::new(&lbls[2], 76, false, true),
                    TableColSpec::new(&lbls[3], 88, false, true),
                    TableColSpec::new(&lbls[4], 76, true, true),
                    TableColSpec::new(&lbls[5], 84, true, true),
                ];
                self.proc_table.draw(canvas, theme, tr, &cols);
                let kill_lbl = self.loc.tr("monitor.kill_btn", "End Task");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_END_TASK,
                    self.footer_btn_right(),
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
                let sr = self.tab_table_rect(42);
                let lbls = self.svc_col_labels();
                let cols = [
                    TableColSpec::flex(&lbls[0]),
                    TableColSpec::new(&lbls[1], 92, false, true),
                    TableColSpec::new(&lbls[2], 92, false, true),
                    TableColSpec::new(&lbls[3], 64, true, true),
                    TableColSpec::new(&lbls[4], 196, false, true),
                ];
                self.svc_table.draw(canvas, theme, sr, &cols);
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
                let lr = self.startup_list_rect();
                self.startup_list.draw(canvas, theme, lr, true);
                let ref_lbl = self.loc.tr("common.refresh", "Refresh");
                let tog_lbl = self.loc.tr("monitor.startup.toggle_btn", "Enable / Disable");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_STARTUP_REFRESH,
                    self.footer_btn_left(),
                    &ref_lbl,
                    ButtonVariant::Standard,
                    1,
                );
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_STARTUP_TOGGLE,
                    self.footer_btn_right(),
                    &tog_lbl,
                    ButtonVariant::Primary,
                    1,
                );
            }
            _ => {}
        }

        if self.tab != TAB_SYSTEM && !self.status_msg.is_empty() {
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

fn run(_args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.monitor",
            title: "System Monitor",
            width: 980,
            height: 620,
            min_width: 740,
            min_height: 480,
        },
        MonitorWindow::new(),
    )
}
