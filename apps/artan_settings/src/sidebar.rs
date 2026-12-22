//! Category-page sidebar: Home item, compact settings search, grouped navigation rows and scrolling.

use alloc::vec::Vec;

use libartan_ui::{
    draw_sidebar_item, draw_sidebar_panel, draw_sidebar_section, Canvas, IconId, PointerEvent, Rect,
    Theme, WidgetId, SIDEBAR_ITEM_HEIGHT, SIDEBAR_WIDTH,
};

use crate::app::SettingsWindow;
use crate::model::*;

const SIDEBAR_SIDE_PAD: i32 = 14;
const SIDEBAR_TOP_PAD: i32 = 8;
const SIDEBAR_BOTTOM_PAD: i32 = 34;
const SIDEBAR_HOME_H: i32 = 36;
const SIDEBAR_SEARCH_H: i32 = 32;
const SIDEBAR_SECTION_H: i32 = 24;

enum SidebarEntryKind {
    Header(usize),
    Nav(usize),
}

struct SidebarEntry {
    kind: SidebarEntryKind,
    rect: Rect,
}

impl SettingsWindow {
    pub(crate) fn sidebar_rect(&self) -> Rect {
        let y = libartan_ui::CSD_HEADER_H + SIDEBAR_TOP_PAD;
        let h = (self.height - y - SIDEBAR_BOTTOM_PAD).max(120);
        Rect::new(SIDEBAR_SIDE_PAD, y, SIDEBAR_WIDTH, h)
    }

    pub(crate) fn sidebar_search_rect(&self) -> Rect {
        let sb = self.sidebar_rect();
        Rect::new(sb.x + 10, sb.y + 10, sb.w - 20, SIDEBAR_SEARCH_H)
    }

    pub(crate) fn sidebar_home_rect(&self) -> Rect {
        let search = self.sidebar_search_rect();
        let sb = self.sidebar_rect();
        Rect::new(
            sb.x + 10,
            search.bottom() + 8,
            sb.w - 20,
            SIDEBAR_HOME_H,
        )
    }

    pub(crate) fn sidebar_nav_rect(&self) -> Rect {
        let sb = self.sidebar_rect();
        let home = self.sidebar_home_rect();
        let y = home.bottom() + 8;
        let h = (sb.bottom() - 10 - y).max(60);
        Rect::new(sb.x + 10, y, sb.w - 20, h)
    }

    fn layout_sidebar_entries(&self, nav: Rect, offset: i32) -> (Vec<SidebarEntry>, i32) {
        let matching = self.matching_categories();
        let row_w = (nav.w - 8).max(80);
        let start_y = nav.y - offset;
        let mut y = start_y;
        let mut entries = Vec::new();
        for group in 0..GROUPS.len() {
            let in_group: Vec<usize> = matching
                .iter()
                .copied()
                .filter(|&page| CATEGORIES[page % PAGE_COUNT].group == group)
                .collect();
            if in_group.is_empty() {
                continue;
            }
            entries.push(SidebarEntry {
                kind: SidebarEntryKind::Header(group),
                rect: Rect::new(nav.x, y, row_w, SIDEBAR_SECTION_H),
            });
            y += SIDEBAR_SECTION_H + 2;
            for page in in_group {
                entries.push(SidebarEntry {
                    kind: SidebarEntryKind::Nav(page),
                    rect: Rect::new(nav.x, y, row_w, SIDEBAR_ITEM_HEIGHT),
                });
                y += SIDEBAR_ITEM_HEIGHT;
            }
            y += 6;
        }
        let total_h = (y - start_y).max(0) + 8;
        (entries, total_h)
    }

    pub(crate) fn interact_sidebar(&mut self, ev: PointerEvent) -> bool {
        let sb = self.sidebar_rect();
        let home = self.sidebar_home_rect();
        let nav = self.sidebar_nav_rect();
        let mut acted = false;

        if self.ui.interact(ID_SIDEBAR_HOME, home, ev) {
            self.navigate(PAGE_HOME);
            acted = true;
        }

        if !acted {
            let (_, total_h) = self.layout_sidebar_entries(nav, 0);
            self.sidebar_scroll.set_bounds(total_h, nav.h);
            let (entries, _) = self.layout_sidebar_entries(nav, self.sidebar_scroll.offset);
            for entry in entries {
                if let SidebarEntryKind::Nav(page) = entry.kind {
                    let visible = intersect_rect(entry.rect, nav);
                    if visible.w > 0 && visible.h > 22 {
                        let id = ID_SIDEBAR_NAV_BASE + page as WidgetId;
                        if self.ui.interact(id, visible, ev) {
                            self.navigate(page);
                            acted = true;
                            break;
                        }
                    }
                }
            }
        }

        if !acted {
            let track = Rect::new(sb.right() - 9, nav.y, 6, nav.h);
            if self.sidebar_scroll.interact_scrollbar(track, ev) {
                acted = true;
            }
        }
        acted
    }

    pub(crate) fn draw_sidebar(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let sb = self.sidebar_rect();
        draw_sidebar_panel(canvas, theme, sb);

        let search = self.sidebar_search_rect();
        let search_focus = self.search.focused && self.search_in_sidebar;
        let search_hover = search.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.search
            .draw_styled(canvas, theme, search, search_focus, search_hover, true);

        let home = self.sidebar_home_rect();
        let home_label = self.loc.tr("settings.home.page", "Home Page");
        draw_sidebar_item(
            canvas,
            theme,
            &self.ui,
            ID_SIDEBAR_HOME,
            home,
            &home_label,
            IconId::Home,
            false,
        );

        let nav = self.sidebar_nav_rect();
        let matching = self.matching_categories();
        let (_, total_h) = self.layout_sidebar_entries(nav, 0);
        self.sidebar_scroll.set_bounds(total_h, nav.h);
        let (entries, _) = self.layout_sidebar_entries(nav, self.sidebar_scroll.offset);

        canvas.set_clip(Some(nav));
        if matching.is_empty() {
            let empty = self.loc.tr(
                "settings.home.no_results",
                "No settings match your search",
            );
            canvas.draw_text(
                nav.x + 8,
                nav.y + 8,
                &empty,
                theme.text_muted,
                (nav.w - 16).max(40),
            );
        }
        for entry in entries {
            let visible = intersect_rect(entry.rect, nav);
            if visible.w <= 0 || visible.h <= 0 {
                continue;
            }
            match entry.kind {
                SidebarEntryKind::Header(group) => {
                    let label = group_title(&self.loc, group);
                    draw_sidebar_section(canvas, theme, entry.rect, &label);
                }
                SidebarEntryKind::Nav(page) => {
                    let label = category_title(&self.loc, page);
                    let id = ID_SIDEBAR_NAV_BASE + page as WidgetId;
                    draw_sidebar_item(
                        canvas,
                        theme,
                        &self.ui,
                        id,
                        entry.rect,
                        &label,
                        CATEGORIES[page % PAGE_COUNT].icon,
                        self.page == page,
                    );
                }
            }
        }
        canvas.set_clip(None);

        let track = Rect::new(sb.right() - 9, nav.y, 6, nav.h);
        self.sidebar_scroll.draw_scrollbar(canvas, theme, track);
    }
}
