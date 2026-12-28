//! # File Manager Navigation, Breadcrumb & Search Toolbar View (`src/views/toolbar_view.rs`)

use libartan_ui::{
    draw_button, draw_outline_icon, ButtonVariant, Canvas, Color, IconId, Rect, Theme, WidgetId,
};

use crate::app::FileManagerWindow;
use crate::id;

impl FileManagerWindow {
    pub(crate) fn draw_toolbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let (bar, nav, path_r, search_r, right_btns, empty_trash_r) = self.toolbar_rects();
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(106)
        } else {
            theme.bg.mix(theme.surface, 44).with_alpha(86)
        };
        canvas.fill_rect(bar, bg);

        let can_back = self
            .tabs
            .get(self.active_tab)
            .map(|t| !t.back_stack.is_empty())
            .unwrap_or(false);
        let can_fwd = self
            .tabs
            .get(self.active_tab)
            .map(|t| !t.fwd_stack.is_empty())
            .unwrap_or(false);
        let can_up = self.cwd() != "/";
        let nav_states = [
            (id::BTN_BACK, can_back, IconId::ChevronLeft),
            (id::BTN_FWD, can_fwd, IconId::ChevronRight),
            (id::BTN_UP, can_up, IconId::ChevronUp),
            (id::BTN_REFRESH, true, IconId::Refresh),
        ];
        for (idx, (id, en, icon)) in nav_states.iter().enumerate() {
            let r = nav[idx];
            let hov = *en && self.ui.is_hovered(*id);
            if hov {
                canvas.fill_rounded_rect(r, 8, theme.accent.with_alpha(42));
            }
            let (fg, alpha) = if !*en {
                (theme.text_muted, 96)
            } else if hov {
                (theme.accent, 255)
            } else {
                (theme.text_primary, 240)
            };
            draw_outline_icon(canvas, *icon, r.x + (r.w - 16) / 2, r.y + (r.h - 16) / 2, 16, fg, alpha);
        }

        // Unified Interactive Breadcrumb / Editable Path Bar
        self.breadcrumb
            .draw(canvas, theme, path_r, self.ui.mouse_x, self.ui.mouse_y);

        // Search input
        let s_hov = search_r.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.search
            .draw_styled(canvas, theme, search_r, self.search.focused, s_hov, true);

        if let Some(et_r) = empty_trash_r {
            let lbl = self.loc.tr("filemanager.empty_trash", "Empty Trash");
            draw_button(
                canvas,
                theme,
                &self.ui,
                id::BTN_EMPTY_TRASH,
                et_r,
                &lbl,
                ButtonVariant::Danger,
                1,
            );
        }

        // View toggles & Options Dropdown Menu button
        let draw_icon_toggle = |canvas: &mut Canvas<'_>, id: WidgetId, r: Rect, active: bool, icon: IconId| {
            let hov = self.ui.is_hovered(id);
            if active {
                canvas.fill_rounded_rect(r, 8, theme.accent.with_alpha(52));
                canvas.stroke_rounded_rect(r, 8, theme.accent.with_alpha(120));
            } else if hov {
                canvas.fill_rounded_rect(r, 8, theme.surface_alt.with_alpha(140));
            }
            let fg = if active || hov { theme.accent } else { theme.text_primary };
            draw_outline_icon(canvas, icon, r.x + (r.w - 16) / 2, r.y + (r.h - 16) / 2, 16, fg, 245);
        };
        draw_icon_toggle(canvas, id::BTN_TABLE_VIEW, right_btns[0], !self.view_grid, IconId::ListView);
        draw_icon_toggle(canvas, id::BTN_GRID_VIEW, right_btns[1], self.view_grid, IconId::GridView);
        draw_icon_toggle(canvas, id::BTN_MORE_MENU, right_btns[2], self.ctx_menu.open, IconId::Sliders);

        // Bottom hairline divider
        canvas.fill_rect(
            Rect::new(0, bar.bottom() - 1, bar.w, 1),
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );
    }

}
