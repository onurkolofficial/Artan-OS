//! # File Manager Responsive Workspace Layout (`src/layouts/fm_layout.rs`)
//!
//! Computes CSD tab strip, toolbar, sidebar, main pane, grid viewport, and
//! footer geometry once and registers every element into [`ViewTree`].

use libartan_ui::{Rect, ViewTree, CSD_HEADER_H};

use crate::id;
use crate::models::file_model::{FOOTER_H, SIDEBAR_W, TOOLBAR_H};

pub struct FmLayout;

impl FmLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32, in_trash: bool, admin_badge_w: i32) {
        tree.beginLayout();

        tree.register(id::TOP_BAR, Rect::new(0, 0, width.max(0), CSD_HEADER_H));

        // 1. Optional Administrator badge + scrollable multi-tab CSD strip zone
        let start_x = if admin_badge_w > 0 {
            let badge_r = Rect::new(40, (CSD_HEADER_H - 24) / 2, admin_badge_w, 24);
            tree.setVisible(id::ADMIN_BADGE, true);
            tree.register(id::ADMIN_BADGE, badge_r);
            badge_r.right() + 8
        } else {
            tree.setVisible(id::ADMIN_BADGE, false);
            tree.register(id::ADMIN_BADGE, Rect::new(0, 0, 0, 0));
            44
        };
        let right_lim = (width - 124).max(start_x + 64);
        tree.register(
            id::TAB_STRIP,
            Rect::new(start_x, 0, (right_lim - start_x).max(64), CSD_HEADER_H),
        );

        // 2. Toolbar (nav, breadcrumb/path, search, optional Empty Trash, view/more toggles)
        let bar = Rect::new(0, CSD_HEADER_H, width.max(0), TOOLBAR_H);
        let by = bar.y + (bar.h - 30) / 2;
        tree.register(id::TOOLBAR, bar);
        tree.register(id::BTN_BACK, Rect::new(12, by, 30, 30)).focusable();
        tree.register(id::BTN_FWD, Rect::new(46, by, 30, 30)).focusable();
        tree.register(id::BTN_UP, Rect::new(80, by, 30, 30)).focusable();
        tree.register(id::BTN_REFRESH, Rect::new(114, by, 30, 30)).focusable();

        let r_more = Rect::new((width - 12 - 30).max(400), by, 30, 30);
        let r_grid = Rect::new(r_more.x - 36, by, 30, 30);
        let r_tbl = Rect::new(r_grid.x - 36, by, 30, 30);
        tree.register(id::BTN_TABLE_VIEW, r_tbl).focusable();
        tree.register(id::BTN_GRID_VIEW, r_grid).focusable();
        tree.register(id::BTN_MORE_MENU, r_more).focusable();

        tree.setVisible(id::BTN_EMPTY_TRASH, in_trash);
        let right_edge = if in_trash {
            let et = Rect::new((r_tbl.x - 102).max(320), by, 94, 30);
            tree.register(id::BTN_EMPTY_TRASH, et).focusable();
            et.x
        } else {
            r_tbl.x
        };
        let search_w = (width * 22 / 100).clamp(136, 224);
        let search_r = Rect::new((right_edge - 10 - search_w).max(260), by, search_w, 30);
        let path_r = Rect::new(154, by, (search_r.x - 164).max(96), 30);
        tree.register(id::PATH_BAR, path_r).focusable();
        tree.register(id::SEARCH_INPUT, search_r).focusable();

        // 3. Sidebar, Main Pane, Grid Viewport, Footer
        let top = CSD_HEADER_H + TOOLBAR_H;
        let body_h = (height - top - FOOTER_H).max(80);
        let side_w = if width >= 560 { SIDEBAR_W } else { 0 };
        let side = Rect::new(0, top, side_w, body_h);
        tree.setVisible(id::SIDEBAR, side_w > 0);
        tree.register(id::SIDEBAR, side);

        let main = Rect::new(side.right(), top, (width - side.right()).max(180), body_h);
        tree.register(id::MAIN_PANE, main);
        tree.register(id::GRID_VIEWPORT, main.inset(8, 8));
        tree.register(id::FOOTER, Rect::new(0, height - FOOTER_H, width.max(0), FOOTER_H));
    }
}
