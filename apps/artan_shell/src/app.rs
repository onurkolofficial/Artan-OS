use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    cursor_kind, datetime, shell_cmd, shell_get_work_area, shell_mutate, shell_register_panel,
    uptime_ms, ShellRegion, WorkAreaInfo,
};
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, Color, Rect, Theme, Tooltip, ViewTree, WindowConfig,
};

use crate::layouts::panel_layout::{PanelDrag, PanelHit, PanelLayout};
use crate::models::shell_state::ShellState;
use crate::views::file_ops_view::FileOpsOverlay;
use crate::views::launcher_view::LauncherOverlay;
use crate::views::popups_view::{CalendarOverlay, NotificationsOverlay, QuickSettingsOverlay};

pub(crate) struct ShellApp {
    pub(crate) sw: i32,
    pub(crate) sh: i32,
    pub(crate) st: ShellState,
    pub(crate) launcher: LauncherOverlay,
    pub(crate) qs: QuickSettingsOverlay,
    pub(crate) cal: CalendarOverlay,
    pub(crate) notif: NotificationsOverlay,
    pub(crate) fop: FileOpsOverlay,
    pub(crate) tooltip: Tooltip,
    pub(crate) hovered_panel: PanelHit,
    pub(crate) dock_drag: Option<PanelDrag>,
    pub(crate) last_dock_hover: Option<(Vec<u32>, Rect)>,
    pub(crate) last_sec: u8,
    pub(crate) last_min: u8,
    pub(crate) last_toast_poll_ms: u64,
    pub(crate) last_regions: Vec<ShellRegion>,
    pub(crate) last_modal: bool,
    pub(crate) last_capture: bool,
    pub(crate) tree: ViewTree,
}


impl ShellApp {
    fn new(sw: i32, sh: i32, cli_safe_mode: bool) -> Self {
        let mut st = ShellState::new();
        st.cli_safe_mode = cli_safe_mode;
        st.safe_mode = cli_safe_mode;
        Self {
            sw: sw.max(320),
            sh: sh.max(240),
            st,
            launcher: LauncherOverlay::new(),
            qs: QuickSettingsOverlay::new(),
            cal: CalendarOverlay::new(),
            notif: NotificationsOverlay::new(),
            fop: FileOpsOverlay::new(),
            tooltip: Tooltip::new(),
            hovered_panel: PanelHit::None,
            dock_drag: None,
            last_dock_hover: None,
            last_sec: 255,
            last_min: 255,
            last_toast_poll_ms: 0,
            last_regions: Vec::new(),
            last_modal: false,
            last_capture: false,
            tree: ViewTree::new(),
        }
    }
}



impl AppHandler for ShellApp {
    fn onCreate(&mut self, _win: &mut ArtanWindow) {
        let _ = shell_register_panel();
        self.st.refresh();
        self.fop.sync_jobs(&self.st);
        let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
        self.sync_regions(&layout);
    }

    fn onWorkAreaChanged(
        &mut self,
        _win: &mut ArtanWindow,
        _x: i32,
        _y: i32,
        width: i32,
        height: i32,
    ) {
        self.sw = width.max(320);
        self.sh = height.max(240);
        self.close_all_overlays();
        self.st.refresh();
        self.last_regions.clear();
        let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
        self.sync_regions(&layout);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.sw = width.max(320);
        self.sh = height.max(240);
        let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
        self.sync_regions(&layout);
    }

    fn onLanguageChanged(&mut self, _win: &mut ArtanWindow) {
        self.st.refresh();
        self.launcher.reload_apps(&self.st);
    }

    fn onThemeChanged(&mut self, _win: &mut ArtanWindow) {
        self.st.refresh();
    }

    fn onShellCommand(&mut self, _win: &mut ArtanWindow, cmd: i32) -> bool {
        match cmd {
            shell_cmd::TOGGLE_START_MENU => {
                let was_open = self.launcher.open;
                self.close_all_overlays();
                if !was_open {
                    self.st.refresh();
                    self.launcher.open(&self.st);
                }
                let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
                self.sync_regions(&layout);
                true
            }
            shell_cmd::TOGGLE_CALENDAR => {
                let was_open = self.cal.open;
                self.close_all_overlays();
                if !was_open {
                    self.cal.open_now();
                }
                let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
                self.sync_regions(&layout);
                true
            }
            shell_cmd::TOGGLE_QUICK_SETTINGS => {
                let was_open = self.qs.open;
                self.close_all_overlays();
                if !was_open {
                    self.st.refresh();
                    self.qs.open = true;
                }
                let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
                self.sync_regions(&layout);
                true
            }
            shell_cmd::TOGGLE_NOTIFICATIONS => {
                let was_open = self.notif.open;
                self.close_all_overlays();
                if !was_open {
                    let _ = shell_mutate("notif markread");
                    self.st.refresh();
                    self.notif.scroll_y = 0;
                    self.notif.open = true;
                }
                let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
                self.sync_regions(&layout);
                true
            }
            shell_cmd::DISMISS_OVERLAYS => {
                if self.has_modal() {
                    self.close_all_overlays();
                    let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
                    self.sync_regions(&layout);
                    return true;
                }
                false
            }
            shell_cmd::STATE_CHANGED => {
                self.st.refresh();
                self.fop.sync_jobs(&self.st);
                self.last_regions.clear();
                let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
                self.sync_regions(&layout);
                true
            }
            shell_cmd::SIMULATE_CRASH => {
                // Deliberate Ring 3 fault to verify Shell Watchdog auto-recovery of `artan.shell` live.
                unsafe {
                    core::ptr::write_volatile(0x20 as *mut u64, 0xCAFE_BABE);
                }
                false
            }
            _ => false,
        }
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        let mut dirty = false;
        if self.qs.open && self.qs.poll_long_press(now_ms) {
            self.st.refresh();
            dirty = true;
        }
        if self.tooltip.update(now_ms) {
            dirty = true;
        }
        if let Some(dt) = datetime() {
            let clock_ticked = if self.st.clock_show_seconds {
                dt.second != self.last_sec
            } else {
                dt.minute != self.last_min
            };
            if clock_ticked {
                self.last_sec = dt.second;
                self.last_min = dt.minute;
                self.st.refresh();
                self.fop.sync_jobs(&self.st);
                dirty = true;
            }
        }
        if (!self.st.toasts.is_empty() || self.st.recording || !self.st.file_ops.is_empty())
            && now_ms.saturating_sub(self.last_toast_poll_ms) >= 180
        {
            self.last_toast_poll_ms = now_ms;
            self.st.refresh();
            self.fop.sync_jobs(&self.st);
            dirty = true;
        }
        if dirty {
            let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
            self.sync_regions(&layout);
        }
        dirty
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, left_held: bool) -> bool {
        if x < 0 || y < 0 {
            win.setCursor(cursor_kind::ARROW);
            self.sync_dock_hover(None);
            let mut dirty = false;
            if self.tooltip.clear() {
                let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
                self.sync_regions(&layout);
                dirty = true;
            }
            if self.hovered_panel != PanelHit::None {
                self.hovered_panel = PanelHit::None;
                dirty = true;
            }
            return dirty;
        }

        let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
        if let Some(ref mut d) = self.dock_drag {
            if left_held {
                if (x - d.start_x).abs() > 8 {
                    d.active = true;
                    if self.last_dock_hover.take().is_some() {
                        let _ = shell_mutate("dock_hover dismiss");
                    }
                }
                if d.cur_x != x {
                    d.cur_x = x;
                    return true;
                }
                return false;
            }
        }

        let mut dirty = false;
        if self.launcher.open
            && self
                .launcher
                .on_mouse_move(win, x, y, left_held, self.sw, self.sh, &self.st)
        {
            dirty = true;
            if !self.launcher.open {
                // Drag started -> launcher closed immediately; release modal/capture regions!
                self.sync_regions(&layout);
            }
        }
        if self.qs.open && self.qs.on_mouse_move(x, y, left_held, self.sw, self.sh, layout.tray_rect, &mut self.st) {
            dirty = true;
        }
        if self.cal.open && self.cal.on_mouse_move(x, y, self.sw, self.sh, layout.clock_rect, &self.st) {
            dirty = true;
        }
        if self.notif.open && self.notif.on_mouse_move(x, y, self.sw, self.sh, &self.st) {
            dirty = true;
        }
        if self.fop.on_mouse_move(x, y, self.sw, self.sh, &self.st) {
            dirty = true;
        }

        let nh = if self.launcher.is_fullscreen(&self.st) {
            PanelHit::None
        } else {
            layout.hit_test(x, y)
        };
        if !self.has_modal() && self.dock_drag.is_none() {
            if let PanelHit::DockItem(idx) = nh {
                if let Some(slot) = layout.dock_slots.get(idx) {
                    if !slot.win_ids.is_empty() {
                        self.sync_dock_hover(Some((slot.win_ids.clone(), slot.rect)));
                    } else {
                        self.sync_dock_hover(None);
                    }
                } else {
                    self.sync_dock_hover(None);
                }
            } else {
                self.sync_dock_hover(None);
            }
        } else {
            self.dismiss_dock_hover();
        }
        win.setCursor(if nh != PanelHit::None
            || self.fop.is_hovering()
            || (self.launcher.open && self.launcher.is_hovering())
            || (self.has_modal() && !self.launcher.is_fullscreen(&self.st))
        {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });
        if nh != self.hovered_panel {
            self.hovered_panel = nh.clone();
            dirty = true;
        }
        if self.update_panel_tooltip(&layout, &nh, uptime_ms()) {
            self.sync_regions(&layout);
            dirty = true;
        }
        dirty
    }

    fn onMouseDown(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        let _ = self.tooltip.clear();
        let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
        let phit = if self.launcher.is_fullscreen(&self.st) {
            PanelHit::None
        } else {
            layout.hit_test(x, y)
        };

        // Right-click (`button == 2`) -> Launcher App Context Menu, 44px Dockbar item, or Panel context menu!
        if button == 2 {
            if self.launcher.open {
                if let Some((app_id, app_path, app_name)) =
                    self.launcher.hit_test_app_context(x, y, self.sw, self.sh, &self.st)
                {
                    let safe_name = app_name.replace('|', " ");
                    let _ = shell_mutate(&format!(
                        "ctx_launcher {}|{}|{} {} {}",
                        app_id, app_path, safe_name, x, y
                    ));
                    return true;
                }
            }
            self.close_all_overlays();
            if let PanelHit::DockItem(idx) = phit {
                if let Some(slot) = layout.dock_slots.get(idx) {
                    let pk = slot.pinned_key.as_deref().unwrap_or("");
                    let mut wids = String::new();
                    for (i, id) in slot.win_ids.iter().enumerate() {
                        if i > 0 {
                            wids.push(',');
                        }
                        wids.push_str(&format!("{}", id));
                    }
                    let _ = shell_mutate(&format!(
                        "ctx_dock {}|{}|{}|{} {} {}",
                        slot.app_id, slot.launch_path, pk, wids, x, y
                    ));
                    self.sync_regions(&layout);
                    return true;
                }
            }
            let _ = shell_mutate(&format!("ctx_panel {} {}", x, y));
            self.sync_regions(&layout);
            return true;
        }
        if button != 1 {
            return false;
        }

        // 1. Top / Bottom panel buttons always respond cleanly (even while another popup is open)
        match phit {
            PanelHit::Brand => {
                let was = self.launcher.open;
                self.close_all_overlays();
                if !was {
                    self.st.refresh();
                    self.launcher.open(&self.st);
                }
                self.sync_regions(&layout);
                return true;
            }
            PanelHit::Clock => {
                let was = self.cal.open;
                self.close_all_overlays();
                if !was {
                    self.cal.open_now();
                }
                self.sync_regions(&layout);
                return true;
            }
            PanelHit::AppTray(idx) => {
                if let Some(ti) = self.st.tray_icons.get(idx) {
                    let _ = shell_mutate(&format!("tray_click {}", ti.win_handle));
                }
                return true;
            }
            PanelHit::Tray => {
                let was = self.qs.open;
                self.close_all_overlays();
                if !was {
                    self.st.refresh();
                    self.qs.open = true;
                }
                self.sync_regions(&layout);
                return true;
            }
            PanelHit::Bell => {
                let was = self.notif.open;
                self.close_all_overlays();
                if !was {
                    let _ = shell_mutate("notif markread");
                    self.st.refresh();
                    self.notif.scroll_y = 0;
                    self.notif.open = true;
                }
                self.sync_regions(&layout);
                return true;
            }
            PanelHit::Workspace(ws) => {
                self.close_all_overlays();
                let _ = shell_mutate(&format!("ws {}", ws));
                self.st.active_ws = ws;
                self.sync_regions(&layout);
                return true;
            }
            PanelHit::StopRec => {
                let _ = shell_mutate("rec stop");
                return true;
            }
            PanelHit::FileOps => {
                self.fop.toggle_collapsed(&self.st);
                self.st.refresh();
                let new_layout = PanelLayout::compute(self.sw, self.sh, &self.st);
                self.sync_regions(&new_layout);
                return true;
            }
            PanelHit::DockItem(idx) => {
                self.close_all_overlays();
                self.dock_drag = Some(PanelDrag {
                    slot_idx: idx,
                    start_x: x,
                    cur_x: x,
                    active: false,
                });
                self.sync_regions(&layout);
                return true;
            }
            PanelHit::None => {}
        }

        // 2. Active modal overlays (Launcher, Quick Settings, Calendar, Notifications, File Ops, Toasts)
        let dirty = if self.launcher.open {
            self.launcher.on_click(x, y, self.sw, self.sh, &mut self.st)
        } else if self.qs.open {
            self.qs.on_mouse_down(x, y, self.sw, self.sh, layout.tray_rect, &mut self.st)
        } else if self.cal.open {
            self.cal.on_click(x, y, self.sw, self.sh, layout.clock_rect, &self.st)
        } else if self.fop.on_click(x, y, self.sw, self.sh, &self.st) {
            self.st.refresh();
            self.fop.sync_jobs(&self.st);
            true
        } else {
            self.notif.on_click(x, y, self.sw, self.sh, &self.st)
        };

        let new_layout = PanelLayout::compute(self.sw, self.sh, &self.st);
        self.sync_regions(&new_layout);
        dirty
    }

    fn onMouseUp(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, _button: u8) -> bool {
        let mut dirty = false;
        if self.launcher.on_mouse_up(x, y) {
            dirty = true;
        }
        if self.qs.dragging_slider.is_some() || self.qs.has_pending_long_press() {
            if self.qs.on_mouse_up() {
                dirty = true;
            }
        }
        if let Some(d) = self.dock_drag.take() {
            let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
            if d.active {
                self.commit_dock_reorder(&layout, d.slot_idx, x);
            } else if let Some(slot) = layout.dock_slots.get(d.slot_idx) {
                if slot.win_ids.len() == 1 {
                    let _ = shell_mutate(&format!("win toggle {}", slot.win_ids[0]));
                } else if slot.win_ids.len() >= 2 {
                    // Cycle to the next open window of this grouped app (or focus active/first)
                    let target = if slot.focused {
                        let cur_pos = slot
                            .active_win_id
                            .and_then(|aid| slot.win_ids.iter().position(|&id| id == aid))
                            .unwrap_or(0);
                        slot.win_ids[(cur_pos + 1) % slot.win_ids.len()]
                    } else {
                        slot.active_win_id.unwrap_or(slot.win_ids[0])
                    };
                    let _ = shell_mutate(&format!("win focus {}", target));
                } else if !slot.launch_path.is_empty() {
                    let _ = shell_mutate(&format!("launch {}", slot.launch_path));
                }
            }
            dirty = true;
        }
        if dirty {
            let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
            self.sync_regions(&layout);
        }
        dirty
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
        if layout.ws_capsule.contains(x, y) {
            let next = (self.st.active_ws as i32 + if delta_y > 0 { 1 } else { -1 }).clamp(0, 3) as u8;
            if next != self.st.active_ws {
                self.st.active_ws = next;
                let _ = shell_mutate(&format!("ws {}", next));
                return true;
            }
            return false;
        }
        if self.launcher.open {
            return self.launcher.on_scroll(delta_y, self.sw, self.sh, &self.st);
        }
        if self.notif.open {
            return self.notif.on_scroll(x, y, delta_y, self.sw, self.sh, &self.st);
        }
        false
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        let _ = self.tooltip.clear();
        if self.launcher.open {
            let dirty = self.launcher.on_key(ch, &self.st);
            let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
            self.sync_regions(&layout);
            return dirty;
        }
        if ch == libartan_ui::keys::ESC && self.has_modal() {
            self.close_all_overlays();
            let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
            self.sync_regions(&layout);
            return true;
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let layout = PanelLayout::compute(self.sw, self.sh, &self.st);
        layout.sync_view_tree(&mut self.tree);
        self.sync_regions(&layout);

        if self.launcher.is_fullscreen(&self.st) {
            self.launcher.render(canvas, theme, self.sw, self.sh, &self.st);
            self.tooltip.draw(canvas, theme, Rect::new(0, 0, self.sw, self.sh));
            return;
        }

        layout.render(
            canvas,
            theme,
            &self.st,
            &self.hovered_panel,
            self.open_menu_code(),
            self.dock_drag.as_ref(),
        );
        self.launcher.render(canvas, theme, self.sw, self.sh, &self.st);
        self.qs.render(canvas, theme, self.sw, self.sh, layout.tray_rect, &self.st);
        self.cal.render(canvas, theme, self.sw, self.sh, layout.clock_rect, &self.st);
        self.notif.render(canvas, theme, self.sw, self.sh, &self.st);
        self.fop.render(canvas, theme, self.sw, self.sh, &self.st);
        self.tooltip.draw(canvas, theme, Rect::new(0, 0, self.sw, self.sh));
    }
}



pub fn run(args: &str) -> i32 {
    let cli_safe = args
        .split_whitespace()
        .any(|a| a.eq_ignore_ascii_case("--syssafemode"));
    let wa = shell_get_work_area().unwrap_or(WorkAreaInfo {
        x: 0,
        y: 44,
        width: 1280,
        height: 628,
        screen_width: 1280,
        screen_height: 720,
        active_workspace: 0,
    });
    let sw = wa.screen_width.max(320);
    let sh = wa.screen_height.max(240);
    ArtanApp::run_layer_panel(
        WindowConfig {
            app_id: "artan.shell",
            title: "Panel, Dock & Launcher Shell",
            width: sw as u32,
            height: sh as u32,
            min_width: 320,
            min_height: 240,
        },
        ShellApp::new(sw, sh, cli_safe),
    )
}

