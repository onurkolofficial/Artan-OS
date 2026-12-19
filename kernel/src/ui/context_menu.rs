//! # Artan UI Frosted-Glass Right-Click Context Menu (`kernel/src/ui/context_menu.rs`)
//!
//! Renders and hit-tests `Layer 4` floating frosted-glass context menus triggered
//! by right-clicking on the desktop workspace or shortcuts (Phase 8B).

use alloc::string::String;
use alloc::vec::Vec;

use crate::ui::animation::{
    blend_rgb_u8, modulate_alpha, Easing, HoverTransition, RectTween, ScalarTween,
};
use crate::ui::compositor::Compositor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::icons::{self, IconId};
use crate::ui::lifecycle::{DesktopAction, WindowId};
use crate::ui::theme::{ArtanTheme, Rect};
use crate::ui::window::SnapZone;

const MENU_W: i32 = 244;
const ITEM_H: i32 = 30;
const SEP_H: i32 = 10;

/// Single item or horizontal divider inside a [`ContextMenu`].
#[derive(Clone)]
pub enum ContextMenuItem {
    Action {
        icon: IconId,
        label: String,
        action: ContextMenuCommand,
    },
    Separator,
}

/// High-level command produced when the user clicks a [`ContextMenu`] row.
#[derive(Clone)]
pub enum ContextMenuCommand {
    Desktop(DesktopAction),
    OpenSelectedShortcuts,
    ResetDesktopShortcuts,
    ToggleTheme,
    ToggleFloatingPanel,
    ShowAboutDialog,
    WindowSnap(WindowId, SnapZone),
    WindowRestore(WindowId),
    WindowToggleOnTop(WindowId),
    WindowMoveWorkspace(WindowId, u8),
    WindowClose(WindowId),
}

/// Click dispatch outcome for [`ContextMenu`].
pub enum ContextMenuClick {
    Outside,
    ConsumedInside,
    Command(ContextMenuCommand),
}

/// Floating frosted-glass right-click context menu (`Layer 4`).
pub struct ContextMenu {
    open: bool,
    opened_upward: bool,
    rect: Rect,
    items: Vec<ContextMenuItem>,
    reveal: ScalarTween,
    hover: HoverTransition<usize>,
    hover_pill: RectTween,
    hover_pill_alpha: ScalarTween,
    hover_pill_active: bool,
}

impl ContextMenu {
    /// Creates a closed context menu.
    pub fn new() -> Self {
        Self {
            open: false,
            opened_upward: false,
            rect: Rect::new(0, 0, 0, 0),
            items: Vec::new(),
            reveal: ScalarTween::settled(0),
            hover: HoverTransition::new(7, 10),
            hover_pill: RectTween::settled(Rect::new(0, 0, 0, 0)),
            hover_pill_alpha: ScalarTween::settled(0),
            hover_pill_active: false,
        }
    }

    #[inline]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    #[inline]
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.reveal.is_active(now_tick)
            || self.hover.is_active(now_tick)
            || self.hover_pill.is_active(now_tick)
            || self.hover_pill_alpha.is_active(now_tick)
    }

    pub fn close(&mut self, now_tick: u64) -> bool {
        if self.open {
            self.open = false;
            let _ = self.hover.clear(now_tick);
            self.hover_pill_alpha
                .retarget(0, now_tick, 7, Easing::CubicOut);
            self.reveal.retarget(0, now_tick, 8, Easing::CubicIn);
            true
        } else {
            false
        }
    }

    /// Opens the context menu anchored near `(mx, my)`, clamped safely within `(screen_w, screen_h)`.
    pub fn open_at(
        &mut self,
        mx: i32,
        my: i32,
        screen_w: i32,
        screen_h: i32,
        items: Vec<ContextMenuItem>,
        now_tick: u64,
    ) {
        let mut h = 10;
        for it in &items {
            h += match it {
                ContextMenuItem::Action { .. } => ITEM_H,
                ContextMenuItem::Separator => SEP_H,
            };
        }
        let x = if mx + MENU_W <= screen_w - 6 {
            mx
        } else {
            (screen_w - MENU_W - 6).max(6)
        };
        let opened_upward = my + h > screen_h - 6;
        let y = if !opened_upward {
            my
        } else {
            (screen_h - h - 6).max(6)
        };

        self.rect = Rect::new(x, y, MENU_W, h);
        self.opened_upward = opened_upward;
        self.items = items;
        self.hover.snap_clear();
        self.hover_pill_active = false;
        self.hover_pill_alpha = ScalarTween::settled(0);
        self.open = true;
        self.reveal = ScalarTween::animate(0, 255, now_tick, 12, Easing::CubicOut);
    }

    fn item_rect(&self, target_idx: usize) -> Option<Rect> {
        let mut cy = self.rect.y + 5;
        for (i, it) in self.items.iter().enumerate() {
            let h = match it {
                ContextMenuItem::Action { .. } => ITEM_H,
                ContextMenuItem::Separator => SEP_H,
            };
            if i == target_idx {
                return Some(Rect::new(self.rect.x + 5, cy, self.rect.w - 10, h));
            }
            cy += h;
        }
        None
    }

    /// Tracks hovered menu row (`true` if redraw needed) with smooth gliding highlight pill.
    pub fn on_mouse_move(&mut self, mx: i32, my: i32, now_tick: u64) -> bool {
        if !self.open {
            return false;
        }
        let mut found = None;
        for (i, it) in self.items.iter().enumerate() {
            if matches!(it, ContextMenuItem::Action { .. }) {
                if let Some(r) = self.item_rect(i) {
                    if r.contains(mx, my) {
                        found = Some(i);
                        break;
                    }
                }
            }
        }
        if self.hover.set(found, now_tick) {
            if let Some(idx) = found {
                if let Some(ir) = self.item_rect(idx) {
                    let target_pill = Rect::new(ir.x + 2, ir.y + 1, ir.w - 4, ir.h - 2);
                    if self.hover_pill_active && self.hover_pill_alpha.value(now_tick) > 12 {
                        self.hover_pill
                            .retarget(target_pill, now_tick, 9, Easing::CubicOut);
                    } else {
                        self.hover_pill.snap(target_pill);
                    }
                    self.hover_pill_active = true;
                    self.hover_pill_alpha
                        .retarget(255, now_tick, 8, Easing::CubicOut);
                }
            } else {
                self.hover_pill_alpha
                    .retarget(0, now_tick, 9, Easing::CubicOut);
            }
            return true;
        }
        false
    }

    /// Processes a left click while open.
    pub fn handle_click(&mut self, mx: i32, my: i32, now_tick: u64) -> ContextMenuClick {
        if !self.open {
            return ContextMenuClick::Outside;
        }
        if !self.rect.contains(mx, my) {
            let _ = self.close(now_tick);
            return ContextMenuClick::Outside;
        }

        for i in 0..self.items.len() {
            if let Some(r) = self.item_rect(i) {
                if r.contains(mx, my) {
                    if let ContextMenuItem::Action { action, .. } = &self.items[i] {
                        let cmd = action.clone();
                        let _ = self.close(now_tick);
                        return ContextMenuClick::Command(cmd);
                    }
                }
            }
        }
        ContextMenuClick::ConsumedInside
    }

    /// Renders the frosted-glass popup menu (`Layer 4`) with smooth unfold, fade, and gliding row pill.
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, now_tick: u64) {
        let op_i32 = self.reveal.value(now_tick).clamp(0, 255);
        if op_i32 <= 4 || self.items.is_empty() {
            return;
        }
        let op = op_i32 as u8;
        let base = self.rect;
        let slide_px = ((255 - op_i32) * 8) / 255;
        let anim_h = ((base.h * (82 + (18 * op_i32) / 255)) / 100)
            .max(24)
            .min(base.h);
        let anim_y = if self.opened_upward {
            base.bottom() - anim_h + slide_px
        } else {
            base.y - slide_px
        };
        let r = Rect::new(base.x, anim_y, base.w, anim_h);
        let item_dy = if self.opened_upward {
            r.bottom() - base.bottom()
        } else {
            r.y - base.y
        };

        let fx = effects::config();
        let mut glass =
            GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
        glass.corner_radius = 12;
        glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
        glass.border_alpha = modulate_alpha(glass.border_alpha, op);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);
        comp.draw_soft_shadow(
            r.x,
            r.y,
            r.w,
            r.h,
            12,
            (fx.shadow_spread as i32).max(10),
            modulate_alpha(theme.shadow_focused, op),
        );
        comp.draw_glass_surface(r.x, r.y, r.w, r.h, glass);

        comp.set_clip(Some(r.inset(1, 2)));

        // Gliding row hover pill drawn underneath row icons/text
        let pill_op = self.hover_pill_alpha.value(now_tick).clamp(0, 255) as u8;
        if self.hover_pill_active && pill_op > 4 {
            let pr = self.hover_pill.value(now_tick);
            let base_hov_a = if theme.is_light() { 46 } else { 54 };
            let eff_a = modulate_alpha(modulate_alpha(base_hov_a, pill_op), op);
            if eff_a > 0 {
                comp.fill_rounded_rect_alpha(
                    pr.x,
                    pr.y + item_dy,
                    pr.w,
                    pr.h,
                    8,
                    theme.accent,
                    eff_a,
                );
            }
        }

        for (i, it) in self.items.iter().enumerate() {
            let Some(raw_ir) = self.item_rect(i) else {
                continue;
            };
            let ir = Rect::new(raw_ir.x, raw_ir.y + item_dy, raw_ir.w, raw_ir.h);
            match it {
                ContextMenuItem::Separator => {
                    comp.fill_rect_alpha(
                        ir.x + 8,
                        ir.y + SEP_H / 2,
                        ir.w - 16,
                        1,
                        theme.border_inactive,
                        modulate_alpha(115, op),
                    );
                }
                ContextMenuItem::Action { icon, label, .. } => {
                    let h_str = self.hover.strength(i, now_tick);
                    icons::draw_icon(comp, theme, *icon, ir.x + 10, ir.y + 7, 16, op);
                    if op >= 72 {
                        let fg = if theme.is_light() {
                            blend_rgb_u8(theme.text_primary, theme.accent, h_str)
                        } else {
                            theme.text_primary
                        };
                        comp.draw_text_clipped(ir.x + 34, ir.y + 7, label, fg, ir.w - 42);
                    }
                }
            }
        }
        comp.set_clip(None);
    }
}
