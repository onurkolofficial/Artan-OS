//! # Notepad Responsive Editor Layout (`src/layouts/editor_layout.rs`)
//!
//! Built on [`TabWorkspaceLayout`] with `toolbar_h = 0`, placing File/Edit menus,
//! document tabs, Rich-view toggle, Formatting-bar toggle, Find, and Settings
//! directly inside the single 44px CSD header.

use libartan_ui::{
    Canvas, Rect, TabWorkspaceLayout, ViewTree, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
    SIDEBAR_ITEM_HEIGHT,
};

use crate::id;

pub struct EditorLayout;

impl EditorLayout {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        tree: &mut ViewTree,
        width: i32,
        height: i32,
        show_find: bool,
        show_format_bar: bool,
        show_settings: bool,
        show_status_bar: bool,
        file_lbl: &str,
        edit_lbl: &str,
    ) {
        tree.beginLayout();

        let aux_h = if show_settings {
            0
        } else {
            let fh = if show_format_bar { 38 } else { 0 };
            let sh = if show_find { 38 } else { 0 };
            let gap = if show_format_bar && show_find { 4 } else { 0 };
            fh + sh + gap
        };
        let status_h = if show_status_bar && !show_settings { 28 } else { 0 };
        let shell = TabWorkspaceLayout::compute(width, height, 0, aux_h, status_h, 8);
        shell.register(tree);

        // Unified 44px CSD header:
        // [Icon] [File] [Edit] | [Tabs...] [+] ... [Rich] [Format] [Find] [Settings] | [- □ ×]
        tree.register(id::HEADER, shell.header);
        let btn_y = (CSD_HEADER_H - 28) / 2;
        let file_w = (Canvas::measure_text(file_lbl, 1) + 20).clamp(46, 92);
        let edit_w = (Canvas::measure_text(edit_lbl, 1) + 20).clamp(46, 96);
        let file_r = Rect::new(42, btn_y, file_w, 28);
        let edit_r = Rect::new(file_r.right() + 4, btn_y, edit_w, 28);

        let settings_r = Rect::new((width - 152).max(edit_r.right() + 128), btn_y, 28, 28);
        let find_r = Rect::new((settings_r.x - 32).max(edit_r.right() + 94), btn_y, 28, 28);
        let fmt_r = Rect::new((find_r.x - 32).max(edit_r.right() + 60), btn_y, 28, 28);
        let rich_r = Rect::new((fmt_r.x - 32).max(edit_r.right() + 26), btn_y, 28, 28);

        tree.register(id::BTN_MENU_FILE, file_r).focusable();
        tree.register(id::BTN_MENU_EDIT, edit_r).focusable();
        tree.register(id::BTN_RICH_TOGGLE, rich_r).focusable();
        tree.register(id::BTN_FORMAT_BAR, fmt_r).focusable();
        tree.register(id::BTN_FIND, find_r).focusable();
        tree.register(id::BTN_SETTINGS, settings_r).focusable();

        // Scrollable document tab strip zone (managed by Artan UI `TabStrip`)
        let tab_start_x = edit_r.right() + 18;
        let tab_right_lim = (rich_r.x - 10).max(tab_start_x + 64);
        tree.register(
            id::TAB_STRIP,
            Rect::new(
                tab_start_x,
                0,
                (tab_right_lim - tab_start_x).max(64),
                CSD_HEADER_H,
            ),
        );

        // Settings Panel (replaces Editor & Aux bars when active)
        tree.setVisible(id::SETTINGS_PANEL, show_settings);
        tree.setVisible(id::SETTINGS_SIDEBAR, show_settings);
        for &sid in &[
            id::SET_CAT_APPEARANCE,
            id::SET_CAT_FORMAT,
            id::SET_CAT_EDITOR,
            id::SET_CAT_SHORTCUTS,
            id::SET_BACK_BTN,
        ] {
            tree.setVisible(sid, show_settings);
        }

        if show_settings {
            let panel = shell.body;
            tree.register(id::SETTINGS_PANEL, panel);
            let sb_w = (panel.w / 3).clamp(156, 206);
            let sb = Rect::new(panel.x, panel.y, sb_w, panel.h);
            tree.register(id::SETTINGS_SIDEBAR, sb);

            let item_x = sb.x + 10;
            let item_w = (sb.w - 20).max(60);
            let back_r = Rect::new(item_x, sb.y + 10, item_w, 32);
            tree.register(id::SET_BACK_BTN, back_r).focusable();

            let mut cy = sb.y + 82;
            for &cid in &[
                id::SET_CAT_APPEARANCE,
                id::SET_CAT_FORMAT,
                id::SET_CAT_EDITOR,
                id::SET_CAT_SHORTCUTS,
            ] {
                tree.register(cid, Rect::new(item_x, cy, item_w, SIDEBAR_ITEM_HEIGHT))
                    .focusable();
                cy += SIDEBAR_ITEM_HEIGHT + 6;
            }
        }

        // Optional Formatting / Function Toolbar (lives in aux_bar slot)
        let fmt_vis = show_format_bar && !show_settings;
        tree.setVisible(id::FORMAT_BAR, fmt_vis);
        for &fid in &[
            id::FMT_BOLD,
            id::FMT_ITALIC,
            id::FMT_UNDERLINE,
            id::FMT_STRIKE,
            id::FMT_HEADING,
            id::FMT_LINK,
            id::FMT_ALIGN_L,
            id::FMT_ALIGN_C,
            id::FMT_ALIGN_R,
            id::FMT_BULLET,
            id::FMT_NUMBERED,
            id::FMT_CHECKLIST,
            id::FMT_CODE,
            id::FMT_RICH_PILL,
            id::FMT_MD_PREVIEW,
        ] {
            tree.setVisible(fid, fmt_vis);
        }

        if fmt_vis {
            let fbar = Rect::new(shell.aux_bar.x, shell.aux_bar.y, shell.aux_bar.w, 38);
            tree.register(id::FORMAT_BAR, fbar);
            let bh = BUTTON_HEIGHT_COMPACT;
            let by = fbar.y + (fbar.h - bh) / 2;

            // Right-pinned mode pills: [Rich] [MD]
            let md_w = 44;
            let rich_w = 50;
            let md_r = Rect::new(fbar.right() - md_w - 6, by, md_w, bh);
            let rich_r_pill = Rect::new(md_r.x - rich_w - 4, by, rich_w, bh);
            let left_limit = rich_r_pill.x - 10;

            let mut x = fbar.x + 6;
            let gap = 3;
            let sep = 8;

            // Text styling group: B, I, U, S, H, Link
            let specs_a: [(u32, i32); 6] = [
                (id::FMT_BOLD, 26),
                (id::FMT_ITALIC, 26),
                (id::FMT_UNDERLINE, 26),
                (id::FMT_STRIKE, 26),
                (id::FMT_HEADING, 28),
                (id::FMT_LINK, 36),
            ];
            for (wid, w) in specs_a {
                let r = if x + w <= left_limit {
                    Rect::new(x, by, w, bh)
                } else {
                    Rect::new(0, 0, 0, 0)
                };
                tree.register(wid, r).focusable();
                x += w + gap;
            }
            x += sep;

            // Alignment group: Left, Center, Right
            let specs_b: [(u32, i32); 3] = [
                (id::FMT_ALIGN_L, 26),
                (id::FMT_ALIGN_C, 26),
                (id::FMT_ALIGN_R, 26),
            ];
            for (wid, w) in specs_b {
                let r = if x + w <= left_limit {
                    Rect::new(x, by, w, bh)
                } else {
                    Rect::new(0, 0, 0, 0)
                };
                tree.register(wid, r).focusable();
                x += w + gap;
            }
            x += sep;

            // List & code group: Bullet, Numbered, Checklist, Inline Code
            let specs_c: [(u32, i32); 4] = [
                (id::FMT_BULLET, 26),
                (id::FMT_NUMBERED, 28),
                (id::FMT_CHECKLIST, 26),
                (id::FMT_CODE, 32),
            ];
            for (wid, w) in specs_c {
                let r = if x + w <= left_limit {
                    Rect::new(x, by, w, bh)
                } else {
                    Rect::new(0, 0, 0, 0)
                };
                tree.register(wid, r).focusable();
                x += w + gap;
            }

            tree.register(id::FMT_RICH_PILL, rich_r_pill).focusable();
            tree.register(id::FMT_MD_PREVIEW, md_r).focusable();
        }

        // Collapsible Find/Replace bar + 8 controls
        let find_vis = show_find && !show_settings;
        tree.setVisible(id::FIND_BAR, find_vis);
        for &fid in &[
            id::INPUT_FIND,
            id::INPUT_REPLACE,
            id::BTN_FIND_PREV,
            id::BTN_FIND_NEXT,
            id::BTN_REPLACE_ONE,
            id::BTN_REPLACE_ALL,
            id::CHK_CASE,
            id::BTN_FIND_CLOSE,
        ] {
            tree.setVisible(fid, find_vis);
        }
        if find_vis {
            let fy_bar = if fmt_vis {
                shell.aux_bar.y + 42
            } else {
                shell.aux_bar.y
            };
            let bar = Rect::new(shell.aux_bar.x, fy_bar, shell.aux_bar.w, 38);
            tree.register(id::FIND_BAR, bar);
            let iw = ((bar.w - 306) / 2).clamp(66, 200);
            let fy = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;

            let f_in = Rect::new(bar.x + 6, fy, iw, BUTTON_HEIGHT_COMPACT);
            let r_in = Rect::new(f_in.right() + 5, fy, iw, BUTTON_HEIGHT_COMPACT);
            let prev_r = Rect::new(r_in.right() + 5, fy, 30, BUTTON_HEIGHT_COMPACT);
            let next_r = Rect::new(prev_r.right() + 4, fy, 30, BUTTON_HEIGHT_COMPACT);
            let repl_one_r = Rect::new(next_r.right() + 5, fy, 64, BUTTON_HEIGHT_COMPACT);
            let repl_all_r = Rect::new(repl_one_r.right() + 4, fy, 42, BUTTON_HEIGHT_COMPACT);
            let case_r = Rect::new(repl_all_r.right() + 5, fy, 52, BUTTON_HEIGHT_COMPACT);
            let close_r = Rect::new(bar.right() - 32, fy, 26, BUTTON_HEIGHT_COMPACT);

            tree.register(id::INPUT_FIND, f_in).focusable();
            tree.register(id::INPUT_REPLACE, r_in).focusable();
            tree.register(id::BTN_FIND_PREV, prev_r).focusable();
            tree.register(id::BTN_FIND_NEXT, next_r).focusable();
            tree.register(id::BTN_REPLACE_ONE, repl_one_r).focusable();
            tree.register(id::BTN_REPLACE_ALL, repl_all_r).focusable();
            tree.register(id::CHK_CASE, case_r).focusable();
            tree.register(id::BTN_FIND_CLOSE, close_r).focusable();
        }

        // Main editor & status bar
        tree.setVisible(id::EDITOR_AREA, !show_settings);
        tree.register(id::EDITOR_AREA, shell.body).focusable();
        tree.setVisible(id::STATUS_BAR, show_status_bar && !show_settings);
        tree.register(id::STATUS_BAR, shell.statusbar);
    }
}
