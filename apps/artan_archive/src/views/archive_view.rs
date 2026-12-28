use alloc::format;
use alloc::string::String;

use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_label, ButtonVariant, Canvas, Color,
    CsdState, IconId, Rect, TextAlign, TextTone, Theme,
};

use crate::app::ArchiveApp;
use crate::id;

impl ArchiveApp {
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("archive.title", "Archive Manager");
        let badge = if let Some(arc) = &self.parsed {
            let tot_sz: u64 = arc.entries.iter().map(|e| e.size as u64).sum();
            format!("{} · {} items · {}", arc.kind, arc.entries.len(), Self::fmt_size(tot_sz))
        } else {
            String::from("ZIP / TAR")
        };
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        let (tbar, btns, filter_r) = self.toolbar_rects();
        let l_open = self.loc.tr("archive.open", "Open");
        let l_exall = self.loc.tr("archive.extract_all", "Extract All");
        let l_exone = self.loc.tr("archive.extract_one", "Extract File");
        let l_zip = self.loc.tr("archive.create_zip", "Create ZIP");
        let l_tar = self.loc.tr("archive.create_tar", "Create TAR");
        draw_button(canvas, theme, &self.ui, id::BTN_OPEN, btns[0], &l_open, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_EXTRACT_ALL, btns[1], &l_exall, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_EXTRACT_ONE, btns[2], &l_exone, ButtonVariant::Operator, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_NEW_ZIP, btns[3], &l_zip, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_NEW_TAR, btns[4], &l_tar, ButtonVariant::Standard, 1);
        let f_hov = filter_r.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.filter
            .draw_styled(canvas, theme, filter_r, self.filter.focused, f_hov, true);
        draw_divider(canvas, theme, 8, tbar.bottom() - 1, self.win_w - 16);

        let lr = self.tree.rectOf(id::ARCHIVE_LIST);
        self.list.draw(canvas, theme, lr, true);

        // Quick Entry Preview Card
        let pr = self.tree.rectOf(id::PREVIEW_PANE);
        draw_card(canvas, theme, pr, 12);
        if let Some(ent) = self.parsed.as_ref().and_then(|a| a.entries.get(self.selected)) {
            draw_icon(
                canvas,
                theme,
                if ent.is_dir { IconId::Folder } else { IconId::FileText },
                pr.x + 12,
                pr.y + 10,
                18,
                255,
            );
            let hdr = format!(
                "{}  ({} / {} packed · CRC {:08X})",
                ent.name,
                Self::fmt_size(ent.size as u64),
                Self::fmt_size(ent.packed_size as u64),
                ent.crc32
            );
            canvas.draw_text(pr.x + 36, pr.y + 11, &hdr, theme.accent, pr.w - 48);

            if ent.is_dir {
                canvas.draw_text_px(pr.x + 14, pr.y + 38, "Directory entry inside archive.", theme.text_muted, 13, pr.w - 28);
            } else if let Ok(txt) = core::str::from_utf8(&ent.data) {
                let mut ly = pr.y + 34;
                for line in txt.lines().take(3) {
                    canvas.draw_text_px(pr.x + 14, ly, line, theme.text_primary, 13, pr.w - 28);
                    ly += 18;
                }
            } else {
                let mut hex = String::from("Binary preview: ");
                for b in ent.data.iter().take(20) {
                    hex.push_str(&format!("{:02X} ", b));
                }
                canvas.draw_text_px(pr.x + 14, pr.y + 38, &hex, theme.text_muted, 13, pr.w - 28);
            }
        } else {
            draw_label(
                canvas,
                theme,
                Rect::new(pr.x + 14, pr.y + 36, pr.w - 28, 20),
                "Select an archive entry above for instant text or binary inspection",
                TextTone::Muted,
                TextAlign::Left,
            );
        }

        // Status footer
        let fy = self.win_h - 22;
        let msg = if self.status.is_empty() {
            &self.archive_path
        } else {
            &self.status
        };
        canvas.draw_text_px(14, fy, msg, theme.text_muted, 13, self.win_w - 28);

        self.modal.draw(canvas, theme, &self.ui);
        self.ctx_menu.draw(canvas, theme);
    }
}
