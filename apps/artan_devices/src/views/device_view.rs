use alloc::format;

use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_label, ButtonVariant, Canvas, Color,
    CsdState, Rect, TextAlign, TextTone, Theme,
};

use crate::app::DevicesWindow;
use crate::id;

impl DevicesWindow {
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();

        let tabs = self.tab_labels();
        CsdState::draw_tabs(
            canvas,
            theme,
            &self.ui,
            &[
                tabs[0].as_str(),
                tabs[1].as_str(),
                tabs[2].as_str(),
                tabs[3].as_str(),
                tabs[4].as_str(),
            ],
            self.tab,
            false,
            false,
        );

        let (_, r_filter, r_ref, r_copy) = self.toolbar_rects();
        let f_hov = r_filter.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.filter
            .draw_styled(canvas, theme, r_filter, self.filter.focused, f_hov, true);
        let ref_lbl = self.loc.tr("settings.action.refresh", "Refresh");
        let copy_lbl = self.loc.tr("devices.copy_report", "Copy Report");
        draw_button(canvas, theme, &self.ui, id::BTN_REFRESH, r_ref, &ref_lbl, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_COPY, r_copy, &copy_lbl, ButtonVariant::Operator, 1);

        let lr = self.tree.rectOf(id::DEVICE_LIST);
        self.list.draw(canvas, theme, lr, true);

        let insp = self.tree.rectOf(id::INSPECTOR);
        draw_card(canvas, theme, insp, 12);
        if let Some(ent) = self.selected.and_then(|i| self.entries.get(i)) {
            draw_icon(canvas, theme, ent.icon, insp.x + 14, insp.y + 12, 22, 255);
            canvas.draw_text(insp.x + 44, insp.y + 10, &ent.title, theme.accent, insp.w - 140);
            canvas.draw_text_px(insp.x + 44, insp.y + 28, &ent.raw, theme.text_primary, 13, insp.w - 58);
            let badge_r = Rect::new(insp.right() - 88, insp.y + 10, 76, 20);
            canvas.fill_rounded_rect(badge_r, 8, theme.accent.with_alpha(38));
            canvas.draw_text_centered(badge_r, &ent.badge, theme.accent, 1);
        } else {
            let hint = self.loc.tr(
                "devices.select_hint",
                "Select any hardware entry above to inspect details",
            );
            draw_label(
                canvas,
                theme,
                Rect::new(insp.x + 14, insp.y + 14, insp.w - 28, 22),
                &hint,
                TextTone::Muted,
                TextAlign::Left,
            );
        }

        let rects = self.action_rects();
        let labels = self.action_labels();
        for (i, id) in [id::BTN_ACT_1, id::BTN_ACT_2, id::BTN_ACT_3].iter().enumerate() {
            let var = if self.tab == 4 && i == 1 {
                ButtonVariant::Danger
            } else if i == 0 {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Standard
            };
            draw_button(canvas, theme, &self.ui, *id, rects[i], &labels[i], var, 1);
        }

        draw_divider(canvas, theme, 14, h - 26, w - 28);
        let items_lbl = self.loc.tr("common.items", "items");
        let foot = format!(
            "{}  ({} {})",
            self.status,
            self.visible_indices.len(),
            items_lbl
        );
        draw_label(
            canvas,
            theme,
            Rect::new(16, h - 22, w - 32, 18),
            &foot,
            TextTone::Muted,
            TextAlign::Left,
        );

        self.ctx_menu.draw(canvas, theme);
    }
}
