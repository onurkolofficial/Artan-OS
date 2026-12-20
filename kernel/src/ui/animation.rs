//! # Kernel Animation Re-Export Bridge (`kernel/src/ui/animation.rs`)
//!
//! Delegates all easing, tweening, and hover transition logic directly to the
//! unified [`artan_ui::animation`] engine (zero duplicated math in Ring 0).

#[allow(unused_imports)]
pub use artan_ui::animation::{
    is_enabled, lerp_i32, lerp_u8, modulate_alpha, scaled_duration, set_enabled, set_speed_percent,
    speed_percent, Easing, HoverTransition, ScalarTween, Q16_ONE,
};

use artan_ui::Color;

use crate::framebuffer::RgbColor;
use crate::ui::bridge::{color_to_rgb, from_ui_rect, to_ui_rect};
use crate::ui::theme::Rect;

/// Kernel `Rect` wrapper delegating directly to [`artan_ui::RectTween`].
#[derive(Debug, Clone, Copy)]
pub struct RectTween(artan_ui::RectTween);

impl RectTween {
    #[inline]
    pub const fn settled(rect: Rect) -> Self {
        Self(artan_ui::RectTween::settled(to_ui_rect(rect)))
    }

    #[inline]
    pub fn animate(
        from: Rect,
        to: Rect,
        now_tick: u64,
        nominal_ticks: u64,
        easing: Easing,
    ) -> Self {
        Self(artan_ui::RectTween::animate(
            to_ui_rect(from),
            to_ui_rect(to),
            now_tick,
            nominal_ticks,
            easing,
        ))
    }

    #[inline]
    pub fn retarget(
        &mut self,
        new_to: Rect,
        now_tick: u64,
        nominal_ticks: u64,
        easing: Easing,
    ) {
        self.0
            .retarget(to_ui_rect(new_to), now_tick, nominal_ticks, easing);
    }

    #[inline]
    pub fn snap(&mut self, rect: Rect) {
        self.0.snap(to_ui_rect(rect));
    }

    #[inline]
    pub fn is_active(&self, now_tick: u64) -> bool {
        self.0.is_active(now_tick)
    }

    #[inline]
    pub fn value(&self, now_tick: u64) -> Rect {
        from_ui_rect(self.0.value(now_tick))
    }
}

/// Computes a centered scaled rectangle via [`artan_ui::scaled_centered_rect`].
#[inline]
pub fn scaled_centered_rect(rect: Rect, scale_pct: i32, dy: i32) -> Rect {
    from_ui_rect(artan_ui::scaled_centered_rect(
        to_ui_rect(rect),
        scale_pct,
        dy,
    ))
}

/// Linearly blends two `RgbColor` values using `t_256` in `0..=256`.
#[inline]
pub fn blend_rgb(a: RgbColor, b: RgbColor, t_256: i32) -> RgbColor {
    let t_u8 = ((t_256.clamp(0, 256) * 255 + 128) >> 8) as u8;
    blend_rgb_u8(a, b, t_u8)
}

/// Linearly blends two `RgbColor` values using strength `t` in `0..=255`.
#[inline]
pub fn blend_rgb_u8(a: RgbColor, b: RgbColor, t: u8) -> RgbColor {
    color_to_rgb(Color::from_rgb24(a.0).mix(Color::from_rgb24(b.0), t))
}
