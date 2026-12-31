//! # Photos Categorized Sidebar Settings View (`src/views/settings_view.rs`)
//!
//! Unified Artan OS 2-column frosted Settings layout with `SelectBox` for default
//! startup folder and `NumberInput` for zoom step and slideshow interval.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_option_row, draw_outline_icon, draw_section_header,
    draw_segmented_control, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, draw_toggle, ButtonVariant, Canvas, Color, IconId, NumberInput,
    PointerEvent, Rect, ScrollState, SegmentedControl, SelectBox, SidebarStyle, Theme, UiState,
    WidgetId, NUMBER_INPUT_HEIGHT, SELECT_BOX_HEIGHT, SIDEBAR_ITEM_HEIGHT,
};

use crate::id;
use crate::models::photo_model::{PhotosPrefs, PhotosSettingsCat, DEFAULT_DIR_CHOICES};

const CARD_HDR_H: i32 = 58;
const ROW_H: i32 = 48;
const TOG_H: i32 = 44;
const GAP: i32 = 8;

struct LayoutRects {
    sidebar: Rect,
    back_rect: Rect,
    cat_viewing: Rect,
    cat_gallery: Rect,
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
    let cat_viewing = Rect::new(item_x, sidebar.y + 82, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_gallery = Rect::new(item_x, cat_viewing.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_shortcuts = Rect::new(item_x, cat_gallery.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);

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
        cat_viewing,
        cat_gallery,
        cat_shortcuts,
        content_card,
        hdr_rect,
        reset_rect,
        viewport,
        sb_track,
        content_w,
    }
}

fn category_content_h(cat: PhotosSettingsCat) -> i32 {
    match cat {
        PhotosSettingsCat::Viewing => 10 + (ROW_H + GAP) * 3 + (TOG_H + GAP) * 2 + 16,
        PhotosSettingsCat::Gallery => 10 + (ROW_H + GAP) * 2 + (TOG_H + GAP) * 2 + 16,
        PhotosSettingsCat::Shortcuts => 10 + (9 * 30 + 14) + GAP + 38 + 16,
    }
}

fn trailing_rect(row: Rect, w: i32, h: i32) -> Rect {
    let actual_w = w.min((row.w * 56 / 100).max(108));
    Rect::new(
        row.right() - actual_w - 10,
        row.y + (row.h - h) / 2,
        actual_w,
        h,
    )
}

fn dir_select_rect(l: &LayoutRects, sy: i32) -> Rect {
    let row = Rect::new(l.viewport.x + 12, l.viewport.y + 10 - sy, l.content_w, ROW_H);
    trailing_rect(row, 224, SELECT_BOX_HEIGHT)
}

fn dir_labels(loc: &LocaleCatalog) -> Vec<String> {
    vec![
        loc.tr("photos.settings.dir_pictures", "Pictures"),
        loc.tr("photos.settings.dir_wallpapers", "Wallpapers"),
        loc.tr("photos.settings.dir_sys_images", "System Images"),
        loc.tr("photos.settings.dir_screenshots", "Screenshots"),
    ]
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
    prefs: &mut PhotosPrefs,
    num_zoom_step: &mut NumberInput,
    num_slide_secs: &mut NumberInput,
) -> bool {
    let mut changed = false;
    if num_zoom_step.commit() {
        prefs.zoom_step_pct = num_zoom_step.value.clamp(5, 50);
        changed = true;
    }
    if num_slide_secs.commit() {
        prefs.slideshow_secs = num_slide_secs.value.clamp(1, 30);
        changed = true;
    }
    changed
}

/// Returns `(consumed, prefs_changed)`.
pub fn handle_settings_key(
    prefs: &mut PhotosPrefs,
    cat: PhotosSettingsCat,
    sel_default_dir: &mut SelectBox,
    num_zoom_step: &mut NumberInput,
    num_slide_secs: &mut NumberInput,
    ch: char,
) -> (bool, bool) {
    if cat == PhotosSettingsCat::Viewing && sel_default_dir.open {
        let (consumed, picked) = sel_default_dir.on_key(DEFAULT_DIR_CHOICES, ch);
        if let Some(idx) = picked {
            prefs.default_dir_idx = idx.min(DEFAULT_DIR_CHOICES - 1);
            return (true, true);
        }
        if consumed {
            return (true, false);
        }
    }
    if cat == PhotosSettingsCat::Viewing && num_zoom_step.focused {
        let (c, v) = num_zoom_step.handle_key(ch);
        if c {
            if let Some(step) = v {
                prefs.zoom_step_pct = step.clamp(5, 50);
                return (true, true);
            }
            return (true, false);
        }
    }
    if cat == PhotosSettingsCat::Gallery && num_slide_secs.focused {
        let (c, v) = num_slide_secs.handle_key(ch);
        if c {
            if let Some(secs) = v {
                prefs.slideshow_secs = secs.clamp(1, 30);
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
    cat: PhotosSettingsCat,
    prefs: &mut PhotosPrefs,
    sel_default_dir: &mut SelectBox,
    num_zoom_step: &mut NumberInput,
    num_slide_secs: &mut NumberInput,
    scroll: &mut ScrollState,
    mx: i32,
    my: i32,
    delta_y: i32,
) -> (bool, bool) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    if cat == PhotosSettingsCat::Viewing && sel_default_dir.open {
        let anchor = dir_select_rect(&l, scroll.offset);
        return (
            sel_default_dir.on_scroll(anchor, DEFAULT_DIR_CHOICES, area, mx, my, delta_y),
            false,
        );
    }

    if l.viewport.contains(mx, my) {
        let sy = scroll.offset;
        let x0 = l.viewport.x + 12;
        match cat {
            PhotosSettingsCat::Viewing => {
                let row_y = 10 + (ROW_H + GAP) * 2;
                let row = Rect::new(x0, l.viewport.y + row_y - sy, l.content_w, ROW_H);
                let r_num = trailing_rect(row, 144, NUMBER_INPUT_HEIGHT);
                if let Some(step) = num_zoom_step.scroll_wheel(r_num, mx, my, delta_y) {
                    prefs.zoom_step_pct = step.clamp(5, 50);
                    return (true, true);
                }
            }
            PhotosSettingsCat::Gallery => {
                let row_y = 10;
                let row = Rect::new(x0, l.viewport.y + row_y - sy, l.content_w, ROW_H);
                let r_num = trailing_rect(row, 144, NUMBER_INPUT_HEIGHT);
                if let Some(secs) = num_slide_secs.scroll_wheel(r_num, mx, my, delta_y) {
                    prefs.slideshow_secs = secs.clamp(1, 30);
                    return (true, true);
                }
            }
            PhotosSettingsCat::Shortcuts => {}
        }
    }

    (scroll.scroll_wheel(delta_y, 38), false)
}

pub struct PhotosSettingsPointerOut {
    pub dirty: bool,
    pub over_ibeam: bool,
    pub close_settings: bool,
    pub prefs_changed: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn handle_settings_pointer(
    area: Rect,
    ui: &mut UiState,
    prefs: &mut PhotosPrefs,
    cat: &mut PhotosSettingsCat,
    sel_default_dir: &mut SelectBox,
    num_zoom_step: &mut NumberInput,
    num_slide_secs: &mut NumberInput,
    scroll: &mut ScrollState,
    ev: PointerEvent,
) -> PhotosSettingsPointerOut {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(*cat), l.viewport.h);

    let mut out = PhotosSettingsPointerOut {
        dirty: false,
        over_ibeam: false,
        close_settings: false,
        prefs_changed: false,
    };

    // 1. Open SelectBox intercepts pointer events first
    if *cat == PhotosSettingsCat::Viewing && sel_default_dir.open {
        let anchor = dir_select_rect(&l, scroll.offset);
        let (consumed, picked) = sel_default_dir.interact(anchor, DEFAULT_DIR_CHOICES, area, ev);
        if let Some(idx) = picked {
            prefs.default_dir_idx = idx.min(DEFAULT_DIR_CHOICES - 1);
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
        sel_default_dir.open = false;
        out.prefs_changed |= commit_numbers(prefs, num_zoom_step, num_slide_secs);
        out.dirty = true;
        out.close_settings = true;
        return out;
    }

    for (cid, rect, target) in [
        (id::SET_CAT_VIEWING, l.cat_viewing, PhotosSettingsCat::Viewing),
        (id::SET_CAT_GALLERY, l.cat_gallery, PhotosSettingsCat::Gallery),
        (
            id::SET_CAT_SHORTCUTS,
            l.cat_shortcuts,
            PhotosSettingsCat::Shortcuts,
        ),
    ] {
        if ui.interact(cid, rect, ev) {
            sel_default_dir.open = false;
            out.prefs_changed |= commit_numbers(prefs, num_zoom_step, num_slide_secs);
            if *cat != target {
                *cat = target;
                scroll.offset = 0;
            }
            out.dirty = true;
            return out;
        }
    }

    if ui.interact(id::SET_RESET, l.reset_rect, ev) {
        *prefs = PhotosPrefs::defaults();
        sel_default_dir.selected = prefs.default_dir_idx;
        sel_default_dir.open = false;
        sel_default_dir.hovered = None;
        num_zoom_step.set_value(prefs.zoom_step_pct);
        num_zoom_step.focused = false;
        num_slide_secs.set_value(prefs.slideshow_secs);
        num_slide_secs.focused = false;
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
            && (num_zoom_step.focused || num_slide_secs.focused)
        {
            out.prefs_changed |= commit_numbers(prefs, num_zoom_step, num_slide_secs);
            out.dirty = true;
        }
        return out;
    }

    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

    match *cat {
        PhotosSettingsCat::Viewing => {
            let mut y = 10;
            let anchor = trailing_rect(row_at(y, ROW_H), 224, SELECT_BOX_HEIGHT);
            let (d_sel, picked) = sel_default_dir.interact(anchor, DEFAULT_DIR_CHOICES, area, ev);
            out.dirty |= d_sel;
            if let Some(idx) = picked {
                prefs.default_dir_idx = idx.min(DEFAULT_DIR_CHOICES - 1);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let seg_r = trailing_rect(row_at(y, ROW_H), 232, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_START_MODE, seg_r, 2, ev) {
                prefs.start_in_grid = idx == 1;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let r_num = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_zoom_step.is_over_field(r_num, mx, my) {
                out.over_ibeam = true;
            }
            let (d, v) = num_zoom_step.interact(ui, id::ID_SET_NUM_ZOOM_BASE, r_num, ev);
            out.dirty |= d;
            if let Some(step) = v {
                prefs.zoom_step_pct = step.clamp(5, 50);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_CHECKER, row_at(y, TOG_H), ev) {
                prefs.show_checkerboard = !prefs.show_checkerboard;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_START_INFO, row_at(y, TOG_H), ev) {
                prefs.open_info_on_start = !prefs.open_info_on_start;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        PhotosSettingsCat::Gallery => {
            let mut y = 10;
            let r_num = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_slide_secs.is_over_field(r_num, mx, my) {
                out.over_ibeam = true;
            }
            let (d, v) = num_slide_secs.interact(ui, id::ID_SET_NUM_SLIDE_BASE, r_num, ev);
            out.dirty |= d;
            if let Some(secs) = v {
                prefs.slideshow_secs = secs.clamp(1, 30);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_SLIDE_LOOP, row_at(y, TOG_H), ev) {
                prefs.slideshow_loop = !prefs.slideshow_loop;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            let seg_r = trailing_rect(row_at(y, ROW_H), 268, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_THUMB_SIZE, seg_r, 3, ev) {
                prefs.thumb_size_idx = idx.min(2);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_WP_NOTIFY, row_at(y, TOG_H), ev) {
                prefs.notify_wallpaper = !prefs.notify_wallpaper;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        PhotosSettingsCat::Shortcuts => {}
    }

    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    prefs: &PhotosPrefs,
    cat: PhotosSettingsCat,
    sel_default_dir: &SelectBox,
    num_zoom_step: &NumberInput,
    num_slide_secs: &NumberInput,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    // Left Sidebar Card
    draw_sidebar_panel_styled(canvas, theme, l.sidebar, SidebarStyle::Card);
    let back_lbl = loc.tr("photos.settings.back", "Back");
    draw_sidebar_back_pill(canvas, theme, ui, id::SET_BACK, l.back_rect, &back_lbl);
    draw_divider(
        canvas,
        theme,
        l.sidebar.x + 12,
        l.sidebar.y + 48,
        (l.sidebar.w - 24).max(16),
    );

    let sec_lbl = loc.tr("photos.settings.title", "SETTINGS");
    draw_sidebar_section_styled(
        canvas,
        theme,
        Rect::new(l.sidebar.x + 6, l.sidebar.y + 54, l.sidebar.w - 12, 24),
        &sec_lbl,
        SidebarStyle::Card,
    );

    let l_view = loc.tr("photos.settings.cat_viewing", "Viewing");
    let l_gal = loc.tr("photos.settings.cat_gallery", "Gallery & Slideshow");
    let l_keys = loc.tr("photos.settings.cat_shortcuts", "Shortcuts");

    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_VIEWING,
        l.cat_viewing,
        &l_view,
        IconId::Eye,
        cat == PhotosSettingsCat::Viewing,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_GALLERY,
        l.cat_gallery,
        &l_gal,
        IconId::GridView,
        cat == PhotosSettingsCat::Gallery,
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
        cat == PhotosSettingsCat::Shortcuts,
        false,
        SidebarStyle::Card,
    );

    // Right Content Card
    draw_card(canvas, theme, l.content_card, 14);
    let (hdr_title, hdr_sub) = match cat {
        PhotosSettingsCat::Viewing => (
            l_view,
            loc.tr(
                "photos.settings.viewing_sub",
                "Default folder, startup mode, zoom step, checkerboard, and inspector panel.",
            ),
        ),
        PhotosSettingsCat::Gallery => (
            l_gal,
            loc.tr(
                "photos.settings.gallery_sub",
                "Configure slideshow timing, gallery thumbnail density, and wallpaper alerts.",
            ),
        ),
        PhotosSettingsCat::Shortcuts => (
            l_keys,
            loc.tr(
                "photos.settings.shortcuts_sub",
                "Keyboard shortcuts and Photos Studio version details.",
            ),
        ),
    };
    draw_section_header(canvas, theme, l.hdr_rect, &hdr_title, Some(&hdr_sub));

    let reset_lbl = loc.tr("photos.settings.reset", "Reset Defaults");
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
    let mut dir_anchor = Rect::default();
    let d_labels = if cat == PhotosSettingsCat::Viewing {
        dir_labels(loc)
    } else {
        Vec::new()
    };

    canvas.set_clip(Some(l.viewport));

    match cat {
        PhotosSettingsCat::Viewing => {
            let mut y = 10;
            let r_dir = row_at(y, ROW_H);
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r_dir,
                &loc.tr("photos.settings.default_dir", "Default Startup Folder"),
                "",
                None,
                232,
                false,
            );
            dir_anchor = trailing_rect(r_dir, 224, SELECT_BOX_HEIGHT);
            let cur_lbl = d_labels
                .get(prefs.default_dir_idx)
                .map(|s| s.as_str())
                .unwrap_or("Pictures");
            let hov = dir_anchor.contains(ui.mouse_x, ui.mouse_y) && !sel_default_dir.open;
            sel_default_dir.draw_header(canvas, theme, dir_anchor, cur_lbl, hov);
            y += ROW_H + GAP;

            let r_mode = row_at(y, ROW_H);
            let m0 = loc.tr("photos.mode_single", "Single Photo");
            let m1 = loc.tr("photos.mode_grid", "Gallery Grid");
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r_mode,
                &loc.tr("photos.settings.start_mode", "Startup View Mode"),
                "",
                None,
                240,
                false,
            );
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_START_MODE,
                trailing_rect(r_mode, 232, 32),
                &[m0.as_str(), m1.as_str()],
                Some(if prefs.start_in_grid { 1 } else { 0 }),
            );
            y += ROW_H + GAP;

            let r_zoom = row_at(y, ROW_H);
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r_zoom,
                &loc.tr("photos.settings.zoom_step", "Zoom Wheel Step"),
                "",
                None,
                152,
                false,
            );
            num_zoom_step.draw(
                canvas,
                theme,
                ui,
                id::ID_SET_NUM_ZOOM_BASE,
                trailing_rect(r_zoom, 144, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_CHECKER,
                row_at(y, TOG_H),
                &loc.tr(
                    "photos.settings.checkerboard",
                    "Show Transparency Checkerboard",
                ),
                prefs.show_checkerboard,
            );
            y += TOG_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_START_INFO,
                row_at(y, TOG_H),
                &loc.tr(
                    "photos.settings.start_info",
                    "Open Photo Info Panel on Startup",
                ),
                prefs.open_info_on_start,
            );
        }
        PhotosSettingsCat::Gallery => {
            let mut y = 10;
            let r_sl = row_at(y, ROW_H);
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r_sl,
                &loc.tr("photos.settings.slide_secs", "Slideshow Interval"),
                "",
                None,
                152,
                false,
            );
            num_slide_secs.draw(
                canvas,
                theme,
                ui,
                id::ID_SET_NUM_SLIDE_BASE,
                trailing_rect(r_sl, 144, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_SLIDE_LOOP,
                row_at(y, TOG_H),
                &loc.tr("photos.settings.slide_loop", "Loop Slideshow Continuously"),
                prefs.slideshow_loop,
            );
            y += TOG_H + GAP;

            let r_th = row_at(y, ROW_H);
            let t0 = loc.tr("photos.settings.thumb_s", "Small");
            let t1 = loc.tr("photos.settings.thumb_m", "Medium");
            let t2 = loc.tr("photos.settings.thumb_l", "Large");
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r_th,
                &loc.tr("photos.settings.thumb_size", "Gallery Thumbnail Size"),
                "",
                None,
                276,
                false,
            );
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_THUMB_SIZE,
                trailing_rect(r_th, 268, 32),
                &[t0.as_str(), t1.as_str(), t2.as_str()],
                Some(prefs.thumb_size_idx.min(2)),
            );
            y += ROW_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_WP_NOTIFY,
                row_at(y, TOG_H),
                &loc.tr(
                    "photos.settings.wp_notify",
                    "Show Notification When Setting Wallpaper",
                ),
                prefs.notify_wallpaper,
            );
        }
        PhotosSettingsCat::Shortcuts => {
            let entries = [
                ("Left / Right", loc.tr("photos.sc.nav", "Previous / Next Photo")),
                ("+ / - / 0", loc.tr("photos.sc.zoom", "Zoom In / Out / Reset Fit")),
                ("R / E", loc.tr("photos.sc.rotate", "Rotate 90° CW / CCW")),
                ("H / V", loc.tr("photos.sc.flip", "Flip Horizontal / Vertical")),
                ("G", loc.tr("photos.sc.grid", "Toggle Gallery Grid View")),
                ("I", loc.tr("photos.sc.info", "Toggle Photo Info Inspector")),
                ("Space", loc.tr("photos.sc.slide", "Start / Stop Slideshow")),
                ("Ctrl + O", loc.tr("photos.sc.open", "Open Image or Folder")),
                ("Ctrl + ,", loc.tr("photos.sc.settings", "Open / Close Settings")),
            ];
            let list_h = (entries.len() as i32) * 30 + 12;
            let card_r = row_at(10, list_h);
            draw_card(canvas, theme, card_r, 10);
            let mut ry = card_r.y + 7;
            for (idx, (k, desc)) in entries.iter().enumerate() {
                if idx > 0 {
                    draw_divider(canvas, theme, card_r.x + 12, ry - 2, card_r.w - 24);
                }
                let pill_w = (Canvas::measure_text_px(k, 12) + 16).max(86);
                let pill_r = Rect::new(card_r.x + 12, ry + 3, pill_w, 21);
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
                canvas.draw_text(
                    pill_r.right() + 12,
                    ry + 5,
                    desc,
                    theme.text_primary,
                    (card_r.right() - pill_r.right() - 24).max(40),
                );
                ry += 30;
            }

            let about_r = row_at(10 + list_h + GAP, 36);
            draw_card(canvas, theme, about_r, 10);
            let about_lbl = loc.tr(
                "photos.settings.about",
                "Artan Photos v1.0.0  -  8-Format Studio Lightbox & Gallery",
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

    if cat == PhotosSettingsCat::Viewing && sel_default_dir.open {
        sel_default_dir.draw_popup(canvas, theme, dir_anchor, &d_labels, area);
    }
}
