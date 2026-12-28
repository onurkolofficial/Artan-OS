//! # Artan UI Live-Preview `Alt+Tab` Task Switcher (`kernel/src/ui/task_switcher.rs`)
//!
//! Centered frosted-glass `Layer 5` window switcher displaying live miniature
//! previews of all open and minimized windows in Most-Recently-Used (`MRU`) order:
//! - **`Alt+Tab` / `Alt+Shift+Tab`:** Opens the switcher (pre-selecting the previous MRU
//!   window) and cycles forward or backward across live preview cards.
//! - **`Left` / `Right` / `Up` / `Down`:** Navigates the preview grid while open.
//! - **`Alt` Release or `Enter`:** Commits selection, focusing/unminimizing the chosen window.
//! - **`Esc` or Outside Click:** Cancels without changing focus.
//! - **Mouse Hover & Click:** Hovering highlights a card; clicking switches immediately.

use alloc::format;
use alloc::vec::Vec;

use crate::drivers::timer;
use crate::framebuffer::RgbColor;
use crate::serial_println;
use crate::ui::animation::{
    blend_rgb_u8, lerp_u8, modulate_alpha, Easing, HoverTransition, ScalarTween,
};
use crate::ui::compositor::{Compositor, UI_CHAR_W};
use crate::ui::effects::{self, GlassStyle};
use crate::ui::icons;
use crate::image::ImageBuffer;
use crate::ui::lifecycle::WindowId;
use crate::ui::panel::PanelWindowEntry;
use crate::ui::theme::{ArtanTheme, Rect};

/// Maximum preview cards rendered per row inside the centered switcher panel.
const MAX_COLS: usize = 4;

/// Maximum total preview cards displayed simultaneously (`2 rows x 4 cols`).
const MAX_CARDS: usize = 8;

/// Individual preview card outer width & height in pixels (matches `212x124` live thumbs 1:1).
const CARD_W: i32 = 228;
const CARD_H: i32 = 178;
const CARD_GAP: i32 = 12;
const PANEL_PAD_X: i32 = 16;
const PANEL_HEADER_H: i32 = 36;
const PANEL_FOOTER_H: i32 = 28;

/// Outcome of a mouse click while the `Alt+Tab` switcher is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitcherClick {
    /// Clicked a preview card -> commit & focus this window immediately.
    SelectWindow(WindowId),
    /// Clicked non-card background inside the switcher -> keep open.
    ConsumedInside,
    /// Clicked outside the switcher -> cancel & close.
    ClickedOutside,
}

/// Manages `Alt+Tab` switcher state, MRU snapshot, smooth open/close fade, and rendering.
pub struct TaskSwitcher {
    open: bool,
    entries: Vec<PanelWindowEntry>,
    selected_idx: usize,
    hovered_idx: Option<usize>,
    reveal: ScalarTween,
    sel_anim: HoverTransition<usize>,
}

impl TaskSwitcher {
    /// Creates a closed `TaskSwitcher`.
    pub fn new() -> Self {
        Self {
            open: false,
            entries: Vec::new(),
            selected_idx: 0,
            hovered_idx: None,
            reveal: ScalarTween::settled(0),
            sel_anim: HoverTransition::new(8, 10),
        }
    }

    /// Returns `true` when the `Alt+Tab` switcher is actively open and capturing navigation.
    #[inline]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// Returns `true` while open/close opacity or card selection transitions are animating.
    #[inline]
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.reveal.is_active(now_tick) || self.sel_anim.is_active(now_tick)
    }

    /// Returns the currently highlighted `WindowId` while the switcher is open.
    pub fn selected_window_id(&self) -> Option<WindowId> {
        if self.open {
            self.entries.get(self.selected_idx).map(|e| e.id)
        } else {
            None
        }
    }

    /// Opens the switcher (snapshotting `mru_entries`) or advances selection if already open.
    /// `reverse = false` cycles forward (`Alt+Tab`), `reverse = true` cycles backward (`Alt+Shift+Tab`).
    pub fn step(&mut self, mru_entries: Vec<PanelWindowEntry>, reverse: bool, now_tick: u64) -> bool {
        if mru_entries.is_empty() {
            return false;
        }

        if !self.open {
            let mut capped = mru_entries;
            if capped.len() > MAX_CARDS {
                capped.truncate(MAX_CARDS);
            }
            let count = capped.len();
            self.entries = capped;
            self.selected_idx = if count == 1 {
                0
            } else if reverse {
                count - 1
            } else {
                1
            };
            self.hovered_idx = None;
            self.sel_anim.snap_clear();
            let _ = self.sel_anim.set(Some(self.selected_idx), now_tick);
            self.open = true;
            self.reveal.retarget(255, now_tick, 12, Easing::CubicOut);
            serial_println!(
                "[SWITCHER] Opened Alt+Tab ({} windows, selected=#{} '{}').",
                count,
                self.entries[self.selected_idx].id,
                self.entries[self.selected_idx].title
            );
            return true;
        }

        let count = self.entries.len();
        if count == 0 {
            self.open = false;
            return false;
        }
        if reverse {
            self.selected_idx = if self.selected_idx == 0 {
                count - 1
            } else {
                self.selected_idx - 1
            };
        } else {
            self.selected_idx = (self.selected_idx + 1) % count;
        }
        self.hovered_idx = None;
        let _ = self.sel_anim.set(Some(self.selected_idx), now_tick);
        true
    }

    /// Moves selection in 2D grid directions (`dx`, `dy`) via keyboard arrow keys.
    pub fn move_grid(&mut self, dx: i32, dy: i32) -> bool {
        if !self.open || self.entries.is_empty() {
            return false;
        }
        let count = self.entries.len();
        let cols = count.min(MAX_COLS);
        let cur = self.selected_idx as i32;
        let next = if dy != 0 {
            let target = cur + dy * (cols as i32);
            if target >= 0 && (target as usize) < count {
                target as usize
            } else {
                self.selected_idx
            }
        } else if dx > 0 {
            (self.selected_idx + 1) % count
        } else if dx < 0 {
            if self.selected_idx == 0 {
                count - 1
            } else {
                self.selected_idx - 1
            }
        } else {
            self.selected_idx
        };

        if next != self.selected_idx {
            self.selected_idx = next;
            self.hovered_idx = None;
            let _ = self.sel_anim.set(Some(next), timer::ticks());
            return true;
        }
        false
    }

    /// Commits the highlighted window (`Alt` release or `Enter`), closing the switcher and returning its `WindowId`.
    pub fn commit(&mut self, now_tick: u64) -> Option<WindowId> {
        if !self.open {
            return None;
        }
        let chosen = self.entries.get(self.selected_idx).map(|e| e.id);
        self.open = false;
        self.hovered_idx = None;
        self.reveal.retarget(0, now_tick, 9, Easing::CubicIn);
        if let Some(wid) = chosen {
            serial_println!("[SWITCHER] Committed Alt+Tab -> win#{}", wid);
        }
        chosen
    }

    /// Cancels the switcher (`Esc` or outside click) without changing active focus.
    pub fn cancel(&mut self, now_tick: u64) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        self.hovered_idx = None;
        self.reveal.retarget(0, now_tick, 9, Easing::CubicIn);
        serial_println!("[SWITCHER] Cancelled Alt+Tab.");
        true
    }

    fn layout_bounds(&self, screen_w: i32, screen_h: i32) -> (Rect, usize, usize) {
        let count = self.entries.len().clamp(1, MAX_CARDS);
        let cols = count.min(MAX_COLS);
        let rows = (count + MAX_COLS - 1) / MAX_COLS;

        let panel_w = PANEL_PAD_X * 2 + (cols as i32) * CARD_W + ((cols as i32 - 1) * CARD_GAP);
        let panel_h = PANEL_HEADER_H
            + PANEL_FOOTER_H
            + (rows as i32) * CARD_H
            + ((rows as i32 - 1) * CARD_GAP)
            + 8;

        let x = ((screen_w - panel_w) / 2).max(12);
        let y = ((screen_h - panel_h) / 2).max(20);
        (Rect::new(x, y, panel_w, panel_h), cols, rows)
    }

    fn card_rect(&self, panel: Rect, cols: usize, idx: usize) -> Rect {
        let row = idx / cols;
        let col = idx % cols;
        let count = self.entries.len();
        let items_in_row = if (row + 1) * cols <= count {
            cols
        } else {
            count - row * cols
        };
        let row_w = (items_in_row as i32) * CARD_W + ((items_in_row as i32 - 1) * CARD_GAP);
        let row_start_x = panel.x + (panel.w - row_w) / 2;

        let x = row_start_x + (col as i32) * (CARD_W + CARD_GAP);
        let y = panel.y + PANEL_HEADER_H + (row as i32) * (CARD_H + CARD_GAP);
        Rect::new(x, y, CARD_W, CARD_H)
    }

    /// Updates card hover state on mouse movement while open; returns `true` if visual state changed.
    pub fn on_mouse_move(&mut self, mx: i32, my: i32, screen_w: i32, screen_h: i32) -> bool {
        if !self.open {
            return false;
        }
        let (panel, cols, _) = self.layout_bounds(screen_w, screen_h);
        let mut found = None;
        for idx in 0..self.entries.len() {
            if self.card_rect(panel, cols, idx).contains(mx, my) {
                found = Some(idx);
                break;
            }
        }
        if found != self.hovered_idx {
            self.hovered_idx = found;
            if let Some(h) = found {
                self.selected_idx = h;
                let _ = self.sel_anim.set(Some(h), timer::ticks());
            }
            return true;
        }
        false
    }

    /// Handles a left mouse click at `(mx, my)` while the switcher is open.
    pub fn handle_click(
        &mut self,
        mx: i32,
        my: i32,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> SwitcherClick {
        if !self.open {
            return SwitcherClick::ClickedOutside;
        }
        let (panel, cols, _) = self.layout_bounds(screen_w, screen_h);
        if !panel.contains(mx, my) {
            let _ = self.cancel(now_tick);
            return SwitcherClick::ClickedOutside;
        }

        for idx in 0..self.entries.len() {
            if self.card_rect(panel, cols, idx).contains(mx, my) {
                self.selected_idx = idx;
                if let Some(wid) = self.commit(now_tick) {
                    return SwitcherClick::SelectWindow(wid);
                }
            }
        }
        SwitcherClick::ConsumedInside
    }

    /// Renders the centered frosted-glass `Alt+Tab` switcher with live thumbnails (`Layer 5`).
    pub fn render<'a, F>(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        get_thumb: F,
        now_tick: u64,
    ) where
        F: Fn(WindowId) -> Option<&'a ImageBuffer>,
    {
        let op_i32 = self.reveal.value(now_tick).clamp(0, 255);
        if op_i32 <= 4 || self.entries.is_empty() {
            return;
        }
        let op = op_i32 as u8;
        let sw = comp.width();
        let sh = comp.height();

        // 1. Subtle full-screen dimming scrim so the centered frosted glass card stands out crisply.
        let scrim_col = if theme.is_light() {
            RgbColor::new(16, 26, 44)
        } else {
            RgbColor::new(4, 8, 14)
        };
        comp.fill_rect_alpha(0, 0, sw, sh, scrim_col, modulate_alpha(72, op));

        // 2. Centered frosted-glass container panel with gentle vertical pop-in slide (`12 px`).
        let (base_panel, cols, _) = self.layout_bounds(sw, sh);
        let slide_y = ((255 - op_i32) * 12) / 255;
        let panel = Rect::new(base_panel.x, base_panel.y + slide_y, base_panel.w, base_panel.h);

        let fx = effects::config();
        let mut glass = GlassStyle::popup_menu(theme.surface, theme.border_active, theme.is_light());
        glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
        glass.border_alpha = modulate_alpha(glass.border_alpha, op);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);

        comp.draw_soft_shadow(
            panel.x,
            panel.y,
            panel.w,
            panel.h,
            glass.corner_radius,
            (fx.shadow_spread as i32).max(10),
            modulate_alpha(theme.shadow_focused, op),
        );
        comp.draw_glass_surface(panel.x, panel.y, panel.w, panel.h, glass);

        // 3. Switcher Header Row
        if op >= 96 {
            let def_win = crate::i18n::tr("task_switcher.window", "Window");
            let active_title = self
                .entries
                .get(self.selected_idx)
                .map(|e| e.title.as_str())
                .unwrap_or(def_win.as_str());
            let hdr = format!("Alt+Tab  //  {}", active_title);
            comp.draw_text_clipped(
                panel.x + PANEL_PAD_X,
                panel.y + 10,
                &hdr,
                theme.text_primary,
                (panel.w - 250).max(120),
            );

            let hint = crate::i18n::tr(
                "task_switcher.hint",
                "Release Alt: Switch | Esc: Cancel",
            );
            let hw = Compositor::measure_text_px(&hint);
            if panel.w >= 460 {
                comp.draw_text_clipped(
                    panel.right() - hw - PANEL_PAD_X,
                    panel.y + 10,
                    &hint,
                    theme.text_muted,
                    hw + 4,
                );
            }
        }

        // 4. Live Preview Window Cards (with smooth selection/hover cross-fade!)
        for (idx, entry) in self.entries.iter().enumerate() {
            let c = self.card_rect(panel, cols, idx);
            let sel_t = self.sel_anim.strength(idx, now_tick);

            let card_bg = blend_rgb_u8(theme.surface_recessed, theme.surface_alt, sel_t);
            comp.fill_rounded_rect_alpha(
                c.x,
                c.y,
                c.w,
                c.h,
                10,
                card_bg,
                modulate_alpha(lerp_u8(192, 238, sel_t), op),
            );

            if sel_t > 6 && op >= 100 {
                // Smoothly cross-fading hairline accent ring on active Alt+Tab card
                let ring_a = modulate_alpha(lerp_u8(0, 185, sel_t), op);
                comp.stroke_rounded_rect_alpha(c.x, c.y, c.w, c.h, 10, theme.accent, ring_a);
            }

            // Card header: AppIcon + Window Title
            let dot_col = if entry.is_focused {
                theme.accent
            } else if entry.is_minimized {
                theme.warn_amber
            } else {
                theme.ok_green
            };
            icons::draw_app_icon(comp, theme, entry.icon, c.x + 8, c.y + 7, 16, op);
            if op >= 96 {
                comp.draw_text_clipped(
                    c.x + 28,
                    c.y + 7,
                    &entry.title,
                    blend_rgb_u8(theme.text_muted, theme.text_primary, sel_t),
                    c.w - 36,
                );
            }

            // Live miniature thumbnail viewport (`212 x 124` — 1:1 match with captured thumbs)
            let tbox = Rect::new(c.x + 8, c.y + 28, c.w - 16, 124);
            comp.fill_rounded_rect_alpha(
                tbox.x,
                tbox.y,
                tbox.w,
                tbox.h,
                5,
                theme.canvas,
                modulate_alpha(234, op),
            );
            if let Some(img) = get_thumb(entry.id) {
                // Fit thumbnail cleanly inside `tbox` (thumbs are `<= 212x124`, clip/center gracefully)
                let tx = tbox.x + ((tbox.w - img.width as i32) / 2).max(1);
                let ty = tbox.y + ((tbox.h - img.height as i32) / 2).max(1);
                comp.blit_image(img, tx, ty, op);
            } else if op >= 96 {
                let msg = crate::i18n::tr("task_switcher.no_preview", "No preview");
                let mw = Compositor::measure_text_px(&msg);
                comp.draw_text_clipped(
                    tbox.x + ((tbox.w - mw) / 2).max(6),
                    tbox.y + (tbox.h - 16) / 2,
                    &msg,
                    theme.text_muted,
                    tbox.w - 12,
                );
            }
            if op >= 110 {
                comp.stroke_rect(
                    tbox.x,
                    tbox.y,
                    tbox.w,
                    tbox.h,
                    blend_rgb_u8(theme.border_inactive, theme.border_active, sel_t),
                );
            }

            // Card footer: State + lifecycle badge
            if op >= 96 {
                let st = if entry.is_focused {
                    crate::i18n::tr("task_switcher.focused", "Focused")
                } else if entry.is_minimized {
                    crate::i18n::tr("task_switcher.minimized", "Minimized")
                } else {
                    crate::i18n::tr("task_switcher.open", "Open")
                };
                comp.draw_text_clipped(c.x + 10, tbox.bottom() + 4, &st, theme.text_muted, 96);
                let badge = entry.app_state.as_str();
                let bw = (badge.len() as i32) * UI_CHAR_W;
                comp.draw_text_clipped(c.right() - bw - 10, tbox.bottom() + 4, badge, dot_col, bw + 4);
            }
        }

        // 5. Switcher Footer Counter
        if op >= 96 {
            let idx_s = format!("{}", self.selected_idx + 1);
            let tot_s = format!("{}", self.entries.len());
            let counter = crate::i18n::tr_fmt(
                "task_switcher.counter",
                "{idx} / {total} Windows  |  Use Tab / Arrow Keys to Navigate",
                &[("idx", &idx_s), ("total", &tot_s)],
            );
            let cw = Compositor::measure_text_px(&counter);
            comp.draw_text_clipped(
                panel.x + ((panel.w - cw) / 2).max(PANEL_PAD_X),
                panel.bottom() - 22,
                &counter,
                theme.text_muted,
                panel.w - PANEL_PAD_X * 2,
            );
        }
    }
}
