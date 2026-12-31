//! # System Monitor Controller (`src/controllers/monitor_controller.rs`)
//!
//! Handles live telemetry sampling, table synchronization, task/service/startup
//! actions, `AppRouter<MonitorTab>` navigation, and pointer/keyboard dispatch.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{
    clipboard_set, cursor_kind, get_sysinfo, getpid, kill_task_checked, list_services, list_tasks,
    path_exists, read_file_vec, restart_service, shell_list_installed_apps, spawn_app,
    start_service, stop_service, sync, uptime_ms, write_file, KillOutcome,
};
use libartan_ui::{
    ArtanWindow, Color, IconId, ListAction, ListItem, MenuEntry, ModalResult, PointerEvent,
    SortDirection, TableAction, TableColSpec, TableRowData, Theme,
};

use crate::app::MonitorWindow;
use crate::data::system_store::{format_tenths_pct, service_icon};
use crate::id;
use crate::models::monitor_model::*;
use crate::views::settings_view;

impl MonitorWindow {
    #[inline]
    pub(crate) fn active_tab(&self) -> usize {
        self.router.current().index()
    }

    pub(crate) fn switch_tab(&mut self, tab: MonitorTab) {
        self.router.push(tab);
        self.rebuild_layout();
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

    pub(crate) fn load_startup_entries(&mut self) {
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

    pub(crate) fn app_col_labels(&self) -> [String; 6] {
        [
            self.loc.tr("monitor.col.app", "Application"),
            self.loc.tr("monitor.col.pid", "PID"),
            self.loc.tr("monitor.col.state", "State"),
            self.loc.tr("monitor.col.cpu", "CPU"),
            self.loc.tr("monitor.col.mem", "Memory"),
            self.loc.tr("monitor.col.disk", "Disk"),
        ]
    }

    pub(crate) fn proc_col_labels(&self) -> [String; 7] {
        [
            self.loc.tr("monitor.col.process", "Process"),
            self.loc.tr("monitor.col.pid", "PID"),
            self.loc.tr("monitor.col.type", "Type"),
            self.loc.tr("monitor.col.state", "State"),
            self.loc.tr("monitor.col.cpu", "CPU"),
            self.loc.tr("monitor.col.mem", "Memory"),
            self.loc.tr("monitor.col.disk", "Disk"),
        ]
    }

    pub(crate) fn svc_col_labels(&self) -> [String; 5] {
        [
            self.loc.tr("monitor.col.service", "Service"),
            self.loc.tr("monitor.col.class", "Class"),
            self.loc.tr("monitor.col.state", "State"),
            self.loc.tr("monitor.col.pid", "PID"),
            self.loc.tr("monitor.col.status", "Status"),
        ]
    }

    pub(crate) fn sync_tables(&mut self, theme: &Theme) {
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
                5 => ta.disk_tenths.cmp(&tb.disk_tenths).then_with(|| ta.disk_bytes.cmp(&tb.disk_bytes)),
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
                        format_tenths_pct(t.disk_tenths),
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

        // 2. Processes Table (all tasks with live filter, prefs & column sorting)
        let q = self.filter.text.trim().to_ascii_lowercase();
        let show_kernel = self.prefs.show_kernel_tasks;
        let show_svc = self.prefs.show_service_tasks;
        self.visible_tasks.clear();
        for (i, t) in self.tasks.iter().enumerate() {
            if !show_kernel && t.ring == "R0" {
                continue;
            }
            if !show_svc && t.kind == "SVC" {
                continue;
            }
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
                6 => ta.disk_tenths.cmp(&tb.disk_tenths).then_with(|| ta.disk_bytes.cmp(&tb.disk_bytes)),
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
                        format_tenths_pct(t.disk_tenths),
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
                .with_icon(service_icon(&s.class_name))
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

    pub(crate) fn refresh(&mut self, now_ms: u64) {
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
        let mut total_disk_delta: u64 = 0;
        let mut next_prev_ticks: Vec<(u64, u64)> = Vec::new();
        let mut next_prev_disk: Vec<(u64, u64)> = Vec::new();
        const DISK_REF_BPS: u64 = 4_194_304; // 4 MiB/s virtual disk reference throughput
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
                let disk_bytes = parts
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
                    let disk_tenths = if have_prev {
                        let prev_d = self
                            .prev_task_disk
                            .iter()
                            .find(|(p, _)| *p == pid)
                            .map(|(_, b)| *b)
                            .unwrap_or(disk_bytes);
                        let delta_d = disk_bytes.saturating_sub(prev_d);
                        total_disk_delta = total_disk_delta.saturating_add(delta_d);
                        if delta_d == 0 {
                            0
                        } else {
                            let bps = (delta_d.saturating_mul(1000)) / dt.max(1);
                            let raw_d = ((bps.saturating_mul(1000)) / DISK_REF_BPS).min(1000) as u16;
                            raw_d.max(1)
                        }
                    } else {
                        0
                    };
                    let raw_mem = ((mem_kib.saturating_mul(1000)) / total_ram_kib).min(1000) as u16;
                    let mem_tenths = if mem_kib > 0 && raw_mem == 0 { 1 } else { raw_mem };
                    next_prev_ticks.push((pid, ticks_num));
                    next_prev_disk.push((pid, disk_bytes));
                    self.tasks.push(TaskRow {
                        pid,
                        ring: String::from(ring),
                        ticks: String::from(ticks),
                        ticks_num,
                        mem_kib,
                        disk_bytes,
                        cpu_tenths,
                        mem_tenths,
                        disk_tenths,
                        state: String::from(state),
                        name: String::from(name),
                        kind: String::from(kind),
                    });
                }
            }
        }
        self.prev_task_ticks = next_prev_ticks;
        self.prev_task_disk = next_prev_disk;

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
                let wr_pct = ((d_wr.saturating_mul(1000)) / dt).min(100) as u8;
                let task_bps = (total_disk_delta.saturating_mul(1000)) / dt.max(1);
                let task_io_pct = if total_disk_delta > 0 {
                    (((task_bps.saturating_mul(100)) / DISK_REF_BPS).min(100) as u8).max(1)
                } else {
                    0
                };
                self.disk_pct = wr_pct.max(task_io_pct);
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

    // ── Run New Task Launcher ───────────────────────────────────────────────

    pub(crate) fn prompt_run_new_task(&mut self, win: &ArtanWindow) {
        let title = self.loc.tr("monitor.run_task.title", "Run New Task");
        let prompt = self.loc.tr(
            "monitor.run_task.prompt",
            "Type an app name or path with optional arguments (e.g. notepad /Artan/Users/ReadMe.txt):",
        );
        if !win.inputDialog(TAG_RUN_TASK, 0, &title, &prompt, "") {
            let ok_lbl = self.loc.tr("monitor.run_task.ok", "Run");
            self.modal.open_prompt(
                TAG_RUN_TASK,
                &title,
                &prompt,
                "",
                "appname -arg",
                &ok_lbl,
            );
        }
    }

    fn split_command_line(raw: &str) -> (&str, &str) {
        let trimmed = raw.trim();
        if let Some(rest) = trimmed.strip_prefix('"') {
            if let Some(end_q) = rest.find('"') {
                return (&rest[..end_q], rest[end_q + 1..].trim());
            }
        }
        match trimmed.find(|c: char| c.is_whitespace()) {
            Some(i) => (&trimmed[..i], trimmed[i..].trim()),
            None => (trimmed, ""),
        }
    }

    pub(crate) fn run_new_task_cmd(&mut self, raw: &str) {
        let (tok, args) = Self::split_command_line(raw);
        if tok.is_empty() {
            return;
        }

        // Script (.artsc) launch via Terminal
        if tok.to_ascii_lowercase().ends_with(".artsc") && path_exists(tok) {
            let term_arg = format!("--run {}", tok);
            if let Some(pid) = spawn_app("/System/Apps/terminal.artapp", &term_arg) {
                self.status_msg = self.loc.tr_fmt(
                    "monitor.run_task.started",
                    "Started '{name}' (PID {pid})",
                    &[("name", tok), ("pid", &format!("{}", pid))],
                );
                self.status_warn = false;
                self.refresh(uptime_ms());
                return;
            }
        }

        let mut resolved: Option<String> = None;
        if tok.starts_with('/') {
            if path_exists(tok) {
                resolved = Some(String::from(tok));
            }
        } else {
            let tok_low = tok.to_ascii_lowercase();
            let tok_stem = tok_low
                .strip_suffix(".artapp")
                .or_else(|| tok_low.strip_suffix(".elf"))
                .unwrap_or(&tok_low);
            for app in shell_list_installed_apps() {
                let leaf = app.path.rsplit('/').next().unwrap_or("");
                let leaf_low = leaf.to_ascii_lowercase();
                let leaf_stem = leaf_low.strip_suffix(".artapp").unwrap_or(&leaf_low);
                if leaf_stem == tok_stem
                    || leaf_low == tok_low
                    || app.name.eq_ignore_ascii_case(tok)
                {
                    resolved = Some(app.path);
                    break;
                }
            }
            if resolved.is_none() {
                let candidates = [
                    format!("/System/Apps/{}", tok),
                    format!("/System/Apps/{}.artapp", tok_stem),
                    format!("/Data/Apps/{}/{}.artapp", tok_stem, tok_stem),
                ];
                for cand in &candidates {
                    if path_exists(cand) {
                        resolved = Some(cand.clone());
                        break;
                    }
                }
            }
        }

        if let Some(path) = resolved {
            if let Some(pid) = spawn_app(&path, args) {
                let leaf = path.rsplit('/').next().unwrap_or(&path);
                let label = leaf.strip_suffix(".artapp").unwrap_or(leaf);
                self.status_msg = self.loc.tr_fmt(
                    "monitor.run_task.started",
                    "Started '{name}' (PID {pid})",
                    &[("name", label), ("pid", &format!("{}", pid))],
                );
                self.status_warn = false;
                self.refresh(uptime_ms());
                return;
            }
        }

        self.status_msg = self.loc.tr_fmt(
            "monitor.run_task.not_found",
            "Could not start '{name}' (application not found)",
            &[("name", tok)],
        );
        self.status_warn = true;
    }

    // ── Layout Geometry ─────────────────────────────────────────────────────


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

    pub(crate) fn jump_to_service_by_pid(&mut self, pid: u64) {
        self.switch_tab(MonitorTab::Services);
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

    pub(crate) fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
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
                            self.switch_tab(MonitorTab::Services);
                        }
                    }
                    CTX_COPY_PROC => {
                        if let Some(pid) = self.selected_pid {
                            if let Some(t) = self.tasks.iter().find(|t| t.pid == pid) {
                                let info = format!(
                                    "PID={} Name={} Ring={} Kind={} CPU={} Mem={} ({} KiB) Disk={} Ticks={} State={}",
                                    t.pid,
                                    t.name,
                                    t.ring,
                                    t.kind,
                                    format_tenths_pct(t.cpu_tenths),
                                    format_tenths_pct(t.mem_tenths),
                                    t.mem_kib,
                                    format_tenths_pct(t.disk_tenths),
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
                        self.switch_tab(MonitorTab::Services);
                    }
                    return true;
                }
                ModalResult::Confirmed(TAG_RUN_TASK, val) => {
                    self.run_new_task_cmd(&val);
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

        if self.settings_open {
            let area = self.settings_area();
            let res = settings_view::handle_settings_pointer(
                area,
                &mut self.ui,
                &mut self.prefs,
                &mut self.settings_cat,
                &mut self.num_refresh_ms,
                &mut self.num_row_height,
                &mut self.settings_scroll,
                ev,
            );
            if res.close_settings {
                self.settings_open = false;
            }
            if res.open_sys_settings {
                let _ = spawn_app("/System/Apps/settings.artapp", "");
                self.status_msg = String::from("Opened System Settings");
                self.status_warn = false;
            }
            if res.prefs_changed {
                self.apply_prefs_live();
            }
            win.setCursor(if res.over_ibeam {
                cursor_kind::IBEAM
            } else if self.ui.hovered.is_some() {
                cursor_kind::HAND
            } else {
                cursor_kind::ARROW
            });
            let vis = self.ui.finish(ev);
            return res.dirty || vis;
        }

        let (mx, my) = ev.coords();
        let mut acted = false;
        let mut over_ibeam = false;
        let mut over_interactive = false;

        let side = self.tree.rectOf(id::SIDEBAR);
        if side.contains(mx, my) {
            let mut side_btns = Vec::with_capacity(6);
            for i in 0..5 {
                let r = self.tree.rectOf(id::side_tab(i));
                side_btns.push(r);
                if self.ui.interact(id::side_tab(i), r, ev) {
                    if self.active_tab() != i {
                        self.switch_tab(MonitorTab::from_index(i));
                        if i == TAB_STARTUP {
                            self.load_startup_entries();
                        }
                        self.refresh(uptime_ms());
                    }
                    acted = true;
                }
            }
            let set_r = self.tree.rectOf(id::SIDE_SETTINGS);
            side_btns.push(set_r);
            if self.ui.interact(id::SIDE_SETTINGS, set_r, ev) {
                self.settings_open = !self.settings_open;
                acted = true;
            }
            if !acted && self.drag.interact(win, side, ev, &side_btns, false) {
                let _ = self.ui.finish(ev);
                return true;
            }
        } else {
            match self.active_tab() {
                TAB_APPLICATIONS => {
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
                    if self.tree.interact(&mut self.ui, id::BTN_NEW_TASK, ev) {
                        self.prompt_run_new_task(win);
                        acted = true;
                    }
                    if self.tree.interact(&mut self.ui, id::BTN_END_APP, ev) {
                        self.try_end_pid(self.selected_app_pid);
                        acted = true;
                    }
                    if self.tree.interact(&mut self.ui, id::BTN_APP_REFRESH, ev) {
                        self.refresh(uptime_ms());
                        acted = true;
                    }
                }
                TAB_PROCESSES => {
                    let r_filter = self.tree.rectOf(id::PROC_FILTER);
                    if r_filter.contains(mx, my) {
                        over_ibeam = true;
                    }
                    let (f_dirty, _) = self.filter.interact(r_filter, ev);
                    if f_dirty {
                        let theme = libartan_ui::current_theme();
                        self.sync_tables(&theme);
                        acted = true;
                    }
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
                    if self.tree.interact(&mut self.ui, id::BTN_NEW_TASK, ev) {
                        self.prompt_run_new_task(win);
                        acted = true;
                    }
                    if self.tree.interact(&mut self.ui, id::BTN_END_TASK, ev) {
                        self.try_end_pid(self.selected_pid);
                        acted = true;
                    }
                }
                TAB_SYSTEM => {
                    let c = self.tree.rectOf(id::CONTENT);
                    if self.drag.interact(win, c, ev, &[], false) {
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                }
                TAB_SERVICES => {
                    let sr = self.tree.rectOf(id::TAB_TABLE);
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
                    let btns = [self.tree.rectOf(id::BTN_SVC_START), self.tree.rectOf(id::BTN_SVC_STOP), self.tree.rectOf(id::BTN_SVC_RESTART), self.tree.rectOf(id::BTN_SVC_REFRESH)];
                    if self.ui.interact(id::BTN_SVC_START, btns[0], ev) {
                        self.svc_action(CTX_SVC_START);
                        acted = true;
                    }
                    if self.ui.interact(id::BTN_SVC_STOP, btns[1], ev) {
                        self.svc_action(CTX_SVC_STOP);
                        acted = true;
                    }
                    if self.ui.interact(id::BTN_SVC_RESTART, btns[2], ev) {
                        self.svc_action(CTX_SVC_RESTART);
                        acted = true;
                    }
                    if self.ui.interact(id::BTN_SVC_REFRESH, btns[3], ev) {
                        self.svc_action(CTX_SVC_REFRESH);
                        acted = true;
                    }
                }
                TAB_STARTUP => {
                    let lr = self.tree.rectOf(id::STARTUP_LIST);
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
                    if self.tree.interact(&mut self.ui, id::BTN_STARTUP_TOGGLE, ev) {
                        self.toggle_selected_startup();
                        acted = true;
                    }
                    if self.tree.interact(&mut self.ui, id::BTN_STARTUP_REFRESH, ev) {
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

}
