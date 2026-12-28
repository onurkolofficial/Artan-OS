//! # Ring 3 Quick Settings, Calendar, Notification Center & Live Toasts (`apps/artan_shell/src/popups.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    datetime, shell_mutate, shell_region_flags, shell_region_style, ShellRegion,
};
use libartan_ui::{
    draw_icon, draw_notification_card, draw_toast_card, Canvas, Color, IconId, Rect, Theme,
};

use crate::layouts::panel_layout::{BOTTOM_BAR_H, DUAL_TOP_BAR_H, FLOAT_MX, FLOAT_MY, TOP_ONLY_BAR_H};
use crate::models::shell_state::{tr, PanelMode, ShellState};

const QS_TILE_COUNT: usize = 12;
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
// 1. Quick Settings Control Center (Short-Click Submenus + Long-Press Toggle)
// ============================================================================

const LONG_PRESS_MS: u64 = 420;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QsSubmenu {
    None,
    Wifi,
    Bluetooth,
    Power,
    Audio,
}

pub struct QuickSettingsOverlay {
    pub open: bool,
    pub submenu: QsSubmenu,
    pub dragging_slider: Option<u8>, // 0 = volume, 1 = brightness, 2 = mic vol, 10+i = mixer app i
    tile_press: Option<(usize, u64)>,
    hover_tile: Option<usize>,
    hover_foot: Option<usize>,
}

impl QuickSettingsOverlay {
    pub const fn new() -> Self {
        Self {
            open: false,
            submenu: QsSubmenu::None,
            dragging_slider: None,
            tile_press: None,
            hover_tile: None,
            hover_foot: None,
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.submenu = QsSubmenu::None;
        self.dragging_slider = None;
        self.tile_press = None;
    }

    pub fn has_pending_long_press(&self) -> bool {
        self.tile_press.is_some()
    }

    /// Fires direct ON/OFF toggle once a submenu-capable tile (Wi-Fi/BT/Power) is held >= 420ms.
    pub fn poll_long_press(&mut self, now_ms: u64) -> bool {
        let Some((idx, start_ms)) = self.tile_press else {
            return false;
        };
        if now_ms.saturating_sub(start_ms) >= LONG_PRESS_MS {
            self.tile_press = None;
            match idx {
                0 => { let _ = shell_mutate("qs wifi"); }
                1 => { let _ = shell_mutate("qs bt"); }
                4 => { let _ = shell_mutate("qs powersaver"); }
                _ => {}
            }
            return true;
        }
        now_ms.saturating_sub(start_ms) >= 90
    }

    fn qs_metrics(st: &ShellState) -> (i32, i32, i32, i32, i32) {
        // Returns (panel_w, cols, rows, tile_h, gap)
        let cols = (st.qs_columns.clamp(1, 3)) as i32;
        let rows = ((QS_TILE_COUNT as i32) + cols - 1) / cols;
        match cols {
            1 => (316, 1, rows, 44, 6),
            3 => (396, 3, rows, 78, 8),
            _ => (368, 2, rows, 54, 8),
        }
    }

    pub fn bounds(&self, sw: i32, sh: i32, tray_rect: Rect, st: &ShellState) -> Rect {
        let fx = if st.floating { FLOAT_MX } else { 0 };
        let fy = if st.floating { FLOAT_MY } else { 0 };
        let (pw, _cols, rows, tile_h, gap) = Self::qs_metrics(st);
        let grid_h = rows * tile_h + (rows - 1).max(0) * gap;
        let footer_block_h = 136; // sliders + footer buttons + padding
        let content_h = (14 + grid_h + 14 + footer_block_h).max(320);

        let top_limit = match st.panel_mode {
            PanelMode::TopOnly => TOP_ONLY_BAR_H + fy + 8,
            PanelMode::TopAndBottom => DUAL_TOP_BAR_H + fy + 8,
            PanelMode::BottomOnly => 10,
        };
        let bottom_limit = match st.panel_mode {
            PanelMode::BottomOnly | PanelMode::TopAndBottom => (sh - BOTTOM_BAR_H - fy - 8).max(top_limit + 220),
            PanelMode::TopOnly => (sh - 10).max(top_limit + 220),
        };
        let max_avail_h = (bottom_limit - top_limit).max(220);

        let (y, h) = if st.qs_fullscreen {
            (top_limit, max_avail_h)
        } else {
            let h = content_h.min(max_avail_h);
            let y = match st.panel_mode {
                PanelMode::BottomOnly => (bottom_limit - h).max(top_limit),
                PanelMode::TopOnly | PanelMode::TopAndBottom => top_limit,
            };
            (y, h)
        };

        let cx = tray_rect.x + tray_rect.w / 2;
        let x = (cx - pw / 2).clamp(fx + 8, (sw - pw - fx - 8).max(8));
        Rect::new(x, y, pw, h)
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

    fn tile_rect(r: Rect, idx: usize, st: &ShellState) -> Rect {
        let (_pw, cols, rows, base_tile_h, gap) = Self::qs_metrics(st);
        let pad = 14;
        let inner_w = (r.w - pad * 2).max(100);
        let avail_grid_h = (r.h - 158).max(160);
        let max_tile_h = ((avail_grid_h - (rows - 1).max(0) * gap) / rows.max(1)).max(28);
        let tile_h = base_tile_h.min(max_tile_h);
        let col = (idx as i32) % cols;
        let row = (idx as i32) / cols;
        let tw = (inner_w - (cols - 1) * gap) / cols;
        Rect::new(r.x + pad + col * (tw + gap), r.y + pad + row * (tile_h + gap), tw, tile_h)
    }

    fn vol_track(r: Rect) -> Rect {
        Rect::new(r.x + 42, r.bottom() - 128, r.w - 122, 18)
    }

    fn vol_sub_btn(r: Rect) -> Rect {
        Rect::new(r.right() - 36, r.bottom() - 131, 24, 24)
    }

    fn bright_track(r: Rect) -> Rect {
        Rect::new(r.x + 42, r.bottom() - 90, r.w - 94, 18)
    }

    fn audio_out_btn(r: Rect, idx: usize) -> Rect {
        let row = Self::sub_row(r, 0);
        let bw = (row.w - 16) / 3;
        Rect::new(row.x + (idx as i32) * (bw + 8), row.y + 4, bw, row.h - 8)
    }

    fn audio_mic_track(r: Rect) -> Rect {
        let row = Self::sub_row(r, 1);
        Rect::new(row.x + 44, row.y + 15, row.w - 94, 16)
    }

    fn audio_app_track(r: Rect, row_idx: usize) -> Rect {
        let row = Self::sub_row(r, 2 + row_idx);
        Rect::new(row.x + 44, row.y + 24, row.w - 94, 14)
    }

    fn foot_btn(r: Rect, idx: usize) -> Rect {
        let bw = (r.w - 44) / 3;
        Rect::new(r.x + 14 + (idx as i32) * (bw + 8), r.bottom() - 48, bw, 34)
    }

    fn sub_back_btn(r: Rect) -> Rect {
        Rect::new(r.x + 12, r.y + 12, 34, 30)
    }

    fn sub_toggle_btn(r: Rect) -> Rect {
        Rect::new(r.right() - 78, r.y + 13, 64, 28)
    }

    fn sub_row(r: Rect, idx: usize) -> Rect {
        Rect::new(r.x + 14, r.y + 60 + (idx as i32) * 52, r.w - 28, 46)
    }

    pub fn on_mouse_move(&mut self, mx: i32, my: i32, left_held: bool, sw: i32, sh: i32, tray_rect: Rect, st: &mut ShellState) -> bool {
        if !self.open {
            return false;
        }
        let r = self.bounds(sw, sh, tray_rect, st);
        if left_held {
            if let Some(sl) = self.dragging_slider {
                if sl == 0 {
                    let trk = Self::vol_track(r);
                    let pct = (((mx - trk.x).clamp(0, trk.w) * 100) / trk.w.max(1)) as u8;
                    if st.audio_vol != pct {
                        st.audio_vol = pct;
                        let _ = shell_mutate(&format!("qs vol {}", pct));
                        return true;
                    }
                } else if sl == 1 {
                    let trk = Self::bright_track(r);
                    let pct = (((mx - trk.x).clamp(0, trk.w) * 100) / trk.w.max(1)) as u8;
                    let b = 40 + ((pct as u16 * 60) / 100) as u8;
                    if st.brightness != b {
                        st.brightness = b;
                        let _ = shell_mutate(&format!("qs bright {}", b));
                        return true;
                    }
                } else if sl == 2 && self.submenu == QsSubmenu::Audio {
                    let trk = Self::audio_mic_track(r);
                    let pct = (((mx - trk.x).clamp(0, trk.w) * 100) / trk.w.max(1)) as u8;
                    if st.mic_vol != pct {
                        st.mic_vol = pct;
                        let _ = shell_mutate(&format!("qs mic_vol {}", pct));
                        return true;
                    }
                } else if sl >= 10 && self.submenu == QsSubmenu::Audio {
                    let idx = (sl - 10) as usize;
                    if let Some(m) = st.mixer_rows.get_mut(idx) {
                        let trk = Self::audio_app_track(r, idx);
                        let pct = (((mx - trk.x).clamp(0, trk.w) * 100) / trk.w.max(1)) as u8;
                        if m.vol != pct {
                            m.vol = pct;
                            let id = m.id;
                            let _ = shell_mutate(&format!("qs app_vol {} {}", id, pct));
                            return true;
                        }
                    }
                }
                return false;
            }
        }

        let mut nt = None;
        let mut nf = None;
        if self.submenu == QsSubmenu::None {
            for i in 0..QS_TILE_COUNT {
                if Self::tile_rect(r, i, st).contains(mx, my) {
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
        } else {
            for i in 0..4 {
                if Self::sub_row(r, i).contains(mx, my) {
                    nt = Some(i);
                    break;
                }
            }
            if Self::sub_back_btn(r).contains(mx, my) {
                nf = Some(9);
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
            self.close();
            return true;
        }

        if self.submenu != QsSubmenu::None {
            if Self::sub_back_btn(r).contains(mx, my) {
                self.submenu = QsSubmenu::None;
                return true;
            }
            if Self::sub_toggle_btn(r).contains(mx, my) {
                match self.submenu {
                    QsSubmenu::Wifi => { let _ = shell_mutate("qs wifi"); }
                    QsSubmenu::Bluetooth => { let _ = shell_mutate("qs bt"); }
                    QsSubmenu::Power => { let _ = shell_mutate("qs powersaver"); }
                    QsSubmenu::Audio => { let _ = shell_mutate("qs mute"); }
                    QsSubmenu::None => {}
                }
                return true;
            }
            match self.submenu {
                QsSubmenu::Wifi => {
                    let profiles = ["Artan-5G", "Artan-Office", "Artan-Guest"];
                    for (i, ssid) in profiles.iter().enumerate() {
                        if Self::sub_row(r, i).contains(mx, my) {
                            let _ = shell_mutate(&format!("qs wifi_connect {}", ssid));
                            return true;
                        }
                    }
                    if Self::sub_row(r, 3).contains(mx, my) {
                        let _ = shell_mutate("qs dhcp");
                        return true;
                    }
                }
                QsSubmenu::Bluetooth => {
                    if Self::sub_row(r, 2).contains(mx, my) {
                        self.close();
                        let _ = shell_mutate("launch /System/Apps/devices.artapp");
                        return true;
                    }
                }
                QsSubmenu::Power => {
                    let profs = ["perf", "bal", "save"];
                    for (i, p) in profs.iter().enumerate() {
                        if Self::sub_row(r, i).contains(mx, my) {
                            let _ = shell_mutate(&format!("qs power {}", p));
                            return true;
                        }
                    }
                }
                QsSubmenu::Audio => {
                    let modes = ["auto", "speakers", "headphones"];
                    for (i, m) in modes.iter().enumerate() {
                        if Self::audio_out_btn(r, i).contains(mx, my) {
                            st.audio_out_mode = String::from(*m);
                            let _ = shell_mutate(&format!("qs audio_out {}", m));
                            return true;
                        }
                    }
                    let mic_row = Self::sub_row(r, 1);
                    if Rect::new(mic_row.x + 6, mic_row.y + 6, 34, 34).contains(mx, my) {
                        st.mic_muted = !st.mic_muted;
                        let _ = shell_mutate("qs mic_mute");
                        return true;
                    }
                    let mtrk = Self::audio_mic_track(r);
                    if mtrk.inset(-4, -8).contains(mx, my) {
                        self.dragging_slider = Some(2);
                        let pct = (((mx - mtrk.x).clamp(0, mtrk.w) * 100) / mtrk.w.max(1)) as u8;
                        st.mic_vol = pct;
                        let _ = shell_mutate(&format!("qs mic_vol {}", pct));
                        return true;
                    }
                    let max_rows = st.mixer_rows.len().min(3);
                    for i in 0..max_rows {
                        let mr = Self::sub_row(r, 2 + i);
                        if Rect::new(mr.x + 6, mr.y + 6, 34, 34).contains(mx, my) {
                            let id = st.mixer_rows[i].id;
                            st.mixer_rows[i].muted = !st.mixer_rows[i].muted;
                            let _ = shell_mutate(&format!("qs app_mute {}", id));
                            return true;
                        }
                        let atrk = Self::audio_app_track(r, i);
                        if atrk.inset(-4, -8).contains(mx, my) {
                            self.dragging_slider = Some(10 + i as u8);
                            let pct = (((mx - atrk.x).clamp(0, atrk.w) * 100) / atrk.w.max(1)) as u8;
                            let id = st.mixer_rows[i].id;
                            st.mixer_rows[i].vol = pct;
                            let _ = shell_mutate(&format!("qs app_vol {} {}", id, pct));
                            return true;
                        }
                    }
                }
                QsSubmenu::None => {}
            }
            return true;
        }

        // Tiles with submenus (0=Wi-Fi, 1=BT, 4=Power Saver): short-click opens submenu, long-press toggles ON/OFF!
        for i in [0usize, 1, 4] {
            if Self::tile_rect(r, i, st).contains(mx, my) {
                self.tile_press = Some((i, libartan::uptime_ms()));
                return true;
            }
        }
        // Instant toggle tiles matching exact 12-tile Quick Settings order
        for (i, cmd) in [
            (2usize, "qs airplane"),
            (3, "qs night"),
            (5, "qs theme"),
            (6, "qs hotspot"),
            (7, "qs mirror"),
            (8, "qs record"),
            (10, "qs location"),
            (11, "qs dnd"),
        ] {
            if Self::tile_rect(r, i, st).contains(mx, my) {
                let _ = shell_mutate(cmd);
                return true;
            }
        }
        if Self::tile_rect(r, 9, st).contains(mx, my) {
            self.close();
            let _ = shell_mutate("screenshot");
            return true;
        }
        let vt = Self::vol_track(r);
        if Self::vol_sub_btn(r).contains(mx, my) {
            self.submenu = QsSubmenu::Audio;
            self.hover_tile = None;
            return true;
        }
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
            self.close();
            let _ = shell_mutate("launch /System/Apps/devices.artapp");
            return true;
        }
        if Self::foot_btn(r, 1).contains(mx, my) {
            self.close();
            let _ = shell_mutate("launch /System/Apps/settings.artapp");
            return true;
        }
        if Self::foot_btn(r, 2).contains(mx, my) {
            self.close();
            let _ = shell_mutate("lock");
            return true;
        }
        true
    }

    pub fn on_mouse_up(&mut self) -> bool {
        self.dragging_slider = None;
        if let Some((idx, _)) = self.tile_press.take() {
            // Released before LONG_PRESS_MS -> open inline submenu!
            self.submenu = match idx {
                0 => QsSubmenu::Wifi,
                1 => QsSubmenu::Bluetooth,
                4 => QsSubmenu::Power,
                _ => QsSubmenu::None,
            };
            self.hover_tile = None;
            return true;
        }
        false
    }

    pub fn render(&self, canvas: &mut Canvas<'_>, theme: &Theme, sw: i32, sh: i32, tray_rect: Rect, st: &ShellState) {
        if !self.open {
            return;
        }
        let r = self.bounds(sw, sh, tray_rect, st);
        let pill = if theme.is_light { Color::rgba(0, 0, 0, 18) } else { Color::rgba(255, 255, 255, 22) };
        let hov = if theme.is_light { Color::rgba(0, 0, 0, 32) } else { Color::rgba(255, 255, 255, 36) };

        if self.submenu != QsSubmenu::None {
            let back = Self::sub_back_btn(r);
            canvas.fill_rounded_rect(back, 9, if self.hover_foot == Some(9) { hov } else { pill });
            canvas.draw_text_centered(back, "<", theme.text_primary, 1);

            let (title, is_on) = match self.submenu {
                QsSubmenu::Wifi => (tr("quicksettings.wifi", "Wi-Fi"), st.wifi_on),
                QsSubmenu::Bluetooth => (tr("quicksettings.bluetooth", "Bluetooth"), st.bt_on),
                QsSubmenu::Power => (tr("quicksettings.power_saver", "Power Profile"), st.power_saver),
                QsSubmenu::Audio => (tr("quicksettings.audio_mixer", "Audio & Mixer"), !st.audio_muted),
                QsSubmenu::None => (String::new(), false),
            };
            canvas.draw_text(back.right() + 10, r.y + 18, &title, theme.text_primary, 180);
            let tgl = Self::sub_toggle_btn(r);
            canvas.fill_rounded_rect(tgl, 12, if is_on { theme.accent } else { pill });
            canvas.draw_text_centered(
                tgl,
                if is_on { "ON" } else { "OFF" },
                if is_on { Color::rgb(8, 16, 28) } else { theme.text_muted },
                1,
            );

            match self.submenu {
                QsSubmenu::Wifi => {
                    let profiles = [
                        ("Artan-5G", format!("{}% • {}", st.wifi_signal_pct, st.ip_str)),
                        ("Artan-Office", String::from("WPA3 • 5 GHz")),
                        ("Artan-Guest", String::from("Open • 2.4 GHz")),
                    ];
                    for (i, (ssid, desc)) in profiles.iter().enumerate() {
                        let rr = Self::sub_row(r, i);
                        let active = st.wifi_on && st.wifi_ssid == *ssid;
                        canvas.fill_rounded_rect(
                            rr,
                            11,
                            if active {
                                theme.accent.with_alpha(54)
                            } else if self.hover_tile == Some(i) {
                                hov
                            } else {
                                pill
                            },
                        );
                        draw_icon(canvas, theme, IconId::Wifi, rr.x + 12, rr.y + 14, 18, 255);
                        canvas.draw_text(rr.x + 38, rr.y + 6, ssid, theme.text_primary, rr.w - 50);
                        canvas.draw_text_px(rr.x + 38, rr.y + 25, desc, theme.text_muted, 13, rr.w - 50);
                    }
                    let dr = Self::sub_row(r, 3);
                    canvas.fill_rounded_rect(dr, 11, if self.hover_tile == Some(3) { hov } else { pill });
                    canvas.draw_text_centered(dr, &tr("quicksettings.renew_dhcp", "Renew DHCP Lease"), theme.accent, 1);
                }
                QsSubmenu::Bluetooth => {
                    let rr0 = Self::sub_row(r, 0);
                    canvas.fill_rounded_rect(rr0, 11, pill);
                    draw_icon(canvas, theme, if st.bt_on { IconId::Bluetooth } else { IconId::BluetoothOff }, rr0.x + 12, rr0.y + 14, 18, 255);
                    canvas.draw_text(rr0.x + 38, rr0.y + 6, if st.bt_on { "Bluetooth Ready" } else { "Bluetooth Off" }, theme.text_primary, rr0.w - 50);
                    canvas.draw_text_px(rr0.x + 38, rr0.y + 25, "Discoverable to nearby devices", theme.text_muted, 13, rr0.w - 50);

                    let rr2 = Self::sub_row(r, 2);
                    canvas.fill_rounded_rect(rr2, 11, if self.hover_tile == Some(2) { hov } else { pill });
                    canvas.draw_text_centered(rr2, &tr("quicksettings.devices", "Open Device Manager"), theme.accent, 1);
                }
                QsSubmenu::Power => {
                    let profs = [
                        ("perf", "High Performance", "Full blur & maximum responsiveness"),
                        ("bal", "Balanced", "Smooth visuals & adaptive power"),
                        ("save", "Power Saver", "Solid surfaces, disables blur & shadows"),
                    ];
                    for (i, (code, name, desc)) in profs.iter().enumerate() {
                        let rr = Self::sub_row(r, i);
                        let act = st.power_profile == *code;
                        canvas.fill_rounded_rect(
                            rr,
                            11,
                            if act {
                                theme.accent.with_alpha(58)
                            } else if self.hover_tile == Some(i) {
                                hov
                            } else {
                                pill
                            },
                        );
                        draw_icon(canvas, theme, if st.bat_ac { IconId::BatteryCharging } else { IconId::Battery }, rr.x + 12, rr.y + 14, 18, 255);
                        canvas.draw_text(rr.x + 38, rr.y + 6, name, theme.text_primary, rr.w - 50);
                        canvas.draw_text_px(rr.x + 38, rr.y + 25, desc, theme.text_muted, 13, rr.w - 50);
                    }
                    let info_r = Self::sub_row(r, 3);
                    let bat_lbl = format!(
                        "Battery: %{} • {}",
                        st.bat_pct,
                        if st.bat_ac { "AC Charging" } else { "Discharging" }
                    );
                    canvas.draw_text_centered(info_r, &bat_lbl, theme.text_muted, 1);
                }
                QsSubmenu::Audio => {
                    // Row 0: Output Device Selector (Auto / Speakers / Headphones)
                    let out_opts = [
                        ("auto", tr("quicksettings.out_auto", "Auto"), IconId::Audio),
                        ("speakers", tr("quicksettings.out_spk", "Speakers"), IconId::Speaker),
                        (
                            "headphones",
                            if st.hp_plugged {
                                format!("{}*", tr("quicksettings.out_hp", "Headphones"))
                            } else {
                                tr("quicksettings.out_hp", "Headphones")
                            },
                            IconId::Headphones,
                        ),
                    ];
                    for (i, (code, lbl, ic)) in out_opts.iter().enumerate() {
                        let br = Self::audio_out_btn(r, i);
                        let active = st.audio_out_mode.eq_ignore_ascii_case(code);
                        canvas.fill_rounded_rect(
                            br,
                            10,
                            if active { theme.accent.with_alpha(64) } else { pill },
                        );
                        draw_icon(canvas, theme, *ic, br.x + 8, br.y + (br.h - 16) / 2, 16, 255);
                        canvas.draw_text_px(
                            br.x + 28,
                            br.y + (br.h - 13) / 2,
                            lbl,
                            if active { theme.accent } else { theme.text_primary },
                            13,
                            br.w - 32,
                        );
                    }

                    // Row 1: Microphone Mute & Input Gain + Live Peak Meter
                    let mr = Self::sub_row(r, 1);
                    canvas.fill_rounded_rect(mr, 11, pill);
                    draw_icon(
                        canvas,
                        theme,
                        if st.mic_muted { IconId::MicOff } else { IconId::Mic },
                        mr.x + 12,
                        mr.y + 14,
                        18,
                        255,
                    );
                    let mtrk = Self::audio_mic_track(r);
                    Self::draw_slider(
                        canvas,
                        theme,
                        mtrk,
                        if st.mic_muted { 0 } else { st.mic_vol },
                        &format!("{}%", if st.mic_muted { 0 } else { st.mic_vol }),
                    );
                    if st.mic_active && !st.mic_muted && st.mic_peak > 0 {
                        let pw = ((mtrk.w * st.mic_peak as i32) / 100).clamp(2, mtrk.w);
                        canvas.fill_rounded_rect(
                            Rect::new(mtrk.x, mr.bottom() - 5, pw, 3),
                            1,
                            theme.ok_green,
                        );
                    }

                    // Rows 2..4: Active Per-App Software Mixer Channels
                    let max_rows = st.mixer_rows.len().min(3);
                    for i in 0..max_rows {
                        let ch = &st.mixer_rows[i];
                        let ar = Self::sub_row(r, 2 + i);
                        canvas.fill_rounded_rect(ar, 11, pill);
                        draw_icon(
                            canvas,
                            theme,
                            if ch.muted { IconId::AudioMuted } else { IconId::Audio },
                            ar.x + 12,
                            ar.y + 14,
                            18,
                            255,
                        );
                        canvas.draw_text_px(
                            ar.x + 44,
                            ar.y + 5,
                            &ch.app_name,
                            theme.text_primary,
                            13,
                            ar.w - 94,
                        );
                        if ch.active && !ch.muted {
                            canvas.fill_circle(ar.right() - 14, ar.y + 11, 3, theme.ok_green);
                        }
                        let atrk = Self::audio_app_track(r, i);
                        Self::draw_slider(
                            canvas,
                            theme,
                            atrk,
                            if ch.muted { 0 } else { ch.vol },
                            &format!("{}%", if ch.muted { 0 } else { ch.vol }),
                        );
                    }
                }
                QsSubmenu::None => {}
            }
            return;
        }

        let lbl_on = tr("quicksettings.state_on", "On");
        let lbl_off = tr("quicksettings.state_off", "Off");
        let wifi_state = if st.wifi_on { st.wifi_ssid.clone() } else { lbl_off.clone() };
        let dark_state = if !st.is_light {
            tr("quicksettings.state_dark", "Dark")
        } else {
            tr("quicksettings.state_light", "Light")
        };
        let rec_state = if st.recording {
            tr("quicksettings.state_recording", "Recording")
        } else {
            lbl_off.clone()
        };
        let cap_state = tr("quicksettings.state_capture", "Capture");

        let tiles: [(IconId, String, String, bool, bool); QS_TILE_COUNT] = [
            (
                if st.wifi_on { IconId::Wifi } else { IconId::WifiOff },
                tr("quicksettings.wifi", "Wi-Fi"),
                wifi_state,
                st.wifi_on,
                true,
            ),
            (
                if st.bt_on { IconId::Bluetooth } else { IconId::BluetoothOff },
                tr("quicksettings.bluetooth", "Bluetooth"),
                if st.bt_on { lbl_on.clone() } else { lbl_off.clone() },
                st.bt_on,
                true,
            ),
            (
                IconId::Airplane,
                tr("quicksettings.airplane", "Airplane Mode"),
                if st.airplane_on { lbl_on.clone() } else { lbl_off.clone() },
                st.airplane_on,
                false,
            ),
            (
                IconId::Moon,
                tr("quicksettings.night_light", "Night Light"),
                if st.night_light { lbl_on.clone() } else { lbl_off.clone() },
                st.night_light,
                false,
            ),
            (
                IconId::Battery,
                tr("quicksettings.power_saver", "Power Saver"),
                if st.power_saver { lbl_on.clone() } else { lbl_off.clone() },
                st.power_saver,
                true,
            ),
            (
                if st.is_light { IconId::Sun } else { IconId::Moon },
                tr("quicksettings.dark_mode", "Dark Mode"),
                dark_state,
                !st.is_light,
                false,
            ),
            (
                IconId::Hotspot,
                tr("quicksettings.hotspot", "Hotspot"),
                if st.hotspot_on { lbl_on.clone() } else { lbl_off.clone() },
                st.hotspot_on,
                false,
            ),
            (
                IconId::Display,
                tr("quicksettings.mirroring", "Screen Mirroring"),
                if st.mirror_on { lbl_on.clone() } else { lbl_off.clone() },
                st.mirror_on,
                false,
            ),
            (
                IconId::FileVideo,
                tr("quicksettings.recording", "Screen Recording"),
                rec_state,
                st.recording,
                false,
            ),
            (
                IconId::Capture,
                tr("quicksettings.screenshot", "Screenshot"),
                cap_state,
                false,
                false,
            ),
            (
                IconId::Location,
                tr("quicksettings.location", "Location"),
                if st.location_on { lbl_on.clone() } else { lbl_off.clone() },
                st.location_on,
                false,
            ),
            (
                IconId::Bell,
                tr("quicksettings.dnd", "Do Not Disturb"),
                if st.dnd { lbl_on.clone() } else { lbl_off.clone() },
                st.dnd,
                false,
            ),
        ];

        let cols = st.qs_columns.clamp(1, 3);
        let now_ms = libartan::uptime_ms();
        let tile_border = if theme.is_light {
            theme.border.with_alpha(64)
        } else {
            Color::rgba(255, 255, 255, 24)
        };
        for (i, (ic, lbl, state_lbl, on, has_sub)) in tiles.iter().enumerate() {
            let tr_r = Self::tile_rect(r, i, st);
            let bg = if *on {
                theme.accent.with_alpha(if self.hover_tile == Some(i) { 242 } else { 218 })
            } else if self.hover_tile == Some(i) {
                hov
            } else {
                pill
            };
            canvas.fill_rounded_rect(tr_r, 13, bg);
            if !*on {
                canvas.stroke_rounded_rect(tr_r, 13, tile_border);
            }
            let fg = if *on { Color::rgb(255, 255, 255) } else { theme.text_primary };
            let sub_fg = if *on {
                Color::rgba(255, 255, 255, 215)
            } else {
                theme.text_muted
            };
            let mut icon_theme = *theme;
            if *on {
                icon_theme.text_primary = Color::rgb(255, 255, 255);
                icon_theme.text_muted = Color::rgb(255, 255, 255);
                icon_theme.accent = Color::rgb(255, 255, 255);
                icon_theme.ok_green = Color::rgb(255, 255, 255);
                icon_theme.warn_amber = Color::rgb(255, 255, 255);
            }

            if cols == 3 {
                // Vertical centered card tile (3-column mode)
                let ic_sz = if tr_r.h >= 68 { 20 } else { 16 };
                let ic_y = tr_r.y + if tr_r.h >= 68 { 12 } else { 6 };
                draw_icon(canvas, &icon_theme, *ic, tr_r.x + (tr_r.w - ic_sz) / 2, ic_y, ic_sz, 255);
                let title_y = ic_y + ic_sz + 5;
                let max_w = (tr_r.w - 10).max(20);
                let tw = Canvas::measure_text_px(lbl, 13).min(max_w);
                canvas.draw_text_px(tr_r.x + (tr_r.w - tw) / 2, title_y, lbl, fg, 13, max_w);
                if tr_r.h >= 62 {
                    let sw_px = Canvas::measure_text_px(state_lbl, 12).min(max_w);
                    canvas.draw_text_px(
                        tr_r.x + (tr_r.w - sw_px) / 2,
                        title_y + 17,
                        state_lbl,
                        sub_fg,
                        12,
                        max_w,
                    );
                }
            } else {
                // Horizontal two-line card tile (1- or 2-column mode)
                let ic_sz = if tr_r.h >= 46 { 20 } else { 16 };
                draw_icon(
                    canvas,
                    &icon_theme,
                    *ic,
                    tr_r.x + 12,
                    tr_r.y + (tr_r.h - ic_sz) / 2,
                    ic_sz,
                    255,
                );
                let tx = tr_r.x + 12 + ic_sz + 10;
                let sub_pad = if *has_sub { 14 } else { 0 };
                let max_w = (tr_r.right() - 10 - sub_pad - tx).max(24);
                if tr_r.h >= 46 {
                    let top_y = tr_r.y + (tr_r.h - 32) / 2;
                    canvas.draw_text_px(tx, top_y, lbl, fg, 14, max_w);
                    canvas.draw_text_px(tx, top_y + 17, state_lbl, sub_fg, 12, max_w);
                } else {
                    canvas.draw_text_px(tx, tr_r.y + (tr_r.h - 14) / 2, lbl, fg, 13, max_w);
                }
                if *has_sub {
                    canvas.draw_text_px(
                        tr_r.right() - 16,
                        tr_r.y + (tr_r.h - 14) / 2,
                        ">",
                        sub_fg,
                        13,
                        12,
                    );
                }
            }

            if let Some((pi, start_ms)) = self.tile_press {
                if pi == i {
                    let pct = ((now_ms.saturating_sub(start_ms) * 100) / LONG_PRESS_MS).min(100) as i32;
                    let pw = ((tr_r.w - 16) * pct) / 100;
                    canvas.fill_rounded_rect(Rect::new(tr_r.x + 8, tr_r.bottom() - 5, pw, 3), 2, fg);
                }
            }
        }

        // Sliders: Volume (+ Audio/Mic/Mixer submenu button) & Brightness
        let vt = Self::vol_track(r);
        let vol_ic = if st.audio_muted {
            IconId::AudioMuted
        } else if st.active_out_hp {
            IconId::Headphones
        } else {
            IconId::Audio
        };
        draw_icon(canvas, theme, vol_ic, r.x + 16, vt.y, 18, 255);
        Self::draw_slider(canvas, theme, vt, st.audio_vol, &format!("{}%", st.audio_vol));
        let vsb = Self::vol_sub_btn(r);
        canvas.fill_rounded_rect(vsb, 8, pill);
        canvas.draw_text_centered(vsb, ">", theme.text_muted, 1);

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
        canvas.draw_text_px(track.right() + 10, track.y + 2, val_lbl, theme.text_muted, 13, 44);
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
    pub scroll_y: i32,
    hover_dnd: bool,
    hover_clear: bool,
}

impl NotificationsOverlay {
    pub const fn new() -> Self {
        Self {
            open: false,
            scroll_y: 0,
            hover_dnd: false,
            hover_clear: false,
        }
    }

    fn list_rect(r: Rect) -> Rect {
        Rect::new(r.x + 8, r.y + 48, r.w - 16, (r.h - 56).max(40))
    }

    fn max_scroll(r: Rect, count: usize) -> i32 {
        let lr = Self::list_rect(r);
        let content_h = (count as i32) * 72 + 4;
        (content_h - lr.h).max(0)
    }

    pub fn on_scroll(&mut self, mx: i32, my: i32, delta_y: i32, sw: i32, sh: i32, st: &ShellState) -> bool {
        if !self.open {
            return false;
        }
        let r = self.drawer_bounds(sw, sh, st);
        if !r.contains(mx, my) {
            return false;
        }
        let max_s = Self::max_scroll(r, st.notifications.len());
        let next = (self.scroll_y - delta_y * 36).clamp(0, max_s);
        if next != self.scroll_y {
            self.scroll_y = next;
            return true;
        }
        false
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
            let lr = Self::list_rect(r);
            let max_s = Self::max_scroll(r, st.notifications.len());
            self.scroll_y = self.scroll_y.clamp(0, max_s);
            if lr.contains(mx, my) {
                for (i, n) in st.notifications.iter().enumerate() {
                    let cy = r.y + 52 + (i as i32) * 72 - self.scroll_y;
                    let cr = Rect::new(r.x + 12, cy, r.w - 24, 66);
                    if cr.bottom() <= lr.y || cr.y >= lr.bottom() {
                        continue;
                    }
                    let xb = Rect::new(cr.right() - 26, cr.y + 6, 20, 20);
                    if xb.contains(mx, my) {
                        let _ = shell_mutate(&format!("notif remove {}", n.id));
                        return true;
                    }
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
                let lr = Self::list_rect(r);
                let max_s = Self::max_scroll(r, st.notifications.len());
                let scroll = self.scroll_y.clamp(0, max_s);
                let card_w = if max_s > 0 { r.w - 30 } else { r.w - 24 };
                canvas.set_clip(Some(lr));
                for (i, n) in st.notifications.iter().enumerate() {
                    let cy = r.y + 52 + (i as i32) * 72 - scroll;
                    let cr = Rect::new(r.x + 12, cy, card_w, 66);
                    if cr.bottom() <= lr.y || cr.y >= lr.bottom() {
                        continue;
                    }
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
                canvas.set_clip(None);
                if max_s > 0 {
                    let content_h = (st.notifications.len() as i32) * 72 + 4;
                    let track = Rect::new(r.right() - 10, lr.y + 4, 4, (lr.h - 8).max(20));
                    let thumb_h = ((lr.h * track.h) / content_h.max(1)).clamp(24, track.h);
                    let thumb_y = track.y + ((scroll * (track.h - thumb_h)) / max_s.max(1));
                    canvas.fill_rounded_rect(track, 2, theme.border.with_alpha(70));
                    canvas.fill_rounded_rect(
                        Rect::new(track.x, thumb_y, track.w, thumb_h),
                        2,
                        theme.text_muted.with_alpha(150),
                    );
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
