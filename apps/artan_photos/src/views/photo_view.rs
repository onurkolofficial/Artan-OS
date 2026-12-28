use alloc::format;
use alloc::string::String;

use libartan_ui::{
    draw_button, draw_divider, draw_image_view, ButtonVariant, Canvas, Color, CsdState, Rect,
    Theme,
};

use crate::app::PhotosApp;
use crate::id;

impl PhotosApp {
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let active_px: &[u32] = if self.rot_steps == 0 && !self.flip_h {
            &self.pixels
        } else {
            &self.xform_pixels
        };
        let (disp_w, disp_h) = if self.rot_steps == 0 && !self.flip_h {
            self.meta.as_ref().map(|m| (m.width, m.height)).unwrap_or((0, 0))
        } else {
            (self.xform_w, self.xform_h)
        };

        if self.fullscreen {
            canvas.clear(Color::rgb(0, 0, 0));
            let vp = self.viewport_rect();
            if let Some(m) = &self.meta {
                draw_image_view(
                    canvas,
                    theme,
                    vp,
                    disp_w,
                    disp_h,
                    active_px,
                    m.has_alpha,
                    self.zoom_pct,
                    self.pan_x,
                    self.pan_y,
                );
            }
            self.ctx_menu.draw(canvas, theme);
            return;
        }
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("photos.title", "Photos");
        let badge = self
            .meta
            .as_ref()
            .map(|m| {
                let rot_tag = if self.rot_steps > 0 {
                    format!(" · {}°", (self.rot_steps as u32) * 90)
                } else {
                    String::new()
                };
                if m.frame_count > 1 {
                    format!("{} ({}f){}", m.format, m.frame_count, rot_tag)
                } else {
                    format!("{}{}", m.format, rot_tag)
                }
            })
            .unwrap_or_default();
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        let (tbar, btns) = self.toolbar_rects();
        let l_prev = self.loc.tr("photos.prev", "Prev");
        let l_next = self.loc.tr("photos.next", "Next");
        let l_fit = self.loc.tr("photos.fit", "Fit");
        let l_slide = if self.slideshow {
            self.loc.tr("photos.stop", "Stop")
        } else {
            self.loc.tr("photos.slideshow", "Slideshow")
        };
        let l_wp = self.loc.tr("photos.set_wallpaper", "Set Wallpaper");
        let l_open = self.loc.tr("photos.open", "Open");

        draw_button(canvas, theme, &self.ui, id::BTN_PREV, btns[0], &l_prev, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_NEXT, btns[1], &l_next, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_ZOUT, btns[2], "-", ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_ZFIT, btns[3], &l_fit, ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_ZIN, btns[4], "+", ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_ROT, btns[5], "Rot 90", ButtonVariant::Subtle, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_FLIP,
            btns[6],
            "Flip",
            if self.flip_h { ButtonVariant::Operator } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_GRID,
            btns[7],
            if self.grid_mode { "Photo" } else { "Grid" },
            if self.grid_mode { ButtonVariant::Operator } else { ButtonVariant::Standard },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_SLIDE,
            btns[8],
            &l_slide,
            if self.slideshow { ButtonVariant::Operator } else { ButtonVariant::Standard },
            1,
        );
        draw_button(canvas, theme, &self.ui, id::BTN_WP, btns[9], &l_wp, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_OPEN, btns[10], &l_open, ButtonVariant::Standard, 1);
        draw_divider(canvas, theme, 8, tbar.bottom() - 1, self.win_w - 16);

        let vp = self.viewport_rect();
        if self.grid_mode {
            self.ensure_grid_thumbs();
            self.grid.draw(canvas, theme, vp);
        } else if let Some(m) = &self.meta {
            draw_image_view(
                canvas,
                theme,
                vp,
                disp_w,
                disp_h,
                active_px,
                m.has_alpha,
                self.zoom_pct,
                self.pan_x,
                self.pan_y,
            );
        } else {
            canvas.fill_rounded_rect(vp, 10, theme.bg.with_alpha(190));
            let empty = self.loc.tr("photos.empty", "No images found — click Open or drop an image file here.");
            canvas.draw_text_centered(vp, &empty, theme.text_muted, 1);
        }

        // Info Footer
        let fy = self.win_h - 24;
        let fname = self
            .gallery
            .get(self.cur_idx)
            .map(|p| p.as_str())
            .unwrap_or(&self.status);
        canvas.draw_text(14, fy, fname, theme.text_muted, (self.win_w - 280).max(80));
        let info = if let Some(m) = &self.meta {
            format!(
                "{}/{}  |  {}x{}  |  {}%",
                self.cur_idx + 1,
                self.gallery.len().max(1),
                m.orig_width,
                m.orig_height,
                self.zoom_pct
            )
        } else {
            String::from("0/0")
        };
        canvas.draw_text_right(Rect::new(0, fy - 2, self.win_w, 20), &info, theme.text_muted, 1, 14);

        self.modal.draw(canvas, theme, &self.ui);
        self.ctx_menu.draw(canvas, theme);
    }
}
