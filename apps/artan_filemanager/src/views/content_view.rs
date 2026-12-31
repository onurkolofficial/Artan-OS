//! # File Manager Main Content, TableView, GridView & Overlays View (`src/views/content_view.rs`)

use alloc::format;

use libartan_ui::{draw_icon, Canvas, Color, IconId, Rect, Theme};

use crate::app::FileManagerWindow;
use crate::data::fs_service::normalized_rect;
use crate::id;
use crate::views::settings_view;

impl FileManagerWindow {
    pub(crate) fn draw_details_table(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let main_r = self.tree.rectOf(id::MAIN_PANE);
        let labels = self.table_col_labels();
        let cols = self.table_col_specs(main_r.w, &labels);
        self.table.draw(canvas, theme, main_r, &cols);
    }


    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        self.draw_topbar(canvas, theme);

        if self.settings_open {
            let area = self.settings_area();
            settings_view::render_settings(
                canvas,
                theme,
                &self.ui,
                area,
                &self.prefs,
                self.settings_cat,
                &self.num_grid_tile,
                &self.num_row_height,
                &self.num_cache_limit,
                &mut self.settings_scroll,
                &self.loc,
                self.thumb_cache.len(),
                self.cache_cleared_note,
            );
            self.ctx_menu.draw(canvas, theme);
            self.modal.draw(canvas, theme, &self.ui);
            if !self.ctx_menu.open && !self.modal.open {
                self.tooltip
                    .draw(canvas, theme, Rect::new(0, 0, self.width, self.height));
            }
            return;
        }

        self.draw_toolbar(canvas, theme);
        self.draw_sidebar(canvas, theme);

        let main_r = self.tree.rectOf(id::MAIN_PANE);
        if self.view_grid {
            let grid_vp = self.tree.rectOf(id::GRID_VIEWPORT);
            self.grid.draw(canvas, theme, grid_vp);
            if let Some((x0, y0, x1, y1)) = self.grid_marquee {
                let mbox = normalized_rect(x0, y0, x1, y1);
                if mbox.w > 3 || mbox.h > 3 {
                    canvas.set_clip(Some(grid_vp));
                    canvas.fill_rounded_rect(mbox, 6, theme.accent.with_alpha(52));
                    canvas.stroke_rounded_rect(mbox, 6, theme.accent.with_alpha(215));
                    canvas.set_clip(None);
                }
            }
        } else {
            self.draw_details_table(canvas, theme);
        }

        // Windows-style inline rename editor directly over the active item
        if let Some(ref st) = self.inline_rename {
            if let Some(edit_r) = self.inline_rename_rect(st.vis_idx) {
                let clip_bounds = if self.view_grid {
                    self.tree.rectOf(id::GRID_VIEWPORT)
                } else {
                    self.table.rows_rect(main_r)
                };
                let clipped = edit_r.intersect(clip_bounds);
                if clipped.w > 24 && clipped.h > 16 {
                    let solid_bg = if theme.is_light {
                        Color::rgb(255, 255, 255)
                    } else {
                        theme.surface.with_alpha(248)
                    };
                    canvas.fill_rounded_rect(clipped, 7, solid_bg);
                    st.input.draw(canvas, theme, clipped);
                }
            }
        }

        // Translucent floating drag badge when dragging files internally into a folder/sidebar
        if let Some(ref drag) = self.internal_drag {
            if drag.active {
                let target_hint = self
                    .sidebar_drop_path
                    .as_ref()
                    .map(|(_, l)| l.clone())
                    .or_else(|| {
                        self.table
                            .drop_target_row
                            .or(self.grid.drop_target)
                            .and_then(|vis| self.folder_target_for_vis(vis).map(|(_, l)| l))
                    });
                let text = match target_hint {
                    Some(ref dst) => format!("{} -> {}", drag.label, dst),
                    None => drag.label.clone(),
                };
                let tw = Canvas::measure_text(&text, 1).clamp(64, 280);
                let pw = tw + 36;
                let ph = 30;
                let px = (drag.cur_x + 14).clamp(6, (self.width - pw - 6).max(6));
                let py = (drag.cur_y + 12).clamp(6, (self.height - ph - 6).max(6));
                let pr = Rect::new(px, py, pw, ph);
                let pbg = if theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(232)
                } else {
                    theme.surface_alt.with_alpha(228)
                };
                canvas.fill_rounded_rect(pr, 9, pbg);
                canvas.stroke_rounded_rect(pr, 9, theme.accent.with_alpha(220));
                draw_icon(canvas, theme, IconId::Folder, pr.x + 8, pr.y + 7, 16, 255);
                canvas.draw_text_px(
                    pr.x + 28,
                    pr.y + 7,
                    &text,
                    theme.text_primary,
                    13,
                    (pr.w - 34).max(24),
                );
            }
        }

        self.draw_footer(canvas, theme);
        self.ctx_menu.draw(canvas, theme);
        self.modal.draw(canvas, theme, &self.ui);
        if !self.ctx_menu.open && !self.modal.open {
            self.tooltip
                .draw(canvas, theme, Rect::new(0, 0, self.width, self.height));
        }
    }
}
