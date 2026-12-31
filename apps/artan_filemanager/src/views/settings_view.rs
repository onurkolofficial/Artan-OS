//! # File Manager Categorized Sidebar Settings View (`src/views/settings_view.rs`)
//!
//! Unified Artan OS 2-column frosted Settings layout matching Notepad & Terminal:
//! - Left Sidebar Card: top `< Back` pill + divider + `SETTINGS` + 4 categories
//!   (Appearance, Files & Navigation, Sorting & Cache, Shortcuts)
//! - Right Content Card: section header + `Reset Defaults` + clipped scrollable rows
//!   using `NumberInput`, `SegmentedControl`, and `Toggle`.

use alloc::format;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_option_row, draw_outline_icon, draw_section_header,
    draw_segmented_control, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, draw_toggle, ButtonVariant, Canvas, Color, IconId, NumberInput,
    PointerEvent, Rect, ScrollState, SegmentedControl, SidebarStyle, Theme, UiState, WidgetId,
    NUMBER_INPUT_HEIGHT, SIDEBAR_ITEM_HEIGHT,
};

use crate::id;
use crate::models::file_model::{FmPrefs, FmSettingsCat, StartupFolderMode};

const CARD_HDR_H: i32 = 58;
const ROW_H: i32 = 48;
const GAP: i32 = 8;

struct LayoutRects {
    sidebar: Rect,
    back_rect: Rect,
    cat_app: Rect,
    cat_files: Rect,
    cat_sort: Rect,
    cat_keys: Rect,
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
    let cat_app = Rect::new(item_x, sidebar.y + 82, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_files = Rect::new(item_x, cat_app.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_sort = Rect::new(item_x, cat_files.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_keys = Rect::new(item_x, cat_sort.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);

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
        cat_app,
        cat_files,
        cat_sort,
        cat_keys,
        content_card,
        hdr_rect,
        reset_rect,
        viewport,
        sb_track,
        content_w,
    }
}

fn category_content_h(cat: FmSettingsCat) -> i32 {
    match cat {
        FmSettingsCat::Appearance => 10 + (ROW_H + GAP) * 3 + (44 + GAP) + 12,
        FmSettingsCat::Files => 10 + (44 + GAP) * 3 + (ROW_H + GAP) + 12,
        FmSettingsCat::Sorting => 10 + (ROW_H + GAP) * 4 + 12,
        FmSettingsCat::Shortcuts => 10 + 9 * 32 + 16 + 48,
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

fn commit_all_numbers(
    prefs: &mut FmPrefs,
    num_grid_tile: &mut NumberInput,
    num_row_height: &mut NumberInput,
    num_cache_limit: &mut NumberInput,
) -> bool {
    let mut changed = false;
    if num_grid_tile.commit() {
        prefs.grid_tile_size = num_grid_tile.value.clamp(96, 200);
        changed = true;
    }
    if num_row_height.commit() {
        prefs.table_row_height = num_row_height.value.clamp(28, 52);
        changed = true;
    }
    if num_cache_limit.commit() {
        prefs.thumb_cache_limit = num_cache_limit.value.clamp(8, 64);
        changed = true;
    }
    changed
}

/// Returns `(consumed, prefs_changed)`.
pub fn handle_settings_key(
    prefs: &mut FmPrefs,
    cat: FmSettingsCat,
    num_grid_tile: &mut NumberInput,
    num_row_height: &mut NumberInput,
    num_cache_limit: &mut NumberInput,
    ch: char,
) -> (bool, bool) {
    match cat {
        FmSettingsCat::Appearance => {
            let (c1, v1) = num_grid_tile.handle_key(ch);
            if c1 {
                if let Some(v) = v1 {
                    prefs.grid_tile_size = v.clamp(96, 200);
                    return (true, true);
                }
                return (true, false);
            }
            let (c2, v2) = num_row_height.handle_key(ch);
            if c2 {
                if let Some(v) = v2 {
                    prefs.table_row_height = v.clamp(28, 52);
                    return (true, true);
                }
                return (true, false);
            }
        }
        FmSettingsCat::Sorting => {
            let (c3, v3) = num_cache_limit.handle_key(ch);
            if c3 {
                if let Some(v) = v3 {
                    prefs.thumb_cache_limit = v.clamp(8, 64);
                    return (true, true);
                }
                return (true, false);
            }
        }
        _ => {}
    }
    (false, false)
}

/// Returns `(dirty, prefs_changed)`.
#[allow(clippy::too_many_arguments)]
pub fn scroll_settings_wheel(
    area: Rect,
    cat: FmSettingsCat,
    prefs: &mut FmPrefs,
    num_grid_tile: &mut NumberInput,
    num_row_height: &mut NumberInput,
    num_cache_limit: &mut NumberInput,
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
            FmSettingsCat::Appearance => {
                let r_tile =
                    trailing_rect(row_at(10 + ROW_H + GAP, ROW_H), 144, NUMBER_INPUT_HEIGHT);
                if let Some(v) = num_grid_tile.scroll_wheel(r_tile, mx, my, delta_y) {
                    prefs.grid_tile_size = v.clamp(96, 200);
                    return (true, true);
                }
                let r_row = trailing_rect(
                    row_at(10 + (ROW_H + GAP) * 2, ROW_H),
                    144,
                    NUMBER_INPUT_HEIGHT,
                );
                if let Some(v) = num_row_height.scroll_wheel(r_row, mx, my, delta_y) {
                    prefs.table_row_height = v.clamp(28, 52);
                    return (true, true);
                }
            }
            FmSettingsCat::Sorting => {
                let r_cache = trailing_rect(
                    row_at(10 + (ROW_H + GAP) * 2, ROW_H),
                    144,
                    NUMBER_INPUT_HEIGHT,
                );
                if let Some(v) = num_cache_limit.scroll_wheel(r_cache, mx, my, delta_y) {
                    prefs.thumb_cache_limit = v.clamp(8, 64);
                    return (true, true);
                }
            }
            _ => {}
        }
    }

    (scroll.scroll_wheel(delta_y, 38), false)
}

pub struct FmSettingsPointerOut {
    pub dirty: bool,
    pub over_ibeam: bool,
    pub close_settings: bool,
    pub prefs_changed: bool,
    pub clear_cache: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn handle_settings_pointer(
    area: Rect,
    ui: &mut UiState,
    prefs: &mut FmPrefs,
    cat: &mut FmSettingsCat,
    num_grid_tile: &mut NumberInput,
    num_row_height: &mut NumberInput,
    num_cache_limit: &mut NumberInput,
    scroll: &mut ScrollState,
    ev: PointerEvent,
) -> FmSettingsPointerOut {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(*cat), l.viewport.h);

    let mut out = FmSettingsPointerOut {
        dirty: false,
        over_ibeam: false,
        close_settings: false,
        prefs_changed: false,
        clear_cache: false,
    };

    // Sidebar top `< Back` + 4 categories
    if ui.interact(id::SET_BACK, l.back_rect, ev) {
        out.prefs_changed |= commit_all_numbers(prefs, num_grid_tile, num_row_height, num_cache_limit);
        out.dirty = true;
        out.close_settings = true;
        return out;
    }
    for (cid, rect, target) in [
        (id::SET_CAT_APPEARANCE, l.cat_app, FmSettingsCat::Appearance),
        (id::SET_CAT_FILES, l.cat_files, FmSettingsCat::Files),
        (id::SET_CAT_SORTING, l.cat_sort, FmSettingsCat::Sorting),
        (id::SET_CAT_SHORTCUTS, l.cat_keys, FmSettingsCat::Shortcuts),
    ] {
        if ui.interact(cid, rect, ev) {
            out.prefs_changed |=
                commit_all_numbers(prefs, num_grid_tile, num_row_height, num_cache_limit);
            if *cat != target {
                *cat = target;
                scroll.offset = 0;
            }
            out.dirty = true;
            return out;
        }
    }

    // Top-right Reset Defaults button
    if ui.interact(id::SET_RESET, l.reset_rect, ev) {
        *prefs = FmPrefs::defaults();
        num_grid_tile.set_value(prefs.grid_tile_size);
        num_grid_tile.focused = false;
        num_row_height.set_value(prefs.table_row_height);
        num_row_height.focused = false;
        num_cache_limit.set_value(prefs.thumb_cache_limit);
        num_cache_limit.focused = false;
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
            && (num_grid_tile.focused || num_row_height.focused || num_cache_limit.focused)
        {
            out.prefs_changed |=
                commit_all_numbers(prefs, num_grid_tile, num_row_height, num_cache_limit);
            out.dirty = true;
        }
        return out;
    }

    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

    match *cat {
        FmSettingsCat::Appearance => {
            let mut y = 10;
            // 1. Default View Mode
            let view_seg = trailing_rect(row_at(y, ROW_H), 192, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_VIEW_MODE_BASE, view_seg, 2, ev) {
                prefs.default_grid_view = idx == 1;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            // 2. Grid Tile Size (NumberInput 96..=200px)
            let tile_r = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_grid_tile.is_over_field(tile_r, mx, my) {
                out.over_ibeam = true;
            }
            let (d1, v1) = num_grid_tile.interact(ui, id::NUM_GRID_TILE_BASE, tile_r, ev);
            out.dirty |= d1;
            if let Some(v) = v1 {
                prefs.grid_tile_size = v.clamp(96, 200);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            // 3. Details Row Height (NumberInput 28..=52px)
            let rh_r = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_row_height.is_over_field(rh_r, mx, my) {
                out.over_ibeam = true;
            }
            let (d2, v2) = num_row_height.interact(ui, id::NUM_ROW_HEIGHT_BASE, rh_r, ev);
            out.dirty |= d2;
            if let Some(v) = v2 {
                prefs.table_row_height = v.clamp(28, 52);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            // 4. Show Image Thumbnails
            if ui.interact(id::SET_TOG_THUMBS, row_at(y, 44), ev) {
                prefs.show_thumbnails = !prefs.show_thumbnails;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        FmSettingsCat::Files => {
            let mut y = 10;
            if ui.interact(id::SET_TOG_HIDDEN, row_at(y, 44), ev) {
                prefs.show_hidden = !prefs.show_hidden;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += 44 + GAP;

            if ui.interact(id::SET_TOG_DIRS_FIRST, row_at(y, 44), ev) {
                prefs.folders_first = !prefs.folders_first;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += 44 + GAP;

            if ui.interact(id::SET_TOG_CONFIRM_TRASH, row_at(y, 44), ev) {
                prefs.confirm_trash = !prefs.confirm_trash;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += 44 + GAP;

            let start_seg = trailing_rect(row_at(y, ROW_H), 252, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_STARTUP_BASE, start_seg, 3, ev) {
                prefs.startup_mode = StartupFolderMode::from_idx(idx);
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        FmSettingsCat::Sorting => {
            let mut y = 10;
            let col_seg = trailing_rect(row_at(y, ROW_H), 268, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_SORT_COL_BASE, col_seg, 4, ev) {
                prefs.default_sort_col = idx.min(3);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let dir_seg = trailing_rect(row_at(y, ROW_H), 210, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_SORT_DIR_BASE, dir_seg, 2, ev) {
                prefs.default_sort_asc = idx == 0;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let cache_r = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_cache_limit.is_over_field(cache_r, mx, my) {
                out.over_ibeam = true;
            }
            let (d3, v3) = num_cache_limit.interact(ui, id::NUM_CACHE_LIMIT_BASE, cache_r, ev);
            out.dirty |= d3;
            if let Some(v) = v3 {
                prefs.thumb_cache_limit = v.clamp(8, 64);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let clr_btn = trailing_rect(row_at(y, ROW_H), 124, 32);
            if ui.interact(id::SET_BTN_CLEAR_CACHE, clr_btn, ev) {
                out.dirty = true;
                out.clear_cache = true;
            }
        }
        FmSettingsCat::Shortcuts => {}
    }

    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    prefs: &FmPrefs,
    cat: FmSettingsCat,
    num_grid_tile: &NumberInput,
    num_row_height: &NumberInput,
    num_cache_limit: &NumberInput,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
    cached_thumbs: usize,
    cache_cleared_note: bool,
) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    // 1. Left Sidebar Card: Top `< Back` + divider + `SETTINGS` + 4 categories
    draw_sidebar_panel_styled(canvas, theme, l.sidebar, SidebarStyle::Card);
    let back_lbl = loc.tr("filemanager.settings.back", "Back");
    draw_sidebar_back_pill(canvas, theme, ui, id::SET_BACK, l.back_rect, &back_lbl);
    draw_divider(
        canvas,
        theme,
        l.sidebar.x + 12,
        l.sidebar.y + 48,
        (l.sidebar.w - 24).max(16),
    );

    let sec_lbl = loc.tr("filemanager.settings.title", "SETTINGS");
    draw_sidebar_section_styled(
        canvas,
        theme,
        Rect::new(l.sidebar.x + 6, l.sidebar.y + 54, l.sidebar.w - 12, 24),
        &sec_lbl,
        SidebarStyle::Card,
    );

    let l_app = loc.tr("filemanager.settings.cat_appearance", "Appearance");
    let l_files = loc.tr("filemanager.settings.cat_files", "Files & Navigation");
    let l_sort = loc.tr("filemanager.settings.cat_sorting", "Sorting & Cache");
    let l_keys = loc.tr("filemanager.settings.cat_shortcuts", "Shortcuts");

    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_APPEARANCE,
        l.cat_app,
        &l_app,
        IconId::Palette,
        cat == FmSettingsCat::Appearance,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_FILES,
        l.cat_files,
        &l_files,
        IconId::Folder,
        cat == FmSettingsCat::Files,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_SORTING,
        l.cat_sort,
        &l_sort,
        IconId::Sliders,
        cat == FmSettingsCat::Sorting,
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
        cat == FmSettingsCat::Shortcuts,
        false,
        SidebarStyle::Card,
    );

    // 2. Right Content Card
    draw_card(canvas, theme, l.content_card, 14);
    let (hdr_title, hdr_sub) = match cat {
        FmSettingsCat::Appearance => (
            l_app.clone(),
            loc.tr(
                "filemanager.settings.appearance_sub",
                "Customize default view layout, tile size, row height, and image previews.",
            ),
        ),
        FmSettingsCat::Files => (
            l_files.clone(),
            loc.tr(
                "filemanager.settings.files_sub",
                "Manage hidden files, folder grouping, trash confirmations, and startup path.",
            ),
        ),
        FmSettingsCat::Sorting => (
            l_sort.clone(),
            loc.tr(
                "filemanager.settings.sorting_sub",
                "Set default sort criteria and thumbnail memory cache limits.",
            ),
        ),
        FmSettingsCat::Shortcuts => (
            l_keys.clone(),
            loc.tr(
                "filemanager.settings.shortcuts_sub",
                "Keyboard shortcuts and application version details.",
            ),
        ),
    };
    draw_section_header(canvas, theme, l.hdr_rect, &hdr_title, Some(&hdr_sub));

    let reset_lbl = loc.tr("filemanager.settings.reset", "Reset Defaults");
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
        FmSettingsCat::Appearance => {
            let mut y = 10;
            let l_vm = loc.tr("filemanager.settings.view_mode", "Default View Mode");
            let l_det = loc.tr("filemanager.tip.table_view", "Details");
            let l_grd = loc.tr("filemanager.tip.grid_view", "Grid");
            let r_vm = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_vm, &l_vm, "", None, 200, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_VIEW_MODE_BASE,
                trailing_rect(r_vm, 192, 32),
                &[l_det.as_str(), l_grd.as_str()],
                Some(if prefs.default_grid_view { 1 } else { 0 }),
            );
            y += ROW_H + GAP;

            let l_tile = loc.tr("filemanager.settings.grid_tile_size", "Grid Tile Size");
            let r_tile = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_tile, &l_tile, "", None, 152, false);
            num_grid_tile.draw(
                canvas,
                theme,
                ui,
                id::NUM_GRID_TILE_BASE,
                trailing_rect(r_tile, 144, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            let l_rh = loc.tr("filemanager.settings.row_height", "Details Row Height");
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

            let l_th = loc.tr("filemanager.settings.show_thumbs", "Show Image Thumbnails");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_THUMBS,
                row_at(y, 44),
                &l_th,
                prefs.show_thumbnails,
            );
        }
        FmSettingsCat::Files => {
            let mut y = 10;
            let l_hid = loc.tr("filemanager.menu.show_hidden", "Show Hidden Files");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_HIDDEN,
                row_at(y, 44),
                &l_hid,
                prefs.show_hidden,
            );
            y += 44 + GAP;

            let l_df = loc.tr("filemanager.settings.folders_first", "Always List Folders First");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_DIRS_FIRST,
                row_at(y, 44),
                &l_df,
                prefs.folders_first,
            );
            y += 44 + GAP;

            let l_ct = loc.tr(
                "filemanager.settings.confirm_trash",
                "Confirm Before Moving to Trash",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_CONFIRM_TRASH,
                row_at(y, 44),
                &l_ct,
                prefs.confirm_trash,
            );
            y += 44 + GAP;

            let l_st = loc.tr("filemanager.settings.startup_folder", "Startup Location");
            let l_last = loc.tr("filemanager.settings.startup_last", "Last");
            let l_home = loc.tr("filemanager.place.home", "Home");
            let l_sys = loc.tr("filemanager.settings.startup_system", "System");
            let r_st = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_st, &l_st, "", None, 260, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_STARTUP_BASE,
                trailing_rect(r_st, 252, 32),
                &[l_last.as_str(), l_home.as_str(), l_sys.as_str()],
                Some(prefs.startup_mode.idx()),
            );
        }
        FmSettingsCat::Sorting => {
            let mut y = 10;
            let l_sc = loc.tr("filemanager.settings.default_sort", "Default Sort By");
            let s_name = loc.tr("filemanager.col.name", "Name");
            let s_type = loc.tr("filemanager.col.type", "Type");
            let s_date = loc.tr("filemanager.settings.sort_date", "Date");
            let s_size = loc.tr("filemanager.col.size", "Size");
            let r_sc = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_sc, &l_sc, "", None, 276, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_SORT_COL_BASE,
                trailing_rect(r_sc, 268, 32),
                &[
                    s_name.as_str(),
                    s_type.as_str(),
                    s_date.as_str(),
                    s_size.as_str(),
                ],
                Some(prefs.default_sort_col.min(3)),
            );
            y += ROW_H + GAP;

            let l_sd = loc.tr("filemanager.settings.sort_order", "Sort Order");
            let l_asc = loc.tr("filemanager.settings.sort_asc", "Ascending");
            let l_desc = loc.tr("filemanager.settings.sort_desc", "Descending");
            let r_sd = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_sd, &l_sd, "", None, 218, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_SORT_DIR_BASE,
                trailing_rect(r_sd, 210, 32),
                &[l_asc.as_str(), l_desc.as_str()],
                Some(if prefs.default_sort_asc { 0 } else { 1 }),
            );
            y += ROW_H + GAP;

            let l_cl = loc.tr("filemanager.settings.cache_limit", "Thumbnail Cache Limit");
            let r_cl = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_cl, &l_cl, "", None, 152, false);
            num_cache_limit.draw(
                canvas,
                theme,
                ui,
                id::NUM_CACHE_LIMIT_BASE,
                trailing_rect(r_cl, 144, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            let l_cc = format!(
                "{} ({})",
                loc.tr("filemanager.settings.thumb_cache", "Thumbnail Cache"),
                cached_thumbs
            );
            let l_cc_btn = if cache_cleared_note {
                loc.tr("filemanager.settings.cache_cleared", "Cleared")
            } else {
                loc.tr("common.clear", "Clear")
            };
            let r_cc = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_cc, &l_cc, "", None, 132, false);
            draw_button(
                canvas,
                theme,
                ui,
                id::SET_BTN_CLEAR_CACHE,
                trailing_rect(r_cc, 124, 32),
                &l_cc_btn,
                ButtonVariant::Standard,
                1,
            );
        }
        FmSettingsCat::Shortcuts => {
            let entries = [
                ("Ctrl + T / W", loc.tr("filemanager.settings.sc_tabs", "New Tab / Close Tab")),
                ("Ctrl + F", loc.tr("filemanager.settings.sc_search", "Focus Search Box")),
                ("Ctrl + N", loc.tr("filemanager.ctx.new_folder", "Create New Folder")),
                ("Ctrl + L", loc.tr("filemanager.settings.sc_path", "Edit Location Path")),
                ("Ctrl + ,", loc.tr("filemanager.settings.sc_settings", "Open Settings")),
                ("F2", loc.tr("filemanager.settings.sc_rename", "Rename Selected Item")),
                ("F5", loc.tr("filemanager.tip.refresh", "Refresh")),
                ("Delete", loc.tr("filemanager.settings.sc_delete", "Move to Trash / Delete")),
                ("Backspace", loc.tr("filemanager.tip.up", "Parent Folder")),
            ];
            let list_h = (entries.len() as i32) * 32 + 12;
            let card_r = row_at(10, list_h);
            draw_card(canvas, theme, card_r, 10);
            let mut ry = card_r.y + 8;
            for (idx, (k, desc)) in entries.iter().enumerate() {
                if idx > 0 {
                    draw_divider(canvas, theme, card_r.x + 12, ry - 2, card_r.w - 24);
                }
                let pill_w = (Canvas::measure_text_px(k, 13) + 16).max(86);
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
                "filemanager.settings.about",
                "Artan File Manager v1.0.0  •  Multi-Tab VFS Explorer",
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
