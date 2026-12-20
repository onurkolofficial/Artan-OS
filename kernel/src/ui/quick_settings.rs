//! # Artan UI Quick Settings Control Center Popup (`kernel/src/ui/quick_settings.rs`)
//!
//! Frosted-glass Quick Settings tray popup (matching the Artan 1.0 control panel):
//! - 2×3 grid of tactile cyan-accent toggle tiles (**Wi-Fi**, **Bluetooth**, **Gece Işığı**,
//!   **Koyu Tema**, **Güç Tasarrufu**, **Yüzen Panel**),
//! - Live **Master Audio Volume** (`0..100%`) and **Display Brightness** (`40..100%`) sliders,
//! - Quick action row (**Donanım**, **Ayarlar**, **Kilitle**).

use alloc::format;
use alloc::string::String;

use crate::drivers::battery::{self, PowerProfile};
use crate::drivers::{audio, bluetooth, display, net};
use crate::framebuffer::RgbColor;
use crate::ui::animation::{
    blend_rgb_u8, lerp_u8, modulate_alpha, Easing, HoverTransition, ScalarTween,
};
use crate::ui::compositor::Compositor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::icons::{self, IconId};
use crate::ui::lifecycle::{BuiltinAppKind, DesktopAction};
use crate::ui::panel::{
    self, PanelMode, BOTTOM_BAR_H, DUAL_TOP_BAR_H, PANEL_FLOAT_MARGIN_X, PANEL_FLOAT_MARGIN_Y,
    TOP_ONLY_BAR_H,
};
use crate::ui::theme::{ArtanTheme, Rect};

const QS_W: i32 = 332;
const QS_H: i32 = 332;

pub enum QuickSettingsClick {
    Outside,
    Consumed,
    Action {
        action: DesktopAction,
        close_popup: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuickHover {
    Tile(usize),
    VolSlider,
    BrightSlider,
    Footer(usize),
}

pub struct QuickSettingsPopup {
    open: bool,
    dragging_slider: Option<u8>, // Some(0) = audio, Some(1) = brightness
    reveal: ScalarTween,
    hover: HoverTransition<QuickHover>,
}

impl QuickSettingsPopup {
    pub const fn new() -> Self {
        Self {
            open: false,
            dragging_slider: None,
            reveal: ScalarTween::settled(0),
            hover: HoverTransition::new(8, 11),
        }
    }

    pub fn clear_hover(&mut self, now_tick: u64) -> bool {
        self.hover.clear(now_tick)
    }

    #[inline]
    pub const fn is_open(&self) -> bool {
        self.open
    }

    #[inline]
    pub fn is_animating(&self, now_tick: u64) -> bool {
        self.reveal.is_active(now_tick) || self.hover.is_active(now_tick)
    }

    pub fn toggle(&mut self, now_tick: u64) {
        if self.open {
            let _ = self.close(now_tick);
        } else {
            self.open = true;
            self.dragging_slider = None;
            self.hover.snap_clear();
            self.reveal.retarget(255, now_tick, 14, Easing::CubicOut);
        }
    }

    pub fn close(&mut self, now_tick: u64) -> bool {
        if self.open {
            self.open = false;
            self.dragging_slider = None;
            let _ = self.hover.clear(now_tick);
            self.reveal.retarget(0, now_tick, 9, Easing::CubicIn);
            true
        } else {
            false
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_move(
        &mut self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        anchor_tray: Rect,
        sw: i32,
        sh: i32,
        now_tick: u64,
    ) -> bool {
        if !self.open {
            return self.clear_hover(now_tick);
        }
        let r = self.bounds(panel_mode, floating, anchor_tray, sw, sh);
        let mut next: Option<QuickHover> = None;
        if r.contains(mx, my) {
            for idx in 0..6 {
                if Self::tile_rect(r, idx).contains(mx, my) {
                    next = Some(QuickHover::Tile(idx));
                    break;
                }
            }
            if next.is_none() {
                if Self::vol_track(r).contains(mx, my) {
                    next = Some(QuickHover::VolSlider);
                } else if Self::bright_track(r).contains(mx, my) {
                    next = Some(QuickHover::BrightSlider);
                } else {
                    for idx in 0..3 {
                        if Self::footer_btn(r, idx).contains(mx, my) {
                            next = Some(QuickHover::Footer(idx));
                            break;
                        }
                    }
                }
            }
        }
        self.hover.set(next, now_tick)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn contains(
        &self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        anchor_tray: Rect,
        sw: i32,
        sh: i32,
    ) -> bool {
        self.open && self.bounds(panel_mode, floating, anchor_tray, sw, sh).contains(mx, my)
    }

    fn bounds(
        &self,
        panel_mode: PanelMode,
        floating: bool,
        anchor_tray: Rect,
        sw: i32,
        sh: i32,
    ) -> Rect {
        let fx = if floating { PANEL_FLOAT_MARGIN_X } else { 8 };
        let fy = if floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        // Horizontally center popup directly on the System Tray / Quick Settings pill (clamped to screen margins).
        let ideal_x = if anchor_tray.w > 0 {
            anchor_tray.x + (anchor_tray.w - QS_W) / 2
        } else {
            sw - QS_W - fx
        };
        let x = ideal_x.clamp(fx, (sw - QS_W - fx).max(fx));
        let y = match panel_mode {
            PanelMode::TopOnly => TOP_ONLY_BAR_H + fy + 8,
            PanelMode::TopAndBottom => DUAL_TOP_BAR_H + fy + 8,
            PanelMode::BottomOnly => (sh - BOTTOM_BAR_H - fy - QS_H - 8).max(12),
        };
        Rect::new(x, y, QS_W, QS_H)
    }

    fn tile_rect(r: Rect, idx: usize) -> Rect {
        let col = (idx % 2) as i32;
        let row = (idx / 2) as i32;
        let gap = 8;
        let tw = (r.w - 28 - gap) / 2;
        let th = 50;
        Rect::new(r.x + 14 + col * (tw + gap), r.y + 14 + row * (th + gap), tw, th)
    }

    fn vol_track(r: Rect) -> Rect {
        Rect::new(r.x + 42, r.y + 196, r.w - 96, 22)
    }

    fn bright_track(r: Rect) -> Rect {
        Rect::new(r.x + 42, r.y + 228, r.w - 96, 22)
    }

    fn footer_btn(r: Rect, idx: usize) -> Rect {
        let gap = 8;
        let bw = (r.w - 28 - gap * 2) / 3;
        Rect::new(r.x + 14 + (idx as i32) * (bw + gap), r.bottom() - 42, bw, 28)
    }

    fn apply_slider_x(track: Rect, mx: i32, min_v: i32, max_v: i32) -> u8 {
        let rel = (mx - track.x).clamp(0, track.w.max(1));
        let val = min_v + (rel * (max_v - min_v) + track.w / 2) / track.w.max(1);
        val.clamp(min_v, max_v) as u8
    }

    #[allow(clippy::too_many_arguments)]
    pub fn handle_mouse(
        &mut self,
        mx: i32,
        my: i32,
        just_pressed: bool,
        left_held: bool,
        panel_mode: PanelMode,
        floating: bool,
        anchor_tray: Rect,
        sw: i32,
        sh: i32,
        theme: &ArtanTheme,
        now_tick: u64,
    ) -> QuickSettingsClick {
        if !self.open {
            return QuickSettingsClick::Outside;
        }
        let r = self.bounds(panel_mode, floating, anchor_tray, sw, sh);

        if !left_held {
            self.dragging_slider = None;
        } else if let Some(sidx) = self.dragging_slider {
            if sidx == 0 {
                let v = Self::apply_slider_x(Self::vol_track(r), mx, 0, 100);
                audio::set_volume(v);
            } else {
                let b = Self::apply_slider_x(Self::bright_track(r), mx, 40, 100);
                display::set_brightness(b);
            }
            return QuickSettingsClick::Consumed;
        }

        if !just_pressed {
            return QuickSettingsClick::Consumed;
        }

        if !r.contains(mx, my) {
            let _ = self.close(now_tick);
            return QuickSettingsClick::Outside;
        }

        // 2x3 quick toggle tiles
        for idx in 0..6 {
            if Self::tile_rect(r, idx).contains(mx, my) {
                match idx {
                    0 => {
                        let on = !net::snapshot().wifi_enabled;
                        net::set_wifi_enabled(on);
                        return QuickSettingsClick::Consumed;
                    }
                    1 => {
                        let on = !bluetooth::snapshot().powered;
                        bluetooth::set_powered(on);
                        return QuickSettingsClick::Consumed;
                    }
                    2 => {
                        display::set_night_light(!display::night_light());
                        return QuickSettingsClick::Consumed;
                    }
                    3 => {
                        return QuickSettingsClick::Action {
                            action: DesktopAction::SetThemeMode(theme.mode.toggle()),
                            close_popup: false,
                        };
                    }
                    4 => {
                        let cur = battery::snapshot().profile;
                        let next = if cur == PowerProfile::PowerSaver {
                            PowerProfile::Balanced
                        } else {
                            PowerProfile::PowerSaver
                        };
                        battery::set_profile(next);
                        return QuickSettingsClick::Consumed;
                    }
                    _ => {
                        return QuickSettingsClick::Action {
                            action: DesktopAction::SetPanelFloating(!panel::is_floating()),
                            close_popup: false,
                        };
                    }
                }
            }
        }

        // Sliders
        let vt = Self::vol_track(r);
        if vt.contains(mx, my) {
            self.dragging_slider = Some(0);
            audio::set_volume(Self::apply_slider_x(vt, mx, 0, 100));
            return QuickSettingsClick::Consumed;
        }
        let bt = Self::bright_track(r);
        if bt.contains(mx, my) {
            self.dragging_slider = Some(1);
            display::set_brightness(Self::apply_slider_x(bt, mx, 40, 100));
            return QuickSettingsClick::Consumed;
        }

        // Footer buttons
        if Self::footer_btn(r, 0).contains(mx, my) {
            let _ = self.close(now_tick);
            return QuickSettingsClick::Action {
                action: DesktopAction::SpawnApp(BuiltinAppKind::DeviceManager),
                close_popup: true,
            };
        }
        if Self::footer_btn(r, 1).contains(mx, my) {
            let _ = self.close(now_tick);
            return QuickSettingsClick::Action {
                action: DesktopAction::SpawnApp(BuiltinAppKind::Appearance),
                close_popup: true,
            };
        }
        if Self::footer_btn(r, 2).contains(mx, my) {
            let _ = self.close(now_tick);
            return QuickSettingsClick::Action {
                action: DesktopAction::LockSession,
                close_popup: true,
            };
        }

        QuickSettingsClick::Consumed
    }

    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        panel_mode: PanelMode,
        floating: bool,
        anchor_tray: Rect,
        now_tick: u64,
    ) {
        let op_i32 = self.reveal.value(now_tick).clamp(0, 255);
        if op_i32 <= 4 {
            return;
        }
        let op = op_i32 as u8;
        let sw = comp.width();
        let sh = comp.height();
        let base = self.bounds(panel_mode, floating, anchor_tray, sw, sh);
        let slide_px = ((255 - op_i32) * 12) / 255;
        let anim_y = match panel_mode {
            PanelMode::BottomOnly => base.y + slide_px,
            PanelMode::TopOnly | PanelMode::TopAndBottom => base.y - slide_px,
        };
        let r = Rect::new(base.x, anim_y, base.w, base.h);

        let fx = effects::config();
        let mut glass =
            GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
        glass.corner_radius = 16;
        glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
        glass.border_alpha = modulate_alpha(glass.border_alpha, op);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);
        comp.draw_soft_shadow(
            r.x,
            r.y,
            r.w,
            r.h,
            16,
            (fx.shadow_spread as i32).max(10),
            modulate_alpha(theme.shadow_focused, op),
        );
        comp.draw_glass_surface(r.x, r.y, r.w, r.h, glass);

        let ns = net::snapshot();
        let bts = bluetooth::snapshot();
        let pwr = battery::snapshot();
        let nl = display::night_light();
        let is_dark = !theme.is_light();
        let is_float = panel::is_floating();

        let t_on = crate::i18n::tr("common.on", "On");
        let t_off = crate::i18n::tr("common.off", "Off");
        let tiles: [(IconId, String, String, bool); 6] = [
            (
                IconId::Wifi,
                crate::i18n::tr("quicksettings.wifi", "Wi-Fi"),
                if ns.wifi_enabled { t_on.clone() } else { t_off.clone() },
                ns.wifi_enabled,
            ),
            (
                IconId::Bluetooth,
                crate::i18n::tr("quicksettings.bluetooth", "Bluetooth"),
                if bts.powered { t_on.clone() } else { t_off.clone() },
                bts.powered,
            ),
            (
                IconId::Display,
                crate::i18n::tr("quicksettings.night_light", "Night Light"),
                if nl { t_on.clone() } else { t_off.clone() },
                nl,
            ),
            (
                IconId::Settings,
                crate::i18n::tr("quicksettings.dark_theme", "Dark Theme"),
                if is_dark {
                    crate::i18n::tr("quicksettings.dark", "Dark")
                } else {
                    crate::i18n::tr("quicksettings.light", "Light")
                },
                is_dark,
            ),
            (
                IconId::Battery,
                crate::i18n::tr("quicksettings.power_saver", "Power Saver"),
                if pwr.profile == PowerProfile::PowerSaver {
                    t_on.clone()
                } else {
                    crate::i18n::tr("quicksettings.balanced", "Balanced")
                },
                pwr.profile == PowerProfile::PowerSaver,
            ),
            (
                IconId::UiKit,
                crate::i18n::tr("quicksettings.floating_bar", "Floating Bar"),
                if is_float {
                    t_on
                } else {
                    crate::i18n::tr("quicksettings.docked", "Docked")
                },
                is_float,
            ),
        ];

        for (idx, (icon, title, sub, active)) in tiles.iter().enumerate() {
            let icon = *icon;
            let active = *active;
            let tr = Self::tile_rect(r, idx);
            let h_str = self.hover.strength(QuickHover::Tile(idx), now_tick);
            let (bg, alpha, title_fg, sub_fg) = if active {
                let hov_bg =
                    crate::ui::bridge::blend_rgb(theme.accent, RgbColor::new(255, 255, 255), 42);
                (
                    blend_rgb_u8(theme.accent, hov_bg, h_str),
                    lerp_u8(236, 248, h_str),
                    if theme.is_light() {
                        RgbColor::new(255, 255, 255)
                    } else {
                        RgbColor::new(10, 16, 26)
                    },
                    if theme.is_light() {
                        RgbColor::new(232, 240, 255)
                    } else {
                        RgbColor::new(24, 42, 62)
                    },
                )
            } else {
                let hov_bg = crate::ui::bridge::blend_rgb(theme.surface_alt, theme.accent, 48);
                (
                    blend_rgb_u8(theme.surface_alt, hov_bg, h_str),
                    lerp_u8(200, 226, h_str),
                    theme.text_primary,
                    blend_rgb_u8(theme.text_muted, theme.text_primary, h_str),
                )
            };
            comp.fill_rounded_rect_alpha(
                tr.x,
                tr.y,
                tr.w,
                tr.h,
                12,
                bg,
                modulate_alpha(alpha, op),
            );
            icons::draw_icon(comp, theme, icon, tr.x + 10, tr.y + 15, 20, op);
            if op >= 72 {
                comp.draw_text_clipped(tr.x + 38, tr.y + 8, title, title_fg, tr.w - 44);
                comp.draw_text_clipped(tr.x + 38, tr.y + 26, sub, sub_fg, tr.w - 44);
            }
        }

        // Divider before sliders
        comp.fill_rect_alpha(
            r.x + 14,
            r.y + 186,
            r.w - 28,
            1,
            theme.border_inactive,
            modulate_alpha(110, op),
        );

        // Live Audio & Brightness Cyan Sliders with smooth hover halo bloom
        let vol_hl = if self.dragging_slider == Some(0) {
            255
        } else {
            self.hover.strength(QuickHover::VolSlider, now_tick)
        };
        let bright_hl = if self.dragging_slider == Some(1) {
            255
        } else {
            self.hover.strength(QuickHover::BrightSlider, now_tick)
        };
        Self::draw_slider_row(
            comp,
            theme,
            r.x + 16,
            Self::vol_track(r),
            if audio::is_muted() { IconId::AudioMuted } else { IconId::Audio },
            audio::volume(),
            0,
            100,
            vol_hl,
            op,
        );
        Self::draw_slider_row(
            comp,
            theme,
            r.x + 16,
            Self::bright_track(r),
            IconId::Display,
            display::brightness(),
            40,
            100,
            bright_hl,
            op,
        );

        // Divider + footer buttons (`Devices`, `Settings`, `Lock`)
        comp.fill_rect_alpha(
            r.x + 14,
            r.bottom() - 52,
            r.w - 28,
            1,
            theme.border_inactive,
            modulate_alpha(110, op),
        );
        let footer_labels = [
            crate::i18n::tr("quicksettings.devices", "Devices"),
            crate::i18n::tr("quicksettings.settings", "Settings"),
            crate::i18n::tr("quicksettings.lock", "Lock"),
        ];
        for (idx, lbl) in footer_labels.iter().enumerate() {
            let br = Self::footer_btn(r, idx);
            let h_str = self.hover.strength(QuickHover::Footer(idx), now_tick);
            let bg = blend_rgb_u8(theme.surface_alt, theme.accent, (h_str as u16 * 140 / 255) as u8);
            let alpha = modulate_alpha(lerp_u8(195, 224, h_str), op);
            comp.fill_rounded_rect_alpha(br.x, br.y, br.w, br.h, 9, bg, alpha);
            if op >= 72 {
                let lw = Compositor::measure_text_px(lbl);
                comp.draw_text_clipped(
                    br.x + (br.w - lw) / 2,
                    br.y + 6,
                    lbl,
                    theme.text_primary,
                    br.w - 8,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_row(
        comp: &mut Compositor,
        theme: &ArtanTheme,
        icon_x: i32,
        track: Rect,
        icon: IconId,
        val: u8,
        min_v: u8,
        max_v: u8,
        highlight_str: u8,
        op: u8,
    ) {
        icons::draw_icon(comp, theme, icon, icon_x, track.y + 3, 16, modulate_alpha(240, op));
        let rail_y = track.y + track.h / 2 - 2;
        comp.fill_rounded_rect_alpha(
            track.x,
            rail_y,
            track.w,
            4,
            2,
            theme.surface_alt,
            modulate_alpha(220, op),
        );

        let span = (max_v - min_v).max(1) as i32;
        let fill_w = (((val.saturating_sub(min_v) as i32) * track.w) / span).clamp(0, track.w);
        if fill_w > 0 {
            comp.fill_rounded_rect_alpha(
                track.x,
                rail_y,
                fill_w,
                4,
                2,
                theme.accent,
                modulate_alpha(250, op),
            );
        }
        let knob_x = (track.x + fill_w - 4).clamp(track.x, track.right() - 8);
        if highlight_str > 4 {
            let halo_a = modulate_alpha(lerp_u8(0, 110, highlight_str), op);
            comp.fill_rounded_rect_alpha(knob_x - 4, rail_y - 7, 16, 18, 8, theme.accent, halo_a);
        }
        comp.fill_rounded_rect_alpha(
            knob_x,
            rail_y - 4,
            8,
            12,
            4,
            RgbColor::new(248, 250, 255),
            op,
        );

        if op >= 72 {
            let pct = format!("%{}", val);
            comp.draw_text_clipped(track.right() + 10, track.y + 3, &pct, theme.text_primary, 42);
        }
    }
}
