//! # Artan OS Hybrid Panel, Dock & Launcher Shell (`shell.artapp` — Phase 22 Stage B)
//!
//! Runs in isolated Ring 3 (`CPL = 3`) as a protected `[SVC]` System Service
//! hosting **Layers 3 & 4 (`win_flags::LAYER_PANEL`)**:
//! - Top Status Bar & Floating Bottom Dockbar (`TopOnly`, `BottomOnly`, `TopAndBottom`,
//!   `FullWidth`/`ContentWidth`, `Left`/`Center`/`Right`, `IconOnly`/`IconAndTitle`,
//!   live workspace capsule, horizontal Dockbar drag-to-reorder).
//! - 2-Mode Artan Start Menu & Spotlight (`Panel`/`FullScreen`, `List`/`Grid`, `A-Z`/`Flat`,
//!   `Small`/`Medium`/`Large`, inline pure-integer math, quick actions & VFS file search).
//! - Quick Settings Control Center (2×3 toggles + draggable Volume/Brightness sliders).
//! - Calendar Popup & Notification Center Drawer + Live Toast Stack.
//! - Submits exact [`ShellRegion`] rectangles via `SYS_SHELL_OP (SET_REGIONS)` so the
//!   Ring 0 Compositor applies real live frosted-glass backdrop blur & soft shadows and
//!   blits strictly the active subrects with zero center-of-screen overhead!

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

mod file_ops;
mod launcher;
mod panel_bar;
mod popups;
mod state;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    cursor_kind, datetime, shell_cmd, shell_get_work_area, shell_mutate, shell_region_style,
    shell_register_panel, shell_set_regions, uptime_ms, ShellRegion, WorkAreaInfo,
};
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, Color, Rect, Theme, Tooltip, WindowConfig,
};

use crate::file_ops::FileOpsOverlay;
use crate::launcher::LauncherOverlay;
use crate::panel_bar::{PanelDrag, PanelHit, PanelLayout};
use crate::popups::{CalendarOverlay, NotificationsOverlay, QuickSettingsOverlay};
use crate::state::{tr, ShellState};

libartan::entry_point!(run);

struct ShellApp {
    sw: i32,
    sh: i32,
    st: ShellState,
    launcher: LauncherOverlay,
    qs: QuickSettingsOverlay,
    cal: CalendarOverlay,
    notif: NotificationsOverlay,
    fop: FileOpsOverlay,
    tooltip: Tooltip,
    hovered_panel: PanelHit,
    dock_drag: Option<PanelDrag>,
    last_dock_hover: Option<(Vec<u32>, Rect)>,
    last_sec: u8,
    last_min: u8,
    last_toast_poll_ms: u64,
    last_regions: Vec<ShellRegion>,
    last_modal: bool,
    last_capture: bool,
}

impl ShellApp {
    fn new(sw: i32, sh: i32) -> Self {
        Self {
            sw: sw.max(320),
            sh: sh.max(240),
            st: ShellState::new(),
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
        }
    }

    fn sync_dock_hover(&mut self, next: Option<(Vec<u32>, Rect)>) {
        if next != self.last_dock_hover {
            self.last_dock_hover = next.clone();
            if let Some((wids, r)) = next {
                let mut ids = String::new();
                for (i, id) in wids.iter().enumerate() {
                    if i > 0 {
                        ids.push(',');
                    }
                    ids.push_str(&format!("{}", id));
                }
                let _ = shell_mutate(&format!("dock_hover {} {} {} {} {}", ids, r.x, r.y, r.w, r.h));
            } else {
                let _ = shell_mutate("dock_hover 0");
            }
        }
    }

    fn dismiss_dock_hover(&mut self) {
        if self.last_dock_hover.take().is_some() {
            let _ = shell_mutate("dock_hover dismiss");
        }
    }

    fn close_all_overlays(&mut self) {
        self.dismiss_dock_hover();
        let _ = self.tooltip.clear();
        self.launcher.close();
        self.qs.close();
        self.cal.open = false;
        self.notif.open = false;
    }

    /// Updates or clears the unified panel & launcher hover tooltip.
    /// Explicitly clears on `PanelHit::DockItem(_)` so `DockPreview` remains undisturbed.
    fn update_panel_tooltip(&mut self, layout: &PanelLayout, nh: &PanelHit, now_ms: u64) -> bool {
        if self.dock_drag.is_some() {
            return self.tooltip.clear();
        }
        if self.launcher.open {
            if let Some((id, rect, label)) =
                self.launcher.hovered_footer_tooltip(self.sw, self.sh, &self.st)
            {
                return self.tooltip.set_hover(id, rect, &label, None, now_ms);
            }
            if self.launcher.is_fullscreen(&self.st) {
                return self.tooltip.clear();
            }
        }
        match nh {
            PanelHit::Brand => self.tooltip.set_hover(
                0x5348_0001,
                layout.brand_rect,
                &tr("panel.tip.start", "Start Menu"),
                None,
                now_ms,
            ),
            PanelHit::Workspace(ws) => {
                let n = (*ws as usize).min(3);
                let label = tr("panel.tip.workspace", "Workspace {n}")
                    .replace("{n}", &format!("{}", n + 1));
                let sc = format!("Alt+{}", n + 1);
                self.tooltip.set_hover(
                    0x5348_0010 + (*ws as u32),
                    layout.ws_rects[n],
                    &label,
                    Some(&sc),
                    now_ms,
                )
            }
            PanelHit::StopRec => {
                if let Some(r) = layout.rec_rect {
                    self.tooltip.set_hover(
                        0x5348_0020,
                        r,
                        &tr("panel.tip.stop_rec", "Stop Recording"),
                        None,
                        now_ms,
                    )
                } else {
                    self.tooltip.clear()
                }
            }
            PanelHit::FileOps => {
                if let Some(r) = layout.fop_rect {
                    self.tooltip.set_hover(
                        0x5348_0025,
                        r,
                        &tr("fop.panel_tip", "File Operations"),
                        None,
                        now_ms,
                    )
                } else {
                    self.tooltip.clear()
                }
            }
            PanelHit::Clock => self.tooltip.set_hover(
                0x5348_0021,
                layout.clock_rect,
                &tr("panel.tip.clock", "Clock & Calendar"),
                None,
                now_ms,
            ),
            PanelHit::Tray => self.tooltip.set_hover(
                0x5348_0022,
                layout.tray_rect,
                &tr("panel.tip.quick_settings", "Quick Settings"),
                None,
                now_ms,
            ),
            PanelHit::AppTray(idx) => {
                if let (Some(ti), Some(&r)) =
                    (self.st.tray_icons.get(*idx), layout.app_tray_rects.get(*idx))
                {
                    let lbl = if ti.tooltip.is_empty() {
                        ti.icon_name.as_str()
                    } else {
                        ti.tooltip.as_str()
                    };
                    self.tooltip
                        .set_hover(0x5348_0040 + (*idx as u32), r, lbl, None, now_ms)
                } else {
                    self.tooltip.clear()
                }
            }
            PanelHit::Bell => self.tooltip.set_hover(
                0x5348_0023,
                layout.bell_rect,
                &tr("panel.tip.notifications", "Notifications"),
                None,
                now_ms,
            ),
            PanelHit::DockItem(_) | PanelHit::None => self.tooltip.clear(),
        }
    }

    fn open_menu_code(&self) -> u8 {
        if self.launcher.open {
            1
        } else if self.cal.open {
            2
        } else if self.qs.open {
            3
        } else if self.notif.open {
            4
        } else {
            0
        }
    }

    fn has_modal(&self) -> bool {
        self.launcher.open || self.cal.open || self.qs.open || self.notif.open
    }

    fn is_captured(&self) -> bool {
        self.dock_drag.is_some()
            || self.qs.dragging_slider.is_some()
            || self.launcher.has_pending_drag()
    }

    fn sync_regions(&mut self, layout: &PanelLayout) {
        let mut regs: Vec<ShellRegion> = Vec::with_capacity(8);
        if self.launcher.is_fullscreen(&self.st) {
            self.launcher.push_region(&mut regs, self.sw, self.sh, &self.st);
        } else {
            layout.push_regions(&mut regs, self.st.floating);
            self.launcher.push_region(&mut regs, self.sw, self.sh, &self.st);
            self.qs.push_region(&mut regs, self.sw, self.sh, layout.tray_rect, &self.st);
            self.cal.push_region(&mut regs, self.sw, self.sh, layout.clock_rect, &self.st);
            self.notif.push_regions(&mut regs, self.sw, self.sh, &self.st);
            self.fop.push_regions(&mut regs, self.sw, self.sh, &self.st);
            if let Some(tr_rect) = self.tooltip.bounds_rect(Rect::new(0, 0, self.sw, self.sh)) {
                if regs.len() < 16 {
                    let pad = 8;
                    let x0 = (tr_rect.x - pad).max(0);
                    let y0 = (tr_rect.y - pad).max(0);
                    let x1 = (tr_rect.right() + pad).min(self.sw);
                    let y1 = (tr_rect.bottom() + pad).min(self.sh);
                    regs.push(ShellRegion {
                        x: x0,
                        y: y0,
                        w: (x1 - x0).max(1),
                        h: (y1 - y0).max(1),
                        radius: 0,
                        style: shell_region_style::PANEL,
                        flags: 0,
                        _pad: 0,
                    });
                }
            }
        }

        let modal = self.has_modal();
        let cap = self.is_captured();
        if regs != self.last_regions || modal != self.last_modal || cap != self.last_capture {
            let _ = shell_set_regions(&regs, modal, cap);
            self.last_regions = regs;
            self.last_modal = modal;
            self.last_capture = cap;
        }
    }

    fn commit_dock_reorder(&mut self, layout: &PanelLayout, slot_idx: usize, cur_x: i32) {
        let Some(src_key) = layout
            .dock_slots
            .get(slot_idx)
            .and_then(|s| s.pinned_key.clone())
        else {
            return;
        };
        let mut target_slot = slot_idx;
        let mut best_dist = i32::MAX;
        for (i, s) in layout.dock_slots.iter().enumerate() {
            if s.pinned_key.is_some() {
                let d = (cur_x - (s.rect.x + s.rect.w / 2)).abs();
                if d < best_dist {
                    best_dist = d;
                    target_slot = i;
                }
            }
        }
        if target_slot == slot_idx {
            return;
        }
        let Some(dst_key) = layout
            .dock_slots
            .get(target_slot)
            .and_then(|s| s.pinned_key.clone())
        else {
            return;
        };
        let pos_a = self.st.dock_order.iter().position(|k| *k == src_key);
        let pos_b = self.st.dock_order.iter().position(|k| *k == dst_key);
        if let (Some(a), Some(b)) = (pos_a, pos_b) {
            let item = self.st.dock_order.remove(a);
            self.st.dock_order.insert(b, item);
            let mut csv = String::new();
            for (i, k) in self.st.dock_order.iter().enumerate() {
                if i > 0 {
                    csv.push(',');
                }
                csv.push_str(k);
            }
            let _ = shell_mutate(&format!("dock_order {}", csv));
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

fn run(_args: &str) -> i32 {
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
        ShellApp::new(sw, sh),
    )
}
