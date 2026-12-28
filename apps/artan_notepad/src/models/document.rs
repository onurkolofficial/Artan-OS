//! # Notepad Document Tab Model (`src/models/document.rs`)

use alloc::format;
use alloc::string::String;

use libartan::locale::LocaleCatalog;
use libartan_ui::TextBox;

pub struct DocTab {
    pub title: String,
    pub path: Option<String>,
    pub editor: TextBox,
}

impl DocTab {
    pub fn untitled(n: usize, loc: &LocaleCatalog) -> Self {
        let base = loc.tr("notepad.untitled", "Untitled");
        Self {
            title: format!("{} {}", base, n),
            path: None,
            editor: TextBox::new(),
        }
    }

    pub fn display_label(&self) -> String {
        if self.editor.modified {
            format!("* {}", self.title)
        } else {
            self.title.clone()
        }
    }

    pub fn is_pristine_empty(&self) -> bool {
        self.path.is_none() && !self.editor.modified && self.editor.char_count() == 0
    }
}
