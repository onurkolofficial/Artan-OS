//! # Artan Store Responsive Layout (`src/layouts/store_layout.rs`)

use libartan_ui::{Rect, ViewTree, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H};

use crate::id;
use crate::models::store_model::{FOOTER_H, SIDEBAR_W, StoreRoute, TAB_DISCOVER};

pub struct StoreLayout;

impl StoreLayout {
    pub fn build(
        tree: &mut ViewTree,
        width: i32,
        height: i32,
        route: &StoreRoute,
        server_offline: bool,
    ) {
        tree.beginLayout();

        let w = width.max(640);
        let h = height.max(420);

        tree.register(id::TOP_BAR, Rect::new(0, 0, w, CSD_HEADER_H));
        tree.register(id::FOOTER, Rect::new(0, h - FOOTER_H, w, FOOTER_H));

        let side = Rect::new(0, CSD_HEADER_H, SIDEBAR_W, (h - CSD_HEADER_H - FOOTER_H).max(120));
        tree.register(id::SIDEBAR, side);
        for idx in 0..4 {
            let r = Rect::new(12, CSD_HEADER_H + 38 + (idx as i32) * 42, SIDEBAR_W - 24, 36);
            tree.register(id::side_tab(idx), r).focusable();
        }
        let set_r = Rect::new(12, h - FOOTER_H - 46, SIDEBAR_W - 24, 36);
        tree.register(id::SIDE_SETTINGS, set_r).focusable();

        let content = Rect::new(
            SIDEBAR_W,
            CSD_HEADER_H,
            (w - SIDEBAR_W).max(320),
            (h - CSD_HEADER_H - FOOTER_H).max(160),
        );
        tree.register(id::CONTENT, content);

        let show_search = matches!(route, StoreRoute::Tab(TAB_DISCOVER)) && !server_offline;
        let ref_w = 104;
        let search_r = Rect::new(
            content.x + 18,
            content.y + 14,
            (content.w - 36 - ref_w - 10).max(160),
            BUTTON_HEIGHT_COMPACT,
        );
        let ref_r = Rect::new(
            search_r.right() + 10,
            content.y + 14,
            ref_w,
            BUTTON_HEIGHT_COMPACT,
        );
        tree.setVisible(id::SEARCH_INPUT, show_search);
        tree.setVisible(id::BTN_REFRESH, show_search);
        tree.register(id::SEARCH_INPUT, search_r).focusable();
        tree.register(id::BTN_REFRESH, ref_r).focusable();

        let vp_top = if show_search {
            search_r.bottom() + 10
        } else {
            content.y + 12
        };
        let vp = Rect::new(
            content.x + 18,
            vp_top,
            (content.w - 36).max(240),
            (content.bottom() - vp_top - 8).max(120),
        );
        tree.register(id::VIEWPORT, vp);
    }
}
