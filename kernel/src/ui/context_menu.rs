//! # Artan UI Frosted-Glass Right-Click Context Menu (`kernel/src/ui/context_menu.rs`)
//!
//! Renders and hit-tests `Layer 4` floating frosted-glass context menus triggered
//! by right-clicking on the desktop workspace or shortcuts (Phase 8B).

use alloc::string::String;
use alloc::vec::Vec;

use artan_ui::ContextMenuRow;

use crate::ui::animation::{Easing, HoverTransition, RectTween, ScalarTween};
use crate::ui::bridge::{to_ui_rect, to_ui_theme, KernelPainter};
use crate::ui::compositor::Compositor;
use crate::ui::icons::IconId;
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
    NewDesktopFolder,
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

    /// Renders the frosted-glass popup menu (`Layer 4`) via unified [`artan_ui::draw_context_menu_animated`].
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, now_tick: u64) {
        if self.items.is_empty() {
            return;
        }
        let rows: Vec<ContextMenuRow<'_>> = self
            .items
            .iter()
            .map(|it| match it {
                ContextMenuItem::Separator => ContextMenuRow::Separator,
                ContextMenuItem::Action { icon, label, .. } => ContextMenuRow::Action {
                    icon: *icon,
                    label: label.as_str(),
                },
            })
            .collect();
        let pill_rect = to_ui_rect(self.hover_pill.value(now_tick));
        let pill_tween = artan_ui::RectTween::settled(pill_rect);
        let ui_theme = to_ui_theme(theme);
        let mut painter = KernelPainter(comp);
        artan_ui::draw_context_menu_animated(
            &mut painter,
            &ui_theme,
            to_ui_rect(self.rect),
            self.opened_upward,
            &self.reveal,
            &self.hover,
            &pill_tween,
            &self.hover_pill_alpha,
            self.hover_pill_active,
            &rows,
            ITEM_H,
            SEP_H,
            now_tick,
        );
    }
}
