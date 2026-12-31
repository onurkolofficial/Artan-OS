//! # Artan Guide & UI Studio CSD Topbar & Status Footer (`src/views/chrome_view.rs`)

use libartan_ui::{
    draw_outline_icon, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, Canvas, Color, CsdState, IconId, Rect, SidebarStyle, Theme,
    WidgetId, CSD_HEADER_H, SIDEBAR_ITEM_HEIGHT,
};

use crate::app::UiKitWindow;
use crate::id::{self, ID_SIDEBAR_ITEM_BASE};
use crate::models::uikit_model::*;

impl UiKitWindow {
    pub(crate) fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bar = Rect::new(0, 0, w, CSD_HEADER_H);
        let bar_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(96)
        } else {
            theme.bg.mix(theme.surface_alt, 38).with_alpha(64)
        };
        canvas.fill_rect(bar, bar_bg);
        canvas.fill_rect(
            Rect::new(0, CSD_HEADER_H - 1, w, 1),
            if theme.is_light {
                theme.border.with_alpha(84)
            } else {
                Color::rgba(255, 255, 255, 28)
            },
        );

        let rb = self.tree.rectOf(id::BTN_BACK);
        let rf = self.tree.rectOf(id::BTN_FWD);
        let rh = self.tree.rectOf(id::BTN_HOME);
        self.draw_nav_button(
            canvas,
            theme,
            rb,
            true,
            self.router.can_back(),
            self.ui.is_hovered(id::BTN_BACK),
        );
        self.draw_nav_button(
            canvas,
            theme,
            rf,
            false,
            self.router.can_forward(),
            self.ui.is_hovered(id::BTN_FWD),
        );
        self.draw_home_button(
            canvas,
            theme,
            rh,
            self.page == PAGE_HOME,
            self.ui.is_hovered(id::BTN_HOME),
        );

        let title = topic_title(&self.loc, self.page);
        let search = self.tree.rectOf(id::TOP_SEARCH);
        let title_max = (search.x - 14 - 122).max(60);
        canvas.draw_text(122, 14, &title, theme.text_primary, title_max);

        let top_hov = search.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.search
            .draw_styled(canvas, theme, search, self.search.focused, top_hov, true);

        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }

    fn draw_nav_button(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        rect: Rect,
        left: bool,
        enabled: bool,
        hovered: bool,
    ) {
        if hovered && enabled {
            canvas.fill_rounded_rect(
                rect,
                9,
                theme.accent.with_alpha(if theme.is_light { 42 } else { 44 }),
            );
        }
        let fg = if !enabled {
            theme.text_muted.with_alpha(110)
        } else if hovered {
            theme.accent.lighten(if theme.is_light { 0 } else { 22 })
        } else {
            theme.text_primary.mix(theme.text_muted, 42)
        };
        let cx = rect.x + rect.w / 2;
        let cy = rect.y + rect.h / 2;
        if left {
            canvas.draw_line(cx + 3, cy - 5, cx - 3, cy, 2, fg);
            canvas.draw_line(cx - 3, cy, cx + 3, cy + 5, 2, fg);
        } else {
            canvas.draw_line(cx - 3, cy - 5, cx + 3, cy, 2, fg);
            canvas.draw_line(cx + 3, cy, cx - 3, cy + 5, 2, fg);
        }
    }

    fn draw_home_button(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        rect: Rect,
        active: bool,
        hovered: bool,
    ) {
        if active {
            canvas.fill_rounded_rect(
                rect,
                9,
                theme.accent.with_alpha(if theme.is_light { 44 } else { 48 }),
            );
            canvas.stroke_rounded_rect(rect, 9, theme.accent.with_alpha(86));
        } else if hovered {
            canvas.fill_rounded_rect(
                rect,
                9,
                theme.accent.with_alpha(if theme.is_light { 34 } else { 38 }),
            );
        }
        let tint = if active || hovered {
            theme.accent.lighten(if theme.is_light { 0 } else { 26 })
        } else {
            theme.text_primary.mix(theme.text_muted, 50)
        };
        draw_outline_icon(
            canvas,
            IconId::Home,
            rect.x + (rect.w - 16) / 2,
            rect.y + (rect.h - 16) / 2,
            16,
            tint,
            255,
        );
        if active {
            canvas.fill_rounded_rect(
                Rect::new(rect.x + 9, rect.bottom() - 2, rect.w - 18, 2),
                1,
                tint,
            );
        }
    }

    pub(crate) fn sidebar_item_rects(&self) -> (Rect, alloc::vec::Vec<(usize, Rect)>, i32) {
        let sb = self.tree.rectOf(id::SIDEBAR);
        let view = Rect::new(sb.x + 1, sb.y + 4, (sb.w - 2).max(80), (sb.h - 8).max(40));
        let item_x = sb.x + 10;
        let item_w = (sb.w - 22).max(80);
        let mut items = alloc::vec::Vec::new();
        let mut y = 6;
        for g in 0..GROUPS.len() {
            y += 26;
            for t in &TOPICS {
                if t.group == g {
                    items.push((
                        t.page,
                        Rect::new(
                            item_x,
                            view.y + y - self.sidebar_scroll.offset,
                            item_w,
                            SIDEBAR_ITEM_HEIGHT,
                        ),
                    ));
                    y += SIDEBAR_ITEM_HEIGHT + 4;
                }
            }
            y += 8;
        }
        (view, items, y + 6)
    }

    pub(crate) fn draw_sidebar(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let sb = self.tree.rectOf(id::SIDEBAR);
        draw_sidebar_panel_styled(canvas, theme, sb, SidebarStyle::Card);

        let (view, _, total_h) = self.sidebar_item_rects();
        self.sidebar_scroll.set_bounds(total_h, view.h);

        canvas.set_clip(Some(view));
        let item_x = sb.x + 10;
        let item_w = (sb.w - 22).max(80);
        let mut y = 6;
        for (g, (gkey, gdef)) in GROUPS.iter().enumerate() {
            let glbl = self.loc.tr(gkey, gdef);
            draw_sidebar_section_styled(
                canvas,
                theme,
                Rect::new(
                    sb.x + 6,
                    view.y + y - self.sidebar_scroll.offset,
                    sb.w - 14,
                    22,
                ),
                &glbl,
                SidebarStyle::Card,
            );
            y += 26;
            for t in &TOPICS {
                if t.group == g {
                    let r = Rect::new(
                        item_x,
                        view.y + y - self.sidebar_scroll.offset,
                        item_w,
                        SIDEBAR_ITEM_HEIGHT,
                    );
                    let lbl = self.loc.tr(t.title_key, t.title_def);
                    draw_sidebar_item_styled(
                        canvas,
                        theme,
                        &self.ui,
                        ID_SIDEBAR_ITEM_BASE + t.page as WidgetId,
                        r,
                        &lbl,
                        t.icon,
                        self.page == t.page,
                        false,
                        SidebarStyle::Card,
                    );
                    y += SIDEBAR_ITEM_HEIGHT + 4;
                }
            }
            y += 8;
        }
        canvas.set_clip(None);

        let track = Rect::new(sb.right() - 8, view.y + 4, 5, (view.h - 8).max(16));
        self.sidebar_scroll.draw_scrollbar(canvas, theme, track);
    }

    pub(crate) fn draw_status_footer(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let foot = self.tree.rectOf(id::STATUS_BAR);
        canvas.fill_rect(
            foot,
            if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(86)
            } else {
                theme.bg.with_alpha(68)
            },
        );
        canvas.fill_rect(
            Rect::new(0, foot.y, foot.w, 1),
            if theme.is_light {
                theme.border.with_alpha(64)
            } else {
                Color::rgba(255, 255, 255, 22)
            },
        );
        canvas.fill_circle(16, foot.y + 13, 3, theme.ok_green);
        canvas.draw_text_px(
            26,
            foot.y + 6,
            &self.status,
            theme.text_muted,
            12,
            (foot.w - 190).max(80),
        );
        let ver = alloc::format!("Artan OS {}", libartan::ARTAN_OS_VERSION);
        canvas.draw_text_right(
            Rect::new(foot.right() - 176, foot.y + 5, 162, 16),
            &ver,
            theme.text_muted,
            1,
            0,
        );
    }
}
