//! # Archive Manager Main Workspace, Welcome State, Info Sidebar & Preview (`src/views/archive_view.rs`)

use alloc::format;
use alloc::string::String;

use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_outline_icon, draw_sidebar_panel_styled,
    ButtonVariant, Canvas, Color, IconId, Rect, SidebarStyle, TableColSpec, Theme,
};

use crate::app::ArchiveApp;
use crate::id;
use crate::models::archive_model::BrowserRow;
use crate::views::settings_view;

impl ArchiveApp {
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
                &self.num_row_height,
                &mut self.settings_scroll,
                &self.loc,
            );
            self.modal.draw(canvas, theme, &self.ui);
            self.ctx_menu.draw(canvas, theme);
            return;
        }

        self.draw_toolbar(canvas, theme);

        if self.parsed.is_none() {
            self.draw_welcome_state(canvas, theme);
        } else {
            self.draw_info_sidebar(canvas, theme);

            let table_r = self.tree.rectOf(id::MAIN_TABLE);
            draw_card(canvas, theme, table_r, 12);
            let inner = Rect::new(
                table_r.x + 1,
                table_r.y + 1,
                (table_r.w - 2).max(80),
                (table_r.h - 2).max(60),
            );
            let lbls = self.table_col_labels();
            let cols = [
                TableColSpec::flex(&lbls[0]),
                TableColSpec::new(&lbls[1], 76, false, true),
                TableColSpec::new(&lbls[2], 82, true, true),
                TableColSpec::new(&lbls[3], 82, true, true),
                TableColSpec::new(&lbls[4], 96, false, true),
            ];
            self.table.draw(canvas, theme, inner, &cols);

            let prev_r = self.tree.rectOf(id::PREVIEW_PANE);
            if prev_r.w > 0 && prev_r.h > 0 {
                self.draw_preview_pane(canvas, theme, prev_r);
            }
        }

        self.draw_status_footer(canvas, theme);

        self.modal.draw(canvas, theme, &self.ui);
        self.ctx_menu.draw(canvas, theme);
    }

    fn draw_welcome_state(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let card = self.tree.rectOf(id::WELCOME_CARD);
        if card.w <= 0 {
            return;
        }
        draw_card(canvas, theme, card, 16);

        // Soft icon badge at top center
        let badge_sz = 52;
        let bx = card.x + (card.w - badge_sz) / 2;
        let by = card.y + 24;
        let accent = if self.awaiting_header_unlock {
            theme.warn_amber
        } else {
            theme.accent
        };
        canvas.fill_rounded_rect(
            Rect::new(bx, by, badge_sz, badge_sz),
            14,
            accent.with_alpha(if theme.is_light { 28 } else { 36 }),
        );
        canvas.stroke_rounded_rect(
            Rect::new(bx, by, badge_sz, badge_sz),
            14,
            accent.with_alpha(110),
        );
        if self.awaiting_header_unlock {
            draw_outline_icon(canvas, IconId::Lock, bx + 14, by + 14, 24, accent, 255);
        } else {
            draw_icon(canvas, theme, IconId::ArchiveApp, bx + 11, by + 11, 30, 255);
        }

        let heading = if self.awaiting_header_unlock {
            self.loc.tr("archive.welcome.locked_title", "Encrypted Archive Locked")
        } else {
            self.loc.tr("archive.welcome.title", "Open or Drop an Archive")
        };
        let sub = if self.awaiting_header_unlock {
            self.loc.tr(
                "archive.welcome.locked_sub",
                "This archive uses encrypted headers. Enter the password to inspect and extract its contents.",
            )
        } else {
            self.loc.tr(
                "archive.welcome.subtitle",
                "Browse, verify, extract, or create compressed and encrypted archives natively.",
            )
        };

        canvas.draw_text_centered(
            Rect::new(card.x + 20, by + badge_sz + 14, card.w - 40, 22),
            &heading,
            theme.text_primary,
            1,
        );
        canvas.draw_text_px(
            card.x + 32,
            by + badge_sz + 40,
            &sub,
            theme.text_muted,
            13,
            (card.w - 64).max(120),
        );

        let open_r = self.tree.rectOf(id::WELCOME_OPEN);
        let create_r = self.tree.rectOf(id::WELCOME_CREATE);
        let open_lbl = if self.awaiting_header_unlock {
            self.loc.tr("archive.enter_password", "Enter Password")
        } else {
            self.loc.tr("archive.welcome.open_btn", "Open Archive...")
        };
        let create_lbl = self.loc.tr("archive.welcome.create_btn", "Create Archive...");
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::WELCOME_OPEN,
            open_r,
            &open_lbl,
            ButtonVariant::Primary,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::WELCOME_CREATE,
            create_r,
            &create_lbl,
            ButtonVariant::Standard,
            1,
        );

        // Supported format badges row
        draw_divider(canvas, theme, card.x + 24, open_r.bottom() + 20, card.w - 48);
        let badges = ["ZIP", "AES-256", "TAR", "TAR.GZ", "ISO 9660", "RAR4/5", "GZIP", "CPIO"];
        let py = open_r.bottom() + 34;
        let mut total_w = 0i32;
        for (i, b) in badges.iter().enumerate() {
            total_w += Canvas::measure_text(b, 1) + 14;
            if i + 1 < badges.len() {
                total_w += 6;
            }
        }
        let mut px = card.x + ((card.w - total_w) / 2).max(16);
        let pill_bg = if theme.is_light {
            Color::rgba(0, 0, 0, 10)
        } else {
            Color::rgba(255, 255, 255, 14)
        };
        let pill_bd = if theme.is_light {
            theme.border.with_alpha(64)
        } else {
            Color::rgba(255, 255, 255, 24)
        };
        for b in badges {
            let pw = Canvas::measure_text(b, 1) + 14;
            if px + pw > card.right() - 14 {
                break;
            }
            let pr = Rect::new(px, py, pw, 22);
            canvas.fill_rounded_rect(pr, 6, pill_bg);
            canvas.stroke_rounded_rect(pr, 6, pill_bd);
            canvas.draw_text_px(pr.x + 7, pr.y + 4, b, theme.text_muted, 11, pw - 10);
            px += pw + 6;
        }
    }

    fn draw_info_sidebar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let sb = self.tree.rectOf(id::INFO_SIDEBAR);
        if sb.w <= 0 {
            return;
        }
        let Some(arc) = &self.parsed else {
            return;
        };

        draw_sidebar_panel_styled(canvas, theme, sb, SidebarStyle::Card);

        // Archive filename header
        let fname = self
            .archive_path
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("archive");
        draw_icon(canvas, theme, IconId::ArchiveApp, sb.x + 12, sb.y + 14, 24, 255);
        canvas.draw_text_px(sb.x + 42, sb.y + 14, fname, theme.text_primary, 14, sb.w - 54);
        let sub_fmt = if !arc.volume_label.is_empty() {
            format!("{} · {}", arc.kind, arc.volume_label)
        } else {
            String::from(arc.kind)
        };
        canvas.draw_text_px(sb.x + 42, sb.y + 32, &sub_fmt, theme.text_muted, 12, sb.w - 54);

        // Format & Security pill card
        let pill_r = Rect::new(sb.x + 12, sb.y + 56, sb.w - 24, 48);
        let (sec_col, sec_title, sec_sub) = if arc.locked {
            (
                theme.warn_amber,
                self.loc.tr("archive.sec.locked", "Password Locked"),
                if arc.cipher_label.is_empty() {
                    String::from("Encrypted")
                } else {
                    String::from(arc.cipher_label)
                },
            )
        } else if arc.encrypted {
            (
                theme.ok_green,
                self.loc.tr("archive.sec.unlocked", "Unlocked"),
                if arc.cipher_label.is_empty() {
                    String::from("Decrypted")
                } else {
                    String::from(arc.cipher_label)
                },
            )
        } else {
            (
                theme.accent,
                self.loc.tr("archive.sec.standard", "Standard Archive"),
                String::from(arc.kind),
            )
        };
        canvas.fill_rounded_rect(
            pill_r,
            10,
            sec_col.with_alpha(if theme.is_light { 24 } else { 30 }),
        );
        canvas.stroke_rounded_rect(pill_r, 10, sec_col.with_alpha(115));
        let ic = if arc.encrypted { IconId::Lock } else { IconId::Package };
        draw_outline_icon(canvas, ic, pill_r.x + 10, pill_r.y + 15, 16, sec_col, 255);
        let title_col = if theme.is_light && sec_col == theme.warn_amber {
            Color::rgb(146, 64, 14)
        } else {
            sec_col
        };
        canvas.draw_text_px(
            pill_r.x + 32,
            pill_r.y + 8,
            &sec_title,
            title_col,
            13,
            pill_r.w - 40,
        );
        canvas.draw_text_px(
            pill_r.x + 32,
            pill_r.y + 26,
            &sec_sub,
            theme.text_muted,
            11,
            pill_r.w - 40,
        );

        let mut y = pill_r.bottom() + 10;
        let side_unlock = self.tree.rectOf(id::BTN_SIDE_UNLOCK);
        if side_unlock.w > 0 {
            let lbl = self.loc.tr("archive.enter_password", "Enter Password");
            draw_button(
                canvas,
                theme,
                &self.ui,
                id::BTN_SIDE_UNLOCK,
                side_unlock,
                &lbl,
                ButtonVariant::Primary,
                1,
            );
            y = side_unlock.bottom() + 12;
        }

        draw_divider(canvas, theme, sb.x + 12, y, sb.w - 24);
        y += 12;

        // Summary statistics
        let mut files = 0usize;
        let mut dirs = 0usize;
        let mut total_sz = 0u64;
        let mut total_pk = 0u64;
        for e in &arc.entries {
            if e.is_dir {
                dirs += 1;
            } else {
                files += 1;
                total_sz = total_sz.saturating_add(e.size);
                total_pk = total_pk.saturating_add(e.packed_size);
            }
        }
        let ratio_str = if total_sz > 0 && total_pk <= total_sz {
            let saved = ((total_sz - total_pk) * 100) / total_sz;
            format!("{}%", saved)
        } else {
            String::from("0%")
        };

        let rows_stat = [
            (
                self.loc.tr("archive.info.files", "Files"),
                format!("{}", files),
            ),
            (
                self.loc.tr("archive.info.folders", "Folders"),
                format!("{}", dirs),
            ),
            (
                self.loc.tr("archive.info.unpacked", "Unpacked"),
                Self::fmt_size(total_sz),
            ),
            (
                self.loc.tr("archive.info.packed", "Archive Size"),
                Self::fmt_size(self.raw_bytes.len() as u64),
            ),
            (
                self.loc.tr("archive.info.savings", "Saved"),
                ratio_str,
            ),
        ];

        for (k, v) in rows_stat {
            if y + 22 > sb.bottom() - 10 {
                break;
            }
            canvas.draw_text_px(sb.x + 14, y, &k, theme.text_muted, 12, 92);
            canvas.draw_text_right(
                Rect::new(sb.x + 104, y, sb.w - 118, 18),
                &v,
                theme.text_primary,
                1,
                0,
            );
            y += 24;
        }
    }

    fn draw_preview_pane(&self, canvas: &mut Canvas<'_>, theme: &Theme, pr: Rect) {
        draw_card(canvas, theme, pr, 12);

        let sel_row = self.table.selected.and_then(|i| self.rows.get(i));
        match sel_row {
            Some(BrowserRow::Folder {
                name,
                full_prefix,
                item_count,
                total_size,
            }) => {
                draw_icon(canvas, theme, IconId::Folder, pr.x + 12, pr.y + 10, 18, 255);
                let hdr = format!(
                    "{}  ·  {} items  ·  {}",
                    name,
                    item_count,
                    Self::fmt_size(*total_size)
                );
                canvas.draw_text_px(pr.x + 36, pr.y + 12, &hdr, theme.accent, 13, pr.w - 48);
                draw_divider(canvas, theme, pr.x + 12, pr.y + 34, pr.w - 24);
                let hint = self.loc.tr_fmt(
                    "archive.preview.folder_hint",
                    "Virtual folder '{path}'. Double-click to open and inspect files inside.",
                    &[("path", full_prefix)],
                );
                canvas.draw_text_px(pr.x + 14, pr.y + 46, &hint, theme.text_muted, 13, pr.w - 28);
            }
            Some(BrowserRow::Entry(idx)) => {
                if let Some(ent) = self.parsed.as_ref().and_then(|a| a.entries.get(*idx)) {
                    let ic = if ent.locked {
                        IconId::Lock
                    } else if ent.is_dir {
                        IconId::Folder
                    } else {
                        Self::icon_for_name(&ent.name, false)
                    };
                    draw_icon(canvas, theme, ic, pr.x + 12, pr.y + 10, 18, 255);
                    let enc_tag = if ent.locked {
                        " · Locked"
                    } else if ent.encrypted {
                        " · Encrypted"
                    } else {
                        ""
                    };
                    let hdr = format!(
                        "{}  ·  {} / {}  ·  {}{}  ·  CRC {:08X}",
                        ent.name,
                        Self::fmt_size(ent.size),
                        Self::fmt_size(ent.packed_size),
                        ent.method,
                        enc_tag,
                        ent.crc32
                    );
                    let hdr_col = if ent.locked { theme.warn_amber } else { theme.accent };
                    canvas.draw_text_px(pr.x + 36, pr.y + 12, &hdr, hdr_col, 13, pr.w - 48);
                    draw_divider(canvas, theme, pr.x + 12, pr.y + 34, pr.w - 24);

                    if ent.locked {
                        let msg = self.loc.tr(
                            "archive.preview.locked",
                            "Entry is encrypted. Click 'Unlock' or press Ctrl+U to enter the archive password.",
                        );
                        canvas.draw_text_px(
                            pr.x + 14,
                            pr.y + 48,
                            &msg,
                            theme.warn_amber,
                            13,
                            pr.w - 28,
                        );
                    } else if ent.unsupported_extract {
                        let msg = self.loc.tr(
                            "archive.preview.unsupported",
                            "Listed from archive metadata. Proprietary RAR-LZ compression stream cannot be decoded locally.",
                        );
                        canvas.draw_text_px(
                            pr.x + 14,
                            pr.y + 48,
                            &msg,
                            theme.text_muted,
                            13,
                            pr.w - 28,
                        );
                    } else if ent.is_dir {
                        let msg = self.loc.tr("archive.preview.dir", "Directory entry inside archive.");
                        canvas.draw_text_px(pr.x + 14, pr.y + 48, &msg, theme.text_muted, 13, pr.w - 28);
                    } else if ent.data.is_empty() {
                        let msg = self.loc.tr("archive.preview.empty_file", "Empty file (0 bytes).");
                        canvas.draw_text_px(pr.x + 14, pr.y + 48, &msg, theme.text_muted, 13, pr.w - 28);
                    } else if let Ok(txt) = core::str::from_utf8(&ent.data) {
                        let mut ly = pr.y + 42;
                        for line in txt.lines().take(4) {
                            if ly + 16 > pr.bottom() - 6 {
                                break;
                            }
                            canvas.draw_text_px(
                                pr.x + 14,
                                ly,
                                line,
                                theme.text_primary,
                                13,
                                pr.w - 28,
                            );
                            ly += 19;
                        }
                    } else {
                        // Clean 2-row hex + ASCII dump
                        let mut ly = pr.y + 44;
                        for row_idx in 0..3 {
                            let off = row_idx * 16;
                            if off >= ent.data.len() || ly + 16 > pr.bottom() - 6 {
                                break;
                            }
                            let slice = &ent.data[off..(off + 16).min(ent.data.len())];
                            let mut line = format!("{:04X}:  ", off);
                            for b in slice {
                                line.push_str(&format!("{:02X} ", b));
                            }
                            line.push_str("  ");
                            for &b in slice {
                                let ch = if (0x20..=0x7E).contains(&b) { b as char } else { '.' };
                                line.push(ch);
                            }
                            canvas.draw_text_px(
                                pr.x + 14,
                                ly,
                                &line,
                                theme.text_muted,
                                12,
                                pr.w - 28,
                            );
                            ly += 19;
                        }
                    }
                }
            }
            None => {
                let msg = self.loc.tr(
                    "archive.preview.select",
                    "Select a file or folder above for instant text, hex, or metadata inspection.",
                );
                canvas.draw_text_px(
                    pr.x + 16,
                    pr.y + (pr.h - 14) / 2,
                    &msg,
                    theme.text_muted,
                    13,
                    pr.w - 32,
                );
            }
        }
    }

    fn draw_status_footer(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let foot = self.tree.rectOf(id::STATUS_BAR);
        let sep = if theme.is_light {
            theme.border.with_alpha(64)
        } else {
            Color::rgba(255, 255, 255, 20)
        };
        canvas.fill_rect(Rect::new(0, foot.y, foot.w, 1), sep);

        let left_msg = if !self.status.is_empty() {
            self.status.as_str()
        } else if !self.archive_path.is_empty() {
            self.archive_path.as_str()
        } else {
            "Ready"
        };
        let left_col = if self.status_warn {
            if theme.is_light {
                Color::rgb(161, 72, 12)
            } else {
                theme.warn_amber
            }
        } else {
            theme.text_muted
        };
        canvas.draw_text_px(
            14,
            foot.y + 7,
            left_msg,
            left_col,
            12,
            (foot.w - 190).max(120),
        );

        let right_info = if self.parsed.is_some() {
            format!("{} shown", self.rows.len())
        } else {
            String::from("Artan Archive 1.0")
        };
        canvas.draw_text_right(
            Rect::new(foot.right() - 170, foot.y + 6, 156, 16),
            &right_info,
            theme.text_muted,
            1,
            0,
        );
    }
}
