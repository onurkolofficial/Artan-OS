//! # Camera Categorized Sidebar Settings View (`src/views/settings_view.rs`)
//!
//! Unified Artan OS 2-column frosted Settings layout matching Notepad, Terminal,
//! File Manager, and System Monitor:
//! - Left Sidebar Card: top `< Back` pill + divider + `SETTINGS` + 4 categories
//!   (Capture, Viewfinder, Effects & Audio, Device & Shortcuts)
//! - Right Content Card: section header + `Reset Defaults` + clipped scrollable rows.

use alloc::format;

use libartan::locale::LocaleCatalog;
use libartan::CameraStatus;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_option_row, draw_outline_icon, draw_section_header,
    draw_segmented_control, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, draw_toggle, ButtonVariant, Canvas, Color, IconId, NumberInput,
    PointerEvent, Rect, ScrollState, SegmentedControl, SidebarStyle, Theme, UiState, WidgetId,
    NUMBER_INPUT_HEIGHT, SIDEBAR_ITEM_HEIGHT,
};

use crate::data::camera_service;
use crate::id;
use crate::models::camera_model::{
    CameraPrefs, CameraSettingsCat, GridOverlay, ScaleMode, TimerPreset, FILTER_SWATCHES,
    RES_LABELS,
};

const CARD_HDR_H: i32 = 58;
const ROW_H: i32 = 48;
const TOG_H: i32 = 44;
const GAP: i32 = 8;
const FILTER_CARD_H: i32 = 64;

struct LayoutRects {
    sidebar: Rect,
    back_rect: Rect,
    cat_capture: Rect,
    cat_viewfinder: Rect,
    cat_effects: Rect,
    cat_device: Rect,
    content_card: Rect,
    hdr_rect: Rect,
    reset_rect: Rect,
    viewport: Rect,
    sb_track: Rect,
    content_w: i32,
}

fn compute_layout(area: Rect) -> LayoutRects {
    let sb_w = (area.w / 3).clamp(160, 210);
    let sidebar = Rect::new(area.x, area.y, sb_w, area.h);
    let item_x = sidebar.x + 10;
    let item_w = (sidebar.w - 20).max(60);
    let back_rect = Rect::new(item_x, sidebar.y + 10, item_w, 32);
    let cat_capture = Rect::new(item_x, sidebar.y + 82, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_viewfinder = Rect::new(item_x, cat_capture.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_effects = Rect::new(
        item_x,
        cat_viewfinder.bottom() + 6,
        item_w,
        SIDEBAR_ITEM_HEIGHT,
    );
    let cat_device = Rect::new(item_x, cat_effects.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);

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
        cat_capture,
        cat_viewfinder,
        cat_effects,
        cat_device,
        content_card,
        hdr_rect,
        reset_rect,
        viewport,
        sb_track,
        content_w,
    }
}

fn category_content_h(cat: CameraSettingsCat) -> i32 {
    match cat {
        CameraSettingsCat::Capture => 10 + (ROW_H + GAP) * 3 + (TOG_H + GAP) * 2 + 14,
        CameraSettingsCat::Viewfinder => 10 + (ROW_H + GAP) * 3 + (TOG_H + GAP) * 2 + 14,
        CameraSettingsCat::Effects => 10 + 24 + FILTER_CARD_H + GAP + 12 + (TOG_H + GAP) * 2 + 14,
        CameraSettingsCat::Device => 10 + 186 + GAP + (7 * 30 + 14) + GAP + 38 + 14,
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

fn filter_card_rects(x0: i32, y0: i32, total_w: i32) -> [Rect; 5] {
    let gap = 8;
    let cw = ((total_w - gap * 4) / 5).max(52);
    let mut out = [Rect::default(); 5];
    for i in 0..5 {
        out[i] = Rect::new(x0 + (i as i32) * (cw + gap), y0, cw, FILTER_CARD_H);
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

fn filter_label(loc: &LocaleCatalog, idx: u32) -> alloc::string::String {
    match idx {
        1 => loc.tr("camera.filter_gray", "Grayscale"),
        2 => loc.tr("camera.filter_warm", "Warm"),
        3 => loc.tr("camera.filter_cool", "Cool"),
        4 => loc.tr("camera.filter_sepia", "Sepia"),
        _ => loc.tr("camera.filter_normal", "Normal"),
    }
}

pub fn commit_numbers(prefs: &mut CameraPrefs, num_poll_ms: &mut NumberInput) -> bool {
    if num_poll_ms.commit() {
        prefs.poll_interval_ms = num_poll_ms.value.clamp(33, 200);
        return true;
    }
    false
}

/// Returns `(consumed, prefs_changed)`.
pub fn handle_settings_key(
    prefs: &mut CameraPrefs,
    cat: CameraSettingsCat,
    num_poll_ms: &mut NumberInput,
    ch: char,
) -> (bool, bool) {
    if cat == CameraSettingsCat::Viewfinder {
        let (c, v) = num_poll_ms.handle_key(ch);
        if c {
            if let Some(ms) = v {
                prefs.poll_interval_ms = ms.clamp(33, 200);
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
    cat: CameraSettingsCat,
    prefs: &mut CameraPrefs,
    num_poll_ms: &mut NumberInput,
    scroll: &mut ScrollState,
    mx: i32,
    my: i32,
    delta_y: i32,
) -> (bool, bool) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    if l.viewport.contains(mx, my) && cat == CameraSettingsCat::Viewfinder {
        let sy = scroll.offset;
        let x0 = l.viewport.x + 12;
        let row_y = 10 + (ROW_H + GAP) * 2;
        let row = Rect::new(x0, l.viewport.y + row_y - sy, l.content_w, ROW_H);
        let r_num = trailing_rect(row, 152, NUMBER_INPUT_HEIGHT);
        if let Some(ms) = num_poll_ms.scroll_wheel(r_num, mx, my, delta_y) {
            prefs.poll_interval_ms = ms.clamp(33, 200);
            return (true, true);
        }
    }

    (scroll.scroll_wheel(delta_y, 38), false)
}

pub struct CameraSettingsPointerOut {
    pub dirty: bool,
    pub over_ibeam: bool,
    pub close_settings: bool,
    pub prefs_changed: bool,
    pub filter_strip_default_toggled: Option<bool>,
    pub open_pictures: bool,
    pub open_videos: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn handle_settings_pointer(
    area: Rect,
    ui: &mut UiState,
    prefs: &mut CameraPrefs,
    cat: &mut CameraSettingsCat,
    num_poll_ms: &mut NumberInput,
    scroll: &mut ScrollState,
    ev: PointerEvent,
) -> CameraSettingsPointerOut {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(*cat), l.viewport.h);

    let mut out = CameraSettingsPointerOut {
        dirty: false,
        over_ibeam: false,
        close_settings: false,
        prefs_changed: false,
        filter_strip_default_toggled: None,
        open_pictures: false,
        open_videos: false,
    };

    if ui.interact(id::SET_BACK, l.back_rect, ev) {
        out.prefs_changed |= commit_numbers(prefs, num_poll_ms);
        out.dirty = true;
        out.close_settings = true;
        return out;
    }

    for (cid, rect, target) in [
        (id::SET_CAT_CAPTURE, l.cat_capture, CameraSettingsCat::Capture),
        (
            id::SET_CAT_VIEWFINDER,
            l.cat_viewfinder,
            CameraSettingsCat::Viewfinder,
        ),
        (id::SET_CAT_EFFECTS, l.cat_effects, CameraSettingsCat::Effects),
        (id::SET_CAT_DEVICE, l.cat_device, CameraSettingsCat::Device),
    ] {
        if ui.interact(cid, rect, ev) {
            out.prefs_changed |= commit_numbers(prefs, num_poll_ms);
            if *cat != target {
                *cat = target;
                scroll.offset = 0;
            }
            out.dirty = true;
            return out;
        }
    }

    if ui.interact(id::SET_RESET, l.reset_rect, ev) {
        *prefs = CameraPrefs::defaults();
        num_poll_ms.set_value(prefs.poll_interval_ms);
        num_poll_ms.focused = false;
        out.dirty = true;
        out.prefs_changed = true;
        out.filter_strip_default_toggled = Some(prefs.show_filter_strip);
        return out;
    }

    if scroll.interact_scrollbar(l.sb_track, ev) {
        out.dirty = true;
    }

    let (mx, my) = ev.coords();
    if !l.viewport.contains(mx, my) || l.sb_track.contains(mx, my) {
        if matches!(ev, PointerEvent::Down { button: 1, .. }) && num_poll_ms.focused {
            out.prefs_changed |= commit_numbers(prefs, num_poll_ms);
            out.dirty = true;
        }
        return out;
    }

    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

    match *cat {
        CameraSettingsCat::Capture => {
            let mut y = 10;
            let res_seg = trailing_rect(row_at(y, ROW_H), 252, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_RES_BASE, res_seg, 3, ev) {
                prefs.res_mode = (idx as u32).min(2);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let mode_seg = trailing_rect(row_at(y, ROW_H), 196, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_MODE_BASE, mode_seg, 2, ev) {
                prefs.default_video = idx == 1;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let tmr_seg = trailing_rect(row_at(y, ROW_H), 268, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_TIMER_BASE, tmr_seg, 4, ev) {
                prefs.timer_preset = TimerPreset::from_idx(idx);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_MIRROR, row_at(y, TOG_H), ev) {
                prefs.mirror_x = !prefs.mirror_x;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_AUTO_OPEN, row_at(y, TOG_H), ev) {
                prefs.auto_open_capture = !prefs.auto_open_capture;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        CameraSettingsCat::Viewfinder => {
            let mut y = 10;
            let scale_seg = trailing_rect(row_at(y, ROW_H), 196, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_SCALE_BASE, scale_seg, 2, ev) {
                prefs.scale_mode = ScaleMode::from_idx(idx);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let grid_seg = trailing_rect(row_at(y, ROW_H), 308, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_GRID_BASE, grid_seg, 4, ev) {
                prefs.grid_overlay = GridOverlay::from_idx(idx);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let poll_r = trailing_rect(row_at(y, ROW_H), 152, NUMBER_INPUT_HEIGHT);
            if num_poll_ms.is_over_field(poll_r, mx, my) {
                out.over_ibeam = true;
            }
            let (d, v) = num_poll_ms.interact(ui, id::ID_SET_NUM_POLL_BASE, poll_r, ev);
            out.dirty |= d;
            if let Some(ms) = v {
                prefs.poll_interval_ms = ms.clamp(33, 200);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_HUD, row_at(y, TOG_H), ev) {
                prefs.show_hud = !prefs.show_hud;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_FILTER_STRIP, row_at(y, TOG_H), ev) {
                prefs.show_filter_strip = !prefs.show_filter_strip;
                out.dirty = true;
                out.prefs_changed = true;
                out.filter_strip_default_toggled = Some(prefs.show_filter_strip);
            }
        }
        CameraSettingsCat::Effects => {
            let cards = filter_card_rects(x0, l.viewport.y + 34 - sy, l.content_w);
            for (idx, r) in cards.iter().enumerate() {
                if ui.interact(id::ID_SET_FILTER_CARD_BASE + idx as WidgetId, *r, ev) {
                    prefs.filter_id = idx as u32;
                    out.dirty = true;
                    out.prefs_changed = true;
                }
            }

            let mut y = 34 + FILTER_CARD_H + GAP + 10;
            if ui.interact(id::SET_TOG_FLASH, row_at(y, TOG_H), ev) {
                prefs.shutter_flash = !prefs.shutter_flash;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_SOUND, row_at(y, TOG_H), ev) {
                prefs.shutter_sound = !prefs.shutter_sound;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        CameraSettingsCat::Device => {
            let hw_card = row_at(10, 186);
            let btn_w = ((hw_card.w - 36) / 2).clamp(112, 184);
            let btn_y = hw_card.bottom() - 40;
            let btn_pic = Rect::new(hw_card.x + 12, btn_y, btn_w, 30);
            let btn_vid = Rect::new(btn_pic.right() + 10, btn_y, btn_w, 30);
            if ui.interact(id::SET_BTN_OPEN_PICTURES, btn_pic, ev) {
                out.open_pictures = true;
                out.dirty = true;
            }
            if ui.interact(id::SET_BTN_OPEN_VIDEOS, btn_vid, ev) {
                out.open_videos = true;
                out.dirty = true;
            }
        }
    }

    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    prefs: &CameraPrefs,
    cat: CameraSettingsCat,
    num_poll_ms: &NumberInput,
    status: Option<&CameraStatus>,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    // 1. Left Sidebar Card: top `< Back` pill + divider + `SETTINGS` + 4 categories
    draw_sidebar_panel_styled(canvas, theme, l.sidebar, SidebarStyle::Card);
    let back_lbl = loc.tr("camera.settings.back", "Back");
    draw_sidebar_back_pill(canvas, theme, ui, id::SET_BACK, l.back_rect, &back_lbl);
    draw_divider(
        canvas,
        theme,
        l.sidebar.x + 12,
        l.sidebar.y + 48,
        (l.sidebar.w - 24).max(16),
    );

    let sec_lbl = loc.tr("camera.settings.title", "SETTINGS");
    draw_sidebar_section_styled(
        canvas,
        theme,
        Rect::new(l.sidebar.x + 6, l.sidebar.y + 54, l.sidebar.w - 12, 24),
        &sec_lbl,
        SidebarStyle::Card,
    );

    let l_cap = loc.tr("camera.settings.cat_capture", "Capture");
    let l_vf = loc.tr("camera.settings.cat_viewfinder", "Viewfinder");
    let l_fx = loc.tr("camera.settings.cat_effects", "Effects & Audio");
    let l_dev = loc.tr("camera.settings.cat_device", "Device & Shortcuts");

    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_CAPTURE,
        l.cat_capture,
        &l_cap,
        IconId::Camera,
        cat == CameraSettingsCat::Capture,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_VIEWFINDER,
        l.cat_viewfinder,
        &l_vf,
        IconId::Display,
        cat == CameraSettingsCat::Viewfinder,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_EFFECTS,
        l.cat_effects,
        &l_fx,
        IconId::Sparkles,
        cat == CameraSettingsCat::Effects,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_DEVICE,
        l.cat_device,
        &l_dev,
        IconId::Info,
        cat == CameraSettingsCat::Device,
        false,
        SidebarStyle::Card,
    );

    // 2. Right Content Card
    draw_card(canvas, theme, l.content_card, 14);
    let (hdr_title, hdr_sub) = match cat {
        CameraSettingsCat::Capture => (
            l_cap,
            loc.tr(
                "camera.settings.capture_sub",
                "Configure output resolution, startup mode, timer, and mirror capture.",
            ),
        ),
        CameraSettingsCat::Viewfinder => (
            l_vf,
            loc.tr(
                "camera.settings.viewfinder_sub",
                "Adjust preview scaling, composition guides, HUD telemetry, and frame polling.",
            ),
        ),
        CameraSettingsCat::Effects => (
            l_fx,
            loc.tr(
                "camera.settings.effects_sub",
                "Pick live color grading filters, shutter flash pulse, and audio feedback.",
            ),
        ),
        CameraSettingsCat::Device => (
            l_dev,
            loc.tr(
                "camera.settings.device_sub",
                "Inspect connected UVC camera hardware, save locations, and shortcuts.",
            ),
        ),
    };
    draw_section_header(canvas, theme, l.hdr_rect, &hdr_title, Some(&hdr_sub));

    let reset_lbl = loc.tr("camera.settings.reset", "Reset Defaults");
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
        CameraSettingsCat::Capture => {
            let mut y = 10;

            let l_res = loc.tr("camera.settings.resolution", "Output Resolution");
            let r_res = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_res, &l_res, "", None, 260, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_RES_BASE,
                trailing_rect(r_res, 252, 32),
                &RES_LABELS,
                Some((prefs.res_mode as usize).min(2)),
            );
            y += ROW_H + GAP;

            let l_mode = loc.tr("camera.settings.startup_mode", "Startup Mode");
            let m0 = loc.tr("camera.photo", "Photo");
            let m1 = loc.tr("camera.video", "Video");
            let r_mode = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_mode, &l_mode, "", None, 204, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_MODE_BASE,
                trailing_rect(r_mode, 196, 32),
                &[m0.as_str(), m1.as_str()],
                Some(if prefs.default_video { 1 } else { 0 }),
            );
            y += ROW_H + GAP;

            let l_tmr = loc.tr("camera.settings.timer", "Self-Timer");
            let t0 = loc.tr("camera.off", "Off");
            let t1 = loc.tr("camera.timer_3s", "3s");
            let t2 = loc.tr("camera.timer_5s", "5s");
            let t3 = loc.tr("camera.timer_10s", "10s");
            let r_tmr = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_tmr, &l_tmr, "", None, 276, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_TIMER_BASE,
                trailing_rect(r_tmr, 268, 32),
                &[t0.as_str(), t1.as_str(), t2.as_str(), t3.as_str()],
                Some(prefs.timer_preset.idx()),
            );
            y += ROW_H + GAP;

            let l_mir = loc.tr("camera.settings.mirror", "Mirror Horizontally (Selfie Flip)");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_MIRROR,
                row_at(y, TOG_H),
                &l_mir,
                prefs.mirror_x,
            );
            y += TOG_H + GAP;

            let l_auto = loc.tr(
                "camera.settings.auto_open",
                "Open Capture Automatically After Saving",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_AUTO_OPEN,
                row_at(y, TOG_H),
                &l_auto,
                prefs.auto_open_capture,
            );
        }
        CameraSettingsCat::Viewfinder => {
            let mut y = 10;

            let l_sc = loc.tr("camera.settings.scale_mode", "Preview Scaling");
            let s0 = loc.tr("camera.scale_fit", "Fit");
            let s1 = loc.tr("camera.scale_fill", "Fill");
            let r_sc = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_sc, &l_sc, "", None, 204, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_SCALE_BASE,
                trailing_rect(r_sc, 196, 32),
                &[s0.as_str(), s1.as_str()],
                Some(prefs.scale_mode.idx()),
            );
            y += ROW_H + GAP;

            let l_gr = loc.tr("camera.settings.grid_overlay", "Composition Guide");
            let g0 = loc.tr("camera.off", "Off");
            let g1 = loc.tr("camera.grid_thirds", "3x3");
            let g2 = loc.tr("camera.grid_crosshair", "Crosshair");
            let g3 = loc.tr("camera.grid_golden", "Golden");
            let r_gr = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_gr, &l_gr, "", None, 316, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_GRID_BASE,
                trailing_rect(r_gr, 308, 32),
                &[g0.as_str(), g1.as_str(), g2.as_str(), g3.as_str()],
                Some(prefs.grid_overlay.idx()),
            );
            y += ROW_H + GAP;

            let l_poll = loc.tr("camera.settings.poll_ms", "Preview Poll Interval");
            let r_poll = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_poll, &l_poll, "", None, 160, false);
            num_poll_ms.draw(
                canvas,
                theme,
                ui,
                id::ID_SET_NUM_POLL_BASE,
                trailing_rect(r_poll, 152, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            let l_hud = loc.tr(
                "camera.settings.show_hud",
                "Show Live Resolution & FPS Telemetry HUD",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_HUD,
                row_at(y, TOG_H),
                &l_hud,
                prefs.show_hud,
            );
            y += TOG_H + GAP;

            let l_fs = loc.tr(
                "camera.settings.filter_strip",
                "Show Live Filter Strip on Startup",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_FILTER_STRIP,
                row_at(y, TOG_H),
                &l_fs,
                prefs.show_filter_strip,
            );
        }
        CameraSettingsCat::Effects => {
            let lbl_flt = loc.tr("camera.settings.color_filter", "Live Color Filter");
            canvas.draw_text_px(
                x0 + 2,
                l.viewport.y + 12 - sy,
                &lbl_flt,
                theme.text_muted,
                12,
                l.content_w,
            );

            let cards = filter_card_rects(x0, l.viewport.y + 34 - sy, l.content_w);
            for (idx, r) in cards.iter().enumerate() {
                let wid = id::ID_SET_FILTER_CARD_BASE + idx as WidgetId;
                let selected = prefs.filter_id as usize == idx;
                let hovered = ui.is_hovered(wid);
                let bg = if selected {
                    theme.accent.with_alpha(if theme.is_light { 34 } else { 44 })
                } else if hovered {
                    if theme.is_light {
                        Color::rgba(0, 0, 0, 12)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    }
                } else if theme.is_light {
                    Color::rgba(255, 255, 255, 130)
                } else {
                    theme.surface_alt.with_alpha(96)
                };
                let rim = if selected {
                    theme.accent
                } else if hovered {
                    theme.accent.with_alpha(128)
                } else if theme.is_light {
                    theme.border.with_alpha(86)
                } else {
                    Color::rgba(255, 255, 255, 24)
                };
                canvas.fill_rounded_rect(*r, 10, bg);
                canvas.stroke_rounded_rect(*r, 10, rim);

                // 3-tone color grading preview strip inside the card
                let (c0, c1, c2) = FILTER_SWATCHES[idx];
                let sw_box = Rect::new(r.x + 8, r.y + 9, (r.w - 16).max(24), 24);
                let part = (sw_box.w / 3).max(6);
                canvas.fill_rounded_rect(
                    Rect::new(sw_box.x, sw_box.y, part + 2, sw_box.h),
                    5,
                    Color(0xFF00_0000 | c0),
                );
                canvas.fill_rect(
                    Rect::new(sw_box.x + part, sw_box.y, part, sw_box.h),
                    Color(0xFF00_0000 | c1),
                );
                canvas.fill_rounded_rect(
                    Rect::new(
                        sw_box.x + part * 2 - 2,
                        sw_box.y,
                        (sw_box.w - part * 2 + 2).max(6),
                        sw_box.h,
                    ),
                    5,
                    Color(0xFF00_0000 | c2),
                );
                canvas.stroke_rounded_rect(sw_box, 5, Color::rgba(255, 255, 255, 36));

                let name = filter_label(loc, idx as u32);
                let fg = if selected {
                    if theme.is_light {
                        theme.accent.darken(12)
                    } else {
                        theme.accent.lighten(28)
                    }
                } else {
                    theme.text_primary
                };
                canvas.draw_text_centered(
                    Rect::new(r.x + 4, r.y + 39, (r.w - 8).max(16), 20),
                    &name,
                    fg,
                    1,
                );
            }

            let mut y = 34 + FILTER_CARD_H + GAP + 10;
            let l_flash = loc.tr("camera.settings.shutter_flash", "Shutter Flash Pulse");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_FLASH,
                row_at(y, TOG_H),
                &l_flash,
                prefs.shutter_flash,
            );
            y += TOG_H + GAP;

            let l_snd = loc.tr(
                "camera.settings.shutter_sound",
                "Shutter & Countdown Audio Cues",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_SOUND,
                row_at(y, TOG_H),
                &l_snd,
                prefs.shutter_sound,
            );
        }
        CameraSettingsCat::Device => {
            // Hardware & Storage Card
            let hw_card = row_at(10, 186);
            draw_card(canvas, theme, hw_card, 10);

            let (ready, hw_uvc, dev_name, stream_txt) = match status {
                Some(s) if s.driver_ready => (
                    true,
                    s.hw_uvc,
                    s.device_name.as_str(),
                    format!("{}x{} @ {} FPS", s.width, s.height, s.fps),
                ),
                _ => (
                    false,
                    false,
                    "camera_uvc.artdrv",
                    loc.tr("camera.no_driver", "Awaiting camera driver"),
                ),
            };

            let status_dot = if ready && hw_uvc {
                theme.ok_green
            } else if ready {
                theme.accent
            } else {
                theme.warn_amber
            };
            let status_lbl = if ready && hw_uvc {
                loc.tr("camera.status_uvc", "USB UVC Live")
            } else if ready {
                loc.tr("camera.status_virtual", "Virtual Driver Live")
            } else {
                loc.tr("camera.status_offline", "Standby / Offline")
            };

            let badge_w = (Canvas::measure_text_px(&status_lbl, 12) + 26).clamp(110, 180);
            let badge_r = Rect::new(hw_card.right() - badge_w - 12, hw_card.y + 10, badge_w, 24);
            canvas.fill_rounded_rect(badge_r, 8, status_dot.with_alpha(38));
            canvas.fill_circle(badge_r.x + 11, badge_r.y + 12, 4, status_dot);
            canvas.draw_text_px(
                badge_r.x + 20,
                badge_r.y + 5,
                &status_lbl,
                theme.text_primary,
                12,
                badge_r.w - 24,
            );

            let dev_hdr = loc.tr("camera.settings.device_hdr", "Camera Hardware");
            canvas.draw_text_px(
                hw_card.x + 12,
                hw_card.y + 13,
                &dev_hdr,
                theme.text_primary,
                14,
                (badge_r.x - hw_card.x - 18).max(60),
            );
            draw_divider(canvas, theme, hw_card.x + 12, hw_card.y + 40, hw_card.w - 24);

            let pic_dir = camera_service::pictures_dir();
            let vid_dir = camera_service::videos_dir();
            let info_rows = [
                (loc.tr("camera.settings.dev_name", "Device"), dev_name),
                (loc.tr("camera.settings.dev_stream", "Active Stream"), stream_txt.as_str()),
                (loc.tr("camera.settings.pic_dir", "Photos Folder"), pic_dir.as_str()),
                (loc.tr("camera.settings.vid_dir", "Videos Folder"), vid_dir.as_str()),
            ];
            let mut iy = hw_card.y + 48;
            for (k, v) in info_rows {
                canvas.draw_text_px(hw_card.x + 12, iy, &k, theme.text_muted, 12, 126);
                canvas.draw_text_px(
                    hw_card.x + 144,
                    iy,
                    v,
                    theme.text_primary,
                    12,
                    (hw_card.w - 156).max(60),
                );
                iy += 22;
            }

            let btn_w = ((hw_card.w - 36) / 2).clamp(112, 184);
            let btn_y = hw_card.bottom() - 40;
            let btn_pic = Rect::new(hw_card.x + 12, btn_y, btn_w, 30);
            let btn_vid = Rect::new(btn_pic.right() + 10, btn_y, btn_w, 30);
            let open_pic = loc.tr("camera.settings.open_pictures", "Open Pictures");
            let open_vid = loc.tr("camera.settings.open_videos", "Open Videos");
            draw_button(
                canvas,
                theme,
                ui,
                id::SET_BTN_OPEN_PICTURES,
                btn_pic,
                &open_pic,
                ButtonVariant::Standard,
                1,
            );
            draw_button(
                canvas,
                theme,
                ui,
                id::SET_BTN_OPEN_VIDEOS,
                btn_vid,
                &open_vid,
                ButtonVariant::Standard,
                1,
            );

            // Keyboard Shortcuts Card
            let entries = [
                ("Space", loc.tr("camera.sc_shutter", "Capture Photo / Toggle Recording")),
                ("M", loc.tr("camera.sc_mode", "Switch Photo & Video Mode")),
                ("G", loc.tr("camera.sc_grid", "Cycle Composition Guide")),
                ("F", loc.tr("camera.sc_filters", "Toggle Live Filter Strip")),
                ("R", loc.tr("camera.sc_mirror", "Toggle Horizontal Mirror")),
                ("Ctrl + ,", loc.tr("camera.sc_settings", "Open / Close Settings")),
                ("Esc", loc.tr("camera.sc_esc", "Cancel Timer or Close Overlay")),
            ];
            let list_h = (entries.len() as i32) * 30 + 14;
            let sc_card = row_at(10 + 186 + GAP, list_h);
            draw_card(canvas, theme, sc_card, 10);
            let mut ry = sc_card.y + 8;
            for (idx, (k, desc)) in entries.iter().enumerate() {
                if idx > 0 {
                    draw_divider(canvas, theme, sc_card.x + 12, ry - 2, sc_card.w - 24);
                }
                let pill_w = (Canvas::measure_text_px(k, 12) + 16).max(66);
                let pill_r = Rect::new(sc_card.x + 12, ry + 3, pill_w, 21);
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
                    12,
                    pill_w - 10,
                );
                canvas.draw_text_px(
                    pill_r.right() + 12,
                    ry + 6,
                    desc,
                    theme.text_primary,
                    13,
                    (sc_card.right() - pill_r.right() - 24).max(40),
                );
                ry += 30;
            }

            // About Strip
            let about_r = row_at(10 + 186 + GAP + list_h + GAP, 36);
            draw_card(canvas, theme, about_r, 10);
            let about_lbl = loc.tr(
                "camera.settings.about",
                "Artan Camera v1.0.0  -  UVC Photo & MJPEG Video Studio",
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
