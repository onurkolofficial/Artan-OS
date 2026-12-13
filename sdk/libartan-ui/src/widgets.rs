//! # Artan 1.0 UI Widget Toolkit for Ring 3 (`sdk/libartan-ui/src/widgets.rs`)
//!
//! Provides Artan 1.0 themed widgets with reliable hover, active-press, and
//! release-click hit-testing via [`PointerEvent`] + [`UiState`].

use crate::app::Theme;
use crate::canvas::{Canvas, Color, Rect};

/// Unique per-window widget identifier for hover and active-press tracking.
pub type WidgetId = u32;

/// Discrete client-area pointer event passed into [`UiState`].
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

/// Tracks pointer hover and active press across widgets cleanly without wiping `active` prematurely.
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

    /// Starts a pointer hit-testing pass (NEVER wipes `active` before `interact()` checks `Up`!).
    pub fn begin(&mut self, ev: PointerEvent) {
        let (x, y) = ev.coords();
        self.mouse_x = x;
        self.mouse_y = y;
        self.prev_hovered = self.hovered;
        self.prev_active = self.active;
        // Reset hovered at start of pass so leaving all buttons clears hover cleanly.
        self.hovered = None;
    }

    /// Evaluates hit-testing for widget `id` at `rect`. Returns `true` when clicked (left Down + Up on `id`).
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

    /// Finishes the pointer pass, clearing stale `active` on release and returning `true` if visual state changed.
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

/// Visual role of an Artan 1.0 button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Standard,
    Operator,
    Primary,
    Danger,
    Subtle,
}

/// Renders an Artan 1.0 rounded button with hover highlight and active-press depth.
pub fn draw_button(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    label: &str,
    variant: ButtonVariant,
    scale: i32,
) {
    let hovered = ui.is_hovered(id);
    let active = ui.is_active(id);

    let (mut bg, mut border, fg) = match variant {
        ButtonVariant::Standard => (
            theme.surface_alt.with_alpha(232),
            theme.border.with_alpha(150),
            theme.text_primary,
        ),
        ButtonVariant::Operator => (
            theme.surface.mix(theme.accent, 34).with_alpha(236),
            theme.accent.with_alpha(115),
            theme.accent,
        ),
        ButtonVariant::Primary => (
            theme.accent,
            theme.accent.lighten(40),
            if theme.is_light {
                Color::rgb(255, 255, 255)
            } else {
                Color::rgb(8, 16, 28)
            },
        ),
        ButtonVariant::Danger => (
            theme.surface.mix(theme.danger_red, 44).with_alpha(236),
            theme.danger_red.with_alpha(140),
            theme.danger_red.lighten(if theme.is_light { 0 } else { 45 }),
        ),
        ButtonVariant::Subtle => (
            theme.surface.with_alpha(190),
            theme.border.with_alpha(105),
            theme.text_muted,
        ),
    };

    if active {
        bg = bg.darken(28);
        border = theme.accent;
    } else if hovered {
        bg = if theme.is_light {
            bg.darken(14)
        } else {
            bg.lighten(24)
        };
        border = theme.accent.with_alpha(225);
    }

    let radius = (rect.h / 4).clamp(6, 12);
    canvas.fill_rounded_rect(rect, radius, bg);
    canvas.stroke_rounded_rect(rect, radius, border);
    canvas.draw_text_centered(rect, label, fg, scale);
}

/// Renders an Artan 1.0 rounded frosted card surface.
pub fn draw_card(canvas: &mut Canvas<'_>, theme: &Theme, rect: Rect, radius: i32) {
    canvas.fill_rounded_rect(rect, radius, theme.surface.with_alpha(220));
    canvas.stroke_rounded_rect(rect, radius, theme.border.with_alpha(135));
}

/// Renders a subtle horizontal divider line.
pub fn draw_divider(canvas: &mut Canvas<'_>, theme: &Theme, x: i32, y: i32, w: i32) {
    canvas.fill_rect(Rect::new(x, y, w, 1), theme.border.with_alpha(110));
}

/// Renders a horizontal progress bar (`0..=100` percent).
pub fn draw_progress_bar(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    rect: Rect,
    percent: u8,
    fill: Color,
) {
    canvas.fill_rounded_rect(rect, 6, theme.bg.with_alpha(215));
    canvas.stroke_rounded_rect(rect, 6, theme.border.with_alpha(120));
    let inner_w = (rect.w - 4).max(0);
    let fill_w = (inner_w * (percent.min(100) as i32)) / 100;
    if fill_w > 0 {
        canvas.fill_rounded_rect(
            Rect::new(rect.x + 2, rect.y + 2, fill_w.max(4).min(inner_w), rect.h - 4),
            4,
            fill,
        );
    }
}

pub fn tab_item_rect(bar: Rect, count: usize, idx: usize) -> Rect {
    let c = (count as i32).max(1);
    let gap = 4;
    let w = (bar.w - gap * (c - 1)).max(c) / c;
    let x = bar.x + (idx as i32) * (w + gap);
    let rw = if idx + 1 == count { bar.right() - x } else { w };
    Rect::new(x, bar.y, rw.max(12), bar.h)
}

pub fn interact_tab_bar(
    base_id: WidgetId,
    bar: Rect,
    labels: &[&str],
    ui: &mut UiState,
    ev: PointerEvent,
) -> Option<usize> {
    let mut picked = None;
    for idx in 0..labels.len() {
        let r = tab_item_rect(bar, labels.len(), idx);
        if ui.interact(base_id + idx as WidgetId, r, ev) {
            picked = Some(idx);
        }
    }
    picked
}

pub fn draw_tab_bar(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    base_id: WidgetId,
    bar: Rect,
    labels: &[&str],
    active_idx: usize,
) {
    for (idx, lbl) in labels.iter().enumerate() {
        let r = tab_item_rect(bar, labels.len(), idx);
        let id = base_id + idx as WidgetId;
        let var = if idx == active_idx {
            ButtonVariant::Operator
        } else {
            ButtonVariant::Subtle
        };
        draw_button(canvas, theme, ui, id, r, lbl, var, 1);
    }
}

/// Renders a labeled Artan 1.0 toggle switch (`checked = true/false`).
pub fn draw_toggle(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    id: WidgetId,
    rect: Rect,
    label: &str,
    checked: bool,
) {
    let hov = ui.is_hovered(id);
    if hov {
        canvas.fill_rounded_rect(rect, 7, theme.surface_alt.with_alpha(130));
    }
    canvas.draw_text(
        rect.x + 6,
        rect.y + (rect.h - 16) / 2,
        label,
        theme.text_primary,
        rect.w - 58,
    );

    let pill = Rect::new(rect.right() - 44, rect.y + (rect.h - 20) / 2, 40, 20);
    let bg = if checked { theme.accent } else { theme.surface_alt };
    canvas.fill_rounded_rect(pill, 10, bg);
    canvas.stroke_rounded_rect(
        pill,
        10,
        if hov { theme.accent } else { theme.border.with_alpha(150) },
    );
    let knob_x = if checked { pill.right() - 18 } else { pill.x + 2 };
    let knob = Rect::new(knob_x, pill.y + 2, 16, 16);
    canvas.fill_rounded_rect(knob, 8, Color::rgb(248, 250, 252));
}
