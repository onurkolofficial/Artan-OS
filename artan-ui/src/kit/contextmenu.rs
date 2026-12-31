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

/// Standard Artan UI context menu row height (`38px`).
pub const CONTEXT_MENU_ITEM_HEIGHT: i32 = 38;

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

/// Single item (or cascading side-opening submenu) inside an in-app [`ContextMenuState`].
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
    /// Optional cascading child entries; when non-empty, hovering opens a side flyout menu.
    pub submenu: Vec<MenuEntry>,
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
            submenu: Vec::new(),
        }
    }

    pub fn submenu(label: &str, children: Vec<MenuEntry>) -> Self {
        Self {
            id: 0,
            label: String::from(label),
            icon: None,
            shortcut: String::new(),
            danger: false,
            divider_before: false,
            checked: false,
            disabled: false,
            submenu: children,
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
            submenu: Vec::new(),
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

    pub fn with_submenu(mut self, children: Vec<MenuEntry>) -> Self {
        self.submenu = children;
        self
    }
}

/// Floating frosted right-click popup menu for Ring 3 Artan UI applications,
/// supporting cascading side-opening submenus (`>`).
#[derive(Debug, Clone, Default)]
pub struct ContextMenuState {
    pub open: bool,
    x: i32,
    y: i32,
    w: i32,
    win_w: i32,
    win_h: i32,
    entries: Vec<MenuEntry>,
    hovered_idx: Option<usize>,
    open_sub: Option<usize>,
    sub_rect: Rect,
    sub_hovered: Option<usize>,
}

impl ContextMenuState {
    pub const fn new() -> Self {
        Self {
            open: false,
            x: 0,
            y: 0,
            w: 176,
            win_w: 800,
            win_h: 600,
            entries: Vec::new(),
            hovered_idx: None,
            open_sub: None,
            sub_rect: Rect::new(0, 0, 0, 0),
            sub_hovered: None,
        }
    }

    fn calc_dims(entries: &[MenuEntry]) -> (i32, i32) {
        let mut max_w = 196i32;
        let mut h = 10i32;
        for e in entries {
            if e.divider_before {
                h += CONTEXT_MENU_SEP_HEIGHT;
            }
            h += CONTEXT_MENU_ITEM_HEIGHT;
            let ic_w = if e.icon.is_some() { 26 } else { 0 };
            let right_w = if !e.submenu.is_empty() {
                24
            } else if e.checked {
                24
            } else if e.shortcut.is_empty() {
                0
            } else {
                measure_text(&e.shortcut, 1) + 22
            };
            max_w = max_w.max(measure_text(&e.label, 1) + ic_w + right_w + 38);
        }
        (max_w.min(320), h)
    }

    fn item_rect_in(base: Rect, entries: &[MenuEntry], idx: usize) -> Rect {
        let mut y = base.y + 5;
        for (i, e) in entries.iter().enumerate() {
            if e.divider_before {
                y += CONTEXT_MENU_SEP_HEIGHT;
            }
            if i == idx {
                return Rect::new(base.x + 5, y + 2, base.w - 10, CONTEXT_MENU_ITEM_HEIGHT - 4);
            }
            y += CONTEXT_MENU_ITEM_HEIGHT;
        }
        Rect::default()
    }

    fn compute_sub_rect(&self, parent_idx: usize) -> Rect {
        let Some(parent) = self.entries.get(parent_idx) else {
            return Rect::default();
        };
        if parent.submenu.is_empty() {
            return Rect::default();
        }
        let (sw, sh) = Self::calc_dims(&parent.submenu);
        let panel = Rect::new(self.x, self.y, self.w, self.total_height());
        let anchor = Self::item_rect_in(panel, &self.entries, parent_idx);
        let right_x = panel.right() - 2;
        let sx = if right_x + sw <= self.win_w - 8 {
            right_x
        } else {
            (panel.x - sw + 2).max(8)
        };
        let sy = (anchor.y - 5).clamp(MENU_TOP_MARGIN, (self.win_h - sh - 8).max(MENU_TOP_MARGIN));
        Rect::new(sx, sy, sw, sh)
    }

    pub fn show(&mut self, x: i32, y: i32, win_w: i32, win_h: i32, entries: Vec<MenuEntry>) {
        if entries.is_empty() {
            self.open = false;
            return;
        }
        let (w, total_h) = Self::calc_dims(&entries);
        self.w = w;
        self.win_w = win_w;
        self.win_h = win_h;
        self.entries = entries;
        self.x = x.clamp(8, (win_w - self.w - 8).max(8));
        self.y = y.clamp(MENU_TOP_MARGIN, (win_h - total_h - 8).max(MENU_TOP_MARGIN));
        self.hovered_idx = None;
        self.open_sub = None;
        self.sub_rect = Rect::default();
        self.sub_hovered = None;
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
        self.open_sub = None;
        self.sub_rect = Rect::default();
        self.sub_hovered = None;
    }

    /// Handles keyboard navigation (`Up`/`Down`/`Left`/`Right`/`Enter`/`Esc`) while the menu is open.
    pub fn on_key(&mut self, ch: char) -> (bool, Option<u32>) {
        if !self.open || self.entries.is_empty() {
            return (false, None);
        }
        if ch == crate::keys::ESC {
            self.close();
            return (true, None);
        }
        if let Some(p_idx) = self.open_sub {
            let sub_len = self.entries.get(p_idx).map(|e| e.submenu.len()).unwrap_or(0);
            if sub_len > 0 {
                match ch {
                    crate::keys::LEFT => {
                        self.open_sub = None;
                        self.sub_hovered = None;
                        self.hovered_idx = Some(p_idx);
                        return (true, None);
                    }
                    crate::keys::DOWN => {
                        let start = self.sub_hovered.map(|i| (i + 1) % sub_len).unwrap_or(0);
                        for step in 0..sub_len {
                            let idx = (start + step) % sub_len;
                            if !self.entries[p_idx].submenu[idx].disabled {
                                self.sub_hovered = Some(idx);
                                return (true, None);
                            }
                        }
                        return (true, None);
                    }
                    crate::keys::UP => {
                        let start = self
                            .sub_hovered
                            .map(|i| if i == 0 { sub_len - 1 } else { i - 1 })
                            .unwrap_or(sub_len - 1);
                        for step in 0..sub_len {
                            let idx = (start + sub_len - step) % sub_len;
                            if !self.entries[p_idx].submenu[idx].disabled {
                                self.sub_hovered = Some(idx);
                                return (true, None);
                            }
                        }
                        return (true, None);
                    }
                    crate::keys::ENTER => {
                        if let Some(si) = self.sub_hovered {
                            if si < sub_len && !self.entries[p_idx].submenu[si].disabled {
                                let id = self.entries[p_idx].submenu[si].id;
                                self.close();
                                return (true, Some(id));
                            }
                        }
                        return (true, None);
                    }
                    _ => {}
                }
            }
        }

        let n = self.entries.len();
        match ch {
            crate::keys::DOWN => {
                let start = self.hovered_idx.map(|i| (i + 1) % n).unwrap_or(0);
                for step in 0..n {
                    let idx = (start + step) % n;
                    if !self.entries[idx].disabled {
                        self.hovered_idx = Some(idx);
                        self.open_sub = None;
                        self.sub_hovered = None;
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
                        self.open_sub = None;
                        self.sub_hovered = None;
                        return (true, None);
                    }
                }
                (true, None)
            }
            crate::keys::RIGHT => {
                if let Some(i) = self.hovered_idx {
                    if i < n && !self.entries[i].disabled && !self.entries[i].submenu.is_empty() {
                        self.open_sub = Some(i);
                        self.sub_rect = self.compute_sub_rect(i);
                        self.sub_hovered = self.entries[i].submenu.iter().position(|c| !c.disabled);
                        return (true, None);
                    }
                }
                (true, None)
            }
            crate::keys::ENTER => {
                if let Some(i) = self.hovered_idx {
                    if i < n && !self.entries[i].disabled {
                        if !self.entries[i].submenu.is_empty() {
                            self.open_sub = Some(i);
                            self.sub_rect = self.compute_sub_rect(i);
                            self.sub_hovered =
                                self.entries[i].submenu.iter().position(|c| !c.disabled);
                            return (true, None);
                        }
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
        Self::calc_dims(&self.entries).1
    }

    pub fn interact(&mut self, ev: PointerEvent) -> (bool, Option<u32>) {
        if !self.open {
            return (false, None);
        }
        let panel = Rect::new(self.x, self.y, self.w, self.total_height());
        let (mx, my) = ev.coords();
        let prev_hov = self.hovered_idx;
        let prev_sub = self.open_sub;
        let prev_sub_hov = self.sub_hovered;

        // 1. Check active cascading submenu first
        if let Some(p_idx) = self.open_sub {
            if self.sub_rect.w > 0 && self.sub_rect.contains(mx, my) {
                let mut hit_child = None;
                if let Some(parent) = self.entries.get(p_idx) {
                    for ci in 0..parent.submenu.len() {
                        if !parent.submenu[ci].disabled
                            && Self::item_rect_in(self.sub_rect, &parent.submenu, ci)
                                .contains(mx, my)
                        {
                            hit_child = Some(ci);
                            break;
                        }
                    }
                }
                self.hovered_idx = Some(p_idx);
                self.sub_hovered = hit_child;
                return match ev {
                    PointerEvent::Down { .. } => {
                        if let Some(ci) = hit_child {
                            let id = self.entries[p_idx].submenu[ci].id;
                            self.close();
                            (true, Some(id))
                        } else {
                            (true, None)
                        }
                    }
                    PointerEvent::Move { .. } | PointerEvent::Up { .. } => (true, None),
                };
            }
        }

        // 2. Check primary panel
        let in_primary = panel.contains(mx, my);
        let mut new_hov = None;
        if in_primary {
            self.sub_hovered = None;
            for i in 0..self.entries.len() {
                if !self.entries[i].disabled
                    && Self::item_rect_in(panel, &self.entries, i).contains(mx, my)
                {
                    new_hov = Some(i);
                    break;
                }
            }
            self.hovered_idx = new_hov;
            if let Some(i) = new_hov {
                if !self.entries[i].submenu.is_empty() {
                    if self.open_sub != Some(i) {
                        self.open_sub = Some(i);
                        self.sub_rect = self.compute_sub_rect(i);
                        self.sub_hovered = None;
                    }
                } else {
                    self.open_sub = None;
                    self.sub_rect = Rect::default();
                    self.sub_hovered = None;
                }
            }
        } else {
            self.hovered_idx = self.open_sub;
            self.sub_hovered = None;
        }

        match ev {
            PointerEvent::Down { .. } => {
                if !in_primary {
                    self.close();
                    return (true, None);
                }
                if let Some(i) = new_hov {
                    if !self.entries[i].submenu.is_empty() {
                        self.open_sub = Some(i);
                        self.sub_rect = self.compute_sub_rect(i);
                        return (true, None);
                    }
                    let id = self.entries[i].id;
                    self.close();
                    return (true, Some(id));
                }
                (true, None)
            }
            PointerEvent::Move { .. } => (
                in_primary
                    || prev_hov != self.hovered_idx
                    || prev_sub != self.open_sub
                    || prev_sub_hov != self.sub_hovered,
                None,
            ),
            PointerEvent::Up { .. } => (in_primary, None),
        }
    }

    fn draw_panel<P: UiPainter>(
        painter: &mut P,
        theme: &Theme,
        panel: Rect,
        entries: &[MenuEntry],
        hovered: Option<usize>,
        expanded_sub: Option<usize>,
    ) {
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

        let mut y = panel.y + 5;
        for (i, e) in entries.iter().enumerate() {
            if e.divider_before {
                painter.fill_rect(
                    Rect::new(panel.x + 12, y + CONTEXT_MENU_SEP_HEIGHT / 2, panel.w - 24, 1),
                    theme.border.with_alpha(95),
                );
                y += CONTEXT_MENU_SEP_HEIGHT;
            }
            let r = Rect::new(panel.x + 5, y + 2, panel.w - 10, CONTEXT_MENU_ITEM_HEIGHT - 4);
            let is_sub = !e.submenu.is_empty();
            let expanded = is_sub && expanded_sub == Some(i);
            let hov = !e.disabled && hovered == Some(i);

            if hov {
                let bg = if e.danger {
                    theme.danger_red.with_alpha(212)
                } else {
                    theme.accent.with_alpha(if theme.is_light { 42 } else { 56 })
                };
                painter.fill_rounded_rect(r, 9, bg);
            } else if expanded {
                painter.fill_rounded_rect(
                    r,
                    9,
                    theme.accent.with_alpha(if theme.is_light { 30 } else { 42 }),
                );
            }

            let fg = if e.disabled {
                theme.text_muted.with_alpha(115)
            } else if hov && e.danger {
                Color::rgb(255, 255, 255)
            } else if e.danger {
                theme.danger_red
            } else if expanded && theme.is_light {
                theme.text_primary.mix(theme.accent, 180)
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
                } else if expanded {
                    (theme.accent, 255)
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

            let right_reserve = if is_sub || e.checked {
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
                (r.right() - text_x - right_reserve - 8).max(24),
            );

            if is_sub {
                let cx = r.right() - 15;
                let cy_mid = r.y + r.h / 2;
                let chev = if expanded || (hov && theme.is_light) {
                    theme.accent
                } else {
                    theme.text_muted
                };
                for k in 0..4 {
                    painter.fill_rect(Rect::new(cx - 2 + k, cy_mid - 4 + k, 2, 2), chev);
                    painter.fill_rect(Rect::new(cx - 2 + k, cy_mid + 3 - k, 2, 2), chev);
                }
            } else if e.checked {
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

    pub fn draw<P: UiPainter>(&self, painter: &mut P, theme: &Theme) {
        if !self.open {
            return;
        }
        let panel = Rect::new(self.x, self.y, self.w, self.total_height());
        Self::draw_panel(
            painter,
            theme,
            panel,
            &self.entries,
            self.hovered_idx,
            self.open_sub,
        );
        if let Some(p_idx) = self.open_sub {
            if let Some(parent) = self.entries.get(p_idx) {
                if !parent.submenu.is_empty() && self.sub_rect.w > 0 {
                    Self::draw_panel(
                        painter,
                        theme,
                        self.sub_rect,
                        &parent.submenu,
                        self.sub_hovered,
                        None,
                    );
                }
            }
        }
    }
}
