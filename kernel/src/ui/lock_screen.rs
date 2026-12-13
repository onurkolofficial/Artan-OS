//! # Artan OS Graphical Lock & Switch-User Screen (`kernel/src/ui/lock_screen.rs`)
//!
//! Full-screen frosted-glass `Layer 6` authentication overlay for **Phase 10**:
//! - Displays live RTC clock/date, selectable local user accounts (`Admin` / `Standard`),
//!   password `TextBox` (`*` masked), and unlocks or switches sessions via [`crate::security::login`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::rtc;
use crate::framebuffer::RgbColor;
use crate::security::{self, UserAccount, UserRole};
use crate::ui::compositor::Compositor;
use crate::ui::effects::GlassStyle;
use crate::ui::icons::{self, IconId};
use crate::ui::kit::{
    Button, ButtonVariant, Label, Layout, LayoutDirection, TextAlign, TextBox, TextTone,
    UiContext, WidgetEvent, WidgetId,
};
use crate::ui::lifecycle::AppMouseEvent;
use crate::ui::theme::{ArtanTheme, Rect};

const ID_USER_BASE: WidgetId = 600;
const ID_PASS_BOX: WidgetId = 620;
const ID_BTN_UNLOCK: WidgetId = 621;

/// Interactive `Layer 6` lock & login overlay.
pub struct LockScreen {
    locked: bool,
    users: Vec<UserAccount>,
    selected_idx: usize,
    pass_input: TextBox,
    error_msg: String,
    ui: UiContext,
}

impl LockScreen {
    /// Creates an unlocked `LockScreen` controller.
    pub fn new() -> Self {
        let mut pass = TextBox::new(ID_PASS_BOX, "Password (artan / empty)...", 32);
        pass.password_mode = true;
        Self {
            locked: false,
            users: Vec::new(),
            selected_idx: 0,
            pass_input: pass,
            error_msg: String::new(),
            ui: UiContext::new(),
        }
    }

    #[inline]
    pub const fn is_locked(&self) -> bool {
        self.locked
    }

    /// Engages the full-screen lock / switch-user overlay.
    pub fn lock(&mut self) {
        self.users = security::list_users();
        let active = security::active_user();
        self.selected_idx = self
            .users
            .iter()
            .position(|u| u.username == active.username)
            .unwrap_or(0);
        self.pass_input.clear();
        self.error_msg.clear();
        self.ui = UiContext::new();
        self.ui.set_focus(Some(ID_PASS_BOX));
        self.locked = true;
    }

    fn card_rect(sw: i32, sh: i32) -> Rect {
        let w = 400;
        let h = 304;
        Rect::new(((sw - w) / 2).max(16), ((sh - h) / 2 + 24).max(80), w, h)
    }

    fn try_unlock(&mut self) -> bool {
        let Some(u) = self.users.get(self.selected_idx) else {
            return false;
        };
        let uname = u.username.clone();
        match security::login(&uname, &self.pass_input.value) {
            Ok(_) => {
                self.pass_input.clear();
                self.error_msg.clear();
                self.locked = false;
                true
            }
            Err(err) => {
                self.error_msg = String::from(err);
                self.pass_input.clear();
                true
            }
        }
    }

    /// Processes keyboard input while locked.
    pub fn handle_key(&mut self, ch: char, sw: i32, sh: i32) -> bool {
        if !self.locked {
            return false;
        }
        let c = Self::card_rect(sw, sh);
        let in_r = Rect::new(24, 178, c.w - 48, 30);
        match self.pass_input.handle_key(&mut self.ui, in_r, ch) {
            WidgetEvent::Submitted => self.try_unlock(),
            ev => ev.is_dirty(),
        }
    }

    /// Processes mouse events while locked.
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
    ) -> bool {
        if !self.locked {
            return false;
        }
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

        let count = self.users.len().clamp(1, 3);
        let urow = Rect::new(24, 118, c.w - 48, 30);
        for i in 0..count {
            let ur = Layout::split_equal(LayoutDirection::Horizontal, urow, count, i, 6);
            let lbl = self.users.get(i).map(|u| u.username.as_str()).unwrap_or("user");
            let btn = Button::new(
                ID_USER_BASE + i as u16,
                ur,
                lbl,
                ButtonVariant::Toggle {
                    active: i == self.selected_idx,
                },
            );
            if btn.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                self.selected_idx = i;
                self.pass_input.clear();
                self.error_msg.clear();
                self.ui.set_focus(Some(ID_PASS_BOX));
            }
        }

        let in_r = Rect::new(24, 178, c.w - 48, 30);
        let _ = self.pass_input.handle_mouse(&mut self.ui, in_r, ev);

        let btn_r = Rect::new(24, 222, c.w - 48, 32);
        if Button::new(ID_BTN_UNLOCK, btn_r, "Sign In", ButtonVariant::Primary)
            .handle_mouse(&mut self.ui, ev)
            == WidgetEvent::Clicked
        {
            let _ = self.try_unlock();
        }

        self.ui.end_mouse(left_released)
    }

    /// Renders the full-screen frosted lock overlay (`Layer 6`).
    pub fn render(&self, comp: &mut Compositor, theme: &ArtanTheme, tick: u64) {
        if !self.locked {
            return;
        }
        let sw = comp.width();
        let sh = comp.height();

        // Full-screen translucent glass veil over the live desktop wallpaper
        comp.fill_rect_alpha(
            0,
            0,
            sw,
            sh,
            if theme.is_light() {
                RgbColor::new(210, 224, 242)
            } else {
                RgbColor::new(6, 10, 18)
            },
            175,
        );

        // Large centered 2x scaled digital clock + date subtitle above the login card
        let dt = rtc::now_local();
        let clock_big = format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second);
        let clock_w = Compositor::measure_text_scaled_px(&clock_big, 2);
        let clock_fg = if theme.is_light() {
            theme.text_primary
        } else {
            RgbColor::new(244, 248, 255)
        };
        comp.draw_text_scaled(((sw - clock_w) / 2).max(16), 24, &clock_big, clock_fg, 2, sw - 32);

        let date_str = format!(
            "{} {:02}.{:02}.{:04}",
            rtc::weekday_short_en(dt.weekday),
            dt.day,
            dt.month,
            dt.year
        );
        let dw = Compositor::measure_text_px(&date_str);
        comp.draw_text_clipped(
            ((sw - dw) / 2).max(16),
            64,
            &date_str,
            theme.text_muted,
            sw - 32,
        );

        let c = Self::card_rect(sw, sh);
        let glass = GlassStyle::popup_menu(theme.surface, theme.border_active, theme.is_light());
        comp.draw_soft_shadow(c.x, c.y, c.w, c.h, glass.corner_radius, 12, theme.shadow_focused);
        comp.draw_glass_surface(c.x, c.y, c.w, c.h, glass);

        let cur = self.users.get(self.selected_idx);
        let is_admin = cur.map(|u| u.role == UserRole::Admin).unwrap_or(false);
        icons::draw_icon(
            comp,
            theme,
            if is_admin { IconId::ShieldAdmin } else { IconId::User },
            c.x + (c.w - 40) / 2,
            c.y + 18,
            40,
            255,
        );

        let title = cur
            .map(|u| format!("{} [{}]", u.display_name, u.role.label()))
            .unwrap_or_else(|| String::from("Artan OS Session"));
        Label::new(Rect::new(16, 68, c.w - 32, 22), &title)
            .align(TextAlign::Center)
            .render(comp, theme, c.x, c.y);

        Label::new(Rect::new(24, 96, c.w - 48, 18), "User Account:")
            .tone(TextTone::Muted)
            .render(comp, theme, c.x, c.y);

        let count = self.users.len().clamp(1, 3);
        let urow = Rect::new(24, 118, c.w - 48, 30);
        for i in 0..count {
            let ur = Layout::split_equal(LayoutDirection::Horizontal, urow, count, i, 6);
            let lbl = self.users.get(i).map(|u| u.username.as_str()).unwrap_or("user");
            Button::new(
                ID_USER_BASE + i as u16,
                ur,
                lbl,
                ButtonVariant::Toggle {
                    active: i == self.selected_idx,
                },
            )
            .render(comp, theme, &self.ui, c.x, c.y);
        }

        Label::new(Rect::new(24, 156, c.w - 48, 18), "Password:")
            .tone(TextTone::Muted)
            .render(comp, theme, c.x, c.y);
        let in_r = Rect::new(24, 178, c.w - 48, 30);
        self.pass_input
            .render(comp, theme, &self.ui, in_r, c.x, c.y, true, tick);

        let btn_r = Rect::new(24, 222, c.w - 48, 32);
        Button::new(ID_BTN_UNLOCK, btn_r, "Sign In", ButtonVariant::Primary)
            .render(comp, theme, &self.ui, c.x, c.y);

        if !self.error_msg.is_empty() {
            Label::new(Rect::new(24, 264, c.w - 48, 20), &self.error_msg)
                .tone(TextTone::Danger)
                .align(TextAlign::Center)
                .render(comp, theme, c.x, c.y);
        } else {
            Label::new(
                Rect::new(24, 264, c.w - 48, 20),
                "Default: artan / artan  |  guest / (empty)",
            )
            .tone(TextTone::Muted)
            .align(TextAlign::Center)
            .render(comp, theme, c.x, c.y);
        }
    }
}
