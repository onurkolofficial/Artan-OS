//! # Terminal Categorized Sidebar Settings View (`src/views/settings_view.rs`)
//!
//! Unified Artan OS 2-column frosted Settings layout matching Notepad & File Manager:
//! - Left Sidebar Card: top `< Back` pill + divider + `SETTINGS` + 3 categories
//!   (Appearance, Behavior, Colors)
//! - Right Content Card: section header + `Reset Defaults` + clipped scrollable rows
//!   using `NumberInput`, `SegmentedControl`, `Toggle`, Preset tiles, and Color Pickers.

use alloc::format;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_option_row, draw_outline_icon, draw_section_header,
    draw_segmented_control, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, draw_toggle, ArtanWindow, ButtonVariant, Canvas, Color, IconId,
    NumberInput, PointerEvent, Rect, ScrollState, SegmentedControl, SidebarStyle, Theme, UiState,
    WidgetId, NUMBER_INPUT_HEIGHT, SIDEBAR_ITEM_HEIGHT,
};

use crate::id;
use crate::models::term_model::{
    TAG_COLOR_ADMIN, TAG_COLOR_BG, TAG_COLOR_PROMPT, TAG_COLOR_SEL, TAG_COLOR_TEXT,
};
use crate::models::term_settings::{
    BgOpacity, ColorPreset, CursorStyle, TermSettings, TermSettingsCat,
};

const CARD_HDR_H: i32 = 58;
const ROW_H: i32 = 48;
const GAP: i32 = 8;

struct LayoutRects {
    sidebar: Rect,
    back_rect: Rect,
    cat_app: Rect,
    cat_beh: Rect,
    cat_col: Rect,
    content_card: Rect,
    hdr_rect: Rect,
    reset_rect: Rect,
    viewport: Rect,
    sb_track: Rect,
    content_w: i32,
}

fn compute_layout(area: Rect) -> LayoutRects {
    let sb_w = (area.w / 3).clamp(142, 194);
    let sidebar = Rect::new(area.x, area.y, sb_w, area.h);
    let item_x = sidebar.x + 10;
    let item_w = (sidebar.w - 20).max(60);
    let back_rect = Rect::new(item_x, sidebar.y + 10, item_w, 32);
    let cat_app = Rect::new(item_x, sidebar.y + 82, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_beh = Rect::new(
        item_x,
        cat_app.bottom() + 6,
        item_w,
        SIDEBAR_ITEM_HEIGHT,
    );
    let cat_col = Rect::new(
        item_x,
        cat_beh.bottom() + 6,
        item_w,
        SIDEBAR_ITEM_HEIGHT,
    );

    let cx = sidebar.right() + 10;
    let content_card = Rect::new(cx, area.y, (area.right() - cx).max(160), area.h);
    let reset_w = 114.min((content_card.w / 3).max(88));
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
        cat_beh,
        cat_col,
        content_card,
        hdr_rect,
        reset_rect,
        viewport,
        sb_track,
        content_w,
    }
}

fn category_content_h(cat: TermSettingsCat, content_w: i32) -> i32 {
    match cat {
        TermSettingsCat::Appearance => 10 + (ROW_H + GAP) * 3 + (44 + GAP) + 12,
        TermSettingsCat::Behavior => 10 + (ROW_H + GAP) * 3 + (44 + GAP) * 2 + 12,
        TermSettingsCat::Colors => {
            let presets_h = if content_w >= 480 { 46 } else { 98 };
            10 + presets_h + GAP + 6 + (ROW_H + GAP) * 5 + 14
        }
    }
}

fn preset_rect(l: &LayoutRects, scroll_y: i32, idx: usize) -> Rect {
    let x0 = l.viewport.x + 12;
    let y0 = l.viewport.y + 10 - scroll_y;
    let cols = if l.content_w >= 480 { 6 } else { 3 };
    let gap = 8;
    let col = (idx % cols) as i32;
    let row = (idx / cols) as i32;
    let cell_w = ((l.content_w - gap * (cols as i32 - 1)) / (cols as i32)).max(60);
    Rect::new(x0 + col * (cell_w + gap), y0 + row * 50, cell_w, 44)
}

fn preset_id(idx: usize) -> WidgetId {
    match idx {
        0 => id::SET_PRESET_0,
        1 => id::SET_PRESET_1,
        2 => id::SET_PRESET_2,
        3 => id::SET_PRESET_3,
        4 => id::SET_PRESET_4,
        _ => id::SET_PRESET_5,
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

pub fn handle_settings_key(
    settings: &mut TermSettings,
    cat: TermSettingsCat,
    num_font: &mut NumberInput,
    num_scrollback: &mut NumberInput,
    ch: char,
) -> bool {
    match cat {
        TermSettingsCat::Appearance => {
            let (consumed, val) = num_font.handle_key(ch);
            if let Some(px) = val {
                settings.font_px = px.clamp(12, 32);
                settings.save();
            }
            consumed
        }
        TermSettingsCat::Behavior => {
            let (consumed, val) = num_scrollback.handle_key(ch);
            if let Some(ml) = val {
                settings.max_lines = ml.clamp(100, 5000) as usize;
                settings.save();
            }
            consumed
        }
        TermSettingsCat::Colors => false,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn scroll_settings_wheel(
    area: Rect,
    cat: TermSettingsCat,
    settings: &mut TermSettings,
    num_font: &mut NumberInput,
    num_scrollback: &mut NumberInput,
    scroll: &mut ScrollState,
    mx: i32,
    my: i32,
    delta_y: i32,
) -> bool {
    let l = compute_layout(area);
    let content_h = category_content_h(cat, l.content_w);
    scroll.set_bounds(content_h, l.viewport.h);

    if l.viewport.contains(mx, my) {
        let sy = scroll.offset;
        let x0 = l.viewport.x + 12;
        let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);
        match cat {
            TermSettingsCat::Appearance => {
                let num_r = trailing_rect(row_at(10, ROW_H), 144, NUMBER_INPUT_HEIGHT);
                if let Some(px) = num_font.scroll_wheel(num_r, mx, my, delta_y) {
                    settings.font_px = px.clamp(12, 32);
                    settings.save();
                    return true;
                }
            }
            TermSettingsCat::Behavior => {
                let y_sb = 10 + ROW_H + GAP;
                let num_r = trailing_rect(row_at(y_sb, ROW_H), 152, NUMBER_INPUT_HEIGHT);
                if let Some(ml) = num_scrollback.scroll_wheel(num_r, mx, my, delta_y) {
                    settings.max_lines = ml.clamp(100, 5000) as usize;
                    settings.save();
                    return true;
                }
            }
            TermSettingsCat::Colors => {}
        }
    }

    scroll.scroll_wheel(delta_y, 38)
}

/// Returns `(dirty, over_ibeam, close_settings, clear_history_clicked)`.
#[allow(clippy::too_many_arguments)]
pub fn handle_settings_pointer(
    win: &ArtanWindow,
    area: Rect,
    ui: &mut UiState,
    settings: &mut TermSettings,
    cat: &mut TermSettingsCat,
    num_font: &mut NumberInput,
    num_scrollback: &mut NumberInput,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
    ev: PointerEvent,
    theme: &Theme,
) -> (bool, bool, bool, bool) {
    let l = compute_layout(area);
    let content_h = category_content_h(*cat, l.content_w);
    scroll.set_bounds(content_h, l.viewport.h);

    let mut dirty = false;

    // Sidebar controls: Top `< Back` + 3 categories
    if ui.interact(id::SET_BACK, l.back_rect, ev) {
        if num_font.commit() {
            settings.font_px = num_font.value.clamp(12, 32);
            settings.save();
        }
        if num_scrollback.commit() {
            settings.max_lines = num_scrollback.value.clamp(100, 5000) as usize;
            settings.save();
        }
        return (true, false, true, false);
    }
    for (cid, target) in [
        (id::SET_CAT_APPEARANCE, TermSettingsCat::Appearance),
        (id::SET_CAT_BEHAVIOR, TermSettingsCat::Behavior),
        (id::SET_CAT_COLORS, TermSettingsCat::Colors),
    ] {
        let r = match target {
            TermSettingsCat::Appearance => l.cat_app,
            TermSettingsCat::Behavior => l.cat_beh,
            TermSettingsCat::Colors => l.cat_col,
        };
        if ui.interact(cid, r, ev) {
            if num_font.commit() {
                settings.font_px = num_font.value.clamp(12, 32);
                settings.save();
            }
            if num_scrollback.commit() {
                settings.max_lines = num_scrollback.value.clamp(100, 5000) as usize;
                settings.save();
            }
            if *cat != target {
                *cat = target;
                scroll.offset = 0;
            }
            return (true, false, false, false);
        }
    }

    // Content header Reset Defaults button
    if ui.interact(id::SET_RESET, l.reset_rect, ev) {
        settings.reset_defaults();
        num_font.set_value(settings.font_px);
        num_font.focused = false;
        num_scrollback.set_value(settings.max_lines as i32);
        num_scrollback.focused = false;
        settings.save();
        return (true, false, false, false);
    }

    if scroll.interact_scrollbar(l.sb_track, ev) {
        dirty = true;
    }

    let (mx, my) = ev.coords();
    if !l.viewport.contains(mx, my) || l.sb_track.contains(mx, my) {
        if matches!(ev, PointerEvent::Down { button: 1, .. }) {
            if num_font.focused {
                if num_font.commit() {
                    settings.font_px = num_font.value.clamp(12, 32);
                    settings.save();
                }
                dirty = true;
            }
            if num_scrollback.focused {
                if num_scrollback.commit() {
                    settings.max_lines = num_scrollback.value.clamp(100, 5000) as usize;
                    settings.save();
                }
                dirty = true;
            }
        }
        return (dirty, false, false, false);
    }

    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);
    let mut over_ibeam = false;

    match *cat {
        TermSettingsCat::Appearance => {
            let mut y = 10;
            // 1. Font Size (`NumberInput` 12..=32 px)
            let font_num_r = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_font.is_over_field(font_num_r, mx, my) {
                over_ibeam = true;
            }
            let (fd, fv) = num_font.interact(ui, id::NUM_FONT_BASE, font_num_r, ev);
            dirty |= fd;
            if let Some(px) = fv {
                settings.font_px = px.clamp(12, 32);
                settings.save();
            }
            y += ROW_H + GAP;

            // 2. Cursor style
            let cur_seg = trailing_rect(row_at(y, ROW_H), 212, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_CURSOR_BASE, cur_seg, 3, ev) {
                settings.cursor_style = CursorStyle::from_idx(idx);
                settings.save();
                dirty = true;
            }
            y += ROW_H + GAP;

            // 3. Blinking cursor
            if ui.interact(id::SET_CURSOR_BLINK, row_at(y, 44), ev) {
                settings.cursor_blink = !settings.cursor_blink;
                settings.save();
                dirty = true;
            }
            y += 44 + GAP;

            // 4. Background opacity
            let op_seg = trailing_rect(row_at(y, ROW_H), 216, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_OPACITY_BASE, op_seg, 3, ev) {
                settings.bg_opacity = BgOpacity::from_idx(idx);
                settings.save();
                dirty = true;
            }
        }
        TermSettingsCat::Behavior => {
            let mut y = 10;
            // 1. Prompt path style
            let path_seg = trailing_rect(row_at(y, ROW_H), 184, 32);
            if let Some(idx) = interact_segmented(ui, id::SEG_PATH_BASE, path_seg, 2, ev) {
                settings.short_path = idx == 1;
                settings.save();
                dirty = true;
            }
            y += ROW_H + GAP;

            // 2. Scrollback limit (`NumberInput` 100..=5000)
            let sb_num_r = trailing_rect(row_at(y, ROW_H), 152, NUMBER_INPUT_HEIGHT);
            if num_scrollback.is_over_field(sb_num_r, mx, my) {
                over_ibeam = true;
            }
            let (sd, sv) = num_scrollback.interact(ui, id::NUM_SCROLLBACK_BASE, sb_num_r, ev);
            dirty |= sd;
            if let Some(ml) = sv {
                settings.max_lines = ml.clamp(100, 5000) as usize;
                settings.save();
            }
            y += ROW_H + GAP;

            // 3. Auto-copy selected text
            if ui.interact(id::SET_COPY_ON_SEL, row_at(y, 44), ev) {
                settings.copy_on_select = !settings.copy_on_select;
                settings.save();
                dirty = true;
            }
            y += 44 + GAP;

            // 4. Auto-scroll on output
            if ui.interact(id::SET_AUTO_SCROLL, row_at(y, 44), ev) {
                settings.auto_scroll = !settings.auto_scroll;
                settings.save();
                dirty = true;
            }
            y += 44 + GAP;

            // 5. Clear command history
            let hist_btn = trailing_rect(row_at(y, ROW_H), 124, 32);
            if ui.interact(id::SET_CLEAR_HIST, hist_btn, ev) {
                return (true, false, false, true);
            }
        }
        TermSettingsCat::Colors => {
            for idx in 0..ColorPreset::COUNT {
                let r = preset_rect(&l, sy, idx);
                if ui.interact(preset_id(idx), r, ev) {
                    settings.select_preset(ColorPreset::from_idx(idx));
                    settings.save();
                    dirty = true;
                }
            }
            let presets_h = if l.content_w >= 480 { 46 } else { 98 };
            let mut y = 10 + presets_h + GAP + 6;
            let resolved = settings.resolve_colors(theme);
            let color_rows: [(WidgetId, u32, &str, &str, u32); 5] = [
                (
                    id::SET_COL_TEXT,
                    TAG_COLOR_TEXT,
                    "terminal.set.col_text",
                    "Text Color",
                    resolved.text.0 & 0x00FF_FFFF,
                ),
                (
                    id::SET_COL_PROMPT,
                    TAG_COLOR_PROMPT,
                    "terminal.set.col_prompt",
                    "Prompt Color ($)",
                    resolved.prompt.0 & 0x00FF_FFFF,
                ),
                (
                    id::SET_COL_ADMIN,
                    TAG_COLOR_ADMIN,
                    "terminal.set.col_admin",
                    "Admin Prompt Color (#)",
                    resolved.admin_prompt.0 & 0x00FF_FFFF,
                ),
                (
                    id::SET_COL_SEL,
                    TAG_COLOR_SEL,
                    "terminal.set.col_sel",
                    "Selection Highlight",
                    resolved.selection.0 & 0x00FF_FFFF,
                ),
                (
                    id::SET_COL_BG,
                    TAG_COLOR_BG,
                    "terminal.set.col_bg",
                    "Background Tint",
                    resolved.bg.0 & 0x00FF_FFFF,
                ),
            ];
            for &(wid, tag, key, fallback, cur_rgb) in &color_rows {
                let btn_r = trailing_rect(row_at(y, ROW_H), 124, 32);
                if ui.interact(wid, btn_r, ev) {
                    let title = loc.tr(key, fallback);
                    let _ = win.colorPickerDialog(tag, &title, cur_rgb);
                    dirty = true;
                }
                y += ROW_H + GAP;
            }
        }
    }

    (dirty, over_ibeam, false, false)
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

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    settings: &TermSettings,
    cat: TermSettingsCat,
    num_font: &NumberInput,
    num_scrollback: &NumberInput,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
    history_cleared_note: bool,
) {
    let l = compute_layout(area);
    let content_h = category_content_h(cat, l.content_w);
    scroll.set_bounds(content_h, l.viewport.h);

    let border_col = if theme.is_light {
        theme.border.with_alpha(78)
    } else {
        Color::rgba(255, 255, 255, 28)
    };

    // 1. Left Sidebar Card: top `< Back` pill + divider + `SETTINGS` + 3 categories
    draw_sidebar_panel_styled(canvas, theme, l.sidebar, SidebarStyle::Card);
    let back_lbl = loc.tr("terminal.set.back", "Back");
    draw_sidebar_back_pill(canvas, theme, ui, id::SET_BACK, l.back_rect, &back_lbl);
    draw_divider(
        canvas,
        theme,
        l.sidebar.x + 12,
        l.sidebar.y + 48,
        (l.sidebar.w - 24).max(16),
    );

    let sec_lbl = loc.tr("terminal.set.title", "SETTINGS");
    draw_sidebar_section_styled(
        canvas,
        theme,
        Rect::new(l.sidebar.x + 6, l.sidebar.y + 54, l.sidebar.w - 12, 24),
        &sec_lbl,
        SidebarStyle::Card,
    );

    let l_app = loc.tr("terminal.set.cat_appearance", "Appearance");
    let l_beh = loc.tr("terminal.set.cat_behavior", "Behavior");
    let l_col = loc.tr("terminal.set.cat_colors", "Colors");

    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_APPEARANCE,
        l.cat_app,
        &l_app,
        IconId::Palette,
        cat == TermSettingsCat::Appearance,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_BEHAVIOR,
        l.cat_beh,
        &l_beh,
        IconId::Sliders,
        cat == TermSettingsCat::Behavior,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_COLORS,
        l.cat_col,
        &l_col,
        IconId::Sparkles,
        cat == TermSettingsCat::Colors,
        false,
        SidebarStyle::Card,
    );

    // 2. Right Content Card: Section Header + Reset Defaults + Scrollable Category Rows
    draw_card(canvas, theme, l.content_card, 14);

    let (hdr_title, hdr_sub) = match cat {
        TermSettingsCat::Appearance => (
            l_app.clone(),
            loc.tr(
                "terminal.set.appearance_sub",
                "Adjust terminal font scale, cursor style, and glass opacity.",
            ),
        ),
        TermSettingsCat::Behavior => (
            l_beh.clone(),
            loc.tr(
                "terminal.set.behavior_sub",
                "Configure prompt format, scrollback buffer, and clipboard behavior.",
            ),
        ),
        TermSettingsCat::Colors => (
            l_col.clone(),
            loc.tr(
                "terminal.set.colors_sub",
                "Pick a built-in color preset or customize individual terminal colors.",
            ),
        ),
    };
    draw_section_header(canvas, theme, l.hdr_rect, &hdr_title, Some(&hdr_sub));

    let reset_lbl = loc.tr("terminal.set.reset", "Reset Defaults");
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
        TermSettingsCat::Appearance => {
            let mut y = 10;
            let l_font = loc.tr("terminal.set.font_size", "Font Size");
            let r_font = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_font, &l_font, "", None, 152, false);
            num_font.draw(
                canvas,
                theme,
                ui,
                id::NUM_FONT_BASE,
                trailing_rect(r_font, 144, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            let l_cur = loc.tr("terminal.set.cursor_style", "Cursor Style");
            let l_bar = loc.tr("terminal.set.cursor_bar", "Bar");
            let l_blk = loc.tr("terminal.set.cursor_block", "Block");
            let l_und = loc.tr("terminal.set.cursor_underline", "Line");
            let r_cur = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_cur, &l_cur, "", None, 220, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_CURSOR_BASE,
                trailing_rect(r_cur, 212, 32),
                &[l_bar.as_str(), l_blk.as_str(), l_und.as_str()],
                Some(settings.cursor_style.idx()),
            );
            y += ROW_H + GAP;

            let l_blink = loc.tr("terminal.set.cursor_blink", "Blinking Cursor");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_CURSOR_BLINK,
                row_at(y, 44),
                &l_blink,
                settings.cursor_blink,
            );
            y += 44 + GAP;

            let l_op = loc.tr("terminal.set.bg_opacity", "Background Opacity");
            let l_glass = loc.tr("terminal.set.op_glass", "Glass");
            let l_frost = loc.tr("terminal.set.op_frosted", "Frosted");
            let l_solid = loc.tr("terminal.set.op_solid", "Solid");
            let r_op = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_op, &l_op, "", None, 224, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_OPACITY_BASE,
                trailing_rect(r_op, 216, 32),
                &[l_glass.as_str(), l_frost.as_str(), l_solid.as_str()],
                Some(settings.bg_opacity.idx()),
            );
        }
        TermSettingsCat::Behavior => {
            let mut y = 10;
            let l_path = loc.tr("terminal.set.prompt_path", "Prompt Path Style");
            let l_full = loc.tr("terminal.set.path_full", "Full");
            let l_short = loc.tr("terminal.set.path_short", "Short");
            let r_path = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_path, &l_path, "", None, 192, false);
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::SEG_PATH_BASE,
                trailing_rect(r_path, 184, 32),
                &[l_full.as_str(), l_short.as_str()],
                Some(if settings.short_path { 1 } else { 0 }),
            );
            y += ROW_H + GAP;

            let l_sb = loc.tr("terminal.set.scrollback", "Scrollback Buffer");
            let r_sb = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_sb, &l_sb, "", None, 160, false);
            num_scrollback.draw(
                canvas,
                theme,
                ui,
                id::NUM_SCROLLBACK_BASE,
                trailing_rect(r_sb, 152, NUMBER_INPUT_HEIGHT),
            );
            y += ROW_H + GAP;

            let l_cos = loc.tr("terminal.set.copy_on_select", "Auto-Copy Selected Text");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_COPY_ON_SEL,
                row_at(y, 44),
                &l_cos,
                settings.copy_on_select,
            );
            y += 44 + GAP;

            let l_as = loc.tr("terminal.set.auto_scroll", "Auto-Scroll on New Output");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_AUTO_SCROLL,
                row_at(y, 44),
                &l_as,
                settings.auto_scroll,
            );
            y += 44 + GAP;

            let l_ch = loc.tr("terminal.set.clear_history", "Command History");
            let l_ch_btn = if history_cleared_note {
                loc.tr("terminal.set.history_cleared", "Cleared")
            } else {
                loc.tr("common.clear", "Clear")
            };
            let r_ch = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_ch, &l_ch, "", None, 132, false);
            draw_button(
                canvas,
                theme,
                ui,
                id::SET_CLEAR_HIST,
                trailing_rect(r_ch, 124, 32),
                &l_ch_btn,
                ButtonVariant::Standard,
                1,
            );
        }
        TermSettingsCat::Colors => {
            for idx in 0..ColorPreset::COUNT {
                let preset = ColorPreset::from_idx(idx);
                let r = preset_rect(&l, sy, idx);
                let pid = preset_id(idx);
                let selected = settings.preset == preset
                    && settings.custom_text.is_none()
                    && settings.custom_prompt.is_none()
                    && settings.custom_bg.is_none();
                let hov = ui.is_hovered(pid);
                let (p_bg, p_pr, p_tx) = preset.preview_rgb(theme);

                let tile_bg = if selected {
                    theme.accent.with_alpha(40)
                } else if hov {
                    if theme.is_light {
                        Color::rgba(0, 0, 0, 14)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    }
                } else if theme.is_light {
                    Color::rgba(255, 255, 255, 118)
                } else {
                    theme.surface_alt.with_alpha(72)
                };
                canvas.fill_rounded_rect(r, 10, tile_bg);
                canvas.stroke_rounded_rect(
                    r,
                    10,
                    if selected { theme.accent } else { border_col },
                );
                let dot_y = r.y + 8;
                canvas.fill_rounded_rect(
                    Rect::new(r.x + 10, dot_y, 10, 10),
                    5,
                    Color::from_rgb24(p_bg),
                );
                canvas.stroke_rounded_rect(Rect::new(r.x + 10, dot_y, 10, 10), 5, border_col);
                canvas.fill_rounded_rect(
                    Rect::new(r.x + 24, dot_y, 10, 10),
                    5,
                    Color::from_rgb24(p_pr),
                );
                canvas.fill_rounded_rect(
                    Rect::new(r.x + 38, dot_y, 10, 10),
                    5,
                    Color::from_rgb24(p_tx),
                );
                canvas.draw_text_px(
                    r.x + 10,
                    r.y + 23,
                    preset.name(),
                    if selected {
                        theme.accent
                    } else {
                        theme.text_primary
                    },
                    13,
                    r.w - 16,
                );
            }

            let presets_h = if l.content_w >= 480 { 46 } else { 98 };
            let mut y = 10 + presets_h + GAP + 6;
            let resolved = settings.resolve_colors(theme);
            let pick_rows: [(WidgetId, &str, &str, Color); 5] = [
                (
                    id::SET_COL_TEXT,
                    "terminal.set.col_text",
                    "Text Color",
                    resolved.text,
                ),
                (
                    id::SET_COL_PROMPT,
                    "terminal.set.col_prompt",
                    "Prompt Color ($)",
                    resolved.prompt,
                ),
                (
                    id::SET_COL_ADMIN,
                    "terminal.set.col_admin",
                    "Admin Prompt Color (#)",
                    resolved.admin_prompt,
                ),
                (
                    id::SET_COL_SEL,
                    "terminal.set.col_sel",
                    "Selection Highlight",
                    resolved.selection.with_alpha(255),
                ),
                (
                    id::SET_COL_BG,
                    "terminal.set.col_bg",
                    "Background Tint",
                    resolved.bg.with_alpha(255),
                ),
            ];
            for &(wid, key, fallback, col) in &pick_rows {
                let lbl = loc.tr(key, fallback);
                let row_r = row_at(y, ROW_H);
                draw_option_row(canvas, theme, ui, 0, row_r, &lbl, "", None, 132, false);
                let btn_r = trailing_rect(row_r, 124, 32);
                let hov = ui.is_hovered(wid);
                canvas.fill_rounded_rect(
                    btn_r,
                    8,
                    if hov {
                        theme.accent.with_alpha(38)
                    } else if theme.is_light {
                        Color::rgba(0, 0, 0, 10)
                    } else {
                        Color::rgba(255, 255, 255, 16)
                    },
                );
                canvas.stroke_rounded_rect(btn_r, 8, if hov { theme.accent } else { border_col });
                let sw = Rect::new(btn_r.x + 8, btn_r.y + 7, 18, 18);
                canvas.fill_rounded_rect(sw, 5, col);
                canvas.stroke_rounded_rect(sw, 5, border_col);
                let hex = format!("#{:06X}", col.0 & 0x00FF_FFFF);
                canvas.draw_text_px(
                    btn_r.x + 34,
                    btn_r.y + 9,
                    &hex,
                    theme.text_primary,
                    13,
                    btn_r.w - 40,
                );
                y += ROW_H + GAP;
            }
        }
    }

    canvas.set_clip(None);
    scroll.draw_scrollbar(canvas, theme, l.sb_track);
}
