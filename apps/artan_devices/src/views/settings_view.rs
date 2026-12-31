//! # Hardware Manager Categorized Sidebar Settings View (`src/views/settings_view.rs`)
//!
//! Unified Artan OS 2-column frosted Settings layout matching Notepad, Terminal,
//! File Manager, System Monitor, Camera, and Clock — using `SelectBox` for
//! multi-option startup category selection.

use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_option_row, draw_outline_icon, draw_section_header,
    draw_sidebar_item_styled, draw_sidebar_panel_styled, draw_sidebar_section_styled, draw_toggle,
    ButtonVariant, Canvas, Color, IconId, NumberInput, PointerEvent, Rect, ScrollState, SelectBox,
    SidebarStyle, Theme, UiState, WidgetId, NUMBER_INPUT_HEIGHT, SELECT_BOX_HEIGHT,
    SIDEBAR_ITEM_HEIGHT,
};

use crate::id;
use crate::models::device_model::{DevicePrefs, DeviceSection, DeviceSettingsCat};

const CARD_HDR_H: i32 = 58;
const ROW_H: i32 = 48;
const TOG_H: i32 = 44;
const GAP: i32 = 8;

struct LayoutRects {
    sidebar: Rect,
    back_rect: Rect,
    cat_general: Rect,
    cat_display: Rect,
    cat_shortcuts: Rect,
    content_card: Rect,
    hdr_rect: Rect,
    reset_rect: Rect,
    viewport: Rect,
    sb_track: Rect,
    content_w: i32,
}

fn compute_layout(area: Rect) -> LayoutRects {
    let sb_w = (area.w / 3).clamp(160, 208);
    let sidebar = Rect::new(area.x, area.y, sb_w, area.h);
    let item_x = sidebar.x + 10;
    let item_w = (sidebar.w - 20).max(60);
    let back_rect = Rect::new(item_x, sidebar.y + 10, item_w, 32);
    let cat_general = Rect::new(item_x, sidebar.y + 82, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_display = Rect::new(item_x, cat_general.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_shortcuts = Rect::new(item_x, cat_display.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);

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
        cat_general,
        cat_display,
        cat_shortcuts,
        content_card,
        hdr_rect,
        reset_rect,
        viewport,
        sb_track,
        content_w,
    }
}

fn category_content_h(cat: DeviceSettingsCat) -> i32 {
    match cat {
        DeviceSettingsCat::General => 10 + (ROW_H + GAP) * 2 + (TOG_H + GAP) * 2 + 14,
        DeviceSettingsCat::Display => 10 + (TOG_H + GAP) * 4 + 14,
        DeviceSettingsCat::Shortcuts => 10 + (7 * 32 + 14) + GAP + 38 + 14,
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

fn startup_select_rect(l: &LayoutRects, sy: i32) -> Rect {
    let row = Rect::new(l.viewport.x + 12, l.viewport.y + 10 - sy, l.content_w, ROW_H);
    trailing_rect(row, 232, SELECT_BOX_HEIGHT)
}

fn startup_section_labels(loc: &LocaleCatalog) -> Vec<String> {
    let mut out = Vec::with_capacity(DeviceSection::COUNT);
    for i in 0..DeviceSection::COUNT {
        let (key, fallback) = DeviceSection::from_index(i).locale_key();
        out.push(loc.tr(key, fallback));
    }
    out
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

pub fn commit_numbers(prefs: &mut DevicePrefs, num_refresh_secs: &mut NumberInput) -> bool {
    if num_refresh_secs.commit() {
        prefs.refresh_secs = num_refresh_secs.value.clamp(1, 30);
        return true;
    }
    false
}

/// Returns `(consumed, prefs_changed)`.
pub fn handle_settings_key(
    prefs: &mut DevicePrefs,
    cat: DeviceSettingsCat,
    sel_startup: &mut SelectBox,
    num_refresh_secs: &mut NumberInput,
    ch: char,
) -> (bool, bool) {
    if cat == DeviceSettingsCat::General && sel_startup.open {
        let (consumed, picked) = sel_startup.on_key(DeviceSection::COUNT, ch);
        if let Some(idx) = picked {
            prefs.startup_section_idx = idx.min(DeviceSection::COUNT - 1);
            return (true, true);
        }
        if consumed {
            return (true, false);
        }
    }
    if cat == DeviceSettingsCat::General && num_refresh_secs.focused {
        let (c, v) = num_refresh_secs.handle_key(ch);
        if c {
            if let Some(secs) = v {
                prefs.refresh_secs = secs.clamp(1, 30);
                return (true, true);
            }
            return (true, false);
        }
    }
    (false, false)
}

/// Returns `(dirty, prefs_changed)`.
#[allow(clippy::too_many_arguments)]
pub fn scroll_settings_wheel(
    area: Rect,
    cat: DeviceSettingsCat,
    prefs: &mut DevicePrefs,
    sel_startup: &mut SelectBox,
    num_refresh_secs: &mut NumberInput,
    scroll: &mut ScrollState,
    mx: i32,
    my: i32,
    delta_y: i32,
) -> (bool, bool) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    // 1. Open SelectBox popup handles wheel scroll first
    if cat == DeviceSettingsCat::General && sel_startup.open {
        let anchor = startup_select_rect(&l, scroll.offset);
        return (
            sel_startup.on_scroll(anchor, DeviceSection::COUNT, area, mx, my, delta_y),
            false,
        );
    }

    if l.viewport.contains(mx, my) && cat == DeviceSettingsCat::General {
        let sy = scroll.offset;
        let x0 = l.viewport.x + 12;
        let row_y = 10 + (ROW_H + GAP) + (TOG_H + GAP);
        let row = Rect::new(x0, l.viewport.y + row_y - sy, l.content_w, ROW_H);
        let r_num = trailing_rect(row, 144, NUMBER_INPUT_HEIGHT);
        if let Some(secs) = num_refresh_secs.scroll_wheel(r_num, mx, my, delta_y) {
            prefs.refresh_secs = secs.clamp(1, 30);
            return (true, true);
        }
    }

    (scroll.scroll_wheel(delta_y, 38), false)
}

pub struct DeviceSettingsPointerOut {
    pub dirty: bool,
    pub over_ibeam: bool,
    pub close_settings: bool,
    pub prefs_changed: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn handle_settings_pointer(
    area: Rect,
    ui: &mut UiState,
    prefs: &mut DevicePrefs,
    cat: &mut DeviceSettingsCat,
    sel_startup: &mut SelectBox,
    num_refresh_secs: &mut NumberInput,
    scroll: &mut ScrollState,
    ev: PointerEvent,
) -> DeviceSettingsPointerOut {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(*cat), l.viewport.h);

    let mut out = DeviceSettingsPointerOut {
        dirty: false,
        over_ibeam: false,
        close_settings: false,
        prefs_changed: false,
    };

    // 1. Intercept open Startup SelectBox popup FIRST so clicks never fall through
    if *cat == DeviceSettingsCat::General && sel_startup.open {
        let anchor = startup_select_rect(&l, scroll.offset);
        let (consumed, picked) = sel_startup.interact(anchor, DeviceSection::COUNT, area, ev);
        if let Some(idx) = picked {
            prefs.startup_section_idx = idx.min(DeviceSection::COUNT - 1);
            out.dirty = true;
            out.prefs_changed = true;
            return out;
        }
        if consumed {
            out.dirty = true;
            return out;
        }
    }

    if ui.interact(id::SET_BACK, l.back_rect, ev) {
        sel_startup.open = false;
        out.prefs_changed |= commit_numbers(prefs, num_refresh_secs);
        out.dirty = true;
        out.close_settings = true;
        return out;
    }

    for (cid, rect, target) in [
        (id::SET_CAT_GENERAL, l.cat_general, DeviceSettingsCat::General),
        (id::SET_CAT_DISPLAY, l.cat_display, DeviceSettingsCat::Display),
        (
            id::SET_CAT_SHORTCUTS,
            l.cat_shortcuts,
            DeviceSettingsCat::Shortcuts,
        ),
    ] {
        if ui.interact(cid, rect, ev) {
            sel_startup.open = false;
            out.prefs_changed |= commit_numbers(prefs, num_refresh_secs);
            if *cat != target {
                *cat = target;
                scroll.offset = 0;
            }
            out.dirty = true;
            return out;
        }
    }

    if ui.interact(id::SET_RESET, l.reset_rect, ev) {
        *prefs = DevicePrefs::defaults();
        sel_startup.selected = prefs.startup_section_idx;
        sel_startup.open = false;
        sel_startup.hovered = None;
        num_refresh_secs.set_value(prefs.refresh_secs);
        num_refresh_secs.focused = false;
        out.dirty = true;
        out.prefs_changed = true;
        return out;
    }

    if scroll.interact_scrollbar(l.sb_track, ev) {
        out.dirty = true;
    }

    let (mx, my) = ev.coords();
    if !l.viewport.contains(mx, my) || l.sb_track.contains(mx, my) {
        if matches!(ev, PointerEvent::Down { button: 1, .. }) && num_refresh_secs.focused {
            out.prefs_changed |= commit_numbers(prefs, num_refresh_secs);
            out.dirty = true;
        }
        return out;
    }

    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

    match *cat {
        DeviceSettingsCat::General => {
            let mut y = 10;
            let st_anchor = trailing_rect(row_at(y, ROW_H), 232, SELECT_BOX_HEIGHT);
            let (d_sel, picked) = sel_startup.interact(st_anchor, DeviceSection::COUNT, area, ev);
            out.dirty |= d_sel;
            if let Some(idx) = picked {
                prefs.startup_section_idx = idx.min(DeviceSection::COUNT - 1);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_AUTO_REF, row_at(y, TOG_H), ev) {
                prefs.auto_refresh = !prefs.auto_refresh;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            let r_num = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_refresh_secs.is_over_field(r_num, mx, my) {
                out.over_ibeam = true;
            }
            let (d, v) = num_refresh_secs.interact(ui, id::ID_SET_NUM_REF_BASE, r_num, ev);
            out.dirty |= d;
            if let Some(secs) = v {
                prefs.refresh_secs = secs.clamp(1, 30);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_NOTIFY_COPY, row_at(y, TOG_H), ev) {
                prefs.notify_on_copy = !prefs.notify_on_copy;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        DeviceSettingsCat::Display => {
            let mut y = 10;
            if ui.interact(id::SET_TOG_SHOW_RAW, row_at(y, TOG_H), ev) {
                prefs.show_raw_line = !prefs.show_raw_line;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_COMPACT, row_at(y, TOG_H), ev) {
                prefs.compact_rows = !prefs.compact_rows;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_BADGES, row_at(y, TOG_H), ev) {
                prefs.show_badges = !prefs.show_badges;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_EXPORT_ALL, row_at(y, TOG_H), ev) {
                prefs.export_all_categories = !prefs.export_all_categories;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        DeviceSettingsCat::Shortcuts => {}
    }

    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    prefs: &DevicePrefs,
    cat: DeviceSettingsCat,
    sel_startup: &SelectBox,
    num_refresh_secs: &NumberInput,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    // 1. Left Sidebar Card: top `< Back` pill + divider + `SETTINGS` + 3 categories
    draw_sidebar_panel_styled(canvas, theme, l.sidebar, SidebarStyle::Card);
    let back_lbl = loc.tr("devices.settings.back", "Back");
    draw_sidebar_back_pill(canvas, theme, ui, id::SET_BACK, l.back_rect, &back_lbl);
    draw_divider(
        canvas,
        theme,
        l.sidebar.x + 12,
        l.sidebar.y + 48,
        (l.sidebar.w - 24).max(16),
    );

    let sec_lbl = loc.tr("devices.settings.title", "SETTINGS");
    draw_sidebar_section_styled(
        canvas,
        theme,
        Rect::new(l.sidebar.x + 6, l.sidebar.y + 54, l.sidebar.w - 12, 24),
        &sec_lbl,
        SidebarStyle::Card,
    );

    let l_gen = loc.tr("devices.settings.cat_general", "General");
    let l_disp = loc.tr("devices.settings.cat_display", "Inspector & Display");
    let l_keys = loc.tr("devices.settings.cat_shortcuts", "Shortcuts");

    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_GENERAL,
        l.cat_general,
        &l_gen,
        IconId::Sliders,
        cat == DeviceSettingsCat::General,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_DISPLAY,
        l.cat_display,
        &l_disp,
        IconId::Display,
        cat == DeviceSettingsCat::Display,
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
        cat == DeviceSettingsCat::Shortcuts,
        false,
        SidebarStyle::Card,
    );

    // 2. Right Content Card
    draw_card(canvas, theme, l.content_card, 14);
    let (hdr_title, hdr_sub) = match cat {
        DeviceSettingsCat::General => (
            l_gen,
            loc.tr(
                "devices.settings.general_sub",
                "Configure startup view, live auto-refresh polling, and clipboard notices.",
            ),
        ),
        DeviceSettingsCat::Display => (
            l_disp,
            loc.tr(
                "devices.settings.display_sub",
                "Customize inspector telemetry details, row density, badges, and report export.",
            ),
        ),
        DeviceSettingsCat::Shortcuts => (
            l_keys,
            loc.tr(
                "devices.settings.shortcuts_sub",
                "Keyboard shortcuts and Hardware Manager version details.",
            ),
        ),
    };
    draw_section_header(canvas, theme, l.hdr_rect, &hdr_title, Some(&hdr_sub));

    let reset_lbl = loc.tr("devices.settings.reset", "Reset Defaults");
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

    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);
    let mut startup_anchor = Rect::default();
    let startup_labels = if cat == DeviceSettingsCat::General {
        startup_section_labels(loc)
    } else {
        Vec::new()
    };

    canvas.set_clip(Some(l.viewport));

    match cat {
        DeviceSettingsCat::General => {
            let mut y = 10;
            let l_st = loc.tr("devices.settings.startup_view", "Startup View");
            let r_st = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_st, &l_st, "", None, 240, false);
            startup_anchor = trailing_rect(r_st, 232, SELECT_BOX_HEIGHT);
            let cur_lbl = startup_labels
                .get(prefs.startup_section_idx)
                .map(|s| s.as_str())
                .unwrap_or("Overview");
            let hov = startup_anchor.contains(ui.mouse_x, ui.mouse_y) && !sel_startup.open;
            sel_startup.draw_header(canvas, theme, startup_anchor, cur_lbl, hov);
            y += ROW_H + GAP;

            let l_ar = loc.tr(
                "devices.settings.auto_refresh",
                "Auto-Refresh Hardware Telemetry",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_AUTO_REF,
                row_at(y, TOG_H),
                &l_ar,
                prefs.auto_refresh,
            );
            y += TOG_H + GAP;

            let l_int = loc.tr("devices.settings.refresh_secs", "Auto-Refresh Interval");
            let r_int = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_int, &l_int, "", None, 152, false);
            num_refresh_secs.draw(
                canvas,
                theme,
                ui,
                id::ID_SET_NUM_REF_BASE,
                trailing_rect(r_int, 144, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            let l_not = loc.tr(
                "devices.settings.notify_copy",
                "Show Notification When Copying Report",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_NOTIFY_COPY,
                row_at(y, TOG_H),
                &l_not,
                prefs.notify_on_copy,
            );
        }
        DeviceSettingsCat::Display => {
            let mut y = 10;
            let l_raw = loc.tr(
                "devices.settings.show_raw",
                "Show Raw Telemetry Line in Inspector",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_SHOW_RAW,
                row_at(y, TOG_H),
                &l_raw,
                prefs.show_raw_line,
            );
            y += TOG_H + GAP;

            let l_cmp = loc.tr("devices.settings.compact_rows", "Compact Device List Rows");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_COMPACT,
                row_at(y, TOG_H),
                &l_cmp,
                prefs.compact_rows,
            );
            y += TOG_H + GAP;

            let l_bdg = loc.tr("devices.settings.show_badges", "Show Status Badges in List");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_BADGES,
                row_at(y, TOG_H),
                &l_bdg,
                prefs.show_badges,
            );
            y += TOG_H + GAP;

            let l_exp = loc.tr(
                "devices.settings.export_all",
                "Copy Full Multi-Category System Report",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_EXPORT_ALL,
                row_at(y, TOG_H),
                &l_exp,
                prefs.export_all_categories,
            );
        }
        DeviceSettingsCat::Shortcuts => {
            let entries = [
                ("1 - 9", loc.tr("devices.sc_tabs", "Switch Hardware Category")),
                ("Enter", loc.tr("devices.sc_detail", "Open Hardware Details & Settings")),
                ("Ctrl + F", loc.tr("devices.sc_filter", "Focus Search Filter")),
                ("Ctrl + C", loc.tr("devices.sc_copy", "Copy Selected Hardware Entry")),
                ("F5", loc.tr("devices.sc_refresh", "Refresh Hardware Inventory")),
                ("Ctrl + ,", loc.tr("devices.sc_settings", "Open / Close Settings")),
                ("Esc", loc.tr("devices.sc_esc", "Back / Clear Filter / Close")),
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

            let about_r = row_at(10 + list_h + GAP, 36);
            draw_card(canvas, theme, about_r, 10);
            let about_lbl = loc.tr(
                "devices.settings.about",
                "Artan Hardware Manager v1.0.0  -  Live PCI, USB, ACPI & .artdrv Inspector",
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

    // 3. Draw floating Startup View SelectBox popup unclipped above viewport
    if cat == DeviceSettingsCat::General && sel_startup.open {
        sel_startup.draw_popup(canvas, theme, startup_anchor, &startup_labels, area);
    }
}
