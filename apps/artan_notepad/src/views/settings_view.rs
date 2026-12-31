//! # Notepad Categorized Settings View (`src/views/settings_view.rs`)
//!
//! Full-body frosted Settings panel with a top `< Back` sidebar button, category
//! buttons (Appearance, Formatting, Editor, Shortcuts), `NumberInput` controls,
//! and persistent preferences stored via `libartan::settings::AppSettings`.

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_card, draw_divider, draw_outline_icon, draw_section_header, draw_sidebar_item_styled,
    draw_sidebar_panel_styled, draw_sidebar_section_styled, draw_toggle, Canvas, Color, IconId,
    PointerEvent, Rect, SegmentedControl, SidebarStyle, Theme, UiState, ViewTree,
    NUMBER_INPUT_HEIGHT, SEGMENTED_HEIGHT, TOGGLE_HEIGHT,
};

use crate::controllers::notepad_controller::NotepadAction;
use crate::id;
use crate::models::notepad_model::{NotepadModel, SettingsCat};

fn content_rect(tree: &ViewTree) -> Rect {
    let panel = tree.rectOf(id::SETTINGS_PANEL);
    let sb = tree.rectOf(id::SETTINGS_SIDEBAR);
    let x = sb.right() + 12;
    Rect::new(x, panel.y, (panel.right() - x).max(120), panel.h)
}

fn seg_row_rect(body: Rect, y: i32) -> (Rect, Rect) {
    let card = Rect::new(body.x + 16, y, (body.w - 32).max(160), 62);
    let seg_w = (card.w - 28).clamp(150, 260);
    let seg = Rect::new(
        card.right() - seg_w - 12,
        card.y + (card.h - SEGMENTED_HEIGHT) / 2,
        seg_w,
        SEGMENTED_HEIGHT,
    );
    (card, seg)
}

fn num_row_rect(body: Rect, y: i32) -> (Rect, Rect) {
    let card = Rect::new(body.x + 16, y, (body.w - 32).max(160), 58);
    let num_w = 144.min((card.w / 2).max(108));
    let num = Rect::new(
        card.right() - num_w - 12,
        card.y + (card.h - NUMBER_INPUT_HEIGHT) / 2,
        num_w,
        NUMBER_INPUT_HEIGHT,
    );
    (card, num)
}

pub fn handle_key(model: &mut NotepadModel, ch: char) -> (bool, Option<NotepadAction>) {
    if !model.show_settings {
        return (false, None);
    }
    match model.settings_cat {
        SettingsCat::Appearance => {
            let (consumed, val) = model.num_font_size.handle_key(ch);
            if consumed {
                return (true, val.map(NotepadAction::SetFontSizePx));
            }
        }
        SettingsCat::Editor => {
            let (consumed, val) = model.num_tab_size.handle_key(ch);
            if consumed {
                return (true, val.map(|v| NotepadAction::SetTabSpaces(v.max(1) as usize)));
            }
        }
        _ => {}
    }
    (false, None)
}

pub fn scroll_wheel(
    tree: &ViewTree,
    model: &mut NotepadModel,
    mx: i32,
    my: i32,
    delta_y: i32,
) -> Option<NotepadAction> {
    if !model.show_settings || !tree.isVisible(id::SETTINGS_PANEL) {
        return None;
    }
    let body = content_rect(tree);
    match model.settings_cat {
        SettingsCat::Appearance => {
            let y = body.y + 62 + (TOGGLE_HEIGHT + 8) * 3 + 4;
            let (_, num_r) = num_row_rect(body, y);
            if let Some(v) = model.num_font_size.scroll_wheel(num_r, mx, my, delta_y) {
                return Some(NotepadAction::SetFontSizePx(v));
            }
        }
        SettingsCat::Editor => {
            let y = body.y + 62 + (TOGGLE_HEIGHT + 8) * 2 + 4;
            let (_, num_r) = num_row_rect(body, y);
            if let Some(v) = model.num_tab_size.scroll_wheel(num_r, mx, my, delta_y) {
                return Some(NotepadAction::SetTabSpaces(v.max(1) as usize));
            }
        }
        _ => {}
    }
    None
}

/// Returns `(dirty, over_ibeam, Option<NotepadAction>)`.
pub fn handle_pointer(
    tree: &ViewTree,
    ui: &mut UiState,
    model: &mut NotepadModel,
    ev: PointerEvent,
) -> (bool, bool, Option<NotepadAction>) {
    if !model.show_settings || !tree.isVisible(id::SETTINGS_PANEL) {
        return (false, false, None);
    }

    // Sidebar back button + category buttons
    if tree.interact(ui, id::SET_BACK_BTN, ev) {
        let _ = model.num_font_size.commit();
        let _ = model.num_tab_size.commit();
        return (true, false, Some(NotepadAction::ToggleSettings));
    }
    if tree.interact(ui, id::SET_CAT_APPEARANCE, ev) {
        let _ = model.num_tab_size.commit();
        return (
            true,
            false,
            Some(NotepadAction::SelectSettingsCat(SettingsCat::Appearance)),
        );
    }
    if tree.interact(ui, id::SET_CAT_FORMAT, ev) {
        let _ = model.num_font_size.commit();
        let _ = model.num_tab_size.commit();
        return (
            true,
            false,
            Some(NotepadAction::SelectSettingsCat(SettingsCat::Formatting)),
        );
    }
    if tree.interact(ui, id::SET_CAT_EDITOR, ev) {
        let _ = model.num_font_size.commit();
        return (
            true,
            false,
            Some(NotepadAction::SelectSettingsCat(SettingsCat::Editor)),
        );
    }
    if tree.interact(ui, id::SET_CAT_SHORTCUTS, ev) {
        let _ = model.num_font_size.commit();
        let _ = model.num_tab_size.commit();
        return (
            true,
            false,
            Some(NotepadAction::SelectSettingsCat(SettingsCat::Shortcuts)),
        );
    }

    let body = content_rect(tree);
    let row_x = body.x + 16;
    let row_w = (body.w - 32).max(160);
    let mut y = body.y + 62;
    let (mx, my) = ev.coords();

    match model.settings_cat {
        SettingsCat::Appearance => {
            if ui.interact(id::SET_TOG_LINE_NUMS, Rect::new(row_x, y, row_w, TOGGLE_HEIGHT), ev) {
                return (true, false, Some(NotepadAction::ToggleLineNumbers));
            }
            y += TOGGLE_HEIGHT + 8;
            if ui.interact(id::SET_TOG_WORD_WRAP, Rect::new(row_x, y, row_w, TOGGLE_HEIGHT), ev) {
                return (true, false, Some(NotepadAction::ToggleWordWrap));
            }
            y += TOGGLE_HEIGHT + 8;
            if ui.interact(id::SET_TOG_STATUS_BAR, Rect::new(row_x, y, row_w, TOGGLE_HEIGHT), ev) {
                return (true, false, Some(NotepadAction::ToggleStatusBar));
            }
            y += TOGGLE_HEIGHT + 12;
            let (_, num_r) = num_row_rect(body, y);
            let over_ibeam = model.num_font_size.is_over_field(num_r, mx, my);
            let (dirty, val) = model.num_font_size.interact(ui, id::NUM_FONT_SIZE_BASE, num_r, ev);
            return (dirty, over_ibeam, val.map(NotepadAction::SetFontSizePx));
        }
        SettingsCat::Formatting => {
            if ui.interact(id::SET_TOG_FMT_BAR, Rect::new(row_x, y, row_w, TOGGLE_HEIGHT), ev) {
                return (true, false, Some(NotepadAction::ToggleFormatBar));
            }
            y += TOGGLE_HEIGHT + 8;
            if ui.interact(id::SET_TOG_RICH_RENDER, Rect::new(row_x, y, row_w, TOGGLE_HEIGHT), ev) {
                return (true, false, Some(NotepadAction::ToggleRichRender));
            }
            y += TOGGLE_HEIGHT + 8;
            if ui.interact(id::SET_TOG_MD_PREVIEW, Rect::new(row_x, y, row_w, TOGGLE_HEIGHT), ev) {
                return (true, false, Some(NotepadAction::ToggleMdPreview));
            }
            y += TOGGLE_HEIGHT + 12;
            let (_, seg_r) = seg_row_rect(body, y);
            let seg = SegmentedControl::new(id::SEG_ALIGN_BASE, 3);
            if let Some(idx) = seg.interact(ui, seg_r, ev) {
                return (true, false, Some(NotepadAction::SetDefaultAlign(idx)));
            }
        }
        SettingsCat::Editor => {
            if ui.interact(id::SET_TOG_CASE_SENS, Rect::new(row_x, y, row_w, TOGGLE_HEIGHT), ev) {
                return (true, false, Some(NotepadAction::ToggleCaseSensitive));
            }
            y += TOGGLE_HEIGHT + 8;
            if ui.interact(id::SET_TOG_AUTO_INDENT, Rect::new(row_x, y, row_w, TOGGLE_HEIGHT), ev) {
                return (true, false, Some(NotepadAction::ToggleAutoIndent));
            }
            y += TOGGLE_HEIGHT + 12;
            let (_, num_r) = num_row_rect(body, y);
            let over_ibeam = model.num_tab_size.is_over_field(num_r, mx, my);
            let (dirty, val) = model.num_tab_size.interact(ui, id::NUM_TAB_SIZE_BASE, num_r, ev);
            return (
                dirty,
                over_ibeam,
                val.map(|v| NotepadAction::SetTabSpaces(v.max(1) as usize)),
            );
        }
        SettingsCat::Shortcuts => {}
    }

    (false, false, None)
}

fn draw_sidebar_back_pill(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: u32,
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

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    loc: &LocaleCatalog,
    model: &NotepadModel,
) {
    if !model.show_settings || !tree.isVisible(id::SETTINGS_PANEL) {
        return;
    }

    let sb = tree.rectOf(id::SETTINGS_SIDEBAR);
    draw_sidebar_panel_styled(canvas, theme, sb, SidebarStyle::Card);

    // Top `< Back` button + subtle divider + `SETTINGS` section label
    let back_r = tree.rectOf(id::SET_BACK_BTN);
    let l_back = loc.tr("notepad.settings.back", "Back");
    draw_sidebar_back_pill(canvas, theme, ui, id::SET_BACK_BTN, back_r, &l_back);
    draw_divider(canvas, theme, sb.x + 12, sb.y + 48, (sb.w - 24).max(16));

    let l_hdr = loc.tr("notepad.settings.title", "SETTINGS");
    draw_sidebar_section_styled(
        canvas,
        theme,
        Rect::new(sb.x + 6, sb.y + 54, sb.w - 12, 24),
        &l_hdr,
        SidebarStyle::Card,
    );

    let l_app = loc.tr("notepad.settings.cat_appearance", "Appearance");
    let l_fmt = loc.tr("notepad.settings.cat_format", "Formatting");
    let l_ed = loc.tr("notepad.settings.cat_editor", "Editor");
    let l_key = loc.tr("notepad.settings.cat_shortcuts", "Shortcuts");

    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_APPEARANCE,
        tree.rectOf(id::SET_CAT_APPEARANCE),
        &l_app,
        IconId::Palette,
        model.settings_cat == SettingsCat::Appearance,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_FORMAT,
        tree.rectOf(id::SET_CAT_FORMAT),
        &l_fmt,
        IconId::Font,
        model.settings_cat == SettingsCat::Formatting,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_EDITOR,
        tree.rectOf(id::SET_CAT_EDITOR),
        &l_ed,
        IconId::Sliders,
        model.settings_cat == SettingsCat::Editor,
        false,
        SidebarStyle::Card,
    );
    draw_sidebar_item_styled(
        canvas,
        theme,
        ui,
        id::SET_CAT_SHORTCUTS,
        tree.rectOf(id::SET_CAT_SHORTCUTS),
        &l_key,
        IconId::Keyboard,
        model.settings_cat == SettingsCat::Shortcuts,
        false,
        SidebarStyle::Card,
    );

    // Right category detail pane
    let body = content_rect(tree);
    draw_card(canvas, theme, body, 14);

    let row_x = body.x + 16;
    let row_w = (body.w - 32).max(160);
    let hdr_r = Rect::new(row_x, body.y + 12, row_w, 42);
    let mut y = body.y + 62;

    match model.settings_cat {
        SettingsCat::Appearance => {
            let sub = loc.tr(
                "notepad.settings.appearance_sub",
                "Customize display options, font scale, and workspace layout.",
            );
            draw_section_header(canvas, theme, hdr_r, &l_app, Some(&sub));

            let l_ln = loc.tr("notepad.show_line_nums", "Show Line Numbers");
            let l_ww = loc.tr("notepad.word_wrap", "Word Wrap");
            let l_sb = loc.tr("notepad.settings.status_bar", "Show Status Bar");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_LINE_NUMS,
                Rect::new(row_x, y, row_w, TOGGLE_HEIGHT),
                &l_ln,
                model.show_line_numbers,
            );
            y += TOGGLE_HEIGHT + 8;
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_WORD_WRAP,
                Rect::new(row_x, y, row_w, TOGGLE_HEIGHT),
                &l_ww,
                model.word_wrap,
            );
            y += TOGGLE_HEIGHT + 8;
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_STATUS_BAR,
                Rect::new(row_x, y, row_w, TOGGLE_HEIGHT),
                &l_sb,
                model.show_status_bar,
            );
            y += TOGGLE_HEIGHT + 12;

            let (card_r, num_r) = num_row_rect(body, y);
            draw_card(canvas, theme, card_r, 10);
            let l_fs = loc.tr("notepad.settings.font_size", "Font Size");
            canvas.draw_text(
                card_r.x + 12,
                card_r.y + (card_r.h - 16) / 2,
                &l_fs,
                theme.text_primary,
                (num_r.x - card_r.x - 18).max(40),
            );
            model
                .num_font_size
                .draw(canvas, theme, ui, id::NUM_FONT_SIZE_BASE, num_r);
        }
        SettingsCat::Formatting => {
            let sub = loc.tr(
                "notepad.settings.format_sub",
                "Control the formatting toolbar, rich text rendering, and Markdown preview.",
            );
            draw_section_header(canvas, theme, hdr_r, &l_fmt, Some(&sub));

            let l_fb = loc.tr("notepad.settings.show_fmt_bar", "Show Formatting Toolbar");
            let l_rr = loc.tr(
                "notepad.settings.rich_render",
                "Rich Text Formatting View (Bold, Sizes, Links)",
            );
            let l_mp = loc.tr("notepad.settings.md_preview", "Markdown Preview Mode");

            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_FMT_BAR,
                Rect::new(row_x, y, row_w, TOGGLE_HEIGHT),
                &l_fb,
                model.show_format_bar,
            );
            y += TOGGLE_HEIGHT + 8;
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_RICH_RENDER,
                Rect::new(row_x, y, row_w, TOGGLE_HEIGHT),
                &l_rr,
                model.rich_render,
            );
            y += TOGGLE_HEIGHT + 8;
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_MD_PREVIEW,
                Rect::new(row_x, y, row_w, TOGGLE_HEIGHT),
                &l_mp,
                model.md_preview,
            );
            y += TOGGLE_HEIGHT + 12;

            let (card_r, seg_r) = seg_row_rect(body, y);
            draw_card(canvas, theme, card_r, 10);
            let l_al = loc.tr("notepad.settings.default_align", "Default Alignment");
            canvas.draw_text(
                card_r.x + 12,
                card_r.y + (card_r.h - 16) / 2,
                &l_al,
                theme.text_primary,
                (seg_r.x - card_r.x - 18).max(40),
            );
            let a_l = loc.tr("notepad.align.left", "Left");
            let a_c = loc.tr("notepad.align.center", "Center");
            let a_r = loc.tr("notepad.align.right", "Right");
            let seg = SegmentedControl::new(id::SEG_ALIGN_BASE, 3);
            seg.draw(
                canvas,
                theme,
                ui,
                seg_r,
                &[a_l.as_str(), a_c.as_str(), a_r.as_str()],
                Some(model.default_align.as_usize()),
            );
        }
        SettingsCat::Editor => {
            let sub = loc.tr(
                "notepad.settings.editor_sub",
                "Configure search sensitivity, smart list indentation, and tab spacing.",
            );
            draw_section_header(canvas, theme, hdr_r, &l_ed, Some(&sub));

            let l_cs = loc.tr("notepad.case_sensitive", "Case-Sensitive Search");
            let l_ai = loc.tr("notepad.settings.auto_indent", "Auto-Indent & Smart Lists");
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_CASE_SENS,
                Rect::new(row_x, y, row_w, TOGGLE_HEIGHT),
                &l_cs,
                model.case_sensitive,
            );
            y += TOGGLE_HEIGHT + 8;
            draw_toggle(
                canvas,
                theme,
                ui,
                id::SET_TOG_AUTO_INDENT,
                Rect::new(row_x, y, row_w, TOGGLE_HEIGHT),
                &l_ai,
                model.auto_indent,
            );
            y += TOGGLE_HEIGHT + 12;

            let (card_r, num_r) = num_row_rect(body, y);
            draw_card(canvas, theme, card_r, 10);
            let l_ts = loc.tr("notepad.settings.tab_size", "Tab Width");
            canvas.draw_text(
                card_r.x + 12,
                card_r.y + (card_r.h - 16) / 2,
                &l_ts,
                theme.text_primary,
                (num_r.x - card_r.x - 18).max(40),
            );
            model
                .num_tab_size
                .draw(canvas, theme, ui, id::NUM_TAB_SIZE_BASE, num_r);
        }
        SettingsCat::Shortcuts => {
            let sub = loc.tr(
                "notepad.settings.shortcuts_sub",
                "Keyboard shortcuts and application version details.",
            );
            draw_section_header(canvas, theme, hdr_r, &l_key, Some(&sub));

            let entries = [
                ("Ctrl + N", loc.tr("notepad.new_tab", "New Tab")),
                ("Ctrl + O", loc.tr("notepad.open", "Open")),
                ("Ctrl + S", loc.tr("notepad.save", "Save")),
                ("Ctrl + F", loc.tr("notepad.find_replace", "Find & Replace")),
                ("Ctrl + B", loc.tr("notepad.fmt.bold", "Bold")),
                ("Ctrl + Z / Y", loc.tr("notepad.undo", "Undo / Redo")),
                ("Esc", loc.tr("notepad.settings.esc_hint", "Close Find, Preview, or Settings")),
            ];

            let list_h = (entries.len() as i32) * 32 + 12;
            let card_r = Rect::new(row_x, y, row_w, list_h);
            draw_card(canvas, theme, card_r, 10);
            let mut ry = card_r.y + 8;
            for (idx, (k, desc)) in entries.iter().enumerate() {
                if idx > 0 {
                    draw_divider(canvas, theme, card_r.x + 12, ry - 2, card_r.w - 24);
                }
                let pill_w = (Canvas::measure_text_px(k, 13) + 16).max(68);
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

            let about_y = card_r.bottom() + 12;
            if about_y + 38 <= body.bottom() - 8 {
                let about_r = Rect::new(row_x, about_y, row_w, 36);
                draw_card(canvas, theme, about_r, 10);
                let about_lbl = loc.tr(
                    "notepad.settings.about",
                    "Artan Notepad v1.0.0  •  Rich Text & Markdown Edition",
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
    }
}
