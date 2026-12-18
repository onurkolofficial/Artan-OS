//! # Artan UI Dockbar Hover Preview Overlay (`kernel/src/ui/dock_preview.rs`)
//!
//! Renders an animated frosted-glass miniature window preview (`Layer 4` overlay)
//! when the user hovers over a running or minimized window pill on the panel/dockbar:
//! - **Anti-Flicker Dwell:** Waits `250 ms` (`25 ticks`) before opening on initial hover,
//!   then switches **instantly** with a smooth horizontal slide when gliding between pills.
//! - **Bridge Retention:** Preserves the preview while moving the pointer from the dockbar
//!   pill across the gap into the preview card.
//! - **Interactive Actions:** Clicking the live thumbnail focuses/restores the window;
//!   clicking the header `[x]` button closes the window cleanly through `DesktopApp` lifecycle.
//! - **3-Mode Panel Aware:** Anchors cleanly above bottom dockbars (`BottomOnly` / `TopAndBottom`)
//!   and below the top panel (`TopOnly`).

use crate::framebuffer::RgbColor;
use crate::serial_println;
use crate::ui::animation::{blend_rgb_u8, lerp_u8, modulate_alpha, Easing, ScalarTween};
use crate::ui::compositor::Compositor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::icons;
use crate::ui::image::ImageBuffer;
use crate::ui::lifecycle::WindowId;
use crate::ui::panel::{PanelMode, PanelWindowEntry};
use crate::ui::theme::{ArtanTheme, Rect};

/// Outer width of the frosted-glass dockbar preview card in pixels.
pub const PREVIEW_W: i32 = 236;

/// Outer height of the frosted-glass dockbar preview card in pixels.
pub const PREVIEW_H: i32 = 180;

/// Vertical gap between the dockbar pill edge and the preview card.
const PREVIEW_GAP: i32 = 10;

/// Hover dwell delay before opening the preview (`25 ticks = 250 ms @ 100 Hz`).
const HOVER_DWELL_TICKS: u64 = 25;

/// Result of clicking while the dockbar preview card is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockPreviewClick {
    Outside,
    FocusWindow(WindowId),
    CloseWindow(WindowId),
}

/// Manages hover dwell, smooth slide/fade animation, bridge hit-testing, and rendering.
pub struct DockPreview {
    /// Pill currently being hovered before the dwell timer expires.
    pending_pill: Option<(WindowId, Rect, u64)>,
    /// Currently visible (or fading out) preview target window & anchor pill.
    active_wid: Option<WindowId>,
    anchor_pill: Rect,
    is_visible: bool,
    reveal: ScalarTween,
    card_x_tween: ScalarTween,
    hover_close: bool,
    hover_thumb: bool,
    close_hover_tween: ScalarTween,
    thumb_hover_tween: ScalarTween,
    last_mouse: (i32, i32),
}

impl DockPreview {
    /// Creates a hidden `DockPreview` controller.
    pub fn new() -> Self {
        Self {
            pending_pill: None,
            active_wid: None,
            anchor_pill: Rect::new(0, 0, 0, 0),
            is_visible: false,
            reveal: ScalarTween::settled(0),
            card_x_tween: ScalarTween::settled(0),
            hover_close: false,
            hover_thumb: false,
            close_hover_tween: ScalarTween::settled(0),
            thumb_hover_tween: ScalarTween::settled(0),
            last_mouse: (-10_000, -10_000),
        }
    }

    /// Returns the `WindowId` currently shown in the preview (used for live thumbnail refresh).
    #[inline]
    pub fn visible_window_id(&self) -> Option<WindowId> {
        if self.is_visible {
            self.active_wid
        } else {
            None
        }
    }

    /// Returns the `WindowId` being rendered (including during fade-out) so thumbnails stay visible.
    #[inline]
    pub const fn render_window_id(&self) -> Option<WindowId> {
        self.active_wid
    }

    /// Returns the currently hovered dockbar pill (`pending` or `active`) for pill highlight.
    pub fn hovered_pill_id(&self) -> Option<WindowId> {
        if let Some((wid, _, _)) = self.pending_pill {
            return Some(wid);
        }
        if self.is_visible {
            return self.active_wid;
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
        self.hover_close = false;
        self.hover_thumb = false;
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

    fn target_x_for_pill(pill: Rect, screen_w: i32) -> i32 {
        let centered = pill.x + (pill.w - PREVIEW_W) / 2;
        centered.clamp(8, (screen_w - PREVIEW_W - 8).max(8))
    }

    fn resting_bounds_for(
        pill: Rect,
        panel_mode: PanelMode,
        screen_w: i32,
        screen_h: i32,
        cur_x: i32,
    ) -> Rect {
        let _ = screen_w;
        let y = match panel_mode {
            PanelMode::TopOnly => (pill.bottom() + PREVIEW_GAP).min(screen_h - PREVIEW_H - 8),
            PanelMode::BottomOnly | PanelMode::TopAndBottom => {
                (pill.y - PREVIEW_H - PREVIEW_GAP).max(8)
            }
        };
        Rect::new(cur_x, y, PREVIEW_W, PREVIEW_H)
    }

    fn current_card_rect(
        &self,
        panel_mode: PanelMode,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> Rect {
        let x = self.card_x_tween.value(now_tick);
        Self::resting_bounds_for(self.anchor_pill, panel_mode, screen_w, screen_h, x)
    }

    fn bridge_rect(card: Rect, pill: Rect, panel_mode: PanelMode) -> Rect {
        let bx = card.x.min(pill.x);
        let br = card.right().max(pill.right());
        match panel_mode {
            PanelMode::TopOnly => Rect::new(bx, pill.bottom(), br - bx, (card.y - pill.bottom()).max(0)),
            PanelMode::BottomOnly | PanelMode::TopAndBottom => {
                Rect::new(bx, card.bottom(), br - bx, (pill.y - card.bottom()).max(0))
            }
        }
    }

    fn close_btn_rect(card: Rect) -> Rect {
        Rect::new(card.right() - 26, card.y + 6, 20, 20)
    }

    fn thumb_frame_rect(card: Rect) -> Rect {
        Rect::new(card.x + 8, card.y + 30, card.w - 16, 124)
    }

    fn open_for(&mut self, wid: WindowId, pill: Rect, screen_w: i32, now_tick: u64) {
        let target_x = Self::target_x_for_pill(pill, screen_w);
        let switching = self.is_visible && self.active_wid != Some(wid);

        self.active_wid = Some(wid);
        self.anchor_pill = pill;
        self.pending_pill = None;

        if switching {
            self.card_x_tween.retarget(target_x, now_tick, 12, Easing::CubicOut);
            self.reveal.retarget(255, now_tick, 10, Easing::CubicOut);
        } else if !self.is_visible {
            self.is_visible = true;
            self.card_x_tween.snap(target_x);
            self.reveal.retarget(255, now_tick, 14, Easing::CubicOut);
            serial_println!("[PREVIEW] Opened dockbar preview for win#{}", wid);
        } else {
            self.card_x_tween.retarget(target_x, now_tick, 10, Easing::CubicOut);
        }
    }

    /// Updates hover dwell, retention bridge, and button hover state on every mouse movement.
    /// Returns `true` when the desktop needs recomposition.
    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_move(
        &mut self,
        mx: i32,
        my: i32,
        hovered_pill: Option<(WindowId, Rect)>,
        panel_mode: PanelMode,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> bool {
        self.last_mouse = (mx, my);

        // 1. Pointer is directly over a dockbar window pill.
        if let Some((wid, pill_rect)) = hovered_pill {
            let mut dirty = false;
            if self.hover_close || self.hover_thumb {
                self.hover_close = false;
                self.hover_thumb = false;
                dirty = true;
            }

            if self.is_visible {
                // Already open -> glide smoothly & instantaneously to the newly hovered pill!
                if self.active_wid != Some(wid) || self.anchor_pill != pill_rect {
                    self.open_for(wid, pill_rect, screen_w, now_tick);
                    return true;
                }
                return dirty;
            }

            // Not yet visible -> start or maintain 250 ms hover dwell timer.
            match self.pending_pill {
                Some((pwid, prect, start_tick)) if pwid == wid => {
                    if prect != pill_rect {
                        self.pending_pill = Some((wid, pill_rect, start_tick));
                    }
                    if now_tick.saturating_sub(start_tick) >= HOVER_DWELL_TICKS {
                        self.open_for(wid, pill_rect, screen_w, now_tick);
                        return true;
                    }
                    return dirty;
                }
                _ => {
                    self.pending_pill = Some((wid, pill_rect, now_tick));
                    return true; // Redraw pill hover highlight
                }
            }
        }

        // 2. Pointer is NOT over any dockbar pill: retain if inside visible card or bridge gap!
        if self.is_visible {
            let card = self.current_card_rect(panel_mode, screen_w, screen_h, now_tick);
            let bridge = Self::bridge_rect(card, self.anchor_pill, panel_mode);
            if card.contains(mx, my) || bridge.contains(mx, my) {
                let new_close = Self::close_btn_rect(card).contains(mx, my);
                let new_thumb = !new_close && card.contains(mx, my);
                if new_close != self.hover_close || new_thumb != self.hover_thumb {
                    if new_close != self.hover_close {
                        self.hover_close = new_close;
                        self.close_hover_tween.retarget(
                            if new_close { 255 } else { 0 },
                            now_tick,
                            8,
                            Easing::CubicOut,
                        );
                    }
                    if new_thumb != self.hover_thumb {
                        self.hover_thumb = new_thumb;
                        self.thumb_hover_tween.retarget(
                            if new_thumb { 255 } else { 0 },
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
    pub fn on_tick(
        &mut self,
        entries: &[PanelWindowEntry],
        screen_w: i32,
        now_tick: u64,
    ) -> bool {
        // Auto-dismiss if the active window was closed externally.
        if let Some(awid) = self.active_wid {
            if !entries.iter().any(|e| e.id == awid) {
                self.active_wid = None;
                return self.dismiss(now_tick);
            }
        }

        if let Some((wid, pill_rect, start_tick)) = self.pending_pill {
            if !entries.iter().any(|e| e.id == wid) {
                self.pending_pill = None;
                return true;
            }
            if now_tick.saturating_sub(start_tick) >= HOVER_DWELL_TICKS {
                self.open_for(wid, pill_rect, screen_w, now_tick);
                return true;
            }
        }
        false
    }

    /// Handles a left mouse click at `(mx, my)` when the preview card is visible.
    pub fn handle_click(
        &mut self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> DockPreviewClick {
        if !self.is_visible {
            return DockPreviewClick::Outside;
        }
        let Some(wid) = self.active_wid else {
            return DockPreviewClick::Outside;
        };
        let card = self.current_card_rect(panel_mode, screen_w, screen_h, now_tick);
        if !card.contains(mx, my) {
            return DockPreviewClick::Outside;
        }

        if Self::close_btn_rect(card).contains(mx, my) {
            let _ = self.dismiss(now_tick);
            return DockPreviewClick::CloseWindow(wid);
        }

        let _ = self.dismiss(now_tick);
        DockPreviewClick::FocusWindow(wid)
    }

    /// Returns `true` when `(mx, my)` currently lies inside the open preview card.
    pub fn contains_point(
        &self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> bool {
        if !self.is_visible {
            return false;
        }
        self.current_card_rect(panel_mode, screen_w, screen_h, now_tick)
            .contains(mx, my)
    }

    /// Renders the animated frosted-glass dockbar hover preview card (`Layer 4`).
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        panel_mode: PanelMode,
        entries: &[PanelWindowEntry],
        thumb: Option<&ImageBuffer>,
        now_tick: u64,
    ) {
        let op_i32 = self.reveal.value(now_tick).clamp(0, 255);
        if op_i32 <= 4 {
            return;
        }
        let Some(wid) = self.active_wid else {
            return;
        };
        let Some(entry) = entries.iter().find(|e| e.id == wid) else {
            return;
        };

        let op = op_i32 as u8;
        let base = self.current_card_rect(panel_mode, comp.width(), comp.height(), now_tick);
        let slide_px = ((255 - op_i32) * 10) / 255;
        let anim_y = match panel_mode {
            PanelMode::TopOnly => base.y - slide_px,
            PanelMode::BottomOnly | PanelMode::TopAndBottom => base.y + slide_px,
        };
        let card = Rect::new(base.x, anim_y, base.w, base.h);

        let fx = effects::config();
        let thumb_t = self.thumb_hover_tween.value(now_tick).clamp(0, 255) as u8;
        let border = blend_rgb_u8(theme.border_active, theme.accent, thumb_t);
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

        // Anchor pointer accent bar facing the hovered dockbar pill
        let bar_y = match panel_mode {
            PanelMode::TopOnly => card.y + 1,
            PanelMode::BottomOnly | PanelMode::TopAndBottom => card.bottom() - 3,
        };
        let pill_center = self.anchor_pill.x + self.anchor_pill.w / 2;
        let bar_x = (pill_center - 18).clamp(card.x + 12, card.right() - 48);
        comp.fill_rounded_rect_alpha(bar_x, bar_y, 36, 2, 1, theme.accent, modulate_alpha(240, op));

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
        let close_t = self.close_hover_tween.value(now_tick).clamp(0, 255) as u8;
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

        if let Some(img) = thumb {
            let tx = tbox.x + ((tbox.w - img.width as i32) / 2).max(2);
            let ty = tbox.y + ((tbox.h - img.height as i32) / 2).max(2);
            comp.blit_image(img, tx, ty, op);
        } else if op >= 96 {
            let msg = "Preparing preview...";
            let mw = Compositor::measure_text_px(msg);
            comp.draw_text_clipped(
                tbox.x + ((tbox.w - mw) / 2).max(6),
                tbox.y + (tbox.h - 16) / 2,
                msg,
                theme.text_muted,
                tbox.w - 12,
            );
        }

        // Footer state strip
        if op >= 96 {
            let state_txt = if entry.is_focused {
                "Focused Window"
            } else if entry.is_minimized {
                "Minimized"
            } else {
                "Open (Background)"
            };
            comp.draw_text_clipped(
                card.x + 10,
                tbox.bottom() + 4,
                state_txt,
                theme.text_muted,
                142,
            );

            let badge = entry.app_state.as_str();
            let bw = Compositor::measure_text_px(badge);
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
