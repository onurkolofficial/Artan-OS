//! # System Settings Topbar & Status Footer View (`src/views/chrome_view.rs`)

use libartan_ui::{draw_outline_icon, Canvas, Color, CsdState, IconId, Rect, Theme, CSD_HEADER_H};

use crate::app::SettingsWindow;
use crate::id;
use crate::models::settings_model::PAGE_HOME;

impl SettingsWindow {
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

        let (rb, rf, rh) = self.top_button_rects();
        let can_back = self.router.can_back();
        let can_fwd = self.router.can_forward();
        self.draw_nav_button(canvas, theme, rb, true, can_back, self.ui.is_hovered(id::BTN_BACK));
        self.draw_nav_button(canvas, theme, rf, false, can_fwd, self.ui.is_hovered(id::BTN_FWD));
        self.draw_home_button(canvas, theme, rh, self.page == PAGE_HOME, self.ui.is_hovered(id::BTN_HOME));

        let title = self.page_title();
        let search = self.top_search_rect();
        let title_max = (search.x - 12 - 128).max(48);
        canvas.draw_text(128, 14, &title, theme.text_primary, title_max);

        let top_focus = self.search.focused;
        let top_hover = search.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.search
            .draw_styled(canvas, theme, search, top_focus, top_hover, true);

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
            canvas.fill_rounded_rect(rect, 9, theme.accent.with_alpha(if theme.is_light { 42 } else { 44 }));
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
            canvas.fill_rounded_rect(rect, 9, theme.accent.with_alpha(if theme.is_light { 44 } else { 48 }));
            canvas.stroke_rounded_rect(rect, 9, theme.accent.with_alpha(86));
        } else if hovered {
            canvas.fill_rounded_rect(rect, 9, theme.accent.with_alpha(if theme.is_light { 34 } else { 38 }));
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

    pub(crate) fn draw_status_footer(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let h = canvas.height();
        let footer_y = h - 26;
        canvas.fill_rect(
            Rect::new(0, footer_y, w, 26),
            if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(86)
            } else {
                theme.bg.with_alpha(68)
            },
        );
        canvas.fill_rect(
            Rect::new(0, footer_y, w, 1),
            if theme.is_light {
                theme.border.with_alpha(64)
            } else {
                Color::rgba(255, 255, 255, 22)
            },
        );
        canvas.fill_circle(16, footer_y + 13, 3, theme.ok_green);
        canvas.draw_text(26, footer_y + 5, &self.status, theme.text_muted, (w - 42).max(40));
    }

}
