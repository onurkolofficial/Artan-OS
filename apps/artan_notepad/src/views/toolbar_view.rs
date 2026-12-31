//! # Notepad Unified 44px CSD Header View (`src/views/toolbar_view.rs`)
//!
//! Combines the app icon, File/Edit dropdown menus, Chrome-style document tabs
//! (with active accent bottom underline), `+` new-tab button, Rich-view toggle,
//! Formatting-bar toggle, Find, Settings gear, window drag region, and CSD controls
//! into one slim 44px bar.

use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_divider, draw_icon, draw_outline_icon, ArtanWindow, Canvas, Color, CsdState, IconId,
    PointerEvent, Rect, TabStripAction, TabStripItem, Theme, UiState, ViewTree, CSD_HEADER_H,
};

use crate::controllers::notepad_controller::NotepadAction;
use crate::id;
use crate::models::notepad_model::NotepadModel;

#[allow(clippy::too_many_arguments)]
pub fn handle_header_pointer(
    win: &mut ArtanWindow,
    csd: &mut CsdState,
    tree: &ViewTree,
    ui: &mut UiState,
    model: &mut NotepadModel,
    win_w: i32,
    win_h: i32,
    ev: PointerEvent,
) -> (bool, Option<NotepadAction>) {
    let file_r = tree.rectOf(id::BTN_MENU_FILE);
    let edit_r = tree.rectOf(id::BTN_MENU_EDIT);
    let rich_r = tree.rectOf(id::BTN_RICH_TOGGLE);
    let fmt_r = tree.rectOf(id::BTN_FORMAT_BAR);
    let find_r = tree.rectOf(id::BTN_FIND);
    let set_r = tree.rectOf(id::BTN_SETTINGS);

    if ui.interact(id::BTN_MENU_FILE, file_r, ev) {
        return (
            true,
            Some(NotepadAction::OpenFileMenu {
                x: file_r.x,
                y: CSD_HEADER_H,
                win_w,
                win_h,
            }),
        );
    }
    if ui.interact(id::BTN_MENU_EDIT, edit_r, ev) {
        return (
            true,
            Some(NotepadAction::OpenEditMenu {
                x: edit_r.x,
                y: CSD_HEADER_H,
                win_w,
                win_h,
            }),
        );
    }
    if ui.interact(id::BTN_RICH_TOGGLE, rich_r, ev) {
        return (true, Some(NotepadAction::ToggleRichRender));
    }
    if ui.interact(id::BTN_FORMAT_BAR, fmt_r, ev) {
        return (true, Some(NotepadAction::ToggleFormatBar));
    }
    if ui.interact(id::BTN_FIND, find_r, ev) {
        return (true, Some(NotepadAction::ToggleFind));
    }
    if ui.interact(id::BTN_SETTINGS, set_r, ev) {
        return (true, Some(NotepadAction::ToggleSettings));
    }

    let zone = tree.rectOf(id::TAB_STRIP);
    let (tab_hit, tab_act) = model
        .tab_strip
        .interact(zone, model.tabs.len(), true, true, ui, ev);
    match tab_act {
        TabStripAction::NewTab => return (true, Some(NotepadAction::NewTab)),
        TabStripAction::Select(i) => return (true, Some(NotepadAction::SelectTab(i))),
        TabStripAction::Close(i) => return (true, Some(NotepadAction::RequestCloseTab(i))),
        TabStripAction::Scrolled => return (true, None),
        TabStripAction::None => {}
    }

    let mut excludes = model
        .tab_strip
        .layout(zone, model.tabs.len(), true)
        .exclude_rects();
    excludes.push(file_r);
    excludes.push(edit_r);
    excludes.push(rich_r);
    excludes.push(fmt_r);
    excludes.push(find_r);
    excludes.push(set_r);
    let consumed = csd.interact_header(win, ui, ev, &excludes);
    (consumed || tab_hit, None)
}

fn draw_menu_pill(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    id: u32,
    rect: Rect,
    label: &str,
) {
    let hovered = ui.is_hovered(id);
    let active = ui.is_active(id);
    if hovered || active {
        let bg = if active {
            theme.accent.with_alpha(if theme.is_light { 44 } else { 52 })
        } else if theme.is_light {
            Color::rgba(0, 0, 0, 14)
        } else {
            Color::rgba(255, 255, 255, 22)
        };
        canvas.fill_rounded_rect(rect, 7, bg);
    }
    let fg = if hovered || active {
        theme.text_primary
    } else {
        theme.text_primary.mix(theme.text_muted, 36)
    };
    canvas.draw_text_centered(rect, label, fg, 1);
}

fn draw_icon_pill(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    id: u32,
    rect: Rect,
    icon: IconId,
    toggled: bool,
    bordered: bool,
) {
    let hovered = ui.is_hovered(id);
    let active = ui.is_active(id);
    let bg = if toggled {
        theme.accent.with_alpha(if theme.is_light { 42 } else { 54 })
    } else if active {
        theme.accent.with_alpha(if theme.is_light { 36 } else { 44 })
    } else if hovered {
        if theme.is_light {
            Color::rgba(0, 0, 0, 16)
        } else {
            Color::rgba(255, 255, 255, 28)
        }
    } else if bordered {
        if theme.is_light {
            Color::rgba(255, 255, 255, 130)
        } else {
            theme.surface_alt.with_alpha(92)
        }
    } else {
        Color::TRANSPARENT
    };
    if bg.a() > 0 {
        canvas.fill_rounded_rect(rect, 8, bg);
    }
    if bordered || toggled {
        let rim = if toggled {
            theme.accent.with_alpha(150)
        } else if theme.is_light {
            theme.border.with_alpha(86)
        } else {
            Color::rgba(255, 255, 255, 36)
        };
        canvas.stroke_rounded_rect(rect, 8, rim);
    }
    let fg = if toggled {
        if theme.is_light {
            theme.accent.darken(14)
        } else {
            theme.accent.lighten(24)
        }
    } else if hovered || active {
        theme.text_primary
    } else {
        theme.text_primary.mix(theme.text_muted, 56)
    };
    draw_outline_icon(
        canvas,
        icon,
        rect.x + (rect.w - 16) / 2,
        rect.y + (rect.h - 16) / 2,
        16,
        fg,
        255,
    );
}

pub fn render_header(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    loc: &LocaleCatalog,
    model: &NotepadModel,
) {
    let w = canvas.width();
    let hdr_bg = if theme.is_light {
        Color::rgb(255, 255, 255).mix(theme.surface, 44).with_alpha(96)
    } else {
        theme.surface.with_alpha(72)
    };
    canvas.fill_rect(Rect::new(0, 0, w, CSD_HEADER_H), hdr_bg);

    // 1. App icon on far left
    draw_icon(canvas, theme, IconId::Notes, 12, 11, 22, 255);

    // 2. File & Edit dropdown menu pills integrated into the CSD header
    let file_r = tree.rectOf(id::BTN_MENU_FILE);
    let edit_r = tree.rectOf(id::BTN_MENU_EDIT);
    let l_file = loc.tr("notepad.menu_file", "File");
    let l_edit = loc.tr("notepad.menu_edit", "Edit");
    draw_menu_pill(canvas, theme, ui, id::BTN_MENU_FILE, file_r, &l_file);
    draw_menu_pill(canvas, theme, ui, id::BTN_MENU_EDIT, edit_r, &l_edit);

    // Subtle vertical separator between menu pills and document tabs
    let sep_col = if theme.is_light {
        theme.border.with_alpha(76)
    } else {
        Color::rgba(255, 255, 255, 26)
    };
    canvas.fill_rect(Rect::new(edit_r.right() + 9, 12, 1, 20), sep_col);

    // 3. Scrollable document tabs + `+` button (powered by Artan UI `TabStrip`)
    let labels = model.tab_labels();
    let items: Vec<TabStripItem<'_>> = labels
        .iter()
        .map(|lbl| TabStripItem {
            label: lbl.as_str(),
            icon: IconId::FileText,
        })
        .collect();
    let zone = tree.rectOf(id::TAB_STRIP);
    model
        .tab_strip
        .draw(canvas, theme, ui, zone, &items, model.active_tab, true, true);

    // 4. Right utility buttons: Rich View, Formatting Bar, Find, Settings Gear + CSD controls
    draw_icon_pill(
        canvas,
        theme,
        ui,
        id::BTN_RICH_TOGGLE,
        tree.rectOf(id::BTN_RICH_TOGGLE),
        IconId::Sparkles,
        model.rich_render,
        false,
    );
    draw_icon_pill(
        canvas,
        theme,
        ui,
        id::BTN_FORMAT_BAR,
        tree.rectOf(id::BTN_FORMAT_BAR),
        IconId::Font,
        model.show_format_bar,
        false,
    );
    draw_icon_pill(
        canvas,
        theme,
        ui,
        id::BTN_FIND,
        tree.rectOf(id::BTN_FIND),
        IconId::Search,
        model.show_find,
        false,
    );
    draw_icon_pill(
        canvas,
        theme,
        ui,
        id::BTN_SETTINGS,
        tree.rectOf(id::BTN_SETTINGS),
        IconId::Settings,
        model.show_settings,
        true,
    );

    canvas.fill_rect(Rect::new(w - 116, 13, 1, 18), sep_col);
    CsdState::draw_window_controls(canvas, theme, ui);

    // Crisp bottom hairline divider separating the 44px header from editor / aux bars
    draw_divider(canvas, theme, 8, CSD_HEADER_H - 1, (w - 16).max(16));
}
