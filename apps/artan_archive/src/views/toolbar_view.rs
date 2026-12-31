//! # Archive Manager Action Toolbar & Virtual-Folder Breadcrumb (`src/views/toolbar_view.rs`)

use libartan_ui::{
    draw_button, draw_outline_icon, ButtonVariant, Canvas, Color, IconId, Rect, Theme,
};

use crate::app::ArchiveApp;
use crate::id;

impl ArchiveApp {
    pub(crate) fn draw_toolbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let bar = self.tree.rectOf(id::TOOLBAR);
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(104)
        } else {
            theme.bg.mix(theme.surface, 44).with_alpha(86)
        };
        canvas.fill_rect(bar, bg);

        let has_arc = self.parsed.is_some();
        let has_sel_extract = self.selected_entry_index().is_some();

        let l_open = self.loc.tr("archive.open", "Open");
        let l_new = self.loc.tr("archive.new", "New v");
        let l_exall = self.loc.tr("archive.extract_all", "Extract All");
        let l_exone = self.loc.tr("archive.extract_one", "Extract");
        let l_test = self.loc.tr("archive.test", "Test");

        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_OPEN,
            self.tree.rectOf(id::BTN_OPEN),
            &l_open,
            ButtonVariant::Standard,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_NEW_ARCHIVE,
            self.tree.rectOf(id::BTN_NEW_ARCHIVE),
            &l_new,
            ButtonVariant::Standard,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_EXTRACT_ALL,
            self.tree.rectOf(id::BTN_EXTRACT_ALL),
            &l_exall,
            if has_arc {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Subtle
            },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_EXTRACT_ONE,
            self.tree.rectOf(id::BTN_EXTRACT_ONE),
            &l_exone,
            if has_sel_extract {
                ButtonVariant::Standard
            } else {
                ButtonVariant::Subtle
            },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_TEST,
            self.tree.rectOf(id::BTN_TEST),
            &l_test,
            if has_arc {
                ButtonVariant::Standard
            } else {
                ButtonVariant::Subtle
            },
            1,
        );

        // Non-overlapping right-aligned search filter
        let filter_r = self.tree.rectOf(id::FILTER_INPUT);
        if filter_r.w > 0 {
            let f_hov = filter_r.contains(self.ui.mouse_x, self.ui.mouse_y);
            self.filter
                .draw_styled(canvas, theme, filter_r, self.filter.focused, f_hov, true);
        }

        // Folder-Tree vs Flat-List view mode toggle button
        let vm_r = self.tree.rectOf(id::BTN_VIEW_MODE);
        if vm_r.w > 0 {
            let active = self.prefs.folder_browse;
            let hov = self.ui.is_hovered(id::BTN_VIEW_MODE);
            if active {
                canvas.fill_rounded_rect(vm_r, 8, theme.accent.with_alpha(46));
                canvas.stroke_rounded_rect(vm_r, 8, theme.accent.with_alpha(120));
            } else if hov {
                canvas.fill_rounded_rect(vm_r, 8, theme.surface_alt.with_alpha(145));
            }
            let fg = if active || hov {
                theme.accent
            } else {
                theme.text_primary
            };
            let ic = if self.prefs.folder_browse {
                IconId::Folder
            } else {
                IconId::ListView
            };
            draw_outline_icon(
                canvas,
                ic,
                vm_r.x + (vm_r.w - 16) / 2,
                vm_r.y + (vm_r.h - 16) / 2,
                16,
                fg,
                245,
            );
        }

        let sep = if theme.is_light {
            theme.border.with_alpha(72)
        } else {
            Color::rgba(255, 255, 255, 22)
        };
        canvas.fill_rect(Rect::new(0, bar.bottom() - 1, bar.w, 1), sep);

        // Virtual-Folder Breadcrumb Sub-bar
        let sub = self.tree.rectOf(id::SUB_BAR);
        if sub.w > 0 && sub.h > 0 {
            let sub_bg = if theme.is_light {
                Color::rgb(245, 248, 253).with_alpha(116)
            } else {
                theme.surface.with_alpha(52)
            };
            canvas.fill_rect(sub, sub_bg);

            let up_r = self.tree.rectOf(id::BTN_UP_DIR);
            let can_up = !self.cur_dir.is_empty();
            let hov = can_up && self.ui.is_hovered(id::BTN_UP_DIR);
            if hov {
                canvas.fill_rounded_rect(up_r, 7, theme.accent.with_alpha(40));
            }
            let (fg, alpha) = if !can_up {
                (theme.text_muted, 96)
            } else if hov {
                (theme.accent, 255)
            } else {
                (theme.text_primary, 240)
            };
            draw_outline_icon(
                canvas,
                IconId::ChevronUp,
                up_r.x + (up_r.w - 15) / 2,
                up_r.y + (up_r.h - 15) / 2,
                15,
                fg,
                alpha,
            );

            let bc_r = self.tree.rectOf(id::ARCHIVE_BREADCRUMB);
            self.breadcrumb
                .draw(canvas, theme, bc_r, self.ui.mouse_x, self.ui.mouse_y);

            canvas.fill_rect(Rect::new(0, sub.bottom() - 1, sub.w, 1), sep);
        }
    }
}
