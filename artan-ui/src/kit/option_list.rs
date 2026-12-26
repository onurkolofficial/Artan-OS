//! # Artan UI Unified Boxed Selection List (`artan-ui/src/kit/option_list.rs`)
//!
//! Translucent rounded container holding clickable selectable rows separated by
//! inset horizontal hairline dividers, designed for settings lists (Wi-Fi networks,
//! VPN profiles, Bluetooth devices, languages, keyboard layouts, power profiles,
//! font weights, and DNS servers).

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_outline_icon, IconId};
use crate::painter::UiPainter;
use crate::runtime::measure_text;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Standard row height inside a boxed [`OptionListItem`] group (`54px`).
pub const OPTION_LIST_ROW_HEIGHT: i32 = 54;

/// Single selectable row rendered inside a boxed option list.
#[derive(Debug, Clone, Copy)]
pub struct OptionListItem<'a> {
    pub id: WidgetId,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub badge: &'a str,
    pub icon: Option<IconId>,
    pub selected: bool,
}

/// Computes total pixel height of a boxed option list containing `count` rows.
#[inline]
pub const fn option_list_height(count: usize) -> i32 {
    let n = if count == 0 { 1 } else { count as i32 };
    n * OPTION_LIST_ROW_HEIGHT + 4
}

/// Computes the hit/draw rectangle of row `index` inside `list_rect`.
#[inline]
pub const fn option_list_row_rect(list_rect: Rect, index: usize) -> Rect {
    let w = list_rect.w - 4;
    Rect::new(
        list_rect.x + 2,
        list_rect.y + 2 + (index as i32) * OPTION_LIST_ROW_HEIGHT,
        if w > 1 { w } else { 1 },
        OPTION_LIST_ROW_HEIGHT,
    )
}

#[inline]
fn clip_rect(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    Rect::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
}

/// Handles pointer hover, press, and click across all rows inside `rect`,
/// safely clipped against the parent scrollable `viewport`.
pub fn interact_option_list(
    ui: &mut UiState,
    rect: Rect,
    viewport: Rect,
    ids: &[WidgetId],
    ev: PointerEvent,
) -> Option<usize> {
    for (i, &id) in ids.iter().enumerate() {
        let row = option_list_row_rect(rect, i);
        let vis = clip_rect(row, viewport);
        if vis.w > 12 && vis.h > 12 && ui.interact(id, vis, ev) {
            return Some(i);
        }
    }
    None
}

/// Draws a crisp pure-integer pixel checkmark centered at `(cx, cy)`.
fn draw_pixel_check<P: UiPainter>(painter: &mut P, cx: i32, cy: i32, color: Color) {
    // Short descending left stroke: (-4, 0) -> (-1, 3)
    for step in 0..=3 {
        painter.fill_rect(Rect::new(cx - 4 + step, cy + step - 1, 2, 2), color);
    }
    // Ascending right stroke: (-1, 2) -> (4, -3)
    for step in 0..=5 {
        painter.fill_rect(Rect::new(cx - 1 + step, cy + 2 - step, 2, 2), color);
    }
}

/// Renders a frosted-glass boxed selection list with inset dividers, standardized
/// outline icons, optional status pill badges, and circular radio/check indicators.
pub fn draw_option_list<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    ui: &UiState,
    rect: Rect,
    items: &[OptionListItem<'_>],
) {
    if rect.w <= 32 || rect.h <= 20 {
        return;
    }

    let box_bg = if theme.is_light {
        Color::rgb(255, 255, 255)
            .mix(theme.surface, 36)
            .with_alpha(142)
    } else {
        theme
            .surface_alt
            .mix(theme.surface, 102)
            .with_alpha(72)
    };
    let box_rim = if theme.is_light {
        theme.border.with_alpha(64)
    } else {
        Color::rgba(255, 255, 255, 22)
    };
    painter.fill_rounded_rect(rect, 12, box_bg);
    painter.stroke_rounded_rect(rect, 12, box_rim);

    let div_col = if theme.is_light {
        theme.border.with_alpha(58)
    } else {
        Color::rgba(255, 255, 255, 18)
    };
    let accent_icon = if theme.is_light {
        theme.accent.darken(16)
    } else {
        theme.accent.lighten(24)
    };
    let muted_icon = theme.text_primary.mix(theme.text_muted, 90);

    for (i, item) in items.iter().enumerate() {
        let row = option_list_row_rect(rect, i);
        if i > 0 {
            painter.fill_rect(
                Rect::new(rect.x + 14, row.y, (rect.w - 28).max(8), 1),
                div_col,
            );
        }

        let hovered = ui.is_hovered(item.id);
        let pressed = ui.is_active(item.id);
        let inner = row.inset(2, 2);

        if item.selected {
            let fill = if pressed {
                theme.accent.with_alpha(if theme.is_light { 46 } else { 52 })
            } else if hovered {
                theme.accent.with_alpha(if theme.is_light { 34 } else { 42 })
            } else {
                theme.accent.with_alpha(if theme.is_light { 24 } else { 30 })
            };
            painter.fill_rounded_rect(inner, 9, fill);
            painter.fill_rounded_rect(
                Rect::new(inner.x + 3, inner.y + (inner.h - 22) / 2, 3, 22),
                1,
                theme.accent,
            );
        } else if pressed {
            painter.fill_rounded_rect(
                inner,
                9,
                if theme.is_light {
                    Color::rgba(0, 0, 0, 18)
                } else {
                    Color::rgba(255, 255, 255, 24)
                },
            );
        } else if hovered {
            painter.fill_rounded_rect(
                inner,
                9,
                if theme.is_light {
                    Color::rgba(0, 0, 0, 10)
                } else {
                    Color::rgba(255, 255, 255, 14)
                },
            );
        }

        // Leading icon tile
        let text_x = if let Some(icon_id) = item.icon {
            let tsz = 32;
            let tx = row.x + 12;
            let ty = row.y + (row.h - tsz) / 2;
            let tile = Rect::new(tx, ty, tsz, tsz);
            let tile_bg = if item.selected {
                theme.accent.with_alpha(if theme.is_light { 44 } else { 48 })
            } else if theme.is_light {
                Color::rgba(0, 0, 0, 10)
            } else {
                Color::rgba(255, 255, 255, 16)
            };
            painter.fill_rounded_rect(tile, 9, tile_bg);
            draw_outline_icon(
                painter,
                icon_id,
                tx + (tsz - 18) / 2,
                ty + (tsz - 18) / 2,
                18,
                if item.selected || hovered {
                    accent_icon
                } else {
                    muted_icon
                },
                255,
            );
            tx + tsz + 12
        } else {
            row.x + 14
        };

        // Right circular radio/check indicator (`18x18`)
        let cx = row.right() - 22;
        let cy = row.y + row.h / 2;
        let ind = Rect::new(cx - 9, cy - 9, 18, 18);
        if item.selected {
            painter.fill_rounded_rect(ind, 9, theme.accent);
            draw_pixel_check(painter, cx, cy, Color::rgb(255, 255, 255));
        } else {
            let ring_col = if hovered {
                theme.accent.with_alpha(180)
            } else if theme.is_light {
                theme.border.with_alpha(150)
            } else {
                Color::rgba(255, 255, 255, 58)
            };
            painter.stroke_rounded_rect(ind, 9, ring_col);
        }

        // Optional status badge pill to the left of the radio indicator
        let mut right_limit = ind.x - 10;
        if !item.badge.is_empty() && right_limit - text_x > 96 {
            let max_pill = ((right_limit - text_x) / 2).clamp(44, 132);
            let pill_w = (measure_text(item.badge, 1) + 18).clamp(44, max_pill);
            let pill = Rect::new(right_limit - pill_w, row.y + (row.h - 22) / 2, pill_w, 22);
            let pill_bg = if item.selected {
                theme.accent.with_alpha(if theme.is_light { 34 } else { 44 })
            } else if theme.is_light {
                Color::rgba(0, 0, 0, 10)
            } else {
                Color::rgba(255, 255, 255, 16)
            };
            let pill_fg = if item.selected {
                accent_icon
            } else {
                theme.text_muted
            };
            painter.fill_rounded_rect(pill, 7, pill_bg);
            painter.draw_text_centered(pill, item.badge, pill_fg, 1);
            right_limit = pill.x - 10;
        }

        // Row title & optional muted subtitle
        let max_w = (right_limit - text_x).max(24);
        let has_sub = !item.subtitle.is_empty();
        let title_y = if has_sub {
            row.y + ((row.h - 34) / 2).max(6)
        } else {
            row.y + (row.h - 16) / 2
        };
        let title_col = if item.selected || hovered {
            theme.text_primary
        } else {
            theme.text_primary.mix(theme.text_muted, 16)
        };
        painter.draw_text(text_x, title_y, item.title, title_col, max_w);
        if has_sub {
            painter.draw_text_px(
                text_x,
                title_y + 19,
                item.subtitle,
                theme.text_muted,
                13,
                max_w,
            );
        }
    }
}
