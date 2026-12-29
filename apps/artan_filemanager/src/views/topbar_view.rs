//! # File Manager Multi-Tab CSD Topbar View (`src/views/topbar_view.rs`)

use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{
    draw_icon, draw_outline_icon, Canvas, Color, CsdState, IconId, Rect, TabStripItem, Theme,
    CSD_HEADER_H,
};

use crate::app::FileManagerWindow;
use crate::id;
use crate::models::file_model::MAX_TABS;

impl FileManagerWindow {
    pub(crate) fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bar_bg = if theme.is_light {
            Color::rgb(255, 255, 255).mix(theme.surface, 44).with_alpha(96)
        } else {
            theme.surface.with_alpha(72)
        };
        canvas.fill_rect(Rect::new(0, 0, w, CSD_HEADER_H), bar_bg);
        draw_icon(canvas, theme, IconId::FileManager, 12, 11, 22, 255);

        if self.launched_as_admin {
            let badge_r = self.tree.rectOf(id::ADMIN_BADGE);
            if badge_r.w > 16 {
                let badge_accent = Color::rgb(245, 158, 11);
                let badge_bg = badge_accent.with_alpha(if theme.is_light { 42 } else { 46 });
                let badge_bd = badge_accent.with_alpha(180);
                let badge_fg = if theme.is_light {
                    Color::rgb(146, 64, 14)
                } else {
                    Color::rgb(253, 224, 71)
                };
                canvas.fill_rounded_rect(badge_r, 8, badge_bg);
                canvas.stroke_rounded_rect(badge_r, 8, badge_bd);
                draw_outline_icon(
                    canvas,
                    IconId::ShieldAdmin,
                    badge_r.x + 6,
                    badge_r.y + 5,
                    14,
                    badge_fg,
                    255,
                );
                let lbl = self.loc.tr("filemanager.admin_badge", "Admin");
                canvas.draw_text_px(
                    badge_r.x + 24,
                    badge_r.y + 5,
                    &lbl,
                    badge_fg,
                    13,
                    (badge_r.w - 30).max(12),
                );
            }
        }

        let labels: Vec<String> = self
            .tabs
            .iter()
            .map(|t| self.tab_display_name(&t.cwd))
            .collect();
        let mut items = Vec::with_capacity(self.tabs.len());
        for (i, t) in self.tabs.iter().enumerate() {
            let ic = if t.cwd.trim_end_matches('/') == self.home_dir {
                IconId::Home
            } else if t.cwd.trim_end_matches('/') == self.trash_dir {
                IconId::Trash
            } else {
                IconId::Folder
            };
            items.push(TabStripItem {
                label: &labels[i],
                icon: ic,
            });
        }

        let zone = self.tree.rectOf(id::TAB_STRIP);
        self.tab_strip.draw(
            canvas,
            theme,
            &self.ui,
            zone,
            &items,
            self.active_tab,
            self.tabs.len() < MAX_TABS,
            true,
        );

        let sep_col = if theme.is_light {
            theme.border.with_alpha(76)
        } else {
            Color::rgba(255, 255, 255, 26)
        };
        canvas.fill_rect(Rect::new(w - 116, 13, 1, 18), sep_col);
        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }
}
