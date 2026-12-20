//! # Artan UI Unified Floating Context Menu Component (`artan-ui/src/kit/contextmenu.rs`)
//!
//! Shared frosted-glass right-click popup menu supporting both:
//! - Animated Ring 0 / Ring 3 menus with smooth reveal unfold, gliding row pill,
//!   and themed [`IconId`] row icons (`draw_context_menu_animated`),
//! - Lightweight in-app [`ContextMenuState`] right-click menus for Ring 3 apps.

use alloc::string::String;
use alloc::vec::Vec;

use crate::animation::{modulate_alpha, HoverTransition, RectTween, ScalarTween};
use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_icon, IconId};
use crate::painter::UiPainter;
use crate::runtime::measure_text;
use crate::state::PointerEvent;

/// Standard CSD header reserve so popup menus do not overlap top chrome.
const MENU_TOP_MARGIN: i32 = 42;

/// Visual row descriptor for [`draw_context_menu_animated`].
#[derive(Debug, Clone, Copy)]
pub enum ContextMenuRow<'a> {
    Action { icon: IconId, label: &'a str },
    Separator,
}

/// Renders an animated frosted-glass context menu with unfold slide, drop shadow,
/// gliding hover highlight pill, and theme-aware row icons via any [`UiPainter`].
#[allow(clippy::too_many_arguments)]
pub fn draw_context_menu_animated<P: UiPainter>(
    painter: &mut P,
    theme: &Theme,
    base_rect: Rect,
    opened_upward: bool,
    reveal: &ScalarTween,
    hover: &HoverTransition<usize>,
    hover_pill: &RectTween,
    hover_pill_alpha: &ScalarTween,
    hover_pill_active: bool,
    rows: &[ContextMenuRow<'_>],
    item_h: i32,
    sep_h: i32,
    now_tick: u64,
) {
    let op_i32 = reveal.value(now_tick).clamp(0, 255);
    if op_i32 <= 4 || rows.is_empty() {
        return;
    }
    let op = op_i32 as u8;
    let slide_px = ((255 - op_i32) * 8) / 255;
    let anim_h = ((base_rect.h * (82 + (18 * op_i32) / 255)) / 100)
        .max(24)
        .min(base_rect.h);
    let anim_y = if opened_upward {
        base_rect.bottom() - anim_h + slide_px
    } else {
        base_rect.y - slide_px
    };
    let r = Rect::new(base_rect.x, anim_y, base_rect.w, anim_h);
    let item_dy = if opened_upward {
        r.bottom() - base_rect.bottom()
    } else {
        r.y - base_rect.y
    };

    painter.draw_soft_shadow(r, 12, 10, modulate_alpha(theme.shadow_focused, op));
    painter.draw_glass_rect(
        r,
        12,
        theme.surface.with_alpha(if theme.is_light { 236 } else { 226 }),
        theme.border.with_alpha(135),
        op,
        theme.is_light,
    );

    painter.set_clip(Some(r.inset(1, 2)));

    let pill_op = hover_pill_alpha.value(now_tick).clamp(0, 255) as u8;
    if hover_pill_active && pill_op > 4 {
        let pr = hover_pill.value(now_tick);
        let base_hov_a = if theme.is_light { 46 } else { 54 };
        let eff_a = modulate_alpha(modulate_alpha(base_hov_a, pill_op), op);
        if eff_a > 0 {
            painter.fill_rounded_rect(
                Rect::new(pr.x, pr.y + item_dy, pr.w, pr.h),
                8,
                theme.accent.with_alpha(eff_a),
            );
        }
    }

    let mut cy = base_rect.y + 5;
    for (i, row) in rows.iter().enumerate() {
        let h = match row {
            ContextMenuRow::Action { .. } => item_h,
            ContextMenuRow::Separator => sep_h,
        };
        let ir = Rect::new(base_rect.x + 5, cy + item_dy, base_rect.w - 10, h);
        match *row {
            ContextMenuRow::Separator => {
                painter.fill_rect(
                    Rect::new(ir.x + 8, ir.y + sep_h / 2, (ir.w - 16).max(0), 1),
                    theme.border.with_alpha(modulate_alpha(115, op)),
                );
            }
            ContextMenuRow::Action { icon, label } => {
                let h_str = hover.strength(i, now_tick);
                draw_icon(painter, theme, icon, ir.x + 10, ir.y + 7, 16, op);
                if op >= 72 {
                    let fg = if theme.is_light {
                        theme.text_primary.mix(theme.accent, h_str)
                    } else {
                        theme.text_primary
                    };
                    painter.draw_text(ir.x + 34, ir.y + 7, label, fg, (ir.w - 42).max(0));
                }
            }
        }
        cy += h;
    }

    painter.set_clip(None);
}

/// Single item inside an in-app [`ContextMenuState`].
#[derive(Debug, Clone)]
pub struct MenuEntry {
    pub id: u32,
    pub label: String,
    pub danger: bool,
    pub divider_before: bool,
}

impl MenuEntry {
    pub fn item(id: u32, label: &str) -> Self {
        Self {
            id,
            label: String::from(label),
            danger: false,
            divider_before: false,
        }
    }

    pub fn danger(id: u32, label: &str) -> Self {
        Self {
            id,
            label: String::from(label),
            danger: true,
            divider_before: true,
        }
    }
}

/// Floating frosted right-click popup menu for Ring 3 Artan UI applications.
#[derive(Debug, Clone, Default)]
pub struct ContextMenuState {
    pub open: bool,
    x: i32,
    y: i32,
    w: i32,
    entries: Vec<MenuEntry>,
    hovered_idx: Option<usize>,
}

impl ContextMenuState {
    pub const fn new() -> Self {
        Self {
            open: false,
            x: 0,
            y: 0,
            w: 176,
            entries: Vec::new(),
            hovered_idx: None,
        }
    }

    pub fn show(&mut self, x: i32, y: i32, win_w: i32, win_h: i32, entries: Vec<MenuEntry>) {
        if entries.is_empty() {
            self.open = false;
            return;
        }
        let mut max_w = 148i32;
        for e in &entries {
            max_w = max_w.max(measure_text(&e.label, 1) + 32);
        }
        self.w = max_w.min(260);
        self.entries = entries;
        let total_h = self.total_height();
        self.x = x.clamp(8, (win_w - self.w - 8).max(8));
        self.y = y.clamp(MENU_TOP_MARGIN, (win_h - total_h - 8).max(8));
        self.hovered_idx = None;
        self.open = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.hovered_idx = None;
    }

    fn total_height(&self) -> i32 {
        let mut h = 10;
        for e in &self.entries {
            if e.divider_before {
                h += 7;
            }
            h += 28;
        }
        h
    }

    fn item_rect(&self, idx: usize) -> Rect {
        let mut y = self.y + 5;
        for (i, e) in self.entries.iter().enumerate() {
            if e.divider_before {
                y += 7;
            }
            if i == idx {
                return Rect::new(self.x + 5, y, self.w - 10, 26);
            }
            y += 28;
        }
        Rect::default()
    }

    pub fn interact(&mut self, ev: PointerEvent) -> (bool, Option<u32>) {
        if !self.open {
            return (false, None);
        }
        let panel = Rect::new(self.x, self.y, self.w, self.total_height());
        let (mx, my) = ev.coords();
        let mut new_hov = None;
        for i in 0..self.entries.len() {
            if self.item_rect(i).contains(mx, my) {
                new_hov = Some(i);
                break;
            }
        }
        self.hovered_idx = new_hov;

        match ev {
            PointerEvent::Down { .. } => {
                if !panel.contains(mx, my) {
                    self.close();
                    return (true, None);
                }
                if let Some(i) = new_hov {
                    let id = self.entries[i].id;
                    self.close();
                    return (true, Some(id));
                }
                (true, None)
            }
            PointerEvent::Move { .. } => (panel.contains(mx, my), None),
            PointerEvent::Up { .. } => (panel.contains(mx, my), None),
        }
    }

    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme) {
        if !self.open {
            return;
        }
        let panel = Rect::new(self.x, self.y, self.w, self.total_height());
        painter.draw_soft_shadow(panel, 10, 10, theme.shadow_focused);
        painter.draw_glass_rect(
            panel,
            10,
            theme.surface.with_alpha(248),
            theme.border.with_alpha(150),
            255,
            theme.is_light,
        );

        let mut y = self.y + 5;
        for (i, e) in self.entries.iter().enumerate() {
            if e.divider_before {
                painter.fill_rect(
                    Rect::new(self.x + 10, y + 3, self.w - 20, 1),
                    theme.border.with_alpha(95),
                );
                y += 7;
            }
            let r = Rect::new(self.x + 5, y, self.w - 10, 26);
            let hov = self.hovered_idx == Some(i);
            if hov {
                let bg = if e.danger {
                    theme.danger_red.with_alpha(210)
                } else {
                    theme.accent.with_alpha(if theme.is_light { 42 } else { 58 })
                };
                painter.fill_rounded_rect(r, 7, bg);
            }
            let fg = if hov && e.danger {
                Color::rgb(255, 255, 255)
            } else if e.danger {
                theme.danger_red
            } else {
                theme.text_primary
            };
            painter.draw_text(r.x + 10, r.y + 5, &e.label, fg, r.w - 16);
            y += 28;
        }
    }
}
