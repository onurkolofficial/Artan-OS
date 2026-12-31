//! # Archive Manager Categorized Sidebar Settings View (`src/views/settings_view.rs`)
//!
//! Unified Artan OS 2-column frosted Settings layout matching Notepad, Terminal,
//! File Manager, and System Monitor:
//! - Left Sidebar Card: top `< Back` pill + divider + `SETTINGS` + 3 categories
//!   (General, Compression, Shortcuts)
//! - Right Content Card: section header + `Reset Defaults` + clipped scrollable rows
//!   using `SegmentedControl`, `NumberInput`, and `Toggle`.

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_option_row, draw_outline_icon, draw_section_header,
    draw_segmented_control, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, draw_toggle, ButtonVariant, Canvas, Color, IconId, NumberInput,
    PointerEvent, Rect, ScrollState, SegmentedControl, SidebarStyle, Theme, UiState, WidgetId,
    NUMBER_INPUT_HEIGHT, SIDEBAR_ITEM_HEIGHT,
};

use crate::id;
use crate::models::archive_model::{ArchivePrefs, ArchiveSettingsCat};

const CARD_HDR_H: i32 = 58;
const ROW_H: i32 = 48;
const GAP: i32 = 8;

struct LayoutRects {
    sidebar: Rect,
    back_rect: Rect,
    cat_general: Rect,
    cat_comp: Rect,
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
    let cat_general = Rect::new(item_x, sidebar.y + 82, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_comp = Rect::new(item_x, cat_general.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_keys = Rect::new(item_x, cat_comp.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);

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
        cat_general,
        cat_comp,
        cat_keys,
        content_card,
        hdr_rect,
        reset_rect,
        viewport,
        sb_track,
        content_w,
    }
}

fn category_content_h(cat: ArchiveSettingsCat) -> i32 {
    match cat {
        ArchiveSettingsCat::General => 10 + (ROW_H + GAP) * 2 + (44 + GAP) * 2 + 12,
        ArchiveSettingsCat::Compression => 10 + (ROW_H + GAP) * 3 + (44 + GAP) + 12,
        ArchiveSettingsCat::Shortcuts => 10 + 8 * 32 + 16 + 44,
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

fn commit_numbers(prefs: &mut ArchivePrefs, num_row_height: &mut NumberInput) -> bool {
    if num_row_height.commit() {
        prefs.row_height = num_row_height.value.clamp(28, 52);
        return true;
    }
    false
}

/// Returns `(consumed, prefs_changed)`.
pub fn handle_settings_key(
    prefs: &mut ArchivePrefs,
    cat: ArchiveSettingsCat,
    num_row_height: &mut NumberInput,
    ch: char,
) -> (bool, bool) {
    if cat == ArchiveSettingsCat::General {
        let (consumed, val) = num_row_height.handle_key(ch);
        if consumed {
            if let Some(v) = val {
                prefs.row_height = v.clamp(28, 52);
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
    cat: ArchiveSettingsCat,
    prefs: &mut ArchivePrefs,
    num_row_height: &mut NumberInput,
    scroll: &mut ScrollState,
    mx: i32,
    my: i32,
    delta_y: i32,
) -> (bool, bool) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    if cat == ArchiveSettingsCat::General && l.viewport.contains(mx, my) {
        let sy = scroll.offset;
        let x0 = l.viewport.x + 12;
        let row = Rect::new(x0, l.viewport.y + 10 + ROW_H + GAP - sy, l.content_w, ROW_H);
        let rh_r = trailing_rect(row, 144, NUMBER_INPUT_HEIGHT);
        if let Some(v) = num_row_height.scroll_wheel(rh_r, mx, my, delta_y) {
            prefs.row_height = v.clamp(28, 52);
            return (true, true);
        }
    }
    (scroll.scroll_wheel(delta_y, 38), false)
}

pub struct ArchiveSettingsPointerOut {
    pub dirty: bool,
    pub over_ibeam: bool,
    pub close_settings: bool,
    pub prefs_changed: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn handle_settings_pointer(
    area: Rect,
    ui: &mut UiState,
    prefs: &mut ArchivePrefs,
    cat: &mut ArchiveSettingsCat,
    num_row_height: &mut NumberInput,
    scroll: &mut ScrollState,
    ev: PointerEvent,
) -> ArchiveSettingsPointerOut {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(*cat), l.viewport.h);

    let mut out = ArchiveSettingsPointerOut {
        dirty: false,
        over_ibeam: false,
        close_settings: false,
        prefs_changed: false,
    };

    if ui.interact(id::SET_BACK, l.back_rect, ev) {
        out.prefs_changed |= commit_numbers(prefs, num_row_height);
        out.dirty = true;
        out.close_settings = true;
        return out;
    }

    for (cid, rect, target) in [
        (id::SET_CAT_GENERAL, l.cat_general, ArchiveSettingsCat::General),
        (id::SET_CAT_COMPRESSION, l.cat_comp, ArchiveSettingsCat::Compression),
        (id::SET_CAT_SHORTCUTS, l.cat_keys, ArchiveSettingsCat::Shortcuts),
    ] {
        if ui.interact(cid, rect, ev) {
            out.prefs_changed |= commit_numbers(prefs, num_row_height);
            if *cat != target {
                *cat = target;
                scroll.offset = 0;
            }
            out.dirty = true;
            return out;
        }
    }

    if ui.interact(id::SET_RESET, l.reset_rect, ev) {
        *prefs = ArchivePrefs::defaults();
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
        if matches!(ev, PointerEvent::Down { button: 1, .. }) && num_row_height.focused {
            out.prefs_changed |= commit_numbers(prefs, num_row_height);
            out.dirty = true;
        }
        return out;
    }

    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

    match *cat {
        ArchiveSettingsCat::General => {
            let mut y = 10;
            let bm_seg = trailing_rect(row_at(y, ROW_H), 210, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_BROWSE_MODE_BASE, bm_seg, 2, ev) {
                prefs.folder_browse = idx == 0;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let rh_r = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_row_height.is_over_field(rh_r, mx, my) {
                out.over_ibeam = true;
            }
            let (d, val) = num_row_height.interact(ui, id::NUM_ROW_HEIGHT_BASE, rh_r, ev);
            out.dirty |= d;
            if let Some(v) = val {
                prefs.row_height = v.clamp(28, 52);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_PREVIEW, row_at(y, 44), ev) {
                prefs.show_preview = !prefs.show_preview;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += 44 + GAP;

            if ui.interact(id::SET_TOG_AUTO_OPEN, row_at(y, 44), ev) {
                prefs.auto_open_extracted = !prefs.auto_open_extracted;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        ArchiveSettingsCat::Compression => {
            let mut y = 10;
            let fmt_seg = trailing_rect(row_at(y, ROW_H), 240, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_DEF_FMT_BASE, fmt_seg, 3, ev) {
                prefs.default_format = idx.min(2);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let comp_seg = trailing_rect(row_at(y, ROW_H), 210, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_ZIP_COMP_BASE, comp_seg, 2, ev) {
                prefs.zip_compress = idx == 0;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            let cip_seg = trailing_rect(row_at(y, ROW_H), 220, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_ZIP_CIPHER_BASE, cip_seg, 2, ev) {
                prefs.zip_aes256 = idx == 0;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_KEEP_PATHS, row_at(y, 44), ev) {
                prefs.preserve_paths = !prefs.preserve_paths;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        ArchiveSettingsCat::Shortcuts => {}
    }

    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    prefs: &ArchivePrefs,
    cat: ArchiveSettingsCat,
    num_row_height: &NumberInput,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    // 1. Left Sidebar Card
    draw_sidebar_panel_styled(canvas, theme, l.sidebar, SidebarStyle::Card);
    let back_lbl = loc.tr("archive.settings.back", "Back");
    draw_sidebar_back_pill(canvas, theme, ui, id::SET_BACK, l.back_rect, &back_lbl);
    draw_divider(
        canvas,
        theme,
        l.sidebar.x + 12,
        l.sidebar.y + 48,
        (l.sidebar.w - 24).max(16),
    );

    let sec_lbl = loc.tr("archive.settings.title", "SETTINGS");
    draw_sidebar_section_styled(
        canvas,
        theme,
        Rect::new(l.sidebar.x + 6, l.sidebar.y + 54, l.sidebar.w - 12, 24),
        &sec_lbl,
        SidebarStyle::Card,
    );

    let l_gen = loc.tr("archive.settings.cat_general", "General");
    let l_comp = loc.tr("archive.settings.cat_compression", "Compression");
    let l_keys = loc.tr("archive.settings.cat_shortcuts", "Shortcuts");

    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_GENERAL,
        l.cat_general,
        &l_gen,
        IconId::Sliders,
        cat == ArchiveSettingsCat::General,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_COMPRESSION,
        l.cat_comp,
        &l_comp,
        IconId::Package,
        cat == ArchiveSettingsCat::Compression,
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
        cat == ArchiveSettingsCat::Shortcuts,
        false,
        SidebarStyle::Card,
    );

    // 2. Right Content Card
    draw_card(canvas, theme, l.content_card, 14);
    let (hdr_title, hdr_sub) = match cat {
        ArchiveSettingsCat::General => (
            l_gen.clone(),
            loc.tr(
                "archive.settings.general_sub",
                "Configure archive browsing layout, row density, and preview behavior.",
            ),
        ),
        ArchiveSettingsCat::Compression => (
            l_comp.clone(),
            loc.tr(
                "archive.settings.compression_sub",
                "Choose default archive format, ZIP compression mode, and encryption cipher.",
            ),
        ),
        ArchiveSettingsCat::Shortcuts => (
            l_keys.clone(),
            loc.tr(
                "archive.settings.shortcuts_sub",
                "Keyboard shortcuts and supported archive engine capabilities.",
            ),
        ),
    };
    draw_section_header(canvas, theme, l.hdr_rect, &hdr_title, Some(&hdr_sub));

    let reset_lbl = loc.tr("archive.settings.reset", "Reset Defaults");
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
        ArchiveSettingsCat::General => {
            let mut y = 10;
            let l_bm = loc.tr("archive.settings.browse_mode", "Browse Mode");
            let s_fld = loc.tr("archive.settings.mode_folders", "Folders");
            let s_flt = loc.tr("archive.settings.mode_flat", "Flat List");
            let r_bm = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_bm, &l_bm, "", None, 218, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_BROWSE_MODE_BASE,
                trailing_rect(r_bm, 210, 32),
                &[s_fld.as_str(), s_flt.as_str()],
                Some(if prefs.folder_browse { 0 } else { 1 }),
            );
            y += ROW_H + GAP;

            let l_rh = loc.tr("archive.settings.row_height", "Table Row Height");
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

            let l_pv = loc.tr("archive.settings.show_preview", "Show Preview Inspector");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_PREVIEW,
                row_at(y, 44),
                &l_pv,
                prefs.show_preview,
            );
            y += 44 + GAP;

            let l_ao = loc.tr(
                "archive.settings.auto_open",
                "Open Destination Folder After Extract",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_AUTO_OPEN,
                row_at(y, 44),
                &l_ao,
                prefs.auto_open_extracted,
            );
        }
        ArchiveSettingsCat::Compression => {
            let mut y = 10;
            let l_df = loc.tr("archive.settings.default_fmt", "Default Archive Format");
            let r_df = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_df, &l_df, "", None, 248, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_DEF_FMT_BASE,
                trailing_rect(r_df, 240, 32),
                &["ZIP", "TAR.GZ", "TAR"],
                Some(prefs.default_format.min(2)),
            );
            y += ROW_H + GAP;

            let l_zc = loc.tr("archive.settings.zip_method", "ZIP Compression Method");
            let s_def = loc.tr("archive.settings.zip_deflate", "DEFLATE");
            let s_sto = loc.tr("archive.settings.zip_store", "Store");
            let r_zc = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_zc, &l_zc, "", None, 218, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_ZIP_COMP_BASE,
                trailing_rect(r_zc, 210, 32),
                &[s_def.as_str(), s_sto.as_str()],
                Some(if prefs.zip_compress { 0 } else { 1 }),
            );
            y += ROW_H + GAP;

            let l_ci = loc.tr("archive.settings.zip_cipher", "Encrypted ZIP Cipher");
            let r_ci = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_ci, &l_ci, "", None, 228, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_ZIP_CIPHER_BASE,
                trailing_rect(r_ci, 220, 32),
                &["AES-256", "ZipCrypto"],
                Some(if prefs.zip_aes256 { 0 } else { 1 }),
            );
            y += ROW_H + GAP;

            let l_kp = loc.tr(
                "archive.settings.preserve_paths",
                "Preserve Folder Structure on Extract",
            );
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_KEEP_PATHS,
                row_at(y, 44),
                &l_kp,
                prefs.preserve_paths,
            );
        }
        ArchiveSettingsCat::Shortcuts => {
            let mut y = 10;
            let pairs = [
                ("Ctrl + O", loc.tr("archive.key.open", "Open archive file")),
                ("Ctrl + N", loc.tr("archive.key.new", "Create new archive")),
                ("Ctrl + E", loc.tr("archive.key.extract", "Extract all entries")),
                ("Ctrl + F", loc.tr("archive.key.search", "Filter entries")),
                ("Ctrl + U", loc.tr("archive.key.unlock", "Unlock encrypted archive")),
                ("Ctrl + ,", loc.tr("archive.key.settings", "Toggle settings")),
                ("Backspace", loc.tr("archive.key.up", "Go up one virtual folder")),
                ("Esc", loc.tr("archive.key.esc", "Close dialog or settings")),
            ];
            let chip_bg = if theme.is_light {
                Color::rgba(0, 0, 0, 12)
            } else {
                Color::rgba(255, 255, 255, 16)
            };
            for (k, desc) in pairs {
                let r = row_at(y, 28);
                canvas.draw_text_px(r.x + 6, r.y + 6, &desc, theme.text_primary, 13, r.w - 130);
                let kw = (Canvas::measure_text(k, 1) + 16).clamp(64, 114);
                let kr = Rect::new(r.right() - kw - 6, r.y + 2, kw, 24);
                canvas.fill_rounded_rect(kr, 6, chip_bg);
                canvas.stroke_rounded_rect(kr, 6, theme.border.with_alpha(72));
                canvas.draw_text_centered(kr, k, theme.accent, 1);
                y += 32;
            }
            y += 10;
            let footer_note = "Artan Archive Manager 1.0  ·  ZIP (AES-256/ZipCrypto), TAR, TAR.GZ, GZIP, ISO 9660, RAR4/5, CPIO";
            canvas.draw_text_px(
                x0 + 6,
                l.viewport.y + y - sy,
                footer_note,
                theme.text_muted,
                11,
                l.content_w - 12,
            );
        }
    }

    canvas.set_clip(None);
    scroll.draw_scrollbar(canvas, theme, l.sb_track);
}
