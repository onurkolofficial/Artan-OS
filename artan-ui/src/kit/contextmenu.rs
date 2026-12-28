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
use crate::icons::{draw_outline_icon, IconId};
use crate::painter::UiPainter;
use crate::runtime::measure_text;
use crate::state::PointerEvent;

/// Standard CSD header reserve so popup menus do not overlap top chrome.
const MENU_TOP_MARGIN: i32 = 42;

/// Standard Artan UI context menu row height (`40px`).
pub const CONTEXT_MENU_ITEM_HEIGHT: i32 = 40;

/// Standard Artan UI context menu divider height (`10px`).
pub const CONTEXT_MENU_SEP_HEIGHT: i32 = 10;

/// Visual row descriptor for [`draw_context_menu_animated`].
#[derive(Debug, Clone, Copy)]
pub enum ContextMenuRow<'a> {
    Action {
        icon: IconId,
        label: &'a str,
        checked: bool,
        disabled: bool,
    },
    Submenu {
        icon: IconId,
        label: &'a str,
        expanded: bool,
    },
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
            ContextMenuRow::Action { .. } | ContextMenuRow::Submenu { .. } => item_h,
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
            ContextMenuRow::Action {
                icon,
                label,
                checked,
                disabled,
            } => {
                if disabled {
                    draw_outline_icon(
                        painter,
                        icon,
                        ir.x + 12,
                        ir.y + (ir.h - 16) / 2,
                        16,
                        theme.text_muted,
                        modulate_alpha(115, op),
                    );
                    if op >= 72 {
                        let fg = theme
                            .text_muted
                            .mix(theme.surface, if theme.is_light { 90 } else { 80 });
                        let right_pad = if checked { 32 } else { 10 };
                        painter.draw_text(
                            ir.x + 38,
                            ir.y + (ir.h - 16) / 2,
                            label,
                            fg,
                            (ir.w - 38 - right_pad).max(0),
                        );
                    }
                } else {
                    let h_str = hover.strength(i, now_tick);
                    let base_ic = theme.text_primary.mix(theme.text_muted, 92);
                    let ic_col = if theme.is_light {
                        base_ic.mix(theme.accent, h_str)
                    } else {
                        base_ic.mix(theme.text_primary, h_str)
                    };
                    draw_outline_icon(painter, icon, ir.x + 12, ir.y + (ir.h - 16) / 2, 16, ic_col, op);
                    if op >= 72 {
                        let fg = if theme.is_light {
                            theme.text_primary.mix(theme.accent, h_str)
                        } else {
                            theme.text_primary
                        };
                        let right_pad = if checked { 32 } else { 10 };
                        painter.draw_text(
                            ir.x + 38,
                            ir.y + (ir.h - 16) / 2,
                            label,
                            fg,
                            (ir.w - 38 - right_pad).max(0),
                        );
                        if checked {
                            let cx = ir.right() - 16;
                            let cy_mid = ir.y + ir.h / 2;
                            let chk_c = theme.accent.with_alpha(op);
                            for k in 0..3 {
                                painter.fill_rect(Rect::new(cx - 4 + k, cy_mid + k, 2, 2), chk_c);
                            }
                            for k in 0..6 {
                                painter.fill_rect(Rect::new(cx - 1 + k, cy_mid + 2 - k, 2, 2), chk_c);
                            }
                        }
                    }
                }
            }
            ContextMenuRow::Submenu {
                icon,
                label,
                expanded,
            } => {
                if expanded {
                    let eff_a = modulate_alpha(if theme.is_light { 32 } else { 42 }, op);
                    painter.fill_rounded_rect(
                        Rect::new(ir.x + 2, ir.y + 1, ir.w - 4, ir.h - 2),
                        8,
                        theme.accent.with_alpha(eff_a),
                    );
                }
                let h_str = hover.strength(i, now_tick);
                let base_ic = theme.text_primary.mix(theme.text_muted, 92);
                let ic_col = if expanded {
                    theme.accent
                } else if theme.is_light {
                    base_ic.mix(theme.accent, h_str)
                } else {
                    base_ic.mix(theme.text_primary, h_str)
                };
                draw_outline_icon(painter, icon, ir.x + 12, ir.y + (ir.h - 16) / 2, 16, ic_col, op);
                if op >= 72 {
                    let fg = if expanded || (theme.is_light && h_str > 120) {
                        theme.text_primary.mix(theme.accent, if expanded { 180 } else { h_str })
                    } else {
                        theme.text_primary
                    };
                    painter.draw_text(
                        ir.x + 38,
                        ir.y + (ir.h - 16) / 2,
                        label,
                        fg,
                        (ir.w - 66).max(0),
                    );
                    let cx = ir.right() - 15;
                    let cy_mid = ir.y + ir.h / 2;
                    let chev = if expanded {
                        theme.accent.with_alpha(op)
                    } else {
                        theme.text_muted.with_alpha(op)
                    };
                    for k in 0..4 {
                        painter.fill_rect(Rect::new(cx - 2 + k, cy_mid - 4 + k, 2, 2), chev);
                        painter.fill_rect(Rect::new(cx - 2 + k, cy_mid + 3 - k, 2, 2), chev);
                    }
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
    pub icon: Option<IconId>,
    pub shortcut: String,
    pub danger: bool,
    pub divider_before: bool,
    pub checked: bool,
    pub disabled: bool,
}

impl MenuEntry {
    pub fn item(id: u32, label: &str) -> Self {
        Self {
            id,
            label: String::from(label),
            icon: None,
            shortcut: String::new(),
            danger: false,
            divider_before: false,
            checked: false,
            disabled: false,
        }
    }

    pub fn danger(id: u32, label: &str) -> Self {
        Self {
            id,
            label: String::from(label),
            icon: Some(IconId::Trash),
            shortcut: String::new(),
            danger: true,
            divider_before: true,
            checked: false,
            disabled: false,
        }
    }

    pub fn with_icon(mut self, icon: IconId) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn with_shortcut(mut self, shortcut: &str) -> Self {
        self.shortcut = String::from(shortcut);
        self
    }

    pub fn with_divider(mut self) -> Self {
        self.divider_before = true;
        self
    }

    pub fn with_checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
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
        let mut max_w = 196i32;
        for e in &entries {
            let ic_w = if e.icon.is_some() { 26 } else { 0 };
            let chk_w = if e.checked { 24 } else { 0 };
            let sc_w = if e.shortcut.is_empty() {
                0
            } else {
                measure_text(&e.shortcut, 1) + 22
            };
            max_w = max_w.max(measure_text(&e.label, 1) + ic_w + sc_w + chk_w + 38);
        }
        self.w = max_w.min(320);
        self.entries = entries;
        let total_h = self.total_height();
        self.x = x.clamp(8, (win_w - self.w - 8).max(8));
        self.y = y.clamp(MENU_TOP_MARGIN, (win_h - total_h - 8).max(MENU_TOP_MARGIN));
        self.hovered_idx = None;
        self.open = true;
    }

    /// Opens a dropdown menu right-aligned to `right_x` directly below `top_y`.
    pub fn show_anchored_right(
        &mut self,
        right_x: i32,
        top_y: i32,
        win_w: i32,
        win_h: i32,
        entries: Vec<MenuEntry>,
    ) {
        self.show(right_x, top_y, win_w, win_h, entries);
        if self.open {
            self.x = (right_x - self.w).clamp(8, (win_w - self.w - 8).max(8));
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.hovered_idx = None;
    }

    /// Handles keyboard navigation (`Up`/`Down`/`Enter`/`Esc`) while the context menu is open.
    pub fn on_key(&mut self, ch: char) -> (bool, Option<u32>) {
        if !self.open || self.entries.is_empty() {
            return (false, None);
        }
        let n = self.entries.len();
        match ch {
            crate::keys::ESC => {
                self.close();
                (true, None)
            }
            crate::keys::DOWN => {
                let start = self.hovered_idx.map(|i| (i + 1) % n).unwrap_or(0);
                for step in 0..n {
                    let idx = (start + step) % n;
                    if !self.entries[idx].disabled {
                        self.hovered_idx = Some(idx);
                        return (true, None);
                    }
                }
                (true, None)
            }
            crate::keys::UP => {
                let start = self
                    .hovered_idx
                    .map(|i| if i == 0 { n - 1 } else { i - 1 })
                    .unwrap_or(n - 1);
                for step in 0..n {
                    let idx = (start + n - step) % n;
                    if !self.entries[idx].disabled {
                        self.hovered_idx = Some(idx);
                        return (true, None);
                    }
                }
                (true, None)
            }
            crate::keys::ENTER => {
                if let Some(i) = self.hovered_idx {
                    if i < n && !self.entries[i].disabled {
                        let id = self.entries[i].id;
                        self.close();
                        return (true, Some(id));
                    }
                }
                (true, None)
            }
            _ => (false, None),
        }
    }

    fn total_height(&self) -> i32 {
        let mut h = 10;
        for e in &self.entries {
            if e.divider_before {
                h += CONTEXT_MENU_SEP_HEIGHT;
            }
            h += CONTEXT_MENU_ITEM_HEIGHT;
        }
        h
    }

    fn item_rect(&self, idx: usize) -> Rect {
        let mut y = self.y + 5;
        for (i, e) in self.entries.iter().enumerate() {
            if e.divider_before {
                y += CONTEXT_MENU_SEP_HEIGHT;
            }
            if i == idx {
                return Rect::new(self.x + 5, y + 2, self.w - 10, CONTEXT_MENU_ITEM_HEIGHT - 4);
            }
            y += CONTEXT_MENU_ITEM_HEIGHT;
        }
        Rect::default()
    }

    pub fn interact(&mut self, ev: PointerEvent) -> (bool, Option<u32>) {
        if !self.open {
            return (false, None);
        }
        let panel = Rect::new(self.x, self.y, self.w, self.total_height());
        let (mx, my) = ev.coords();
        let prev_hov = self.hovered_idx;
        let mut new_hov = None;
        for i in 0..self.entries.len() {
            if !self.entries[i].disabled && self.item_rect(i).contains(mx, my) {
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
            PointerEvent::Move { .. } => (panel.contains(mx, my) || prev_hov != self.hovered_idx, None),
            PointerEvent::Up { .. } => (panel.contains(mx, my), None),
        }
    }

    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme) {
        if !self.open {
            return;
        }
        let panel = Rect::new(self.x, self.y, self.w, self.total_height());
        let menu_alpha = if theme.is_light {
            theme.launcher_alpha.saturating_add(12).min(255)
        } else {
            theme.launcher_alpha
        };
        painter.draw_soft_shadow(panel, 10, 10, theme.shadow_focused);
        painter.draw_glass_rect(
            panel,
            10,
            theme.surface.with_alpha(menu_alpha),
            theme.border.with_alpha(150),
            255,
            theme.is_light,
        );

        let mut y = self.y + 5;
        for (i, e) in self.entries.iter().enumerate() {
            if e.divider_before {
                painter.fill_rect(
                    Rect::new(self.x + 12, y + CONTEXT_MENU_SEP_HEIGHT / 2, self.w - 24, 1),
                    theme.border.with_alpha(95),
                );
                y += CONTEXT_MENU_SEP_HEIGHT;
            }
            let r = Rect::new(self.x + 5, y + 2, self.w - 10, CONTEXT_MENU_ITEM_HEIGHT - 4);
            let hov = !e.disabled && self.hovered_idx == Some(i);
            if hov {
                let bg = if e.danger {
                    theme.danger_red.with_alpha(212)
                } else {
                    theme.accent.with_alpha(if theme.is_light { 42 } else { 56 })
                };
                painter.fill_rounded_rect(r, 10, bg);
            }
            let fg = if e.disabled {
                theme.text_muted.with_alpha(115)
            } else if hov && e.danger {
                Color::rgb(255, 255, 255)
            } else if e.danger {
                theme.danger_red
            } else {
                theme.text_primary
            };
            let text_x = if let Some(ic) = e.icon {
                let (ic_col, ic_alpha) = if e.disabled {
                    (theme.text_muted, 115)
                } else if hov && e.danger {
                    (Color::rgb(255, 255, 255), 255)
                } else if e.danger {
                    (theme.danger_red, 255)
                } else if hov {
                    (if theme.is_light { theme.accent } else { theme.text_primary }, 255)
                } else {
                    (theme.text_primary.mix(theme.text_muted, 92), 255)
                };
                draw_outline_icon(painter, ic, r.x + 12, r.y + (r.h - 16) / 2, 16, ic_col, ic_alpha);
                r.x + 38
            } else {
                r.x + 14
            };
            let sc_reserve = if e.checked {
                26
            } else if e.shortcut.is_empty() {
                0
            } else {
                measure_text(&e.shortcut, 1) + 18
            };
            painter.draw_text(
                text_x,
                r.y + (r.h - 16) / 2,
                &e.label,
                fg,
                (r.right() - text_x - sc_reserve - 8).max(24),
            );
            if e.checked {
                let cx = r.right() - 16;
                let cy_mid = r.y + r.h / 2;
                let chk_c = if e.disabled {
                    theme.text_muted.with_alpha(115)
                } else {
                    theme.accent
                };
                for k in 0..3 {
                    painter.fill_rect(Rect::new(cx - 4 + k, cy_mid + k, 2, 2), chk_c);
                }
                for k in 0..6 {
                    painter.fill_rect(Rect::new(cx - 1 + k, cy_mid + 2 - k, 2, 2), chk_c);
                }
            } else if !e.shortcut.is_empty() {
                painter.draw_text_right(
                    r,
                    &e.shortcut,
                    if e.disabled {
                        theme.text_muted.with_alpha(95)
                    } else if hov && e.danger {
                        Color::rgba(255, 255, 255, 210)
                    } else {
                        theme.text_muted
                    },
                    1,
                    12,
                );
            }
            y += CONTEXT_MENU_ITEM_HEIGHT;
        }
    }
}
