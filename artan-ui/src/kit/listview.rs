//! # Artan UI Unified ListView Component (`artan-ui/src/kit/listview.rs`)
//!
//! Scrollable multi-row list component (`LIST_ITEM_HEIGHT = 44` default) shared across
//! **both** Ring 0 kernel dialogs and Ring 3 `.artapp` applications (`File Manager`,
//! `System Monitor`, `Artan UI Kit`, etc.).
//!
//! Supports:
//! - Default **`44px`** spacious list items (configurable via [`ListView::with_row_height`]),
//! - Optional left semantic vector icon ([`IconId`]), primary title, secondary subtitle
//!   line, and right-aligned status/size badge,
//! - Smooth pixel scrolling ([`ScrollState`]), mouse-wheel & draggable scrollbar,
//! - Single-click select, double-click activate, right-click hit index, and keyboard
//!   navigation (`Up`/`Down`/`Home`/`End`/`Enter`).

use alloc::string::String;
use alloc::vec::Vec;

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_icon, IconId};
use crate::keys;
use crate::kit::scrollview::ScrollState;
use crate::painter::UiPainter;
use crate::runtime::{measure_text, uptime_ms};
use crate::state::{MouseInput, PointerEvent, UiContext, WidgetEvent, WidgetId};

/// Default Artan UI [`ListView`] item stride height (`44px`).
pub const LIST_ITEM_HEIGHT: i32 = 44;

const SCROLLBAR_W: i32 = 8;
const DBLCLICK_MS: u64 = 450;

/// Single entry inside a [`ListView`].
#[derive(Debug, Clone)]
pub struct ListItem {
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub icon: Option<IconId>,
    pub accent: bool,
    pub title_color: Option<Color>,
    pub badge_color: Option<Color>,
}

impl ListItem {
    pub fn new(title: impl Into<String>, badge: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            subtitle: String::new(),
            badge: badge.into(),
            icon: None,
            accent: false,
            title_color: None,
            badge_color: None,
        }
    }

    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = subtitle.into();
        self
    }

    pub fn with_icon(mut self, icon: IconId) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn with_title_color(mut self, color: Color) -> Self {
        self.title_color = Some(color);
        self
    }

    pub fn with_badge_color(mut self, color: Color) -> Self {
        self.badge_color = Some(color);
        self
    }

    pub fn accented(mut self) -> Self {
        self.accent = true;
        self
    }
}

/// High-level pointer interaction outcome emitted by [`ListView::interact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListAction {
    None,
    /// Hover or scroll offset changed; redraw required.
    Redraw,
    /// Row `usize` was single-clicked / selected.
    Selected(usize),
    /// Row `usize` was double-clicked / activated.
    Activated(usize),
    /// Row `usize` was right-clicked (e.g. open item context menu).
    RightClicked(usize),
}

impl ListAction {
    #[inline]
    pub const fn is_dirty(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Stateful scrollable Artan UI list box shared across Ring 0 and Ring 3.
#[derive(Debug, Clone)]
pub struct ListView {
    pub items: Vec<ListItem>,
    pub selected: Option<usize>,
    pub hovered_row: Option<usize>,
    pub row_height: i32,
    pub empty_text: String,
    pub show_card: bool,
    pub scroll: ScrollState,
    last_click: Option<(usize, u64)>,
}

impl Default for ListView {
    fn default() -> Self {
        Self::new()
    }
}

impl ListView {
    /// Creates an empty [`ListView`] with default **`44px`** item height.
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            selected: None,
            hovered_row: None,
            row_height: LIST_ITEM_HEIGHT,
            empty_text: String::from("(Empty list)"),
            show_card: true,
            scroll: ScrollState::new(),
            last_click: None,
        }
    }

    #[inline]
    pub fn with_row_height(mut self, row_height: i32) -> Self {
        self.row_height = row_height.max(24);
        self
    }

    #[inline]
    pub fn with_empty_text(mut self, text: impl Into<String>) -> Self {
        self.empty_text = text.into();
        self
    }

    #[inline]
    pub fn with_card(mut self, show_card: bool) -> Self {
        self.show_card = show_card;
        self
    }

    pub fn set_items(&mut self, items: Vec<ListItem>) {
        self.items = items;
        if let Some(sel) = self.selected {
            if sel >= self.items.len() {
                self.selected = if self.items.is_empty() {
                    None
                } else {
                    Some(self.items.len() - 1)
                };
            }
        }
        if let Some(hov) = self.hovered_row {
            if hov >= self.items.len() {
                self.hovered_row = None;
            }
        }
    }

    #[inline]
    fn stride(&self) -> i32 {
        self.row_height.max(24)
    }

    #[inline]
    fn content_height(&self) -> i32 {
        (self.items.len() as i32) * self.stride()
    }

    fn inner_rect(&self, rect: Rect) -> (Rect, Rect, bool) {
        let pad = 6;
        let view_h = (rect.h - pad * 2).max(16);
        let has_sb = self.content_height() > view_h;
        let sb_reserve = if has_sb { SCROLLBAR_W + 6 } else { 0 };
        let rows_r = Rect::new(
            rect.x + pad,
            rect.y + pad,
            (rect.w - pad * 2 - sb_reserve).max(16),
            view_h,
        );
        let sb_r = Rect::new(rect.right() - SCROLLBAR_W - 4, rect.y + pad, SCROLLBAR_W, view_h);
        (rows_r, sb_r, has_sb)
    }

    fn sync_scroll(&mut self, rect: Rect) -> (Rect, Rect, bool) {
        let (rows_r, sb_r, has_sb) = self.inner_rect(rect);
        self.scroll.set_bounds(self.content_height(), rows_r.h);
        (rows_r, sb_r, has_sb)
    }

    pub fn ensure_visible(&mut self, idx: usize, rect: Rect) {
        let (rows_r, _, _) = self.sync_scroll(rect);
        let st = self.stride();
        let top = (idx as i32) * st;
        let bot = top + st;
        if top < self.scroll.offset {
            self.scroll.offset = top;
        } else if bot > self.scroll.offset + rows_r.h {
            self.scroll.offset = (bot - rows_r.h).max(0);
        }
        self.scroll.set_bounds(self.content_height(), rows_r.h);
    }

    pub fn select(&mut self, idx: usize, rect: Rect) {
        if idx < self.items.len() {
            self.selected = Some(idx);
            self.ensure_visible(idx, rect);
        }
    }

    /// Returns the item index located at point `(x, y)` inside `rect`, if any.
    pub fn item_at(&self, rect: Rect, x: i32, y: i32) -> Option<usize> {
        let (rows_r, _, _) = self.inner_rect(rect);
        if !rows_r.contains(x, y) || self.items.is_empty() {
            return None;
        }
        let rel_y = (y - rows_r.y) + self.scroll.offset;
        if rel_y < 0 {
            return None;
        }
        let idx = (rel_y / self.stride()) as usize;
        if idx < self.items.len() {
            Some(idx)
        } else {
            None
        }
    }

    /// Handles mouse-wheel vertical scrolling inside `rect`.
    pub fn on_scroll(&mut self, rect: Rect, delta_y: i32) -> bool {
        let _ = self.sync_scroll(rect);
        self.scroll.scroll_wheel(delta_y, self.stride())
    }

    /// Ring 3 immediate-mode pointer handler supporting hover, single/double-click,
    /// right-click hit detection, and scrollbar dragging.
    pub fn interact(&mut self, rect: Rect, ev: PointerEvent) -> ListAction {
        let (rows_r, sb_r, has_sb) = self.sync_scroll(rect);
        if has_sb && self.scroll.interact_scrollbar(sb_r, ev) {
            return ListAction::Redraw;
        }

        let (x, y) = ev.coords();
        let new_hov = if rows_r.contains(x, y) {
            self.item_at(rect, x, y)
        } else {
            None
        };
        let hov_changed = new_hov != self.hovered_row;
        self.hovered_row = new_hov;

        match ev {
            PointerEvent::Down { button: 1, .. } if rows_r.contains(x, y) => {
                if let Some(idx) = new_hov {
                    let now = uptime_ms();
                    let is_dbl = matches!(
                        self.last_click,
                        Some((prev, ts)) if prev == idx && now.saturating_sub(ts) <= DBLCLICK_MS
                    );
                    self.selected = Some(idx);
                    if is_dbl {
                        self.last_click = None;
                        return ListAction::Activated(idx);
                    }
                    self.last_click = Some((idx, now));
                    return ListAction::Selected(idx);
                }
                ListAction::Redraw
            }
            PointerEvent::Down { button: 2, .. } if rows_r.contains(x, y) => {
                if let Some(idx) = new_hov {
                    self.selected = Some(idx);
                    return ListAction::RightClicked(idx);
                }
                ListAction::None
            }
            _ => {
                if hov_changed {
                    ListAction::Redraw
                } else {
                    ListAction::None
                }
            }
        }
    }

    /// Low-level pointer handler used by Ring 0 [`UiContext`] overlays.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_pointer(
        &mut self,
        rect: Rect,
        x: i32,
        y: i32,
        left_pressed: bool,
        left_held: bool,
        left_released: bool,
        scroll_y: i32,
    ) -> (WidgetEvent, bool, bool, Option<bool>) {
        let inside = rect.contains(x, y);
        let (rows_r, sb_r, has_sb) = self.sync_scroll(rect);

        if inside && scroll_y != 0 && has_sb {
            if self.scroll.scroll_wheel(scroll_y, self.stride()) {
                return (WidgetEvent::Redraw, true, false, None);
            }
        }

        if self.scroll.is_dragging() {
            let pev = if left_released || !left_held {
                PointerEvent::Up { x, y, button: 1 }
            } else {
                PointerEvent::Move { x, y }
            };
            let changed = self.scroll.interact_scrollbar(sb_r, pev);
            if !self.scroll.is_dragging() {
                return (WidgetEvent::Redraw, inside, false, Some(false));
            }
            return (
                if changed { WidgetEvent::Redraw } else { WidgetEvent::None },
                inside,
                false,
                None,
            );
        }

        let new_hover_row = if rows_r.contains(x, y) {
            self.item_at(rect, x, y)
        } else {
            None
        };
        let hover_changed = new_hover_row != self.hovered_row;
        self.hovered_row = new_hover_row;

        if left_pressed && inside {
            if has_sb && sb_r.contains(x, y) {
                let _ = self
                    .scroll
                    .interact_scrollbar(sb_r, PointerEvent::Down { x, y, button: 1 });
                return (WidgetEvent::Redraw, true, true, Some(true));
            }
            if let Some(idx) = new_hover_row {
                self.selected = Some(idx);
                return (WidgetEvent::Selected(idx), true, true, None);
            }
            return (WidgetEvent::Redraw, true, true, None);
        }

        if hover_changed {
            (WidgetEvent::Redraw, inside, false, None)
        } else {
            (WidgetEvent::None, inside, false, None)
        }
    }

    /// Processes keyboard navigation (`Up`, `Down`, `Home`, `End`, `Enter`).
    pub fn handle_key(&mut self, rect: Rect, ch: char) -> WidgetEvent {
        if self.items.is_empty() {
            return WidgetEvent::None;
        }
        let cur = self.selected.unwrap_or(0);
        match ch {
            keys::UP => {
                let next = cur.saturating_sub(1);
                self.selected = Some(next);
                self.ensure_visible(next, rect);
                WidgetEvent::Selected(next)
            }
            keys::DOWN => {
                let next = (cur + 1).min(self.items.len() - 1);
                self.selected = Some(next);
                self.ensure_visible(next, rect);
                WidgetEvent::Selected(next)
            }
            keys::HOME => {
                self.selected = Some(0);
                self.ensure_visible(0, rect);
                WidgetEvent::Selected(0)
            }
            keys::END => {
                let last = self.items.len() - 1;
                self.selected = Some(last);
                self.ensure_visible(last, rect);
                WidgetEvent::Selected(last)
            }
            keys::ENTER => {
                if self.selected.is_some() {
                    WidgetEvent::Submitted
                } else {
                    WidgetEvent::None
                }
            }
            _ => WidgetEvent::None,
        }
    }

    /// Renders the list container, `44px` rows (icons, titles, subtitles, badges),
    /// hover/selection highlights, and proportional scrollbar.
    pub fn draw<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        rect: Rect,
        focused: bool,
    ) {
        if rect.w <= 16 || rect.h <= 16 {
            return;
        }

        if self.show_card {
            let bg = if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(164)
            } else {
                theme.surface.with_alpha(118)
            };
            painter.fill_rounded_rect(rect, 10, bg);
            painter.stroke_rounded_rect(
                rect,
                10,
                if focused {
                    theme.border_focus.with_alpha(200)
                } else if theme.is_light {
                    theme.border.with_alpha(78)
                } else {
                    Color::rgba(255, 255, 255, 26)
                },
            );
        }

        let (rows_r, sb_r, has_sb) = self.inner_rect(rect);
        let st = self.stride();
        let pill_h = (st - 4).max(20);
        let pill_r = if pill_h >= 34 { 9 } else { 7 };

        if self.items.is_empty() {
            painter.draw_text_centered(rows_r, &self.empty_text, theme.text_muted, 1);
            return;
        }

        painter.set_clip(Some(rows_r));
        for (abs_idx, item) in self.items.iter().enumerate() {
            let ry = rows_r.y + (abs_idx as i32) * st - self.scroll.offset;
            if ry + pill_h < rows_r.y {
                continue;
            }
            if ry > rows_r.bottom() {
                break;
            }
            let row_r = Rect::new(rows_r.x, ry + 2, rows_r.w, pill_h);
            let is_sel = self.selected == Some(abs_idx);
            let is_hov = self.hovered_row == Some(abs_idx);

            if is_sel {
                painter.fill_rounded_rect(
                    row_r,
                    pill_r,
                    theme.accent.with_alpha(if theme.is_light { 42 } else { 62 }),
                );
                painter.stroke_rounded_rect(row_r, pill_r, theme.accent.with_alpha(168));
                // Subtle vertical accent selection bar on left edge
                painter.fill_rounded_rect(
                    Rect::new(row_r.x + 2, row_r.y + 8, 3, (row_r.h - 16).max(6)),
                    2,
                    theme.accent,
                );
            } else if is_hov {
                painter.fill_rounded_rect(
                    row_r,
                    pill_r,
                    if theme.is_light {
                        Color::rgb(255, 255, 255).with_alpha(145)
                    } else {
                        Color::rgba(255, 255, 255, 24)
                    },
                );
            } else if abs_idx % 2 == 1 {
                painter.fill_rounded_rect(
                    row_r,
                    pill_r,
                    if theme.is_light {
                        theme.surface_alt.with_alpha(52)
                    } else {
                        Color::rgba(255, 255, 255, 9)
                    },
                );
            }

            let mut tx = row_r.x + 12;
            if let Some(ic) = item.icon {
                let isz = if row_r.h >= 34 { 22 } else { 16 };
                let iy = row_r.y + (row_r.h - isz) / 2;
                draw_icon(painter, theme, ic, row_r.x + 11, iy, isz, 255);
                tx = row_r.x + 11 + isz + 10;
            }

            let badge_w = if item.badge.is_empty() {
                0
            } else {
                (measure_text(&item.badge, 1) + 18).min(row_r.w / 2)
            };
            let title_max_w = (row_r.right() - tx - badge_w - 8).max(16);

            let title_fg = if let Some(c) = item.title_color {
                c
            } else if item.accent {
                theme.accent
            } else {
                theme.text_primary
            };

            if !item.subtitle.is_empty() && row_r.h >= 36 {
                let top_y = row_r.y + (row_r.h - 32) / 2;
                painter.draw_text(tx, top_y, &item.title, title_fg, title_max_w);
                painter.draw_text(
                    tx,
                    top_y + 17,
                    &item.subtitle,
                    theme.text_muted,
                    title_max_w,
                );
            } else {
                painter.draw_text(
                    tx,
                    row_r.y + (row_r.h - 16) / 2,
                    &item.title,
                    title_fg,
                    title_max_w,
                );
            }

            if !item.badge.is_empty() {
                let badge_fg = item.badge_color.unwrap_or(if is_sel {
                    theme.text_primary
                } else {
                    theme.text_muted
                });
                painter.draw_text_right(row_r, &item.badge, badge_fg, 1, 12);
            }
        }
        painter.set_clip(None);

        if has_sb {
            let mut sb_view = self.scroll.clone();
            sb_view.set_bounds(self.content_height(), rows_r.h);
            sb_view.draw_scrollbar(painter, theme, sb_r);
        }
    }

    /// Binds pointer input to a stateful [`UiContext`].
    pub fn handle_mouse_ctx(
        &mut self,
        id: WidgetId,
        ui: &mut UiContext,
        rect: Rect,
        ev: MouseInput,
    ) -> WidgetEvent {
        let (wev, inside, wants_focus, wants_press) = self.handle_pointer(
            rect,
            ev.x,
            ev.y,
            ev.left_pressed,
            ev.left_held,
            ev.left_released,
            ev.scroll_y,
        );
        if inside {
            ui.note_hover(id);
        }
        if wants_focus {
            ui.set_focus(Some(id));
        }
        match wants_press {
            Some(true) => ui.pressed = Some(id),
            Some(false) => ui.pressed = None,
            None => {}
        }
        if wev.is_dirty() {
            ui.mark_dirty();
        }
        wev
    }

    /// Binds keyboard navigation to a stateful [`UiContext`].
    pub fn handle_key_ctx(
        &mut self,
        id: WidgetId,
        ui: &UiContext,
        rect: Rect,
        ch: char,
    ) -> WidgetEvent {
        if !ui.is_focused(id) {
            return WidgetEvent::None;
        }
        self.handle_key(rect, ch)
    }

    /// Renders this `ListView` using [`UiContext`] focus state at screen offset `(ox, oy)`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_ctx<P: UiPainter>(
        &self,
        id: WidgetId,
        painter: &mut P,
        theme: &Theme,
        ui: &UiContext,
        rect: Rect,
        ox: i32,
        oy: i32,
    ) {
        self.draw(painter, theme, rect.offset(ox, oy), ui.is_focused(id));
    }
}
