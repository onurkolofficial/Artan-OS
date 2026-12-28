//! # File Manager Status Footer View (`src/views/footer_view.rs`)

use alloc::format;

use libartan_ui::{draw_label, Canvas, Color, Rect, TextAlign, TextTone, Theme};

use crate::app::FileManagerWindow;
use crate::models::file_model::FOOTER_H;

impl FileManagerWindow {
    pub(crate) fn draw_footer(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let foot = Rect::new(0, self.height - FOOTER_H, self.width, FOOTER_H);
        let fbg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(96)
        } else {
            theme.bg.with_alpha(86)
        };
        canvas.fill_rect(foot, fbg);
        canvas.fill_rect(
            Rect::new(0, foot.y, foot.w, 1),
            if theme.is_light {
                theme.border.with_alpha(68)
            } else {
                Color::rgba(255, 255, 255, 22)
            },
        );
        let cnt = self.visible_indices.len();
        let sel_cnt = self.selected_vis_indices().len();
        let items_lbl = if sel_cnt > 1 {
            self.loc.tr_fmt(
                "filemanager.items_selected",
                "{count} items ({sel} selected)",
                &[
                    ("count", &format!("{}", cnt)),
                    ("sel", &format!("{}", sel_cnt)),
                ],
            )
        } else {
            self.loc.tr_fmt(
                "filemanager.items_count",
                "{count} items",
                &[("count", &format!("{}", cnt))],
            )
        };
        draw_label(
            canvas,
            theme,
            Rect::new(14, foot.y + 5, 260, 18),
            &items_lbl,
            TextTone::Muted,
            TextAlign::Left,
        );
        if !self.status_note.is_empty() {
            draw_label(
                canvas,
                theme,
                Rect::new(280, foot.y + 5, (self.width - 294).max(40), 18),
                &self.status_note,
                TextTone::Muted,
                TextAlign::Right,
            );
        }
    }
}
