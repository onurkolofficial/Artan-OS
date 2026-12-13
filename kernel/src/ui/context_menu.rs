//! # Artan UI Frosted-Glass Right-Click Context Menu (`kernel/src/ui/context_menu.rs`)
//!
//! Renders and hit-tests `Layer 4` floating frosted-glass context menus triggered
//! by right-clicking on the desktop workspace or shortcuts (Phase 8B).

use alloc::string::String;
use alloc::vec::Vec;

use crate::ui::compositor::Compositor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::icons::{self, IconId};
use crate::ui::lifecycle::DesktopAction;
use crate::ui::theme::{ArtanTheme, Rect};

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
    rect: Rect,
    items: Vec<ContextMenuItem>,
    hovered: Option<usize>,
}

impl ContextMenu {
    /// Creates a closed context menu.
    pub fn new() -> Self {
        Self {
            open: false,
            rect: Rect::new(0, 0, 0, 0),
            items: Vec::new(),
            hovered: None,
        }
    }

    #[inline]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    pub fn close(&mut self) -> bool {
        if self.open {
            self.open = false;
            self.hovered = None;
            true
        } else {
            false
        }
    }

    /// Opens the context menu anchored near `(mx, my)`, clamped safely within `(screen_w, screen_h)`.
    pub fn open_at(&mut self, mx: i32, my: i32, screen_w: i32, screen_h: i32, items: Vec<ContextMenuItem>) {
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
        let y = if my + h <= screen_h - 6 {
            my
        } else {
            (screen_h - h - 6).max(6)
        };

        self.rect = Rect::new(x, y, MENU_W, h);
        self.items = items;
        self.hovered = None;
        self.open = true;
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

    /// Tracks hovered menu row (`true` if redraw needed).
    pub fn on_mouse_move(&mut self, mx: i32, my: i32) -> bool {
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
        if found != self.hovered {
            self.hovered = found;
            return true;
        }
        false
    }

    /// Processes a left click while open.
    pub fn handle_click(&mut self, mx: i32, my: i32) -> ContextMenuClick {
        if !self.open {
            return ContextMenuClick::Outside;
        }
        if !self.rect.contains(mx, my) {
            self.open = false;
            self.hovered = None;
            return ContextMenuClick::Outside;
        }

        for i in 0..self.items.len() {
            if let Some(r) = self.item_rect(i) {
                if r.contains(mx, my) {
                    if let ContextMenuItem::Action { action, .. } = &self.items[i] {
                        let cmd = action.clone();
                        self.open = false;
                        self.hovered = None;
                        return ContextMenuClick::Command(cmd);
                    }
                }
            }
        }
        ContextMenuClick::ConsumedInside
    }

    /// Renders the frosted-glass popup menu (`Layer 4`).
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme) {
        if !self.open {
            return;
        }
        let r = self.rect;
        let fx = effects::config();
        let mut glass = GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
        glass.corner_radius = 12;
        comp.draw_soft_shadow(
            r.x,
            r.y,
            r.w,
            r.h,
            12,
            (fx.shadow_spread as i32).max(10),
            theme.shadow_focused,
        );
        comp.draw_glass_surface(r.x, r.y, r.w, r.h, glass);

        for (i, it) in self.items.iter().enumerate() {
            let Some(ir) = self.item_rect(i) else {
                continue;
            };
            match it {
                ContextMenuItem::Separator => {
                    comp.fill_rect_alpha(
                        ir.x + 8,
                        ir.y + SEP_H / 2,
                        ir.w - 16,
                        1,
                        theme.border_inactive,
                        115,
                    );
                }
                ContextMenuItem::Action { icon, label, .. } => {
                    let is_hov = self.hovered == Some(i);
                    if is_hov {
                        // Artan 1.0 translucent cyan glass hover pill + glowing cyan outline (`10-desktop-contextm.png`)
                        comp.fill_rounded_rect_alpha(
                            ir.x + 2,
                            ir.y + 1,
                            ir.w - 4,
                            ir.h - 2,
                            8,
                            theme.accent,
                            if theme.is_light() { 48 } else { 54 },
                        );
                        comp.stroke_rounded_rect_alpha(
                            ir.x + 2,
                            ir.y + 1,
                            ir.w - 4,
                            ir.h - 2,
                            8,
                            theme.accent,
                            220,
                        );
                    }
                    icons::draw_icon(comp, theme, *icon, ir.x + 10, ir.y + 7, 16, 255);
                    let fg = if is_hov && theme.is_light() {
                        theme.accent
                    } else {
                        theme.text_primary
                    };
                    comp.draw_text_clipped(ir.x + 34, ir.y + 7, label, fg, ir.w - 42);
                }
            }
        }
    }
}
