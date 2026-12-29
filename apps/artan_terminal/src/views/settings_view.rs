use alloc::format;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_divider, draw_option_row, draw_outline_icon, draw_section_header,
    draw_segmented_control, draw_toggle, ArtanWindow, ButtonVariant, Canvas, Color, IconId,
    PointerEvent, Rect, ScrollState, SegmentedControl, Theme, UiState, WidgetId,
};

use crate::id;
use crate::models::term_model::{
    TAG_COLOR_ADMIN, TAG_COLOR_BG, TAG_COLOR_PROMPT, TAG_COLOR_SEL, TAG_COLOR_TEXT,
};
use crate::models::term_settings::{BgOpacity, ColorPreset, CursorStyle, TermSettings};

const HDR_H: i32 = 44;
const ROW_H: i32 = 46;
const GAP: i32 = 8;

struct SettingsMetrics {
    hdr_rect: Rect,
    back_rect: Rect,
    reset_rect: Rect,
    viewport: Rect,
    sb_track: Rect,
    content_w: i32,
    content_h: i32,
    y_sec_behavior: i32,
    y_font: i32,
    y_cursor_style: i32,
    y_cursor_blink: i32,
    y_path_fmt: i32,
    y_scrollback: i32,
    y_copy_sel: i32,
    y_auto_scroll: i32,
    y_clear_hist: i32,
    y_sec_colors: i32,
    y_presets: i32,
    y_opacity: i32,
    y_col_text: i32,
    y_col_prompt: i32,
    y_col_admin: i32,
    y_col_sel: i32,
    y_col_bg: i32,
}

fn compute_metrics(area: Rect) -> SettingsMetrics {
    let hdr_rect = Rect::new(area.x, area.y, area.w, HDR_H);
    let back_rect = Rect::new(area.x + 10, area.y + 7, 108, 30);
    let reset_rect = Rect::new(area.right() - 134, area.y + 7, 124, 30);
    let viewport = Rect::new(
        area.x + 1,
        area.y + HDR_H + 1,
        (area.w - 2).max(80),
        (area.h - HDR_H - 2).max(40),
    );
    let sb_track = Rect::new(viewport.right() - 9, viewport.y + 6, 6, (viewport.h - 12).max(16));
    let content_w = (viewport.w - 30).max(160);

    let mut y = 10;
    let y_sec_behavior = y;
    y += 28;
    let y_font = y;
    y += ROW_H + GAP;
    let y_cursor_style = y;
    y += ROW_H + GAP;
    let y_cursor_blink = y;
    y += 44 + GAP;
    let y_path_fmt = y;
    y += ROW_H + GAP;
    let y_scrollback = y;
    y += ROW_H + GAP;
    let y_copy_sel = y;
    y += 44 + GAP;
    let y_auto_scroll = y;
    y += 44 + GAP;
    let y_clear_hist = y;
    y += ROW_H + 16;

    let y_sec_colors = y;
    y += 28;
    let y_presets = y;
    let presets_h = if content_w >= 540 { 46 } else { 98 };
    y += presets_h + GAP;
    let y_opacity = y;
    y += ROW_H + GAP;
    let y_col_text = y;
    y += ROW_H + GAP;
    let y_col_prompt = y;
    y += ROW_H + GAP;
    let y_col_admin = y;
    y += ROW_H + GAP;
    let y_col_sel = y;
    y += ROW_H + GAP;
    let y_col_bg = y;
    y += ROW_H + 18;

    SettingsMetrics {
        hdr_rect,
        back_rect,
        reset_rect,
        viewport,
        sb_track,
        content_w,
        content_h: y,
        y_sec_behavior,
        y_font,
        y_cursor_style,
        y_cursor_blink,
        y_path_fmt,
        y_scrollback,
        y_copy_sel,
        y_auto_scroll,
        y_clear_hist,
        y_sec_colors,
        y_presets,
        y_opacity,
        y_col_text,
        y_col_prompt,
        y_col_admin,
        y_col_sel,
        y_col_bg,
    }
}

fn preset_rect(m: &SettingsMetrics, scroll_y: i32, idx: usize) -> Rect {
    let x0 = m.viewport.x + 12;
    let y0 = m.viewport.y + m.y_presets - scroll_y;
    let cols = if m.content_w >= 540 { 6 } else { 3 };
    let gap = 8;
    let col = (idx % cols) as i32;
    let row = (idx / cols) as i32;
    let cell_w = ((m.content_w - gap * (cols as i32 - 1)) / (cols as i32)).max(60);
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
    Rect::new(row.right() - actual_w - 10, row.y + (row.h - h) / 2, actual_w, h)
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

#[allow(clippy::too_many_arguments)]
pub fn handle_settings_pointer(
    win: &ArtanWindow,
    area: Rect,
    ui: &mut UiState,
    settings: &mut TermSettings,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
    ev: PointerEvent,
    theme: &Theme,
) -> (bool, bool, bool) {
    // Returns `(dirty, close_settings, clear_history_clicked)`
    let m = compute_metrics(area);
    scroll.set_bounds(m.content_h, m.viewport.h);

    let mut dirty = false;
    if ui.interact(id::SET_BACK, m.back_rect, ev) {
        return (true, true, false);
    }
    if ui.interact(id::SET_RESET, m.reset_rect, ev) {
        settings.reset_defaults();
        settings.save();
        return (true, false, false);
    }
    if scroll.interact_scrollbar(m.sb_track, ev) {
        dirty = true;
    }

    let (mx, my) = ev.coords();
    if !m.viewport.contains(mx, my) || m.sb_track.contains(mx, my) {
        return (dirty, false, false);
    }

    let sy = scroll.offset;
    let x0 = m.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, m.viewport.y + ry - sy, m.content_w, h);

    // 1. Font size
    let font_seg = trailing_rect(row_at(m.y_font, ROW_H), 216, 32);
    if let Some(idx) = interact_segmented(ui, id::SET_FONT_SZ, font_seg, 4, ev) {
        settings.set_font_idx(idx);
        settings.save();
        dirty = true;
    }

    // 2. Cursor style
    let cur_seg = trailing_rect(row_at(m.y_cursor_style, ROW_H), 220, 32);
    if let Some(idx) = interact_segmented(ui, id::SET_CURSOR_STYLE, cur_seg, 3, ev) {
        settings.cursor_style = CursorStyle::from_idx(idx);
        settings.save();
        dirty = true;
    }

    // 3. Cursor blink toggle
    if ui.interact(id::SET_CURSOR_BLINK, row_at(m.y_cursor_blink, 44), ev) {
        settings.cursor_blink = !settings.cursor_blink;
        settings.save();
        dirty = true;
    }

    // 4. Prompt path format
    let path_seg = trailing_rect(row_at(m.y_path_fmt, ROW_H), 184, 32);
    if let Some(idx) = interact_segmented(ui, id::SET_PATH_FMT, path_seg, 2, ev) {
        settings.short_path = idx == 1;
        settings.save();
        dirty = true;
    }

    // 5. Scrollback limit
    let sb_seg = trailing_rect(row_at(m.y_scrollback, ROW_H), 204, 32);
    if let Some(idx) = interact_segmented(ui, id::SET_SCROLLBACK, sb_seg, 3, ev) {
        settings.set_scrollback_idx(idx);
        settings.save();
        dirty = true;
    }

    // 6. Copy on select toggle
    if ui.interact(id::SET_COPY_ON_SEL, row_at(m.y_copy_sel, 44), ev) {
        settings.copy_on_select = !settings.copy_on_select;
        settings.save();
        dirty = true;
    }

    // 7. Auto-scroll toggle
    if ui.interact(id::SET_AUTO_SCROLL, row_at(m.y_auto_scroll, 44), ev) {
        settings.auto_scroll = !settings.auto_scroll;
        settings.save();
        dirty = true;
    }

    // 8. Clear history button
    let hist_btn = trailing_rect(row_at(m.y_clear_hist, ROW_H), 132, 32);
    if ui.interact(id::SET_CLEAR_HIST, hist_btn, ev) {
        return (true, false, true);
    }

    // 9. Color scheme presets
    for idx in 0..ColorPreset::COUNT {
        let r = preset_rect(&m, sy, idx);
        if ui.interact(preset_id(idx), r, ev) {
            settings.select_preset(ColorPreset::from_idx(idx));
            settings.save();
            dirty = true;
        }
    }

    // 10. Background opacity
    let op_seg = trailing_rect(row_at(m.y_opacity, ROW_H), 224, 32);
    if let Some(idx) = interact_segmented(ui, id::SET_OPACITY, op_seg, 3, ev) {
        settings.bg_opacity = BgOpacity::from_idx(idx);
        settings.save();
        dirty = true;
    }

    // 11. Custom color picker rows
    let resolved = settings.resolve_colors(theme);
    let color_rows: [(i32, WidgetId, u32, &str, &str, u32); 5] = [
        (
            m.y_col_text,
            id::SET_COL_TEXT,
            TAG_COLOR_TEXT,
            "terminal.set.col_text",
            "Text Color",
            resolved.text.0 & 0x00FF_FFFF,
        ),
        (
            m.y_col_prompt,
            id::SET_COL_PROMPT,
            TAG_COLOR_PROMPT,
            "terminal.set.col_prompt",
            "Prompt Color ($)",
            resolved.prompt.0 & 0x00FF_FFFF,
        ),
        (
            m.y_col_admin,
            id::SET_COL_ADMIN,
            TAG_COLOR_ADMIN,
            "terminal.set.col_admin",
            "Admin Prompt Color (#)",
            resolved.admin_prompt.0 & 0x00FF_FFFF,
        ),
        (
            m.y_col_sel,
            id::SET_COL_SEL,
            TAG_COLOR_SEL,
            "terminal.set.col_sel",
            "Selection Highlight",
            resolved.selection.0 & 0x00FF_FFFF,
        ),
        (
            m.y_col_bg,
            id::SET_COL_BG,
            TAG_COLOR_BG,
            "terminal.set.col_bg",
            "Background Tint",
            resolved.bg.0 & 0x00FF_FFFF,
        ),
    ];
    for &(ry, wid, tag, key, fallback, cur_rgb) in &color_rows {
        let btn_r = trailing_rect(row_at(ry, ROW_H), 124, 32);
        if ui.interact(wid, btn_r, ev) {
            let title = loc.tr(key, fallback);
            let _ = win.colorPickerDialog(tag, &title, cur_rgb);
            dirty = true;
        }
    }

    (dirty, false, false)
}

pub fn scroll_settings(area: Rect, scroll: &mut ScrollState, delta_y: i32) -> bool {
    let m = compute_metrics(area);
    scroll.set_bounds(m.content_h, m.viewport.h);
    scroll.scroll_wheel(delta_y, 38)
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    settings: &TermSettings,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
    history_cleared_note: bool,
) {
    let m = compute_metrics(area);
    scroll.set_bounds(m.content_h, m.viewport.h);

    let panel_bg = if theme.is_light {
        Color::rgb(255, 255, 255).with_alpha(188)
    } else {
        theme.surface.with_alpha(152)
    };
    let border_col = if theme.is_light {
        theme.border.with_alpha(78)
    } else {
        Color::rgba(255, 255, 255, 28)
    };
    canvas.fill_rounded_rect(area, 10, panel_bg);
    canvas.stroke_rounded_rect(area, 10, border_col);

    // Inline header: Back button, Title, Reset button
    let back_lbl = loc.tr("terminal.set.back", "Back");
    let reset_lbl = loc.tr("terminal.set.reset", "Reset Defaults");
    let title_lbl = loc.tr("terminal.settings", "Terminal Settings");

    let back_hov = ui.is_hovered(id::SET_BACK);
    canvas.fill_rounded_rect(
        m.back_rect,
        8,
        if back_hov {
            theme.accent.with_alpha(38)
        } else if theme.is_light {
            Color::rgba(0, 0, 0, 12)
        } else {
            Color::rgba(255, 255, 255, 18)
        },
    );
    draw_outline_icon(
        canvas,
        IconId::ChevronLeft,
        m.back_rect.x + 8,
        m.back_rect.y + 7,
        16,
        theme.text_primary,
        255,
    );
    canvas.draw_text_px(
        m.back_rect.x + 28,
        m.back_rect.y + 8,
        &back_lbl,
        theme.text_primary,
        14,
        m.back_rect.w - 34,
    );

    let title_x = m.back_rect.right() + 14;
    let title_w = (m.reset_rect.x - title_x - 10).max(40);
    canvas.draw_text_px(title_x, m.hdr_rect.y + 13, &title_lbl, theme.text_primary, 16, title_w);

    draw_button(
        canvas,
        theme,
        ui,
        id::SET_RESET,
        m.reset_rect,
        &reset_lbl,
        ButtonVariant::Standard,
        1,
    );
    draw_divider(canvas, theme, area.x + 10, area.y + HDR_H, (area.w - 20).max(16));

    // Scrollable settings body clipped strictly to `m.viewport`
    canvas.set_clip(Some(m.viewport));
    let sy = scroll.offset;
    let x0 = m.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, m.viewport.y + ry - sy, m.content_w, h);

    // --- Section 1: Behavior & Functions ---
    let sec_beh = loc.tr("terminal.set.sec_behavior", "Behavior & Functions");
    draw_section_header(canvas, theme, row_at(m.y_sec_behavior, 24), &sec_beh, None);

    let l_font = loc.tr("terminal.set.font_size", "Font Size");
    let r_font = row_at(m.y_font, ROW_H);
    draw_option_row(canvas, theme, ui, 0, r_font, &l_font, "", None, 224, false);
    draw_segmented_control(
        canvas,
        theme,
        ui,
        id::SET_FONT_SZ,
        trailing_rect(r_font, 216, 32),
        &["14px", "16px", "18px", "20px"],
        Some(settings.font_idx()),
    );

    let l_cur = loc.tr("terminal.set.cursor_style", "Cursor Style");
    let l_bar = loc.tr("terminal.set.cursor_bar", "Bar");
    let l_blk = loc.tr("terminal.set.cursor_block", "Block");
    let l_und = loc.tr("terminal.set.cursor_underline", "Line");
    let r_cur = row_at(m.y_cursor_style, ROW_H);
    draw_option_row(canvas, theme, ui, 0, r_cur, &l_cur, "", None, 228, false);
    draw_segmented_control(
        canvas,
        theme,
        ui,
        id::SET_CURSOR_STYLE,
        trailing_rect(r_cur, 220, 32),
        &[l_bar.as_str(), l_blk.as_str(), l_und.as_str()],
        Some(settings.cursor_style.idx()),
    );

    let l_blink = loc.tr("terminal.set.cursor_blink", "Blinking Cursor");
    draw_toggle(
        canvas,
        theme,
        ui,
        id::SET_CURSOR_BLINK,
        row_at(m.y_cursor_blink, 44),
        &l_blink,
        settings.cursor_blink,
    );

    let l_path = loc.tr("terminal.set.prompt_path", "Prompt Path Style");
    let l_full = loc.tr("terminal.set.path_full", "Full");
    let l_short = loc.tr("terminal.set.path_short", "Short");
    let r_path = row_at(m.y_path_fmt, ROW_H);
    draw_option_row(canvas, theme, ui, 0, r_path, &l_path, "", None, 192, false);
    draw_segmented_control(
        canvas,
        theme,
        ui,
        id::SET_PATH_FMT,
        trailing_rect(r_path, 184, 32),
        &[l_full.as_str(), l_short.as_str()],
        Some(if settings.short_path { 1 } else { 0 }),
    );

    let l_sb = loc.tr("terminal.set.scrollback", "Scrollback Buffer");
    let r_sb = row_at(m.y_scrollback, ROW_H);
    draw_option_row(canvas, theme, ui, 0, r_sb, &l_sb, "", None, 212, false);
    draw_segmented_control(
        canvas,
        theme,
        ui,
        id::SET_SCROLLBACK,
        trailing_rect(r_sb, 204, 32),
        &["250", "500", "1000"],
        Some(settings.scrollback_idx()),
    );

    let l_cos = loc.tr("terminal.set.copy_on_select", "Auto-Copy Selected Text");
    draw_toggle(
        canvas,
        theme,
        ui,
        id::SET_COPY_ON_SEL,
        row_at(m.y_copy_sel, 44),
        &l_cos,
        settings.copy_on_select,
    );

    let l_as = loc.tr("terminal.set.auto_scroll", "Auto-Scroll on New Output");
    draw_toggle(
        canvas,
        theme,
        ui,
        id::SET_AUTO_SCROLL,
        row_at(m.y_auto_scroll, 44),
        &l_as,
        settings.auto_scroll,
    );

    let l_ch = loc.tr("terminal.set.clear_history", "Command History");
    let l_ch_btn = if history_cleared_note {
        loc.tr("terminal.set.history_cleared", "Cleared")
    } else {
        loc.tr("common.clear", "Clear")
    };
    let r_ch = row_at(m.y_clear_hist, ROW_H);
    draw_option_row(canvas, theme, ui, 0, r_ch, &l_ch, "", None, 140, false);
    draw_button(
        canvas,
        theme,
        ui,
        id::SET_CLEAR_HIST,
        trailing_rect(r_ch, 132, 32),
        &l_ch_btn,
        ButtonVariant::Standard,
        1,
    );

    // --- Section 2: Colors & Appearance ---
    let sec_col = loc.tr("terminal.set.sec_colors", "Colors & Appearance");
    draw_section_header(canvas, theme, row_at(m.y_sec_colors, 24), &sec_col, None);

    // Preset tiles
    for idx in 0..ColorPreset::COUNT {
        let preset = ColorPreset::from_idx(idx);
        let r = preset_rect(&m, sy, idx);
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
            if selected {
                theme.accent
            } else {
                border_col
            },
        );
        // 3 mini color preview circles
        let dot_y = r.y + 8;
        canvas.fill_rounded_rect(Rect::new(r.x + 10, dot_y, 10, 10), 5, Color::from_rgb24(p_bg));
        canvas.stroke_rounded_rect(Rect::new(r.x + 10, dot_y, 10, 10), 5, border_col);
        canvas.fill_rounded_rect(Rect::new(r.x + 24, dot_y, 10, 10), 5, Color::from_rgb24(p_pr));
        canvas.fill_rounded_rect(Rect::new(r.x + 38, dot_y, 10, 10), 5, Color::from_rgb24(p_tx));
        canvas.draw_text_px(
            r.x + 10,
            r.y + 23,
            preset.name(),
            if selected { theme.accent } else { theme.text_primary },
            13,
            r.w - 16,
        );
    }

    // Background opacity
    let l_op = loc.tr("terminal.set.bg_opacity", "Background Opacity");
    let l_glass = loc.tr("terminal.set.op_glass", "Glass");
    let l_frost = loc.tr("terminal.set.op_frosted", "Frosted");
    let l_solid = loc.tr("terminal.set.op_solid", "Solid");
    let r_op = row_at(m.y_opacity, ROW_H);
    draw_option_row(canvas, theme, ui, 0, r_op, &l_op, "", None, 232, false);
    draw_segmented_control(
        canvas,
        theme,
        ui,
        id::SET_OPACITY,
        trailing_rect(r_op, 224, 32),
        &[l_glass.as_str(), l_frost.as_str(), l_solid.as_str()],
        Some(settings.bg_opacity.idx()),
    );

    // Custom color picker rows
    let resolved = settings.resolve_colors(theme);
    let pick_rows: [(i32, WidgetId, &str, &str, Color); 5] = [
        (
            m.y_col_text,
            id::SET_COL_TEXT,
            "terminal.set.col_text",
            "Text Color",
            resolved.text,
        ),
        (
            m.y_col_prompt,
            id::SET_COL_PROMPT,
            "terminal.set.col_prompt",
            "Prompt Color ($)",
            resolved.prompt,
        ),
        (
            m.y_col_admin,
            id::SET_COL_ADMIN,
            "terminal.set.col_admin",
            "Admin Prompt Color (#)",
            resolved.admin_prompt,
        ),
        (
            m.y_col_sel,
            id::SET_COL_SEL,
            "terminal.set.col_sel",
            "Selection Highlight",
            resolved.selection.with_alpha(255),
        ),
        (
            m.y_col_bg,
            id::SET_COL_BG,
            "terminal.set.col_bg",
            "Background Tint",
            resolved.bg.with_alpha(255),
        ),
    ];
    for &(ry, wid, key, fallback, col) in &pick_rows {
        let lbl = loc.tr(key, fallback);
        let row_r = row_at(ry, ROW_H);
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
        canvas.draw_text_px(btn_r.x + 34, btn_r.y + 9, &hex, theme.text_primary, 13, btn_r.w - 40);
    }

    canvas.set_clip(None);
    scroll.draw_scrollbar(canvas, theme, m.sb_track);
}
