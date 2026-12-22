//! # Artan 1.0 Ring 3 Top Panel & Floating Dockbar (`apps/artan_shell/src/panel_bar.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    datetime, shell_region_flags, shell_region_style, ShellRegion,
};
use libartan_ui::{draw_icon, Canvas, Color, IconId, Rect, Theme};

use crate::state::{
    icon_for_app_id, pinned_app_meta, tr, DockAlign, DockDisplayMode, DockWidthMode, PanelMode,
    ShellState,
};

pub const TOP_ONLY_BAR_H: i32 = 48;
pub const DUAL_TOP_BAR_H: i32 = 42;
pub const BOTTOM_BAR_H: i32 = 54;
pub const FLOAT_MX: i32 = 12;
pub const FLOAT_MY: i32 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PanelHit {
    None,
    Brand,
    Workspace(u8),
    StopRec,
    Clock,
    Tray,
    Bell,
    DockItem(usize),
}

#[derive(Clone)]
pub struct DockSlot {
    pub rect: Rect,
    pub pinned_key: Option<String>,
    pub app_id: String,
    pub launch_path: String,
    pub win_ids: Vec<u32>,
    pub active_win_id: Option<u32>,
    pub focused: bool,
    pub minimized: bool,
    pub icon: IconId,
    pub label: String,
}

pub struct PanelLayout {
    pub top_bar: Option<Rect>,
    pub bottom_bar: Option<Rect>,
    pub brand_rect: Rect,
    pub ws_rects: [Rect; 4],
    pub ws_capsule: Rect,
    pub active_pill: Rect,
    pub rec_rect: Option<Rect>,
    pub clock_rect: Rect,
    pub tray_rect: Rect,
    pub bell_rect: Rect,
    pub dock_slots: Vec<DockSlot>,
}

pub struct PanelDrag {
    pub slot_idx: usize,
    pub start_x: i32,
    pub cur_x: i32,
    pub active: bool,
}

impl PanelLayout {
    pub fn compute(sw: i32, sh: i32, st: &ShellState) -> Self {
        let fx = if st.floating { FLOAT_MX } else { 0 };
        let fy = if st.floating { FLOAT_MY } else { 0 };

        let (top_bar, bottom_bar) = match st.panel_mode {
            PanelMode::TopOnly => (Some(Rect::new(fx, fy, sw - fx * 2, TOP_ONLY_BAR_H)), None),
            PanelMode::BottomOnly => (
                None,
                Some(Rect::new(fx, sh - BOTTOM_BAR_H - fy, sw - fx * 2, BOTTOM_BAR_H)),
            ),
            PanelMode::TopAndBottom => (
                Some(Rect::new(fx, fy, sw - fx * 2, DUAL_TOP_BAR_H)),
                Some(Rect::new(fx, sh - BOTTOM_BAR_H - fy, sw - fx * 2, BOTTOM_BAR_H)),
            ),
        };

        // Build unified, grouped dock slots: multiple windows of the same `app_id` share ONE icon!
        let mut slots: Vec<DockSlot> = Vec::new();
        let mut matched_wids: Vec<u32> = Vec::new();
        for key in &st.dock_order {
            let (app_id, launch_path, lkey, icon) = pinned_app_meta(key);
            let mut wids: Vec<u32> = Vec::new();
            let mut rep: Option<&crate::state::ShellWindow> = None;
            let mut all_min = true;
            for w in &st.windows {
                if w.app_id.eq_ignore_ascii_case(app_id) {
                    wids.push(w.id);
                    matched_wids.push(w.id);
                    if !w.minimized {
                        all_min = false;
                    }
                    if w.focused || rep.is_none() || (rep.map_or(false, |r| r.minimized) && !w.minimized) {
                        rep = Some(w);
                    }
                }
            }
            let (active_win_id, focused, minimized, label) = if let Some(w) = rep {
                let lbl = if wids.len() > 1 {
                    format!("{} ({})", w.title, wids.len())
                } else {
                    w.title.clone()
                };
                (Some(w.id), w.focused, all_min, lbl)
            } else {
                (None, false, false, tr(lkey, key))
            };
            slots.push(DockSlot {
                rect: Rect::default(),
                pinned_key: Some(key.clone()),
                app_id: String::from(app_id),
                launch_path: String::from(launch_path),
                win_ids: wids,
                active_win_id,
                focused,
                minimized,
                icon,
                label,
            });
        }
        for w in &st.windows {
            if matched_wids.contains(&w.id) {
                continue;
            }
            // Group multiple windows of the same unpinned application into one dock slot!
            if let Some(existing) = slots
                .iter_mut()
                .find(|s| s.pinned_key.is_none() && s.app_id.eq_ignore_ascii_case(&w.app_id))
            {
                existing.win_ids.push(w.id);
                if !w.minimized {
                    existing.minimized = false;
                }
                if w.focused {
                    existing.focused = true;
                    existing.active_win_id = Some(w.id);
                    existing.label = format!("{} ({})", w.title, existing.win_ids.len());
                } else {
                    let base = existing
                        .label
                        .rfind(" (")
                        .map(|i| &existing.label[..i])
                        .unwrap_or(&existing.label);
                    existing.label = format!("{} ({})", base, existing.win_ids.len());
                }
            } else {
                let mut wids = Vec::new();
                wids.push(w.id);
                slots.push(DockSlot {
                    rect: Rect::default(),
                    pinned_key: None,
                    app_id: w.app_id.clone(),
                    launch_path: String::new(),
                    win_ids: wids,
                    active_win_id: Some(w.id),
                    focused: w.focused,
                    minimized: w.minimized,
                    icon: icon_for_app_id(&w.app_id),
                    label: w.title.clone(),
                });
            }
        }

        // Compute horizontal sizes for dock items
        let slot_w = |s: &DockSlot| -> i32 {
            if st.dock_mode == DockDisplayMode::IconOnly || s.win_ids.is_empty() {
                42
            } else {
                (Canvas::measure_text(&s.label, 1) + 46).clamp(84, 168)
            }
        };
        let gap = 6;
        let total_slots_w: i32 = slots
            .iter()
            .enumerate()
            .map(|(i, s)| slot_w(s) + if i > 0 { gap } else { 0 })
            .sum();

        // Adjust bottom bar bounds for ContentWidth mode when Dual mode is active
        let final_bottom = match (st.panel_mode, bottom_bar) {
            (PanelMode::TopAndBottom, Some(b)) if st.dock_width == DockWidthMode::ContentWidth => {
                let cw = (total_slots_w + 28).clamp(120, sw - fx * 2);
                let bx = match st.dock_align {
                    DockAlign::Left => fx,
                    DockAlign::Right => sw - fx - cw,
                    DockAlign::Center => (sw - cw) / 2,
                };
                Some(Rect::new(bx, b.y, cw, b.h))
            }
            (_, b) => b,
        };

        // Main status bar is Top bar (when present), else Bottom bar
        let status_bar = top_bar.unwrap_or_else(|| final_bottom.unwrap_or(Rect::new(0, 0, sw, 44)));
        let cy = status_bar.y + status_bar.h / 2;

        // Left side: Artan Brand + Workspaces (1 2 3 4) + Focused Title + REC pill
        let brand_rect = Rect::new(status_bar.x + 8, cy - 16, 78, 32);
        let ws_capsule = Rect::new(brand_rect.right() + 8, cy - 14, 110, 28);
        let mut ws_rects = [Rect::default(); 4];
        for i in 0..4 {
            ws_rects[i] = Rect::new(ws_capsule.x + 4 + (i as i32) * 26, ws_capsule.y + 2, 24, 24);
        }

        let title_w = (Canvas::measure_text(&st.focused_title, 1) + 24).clamp(72, 160);
        let active_pill = if st.panel_mode == PanelMode::TopAndBottom {
            Rect::new(ws_capsule.right() + 10, cy - 14, title_w, 28)
        } else {
            Rect::default()
        };

        // Auto-sized Clock & System Tray pills (scales cleanly with Large / Extra Large system font)
        let clock_w = (Canvas::measure_text("00:00:00  -  00.00.0000", 1) + 28).max(166);
        let tray_txt = format!("%{} {}", st.bat_pct, st.kbd_badge);
        let tray_w = (Canvas::measure_text(&tray_txt, 1) + 108).max(188);

        // Dual mode (`TopAndBottom`): centered Clock, right-aligned [REC?] [Tray] [Bell]
        // Single-panel mode (`TopOnly` / `BottomOnly`): far-right Clock -> [REC?] [Tray] [Bell] [Clock]
        // (No panel-mode cycle button on the panel bar; layout is configured cleanly in Settings.)
        let (clock_rect, bell_rect, tray_rect) = if st.panel_mode == PanelMode::TopAndBottom {
            let clk = Rect::new(status_bar.x + (status_bar.w - clock_w) / 2, cy - 15, clock_w, 30);
            let bell = Rect::new(status_bar.right() - 40, cy - 15, 32, 30);
            let tray = Rect::new(bell.x - tray_w - 8, cy - 15, tray_w, 30);
            (clk, bell, tray)
        } else {
            let clk = Rect::new(status_bar.right() - clock_w - 8, cy - 15, clock_w, 30);
            let bell = Rect::new(clk.x - 32 - 6, cy - 15, 32, 30);
            let tray = Rect::new(bell.x - tray_w - 8, cy - 15, tray_w, 30);
            (clk, bell, tray)
        };

        let rec_rect = if st.recording {
            Some(Rect::new(tray_rect.x - 98, cy - 14, 90, 28))
        } else {
            None
        };

        // Position dock slots
        if let Some(dock_bar) = if st.panel_mode == PanelMode::TopOnly {
            top_bar
        } else {
            final_bottom
        } {
            let (area_x, area_w) = if st.panel_mode == PanelMode::TopAndBottom {
                (dock_bar.x + 14, (dock_bar.w - 28).max(40))
            } else {
                let left = ws_capsule.right() + 12;
                let right_cluster = rec_rect.map(|r| r.x).unwrap_or(tray_rect.x);
                let right = right_cluster - 10;
                (left, (right - left).max(40))
            };
            let start_x = match st.dock_align {
                DockAlign::Left => area_x,
                DockAlign::Right => (area_x + area_w - total_slots_w).max(area_x),
                DockAlign::Center => area_x + ((area_w - total_slots_w) / 2).max(0),
            };
            let sy = dock_bar.y + (dock_bar.h - 40) / 2;
            let mut x = start_x;
            for s in &mut slots {
                let w = slot_w(s);
                s.rect = Rect::new(x, sy, w, 40);
                x += w + gap;
            }
        }

        Self {
            top_bar,
            bottom_bar: final_bottom,
            brand_rect,
            ws_rects,
            ws_capsule,
            active_pill,
            rec_rect,
            clock_rect,
            tray_rect,
            bell_rect,
            dock_slots: slots,
        }
    }

    pub fn push_regions(&self, out: &mut Vec<ShellRegion>, floating: bool) {
        let rad = if floating { 14 } else { 0 };
        let flags = shell_region_flags::GLASS
            | shell_region_flags::INPUT
            | if floating { shell_region_flags::SHADOW } else { 0 };
        if let Some(t) = self.top_bar {
            out.push(ShellRegion {
                x: t.x,
                y: t.y,
                w: t.w,
                h: t.h,
                radius: rad,
                style: shell_region_style::PANEL,
                flags,
                _pad: 0,
            });
        }
        if let Some(b) = self.bottom_bar {
            out.push(ShellRegion {
                x: b.x,
                y: b.y,
                w: b.w,
                h: b.h,
                radius: rad,
                style: shell_region_style::PANEL,
                flags,
                _pad: 0,
            });
        }
    }

    pub fn hit_test(&self, mx: i32, my: i32) -> PanelHit {
        if self.brand_rect.contains(mx, my) {
            return PanelHit::Brand;
        }
        for i in 0..4 {
            if self.ws_rects[i].contains(mx, my) {
                return PanelHit::Workspace(i as u8);
            }
        }
        if let Some(rr) = self.rec_rect {
            if rr.contains(mx, my) {
                return PanelHit::StopRec;
            }
        }
        if self.clock_rect.contains(mx, my) {
            return PanelHit::Clock;
        }
        if self.tray_rect.contains(mx, my) {
            return PanelHit::Tray;
        }
        if self.bell_rect.contains(mx, my) {
            return PanelHit::Bell;
        }
        for (i, s) in self.dock_slots.iter().enumerate() {
            if s.rect.contains(mx, my) {
                return PanelHit::DockItem(i);
            }
        }
        PanelHit::None
    }

    pub fn render(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        st: &ShellState,
        hovered: &PanelHit,
        open_menu: u8, // 0=none, 1=launcher, 2=calendar, 3=qs, 4=notif
        drag: Option<&PanelDrag>,
    ) {
        let hov_bg = if theme.is_light {
            Color::rgba(0, 0, 0, 22)
        } else {
            Color::rgba(255, 255, 255, 26)
        };
        let pill_bg = if theme.is_light {
            Color::rgba(0, 0, 0, 14)
        } else {
            Color::rgba(255, 255, 255, 16)
        };

        // 1. Artan Brand Button
        let brand_act = open_menu == 1;
        if brand_act {
            canvas.fill_rounded_rect(self.brand_rect, 11, theme.accent.with_alpha(52));
        } else if *hovered == PanelHit::Brand {
            canvas.fill_rounded_rect(self.brand_rect, 11, hov_bg);
        }
        draw_icon(canvas, theme, IconId::ArtanLogo, self.brand_rect.x + 8, self.brand_rect.y + 6, 20, 255);
        canvas.draw_text(
            self.brand_rect.x + 32,
            self.brand_rect.y + 8,
            "Artan",
            if brand_act { theme.accent } else { theme.text_primary },
            44,
        );

        // 2. Virtual Workspaces ( (1) 2 3 4 )
        canvas.fill_rounded_rect(self.ws_capsule, 14, pill_bg);
        for i in 0..4usize {
            let r = self.ws_rects[i];
            let is_cur = st.active_ws as usize == i;
            let is_hov = *hovered == PanelHit::Workspace(i as u8);
            if is_cur {
                canvas.fill_rounded_rect(r, 12, theme.accent);
            } else if is_hov {
                canvas.fill_rounded_rect(r, 12, hov_bg);
            }
            let lbl = match i {
                0 => "1",
                1 => "2",
                2 => "3",
                _ => "4",
            };
            canvas.draw_text_centered(
                r,
                lbl,
                if is_cur {
                    Color::rgb(8, 16, 28)
                } else {
                    theme.text_muted
                },
                1,
            );
            if !is_cur && st.ws_counts[i] > 0 {
                canvas.fill_circle(r.x + r.w / 2, r.bottom() - 3, 2, theme.accent);
            }
        }

        // 3. Focused app title pill (Dual mode)
        if self.active_pill.w > 0 {
            canvas.fill_rounded_rect(self.active_pill, 12, pill_bg);
            canvas.draw_text_centered(self.active_pill, &st.focused_title, theme.text_primary, 1);
        }

        // 4. Center Clock Pill (`HH:MM:SS · DD.MM.YYYY`)
        let clk_act = open_menu == 2;
        if clk_act {
            canvas.fill_rounded_rect(self.clock_rect, 11, theme.accent.with_alpha(46));
        } else if *hovered == PanelHit::Clock {
            canvas.fill_rounded_rect(self.clock_rect, 11, hov_bg);
        }
        let dt = datetime().unwrap_or(libartan::RtcDateTime {
            year: 2026,
            month: 12,
            day: 22,
            hour: 12,
            minute: 0,
            second: 0,
            weekday: 2,
            tz_offset_mins: 180,
            _pad: 0,
        });
        let clk_txt = format!(
            "{:02}:{:02}:{:02}  -  {:02}.{:02}.{:04}",
            dt.hour, dt.minute, dt.second, dt.day, dt.month, dt.year
        );
        canvas.draw_text_centered(self.clock_rect, &clk_txt, theme.text_primary, 1);

        // 5. Optional Live Recording Pill (`● REC MM:SS`)
        if let Some(rr) = self.rec_rect {
            let bg = if *hovered == PanelHit::StopRec {
                theme.danger_red.with_alpha(230)
            } else {
                theme.danger_red.with_alpha(190)
            };
            canvas.fill_rounded_rect(rr, 12, bg);
            canvas.fill_circle(rr.x + 12, rr.y + rr.h / 2, 4, Color::rgb(255, 255, 255));
            let rec_txt = format!("REC {:02}:{:02}", st.rec_secs / 60, st.rec_secs % 60);
            canvas.draw_text(rr.x + 22, rr.y + 6, &rec_txt, Color::rgb(255, 255, 255), rr.w - 26);
        }

        // 6. System Tray Pill (Net, BT, Audio, Battery %, KBD)
        let tray_act = open_menu == 3;
        canvas.fill_rounded_rect(
            self.tray_rect,
            14,
            if tray_act {
                theme.accent.with_alpha(52)
            } else if *hovered == PanelHit::Tray {
                hov_bg
            } else {
                pill_bg
            },
        );
        let ty = self.tray_rect.y + 7;
        let mut tx = self.tray_rect.x + 10;
        let net_ic = if st.wifi_on {
            IconId::Wifi
        } else if st.eth_up {
            IconId::Network
        } else {
            IconId::WifiOff
        };
        draw_icon(canvas, theme, net_ic, tx, ty, 16, 255);
        tx += 22;
        draw_icon(
            canvas,
            theme,
            if st.bt_on { IconId::Bluetooth } else { IconId::BluetoothOff },
            tx,
            ty,
            16,
            235,
        );
        tx += 22;
        draw_icon(
            canvas,
            theme,
            if st.audio_muted || st.audio_vol == 0 {
                IconId::AudioMuted
            } else {
                IconId::Audio
            },
            tx,
            ty,
            16,
            255,
        );
        tx += 22;
        draw_icon(
            canvas,
            theme,
            if st.bat_ac { IconId::BatteryCharging } else { IconId::Battery },
            tx,
            ty,
            16,
            255,
        );
        tx += 20;
        let bat_txt = format!("%{} {}", st.bat_pct, st.kbd_badge);
        canvas.draw_text(tx, self.tray_rect.y + 7, &bat_txt, theme.text_primary, self.tray_rect.right() - tx - 6);

        // 7. Notification Bell Button
        let bell_act = open_menu == 4;
        if bell_act {
            canvas.fill_rounded_rect(self.bell_rect, 11, theme.accent.with_alpha(54));
        } else if *hovered == PanelHit::Bell {
            canvas.fill_rounded_rect(self.bell_rect, 11, hov_bg);
        }
        draw_icon(
            canvas,
            theme,
            IconId::Bell,
            self.bell_rect.x + 8,
            self.bell_rect.y + 7,
            16,
            if st.dnd { 130 } else { 255 },
        );
        if st.dnd {
            canvas.fill_circle(self.bell_rect.right() - 8, self.bell_rect.y + 8, 3, theme.danger_red);
        } else if st.unread_notif > 0 {
            canvas.fill_circle(self.bell_rect.right() - 8, self.bell_rect.y + 8, 3, theme.warn_amber);
        }

        // 9. Dockbar App Slots
        for (i, s) in self.dock_slots.iter().enumerate() {
            let being_dragged = matches!(drag, Some(d) if d.active && d.slot_idx == i);
            let mut r = s.rect;
            if let Some(d) = drag {
                if d.active && d.slot_idx == i {
                    r.x += d.cur_x - d.start_x;
                }
            }
            let is_hov = *hovered == PanelHit::DockItem(i);
            let has_open = !s.win_ids.is_empty();
            let bg = if being_dragged {
                theme.accent.with_alpha(86)
            } else if s.focused && !s.minimized {
                theme.accent.with_alpha(52)
            } else if is_hov {
                hov_bg
            } else if has_open {
                pill_bg
            } else {
                Color::TRANSPARENT
            };
            if bg.a() > 0 {
                canvas.fill_rounded_rect(r, 11, bg);
            }

            let show_title = st.dock_mode == DockDisplayMode::IconAndTitle && has_open;
            if show_title {
                draw_icon(canvas, theme, s.icon, r.x + 8, r.y + 7, 24, 255);
                canvas.draw_text(
                    r.x + 38,
                    r.y + 11,
                    &s.label,
                    if s.focused && !s.minimized {
                        theme.text_primary
                    } else {
                        theme.text_muted
                    },
                    r.w - 44,
                );
            } else {
                let lift = if is_hov { 2 } else { 0 };
                draw_icon(canvas, theme, s.icon, r.x + (r.w - 28) / 2, r.y + 5 - lift, 28, 255);
            }

            // Active / Running indicator underneath icon (multi-pill stack when 2+ windows open!)
            if has_open {
                let cnt = s.win_ids.len();
                let ind_col = if s.focused && !s.minimized {
                    theme.accent
                } else {
                    theme.text_muted
                };
                if cnt == 1 {
                    let ind_w = if s.focused && !s.minimized { 18 } else { 8 };
                    canvas.fill_rounded_rect(
                        Rect::new(r.x + (r.w - ind_w) / 2, r.bottom() - 4, ind_w, 3),
                        2,
                        ind_col,
                    );
                } else {
                    let pills = (cnt.min(3)) as i32;
                    let pw = if pills == 2 { 10 } else { 7 };
                    let pgap = 3;
                    let total_w = pills * pw + (pills - 1) * pgap;
                    let mut px = r.x + (r.w - total_w) / 2;
                    for pi in 0..pills {
                        let col = if pi == 0 && s.focused && !s.minimized {
                            theme.accent
                        } else if s.focused && !s.minimized {
                            theme.accent.with_alpha(150)
                        } else {
                            theme.text_muted
                        };
                        canvas.fill_rounded_rect(Rect::new(px, r.bottom() - 4, pw, 3), 2, col);
                        px += pw + pgap;
                    }
                }
            }
        }
    }
}
