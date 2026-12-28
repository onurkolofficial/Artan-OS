use libartan_ui::{Rect, ViewTree};

use crate::id;

pub struct DesktopLayout;

impl DesktopLayout {
    pub fn sync_view_tree(
        tree: &mut ViewTree,
        width: i32,
        height: i32,
        cells: &[(usize, Rect)],
        rename_rect: Option<Rect>,
    ) {
        tree.beginLayout();
        tree.register(id::GRID, Rect::new(0, 0, width.max(1), height.max(1)));
        for &(idx, rect) in cells {
            tree.register(id::cell(idx), rect);
        }
        if let Some(r) = rename_rect {
            tree.register(id::RENAME_INPUT, r);
            tree.setVisible(id::RENAME_INPUT, true);
        } else {
            tree.setVisible(id::RENAME_INPUT, false);
        }
    }
}
