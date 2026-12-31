//! # System Monitor Categorized Sidebar Settings View (`src/views/settings_view.rs`)
//!
//! Unified Artan OS 2-column frosted Settings layout matching Notepad, Terminal,
//! and File Manager:
//! - Left Sidebar Card: top `< Back` pill + divider + `SETTINGS` + 3 categories
//!   (General, Appearance, Shortcuts)
//! - Right Content Card: section header + `Reset Defaults` + clipped scrollable rows
//!   using `NumberInput`, `SegmentedControl`, `Toggle`, and System Settings shortcut.

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_option_row, draw_outline_icon, draw_section_header,
    draw_segmented_control, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, draw_toggle, ButtonVariant, Canvas, Color, IconId, NumberInput,
    PointerEvent, Rect, ScrollState, SegmentedControl, SidebarStyle, Theme, UiState, WidgetId,
    NUMBER_INPUT_HEIGHT, SIDEBAR_ITEM_HEIGHT,
};

use crate::id;
use crate::models::monitor_model::{MonitorPrefs, MonitorSettingsCat};

const CARD_HDR_H: i32 = 58;
const ROW_H: i32 = 48;
const GAP: i32 = 8;

struct LayoutRects {
    sidebar: Rect,
    back_rect: Rect,
    cat_gen: Rect,
    cat_app: Rect,
    cat_keys: Rect,
    content_card: Rect,
    hdr_rect: Rect,
    reset_rect: Rect,
    viewport: Rect,
    sb_track: Rect,
    content_w: i32,
}

fn compute_layout(area: Rect) -> LayoutRects {
    let sb_w = (area.w / 3).clamp(152, 200);
    let sidebar = Rect::new(area.x, area.y, sb_w, area.h);
    let item_x = sidebar.x + 10;
    let item_w = (sidebar.w - 20).max(60);
    let back_rect = Rect::new(item_x, sidebar.y + 10, item_w, 32);
    let cat_gen = Rect::new(item_x, sidebar.y + 82, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_app = Rect::new(item_x, cat_gen.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_keys = Rect::new(item_x, cat_app.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);

    let cx = sidebar.right() + 12;
    let content_card = Rect::new(cx, area.y, (area.right() - cx).max(160), area.h);
    let reset_w = 122.min((content_card.w / 3).max(90));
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
    let content_w = (viewport.w - 30).max(140);

    LayoutRects {
        sidebar,
        back_rect,
        cat_gen,
        cat_app,
        cat_keys,
        content_card,
        hdr_rect,
        reset_rect,
        viewport,
        sb_track,
        content_w,
    }
}

fn category_content_h(cat: MonitorSettingsCat) -> i32 {
    match cat {
        MonitorSettingsCat::General => 10 + (ROW_H + GAP) * 3 + (44 + GAP) + 12,
        MonitorSettingsCat::Appearance => 10 + (ROW_H + GAP) + (44 + GAP) * 3 + 12,
        MonitorSettingsCat::Shortcuts => 10 + 5 * 32 + 16 + 48,
    }
}

fn trailing_rect(row: Rect, w: i32, h: i32) -> Rect {
    let actual_w = w.min((row.w / 2).max(96));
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

fn commit_numbers(
    prefs: &mut MonitorPrefs,
    num_refresh_ms: &mut NumberInput,
    num_row_height: &mut NumberInput,
) -> bool {
    let mut changed = false;
    if num_refresh_ms.commit() {
        prefs.refresh_ms = num_refresh_ms.value.clamp(250, 5000);
        changed = true;
    }
    if num_row_height.commit() {
        prefs.row_height = num_row_height.value.clamp(28, 52);
        changed = true;
    }
    changed
}

/// Returns `(consumed, prefs_changed)`.
pub fn handle_settings_key(
    prefs: &mut MonitorPrefs,
    cat: MonitorSettingsCat,
    num_refresh_ms: &mut NumberInput,
    num_row_height: &mut NumberInput,
    ch: char,
) -> (bool, bool) {
    match cat {
        MonitorSettingsCat::General => {
            let (c, v) = num_refresh_ms.handle_key(ch);
            if c {
                if let Some(ms) = v {
                    prefs.refresh_ms = ms.clamp(250, 5000);
                    return (true, true);
                }
                return (true, false);
            }
        }
        MonitorSettingsCat::Appearance => {
            let (c, v) = num_row_height.handle_key(ch);
            if c {
                if let Some(rh) = v {
                    prefs.row_height = rh.clamp(28, 52);
                    return (true, true);
                }
                return (true, false);
            }
        }
        MonitorSettingsCat::Shortcuts => {}
    }
    (false, false)
}

/// Returns `(dirty, prefs_changed)`.
#[allow(clippy::too_many_arguments)]
pub fn scroll_settings_wheel(
    area: Rect,
    cat: MonitorSettingsCat,
    prefs: &mut MonitorPrefs,
    num_refresh_ms: &mut NumberInput,
    num_row_height: &mut NumberInput,
    scroll: &mut ScrollState,
    mx: i32,
    my: i32,
    delta_y: i32,
) -> (bool, bool) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    if l.viewport.contains(mx, my) {
        let sy = scroll.offset;
        let x0 = l.viewport.x + 12;
        let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);
        match cat {
            MonitorSettingsCat::General => {
                let r_ref = trailing_rect(row_at(10, ROW_H), 152, NUMBER_INPUT_HEIGHT);
                if let Some(ms) = num_refresh_ms.scroll_wheel(r_ref, mx, my, delta_y) {
                    prefs.refresh_ms = ms.clamp(250, 5000);
                    return (true, true);
                }
            }
            MonitorSettingsCat::Appearance => {
                let r_rh = trailing_rect(row_at(10, ROW_H), 144, NUMBER_INPUT_HEIGHT);
                if let Some(rh) = num_row_height.scroll_wheel(r_rh, mx, my, delta_y) {
                    prefs.row_height = rh.clamp(28, 52);
                    return (true, true);
                }
            }
            MonitorSettingsCat::Shortcuts => {}
        }
    }

    (scroll.scroll_wheel(delta_y, 38), false)
}

pub struct MonitorSettingsPointerOut {
    pub dirty: bool,
    pub over_ibeam: bool,
    pub close_settings: bool,
    pub prefs_changed: bool,
    pub open_sys_settings: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn handle_settings_pointer(
    area: Rect,
    ui: &mut UiState,
    prefs: &mut MonitorPrefs,
    cat: &mut MonitorSettingsCat,
    num_refresh_ms: &mut NumberInput,
    num_row_height: &mut NumberInput,
    scroll: &mut ScrollState,
    ev: PointerEvent,
) -> MonitorSettingsPointerOut {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(*cat), l.viewport.h);

    let mut out = MonitorSettingsPointerOut {
        dirty: false,
        over_ibeam: false,
        close_settings: false,
        prefs_changed: false,
        open_sys_settings: false,
    };

    if ui.interact(id::SET_BACK, l.back_rect, ev) {
        out.prefs_changed |= commit_numbers(prefs, num_refresh_ms, num_row_height);
        out.dirty = true;
        out.close_settings = true;
        return out;
    }

    for (cid, rect, target) in [
        (id::SET_CAT_GENERAL, l.cat_gen, MonitorSettingsCat::General),
        (
            id::SET_CAT_APPEARANCE,
            l.cat_app,
            MonitorSettingsCat::Appearance,
        ),
        (
            id::SET_CAT_SHORTCUTS,
            l.cat_keys,
            MonitorSettingsCat::Shortcuts,
        ),
    ] {
        if ui.interact(cid, rect, ev) {
            out.prefs_changed |= commit_numbers(prefs, num_refresh_ms, num_row_height);
            if *cat != target {
                *cat = target;
                scroll.offset = 0;
            }
            out.dirty = true;
            return out;
        }
    }

    if ui.interact(id::SET_RESET, l.reset_rect, ev) {
        *prefs = MonitorPrefs::defaults();
        num_refresh_ms.set_value(prefs.refresh_ms);
        num_refresh_ms.focused = false;
        num_row_height.set_value(prefs.row_height);
        num_row_height.focused = false;
        out.dirty = true;
        out.prefs_changed = true;
        return out;
    }

    if scroll.interact_scrollbar(l.sb_track, ev) {
        out.dirty = true;
    }

    let (mx, my) = ev.coords();
    if !l.viewport.contains(mx, my) || l.sb_track.contains(mx, my) {
        if matches!(ev, PointerEvent::Down { button: 1, .. })
            && (num_refresh_ms.focused || num_row_height.focused)
        {
            out.prefs_changed |= commit_numbers(prefs, num_refresh_ms, num_row_height);
            out.dirty = true;
        }
        return out;
    }

    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

    match *cat {
        MonitorSettingsCat::General => {
            let mut y = 10;
            let ref_r = trailing_rect(row_at(y, ROW_H), 152, NUMBER_INPUT_HEIGHT);
            if num_refresh_ms.is_over_field(ref_r, mx, my) {
                out.over_ibeam = true;
            }
            let (d1, v1) = num_refresh_ms.interact(ui, id::NUM_REFRESH_MS_BASE, ref_r, ev);
            out.dirty |= d1;
            if let Some(ms) = v1 {
                prefs.refresh_ms = ms.clamp(250, 5000);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let tab_seg = trailing_rect(row_at(y, ROW_H), 312, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_START_TAB_BASE, tab_seg, 4, ev) {
                prefs.default_tab = idx.min(3);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_TOPBAR_PILLS, row_at(y, 44), ev) {
                prefs.show_topbar_pills = !prefs.show_topbar_pills;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += 44 + GAP;

            let open_btn = trailing_rect(row_at(y, ROW_H), 148, 32);
            if ui.interact(id::SET_BTN_OPEN_SYS_SET, open_btn, ev) {
                out.dirty = true;
                out.open_sys_settings = true;
            }
        }
        MonitorSettingsCat::Appearance => {
            let mut y = 10;
            let rh_r = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_row_height.is_over_field(rh_r, mx, my) {
                out.over_ibeam = true;
            }
            let (d2, v2) = num_row_height.interact(ui, id::NUM_ROW_HEIGHT_BASE, rh_r, ev);
            out.dirty |= d2;
            if let Some(rh) = v2 {
                prefs.row_height = rh.clamp(28, 52);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_KERNEL_TASKS, row_at(y, 44), ev) {
                prefs.show_kernel_tasks = !prefs.show_kernel_tasks;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += 44 + GAP;

            if ui.interact(id::SET_TOG_SVC_TASKS, row_at(y, 44), ev) {
                prefs.show_service_tasks = !prefs.show_service_tasks;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += 44 + GAP;

            if ui.interact(id::SET_TOG_CHART_GRID, row_at(y, 44), ev) {
                prefs.show_chart_grid = !prefs.show_chart_grid;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        MonitorSettingsCat::Shortcuts => {}
    }

    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    prefs: &MonitorPrefs,
    cat: MonitorSettingsCat,
    num_refresh_ms: &NumberInput,
    num_row_height: &NumberInput,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    // 1. Left Sidebar Card: top `< Back` pill + divider + `SETTINGS` + 3 categories
    draw_sidebar_panel_styled(canvas, theme, l.sidebar, SidebarStyle::Card);
    let back_lbl = loc.tr("monitor.settings.back", "Back");
    draw_sidebar_back_pill(canvas, theme, ui, id::SET_BACK, l.back_rect, &back_lbl);
    draw_divider(
        canvas,
        theme,
        l.sidebar.x + 12,
        l.sidebar.y + 48,
        (l.sidebar.w - 24).max(16),
    );

    let sec_lbl = loc.tr("monitor.settings.title", "SETTINGS");
    draw_sidebar_section_styled(
        canvas,
        theme,
        Rect::new(l.sidebar.x + 6, l.sidebar.y + 54, l.sidebar.w - 12, 24),
        &sec_lbl,
        SidebarStyle::Card,
    );

    let l_gen = loc.tr("monitor.settings.cat_general", "General");
    let l_app = loc.tr("monitor.settings.cat_appearance", "Appearance");
    let l_keys = loc.tr("monitor.settings.cat_shortcuts", "Shortcuts");

    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_GENERAL,
        l.cat_gen,
        &l_gen,
        IconId::Sliders,
        cat == MonitorSettingsCat::General,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_APPEARANCE,
        l.cat_app,
        &l_app,
        IconId::Palette,
        cat == MonitorSettingsCat::Appearance,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_SHORTCUTS,
        l.cat_keys,
        &l_keys,
        IconId::Keyboard,
        cat == MonitorSettingsCat::Shortcuts,
        false,
        SidebarStyle::Card,
    );

    // 2. Right Content Card
    draw_card(canvas, theme, l.content_card, 14);
    let (hdr_title, hdr_sub) = match cat {
        MonitorSettingsCat::General => (
            l_gen.clone(),
            loc.tr(
                "monitor.settings.general_sub",
                "Adjust telemetry polling interval, startup tab, and header badges.",
            ),
        ),
        MonitorSettingsCat::Appearance => (
            l_app.clone(),
            loc.tr(
                "monitor.settings.appearance_sub",
                "Customize table row density, process filters, and chart overlays.",
            ),
        ),
        MonitorSettingsCat::Shortcuts => (
            l_keys.clone(),
            loc.tr(
                "monitor.settings.shortcuts_sub",
                "Keyboard shortcuts and application version details.",
            ),
        ),
    };
    draw_section_header(canvas, theme, l.hdr_rect, &hdr_title, Some(&hdr_sub));

    let reset_lbl = loc.tr("monitor.settings.reset", "Reset Defaults");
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
        MonitorSettingsCat::General => {
            let mut y = 10;
            let l_ref = loc.tr("monitor.settings.refresh_ms", "Refresh Interval");
            let r_ref = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_ref, &l_ref, "", None, 160, false);
            num_refresh_ms.draw(
                canvas,
                theme,
                ui,
                id::NUM_REFRESH_MS_BASE,
                trailing_rect(r_ref, 152, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            let l_st = loc.tr("monitor.settings.startup_tab", "Startup Tab");
            let t0 = loc.tr("monitor.tab.applications", "Apps");
            let t1 = loc.tr("monitor.tab.processes", "Processes");
            let t2 = loc.tr("monitor.tab.system", "System");
            let t3 = loc.tr("monitor.tab.services", "Services");
            let r_st = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_st, &l_st, "", None, 320, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_START_TAB_BASE,
                trailing_rect(r_st, 312, 32),
                &[t0.as_str(), t1.as_str(), t2.as_str(), t3.as_str()],
                Some(prefs.default_tab.min(3)),
            );
            y += ROW_H + GAP;

            let l_pills = loc.tr(
                "monitor.settings.topbar_pills",
                "Show Topbar CPU & RAM Indicators",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_TOPBAR_PILLS,
                row_at(y, 44),
                &l_pills,
                prefs.show_topbar_pills,
            );
            y += 44 + GAP;

            let l_sys = loc.tr("monitor.settings.sys_settings", "System Control Center");
            let l_open = loc.tr("monitor.settings.open_sys", "Open Settings");
            let r_sys = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_sys, &l_sys, "", None, 156, false);
            draw_button(
                canvas,
                theme,
                ui,
                id::SET_BTN_OPEN_SYS_SET,
                trailing_rect(r_sys, 148, 32),
                &l_open,
                ButtonVariant::Standard,
                1,
            );
        }
        MonitorSettingsCat::Appearance => {
            let mut y = 10;
            let l_rh = loc.tr("monitor.settings.row_height", "Table Row Height");
            let r_rh = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_rh, &l_rh, "", None, 152, false);
            num_row_height.draw(
                canvas,
                theme,
                ui,
                id::NUM_ROW_HEIGHT_BASE,
                trailing_rect(r_rh, 144, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            let l_kern = loc.tr(
                "monitor.settings.show_kernel",
                "Show Kernel Tasks (R0) in Processes",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_KERNEL_TASKS,
                row_at(y, 44),
                &l_kern,
                prefs.show_kernel_tasks,
            );
            y += 44 + GAP;

            let l_svc = loc.tr(
                "monitor.settings.show_services",
                "Show System Services ([SVC]) in Processes",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_SVC_TASKS,
                row_at(y, 44),
                &l_svc,
                prefs.show_service_tasks,
            );
            y += 44 + GAP;

            let l_grid = loc.tr(
                "monitor.settings.chart_grid",
                "Show Telemetry Chart Reference Grid",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_CHART_GRID,
                row_at(y, 44),
                &l_grid,
                prefs.show_chart_grid,
            );
        }
        MonitorSettingsCat::Shortcuts => {
            let entries = [
                ("Ctrl + N", loc.tr("monitor.new_task_btn", "Run New Task")),
                ("Ctrl + F", loc.tr("monitor.settings.sc_filter", "Focus Process Filter")),
                ("Ctrl + ,", loc.tr("monitor.settings.sc_settings", "Open Monitor Settings")),
                ("F5", loc.tr("common.refresh", "Refresh")),
                ("Esc", loc.tr("monitor.settings.sc_esc", "Close Settings")),
            ];
            let list_h = (entries.len() as i32) * 32 + 12;
            let card_r = row_at(10, list_h);
            draw_card(canvas, theme, card_r, 10);
            let mut ry = card_r.y + 8;
            for (idx, (k, desc)) in entries.iter().enumerate() {
                if idx > 0 {
                    draw_divider(canvas, theme, card_r.x + 12, ry - 2, card_r.w - 24);
                }
                let pill_w = (Canvas::measure_text_px(k, 13) + 16).max(74);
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

            let about_r = row_at(10 + list_h + 10, 36);
            draw_card(canvas, theme, about_r, 10);
            let about_lbl = loc.tr(
                "monitor.settings.about",
                "Artan System Monitor v1.0.0  •  Live Telemetry & Task Manager",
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
