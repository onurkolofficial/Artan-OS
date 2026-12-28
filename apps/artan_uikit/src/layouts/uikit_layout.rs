use alloc::format;
use alloc::string::String;
use alloc::vec;

use libartan_ui::{
    BreadcrumbItem, IconId, Rect, ViewTree, BREADCRUMB_HEIGHT, BUTTON_HEIGHT, CHECKBOX_HEIGHT,
    CSD_HEADER_H, RADIO_HEIGHT, TOGGLE_HEIGHT,
};

use crate::app::UiKitWindow;
use crate::id;

pub struct UiKitLayout;

impl UiKitLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {
        tree.beginLayout();
        tree.register(id::BODY, Rect::new(14, CSD_HEADER_H + 10, (width - 28).max(200), (height - CSD_HEADER_H - 46).max(160)));
    }
}

impl UiKitWindow {
    pub(crate) fn body_rect(&self) -> Rect {
        Rect::new(
            14,
            CSD_HEADER_H + 10,
            (self.width - 28).max(200),
            (self.height - CSD_HEADER_H - 22).max(160),
        )
    }

    pub(crate) fn controls_rects(&self) -> (Rect, [Rect; 4], Rect, Rect, Rect, Rect, [Rect; 3], Rect, Rect) {
        let b = self.body_rect();
        let bc_r = Rect::new(b.x + 12, b.y + 32, b.w - 24, BREADCRUMB_HEIGHT);
        let bw = ((b.w - 42) / 4).max(60);
        let y1 = bc_r.bottom() + 8;
        let btns = [
            Rect::new(b.x + 12, y1, bw, BUTTON_HEIGHT),
            Rect::new(b.x + 18 + bw, y1, bw, BUTTON_HEIGHT),
            Rect::new(b.x + 24 + bw * 2, y1, bw, BUTTON_HEIGHT),
            Rect::new(b.x + 30 + bw * 3, y1, bw, BUTTON_HEIGHT),
        ];
        let seg_r = Rect::new(b.x + 12, y1 + BUTTON_HEIGHT + 8, b.w - 24, 34);
        let sl_r = Rect::new(b.x + 12, seg_r.bottom() + 8, b.w - 24, 32);
        let half_w = ((b.w - 32) / 2).max(120);
        let tog_r = Rect::new(b.x + 12, sl_r.bottom() + 8, half_w, TOGGLE_HEIGHT);
        let chk_r = Rect::new(tog_r.right() + 8, sl_r.bottom() + 8, b.right() - 12 - (tog_r.right() + 8), CHECKBOX_HEIGHT);
        let rw = ((b.w - 40) / 3).max(90);
        let ry = tog_r.bottom() + 8;
        let radios = [
            Rect::new(b.x + 12, ry, rw, RADIO_HEIGHT),
            Rect::new(b.x + 20 + rw, ry, rw, RADIO_HEIGHT),
            Rect::new(b.x + 28 + rw * 2, ry, rw, RADIO_HEIGHT),
        ];
        let sel_r = Rect::new(b.x + 12, ry + RADIO_HEIGHT + 8, 240, 38);
        let inp_r = Rect::new(sel_r.right() + 12, ry + RADIO_HEIGHT + 10, (b.right() - 12 - sel_r.right() - 12).max(120), 34);
        (bc_r, btns, seg_r, sl_r, tog_r, chk_r, radios, sel_r, inp_r)
    }

    pub(crate) fn breadcrumb_seed(&self) -> String {
        self.demo_breadcrumb
            .items
            .last()
            .map(|it| it.value.clone())
            .unwrap_or_else(|| String::from("/"))
    }

    pub(crate) fn apply_breadcrumb_path(&mut self, raw: &str) {
        let clean = raw.trim().trim_end_matches('/');
        let mut items = vec![BreadcrumbItem::new("Artan OS", "/").with_icon(IconId::Home)];
        let mut acc = String::new();
        for part in clean.split('/').filter(|p| !p.is_empty()) {
            acc = format!("{}/{}", acc, part);
            items.push(BreadcrumbItem::new(part, acc.clone()));
        }
        self.demo_breadcrumb.set_items(items);
    }

    pub(crate) fn views_split_bounds(&self) -> Rect {
        let b = self.body_rect();
        Rect::new(b.x + 12, b.y + 34, b.w - 24, (b.h - 46).max(160))
    }

    pub(crate) fn views_rects(&self) -> (Rect, Rect, Rect) {
        let sb = self.views_split_bounds();
        let (left_p, _, right_p) = self.split_pane.panes(sb);
        let grid_h = 94.min((right_p.h / 2).max(74));
        let grid_r = Rect::new(right_p.x, right_p.y, right_p.w, grid_h);
        let tv_r = Rect::new(right_p.x, grid_r.bottom() + 8, right_p.w, (right_p.h - grid_h - 8).max(60));
        (left_p, grid_r, tv_r)
    }

    pub(crate) fn dialog_rects(&self) -> (Rect, [Rect; 3]) {
        let b = self.body_rect();
        let cp_r = Rect::new(b.x + 12, b.y + 12, b.w - 24, 266);
        let by = cp_r.bottom() + 16;
        let bw = ((b.w - 40) / 3).max(90);
        let btns = [
            Rect::new(b.x + 12, by, bw, BUTTON_HEIGHT),
            Rect::new(b.x + 20 + bw, by, bw, BUTTON_HEIGHT),
            Rect::new(b.x + 28 + bw * 2, by, bw, BUTTON_HEIGHT),
        ];
        (cp_r, btns)
    }

}
