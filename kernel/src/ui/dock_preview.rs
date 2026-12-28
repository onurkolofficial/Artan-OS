//! # Artan UI Multi-Window Dockbar Hover Preview Overlay (`kernel/src/ui/dock_preview.rs`)
//!
//! Renders an animated frosted-glass miniature window preview (`Layer 4` overlay)
//! when the user hovers over a running or minimized app pill on the panel/dockbar:
//! - **Grouped Multi-Window Side-by-Side Previews:** When an app has 2 or more open
//!   windows sharing one Dockbar icon, renders up to 5 live miniature thumbnails side-by-side
//!   with per-card hover highlights, focus/restore clicks, and independent `[x]` close buttons.
//! - **Anti-Flicker Dwell:** Waits `250 ms` (`25 ticks`) before opening on initial hover,
//!   then switches **instantly** with a smooth horizontal slide when gliding between pills.
//! - **Bridge Retention:** Preserves the preview while moving the pointer from the dockbar
//!   pill across the gap into ANY of the side-by-side preview cards.
//! - **3-Mode Panel Aware:** Anchors cleanly above bottom dockbars (`BottomOnly` / `TopAndBottom`)
//!   and below the top panel (`TopOnly`).

use alloc::vec::Vec;

use crate::framebuffer::RgbColor;
use crate::image::ImageBuffer;
use crate::serial_println;
use crate::ui::animation::{blend_rgb_u8, lerp_u8, modulate_alpha, Easing, ScalarTween};
use crate::ui::compositor::Compositor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::icons;
use crate::ui::lifecycle::WindowId;
use crate::ui::panel::{PanelMode, PanelWindowEntry};
use crate::ui::theme::{ArtanTheme, Rect};

/// Standard outer width of a single frosted-glass dockbar preview card in pixels.
pub const PREVIEW_W: i32 = 236;

/// Outer height of each frosted-glass dockbar preview card in pixels.
pub const PREVIEW_H: i32 = 180;

/// Horizontal spacing between side-by-side multi-window preview cards.
const CARD_GAP: i32 = 10;

/// Maximum simultaneous side-by-side preview cards displayed for one grouped app icon.
const MAX_PREVIEW_CARDS: usize = 5;

/// Vertical gap between the dockbar pill edge and the preview card row.
const PREVIEW_GAP: i32 = 10;

/// Hover dwell delay before opening the preview (`25 ticks = 250 ms @ 100 Hz`).
const HOVER_DWELL_TICKS: u64 = 25;

/// Result of clicking while the dockbar preview overlay is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockPreviewClick {
    Outside,
    FocusWindow(WindowId),
    CloseWindow(WindowId),
}

/// Manages multi-window hover dwell, smooth slide/fade animation, bridge hit-testing, and rendering.
pub struct DockPreview {
    /// Pill group currently being hovered before the dwell timer expires.
    pending_pill: Option<(Vec<WindowId>, Rect, u64)>,
    /// Currently visible (or fading out) preview window IDs & anchor pill.
    active_wids: Vec<WindowId>,
    anchor_pill: Rect,
    is_visible: bool,
    reveal: ScalarTween,
    card_x_tween: ScalarTween,
    hover_card: Option<usize>,
    hover_close_card: Option<usize>,
    close_hover_tween: ScalarTween,
    thumb_hover_tween: ScalarTween,
    last_mouse: (i32, i32),
}

impl DockPreview {
    /// Creates a hidden `DockPreview` controller.
    pub fn new() -> Self {
        Self {
            pending_pill: None,
            active_wids: Vec::new(),
            anchor_pill: Rect::new(0, 0, 0, 0),
            is_visible: false,
            reveal: ScalarTween::settled(0),
            card_x_tween: ScalarTween::settled(0),
            hover_card: None,
            hover_close_card: None,
            close_hover_tween: ScalarTween::settled(0),
            thumb_hover_tween: ScalarTween::settled(0),
            last_mouse: (-10_000, -10_000),
        }
    }

    /// Returns all `WindowId`s currently shown in the preview (used for live thumbnail refresh).
    #[inline]
    pub fn visible_window_ids(&self) -> &[WindowId] {
        if self.is_visible {
            &self.active_wids
        } else {
            &[]
        }
    }

    /// Returns the first hovered dockbar pill window ID (used by legacy Ring 0 panel highlight).
    pub fn hovered_pill_id(&self) -> Option<WindowId> {
        if let Some((ref wids, _, _)) = self.pending_pill {
            return wids.first().copied();
        }
        if self.is_visible {
            return self.active_wids.first().copied();
        }
        None
    }

    /// Returns `true` when open/close opacity, horizontal slide, or hover tweens are actively animating.
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.reveal.is_active(now_tick)
            || self.card_x_tween.is_active(now_tick)
            || self.close_hover_tween.is_active(now_tick)
            || self.thumb_hover_tween.is_active(now_tick)
    }

    /// Immediately begins fading out and clears any pending dwell timer.
    pub fn dismiss(&mut self, now_tick: u64) -> bool {
        let was_active = self.is_visible || self.pending_pill.is_some();
        self.pending_pill = None;
        self.hover_card = None;
        self.hover_close_card = None;
        self.close_hover_tween
            .retarget(0, now_tick, 8, Easing::CubicOut);
        self.thumb_hover_tween
            .retarget(0, now_tick, 8, Easing::CubicOut);
        if self.is_visible {
            self.is_visible = false;
            self.reveal.retarget(0, now_tick, 10, Easing::CubicIn);
            return true;
        }
        was_active
    }

    fn card_width_and_total(count: usize, screen_w: i32) -> (i32, i32) {
        let n = count.clamp(1, MAX_PREVIEW_CARDS) as i32;
        let max_total = (screen_w - 24).max(PREVIEW_W);
        let gaps = (n - 1) * CARD_GAP;
        let card_w = ((max_total - gaps) / n).clamp(156, PREVIEW_W);
        let total_w = n * card_w + gaps;
        (card_w, total_w)
    }

    fn target_x_for_group(pill: Rect, count: usize, screen_w: i32) -> i32 {
        let (_, total_w) = Self::card_width_and_total(count, screen_w);
        let centered = pill.x + (pill.w - total_w) / 2;
        centered.clamp(8, (screen_w - total_w - 8).max(8))
    }

    fn group_bounds_for(
        pill: Rect,
        count: usize,
        panel_mode: PanelMode,
        screen_w: i32,
        screen_h: i32,
        cur_x: i32,
    ) -> (Rect, i32) {
        let (card_w, total_w) = Self::card_width_and_total(count, screen_w);
        let x = cur_x.clamp(8, (screen_w - total_w - 8).max(8));
        let y = match panel_mode {
            PanelMode::TopOnly => (pill.bottom() + PREVIEW_GAP).min(screen_h - PREVIEW_H - 8),
            PanelMode::BottomOnly | PanelMode::TopAndBottom => {
                (pill.y - PREVIEW_H - PREVIEW_GAP).max(8)
            }
        };
        (Rect::new(x, y, total_w, PREVIEW_H), card_w)
    }

    fn current_group_rect(
        &self,
        panel_mode: PanelMode,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> (Rect, i32) {
        let x = self.card_x_tween.value(now_tick);
        Self::group_bounds_for(
            self.anchor_pill,
            self.active_wids.len().max(1),
            panel_mode,
            screen_w,
            screen_h,
            x,
        )
    }

    fn card_rect_at(group: Rect, idx: usize, card_w: i32) -> Rect {
        Rect::new(
            group.x + (idx as i32) * (card_w + CARD_GAP),
            group.y,
            card_w,
            group.h,
        )
    }

    fn bridge_rect(group: Rect, pill: Rect, panel_mode: PanelMode) -> Rect {
        let bx = group.x.min(pill.x);
        let br = group.right().max(pill.right());
        match panel_mode {
            PanelMode::TopOnly => {
                Rect::new(bx, pill.bottom(), br - bx, (group.y - pill.bottom()).max(0))
            }
            PanelMode::BottomOnly | PanelMode::TopAndBottom => {
                Rect::new(bx, group.bottom(), br - bx, (pill.y - group.bottom()).max(0))
            }
        }
    }

    fn close_btn_rect(card: Rect) -> Rect {
        Rect::new(card.right() - 26, card.y + 6, 20, 20)
    }

    fn thumb_frame_rect(card: Rect) -> Rect {
        Rect::new(card.x + 8, card.y + 30, card.w - 16, 124)
    }

    fn open_for(&mut self, wids: &[WindowId], pill: Rect, screen_w: i32, now_tick: u64) {
        let clipped: Vec<WindowId> = wids.iter().copied().take(MAX_PREVIEW_CARDS).collect();
        if clipped.is_empty() {
            return;
        }
        let target_x = Self::target_x_for_group(pill, clipped.len(), screen_w);
        let switching = self.is_visible && self.active_wids != clipped;

        self.active_wids = clipped;
        self.anchor_pill = pill;
        self.pending_pill = None;

        if switching {
            self.card_x_tween
                .retarget(target_x, now_tick, 12, Easing::CubicOut);
            self.reveal.retarget(255, now_tick, 10, Easing::CubicOut);
        } else if !self.is_visible {
            self.is_visible = true;
            self.card_x_tween.snap(target_x);
            self.reveal.retarget(255, now_tick, 14, Easing::CubicOut);
            if self.active_wids.len() == 1 {
                serial_println!(
                    "[PREVIEW] Opened dockbar preview for win#{}",
                    self.active_wids[0]
                );
            } else {
                serial_println!(
                    "[PREVIEW] Opened multi-window dockbar preview ({} windows: {:?})",
                    self.active_wids.len(),
                    self.active_wids
                );
            }
        } else {
            self.card_x_tween
                .retarget(target_x, now_tick, 10, Easing::CubicOut);
        }
    }

    /// Updates hover dwell, retention bridge, and per-card button hover state on mouse movement.
    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_move(
        &mut self,
        mx: i32,
        my: i32,
        hovered_pill: Option<(&[WindowId], Rect)>,
        panel_mode: PanelMode,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> bool {
        self.last_mouse = (mx, my);

        // 1. Pointer is directly over a dockbar app pill with 1+ open windows.
        if let Some((wids, pill_rect)) = hovered_pill {
            if !wids.is_empty() {
                let mut dirty = false;
                if self.hover_card.is_some() || self.hover_close_card.is_some() {
                    self.hover_card = None;
                    self.hover_close_card = None;
                    dirty = true;
                }

                if self.is_visible {
                    // Already open -> glide smoothly & instantaneously to the newly hovered pill!
                    let clipped: Vec<WindowId> =
                        wids.iter().copied().take(MAX_PREVIEW_CARDS).collect();
                    if self.active_wids != clipped || self.anchor_pill != pill_rect {
                        self.open_for(&clipped, pill_rect, screen_w, now_tick);
                        return true;
                    }
                    return dirty;
                }

                // Not yet visible -> start or maintain 250 ms hover dwell timer.
                match self.pending_pill {
                    Some((ref pwids, prect, start_tick)) if pwids.as_slice() == wids => {
                        if prect != pill_rect {
                            self.pending_pill = Some((wids.to_vec(), pill_rect, start_tick));
                        }
                        if now_tick.saturating_sub(start_tick) >= HOVER_DWELL_TICKS {
                            self.open_for(wids, pill_rect, screen_w, now_tick);
                            return true;
                        }
                        return dirty;
                    }
                    _ => {
                        self.pending_pill = Some((wids.to_vec(), pill_rect, now_tick));
                        return true;
                    }
                }
            }
        }

        // 2. Pointer is NOT over any dockbar pill: retain if inside visible card row or bridge gap!
        if self.is_visible {
            let (group, card_w) = self.current_group_rect(panel_mode, screen_w, screen_h, now_tick);
            let bridge = Self::bridge_rect(group, self.anchor_pill, panel_mode);
            if group.contains(mx, my) || bridge.contains(mx, my) {
                let mut new_card = None;
                let mut new_close = None;
                for i in 0..self.active_wids.len().min(MAX_PREVIEW_CARDS) {
                    let c = Self::card_rect_at(group, i, card_w);
                    if c.contains(mx, my) {
                        new_card = Some(i);
                        if Self::close_btn_rect(c).contains(mx, my) {
                            new_close = Some(i);
                        }
                        break;
                    }
                }
                if new_card != self.hover_card || new_close != self.hover_close_card {
                    if new_close != self.hover_close_card {
                        self.hover_close_card = new_close;
                        self.close_hover_tween.retarget(
                            if new_close.is_some() { 255 } else { 0 },
                            now_tick,
                            8,
                            Easing::CubicOut,
                        );
                    }
                    if new_card != self.hover_card {
                        self.hover_card = new_card;
                        self.thumb_hover_tween.retarget(
                            if new_card.is_some() && new_close.is_none() {
                                255
                            } else {
                                0
                            },
                            now_tick,
                            8,
                            Easing::CubicOut,
                        );
                    }
                    return true;
                }
                return false;
            }
            return self.dismiss(now_tick);
        }

        // 3. Left a pending pill before dwell completed -> clear hover highlight.
        if self.pending_pill.take().is_some() {
            return true;
        }
        false
    }

    /// Periodic `100 ms` tick check: triggers preview opening once a stationary cursor finishes dwelling!
    pub fn on_tick(&mut self, entries: &[PanelWindowEntry], screen_w: i32, now_tick: u64) -> bool {
        // Auto-prune windows that closed externally.
        if !self.active_wids.is_empty() {
            let before = self.active_wids.len();
            self.active_wids
                .retain(|wid| entries.iter().any(|e| e.id == *wid));
            if self.active_wids.is_empty() {
                return self.dismiss(now_tick);
            }
            if self.active_wids.len() != before && self.is_visible {
                let tx = Self::target_x_for_group(
                    self.anchor_pill,
                    self.active_wids.len(),
                    screen_w,
                );
                self.card_x_tween
                    .retarget(tx, now_tick, 10, Easing::CubicOut);
                return true;
            }
        }

        if let Some((wids, pill_rect, start_tick)) = self.pending_pill.clone() {
            let live: Vec<WindowId> = wids
                .into_iter()
                .filter(|wid| entries.iter().any(|e| e.id == *wid))
                .collect();
            if live.is_empty() {
                self.pending_pill = None;
                return true;
            }
            if now_tick.saturating_sub(start_tick) >= HOVER_DWELL_TICKS {
                self.open_for(&live, pill_rect, screen_w, now_tick);
                return true;
            }
        }
        false
    }

    /// Handles a left mouse click at `(mx, my)` when the preview overlay is visible.
    pub fn handle_click(
        &mut self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> DockPreviewClick {
        if !self.is_visible || self.active_wids.is_empty() {
            return DockPreviewClick::Outside;
        }
        let (group, card_w) = self.current_group_rect(panel_mode, screen_w, screen_h, now_tick);
        if !group.contains(mx, my) {
            return DockPreviewClick::Outside;
        }

        for (i, &wid) in self.active_wids.iter().take(MAX_PREVIEW_CARDS).enumerate() {
            let card = Self::card_rect_at(group, i, card_w);
            if !card.contains(mx, my) {
                continue;
            }
            if Self::close_btn_rect(card).contains(mx, my) {
                self.active_wids.remove(i);
                self.hover_card = None;
                self.hover_close_card = None;
                if self.active_wids.is_empty() {
                    let _ = self.dismiss(now_tick);
                } else {
                    let tx = Self::target_x_for_group(
                        self.anchor_pill,
                        self.active_wids.len(),
                        screen_w,
                    );
                    self.card_x_tween
                        .retarget(tx, now_tick, 10, Easing::CubicOut);
                }
                return DockPreviewClick::CloseWindow(wid);
            }
            let _ = self.dismiss(now_tick);
            return DockPreviewClick::FocusWindow(wid);
        }
        DockPreviewClick::Outside
    }

    /// Returns `true` when `(mx, my)` currently lies inside the open preview card row.
    pub fn contains_point(
        &self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> bool {
        if !self.is_visible || self.active_wids.is_empty() {
            return false;
        }
        let (group, _) = self.current_group_rect(panel_mode, screen_w, screen_h, now_tick);
        group.contains(mx, my)
    }

    /// Renders all side-by-side animated frosted-glass dockbar preview cards (`Layer 4`).
    #[allow(clippy::too_many_arguments)]
    pub fn render<'a, F>(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        panel_mode: PanelMode,
        entries: &[PanelWindowEntry],
        get_thumb: F,
        now_tick: u64,
    ) where
        F: Fn(WindowId) -> Option<&'a ImageBuffer>,
    {
        let op_i32 = self.reveal.value(now_tick).clamp(0, 255);
        if op_i32 <= 4 || self.active_wids.is_empty() {
            return;
        }

        let live: Vec<&PanelWindowEntry> = self
            .active_wids
            .iter()
            .take(MAX_PREVIEW_CARDS)
            .filter_map(|wid| entries.iter().find(|e| e.id == *wid))
            .collect();
        if live.is_empty() {
            return;
        }

        let op = op_i32 as u8;
        let (base_group, card_w) =
            self.current_group_rect(panel_mode, comp.width(), comp.height(), now_tick);
        let slide_px = ((255 - op_i32) * 10) / 255;
        let anim_y = match panel_mode {
            PanelMode::TopOnly => base_group.y - slide_px,
            PanelMode::BottomOnly | PanelMode::TopAndBottom => base_group.y + slide_px,
        };
        let group = Rect::new(base_group.x, anim_y, base_group.w, base_group.h);
        let fx = effects::config();
        let pill_center = self.anchor_pill.x + self.anchor_pill.w / 2;

        for (i, entry) in live.iter().enumerate() {
            let card = Self::card_rect_at(group, i, card_w);
            let is_hov_card = self.hover_card == Some(i) && self.hover_close_card != Some(i);
            let is_hov_close = self.hover_close_card == Some(i);
            let thumb_t = if is_hov_card {
                self.thumb_hover_tween.value(now_tick).clamp(0, 255) as u8
            } else {
                0
            };
            let close_t = if is_hov_close {
                self.close_hover_tween.value(now_tick).clamp(0, 255) as u8
            } else {
                0
            };

            let base_border = if entry.is_focused {
                blend_rgb_u8(theme.border_active, theme.accent, 140)
            } else {
                theme.border_active
            };
            let border = blend_rgb_u8(base_border, theme.accent, thumb_t);
            let mut glass = GlassStyle::popup_menu(theme.surface, border, theme.is_light());
            glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
            glass.border_alpha = modulate_alpha(glass.border_alpha, op);
            glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);

            comp.draw_soft_shadow(
                card.x,
                card.y,
                card.w,
                card.h,
                glass.corner_radius,
                (fx.shadow_spread as i32).max(8),
                modulate_alpha(theme.shadow_focused, op),
            );
            comp.draw_glass_surface(card.x, card.y, card.w, card.h, glass);

            // Anchor pointer accent bar on single card or focused/hovered card
            if live.len() == 1 || entry.is_focused || is_hov_card {
                let bar_y = match panel_mode {
                    PanelMode::TopOnly => card.y + 1,
                    PanelMode::BottomOnly | PanelMode::TopAndBottom => card.bottom() - 3,
                };
                let bar_x = if live.len() == 1 {
                    (pill_center - 18).clamp(card.x + 12, card.right() - 48)
                } else {
                    card.x + (card.w - 36) / 2
                };
                comp.fill_rounded_rect_alpha(
                    bar_x,
                    bar_y,
                    36,
                    2,
                    1,
                    theme.accent,
                    modulate_alpha(240, op),
                );
            }

            // Header: AppIcon + Window title + Close (`x`) button
            let dot_col = if entry.is_focused {
                theme.accent
            } else if entry.is_minimized {
                theme.warn_amber
            } else {
                theme.ok_green
            };
            icons::draw_app_icon(comp, theme, entry.icon, card.x + 8, card.y + 7, 16, op);

            let cbtn = Self::close_btn_rect(card);
            let cbtn_bg = blend_rgb_u8(theme.surface_alt, theme.danger_red, close_t);
            comp.fill_rounded_rect_alpha(
                cbtn.x,
                cbtn.y,
                cbtn.w,
                cbtn.h,
                4,
                cbtn_bg,
                modulate_alpha(lerp_u8(196, 242, close_t), op),
            );

            if op >= 96 {
                comp.draw_text_clipped(
                    card.x + 28,
                    card.y + 8,
                    &entry.title,
                    theme.text_primary,
                    (cbtn.x - (card.x + 32)).max(24),
                );
                comp.draw_glyph_8x16(
                    cbtn.x + 6,
                    cbtn.y + 2,
                    'x',
                    blend_rgb_u8(theme.text_muted, RgbColor::new(255, 255, 255), close_t),
                );
            }

            // Live Thumbnail Viewport
            let tbox = Self::thumb_frame_rect(card);
            comp.fill_rounded_rect_alpha(
                tbox.x,
                tbox.y,
                tbox.w,
                tbox.h,
                5,
                theme.canvas,
                modulate_alpha(232, op),
            );

            if let Some(img) = get_thumb(entry.id) {
                let tx = tbox.x + ((tbox.w - img.width as i32) / 2).max(2);
                let ty = tbox.y + ((tbox.h - img.height as i32) / 2).max(2);
                comp.blit_image(img, tx, ty, op);
            } else if op >= 96 {
                let msg = crate::i18n::tr("dock_preview.preparing", "Preparing preview...");
                let mw = Compositor::measure_text_px(&msg);
                comp.draw_text_clipped(
                    tbox.x + ((tbox.w - mw) / 2).max(6),
                    tbox.y + (tbox.h - 16) / 2,
                    &msg,
                    theme.text_muted,
                    tbox.w - 12,
                );
            }

            // Footer state strip
            if op >= 96 {
                let state_txt = if entry.is_focused {
                    crate::i18n::tr("dock_preview.focused", "Focused Window")
                } else if entry.is_minimized {
                    crate::i18n::tr("dock_preview.minimized", "Minimized")
                } else {
                    crate::i18n::tr("dock_preview.background", "Open (Background)")
                };
                let badge = entry.app_state.as_str();
                let bw = Compositor::measure_text_px(badge);
                comp.draw_text_clipped(
                    card.x + 10,
                    tbox.bottom() + 4,
                    &state_txt,
                    theme.text_muted,
                    (card.w - bw - 26).max(40),
                );
                comp.draw_text_clipped(
                    card.right() - bw - 10,
                    tbox.bottom() + 4,
                    badge,
                    dot_col,
                    bw + 4,
                );
            }
        }
    }
}
