//! # Clock Categorized Sidebar Settings View (`src/views/settings_view.rs`)
//!
//! Unified Artan OS 2-column frosted Settings layout matching Notepad, Terminal,
//! File Manager, System Monitor, and Camera.

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_option_row, draw_outline_icon, draw_section_header,
    draw_segmented_control, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, draw_toggle, ButtonVariant, Canvas, Color, IconId, NumberInput,
    PointerEvent, Rect, ScrollState, SegmentedControl, SidebarStyle, Theme, UiState, WidgetId,
    NUMBER_INPUT_HEIGHT, SIDEBAR_ITEM_HEIGHT,
};

use crate::id;
use crate::models::clock_model::{ChimeTone, ClockPrefs, ClockSettingsCat};

const CARD_HDR_H: i32 = 58;
const ROW_H: i32 = 48;
const TOG_H: i32 = 44;
const GAP: i32 = 8;

struct LayoutRects {
    sidebar: Rect,
    back_rect: Rect,
    cat_display: Rect,
    cat_alerts: Rect,
    cat_shortcuts: Rect,
    content_card: Rect,
    hdr_rect: Rect,
    reset_rect: Rect,
    viewport: Rect,
    sb_track: Rect,
    content_w: i32,
}

fn compute_layout(area: Rect) -> LayoutRects {
    let sb_w = (area.w / 3).clamp(156, 206);
    let sidebar = Rect::new(area.x, area.y, sb_w, area.h);
    let item_x = sidebar.x + 10;
    let item_w = (sidebar.w - 20).max(60);
    let back_rect = Rect::new(item_x, sidebar.y + 10, item_w, 32);
    let cat_display = Rect::new(item_x, sidebar.y + 82, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_alerts = Rect::new(item_x, cat_display.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_shortcuts = Rect::new(item_x, cat_alerts.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);

    let cx = sidebar.right() + 12;
    let content_card = Rect::new(cx, area.y, (area.right() - cx).max(180), area.h);
    let reset_w = 128.min((content_card.w / 3).max(94));
    let reset_rect = Rect::new(
        content_card.right() - reset_w - 14,
        content_card.y + 14,
        reset_w,
        30,
    );
    let hdr_rect = Rect::new(
        content_card.x + 16,
        content_card.y + 10,
        (reset_rect.x - content_card.x - 24).max(60),
        42,
    );
    let viewport = Rect::new(
        content_card.x + 1,
        content_card.y + CARD_HDR_H + 1,
        (content_card.w - 2).max(80),
        (content_card.h - CARD_HDR_H - 2).max(40),
    );
    let sb_track = Rect::new(
        viewport.right() - 9,
        viewport.y + 6,
        6,
        (viewport.h - 12).max(16),
    );
    let content_w = (viewport.w - 30).max(160);

    LayoutRects {
        sidebar,
        back_rect,
        cat_display,
        cat_alerts,
        cat_shortcuts,
        content_card,
        hdr_rect,
        reset_rect,
        viewport,
        sb_track,
        content_w,
    }
}

fn category_content_h(cat: ClockSettingsCat) -> i32 {
    match cat {
        ClockSettingsCat::Display => 10 + (ROW_H + GAP) * 2 + (TOG_H + GAP) * 3 + 14,
        ClockSettingsCat::Alerts => 10 + (ROW_H + GAP) * 4 + (TOG_H + GAP) * 2 + 14,
        ClockSettingsCat::Shortcuts => 10 + (5 * 32 + 14) + GAP + 38 + 14,
    }
}

fn trailing_rect(row: Rect, w: i32, h: i32) -> Rect {
    let actual_w = w.min((row.w * 58 / 100).max(108));
    Rect::new(
        row.right() - actual_w - 10,
        row.y + (row.h - h) / 2,
        actual_w,
        h,
    )
}

fn interact_segmented(
    ui: &mut UiState,
    id_base: WidgetId,
    rect: Rect,
    count: usize,
    ev: PointerEvent,
) -> Option<usize> {
    for i in 0..count {
        let item_r = SegmentedControl::item_rect(rect, count, i);
        if ui.interact(id_base + i as WidgetId, item_r, ev) {
            return Some(i);
        }
    }
    None
}

fn draw_sidebar_back_pill(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: WidgetId,
    rect: Rect,
    label: &str,
) {
    let hov = ui.is_hovered(wid);
    let act = ui.is_active(wid);
    let bg = if act {
        theme.accent.with_alpha(54)
    } else if hov {
        theme.accent.with_alpha(34)
    } else if theme.is_light {
        Color::rgba(0, 0, 0, 10)
    } else {
        Color::rgba(255, 255, 255, 14)
    };
    let rim = if hov || act {
        theme.accent.with_alpha(135)
    } else if theme.is_light {
        theme.border.with_alpha(64)
    } else {
        Color::rgba(255, 255, 255, 22)
    };
    canvas.fill_rounded_rect(rect, 9, bg);
    canvas.stroke_rounded_rect(rect, 9, rim);
    let fg = if hov || act {
        theme.accent
    } else {
        theme.text_primary
    };
    draw_outline_icon(
        canvas,
        IconId::ChevronLeft,
        rect.x + 10,
        rect.y + (rect.h - 16) / 2,
        16,
        fg,
        255,
    );
    canvas.draw_text_px(
        rect.x + 30,
        rect.y + (rect.h - 14) / 2,
        label,
        fg,
        14,
        (rect.w - 38).max(16),
    );
}

pub fn commit_numbers(
    prefs: &mut ClockPrefs,
    num_timer_mins: &mut NumberInput,
    num_alarm_step: &mut NumberInput,
) -> bool {
    let mut changed = false;
    if num_timer_mins.commit() {
        prefs.default_timer_mins = num_timer_mins.value.clamp(1, 120);
        changed = true;
    }
    if num_alarm_step.commit() {
        prefs.alarm_min_step = num_alarm_step.value.clamp(1, 15);
        changed = true;
    }
    changed
}

/// Returns `(consumed, prefs_changed)`.
pub fn handle_settings_key(
    prefs: &mut ClockPrefs,
    cat: ClockSettingsCat,
    num_timer_mins: &mut NumberInput,
    num_alarm_step: &mut NumberInput,
    ch: char,
) -> (bool, bool) {
    if cat == ClockSettingsCat::Alerts {
        if num_timer_mins.focused {
            let (c, v) = num_timer_mins.handle_key(ch);
            if c {
                if let Some(m) = v {
                    prefs.default_timer_mins = m.clamp(1, 120);
                    return (true, true);
                }
                return (true, false);
            }
        }
        if num_alarm_step.focused {
            let (c, v) = num_alarm_step.handle_key(ch);
            if c {
                if let Some(s) = v {
                    prefs.alarm_min_step = s.clamp(1, 15);
                    return (true, true);
                }
                return (true, false);
            }
        }
    }
    (false, false)
}

/// Returns `(dirty, prefs_changed)`.
#[allow(clippy::too_many_arguments)]
pub fn scroll_settings_wheel(
    area: Rect,
    cat: ClockSettingsCat,
    prefs: &mut ClockPrefs,
    num_timer_mins: &mut NumberInput,
    num_alarm_step: &mut NumberInput,
    scroll: &mut ScrollState,
    mx: i32,
    my: i32,
    delta_y: i32,
) -> (bool, bool) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    if l.viewport.contains(mx, my) && cat == ClockSettingsCat::Alerts {
        let sy = scroll.offset;
        let x0 = l.viewport.x + 12;
        let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);
        let r_tm = trailing_rect(row_at(10, ROW_H), 144, NUMBER_INPUT_HEIGHT);
        if let Some(m) = num_timer_mins.scroll_wheel(r_tm, mx, my, delta_y) {
            prefs.default_timer_mins = m.clamp(1, 120);
            return (true, true);
        }
        let r_st = trailing_rect(row_at(10 + ROW_H + GAP, ROW_H), 144, NUMBER_INPUT_HEIGHT);
        if let Some(s) = num_alarm_step.scroll_wheel(r_st, mx, my, delta_y) {
            prefs.alarm_min_step = s.clamp(1, 15);
            return (true, true);
        }
    }

    (scroll.scroll_wheel(delta_y, 38), false)
}

pub struct ClockSettingsPointerOut {
    pub dirty: bool,
    pub over_ibeam: bool,
    pub close_settings: bool,
    pub prefs_changed: bool,
    pub tray_changed: bool,
    pub test_chime: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn handle_settings_pointer(
    area: Rect,
    ui: &mut UiState,
    prefs: &mut ClockPrefs,
    cat: &mut ClockSettingsCat,
    num_timer_mins: &mut NumberInput,
    num_alarm_step: &mut NumberInput,
    scroll: &mut ScrollState,
    ev: PointerEvent,
) -> ClockSettingsPointerOut {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(*cat), l.viewport.h);

    let mut out = ClockSettingsPointerOut {
        dirty: false,
        over_ibeam: false,
        close_settings: false,
        prefs_changed: false,
        tray_changed: false,
        test_chime: false,
    };

    if ui.interact(id::SET_BACK, l.back_rect, ev) {
        out.prefs_changed |= commit_numbers(prefs, num_timer_mins, num_alarm_step);
        out.dirty = true;
        out.close_settings = true;
        return out;
    }

    for (cid, rect, target) in [
        (id::SET_CAT_DISPLAY, l.cat_display, ClockSettingsCat::Display),
        (id::SET_CAT_ALERTS, l.cat_alerts, ClockSettingsCat::Alerts),
        (
            id::SET_CAT_SHORTCUTS,
            l.cat_shortcuts,
            ClockSettingsCat::Shortcuts,
        ),
    ] {
        if ui.interact(cid, rect, ev) {
            out.prefs_changed |= commit_numbers(prefs, num_timer_mins, num_alarm_step);
            if *cat != target {
                *cat = target;
                scroll.offset = 0;
            }
            out.dirty = true;
            return out;
        }
    }

    if ui.interact(id::SET_RESET, l.reset_rect, ev) {
        let old_tray = prefs.show_tray_icon;
        *prefs = ClockPrefs::defaults();
        num_timer_mins.set_value(prefs.default_timer_mins);
        num_timer_mins.focused = false;
        num_alarm_step.set_value(prefs.alarm_min_step);
        num_alarm_step.focused = false;
        out.dirty = true;
        out.prefs_changed = true;
        out.tray_changed = old_tray != prefs.show_tray_icon;
        return out;
    }

    if scroll.interact_scrollbar(l.sb_track, ev) {
        out.dirty = true;
    }

    let (mx, my) = ev.coords();
    if !l.viewport.contains(mx, my) || l.sb_track.contains(mx, my) {
        if matches!(ev, PointerEvent::Down { button: 1, .. })
            && (num_timer_mins.focused || num_alarm_step.focused)
        {
            out.prefs_changed |= commit_numbers(prefs, num_timer_mins, num_alarm_step);
            out.dirty = true;
        }
        return out;
    }

    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

    match *cat {
        ClockSettingsCat::Display => {
            let mut y = 10;
            let fmt_seg = trailing_rect(row_at(y, ROW_H), 204, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_FMT_BASE, fmt_seg, 2, ev) {
                prefs.use_24h = idx == 0;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let start_seg = trailing_rect(row_at(y, ROW_H), 312, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_START_BASE, start_seg, 4, ev) {
                prefs.default_tab = idx.min(3);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_SECONDS, row_at(y, TOG_H), ev) {
                prefs.show_seconds = !prefs.show_seconds;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_ANALOG, row_at(y, TOG_H), ev) {
                prefs.show_analog_dial = !prefs.show_analog_dial;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_TRAY, row_at(y, TOG_H), ev) {
                prefs.show_tray_icon = !prefs.show_tray_icon;
                out.dirty = true;
                out.prefs_changed = true;
                out.tray_changed = true;
            }
        }
        ClockSettingsCat::Alerts => {
            let mut y = 10;
            let r_tm = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_timer_mins.is_over_field(r_tm, mx, my) {
                out.over_ibeam = true;
            }
            let (d1, v1) = num_timer_mins.interact(ui, id::ID_SET_NUM_TIMER_BASE, r_tm, ev);
            out.dirty |= d1;
            if let Some(m) = v1 {
                prefs.default_timer_mins = m.clamp(1, 120);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let r_st = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_alarm_step.is_over_field(r_st, mx, my) {
                out.over_ibeam = true;
            }
            let (d2, v2) = num_alarm_step.interact(ui, id::ID_SET_NUM_ALSTEP_BASE, r_st, ev);
            out.dirty |= d2;
            if let Some(s) = v2 {
                prefs.alarm_min_step = s.clamp(1, 15);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let chime_seg = trailing_rect(row_at(y, ROW_H), 236, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_CHIME_BASE, chime_seg, 3, ev) {
                prefs.chime_tone = ChimeTone::from_idx(idx);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let test_btn = trailing_rect(row_at(y, ROW_H), 132, 32);
            if ui.interact(id::SET_BTN_TEST_CHIME, test_btn, ev) {
                out.dirty = true;
                out.test_chime = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_CHIME, row_at(y, TOG_H), ev) {
                prefs.play_chime = !prefs.play_chime;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_NOTIFY, row_at(y, TOG_H), ev) {
                prefs.desktop_notify = !prefs.desktop_notify;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        ClockSettingsCat::Shortcuts => {}
    }

    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    prefs: &ClockPrefs,
    cat: ClockSettingsCat,
    num_timer_mins: &NumberInput,
    num_alarm_step: &NumberInput,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    // 1. Left Sidebar Card: top `< Back` pill + divider + `SETTINGS` + 3 categories
    draw_sidebar_panel_styled(canvas, theme, l.sidebar, SidebarStyle::Card);
    let back_lbl = loc.tr("clock.settings.back", "Back");
    draw_sidebar_back_pill(canvas, theme, ui, id::SET_BACK, l.back_rect, &back_lbl);
    draw_divider(
        canvas,
        theme,
        l.sidebar.x + 12,
        l.sidebar.y + 48,
        (l.sidebar.w - 24).max(16),
    );

    let sec_lbl = loc.tr("clock.settings.title", "SETTINGS");
    draw_sidebar_section_styled(
        canvas,
        theme,
        Rect::new(l.sidebar.x + 6, l.sidebar.y + 54, l.sidebar.w - 12, 24),
        &sec_lbl,
        SidebarStyle::Card,
    );

    let l_disp = loc.tr("clock.settings.cat_display", "Display");
    let l_alrt = loc.tr("clock.settings.cat_alerts", "Alerts & Timer");
    let l_keys = loc.tr("clock.settings.cat_shortcuts", "Shortcuts");

    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_DISPLAY,
        l.cat_display,
        &l_disp,
        IconId::Clock,
        cat == ClockSettingsCat::Display,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_ALERTS,
        l.cat_alerts,
        &l_alrt,
        IconId::Bell,
        cat == ClockSettingsCat::Alerts,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_SHORTCUTS,
        l.cat_shortcuts,
        &l_keys,
        IconId::Keyboard,
        cat == ClockSettingsCat::Shortcuts,
        false,
        SidebarStyle::Card,
    );

    // 2. Right Content Card
    draw_card(canvas, theme, l.content_card, 14);
    let (hdr_title, hdr_sub) = match cat {
        ClockSettingsCat::Display => (
            l_disp,
            loc.tr(
                "clock.settings.display_sub",
                "Customize 12h/24h time format, analog dial, startup view, and tray icon.",
            ),
        ),
        ClockSettingsCat::Alerts => (
            l_alrt,
            loc.tr(
                "clock.settings.alerts_sub",
                "Configure default timer length, chime tone, notifications, and alarm stepping.",
            ),
        ),
        ClockSettingsCat::Shortcuts => (
            l_keys,
            loc.tr(
                "clock.settings.shortcuts_sub",
                "Keyboard shortcuts and Artan Clock version details.",
            ),
        ),
    };
    draw_section_header(canvas, theme, l.hdr_rect, &hdr_title, Some(&hdr_sub));

    let reset_lbl = loc.tr("clock.settings.reset", "Reset Defaults");
    draw_button(
        canvas,
        theme,
        ui,
        id::SET_RESET,
        l.reset_rect,
        &reset_lbl,
        ButtonVariant::Standard,
        1,
    );
    draw_divider(
        canvas,
        theme,
        l.content_card.x + 14,
        l.content_card.y + CARD_HDR_H,
        (l.content_card.w - 28).max(16),
    );

    canvas.set_clip(Some(l.viewport));
    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

    match cat {
        ClockSettingsCat::Display => {
            let mut y = 10;

            let l_fmt = loc.tr("clock.settings.time_format", "Time Format");
            let f0 = loc.tr("clock.settings.fmt_24h", "24-Hour");
            let f1 = loc.tr("clock.settings.fmt_12h", "12-Hour");
            let r_fmt = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_fmt, &l_fmt, "", None, 212, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_FMT_BASE,
                trailing_rect(r_fmt, 204, 32),
                &[f0.as_str(), f1.as_str()],
                Some(if prefs.use_24h { 0 } else { 1 }),
            );
            y += ROW_H + GAP;

            let l_st = loc.tr("clock.settings.startup_view", "Startup View");
            let t0 = loc.tr("clock.tab.world_short", "World");
            let t1 = loc.tr("clock.tab.stopwatch", "Stopwatch");
            let t2 = loc.tr("clock.tab.timer", "Timer");
            let t3 = loc.tr("clock.tab.alarms", "Alarms");
            let r_st = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_st, &l_st, "", None, 320, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_START_BASE,
                trailing_rect(r_st, 312, 32),
                &[t0.as_str(), t1.as_str(), t2.as_str(), t3.as_str()],
                Some(prefs.default_tab.min(3)),
            );
            y += ROW_H + GAP;

            let l_sec = loc.tr("clock.settings.show_seconds", "Show Seconds on Clock");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_SECONDS,
                row_at(y, TOG_H),
                &l_sec,
                prefs.show_seconds,
            );
            y += TOG_H + GAP;

            let l_ana = loc.tr("clock.settings.show_analog", "Show Analog Clock Dial");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_ANALOG,
                row_at(y, TOG_H),
                &l_ana,
                prefs.show_analog_dial,
            );
            y += TOG_H + GAP;

            let l_tray = loc.tr("clock.settings.show_tray", "Show Clock Icon in System Tray");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_TRAY,
                row_at(y, TOG_H),
                &l_tray,
                prefs.show_tray_icon,
            );
        }
        ClockSettingsCat::Alerts => {
            let mut y = 10;

            let l_tm = loc.tr("clock.settings.default_timer", "Default Timer Duration");
            let r_tm = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_tm, &l_tm, "", None, 152, false);
            num_timer_mins.draw(
                canvas,
                theme,
                ui,
                id::ID_SET_NUM_TIMER_BASE,
                trailing_rect(r_tm, 144, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            let l_st = loc.tr("clock.settings.alarm_step", "Alarm Minute Step");
            let r_st = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_st, &l_st, "", None, 152, false);
            num_alarm_step.draw(
                canvas,
                theme,
                ui,
                id::ID_SET_NUM_ALSTEP_BASE,
                trailing_rect(r_st, 144, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            let l_tone = loc.tr("clock.settings.chime_tone", "Chime Tone");
            let c0 = loc.tr("clock.settings.tone_classic", "Classic");
            let c1 = loc.tr("clock.settings.tone_bright", "Bright");
            let c2 = loc.tr("clock.settings.tone_soft", "Soft");
            let r_tone = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_tone, &l_tone, "", None, 244, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_CHIME_BASE,
                trailing_rect(r_tone, 236, 32),
                &[c0.as_str(), c1.as_str(), c2.as_str()],
                Some(prefs.chime_tone.idx()),
            );
            y += ROW_H + GAP;

            let l_prev = loc.tr("clock.settings.preview_chime", "Chime Preview");
            let l_btn = loc.tr("clock.test_chime", "Test Chime");
            let r_prev = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_prev, &l_prev, "", None, 140, false);
            draw_button(
                canvas,
                theme,
                ui,
                id::SET_BTN_TEST_CHIME,
                trailing_rect(r_prev, 132, 32),
                &l_btn,
                ButtonVariant::Standard,
                1,
            );
            y += ROW_H + GAP;

            let l_play = loc.tr(
                "clock.settings.play_chime",
                "Play Chime Sound for Alarms & Timer",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_CHIME,
                row_at(y, TOG_H),
                &l_play,
                prefs.play_chime,
            );
            y += TOG_H + GAP;

            let l_not = loc.tr(
                "clock.settings.desktop_notify",
                "Show Desktop Notifications",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_NOTIFY,
                row_at(y, TOG_H),
                &l_not,
                prefs.desktop_notify,
            );
        }
        ClockSettingsCat::Shortcuts => {
            let entries = [
                ("1 - 4", loc.tr("clock.sc_tabs", "Switch Sidebar Section")),
                ("Space", loc.tr("clock.sc_space", "Start / Pause Stopwatch or Timer")),
                ("L", loc.tr("clock.sc_lap", "Record Stopwatch Lap")),
                ("Ctrl + ,", loc.tr("clock.sc_settings", "Open / Close Settings")),
                ("Esc", loc.tr("clock.sc_esc", "Close Settings")),
            ];
            let list_h = (entries.len() as i32) * 32 + 12;
            let card_r = row_at(10, list_h);
            draw_card(canvas, theme, card_r, 10);
            let mut ry = card_r.y + 8;
            for (idx, (k, desc)) in entries.iter().enumerate() {
                if idx > 0 {
                    draw_divider(canvas, theme, card_r.x + 12, ry - 2, card_r.w - 24);
                }
                let pill_w = (Canvas::measure_text_px(k, 13) + 16).max(70);
                let pill_r = Rect::new(card_r.x + 12, ry + 3, pill_w, 22);
                canvas.fill_rounded_rect(
                    pill_r,
                    6,
                    theme.accent.with_alpha(if theme.is_light { 34 } else { 42 }),
                );
                canvas.draw_text_px(
                    pill_r.x + 8,
                    pill_r.y + 4,
                    k,
                    if theme.is_light {
                        theme.accent.darken(14)
                    } else {
                        theme.accent.lighten(24)
                    },
                    13,
                    pill_w - 10,
                );
                canvas.draw_text(
                    pill_r.right() + 12,
                    ry + 6,
                    desc,
                    theme.text_primary,
                    (card_r.right() - pill_r.right() - 24).max(40),
                );
                ry += 32;
            }

            let about_r = row_at(10 + list_h + GAP, 36);
            draw_card(canvas, theme, about_r, 10);
            let about_lbl = loc.tr(
                "clock.settings.about",
                "Artan Clock v1.0.0  -  World Clock, Stopwatch, Timer & Alarms",
            );
            canvas.draw_text_px(
                about_r.x + 12,
                about_r.y + 11,
                &about_lbl,
                if theme.is_light {
                    theme.text_muted
                } else {
                    Color::rgba(200, 214, 232, 210)
                },
                13,
                about_r.w - 24,
            );
        }
    }

    canvas.set_clip(None);
    scroll.draw_scrollbar(canvas, theme, l.sb_track);
}
