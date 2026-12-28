//! # Notepad Responsive Editor Layout (`src/layouts/editor_layout.rs`)
//!
//! Built on [`TabWorkspaceLayout`] with `toolbar_h = 0`, placing File/Edit menus,
//! document tabs, Find, and Settings directly inside the single 44px CSD header.

use libartan_ui::{
    Canvas, Rect, TabWorkspaceLayout, ViewTree, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
};

use crate::id;

pub struct EditorLayout;

impl EditorLayout {
    pub fn build(
        tree: &mut ViewTree,
        width: i32,
        height: i32,
        show_find: bool,
        file_lbl: &str,
        edit_lbl: &str,
    ) {
        tree.beginLayout();

        let aux_h = if show_find { 38 } else { 0 };
        let shell = TabWorkspaceLayout::compute(width, height, 0, aux_h, 28, 8);
        shell.register(tree);

        // Unified 44px CSD header: [Icon] [File] [Edit] | [Tabs...] [+] ... [Find] [Settings] | [- □ ×]
        tree.register(id::HEADER, shell.header);
        let btn_y = (CSD_HEADER_H - 28) / 2;
        let file_w = (Canvas::measure_text(file_lbl, 1) + 20).clamp(46, 92);
        let edit_w = (Canvas::measure_text(edit_lbl, 1) + 20).clamp(46, 96);
        let file_r = Rect::new(42, btn_y, file_w, 28);
        let edit_r = Rect::new(file_r.right() + 4, btn_y, edit_w, 28);

        let settings_r = Rect::new((width - 152).max(edit_r.right() + 60), btn_y, 28, 28);
        let find_r = Rect::new((settings_r.x - 34).max(edit_r.right() + 26), btn_y, 28, 28);

        tree.register(id::BTN_MENU_FILE, file_r).focusable();
        tree.register(id::BTN_MENU_EDIT, edit_r).focusable();
        tree.register(id::BTN_FIND, find_r).focusable();
        tree.register(id::BTN_SETTINGS, settings_r).focusable();

        // Scrollable document tab strip zone (managed by Artan UI `TabStrip`)
        let tab_start_x = edit_r.right() + 18;
        let tab_right_lim = (find_r.x - 10).max(tab_start_x + 64);
        tree.register(
            id::TAB_STRIP,
            Rect::new(
                tab_start_x,
                0,
                (tab_right_lim - tab_start_x).max(64),
                CSD_HEADER_H,
            ),
        );

        // Collapsible Find/Replace bar + 8 controls
        tree.setVisible(id::FIND_BAR, show_find);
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
            tree.setVisible(fid, show_find);
        }
        if show_find {
            let bar = shell.aux_bar;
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
        tree.register(id::EDITOR_AREA, shell.body).focusable();
        tree.register(id::STATUS_BAR, shell.statusbar);
    }
}
