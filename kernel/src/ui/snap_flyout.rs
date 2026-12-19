//! # Artan UI Maximize-Hover Snap Layouts Flyout (`kernel/src/ui/snap_flyout.rs`)
//!
//! Renders a Windows 11–style frosted-glass 2×2 Snap Layouts picker anchored
//! directly beneath a window's Maximize / Restore (`□`) button after hovering
//! over it for a brief dwell interval (`450 ms`).
//!
//! ## Included Snap Layouts (`11` interactive tiles across `4` cards)
//! 1. **50% | 50%:** Left Half (`LeftHalf`) + Right Half (`RightHalf`)
//! 2. **66% | 34%:** Wide Primary (`LeftWide`) + Narrow Side (`RightNarrow`)
//! 3. **50% | 25% / 25%:** Left Half (`LeftHalf`) + Stacked Right Quarters (`TopRight` / `BottomRight`)
//! 4. **4-Way Grid:** Four Corner Quarters (`TopLeft`, `TopRight`, `BottomLeft`, `BottomRight`)

use crate::ui::animation::{
    blend_rgb_u8, lerp_u8, modulate_alpha, Easing, HoverTransition, RectTween, ScalarTween,
};
use crate::ui::compositor::Compositor;
use crate::ui::effects::GlassStyle;
use crate::ui::lifecycle::WindowId;
use crate::ui::theme::{ArtanTheme, Rect};
use crate::ui::window::SnapZone;

/// Hover dwell duration over the Maximize (`□`) button before opening (`450 ms` @ 100 Hz).
const DWELL_OPEN_TICKS: u64 = 45;

/// Grace delay after cursor leaves both the `□` button and flyout before dismissing (`180 ms`).
const LEAVE_GRACE_TICKS: u64 = 18;

const PAD: i32 = 14;
const CARD_W: i32 = 106;
const CARD_H: i32 = 66;
const CARD_GAP_X: i32 = 14;
const CARD_GAP_Y: i32 = 14;
const TILE_GAP: i32 = 4;
const FLYOUT_W: i32 = PAD * 2 + CARD_W * 2 + CARD_GAP_X;
const FLYOUT_H: i32 = PAD * 2 + CARD_H * 2 + CARD_GAP_Y;
const TILE_COUNT: usize = 11;

#[derive(Clone, Copy)]
struct SnapTile {
    rect: Rect,
    zone: SnapZone,
}

/// Click outcome returned by [`SnapLayoutsFlyout::handle_click`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapFlyoutClick {
    Outside,
    ConsumedInside,
    SelectZone { window_id: WindowId, zone: SnapZone },
}

/// Stateful Maximize-button hover Snap Layouts Flyout (`Layer 4`).
pub struct SnapLayoutsFlyout {
    /// Window currently being hovered on its `□` button while counting dwell time.
    pending_target: Option<(WindowId, Rect, u64)>,
    /// Active visible flyout target `(window_id, anchor_btn_rect, flyout_rect, opened_upward)`.
    active: Option<(WindowId, Rect, Rect, bool)>,
    /// Tick when cursor left both button and flyout (for smooth grace dismissal).
    leave_tick: Option<u64>,
    /// Animated opacity (`0..=255`) for smooth open/close fade + slide.
    reveal: ScalarTween,
    /// Last rendered flyout rect preserved briefly while fading out.
    last_rect: Rect,
    last_upward: bool,
    /// Smooth per-tile hover transition (`0..TILE_COUNT`).
    tile_hover: HoverTransition<usize>,
    /// Live translucent desktop snap-zone preview animation while hovering a tile.
    preview_zone: Option<SnapZone>,
    preview_rect: RectTween,
    preview_alpha: ScalarTween,
}

impl SnapLayoutsFlyout {
    /// Creates an inactive Snap Layouts Flyout.
    pub fn new() -> Self {
        Self {
            pending_target: None,
            active: None,
            leave_tick: None,
            reveal: ScalarTween::settled(0),
            last_rect: Rect::new(0, 0, FLYOUT_W, FLYOUT_H),
            last_upward: false,
            tile_hover: HoverTransition::new(7, 10),
            preview_zone: None,
            preview_rect: RectTween::settled(Rect::new(0, 0, 0, 0)),
            preview_alpha: ScalarTween::settled(0),
        }
    }

    #[inline]
    pub const fn is_open(&self) -> bool {
        self.active.is_some()
    }

    #[inline]
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.reveal.is_active(now_tick)
            || self.tile_hover.is_active(now_tick)
            || self.preview_rect.is_active(now_tick)
            || self.preview_alpha.is_active(now_tick)
    }

    /// Computes clamped flyout bounds directly beneath (or above) the window's `□` button.
    fn compute_bounds(btn: Rect, screen_w: i32, screen_h: i32) -> (Rect, bool) {
        // Align right edge cleanly near the window's right control cluster (Windows 11 style).
        let ideal_x = btn.right() - FLYOUT_W + 34;
        let x = ideal_x.clamp(8, (screen_w - FLYOUT_W - 8).max(8));
        let below_y = btn.bottom() + 8;
        if below_y + FLYOUT_H <= screen_h - 8 {
            (Rect::new(x, below_y, FLYOUT_W, FLYOUT_H), false)
        } else {
            let above_y = (btn.y - FLYOUT_H - 8).max(8);
            (Rect::new(x, above_y, FLYOUT_W, FLYOUT_H), true)
        }
    }

    /// Computes all 11 miniature snap zone tiles inside `flyout_rect`.
    fn tiles_for(flyout: Rect) -> [SnapTile; TILE_COUNT] {
        let c0x = flyout.x + PAD;
        let c1x = c0x + CARD_W + CARD_GAP_X;
        let r0y = flyout.y + PAD;
        let r1y = r0y + CARD_H + CARD_GAP_Y;

        let half_w = (CARD_W - TILE_GAP) / 2; // 51
        let right_w = CARD_W - TILE_GAP - half_w; // 51
        let wide_w = ((CARD_W - TILE_GAP) * 2) / 3; // 68
        let narrow_w = CARD_W - TILE_GAP - wide_w; // 34
        let top_h = (CARD_H - TILE_GAP) / 2; // 31
        let bot_h = CARD_H - TILE_GAP - top_h; // 31

        [
            // Card 0 (Top-Left): 50% | 50%
            SnapTile {
                rect: Rect::new(c0x, r0y, half_w, CARD_H),
                zone: SnapZone::LeftHalf,
            },
            SnapTile {
                rect: Rect::new(c0x + half_w + TILE_GAP, r0y, right_w, CARD_H),
                zone: SnapZone::RightHalf,
            },
            // Card 1 (Top-Right): 66% | 34%
            SnapTile {
                rect: Rect::new(c1x, r0y, wide_w, CARD_H),
                zone: SnapZone::LeftWide,
            },
            SnapTile {
                rect: Rect::new(c1x + wide_w + TILE_GAP, r0y, narrow_w, CARD_H),
                zone: SnapZone::RightNarrow,
            },
            // Card 2 (Bottom-Left): 50% | 25% / 25%
            SnapTile {
                rect: Rect::new(c0x, r1y, half_w, CARD_H),
                zone: SnapZone::LeftHalf,
            },
            SnapTile {
                rect: Rect::new(c0x + half_w + TILE_GAP, r1y, right_w, top_h),
                zone: SnapZone::TopRight,
            },
            SnapTile {
                rect: Rect::new(c0x + half_w + TILE_GAP, r1y + top_h + TILE_GAP, right_w, bot_h),
                zone: SnapZone::BottomRight,
            },
            // Card 3 (Bottom-Right): 4-Way Corner Grid
            SnapTile {
                rect: Rect::new(c1x, r1y, half_w, top_h),
                zone: SnapZone::TopLeft,
            },
            SnapTile {
                rect: Rect::new(c1x + half_w + TILE_GAP, r1y, right_w, top_h),
                zone: SnapZone::TopRight,
            },
            SnapTile {
                rect: Rect::new(c1x, r1y + top_h + TILE_GAP, half_w, bot_h),
                zone: SnapZone::BottomLeft,
            },
            SnapTile {
                rect: Rect::new(c1x + half_w + TILE_GAP, r1y + top_h + TILE_GAP, right_w, bot_h),
                zone: SnapZone::BottomRight,
            },
        ]
    }

    /// Forgiving hover corridor bridging the `□` anchor button and the flyout rectangle.
    fn point_in_safe_zone(mx: i32, my: i32, btn: Rect, flyout: Rect) -> bool {
        let padded_btn = Rect::new(btn.x - 4, btn.y - 4, btn.w + 8, btn.h + 8);
        let padded_fly = Rect::new(flyout.x - 6, flyout.y - 6, flyout.w + 12, flyout.h + 12);
        if padded_btn.contains(mx, my) || padded_fly.contains(mx, my) {
            return true;
        }
        // Vertical corridor between button and flyout so moving straight down never drops hover.
        let bridge_x0 = btn.x.min(flyout.x);
        let bridge_x1 = btn.right().max(flyout.right());
        let bridge_y0 = btn.y.min(flyout.y);
        let bridge_y1 = btn.bottom().max(flyout.bottom());
        mx >= bridge_x0 && mx <= bridge_x1 && my >= bridge_y0 && my <= bridge_y1
    }

    /// Dismisses the flyout smoothly (`true` if state visually changed).
    pub fn dismiss(&mut self, now_tick: u64) -> bool {
        self.pending_target = None;
        self.leave_tick = None;
        let was_open = self.active.take().is_some();
        let had_preview = self.preview_zone.take().is_some();
        if was_open {
            let _ = self.tile_hover.clear(now_tick);
            self.reveal.retarget(0, now_tick, 8, Easing::CubicIn);
        }
        if had_preview || self.preview_alpha.value(now_tick) > 0 {
            self.preview_alpha.retarget(0, now_tick, 8, Easing::SmoothStep);
        }
        was_open || had_preview
    }

    /// Returns `true` if `(mx, my)` currently lies inside the open flyout card.
    pub fn contains_point(&self, mx: i32, my: i32) -> bool {
        self.active
            .map(|(_, _, flyout, _)| flyout.contains(mx, my))
            .unwrap_or(false)
    }

    /// Tracks pointer motion over the window's `□` button and inside the open flyout.
    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_move(
        &mut self,
        mx: i32,
        my: i32,
        hovered_max_btn: Option<(WindowId, Rect)>,
        work_area: Rect,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> bool {
        let mut dirty = false;

        if let Some((active_wid, active_btn, flyout, _)) = self.active {
            // Switching directly to a different window's `□` button opens for that window smoothly.
            if let Some((wid, btn)) = hovered_max_btn {
                if wid != active_wid {
                    let (new_fly, upward) = Self::compute_bounds(btn, screen_w, screen_h);
                    self.active = Some((wid, btn, new_fly, upward));
                    self.last_rect = new_fly;
                    self.last_upward = upward;
                    self.leave_tick = None;
                    let _ = self.tile_hover.clear(now_tick);
                    self.preview_zone = None;
                    self.preview_alpha.retarget(0, now_tick, 8, Easing::SmoothStep);
                    return true;
                }
            }

            if flyout.contains(mx, my) {
                self.leave_tick = None;
                let tiles = Self::tiles_for(flyout);
                let mut found: Option<(usize, SnapZone)> = None;
                for (i, t) in tiles.iter().enumerate() {
                    if t.rect.contains(mx, my) {
                        found = Some((i, t.zone));
                        break;
                    }
                }
                if self.tile_hover.set(found.map(|(i, _)| i), now_tick) {
                    dirty = true;
                }
                let new_zone = found.map(|(_, z)| z);
                if new_zone != self.preview_zone {
                    self.preview_zone = new_zone;
                    dirty = true;
                    if let Some(z) = new_zone {
                        let target = z.rect_for(work_area);
                        if self.preview_alpha.value(now_tick) <= 12 {
                            self.preview_rect =
                                RectTween::animate(flyout, target, now_tick, 14, Easing::CubicOut);
                        } else {
                            self.preview_rect.retarget(target, now_tick, 12, Easing::CubicOut);
                        }
                        self.preview_alpha.retarget(255, now_tick, 10, Easing::CubicOut);
                    } else {
                        self.preview_alpha.retarget(0, now_tick, 8, Easing::SmoothStep);
                    }
                }
                return dirty;
            }

            // Clear tile highlight when cursor moves off the tiles (e.g. back to `□` button).
            if self.tile_hover.clear(now_tick) {
                dirty = true;
            }
            if self.preview_zone.take().is_some() {
                self.preview_alpha.retarget(0, now_tick, 8, Easing::SmoothStep);
                dirty = true;
            }

            if Self::point_in_safe_zone(mx, my, active_btn, flyout) {
                self.leave_tick = None;
            } else if self.leave_tick.is_none() {
                self.leave_tick = Some(now_tick);
            }
            return dirty;
        }

        // Not open yet: manage dwell timer over any window's Maximize (`□`) button.
        match hovered_max_btn {
            Some((wid, btn)) => match self.pending_target {
                Some((pwid, _, _)) if pwid == wid => {
                    // Refresh anchor rect while keeping original dwell start tick.
                    if let Some((_, ref mut pbtn, _)) = self.pending_target {
                        *pbtn = btn;
                    }
                }
                _ => {
                    self.pending_target = Some((wid, btn, now_tick));
                }
            },
            None => {
                self.pending_target = None;
            }
        }
        false
    }

    /// Periodic tick (`100 ms`): triggers dwell open (`450 ms`) and grace dismissal (`180 ms`).
    pub fn on_tick(
        &mut self,
        window_still_exists: impl Fn(WindowId) -> bool,
        screen_w: i32,
        screen_h: i32,
        now_tick: u64,
    ) -> bool {
        if let Some((wid, _, _, _)) = self.active {
            if !window_still_exists(wid) {
                return self.dismiss(now_tick);
            }
            if let Some(lt) = self.leave_tick {
                if now_tick.saturating_sub(lt) >= LEAVE_GRACE_TICKS {
                    return self.dismiss(now_tick);
                }
            }
            return false;
        }

        if let Some((wid, btn, start_tick)) = self.pending_target {
            if !window_still_exists(wid) {
                self.pending_target = None;
                return false;
            }
            if now_tick.saturating_sub(start_tick) >= DWELL_OPEN_TICKS {
                let (flyout, upward) = Self::compute_bounds(btn, screen_w, screen_h);
                self.pending_target = None;
                self.active = Some((wid, btn, flyout, upward));
                self.last_rect = flyout;
                self.last_upward = upward;
                self.leave_tick = None;
                self.tile_hover.snap_clear();
                self.preview_zone = None;
                self.preview_alpha.snap(0);
                self.reveal = ScalarTween::animate(0, 255, now_tick, 12, Easing::CubicOut);
                return true;
            }
        }
        false
    }

    /// Handles a left click while the flyout is open.
    pub fn handle_click(&mut self, mx: i32, my: i32, now_tick: u64) -> SnapFlyoutClick {
        let Some((wid, _, flyout, _)) = self.active else {
            return SnapFlyoutClick::Outside;
        };
        if !flyout.contains(mx, my) {
            let _ = self.dismiss(now_tick);
            return SnapFlyoutClick::Outside;
        }

        let tiles = Self::tiles_for(flyout);
        for t in &tiles {
            if t.rect.contains(mx, my) {
                let zone = t.zone;
                let _ = self.dismiss(now_tick);
                return SnapFlyoutClick::SelectZone {
                    window_id: wid,
                    zone,
                };
            }
        }
        SnapFlyoutClick::ConsumedInside
    }

    /// Renders the live translucent Snap Zone preview rectangle on the desktop when hovering a tile.
    pub fn render_desktop_preview(&self, comp: &mut Compositor, theme: &ArtanTheme, now_tick: u64) {
        let a = self.preview_alpha.value(now_tick).clamp(0, 255) as u8;
        if a <= 6 {
            return;
        }
        let r = self.preview_rect.value(now_tick);
        if r.w < 32 || r.h < 32 {
            return;
        }
        let fill_a = modulate_alpha(if theme.is_light() { 52 } else { 40 }, a);
        let rim_a = modulate_alpha(210, a);
        comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 12, theme.accent, fill_a);
        comp.stroke_rounded_rect_alpha(r.x, r.y, r.w, r.h, 12, theme.accent, rim_a);
    }

    /// Renders the Artan 1.0 frosted-glass 2×2 Snap Layouts Flyout (`Layer 4`).
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, now_tick: u64) {
        let rev = self.reveal.value(now_tick).clamp(0, 255) as u8;
        if rev <= 6 {
            return;
        }

        let (base_rect, upward) = match self.active {
            Some((_, _, r, up)) => (r, up),
            None => (self.last_rect, self.last_upward),
        };
        let slide = ((255 - rev as i32) * 8) / 255;
        let dy = if upward { slide } else { -slide };
        let r = Rect::new(base_rect.x, base_rect.y + dy, base_rect.w, base_rect.h);

        let mut glass =
            GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
        glass.corner_radius = 12;
        glass.tint_alpha = modulate_alpha(if theme.is_light() { 236 } else { 228 }, rev);
        glass.border_alpha = modulate_alpha(glass.border_alpha, rev);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, rev);

        comp.draw_soft_shadow(
            r.x,
            r.y,
            r.w,
            r.h,
            glass.corner_radius,
            12,
            modulate_alpha(theme.shadow_focused, rev),
        );
        comp.draw_glass_surface(r.x, r.y, r.w, r.h, glass);

        let tiles = Self::tiles_for(r);
        let idle_fill = if theme.is_light() {
            theme.surface_alt
        } else {
            crate::framebuffer::RgbColor::new(56, 62, 76)
        };
        let idle_border = if theme.is_light() {
            theme.border_inactive
        } else {
            crate::framebuffer::RgbColor::new(148, 156, 172)
        };

        for (i, t) in tiles.iter().enumerate() {
            let hov_t = self.tile_hover.strength(i, now_tick);
            let fill_col = blend_rgb_u8(idle_fill, theme.accent, hov_t);
            let fill_a = modulate_alpha(lerp_u8(if theme.is_light() { 180 } else { 155 }, 225, hov_t), rev);
            let border_col = blend_rgb_u8(idle_border, theme.accent, hov_t);
            let border_a = modulate_alpha(lerp_u8(165, 255, hov_t), rev);

            comp.fill_rounded_rect_alpha(t.rect.x, t.rect.y, t.rect.w, t.rect.h, 6, fill_col, fill_a);
            comp.stroke_rounded_rect_alpha(
                t.rect.x,
                t.rect.y,
                t.rect.w,
                t.rect.h,
                6,
                border_col,
                border_a,
            );
        }
    }
}
