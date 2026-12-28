use libartan_ui::{Rect, ViewTree, BUTTON_HEIGHT, TOGGLE_HEIGHT};

use crate::id;

pub struct InstallerLayout;

impl InstallerLayout {
    pub fn build(tree: &mut ViewTree, width: i32, height: i32) {
        tree.beginLayout();
        tree.register(id::CARD_BODY, Rect::new(14, 14, width - 28, height - 28));
        tree.register(id::TOG_SHORTCUT, Rect::new(28, height - 118, width - 56, TOGGLE_HEIGHT)).focusable();
        tree.register(id::BTN_PRIMARY, Rect::new(width - 148, height - 64, 120, BUTTON_HEIGHT)).focusable();
        tree.register(id::BTN_SECONDARY, Rect::new(width - 260, height - 64, 102, BUTTON_HEIGHT)).focusable();
    }
}
