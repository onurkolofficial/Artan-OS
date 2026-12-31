//! # System Monitor Application Window Bridge (`src/app.rs`)

use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan::{uptime_ms, ServiceRecord, SystemInfoSnapshot};
use libartan_ui::{
    ctrl_held, keys, AppHandler, AppRouter, ArtanApp, ArtanWindow, Canvas, ContextMenuState,
    CsdState, DragRegionState, ListView, ModalDialog, ModalResult, NumberInput, PointerEvent, Rect,
    ScrollState, SortDirection, TableView, TextInput, Theme, UiState, ViewTree, WidgetEvent,
    WindowConfig, CSD_HEADER_H,
};

use crate::id;
use crate::layouts::monitor_layout::MonitorLayout;
use crate::models::monitor_model::*;
use crate::views::settings_view;

pub(crate) struct MonitorWindow {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) modal: ModalDialog,
    pub(crate) filter: TextInput,
    pub(crate) loc: LocaleCatalog,
    pub(crate) settings_store: AppSettings,
    pub(crate) prefs: MonitorPrefs,
    pub(crate) settings_open: bool,
    pub(crate) settings_cat: MonitorSettingsCat,
    pub(crate) settings_scroll: ScrollState,
    pub(crate) num_refresh_ms: NumberInput,
    pub(crate) num_row_height: NumberInput,
    pub(crate) hw: HardwareMeta,
    pub(crate) snap: SystemInfoSnapshot,
    pub(crate) tasks: Vec<TaskRow>,
    pub(crate) app_indices: Vec<usize>,
    pub(crate) visible_tasks: Vec<usize>,
    pub(crate) services: Vec<ServiceRecord>,
    pub(crate) service_indices: Vec<usize>,
    pub(crate) startup_items: Vec<StartupItem>,
    pub(crate) app_table: TableView,
    pub(crate) proc_table: TableView,
    pub(crate) svc_table: TableView,
    pub(crate) startup_list: ListView,
    pub(crate) selected_app_pid: Option<u64>,
    pub(crate) selected_pid: Option<u64>,
    pub(crate) selected_svc_id: Option<String>,
    pub(crate) selected_startup: Option<usize>,
    pub(crate) pending_jump_pid: Option<u64>,
    pub(crate) last_sample_ms: u64,
    pub(crate) prev_task_ticks: Vec<(u64, u64)>,
    pub(crate) prev_task_disk: Vec<(u64, u64)>,
    pub(crate) prev_ctx: u64,
    pub(crate) prev_disk_writes: u64,
    pub(crate) prev_active_ticks: u64,
    pub(crate) prev_ui_ticks: u64,
    pub(crate) cpu_tenths: u16,
    pub(crate) ram_tenths: u16,
    pub(crate) gpu_pct: u8,
    pub(crate) disk_pct: u8,
    pub(crate) cpu_hist: [u16; HIST_LEN],
    pub(crate) ram_hist: [u16; HIST_LEN],
    pub(crate) gpu_hist: [u8; HIST_LEN],
    pub(crate) disk_hist: [u8; HIST_LEN],
    pub(crate) hist_count: usize,
    pub(crate) status_msg: String,
    pub(crate) status_warn: bool,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) router: AppRouter<MonitorTab>,
    pub(crate) tree: ViewTree,
}

impl MonitorWindow {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.monitor");
        let settings_store = AppSettings::load("artan.monitor");
        let prefs = MonitorPrefs::load(&settings_store);
        let mut filter =
            TextInput::new(&loc.tr("monitor.filter", "Filter processes by name or PID..."))
                .with_max_len(40);
        filter.leading_icon = Some("search");
        filter.show_clear_btn = true;
        let hw = HardwareMeta::probe();
        let mut proc_table = TableView::new().with_empty_text("No matching tasks");
        proc_table.set_sort(1, SortDirection::Ascending); // Default sort by PID
        proc_table.row_height = prefs.row_height;
        let mut app_table = TableView::new().with_empty_text("No user applications running");
        app_table.set_sort(0, SortDirection::Ascending);
        app_table.row_height = prefs.row_height;
        let mut svc_table = TableView::new().with_empty_text("No .artdrv services discovered");
        svc_table.set_sort(0, SortDirection::Ascending);
        svc_table.row_height = prefs.row_height;

        let num_refresh_ms = NumberInput::new(prefs.refresh_ms, 250, 5000)
            .with_step(100)
            .with_suffix("ms");
        let num_row_height = NumberInput::new(prefs.row_height, 28, 52)
            .with_step(2)
            .with_suffix("px");
        let init_tab = MonitorTab::from_index(prefs.default_tab);

        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            filter,
            loc,
            settings_store,
            prefs,
            settings_open: false,
            settings_cat: MonitorSettingsCat::General,
            settings_scroll: ScrollState::new(),
            num_refresh_ms,
            num_row_height,
            router: AppRouter::new(init_tab),
            tree: ViewTree::new(),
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
            prev_task_disk: Vec::new(),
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

    pub(crate) fn rebuild_layout(&mut self) {
        let tab = self.active_tab();
        MonitorLayout::build(&mut self.tree, self.width, self.height, tab);
    }

    #[inline]
    pub(crate) fn settings_area(&self) -> Rect {
        Rect::new(
            10,
            CSD_HEADER_H + 8,
            (self.width - 20).max(160),
            (self.height - CSD_HEADER_H - 16).max(120),
        )
    }

    pub(crate) fn apply_prefs_live(&mut self) {
        let rh = self.prefs.row_height.clamp(28, 52);
        self.app_table.row_height = rh;
        self.proc_table.row_height = rh;
        self.svc_table.row_height = rh;
        self.prefs.save(&mut self.settings_store);
        let theme = libartan_ui::current_theme();
        self.sync_tables(&theme);
    }
}

impl AppHandler for MonitorWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        self.rebuild_layout();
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
        self.rebuild_layout();
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        let interval = self.prefs.refresh_ms.clamp(250, 5000) as u64;
        if now_ms.saturating_sub(self.last_sample_ms) >= interval || self.tasks.is_empty() {
            self.refresh(now_ms);
            return true;
        }
        false
    }

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if tag == TAG_RUN_TASK && accepted {
            self.run_new_task_cmd(value);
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

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        if self.settings_open {
            let area = self.settings_area();
            let (dirty, prefs_changed) = settings_view::scroll_settings_wheel(
                area,
                self.settings_cat,
                &mut self.prefs,
                &mut self.num_refresh_ms,
                &mut self.num_row_height,
                &mut self.settings_scroll,
                x,
                y,
                delta_y,
            );
            if prefs_changed {
                self.apply_prefs_live();
            }
            return dirty;
        }
        match self.active_tab() {
            TAB_APPLICATIONS => self.app_table.on_scroll(self.tree.rectOf(id::TAB_TABLE), delta_y),
            TAB_PROCESSES => self.proc_table.on_scroll(self.tree.rectOf(id::TAB_TABLE), delta_y),
            TAB_SERVICES => self.svc_table.on_scroll(self.tree.rectOf(id::TAB_TABLE), delta_y),
            TAB_STARTUP => self.startup_list.on_scroll(self.tree.rectOf(id::STARTUP_LIST), delta_y),
            _ => false,
        }
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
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
                _ => return dirty,
            }
        }
        if ch == ',' && ctrl_held() {
            self.settings_open = !self.settings_open;
            return true;
        }
        if self.settings_open {
            let (consumed, prefs_changed) = settings_view::handle_settings_key(
                &mut self.prefs,
                self.settings_cat,
                &mut self.num_refresh_ms,
                &mut self.num_row_height,
                ch,
            );
            if prefs_changed {
                self.apply_prefs_live();
            }
            if consumed {
                return true;
            }
            if ch == keys::ESC {
                self.settings_open = false;
                return true;
            }
            return false;
        }
        if ch == keys::CTRL_N {
            self.prompt_run_new_task(win);
            return true;
        }
        if ch == keys::CTRL_F {
            if self.active_tab() != TAB_PROCESSES {
                self.switch_tab(MonitorTab::Processes);
            }
            self.filter.focused = true;
            return true;
        }
        if ch == keys::F5 {
            self.refresh(uptime_ms());
            return true;
        }
        if self.active_tab() == TAB_PROCESSES && self.filter.focused {
            let r_filter = self.tree.rectOf(id::PROC_FILTER);
            match self.filter.handle_key_ex(Some(r_filter), ch) {
                WidgetEvent::TextChanged => {
                    let theme = libartan_ui::current_theme();
                    self.sync_tables(&theme);
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }
        match self.active_tab() {
            TAB_APPLICATIONS => {
                if let WidgetEvent::Selected(v) =
                    self.app_table.handle_key(self.tree.rectOf(id::TAB_TABLE), ch)
                {
                    if let Some(&orig) = self.app_indices.get(v) {
                        self.selected_app_pid = Some(self.tasks[orig].pid);
                    }
                    return true;
                }
            }
            TAB_PROCESSES => {
                if let WidgetEvent::Selected(v) =
                    self.proc_table.handle_key(self.tree.rectOf(id::TAB_TABLE), ch)
                {
                    if let Some(&orig) = self.visible_tasks.get(v) {
                        self.selected_pid = Some(self.tasks[orig].pid);
                    }
                    return true;
                }
            }
            TAB_SERVICES => {
                if let WidgetEvent::Selected(v) =
                    self.svc_table.handle_key(self.tree.rectOf(id::TAB_TABLE), ch)
                {
                    if let Some(&orig) = self.service_indices.get(v) {
                        self.selected_svc_id = Some(self.services[orig].id.clone());
                    }
                    return true;
                }
            }
            TAB_STARTUP => {
                if let WidgetEvent::Selected(idx) =
                    self.startup_list.handle_key(self.tree.rectOf(id::STARTUP_LIST), ch)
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
        self.render_main(canvas, theme);
    }
}

pub fn run(_args: &str) -> i32 {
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
