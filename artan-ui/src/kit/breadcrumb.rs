//! # Artan UI Unified Breadcrumb Component (`artan-ui/src/kit/breadcrumb.rs`)
//!
//! Clickable hierarchical navigation bar shared across Ring 0 and Ring 3:
//! - Crisp monochrome outline root icon (`draw_outline_icon`) + pure-integer pixel chevrons (`draw_pixel_chevron`)
//! - Automatic left-overflow truncation into a clickable `"..."` segment
//! - Optional inline click-empty-space edit mode (`editable: true`) backed by [`TextInput`]
//!   with full text selection, `Enter` commit, and `Esc`/click-outside cancel.

use alloc::string::String;
use alloc::vec::Vec;

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_outline_icon, IconId};
use crate::keys;
use crate::kit::subpage::draw_pixel_chevron;
use crate::kit::textinput::TextInput;
use crate::painter::UiPainter;
use crate::runtime::measure_text;
use crate::state::PointerEvent;

/// Standard Artan UI Breadcrumb bar height (`30px`).
pub const BREADCRUMB_HEIGHT: i32 = 30;

/// Single clickable segment rendered inside a [`Breadcrumb`].
#[derive(Debug, Clone)]
pub struct BreadcrumbItem {
    pub label: String,
    pub value: String,
    pub icon: Option<IconId>,
}

impl BreadcrumbItem {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            icon: None,
        }
    }

    pub fn with_icon(mut self, icon: IconId) -> Self {
        self.icon = Some(icon);
        self
    }
}

/// Interaction result emitted by [`Breadcrumb::interact`] and [`Breadcrumb::handle_key`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BreadcrumbAction {
    None,
    Redraw,
    Clicked(usize, String),
    EnteredEdit,
    CommittedEdit(String),
    CancelledEdit,
}

/// Reusable interactive Artan UI Breadcrumb with optional inline text-edit mode.
#[derive(Debug, Clone)]
pub struct Breadcrumb {
    pub items: Vec<BreadcrumbItem>,
    pub editable: bool,
    pub editing: bool,
    pub input: TextInput,
    pub hovered: Option<usize>,
    pub hovered_empty: bool,
    pub radius: i32,
    pub show_surface: bool,
}

impl Default for Breadcrumb {
    fn default() -> Self {
        Self::new()
    }
}

impl Breadcrumb {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            editable: false,
            editing: false,
            input: TextInput::new("/").with_max_len(220),
            hovered: None,
            hovered_empty: false,
            radius: 8,
            show_surface: true,
        }
    }

    pub fn with_editable(mut self, editable: bool) -> Self {
        self.editable = editable;
        self
    }

    pub fn with_surface(mut self, show_surface: bool) -> Self {
        self.show_surface = show_surface;
        self
    }

    pub fn with_max_len(mut self, max_len: usize) -> Self {
        self.input = TextInput::new("/").with_max_len(max_len);
        self
    }

    pub fn set_items(&mut self, items: Vec<BreadcrumbItem>) {
        self.items = items;
        self.hovered = None;
        self.hovered_empty = false;
    }

    pub fn begin_edit(&mut self, initial_text: &str) {
        self.editing = true;
        self.hovered = None;
        self.hovered_empty = false;
        self.input.set_text(initial_text);
        self.input.focused = true;
        self.input.select_all_text();
    }

    pub fn cancel_edit(&mut self) {
        self.editing = false;
        self.input.focused = false;
    }

    /// Returns `true` when the pointer is over an editable text region (cursor hint: `IBEAM`).
    #[inline]
    pub fn is_over_edit_area(&self, rect: Rect, mx: i32, my: i32) -> bool {
        if self.editing {
            rect.contains(mx, my)
        } else {
            self.editable && rect.contains(mx, my) && self.hovered.is_none()
        }
    }

    /// Returns `true` when the pointer is hovering a clickable breadcrumb segment (cursor hint: `HAND`).
    #[inline]
    pub fn is_over_segment(&self) -> bool {
        !self.editing && self.hovered.is_some()
    }

    /// Computes laid-out visible segments: `(rect, label, value, icon, orig_index)`.
    pub fn layout(&self, rect: Rect) -> Vec<(Rect, String, String, Option<IconId>, usize)> {
        if self.items.is_empty() || rect.w < 48 {
            return Vec::new();
        }
        let max_total = (rect.w - 16).max(40);
        let seg_w = |lbl: &str, has_icon: bool| -> i32 {
            let tw = measure_text(lbl, 1).min(156);
            tw + if has_icon { 32 } else { 14 }
        };
        let chev_gap = 12;

        let mut start_idx = 0usize;
        let compute_total = |from: usize, with_ellipsis: bool| -> i32 {
            let mut sum = if with_ellipsis { 26 + chev_gap } else { 0 };
            for (k, it) in self.items[from..].iter().enumerate() {
                if k > 0 {
                    sum += chev_gap;
                }
                sum += seg_w(&it.label, it.icon.is_some());
            }
            sum
        };
        while start_idx + 1 < self.items.len()
            && compute_total(start_idx, start_idx > 0) > max_total
        {
            start_idx += 1;
        }

        let mut laid = Vec::new();
        let mut x = rect.x + 6;
        let y = rect.y + 3;
        let h = (rect.h - 6).max(20);
        if start_idx > 0 {
            let parent_idx = start_idx - 1;
            laid.push((
                Rect::new(x, y, 26, h),
                String::from("..."),
                self.items[parent_idx].value.clone(),
                None,
                parent_idx,
            ));
            x += 26 + chev_gap;
        }
        for (offset, it) in self.items[start_idx..].iter().enumerate() {
            let orig_idx = start_idx + offset;
            let avail = (rect.right() - 8 - x).max(24);
            let w = seg_w(&it.label, it.icon.is_some()).min(avail);
            laid.push((
                Rect::new(x, y, w, h),
                it.label.clone(),
                it.value.clone(),
                it.icon,
                orig_idx,
            ));
            x += w + chev_gap;
            if x >= rect.right() - 12 {
                break;
            }
        }
        laid
    }

    pub fn interact(&mut self, rect: Rect, edit_seed: &str, ev: PointerEvent) -> BreadcrumbAction {
        let (mx, my) = ev.coords();
        if self.editing {
            let inside = rect.contains(mx, my);
            match ev {
                PointerEvent::Down { .. } => {
                    if inside {
                        let _ = self.input.interact(rect, ev);
                        return BreadcrumbAction::Redraw;
                    }
                    self.cancel_edit();
                    return BreadcrumbAction::CancelledEdit;
                }
                PointerEvent::Move { .. } | PointerEvent::Up { .. } => {
                    let (dirty, _) = self.input.interact(rect, ev);
                    return if dirty {
                        BreadcrumbAction::Redraw
                    } else {
                        BreadcrumbAction::None
                    };
                }
            }
        }

        let laid = self.layout(rect);
        let inside = rect.contains(mx, my);
        let next_hov = if inside {
            laid.iter().position(|(r, _, _, _, _)| r.contains(mx, my))
        } else {
            None
        };
        let next_empty = self.editable && inside && next_hov.is_none();
        let hover_changed = next_hov != self.hovered || next_empty != self.hovered_empty;
        self.hovered = next_hov;
        self.hovered_empty = next_empty;

        if let PointerEvent::Down { x, y, button: 1 } = ev {
            if rect.contains(x, y) {
                if let Some(ci) = laid.iter().position(|(r, _, _, _, _)| r.contains(x, y)) {
                    let (_, _, ref val, _, orig_idx) = laid[ci];
                    return BreadcrumbAction::Clicked(orig_idx, val.clone());
                }
                if self.editable {
                    self.begin_edit(edit_seed);
                    return BreadcrumbAction::EnteredEdit;
                }
            }
        }

        if hover_changed {
            BreadcrumbAction::Redraw
        } else {
            BreadcrumbAction::None
        }
    }

    pub fn handle_key(&mut self, rect: Rect, ch: char) -> BreadcrumbAction {
        if !self.editing {
            return BreadcrumbAction::None;
        }
        if ch == keys::ESC {
            self.cancel_edit();
            return BreadcrumbAction::CancelledEdit;
        }
        if ch == keys::ENTER || ch == '\r' {
            self.editing = false;
            self.input.focused = false;
            return BreadcrumbAction::CommittedEdit(self.input.text.clone());
        }
        let ev = self.input.handle_key_ex(Some(rect), ch);
        if ev.is_dirty() {
            BreadcrumbAction::Redraw
        } else {
            BreadcrumbAction::None
        }
    }

    pub fn draw<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        rect: Rect,
        mouse_x: i32,
        mouse_y: i32,
    ) {
        if rect.w <= 8 || rect.h <= 8 {
            return;
        }
        if self.editing {
            let hov = rect.contains(mouse_x, mouse_y);
            self.input.draw_styled(painter, theme, rect, true, hov, true);
            return;
        }

        if self.show_surface {
            let pill_bg = if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(164)
            } else {
                theme.surface_alt.with_alpha(96)
            };
            let pill_rim = if self.hovered_empty {
                theme.accent.with_alpha(115)
            } else if theme.is_light {
                theme.border.with_alpha(78)
            } else {
                Color::rgba(255, 255, 255, 28)
            };
            painter.fill_rounded_rect(rect, self.radius, pill_bg);
            painter.stroke_rounded_rect(rect, self.radius, pill_rim);
        }

        let laid = self.layout(rect);
        let last_idx = laid.len().saturating_sub(1);
        painter.set_clip(Some(rect.inset(2, 1)));
        for (ci, (cr, lbl, _, ic, _)) in laid.iter().enumerate() {
            let is_last = ci == last_idx;
            let is_hov = self.hovered == Some(ci);
            if is_hov {
                painter.fill_rounded_rect(
                    *cr,
                    6,
                    if theme.is_light {
                        theme.accent.with_alpha(34)
                    } else {
                        Color::rgba(255, 255, 255, 24)
                    },
                );
            }
            let mut tx = cr.x + 7;
            if let Some(icon_id) = ic {
                let ic_col = if is_hov || is_last {
                    theme.accent
                } else {
                    theme.text_primary.mix(theme.text_muted, 80)
                };
                draw_outline_icon(
                    painter,
                    *icon_id,
                    cr.x + 6,
                    cr.y + (cr.h - 14) / 2,
                    14,
                    ic_col,
                    255,
                );
                tx = cr.x + 25;
            }
            let fg = if is_hov {
                if theme.is_light {
                    theme.accent
                } else {
                    theme.text_primary
                }
            } else if is_last {
                theme.text_primary
            } else {
                theme.text_primary.mix(theme.text_muted, 90)
            };
            painter.draw_text_px(
                tx,
                cr.y + (cr.h - 14) / 2,
                lbl,
                fg,
                13,
                (cr.right() - tx - 4).max(16),
            );
            if !is_last {
                draw_pixel_chevron(
                    painter,
                    cr.right() + 6,
                    rect.y + rect.h / 2,
                    false,
                    theme.text_muted.with_alpha(175),
                );
            }
        }
        painter.set_clip(None);
    }
}
