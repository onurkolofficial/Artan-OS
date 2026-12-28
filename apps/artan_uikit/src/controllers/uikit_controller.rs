use alloc::string::String;

use libartan::{cursor_kind, uptime_ms};
use libartan_ui::{
    ArtanWindow, BreadcrumbAction, CsdAction, GridAction, ListAction, PointerEvent, Rect,
    SegmentedControl, Slider, WidgetId, CSD_HEADER_H,
};

use crate::app::UiKitWindow;
use crate::data::showcase_data::SELECT_OPTS;
use crate::id;
use crate::models::uikit_model::*;

impl UiKitWindow {
    pub(crate) fn tab_labels(&self) -> [String; 4] {
        [
            self.loc.tr("uikit.tab.controls", "Controls"),
            self.loc.tr("uikit.tab.views", "Views"),
            self.loc.tr("uikit.tab.dialogs", "Color & Dialogs"),
            self.loc.tr("uikit.tab.theme", "Theme & Metrics"),
        ]
    }


    pub(crate) fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if let CsdAction::TabSelected(t) =
            self.csd.interact_tabs(win, &mut self.ui, ev, 4, false, false)
        {
            self.tab = t;
            self.router.push(ShowcaseTab::from_index(t));
            self.select_box.open = false;
            self.demo_breadcrumb.cancel_edit();
            let _ = self.tooltip.clear();
            let _ = self.ui.finish(ev);
            return true;
        }

        let mut acted = false;
        let mut over_ibeam = false;
        let mut over_hand = false;
        let (mx, my) = ev.coords();
        let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H);

        if matches!(ev, PointerEvent::Down { .. }) {
            if self.tooltip.clear() {
                acted = true;
            }
        }

        if self.tab == 0 {
            let (bc_r, btns, seg_r, sl_r, tog_r, chk_r, radios, sel_r, inp_r) = self.controls_rects();
            let seed = self.breadcrumb_seed();
            match self.demo_breadcrumb.interact(bc_r, &seed, ev) {
                BreadcrumbAction::Clicked(idx, _) => {
                    self.demo_breadcrumb.items.truncate(idx + 1);
                    self.demo_breadcrumb.hovered = None;
                    acted = true;
                }
                BreadcrumbAction::EnteredEdit | BreadcrumbAction::CancelledEdit | BreadcrumbAction::Redraw => {
                    acted = true;
                }
                _ => {}
            }
            if self.demo_breadcrumb.is_over_edit_area(bc_r, mx, my) {
                over_ibeam = true;
            } else if self.demo_breadcrumb.is_over_segment() {
                over_hand = true;
            }
            if inp_r.contains(mx, my) {
                over_ibeam = true;
            }
            if let PointerEvent::Move { x, y } = ev {
                let now = uptime_ms();
                if self.select_box.open || self.demo_breadcrumb.editing {
                    if self.tooltip.clear() {
                        acted = true;
                    }
                } else {
                    let tips: [(WidgetId, Rect, &str, Option<&str>); 5] = [
                        (id::BREADCRUMB, bc_r, "Breadcrumb: click segment or empty area to edit", None),
                        (id::BTN_PRIMARY, btns[0], "Primary accent action button", Some("+1")),
                        (id::BTN_OPER, btns[1], "Operator secondary action button", Some("+1")),
                        (id::BTN_STD, btns[2], "Standard neutral surface button", Some("+1")),
                        (id::BTN_DANGER, btns[3], "Reset click counter to zero", Some("0")),
                    ];
                    let mut hit_tip = false;
                    for (tid, tr, tmsg, tsc) in tips {
                        if tr.contains(x, y) {
                            if self.tooltip.set_hover(tid, tr, tmsg, tsc, now) {
                                acted = true;
                            }
                            hit_tip = true;
                            break;
                        }
                    }
                    if !hit_tip && self.tooltip.clear() {
                        acted = true;
                    }
                }
            }
            if self.select_box.open {
                let (consumed, picked) =
                    self.select_box.interact(sel_r, SELECT_OPTS.len(), bounds, ev);
                if let Some(i) = picked {
                    self.select_box.selected = i;
                    acted = true;
                }
                if consumed {
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }
            let (sel_dirty, picked) =
                self.select_box.interact(sel_r, SELECT_OPTS.len(), bounds, ev);
            if let Some(i) = picked {
                self.select_box.selected = i;
                acted = true;
            } else if sel_dirty {
                acted = true;
            }
            let (in_dirty, _) = self.text_input.interact(inp_r, ev);
            if in_dirty {
                acted = true;
            }
            for (i, id) in [id::BTN_PRIMARY, id::BTN_OPER, id::BTN_STD, id::BTN_DANGER]
                .iter()
                .enumerate()
            {
                if self.ui.interact(*id, btns[i], ev) {
                    if *id == id::BTN_DANGER {
                        self.clicks = 0;
                    } else {
                        self.clicks = self.clicks.saturating_add(1);
                    }
                    acted = true;
                }
            }
            let seg = SegmentedControl::new(id::SEG_DEMO, 3);
            if let Some(i) = seg.interact(&mut self.ui, seg_r, ev) {
                self.seg_idx = i;
                acted = true;
            }
            let sl = Slider::new(id::SLIDER_DEMO, sl_r, self.slider_val, 0, 100).suffix("%");
            if let Some(next) = sl.interact(&mut self.ui, ev) {
                self.slider_val = next;
                acted = true;
            }
            if self.ui.interact(id::TOG_GLASS, tog_r, ev) {
                self.glass_preview = !self.glass_preview;
                acted = true;
            }
            if self.ui.interact(id::CHK_BLUR, chk_r, ev) {
                self.chk_demo = !self.chk_demo;
                acted = true;
            }
            for (i, id) in [id::RADIO_0, id::RADIO_1, id::RADIO_2].iter().enumerate() {
                if self.ui.interact(*id, radios[i], ev) {
                    self.radio_idx = i;
                    acted = true;
                }
            }
        } else if self.tab == 1 {
            let sb = self.views_split_bounds();
            if self.split_pane.interact(win, sb, ev) {
                let vis = self.ui.finish(ev);
                return true || vis;
            }
            let (list_r, grid_r, tv_r) = self.views_rects();
            if self.demo_list.interact(list_r, ev) != ListAction::None {
                acted = true;
            }
            let (g_dirty, g_act) = self.demo_grid.interact(grid_r, ev);
            if g_dirty || !matches!(g_act, GridAction::None) {
                acted = true;
            }
            if self.demo_text.interact(tv_r, ev) {
                acted = true;
            }
        } else if self.tab == 2 {
            let (cp_r, btns) = self.dialog_rects();
            if self.picker.interact(cp_r, id::COLOR_PICKER, ev).is_some() {
                acted = true;
            }
            if self.ui.interact(id::DLG_FILE, btns[0], ev) {
                let _ = win.openFileDialog(TAG_DLG_FILE, "Artan UI File Picker Demo", "/System/ui/Wallpapers");
                acted = true;
            }
            if self.ui.interact(id::DLG_CONFIRM, btns[1], ev) {
                let _ = win.confirmDialog(
                    TAG_DLG_CONFIRM,
                    3,
                    "Confirm Action",
                    "This native Layer 5 confirmation dialog is triggered via SYS_DIALOG.",
                    "Confirm",
                );
                acted = true;
            }
            if self.ui.interact(id::DLG_MSG, btns[2], ev) {
                let _ = win.messageDialog(
                    TAG_DLG_MSG,
                    0,
                    "Artan UI",
                    "All Ring 3 apps share the same frosted-glass Artan UI component library.",
                );
                acted = true;
            }
        } else if self.drag.interact(win, self.body_rect(), ev, &[], false) {
            let _ = self.ui.finish(ev);
            return true;
        }

        win.setCursor(if over_ibeam {
            cursor_kind::IBEAM
        } else if over_hand || self.ui.hovered.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}
