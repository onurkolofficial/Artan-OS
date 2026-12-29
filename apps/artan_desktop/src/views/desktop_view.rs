use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{clipboard_get_files, translate_system};
use libartan_ui::{draw_icon, Canvas, Color, Rect, Theme};

use crate::app::DesktopShell;
use crate::models::desktop_model::DragState;

impl DesktopShell {
    pub(crate) fn render_desktop(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let cut_paths: Vec<String> = match clipboard_get_files() {
            Some((paths, true)) => paths,
            _ => Vec::new(),
        };
        let renaming_idx = self.inline_rename.as_ref().map(|r| r.idx);

        let drop_target_idx = match &self.drag {
            Some(DragState::MoveIcons {
                moved: true,
                drop_folder_idx,
                ..
            }) => *drop_folder_idx,
            _ => None,
        };

        for (i, sc) in self.shortcuts.iter().enumerate() {
            let cell = self.cell_rect(sc.col, sc.row).inset(4, 4);
            let being_dragged = matches!(
                &self.drag,
                Some(DragState::MoveIcons { indices, moved: true, .. }) if indices.contains(&i)
            );
            let is_cut = cut_paths
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&sc.source_file));
            let alpha: u8 = if being_dragged {
                110
            } else if is_cut {
                122
            } else {
                255
            };
            let is_drop = drop_target_idx == Some(i);
            let is_hov = !being_dragged && self.hovered == Some(i);

            if is_drop {
                canvas.fill_rounded_rect(cell, 12, theme.accent.with_alpha(96));
                canvas.stroke_rounded_rect(cell, 12, theme.border_focus.with_alpha(245));
                canvas.stroke_rounded_rect(cell.inset(1, 1), 11, theme.accent.with_alpha(220));
            } else if sc.selected {
                canvas.fill_rounded_rect(cell, 12, theme.accent.with_alpha(68));
            } else if is_hov {
                let bg = if theme.is_light {
                    Color::rgba(255, 255, 255, 112)
                } else {
                    theme.surface_alt.with_alpha(118)
                };
                canvas.fill_rounded_rect(cell, 12, bg);
            }

            let icon_sz = self.icon_px();
            let lift = if is_hov { 2 } else { 0 };
            let ix = cell.x + (cell.w - icon_sz) / 2;
            let iy = cell.y + 8 - lift;
            draw_icon(canvas, theme, sc.icon, ix, iy, icon_sz, alpha);

            if renaming_idx != Some(i) {
                let label = self.display_label(sc);
                let tw = Canvas::measure_text(&label, 1);
                let tx = cell.x + ((cell.w - tw) / 2).max(4);
                let ty = cell.y + icon_sz + 16;
                let shadow = Color::rgb(4, 6, 12);
                let fg = if is_cut {
                    Color::rgba(235, 240, 248, 168)
                } else {
                    Color::rgb(250, 252, 255)
                };
                canvas.draw_text(tx, ty + 1, &label, shadow, cell.w - 8);
                canvas.draw_text(tx + 1, ty + 1, &label, shadow, cell.w - 8);
                canvas.draw_text(tx, ty, &label, fg, cell.w - 8);
            }
        }

        // Windows-style inline rename box rendered directly on top of the icon's label pill
        if let Some(ref st) = self.inline_rename {
            if let Some(edit_r) = self.inline_rename_rect(st.idx) {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255)
                } else {
                    theme.surface.with_alpha(250)
                };
                canvas.fill_rounded_rect(edit_r, 7, bg);
                st.input.draw(canvas, theme, edit_r);
            }
        }

        match &self.drag {
            Some(DragState::MoveIcons {
                indices,
                start_mx,
                start_my,
                mx,
                my,
                moved: true,
                drop_folder_idx,
                ..
            }) => {
                let dx = *mx - *start_mx;
                let dy = *my - *start_my;
                for &idx in indices {
                    if let Some(sc) = self.shortcuts.get(idx) {
                        let base = self.cell_rect(sc.col, sc.row).inset(4, 4);
                        let gr = Rect::new(base.x + dx, base.y + dy, base.w, base.h);
                        canvas.fill_rounded_rect(gr, 10, theme.accent.with_alpha(118));
                        canvas.stroke_rounded_rect(gr, 10, theme.border_focus.with_alpha(230));
                        let icon_sz = 32;
                        draw_icon(
                            canvas,
                            theme,
                            sc.icon,
                            gr.x + (gr.w - icon_sz) / 2,
                            gr.y + 10,
                            icon_sz,
                            236,
                        );
                        let label = self.display_label(sc);
                        let tw = Canvas::measure_text(&label, 1);
                        let tx = gr.x + ((gr.w - tw) / 2).max(4);
                        canvas.draw_text(tx, gr.y + 52, &label, Color::rgb(255, 255, 255), gr.w - 8);
                    }
                }
                if let Some(ti) = *drop_folder_idx {
                    if let Some(target_sc) = self.shortcuts.get(ti) {
                        let badge = format!("-> {}", self.display_label(target_sc));
                        let bw = (Canvas::measure_text(&badge, 1) + 22).clamp(72, 220);
                        let bx = (*mx + 14).clamp(6, (self.width - bw - 6).max(6));
                        let by = (*my + 14).clamp(6, (self.height - 32).max(6));
                        let br = Rect::new(bx, by, bw, 26);
                        canvas.fill_rounded_rect(br, 8, theme.surface.with_alpha(236));
                        canvas.stroke_rounded_rect(br, 8, theme.accent.with_alpha(235));
                        canvas.draw_text_centered(br, &badge, theme.text_primary, 1);
                    }
                }
            }
            Some(DragState::Marquee { x0, y0, x1, y1, .. }) => {
                let m = Self::marquee_rect(*x0, *y0, *x1, *y1);
                if m.w > 3 || m.h > 3 {
                    canvas.fill_rounded_rect(m, 6, theme.accent.with_alpha(64));
                    canvas.stroke_rounded_rect(m, 6, theme.border_focus.with_alpha(230));
                }
            }
            _ => {}
        }

        if self.safe_mode {
            let badge = translate_system("recovery.safe_badge")
                .unwrap_or_else(|| String::from("SAFE MODE"));
            let watermark = format!("Artan OS  -  {}", badge);
            let tw = Canvas::measure_text(&watermark, 1);
            let wx = (self.width - tw - 18).max(12);
            let wy = (self.height - 28).max(12);
            let shadow = Color::rgba(4, 8, 16, 180);
            let fg = Color::rgba(253, 224, 71, 210);
            canvas.draw_text(wx + 1, wy + 1, &watermark, shadow, tw + 8);
            canvas.draw_text(wx, wy, &watermark, fg, tw + 8);
        }
    }
}
