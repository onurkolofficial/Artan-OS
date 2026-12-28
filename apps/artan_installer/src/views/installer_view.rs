use alloc::format;

use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_progress_bar, draw_toggle, ButtonVariant, Canvas,
    Color, Rect, Theme, BUTTON_HEIGHT, TOGGLE_HEIGHT,
};

use crate::app::InstallerWindow;
use crate::id;
use crate::models::installer_model::WizardStage;

impl InstallerWindow {
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();

        let card = Rect::new(12, 10, (w - 24).max(200), (h - 68).max(160));
        draw_card(canvas, theme, card, 12);

        // Header banner
        let disp_name = self.display_app_name();
        let disp_desc = self.display_app_desc();
        let hdr = self.loc.tr_fmt(
            "installer.header",
            "Install {name} (v{version})",
            &[("name", &disp_name), ("version", &self.app_version)],
        );
        canvas.draw_text(22, 22, &hdr, theme.accent, w - 44);
        canvas.draw_text(22, 44, &disp_desc, theme.text_muted, w - 44);
        draw_divider(canvas, theme, 22, 68, w - 44);

        // Package metadata rows
        let dest = self.dest_path();
        let kib = format!("{}", (self.pkg_size + 512) / 1024);
        let l1 = self.loc.tr_fmt(
            "installer.publisher",
            "Publisher   : {author}   |   Category: {category}",
            &[("author", &self.app_author), ("category", &self.app_category)],
        );
        let l2 = self.loc.tr_fmt(
            "installer.destination",
            "Destination : {path}",
            &[("path", &dest)],
        );
        let l3 = self.loc.tr_fmt(
            "installer.permissions",
            "Permissions : {perms}",
            &[("perms", &self.app_perms)],
        );
        let l4 = self.loc.tr_fmt(
            "installer.package",
            "Package     : {path} ({kib} KiB, CRC32 Verified)",
            &[("path", &self.pkg_path), ("kib", &kib)],
        );

        canvas.draw_text(22, 80, &l1, theme.text_primary, w - 44);
        canvas.draw_text(22, 104, &l2, theme.text_primary, w - 44);
        canvas.draw_text(22, 128, &l3, theme.text_muted, w - 44);
        canvas.draw_text(22, 152, &l4, theme.text_muted, w - 44);

        draw_divider(canvas, theme, 22, 180, w - 44);

        if self.stage == WizardStage::Ready {
            let tog_lbl = self.loc.tr(
                "installer.shortcut_toggle",
                "Create Desktop Shortcut & Add to Start Menu",
            );
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                id::TOG_SHORTCUT,
                Rect::new(20, 198, w - 40, TOGGLE_HEIGHT),
                &tog_lbl,
                self.create_shortcut,
            );
        } else if self.stage == WizardStage::PickFile {
            canvas.draw_text(22, 198, &self.status_msg, theme.text_muted, w - 44);
        } else {
            let pct = if self.stage == WizardStage::Installed { 100 } else { 0 };
            let col = if self.stage == WizardStage::Installed {
                theme.ok_green
            } else {
                theme.danger_red
            };
            canvas.draw_text(22, 194, &self.status_msg, col, w - 44);
            draw_progress_bar(canvas, theme, Rect::new(22, 220, w - 44, 14), pct, col);
        }

        let sec_r = Rect::new(w - 224, h - 46, 98, BUTTON_HEIGHT);
        let pri_r = Rect::new(w - 118, h - 46, 102, BUTTON_HEIGHT);
        let (sec_lbl, pri_lbl, pri_var) = match self.stage {
            WizardStage::PickFile => (
                self.loc.tr("common.close", "Close"),
                self.loc.tr("common.browse", "Browse..."),
                ButtonVariant::Primary,
            ),
            WizardStage::Ready => (
                self.loc.tr("common.cancel", "Cancel"),
                self.loc.tr("common.install", "Install"),
                ButtonVariant::Primary,
            ),
            WizardStage::Installed => (
                self.loc.tr("common.finish", "Finish"),
                self.loc.tr("common.launch_now", "Launch Now"),
                ButtonVariant::Primary,
            ),
            WizardStage::Error => (
                self.loc.tr("common.close", "Close"),
                self.loc.tr("common.browse", "Browse..."),
                ButtonVariant::Standard,
            ),
        };
        draw_button(canvas, theme, &self.ui, id::BTN_SECONDARY, sec_r, &sec_lbl, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_PRIMARY, pri_r, &pri_lbl, pri_var, 1);
    }
}
