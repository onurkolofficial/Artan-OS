//! # Artan Guide & UI Studio Interaction Controller (`src/controllers/uikit_controller.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{cursor_kind, spawn_app, uptime_ms};
use libartan_ui::{
    ArtanWindow, BreadcrumbAction, BreadcrumbItem, GridAction, IconId, ListAction, NoopCursorHost,
    PointerEvent, Rect, SegmentedControl, Slider, WidgetId, CSD_HEADER_H,
};

use crate::app::UiKitWindow;
use crate::data::showcase_data::SELECT_OPTS;
use crate::id::{
    self, ID_LAUNCH_APP_BASE, ID_NUM_DEMO_BASE, ID_SEG_DEMO_BASE, ID_SIDEBAR_ITEM_BASE,
};
use crate::models::uikit_model::*;

impl UiKitWindow {
    pub(crate) fn navigate(&mut self, page: usize) {
        if self.page != page {
            self.router.push(page);
            self.page = page;
            self.page_scroll.offset = 0;
            self.select_box.open = false;
            self.num_demo.focused = false;
            let _ = self.tooltip.clear();
            self.status = topic_title(&self.loc, page);
        }
    }

    pub(crate) fn go_back(&mut self) -> bool {
        if self.router.back() {
            let p = self.router.current();
            self.page = p;
            self.page_scroll.offset = 0;
            self.select_box.open = false;
            self.status = topic_title(&self.loc, p);
            true
        } else {
            false
        }
    }

    pub(crate) fn go_forward(&mut self) -> bool {
        if self.router.forward() {
            let p = self.router.current();
            self.page = p;
            self.page_scroll.offset = 0;
            self.select_box.open = false;
            self.status = topic_title(&self.loc, p);
            true
        } else {
            false
        }
    }

    pub(crate) fn go_home(&mut self) {
        self.navigate(PAGE_HOME);
    }

    pub(crate) fn apply_breadcrumb_path(&mut self, raw: &str) {
        let trimmed = raw.trim();
        let mut items = Vec::new();
        items.push(BreadcrumbItem::new("Artan OS", "/").with_icon(IconId::Home));
        let mut acc = String::new();
        for part in trimmed.split('/').filter(|p| !p.is_empty()) {
            acc.push('/');
            acc.push_str(part);
            items.push(BreadcrumbItem::new(part, acc.clone()));
        }
        self.demo_breadcrumb.set_items(items);
        self.status = format!("Breadcrumb -> {}", if acc.is_empty() { "/" } else { &acc });
    }

    fn update_controls_tooltip(&mut self, mx: i32, my: i32) -> bool {
        if self.page != PAGE_UI_CONTROLS || self.select_box.open || self.demo_breadcrumb.editing {
            return self.tooltip.clear();
        }
        let cr = self.studio_controls_rects();
        let now = uptime_ms();
        let targets = [
            (id::BTN_PRIMARY, cr.btns[0], "Primary accent action button", Some("Click")),
            (id::BTN_OPER, cr.btns[1], "Secondary operator variant", None),
            (id::BTN_STD, cr.btns[2], "Standard frosted surface button", None),
            (id::BTN_DANGER, cr.btns[3], "Reset demo controls to defaults", None),
        ];
        for (wid, r, txt, sc) in targets {
            if r.contains(mx, my) {
                return self.tooltip.set_hover(wid, r, txt, sc, now);
            }
        }
        self.tooltip.clear()
    }

    pub(crate) fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let (mx, my) = ev.coords();

        // 1. Unified 44px CSD Topbar
        let rb = self.tree.rectOf(id::BTN_BACK);
        let rf = self.tree.rectOf(id::BTN_FWD);
        let rh = self.tree.rectOf(id::BTN_HOME);
        let rs = self.tree.rectOf(id::TOP_SEARCH);

        if my >= 0 && my < CSD_HEADER_H {
            let mut acted = false;
            let (sd, _) = self.search.interact(rs, ev);
            if sd {
                if !self.search.text.trim().is_empty() && self.page != PAGE_HOME {
                    self.page = PAGE_HOME;
                    self.home_scroll.offset = 0;
                }
                acted = true;
            }
            if self.ui.interact(id::BTN_BACK, rb, ev) && self.go_back() {
                acted = true;
            }
            if self.ui.interact(id::BTN_FWD, rf, ev) && self.go_forward() {
                acted = true;
            }
            if self.ui.interact(id::BTN_HOME, rh, ev) {
                self.go_home();
                acted = true;
            }
            let excludes = [rb, rf, rh, rs];
            if !acted && self.csd.interact_header(win, &mut self.ui, ev, &excludes) {
                let _ = self.ui.finish(ev);
                return true;
            }
            win.setCursor(if rs.contains(mx, my) {
                cursor_kind::IBEAM
            } else if self.ui.hovered.is_some() {
                cursor_kind::HAND
            } else {
                cursor_kind::ARROW
            });
            let vis = self.ui.finish(ev);
            return acted || vis;
        }

        // Unfocus topbar search on click below topbar
        if matches!(ev, PointerEvent::Down { .. }) && self.search.focused {
            self.search.focused = false;
        }

        // 2. Home Welcome View
        if self.page == PAGE_HOME {
            let acted = self.interact_home(ev);
            win.setCursor(if self.ui.hovered.is_some() {
                cursor_kind::HAND
            } else {
                cursor_kind::ARROW
            });
            let vis = self.ui.finish(ev);
            return acted || vis;
        }

        // 3. Docked Left Sidebar Navigation
        let mut dirty = false;
        let sb = self.tree.rectOf(id::SIDEBAR);
        let (sb_view, sb_items, sb_total_h) = self.sidebar_item_rects();
        self.sidebar_scroll.set_bounds(sb_total_h, sb_view.h);
        if sb.contains(mx, my) {
            let sb_track = Rect::new(sb.right() - 8, sb_view.y + 4, 5, (sb_view.h - 8).max(16));
            if self.sidebar_scroll.interact_scrollbar(sb_track, ev) {
                dirty = true;
            } else {
                for (p, r) in sb_items {
                    let vis_r = intersect_rect(r, sb_view);
                    if vis_r.h > 12 && self.ui.interact(ID_SIDEBAR_ITEM_BASE + p as WidgetId, vis_r, ev)
                    {
                        self.navigate(p);
                        dirty = true;
                        break;
                    }
                }
            }
        }

        // 4. Active Subpage Content Area
        let (_, _, view, track, _) = self.content_card_layout();
        let mut over_ibeam = false;
        let mut over_resize_h = false;

        match self.page {
            PAGE_QUICKSTART | PAGE_SHORTCUTS | PAGE_SECURITY | PAGE_UI_PRINCIPLES => {
                let total_h = self.guide_page_content_h(self.page);
                self.page_scroll.set_bounds(total_h, view.h);
                if self.page_scroll.interact_scrollbar(track, ev) {
                    dirty = true;
                }
            }
            PAGE_APPS => {
                let total_h = self.guide_page_content_h(self.page);
                self.page_scroll.set_bounds(total_h, view.h);
                if self.page_scroll.interact_scrollbar(track, ev) {
                    dirty = true;
                }
                for (i, r) in self.app_launch_btn_rects() {
                    if r.w > 0 && r.h > 12 && self.ui.interact(ID_LAUNCH_APP_BASE + i as WidgetId, r, ev)
                    {
                        let app = &BUILTIN_APPS[i];
                        let name = self.loc.tr(app.title_key, app.title_def);
                        if spawn_app(app.path, "").is_some() {
                            self.status = format!("Launched {}", name);
                        } else {
                            self.status = format!("Could not launch {}", app.path);
                        }
                        dirty = true;
                    }
                }
            }
            PAGE_UI_CONTROLS => {
                self.page_scroll.set_bounds(390, view.h);
                let cr = self.studio_controls_rects();
                let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H);

                if matches!(ev, PointerEvent::Down { .. }) {
                    dirty |= self.tooltip.clear();
                } else if matches!(ev, PointerEvent::Move { .. }) {
                    dirty |= self.update_controls_tooltip(mx, my);
                }

                if self.select_box.open {
                    let (sd, _) = self.select_box.interact(cr.sel_r, SELECT_OPTS.len(), bounds, ev);
                    dirty |= sd;
                } else {
                    if self.page_scroll.interact_scrollbar(track, ev) {
                        dirty = true;
                    }
                    let seed = self
                        .demo_breadcrumb
                        .items
                        .last()
                        .map(|i| i.value.clone())
                        .unwrap_or_else(|| String::from("/"));
                    match self.demo_breadcrumb.interact(cr.bc_r, &seed, ev) {
                        BreadcrumbAction::Clicked(idx, _) => {
                            if idx + 1 < self.demo_breadcrumb.items.len() {
                                self.demo_breadcrumb.items.truncate(idx + 1);
                            }
                            dirty = true;
                        }
                        BreadcrumbAction::EnteredEdit => {
                            self.text_input.focused = false;
                            self.num_demo.focused = false;
                            dirty = true;
                        }
                        BreadcrumbAction::Redraw | BreadcrumbAction::CancelledEdit => dirty = true,
                        _ => {}
                    }

                    let (sd, _) = self.select_box.interact(cr.sel_r, SELECT_OPTS.len(), bounds, ev);
                    dirty |= sd;

                    let (id_dirty, _) = self.text_input.interact(cr.inp_r, ev);
                    dirty |= id_dirty;

                    if self.num_demo.is_over_field(cr.num_r, mx, my) {
                        over_ibeam = true;
                    }
                    let (nd, nv) = self.num_demo.interact(&mut self.ui, ID_NUM_DEMO_BASE, cr.num_r, ev);
                    dirty |= nd;
                    if let Some(v) = nv {
                        self.status = format!("NumberInput = {}px", v);
                    }

                    if self.ui.interact(id::BTN_PRIMARY, cr.btns[0], ev)
                        || self.ui.interact(id::BTN_OPER, cr.btns[1], ev)
                        || self.ui.interact(id::BTN_STD, cr.btns[2], ev)
                    {
                        self.clicks = self.clicks.saturating_add(1);
                        self.status = format!("Button clicks: {}", self.clicks);
                        dirty = true;
                    }
                    if self.ui.interact(id::BTN_DANGER, cr.btns[3], ev) {
                        self.clicks = 0;
                        self.slider_val = 50;
                        self.seg_idx = 0;
                        self.num_demo.set_value(24);
                        self.radio_idx = 0;
                        self.select_box.selected = 0;
                        self.text_input.clear();
                        self.status = String::from("Reset all studio controls");
                        dirty = true;
                    }
                    for i in 0..3 {
                        let sr = SegmentedControl::item_rect(cr.seg_r, 3, i);
                        if self.ui.interact(ID_SEG_DEMO_BASE + i as WidgetId, sr, ev) {
                            self.seg_idx = i;
                            dirty = true;
                        }
                    }
                    if self.ui.interact(id::TOG_GLASS, cr.tog_r, ev) {
                        self.glass_preview = !self.glass_preview;
                        dirty = true;
                    }
                    if self.ui.interact(id::CHK_BLUR, cr.chk_r, ev) {
                        self.chk_demo = !self.chk_demo;
                        dirty = true;
                    }
                    for (i, wid) in [id::RADIO_0, id::RADIO_1, id::RADIO_2].iter().enumerate() {
                        if self.ui.interact(*wid, cr.radios[i], ev) {
                            self.radio_idx = i;
                            dirty = true;
                        }
                    }
                    if let Some(v) = Slider::new(id::SLIDER_DEMO, cr.sl_r, self.slider_val, 0, 100)
                        .suffix("%")
                        .interact(&mut self.ui, ev)
                    {
                        self.slider_val = v;
                        dirty = true;
                    }
                }
                if cr.inp_r.contains(mx, my) || self.demo_breadcrumb.is_over_edit_area(cr.bc_r, mx, my)
                {
                    over_ibeam = true;
                }
            }
            PAGE_UI_VIEWS => {
                let sb_rect = self.studio_views_split_bounds();
                let mut host = NoopCursorHost;
                let split_dirty = self.split_pane.interact(&mut host, sb_rect, ev);
                let split_drag = self.split_pane.is_dragging();
                dirty |= split_dirty;
                let (_, div_r, _) = self.split_pane.panes(sb_rect);
                if div_r.contains(mx, my) || split_drag {
                    over_resize_h = true;
                }
                if !split_drag {
                    let (list_r, grid_r, tv_r) = self.studio_views_rects();
                    match self.demo_list.interact(list_r, ev) {
                        ListAction::Selected(_)
                        | ListAction::Activated(_)
                        | ListAction::RightClicked(_)
                        | ListAction::Redraw => dirty = true,
                        ListAction::None => {}
                    }
                    let (gd, ga) = self.demo_grid.interact(grid_r, ev);
                    if gd || ga != GridAction::None {
                        dirty = true;
                    }
                    if self.demo_text.interact(tv_r, ev) {
                        dirty = true;
                    }
                }
            }
            PAGE_UI_DIALOGS => {
                self.page_scroll.set_bounds(446, view.h);
                if self.page_scroll.interact_scrollbar(track, ev) {
                    dirty = true;
                }
                let (cp_r, btns, _, _) = self.studio_dialogs_rects();
                if self.picker.interact(cp_r, id::COLOR_PICKER, ev).is_some() {
                    dirty = true;
                }
                if self.ui.interact(id::DLG_FILE, btns[0], ev) {
                    let _ = win.openFileDialog(TAG_DLG_FILE, "Artan Guide — Open File", "/");
                    dirty = true;
                }
                if self.ui.interact(id::DLG_CONFIRM, btns[1], ev) {
                    let _ = win.confirmDialog(
                        TAG_DLG_CONFIRM,
                        3,
                        "Confirm Action",
                        "Do you want to apply the Artan UI sample action?",
                        "Apply",
                    );
                    dirty = true;
                }
                if self.ui.interact(id::DLG_MSG, btns[2], ev) {
                    let _ = win.messageDialog(
                        TAG_DLG_MSG,
                        0,
                        "Artan OS System Dialog",
                        "Native Layer 5 dialogs render above all apps with full theme & blur sync.",
                    );
                    dirty = true;
                }
                if self.ui.interact(id::DLG_PW, btns[3], ev) {
                    let _ = win.passwordDialog(
                        TAG_DLG_PW,
                        4,
                        "Masked Password Dialog",
                        "Enter any sample password to test native Layer 5 masking:",
                    );
                    dirty = true;
                }
            }
            _ => {}
        }

        win.setCursor(if over_resize_h {
            cursor_kind::RESIZE_H
        } else if over_ibeam {
            cursor_kind::IBEAM
        } else if self.ui.hovered.is_some()
            || (self.page == PAGE_UI_CONTROLS && self.demo_breadcrumb.is_over_segment())
        {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        let vis = self.ui.finish(ev);
        dirty || vis
    }
}
