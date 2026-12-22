//! # Ring 3 Quick Settings, Calendar, Notification Center & Live Toasts (`apps/artan_shell/src/popups.rs`)

use alloc::format;
use alloc::vec::Vec;

use libartan::{
    datetime, shell_mutate, shell_region_flags, shell_region_style, ShellRegion,
};
use libartan_ui::{
    draw_icon, draw_notification_card, draw_toast_card, Canvas, Color, IconId, Rect, Theme,
};

use crate::panel_bar::{BOTTOM_BAR_H, DUAL_TOP_BAR_H, FLOAT_MX, FLOAT_MY, TOP_ONLY_BAR_H};
use crate::state::{tr, PanelMode, ShellState};

const QS_W: i32 = 332;
const QS_H: i32 = 336;
const CAL_W: i32 = 292;
const CAL_H: i32 = 308;
const NOTIF_W: i32 = 368;
const NOTIF_H: i32 = 432;
const TOAST_W: i32 = 368;
const TOAST_H: i32 = 72;

fn popup_y(sh: i32, h: i32, st: &ShellState) -> i32 {
    let fy = if st.floating { FLOAT_MY } else { 0 };
    match st.panel_mode {
        PanelMode::BottomOnly => (sh - BOTTOM_BAR_H - fy - h - 10).max(12),
        PanelMode::TopOnly => TOP_ONLY_BAR_H + fy + 10,
        PanelMode::TopAndBottom => DUAL_TOP_BAR_H + fy + 10,
    }
}

// ============================================================================
// 1. Quick Settings Control Center
// ============================================================================

pub struct QuickSettingsOverlay {
    pub open: bool,
    pub dragging_slider: Option<u8>, // 0 = volume, 1 = brightness
    hover_tile: Option<usize>,
    hover_foot: Option<usize>,
}

impl QuickSettingsOverlay {
    pub const fn new() -> Self {
        Self {
            open: false,
            dragging_slider: None,
            hover_tile: None,
            hover_foot: None,
        }
    }

    pub fn bounds(&self, sw: i32, sh: i32, tray_rect: Rect, st: &ShellState) -> Rect {
        let fx = if st.floating { FLOAT_MX } else { 0 };
        let cx = tray_rect.x + tray_rect.w / 2;
        let x = (cx - QS_W / 2).clamp(fx + 8, (sw - QS_W - fx - 8).max(8));
        Rect::new(x, popup_y(sh, QS_H, st), QS_W, QS_H)
    }

    pub fn push_region(&self, out: &mut Vec<ShellRegion>, sw: i32, sh: i32, tray_rect: Rect, st: &ShellState) {
        if !self.open {
            return;
        }
        let r = self.bounds(sw, sh, tray_rect, st);
        out.push(ShellRegion {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 16,
            style: shell_region_style::POPUP,
            flags: shell_region_flags::GLASS | shell_region_flags::INPUT | shell_region_flags::SHADOW,
            _pad: 0,
        });
    }

    fn tile_rect(r: Rect, idx: usize) -> Rect {
        let col = (idx % 2) as i32;
        let row = (idx / 2) as i32;
        let tw = (r.w - 36) / 2;
        Rect::new(r.x + 14 + col * (tw + 8), r.y + 14 + row * 56, tw, 48)
    }

    fn vol_track(r: Rect) -> Rect {
        Rect::new(r.x + 42, r.y + 196, r.w - 94, 18)
    }

    fn bright_track(r: Rect) -> Rect {
        Rect::new(r.x + 42, r.y + 236, r.w - 94, 18)
    }

    fn foot_btn(r: Rect, idx: usize) -> Rect {
        let bw = (r.w - 44) / 3;
        Rect::new(r.x + 14 + (idx as i32) * (bw + 8), r.bottom() - 48, bw, 34)
    }

    pub fn on_mouse_move(&mut self, mx: i32, my: i32, left_held: bool, sw: i32, sh: i32, tray_rect: Rect, st: &mut ShellState) -> bool {
        if !self.open {
            return false;
        }
        let r = self.bounds(sw, sh, tray_rect, st);
        if left_held {
            if let Some(sl) = self.dragging_slider {
                let trk = if sl == 0 { Self::vol_track(r) } else { Self::bright_track(r) };
                let pct = (((mx - trk.x).clamp(0, trk.w) * 100) / trk.w.max(1)) as u8;
                if sl == 0 {
                    if st.audio_vol != pct {
                        st.audio_vol = pct;
                        let _ = shell_mutate(&format!("qs vol {}", pct));
                        return true;
                    }
                } else {
                    let b = 40 + ((pct as u16 * 60) / 100) as u8;
                    if st.brightness != b {
                        st.brightness = b;
                        let _ = shell_mutate(&format!("qs bright {}", b));
                        return true;
                    }
                }
                return false;
            }
        }

        let mut nt = None;
        let mut nf = None;
        for i in 0..6 {
            if Self::tile_rect(r, i).contains(mx, my) {
                nt = Some(i);
                break;
            }
        }
        if nt.is_none() {
            for i in 0..3 {
                if Self::foot_btn(r, i).contains(mx, my) {
                    nf = Some(i);
                    break;
                }
            }
        }
        if nt != self.hover_tile || nf != self.hover_foot {
            self.hover_tile = nt;
            self.hover_foot = nf;
            return true;
        }
        false
    }

    pub fn on_mouse_down(&mut self, mx: i32, my: i32, sw: i32, sh: i32, tray_rect: Rect, st: &mut ShellState) -> bool {
        if !self.open {
            return false;
        }
        let r = self.bounds(sw, sh, tray_rect, st);
        if !r.contains(mx, my) {
            self.open = false;
            self.dragging_slider = None;
            return true;
        }
        let cmds = ["qs wifi", "qs bt", "qs night", "qs theme", "qs powersaver", "qs float"];
        for (i, cmd) in cmds.iter().enumerate() {
            if Self::tile_rect(r, i).contains(mx, my) {
                let _ = shell_mutate(cmd);
                return true;
            }
        }
        let vt = Self::vol_track(r);
        if Rect::new(r.x + 12, vt.y - 4, 28, 26).contains(mx, my) {
            let _ = shell_mutate("qs mute");
            return true;
        }
        if vt.inset(-4, -6).contains(mx, my) {
            self.dragging_slider = Some(0);
            let pct = (((mx - vt.x).clamp(0, vt.w) * 100) / vt.w.max(1)) as u8;
            st.audio_vol = pct;
            let _ = shell_mutate(&format!("qs vol {}", pct));
            return true;
        }
        let bt = Self::bright_track(r);
        if bt.inset(-4, -6).contains(mx, my) {
            self.dragging_slider = Some(1);
            let pct = (((mx - bt.x).clamp(0, bt.w) * 100) / bt.w.max(1)) as u8;
            let b = 40 + ((pct as u16 * 60) / 100) as u8;
            st.brightness = b;
            let _ = shell_mutate(&format!("qs bright {}", b));
            return true;
        }
        if Self::foot_btn(r, 0).contains(mx, my) {
            self.open = false;
            let _ = shell_mutate("launch /System/Apps/devices.artapp");
            return true;
        }
        if Self::foot_btn(r, 1).contains(mx, my) {
            self.open = false;
            let _ = shell_mutate("launch /System/Apps/settings.artapp");
            return true;
        }
        if Self::foot_btn(r, 2).contains(mx, my) {
            self.open = false;
            let _ = shell_mutate("lock");
            return true;
        }
        true
    }

    pub fn on_mouse_up(&mut self) {
        self.dragging_slider = None;
    }

    pub fn render(&self, canvas: &mut Canvas<'_>, theme: &Theme, sw: i32, sh: i32, tray_rect: Rect, st: &ShellState) {
        if !self.open {
            return;
        }
        let r = self.bounds(sw, sh, tray_rect, st);
        let pill = if theme.is_light { Color::rgba(0, 0, 0, 18) } else { Color::rgba(255, 255, 255, 22) };
        let hov = if theme.is_light { Color::rgba(0, 0, 0, 32) } else { Color::rgba(255, 255, 255, 36) };

        let tiles = [
            (IconId::Wifi, tr("quicksettings.wifi", "Wi-Fi"), st.wifi_on),
            (IconId::Bluetooth, tr("quicksettings.bluetooth", "Bluetooth"), st.bt_on),
            (IconId::Sun, tr("quicksettings.night_light", "Night Light"), st.night_light),
            (IconId::Moon, tr("quicksettings.dark_theme", "Dark Theme"), !st.is_light),
            (IconId::Battery, tr("quicksettings.power_saver", "Power Saver"), st.power_saver),
            (IconId::UiKit, tr("quicksettings.floating_bar", "Floating Bar"), st.floating),
        ];
        for (i, (ic, lbl, on)) in tiles.iter().enumerate() {
            let tr_r = Self::tile_rect(r, i);
            let bg = if *on {
                theme.accent.with_alpha(if self.hover_tile == Some(i) { 230 } else { 195 })
            } else if self.hover_tile == Some(i) {
                hov
            } else {
                pill
            };
            canvas.fill_rounded_rect(tr_r, 12, bg);
            draw_icon(canvas, theme, *ic, tr_r.x + 12, tr_r.y + 15, 18, 255);
            let fg = if *on { Color::rgb(8, 16, 28) } else { theme.text_primary };
            canvas.draw_text(tr_r.x + 38, tr_r.y + 16, lbl, fg, tr_r.w - 46);
        }

        // Sliders: Volume & Brightness
        let vt = Self::vol_track(r);
        draw_icon(
            canvas,
            theme,
            if st.audio_muted { IconId::AudioMuted } else { IconId::Audio },
            r.x + 16,
            vt.y,
            18,
            255,
        );
        Self::draw_slider(canvas, theme, vt, st.audio_vol, &format!("{}%", st.audio_vol));

        let bt = Self::bright_track(r);
        draw_icon(canvas, theme, IconId::Display, r.x + 16, bt.y, 18, 255);
        let b_pct = (((st.brightness.saturating_sub(40) as u16) * 100) / 60).min(100) as u8;
        Self::draw_slider(canvas, theme, bt, b_pct, &format!("{}%", st.brightness));

        // Footer quick actions
        let foots = [
            tr("quicksettings.devices", "Devices"),
            tr("quicksettings.settings", "Settings"),
            tr("quicksettings.lock", "Lock"),
        ];
        for (i, lbl) in foots.iter().enumerate() {
            let fr = Self::foot_btn(r, i);
            canvas.fill_rounded_rect(fr, 10, if self.hover_foot == Some(i) { hov } else { pill });
            canvas.draw_text_centered(fr, lbl, theme.text_primary, 1);
        }
    }

    fn draw_slider(canvas: &mut Canvas<'_>, theme: &Theme, track: Rect, pct: u8, val_lbl: &str) {
        let bar = Rect::new(track.x, track.y + 6, track.w, 6);
        canvas.fill_rounded_rect(bar, 3, Color::rgba(255, 255, 255, 34));
        let fw = ((track.w * (pct as i32)) / 100).clamp(0, track.w);
        if fw > 0 {
            canvas.fill_rounded_rect(Rect::new(bar.x, bar.y, fw, 6), 3, theme.accent);
        }
        canvas.fill_circle(bar.x + fw, bar.y + 3, 7, Color::rgb(255, 255, 255));
        canvas.draw_text(track.right() + 10, track.y + 1, val_lbl, theme.text_muted, 44);
    }
}

// ============================================================================
// 2. Calendar Popup
// ============================================================================

pub struct CalendarOverlay {
    pub open: bool,
    view_year: i32,
    view_month: u8,
    hover_btn: u8, // 0=none, 1=prev, 2=next, 3=today
}

impl CalendarOverlay {
    pub const fn new() -> Self {
        Self {
            open: false,
            view_year: 2026,
            view_month: 12,
            hover_btn: 0,
        }
    }

    pub fn open_now(&mut self) {
        if let Some(dt) = datetime() {
            self.view_year = dt.year as i32;
            self.view_month = dt.month.clamp(1, 12);
        }
        self.open = true;
    }

    pub fn bounds(&self, sw: i32, sh: i32, clock_rect: Rect, st: &ShellState) -> Rect {
        let fx = if st.floating { FLOAT_MX } else { 0 };
        let cx = clock_rect.x + clock_rect.w / 2;
        let x = (cx - CAL_W / 2).clamp(fx + 8, (sw - CAL_W - fx - 4).max(12));
        Rect::new(x, popup_y(sh, CAL_H, st), CAL_W, CAL_H)
    }

    pub fn push_region(&self, out: &mut Vec<ShellRegion>, sw: i32, sh: i32, clock_rect: Rect, st: &ShellState) {
        if !self.open {
            return;
        }
        let r = self.bounds(sw, sh, clock_rect, st);
        out.push(ShellRegion {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
            radius: 16,
            style: shell_region_style::POPUP,
            flags: shell_region_flags::GLASS | shell_region_flags::INPUT | shell_region_flags::SHADOW,
            _pad: 0,
        });
    }

    fn prev_btn(r: Rect) -> Rect {
        Rect::new(r.x + 14, r.y + 14, 30, 28)
    }

    fn next_btn(r: Rect) -> Rect {
        Rect::new(r.right() - 44, r.y + 14, 30, 28)
    }

    fn today_btn(r: Rect) -> Rect {
        Rect::new(r.x + (r.w - 96) / 2, r.bottom() - 38, 96, 26)
    }

    pub fn on_mouse_move(&mut self, mx: i32, my: i32, sw: i32, sh: i32, clock_rect: Rect, st: &ShellState) -> bool {
        if !self.open {
            return false;
        }
        let r = self.bounds(sw, sh, clock_rect, st);
        let next = if Self::prev_btn(r).contains(mx, my) {
            1
        } else if Self::next_btn(r).contains(mx, my) {
            2
        } else if Self::today_btn(r).contains(mx, my) {
            3
        } else {
            0
        };
        if next != self.hover_btn {
            self.hover_btn = next;
            return true;
        }
        false
    }

    pub fn on_click(&mut self, mx: i32, my: i32, sw: i32, sh: i32, clock_rect: Rect, st: &ShellState) -> bool {
        if !self.open {
            return false;
        }
        let r = self.bounds(sw, sh, clock_rect, st);
        if !r.contains(mx, my) {
            self.open = false;
            return true;
        }
        if Self::prev_btn(r).contains(mx, my) {
            if self.view_month <= 1 {
                self.view_month = 12;
                self.view_year -= 1;
            } else {
                self.view_month -= 1;
            }
            return true;
        }
        if Self::next_btn(r).contains(mx, my) {
            if self.view_month >= 12 {
                self.view_month = 1;
                self.view_year += 1;
            } else {
                self.view_month += 1;
            }
            return true;
        }
        if Self::today_btn(r).contains(mx, my) {
            self.open_now();
            return true;
        }
        true
    }

    fn days_in_month(y: i32, m: u8) -> u8 {
        let leap = (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0);
        match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => if leap { 29 } else { 28 },
            _ => 30,
        }
    }

    /// Sakamoto's algorithm -> 0 = Monday .. 6 = Sunday.
    fn first_weekday_mon0(y: i32, m: u8) -> i32 {
        let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let y2 = if m < 3 { y - 1 } else { y };
        let sun0 = (y2 + y2 / 4 - y2 / 100 + y2 / 400 + t[(m - 1) as usize] + 1) % 7;
        (sun0 + 6) % 7
    }

    pub fn render(&self, canvas: &mut Canvas<'_>, theme: &Theme, sw: i32, sh: i32, clock_rect: Rect, st: &ShellState) {
        if !self.open {
            return;
        }
        let r = self.bounds(sw, sh, clock_rect, st);
        let pill = if theme.is_light { Color::rgba(0, 0, 0, 18) } else { Color::rgba(255, 255, 255, 22) };
        let hov = if theme.is_light { Color::rgba(0, 0, 0, 32) } else { Color::rgba(255, 255, 255, 36) };

        let pb = Self::prev_btn(r);
        let nb = Self::next_btn(r);
        canvas.fill_rounded_rect(pb, 8, if self.hover_btn == 1 { hov } else { pill });
        canvas.draw_text_centered(pb, "<", theme.text_primary, 1);
        canvas.fill_rounded_rect(nb, 8, if self.hover_btn == 2 { hov } else { pill });
        canvas.draw_text_centered(nb, ">", theme.text_primary, 1);

        let m_key = format!("calendar.month.{}", self.view_month);
        let m_fb = match self.view_month {
            1 => "January", 2 => "February", 3 => "March", 4 => "April",
            5 => "May", 6 => "June", 7 => "July", 8 => "August",
            9 => "September", 10 => "October", 11 => "November", _ => "December",
        };
        let hdr = format!("{} {}", tr(&m_key, m_fb), self.view_year);
        canvas.draw_text_centered(Rect::new(r.x + 48, r.y + 14, r.w - 96, 28), &hdr, theme.text_primary, 1);

        let wd_keys = [
            ("calendar.day.mon", "Mo"),
            ("calendar.day.tue", "Tu"),
            ("calendar.day.wed", "We"),
            ("calendar.day.thu", "Th"),
            ("calendar.day.fri", "Fr"),
            ("calendar.day.sat", "Sa"),
            ("calendar.day.sun", "Su"),
        ];
        let gx0 = r.x + 14;
        let cw = (r.w - 28) / 7;
        for (i, (k, fb)) in wd_keys.iter().enumerate() {
            let lbl = tr(k, fb);
            canvas.draw_text_centered(Rect::new(gx0 + (i as i32) * cw, r.y + 52, cw, 22), &lbl, theme.text_muted, 1);
        }

        let today = datetime();
        let first = Self::first_weekday_mon0(self.view_year, self.view_month);
        let dim = Self::days_in_month(self.view_year, self.view_month) as i32;
        for d in 1..=dim {
            let slot = first + d - 1;
            let c = slot % 7;
            let row = slot / 7;
            let cr = Rect::new(gx0 + c * cw + 2, r.y + 78 + row * 30, cw - 4, 26);
            let is_today = matches!(today, Some(t) if t.year as i32 == self.view_year && t.month == self.view_month && t.day as i32 == d);
            if is_today {
                canvas.fill_rounded_rect(cr, 8, theme.accent);
            }
            let ds = format!("{}", d);
            canvas.draw_text_centered(
                cr,
                &ds,
                if is_today { Color::rgb(8, 16, 28) } else { theme.text_primary },
                1,
            );
        }

        let tb = Self::today_btn(r);
        canvas.fill_rounded_rect(tb, 9, if self.hover_btn == 3 { hov } else { pill });
        canvas.draw_text_centered(tb, &tr("calendar.today", "Today"), theme.accent, 1);
    }
}

// ============================================================================
// 3. Notification Center Drawer & Live Toast Stack
// ============================================================================

pub struct NotificationsOverlay {
    pub open: bool,
    hover_dnd: bool,
    hover_clear: bool,
}

impl NotificationsOverlay {
    pub const fn new() -> Self {
        Self {
            open: false,
            hover_dnd: false,
            hover_clear: false,
        }
    }

    pub fn drawer_bounds(&self, sw: i32, sh: i32, st: &ShellState) -> Rect {
        let fx = if st.floating { FLOAT_MX } else { 0 };
        Rect::new((sw - NOTIF_W - fx - 4).max(12), popup_y(sh, NOTIF_H, st), NOTIF_W, NOTIF_H)
    }

    pub fn toast_rect(idx: usize, sw: i32, sh: i32, st: &ShellState) -> Rect {
        let fx = if st.floating { FLOAT_MX } else { 0 };
        let x = (sw - TOAST_W - fx - 4).max(12);
        let y0 = popup_y(sh, TOAST_H, st);
        let y = if st.panel_mode == PanelMode::BottomOnly {
            y0 - (idx as i32) * (TOAST_H + 8)
        } else {
            y0 + (idx as i32) * (TOAST_H + 8)
        };
        Rect::new(x, y, TOAST_W, TOAST_H)
    }

    pub fn push_regions(&self, out: &mut Vec<ShellRegion>, sw: i32, sh: i32, st: &ShellState) {
        if self.open {
            let r = self.drawer_bounds(sw, sh, st);
            out.push(ShellRegion {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
                radius: 16,
                style: shell_region_style::POPUP,
                flags: shell_region_flags::GLASS | shell_region_flags::INPUT | shell_region_flags::SHADOW,
                _pad: 0,
            });
        } else {
            for (i, _) in st.toasts.iter().take(3).enumerate() {
                let tr = Self::toast_rect(i, sw, sh, st);
                out.push(ShellRegion {
                    x: tr.x,
                    y: tr.y,
                    w: tr.w,
                    h: tr.h,
                    radius: 13,
                    style: shell_region_style::TOAST,
                    flags: shell_region_flags::GLASS | shell_region_flags::INPUT | shell_region_flags::SHADOW,
                    _pad: 0,
                });
            }
        }
    }

    fn dnd_rect(r: Rect) -> Rect {
        Rect::new(r.right() - 160, r.y + 12, 74, 26)
    }

    fn clear_rect(r: Rect) -> Rect {
        Rect::new(r.right() - 80, r.y + 12, 66, 26)
    }

    pub fn on_mouse_move(&mut self, mx: i32, my: i32, sw: i32, sh: i32, st: &ShellState) -> bool {
        if !self.open {
            return false;
        }
        let r = self.drawer_bounds(sw, sh, st);
        let nd = Self::dnd_rect(r).contains(mx, my);
        let nc = Self::clear_rect(r).contains(mx, my);
        if nd != self.hover_dnd || nc != self.hover_clear {
            self.hover_dnd = nd;
            self.hover_clear = nc;
            return true;
        }
        false
    }

    pub fn on_click(&mut self, mx: i32, my: i32, sw: i32, sh: i32, st: &ShellState) -> bool {
        if self.open {
            let r = self.drawer_bounds(sw, sh, st);
            if !r.contains(mx, my) {
                self.open = false;
                return true;
            }
            if Self::dnd_rect(r).contains(mx, my) {
                let _ = shell_mutate("notif dnd");
                return true;
            }
            if Self::clear_rect(r).contains(mx, my) {
                let _ = shell_mutate("notif clear");
                return true;
            }
            for (i, n) in st.notifications.iter().take(5).enumerate() {
                let cr = Rect::new(r.x + 12, r.y + 52 + (i as i32) * 72, r.w - 24, 66);
                let xb = Rect::new(cr.right() - 26, cr.y + 6, 20, 20);
                if xb.contains(mx, my) {
                    let _ = shell_mutate(&format!("notif remove {}", n.id));
                    return true;
                }
            }
            return true;
        }

        // Live Toast click -> dismiss toast
        for (i, t) in st.toasts.iter().take(3).enumerate() {
            let tr = Self::toast_rect(i, sw, sh, st);
            if tr.contains(mx, my) {
                let _ = shell_mutate(&format!("notif dismiss_toast {}", t.id));
                return true;
            }
        }
        false
    }

    pub fn render(&self, canvas: &mut Canvas<'_>, theme: &Theme, sw: i32, sh: i32, st: &ShellState) {
        if self.open {
            let r = self.drawer_bounds(sw, sh, st);
            let pill = if theme.is_light { Color::rgba(0, 0, 0, 18) } else { Color::rgba(255, 255, 255, 22) };
            let hov = if theme.is_light { Color::rgba(0, 0, 0, 32) } else { Color::rgba(255, 255, 255, 36) };

            canvas.draw_text(r.x + 16, r.y + 16, &tr("notify.title", "Notifications"), theme.text_primary, 170);

            let dr = Self::dnd_rect(r);
            canvas.fill_rounded_rect(
                dr,
                9,
                if st.dnd {
                    theme.accent.with_alpha(195)
                } else if self.hover_dnd {
                    hov
                } else {
                    pill
                },
            );
            canvas.draw_text_centered(
                dr,
                &tr("notify.dnd", "DND"),
                if st.dnd { Color::rgb(8, 16, 28) } else { theme.text_primary },
                1,
            );

            let cl = Self::clear_rect(r);
            canvas.fill_rounded_rect(cl, 9, if self.hover_clear { hov } else { pill });
            canvas.draw_text_centered(cl, &tr("notify.clear", "Clear"), theme.text_primary, 1);

            if st.notifications.is_empty() {
                canvas.draw_text_centered(
                    Rect::new(r.x + 16, r.y + 80, r.w - 32, r.h - 120),
                    &tr("notify.empty", "No notifications yet"),
                    theme.text_muted,
                    1,
                );
            } else {
                for (i, n) in st.notifications.iter().take(5).enumerate() {
                    let cr = Rect::new(r.x + 12, r.y + 52 + (i as i32) * 72, r.w - 24, 66);
                    let detail = if n.source.is_empty() {
                        n.body.clone()
                    } else {
                        format!("[{}] {}", n.source, n.body)
                    };
                    draw_notification_card(
                        canvas,
                        theme,
                        cr,
                        n.tone,
                        &n.title,
                        &detail,
                        &n.time,
                        255,
                        0,
                    );
                    if !n.read {
                        canvas.fill_circle(cr.right() - 10, cr.bottom() - 12, 3, theme.accent);
                    }
                }
            }
        } else {
            for (i, t) in st.toasts.iter().take(3).enumerate() {
                let tr = Self::toast_rect(i, sw, sh, st);
                draw_toast_card(canvas, theme, tr, t.tone, &t.title, &t.body, 255, 0, t.pct);
            }
        }
    }
}
