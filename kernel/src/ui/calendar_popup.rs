//! # Artan UI Calendar Widget Popup (`kernel/src/ui/calendar_popup.rs`)
//!
//! Frosted-glass calendar popup anchored to the Panel Clock pill (matching the
//! Artan 1.0 design language): month switcher (`<` / `>`), crisp 7×6 calendar grid,
//! highlighted `#38BDF8` today badge, and `Bugün` reset button.

use alloc::format;
use alloc::string::String;

use crate::drivers::rtc;
use crate::framebuffer::RgbColor;
use crate::ui::animation::{
    blend_rgb_u8, lerp_u8, modulate_alpha, Easing, HoverTransition, ScalarTween,
};
use crate::ui::compositor::Compositor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::panel::{
    PanelMode, BOTTOM_BAR_H, DUAL_TOP_BAR_H, PANEL_FLOAT_MARGIN_Y, TOP_ONLY_BAR_H,
};
use crate::ui::theme::{ArtanTheme, Rect};

const POPUP_W: i32 = 292;
const POPUP_H: i32 = 308;

pub enum CalendarClick {
    Outside,
    Consumed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CalHover {
    Prev,
    Next,
    Today,
    Day(i32),
}

pub struct CalendarPopup {
    open: bool,
    view_year: i32,
    view_month: u8, // 1..=12
    reveal: ScalarTween,
    month_slide: ScalarTween,
    hover: HoverTransition<CalHover>,
}

impl CalendarPopup {
    pub fn new() -> Self {
        let now = rtc::now_local();
        Self {
            open: false,
            view_year: now.year as i32,
            view_month: now.month,
            reveal: ScalarTween::settled(0),
            month_slide: ScalarTween::settled(0),
            hover: HoverTransition::new(7, 10),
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
        self.reveal.is_active(now_tick)
            || self.month_slide.is_active(now_tick)
            || self.hover.is_active(now_tick)
    }

    pub fn toggle(&mut self, now_tick: u64) {
        if self.open {
            let _ = self.close(now_tick);
        } else {
            let now = rtc::now_local();
            self.view_year = now.year as i32;
            self.view_month = now.month;
            self.hover.snap_clear();
            self.month_slide = ScalarTween::settled(0);
            self.open = true;
            self.reveal.retarget(255, now_tick, 14, Easing::CubicOut);
        }
    }

    pub fn close(&mut self, now_tick: u64) -> bool {
        if self.open {
            self.open = false;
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
        sw: i32,
        sh: i32,
        now_tick: u64,
    ) -> bool {
        if !self.open {
            return self.clear_hover(now_tick);
        }
        let r = self.bounds(panel_mode, floating, sw, sh);
        let mut next: Option<CalHover> = None;
        if r.contains(mx, my) {
            if Self::prev_btn(r).contains(mx, my) {
                next = Some(CalHover::Prev);
            } else if Self::next_btn(r).contains(mx, my) {
                next = Some(CalHover::Next);
            } else if Self::today_btn(r).contains(mx, my) {
                next = Some(CalHover::Today);
            } else {
                let gx0 = r.x + 14;
                let cw = (r.w - 28) / 7;
                let grid_top = r.y + 80;
                let rh = 29;
                if mx >= gx0 && mx < gx0 + cw * 7 && my >= grid_top && my < grid_top + rh * 6 {
                    let col = (mx - gx0) / cw;
                    let row = (my - grid_top) / rh;
                    next = Some(CalHover::Day(row * 7 + col));
                }
            }
        }
        self.hover.set(next, now_tick)
    }

    pub fn contains(
        &self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        sw: i32,
        sh: i32,
    ) -> bool {
        self.open && self.bounds(panel_mode, floating, sw, sh).contains(mx, my)
    }

    fn bounds(&self, panel_mode: PanelMode, floating: bool, sw: i32, sh: i32) -> Rect {
        let fy = if floating { PANEL_FLOAT_MARGIN_Y } else { 0 };
        let x = match panel_mode {
            PanelMode::TopAndBottom => ((sw - POPUP_W) / 2).max(12),
            PanelMode::TopOnly | PanelMode::BottomOnly => (sw - POPUP_W - 14).max(12),
        };
        let y = match panel_mode {
            PanelMode::TopOnly => TOP_ONLY_BAR_H + fy + 8,
            PanelMode::TopAndBottom => DUAL_TOP_BAR_H + fy + 8,
            PanelMode::BottomOnly => (sh - BOTTOM_BAR_H - fy - POPUP_H - 8).max(12),
        };
        Rect::new(x, y, POPUP_W, POPUP_H)
    }

    fn prev_btn(r: Rect) -> Rect {
        Rect::new(r.x + 14, r.y + 14, 28, 26)
    }

    fn next_btn(r: Rect) -> Rect {
        Rect::new(r.right() - 42, r.y + 14, 28, 26)
    }

    fn today_btn(r: Rect) -> Rect {
        Rect::new(r.right() - 78, r.bottom() - 38, 64, 26)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn handle_click(
        &mut self,
        mx: i32,
        my: i32,
        panel_mode: PanelMode,
        floating: bool,
        sw: i32,
        sh: i32,
        now_tick: u64,
    ) -> CalendarClick {
        if !self.open {
            return CalendarClick::Outside;
        }
        let r = self.bounds(panel_mode, floating, sw, sh);
        if !r.contains(mx, my) {
            let _ = self.close(now_tick);
            return CalendarClick::Outside;
        }
        if Self::prev_btn(r).contains(mx, my) {
            if self.view_month == 1 {
                self.view_month = 12;
                self.view_year = (self.view_year - 1).max(1970);
            } else {
                self.view_month -= 1;
            }
            self.month_slide = ScalarTween::animate(-24, 0, now_tick, 11, Easing::CubicOut);
            return CalendarClick::Consumed;
        }
        if Self::next_btn(r).contains(mx, my) {
            if self.view_month == 12 {
                self.view_month = 1;
                self.view_year = (self.view_year + 1).min(2999);
            } else {
                self.view_month += 1;
            }
            self.month_slide = ScalarTween::animate(24, 0, now_tick, 11, Easing::CubicOut);
            return CalendarClick::Consumed;
        }
        if Self::today_btn(r).contains(mx, my) {
            let now = rtc::now_local();
            let cur_ord = self.view_year * 12 + self.view_month as i32;
            let tgt_ord = (now.year as i32) * 12 + now.month as i32;
            if cur_ord != tgt_ord {
                let dir = if tgt_ord > cur_ord { 24 } else { -24 };
                self.month_slide = ScalarTween::animate(dir, 0, now_tick, 11, Easing::CubicOut);
            }
            self.view_year = now.year as i32;
            self.view_month = now.month;
            return CalendarClick::Consumed;
        }
        CalendarClick::Consumed
    }

    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        panel_mode: PanelMode,
        floating: bool,
        now_tick: u64,
    ) {
        let op_i32 = self.reveal.value(now_tick).clamp(0, 255);
        if op_i32 <= 4 {
            return;
        }
        let op = op_i32 as u8;
        let sw = comp.width();
        let sh = comp.height();
        let base = self.bounds(panel_mode, floating, sw, sh);
        let slide_px = ((255 - op_i32) * 12) / 255;
        let anim_y = match panel_mode {
            PanelMode::BottomOnly => base.y + slide_px,
            PanelMode::TopOnly | PanelMode::TopAndBottom => base.y - slide_px,
        };
        let r = Rect::new(base.x, anim_y, base.w, base.h);

        let fx = effects::config();
        let mut glass =
            GlassStyle::popup_menu(theme.surface, theme.border_inactive, theme.is_light());
        glass.corner_radius = 14;
        glass.tint_alpha = modulate_alpha(glass.tint_alpha, op);
        glass.border_alpha = modulate_alpha(glass.border_alpha, op);
        glass.highlight_alpha = modulate_alpha(glass.highlight_alpha, op);
        comp.draw_soft_shadow(
            r.x,
            r.y,
            r.w,
            r.h,
            14,
            (fx.shadow_spread as i32).max(10),
            modulate_alpha(theme.shadow_focused, op),
        );
        comp.draw_glass_surface(r.x, r.y, r.w, r.h, glass);

        // Header: `<`  "Month Year"  `>`
        let pb = Self::prev_btn(r);
        let nb = Self::next_btn(r);
        let pb_t = self.hover.strength(CalHover::Prev, now_tick);
        let nb_t = self.hover.strength(CalHover::Next, now_tick);
        let pb_bg = blend_rgb_u8(theme.surface_alt, theme.accent, (pb_t as u16 * 120 / 255) as u8);
        let nb_bg = blend_rgb_u8(theme.surface_alt, theme.accent, (nb_t as u16 * 120 / 255) as u8);
        comp.fill_rounded_rect_alpha(
            pb.x,
            pb.y,
            pb.w,
            pb.h,
            8,
            pb_bg,
            modulate_alpha(lerp_u8(185, 225, pb_t), op),
        );
        comp.fill_rounded_rect_alpha(
            nb.x,
            nb.y,
            nb.w,
            nb.h,
            8,
            nb_bg,
            modulate_alpha(lerp_u8(185, 225, nb_t), op),
        );
        if op >= 72 {
            comp.draw_text_clipped(
                pb.x + 10,
                pb.y + 5,
                "<",
                blend_rgb_u8(theme.text_primary, theme.accent, pb_t),
                12,
            );
            comp.draw_text_clipped(
                nb.x + 10,
                nb.y + 5,
                ">",
                blend_rgb_u8(theme.text_primary, theme.accent, nb_t),
                12,
            );

            let title = format!("{} {}", month_name(self.view_month), self.view_year);
            let tw = Compositor::measure_text_px(&title);
            comp.draw_text_clipped(
                r.x + (r.w - tw) / 2,
                r.y + 19,
                &title,
                theme.text_primary,
                r.w - 96,
            );
        }

        // Weekday headings (`Mo Tu We Th Fr Sa Su` localized via `.artloc`)
        let days_hdr = [
            crate::i18n::tr("calendar.day.mon", "Mo"),
            crate::i18n::tr("calendar.day.tue", "Tu"),
            crate::i18n::tr("calendar.day.wed", "We"),
            crate::i18n::tr("calendar.day.thu", "Th"),
            crate::i18n::tr("calendar.day.fri", "Fr"),
            crate::i18n::tr("calendar.day.sat", "Sa"),
            crate::i18n::tr("calendar.day.sun", "Su"),
        ];
        let gx0 = r.x + 14;
        let gy0 = r.y + 54;
        let cw = (r.w - 28) / 7;
        if op >= 72 {
            for (i, lbl) in days_hdr.iter().enumerate() {
                let lw = Compositor::measure_text_px(lbl);
                comp.draw_text_clipped(
                    gx0 + (i as i32) * cw + (cw - lw) / 2,
                    gy0,
                    lbl,
                    theme.text_muted,
                    cw,
                );
            }
        }

        // Compute 6x7 day cells starting Monday (with smooth month-switch horizontal slide!)
        let now = rtc::now_local();
        let first_epoch =
            rtc::civil_to_epoch_secs(self.view_year as u16, self.view_month, 1, 12, 0, 0);
        let first_wd = rtc::epoch_secs_to_datetime(first_epoch, 0).weekday; // 1=Mon..7=Sun
        let lead = (first_wd.saturating_sub(1)) as i32;
        let dim = days_in_month(self.view_year, self.view_month) as i32;
        let (py, pm) = if self.view_month == 1 {
            (self.view_year - 1, 12)
        } else {
            (self.view_year, self.view_month - 1)
        };
        let prev_dim = days_in_month(py, pm) as i32;

        let grid_top = gy0 + 26;
        let rh = 29;
        let slide_x = self.month_slide.value(now_tick);
        comp.set_clip(Some(Rect::new(gx0, grid_top, cw * 7, rh * 6)));
        for idx in 0..42i32 {
            let col = idx % 7;
            let row = idx / 7;
            let cell_x = gx0 + col * cw + slide_x;
            let cell_y = grid_top + row * rh;
            let day_num = idx - lead + 1;

            let (disp_day, in_month, is_today) = if day_num <= 0 {
                (prev_dim + day_num, false, false)
            } else if day_num > dim {
                (day_num - dim, false, false)
            } else {
                let today = self.view_year == now.year as i32
                    && self.view_month == now.month
                    && day_num == now.day as i32;
                (day_num, true, today)
            };

            if is_today {
                comp.fill_rounded_rect_alpha(
                    cell_x + 3,
                    cell_y + 1,
                    cw - 6,
                    rh - 4,
                    8,
                    theme.accent,
                    modulate_alpha(245, op),
                );
            } else {
                let day_t = self.hover.strength(CalHover::Day(idx), now_tick);
                if day_t > 4 {
                    comp.fill_rounded_rect_alpha(
                        cell_x + 3,
                        cell_y + 1,
                        cw - 6,
                        rh - 4,
                        8,
                        theme.accent,
                        modulate_alpha(lerp_u8(0, 56, day_t), op),
                    );
                }
            }
            if op >= 72 {
                let txt = format!("{}", disp_day);
                let dw = Compositor::measure_text_px(&txt);
                let fg = if is_today {
                    if theme.is_light() {
                        RgbColor::new(255, 255, 255)
                    } else {
                        RgbColor::new(10, 14, 24)
                    }
                } else if in_month {
                    theme.text_primary
                } else {
                    theme.text_muted
                };
                comp.draw_text_clipped(cell_x + (cw - dw) / 2, cell_y + 5, &txt, fg, cw);
            }
        }
        comp.set_clip(None);

        // Footer separator + today string + `Today` pill
        comp.fill_rect_alpha(
            r.x + 14,
            r.bottom() - 48,
            r.w - 28,
            1,
            theme.border_inactive,
            modulate_alpha(110, op),
        );
        if op >= 72 {
            let footer = format!("{} {} {}", now.day, month_name(now.month), now.year);
            comp.draw_text_clipped(
                r.x + 16,
                r.bottom() - 33,
                &footer,
                theme.text_muted,
                r.w - 104,
            );
        }

        let tb = Self::today_btn(r);
        let tb_t = self.hover.strength(CalHover::Today, now_tick);
        let tb_bg = blend_rgb_u8(theme.surface_alt, theme.accent, (tb_t as u16 * 130 / 255) as u8);
        comp.fill_rounded_rect_alpha(
            tb.x,
            tb.y,
            tb.w,
            tb.h,
            8,
            tb_bg,
            modulate_alpha(lerp_u8(195, 228, tb_t), op),
        );
        if op >= 72 {
            let tlbl = crate::i18n::tr("calendar.today", "Today");
            let tlw = Compositor::measure_text_px(&tlbl);
            comp.draw_text_clipped(
                tb.x + (tb.w - tlw) / 2,
                tb.y + 5,
                &tlbl,
                theme.text_primary,
                tb.w - 8,
            );
        }
    }
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if is_leap(y) { 29 } else { 28 },
        _ => 30,
    }
}

fn month_name(m: u8) -> String {
    match m {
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
