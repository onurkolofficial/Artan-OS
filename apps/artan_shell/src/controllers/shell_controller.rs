use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{shell_mutate, shell_region_style, shell_set_regions, ShellRegion};
use libartan_ui::Rect;

use crate::app::ShellApp;
use crate::layouts::panel_layout::{PanelHit, PanelLayout};
use crate::models::shell_state::tr;

impl ShellApp {
    pub(crate) fn sync_dock_hover(&mut self, next: Option<(Vec<u32>, Rect)>) {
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

    pub(crate) fn dismiss_dock_hover(&mut self) {
        if self.last_dock_hover.take().is_some() {
            let _ = shell_mutate("dock_hover dismiss");
        }
    }

    pub(crate) fn close_all_overlays(&mut self) {
        self.dismiss_dock_hover();
        let _ = self.tooltip.clear();
        self.launcher.close();
        self.qs.close();
        self.cal.open = false;
        self.notif.open = false;
    }

    /// Updates or clears the unified panel & launcher hover tooltip.
    /// Explicitly clears on `PanelHit::DockItem(_)` so `DockPreview` remains undisturbed.
    pub(crate) fn update_panel_tooltip(&mut self, layout: &PanelLayout, nh: &PanelHit, now_ms: u64) -> bool {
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

    pub(crate) fn open_menu_code(&self) -> u8 {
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

    pub(crate) fn has_modal(&self) -> bool {
        self.launcher.open || self.cal.open || self.qs.open || self.notif.open
    }

    pub(crate) fn is_captured(&self) -> bool {
        self.dock_drag.is_some()
            || self.qs.dragging_slider.is_some()
            || self.launcher.has_pending_drag()
    }

    pub(crate) fn sync_regions(&mut self, layout: &PanelLayout) {
        let mut regs: Vec<ShellRegion> = Vec::with_capacity(8);
        if self.launcher.is_fullscreen(&self.st) {
            self.launcher.push_region(&mut regs, self.sw, self.sh, &self.st);
        } else {
            layout.push_regions(&mut regs, self.st.floating, self.st.safe_mode);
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

    pub(crate) fn commit_dock_reorder(&mut self, layout: &PanelLayout, slot_idx: usize, cur_x: i32) {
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
