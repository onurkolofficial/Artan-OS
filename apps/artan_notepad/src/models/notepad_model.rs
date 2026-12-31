//! # Notepad Application State Model (`src/models/notepad_model.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan_ui::{NumberInput, ScrollState, TabStrip, TextInput};

use crate::id;
use crate::models::document::DocTab;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PendingClose {
    Window,
    Tab(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsCat {
    Appearance,
    Formatting,
    Editor,
    Shortcuts,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DefaultAlign {
    Left,
    Center,
    Right,
}

impl DefaultAlign {
    pub fn as_usize(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Center => 1,
            Self::Right => 2,
        }
    }

    pub fn from_usize(v: usize) -> Self {
        match v {
            1 => Self::Center,
            2 => Self::Right,
            _ => Self::Left,
        }
    }
}

pub struct NotepadModel {
    pub tabs: Vec<DocTab>,
    pub active_tab: usize,
    pub tab_strip: TabStrip,
    pub next_untitled: usize,

    pub show_find: bool,
    pub show_format_bar: bool,
    pub rich_render: bool,
    pub md_preview: bool,
    pub show_settings: bool,
    pub settings_cat: SettingsCat,

    // Persistent preferences
    pub show_line_numbers: bool,
    pub word_wrap: bool,
    pub case_sensitive: bool,
    pub show_status_bar: bool,
    pub font_size_px: i32,
    pub default_align: DefaultAlign,
    pub tab_spaces: usize,
    pub auto_indent: bool,

    pub num_font_size: NumberInput,
    pub num_tab_size: NumberInput,

    pub find_input: TextInput,
    pub replace_input: TextInput,
    pub preview_scroll: ScrollState,
    pub rich_dragging_sel: bool,

    pub pending_close: Option<PendingClose>,
    pub status: String,
}

impl NotepadModel {
    pub fn new(loc: &LocaleCatalog) -> Self {
        let first = DocTab::untitled(1, loc);
        let find_ph = loc.tr("notepad.find", "Find");
        let repl_ph = loc.tr("notepad.replace", "Replace");
        let mut model = Self {
            tabs: vec![first],
            active_tab: 0,
            tab_strip: TabStrip::new(id::TAB_STRIP),
            next_untitled: 2,
            show_find: false,
            show_format_bar: false,
            rich_render: true,
            md_preview: false,
            show_settings: false,
            settings_cat: SettingsCat::Appearance,
            show_line_numbers: true,
            word_wrap: false,
            case_sensitive: false,
            show_status_bar: true,
            font_size_px: 16,
            default_align: DefaultAlign::Left,
            tab_spaces: 4,
            auto_indent: true,
            num_font_size: NumberInput::new(16, 12, 36).with_step(1).with_suffix("px"),
            num_tab_size: NumberInput::new(4, 1, 8).with_step(1),
            find_input: TextInput::new(&find_ph),
            replace_input: TextInput::new(&repl_ph),
            preview_scroll: ScrollState::new(),
            rich_dragging_sel: false,
            pending_close: None,
            status: loc.tr("notepad.ready", "Ready"),
        };
        model.load_prefs();
        model.apply_prefs_to_all();
        model
    }

    pub fn base_font_px(&self) -> i32 {
        self.font_size_px.clamp(12, 36)
    }

    pub fn load_prefs(&mut self) {
        let cfg = AppSettings::load("artan.notepad");
        self.show_line_numbers = cfg.get_bool("show_line_numbers", true);
        self.word_wrap = cfg.get_bool("word_wrap", false);
        self.case_sensitive = cfg.get_bool("case_sensitive", false);
        self.show_status_bar = cfg.get_bool("show_status_bar", true);
        self.show_format_bar = cfg.get_bool("show_format_bar", false);
        self.rich_render = cfg.get_bool("rich_render", true);
        self.font_size_px = if cfg.get("font_size_px").is_some() {
            cfg.get_i32("font_size_px", 16).clamp(12, 36)
        } else {
            match cfg.get_i32("font_size_idx", 1) {
                0 => 14,
                2 => 18,
                3 => 20,
                _ => 16,
            }
        };
        self.default_align =
            DefaultAlign::from_usize(cfg.get_i32("default_align", 0).clamp(0, 2) as usize);
        self.tab_spaces = cfg.get_i32("tab_spaces", 4).clamp(1, 8) as usize;
        self.auto_indent = cfg.get_bool("auto_indent", true);
        self.num_font_size.set_value(self.font_size_px);
        self.num_tab_size.set_value(self.tab_spaces as i32);
    }

    pub fn save_prefs(&self) {
        let mut cfg = AppSettings::load("artan.notepad");
        cfg.set("show_line_numbers", if self.show_line_numbers { "true" } else { "false" });
        cfg.set("word_wrap", if self.word_wrap { "true" } else { "false" });
        cfg.set("case_sensitive", if self.case_sensitive { "true" } else { "false" });
        cfg.set("show_status_bar", if self.show_status_bar { "true" } else { "false" });
        cfg.set("show_format_bar", if self.show_format_bar { "true" } else { "false" });
        cfg.set("rich_render", if self.rich_render { "true" } else { "false" });
        cfg.set("font_size_px", format!("{}", self.font_size_px.clamp(12, 36)));
        cfg.set("default_align", format!("{}", self.default_align.as_usize()));
        cfg.set("tab_spaces", format!("{}", self.tab_spaces.clamp(1, 8)));
        cfg.set("auto_indent", if self.auto_indent { "true" } else { "false" });
        let _ = cfg.save();
    }

    pub fn apply_prefs_to_tab(&self, tab: &mut DocTab) {
        tab.editor.show_line_numbers = self.show_line_numbers;
        tab.editor.word_wrap = self.word_wrap;
        tab.editor.case_sensitive = self.case_sensitive;
        tab.editor.tab_spaces = self.tab_spaces;
        tab.editor.auto_indent = self.auto_indent;
    }

    pub fn apply_prefs_to_all(&mut self) {
        let ln = self.show_line_numbers;
        let ww = self.word_wrap;
        let cs = self.case_sensitive;
        let ts = self.tab_spaces;
        let ai = self.auto_indent;
        for tab in &mut self.tabs {
            tab.editor.show_line_numbers = ln;
            tab.editor.word_wrap = ww;
            tab.editor.case_sensitive = cs;
            tab.editor.tab_spaces = ts;
            tab.editor.auto_indent = ai;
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
