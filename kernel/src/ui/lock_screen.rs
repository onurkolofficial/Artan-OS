//! # Artan OS Full-Screen Lock, Sign-In & Switch-User Screen (`kernel/src/ui/lock_screen.rs`)
//!
//! Privacy-first full-screen authentication surface rendered directly over the
//! pure desktop wallpaper (zero open windows, panels, or desktop shortcuts visible):
//! - **Top-Left Corner Widget:** Artan OS emblem, version badge, and live session/Safe Mode pill.
//! - **Top-Right Corner Widget:** Interactive Language switcher, Keyboard layout switcher,
//!   Light/Dark theme toggle, and live Wi-Fi / Audio / Battery status telemetry.
//! - **Bottom-Left Corner Widget:** Large anti-aliased TrueType digital clock (`HH:MM:SS`),
//!   localized full weekday/date, and privacy/session status hint.
//! - **Bottom-Right Corner Widget:** Local user account switcher pod (avatar, role, active dot)
//!   stacked above Reboot & Power Off controls.
//! - **Center Floating Auth Card:** Circular glowing user avatar, display name & role,
//!   contextual unlock/switch/sign-in badge, masked password `TextBox`, and primary action button.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::keyboard::{self, KEY_DOWN, KEY_UP};
use crate::drivers::rtc::{self, TimeFormat};
use crate::drivers::{audio, battery, net};
use crate::framebuffer::RgbColor;
use crate::security::{self, UserAccount, UserRole};
use crate::ui::compositor::Compositor;
use crate::ui::effects::GlassStyle;
use crate::ui::icons::{self, IconId};
use crate::ui::image::ImageBuffer;
use crate::ui::kit::{blend_rgb, Button, ButtonVariant, TextBox, UiContext, WidgetEvent, WidgetId};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

const ID_PASS_BOX: WidgetId = 620;
const ID_BTN_UNLOCK: WidgetId = 621;
const MAX_VISIBLE_USERS: usize = 4;

/// Presentation & lifecycle mode of the full-screen authentication screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockScreenMode {
    /// Active user's desktop session is paused & hidden behind the wallpaper;
    /// authenticating as the same user resumes open apps immediately.
    Locked,
    /// Full Sign-Out / Boot Sign-In mode: all user apps are closed;
    /// authenticating starts a fresh session for the chosen user.
    SignIn,
}

/// High-level action emitted by [`LockScreen`] to [`crate::ui::desktop::ArtanDesktop`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockScreenEvent {
    None,
    /// Same user unlocked their currently locked session (resume open windows).
    UnlockedSameUser,
    /// Authenticated a new user session (either after Sign Out or Switch User).
    SignedInNewSession {
        username: String,
        switched_from_active: bool,
    },
    /// User clicked the top-right Theme button on the Lock Screen.
    ToggleTheme,
    /// User clicked the top-right Language button on the Lock Screen.
    CycleLanguage,
    /// User clicked the top-right Keyboard Layout button on the Lock Screen.
    CycleKeyboard,
    /// User clicked Restart in the bottom-right Power pod.
    PowerReboot,
    /// User clicked Power Off in the bottom-right Power pod.
    PowerShutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CornerHover {
    None,
    LangBtn,
    KbdBtn,
    ThemeBtn,
    UserItem(usize),
    RebootBtn,
    PowerBtn,
}

/// Interactive full-screen Lock, Sign-In & Switch-User surface.
pub struct LockScreen {
    active: bool,
    mode: LockScreenMode,
    /// Username that currently owns a running locked session (when `mode == LockScreenMode::Locked`).
    locked_owner: Option<String>,
    /// Optional status banner (e.g., `"Signed out"` notice after Sign Out).
    notice_key: Option<&'static str>,
    users: Vec<UserAccount>,
    selected_idx: usize,
    pass_input: TextBox,
    error_msg: String,
    ui: UiContext,
    corner_hover: CornerHover,
}

impl LockScreen {
    /// Creates an inactive `LockScreen` controller.
    pub fn new() -> Self {
        let mut pass = TextBox::new(ID_PASS_BOX, "Enter password...", 32);
        pass.password_mode = true;
        Self {
            active: false,
            mode: LockScreenMode::Locked,
            locked_owner: None,
            notice_key: None,
            users: Vec::new(),
            selected_idx: 0,
            pass_input: pass,
            error_msg: String::new(),
            ui: UiContext::new(),
            corner_hover: CornerHover::None,
        }
    }

    #[inline]
    pub const fn is_locked(&self) -> bool {
        self.active
    }

    #[inline]
    #[allow(dead_code)]
    pub const fn mode(&self) -> LockScreenMode {
        self.mode
    }

    fn prepare_common(&mut self, select_other_user: bool) {
        self.users = security::list_users();
        let active = security::active_user();
        let cur_idx = self
            .users
            .iter()
            .position(|u| u.username == active.username)
            .unwrap_or(0);
        if select_other_user && self.users.len() > 1 {
            self.selected_idx = (cur_idx + 1) % self.users.len();
        } else {
            self.selected_idx = cur_idx;
        }
        self.pass_input.clear();
        self.refresh_placeholder();
        self.error_msg.clear();
        self.ui = UiContext::new();
        self.ui.set_focus(Some(ID_PASS_BOX));
        self.corner_hover = CornerHover::None;
        self.active = true;
    }

    /// Engages the full-screen Lock Screen for the active user's paused session.
    pub fn open_locked(&mut self) {
        let owner = security::active_user().username;
        self.mode = LockScreenMode::Locked;
        self.locked_owner = Some(owner);
        self.notice_key = None;
        self.prepare_common(false);
    }

    /// Engages the full-screen Lock Screen pre-selecting the next account for fast Switch User.
    pub fn open_switch_user(&mut self) {
        let owner = security::active_user().username;
        self.mode = LockScreenMode::Locked;
        self.locked_owner = Some(owner);
        self.notice_key = Some("lock.notice.switch_user");
        self.prepare_common(true);
    }

    /// Engages the full-screen Sign-In Screen (after Sign Out or when boot sign-in is enabled).
    pub fn open_sign_in(&mut self, signed_out_notice: bool) {
        self.mode = LockScreenMode::SignIn;
        self.locked_owner = None;
        self.notice_key = if signed_out_notice {
            Some("lock.notice.signed_out")
        } else {
            None
        };
        self.prepare_common(false);
    }

    fn selected_user(&self) -> Option<&UserAccount> {
        self.users.get(self.selected_idx)
    }

    fn is_unlocking_same_owner(&self) -> bool {
        if self.mode != LockScreenMode::Locked {
            return false;
        }
        match (&self.locked_owner, self.selected_user()) {
            (Some(owner), Some(sel)) => owner.eq_ignore_ascii_case(&sel.username),
            _ => false,
        }
    }

    fn refresh_placeholder(&mut self) {
        let no_pass = self.selected_user().map(|u| u.pass_hash == 0).unwrap_or(false);
        self.pass_input.placeholder = if no_pass {
            crate::i18n::tr("lock.no_password_hint", "No password required — press Enter")
        } else {
            crate::i18n::tr("lock.password_hint", "Enter password...")
        };
    }

    /// Refreshes cached localized strings (e.g., after clicking the Lock Screen language toggle).
    pub fn refresh_locale(&mut self) {
        self.refresh_placeholder();
        if !self.error_msg.is_empty() {
            self.error_msg =
                crate::i18n::tr("lock.error.bad_password", "Incorrect password. Try again.");
        }
    }

    fn select_user_index(&mut self, idx: usize) {
        if self.users.is_empty() {
            return;
        }
        self.selected_idx = idx % self.users.len();
        self.pass_input.clear();
        self.refresh_placeholder();
        self.error_msg.clear();
        self.ui.set_focus(Some(ID_PASS_BOX));
    }

    fn try_authenticate(&mut self) -> LockScreenEvent {
        let Some(u) = self.users.get(self.selected_idx).cloned() else {
            return LockScreenEvent::None;
        };
        let same_owner = self.is_unlocking_same_owner();
        let was_locked_session = self.mode == LockScreenMode::Locked;

        match security::login(&u.username, &self.pass_input.value) {
            Ok(logged) => {
                self.pass_input.clear();
                self.error_msg.clear();
                self.active = false;
                self.locked_owner = None;
                self.notice_key = None;
                if same_owner {
                    LockScreenEvent::UnlockedSameUser
                } else {
                    LockScreenEvent::SignedInNewSession {
                        username: logged.username,
                        switched_from_active: was_locked_session,
                    }
                }
            }
            Err(_) => {
                self.error_msg =
                    crate::i18n::tr("lock.error.bad_password", "Incorrect password. Try again.");
                self.pass_input.clear();
                LockScreenEvent::None
            }
        }
    }

    // -----------------------------------------------------------------------
    // Responsive Corner-Widget + Center Card Geometry Helpers
    // -----------------------------------------------------------------------

    fn margin(sw: i32) -> i32 {
        if sw >= 960 { 24 } else { 14 }
    }

    fn card_rect(sw: i32, sh: i32) -> Rect {
        let w = 348.min((sw - 48).max(280));
        let h = 290;
        let x = ((sw - w) / 2).max(16);
        let ideal_y = ((sh - h) / 2) - 24;
        let y = ideal_y.clamp(72, (sh - h - 140).max(68));
        Rect::new(x, y, w, h)
    }

    fn top_right_pill_rect(sw: i32) -> Rect {
        let m = Self::margin(sw);
        let w = 296.min((sw / 2) - m);
        Rect::new(sw - m - w, 20, w, 40)
    }

    fn tr_lang_rect(tr: Rect) -> Rect {
        Rect::new(tr.x + 8, tr.y + 6, 54, 28)
    }

    fn tr_kbd_rect(tr: Rect) -> Rect {
        Rect::new(tr.x + 68, tr.y + 6, 60, 28)
    }

    fn tr_theme_rect(tr: Rect) -> Rect {
        Rect::new(tr.x + 134, tr.y + 6, 30, 28)
    }

    fn bottom_left_clock_rect(sw: i32, sh: i32) -> Rect {
        let m = Self::margin(sw);
        let w = 324.min((sw / 2) - m - 8).max(240);
        let h = 114;
        Rect::new(m, (sh - m - h).max(80), w, h)
    }

    fn power_pod_rect(sw: i32, sh: i32) -> Rect {
        let m = Self::margin(sw);
        let w = 276.min((sw / 2) - m - 8).max(220);
        let h = 44;
        Rect::new(sw - m - w, (sh - m - h).max(80), w, h)
    }

    fn power_reboot_rect(pod: Rect) -> Rect {
        let avail = pod.w - 22;
        let rw = (avail * 58) / 100;
        Rect::new(pod.x + 8, pod.y + 6, rw, 32)
    }

    fn power_shutdown_rect(pod: Rect) -> Rect {
        let avail = pod.w - 22;
        let rw = (avail * 58) / 100;
        let sw = avail - rw;
        Rect::new(pod.x + 14 + rw, pod.y + 6, sw, 32)
    }

    fn user_pod_rect(&self, sw: i32, sh: i32) -> Rect {
        let pod_p = Self::power_pod_rect(sw, sh);
        let count = self.users.len().clamp(1, MAX_VISIBLE_USERS) as i32;
        let h = 28 + count * 38 + 6;
        Rect::new(pod_p.x, (pod_p.y - 10 - h).max(74), pod_p.w, h)
    }

    fn user_row_rect(upod: Rect, idx: usize) -> Rect {
        Rect::new(upod.x + 8, upod.y + 26 + (idx as i32) * 38, upod.w - 16, 34)
    }

    fn pass_local_rect(c: Rect) -> Rect {
        Rect::new(26, 174, c.w - 52, 32)
    }

    fn unlock_local_rect(c: Rect) -> Rect {
        Rect::new(26, 218, c.w - 52, 34)
    }

    // -----------------------------------------------------------------------
    // Input Handling
    // -----------------------------------------------------------------------

    /// Processes keyboard input while the full-screen Lock / Sign-In screen is active.
    pub fn handle_key(&mut self, ch: char, sw: i32, sh: i32) -> (bool, LockScreenEvent) {
        if !self.active {
            return (false, LockScreenEvent::None);
        }
        if ch == '\t' || ch == KEY_DOWN {
            if !self.users.is_empty() {
                self.select_user_index(self.selected_idx + 1);
                return (true, LockScreenEvent::None);
            }
        } else if ch == KEY_UP {
            if !self.users.is_empty() {
                let len = self.users.len();
                self.select_user_index((self.selected_idx + len - 1) % len);
                return (true, LockScreenEvent::None);
            }
        } else if ch == '\x1b' {
            if !self.pass_input.value.is_empty() || !self.error_msg.is_empty() {
                self.pass_input.clear();
                self.error_msg.clear();
                return (true, LockScreenEvent::None);
            }
            return (false, LockScreenEvent::None);
        }

        let c = Self::card_rect(sw, sh);
        let in_r = Self::pass_local_rect(c);
        match self.pass_input.handle_key(&mut self.ui, in_r, ch) {
            WidgetEvent::Submitted => {
                let ev = self.try_authenticate();
                (true, ev)
            }
            ev => (ev.is_dirty(), LockScreenEvent::None),
        }
    }

    /// Processes pointer hover & clicks across the 4 corner widgets and center authentication card.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_mouse(
        &mut self,
        mx: i32,
        my: i32,
        left_pressed: bool,
        left_held: bool,
        left_released: bool,
        sw: i32,
        sh: i32,
    ) -> (bool, LockScreenEvent) {
        if !self.active {
            return (false, LockScreenEvent::None);
        }

        let tr = Self::top_right_pill_rect(sw);
        let pod_p = Self::power_pod_rect(sw, sh);
        let upod = self.user_pod_rect(sw, sh);

        // 1. Update live hover state for all corner widgets
        let mut next_hover = CornerHover::None;
        if Self::tr_lang_rect(tr).contains(mx, my) {
            next_hover = CornerHover::LangBtn;
        } else if Self::tr_kbd_rect(tr).contains(mx, my) {
            next_hover = CornerHover::KbdBtn;
        } else if Self::tr_theme_rect(tr).contains(mx, my) {
            next_hover = CornerHover::ThemeBtn;
        } else if Self::power_reboot_rect(pod_p).contains(mx, my) {
            next_hover = CornerHover::RebootBtn;
        } else if Self::power_shutdown_rect(pod_p).contains(mx, my) {
            next_hover = CornerHover::PowerBtn;
        } else if upod.contains(mx, my) {
            let count = self.users.len().min(MAX_VISIBLE_USERS);
            for i in 0..count {
                if Self::user_row_rect(upod, i).contains(mx, my) {
                    next_hover = CornerHover::UserItem(i);
                    break;
                }
            }
        }
        let mut dirty = false;
        if next_hover != self.corner_hover {
            self.corner_hover = next_hover;
            dirty = true;
        }

        // 2. Corner widget click dispatch
        if left_pressed {
            match next_hover {
                CornerHover::LangBtn => {
                    return (true, LockScreenEvent::CycleLanguage);
                }
                CornerHover::KbdBtn => {
                    return (true, LockScreenEvent::CycleKeyboard);
                }
                CornerHover::ThemeBtn => {
                    return (true, LockScreenEvent::ToggleTheme);
                }
                CornerHover::UserItem(idx) => {
                    self.select_user_index(idx);
                    return (true, LockScreenEvent::None);
                }
                CornerHover::RebootBtn => {
                    return (true, LockScreenEvent::PowerReboot);
                }
                CornerHover::PowerBtn => {
                    return (true, LockScreenEvent::PowerShutdown);
                }
                CornerHover::None => {}
            }
        }

        // 3. Center authentication card input & primary Sign In / Unlock button
        let c = Self::card_rect(sw, sh);
        let ev = AppMouseEvent {
            x: mx - c.x,
            y: my - c.y,
            client_w: c.w,
            client_h: c.h,
            left_pressed,
            left_held,
            left_released,
            right_pressed: false,
            scroll_y: 0,
        };
        self.ui.begin_mouse();

        let in_r = Self::pass_local_rect(c);
        let _ = self.pass_input.handle_mouse(&mut self.ui, in_r, ev);

        let btn_r = Self::unlock_local_rect(c);
        let mut out_event = LockScreenEvent::None;
        if Button::new(ID_BTN_UNLOCK, btn_r, "Sign In", ButtonVariant::Primary)
            .handle_mouse(&mut self.ui, ev)
            == WidgetEvent::Clicked
        {
            out_event = self.try_authenticate();
            dirty = true;
        }

        if self.ui.end_mouse(left_released) {
            dirty = true;
        }
        (dirty, out_event)
    }

    // -----------------------------------------------------------------------
    // Rendering (Pure Wallpaper Backdrop + 4 Corner Widgets + Center Auth Card)
    // -----------------------------------------------------------------------

    fn localized_weekday(weekday: u8) -> String {
        match weekday {
            1 => crate::i18n::tr("calendar.weekday.1", "Monday"),
            2 => crate::i18n::tr("calendar.weekday.2", "Tuesday"),
            3 => crate::i18n::tr("calendar.weekday.3", "Wednesday"),
            4 => crate::i18n::tr("calendar.weekday.4", "Thursday"),
            5 => crate::i18n::tr("calendar.weekday.5", "Friday"),
            6 => crate::i18n::tr("calendar.weekday.6", "Saturday"),
            _ => crate::i18n::tr("calendar.weekday.7", "Sunday"),
        }
    }

    fn localized_month(month: u8) -> String {
        match month {
            1 => crate::i18n::tr("calendar.month.1", "January"),
            2 => crate::i18n::tr("calendar.month.2", "February"),
            3 => crate::i18n::tr("calendar.month.3", "March"),
            4 => crate::i18n::tr("calendar.month.4", "April"),
            5 => crate::i18n::tr("calendar.month.5", "May"),
            6 => crate::i18n::tr("calendar.month.6", "June"),
            7 => crate::i18n::tr("calendar.month.7", "July"),
            8 => crate::i18n::tr("calendar.month.8", "August"),
            9 => crate::i18n::tr("calendar.month.9", "September"),
            10 => crate::i18n::tr("calendar.month.10", "October"),
            11 => crate::i18n::tr("calendar.month.11", "November"),
            _ => crate::i18n::tr("calendar.month.12", "December"),
        }
    }

    fn short_lang_badge() -> String {
        let code = crate::i18n::active_code();
        let prefix = code.split('-').next().unwrap_or(&code);
        let mut out = String::new();
        for ch in prefix.chars().take(2) {
            out.push(ch.to_ascii_uppercase());
        }
        if out.is_empty() {
            String::from("EN")
        } else {
            out
        }
    }

    fn draw_corner_glass(comp: &mut Compositor, theme: &ArtanTheme, r: Rect, radius: i32) {
        let mut glass =
            GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
        glass.corner_radius = radius;
        glass.tint_alpha = if theme.is_light() { 205 } else { 196 };
        comp.draw_soft_shadow(r.x, r.y, r.w, r.h, radius, 10, theme.shadow_focused);
        comp.draw_glass_surface(r.x, r.y, r.w, r.h, glass);
    }

    /// Renders the full-screen wallpaper-only Lock & Sign-In screen (`Layer 6`).
    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        brand_icon: Option<&ImageBuffer>,
        tick: u64,
    ) {
        if !self.active {
            return;
        }
        let sw = comp.width();
        let sh = comp.height();
        let m = Self::margin(sw);

        // Subtle atmospheric top & bottom vignette scrims (center wallpaper remains crisp & unobstructed!)
        let scrim = if theme.is_light() {
            RgbColor::new(18, 28, 48)
        } else {
            RgbColor::new(4, 8, 16)
        };
        comp.fill_vertical_gradient_alpha(0, 0, sw, 104, scrim, 92, 0);
        comp.fill_vertical_gradient_alpha(0, (sh - 168).max(0), sw, 168, scrim, 0, 128);

        // ===================================================================
        // 1. TOP-LEFT CORNER WIDGET — Artan OS Brand & Session Status Pill
        // ===================================================================
        let is_safe = crate::recovery::is_safe_mode();
        let status_badge = if is_safe {
            crate::i18n::tr("recovery.safe_badge", "SAFE MODE")
        } else if self.mode == LockScreenMode::Locked {
            crate::i18n::tr("lock.badge.locked", "Locked")
        } else {
            crate::i18n::tr("lock.badge.sign_in", "Sign In")
        };
        let brand_txt = "Artan OS";
        let bw_text = Compositor::measure_text_px(brand_txt);
        let sw_badge = Compositor::measure_text_px(&status_badge) + 18;
        let tl_w = (44 + bw_text + 14 + sw_badge + 12).min((sw / 2) - m);
        let tl = Rect::new(m, 20, tl_w, 40);
        Self::draw_corner_glass(comp, theme, tl, 12);

        if let Some(img) = brand_icon {
            comp.blit_image(img, tl.x + 12, tl.y + 10, 255);
        } else {
            icons::draw_icon(comp, theme, IconId::ArtanLogo, tl.x + 12, tl.y + 10, 20, 255);
        }
        comp.draw_text_clipped(tl.x + 38, tl.y + 12, brand_txt, theme.text_primary, bw_text + 4);

        let badge_x = tl.x + 44 + bw_text + 6;
        let badge_y = tl.y + 8;
        let (b_bg, b_fg) = if is_safe {
            (RgbColor::new(72, 42, 8), RgbColor::new(253, 224, 71))
        } else {
            (theme.surface_alt, theme.accent)
        };
        comp.fill_rounded_rect_alpha(badge_x, badge_y, sw_badge, 24, 12, b_bg, 210);
        let b_tw = Compositor::measure_text_px(&status_badge);
        comp.draw_text_clipped(
            badge_x + (sw_badge - b_tw) / 2,
            badge_y + 4,
            &status_badge,
            b_fg,
            sw_badge - 8,
        );

        // ===================================================================
        // 2. TOP-RIGHT CORNER WIDGET — Interactive Language, Keyboard, Theme & Hardware Status
        // ===================================================================
        let tr = Self::top_right_pill_rect(sw);
        Self::draw_corner_glass(comp, theme, tr, 12);

        // 2a. Language switcher button
        let r_lang = Self::tr_lang_rect(tr);
        let hov_lang = self.corner_hover == CornerHover::LangBtn;
        comp.fill_rounded_rect_alpha(
            r_lang.x,
            r_lang.y,
            r_lang.w,
            r_lang.h,
            9,
            if hov_lang { theme.accent } else { theme.surface_alt },
            if hov_lang { 70 } else { 175 },
        );
        icons::draw_icon(comp, theme, IconId::Globe, r_lang.x + 6, r_lang.y + 6, 16, 245);
        let lang_code = Self::short_lang_badge();
        comp.draw_text_clipped(r_lang.x + 26, r_lang.y + 6, &lang_code, theme.text_primary, 24);

        // 2b. Keyboard layout switcher button
        let r_kbd = Self::tr_kbd_rect(tr);
        let hov_kbd = self.corner_hover == CornerHover::KbdBtn;
        comp.fill_rounded_rect_alpha(
            r_kbd.x,
            r_kbd.y,
            r_kbd.w,
            r_kbd.h,
            9,
            if hov_kbd { theme.accent } else { theme.surface_alt },
            if hov_kbd { 70 } else { 175 },
        );
        icons::draw_icon(comp, theme, IconId::Keyboard, r_kbd.x + 5, r_kbd.y + 6, 16, 245);
        comp.draw_text_clipped(
            r_kbd.x + 24,
            r_kbd.y + 6,
            keyboard::layout().short_badge(),
            theme.text_primary,
            34,
        );

        // 2c. Theme Light/Dark toggle button
        let r_thm = Self::tr_theme_rect(tr);
        let hov_thm = self.corner_hover == CornerHover::ThemeBtn;
        comp.fill_rounded_rect_alpha(
            r_thm.x,
            r_thm.y,
            r_thm.w,
            r_thm.h,
            9,
            if hov_thm { theme.accent } else { theme.surface_alt },
            if hov_thm { 70 } else { 175 },
        );
        icons::draw_icon(
            comp,
            theme,
            if theme.is_light() { IconId::Moon } else { IconId::Sun },
            r_thm.x + 7,
            r_thm.y + 6,
            16,
            245,
        );

        // Vertical divider before hardware status icons
        comp.fill_rect_alpha(tr.x + 171, tr.y + 9, 1, 22, theme.border_inactive, 140);

        // 2d. Compact Wi-Fi, Audio & Battery telemetry
        let ns = net::snapshot();
        let bat = battery::snapshot();
        icons::draw_icon(
            comp,
            theme,
            if ns.wifi_enabled { IconId::Wifi } else { IconId::WifiOff },
            tr.x + 180,
            tr.y + 12,
            16,
            235,
        );
        icons::draw_icon(
            comp,
            theme,
            if audio::is_muted() { IconId::AudioMuted } else { IconId::Audio },
            tr.x + 202,
            tr.y + 12,
            16,
            235,
        );
        icons::draw_icon(
            comp,
            theme,
            if bat.charging { IconId::BatteryCharging } else { IconId::Battery },
            tr.x + 224,
            tr.y + 12,
            16,
            235,
        );
        let bat_txt = format!("{}%", bat.percent);
        comp.draw_text_clipped(tr.x + 244, tr.y + 12, &bat_txt, theme.text_muted, 38);

        // ===================================================================
        // 3. BOTTOM-LEFT CORNER WIDGET — Large Clock, Localized Date & Privacy Hint
        // ===================================================================
        let bl = Self::bottom_left_clock_rect(sw, sh);
        Self::draw_corner_glass(comp, theme, bl, 16);

        let dt = rtc::now_local();
        let (hhmm, ampm) = match rtc::time_format() {
            TimeFormat::Hour24 => (format!("{:02}:{:02}", dt.hour, dt.minute), ""),
            TimeFormat::Hour12 => {
                let pm = dt.hour >= 12;
                let h12 = match dt.hour % 12 {
                    0 => 12,
                    h => h,
                };
                (
                    format!("{:02}:{:02}", h12, dt.minute),
                    if pm { "PM" } else { "AM" },
                )
            }
        };
        let sec_str = format!(":{:02}", dt.second);
        let hhmm_w = Compositor::measure_text_at_px(&hhmm, 44);
        comp.draw_text_at_px(bl.x + 18, bl.y + 10, &hhmm, theme.text_primary, 44, bl.w - 84);
        comp.draw_text_at_px(
            bl.x + 18 + hhmm_w + 4,
            bl.y + 28,
            &sec_str,
            theme.accent,
            20,
            48,
        );
        if !ampm.is_empty() {
            comp.draw_text_clipped(
                bl.x + 18 + hhmm_w + 6,
                bl.y + 14,
                ampm,
                theme.text_muted,
                32,
            );
        }

        let date_full = format!(
            "{}, {} {} {}",
            Self::localized_weekday(dt.weekday),
            dt.day,
            Self::localized_month(dt.month),
            dt.year
        );
        comp.draw_text_clipped(bl.x + 18, bl.y + 64, &date_full, theme.text_primary, bl.w - 32);

        let privacy_note = if self.mode == LockScreenMode::Locked {
            crate::i18n::tr("lock.privacy_note", "Session locked — open apps hidden")
        } else {
            crate::i18n::tr("lock.signin_note", "Select an account to start a session")
        };
        comp.draw_text_clipped(bl.x + 18, bl.y + 86, &privacy_note, theme.text_muted, bl.w - 32);

        // ===================================================================
        // 4. BOTTOM-RIGHT CORNER WIDGETS — User Account Switcher + Power Controls
        // ===================================================================
        let upod = self.user_pod_rect(sw, sh);
        Self::draw_corner_glass(comp, theme, upod, 16);

        let hdr_users = crate::i18n::tr("lock.accounts_header", "Accounts");
        comp.draw_text_clipped(upod.x + 12, upod.y + 7, &hdr_users, theme.text_muted, upod.w - 24);

        let visible_users = self.users.len().min(MAX_VISIBLE_USERS);
        for i in 0..visible_users {
            let u = &self.users[i];
            let ur = Self::user_row_rect(upod, i);
            let is_sel = i == self.selected_idx;
            let is_hov = self.corner_hover == CornerHover::UserItem(i);
            let is_owner = self
                .locked_owner
                .as_deref()
                .map(|o| o.eq_ignore_ascii_case(&u.username))
                .unwrap_or(false);

            let (bg, alpha) = if is_sel {
                (theme.accent, if theme.is_light() { 58 } else { 68 })
            } else if is_hov {
                (blend_rgb(theme.surface_alt, theme.accent, 36), 195)
            } else {
                (theme.surface_alt, 115)
            };
            comp.fill_rounded_rect_alpha(ur.x, ur.y, ur.w, ur.h, 10, bg, alpha);

            // Mini circular initial avatar
            comp.fill_rounded_rect_alpha(
                ur.x + 6,
                ur.y + 5,
                24,
                24,
                12,
                if is_sel { theme.accent } else { theme.surface_recessed },
                if is_sel { 225 } else { 220 },
            );
            let ch = u.display_name.chars().next().unwrap_or('A').to_ascii_uppercase();
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            let iw = Compositor::measure_text_px(s);
            let ifg = if is_sel && !theme.is_light() {
                RgbColor::new(10, 16, 28)
            } else if is_sel {
                RgbColor::new(255, 255, 255)
            } else {
                theme.accent
            };
            comp.draw_text_clipped(ur.x + 6 + (24 - iw) / 2, ur.y + 9, s, ifg, 18);

            // Display name + active-session indicator dot
            let name_w = ur.w - 64;
            comp.draw_text_clipped(ur.x + 36, ur.y + 9, &u.display_name, theme.text_primary, name_w);
            if is_owner {
                comp.fill_rounded_rect_alpha(ur.right() - 28, ur.y + 13, 8, 8, 4, theme.ok_green, 250);
            }
            icons::draw_icon(
                comp,
                theme,
                if u.role == UserRole::Admin {
                    IconId::ShieldAdmin
                } else {
                    IconId::User
                },
                ur.right() - 18,
                ur.y + 10,
                14,
                215,
            );
        }

        // Power pod directly beneath Account Switcher
        let pod_p = Self::power_pod_rect(sw, sh);
        Self::draw_corner_glass(comp, theme, pod_p, 14);

        let r_reb = Self::power_reboot_rect(pod_p);
        let hov_reb = self.corner_hover == CornerHover::RebootBtn;
        comp.fill_rounded_rect_alpha(
            r_reb.x,
            r_reb.y,
            r_reb.w,
            r_reb.h,
            10,
            if hov_reb { theme.accent } else { theme.surface_alt },
            if hov_reb { 70 } else { 175 },
        );
        icons::draw_icon(comp, theme, IconId::Reboot, r_reb.x + 10, r_reb.y + 8, 16, 245);
        let lbl_reb = crate::i18n::tr("lock.power.reboot", "Restart");
        comp.draw_text_clipped(r_reb.x + 30, r_reb.y + 8, &lbl_reb, theme.text_primary, r_reb.w - 34);

        let r_pwr = Self::power_shutdown_rect(pod_p);
        let hov_pwr = self.corner_hover == CornerHover::PowerBtn;
        comp.fill_rounded_rect_alpha(
            r_pwr.x,
            r_pwr.y,
            r_pwr.w,
            r_pwr.h,
            10,
            if hov_pwr {
                theme.danger_red
            } else {
                theme.surface_alt
            },
            if hov_pwr { 225 } else { 175 },
        );
        let pwr_icon_tint = if hov_pwr {
            RgbColor::new(255, 255, 255)
        } else {
            theme.danger_red
        };
        if !icons::draw_named_icon(
            comp,
            "power",
            r_pwr.x + 10,
            r_pwr.y + 8,
            16,
            Some(pwr_icon_tint),
            245,
        ) {
            icons::draw_icon(comp, theme, IconId::PowerOff, r_pwr.x + 10, r_pwr.y + 8, 16, 245);
        }
        let lbl_pwr = crate::i18n::tr("lock.power.shutdown", "Shut Down");
        let pwr_fg = if hov_pwr {
            RgbColor::new(255, 255, 255)
        } else {
            theme.text_primary
        };
        comp.draw_text_clipped(r_pwr.x + 30, r_pwr.y + 8, &lbl_pwr, pwr_fg, r_pwr.w - 34);

        // ===================================================================
        // 5. CENTER FLOATING AUTHENTICATION CARD
        // ===================================================================
        let c = Self::card_rect(sw, sh);
        let mut glass =
            GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
        glass.corner_radius = 18;
        glass.tint_alpha = if theme.is_light() { 214 } else { 202 };
        comp.draw_soft_shadow(c.x, c.y, c.w, c.h, 18, 16, theme.shadow_focused);
        comp.draw_glass_surface(c.x, c.y, c.w, c.h, glass);

        let cur = self.selected_user();
        let is_admin = cur.map(|u| u.role == UserRole::Admin).unwrap_or(false);
        let disp_name = cur
            .map(|u| u.display_name.as_str())
            .unwrap_or("Artan User");
        let uname = cur.map(|u| u.username.as_str()).unwrap_or("artan");

        // Circular glowing user avatar badge (`66x66`)
        let av_sz = 66;
        let av_x = c.x + (c.w - av_sz) / 2;
        let av_y = c.y + 20;
        let ring_col = if is_safe {
            RgbColor::new(245, 158, 11)
        } else {
            theme.accent
        };
        comp.fill_rounded_rect_alpha(av_x - 3, av_y - 3, av_sz + 6, av_sz + 6, 36, ring_col, 68);
        comp.fill_rounded_rect_alpha(av_x, av_y, av_sz, av_sz, 33, theme.surface_recessed, 240);
        comp.stroke_rounded_rect_alpha(av_x, av_y, av_sz, av_sz, 33, ring_col, 245);

        let init = disp_name.chars().next().unwrap_or('A').to_ascii_uppercase();
        let mut ibuf = [0u8; 4];
        let istr = init.encode_utf8(&mut ibuf);
        let iw = Compositor::measure_text_at_px(istr, 28);
        comp.draw_text_at_px(av_x + (av_sz - iw) / 2, av_y + 18, istr, ring_col, 28, av_sz);

        // Mini Admin shield badge on avatar bottom-right
        if is_admin {
            comp.fill_rounded_rect_alpha(av_x + av_sz - 18, av_y + av_sz - 18, 20, 20, 10, theme.surface, 245);
            comp.stroke_rounded_rect_alpha(av_x + av_sz - 18, av_y + av_sz - 18, 20, 20, 10, ring_col, 220);
            icons::draw_icon(comp, theme, IconId::ShieldAdmin, av_x + av_sz - 15, av_y + av_sz - 15, 14, 255);
        }

        // Large centered display name
        let dw = Compositor::measure_text_at_px(disp_name, 22);
        comp.draw_text_at_px(
            c.x + ((c.w - dw) / 2).max(16),
            c.y + 96,
            disp_name,
            theme.text_primary,
            22,
            c.w - 32,
        );

        // Subtitle: `@username • Role`
        let role_lbl = if is_admin {
            crate::i18n::tr("user.role.admin", "Administrator")
        } else {
            crate::i18n::tr("user.role.standard", "Standard User")
        };
        let sub_line = format!("@{}  •  {}", uname, role_lbl);
        let sw_sub = Compositor::measure_text_px(&sub_line);
        comp.draw_text_clipped(
            c.x + ((c.w - sw_sub) / 2).max(16),
            c.y + 123,
            &sub_line,
            theme.text_muted,
            c.w - 32,
        );

        // Contextual status badge (Unlock vs Switch User vs Signed Out)
        let (ctx_txt, ctx_col) = if self.mode == LockScreenMode::Locked && !self.is_unlocking_same_owner() {
            (
                crate::i18n::tr("lock.switch_warning", "Switch user (ends active session)"),
                theme.warn_amber,
            )
        } else if let Some(nk) = self.notice_key {
            let def = if nk == "lock.notice.signed_out" {
                "Session signed out cleanly"
            } else {
                "Select an account to switch"
            };
            (crate::i18n::tr(nk, def), theme.accent)
        } else if self.is_unlocking_same_owner() {
            (
                crate::i18n::tr("lock.unlock_resume", "Unlock to resume your session"),
                theme.accent,
            )
        } else {
            (
                crate::i18n::tr("lock.session_title", "Artan OS Session"),
                theme.text_muted,
            )
        };
        let cw_txt = Compositor::measure_text_px(&ctx_txt);
        comp.draw_text_clipped(
            c.x + ((c.w - cw_txt) / 2).max(16),
            c.y + 148,
            &ctx_txt,
            ctx_col,
            c.w - 32,
        );

        // Password input box
        let in_r = Self::pass_local_rect(c);
        self.pass_input
            .render(comp, theme, &self.ui, in_r, c.x, c.y, true, tick);

        // Primary Unlock / Sign In button
        let btn_r = Self::unlock_local_rect(c);
        let lbl_btn = if self.is_unlocking_same_owner() {
            crate::i18n::tr("lock.unlock_btn", "Unlock")
        } else {
            crate::i18n::tr("lock.sign_in", "Sign In")
        };
        Button::new(ID_BTN_UNLOCK, btn_r, &lbl_btn, ButtonVariant::Primary)
            .render(comp, theme, &self.ui, c.x, c.y);

        // Error message or subtle hint at bottom of card
        if !self.error_msg.is_empty() {
            let ew = Compositor::measure_text_px(&self.error_msg);
            comp.draw_text_clipped(
                c.x + ((c.w - ew) / 2).max(16),
                c.y + 260,
                &self.error_msg,
                theme.danger_red,
                c.w - 32,
            );
        } else {
            let hint = crate::i18n::tr(
                "lock.default_hint",
                "Default: artan / artan  |  guest / (empty)",
            );
            let hw = Compositor::measure_text_px(&hint);
            comp.draw_text_clipped(
                c.x + ((c.w - hw) / 2).max(16),
                c.y + 260,
                &hint,
                theme.text_muted,
                c.w - 32,
            );
        }
    }
}
