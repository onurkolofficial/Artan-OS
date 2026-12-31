//! # Video Player Categorized Sidebar Settings View (`src/views/settings_view.rs`)
//!
//! Unified Artan OS 2-column frosted Settings layout with `SelectBox` for 7-step
//! default playback speed and `NumberInput` for frame seek stepping.

use alloc::string::String;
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
use crate::models::video_model::{VideoPrefs, VideoSettingsCat, SPEED_LABELS};

const CARD_HDR_H: i32 = 58;
const ROW_H: i32 = 48;
const TOG_H: i32 = 44;
const GAP: i32 = 8;

struct LayoutRects {
    sidebar: Rect,
    back_rect: Rect,
    cat_playback: Rect,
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
    let cat_playback = Rect::new(item_x, sidebar.y + 82, item_w, SIDEBAR_ITEM_HEIGHT);
    let cat_display = Rect::new(item_x, cat_playback.bottom() + 6, item_w, SIDEBAR_ITEM_HEIGHT);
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
        cat_playback,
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

fn category_content_h(cat: VideoSettingsCat) -> i32 {
    match cat {
        VideoSettingsCat::Playback => 10 + (ROW_H + GAP) * 2 + (TOG_H + GAP) * 3 + 16,
        VideoSettingsCat::Display => 10 + (ROW_H + GAP) + (TOG_H + GAP) * 3 + 16,
        VideoSettingsCat::Shortcuts => 10 + (9 * 30 + 14) + GAP + 38 + 16,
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

fn speed_select_rect(l: &LayoutRects, sy: i32) -> Rect {
    let row = Rect::new(l.viewport.x + 12, l.viewport.y + 10 - sy, l.content_w, ROW_H);
    trailing_rect(row, 180, SELECT_BOX_HEIGHT)
}

fn speed_items() -> Vec<String> {
    SPEED_LABELS.iter().map(|s| String::from(*s)).collect()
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

pub fn commit_numbers(prefs: &mut VideoPrefs, num_seek_step: &mut NumberInput) -> bool {
    if num_seek_step.commit() {
        prefs.seek_step_frames = num_seek_step.value.clamp(1, 30);
        return true;
    }
    false
}

/// Returns `(consumed, prefs_changed)`.
pub fn handle_settings_key(
    prefs: &mut VideoPrefs,
    cat: VideoSettingsCat,
    sel_speed: &mut SelectBox,
    num_seek_step: &mut NumberInput,
    ch: char,
) -> (bool, bool) {
    if cat == VideoSettingsCat::Playback && sel_speed.open {
        let (consumed, picked) = sel_speed.on_key(SPEED_LABELS.len(), ch);
        if let Some(idx) = picked {
            prefs.default_speed_idx = idx.min(SPEED_LABELS.len() - 1);
            return (true, true);
        }
        if consumed {
            return (true, false);
        }
    }
    if cat == VideoSettingsCat::Playback && num_seek_step.focused {
        let (c, v) = num_seek_step.handle_key(ch);
        if c {
            if let Some(step) = v {
                prefs.seek_step_frames = step.clamp(1, 30);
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
    cat: VideoSettingsCat,
    prefs: &mut VideoPrefs,
    sel_speed: &mut SelectBox,
    num_seek_step: &mut NumberInput,
    scroll: &mut ScrollState,
    mx: i32,
    my: i32,
    delta_y: i32,
) -> (bool, bool) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    if cat == VideoSettingsCat::Playback && sel_speed.open {
        let anchor = speed_select_rect(&l, scroll.offset);
        return (
            sel_speed.on_scroll(anchor, SPEED_LABELS.len(), area, mx, my, delta_y),
            false,
        );
    }

    if l.viewport.contains(mx, my) && cat == VideoSettingsCat::Playback {
        let sy = scroll.offset;
        let x0 = l.viewport.x + 12;
        let row_y = 10 + (ROW_H + GAP) + (TOG_H + GAP) * 3;
        let row = Rect::new(x0, l.viewport.y + row_y - sy, l.content_w, ROW_H);
        let r_num = trailing_rect(row, 144, NUMBER_INPUT_HEIGHT);
        if let Some(step) = num_seek_step.scroll_wheel(r_num, mx, my, delta_y) {
            prefs.seek_step_frames = step.clamp(1, 30);
            return (true, true);
        }
    }

    (scroll.scroll_wheel(delta_y, 38), false)
}

pub struct VideoSettingsPointerOut {
    pub dirty: bool,
    pub over_ibeam: bool,
    pub close_settings: bool,
    pub prefs_changed: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn handle_settings_pointer(
    area: Rect,
    ui: &mut UiState,
    prefs: &mut VideoPrefs,
    cat: &mut VideoSettingsCat,
    sel_speed: &mut SelectBox,
    num_seek_step: &mut NumberInput,
    scroll: &mut ScrollState,
    ev: PointerEvent,
) -> VideoSettingsPointerOut {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(*cat), l.viewport.h);

    let mut out = VideoSettingsPointerOut {
        dirty: false,
        over_ibeam: false,
        close_settings: false,
        prefs_changed: false,
    };

    // 1. Open SelectBox intercepts pointer events first
    if *cat == VideoSettingsCat::Playback && sel_speed.open {
        let anchor = speed_select_rect(&l, scroll.offset);
        let (consumed, picked) = sel_speed.interact(anchor, SPEED_LABELS.len(), area, ev);
        if let Some(idx) = picked {
            prefs.default_speed_idx = idx.min(SPEED_LABELS.len() - 1);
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
        sel_speed.open = false;
        out.prefs_changed |= commit_numbers(prefs, num_seek_step);
        out.dirty = true;
        out.close_settings = true;
        return out;
    }

    for (cid, rect, target) in [
        (id::SET_CAT_PLAYBACK, l.cat_playback, VideoSettingsCat::Playback),
        (id::SET_CAT_DISPLAY, l.cat_display, VideoSettingsCat::Display),
        (
            id::SET_CAT_SHORTCUTS,
            l.cat_shortcuts,
            VideoSettingsCat::Shortcuts,
        ),
    ] {
        if ui.interact(cid, rect, ev) {
            sel_speed.open = false;
            out.prefs_changed |= commit_numbers(prefs, num_seek_step);
            if *cat != target {
                *cat = target;
                scroll.offset = 0;
            }
            out.dirty = true;
            return out;
        }
    }

    if ui.interact(id::SET_RESET, l.reset_rect, ev) {
        *prefs = VideoPrefs::defaults();
        sel_speed.selected = prefs.default_speed_idx;
        sel_speed.open = false;
        sel_speed.hovered = None;
        num_seek_step.set_value(prefs.seek_step_frames);
        num_seek_step.focused = false;
        out.dirty = true;
        out.prefs_changed = true;
        return out;
    }

    if scroll.interact_scrollbar(l.sb_track, ev) {
        out.dirty = true;
    }

    let (mx, my) = ev.coords();
    if !l.viewport.contains(mx, my) || l.sb_track.contains(mx, my) {
        if matches!(ev, PointerEvent::Down { button: 1, .. }) && num_seek_step.focused {
            out.prefs_changed |= commit_numbers(prefs, num_seek_step);
            out.dirty = true;
        }
        return out;
    }

    let sy = scroll.offset;
    let x0 = l.viewport.x + 12;
    let row_at = |ry: i32, h: i32| Rect::new(x0, l.viewport.y + ry - sy, l.content_w, h);

    match *cat {
        VideoSettingsCat::Playback => {
            let mut y = 10;
            let anchor = trailing_rect(row_at(y, ROW_H), 180, SELECT_BOX_HEIGHT);
            let (d_sel, picked) = sel_speed.interact(anchor, SPEED_LABELS.len(), area, ev);
            out.dirty |= d_sel;
            if let Some(idx) = picked {
                prefs.default_speed_idx = idx.min(SPEED_LABELS.len() - 1);
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_AUTOPLAY, row_at(y, TOG_H), ev) {
                prefs.autoplay = !prefs.autoplay;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_LOOP, row_at(y, TOG_H), ev) {
                prefs.default_loop = !prefs.default_loop;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_AUTO_NEXT, row_at(y, TOG_H), ev) {
                prefs.auto_advance = !prefs.auto_advance;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            let r_num = trailing_rect(row_at(y, ROW_H), 144, NUMBER_INPUT_HEIGHT);
            if num_seek_step.is_over_field(r_num, mx, my) {
                out.over_ibeam = true;
            }
            let (d, v) = num_seek_step.interact(ui, id::ID_SET_NUM_STEP_BASE, r_num, ev);
            out.dirty |= d;
            if let Some(step) = v {
                prefs.seek_step_frames = step.clamp(1, 30);
                out.prefs_changed = true;
            }
        }
        VideoSettingsCat::Display => {
            let mut y = 10;
            let seg_r = trailing_rect(row_at(y, ROW_H), 210, 32);
            if let Some(idx) = interact_segmented(ui, id::ID_SET_SEG_SCALE_BASE, seg_r, 2, ev) {
                prefs.scale_mode = idx.min(1);
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += ROW_H + GAP;

            if ui.interact(id::SET_TOG_OSD, row_at(y, TOG_H), ev) {
                prefs.show_osd = !prefs.show_osd;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_START_PL, row_at(y, TOG_H), ev) {
                prefs.open_playlist_on_start = !prefs.open_playlist_on_start;
                out.dirty = true;
                out.prefs_changed = true;
            }
            y += TOG_H + GAP;

            if ui.interact(id::SET_TOG_FRAME_CNT, row_at(y, TOG_H), ev) {
                prefs.show_frame_counter = !prefs.show_frame_counter;
                out.dirty = true;
                out.prefs_changed = true;
            }
        }
        VideoSettingsCat::Shortcuts => {}
    }

    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    area: Rect,
    prefs: &VideoPrefs,
    cat: VideoSettingsCat,
    sel_speed: &SelectBox,
    num_seek_step: &NumberInput,
    scroll: &mut ScrollState,
    loc: &LocaleCatalog,
) {
    let l = compute_layout(area);
    scroll.set_bounds(category_content_h(cat), l.viewport.h);

    // Left Sidebar Card
    draw_sidebar_panel_styled(canvas, theme, l.sidebar, SidebarStyle::Card);
    let back_lbl = loc.tr("video.settings.back", "Back");
    draw_sidebar_back_pill(canvas, theme, ui, id::SET_BACK, l.back_rect, &back_lbl);
    draw_divider(
        canvas,
        theme,
        l.sidebar.x + 12,
        l.sidebar.y + 48,
        (l.sidebar.w - 24).max(16),
    );

    let sec_lbl = loc.tr("video.settings.title", "SETTINGS");
    draw_sidebar_section_styled(
        canvas,
        theme,
        Rect::new(l.sidebar.x + 6, l.sidebar.y + 54, l.sidebar.w - 12, 24),
        &sec_lbl,
        SidebarStyle::Card,
    );

    let l_play = loc.tr("video.settings.cat_playback", "Playback");
    let l_disp = loc.tr("video.settings.cat_display", "Display & HUD");
    let l_keys = loc.tr("video.settings.cat_shortcuts", "Shortcuts");

    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_PLAYBACK,
        l.cat_playback,
        &l_play,
        IconId::Sliders,
        cat == VideoSettingsCat::Playback,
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
        cat == VideoSettingsCat::Display,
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
        cat == VideoSettingsCat::Shortcuts,
        false,
        SidebarStyle::Card,
    );

    // Right Content Card
    draw_card(canvas, theme, l.content_card, 14);
    let (hdr_title, hdr_sub) = match cat {
        VideoSettingsCat::Playback => (
            l_play,
            loc.tr(
                "video.settings.playback_sub",
                "Default playback speed, looping, playlist advancing, and frame stepping.",
            ),
        ),
        VideoSettingsCat::Display => (
            l_disp,
            loc.tr(
                "video.settings.display_sub",
                "Customize cinema aspect scaling, viewport OSD overlay, and drawer defaults.",
            ),
        ),
        VideoSettingsCat::Shortcuts => (
            l_keys,
            loc.tr(
                "video.settings.shortcuts_sub",
                "Keyboard shortcuts and Video Player version details.",
            ),
        ),
    };
    draw_section_header(canvas, theme, l.hdr_rect, &hdr_title, Some(&hdr_sub));

    let reset_lbl = loc.tr("video.settings.reset", "Reset Defaults");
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
    let mut speed_anchor = Rect::default();

    canvas.set_clip(Some(l.viewport));

    match cat {
        VideoSettingsCat::Playback => {
            let mut y = 10;
            let l_spd = loc.tr("video.settings.default_speed", "Default Playback Speed");
            let r_spd = row_at(y, ROW_H);
            draw_option_row(canvas, theme, ui, 0, r_spd, &l_spd, "", None, 190, false);
            speed_anchor = trailing_rect(r_spd, 180, SELECT_BOX_HEIGHT);
            let cur_lbl = SPEED_LABELS
                .get(prefs.default_speed_idx)
                .copied()
                .unwrap_or("1.0x");
            let hov = speed_anchor.contains(ui.mouse_x, ui.mouse_y) && !sel_speed.open;
            sel_speed.draw_header(canvas, theme, speed_anchor, cur_lbl, hov);
            y += ROW_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_AUTOPLAY,
                row_at(y, TOG_H),
                &loc.tr("video.settings.autoplay", "Auto-Play Video on Open"),
                prefs.autoplay,
            );
            y += TOG_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_LOOP,
                row_at(y, TOG_H),
                &loc.tr("video.settings.loop", "Loop Playback by Default"),
                prefs.default_loop,
            );
            y += TOG_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_AUTO_NEXT,
                row_at(y, TOG_H),
                &loc.tr(
                    "video.settings.auto_next",
                    "Auto-Advance to Next Video in Folder",
                ),
                prefs.auto_advance,
            );
            y += TOG_H + GAP;

            let r_step = row_at(y, ROW_H);
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r_step,
                &loc.tr("video.settings.seek_step", "Frame Seek Step (Arrow Keys)"),
                "",
                None,
                152,
                false,
            );
            num_seek_step.draw(
                canvas,
                theme,
                ui,
                id::ID_SET_NUM_STEP_BASE,
                trailing_rect(r_step, 144, NUMBER_INPUT_HEIGHT),
            );
        }
        VideoSettingsCat::Display => {
            let mut y = 10;
            let r_sc = row_at(y, ROW_H);
            let fit_lbl = loc.tr("video.scale_fit", "Fit");
            let fill_lbl = loc.tr("video.scale_fill", "Fill");
            draw_option_row(
                canvas,
                theme,
                ui,
                0,
                r_sc,
                &loc.tr("video.settings.scale_mode", "Video Scaling Mode"),
                "",
                None,
                218,
                false,
            );
            draw_segmented_control(
                canvas,
                theme,
                ui,
                id::ID_SET_SEG_SCALE_BASE,
                trailing_rect(r_sc, 210, 32),
                &[fit_lbl.as_str(), fill_lbl.as_str()],
                Some(prefs.scale_mode.min(1)),
            );
            y += ROW_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_OSD,
                row_at(y, TOG_H),
                &loc.tr("video.settings.show_osd", "Show Viewport Telemetry HUD"),
                prefs.show_osd,
            );
            y += TOG_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_START_PL,
                row_at(y, TOG_H),
                &loc.tr(
                    "video.settings.start_pl",
                    "Open Playlist Drawer on Startup",
                ),
                prefs.open_playlist_on_start,
            );
            y += TOG_H + GAP;

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_FRAME_CNT,
                row_at(y, TOG_H),
                &loc.tr(
                    "video.settings.frame_cnt",
                    "Show Frame Counter in Transport Bar",
                ),
                prefs.show_frame_counter,
            );
        }
        VideoSettingsCat::Shortcuts => {
            let entries = [
                ("Space", loc.tr("video.sc.play", "Play / Pause Video")),
                ("Left / Right", loc.tr("video.sc.step", "Step Frames Backward / Forward")),
                ("PgUp / PgDn", loc.tr("video.sc.playlist_nav", "Previous / Next Video")),
                ("L", loc.tr("video.sc.loop", "Toggle Loop Playback")),
                ("S", loc.tr("video.sc.speed", "Cycle Playback Speed")),
                ("F", loc.tr("video.sc.scale", "Toggle Fit / Fill Scaling")),
                ("P / I", loc.tr("video.sc.panels", "Toggle Playlist / Media Info")),
                ("Ctrl + O", loc.tr("video.sc.open", "Open Video File")),
                ("Ctrl + ,", loc.tr("video.sc.settings", "Open / Close Settings")),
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
                "video.settings.about",
                "Artan Video Player v1.0.0  -  AVI, MJPEG, Y4M & ARTVid Cinema Engine",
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

    if cat == VideoSettingsCat::Playback && sel_speed.open {
        let items = speed_items();
        sel_speed.draw_popup(canvas, theme, speed_anchor, &items, area);
    }
}
