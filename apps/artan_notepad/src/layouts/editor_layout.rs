//! # Notepad Responsive Editor Layout (`src/layouts/editor_layout.rs`)
//!
//! Built on [`TabWorkspaceLayout`], computes all toolbar, Find/Replace, editor,
//! and statusbar bounds once and registers every node into [`ViewTree`].

use libartan_ui::{Rect, TabWorkspaceLayout, ViewTree, WidgetId, BUTTON_HEIGHT_COMPACT};

use crate::id;

pub const TOOLBAR_BUTTON_IDS: [WidgetId; 9] = [
    id::BTN_NEW,
    id::BTN_OPEN,
    id::BTN_SAVE,
    id::BTN_SAVE_AS,
    id::BTN_UNDO,
    id::BTN_REDO,
    id::BTN_FIND,
    id::BTN_LINE_NUMS,
    id::BTN_WORD_WRAP,
];

const TOOLBAR_WIDTHS: [i32; 9] = [44, 46, 48, 74, 48, 48, 44, 46, 52];

pub struct EditorLayout;

impl EditorLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32, show_find: bool) {
        tree.beginLayout();

        let aux_h = if show_find { 38 } else { 0 };
        let shell = TabWorkspaceLayout::compute(width, height, 44, aux_h, 28, 10);
        shell.register(tree);

        // Toolbar container + 9 buttons
        tree.register(id::TOOLBAR, shell.toolbar);
        let tb_y = shell.toolbar.y + (shell.toolbar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let mut x = 10;
        for i in 0..9 {
            let r = Rect::new(x, tb_y, TOOLBAR_WIDTHS[i], BUTTON_HEIGHT_COMPACT);
            tree.register(TOOLBAR_BUTTON_IDS[i], r).focusable();
            x += TOOLBAR_WIDTHS[i] + 4;
        }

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

    pub fn toolbar_button_rects(tree: &ViewTree) -> [Rect; 9] {
        let mut out = [Rect::default(); 9];
        for (i, &bid) in TOOLBAR_BUTTON_IDS.iter().enumerate() {
            out[i] = tree.rectOf(bid);
        }
        out
    }
}
