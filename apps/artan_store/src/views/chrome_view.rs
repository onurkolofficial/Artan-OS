//! # Artan Store Topbar, Docked Sidebar & Footer Chrome (`src/views/chrome_view.rs`)

use alloc::format;

use libartan_ui::{
    draw_icon, draw_sidebar_footer_divider, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, Canvas, Color, CsdState, IconId, Rect, SidebarStyle, Theme,
    CSD_HEADER_H,
};

use crate::app::StoreWindow;
use crate::id;
use crate::models::store_model::*;

impl StoreWindow {
    pub(crate) fn dev_badge_rect(&self) -> Option<Rect> {
        if !self.dev_session.logged_in {
            return None;
        }
        let lbl = format!("@{}", self.dev_session.handle);
        let pw = (Canvas::measure_text_px(&lbl, 13) + 28).clamp(84, 180);
        let pr = Rect::new(self.width - 118 - pw, 9, pw, 26);
        if pr.x > 200 {
            Some(pr)
        } else {
            None
        }
    }

    pub(crate) fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(132)
        } else {
            theme.bg.mix(theme.surface_alt, 38).with_alpha(104)
        };
        canvas.fill_rect(Rect::new(0, 0, w, CSD_HEADER_H), bg);
        canvas.fill_rect(
            Rect::new(0, CSD_HEADER_H - 1, w, 1),
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );

        let badge = Rect::new(14, 9, 26, 26);
        canvas.fill_rounded_rect(badge, 8, Color::rgb(14, 165, 233).with_alpha(58));
        draw_icon(canvas, theme, IconId::StoreApp, badge.x + 3, badge.y + 3, 20, 255);

        let title = self.loc.tr("store.title", "Store");
        canvas.draw_text(48, 14, &title, theme.text_primary, 220);

        // Signed-in developer badge pill on right side of CSD header
        if let Some(pr) = self.dev_badge_rect() {
            let lbl = format!("@{}", self.dev_session.handle);
            let hovered = self.ui.is_hovered(id::DEV_BADGE);
            let active = self.ui.is_active(id::DEV_BADGE);
            let pbg = if active {
                theme.accent.with_alpha(if theme.is_light { 52 } else { 64 })
            } else if hovered {
                if theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(220)
                } else {
                    theme.surface_alt.lighten(14).with_alpha(178)
                }
            } else if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(178)
            } else {
                theme.surface_alt.with_alpha(138)
            };
            let prim = if hovered || active {
                theme.accent.with_alpha(168)
            } else {
                theme.accent.with_alpha(96)
            };
            canvas.fill_rounded_rect(pr, 8, pbg);
            canvas.stroke_rounded_rect(pr, 8, prim);
            let dot_col = if self.server_offline {
                theme.danger_red
            } else {
                theme.ok_green
            };
            canvas.fill_circle(pr.x + 11, pr.y + 13, 3, dot_col);
            canvas.draw_text_px(
                pr.x + 20,
                pr.y + 6,
                &lbl,
                theme.text_primary,
                13,
                pr.w - 24,
            );
        }

        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }

    pub(crate) fn draw_sidebar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let side = self.tree.rectOf(id::SIDEBAR);
        draw_sidebar_panel_styled(canvas, theme, side, SidebarStyle::Docked);

        let hdr = self.loc.tr("store.sidebar.heading", "ARTAN STORE");
        draw_sidebar_section_styled(
            canvas,
            theme,
            Rect::new(side.x + 2, CSD_HEADER_H + 8, SIDEBAR_W - 12, 24),
            &hdr,
            SidebarStyle::Docked,
        );

        let items = [
            (IconId::StoreApp, self.loc.tr("store.tab.discover", "Discover")),
            (IconId::Download, self.loc.tr("store.tab.installed", "Installed & Updates")),
            (IconId::User, self.loc.tr("store.tab.developers", "Developers")),
            (IconId::Terminal, self.loc.tr("store.tab.studio", "Developer Studio")),
        ];
        let active_tab = self.active_sidebar_tab();
        for (i, (ic, lbl)) in items.iter().enumerate() {
            draw_sidebar_item_styled(
                canvas,
                theme,
                &self.ui,
                id::side_tab(i),
                self.tree.rectOf(id::side_tab(i)),
                lbl,
                *ic,
                active_tab == i,
                false,
                SidebarStyle::Docked,
            );
        }

        let set_r = self.tree.rectOf(id::SIDE_SETTINGS);
        draw_sidebar_footer_divider(canvas, theme, side, set_r.y - 8);
        let set_lbl = self.loc.tr("store.tab.settings", "Store Settings");
        draw_sidebar_item_styled(
            canvas,
            theme,
            &self.ui,
            id::SIDE_SETTINGS,
            set_r,
            &set_lbl,
            IconId::Settings,
            active_tab == TAB_SETTINGS,
            false,
            SidebarStyle::Docked,
        );
    }

    pub(crate) fn draw_footer(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let h = canvas.height();
        let r = Rect::new(0, h - FOOTER_H, w, FOOTER_H);
        let bg = if theme.is_light {
            Color::rgb(245, 248, 252).with_alpha(180)
        } else {
            theme.bg.mix(theme.surface, 36).with_alpha(150)
        };
        canvas.fill_rect(r, bg);
        canvas.fill_rect(
            Rect::new(0, r.y, w, 1),
            if theme.is_light {
                theme.border.with_alpha(64)
            } else {
                Color::rgba(255, 255, 255, 18)
            },
        );
        let dot_col = if self.pending_job.is_some() {
            theme.accent
        } else if !self.server_offline && self.last_error.is_empty() {
            theme.ok_green
        } else {
            theme.danger_red
        };
        canvas.fill_circle(16, r.y + FOOTER_H / 2, 3, dot_col);
        canvas.draw_text_px(
            26,
            r.y + 6,
            &self.status,
            theme.text_muted,
            13,
            (w - 40).max(100),
        );
    }
}
