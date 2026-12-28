//! # Artan UI Element Registry (`ViewTree`) & Navigation Router (`AppRouter`)
//!
//! Bridges declarative MVC `layouts/`, pure `views/`, and `controllers/` by
//! storing every named element's geometry, visibility, enabled state, focus
//! participation, z-order, and tooltip key once per layout pass.

#![allow(non_snake_case)]

use alloc::vec;
use alloc::vec::Vec;

use crate::color::Rect;
use crate::id::IntoUiId;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Registered UI element entry inside a [`ViewTree`].
#[derive(Debug, Clone, Copy)]
pub struct ElementNode {
    pub id: WidgetId,
    pub rect: Rect,
    pub visible: bool,
    pub enabled: bool,
    pub focusable: bool,
    pub z_order: i16,
    pub tooltip: Option<&'static str>,
    pub tag: u32,
}

impl ElementNode {
    #[inline]
    pub const fn is_interactive(&self) -> bool {
        self.visible && self.enabled && self.rect.w > 0 && self.rect.h > 0
    }

    #[inline]
    pub fn contains(&self, x: i32, y: i32) -> bool {
        self.is_interactive() && self.rect.contains(x, y)
    }

    #[inline]
    pub fn focusable(&mut self) -> &mut Self {
        self.focusable = true;
        self
    }

    #[inline]
    pub fn with_z(&mut self, z: i16) -> &mut Self {
        self.z_order = z;
        self
    }

    #[inline]
    pub fn with_tooltip(&mut self, key: &'static str) -> &mut Self {
        self.tooltip = Some(key);
        self
    }

    #[inline]
    pub fn with_tag(&mut self, tag: u32) -> &mut Self {
        self.tag = tag;
        self
    }

    #[inline]
    pub fn set_visible(&mut self, v: bool) -> &mut Self {
        self.visible = v;
        self
    }

    #[inline]
    pub fn set_enabled(&mut self, e: bool) -> &mut Self {
        self.enabled = e;
        self
    }
}

/// Per-window MVC element registry supporting unified `getById("view_id")` and
/// `getById(id::VIEW_ID)` access, persistent visibility/enabled flags, reverse
/// z-order hit testing, tooltip lookup, and `Tab` / `Shift+Tab` focus traversal.
pub struct ViewTree {
    nodes: Vec<ElementNode>,
    focused: Option<WidgetId>,
    hidden_ids: Vec<WidgetId>,
    disabled_ids: Vec<WidgetId>,
}

impl Default for ViewTree {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewTree {
    pub const fn new() -> Self {
        Self {
            nodes: Vec::new(),
            focused: None,
            hidden_ids: Vec::new(),
            disabled_ids: Vec::new(),
        }
    }

    /// Starts a fresh layout pass while preserving focus, hidden, and disabled overrides.
    pub fn beginLayout(&mut self) {
        self.nodes.clear();
    }

    /// Registers or updates an element's geometry for the current layout pass.
    pub fn register(&mut self, id: impl IntoUiId, rect: Rect) -> &mut ElementNode {
        let wid = id.into_ui_id();
        let vis = !self.hidden_ids.contains(&wid);
        let en = !self.disabled_ids.contains(&wid);
        if let Some(pos) = self.nodes.iter().position(|n| n.id == wid) {
            let node = &mut self.nodes[pos];
            node.rect = rect;
            node.visible = vis;
            node.enabled = en;
            return &mut self.nodes[pos];
        }
        self.nodes.push(ElementNode {
            id: wid,
            rect,
            visible: vis,
            enabled: en,
            focusable: false,
            z_order: 0,
            tooltip: None,
            tag: 0,
        });
        let last = self.nodes.len() - 1;
        &mut self.nodes[last]
    }

    /// Looks up a registered element by string name (`"view_id"`) or constant (`id::VIEW_ID`).
    #[inline]
    pub fn getById(&self, id: impl IntoUiId) -> Option<&ElementNode> {
        let wid = id.into_ui_id();
        self.nodes.iter().find(|n| n.id == wid)
    }

    /// Mutably looks up a registered element by string name (`"view_id"`) or constant (`id::VIEW_ID`).
    #[inline]
    pub fn getByIdMut(&mut self, id: impl IntoUiId) -> Option<&mut ElementNode> {
        let wid = id.into_ui_id();
        self.nodes.iter_mut().find(|n| n.id == wid)
    }

    /// Returns the element's bounds when registered and visible, or an empty [`Rect`] otherwise.
    #[inline]
    pub fn rectOf(&self, id: impl IntoUiId) -> Rect {
        match self.getById(id) {
            Some(n) if n.visible => n.rect,
            _ => Rect::default(),
        }
    }

    /// Returns the element's bounds regardless of visibility, or an empty [`Rect`] if absent.
    #[inline]
    pub fn rawRectOf(&self, id: impl IntoUiId) -> Rect {
        match self.getById(id) {
            Some(n) => n.rect,
            None => Rect::default(),
        }
    }

    /// Shows or hides an element persistently across layout passes.
    pub fn setVisible(&mut self, id: impl IntoUiId, visible: bool) {
        let wid = id.into_ui_id();
        if visible {
            self.hidden_ids.retain(|&x| x != wid);
        } else if !self.hidden_ids.contains(&wid) {
            self.hidden_ids.push(wid);
        }
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == wid) {
            n.visible = visible;
        }
        if !visible && self.focused == Some(wid) {
            self.focused = None;
        }
    }

    /// Enables or disables an element persistently across layout passes.
    pub fn setEnabled(&mut self, id: impl IntoUiId, enabled: bool) {
        let wid = id.into_ui_id();
        if enabled {
            self.disabled_ids.retain(|&x| x != wid);
        } else if !self.disabled_ids.contains(&wid) {
            self.disabled_ids.push(wid);
        }
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == wid) {
            n.enabled = enabled;
        }
        if !enabled && self.focused == Some(wid) {
            self.focused = None;
        }
    }

    #[inline]
    pub fn isVisible(&self, id: impl IntoUiId) -> bool {
        let wid = id.into_ui_id();
        match self.nodes.iter().find(|n| n.id == wid) {
            Some(n) => n.visible,
            None => !self.hidden_ids.contains(&wid),
        }
    }

    #[inline]
    pub fn isEnabled(&self, id: impl IntoUiId) -> bool {
        let wid = id.into_ui_id();
        match self.nodes.iter().find(|n| n.id == wid) {
            Some(n) => n.enabled,
            None => !self.disabled_ids.contains(&wid),
        }
    }

    #[inline]
    pub fn focusById(&mut self, id: impl IntoUiId) {
        self.focused = Some(id.into_ui_id());
    }

    #[inline]
    pub fn clearFocus(&mut self) {
        self.focused = None;
    }

    #[inline]
    pub const fn focusedId(&self) -> Option<WidgetId> {
        self.focused
    }

    #[inline]
    pub fn isFocused(&self, id: impl IntoUiId) -> bool {
        self.focused == Some(id.into_ui_id())
    }

    /// Advances keyboard focus to the next visible, enabled, focusable element (`Tab`).
    pub fn focusNext(&mut self) -> Option<WidgetId> {
        let focusables: Vec<WidgetId> = self
            .nodes
            .iter()
            .filter(|n| n.is_interactive() && n.focusable)
            .map(|n| n.id)
            .collect();
        if focusables.is_empty() {
            self.focused = None;
            return None;
        }
        let next = match self.focused.and_then(|f| focusables.iter().position(|&x| x == f)) {
            Some(idx) => focusables[(idx + 1) % focusables.len()],
            None => focusables[0],
        };
        self.focused = Some(next);
        Some(next)
    }

    /// Moves keyboard focus to the previous visible, enabled, focusable element (`Shift+Tab`).
    pub fn focusPrev(&mut self) -> Option<WidgetId> {
        let focusables: Vec<WidgetId> = self
            .nodes
            .iter()
            .filter(|n| n.is_interactive() && n.focusable)
            .map(|n| n.id)
            .collect();
        if focusables.is_empty() {
            self.focused = None;
            return None;
        }
        let prev = match self.focused.and_then(|f| focusables.iter().position(|&x| x == f)) {
            Some(idx) => focusables[(idx + focusables.len() - 1) % focusables.len()],
            None => focusables[focusables.len() - 1],
        };
        self.focused = Some(prev);
        Some(prev)
    }

    /// Returns the top-most interactive element at `(x, y)` (highest `z_order`, ties by latest registration).
    pub fn hitTest(&self, x: i32, y: i32) -> Option<WidgetId> {
        let mut best: Option<(i16, usize, WidgetId)> = None;
        for (idx, n) in self.nodes.iter().enumerate() {
            if n.contains(x, y) {
                let replace = match best {
                    None => true,
                    Some((bz, bi, _)) => n.z_order > bz || (n.z_order == bz && idx > bi),
                };
                if replace {
                    best = Some((n.z_order, idx, n.id));
                }
            }
        }
        best.map(|(_, _, id)| id)
    }

    /// Returns `(id, rect, tooltip_key)` for the top-most visible element with a tooltip at `(x, y)`.
    pub fn tooltipAt(&self, x: i32, y: i32) -> Option<(WidgetId, Rect, &'static str)> {
        let mut best: Option<(i16, usize, WidgetId, Rect, &'static str)> = None;
        for (idx, n) in self.nodes.iter().enumerate() {
            if n.visible && n.rect.w > 0 && n.rect.h > 0 && n.rect.contains(x, y) {
                if let Some(tip) = n.tooltip {
                    let replace = match best {
                        None => true,
                        Some((bz, bi, ..)) => n.z_order > bz || (n.z_order == bz && idx > bi),
                    };
                    if replace {
                        best = Some((n.z_order, idx, n.id, n.rect, tip));
                    }
                }
            }
        }
        best.map(|(_, _, id, r, tip)| (id, r, tip))
    }

    /// Runs standard [`UiState::interact`] for a registered element if it is visible and enabled.
    #[inline]
    pub fn interact(&self, ui: &mut UiState, id: impl IntoUiId, ev: PointerEvent) -> bool {
        if let Some(node) = self.getById(id) {
            if node.is_interactive() {
                return ui.interact(node.id, node.rect, ev);
            }
        }
        false
    }

    #[inline]
    pub fn nodes(&self) -> &[ElementNode] {
        &self.nodes
    }
}

/// Generic screen/subpage navigation history stack for multi-view MVC applications.
pub struct AppRouter<R: Copy + PartialEq> {
    history: Vec<R>,
    cursor: usize,
}

impl<R: Copy + PartialEq> AppRouter<R> {
    pub fn new(initial: R) -> Self {
        Self {
            history: vec![initial],
            cursor: 0,
        }
    }

    #[inline]
    pub fn current(&self) -> R {
        self.history[self.cursor]
    }

    pub fn push(&mut self, route: R) {
        if self.current() == route {
            return;
        }
        self.history.truncate(self.cursor + 1);
        self.history.push(route);
        self.cursor = self.history.len() - 1;
    }

    pub fn replace(&mut self, route: R) {
        self.history[self.cursor] = route;
    }

    #[inline]
    pub fn can_back(&self) -> bool {
        self.cursor > 0
    }

    #[inline]
    pub fn can_forward(&self) -> bool {
        self.cursor + 1 < self.history.len()
    }

    pub fn back(&mut self) -> bool {
        if self.cursor > 0 {
            self.cursor -= 1;
            true
        } else {
            false
        }
    }

    pub fn forward(&mut self) -> bool {
        if self.cursor + 1 < self.history.len() {
            self.cursor += 1;
            true
        } else {
            false
        }
    }

    pub fn reset(&mut self, route: R) {
        self.history.clear();
        self.history.push(route);
        self.cursor = 0;
    }
}
