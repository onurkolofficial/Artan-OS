//! # Notepad Application State Model (`src/models/notepad_model.rs`)

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{TabStrip, TextInput};

use crate::id;
use crate::models::document::DocTab;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PendingClose {
    Window,
    Tab(usize),
}

pub struct NotepadModel {
    pub tabs: Vec<DocTab>,
    pub active_tab: usize,
    pub tab_strip: TabStrip,
    pub next_untitled: usize,
    pub show_find: bool,
    pub find_input: TextInput,
    pub replace_input: TextInput,
    pub pending_close: Option<PendingClose>,
    pub status: String,
}

impl NotepadModel {
    pub fn new(loc: &LocaleCatalog) -> Self {
        let first = DocTab::untitled(1, loc);
        let find_ph = loc.tr("notepad.find", "Find");
        let repl_ph = loc.tr("notepad.replace", "Replace");
        Self {
            tabs: vec![first],
            active_tab: 0,
            tab_strip: TabStrip::new(id::TAB_STRIP),
            next_untitled: 2,
            show_find: false,
            find_input: TextInput::new(&find_ph),
            replace_input: TextInput::new(&repl_ph),
            pending_close: None,
            status: loc.tr("notepad.ready", "Ready"),
        }
    }

    pub fn cur(&self) -> &DocTab {
        &self.tabs[self.active_tab.min(self.tabs.len() - 1)]
    }

    pub fn cur_mut(&mut self) -> &mut DocTab {
        let idx = self.active_tab.min(self.tabs.len() - 1);
        &mut self.tabs[idx]
    }

    pub fn has_unsaved(&self) -> bool {
        self.tabs.iter().any(|t| t.editor.modified)
    }

    pub fn tab_labels(&self) -> Vec<String> {
        self.tabs.iter().map(|t| t.display_label()).collect()
    }

    pub fn refresh_placeholders(&mut self, loc: &LocaleCatalog) {
        self.find_input.placeholder = loc.tr("notepad.find", "Find");
        self.replace_input.placeholder = loc.tr("notepad.replace", "Replace");
    }
}
