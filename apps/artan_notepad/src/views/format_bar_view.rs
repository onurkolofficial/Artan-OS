//! # Notepad Optional Formatting & Markdown Toolbar (`src/views/format_bar_view.rs`)
//!
//! Renders inside the collapsible sub-bar slot alongside Find/Replace, providing
//! one-click text styling (Bold, Italic, Underline, Strikethrough, Heading, Link),
//! alignment (Left, Center, Right), lists (Bullet, Numbered, Checklist, Inline Code),
//! Rich visual rendering toggle, and Markdown Preview toggle.

use libartan::locale::LocaleCatalog;
use libartan_ui::{Canvas, Color, PointerEvent, Rect, Theme, UiState, ViewTree};

use crate::controllers::notepad_controller::NotepadAction;
use crate::id;
use crate::models::notepad_model::NotepadModel;

pub fn handle_pointer(
    tree: &ViewTree,
    ui: &mut UiState,
    model: &NotepadModel,
    ev: PointerEvent,
) -> Option<NotepadAction> {
    if !model.show_format_bar || model.show_settings || !tree.isVisible(id::FORMAT_BAR) {
        return None;
    }

    if tree.interact(ui, id::FMT_BOLD, ev) {
        Some(NotepadAction::FmtBold)
    } else if tree.interact(ui, id::FMT_ITALIC, ev) {
        Some(NotepadAction::FmtItalic)
    } else if tree.interact(ui, id::FMT_UNDERLINE, ev) {
        Some(NotepadAction::FmtUnderline)
    } else if tree.interact(ui, id::FMT_STRIKE, ev) {
        Some(NotepadAction::FmtStrike)
    } else if tree.interact(ui, id::FMT_HEADING, ev) {
        Some(NotepadAction::FmtHeading)
    } else if tree.interact(ui, id::FMT_LINK, ev) {
        Some(NotepadAction::PromptInsertLink)
    } else if tree.interact(ui, id::FMT_ALIGN_L, ev) {
        Some(NotepadAction::FmtAlign(0))
    } else if tree.interact(ui, id::FMT_ALIGN_C, ev) {
        Some(NotepadAction::FmtAlign(1))
    } else if tree.interact(ui, id::FMT_ALIGN_R, ev) {
        Some(NotepadAction::FmtAlign(2))
    } else if tree.interact(ui, id::FMT_BULLET, ev) {
        Some(NotepadAction::FmtBullet)
    } else if tree.interact(ui, id::FMT_NUMBERED, ev) {
        Some(NotepadAction::FmtNumbered)
    } else if tree.interact(ui, id::FMT_CHECKLIST, ev) {
        Some(NotepadAction::FmtChecklist)
    } else if tree.interact(ui, id::FMT_CODE, ev) {
        Some(NotepadAction::FmtInlineCode)
    } else if tree.interact(ui, id::FMT_RICH_PILL, ev) {
        Some(NotepadAction::ToggleRichRender)
    } else if tree.interact(ui, id::FMT_MD_PREVIEW, ev) {
        Some(NotepadAction::ToggleMdPreview)
    } else {
        None
    }
}

fn draw_fmt_pill_bg(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: u32,
    rect: Rect,
    toggled: bool,
) -> Color {
    let hovered = ui.is_hovered(wid);
    let pressed = ui.is_active(wid);
    let bg = if toggled {
        theme.accent.with_alpha(if theme.is_light { 44 } else { 58 })
    } else if pressed {
        theme.accent.with_alpha(if theme.is_light { 36 } else { 44 })
    } else if hovered {
        if theme.is_light {
            Color::rgba(0, 0, 0, 16)
        } else {
            Color::rgba(255, 255, 255, 24)
        }
    } else if theme.is_light {
        Color::rgba(255, 255, 255, 92)
    } else {
        theme.surface.with_alpha(72)
    };
    canvas.fill_rounded_rect(rect, 7, bg);
    let rim = if toggled {
        theme.accent.with_alpha(155)
    } else if hovered {
        if theme.is_light {
            theme.border.with_alpha(95)
        } else {
            Color::rgba(255, 255, 255, 42)
        }
    } else if theme.is_light {
        theme.border.with_alpha(48)
    } else {
        Color::rgba(255, 255, 255, 18)
    };
    canvas.stroke_rounded_rect(rect, 7, rim);

    if toggled {
        if theme.is_light {
            theme.accent.darken(16)
        } else {
            theme.accent.lighten(26)
        }
    } else if hovered || pressed {
        theme.text_primary
    } else {
        theme.text_primary.mix(theme.text_muted, 30)
    }
}

fn draw_styled_glyph_btn(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: u32,
    rect: Rect,
    label: &str,
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    toggled: bool,
) {
    if rect.w <= 4 || rect.h <= 4 {
        return;
    }
    let fg = draw_fmt_pill_bg(canvas, theme, ui, wid, rect, toggled);
    let px = 14;
    let tw = Canvas::measure_text_px(label, px);
    let tx = rect.x + (rect.w - tw) / 2;
    let ty = rect.y + (rect.h - px) / 2;
    let _ = canvas.draw_text_styled_px(tx, ty, label, fg, px, rect.w - 4, bold, italic);
    if underline {
        canvas.fill_rect(Rect::new(tx, ty + px - 1, tw.max(6), 1), fg);
    }
    if strike {
        canvas.fill_rect(Rect::new(tx - 1, ty + px / 2, tw.max(6) + 2, 1), fg);
    }
}

fn draw_align_btn(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: u32,
    rect: Rect,
    align: u8,
) {
    if rect.w <= 4 || rect.h <= 4 {
        return;
    }
    let fg = draw_fmt_pill_bg(canvas, theme, ui, wid, rect, false);
    let max_w = 12;
    let widths = [12, 8, 12, 7];
    let base_x = rect.x + (rect.w - max_w) / 2;
    let base_y = rect.y + (rect.h - 11) / 2;
    for (i, &lw) in widths.iter().enumerate() {
        let lx = match align {
            1 => base_x + (max_w - lw) / 2,
            2 => base_x + (max_w - lw),
            _ => base_x,
        };
        canvas.fill_rect(Rect::new(lx, base_y + (i as i32) * 3, lw, 1), fg);
    }
}

fn draw_vsep(canvas: &mut Canvas<'_>, theme: &Theme, x: i32, bar: Rect) {
    let col = if theme.is_light {
        theme.border.with_alpha(72)
    } else {
        Color::rgba(255, 255, 255, 24)
    };
    canvas.fill_rect(Rect::new(x, bar.y + 8, 1, bar.h - 16), col);
}

pub fn render(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    tree: &ViewTree,
    loc: &LocaleCatalog,
    model: &NotepadModel,
) {
    let Some(fbar) = tree.getById(id::FORMAT_BAR) else {
        return;
    };
    if !fbar.visible || !model.show_format_bar || model.show_settings {
        return;
    }

    canvas.fill_rounded_rect(
        fbar.rect,
        8,
        theme.surface_alt.with_alpha(if theme.is_light { 135 } else { 102 }),
    );
    canvas.stroke_rounded_rect(
        fbar.rect,
        8,
        if theme.is_light {
            theme.border.with_alpha(58)
        } else {
            Color::rgba(255, 255, 255, 20)
        },
    );

    // Group 1: Bold, Italic, Underline, Strike, Heading, Link
    draw_styled_glyph_btn(canvas, theme, ui, id::FMT_BOLD, tree.rectOf(id::FMT_BOLD), "B", true, false, false, false, false);
    draw_styled_glyph_btn(canvas, theme, ui, id::FMT_ITALIC, tree.rectOf(id::FMT_ITALIC), "I", false, true, false, false, false);
    draw_styled_glyph_btn(canvas, theme, ui, id::FMT_UNDERLINE, tree.rectOf(id::FMT_UNDERLINE), "U", false, false, true, false, false);
    draw_styled_glyph_btn(canvas, theme, ui, id::FMT_STRIKE, tree.rectOf(id::FMT_STRIKE), "S", false, false, false, true, false);
    draw_styled_glyph_btn(canvas, theme, ui, id::FMT_HEADING, tree.rectOf(id::FMT_HEADING), "H", true, false, false, false, false);
    let link_r = tree.rectOf(id::FMT_LINK);
    draw_styled_glyph_btn(canvas, theme, ui, id::FMT_LINK, link_r, "Url", false, false, true, false, false);

    if link_r.w > 0 {
        draw_vsep(canvas, theme, link_r.right() + 5, fbar.rect);
    }

    // Group 2: Left, Center, Right alignment
    draw_align_btn(canvas, theme, ui, id::FMT_ALIGN_L, tree.rectOf(id::FMT_ALIGN_L), 0);
    draw_align_btn(canvas, theme, ui, id::FMT_ALIGN_C, tree.rectOf(id::FMT_ALIGN_C), 1);
    let ar = tree.rectOf(id::FMT_ALIGN_R);
    draw_align_btn(canvas, theme, ui, id::FMT_ALIGN_R, ar, 2);

    if ar.w > 0 {
        draw_vsep(canvas, theme, ar.right() + 5, fbar.rect);
    }

    // Group 3: Bullet, Numbered, Checklist, Inline Code
    draw_styled_glyph_btn(canvas, theme, ui, id::FMT_BULLET, tree.rectOf(id::FMT_BULLET), "•", true, false, false, false, false);
    draw_styled_glyph_btn(canvas, theme, ui, id::FMT_NUMBERED, tree.rectOf(id::FMT_NUMBERED), "1.", false, false, false, false, false);
    draw_styled_glyph_btn(canvas, theme, ui, id::FMT_CHECKLIST, tree.rectOf(id::FMT_CHECKLIST), "[v]", false, false, false, false, false);
    draw_styled_glyph_btn(canvas, theme, ui, id::FMT_CODE, tree.rectOf(id::FMT_CODE), "</>", false, false, false, false, false);

    // Right-pinned toggles: Rich View + MD Preview
    let rich_lbl = loc.tr("notepad.fmt.rich", "Rich");
    let md_lbl = loc.tr("notepad.fmt.md", "MD");
    draw_styled_glyph_btn(
        canvas,
        theme,
        ui,
        id::FMT_RICH_PILL,
        tree.rectOf(id::FMT_RICH_PILL),
        &rich_lbl,
        model.rich_render,
        false,
        false,
        false,
        model.rich_render && !model.md_preview,
    );
    draw_styled_glyph_btn(
        canvas,
        theme,
        ui,
        id::FMT_MD_PREVIEW,
        tree.rectOf(id::FMT_MD_PREVIEW),
        &md_lbl,
        model.md_preview,
        false,
        false,
        false,
        model.md_preview,
    );
}
