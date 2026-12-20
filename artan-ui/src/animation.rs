//! # Artan UI Pure-Integer Animation Engine (`artan-ui/src/animation.rs`)
//!
//! Hardware-independent `#![no_std]`, zero-floating-point (`Q16` = `65536` fixed-point)
//! tweening, easing, and hover transition engine shared identically by Ring 0 kernel
//! shell surfaces and all Ring 3 `.artapp` applications.

use core::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use crate::color::{Color, Rect};

/// Fixed-point unit (`1.0` = `65536`).
pub const Q16_ONE: i64 = 65_536;

/// Global runtime switch enabling or disabling UI animations (`anim on|off`).
static ANIM_ENABLED: AtomicBool = AtomicBool::new(true);

/// Global animation speed percentage (`100` = `1.0x`, `200` = `2.0x` faster, `50` = `0.5x` slower).
static ANIM_SPEED_PCT: AtomicU16 = AtomicU16::new(100);

#[inline]
pub fn is_enabled() -> bool {
    ANIM_ENABLED.load(Ordering::Relaxed)
}

pub fn set_enabled(enabled: bool) {
    ANIM_ENABLED.store(enabled, Ordering::Relaxed);
}

#[inline]
pub fn speed_percent() -> u16 {
    ANIM_SPEED_PCT.load(Ordering::Relaxed)
}

pub fn set_speed_percent(pct: u16) {
    ANIM_SPEED_PCT.store(pct.clamp(50, 250), Ordering::Relaxed);
}

/// Scales a nominal tick duration (`1 tick = 10 ms`) according to `is_enabled()` and `speed_percent()`.
#[inline]
pub fn scaled_duration(nominal_ticks: u64) -> u64 {
    if !is_enabled() || nominal_ticks == 0 {
        return 0;
    }
    let pct = speed_percent().max(50) as u64;
    ((nominal_ticks * 100 + (pct / 2)) / pct).max(1)
}

/// Easing curve profiles mapping normalized time `t` in `[0, Q16_ONE]` to eased progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    Linear,
    SmoothStep,
    CubicOut,
    CubicIn,
    QuartOut,
    SpringOut,
}

impl Easing {
    #[inline]
    pub fn eval_q16(self, t_q16: i64) -> i64 {
        let t = t_q16.clamp(0, Q16_ONE);
        if t == 0 {
            return 0;
        }
        if t == Q16_ONE {
            return Q16_ONE;
        }
        match self {
            Self::Linear => t,
            Self::SmoothStep => {
                let t2 = (t * t) >> 16;
                let t3 = (t2 * t) >> 16;
                3 * t2 - 2 * t3
            }
            Self::CubicOut => {
                let inv = Q16_ONE - t;
                let inv2 = (inv * inv) >> 16;
                let inv3 = (inv2 * inv) >> 16;
                Q16_ONE - inv3
            }
            Self::CubicIn => {
                let t2 = (t * t) >> 16;
                (t2 * t) >> 16
            }
            Self::QuartOut => {
                let inv = Q16_ONE - t;
                let inv2 = (inv * inv) >> 16;
                let inv4 = (inv2 * inv2) >> 16;
                Q16_ONE - inv4
            }
            Self::SpringOut => {
                let u = t - Q16_ONE;
                let u2 = (u * u) >> 16;
                let u3 = (u2 * u) >> 16;
                Q16_ONE + ((140_902 * u3) >> 16) + ((75_366 * u2) >> 16)
            }
        }
    }
}

/// Time-synchronized scalar `i32` interpolator.
#[derive(Debug, Clone, Copy)]
pub struct ScalarTween {
    from: i32,
    to: i32,
    start_tick: u64,
    duration_ticks: u64,
    easing: Easing,
}

impl ScalarTween {
    #[inline]
    pub const fn settled(val: i32) -> Self {
        Self {
            from: val,
            to: val,
            start_tick: 0,
            duration_ticks: 0,
            easing: Easing::Linear,
        }
    }

    pub fn animate(
        from: i32,
        to: i32,
        now_tick: u64,
        nominal_ticks: u64,
        easing: Easing,
    ) -> Self {
        let dur = scaled_duration(nominal_ticks);
        if dur == 0 || from == to {
            Self::settled(to)
        } else {
            Self {
                from,
                to,
                start_tick: now_tick,
                duration_ticks: dur,
                easing,
            }
        }
    }

    pub fn retarget(
        &mut self,
        new_to: i32,
        now_tick: u64,
        nominal_ticks: u64,
        easing: Easing,
    ) {
        if self.to == new_to && self.is_active(now_tick) {
            return;
        }
        let cur = self.value(now_tick);
        *self = Self::animate(cur, new_to, now_tick, nominal_ticks, easing);
    }

    #[inline]
    pub fn snap(&mut self, val: i32) {
        *self = Self::settled(val);
    }

    #[inline]
    pub const fn target(&self) -> i32 {
        self.to
    }

    #[inline]
    pub fn is_active(&self, now_tick: u64) -> bool {
        self.duration_ticks > 0
            && self.from != self.to
            && now_tick.saturating_sub(self.start_tick) < self.duration_ticks
    }

    pub fn value(&self, now_tick: u64) -> i32 {
        if !self.is_active(now_tick) {
            return self.to;
        }
        let elapsed = now_tick.saturating_sub(self.start_tick);
        let t_q16 = ((elapsed as i64) * Q16_ONE) / (self.duration_ticks as i64);
        let p_q16 = self.easing.eval_q16(t_q16);
        let delta = (self.to - self.from) as i64;
        self.from + (((delta * p_q16) + 32_768) >> 16) as i32
    }
}

/// Time-synchronized 2D [`Rect`] interpolator (`x, y, w, h`).
#[derive(Debug, Clone, Copy)]
pub struct RectTween {
    from: Rect,
    to: Rect,
    start_tick: u64,
    duration_ticks: u64,
    easing: Easing,
}

impl RectTween {
    #[inline]
    pub const fn settled(rect: Rect) -> Self {
        Self {
            from: rect,
            to: rect,
            start_tick: 0,
            duration_ticks: 0,
            easing: Easing::Linear,
        }
    }

    pub fn animate(
        from: Rect,
        to: Rect,
        now_tick: u64,
        nominal_ticks: u64,
        easing: Easing,
    ) -> Self {
        let dur = scaled_duration(nominal_ticks);
        if dur == 0 || from == to {
            Self::settled(to)
        } else {
            Self {
                from,
                to,
                start_tick: now_tick,
                duration_ticks: dur,
                easing,
            }
        }
    }

    pub fn retarget(
        &mut self,
        new_to: Rect,
        now_tick: u64,
        nominal_ticks: u64,
        easing: Easing,
    ) {
        let cur = self.value(now_tick);
        *self = Self::animate(cur, new_to, now_tick, nominal_ticks, easing);
    }

    #[inline]
    pub fn snap(&mut self, rect: Rect) {
        *self = Self::settled(rect);
    }

    #[inline]
    pub fn is_active(&self, now_tick: u64) -> bool {
        self.duration_ticks > 0
            && self.from != self.to
            && now_tick.saturating_sub(self.start_tick) < self.duration_ticks
    }

    pub fn value(&self, now_tick: u64) -> Rect {
        if !self.is_active(now_tick) {
            return self.to;
        }
        let elapsed = now_tick.saturating_sub(self.start_tick);
        let t_q16 = ((elapsed as i64) * Q16_ONE) / (self.duration_ticks as i64);
        let p_q16 = self.easing.eval_q16(t_q16);
        let interp = |a: i32, b: i32| -> i32 {
            a + (((((b - a) as i64) * p_q16) + 32_768) >> 16) as i32
        };
        Rect::new(
            interp(self.from.x, self.to.x),
            interp(self.from.y, self.to.y),
            interp(self.from.w, self.to.w).max(24),
            interp(self.from.h, self.to.h).max(20),
        )
    }
}

/// Computes a centered scaled rectangle (`scale_pct`% around `rect`'s center + `dy` offset).
pub fn scaled_centered_rect(rect: Rect, scale_pct: i32, dy: i32) -> Rect {
    let nw = ((rect.w * scale_pct) / 100).max(64);
    let nh = ((rect.h * scale_pct) / 100).max(36);
    let nx = rect.x + (rect.w - nw) / 2;
    let ny = rect.y + (rect.h - nh) / 2 + dy;
    Rect::new(nx, ny, nw, nh)
}

/// Linearly interpolates between two `u8` values using strength `t` in `0..=255`.
#[inline]
pub const fn lerp_u8(a: u8, b: u8, t: u8) -> u8 {
    if t == 0 {
        a
    } else if t == 255 {
        b
    } else {
        let ai = a as i32;
        let bi = b as i32;
        (ai + (((bi - ai) * (t as i32) + 127) / 255)) as u8
    }
}

/// Linearly interpolates between two `i32` values using strength `t` in `0..=255`.
#[inline]
pub const fn lerp_i32(a: i32, b: i32, t: u8) -> i32 {
    if t == 0 {
        a
    } else if t == 255 {
        b
    } else {
        a + ((((b - a) as i64) * (t as i64) + 127) / 255) as i32
    }
}

/// Scales an `u8` alpha value (`0..=255`) by an opacity factor (`0..=255`).
#[inline]
pub const fn modulate_alpha(alpha: u8, opacity: u8) -> u8 {
    if opacity >= 255 {
        alpha
    } else {
        (((alpha as u32) * (opacity as u32) + 127) / 255) as u8
    }
}

/// Linearly blends two [`Color`] values (RGB + alpha) using strength `t` in `0..=255`.
#[inline]
pub const fn blend_color_u8(a: Color, b: Color, t: u8) -> Color {
    let rgb = a.mix(b, t);
    rgb.with_alpha(lerp_u8(a.a(), b.a(), t))
}

/// Smooth pure-integer per-target hover transition tracker (`0..=255`).
#[derive(Debug, Clone, Copy)]
pub struct HoverTransition<T: Copy + PartialEq> {
    current: Option<T>,
    cur_tween: ScalarTween,
    previous: Option<T>,
    prev_tween: ScalarTween,
    enter_ticks: u64,
    exit_ticks: u64,
}

impl<T: Copy + PartialEq> HoverTransition<T> {
    pub const fn new(enter_ticks: u64, exit_ticks: u64) -> Self {
        Self {
            current: None,
            cur_tween: ScalarTween::settled(0),
            previous: None,
            prev_tween: ScalarTween::settled(0),
            enter_ticks,
            exit_ticks,
        }
    }

    #[inline]
    pub const fn current(&self) -> Option<T> {
        self.current
    }

    pub fn set(&mut self, next: Option<T>, now_tick: u64) -> bool {
        if self.current == next {
            return false;
        }
        let old_cur = self.current;
        let old_cur_val = self.cur_tween.value(now_tick).clamp(0, 255);
        let old_prev = self.previous;
        let old_prev_val = self.prev_tween.value(now_tick).clamp(0, 255);

        match next {
            Some(target) => {
                let start_val = if old_prev == Some(target) {
                    old_prev_val
                } else {
                    0
                };
                if let Some(prev_t) = old_cur {
                    self.previous = Some(prev_t);
                    self.prev_tween = ScalarTween::animate(
                        old_cur_val,
                        0,
                        now_tick,
                        self.exit_ticks,
                        Easing::CubicOut,
                    );
                } else {
                    self.previous = None;
                    self.prev_tween = ScalarTween::settled(0);
                }
                self.current = Some(target);
                self.cur_tween = ScalarTween::animate(
                    start_val,
                    255,
                    now_tick,
                    self.enter_ticks,
                    Easing::CubicOut,
                );
            }
            None => {
                if let Some(prev_t) = old_cur {
                    self.previous = Some(prev_t);
                    self.prev_tween = ScalarTween::animate(
                        old_cur_val,
                        0,
                        now_tick,
                        self.exit_ticks,
                        Easing::CubicOut,
                    );
                }
                self.current = None;
                self.cur_tween = ScalarTween::settled(0);
            }
        }
        true
    }

    #[inline]
    pub fn clear(&mut self, now_tick: u64) -> bool {
        self.set(None, now_tick)
    }

    pub fn snap_clear(&mut self) {
        self.current = None;
        self.cur_tween = ScalarTween::settled(0);
        self.previous = None;
        self.prev_tween = ScalarTween::settled(0);
    }

    #[inline]
    pub fn strength(&self, target: T, now_tick: u64) -> u8 {
        if self.current == Some(target) {
            self.cur_tween.value(now_tick).clamp(0, 255) as u8
        } else if self.previous == Some(target) {
            self.prev_tween.value(now_tick).clamp(0, 255) as u8
        } else {
            0
        }
    }

    #[inline]
    pub fn is_active(&self, now_tick: u64) -> bool {
        self.cur_tween.is_active(now_tick) || self.prev_tween.is_active(now_tick)
    }
}
