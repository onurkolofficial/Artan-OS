//! # File Manager Multi-Tab CSD Topbar View (`src/views/topbar_view.rs`)

use libartan_ui::{draw_icon, Canvas, Color, CsdState, IconId, Rect, Theme, CSD_HEADER_H};

use crate::app::FileManagerWindow;
use crate::id;

impl FileManagerWindow {
    pub(crate) fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bar_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(126)
        } else {
            theme.bg.mix(theme.surface_alt, 38).with_alpha(96)
        };
        canvas.fill_rect(Rect::new(0, 0, w, CSD_HEADER_H), bar_bg);
        draw_icon(canvas, theme, IconId::Folder, 14, 12, 20, 255);

        let (tabs, closes, plus_r) = self.tab_strip_rects();
        for (i, t) in self.tabs.iter().enumerate() {
            let r = tabs[i];
            let active = i == self.active_tab;
            let hov = self.ui.is_hovered(id::tab_id(i));
            if active {
                let tbg = if theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(200)
                } else {
                    theme.surface_alt.with_alpha(164)
                };
                canvas.fill_rounded_rect(r, 9, tbg);
                canvas.stroke_rounded_rect(r, 9, theme.accent.with_alpha(140));
                canvas.fill_rounded_rect(
                    Rect::new(r.x + 10, r.bottom() - 2, (r.w - 20).max(12), 2),
                    1,
                    theme.accent,
                );
            } else if hov {
                canvas.fill_rounded_rect(
                    r,
                    9,
                    if theme.is_light {
                        Color::rgba(0, 0, 0, 14)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
            }
            let ic = if t.cwd.trim_end_matches('/') == self.home_dir {
                IconId::Home
            } else if t.cwd.trim_end_matches('/') == self.trash_dir {
                IconId::Trash
            } else {
                IconId::Folder
            };
            draw_icon(canvas, theme, ic, r.x + 9, r.y + (r.h - 15) / 2, 15, 245);
            let lbl = self.tab_display_name(&t.cwd);
            let max_tw = (r.w - if self.tabs.len() > 1 { 48 } else { 32 }).max(24);
            canvas.draw_text_px(
                r.x + 30,
                r.y + (r.h - 14) / 2,
                &lbl,
                if active { theme.text_primary } else { theme.text_muted },
                14,
                max_tw,
            );
            if self.tabs.len() > 1 {
                let cr = closes[i];
                let chov = self.ui.is_hovered(id::tab_close_id(i));
                if chov {
                    canvas.fill_rounded_rect(cr, 5, theme.danger_red.with_alpha(190));
                }
                canvas.draw_text_centered(
                    cr,
                    "x",
                    if chov { Color::rgb(255, 255, 255) } else { theme.text_muted },
                    1,
                );
            }
        }
        if plus_r.w > 0 {
            let phov = self.ui.is_hovered(id::BTN_TAB_NEW);
            if phov {
                canvas.fill_rounded_rect(plus_r, 8, theme.accent.with_alpha(48));
            }
            canvas.draw_text_centered(
                plus_r,
                "+",
                if phov { theme.accent } else { theme.accent.mix(theme.text_muted, 80) },
                1,
            );
        }

        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }

}
