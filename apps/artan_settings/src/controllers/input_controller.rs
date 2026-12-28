//! # System Settings Pointer & Page Interaction Controller (`src/controllers/input_controller.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{cursor_kind, uptime_ms};
use libartan_ui::{
    interact_option_list, ArtanWindow, GridAction, PointerEvent, Rect, SegmentedControl, Slider,
    SubPage, SubPageAction, WidgetId, CSD_HEADER_H,
};

use crate::app::SettingsWindow;
use crate::id;
use crate::models::blocks::*;
use crate::models::settings_model::*;

impl SettingsWindow {
    pub(crate) fn top_button_rects(&self) -> (Rect, Rect, Rect) {
        (
            self.tree.rectOf(id::BTN_BACK),
            self.tree.rectOf(id::BTN_FWD),
            self.tree.rectOf(id::BTN_HOME),
        )
    }

    pub(crate) fn top_search_rect(&self) -> Rect {
        self.tree.rectOf(id::SEARCH_BAR)
    }

    pub(crate) fn active_search_rect(&self) -> Rect {
        self.tree.rectOf(id::SEARCH_BAR)
    }

    pub(crate) fn handle_search(&mut self, ev: PointerEvent) -> bool {
        let rect = self.top_search_rect();
        let (dirty, _inside) = self.search.interact(rect, ev);
        if dirty {
            self.reset_search_scrolls();
        }
        dirty
    }

    pub(crate) fn handle_header_buttons(&mut self, ev: PointerEvent) -> bool {
        let (rb, rf, rh) = self.top_button_rects();
        let can_back = self.router.can_back();
        let can_fwd = self.router.can_forward();
        let mut acted = false;
        if self.ui.interact(id::BTN_BACK, rb, ev) && can_back {
            self.go_back();
            acted = true;
        }
        if self.ui.interact(id::BTN_FWD, rf, ev) && can_fwd {
            self.go_forward();
            acted = true;
        }
        if self.ui.interact(id::BTN_HOME, rh, ev) && self.page != PAGE_HOME {
            self.navigate(PAGE_HOME);
            acted = true;
        }
        acted
    }

    pub(crate) fn update_cursor(&mut self, win: &mut ArtanWindow) {
        let (x, y) = (self.ui.mouse_x, self.ui.mouse_y);
        let top = self.top_search_rect();
        if top.contains(x, y) {
            win.setCursor(cursor_kind::IBEAM);
        } else if self.ui.hovered.is_some() {
            win.setCursor(cursor_kind::HAND);
        } else {
            win.setCursor(cursor_kind::ARROW);
        }
    }

    pub(crate) fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = self.handle_search(ev);
        let (_mx, my) = ev.coords();

        if my < CSD_HEADER_H && my >= 0 {
            if self.handle_header_buttons(ev) {
                acted = true;
            }
            let (rb, rf, rh) = self.top_button_rects();
            let excludes = [rb, rf, rh, self.top_search_rect()];
            if self.csd.interact_header(win, &mut self.ui, ev, &excludes) {
                acted = true;
            }
            let visual_dirty = self.ui.finish(ev);
            self.update_cursor(win);
            return acted || visual_dirty;
        }

        if self.page == PAGE_HOME {
            if self.interact_home(ev) {
                acted = true;
            }
        } else {
            if !self.is_sidebar_hidden() && self.interact_sidebar(ev) {
                let visual_dirty = self.ui.finish(ev);
                self.update_cursor(win);
                return acted || visual_dirty;
            }
            if self.interact_page(win, ev) {
                acted = true;
            }
        }

        // Status bar acts as a free-area drag strip.
        let status_rect = self.tree.rectOf(id::STATUS_FOOTER);
        if self
            .drag
            .interact(win, status_rect, ev, &[], false)
        {
            let _ = self.ui.finish(ev);
            return true;
        }

        let visual_dirty = self.ui.finish(ev);
        self.update_cursor(win);
        acted || visual_dirty
    }

    // ── Rendering: background, custom CSD top bar, status footer ───────────


    pub(crate) fn interact_page(&mut self, win: &ArtanWindow, ev: PointerEvent) -> bool {
        if self.sub_screen != SubScreen::None {
            let content = self.page_content_rect();
            let toggle_lbl = if self.sub_hide_sidebar {
                self.loc.tr("settings.subpage.show_sidebar", "Show Sidebar")
            } else {
                self.loc.tr("settings.subpage.hide_sidebar", "Hide Sidebar")
            };
            let sp = SubPage::new(ID_SUB_BACK, "")
                .hide_sidebar(self.sub_hide_sidebar)
                .sidebar_toggle(ID_SUB_TOGGLE_SIDEBAR, &toggle_lbl);
            match sp.interact(&mut self.ui, content, ev) {
                SubPageAction::Back => {
                    self.leave_sub_screen();
                    return true;
                }
                SubPageAction::ToggleSidebar => {
                    self.sub_hide_sidebar = !self.sub_hide_sidebar;
                    self.rebuild_layout();
                    return true;
                }
                SubPageAction::None => {}
            }
        }
        let page = self.page;
        let vp = self.page_viewport_rect();
        let (_, total_h) = self.build_page_blocks(page, vp, 0);
        self.page_scroll.set_bounds(total_h, vp.h);
        let (blocks, _) = self.build_page_blocks(page, vp, self.page_scroll.offset);

        let mut clicked: Option<PageAction> = None;
        let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H - 26);

        // Handle any open SelectBox dropdown popup FIRST so it captures pointer input above all blocks.
        if self.res_select.open {
            for block in &blocks {
                if let Block::ResSelect { select_rect, .. } = block {
                    let (consumed, picked) =
                        self.res_select
                            .interact(*select_rect, self.disp_modes.len(), bounds, ev);
                    if let Some(idx) = picked {
                        if let Some(mode) = self.disp_modes.get(idx).cloned() {
                            self.execute_action(win, PageAction::Command(format!("display mode {}", mode)));
                            return true;
                        }
                    }
                    if consumed {
                        return true;
                    }
                }
            }
        }
        if self.tz_select.open {
            for block in &blocks {
                if let Block::SelectRow { select_rect, .. } = block {
                    let (consumed, picked) =
                        self.tz_select
                            .interact(*select_rect, TZ_CHOICES.len(), bounds, ev);
                    if let Some(idx) = picked {
                        if let Some(&(off, _)) = TZ_CHOICES.get(idx) {
                            self.execute_action(win, PageAction::Command(format!("tz {}", off)));
                            return true;
                        }
                    }
                    if consumed {
                        return true;
                    }
                }
            }
        }
        if self.drive_select.open {
            let vcount = self.storage_volumes.len().max(1);
            for block in &blocks {
                if let Block::StorageDriveSelect { select_rect, .. } = block {
                    let (consumed, picked) =
                        self.drive_select
                            .interact(*select_rect, vcount, bounds, ev);
                    if let Some(idx) = picked {
                        self.drive_select.selected = idx.min(vcount.saturating_sub(1));
                        self.start_storage_scan();
                        return true;
                    }
                    if consumed {
                        return true;
                    }
                }
            }
        }

        for block in &blocks {
            match block {
                Block::ResSelect {
                    select_rect,
                    detect_rect,
                    ..
                } => {
                    let d_vis = intersect_rect(*detect_rect, vp);
                    if d_vis.w > 0 && d_vis.h > 12 && self.ui.interact(ID_RES_DETECT, d_vis, ev) {
                        clicked = Some(PageAction::Command(String::from("display auto")));
                    }
                    let s_vis = intersect_rect(*select_rect, vp);
                    if s_vis.w > 0 && s_vis.h > 12 {
                        let (dirty, picked) =
                            self.res_select
                                .interact(*select_rect, self.disp_modes.len(), bounds, ev);
                        if let Some(idx) = picked {
                            if let Some(mode) = self.disp_modes.get(idx).cloned() {
                                clicked = Some(PageAction::Command(format!("display mode {}", mode)));
                            }
                        } else if dirty {
                            return true;
                        }
                    }
                }
                Block::SelectRow { select_rect, .. } => {
                    let s_vis = intersect_rect(*select_rect, vp);
                    if s_vis.w > 0 && s_vis.h > 12 {
                        let (dirty, picked) = self.tz_select.interact(
                            *select_rect,
                            TZ_CHOICES.len(),
                            bounds,
                            ev,
                        );
                        if let Some(idx) = picked {
                            if let Some(&(off, _)) = TZ_CHOICES.get(idx) {
                                clicked = Some(PageAction::Command(format!("tz {}", off)));
                            }
                        } else if dirty {
                            return true;
                        }
                    }
                }
                Block::StorageDriveSelect {
                    select_rect,
                    rescan_rect,
                    ..
                } => {
                    let r_vis = intersect_rect(*rescan_rect, vp);
                    if r_vis.w > 0 && r_vis.h > 12 && self.ui.interact(ID_STOR_RESCAN, r_vis, ev) {
                        clicked = Some(PageAction::RescanStorage);
                    }
                    let s_vis = intersect_rect(*select_rect, vp);
                    if s_vis.w > 0 && s_vis.h > 12 {
                        let vcount = self.storage_volumes.len().max(1);
                        let (dirty, picked) =
                            self.drive_select
                                .interact(*select_rect, vcount, bounds, ev);
                        if let Some(idx) = picked {
                            self.drive_select.selected = idx.min(vcount.saturating_sub(1));
                            self.start_storage_scan();
                            return true;
                        } else if dirty {
                            return true;
                        }
                    }
                }
                Block::StorageCategoryRow {
                    rect, id, action, ..
                } => {
                    let vis = intersect_rect(*rect, vp);
                    if vis.w > 0 && vis.h > 12 && self.ui.interact(*id, vis, ev) {
                        clicked = Some(action.clone());
                    }
                }
                Block::OptionList { rect, items } => {
                    let ids: Vec<WidgetId> = items.iter().map(|it| it.id).collect();
                    if let Some(idx) = interact_option_list(&mut self.ui, *rect, vp, &ids, ev) {
                        if let Some(ent) = items.get(idx) {
                            clicked = Some(ent.action.clone());
                        }
                    }
                }
                Block::MonitorArrange { rect } => {
                    let (mx, my) = ev.coords();
                    let (r1, r2) = self.monitor_tile_rects(*rect);
                    match ev {
                        PointerEvent::Down { button: 1, .. } => {
                            if self.disp_second && self.disp_layout == 1 {
                                if r2.contains(mx, my) {
                                    self.mon_drag_idx = Some(2);
                                    self.mon_drag_start_x = mx;
                                    self.mon_drag_dx = 0;
                                    return true;
                                } else if r1.contains(mx, my) {
                                    self.mon_drag_idx = Some(1);
                                    self.mon_drag_start_x = mx;
                                    self.mon_drag_dx = 0;
                                    return true;
                                }
                            }
                        }
                        PointerEvent::Move { .. } => {
                            if self.mon_drag_idx.is_some() {
                                self.mon_drag_dx = (mx - self.mon_drag_start_x).clamp(-180, 180);
                                return true;
                            }
                        }
                        PointerEvent::Up { .. } => {
                            if let Some(dragged) = self.mon_drag_idx.take() {
                                let dx = self.mon_drag_dx;
                                self.mon_drag_dx = 0;
                                let swapped = if dragged == 2 {
                                    if self.disp_second_left {
                                        dx > 40
                                    } else {
                                        dx < -40
                                    }
                                } else if self.disp_second_left {
                                    dx < -40
                                } else {
                                    dx > 40
                                };
                                if swapped {
                                    let next_left = !self.disp_second_left;
                                    self.disp_second_left = next_left;
                                    clicked = Some(PageAction::Command(format!(
                                        "display arrange {}",
                                        if next_left { "left" } else { "right" }
                                    )));
                                } else {
                                    return true;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Block::SubNavRow { rect, id, sub, .. } => {
                    let vis = intersect_rect(*rect, vp);
                    if vis.w > 0 && vis.h > 20 && self.ui.interact(*id, vis, ev) {
                        clicked = Some(PageAction::OpenSubScreen(*sub));
                    }
                }
                Block::DeveloperCredits { btn_rect, .. } => {
                    let vis = intersect_rect(*btn_rect, vp);
                    if vis.w > 0 && vis.h > 12 && self.ui.interact(ID_ABOUT_GEN_REPORT, vis, ev) {
                        clicked = Some(PageAction::GenerateSystemReport);
                    }
                }
                Block::QuickSettingsConfig {
                    row1_rect,
                    seg_rect,
                    fullscreen,
                    ..
                } => {
                    let r1_vis = intersect_rect(*row1_rect, vp);
                    if r1_vis.w > 0 && r1_vis.h > 20 && self.ui.interact(ID_QS_FULLSCREEN_TOG, r1_vis, ev) {
                        clicked = Some(PageAction::Command(String::from(if *fullscreen {
                            "quick fullscreen off"
                        } else {
                            "quick fullscreen on"
                        })));
                    }
                    let seg_vis = intersect_rect(*seg_rect, vp);
                    if seg_vis.w > 0 && seg_vis.h > 12 {
                        let seg = SegmentedControl::new(ID_SEG_QS_COLS, 3);
                        if let Some(idx) = seg.interact(&mut self.ui, *seg_rect, ev) {
                            clicked = Some(PageAction::Command(format!("quick cols {}", idx + 1)));
                        }
                    }
                }
                Block::Toggle {
                    rect, id, action, ..
                } => {
                    let vis = intersect_rect(*rect, vp);
                    if vis.w > 0 && vis.h > 20 && self.ui.interact(*id, vis, ev) {
                        clicked = Some(action.clone());
                    }
                }
                Block::Button {
                    action_rect,
                    id,
                    action,
                    ..
                } => {
                    let vis = intersect_rect(*action_rect, vp);
                    if vis.w > 0 && vis.h > 12 && self.ui.interact(*id, vis, ev) {
                        clicked = Some(action.clone());
                    }
                }
                Block::Choice { options, .. } => {
                    for opt in options {
                        let vis = intersect_rect(opt.rect, vp);
                        if vis.w > 0 && vis.h > 12 && self.ui.interact(opt.id, vis, ev) {
                            clicked = Some(opt.action.clone());
                        }
                    }
                }
                Block::Segmented {
                    seg_rect,
                    id_base,
                    labels,
                    actions,
                    ..
                } => {
                    let vis = intersect_rect(*seg_rect, vp);
                    if vis.w > 0 && vis.h > 12 {
                        let seg = SegmentedControl::new(*id_base, labels.len());
                        if let Some(i) = seg.interact(&mut self.ui, *seg_rect, ev) {
                            if let Some(act) = actions.get(i) {
                                clicked = Some(act.clone());
                            }
                        }
                    }
                }
                Block::Slider {
                    slider_rect,
                    id,
                    value,
                    min,
                    max,
                    suffix,
                    cmd_prefix,
                    ..
                } => {
                    let vis = intersect_rect(*slider_rect, vp);
                    let cur_v = if self.active_slider_id == Some(*id) {
                        self.active_slider_val
                    } else {
                        *value
                    };
                    if vis.w > 0 && vis.h > 12 {
                        let sl = Slider::new(*id, *slider_rect, cur_v, *min, *max).suffix(suffix);
                        if let Some(next) = sl.interact(&mut self.ui, ev) {
                            let is_up = matches!(ev, PointerEvent::Up { .. });
                            let now = uptime_ms();
                            self.active_slider_id = if is_up { None } else { Some(*id) };
                            self.active_slider_val = next;
                            if is_up || now.saturating_sub(self.slider_last_apply_ms) >= 75 {
                                self.slider_last_apply_ms = now;
                                clicked = Some(PageAction::Command(format!("{} {}", cmd_prefix, next)));
                            }
                            if clicked.is_none() {
                                return true;
                            }
                        }
                    }
                }
                Block::WallpaperGrid { rect } => {
                    let inner = rect.inset(8, 8);
                    let (dirty, action) = self.wallpaper_grid.interact(inner, ev);
                    match action {
                        GridAction::Selected(idx) | GridAction::Activated(idx) => {
                            if let Some(p) = self.wallpaper_paths.get(idx).cloned() {
                                let cmd = if p.is_empty() {
                                    String::from("wallpaper default")
                                } else {
                                    format!("wallpaper {}", p)
                                };
                                self.wallpaper_grid.selected = Some(idx);
                                clicked = Some(PageAction::Command(cmd));
                            }
                        }
                        _ => {
                            if dirty {
                                return true;
                            }
                        }
                    }
                }
                Block::ColorPickerBox { rect, reset_rect } => {
                    let r_vis = intersect_rect(*reset_rect, vp);
                    if r_vis.w > 0 && r_vis.h > 12 && self.ui.interact(ID_ACCENT_RESET, r_vis, ev) {
                        clicked = Some(PageAction::Command(String::from("theme accent default")));
                    } else if vp.contains(ev.coords().0, ev.coords().1) || matches!(ev, PointerEvent::Up { .. }) {
                        if let Some(rgb) = self.accent_picker.interact(*rect, ID_ACCENT_PICKER, ev) {
                            let is_up = matches!(ev, PointerEvent::Up { .. });
                            let now = uptime_ms();
                            if is_up || now.saturating_sub(self.accent_last_apply_ms) >= 85 {
                                self.accent_last_apply_ms = now;
                                clicked = Some(PageAction::Command(format!("theme accent #{:06X}", rgb)));
                            } else {
                                return true;
                            }
                        }
                    }
                }
                Block::AppSearchBar {
                    input_rect,
                    refresh_rect,
                    ..
                } => {
                    let r_vis = intersect_rect(*refresh_rect, vp);
                    if r_vis.w > 0 && r_vis.h > 12 && self.ui.interact(ID_APPS_REFRESH, r_vis, ev) {
                        clicked = Some(PageAction::RefreshApps);
                    }
                    let i_vis = intersect_rect(*input_rect, vp);
                    if i_vis.w > 0 && i_vis.h > 12 {
                        let prev_len = self.app_search.text.len();
                        let (dirty, _inside) = self.app_search.interact(*input_rect, ev);
                        if dirty {
                            if self.app_search.text.len() != prev_len {
                                self.page_scroll.offset = 0;
                            }
                            if self.app_search.focused {
                                self.search.focused = false;
                            }
                            return true;
                        }
                    }
                }
                Block::AppRow { rect, id, action, .. } => {
                    let vis = intersect_rect(*rect, vp);
                    if vis.w > 0 && vis.h > 16 && self.ui.interact(*id, vis, ev) {
                        clicked = Some(action.clone());
                    }
                }
                Block::AppHero { actions, .. } => {
                    for act in actions {
                        if act.disabled {
                            continue;
                        }
                        let vis = intersect_rect(act.rect, vp);
                        if vis.w > 0 && vis.h > 12 && self.ui.interact(act.id, vis, ev) {
                            clicked = Some(act.action.clone());
                        }
                    }
                }
                Block::DetailCard { buttons, .. } => {
                    for btn in buttons {
                        let vis = intersect_rect(btn.rect, vp);
                        if vis.w > 0 && vis.h > 12 && self.ui.interact(btn.id, vis, ev) {
                            clicked = Some(btn.action.clone());
                        }
                    }
                }
                Block::ActionGroupCard { rows, .. } => {
                    for row in rows {
                        let vis = intersect_rect(row.row_rect, vp);
                        if vis.w > 0 && vis.h > 12 && self.ui.interact(row.id, vis, ev) {
                            clicked = Some(row.action.clone());
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some(action) = clicked {
            self.execute_action(win, action);
            return true;
        }

        let track = Rect::new(vp.right() - 6, vp.y, 6, vp.h);
        self.page_scroll.interact_scrollbar(track, ev)
    }

}
