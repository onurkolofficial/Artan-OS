//! # Artan UI Unified TableView Component (`artan-ui/src/kit/tableview.rs`)

use crate::color::{Color, Rect, Theme};
use crate::painter::UiPainter;

/// Standard Artan UI table row height (`44px`, aligned with `ListView` items).
pub const TABLE_ROW_HEIGHT: i32 = 44;

/// Column definition for [`draw_table_header`] and [`draw_table_row`].
#[derive(Debug, Clone, Copy)]
pub struct TableColumn<'a> {
    pub label: &'a str,
    pub width: i32,
    pub right_align: bool,
}

pub fn draw_table_header<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    cols: &[TableColumn<'_>],
) {
    painter.fill_rounded_rect(
        rect,
        7,
        theme.surface_alt.with_alpha(if theme.is_light { 126 } else { 96 }),
    );
    let mut x = rect.x + 8;
    for (i, col) in cols.iter().enumerate() {
        let cw = if i + 1 == cols.len() {
            (rect.right() - 8 - x).max(24)
        } else {
            col.width
        };
        let cell = Rect::new(x, rect.y, cw, rect.h);
        let hdr_fg = theme.text_primary.mix(theme.text_muted, 96);
        if col.right_align {
            painter.draw_text_right(cell, col.label, hdr_fg, 1, 4);
        } else {
            painter.draw_text(cell.x, cell.y + (cell.h - 16) / 2, col.label, hdr_fg, cw - 6);
        }
        x += cw;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_table_row<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    rect: Rect,
    cols: &[TableColumn<'_>],
    cells: &[&str],
    selected: bool,
    hovered: bool,
    accent_first: Option<Color>,
) {
    if selected {
        painter.fill_rounded_rect(rect, 7, theme.accent.with_alpha(if theme.is_light { 48 } else { 64 }));
        painter.stroke_rounded_rect(rect, 7, theme.accent.with_alpha(135));
    } else if hovered {
        painter.fill_rounded_rect(
            rect,
            7,
            if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(128)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );
    }
    let mut x = rect.x + 8;
    for (i, col) in cols.iter().enumerate() {
        let cw = if i + 1 == cols.len() {
            (rect.right() - 8 - x).max(24)
        } else {
            col.width
        };
        let text = cells.get(i).copied().unwrap_or("");
        let fg = if i == 0 {
            accent_first.unwrap_or(theme.text_primary)
        } else if selected {
            theme.text_primary
        } else {
            theme.text_muted
        };
        let cell = Rect::new(x, rect.y, cw, rect.h);
        if col.right_align {
            painter.draw_text_right(cell, text, fg, 1, 4);
        } else {
            painter.draw_text(cell.x, cell.y + (cell.h - 16) / 2, text, fg, cw - 6);
        }
        x += cw;
    }
}
