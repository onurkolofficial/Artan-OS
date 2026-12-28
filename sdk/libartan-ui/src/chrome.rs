//! # Artan UI Custom Window Chrome (CSD) & Drag Regions (`sdk/libartan-ui/src/chrome.rs`)
//!
//! Client-Side Decorated (`win_flags::HIDE_TITLEBAR`) window header & Chrome-style
//! tab strip (`CsdState`), plus empty-area dragging (`DragRegionState`).

use alloc::vec::Vec;
use artan_ui::{PointerEvent, UiState, WidgetId};
use libartan::uptime_ms;

use crate::app::{ArtanWindow, Theme};
use crate::canvas::{Canvas, Color, Rect};

/// Standard height of an Artan UI Client-Side Decorated window header (`44px`, matching classic `TITLE_BAR_H`).
pub const CSD_HEADER_H: i32 = 44;

const ID_CSD_MIN: WidgetId = 900_001;
const ID_CSD_MAX: WidgetId = 900_002;
const ID_CSD_CLOSE: WidgetId = 900_003;
const ID_CSD_NEW_TAB: WidgetId = 900_004;
const ID_CSD_TAB_BASE: WidgetId = 900_100;
const ID_CSD_TAB_CLOSE_BASE: WidgetId = 900_200;

const DBLCLICK_MS: u64 = 380;

/// Events emitted by [`CsdState::interact_tabs`] or [`CsdState::interact_header`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CsdAction {
    None,
    TabSelected(usize),
    TabClosed(usize),
    NewTab,
}

/// Manages double-click maximization, window controls, and Chrome-style tab interactions in CSD windows.
#[derive(Debug, Clone, Default)]
pub struct CsdState {
    last_drag_click_ms: u64,
}

impl CsdState {
    pub const fn new() -> Self {
        Self {
            last_drag_click_ms: 0,
        }
    }

    #[inline]
    pub fn header_rect(win_w: i32) -> Rect {
        Rect::new(0, 0, win_w.max(1), CSD_HEADER_H)
    }

    #[inline]
    fn min_btn(win_w: i32) -> Rect {
        Rect::new(win_w - 106, 8, 28, 28)
    }

    #[inline]
    fn max_btn(win_w: i32) -> Rect {
        Rect::new(win_w - 72, 8, 28, 28)
    }

    #[inline]
    fn close_btn(win_w: i32) -> Rect {
        Rect::new(win_w - 38, 8, 28, 28)
    }

    /// Evaluates pointer events on a simple CSD title header (`title` + optional custom controls inside
    /// `exclude_rects`). Clicking any remaining empty header space immediately initiates native window
    /// dragging (`win.beginWindowDrag()`); double-clicking toggles maximize; right-clicking opens
    /// Artan OS's native Window Actions menu.
    pub fn interact_header(
        &mut self,
        win: &mut ArtanWindow,
        ui: &mut UiState,
        ev: PointerEvent,
        exclude_rects: &[Rect],
    ) -> bool {
        let w = win.width();
        let hdr = Self::header_rect(w);

        if ui.interact(ID_CSD_MIN, Self::min_btn(w), ev) {
            win.minimize();
            return true;
        }
        if ui.interact(ID_CSD_MAX, Self::max_btn(w), ev) {
            win.toggleMaximize();
            return true;
        }
        if ui.interact(ID_CSD_CLOSE, Self::close_btn(w), ev) {
            win.signalCloseRequest();
            return true;
        }

        let (mx, my) = ev.coords();
        if hdr.contains(mx, my)
            && !Self::min_btn(w).contains(mx, my)
            && !Self::max_btn(w).contains(mx, my)
            && !Self::close_btn(w).contains(mx, my)
            && !exclude_rects.iter().any(|r| r.contains(mx, my))
        {
            match ev {
                PointerEvent::Down { button: 1, .. } => {
                    let now = uptime_ms();
                    if now.saturating_sub(self.last_drag_click_ms) <= DBLCLICK_MS {
                        self.last_drag_click_ms = 0;
                        win.toggleMaximize();
                    } else {
                        self.last_drag_click_ms = now;
                        win.beginWindowDrag();
                    }
                    return true;
                }
                PointerEvent::Down { button: 2, .. } => {
                    win.openWindowMenu();
                    return true;
                }
                _ => {}
            }
        }
        false
    }

    /// Computes layout `(tab_rects, close_rects, new_tab_rect)` for a Chrome-style CSD tab header.
    pub fn tab_layout(win_w: i32, tab_count: usize, allow_new: bool) -> (Vec<Rect>, Vec<Rect>, Rect) {
        let left_pad = 10;
        let right_limit = (win_w - 122).max(left_pad + 60);
        let plus_reserve = if allow_new { 36 } else { 0 };
        let avail = (right_limit - left_pad - plus_reserve).max(48);
        let n = tab_count.max(1) as i32;
        let tab_w = (avail / n).clamp(64, 176);

        let mut tabs = Vec::with_capacity(tab_count);
        let mut closes = Vec::with_capacity(tab_count);
        let mut x = left_pad;
        for _ in 0..tab_count {
            let r = Rect::new(x, 7, tab_w - 4, CSD_HEADER_H - 9);
            let cr = Rect::new(r.right() - 24, r.y + (r.h - 20) / 2, 20, 20);
            tabs.push(r);
            closes.push(cr);
            x += tab_w;
        }
        let plus_r = if allow_new {
            Rect::new((x + 2).min(right_limit - 30), 8, 28, 28)
        } else {
            Rect::default()
        };
        (tabs, closes, plus_r)
    }

    /// Evaluates Chrome-style CSD tabs (`+` new tab, `×` close tab, switch tab, empty-space drag & dblclick).
    pub fn interact_tabs(
        &mut self,
        win: &mut ArtanWindow,
        ui: &mut UiState,
        ev: PointerEvent,
        tab_count: usize,
        allow_new: bool,
        allow_close: bool,
    ) -> CsdAction {
        let w = win.width();
        let (tabs, closes, plus_r) = Self::tab_layout(w, tab_count, allow_new);

        if ui.interact(ID_CSD_MIN, Self::min_btn(w), ev) {
            win.minimize();
            return CsdAction::None;
        }
        if ui.interact(ID_CSD_MAX, Self::max_btn(w), ev) {
            win.toggleMaximize();
            return CsdAction::None;
        }
        if ui.interact(ID_CSD_CLOSE, Self::close_btn(w), ev) {
            win.signalCloseRequest();
            return CsdAction::None;
        }
        if allow_new && ui.interact(ID_CSD_NEW_TAB, plus_r, ev) {
            return CsdAction::NewTab;
        }

        let (mx, my) = ev.coords();
        for i in 0..tab_count {
            if allow_close && tab_count > 1 && closes[i].contains(mx, my) {
                if ui.interact(ID_CSD_TAB_CLOSE_BASE + i as WidgetId, closes[i], ev) {
                    return CsdAction::TabClosed(i);
                }
                return CsdAction::None;
            }
            if ui.interact(ID_CSD_TAB_BASE + i as WidgetId, tabs[i], ev) {
                return CsdAction::TabSelected(i);
            }
        }

        let hdr = Self::header_rect(w);
        if hdr.contains(mx, my)
            && !Self::min_btn(w).contains(mx, my)
            && !Self::max_btn(w).contains(mx, my)
            && !Self::close_btn(w).contains(mx, my)
            && !(allow_new && plus_r.contains(mx, my))
            && !tabs.iter().any(|r| r.contains(mx, my))
        {
            match ev {
                PointerEvent::Down { button: 1, .. } => {
                    let now = uptime_ms();
                    if now.saturating_sub(self.last_drag_click_ms) <= DBLCLICK_MS {
                        self.last_drag_click_ms = 0;
                        win.toggleMaximize();
                    } else {
                        self.last_drag_click_ms = now;
                        win.beginWindowDrag();
                    }
                }
                PointerEvent::Down { button: 2, .. } => {
                    win.openWindowMenu();
                }
                _ => {}
            }
        }
        CsdAction::None
    }

    /// Renders the detached CSD window controls (`-`, maximize/restore, close) on a custom bar.
    pub fn draw_window_controls(canvas: &mut Canvas<'_>, theme: &Theme, ui: &UiState) {
        Self::draw_window_controls_inner(canvas, theme, ui);
    }

    fn draw_window_controls_inner(canvas: &mut Canvas<'_>, theme: &Theme, ui: &UiState) {
        let w = canvas.width();
        let min_r = Self::min_btn(w);
        let max_r = Self::max_btn(w);
        let cls_r = Self::close_btn(w);

        let hov_bg = if theme.is_light {
            theme.surface_alt.with_alpha(190)
        } else {
            Color::rgba(255, 255, 255, 36)
        };
        let fg_norm = theme.text_primary.mix(theme.text_muted, 92);
        let fg_hov = if theme.is_light {
            theme.accent
        } else {
            Color::rgb(255, 255, 255)
        };

        let min_h = ui.is_hovered(ID_CSD_MIN);
        if min_h {
            canvas.fill_rounded_rect(min_r, 8, hov_bg);
        }
        canvas.fill_rect(
            Rect::new(min_r.x + 9, min_r.y + 14, 10, if min_h { 2 } else { 1 }),
            if min_h { fg_hov } else { fg_norm },
        );

        let max_h = ui.is_hovered(ID_CSD_MAX);
        if max_h {
            canvas.fill_rounded_rect(max_r, 8, hov_bg);
        }
        canvas.stroke_rounded_rect(
            Rect::new(max_r.x + 9, max_r.y + 9, 10, 10),
            2,
            if max_h { fg_hov } else { fg_norm },
        );

        let cls_h = ui.is_hovered(ID_CSD_CLOSE);
        if cls_h {
            canvas.fill_rounded_rect(cls_r, 8, theme.danger_red);
        }
        let xfg = if cls_h {
            Color::rgb(255, 255, 255)
        } else {
            fg_norm.mix(theme.danger_red, 48)
        };
        for i in 0..8 {
            canvas.fill_rect(Rect::new(cls_r.x + 10 + i, cls_r.y + 10 + i, 1, 2), xfg);
            canvas.fill_rect(Rect::new(cls_r.x + 17 - i, cls_r.y + 10 + i, 1, 2), xfg);
        }
    }

    /// Renders a sleek translucent frosted-glass Artan UI CSD header bar (`title`, optional `badge`, and `— □ ×`).
    pub fn draw_header(
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        ui: &UiState,
        title: &str,
        badge: &str,
    ) {
        let w = canvas.width();
        let bar = Self::header_rect(w);
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(118)
        } else {
            Color::rgb(32, 42, 64).with_alpha(84)
        };
        canvas.fill_rect(bar, bg);
        canvas.fill_rect(
            Rect::new(0, CSD_HEADER_H - 1, w, 1),
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 26)
            },
        );

        canvas.fill_circle(18, CSD_HEADER_H / 2, 4, theme.accent);
        let max_tw = (w - 150).max(40);
        canvas.draw_text(30, (CSD_HEADER_H - 16) / 2, title, theme.text_primary, max_tw);

        if !badge.is_empty() {
            let tw = Canvas::measure_text(title, 1);
            let bx = 30 + tw + 12;
            let bw = Canvas::measure_text(badge, 1) + 16;
            if bx + bw < w - 120 {
                let br = Rect::new(bx, (CSD_HEADER_H - 22) / 2, bw, 22);
                canvas.fill_rounded_rect(
                    br,
                    10,
                    theme.accent.with_alpha(if theme.is_light { 42 } else { 52 }),
                );
                canvas.draw_text_centered(
                    br,
                    badge,
                    theme.accent.lighten(if theme.is_light { 0 } else { 22 }),
                    1,
                );
            }
        }

        Self::draw_window_controls(canvas, theme, ui);
    }

    /// Renders a translucent Google Chrome–style integrated CSD tab header bar (`tabs`, `+`, `×`, and `— □ ×`).
    pub fn draw_tabs(
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        ui: &UiState,
        titles: &[&str],
        active_idx: usize,
        allow_new: bool,
        allow_close: bool,
    ) {
        let w = canvas.width();
        let bar = Self::header_rect(w);
        let strip_bg = if theme.is_light {
            theme.surface_alt.with_alpha(96)
        } else {
            theme.bg.with_alpha(86)
        };
        canvas.fill_rect(bar, strip_bg);
        canvas.fill_rect(
            Rect::new(0, CSD_HEADER_H - 1, w, 1),
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 28)
            },
        );

        let (tabs, closes, plus_r) = Self::tab_layout(w, titles.len(), allow_new);
        let inactive_fg = theme.text_primary.mix(theme.text_muted, 110);
        for (i, title) in titles.iter().enumerate() {
            let r = tabs[i];
            let is_act = i == active_idx;
            let is_hov = ui.is_hovered(ID_CSD_TAB_BASE + i as WidgetId);
            if is_act {
                let tab_bg = if theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(205)
                } else {
                    theme.surface_alt.lighten(12).with_alpha(152)
                };
                canvas.fill_rounded_rect(Rect::new(r.x, r.y, r.w, r.h + 4), 9, tab_bg);
                canvas.stroke_rounded_rect(
                    Rect::new(r.x, r.y, r.w, r.h + 4),
                    9,
                    if theme.is_light {
                        theme.border.with_alpha(80)
                    } else {
                        Color::rgba(255, 255, 255, 36)
                    },
                );
                canvas.fill_rect(
                    Rect::new(r.x + 12, r.y + 1, (r.w - 24).max(8), 2),
                    theme.accent,
                );
            } else if is_hov {
                canvas.fill_rounded_rect(
                    r,
                    8,
                    if theme.is_light {
                        Color::rgb(255, 255, 255).with_alpha(120)
                    } else {
                        Color::rgba(255, 255, 255, 28)
                    },
                );
            }
            let text_max = (r.w - if allow_close && titles.len() > 1 { 34 } else { 16 }).max(16);
            canvas.draw_text(
                r.x + 10,
                r.y + (r.h - 16) / 2,
                title,
                if is_act || is_hov {
                    theme.text_primary
                } else {
                    inactive_fg
                },
                text_max,
            );
            if allow_close && titles.len() > 1 {
                let cr = closes[i];
                let chov = ui.is_hovered(ID_CSD_TAB_CLOSE_BASE + i as WidgetId);
                if chov {
                    canvas.fill_rounded_rect(cr, 6, theme.danger_red.with_alpha(195));
                }
                canvas.draw_text_centered(
                    cr,
                    "x",
                    if chov {
                        Color::rgb(255, 255, 255)
                    } else {
                        inactive_fg
                    },
                    1,
                );
            }
        }

        if allow_new && plus_r.w > 0 {
            let ph = ui.is_hovered(ID_CSD_NEW_TAB);
            if ph {
                canvas.fill_rounded_rect(plus_r, 8, theme.surface_alt.with_alpha(190));
            }
            canvas.draw_text_centered(
                plus_r,
                "+",
                if ph {
                    theme.text_primary
                } else {
                    theme.text_muted
                },
                1,
            );
        }

        Self::draw_window_controls_inner(canvas, theme, ui);
    }
}

/// Free-Area Window Dragging helper: attach to any empty region (sidebar footer,
/// toolbar background, header margin, or blank canvas) so clicking & holding moves the window.
#[derive(Debug, Clone, Default)]
pub struct DragRegionState {
    last_click_ms: u64,
}

impl DragRegionState {
    pub const fn new() -> Self {
        Self { last_click_ms: 0 }
    }

    /// Triggers native `win.beginWindowDrag()` on left-press inside `region` (when not covered by `exclude`).
    pub fn interact(
        &mut self,
        win: &mut ArtanWindow,
        region: Rect,
        ev: PointerEvent,
        exclude: &[Rect],
        allow_dblclick_max: bool,
    ) -> bool {
        let (mx, my) = ev.coords();
        if !region.contains(mx, my) || exclude.iter().any(|r| r.contains(mx, my)) {
            return false;
        }
        if let PointerEvent::Down { button: 1, .. } = ev {
            let now = uptime_ms();
            if allow_dblclick_max && now.saturating_sub(self.last_click_ms) <= DBLCLICK_MS {
                self.last_click_ms = 0;
                win.toggleMaximize();
            } else {
                self.last_click_ms = now;
                win.beginWindowDrag();
            }
            return true;
        }
        false
    }
}
