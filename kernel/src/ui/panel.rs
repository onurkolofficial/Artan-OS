//! # Artan Vitre Configurable Panel Manager (`kernel/src/ui/panel.rs`)
//!
//! Manages desktop bars, workspace `WorkArea` calculation, quick-launch buttons,
//! dynamic open-window taskbar pills, system telemetry, and the live RTC clock across
//! three user-selectable panel modes:
//! 1. [`PanelMode::TopOnly`]      — Single `34px` top bar (`Sadece Ust`).
//! 2. [`PanelMode::BottomOnly`]   — Single `38px` bottom taskbar (`Sadece Alt`).
//! 3. [`PanelMode::TopAndBottom`] — `30px` top status bar + `38px` bottom dock/taskbar (`Ust ve Alt`).
//!
//! Persists the selected mode across reboots in `/Data/System/desktop.cfg`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU8, Ordering};

use crate::drivers::rtc;
use crate::framebuffer::RgbColor;
use crate::fs;
use crate::memory::pmm;
use crate::serial_println;
use crate::ui::compositor::{Compositor, UI_CHAR_W};
use crate::ui::effects::{self, GlassStyle};
use crate::ui::image::ImageBuffer;
use crate::ui::lifecycle::{AppState, BuiltinAppKind, WindowId};
use crate::ui::theme::{Rect, VitreTheme};

/// Persistent desktop layout configuration path on the writable SATA VFS subtree.
pub const DESKTOP_CFG_PATH: &str = "/Data/System/desktop.cfg";

/// Height of the single top panel in `PanelMode::TopOnly`.
pub const TOP_ONLY_BAR_H: i32 = 34;

/// Height of the top status bar in `PanelMode::TopAndBottom`.
pub const DUAL_TOP_BAR_H: i32 = 30;

/// Height of the bottom taskbar in `PanelMode::BottomOnly` and `PanelMode::TopAndBottom`.
pub const BOTTOM_BAR_H: i32 = 38;

/// Atomic mirror of the currently active [`PanelMode`] (`0 = TopOnly`, `1 = BottomOnly`, `2 = TopAndBottom`)
/// so shell commands can query the active mode lock-free.
static ACTIVE_PANEL_MODE: AtomicU8 = AtomicU8::new(0);

/// Selectable desktop panel arrangement modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelMode {
    /// Single top panel containing brand button, quick-launch, window list, and RTC clock.
    TopOnly = 0,
    /// Single bottom taskbar containing brand button, quick-launch, window list, and RTC clock.
    BottomOnly = 1,
    /// Dual-bar layout: top status/clock bar + bottom app launcher & open-window taskbar.
    TopAndBottom = 2,
}

impl PanelMode {
    /// Parses configuration keys or shell arguments (`top`/`ust`, `bottom`/`alt`, `both`/`ikisi`).
    pub fn from_name(raw: &str) -> Option<Self> {
        let s = raw.trim();
        if s.eq_ignore_ascii_case("top")
            || s.eq_ignore_ascii_case("ust")
            || s.eq_ignore_ascii_case("top_only")
            || s == "1"
        {
            Some(Self::TopOnly)
        } else if s.eq_ignore_ascii_case("bottom")
            || s.eq_ignore_ascii_case("alt")
            || s.eq_ignore_ascii_case("bottom_only")
            || s == "2"
        {
            Some(Self::BottomOnly)
        } else if s.eq_ignore_ascii_case("both")
            || s.eq_ignore_ascii_case("ikisi")
            || s.eq_ignore_ascii_case("ust+alt")
            || s.eq_ignore_ascii_case("top+bottom")
            || s.eq_ignore_ascii_case("dual")
            || s == "3"
        {
            Some(Self::TopAndBottom)
        } else {
            None
        }
    }

    /// Canonical value written to `/Data/System/desktop.cfg`.
    pub const fn as_cfg_str(&self) -> &'static str {
        match self {
            Self::TopOnly => "top",
            Self::BottomOnly => "bottom",
            Self::TopAndBottom => "both",
        }
    }

    /// Human-readable Turkish label for UI & shell feedback.
    pub const fn label_tr(&self) -> &'static str {
        match self {
            Self::TopOnly => "Sadece Ust",
            Self::BottomOnly => "Sadece Alt",
            Self::TopAndBottom => "Ust ve Alt",
        }
    }

    /// Compact clickable indicator badge shown in the system tray.
    pub const fn short_badge(&self) -> &'static str {
        match self {
            Self::TopOnly => "P:Ust",
            Self::BottomOnly => "P:Alt",
            Self::TopAndBottom => "P:Ust+Alt",
        }
    }

    /// Cycles to the next panel layout (`TopOnly -> BottomOnly -> TopAndBottom -> TopOnly`).
    pub const fn next(&self) -> Self {
        match self {
            Self::TopOnly => Self::BottomOnly,
            Self::BottomOnly => Self::TopAndBottom,
            Self::TopAndBottom => Self::TopOnly,
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::BottomOnly,
            2 => Self::TopAndBottom,
            _ => Self::TopOnly,
        }
    }
}

/// Returns the currently active [`PanelMode`].
pub fn current_mode() -> PanelMode {
    PanelMode::from_u8(ACTIVE_PANEL_MODE.load(Ordering::Relaxed))
}

/// Persists `mode` into `/Data/System/desktop.cfg` (preserving any other key-value lines).
pub fn persist_panel_mode(mode: PanelMode) -> bool {
    let mut kept_lines: Vec<String> = Vec::new();
    if let Ok(existing) = fs::read_file(DESKTOP_CFG_PATH) {
        if let Ok(txt) = core::str::from_utf8(&existing) {
            for line in txt.lines() {
                let t = line.trim();
                if !t.is_empty() && !t.starts_with("panel_mode=") {
                    kept_lines.push(String::from(t));
                }
            }
        }
    }
    kept_lines.push(format!("panel_mode={}", mode.as_cfg_str()));

    let mut out = String::new();
    for l in kept_lines {
        out.push_str(&l);
        out.push('\n');
    }
    fs::write_file(DESKTOP_CFG_PATH, out.as_bytes()).is_ok()
}

/// Loads `panel_mode=` from `/Data/System/desktop.cfg` (falling back to `/System/ui/Themes/vitre.cfg` or `TopOnly`).
pub fn load_panel_mode() -> PanelMode {
    for path in [DESKTOP_CFG_PATH, "/System/ui/Themes/vitre.cfg"] {
        if let Ok(bytes) = fs::read_file(path) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                for line in txt.lines() {
                    if let Some(val) = line.trim().strip_prefix("panel_mode=") {
                        if let Some(mode) = PanelMode::from_name(val) {
                            return mode;
                        }
                    }
                }
            }
        }
    }
    PanelMode::TopOnly
}

/// Lightweight window summary supplied by `WindowManager` for taskbar rendering and hit-testing.
#[derive(Clone)]
pub struct PanelWindowEntry {
    pub id: WindowId,
    pub title: String,
    pub is_focused: bool,
    pub is_minimized: bool,
    pub app_state: AppState,
}

/// Result of clicking on an active desktop panel region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelHit {
    /// Click did not land on any panel bar.
    Outside,
    /// Click landed on panel background (consumed so windows underneath are not clicked).
    PanelBackground,
    /// Clicked the Artan brand button (reserved for Start Menu in Phase 7C; currently cycles focus or spawns Terminal if empty).
    BrandButton,
    /// Clicked one of the quick-launch app buttons (`+T`, `+D`, `+S`).
    QuickLaunch(BuiltinAppKind),
    /// Clicked a running/minimized window's taskbar pill.
    WindowPill(WindowId),
    /// Clicked the `[P:Ust]` / `[P:Alt]` / `[P:Ust+Alt]` layout switcher badge.
    CycleMode,
}

/// Precomputed interactive button rectangles for the current frame/screen size.
struct ComputedPanelLayout {
    top_bar: Option<Rect>,
    bottom_bar: Option<Rect>,
    brand_rect: Rect,
    quick_launches: [(Rect, BuiltinAppKind, &'static str); 3],
    task_pills: Vec<(Rect, usize)>,
    mode_btn: Rect,
    clock_rect: Rect,
    clock_str: String,
    telemetry_pos: Option<(i32, i32, String)>,
}

/// Manages panel mode state, usable `WorkArea` bounds, hit-testing, and frosted-glass rendering.
pub struct PanelManager {
    mode: PanelMode,
}

impl PanelManager {
    /// Initializes `PanelManager` from `/Data/System/desktop.cfg` (defaulting to `PanelMode::TopOnly`).
    pub fn new() -> Self {
        let mode = load_panel_mode();
        ACTIVE_PANEL_MODE.store(mode as u8, Ordering::Relaxed);
        serial_println!(
            "[PANEL] Initialized layout mode='{}' ({}).",
            mode.as_cfg_str(),
            mode.label_tr()
        );
        Self { mode }
    }

    /// Returns the active [`PanelMode`].
    #[inline]
    pub fn mode(&self) -> PanelMode {
        self.mode
    }

    /// Updates the active [`PanelMode`] and persists it to `/Data/System/desktop.cfg`.
    pub fn set_mode(&mut self, mode: PanelMode) {
        self.mode = mode;
        ACTIVE_PANEL_MODE.store(mode as u8, Ordering::Relaxed);
        let saved = persist_panel_mode(mode);
        serial_println!(
            "[PANEL] Switched layout -> '{}' ({}, persisted={}).",
            mode.as_cfg_str(),
            mode.label_tr(),
            saved
        );
    }

    /// Returns the usable desktop `WorkArea` excluding active top and/or bottom panels.
    pub fn work_area(&self, screen_w: i32, screen_h: i32) -> Rect {
        match self.mode {
            PanelMode::TopOnly => Rect::new(
                0,
                TOP_ONLY_BAR_H,
                screen_w,
                (screen_h - TOP_ONLY_BAR_H).max(160),
            ),
            PanelMode::BottomOnly => Rect::new(
                0,
                0,
                screen_w,
                (screen_h - BOTTOM_BAR_H).max(160),
            ),
            PanelMode::TopAndBottom => Rect::new(
                0,
                DUAL_TOP_BAR_H,
                screen_w,
                (screen_h - DUAL_TOP_BAR_H - BOTTOM_BAR_H).max(160),
            ),
        }
    }

    /// Computes exact geometry for all interactive panel controls so rendering and hit-testing match 1:1.
    fn compute_layout(
        &self,
        screen_w: i32,
        screen_h: i32,
        windows: &[PanelWindowEntry],
    ) -> ComputedPanelLayout {
        let dt = rtc::now_local();
        let clock_str = format!(
            "{} {:02}.{:02}.{:04}  {:02}:{:02}:{:02}",
            rtc::weekday_short_tr(dt.weekday),
            dt.day,
            dt.month,
            dt.year,
            dt.hour,
            dt.minute,
            dt.second
        );
        let clock_w = (clock_str.len() as i32) * UI_CHAR_W + 20;

        let badge_txt = self.mode.short_badge();
        let mode_w = (badge_txt.len() as i32) * UI_CHAR_W + 16;

        let p = pmm::stats();
        let free_mib = (p.free_frames * 4096) / (1024 * 1024);
        let fx = effects::config();
        let stat_str = format!("Blur:{}px | RAM:{}MiB", fx.blur_radius, free_mib);
        let stat_w = (stat_str.len() as i32) * UI_CHAR_W;

        match self.mode {
            PanelMode::TopOnly => {
                let bar_y = 0;
                let bar_h = TOP_ONLY_BAR_H;
                let pad_y = bar_y + 5;
                let ctl_h = bar_h - 10;

                let clock_x = (screen_w - clock_w - 8).max(520);
                let clock_rect = Rect::new(clock_x, pad_y, clock_w, ctl_h);

                let mode_x = clock_x - mode_w - 6;
                let mode_btn = Rect::new(mode_x, pad_y, mode_w, ctl_h);

                let stat_x = mode_x - stat_w - 12;
                let telemetry_pos = if stat_x >= 460 {
                    Some((stat_x, bar_y + 9, stat_str))
                } else {
                    None
                };
                let tray_left = if stat_x >= 460 { stat_x - 10 } else { mode_x - 8 };

                let brand_rect = Rect::new(8, bar_y + 4, 150, bar_h - 8);
                let quick_launches = [
                    (Rect::new(164, pad_y, 34, ctl_h), BuiltinAppKind::Terminal, "+T"),
                    (Rect::new(202, pad_y, 34, ctl_h), BuiltinAppKind::FileExplorer, "+D"),
                    (Rect::new(240, pad_y, 34, ctl_h), BuiltinAppKind::SystemMonitor, "+S"),
                ];

                let pills_start_x = 282;
                let task_pills = layout_task_pills(
                    pills_start_x,
                    (tray_left - pills_start_x).max(0),
                    pad_y,
                    ctl_h,
                    windows.len(),
                    156,
                );

                ComputedPanelLayout {
                    top_bar: Some(Rect::new(0, 0, screen_w, bar_h)),
                    bottom_bar: None,
                    brand_rect,
                    quick_launches,
                    task_pills,
                    mode_btn,
                    clock_rect,
                    clock_str,
                    telemetry_pos,
                }
            }
            PanelMode::BottomOnly => {
                let bar_h = BOTTOM_BAR_H;
                let bar_y = screen_h - bar_h;
                let pad_y = bar_y + 6;
                let ctl_h = bar_h - 12;

                let clock_x = (screen_w - clock_w - 8).max(520);
                let clock_rect = Rect::new(clock_x, pad_y, clock_w, ctl_h);

                let mode_x = clock_x - mode_w - 6;
                let mode_btn = Rect::new(mode_x, pad_y, mode_w, ctl_h);

                let stat_x = mode_x - stat_w - 12;
                let telemetry_pos = if stat_x >= 460 {
                    Some((stat_x, bar_y + 11, stat_str))
                } else {
                    None
                };
                let tray_left = if stat_x >= 460 { stat_x - 10 } else { mode_x - 8 };

                let brand_rect = Rect::new(8, bar_y + 5, 150, bar_h - 10);
                let quick_launches = [
                    (Rect::new(164, pad_y, 34, ctl_h), BuiltinAppKind::Terminal, "+T"),
                    (Rect::new(202, pad_y, 34, ctl_h), BuiltinAppKind::FileExplorer, "+D"),
                    (Rect::new(240, pad_y, 34, ctl_h), BuiltinAppKind::SystemMonitor, "+S"),
                ];

                let pills_start_x = 282;
                let task_pills = layout_task_pills(
                    pills_start_x,
                    (tray_left - pills_start_x).max(0),
                    pad_y,
                    ctl_h,
                    windows.len(),
                    156,
                );

                ComputedPanelLayout {
                    top_bar: None,
                    bottom_bar: Some(Rect::new(0, bar_y, screen_w, bar_h)),
                    brand_rect,
                    quick_launches,
                    task_pills,
                    mode_btn,
                    clock_rect,
                    clock_str,
                    telemetry_pos,
                }
            }
            PanelMode::TopAndBottom => {
                // Top status bar (`30px`) holds Brand, Active App Title, Telemetry, Mode Switcher, and Clock.
                let top_h = DUAL_TOP_BAR_H;
                let top_pad_y = 4;
                let top_ctl_h = top_h - 8;

                let clock_x = (screen_w - clock_w - 8).max(520);
                let clock_rect = Rect::new(clock_x, top_pad_y, clock_w, top_ctl_h);

                let mode_x = clock_x - mode_w - 6;
                let mode_btn = Rect::new(mode_x, top_pad_y, mode_w, top_ctl_h);

                let stat_x = mode_x - stat_w - 12;
                let telemetry_pos = if stat_x >= 430 {
                    Some((stat_x, 7, stat_str))
                } else {
                    None
                };

                let brand_rect = Rect::new(8, 3, 150, top_h - 6);

                // Bottom taskbar (`38px`) holds full-label Quick-Launch buttons + spacious Open Window pills!
                let bot_h = BOTTOM_BAR_H;
                let bot_y = screen_h - bot_h;
                let bot_pad_y = bot_y + 6;
                let bot_ctl_h = bot_h - 12;

                let quick_launches = [
                    (
                        Rect::new(10, bot_pad_y, 96, bot_ctl_h),
                        BuiltinAppKind::Terminal,
                        "+Terminal",
                    ),
                    (
                        Rect::new(112, bot_pad_y, 96, bot_ctl_h),
                        BuiltinAppKind::FileExplorer,
                        "+Dosyalar",
                    ),
                    (
                        Rect::new(214, bot_pad_y, 88, bot_ctl_h),
                        BuiltinAppKind::SystemMonitor,
                        "+Sistem",
                    ),
                ];

                let pills_start_x = 318;
                let task_pills = layout_task_pills(
                    pills_start_x,
                    (screen_w - 12 - pills_start_x).max(0),
                    bot_pad_y,
                    bot_ctl_h,
                    windows.len(),
                    160,
                );

                ComputedPanelLayout {
                    top_bar: Some(Rect::new(0, 0, screen_w, top_h)),
                    bottom_bar: Some(Rect::new(0, bot_y, screen_w, bot_h)),
                    brand_rect,
                    quick_launches,
                    task_pills,
                    mode_btn,
                    clock_rect,
                    clock_str,
                    telemetry_pos,
                }
            }
        }
    }

    /// Hit-tests `(mx, my)` against all active panel bars and controls.
    pub fn hit_test(
        &self,
        mx: i32,
        my: i32,
        screen_w: i32,
        screen_h: i32,
        windows: &[PanelWindowEntry],
    ) -> PanelHit {
        let layout = self.compute_layout(screen_w, screen_h, windows);

        let in_top = layout.top_bar.is_some_and(|r| r.contains(mx, my));
        let in_bot = layout.bottom_bar.is_some_and(|r| r.contains(mx, my));
        if !in_top && !in_bot {
            return PanelHit::Outside;
        }

        if layout.brand_rect.contains(mx, my) {
            return PanelHit::BrandButton;
        }
        if layout.mode_btn.contains(mx, my) {
            return PanelHit::CycleMode;
        }
        for &(rect, kind, _) in &layout.quick_launches {
            if rect.contains(mx, my) {
                return PanelHit::QuickLaunch(kind);
            }
        }
        for &(rect, idx) in &layout.task_pills {
            if rect.contains(mx, my) {
                if let Some(entry) = windows.get(idx) {
                    return PanelHit::WindowPill(entry.id);
                }
            }
        }

        PanelHit::PanelBackground
    }

    /// Returns `(WindowId, Rect)` for every visible taskbar pill (used by minimize/unminimize animations).
    pub fn all_pill_rects(
        &self,
        screen_w: i32,
        screen_h: i32,
        windows: &[PanelWindowEntry],
    ) -> Vec<(WindowId, Rect)> {
        let layout = self.compute_layout(screen_w, screen_h, windows);
        let mut out = Vec::with_capacity(layout.task_pills.len());
        for &(rect, idx) in &layout.task_pills {
            if let Some(w) = windows.get(idx) {
                out.push((w.id, rect));
            }
        }
        out
    }

    /// Renders active top and/or bottom frosted-glass panels onto `comp`.
    pub fn render(
        &self,
        comp: &mut Compositor,
        theme: &VitreTheme,
        brand_icon: Option<&ImageBuffer>,
        windows: &[PanelWindowEntry],
        start_menu_open: bool,
    ) {
        let sw = comp.width();
        let sh = comp.height();
        let layout = self.compute_layout(sw, sh, windows);
        let bar_glass =
            GlassStyle::panel_bar(theme.panel_tint, theme.border_inactive, theme.is_light());

        // 1. Draw translucent frosted-glass panel bar background(s).
        if let Some(top) = layout.top_bar {
            comp.draw_glass_surface(top.x, top.y, top.w, top.h, bar_glass);
        }
        if let Some(bot) = layout.bottom_bar {
            comp.draw_glass_surface(bot.x, bot.y, bot.w, bot.h, bar_glass);
        }

        // 2. Render Artan Vitre Start button (`artan-icon.png` + label).
        let br = layout.brand_rect;
        comp.fill_rounded_rect_alpha(
            br.x,
            br.y,
            br.w,
            br.h,
            6,
            theme.accent,
            if start_menu_open { 250 } else { 228 },
        );
        if start_menu_open {
            comp.stroke_rect(br.x, br.y, br.w, br.h, RgbColor::new(255, 255, 255));
        }
        let brand_txt_x = if let Some(icon) = brand_icon {
            let iy = br.y + (br.h - icon.height as i32) / 2;
            comp.blit_image(icon, br.x + 6, iy, 255);
            br.x + 30
        } else {
            br.x + 12
        };
        let brand_txt_y = br.y + (br.h - 16) / 2;
        comp.draw_text_clipped(
            brand_txt_x,
            brand_txt_y,
            "ARTAN VITRE",
            RgbColor::new(255, 255, 255),
            br.right() - brand_txt_x - 6,
        );

        // 3. In `TopAndBottom` mode, display active foreground window title & lifecycle state on Top Bar,
        //    plus a subtle separator line on Bottom Bar between launchers and running windows.
        if self.mode == PanelMode::TopAndBottom {
            let active_summary = if let Some(focused) = windows.iter().find(|w| w.is_focused) {
                format!("{}  [{}]", focused.title, focused.app_state.as_str())
            } else if windows.is_empty() {
                String::from("Masaustu  [Odakli - Pencere yok]")
            } else if windows.iter().all(|w| w.is_minimized) {
                String::from("Masaustu  [Odakli - Simge durumunda]")
            } else {
                String::from("Masaustu  [Odakli]")
            };
            let max_title_w = layout
                .telemetry_pos
                .as_ref()
                .map_or(layout.mode_btn.x, |(sx, _, _)| *sx)
                - (br.right() + 20);
            if max_title_w > 48 {
                comp.draw_text_clipped(
                    br.right() + 12,
                    7,
                    &active_summary,
                    theme.text_primary,
                    max_title_w,
                );
            }
            if let Some(bot) = layout.bottom_bar {
                comp.fill_rect_alpha(309, bot.y + 7, 1, bot.h - 14, theme.border_inactive, 190);
            }
        }

        // 4. Render Quick-Launch buttons (`+T`, `+D`, `+S` or `+Terminal`, `+Dosyalar`, `+Sistem`).
        for &(qrect, _, label) in &layout.quick_launches {
            comp.fill_rounded_rect_alpha(
                qrect.x,
                qrect.y,
                qrect.w,
                qrect.h,
                5,
                theme.surface_alt,
                216,
            );
            comp.stroke_rect(qrect.x, qrect.y, qrect.w, qrect.h, theme.border_inactive);
            let tw = (label.len() as i32) * UI_CHAR_W;
            let tx = qrect.x + ((qrect.w - tw) / 2).max(4);
            let ty = qrect.y + (qrect.h - 16) / 2;
            comp.draw_text_clipped(tx, ty, label, theme.dir_cyan, qrect.w - 6);
        }

        // 5. Render dynamic open-window taskbar pills.
        for &(prect, idx) in &layout.task_pills {
            let Some(win) = windows.get(idx) else {
                continue;
            };
            let (bg, alpha, fg) = if win.is_focused {
                (theme.accent, 232, RgbColor::new(255, 255, 255))
            } else if win.is_minimized {
                (theme.surface_recessed, 175, theme.text_muted)
            } else {
                (theme.surface_alt, 208, theme.text_primary)
            };

            comp.fill_rounded_rect_alpha(prect.x, prect.y, prect.w, prect.h, 5, bg, alpha);
            if !win.is_focused {
                comp.stroke_rect(prect.x, prect.y, prect.w, prect.h, theme.border_inactive);
            }

            if win.is_focused {
                comp.fill_rect(
                    prect.x + 8,
                    prect.bottom() - 2,
                    (prect.w - 16).max(8),
                    2,
                    RgbColor::new(255, 255, 255),
                );
            } else if win.is_minimized {
                comp.fill_rect(
                    prect.x + prect.w / 2 - 8,
                    prect.bottom() - 2,
                    16,
                    2,
                    theme.warn_amber,
                );
            }

            let label = if win.is_minimized {
                format!("- {}", win.title)
            } else {
                win.title.clone()
            };
            let ty = prect.y + (prect.h - 16) / 2;
            comp.draw_text_clipped(prect.x + 8, ty, &label, fg, prect.w - 14);
        }

        // 6. Render telemetry text, Panel Mode toggle pill, and RTC Date/Clock badge.
        if let Some((sx, sy, ref stxt)) = layout.telemetry_pos {
            comp.draw_text_clipped(
                sx,
                sy,
                stxt,
                theme.text_muted,
                (stxt.len() as i32) * UI_CHAR_W + 6,
            );
        }

        let mr = layout.mode_btn;
        comp.fill_rounded_rect_alpha(mr.x, mr.y, mr.w, mr.h, 5, theme.surface_alt, 218);
        comp.stroke_rect(mr.x, mr.y, mr.w, mr.h, theme.border_inactive);
        comp.draw_text_clipped(
            mr.x + 8,
            mr.y + (mr.h - 16) / 2,
            self.mode.short_badge(),
            theme.ok_green,
            mr.w - 10,
        );

        let cr = layout.clock_rect;
        comp.fill_rounded_rect_alpha(cr.x, cr.y, cr.w, cr.h, 5, theme.surface_alt, 222);
        comp.stroke_rect(cr.x, cr.y, cr.w, cr.h, theme.border_inactive);
        comp.draw_text_clipped(
            cr.x + 10,
            cr.y + (cr.h - 16) / 2,
            &layout.clock_str,
            theme.text_primary,
            cr.w - 14,
        );
    }
}

/// Distributes `count` window pills evenly across `[start_x, start_x + avail_w)`.
fn layout_task_pills(
    start_x: i32,
    avail_w: i32,
    y: i32,
    h: i32,
    count: usize,
    max_pill_w: i32,
) -> Vec<(Rect, usize)> {
    let mut out = Vec::new();
    if count == 0 || avail_w < 54 {
        return out;
    }

    let gap = 6;
    let max_fit = ((avail_w + gap) / (54 + gap)).max(1) as usize;
    let vis_count = count.min(max_fit);
    let raw_w = (avail_w - ((vis_count as i32 - 1) * gap)) / (vis_count as i32);
    let pill_w = raw_w.clamp(54, max_pill_w);

    let mut cx = start_x;
    for idx in 0..vis_count {
        out.push((Rect::new(cx, y, pill_w, h), idx));
        cx += pill_w + gap;
    }
    out
}
