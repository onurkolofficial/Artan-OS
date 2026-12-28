use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{
    draw_divider, draw_icon, draw_outline_icon, Canvas, Color, CsdState, IconId, Rect,
    TabStripItem, Theme, UiState, WidgetId, CSD_HEADER_H,
};

use crate::app::TerminalWindow;
use crate::id;
use crate::models::term_model::{LINE_H, MAX_TABS};

fn draw_icon_pill(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    icon: IconId,
) {
    let hovered = ui.is_hovered(id);
    let active = ui.is_active(id);
    let bg = if active {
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
    let fg = if hovered || active {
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

        // 1. Real Terminal app icon on far left (replaces generic accent dot)
        draw_icon(canvas, theme, IconId::Terminal, 12, 11, 22, 255);

        // 2. Scrollable multi-tab strip + `+` button (powered by Artan UI `TabStrip`)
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

        // 3. Right utility icon pills: Copy & Clear + separator + CSD window controls
        let copy_r = self.tree.rectOf(id::BTN_COPY);
        let clear_r = self.tree.rectOf(id::BTN_CLEAR);
        draw_icon_pill(canvas, theme, &self.ui, id::BTN_COPY, copy_r, IconId::Copy);
        draw_icon_pill(canvas, theme, &self.ui, id::BTN_CLEAR, clear_r, IconId::Trash);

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
        let term_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(145)
        } else {
            theme.bg.with_alpha(104)
        };
        canvas.fill_rounded_rect(area, 10, term_bg);
        canvas.stroke_rounded_rect(
            area,
            10,
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 26)
            },
        );

        let total_rows = self.cur().lines.len() + 1;
        self.cur_mut()
            .scroll
            .set_bounds((total_rows as i32) * LINE_H + 16, area.h - 14);

        let blink_on = self.blink_on;
        let tab = self.cur();
        let text_max_w = area.w - 30;
        let first_idx = (tab.scroll.offset / LINE_H).max(0) as usize;
        let vis_count = ((area.h - 12) / LINE_H + 2).max(1) as usize;
        for row in first_idx..(first_idx + vis_count).min(total_rows) {
            let py = area.y + 8 + (row as i32) * LINE_H - tab.scroll.offset;
            if py + LINE_H < area.y + 4 || py > area.bottom() - 14 {
                continue;
            }
            if row < tab.lines.len() {
                let line = &tab.lines[row];
                let col = match line.tone {
                    1 => theme.accent,
                    2 => theme.ok_green,
                    3 => theme.warn_amber,
                    _ => theme.text_primary,
                };
                if let Some((left, right)) = line.text.split_once('\t') {
                    let gap = 14;
                    let half_w = ((text_max_w - gap) / 2).max(120);
                    Self::draw_help_col(canvas, theme, area.x + 12, py, left, col, half_w);
                    Self::draw_help_col(
                        canvas,
                        theme,
                        area.x + 12 + half_w + gap,
                        py,
                        right,
                        col,
                        (text_max_w - half_w - gap).max(80),
                    );
                } else {
                    canvas.draw_text(area.x + 12, py, &line.text, col, text_max_w);
                }
            } else {
                let prefix = if tab.block_depth > 0 {
                    let pad = "  ".repeat(tab.block_depth.min(6));
                    format!("... {}", pad)
                } else {
                    format!("[{}] artan> ", tab.cwd)
                };
                let full_prompt = format!("{}{}", prefix, tab.input);
                canvas.draw_text(area.x + 12, py, &full_prompt, theme.accent, text_max_w);
                if blink_on {
                    let bi = Self::byte_idx(&tab.input, tab.cursor.min(tab.input.chars().count()));
                    let before_caret = format!("{}{}", prefix, &tab.input[..bi]);
                    let cx = area.x + 12 + Canvas::measure_text(&before_caret, 1);
                    if cx < area.x + 12 + text_max_w {
                        canvas.fill_rect(Rect::new(cx, py + 1, 2, LINE_H - 3), theme.accent);
                    }
                }
            }
        }

        tab.scroll
            .draw_scrollbar(canvas, theme, Rect::new(area.right() - 10, area.y + 6, 7, area.h - 12));
        self.ctx_menu.draw(canvas, theme);
        if !self.ctx_menu.open {
            self.tooltip
                .draw(canvas, theme, Rect::new(0, 0, self.width, self.height));
        }
    }

    fn draw_help_col(
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        x: i32,
        y: i32,
        cell: &str,
        base_col: Color,
        max_w: i32,
    ) {
        if let Some((cmd_part, desc_part)) = cell.split_once(" - ") {
            let cmd_w = Canvas::measure_text(cmd_part, 1);
            canvas.draw_text(x, y, cmd_part, theme.accent, max_w);
            let rem = max_w - cmd_w;
            if rem > 16 {
                let rest = format!(" - {}", desc_part);
                canvas.draw_text(x + cmd_w, y, &rest, theme.text_muted, rem);
            }
        } else {
            canvas.draw_text(x, y, cell, base_col, max_w);
        }
    }
}
