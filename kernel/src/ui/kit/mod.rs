//! # Artan UI System Component Toolkit (`kernel/src/ui/kit/mod.rs`)
//!
//! Provides reusable, theme-aware (`ArtanTheme` Dark & Light), zero-dependency
//! graphical widgets and layout components for all Artan OS desktop applications:
//!
//! - **Layout & Surfaces ([`layout`]):** [`Layout`] (`LayoutDirection::Vertical` | `Horizontal`),
//!   [`Card`], [`Label`], [`Divider`]
//! - **Interactive Controls:**
//!   - [`button::Button`] (`Primary`, `Secondary`, `Ghost`, `Danger`, `Toggle`)
//!   - [`textbox::TextBox`] (editable single-line text field with caret, scroll & keyboard nav)
//!   - [`checkbox::CheckBox`] & [`checkbox::ToggleSwitch`]
//!   - [`selectbox::SelectBox`] (frosted-glass dropdown combo box with overlay z-layer)
//!   - [`slider::Slider`] (continuous drag & keyboard range slider)
//!   - [`progress::ProgressBar`] (determinate & animated indeterminate progress indicators)
//!   - [`tabs::TabBar`] (segmented glass tab switcher)
//!   - [`listview::ListView`] (scrollable multi-row list with interactive scrollbar)

pub mod button;
pub mod checkbox;
pub mod layout;
pub mod listview;
pub mod progress;
pub mod selectbox;
pub mod slider;
pub mod tabs;
pub mod textbox;

pub use button::{Button, ButtonVariant};
pub use checkbox::{CheckBox, ToggleSwitch};
pub use layout::{Card, Divider, Label, Layout, LayoutDirection};
pub use listview::{ListItem, ListView};
pub use progress::{ProgressBar, ProgressTone};
pub use selectbox::SelectBox;
pub use slider::Slider;
pub use tabs::TabBar;
pub use textbox::TextBox;

use crate::framebuffer::RgbColor;
use crate::ui::compositor::Compositor;
use crate::ui::theme::{ArtanTheme, Rect};

/// Stable per-window identifier for an Artan UI widget instance.
pub type WidgetId = u16;

/// Semantic text color tone mapped onto the active [`ArtanTheme`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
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
    /// Resolves this semantic tone into an RGB color for `theme`.
    #[inline]
    pub const fn color(&self, theme: &ArtanTheme) -> RgbColor {
        match self {
            Self::Primary => theme.text_primary,
            Self::Muted => theme.text_muted,
            Self::Accent => theme.dir_cyan,
            Self::Success => theme.ok_green,
            Self::Warning => theme.warn_amber,
            Self::Danger => theme.danger_red,
            Self::OnAccent => RgbColor::new(255, 255, 255),
        }
    }
}

/// Horizontal text alignment inside a widget or [`Label`] box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// Standardized event emitted by Artan UI widgets back to their host [`crate::ui::lifecycle::DesktopApp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetEvent {
    None,
    /// Visual state (hover/press/focus/scroll) changed without changing semantic value.
    Redraw,
    /// Button was activated (released inside bounds or keyboard activated).
    Clicked,
    /// Boolean control (`CheckBox` / `ToggleSwitch`) flipped to a new state.
    Toggled(bool),
    /// `TextBox` content was edited.
    TextChanged,
    /// `TextBox` received `Enter` or `ListView` activated the selected row.
    Submitted,
    /// `TabBar`, `SelectBox`, or `ListView` switched selection to index `usize`.
    Selected(usize),
    /// `Slider` changed its integer value.
    ValueChanged(i32),
}

impl WidgetEvent {
    /// Returns `true` if this event requires recomposing the window surface.
    #[inline]
    pub const fn is_dirty(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Per-window Artan UI focus, hover, and pointer-capture coordinator.
///
/// Tracks transitions cleanly so hover motion only marks a window dirty when the
/// hovered widget actually changes, keeping cursor motion on the `O(1)` fast path.
#[derive(Debug, Clone, Copy, Default)]
pub struct UiContext {
    pub hovered: Option<WidgetId>,
    pub pressed: Option<WidgetId>,
    pub focused: Option<WidgetId>,
    pub open_popup: Option<WidgetId>,
    frame_dirty: bool,
    seen_hover: Option<WidgetId>,
}

impl UiContext {
    /// Creates a fresh widget input context with no focused or hovered control.
    pub const fn new() -> Self {
        Self {
            hovered: None,
            pressed: None,
            focused: None,
            open_popup: None,
            frame_dirty: false,
            seen_hover: None,
        }
    }

    /// Starts a mouse dispatch pass inside `DesktopApp::onMouse`.
    #[inline]
    pub fn begin_mouse(&mut self) {
        self.frame_dirty = false;
        self.seen_hover = None;
    }

    /// Finishes a mouse dispatch pass, committing hover exit/enter diffs and clearing capture on release.
    pub fn end_mouse(&mut self, left_released: bool) -> bool {
        if self.seen_hover != self.hovered {
            self.hovered = self.seen_hover;
            self.frame_dirty = true;
        }
        if left_released && self.pressed.is_some() {
            self.pressed = None;
            self.frame_dirty = true;
        }
        self.frame_dirty
    }

    /// Records that widget `id` is currently under the pointer during this mouse pass.
    #[inline]
    pub fn note_hover(&mut self, id: WidgetId) {
        self.seen_hover = Some(id);
    }

    /// Marks the current dispatch pass as visually dirty.
    #[inline]
    pub fn mark_dirty(&mut self) {
        self.frame_dirty = true;
    }

    /// Moves keyboard focus to `target` and flags redraw if focus changed.
    #[inline]
    pub fn set_focus(&mut self, target: Option<WidgetId>) {
        if self.focused != target {
            self.focused = target;
            self.frame_dirty = true;
        }
    }

    /// Returns `true` if `id` is hovered in the current state.
    #[inline]
    pub const fn is_hovered(&self, id: WidgetId) -> bool {
        matches!(self.hovered, Some(h) if h == id)
    }

    /// Returns `true` if `id` currently holds pointer press capture.
    #[inline]
    pub const fn is_pressed(&self, id: WidgetId) -> bool {
        matches!(self.pressed, Some(p) if p == id)
    }

    /// Returns `true` if `id` currently holds keyboard focus.
    #[inline]
    pub const fn is_focused(&self, id: WidgetId) -> bool {
        matches!(self.focused, Some(f) if f == id)
    }

    /// Clears hover/press state when the parent window loses focus (`onPause`).
    pub fn clear_transient(&mut self) {
        self.hovered = None;
        self.pressed = None;
        self.open_popup = None;
    }
}

/// Translates a client-relative rectangle into screen coordinates by adding `(ox, oy)`.
#[inline]
pub const fn offset_rect(r: Rect, ox: i32, oy: i32) -> Rect {
    Rect::new(r.x + ox, r.y + oy, r.w, r.h)
}

/// Integer RGB linear interpolation (`t = 0..=255`).
#[inline]
pub fn blend_rgb(a: RgbColor, b: RgbColor, t: u8) -> RgbColor {
    let tf = t as u32;
    let inv = 255 - tf;
    let ar = (a.0 >> 16) & 0xFF;
    let ag = (a.0 >> 8) & 0xFF;
    let ab = a.0 & 0xFF;
    let br = (b.0 >> 16) & 0xFF;
    let bg = (b.0 >> 8) & 0xFF;
    let bb = b.0 & 0xFF;
    RgbColor::new(
        ((ar * inv + br * tf + 127) / 255) as u8,
        ((ag * inv + bg * tf + 127) / 255) as u8,
        ((ab * inv + bb * tf + 127) / 255) as u8,
    )
}

/// Draws a crisp pixel-stroked checkmark inside a `12x10` origin `(x, y)` (for `CheckBox`).
pub fn draw_checkmark(comp: &mut Compositor, x: i32, y: i32, color: RgbColor) {
    let pts: [(i32, i32); 10] = [
        (1, 5),
        (2, 6),
        (3, 7),
        (4, 8),
        (5, 7),
        (6, 6),
        (7, 5),
        (8, 4),
        (9, 3),
        (10, 2),
    ];
    for &(dx, dy) in &pts {
        comp.fill_rect(x + dx, y + dy, 2, 2, color);
    }
}

/// Draws a small upward or downward chevron (`v` / `^`) centered at `(cx, cy)` (for `SelectBox`).
pub fn draw_chevron(comp: &mut Compositor, cx: i32, cy: i32, up: bool, color: RgbColor) {
    for step in 0..4 {
        let dy = if up { 2 - step } else { step - 1 };
        comp.fill_rect(cx - 3 + step, cy + dy, 2, 1, color);
        comp.fill_rect(cx + 3 - step, cy + dy, 2, 1, color);
    }
}
