//! # Artan UI Hardware OSD Overlay (`kernel/src/ui/osd.rs`)
//!
//! Renders the frosted-glass `Layer 5` On-Screen Display pill triggered by
//! `Fn+` / Multimedia Volume & Brightness hotkeys with smooth fade-in, hold,
//! and auto-dismiss fade-out animation.

use artan_ui::{draw_osd_pill, OsdKind};

use crate::ui::animation::{Easing, ScalarTween};
use crate::ui::bridge::{to_ui_theme, KernelPainter};
use crate::ui::compositor::Compositor;
use crate::ui::theme::ArtanTheme;

/// Hold duration before auto-dismiss fade-out begins (`160` ticks = `1.6s` @ 100 Hz).
const OSD_HOLD_TICKS: u64 = 160;
/// Smooth entrance fade-in duration (`10` ticks = `100 ms`).
const OSD_FADE_IN_TICKS: u64 = 10;
/// Smooth exit fade-out duration (`14` ticks = `140 ms`).
const OSD_FADE_OUT_TICKS: u64 = 14;

/// Stateful Ring 0 Volume & Brightness OSD overlay (`Layer 5`).
pub struct OsdOverlay {
    active: bool,
    fading_out: bool,
    kind: OsdKind,
    percent: u8,
    shown_tick: u64,
    opacity: ScalarTween,
}

impl OsdOverlay {
    /// Creates an initially hidden OSD overlay.
    pub fn new() -> Self {
        Self {
            active: false,
            fading_out: false,
            kind: OsdKind::Volume,
            percent: 0,
            shown_tick: 0,
            opacity: ScalarTween::settled(0),
        }
    }

    /// Shows or refreshes the OSD pill for `kind` at `percent` (`0..=100`).
    pub fn show(&mut self, kind: OsdKind, percent: u8, now_tick: u64) {
        self.kind = kind;
        self.percent = percent.min(100);
        self.shown_tick = now_tick;
        self.fading_out = false;
        if !self.active || self.opacity.value(now_tick) < 250 {
            self.opacity
                .retarget(255, now_tick, OSD_FADE_IN_TICKS, Easing::CubicOut);
        }
        self.active = true;
    }

    /// Returns `true` while the OSD pill is currently visible on screen.
    #[inline]
    pub fn is_visible(&self, now_tick: u64) -> bool {
        self.active || self.opacity.value(now_tick) > 4
    }

    /// Returns `true` while entrance or exit fade animation is actively running.
    #[inline]
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.opacity.is_active(now_tick)
    }

    /// Advances the auto-dismiss timer; returns `true` when visibility/fade state transitions.
    pub fn on_tick(&mut self, now_tick: u64) -> bool {
        if !self.active && !self.opacity.is_active(now_tick) {
            return false;
        }
        if self.active
            && !self.fading_out
            && now_tick.saturating_sub(self.shown_tick) >= OSD_HOLD_TICKS
        {
            self.fading_out = true;
            self.opacity
                .retarget(0, now_tick, OSD_FADE_OUT_TICKS, Easing::CubicIn);
            return true;
        }
        if self.fading_out && !self.opacity.is_active(now_tick) {
            self.active = false;
            self.fading_out = false;
            return true;
        }
        false
    }

    /// Renders the frosted-glass OSD pill onto `comp` above the bottom panel when active.
    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        screen_w: i32,
        screen_h: i32,
        bottom_offset: i32,
        now_tick: u64,
    ) {
        let alpha = self.opacity.value(now_tick).clamp(0, 255) as u8;
        if alpha <= 4 {
            return;
        }
        let title = match self.kind {
            OsdKind::Volume => crate::i18n::tr("osd.volume", "Volume"),
            OsdKind::VolumeMuted => crate::i18n::tr("osd.muted", "Muted"),
            OsdKind::Brightness => crate::i18n::tr("osd.brightness", "Brightness"),
        };
        let ui_theme = to_ui_theme(theme);
        let mut painter = KernelPainter(comp);
        draw_osd_pill(
            &mut painter,
            &ui_theme,
            screen_w,
            screen_h,
            bottom_offset,
            self.kind,
            &title,
            self.percent,
            alpha,
        );
    }
}
