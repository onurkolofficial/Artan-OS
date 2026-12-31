//! # Artan Guide & UI Studio Responsive Layout (`src/layouts/uikit_layout.rs`)

use libartan_ui::{Rect, ViewTree, CSD_HEADER_H};

use crate::id;

pub const FOOTER_H: i32 = 26;

pub struct UiKitLayout;

impl UiKitLayout {
    pub fn build(tree: &mut ViewTree, w: i32, h: i32) {
        tree.beginLayout();

        // 1. Unified 44px CSD Topbar (Control Center layout)
        tree.register(id::TOP_BAR, Rect::new(0, 0, w, CSD_HEADER_H));
        tree.register(id::BTN_BACK, Rect::new(10, 8, 28, 28)).focusable();
        tree.register(id::BTN_FWD, Rect::new(42, 8, 28, 28)).focusable();
        tree.register(id::BTN_HOME, Rect::new(78, 8, 30, 28)).focusable();

        let sw = (w / 4).clamp(150, 236);
        let search_r = Rect::new((w - 126 - sw).max(260), 7, sw, 30);
        tree.register(id::TOP_SEARCH, search_r).focusable();

        // 2. Scrollable Home Welcome Viewport (includes Hero Banner + 2-column cards)
        let hero_h = if h < 500 { 96 } else { 108 };
        tree.register(id::HOME_HERO, Rect::new(24, CSD_HEADER_H + 14, (w - 48).max(240), hero_h));
        tree.register(
            id::HOME_VIEWPORT,
            Rect::new(
                24,
                CSD_HEADER_H + 12,
                (w - 48).max(240),
                (h - CSD_HEADER_H - 12 - FOOTER_H - 4).max(120),
            ),
        );

        // 3. Subpage 2-Column Layout (Docked Sidebar + Scrollable Content Card)
        let body_y = CSD_HEADER_H + 12;
        let body_h = (h - body_y - FOOTER_H - 8).max(140);
        let sb_w = (w / 4).clamp(182, 224);
        let sb_r = Rect::new(12, body_y, sb_w, body_h);
        let content_r = Rect::new(
            sb_r.right() + 12,
            body_y,
            (w - sb_r.right() - 24).max(260),
            body_h,
        );
        tree.register(id::SIDEBAR, sb_r);
        tree.register(id::CONTENT, content_r);

        // 4. Status Footer
        tree.register(id::STATUS_BAR, Rect::new(0, h - FOOTER_H, w, FOOTER_H));
    }
}
