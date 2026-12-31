//! # System Settings Responsive Window Layout (`src/layouts/settings_layout.rs`)
//!
//! Computes all top-bar, search, sidebar, home, content, viewport, and status
//! footer bounds once and registers them into [`ViewTree`] for `getById`.

use libartan_ui::{Rect, SubPage, ViewTree, CSD_HEADER_H, SIDEBAR_WIDTH};

use crate::id;
use crate::models::settings_model::PAGE_HOME;

const SIDEBAR_SIDE_PAD: i32 = 14;
const SIDEBAR_TOP_PAD: i32 = 8;
const SIDEBAR_BOTTOM_PAD: i32 = 34;
const SIDEBAR_HOME_H: i32 = 36;
const HOME_SIDE_PAD: i32 = 20;

pub struct SettingsLayout;

impl SettingsLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32, page: usize, hide_sidebar: bool) {
        tree.beginLayout();

        tree.register(id::TOP_BAR, Rect::new(0, 0, width.max(0), CSD_HEADER_H));
        tree.register(id::BTN_BACK, Rect::new(12, 7, 32, 30)).focusable();
        tree.register(id::BTN_FWD, Rect::new(50, 7, 32, 30)).focusable();
        tree.register(id::BTN_HOME, Rect::new(88, 7, 32, 30)).focusable();

        let search_r = if page == PAGE_HOME {
            let sw = (width - 420).clamp(220, 380);
            Rect::new((width - sw) / 2, 7, sw, 30)
        } else {
            let sw = (width - 460).clamp(220, 340);
            Rect::new(width - 126 - sw, 7, sw, 30)
        };
        tree.register(id::SEARCH_BAR, search_r).focusable();

        // Sidebar geometry (always computed for SubPage reference, hidden on Home or collapsed SubPage)
        let sb_y = CSD_HEADER_H + SIDEBAR_TOP_PAD;
        let sb_h = (height - sb_y - SIDEBAR_BOTTOM_PAD).max(120);
        let sb = Rect::new(SIDEBAR_SIDE_PAD, sb_y, SIDEBAR_WIDTH, sb_h);
        let sb_home = Rect::new(sb.x + 10, sb.y + 10, sb.w - 20, SIDEBAR_HOME_H);
        let sb_nav_y = sb_home.bottom() + 8;
        let sb_nav = Rect::new(sb.x + 10, sb_nav_y, sb.w - 20, (sb.bottom() - 10 - sb_nav_y).max(60));

        let show_sb = page != PAGE_HOME && !hide_sidebar;
        tree.setVisible(id::SIDEBAR, show_sb);
        tree.setVisible(id::SIDEBAR_HOME, show_sb);
        tree.setVisible(id::SIDEBAR_NAV, show_sb);
        tree.register(id::SIDEBAR, sb);
        tree.register(id::SIDEBAR_HOME, sb_home).focusable();
        tree.register(id::SIDEBAR_NAV, sb_nav);

        // Home scrollable viewport (contains welcome hero banner, heading, and category cards)
        let hero_h = if height < 560 { 96 } else { 112 };
        let hvp_y = CSD_HEADER_H + 10;
        let hero = Rect::new(HOME_SIDE_PAD, hvp_y, (width - HOME_SIDE_PAD * 2).max(160), hero_h);
        let hvp = Rect::new(
            HOME_SIDE_PAD,
            hvp_y,
            (width - HOME_SIDE_PAD * 2).max(160),
            (height - 30 - hvp_y).max(80),
        );
        tree.setVisible(id::HOME_HERO, page == PAGE_HOME);
        tree.setVisible(id::HOME_VIEWPORT, page == PAGE_HOME);
        tree.register(id::HOME_HERO, hero);
        tree.register(id::HOME_VIEWPORT, hvp);

        // Category content & viewport
        let body = Rect::new(0, CSD_HEADER_H + 8, width, (height - CSD_HEADER_H - 42).max(120));
        let content = SubPage::content_rect(body, sb, hide_sidebar, 14);
        let viewport = SubPage::viewport_rect(content);
        tree.setVisible(id::CONTENT_AREA, page != PAGE_HOME);
        tree.setVisible(id::VIEWPORT, page != PAGE_HOME);
        tree.register(id::CONTENT_AREA, content);
        tree.register(id::VIEWPORT, viewport);

        // Status footer
        tree.register(id::STATUS_FOOTER, Rect::new(0, height - 26, width.max(0), 26));
    }
}
