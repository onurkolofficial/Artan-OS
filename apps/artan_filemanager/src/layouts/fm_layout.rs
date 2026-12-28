//! # File Manager Responsive Workspace Layout (`src/layouts/fm_layout.rs`)
//!
//! Computes CSD tab strip, toolbar, sidebar, main pane, grid viewport, and
//! footer geometry once and registers every element into [`ViewTree`].

use libartan_ui::{Rect, ViewTree, CSD_HEADER_H};

use crate::id;
use crate::models::file_model::{FOOTER_H, MAX_TABS, SIDEBAR_W, TOOLBAR_H};

pub struct FmLayout;

impl FmLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32, in_trash: bool, tab_count: usize) {
        tree.beginLayout();

        tree.register(id::TOP_BAR, Rect::new(0, 0, width.max(0), CSD_HEADER_H));

        // 1. Multi-tab CSD strip
        let left_x = 46;
        let right_lim = (width - 122).max(left_x + 80);
        let n = tab_count.max(1) as i32;
        let avail = (right_lim - left_x - 36).max(60);
        let tab_w = (avail / n).clamp(96, 174);
        let mut x = left_x;
        for i in 0..tab_count {
            let r = Rect::new(x, 6, tab_w - 4, CSD_HEADER_H - 12);
            let cr = Rect::new(r.right() - 22, r.y + (r.h - 18) / 2, 18, 18);
            tree.register(id::tab_id(i), r).focusable();
            tree.setVisible(id::tab_close_id(i), tab_count > 1);
            tree.register(id::tab_close_id(i), cr).focusable().with_z(2);
            x += tab_w;
        }
        let show_plus = tab_count < MAX_TABS;
        tree.setVisible(id::BTN_TAB_NEW, show_plus);
        if show_plus {
            tree.register(id::BTN_TAB_NEW, Rect::new((x + 2).min(right_lim - 28), 8, 28, 28))
                .focusable();
        }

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
