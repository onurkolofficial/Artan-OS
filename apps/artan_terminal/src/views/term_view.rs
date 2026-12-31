use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{
    draw_divider, draw_icon, draw_outline_icon, Canvas, Color, CsdState, IconId, Rect,
    TabStripItem, Theme, UiState, WidgetId, CSD_HEADER_H,
};

use crate::app::TerminalWindow;
use crate::id;
use crate::models::term_model::MAX_TABS;
use crate::models::term_settings::CursorStyle;
use crate::views::settings_view;

fn draw_icon_pill(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    icon: IconId,
    toggled: bool,
) {
    let hovered = ui.is_hovered(id);
    let active = ui.is_active(id);
    let bg = if toggled {
        theme.accent.with_alpha(if theme.is_light { 42 } else { 54 })
    } else if active {
        theme.accent.with_alpha(if theme.is_light { 36 } else { 44 })
    } else if hovered {
        if theme.is_light {
            Color::rgba(0, 0, 0, 16)
        } else {
            Color::rgba(255, 255, 255, 28)
        }
    } else {
        Color::TRANSPARENT
    };
    if bg.a() > 0 {
        canvas.fill_rounded_rect(rect, 8, bg);
    }
    let fg = if toggled {
        theme.accent
    } else if hovered || active {
        theme.text_primary
    } else {
        theme.text_primary.mix(theme.text_muted, 56)
    };
    draw_outline_icon(
        canvas,
        icon,
        rect.x + (rect.w - 16) / 2,
        rect.y + (rect.h - 16) / 2,
        16,
        fg,
        255,
    );
}

impl TerminalWindow {
    fn render_header(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let hdr_bg = if theme.is_light {
            Color::rgb(255, 255, 255).mix(theme.surface, 44).with_alpha(96)
        } else {
            theme.surface.with_alpha(72)
        };
        canvas.fill_rect(Rect::new(0, 0, w, CSD_HEADER_H), hdr_bg);

        // 1. Real Terminal app icon on far left
        draw_icon(canvas, theme, IconId::Terminal, 12, 11, 22, 255);

        // 2. Optional "Administrator / Yönetici" pill badge when launched via "Run as Administrator"
        if self.launched_as_admin {
            let badge_r = self.tree.rectOf(id::ADMIN_BADGE);
            if badge_r.w > 16 {
                let badge_accent = Color::rgb(245, 158, 11);
                let badge_bg = badge_accent.with_alpha(if theme.is_light { 42 } else { 46 });
                let badge_bd = badge_accent.with_alpha(180);
                let badge_fg = if theme.is_light {
                    Color::rgb(146, 64, 14)
                } else {
                    Color::rgb(253, 224, 71)
                };
                canvas.fill_rounded_rect(badge_r, 8, badge_bg);
                canvas.stroke_rounded_rect(badge_r, 8, badge_bd);
                draw_outline_icon(
                    canvas,
                    IconId::ShieldAdmin,
                    badge_r.x + 6,
                    badge_r.y + 5,
                    14,
                    badge_fg,
                    255,
                );
                let lbl = self.loc.tr("terminal.admin_badge", "Admin");
                canvas.draw_text_px(
                    badge_r.x + 24,
                    badge_r.y + 5,
                    &lbl,
                    badge_fg,
                    13,
                    (badge_r.w - 30).max(12),
                );
            }
        }

        // 3. Scrollable multi-tab strip + `+` button
        let labels: Vec<String> = self
            .tabs
            .iter()
            .map(|t| self.tab_display_name(&t.cwd))
            .collect();
        let items: Vec<TabStripItem<'_>> = labels
            .iter()
            .map(|lbl| TabStripItem {
                label: lbl.as_str(),
                icon: IconId::Terminal,
            })
            .collect();
        let zone = self.tree.rectOf(id::TAB_STRIP);
        self.tab_strip.draw(
            canvas,
            theme,
            &self.ui,
            zone,
            &items,
            self.active_tab,
            self.tabs.len() < MAX_TABS,
            true,
        );

        // 4. Right utility icon pills: Settings & Clear + separator + CSD window controls
        let set_r = self.tree.rectOf(id::BTN_SETTINGS);
        let clear_r = self.tree.rectOf(id::BTN_CLEAR);
        draw_icon_pill(
            canvas,
            theme,
            &self.ui,
            id::BTN_SETTINGS,
            set_r,
            IconId::Settings,
            self.settings_open,
        );
        draw_icon_pill(
            canvas,
            theme,
            &self.ui,
            id::BTN_CLEAR,
            clear_r,
            IconId::Trash,
            false,
        );

        let sep_col = if theme.is_light {
            theme.border.with_alpha(76)
        } else {
            Color::rgba(255, 255, 255, 26)
        };
        canvas.fill_rect(Rect::new(w - 116, 13, 1, 18), sep_col);
        CsdState::draw_window_controls(canvas, theme, &self.ui);
        draw_divider(canvas, theme, 8, CSD_HEADER_H - 1, (w - 16).max(16));
    }

    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        self.render_header(canvas, theme);

        let area = self.tree.rectOf(id::TERM_AREA);
        if self.settings_open {
            settings_view::render_settings(
                canvas,
                theme,
                &self.ui,
                area,
                &self.settings,
                self.settings_cat,
                &self.num_font,
                &self.num_scrollback,
                &mut self.settings_scroll,
                &self.loc,
                self.history_cleared_note,
            );
            self.tooltip
                .draw(canvas, theme, Rect::new(0, 0, self.width, self.height));
            return;
        }

        let colors = self.settings.resolve_colors(theme);
        let font_px = self.settings.font_px;
        let line_h = self.settings.line_h();

        canvas.fill_rounded_rect(area, 10, colors.bg);
        canvas.stroke_rounded_rect(area, 10, colors.border);

        let total_rows = self.cur().lines.len() + 1;
        self.cur_mut()
            .scroll
            .set_bounds((total_rows as i32) * line_h + 16, area.h - 14);

        let blink_on = self.blink_on || !self.settings.cursor_blink;
        let cursor_style = self.settings.cursor_style;
        let tab = self.cur();
        let text_x = area.x + 12;
        let text_max_w = (area.w - 30).max(64);
        let gap = 14;
        let half_w = ((text_max_w - gap) / 2).max(120);
        let sel_range = tab.normalized_selection();
        let active_prefix = self.format_prompt(tab);

        let inner_clip = Rect::new(area.x + 4, area.y + 4, (area.w - 16).max(16), (area.h - 8).max(16));
        canvas.set_clip(Some(inner_clip));

        let first_idx = (tab.scroll.offset / line_h).max(0) as usize;
        let vis_count = ((area.h - 12) / line_h + 2).max(1) as usize;

        for row in first_idx..(first_idx + vis_count).min(total_rows) {
            let py = area.y + 8 + (row as i32) * line_h - tab.scroll.offset;
            if py + line_h < area.y + 4 || py > area.bottom() - 4 {
                continue;
            }

            // 1. Draw selection highlight behind text for any selected span on this row.
            if let Some((s_pos, e_pos)) = sel_range {
                if row >= s_pos.row && row <= e_pos.row {
                    let row_str = if row < tab.lines.len() {
                        tab.lines[row].text.clone()
                    } else {
                        format!("{}{}", active_prefix, tab.input)
                    };
                    let row_chars = row_str.chars().count();
                    let c0 = if row == s_pos.row { s_pos.col.min(row_chars) } else { 0 };
                    let c1 = if row == e_pos.row { e_pos.col.min(row_chars) } else { row_chars };
                    if c1 > c0 || (row < e_pos.row && c0 <= row_chars) {
                        let x0 = text_x + Self::x_at_col(&row_str, c0, font_px, half_w, gap);
                        let mut x1 = text_x + Self::x_at_col(&row_str, c1, font_px, half_w, gap);
                        if row < e_pos.row && x1 < text_x + text_max_w {
                            x1 = (x1 + 8).min(text_x + text_max_w);
                        }
                        if x1 > x0 {
                            canvas.fill_rounded_rect(
                                Rect::new(x0, py, x1 - x0, line_h - 1),
                                3,
                                colors.selection,
                            );
                        }
                    }
                }
            }

            // 2. Render text line or active prompt + input + cursor
            if row < tab.lines.len() {
                let line = &tab.lines[row];
                let col = match line.tone {
                    1 => colors.prompt,
                    2 => colors.ok,
                    3 => colors.warn,
                    4 => colors.admin_prompt,
                    _ => colors.text,
                };
                if let Some((left, right)) = line.text.split_once('\t') {
                    Self::draw_help_col(canvas, colors.prompt, colors.text.with_alpha(200), text_x, py, left, col, font_px, half_w);
                    Self::draw_help_col(
                        canvas,
                        colors.prompt,
                        colors.text.with_alpha(200),
                        text_x + half_w + gap,
                        py,
                        right,
                        col,
                        font_px,
                        (text_max_w - half_w - gap).max(80),
                    );
                } else {
                    canvas.draw_text_px(text_x, py, &line.text, col, font_px, text_max_w);
                }
            } else {
                let prompt_col = if tab.block_depth > 0 {
                    colors.prompt
                } else if tab.is_admin {
                    colors.admin_prompt
                } else {
                    colors.prompt
                };
                let prefix_w = Canvas::measure_text_px(&active_prefix, font_px);
                canvas.draw_text_px(text_x, py, &active_prefix, prompt_col, font_px, text_max_w);
                let rem_w = (text_max_w - prefix_w).max(0);
                if rem_w > 0 && !tab.input.is_empty() {
                    canvas.draw_text_px(text_x + prefix_w, py, &tab.input, colors.text, font_px, rem_w);
                }
                if blink_on {
                    let cur_c = tab.cursor.min(tab.input.chars().count());
                    let bi = Self::byte_idx(&tab.input, cur_c);
                    let cx = text_x + prefix_w + Canvas::measure_text_px(&tab.input[..bi], font_px);
                    if cx < text_x + text_max_w {
                        match cursor_style {
                            CursorStyle::Bar => {
                                canvas.fill_rect(
                                    Rect::new(cx, py + 1, 2, (line_h - 3).max(10)),
                                    prompt_col,
                                );
                            }
                            CursorStyle::Block => {
                                let ch_w = tab
                                    .input[bi..]
                                    .chars()
                                    .next()
                                    .map(|c| {
                                        let mut tmp = [0u8; 4];
                                        Canvas::measure_text_px(c.encode_utf8(&mut tmp), font_px)
                                    })
                                    .unwrap_or((font_px / 2).max(8))
                                    .max(7);
                                canvas.fill_rounded_rect(
                                    Rect::new(cx, py + 1, ch_w, (line_h - 3).max(10)),
                                    2,
                                    prompt_col.with_alpha(150),
                                );
                            }
                            CursorStyle::Underline => {
                                let ch_w = ((font_px / 2).max(8)).min(14);
                                canvas.fill_rect(
                                    Rect::new(cx, py + line_h - 3, ch_w, 2),
                                    prompt_col,
                                );
                            }
                        }
                    }
                }
            }
        }

        canvas.set_clip(None);
        tab.scroll.draw_scrollbar(
            canvas,
            theme,
            Rect::new(area.right() - 10, area.y + 6, 7, area.h - 12),
        );
        self.ctx_menu.draw(canvas, theme);
        if !self.ctx_menu.open {
            self.tooltip
                .draw(canvas, theme, Rect::new(0, 0, self.width, self.height));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_help_col(
        canvas: &mut Canvas<'_>,
        accent_col: Color,
        muted_col: Color,
        x: i32,
        y: i32,
        cell: &str,
        base_col: Color,
        font_px: i32,
        max_w: i32,
    ) {
        if let Some((cmd_part, desc_part)) = cell.split_once(" - ") {
            let cmd_w = Canvas::measure_text_px(cmd_part, font_px);
            canvas.draw_text_px(x, y, cmd_part, accent_col, font_px, max_w);
            let rem = max_w - cmd_w;
            if rem > 16 {
                let rest = format!(" - {}", desc_part);
                canvas.draw_text_px(x + cmd_w, y, &rest, muted_col, font_px, rem);
            }
        } else {
            canvas.draw_text_px(x, y, cell, base_col, font_px, max_w);
        }
    }
}
