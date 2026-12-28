//! # Artan UI Unified Scrollable Window TabStrip (`artan-ui/src/kit/tabstrip.rs`)
//!
//! Reusable horizontal CSD window tab bar shared across multi-tab Artan OS
//! applications (Notepad, File Manager, Terminal, and future tabbed apps).
//!
//! ## Behavior
//! - Tabs comfortably shrink from [`TAB_STRIP_MAX_W`] (`184px`) down to
//!   [`TAB_STRIP_MIN_W`] (`112px`) as more tabs are opened.
//! - Once tabs would shrink below [`TAB_STRIP_MIN_W`], the strip seamlessly
//!   switches into a clipped horizontal scroll viewport flanked by crisp `<`
//!   and `>` scroll buttons, with the `+` new-tab button permanently pinned on
//!   the right so it never disappears.
//! - Supports `<` / `>` button clicks, horizontal mouse-wheel scrolling over
//!   the tab strip, automatic scroll-to-active tab (`ensure_visible`), and
//!   strict viewport clipping for both hit-testing and rendering.

use alloc::vec::Vec;

use crate::color::{Color, Rect, Theme};
use crate::icons::{draw_outline_icon, IconId};
use crate::painter::UiPainter;
use crate::state::{PointerEvent, UiState, WidgetId};

/// Minimum readable tab stride (`108px` card + `4px` gap) before entering scroll mode.
pub const TAB_STRIP_MIN_W: i32 = 112;
/// Maximum single/few-tab stride (`180px` card + `4px` gap), matching Notepad's header.
pub const TAB_STRIP_MAX_W: i32 = 184;
/// Horizontal gap between adjacent tab cards.
pub const TAB_STRIP_GAP: i32 = 4;

const ARROW_W: i32 = 24;
const PLUS_W: i32 = 28;
const WHEEL_STEP_PX: i32 = 72;

const TAG_LEFT: u32 = 1;
const TAG_RIGHT: u32 = 2;
const TAG_NEW: u32 = 3;
const TAG_TAB: u32 = 4;
const TAG_CLOSE: u32 = 5;

#[inline]
const fn mix_id(base: WidgetId, tag: u32, idx: u32) -> WidgetId {
    let mut h = base ^ tag.wrapping_mul(0x9E37_79B9);
    h ^= idx;
    h = h.wrapping_mul(16_777_619);
    if h == 0 {
        1
    } else {
        h
    }
}

/// Borrowed descriptor for a single tab rendered by [`TabStrip`].
#[derive(Debug, Clone, Copy)]
pub struct TabStripItem<'a> {
    pub label: &'a str,
    pub icon: IconId,
}

/// Interaction outcome returned by [`TabStrip::interact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabStripAction {
    None,
    Select(usize),
    Close(usize),
    NewTab,
    Scrolled,
}

/// Computed pure-integer geometry for a [`TabStrip`] within a header `zone`.
#[derive(Debug, Clone, Copy)]
pub struct TabStripLayout {
    pub zone: Rect,
    pub viewport: Rect,
    pub scrollable: bool,
    pub tab_w: i32,
    pub content_w: i32,
    pub max_scroll: i32,
    pub scroll_x: i32,
    pub left_btn: Option<Rect>,
    pub right_btn: Option<Rect>,
    pub plus_btn: Option<Rect>,
}

impl TabStripLayout {
    /// Returns the unclipped visual card rectangle for tab `idx`.
    #[inline]
    pub fn tab_rect(&self, idx: usize) -> Rect {
        let x = self.viewport.x + (idx as i32) * self.tab_w - self.scroll_x;
        let w = (self.tab_w - TAB_STRIP_GAP).max(32);
        let h = (self.zone.h - 12).max(20);
        Rect::new(x, self.zone.y + 6, w, h)
    }

    /// Returns the `18×18` close (`×`) hit rectangle inside `tab_r`.
    #[inline]
    pub fn close_rect(&self, tab_r: Rect) -> Rect {
        Rect::new(tab_r.right() - 22, tab_r.y + (tab_r.h - 18) / 2, 18, 18)
    }

    #[inline]
    pub fn can_scroll_left(&self) -> bool {
        self.scrollable && self.scroll_x > 0
    }

    #[inline]
    pub fn can_scroll_right(&self) -> bool {
        self.scrollable && self.scroll_x < self.max_scroll
    }

    /// Returns interactive rectangles that should be excluded from CSD window dragging.
    ///
    /// When not scrolling, empty space to the right of the `+` button stays draggable.
    pub fn exclude_rects(&self) -> Vec<Rect> {
        let mut out = Vec::with_capacity(4);
        if self.scrollable {
            if let Some(r) = self.left_btn {
                out.push(r);
            }
            out.push(self.viewport);
            if let Some(r) = self.right_btn {
                out.push(r);
            }
            if let Some(r) = self.plus_btn {
                out.push(r);
            }
        } else {
            if self.content_w > 0 {
                out.push(Rect::new(
                    self.viewport.x,
                    self.zone.y,
                    self.content_w.min(self.viewport.w),
                    self.zone.h,
                ));
            }
            if let Some(r) = self.plus_btn {
                out.push(r);
            }
        }
        out
    }
}

/// Stateful, scrollable CSD window tab strip component.
#[derive(Debug, Clone)]
pub struct TabStrip {
    base_id: WidgetId,
    pub scroll_x: i32,
    pub min_tab_w: i32,
    pub max_tab_w: i32,
}

impl TabStrip {
    /// Creates a new [`TabStrip`] anchored to a unique deterministic `base_id`.
    #[inline]
    pub const fn new(base_id: WidgetId) -> Self {
        Self {
            base_id,
            scroll_x: 0,
            min_tab_w: TAB_STRIP_MIN_W,
            max_tab_w: TAB_STRIP_MAX_W,
        }
    }

    #[inline]
    pub const fn id_scroll_left(&self) -> WidgetId {
        mix_id(self.base_id, TAG_LEFT, 0)
    }

    #[inline]
    pub const fn id_scroll_right(&self) -> WidgetId {
        mix_id(self.base_id, TAG_RIGHT, 0)
    }

    #[inline]
    pub const fn id_new_tab(&self) -> WidgetId {
        mix_id(self.base_id, TAG_NEW, 0)
    }

    #[inline]
    pub const fn id_tab(&self, idx: usize) -> WidgetId {
        mix_id(self.base_id, TAG_TAB, idx as u32)
    }

    #[inline]
    pub const fn id_tab_close(&self, idx: usize) -> WidgetId {
        mix_id(self.base_id, TAG_CLOSE, idx as u32)
    }

    /// Computes exact tab, scroll-arrow, viewport, and `+` button geometry inside `zone`.
    pub fn layout(&self, zone: Rect, count: usize, allow_new: bool) -> TabStripLayout {
        let min_w = self.min_tab_w.max(48);
        let max_w = self.max_tab_w.max(min_w);
        let plus_w = if allow_new { PLUS_W } else { 0 };
        let plus_gap = if allow_new { 6 } else { 0 };
        let avail_plain = (zone.w - plus_w - plus_gap).max(48);
        let n = count as i32;
        let min_total = if n > 0 {
            n * min_w - TAB_STRIP_GAP
        } else {
            0
        };
        let btn_y = zone.y + (zone.h - 28) / 2;
        let scrollable = n > 0 && min_total > avail_plain && zone.w >= ARROW_W * 2 + plus_w + 68;

        if !scrollable {
            let tab_w = if n > 0 {
                ((avail_plain + TAB_STRIP_GAP) / n).clamp(44.min(min_w), max_w)
            } else {
                max_w
            };
            let content_w = if n > 0 {
                (n * tab_w - TAB_STRIP_GAP).max(0)
            } else {
                0
            };
            let viewport = Rect::new(zone.x, zone.y, avail_plain.min(zone.w.max(0)), zone.h);
            let plus_btn = if allow_new {
                let px = if n > 0 {
                    (zone.x + content_w + 6).min(zone.right() - PLUS_W)
                } else {
                    zone.x
                };
                Some(Rect::new(px.max(zone.x), btn_y, PLUS_W, 28))
            } else {
                None
            };
            TabStripLayout {
                zone,
                viewport,
                scrollable: false,
                tab_w,
                content_w,
                max_scroll: 0,
                scroll_x: 0,
                left_btn: None,
                right_btn: None,
                plus_btn,
            }
        } else {
            let left_r = Rect::new(zone.x, btn_y, ARROW_W, 28);
            let plus_btn = if allow_new {
                Some(Rect::new(zone.right() - PLUS_W, btn_y, PLUS_W, 28))
            } else {
                None
            };
            let right_x = if allow_new {
                zone.right() - PLUS_W - 4 - ARROW_W
            } else {
                zone.right() - ARROW_W
            };
            let right_r = Rect::new(right_x.max(left_r.right() + 4), btn_y, ARROW_W, 28);
            let vp_x = left_r.right() + 4;
            let vp_w = (right_r.x - 4 - vp_x).max(40);
            let viewport = Rect::new(vp_x, zone.y, vp_w, zone.h);
            let tab_w = min_w;
            let content_w = (n * tab_w - TAB_STRIP_GAP).max(0);
            let max_scroll = (content_w - vp_w).max(0);
            let scroll_x = self.scroll_x.clamp(0, max_scroll);
            TabStripLayout {
                zone,
                viewport,
                scrollable: true,
                tab_w,
                content_w,
                max_scroll,
                scroll_x,
                left_btn: Some(left_r),
                right_btn: Some(right_r),
                plus_btn,
            }
        }
    }

    /// Clamps `scroll_x` cleanly after window resize or tab count changes.
    pub fn clamp_scroll(&mut self, zone: Rect, count: usize, allow_new: bool) {
        let lay = self.layout(zone, count, allow_new);
        self.scroll_x = lay.scroll_x;
    }

    /// Adjusts `scroll_x` minimally so `active_idx` is fully visible inside the viewport.
    pub fn ensure_visible(
        &mut self,
        zone: Rect,
        count: usize,
        active_idx: usize,
        allow_new: bool,
    ) {
        let lay = self.layout(zone, count, allow_new);
        if !lay.scrollable || count == 0 {
            self.scroll_x = 0;
            return;
        }
        let idx = active_idx.min(count - 1) as i32;
        let tab_left = idx * lay.tab_w;
        let tab_right = tab_left + (lay.tab_w - TAB_STRIP_GAP).max(32);
        let mut sx = lay.scroll_x;
        if tab_left < sx {
            sx = tab_left;
        } else if tab_right > sx + lay.viewport.w {
            sx = tab_right - lay.viewport.w;
        }
        self.scroll_x = sx.clamp(0, lay.max_scroll);
    }

    /// Handles mouse-wheel horizontal scrolling when cursor `(mx, my)` is inside `zone`.
    pub fn scroll_wheel(
        &mut self,
        zone: Rect,
        count: usize,
        allow_new: bool,
        mx: i32,
        my: i32,
        delta_y: i32,
    ) -> bool {
        if !zone.contains(mx, my) {
            return false;
        }
        let lay = self.layout(zone, count, allow_new);
        if !lay.scrollable {
            self.scroll_x = 0;
            return false;
        }
        let next = (lay.scroll_x + delta_y * WHEEL_STEP_PX).clamp(0, lay.max_scroll);
        let changed = next != self.scroll_x;
        self.scroll_x = next;
        changed
    }

    /// Evaluates pointer interaction across `<`, `>`, `+`, tab close, and tab select buttons.
    pub fn interact(
        &mut self,
        zone: Rect,
        count: usize,
        allow_new: bool,
        allow_close: bool,
        ui: &mut UiState,
        ev: PointerEvent,
    ) -> (bool, TabStripAction) {
        let lay = self.layout(zone, count, allow_new);
        self.scroll_x = lay.scroll_x;

        if let Some(lr) = lay.left_btn {
            if lay.can_scroll_left() && ui.interact(self.id_scroll_left(), lr, ev) {
                self.scroll_x = (lay.scroll_x - lay.tab_w).max(0);
                return (true, TabStripAction::Scrolled);
            }
        }
        if let Some(rr) = lay.right_btn {
            if lay.can_scroll_right() && ui.interact(self.id_scroll_right(), rr, ev) {
                self.scroll_x = (lay.scroll_x + lay.tab_w).min(lay.max_scroll);
                return (true, TabStripAction::Scrolled);
            }
        }
        if let Some(pr) = lay.plus_btn {
            if ui.interact(self.id_new_tab(), pr, ev) {
                return (true, TabStripAction::NewTab);
            }
        }

        let (mx, my) = ev.coords();
        if lay.viewport.contains(mx, my) {
            let multi = allow_close && count > 1;
            for i in 0..count {
                let tab_r = lay.tab_rect(i);
                let vis_tab = tab_r.intersect(lay.viewport);
                if vis_tab.w <= 0 || vis_tab.h <= 0 || !vis_tab.contains(mx, my) {
                    continue;
                }
                if multi {
                    let close_r = lay.close_rect(tab_r);
                    let vis_close = close_r.intersect(lay.viewport);
                    if vis_close.w >= 10 && vis_close.contains(mx, my) {
                        if ui.interact(self.id_tab_close(i), vis_close, ev) {
                            return (true, TabStripAction::Close(i));
                        }
                        return (false, TabStripAction::None);
                    }
                }
                if ui.interact(self.id_tab(i), vis_tab, ev) {
                    self.ensure_visible(zone, count, i, allow_new);
                    return (true, TabStripAction::Select(i));
                }
                return (false, TabStripAction::None);
            }
        }

        (false, TabStripAction::None)
    }

    /// Renders `<` scroll button, clipped tab cards, `>` scroll button, and `+` button.
    #[allow(clippy::too_many_arguments)]
    pub fn draw<P: UiPainter>(
        &self,
        painter: &mut P,
        theme: &Theme,
        ui: &UiState,
        zone: Rect,
        items: &[TabStripItem<'_>],
        active_idx: usize,
        allow_new: bool,
        allow_close: bool,
    ) {
        let lay = self.layout(zone, items.len(), allow_new);

        // 1. Optional Scroll-Left (`<`) button
        if let Some(lr) = lay.left_btn {
            Self::draw_scroll_arrow(
                painter,
                theme,
                ui,
                self.id_scroll_left(),
                lr,
                IconId::ChevronLeft,
                lay.can_scroll_left(),
            );
        }

        // 2. Clipped horizontal tab viewport
        if !items.is_empty() && lay.viewport.w > 0 && lay.viewport.h > 0 {
            painter.set_clip(Some(lay.viewport));
            let multi = allow_close && items.len() > 1;
            for (i, item) in items.iter().enumerate() {
                let r = lay.tab_rect(i);
                if r.right() <= lay.viewport.x || r.x >= lay.viewport.right() {
                    continue;
                }
                let is_active = i == active_idx;
                let is_hov = ui.is_hovered(self.id_tab(i));

                if is_active {
                    let bg = if theme.is_light {
                        Color::rgb(255, 255, 255).with_alpha(206)
                    } else {
                        theme.surface_alt.mix(theme.accent, 14).with_alpha(152)
                    };
                    let rim = if theme.is_light {
                        theme.border.with_alpha(96)
                    } else {
                        Color::rgba(255, 255, 255, 44)
                    };
                    painter.fill_rounded_rect(r, 9, bg);
                    painter.stroke_rounded_rect(r, 9, rim);
                    let bar_w = (r.w - 20).max(16);
                    painter.fill_rounded_rect(
                        Rect::new(r.x + (r.w - bar_w) / 2, r.bottom() - 3, bar_w, 2),
                        1,
                        theme.accent,
                    );
                } else if is_hov {
                    painter.fill_rounded_rect(
                        r,
                        9,
                        if theme.is_light {
                            Color::rgba(0, 0, 0, 12)
                        } else {
                            Color::rgba(255, 255, 255, 18)
                        },
                    );
                }

                let ic_col = if is_active {
                    theme.accent
                } else {
                    theme.text_muted
                };
                draw_outline_icon(
                    painter,
                    item.icon,
                    r.x + 10,
                    r.y + (r.h - 14) / 2,
                    14,
                    ic_col,
                    235,
                );

                let right_pad = if multi { 26 } else { 10 };
                let tx = r.x + 29;
                let max_tw = (r.right() - right_pad - tx).max(18);
                let fg = if is_active {
                    theme.text_primary
                } else {
                    theme.text_primary.mix(theme.text_muted, 92)
                };
                painter.draw_text(tx, r.y + (r.h - 16) / 2, item.label, fg, max_tw);

                if multi {
                    let cr = lay.close_rect(r);
                    let chov = ui.is_hovered(self.id_tab_close(i));
                    if chov {
                        painter.fill_rounded_rect(
                            cr,
                            5,
                            if theme.is_light {
                                Color::rgba(0, 0, 0, 18)
                            } else {
                                Color::rgba(255, 255, 255, 32)
                            },
                        );
                    }
                    let ccol = if chov {
                        theme.text_primary
                    } else {
                        theme.text_muted
                    };
                    draw_outline_icon(
                        painter,
                        IconId::Close,
                        cr.x + (cr.w - 11) / 2,
                        cr.y + (cr.h - 11) / 2,
                        11,
                        ccol,
                        230,
                    );
                }
            }

            // Subtle 1px edge hairline markers when tabs extend past viewport boundaries
            let edge_col = if theme.is_light {
                theme.border.with_alpha(90)
            } else {
                Color::rgba(255, 255, 255, 34)
            };
            if lay.can_scroll_left() {
                painter.fill_rect(
                    Rect::new(lay.viewport.x, lay.zone.y + 8, 1, (lay.zone.h - 16).max(8)),
                    edge_col,
                );
            }
            if lay.can_scroll_right() {
                painter.fill_rect(
                    Rect::new(
                        lay.viewport.right() - 1,
                        lay.zone.y + 8,
                        1,
                        (lay.zone.h - 16).max(8),
                    ),
                    edge_col,
                );
            }
            painter.set_clip(None);
        }

        // 3. Optional Scroll-Right (`>`) button
        if let Some(rr) = lay.right_btn {
            Self::draw_scroll_arrow(
                painter,
                theme,
                ui,
                self.id_scroll_right(),
                rr,
                IconId::ChevronRight,
                lay.can_scroll_right(),
            );
        }

        // 4. Permanently accessible `+` New Tab button (crisp 11×11 geometric cross)
        if let Some(plus_r) = lay.plus_btn {
            let phov = ui.is_hovered(self.id_new_tab());
            if phov {
                painter.fill_rounded_rect(
                    plus_r,
                    7,
                    if theme.is_light {
                        Color::rgba(0, 0, 0, 14)
                    } else {
                        Color::rgba(255, 255, 255, 24)
                    },
                );
            }
            let pcol = if phov {
                theme.text_primary
            } else {
                theme.text_muted
            };
            let cx = plus_r.x + plus_r.w / 2;
            let cy = plus_r.y + plus_r.h / 2;
            painter.fill_rect(Rect::new(cx - 5, cy - 1, 11, 2), pcol);
            painter.fill_rect(Rect::new(cx - 1, cy - 5, 2, 11), pcol);
        }
    }

    fn draw_scroll_arrow<P: UiPainter>(
        painter: &mut P,
        theme: &Theme,
        ui: &UiState,
        id: WidgetId,
        rect: Rect,
        icon: IconId,
        enabled: bool,
    ) {
        let hov = enabled && ui.is_hovered(id);
        if hov {
            painter.fill_rounded_rect(
                rect,
                7,
                if theme.is_light {
                    Color::rgba(0, 0, 0, 14)
                } else {
                    Color::rgba(255, 255, 255, 24)
                },
            );
        }
        let (fg, alpha) = if !enabled {
            (theme.text_muted, 84)
        } else if hov {
            (theme.text_primary, 255)
        } else {
            (theme.text_muted, 235)
        };
        draw_outline_icon(
            painter,
            icon,
            rect.x + (rect.w - 14) / 2,
            rect.y + (rect.h - 14) / 2,
            14,
            fg,
            alpha,
        );
    }
}
