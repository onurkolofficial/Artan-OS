//! # Artan Ring 3 Top Panel & Floating Dockbar (`apps/artan_shell/src/panel_bar.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{
    datetime, fop_state, shell_region_flags, shell_region_style, ShellRegion,
};
use libartan_ui::{draw_icon, draw_outline_icon, Canvas, Color, IconId, Rect, Theme, UiPainter, ViewTree};

use crate::id;

use crate::models::shell_state::{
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
    FileOps,
    Clock,
    Tray,
    AppTray(usize),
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
    pub safe_badge_rect: Option<Rect>,
    pub ws_rects: [Rect; 4],
    pub ws_capsule: Rect,
    pub active_pill: Rect,
    pub rec_rect: Option<Rect>,
    pub fop_rect: Option<Rect>,
    pub clock_rect: Rect,
    pub tray_rect: Rect,
    pub app_tray_rects: Vec<Rect>,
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
        let safe = st.safe_mode;
        let eff_floating = st.floating && !safe;
        let eff_mode = if safe {
            PanelMode::BottomOnly
        } else {
            st.panel_mode
        };
        let fx = if eff_floating { FLOAT_MX } else { 0 };
        let fy = if eff_floating { FLOAT_MY } else { 0 };

        let (top_bar, bottom_bar) = match eff_mode {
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

        // Build unified, grouped dock slots: in `--syssafemode` pin only essential diagnostic tools.
        let safe_pins: [String; 5] = [
            String::from("terminal"),
            String::from("filemanager"),
            String::from("settings"),
            String::from("monitor"),
            String::from("devices"),
        ];
        let dock_keys: &[String] = if safe { &safe_pins } else { &st.dock_order };
        let mut slots: Vec<DockSlot> = Vec::new();
        let mut matched_wids: Vec<u32> = Vec::new();
        for key in dock_keys {
            let (app_id, launch_path, lkey, icon) = pinned_app_meta(key);
            let mut wids: Vec<u32> = Vec::new();
            let mut rep: Option<&crate::models::shell_state::ShellWindow> = None;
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
        let final_bottom = match (eff_mode, bottom_bar) {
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

        // Left side: Artan Brand + (Safe Mode pill OR Workspaces 1..4 + Focused Title)
        let brand_rect = Rect::new(status_bar.x + 8, cy - 16, 78, 32);
        let (safe_badge_rect, ws_capsule, ws_rects, left_anchor_right) = if safe {
            let badge_txt = tr("recovery.safe_badge", "SAFE MODE");
            let bw = (Canvas::measure_text_px(&badge_txt, 12) + 20).clamp(84, 152);
            let sbr = Rect::new(brand_rect.right() + 8, cy - 13, bw, 26);
            (Some(sbr), Rect::default(), [Rect::default(); 4], sbr.right())
        } else {
            let wsc = Rect::new(brand_rect.right() + 8, cy - 14, 110, 28);
            let mut wsr = [Rect::default(); 4];
            for i in 0..4 {
                wsr[i] = Rect::new(wsc.x + 4 + (i as i32) * 26, wsc.y + 2, 24, 24);
            }
            (None, wsc, wsr, wsc.right())
        };

        let title_w = (Canvas::measure_text(&st.focused_title, 1) + 24).clamp(72, 160);
        let active_pill = if eff_mode == PanelMode::TopAndBottom {
            Rect::new(ws_capsule.right() + 10, cy - 14, title_w, 28)
        } else {
            Rect::default()
        };

        // Auto-sized Clock & System Tray pills (respects 12h/24h, date format, seconds, bat %, kbd badge)
        let clock_sample = panel_clock_sample(st);
        let clock_w = (Canvas::measure_text(&clock_sample, 1) + 28).max(128);
        let tray_txt = format_tray_text(st);
        let show_mic_ind = !safe && (st.mic_active || st.mic_muted || st.mic_present);
        let show_cam_ind = !safe && st.cam_active;
        let show_loc_ind = !safe && st.location_on;
        let extra_ind_w = (if show_mic_ind { 23 } else { 0 })
            + (if show_cam_ind { 23 } else { 0 })
            + (if show_loc_ind { 23 } else { 0 });
        let icons_w = 99 + extra_ind_w;
        let text_w = if tray_txt.is_empty() {
            0
        } else {
            6 + Canvas::measure_text_px(&tray_txt, 13)
        };
        let tray_w = icons_w + text_w + 12;

        // Dual mode (`TopAndBottom`): centered Clock, right-aligned [REC?] [AppTray...] [Tray] [Bell]
        // Single-panel mode (`TopOnly` / `BottomOnly`): far-right Clock -> [REC?] [AppTray...] [Tray] [Bell] [Clock]
        let (clock_rect, bell_rect, tray_rect) = if eff_mode == PanelMode::TopAndBottom {
            let clk = Rect::new(status_bar.x + (status_bar.w - clock_w) / 2, cy - 15, clock_w, 30);
            let bell = Rect::new(status_bar.right() - 40, cy - 15, 32, 30);
            let tray = Rect::new(bell.x - tray_w - 8, cy - 16, tray_w, 32);
            (clk, bell, tray)
        } else {
            let clk = Rect::new(status_bar.right() - clock_w - 8, cy - 15, clock_w, 30);
            let bell = Rect::new(clk.x - 32 - 6, cy - 15, 32, 30);
            let tray = Rect::new(bell.x - tray_w - 8, cy - 16, tray_w, 32);
            (clk, bell, tray)
        };

        let mut app_tray_rects = Vec::with_capacity(if safe { 0 } else { st.tray_icons.len() });
        let mut atx = tray_rect.x - 6;
        if !safe {
            for _ in &st.tray_icons {
                atx -= 30;
                app_tray_rects.push(Rect::new(atx, cy - 14, 28, 28));
                atx -= 2;
            }
        }
        let rec_rect = if !safe && st.recording {
            Some(Rect::new(atx - 96, cy - 14, 90, 28))
        } else {
            None
        };
        let fop_anchor_x = rec_rect.map(|r| r.x - 6).unwrap_or(atx);
        let fop_rect = if !st.file_ops.is_empty() {
            let (active_cnt, pct, _, _) = aggregate_file_ops(st);
            let lbl = if active_cnt > 1 {
                format!("{} · {}%", active_cnt, pct)
            } else {
                format!("{}%", pct)
            };
            let fw = (Canvas::measure_text_px(&lbl, 12) + 34).clamp(64, 112);
            Some(Rect::new(fop_anchor_x - fw, cy - 14, fw, 28))
        } else {
            None
        };

        // Position dock slots
        if let Some(dock_bar) = if eff_mode == PanelMode::TopOnly {
            top_bar
        } else {
            final_bottom
        } {
            let (area_x, area_w) = if eff_mode == PanelMode::TopAndBottom {
                (dock_bar.x + 14, (dock_bar.w - 28).max(40))
            } else {
                let left = left_anchor_right + 12;
                let right_cluster = fop_rect
                    .map(|r| r.x)
                    .or_else(|| rec_rect.map(|r| r.x))
                    .unwrap_or(atx);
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
            safe_badge_rect,
            ws_rects,
            ws_capsule,
            active_pill,
            rec_rect,
            fop_rect,
            clock_rect,
            tray_rect,
            app_tray_rects,
            bell_rect,
            dock_slots: slots,
        }
    }

    pub fn push_regions(&self, out: &mut Vec<ShellRegion>, floating: bool, safe_mode: bool) {
        let eff_float = floating && !safe_mode;
        let rad = if eff_float { 14 } else { 0 };
        let flags = if safe_mode {
            shell_region_flags::INPUT
        } else {
            shell_region_flags::GLASS
                | shell_region_flags::INPUT
                | if eff_float { shell_region_flags::SHADOW } else { 0 }
        };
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
        if let Some(fr) = self.fop_rect {
            if fr.contains(mx, my) {
                return PanelHit::FileOps;
            }
        }
        if self.clock_rect.contains(mx, my) {
            return PanelHit::Clock;
        }
        if self.tray_rect.contains(mx, my) {
            return PanelHit::Tray;
        }
        for (i, r) in self.app_tray_rects.iter().enumerate() {
            if r.contains(mx, my) {
                return PanelHit::AppTray(i);
            }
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

        // 0. Solid distraction-free panel surface in Safe Mode (`--syssafemode`, zero blur)
        if st.safe_mode {
            if let Some(b) = self.bottom_bar {
                canvas.fill_rect(b, Color::rgb(18, 24, 38).with_alpha(248));
                canvas.fill_rect(Rect::new(b.x, b.y, b.w, 1), Color::rgba(255, 255, 255, 28));
            }
        }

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

        // 2. Safe Mode Pill OR Virtual Workspaces ( (1) 2 3 4 )
        if let Some(sbr) = self.safe_badge_rect {
            let badge_txt = tr("recovery.safe_badge", "SAFE MODE");
            canvas.fill_rounded_rect(sbr, 12, Color::rgb(72, 42, 8).with_alpha(236));
            canvas.stroke_rounded_rect(sbr, 12, Color::rgb(245, 158, 11).with_alpha(180));
            let tw = Canvas::measure_text_px(&badge_txt, 12);
            canvas.draw_text_px(
                sbr.x + (sbr.w - tw) / 2,
                sbr.y + 7,
                &badge_txt,
                Color::rgb(253, 224, 71),
                12,
                sbr.w - 10,
            );
        } else if self.ws_capsule.w > 0 {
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
        let clk_txt = format_panel_clock(dt, st);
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

        // 5a. Live Asynchronous File Operations Progress Ring Capsule
        if let Some(fr) = self.fop_rect {
            let (active_cnt, pct, all_paused, all_done) = aggregate_file_ops(st);
            let ring_col = if all_done {
                theme.ok_green
            } else if all_paused {
                theme.warn_amber
            } else {
                theme.accent
            };
            let bg = if *hovered == PanelHit::FileOps {
                hov_bg
            } else {
                ring_col.with_alpha(if theme.is_light { 34 } else { 44 })
            };
            canvas.fill_rounded_rect(fr, 13, bg);
            canvas.stroke_rounded_rect(fr, 13, ring_col.with_alpha(115));

            // Pure-integer 24-point clockwise circular progress ring (zero floats)
            let cx = fr.x + 15;
            let cy = fr.y + fr.h / 2;
            let track_col = if theme.is_light {
                Color::rgba(0, 0, 0, 38)
            } else {
                Color::rgba(255, 255, 255, 42)
            };
            const RING24: [(i8, i8); 24] = [
                (0, -7), (2, -7), (4, -6), (5, -5), (6, -4), (7, -2),
                (7, 0), (7, 2), (6, 4), (5, 5), (4, 6), (2, 7),
                (0, 7), (-2, 7), (-4, 6), (-5, 5), (-6, 4), (-7, 2),
                (-7, 0), (-7, -2), (-6, -4), (-5, -5), (-4, -6), (-2, -7),
            ];
            let filled = (((pct as usize).saturating_mul(24) + 50) / 100).min(24);
            for (idx, &(dx, dy)) in RING24.iter().enumerate() {
                let col = if idx < filled { ring_col } else { track_col };
                canvas.fill_rect(Rect::new(cx + dx as i32 - 1, cy + dy as i32 - 1, 2, 2), col);
            }

            let lbl = if active_cnt > 1 {
                format!("{} · {}%", active_cnt, pct)
            } else {
                format!("{}%", pct)
            };
            canvas.draw_text_px(
                fr.x + 28,
                fr.y + 7,
                &lbl,
                theme.text_primary,
                12,
                (fr.w - 32).max(20),
            );
        }

        // 5b. Registered Ring 3 Application System Tray Icons
        for (i, atr) in self.app_tray_rects.iter().enumerate() {
            if *hovered == PanelHit::AppTray(i) {
                canvas.fill_rounded_rect(*atr, 9, hov_bg);
            }
            if let Some(ti) = st.tray_icons.get(i) {
                let fg = if theme.is_light { theme.text_primary } else { Color::rgb(235, 242, 255) };
                if !UiPainter::draw_named_icon(canvas, &ti.icon_name, atr.x + 5, atr.y + 5, 18, Some(fg), 255) {
                    draw_icon(canvas, theme, IconId::Bell, atr.x + 5, atr.y + 5, 18, 255);
                }
            }
        }

        // 6. System Tray Pill (Larger 18px reactive icons + compact 13px status text)
        let tray_act = open_menu == 3;
        canvas.fill_rounded_rect(
            self.tray_rect,
            15,
            if tray_act {
                theme.accent.with_alpha(52)
            } else if *hovered == PanelHit::Tray {
                hov_bg
            } else {
                pill_bg
            },
        );
        let icon_fg = if theme.is_light {
            theme.text_primary
        } else {
            Color::rgb(238, 244, 255)
        };
        let ty = self.tray_rect.y + (self.tray_rect.h - 18) / 2;
        let mut tx = self.tray_rect.x + 11;

        // Reactive Wi-Fi signal / Ethernet icon
        let net_name = if st.wifi_on {
            if st.wifi_signal_pct <= 33 {
                "wifi_low"
            } else if st.wifi_signal_pct <= 66 {
                "wifi_medium"
            } else {
                "wifi_high"
            }
        } else if st.eth_up {
            "network"
        } else {
            "wifi_off"
        };
        if !UiPainter::draw_named_icon(canvas, net_name, tx, ty, 18, Some(icon_fg), if st.wifi_on || st.eth_up { 255 } else { 150 }) {
            let fallback = if st.wifi_on { IconId::Wifi } else if st.eth_up { IconId::Network } else { IconId::WifiOff };
            draw_icon(canvas, theme, fallback, tx, ty, 18, 255);
        }
        tx += 23;

        // Bluetooth state icon
        draw_icon(
            canvas,
            theme,
            if st.bt_on { IconId::Bluetooth } else { IconId::BluetoothOff },
            tx,
            ty,
            18,
            if st.bt_on { 255 } else { 145 },
        );
        tx += 23;

        // Reactive Audio Output icon (Headphones when plugged/selected, else reactive Volume)
        if st.active_out_hp {
            let hp_alpha = if st.audio_muted || st.audio_vol == 0 { 135 } else { 255 };
            if !UiPainter::draw_named_icon(canvas, "headphones", tx, ty, 18, Some(icon_fg), hp_alpha) {
                draw_icon(canvas, theme, IconId::Headphones, tx, ty, 18, hp_alpha);
            }
            if st.audio_muted {
                canvas.fill_circle(tx + 15, ty + 14, 3, theme.danger_red);
            }
        } else {
            let vol_name = if st.audio_muted || st.audio_vol == 0 {
                "volume_mute"
            } else if st.audio_vol <= 33 {
                "volume_low"
            } else if st.audio_vol <= 66 {
                "volume_medium"
            } else {
                "volume_high"
            };
            if !UiPainter::draw_named_icon(canvas, vol_name, tx, ty, 18, Some(icon_fg), 255) {
                draw_icon(
                    canvas,
                    theme,
                    if st.audio_muted || st.audio_vol == 0 { IconId::AudioMuted } else { IconId::Audio },
                    tx,
                    ty,
                    18,
                    255,
                );
            }
        }
        tx += 24;

        // Reactive Microphone indicator (shows mic status + live green dot when capturing)
        if st.mic_active || st.mic_muted || st.mic_present {
            let mic_ic = if st.mic_muted { IconId::MicOff } else { IconId::Mic };
            let mic_col = if st.mic_muted {
                theme.danger_red
            } else if st.mic_active {
                theme.ok_green
            } else {
                icon_fg
            };
            let mic_name = if st.mic_muted { "mic_off" } else { "mic" };
            if !UiPainter::draw_named_icon(canvas, mic_name, tx, ty, 18, Some(mic_col), if st.mic_active || st.mic_muted { 255 } else { 195 }) {
                draw_icon(canvas, theme, mic_ic, tx, ty, 18, 255);
            }
            if st.mic_active && !st.mic_muted {
                canvas.fill_circle(tx + 15, ty + 3, 3, theme.ok_green);
            }
            tx += 23;
        }

        // Live Camera privacy indicator when camera is actively streaming
        if st.cam_active {
            if !UiPainter::draw_named_icon(canvas, "camera", tx, ty, 18, Some(theme.ok_green), 255) {
                draw_icon(canvas, theme, IconId::Camera, tx, ty, 18, 255);
            }
            canvas.fill_circle(tx + 15, ty + 3, 3, theme.danger_red);
            tx += 23;
        }

        // Live Location / GPS indicator inside Quick Settings capsule when Location Services is ON
        if st.location_on {
            let loc_col = if st.location_active {
                theme.ok_green
            } else {
                theme.accent
            };
            draw_outline_icon(canvas, IconId::Location, tx, ty, 18, loc_col, 255);
            if st.location_active {
                canvas.fill_circle(tx + 15, ty + 3, 3, theme.ok_green);
            }
            tx += 23;
        }

        // Dynamic vector Battery icon proportional to `bat_pct` + charging bolt!
        let by = self.tray_rect.y + (self.tray_rect.h - 12) / 2;
        let body = Rect::new(tx, by, 18, 12);
        canvas.stroke_rounded_rect(body, 3, icon_fg.with_alpha(225));
        canvas.fill_rect(Rect::new(body.right(), by + 3, 2, 6), icon_fg.with_alpha(210));
        let fill_max = 14;
        let fw = ((st.bat_pct.min(100) as i32 * fill_max + 50) / 100).max(if st.bat_pct > 0 { 2 } else { 0 });
        let fill_col = if st.bat_ac {
            Color::rgb(52, 211, 153)
        } else if st.bat_pct <= 20 {
            theme.danger_red
        } else if st.bat_pct <= 45 {
            theme.warn_amber
        } else {
            icon_fg
        };
        if fw > 0 {
            canvas.fill_rounded_rect(Rect::new(body.x + 2, body.y + 2, fw, 8), 1, fill_col);
        }
        if st.bat_ac {
            // Crisp mini lightning bolt centered inside the battery
            let bx = body.x + 9;
            canvas.fill_rect(Rect::new(bx, by + 2, 2, 4), Color::rgb(8, 22, 16));
            canvas.fill_rect(Rect::new(bx - 1, by + 5, 4, 2), Color::rgb(8, 22, 16));
            canvas.fill_rect(Rect::new(bx - 1, by + 7, 2, 3), Color::rgb(8, 22, 16));
        }
        tx += 24;

        let bat_txt = format_tray_text(st);
        if !bat_txt.is_empty() {
            canvas.draw_text_px(
                tx,
                self.tray_rect.y + (self.tray_rect.h - 13) / 2,
                &bat_txt,
                theme.text_primary,
                13,
                (self.tray_rect.right() - tx - 6).max(8),
            );
        }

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

/// Computes `(active_count, aggregate_pct, all_paused, all_done)` across live `file_ops`.
fn aggregate_file_ops(st: &ShellState) -> (usize, u8, bool, bool) {
    let mut active_cnt: usize = 0;
    let mut running_cnt: usize = 0;
    let mut sum_pct: u32 = 0;
    let mut total_bytes: u64 = 0;
    let mut done_bytes: u64 = 0;
    for j in &st.file_ops {
        if j.state == fop_state::RUNNING || j.state == fop_state::PAUSED {
            active_cnt += 1;
            if j.state == fop_state::RUNNING {
                running_cnt += 1;
            }
            sum_pct += j.pct as u32;
            total_bytes = total_bytes.saturating_add(j.total_bytes);
            done_bytes = done_bytes.saturating_add(j.done_bytes.min(j.total_bytes));
        }
    }
    if active_cnt == 0 {
        let all_ok = !st.file_ops.is_empty()
            && st.file_ops.iter().all(|j| j.state == fop_state::COMPLETED);
        return (0, 100, false, all_ok);
    }
    let pct = if total_bytes > 0 {
        ((done_bytes.saturating_mul(100)) / total_bytes).min(100) as u8
    } else {
        (sum_pct / (active_cnt as u32)).min(100) as u8
    };
    (active_cnt, pct, running_cnt == 0, false)
}

fn panel_clock_sample(st: &ShellState) -> String {
    let is_12h = st.time_fmt == "12h";
    let t = match (is_12h, st.clock_show_seconds) {
        (true, true) => "00:00:00 PM",
        (true, false) => "00:00 PM",
        (false, true) => "00:00:00",
        (false, false) => "00:00",
    };
    let d = match st.date_fmt.as_str() {
        "ymd" => "0000-00-00",
        "mdy" => "00/00/0000",
        _ => "00.00.0000",
    };
    format!("{}  -  {}", t, d)
}

fn format_panel_clock(dt: libartan::RtcDateTime, st: &ShellState) -> String {
    let time_s = if st.time_fmt == "12h" {
        let pm = dt.hour >= 12;
        let h12 = match dt.hour % 12 {
            0 => 12,
            h => h,
        };
        let ap = if pm { "PM" } else { "AM" };
        if st.clock_show_seconds {
            format!("{:02}:{:02}:{:02} {}", h12, dt.minute, dt.second, ap)
        } else {
            format!("{:02}:{:02} {}", h12, dt.minute, ap)
        }
    } else if st.clock_show_seconds {
        format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second)
    } else {
        format!("{:02}:{:02}", dt.hour, dt.minute)
    };
    let date_s = match st.date_fmt.as_str() {
        "ymd" => format!("{:04}-{:02}-{:02}", dt.year, dt.month, dt.day),
        "mdy" => format!("{:02}/{:02}/{:04}", dt.month, dt.day, dt.year),
        _ => format!("{:02}.{:02}.{:04}", dt.day, dt.month, dt.year),
    };
    format!("{}  -  {}", time_s, date_s)
}

fn format_tray_text(st: &ShellState) -> String {
    match (st.panel_show_bat_pct, st.panel_show_kbd) {
        (true, true) => format!("%{} {}", st.bat_pct, st.kbd_badge),
        (true, false) => format!("%{}", st.bat_pct),
        (false, true) => st.kbd_badge.clone(),
        (false, false) => String::new(),
    }
}

impl PanelLayout {
    pub fn sync_view_tree(&self, tree: &mut ViewTree) {
        tree.beginLayout();
        if let Some(r) = self.top_bar {
            tree.register(id::TOP_BAR, r);
        }
        if let Some(r) = self.bottom_bar {
            tree.register(id::BOTTOM_BAR, r);
        }
        tree.register(id::BRAND, self.brand_rect);
        tree.register(id::WS_CAPSULE, self.ws_capsule);
        tree.register(id::CLOCK, self.clock_rect);
        tree.register(id::TRAY, self.tray_rect);
        tree.register(id::BELL, self.bell_rect);
        if let Some(r) = self.fop_rect {
            tree.register(id::FILE_OPS_BTN, r);
        }
        for (i, slot) in self.dock_slots.iter().enumerate() {
            tree.register(id::dock_slot(i), slot.rect);
        }
    }
}
