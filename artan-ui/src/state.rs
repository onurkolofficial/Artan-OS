//! # Artan UI Shared Interaction State, Focus Context & Events (`artan-ui/src/state.rs`)

use crate::animation::HoverTransition;
use crate::color::{Color, Rect, Theme};
use crate::runtime::uptime_ms;

/// Unique per-window widget identifier for hover, active-press, and focus tracking.
pub type WidgetId = u32;

/// Semantic text color tone mapped onto the active [`Theme`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextTone {
    Primary,
    Muted,
    Accent,
    Success,
    Warning,
    Danger,
    OnAccent,
}

impl TextTone {
    #[inline]
    pub const fn color(&self, theme: &Theme) -> Color {
        match self {
            Self::Primary => theme.text_primary,
            Self::Muted => theme.text_muted,
            Self::Accent => theme.accent,
            Self::Success => theme.ok_green,
            Self::Warning => theme.warn_amber,
            Self::Danger => theme.danger_red,
            Self::OnAccent => Color::rgb(255, 255, 255),
        }
    }
}

/// Horizontal text alignment inside a widget or label box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// Standardized event emitted by stateful Artan UI widgets (`TextInput`, `ListView`, `Button`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetEvent {
    None,
    /// Visual state (hover/press/focus/scroll) changed without modifying semantic value.
    Redraw,
    /// Button was activated.
    Clicked,
    /// Boolean switch toggled.
    Toggled(bool),
    /// Text content changed.
    TextChanged,
    /// Text input submitted (`Enter`) or list row activated.
    Submitted,
    /// Selection moved to index `usize`.
    Selected(usize),
    /// Integer value changed.
    ValueChanged(i32),
}

impl WidgetEvent {
    #[inline]
    pub const fn is_dirty(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Discrete client-area pointer event passed into [`UiState`] and immediate-mode widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerEvent {
    Move { x: i32, y: i32 },
    Down { x: i32, y: i32, button: u8 },
    Up { x: i32, y: i32, button: u8 },
}

impl PointerEvent {
    #[inline]
    pub const fn coords(self) -> (i32, i32) {
        match self {
            Self::Move { x, y } | Self::Down { x, y, .. } | Self::Up { x, y, .. } => (x, y),
        }
    }
}

/// Full mouse snapshot for stateful Artan UI overlays (`Dialog`, `LockScreen`, `StartMenu`).
#[derive(Debug, Clone, Copy, Default)]
pub struct MouseInput {
    pub x: i32,
    pub y: i32,
    pub left_held: bool,
    pub left_pressed: bool,
    pub left_released: bool,
    pub scroll_y: i32,
}

/// Per-window Artan UI focus, smooth animated hover, and pointer-capture coordinator
/// shared across Ring 0 overlays and Ring 3 apps.
#[derive(Debug, Clone, Copy)]
pub struct UiContext {
    pub hovered: Option<WidgetId>,
    pub pressed: Option<WidgetId>,
    pub focused: Option<WidgetId>,
    pub open_popup: Option<WidgetId>,
    hover_anim: HoverTransition<WidgetId>,
    frame_dirty: bool,
    seen_hover: Option<WidgetId>,
}

impl Default for UiContext {
    fn default() -> Self {
        Self::new()
    }
}

impl UiContext {
    pub const fn new() -> Self {
        Self {
            hovered: None,
            pressed: None,
            focused: None,
            open_popup: None,
            hover_anim: HoverTransition::new(8, 10),
            frame_dirty: false,
            seen_hover: None,
        }
    }

    #[inline]
    pub fn begin_mouse(&mut self) {
        self.frame_dirty = false;
        self.seen_hover = None;
    }

    /// Commits hover enter/exit transitions at the current host tick (`uptime_ms() / 10`).
    pub fn end_mouse(&mut self, left_released: bool) -> bool {
        self.end_mouse_at(left_released, uptime_ms() / 10)
    }

    pub fn end_mouse_at(&mut self, left_released: bool, now_tick: u64) -> bool {
        if self.seen_hover != self.hovered {
            self.hovered = self.seen_hover;
            let _ = self.hover_anim.set(self.seen_hover, now_tick);
            self.frame_dirty = true;
        }
        if left_released && self.pressed.is_some() {
            self.pressed = None;
            self.frame_dirty = true;
        }
        self.frame_dirty
    }

    #[inline]
    pub fn hover_strength(&self, id: WidgetId, now_tick: u64) -> u8 {
        self.hover_anim.strength(id, now_tick)
    }

    #[inline]
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.hover_anim.is_active(now_tick)
    }

    #[inline]
    pub fn note_hover(&mut self, id: WidgetId) {
        self.seen_hover = Some(id);
    }

    #[inline]
    pub fn mark_dirty(&mut self) {
        self.frame_dirty = true;
    }

    #[inline]
    pub fn set_focus(&mut self, target: Option<WidgetId>) {
        if self.focused != target {
            self.focused = target;
            self.frame_dirty = true;
        }
    }

    #[inline]
    pub const fn is_hovered(&self, id: WidgetId) -> bool {
        matches!(self.hovered, Some(h) if h == id)
    }

    #[inline]
    pub const fn is_pressed(&self, id: WidgetId) -> bool {
        matches!(self.pressed, Some(p) if p == id)
    }

    #[inline]
    pub const fn is_focused(&self, id: WidgetId) -> bool {
        matches!(self.focused, Some(f) if f == id)
    }

    pub fn clear_transient(&mut self) {
        self.hovered = None;
        self.pressed = None;
        self.open_popup = None;
        self.hover_anim.snap_clear();
    }
}

/// Immediate-mode pointer hover and active press tracker for Ring 3 apps.
#[derive(Debug, Clone, Default)]
pub struct UiState {
    pub hovered: Option<WidgetId>,
    pub active: Option<WidgetId>,
    prev_hovered: Option<WidgetId>,
    prev_active: Option<WidgetId>,
    pub mouse_x: i32,
    pub mouse_y: i32,
}

impl UiState {
    pub const fn new() -> Self {
        Self {
            hovered: None,
            active: None,
            prev_hovered: None,
            prev_active: None,
            mouse_x: -1,
            mouse_y: -1,
        }
    }

    pub fn begin(&mut self, ev: PointerEvent) {
        let (x, y) = ev.coords();
        self.mouse_x = x;
        self.mouse_y = y;
        self.prev_hovered = self.hovered;
        self.prev_active = self.active;
        self.hovered = None;
    }

    pub fn interact(&mut self, id: WidgetId, rect: Rect, ev: PointerEvent) -> bool {
        let (x, y) = ev.coords();
        let inside = rect.contains(x, y);
        if inside {
            self.hovered = Some(id);
        }
        match ev {
            PointerEvent::Move { .. } => false,
            PointerEvent::Down { button: 1, .. } => {
                if inside {
                    self.active = Some(id);
                }
                false
            }
            PointerEvent::Up { button: 1, .. } => {
                if inside && self.active == Some(id) {
                    self.active = None;
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    pub fn finish(&mut self, ev: PointerEvent) -> bool {
        if matches!(ev, PointerEvent::Up { button: 1, .. }) {
            self.active = None;
        }
        self.hovered != self.prev_hovered || self.active != self.prev_active
    }

    #[inline]
    pub fn is_hovered(&self, id: WidgetId) -> bool {
        self.hovered == Some(id)
    }

    #[inline]
    pub fn is_active(&self, id: WidgetId) -> bool {
        self.active == Some(id)
    }
}
