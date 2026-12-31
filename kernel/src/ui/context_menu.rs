//! # Artan UI Frosted-Glass Right-Click Context Menu (`kernel/src/ui/context_menu.rs`)
//!
//! Renders and hit-tests `Layer 4` floating frosted-glass context menus (`38px` rows)
//! with cascading hover submenus (`>`) and active-option checkmarks.

use alloc::string::String;
use alloc::vec::Vec;

use artan_ui::ContextMenuRow;

use crate::ui::animation::{Easing, HoverTransition, RectTween, ScalarTween};
use crate::ui::bridge::{to_ui_rect, to_ui_theme, KernelPainter};
use crate::ui::compositor::Compositor;
use crate::ui::icons::IconId;
use crate::ui::lifecycle::{DesktopAction, WindowId};
use crate::ui::theme::{ArtanTheme, Rect, ThemeMode};
use crate::ui::window::SnapZone;

const MENU_W: i32 = 252;
const SUB_MENU_W: i32 = 216;
const ITEM_H: i32 = artan_ui::CONTEXT_MENU_ITEM_HEIGHT;
const SEP_H: i32 = artan_ui::CONTEXT_MENU_SEP_HEIGHT;

/// Single item, cascading submenu, or horizontal divider inside a [`ContextMenu`].
#[derive(Clone)]
pub enum ContextMenuItem {
    Action {
        icon: IconId,
        label: String,
        action: ContextMenuCommand,
        checked: bool,
        disabled: bool,
    },
    Submenu {
        icon: IconId,
        label: String,
        children: Vec<ContextMenuItem>,
    },
    Separator,
}

impl ContextMenuItem {
    pub fn action(icon: IconId, label: String, action: ContextMenuCommand) -> Self {
        Self::Action {
            icon,
            label,
            action,
            checked: false,
            disabled: false,
        }
    }

    pub fn action_checked(
        icon: IconId,
        label: String,
        action: ContextMenuCommand,
        checked: bool,
    ) -> Self {
        Self::Action {
            icon,
            label,
            action,
            checked,
            disabled: false,
        }
    }

    pub fn with_disabled(mut self, is_disabled: bool) -> Self {
        if let Self::Action { ref mut disabled, .. } = self {
            *disabled = is_disabled;
        }
        self
    }
}

/// High-level command produced when the user clicks a [`ContextMenu`] row.
#[allow(dead_code)]
#[derive(Clone)]
pub enum ContextMenuCommand {
    Desktop(DesktopAction),
    OpenSelectedShortcuts,
    DesktopOpenWithSelected,
    DesktopEditSelected,
    RunSelectedAsAdmin,
    DesktopCutSelected,
    DesktopCopySelected,
    DesktopRenameSelected,
    DesktopDeleteSelected,
    DesktopPropertiesSelected,
    NewDesktopFolder,
    NewDesktopTextFile,
    DesktopRefresh,
    DesktopPaste,
    SetDesktopIconSize(u8),
    SetThemeMode(ThemeMode),
    OpenTerminalAtDesktop,
    ResetDesktopShortcuts,
    ToggleTheme,
    ToggleFloatingPanel,
    PanelSetMode(crate::ui::panel::PanelMode),
    PanelToggleDockMode,
    DockLaunch(String),
    DockTogglePin { app_id: String, pinned: bool },
    DockToggleWindow(WindowId),
    DockCloseWindows(Vec<WindowId>),
    LauncherOpen(String),
    LaunchAppWithArgs { app_path: String, args: String },
    LauncherRunAsAdmin { path: String, name: String },
    LauncherProperties(String),
    LauncherUninstall { app_id: String, name: String },
    LauncherPower(DesktopAction),
    ShowAboutDialog,
    WindowSnap(WindowId, SnapZone),
    WindowRestore(WindowId),
    WindowToggleFullscreen(WindowId),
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

/// Floating frosted-glass right-click context menu (`Layer 4`) with cascading submenus.
pub struct ContextMenu {
    open: bool,
    opened_upward: bool,
    screen_w: i32,
    screen_h: i32,
    rect: Rect,
    items: Vec<ContextMenuItem>,
    reveal: ScalarTween,
    hover: HoverTransition<usize>,
    hover_pill: RectTween,
    hover_pill_alpha: ScalarTween,
    hover_pill_active: bool,
    // Cascading submenu state
    open_sub: Option<usize>,
    sub_rect: Rect,
    sub_reveal: ScalarTween,
    sub_hover: HoverTransition<usize>,
    sub_hover_pill: RectTween,
    sub_hover_pill_alpha: ScalarTween,
    sub_hover_pill_active: bool,
}

impl ContextMenu {
    /// Creates a closed context menu.
    pub fn new() -> Self {
        Self {
            open: false,
            opened_upward: false,
            screen_w: 1280,
            screen_h: 720,
            rect: Rect::new(0, 0, 0, 0),
            items: Vec::new(),
            reveal: ScalarTween::settled(0),
            hover: HoverTransition::new(7, 10),
            hover_pill: RectTween::settled(Rect::new(0, 0, 0, 0)),
            hover_pill_alpha: ScalarTween::settled(0),
            hover_pill_active: false,
            open_sub: None,
            sub_rect: Rect::new(0, 0, 0, 0),
            sub_reveal: ScalarTween::settled(0),
            sub_hover: HoverTransition::new(7, 10),
            sub_hover_pill: RectTween::settled(Rect::new(0, 0, 0, 0)),
            sub_hover_pill_alpha: ScalarTween::settled(0),
            sub_hover_pill_active: false,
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
            || self.sub_reveal.is_active(now_tick)
            || self.sub_hover.is_active(now_tick)
            || self.sub_hover_pill.is_active(now_tick)
            || self.sub_hover_pill_alpha.is_active(now_tick)
    }

    pub fn close(&mut self, now_tick: u64) -> bool {
        if self.open {
            self.open = false;
            self.open_sub = None;
            let _ = self.hover.clear(now_tick);
            let _ = self.sub_hover.clear(now_tick);
            self.hover_pill_alpha
                .retarget(0, now_tick, 7, Easing::CubicOut);
            self.sub_hover_pill_alpha
                .retarget(0, now_tick, 6, Easing::CubicOut);
            self.reveal.retarget(0, now_tick, 8, Easing::CubicIn);
            self.sub_reveal.retarget(0, now_tick, 6, Easing::CubicIn);
            true
        } else {
            false
        }
    }

    fn calc_height(items: &[ContextMenuItem]) -> i32 {
        let mut h = 10;
        for it in items {
            h += match it {
                ContextMenuItem::Action { .. } | ContextMenuItem::Submenu { .. } => ITEM_H,
                ContextMenuItem::Separator => SEP_H,
            };
        }
        h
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
        let h = Self::calc_height(&items);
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

        self.screen_w = screen_w;
        self.screen_h = screen_h;
        self.rect = Rect::new(x, y, MENU_W, h);
        self.opened_upward = opened_upward;
        self.items = items;
        self.hover.snap_clear();
        self.hover_pill_active = false;
        self.hover_pill_alpha = ScalarTween::settled(0);
        self.open_sub = None;
        self.sub_hover.snap_clear();
        self.sub_hover_pill_active = false;
        self.sub_hover_pill_alpha = ScalarTween::settled(0);
        self.sub_reveal = ScalarTween::settled(0);
        self.open = true;
        self.reveal = ScalarTween::animate(0, 255, now_tick, 12, Easing::CubicOut);
    }

    /// Opens the context menu upward, right-aligned to `right_x` and sitting cleanly above `bottom_y`.
    pub fn open_above_anchor(
        &mut self,
        right_x: i32,
        bottom_y: i32,
        screen_w: i32,
        screen_h: i32,
        items: Vec<ContextMenuItem>,
        now_tick: u64,
    ) {
        let h = Self::calc_height(&items);
        let x = (right_x - MENU_W).clamp(6, (screen_w - MENU_W - 6).max(6));
        let y = (bottom_y - h).clamp(6, (screen_h - h - 6).max(6));

        self.screen_w = screen_w;
        self.screen_h = screen_h;
        self.rect = Rect::new(x, y, MENU_W, h);
        self.opened_upward = true;
        self.items = items;
        self.hover.snap_clear();
        self.hover_pill_active = false;
        self.hover_pill_alpha = ScalarTween::settled(0);
        self.open_sub = None;
        self.sub_hover.snap_clear();
        self.sub_hover_pill_active = false;
        self.sub_hover_pill_alpha = ScalarTween::settled(0);
        self.sub_reveal = ScalarTween::settled(0);
        self.open = true;
        self.reveal = ScalarTween::animate(0, 255, now_tick, 12, Easing::CubicOut);
    }

    fn item_rect_in(base: Rect, items: &[ContextMenuItem], target_idx: usize) -> Option<Rect> {
        let mut cy = base.y + 5;
        for (i, it) in items.iter().enumerate() {
            let h = match it {
                ContextMenuItem::Action { .. } | ContextMenuItem::Submenu { .. } => ITEM_H,
                ContextMenuItem::Separator => SEP_H,
            };
            if i == target_idx {
                return Some(Rect::new(base.x + 5, cy, base.w - 10, h));
            }
            cy += h;
        }
        None
    }

    fn open_submenu_for(&mut self, parent_idx: usize, now_tick: u64) {
        let Some(ContextMenuItem::Submenu { children, .. }) = self.items.get(parent_idx) else {
            return;
        };
        let Some(anchor) = Self::item_rect_in(self.rect, &self.items, parent_idx) else {
            return;
        };
        let sub_h = Self::calc_height(children);
        let right_x = self.rect.right() - 2;
        let sub_x = if right_x + SUB_MENU_W <= self.screen_w - 6 {
            right_x
        } else {
            (self.rect.x - SUB_MENU_W + 2).max(6)
        };
        let sub_y = (anchor.y - 5).clamp(6, (self.screen_h - sub_h - 6).max(6));
        self.sub_rect = Rect::new(sub_x, sub_y, SUB_MENU_W, sub_h);
        if self.open_sub != Some(parent_idx) {
            self.open_sub = Some(parent_idx);
            self.sub_hover.snap_clear();
            self.sub_hover_pill_active = false;
            self.sub_hover_pill_alpha = ScalarTween::settled(0);
            self.sub_reveal = ScalarTween::animate(0, 255, now_tick, 9, Easing::CubicOut);
        }
    }

    /// Tracks hovered menu row and cascading submenu (`true` if redraw needed).
    pub fn on_mouse_move(&mut self, mx: i32, my: i32, now_tick: u64) -> bool {
        if !self.open {
            return false;
        }
        let mut dirty = false;

        // 1. Check active cascading submenu first.
        if let Some(sub_parent) = self.open_sub {
            if self.sub_rect.contains(mx, my) {
                let mut found_sub = None;
                if let Some(ContextMenuItem::Submenu { children, .. }) = self.items.get(sub_parent) {
                    for (i, ch) in children.iter().enumerate() {
                        if matches!(ch, ContextMenuItem::Action { disabled: false, .. }) {
                            if let Some(r) = Self::item_rect_in(self.sub_rect, children, i) {
                                if r.contains(mx, my) {
                                    found_sub = Some(i);
                                    break;
                                }
                            }
                        }
                    }
                    if self.sub_hover.set(found_sub, now_tick) {
                        if let Some(idx) = found_sub {
                            if let Some(ir) = Self::item_rect_in(self.sub_rect, children, idx) {
                                let target_pill =
                                    Rect::new(ir.x + 2, ir.y + 1, ir.w - 4, ir.h - 2);
                                if self.sub_hover_pill_active
                                    && self.sub_hover_pill_alpha.value(now_tick) > 12
                                {
                                    self.sub_hover_pill.retarget(
                                        target_pill,
                                        now_tick,
                                        8,
                                        Easing::CubicOut,
                                    );
                                } else {
                                    self.sub_hover_pill.snap(target_pill);
                                }
                                self.sub_hover_pill_active = true;
                                self.sub_hover_pill_alpha.retarget(
                                    255,
                                    now_tick,
                                    7,
                                    Easing::CubicOut,
                                );
                            }
                        } else {
                            self.sub_hover_pill_alpha
                                .retarget(0, now_tick, 8, Easing::CubicOut);
                        }
                        dirty = true;
                    }
                }
                return dirty;
            } else if self.sub_hover.set(None, now_tick) {
                self.sub_hover_pill_alpha
                    .retarget(0, now_tick, 8, Easing::CubicOut);
                dirty = true;
            }
        }

        // 2. Check main menu rows.
        let mut found = None;
        for (i, it) in self.items.iter().enumerate() {
            if matches!(
                it,
                ContextMenuItem::Action { disabled: false, .. } | ContextMenuItem::Submenu { .. }
            ) {
                if let Some(r) = Self::item_rect_in(self.rect, &self.items, i) {
                    if r.contains(mx, my) {
                        found = Some(i);
                        break;
                    }
                }
            }
        }

        if let Some(idx) = found {
            if matches!(self.items[idx], ContextMenuItem::Submenu { .. }) {
                if self.open_sub != Some(idx) {
                    self.open_submenu_for(idx, now_tick);
                    dirty = true;
                }
            } else if self.open_sub.is_some() {
                self.open_sub = None;
                self.sub_reveal.retarget(0, now_tick, 6, Easing::CubicIn);
                dirty = true;
            }
        }

        if self.hover.set(found, now_tick) {
            if let Some(idx) = found {
                if let Some(ir) = Self::item_rect_in(self.rect, &self.items, idx) {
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
            dirty = true;
        }
        dirty
    }

    /// Processes a left click while open (checks cascading submenu first, then main menu).
    pub fn handle_click(&mut self, mx: i32, my: i32, now_tick: u64) -> ContextMenuClick {
        if !self.open {
            return ContextMenuClick::Outside;
        }

        if let Some(sub_parent) = self.open_sub {
            if self.sub_rect.contains(mx, my) {
                let cmd_opt = if let Some(ContextMenuItem::Submenu { children, .. }) =
                    self.items.get(sub_parent)
                {
                    let mut picked = None;
                    for (i, ch) in children.iter().enumerate() {
                        if let Some(r) = Self::item_rect_in(self.sub_rect, children, i) {
                            if r.contains(mx, my) {
                                if let ContextMenuItem::Action { action, disabled, .. } = ch {
                                    if !*disabled {
                                        picked = Some(action.clone());
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    picked
                } else {
                    None
                };
                if let Some(cmd) = cmd_opt {
                    let _ = self.close(now_tick);
                    return ContextMenuClick::Command(cmd);
                }
                return ContextMenuClick::ConsumedInside;
            }
        }

        if !self.rect.contains(mx, my) {
            let _ = self.close(now_tick);
            return ContextMenuClick::Outside;
        }

        for i in 0..self.items.len() {
            if let Some(r) = Self::item_rect_in(self.rect, &self.items, i) {
                if r.contains(mx, my) {
                    match &self.items[i] {
                        ContextMenuItem::Action { action, disabled, .. } => {
                            if *disabled {
                                return ContextMenuClick::ConsumedInside;
                            }
                            let cmd = action.clone();
                            let _ = self.close(now_tick);
                            return ContextMenuClick::Command(cmd);
                        }
                        ContextMenuItem::Submenu { .. } => {
                            self.open_submenu_for(i, now_tick);
                            return ContextMenuClick::ConsumedInside;
                        }
                        ContextMenuItem::Separator => {}
                    }
                }
            }
        }
        ContextMenuClick::ConsumedInside
    }

    /// Renders the frosted-glass popup menu and any active cascading submenu (`Layer 4`).
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, now_tick: u64) {
        if self.items.is_empty() {
            return;
        }
        let rows: Vec<ContextMenuRow<'_>> = self
            .items
            .iter()
            .enumerate()
            .map(|(idx, it)| match it {
                ContextMenuItem::Separator => ContextMenuRow::Separator,
                ContextMenuItem::Action {
                    icon,
                    label,
                    checked,
                    disabled,
                    ..
                } => ContextMenuRow::Action {
                    icon: *icon,
                    label: label.as_str(),
                    checked: *checked,
                    disabled: *disabled,
                },
                ContextMenuItem::Submenu { icon, label, .. } => ContextMenuRow::Submenu {
                    icon: *icon,
                    label: label.as_str(),
                    expanded: self.open_sub == Some(idx),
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

        // Render active cascading submenu on top
        if let Some(sub_parent) = self.open_sub {
            if let Some(ContextMenuItem::Submenu { children, .. }) = self.items.get(sub_parent) {
                let sub_rows: Vec<ContextMenuRow<'_>> = children
                    .iter()
                    .map(|it| match it {
                        ContextMenuItem::Separator => ContextMenuRow::Separator,
                        ContextMenuItem::Action {
                            icon,
                            label,
                            checked,
                            disabled,
                            ..
                        } => ContextMenuRow::Action {
                            icon: *icon,
                            label: label.as_str(),
                            checked: *checked,
                            disabled: *disabled,
                        },
                        ContextMenuItem::Submenu { icon, label, .. } => ContextMenuRow::Submenu {
                            icon: *icon,
                            label: label.as_str(),
                            expanded: false,
                        },
                    })
                    .collect();
                let sub_pill = artan_ui::RectTween::settled(to_ui_rect(
                    self.sub_hover_pill.value(now_tick),
                ));
                artan_ui::draw_context_menu_animated(
                    &mut painter,
                    &ui_theme,
                    to_ui_rect(self.sub_rect),
                    false,
                    &self.sub_reveal,
                    &self.sub_hover,
                    &sub_pill,
                    &self.sub_hover_pill_alpha,
                    self.sub_hover_pill_active,
                    &sub_rows,
                    ITEM_H,
                    SEP_H,
                    now_tick,
                );
            }
        }
    }
}
