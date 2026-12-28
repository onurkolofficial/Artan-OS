use alloc::format;

use libartan_ui::{draw_button, ButtonVariant, Canvas, Color, CsdState, Rect, Theme};

use crate::app::TerminalWindow;
use crate::id;
use crate::models::term_model::LINE_H;

impl TerminalWindow {
    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("terminal.title", "Terminal");
        let l_clear = self.loc.tr("common.clear", "Clear");
        let l_copy = self.loc.tr("common.copy", "Copy");
        CsdState::draw_header(canvas, theme, &self.ui, &title, &self.cwd);
        let hbtns = self.header_btns();
        draw_button(canvas, theme, &self.ui, id::BTN_CLEAR, hbtns[0], &l_clear, ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, id::BTN_COPY, hbtns[1], &l_copy, ButtonVariant::Subtle, 1);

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

        let total_rows = self.lines.len() + 1;
        self.scroll.set_bounds((total_rows as i32) * LINE_H + 16, area.h - 14);

        let text_max_w = area.w - 30;
        let first_idx = (self.scroll.offset / LINE_H).max(0) as usize;
        let vis_count = ((area.h - 12) / LINE_H + 2).max(1) as usize;
        for row in first_idx..(first_idx + vis_count).min(total_rows) {
            let py = area.y + 8 + (row as i32) * LINE_H - self.scroll.offset;
            if py + LINE_H < area.y + 4 || py > area.bottom() - 14 {
                continue;
            }
            if row < self.lines.len() {
                let line = &self.lines[row];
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
                let prefix = if self.block_depth > 0 {
                    let pad = "  ".repeat(self.block_depth.min(6));
                    format!("... {}", pad)
                } else {
                    format!("[{}] artan> ", self.cwd)
                };
                let full_prompt = format!("{}{}", prefix, self.input);
                canvas.draw_text(area.x + 12, py, &full_prompt, theme.accent, text_max_w);
                if self.blink_on {
                    let bi = Self::byte_idx(&self.input, self.cursor.min(self.input.chars().count()));
                    let before_caret = format!("{}{}", prefix, &self.input[..bi]);
                    let cx = area.x + 12 + Canvas::measure_text(&before_caret, 1);
                    if cx < area.x + 12 + text_max_w {
                        canvas.fill_rect(Rect::new(cx, py + 1, 2, LINE_H - 3), theme.accent);
                    }
                }
            }
        }

        self.scroll
            .draw_scrollbar(canvas, theme, Rect::new(area.right() - 10, area.y + 6, 7, area.h - 12));
        self.ctx_menu.draw(canvas, theme);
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
