//! # Archive Manager Unified 44px CSD Header (`src/views/topbar_view.rs`)

use alloc::format;
use alloc::string::String;

use libartan_ui::{
    draw_icon, draw_outline_icon, Canvas, Color, CsdState, IconId, Rect, Theme, CSD_HEADER_H,
};

use crate::app::ArchiveApp;
use crate::id;

impl ArchiveApp {
    pub(crate) fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bar_bg = if theme.is_light {
            Color::rgb(255, 255, 255).mix(theme.surface, 44).with_alpha(96)
        } else {
            theme.surface.with_alpha(78)
        };
        canvas.fill_rect(Rect::new(0, 0, w, CSD_HEADER_H), bar_bg);

        // App icon + title
        draw_icon(canvas, theme, IconId::ArchiveApp, 12, 11, 22, 255);
        let title = self.loc.tr("archive.title", "Archive Manager");
        let title_x = 42;
        let title_w = Canvas::measure_text(&title, 1).clamp(90, 210);
        canvas.draw_text_px(title_x, 14, &title, theme.text_primary, 15, title_w + 8);

        // Active archive status chip (format + entry count + lock state)
        let set_r = self.tree.rectOf(id::BTN_HDR_SETTINGS);
        let unlock_r = self.tree.rectOf(id::BTN_HDR_UNLOCK);
        let right_edge = if unlock_r.w > 0 { unlock_r.x - 10 } else { set_r.x - 10 };
        let chip_x = title_x + title_w + 14;
        let avail_chip = right_edge - chip_x;

        if avail_chip >= 96 {
            let (chip_text, chip_tint, show_lock) = if let Some(arc) = &self.parsed {
                let mut s = format!("{} · {}", arc.kind, arc.entries.len());
                if !arc.cipher_label.is_empty() {
                    s.push_str(" · ");
                    s.push_str(arc.cipher_label);
                }
                let tint = if arc.locked {
                    theme.warn_amber
                } else if arc.encrypted {
                    theme.ok_green
                } else {
                    theme.accent
                };
                (s, tint, arc.encrypted)
            } else if self.awaiting_header_unlock {
                (
                    self.loc.tr("archive.locked_badge", "Encrypted"),
                    theme.warn_amber,
                    true,
                )
            } else {
                (
                    String::from("ZIP · TAR · ISO · RAR"),
                    theme.text_muted,
                    false,
                )
            };

            let pad_l = if show_lock { 24 } else { 10 };
            let cw = (Canvas::measure_text(&chip_text, 1) + pad_l + 10).min(avail_chip);
            let chip_r = Rect::new(chip_x, (CSD_HEADER_H - 24) / 2, cw, 24);
            let chip_bg = if self.parsed.is_some() || self.awaiting_header_unlock {
                chip_tint.with_alpha(if theme.is_light { 30 } else { 36 })
            } else if theme.is_light {
                Color::rgba(0, 0, 0, 12)
            } else {
                Color::rgba(255, 255, 255, 14)
            };
            let chip_bd = if self.parsed.is_some() || self.awaiting_header_unlock {
                chip_tint.with_alpha(120)
            } else {
                theme.border.with_alpha(64)
            };
            canvas.fill_rounded_rect(chip_r, 8, chip_bg);
            canvas.stroke_rounded_rect(chip_r, 8, chip_bd);
            let fg = if self.parsed.is_some() || self.awaiting_header_unlock {
                if theme.is_light && chip_tint == theme.warn_amber {
                    Color::rgb(146, 64, 14)
                } else {
                    chip_tint
                }
            } else {
                theme.text_muted
            };
            if show_lock {
                draw_outline_icon(canvas, IconId::Lock, chip_r.x + 7, chip_r.y + 5, 14, fg, 255);
            }
            canvas.draw_text_px(
                chip_r.x + pad_l,
                chip_r.y + 5,
                &chip_text,
                fg,
                12,
                (chip_r.w - pad_l - 8).max(20),
            );
        }

        // Topbar Unlock CTA pill when archive has locked entries
        if unlock_r.w > 0 && !self.settings_open {
            let hov = self.ui.is_hovered(id::BTN_HDR_UNLOCK);
            let act = self.ui.is_active(id::BTN_HDR_UNLOCK);
            let bg = if act {
                theme.warn_amber.with_alpha(78)
            } else if hov {
                theme.warn_amber.with_alpha(56)
            } else {
                theme.warn_amber.with_alpha(36)
            };
            let fg = if theme.is_light {
                Color::rgb(146, 64, 14)
            } else {
                Color::rgb(253, 224, 71)
            };
            canvas.fill_rounded_rect(unlock_r, 8, bg);
            canvas.stroke_rounded_rect(unlock_r, 8, theme.warn_amber.with_alpha(175));
            draw_outline_icon(
                canvas,
                IconId::Lock,
                unlock_r.x + 8,
                unlock_r.y + 7,
                14,
                fg,
                255,
            );
            let ulbl = self.loc.tr("archive.unlock", "Unlock");
            canvas.draw_text_px(
                unlock_r.x + 26,
                unlock_r.y + 7,
                &ulbl,
                fg,
                13,
                (unlock_r.w - 32).max(20),
            );
        }

        // Settings gear icon button
        if set_r.w > 0 {
            let hov = self.ui.is_hovered(id::BTN_HDR_SETTINGS);
            let active = self.settings_open;
            if active {
                canvas.fill_rounded_rect(set_r, 8, theme.accent.with_alpha(52));
                canvas.stroke_rounded_rect(set_r, 8, theme.accent.with_alpha(135));
            } else if hov {
                canvas.fill_rounded_rect(set_r, 8, theme.surface_alt.with_alpha(150));
            }
            let fg = if active || hov {
                theme.accent
            } else {
                theme.text_primary
            };
            draw_outline_icon(
                canvas,
                IconId::Settings,
                set_r.x + (set_r.w - 16) / 2,
                set_r.y + (set_r.h - 16) / 2,
                16,
                fg,
                245,
            );
        }

        // Hairline separator + native CSD controls
        let sep_col = if theme.is_light {
            theme.border.with_alpha(76)
        } else {
            Color::rgba(255, 255, 255, 26)
        };
        canvas.fill_rect(Rect::new(w - 116, 13, 1, 18), sep_col);
        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }
}
