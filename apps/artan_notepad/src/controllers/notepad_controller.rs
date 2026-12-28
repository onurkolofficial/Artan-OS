//! # Notepad Action Controller (`src/controllers/notepad_controller.rs`)
//!
//! Mediates all [`NotepadAction`] intents, keyboard shortcuts, system dialogs,
//! drag-and-drop file opens, context menu selections, and unsaved-close guards.

use alloc::format;
use alloc::string::String;
use alloc::vec;

use libartan::locale::LocaleCatalog;
use libartan::{notify, notify_tone};
use libartan_ui::{
    keys, ArtanWindow, ContextMenuState, IconId, MenuEntry, ModalDialog, ModalResult,
};

use crate::data::file_store;
use crate::models::document::DocTab;
use crate::models::notepad_model::{NotepadModel, PendingClose};

pub const TAG_OPEN: u32 = 1;
pub const TAG_SAVE_AS: u32 = 2;
pub const TAG_CONFIRM_CLOSE: u32 = 3;

const CTX_CUT: u32 = 1;
const CTX_COPY: u32 = 2;
const CTX_PASTE: u32 = 3;
const CTX_SELECT_ALL: u32 = 4;
const CTX_SAVE: u32 = 5;
const CTX_NEW_TAB: u32 = 6;
const CTX_OPEN: u32 = 7;
const CTX_SAVE_AS: u32 = 8;
const CTX_CLOSE_TAB: u32 = 9;
const CTX_UNDO: u32 = 10;
const CTX_REDO: u32 = 11;
const CTX_FIND: u32 = 12;
const CTX_LINE_NUMS: u32 = 13;
const CTX_WORD_WRAP: u32 = 14;
const CTX_CASE_SENSITIVE: u32 = 15;

#[derive(Clone)]
pub enum NotepadAction {
    NewTab,
    SelectTab(usize),
    RequestCloseTab(usize),
    PromptOpen,
    OpenPath(String),
    SaveCurrent,
    PromptSaveAs,
    SaveToPath(String),
    Undo,
    Redo,
    ToggleFind,
    CloseFind,
    ToggleLineNumbers,
    ToggleWordWrap,
    ToggleCaseSensitive,
    FindPrev,
    FindNext,
    ReplaceOne,
    ReplaceAll,
    Cut,
    Copy,
    Paste,
    SelectAll,
    OpenContextMenu { x: i32, y: i32, win_w: i32, win_h: i32 },
    OpenFileMenu { x: i32, y: i32, win_w: i32, win_h: i32 },
    OpenEditMenu { x: i32, y: i32, win_w: i32, win_h: i32 },
    OpenSettingsMenu { right_x: i32, y: i32, win_w: i32, win_h: i32 },
}

pub struct NotepadController {
    pub model: NotepadModel,
    pub ctx_menu: ContextMenuState,
    pub modal: ModalDialog,
    pub loc: LocaleCatalog,
}

impl NotepadController {
    pub fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.notepad");
        let model = NotepadModel::new(&loc);
        Self {
            model,
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            loc,
        }
    }

    pub fn reload_locale(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.model.refresh_placeholders(&self.loc);
        win.setTitle(&self.loc.tr("notepad.title", "Notepad"));
    }

    pub fn dispatch(&mut self, win: &mut ArtanWindow, action: NotepadAction) -> bool {
        match action {
            NotepadAction::NewTab => {
                self.new_tab();
                true
            }
            NotepadAction::SelectTab(i) => {
                self.model.active_tab = i.min(self.model.tabs.len().saturating_sub(1));
                true
            }
            NotepadAction::RequestCloseTab(i) => {
                self.request_close_tab(win, i);
                true
            }
            NotepadAction::PromptOpen => {
                self.prompt_open(win);
                true
            }
            NotepadAction::OpenPath(p) => self.open_path(&p),
            NotepadAction::SaveCurrent => self.save_current(win),
            NotepadAction::PromptSaveAs => {
                self.prompt_save_as(win);
                true
            }
            NotepadAction::SaveToPath(p) => self.save_to_path(&p),
            NotepadAction::Undo => self.model.cur_mut().editor.undo(),
            NotepadAction::Redo => self.model.cur_mut().editor.redo(),
            NotepadAction::ToggleFind => {
                self.model.show_find = !self.model.show_find;
                if self.model.show_find {
                    self.model.find_input.focused = true;
                    self.model.replace_input.focused = false;
                } else {
                    self.model.find_input.focused = false;
                    self.model.replace_input.focused = false;
                    self.model.cur_mut().editor.find_query.clear();
                }
                true
            }
            NotepadAction::CloseFind => {
                self.model.show_find = false;
                self.model.find_input.focused = false;
                self.model.replace_input.focused = false;
                self.model.cur_mut().editor.find_query.clear();
                true
            }
            NotepadAction::ToggleLineNumbers => {
                let ln = !self.model.cur().editor.show_line_numbers;
                self.model.cur_mut().editor.show_line_numbers = ln;
                true
            }
            NotepadAction::ToggleWordWrap => {
                let w = !self.model.cur().editor.word_wrap;
                let ed = &mut self.model.cur_mut().editor;
                ed.word_wrap = w;
                ed.ensure_cursor_visible();
                true
            }
            NotepadAction::ToggleCaseSensitive => {
                let cs = !self.model.cur().editor.case_sensitive;
                self.model.cur_mut().editor.case_sensitive = cs;
                true
            }
            NotepadAction::FindPrev => {
                let q = self.model.find_input.text.clone();
                if !self.model.cur_mut().editor.find_prev(&q) {
                    self.model.status = self.loc.tr("notepad.not_found", "No matches found");
                }
                true
            }
            NotepadAction::FindNext => {
                let q = self.model.find_input.text.clone();
                if !self.model.cur_mut().editor.find_next(&q) {
                    self.model.status = self.loc.tr("notepad.not_found", "No matches found");
                }
                true
            }
            NotepadAction::ReplaceOne => {
                let q = self.model.find_input.text.clone();
                let r = self.model.replace_input.text.clone();
                if self.model.cur_mut().editor.replace_current(&q, &r) {
                    self.model.status =
                        format!("{}: 1", self.loc.tr("notepad.replaced", "Replaced"));
                } else {
                    self.model.status = self.loc.tr("notepad.not_found", "No matches found");
                }
                true
            }
            NotepadAction::ReplaceAll => {
                let q = self.model.find_input.text.clone();
                let r = self.model.replace_input.text.clone();
                let n = self.model.cur_mut().editor.replace_all(&q, &r);
                self.model.status =
                    format!("{}: {}", self.loc.tr("notepad.replaced", "Replaced"), n);
                true
            }
            NotepadAction::Cut => {
                let _ = self.model.cur_mut().editor.handle_key(keys::CTRL_X);
                true
            }
            NotepadAction::Copy => {
                let _ = self.model.cur_mut().editor.handle_key(keys::CTRL_C);
                true
            }
            NotepadAction::Paste => {
                let _ = self.model.cur_mut().editor.handle_key(keys::CTRL_V);
                true
            }
            NotepadAction::SelectAll => {
                let _ = self.model.cur_mut().editor.handle_key(keys::CTRL_A);
                true
            }
            NotepadAction::OpenContextMenu { x, y, win_w, win_h } => {
                self.open_context_menu(x, y, win_w, win_h);
                true
            }
            NotepadAction::OpenFileMenu { x, y, win_w, win_h } => {
                self.open_file_menu(x, y, win_w, win_h);
                true
            }
            NotepadAction::OpenEditMenu { x, y, win_w, win_h } => {
                self.open_edit_menu(x, y, win_w, win_h);
                true
            }
            NotepadAction::OpenSettingsMenu {
                right_x,
                y,
                win_w,
                win_h,
            } => {
                self.open_settings_menu(right_x, y, win_w, win_h);
                true
            }
        }
    }

    pub fn dispatch_context_pick(&mut self, win: &mut ArtanWindow, picked_id: u32) -> bool {
        let act = match picked_id {
            CTX_CUT => NotepadAction::Cut,
            CTX_COPY => NotepadAction::Copy,
            CTX_PASTE => NotepadAction::Paste,
            CTX_SELECT_ALL => NotepadAction::SelectAll,
            CTX_SAVE => NotepadAction::SaveCurrent,
            CTX_NEW_TAB => NotepadAction::NewTab,
            CTX_OPEN => NotepadAction::PromptOpen,
            CTX_SAVE_AS => NotepadAction::PromptSaveAs,
            CTX_CLOSE_TAB => NotepadAction::RequestCloseTab(self.model.active_tab),
            CTX_UNDO => NotepadAction::Undo,
            CTX_REDO => NotepadAction::Redo,
            CTX_FIND => NotepadAction::ToggleFind,
            CTX_LINE_NUMS => NotepadAction::ToggleLineNumbers,
            CTX_WORD_WRAP => NotepadAction::ToggleWordWrap,
            CTX_CASE_SENSITIVE => NotepadAction::ToggleCaseSensitive,
            _ => return false,
        };
        self.dispatch(win, act)
    }

    pub fn handle_modal_result(&mut self, win: &mut ArtanWindow, res: ModalResult) -> bool {
        match res {
            ModalResult::Confirmed(TAG_OPEN, val) => {
                self.open_path(&val);
                true
            }
            ModalResult::Confirmed(TAG_SAVE_AS, val) => {
                self.save_to_path(&val);
                true
            }
            ModalResult::Confirmed(TAG_CONFIRM_CLOSE, _) => {
                self.fulfill_pending_close(win);
                true
            }
            ModalResult::Cancelled => {
                self.model.pending_close = None;
                true
            }
            _ => false,
        }
    }

    pub fn on_dialog_result(
        &mut self,
        win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        value: &str,
    ) -> bool {
        if tag == TAG_CONFIRM_CLOSE {
            if accepted {
                self.fulfill_pending_close(win);
            } else {
                self.model.pending_close = None;
            }
            return true;
        }
        if !accepted || value.is_empty() {
            return false;
        }
        match tag {
            TAG_OPEN => self.dispatch(win, NotepadAction::OpenPath(String::from(value))),
            TAG_SAVE_AS => self.dispatch(win, NotepadAction::SaveToPath(String::from(value))),
            _ => false,
        }
    }

    pub fn on_close_request(&mut self, win: &mut ArtanWindow) -> bool {
        if self.model.has_unsaved() {
            self.prompt_unsaved_close(win, PendingClose::Window);
            return false;
        }
        true
    }

    pub fn on_drop(&mut self, win: &mut ArtanWindow, payload: &str) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            return self.dispatch(win, NotepadAction::OpenPath(String::from(first)));
        }
        false
    }

    pub fn handle_key(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.on_key(ch);
            if let Some(id) = picked {
                return self.dispatch_context_pick(win, id);
            }
            if consumed {
                return true;
            }
        }
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            if self.handle_modal_result(win, res) {
                return true;
            }
            return dirty;
        }

        match ch {
            keys::CTRL_S => return self.dispatch(win, NotepadAction::SaveCurrent),
            keys::CTRL_O => return self.dispatch(win, NotepadAction::PromptOpen),
            keys::CTRL_N => return self.dispatch(win, NotepadAction::NewTab),
            keys::CTRL_W => {
                let idx = self.model.active_tab;
                return self.dispatch(win, NotepadAction::RequestCloseTab(idx));
            }
            keys::CTRL_F | keys::CTRL_H => {
                self.model.show_find = true;
                self.model.find_input.focused = true;
                self.model.replace_input.focused = false;
                return true;
            }
            keys::ESC if self.model.show_find => {
                return self.dispatch(win, NotepadAction::CloseFind);
            }
            _ => {}
        }

        if self.model.show_find && self.model.find_input.focused {
            let (dirty, enter) = self.model.find_input.handle_key(ch);
            if enter {
                return self.dispatch(win, NotepadAction::FindNext);
            }
            return dirty;
        }
        if self.model.show_find && self.model.replace_input.focused {
            let (dirty, enter) = self.model.replace_input.handle_key(ch);
            if enter {
                return self.dispatch(win, NotepadAction::ReplaceAll);
            }
            return dirty;
        }

        self.model.cur_mut().editor.handle_key(ch)
    }

    fn new_tab(&mut self) {
        if self.model.tabs.len() >= 8 {
            return;
        }
        let t = DocTab::untitled(self.model.next_untitled, &self.loc);
        self.model.next_untitled += 1;
        self.model.tabs.push(t);
        self.model.active_tab = self.model.tabs.len() - 1;
    }

    fn close_tab_force(&mut self, idx: usize) {
        if self.model.tabs.len() <= 1 || idx >= self.model.tabs.len() {
            return;
        }
        self.model.tabs.remove(idx);
        if self.model.active_tab >= self.model.tabs.len() {
            self.model.active_tab = self.model.tabs.len() - 1;
        }
    }

    fn request_close_tab(&mut self, win: &ArtanWindow, idx: usize) {
        if self.model.tabs.len() <= 1 || idx >= self.model.tabs.len() {
            return;
        }
        if self.model.tabs[idx].editor.modified {
            self.prompt_unsaved_close(win, PendingClose::Tab(idx));
        } else {
            self.close_tab_force(idx);
        }
    }

    fn prompt_unsaved_close(&mut self, win: &ArtanWindow, target: PendingClose) {
        self.model.pending_close = Some(target);
        let title = self.loc.tr("notepad.unsaved_title", "Unsaved Changes");
        let body = match target {
            PendingClose::Window => self.loc.tr(
                "notepad.unsaved_window",
                "One or more tabs have unsaved changes. Discard changes and close?",
            ),
            PendingClose::Tab(i) => {
                let name = self
                    .model
                    .tabs
                    .get(i)
                    .map(|t| t.title.as_str())
                    .unwrap_or("Untitled");
                self.loc.tr_fmt(
                    "notepad.unsaved_tab",
                    "'{name}' has unsaved changes. Discard and close this tab?",
                    &[("name", name)],
                )
            }
        };
        let discard = self.loc.tr("notepad.discard", "Discard");
        if !win.confirmDialog(TAG_CONFIRM_CLOSE, 1, &title, &body, &discard) {
            self.modal
                .open_confirm(TAG_CONFIRM_CLOSE, &title, &body, &discard);
        }
    }

    fn fulfill_pending_close(&mut self, win: &mut ArtanWindow) {
        if let Some(target) = self.model.pending_close.take() {
            match target {
                PendingClose::Window => win.requestClose(),
                PendingClose::Tab(i) => self.close_tab_force(i),
            }
        }
    }

    pub fn open_path(&mut self, path: &str) -> bool {
        let clean = path.trim();
        if clean.is_empty() {
            return false;
        }
        if let Some(pos) = self
            .model
            .tabs
            .iter()
            .position(|t| t.path.as_deref() == Some(clean))
        {
            self.model.active_tab = pos;
            return true;
        }
        let Some(loaded) = file_store::read_utf8_file(clean) else {
            self.model.status = format!("Cannot open {}", clean);
            return false;
        };
        let fname = file_store::file_name(clean);

        let reuse = self.model.tabs.len() == 1 && self.model.tabs[0].is_pristine_empty();
        let idx = if reuse {
            0
        } else if self.model.tabs.len() >= 8 {
            self.model.tabs.len() - 1
        } else {
            let t = DocTab::untitled(self.model.next_untitled, &self.loc);
            self.model.next_untitled += 1;
            self.model.tabs.push(t);
            self.model.tabs.len() - 1
        };
        self.model.tabs[idx].title = String::from(fname);
        self.model.tabs[idx].path = Some(String::from(clean));
        self.model.tabs[idx].editor.set_text(&loaded.text);
        self.model.active_tab = idx;
        self.model.status = format!(
            "{}: {} ({} B)",
            self.loc.tr("notepad.opened", "Opened"),
            fname,
            loaded.byte_len
        );
        true
    }

    fn save_current(&mut self, win: &ArtanWindow) -> bool {
        if let Some(p) = self.model.cur().path.clone() {
            self.save_to_path(&p)
        } else {
            self.prompt_save_as(win);
            true
        }
    }

    fn save_to_path(&mut self, path: &str) -> bool {
        let clean = path.trim();
        if clean.is_empty() {
            return false;
        }
        let data = self.model.cur().editor.to_string_text();
        if file_store::write_text_file(clean, &data) {
            let fname = String::from(file_store::file_name(clean));
            let t = self.model.cur_mut();
            t.path = Some(String::from(clean));
            t.title = fname.clone();
            t.editor.modified = false;
            self.model.status = format!(
                "{}: {} ({} B)",
                self.loc.tr("notepad.saved", "Saved"),
                fname,
                data.len()
            );
            let _ = notify(
                &self.loc.tr("notepad.title", "Notepad"),
                &self.model.status,
                notify_tone::SUCCESS,
            );
            true
        } else {
            self.model.status = format!("Save failed: {}", clean);
            false
        }
    }

    fn prompt_open(&mut self, win: &ArtanWindow) {
        let dir = file_store::parent_dir(self.model.cur().path.as_deref());
        let title = self.loc.tr("notepad.open", "Open File");
        if !win.openFileDialog(TAG_OPEN, &title, dir) {
            let def = self
                .model
                .cur()
                .path
                .clone()
                .unwrap_or_else(|| String::from("/Artan/Users/ReadMe.txt"));
            let body = self
                .loc
                .tr("notepad.open_prompt", "Enter VFS file path to open:");
            self.modal
                .open_prompt(TAG_OPEN, &title, &body, &def, "/Artan/Users/...", &title);
        }
    }

    fn prompt_save_as(&mut self, win: &ArtanWindow) {
        let (dir, name) = file_store::split_dir_and_name(self.model.cur().path.as_deref());
        let title = self.loc.tr("notepad.save_as", "Save As");
        if !win.saveFileDialog(TAG_SAVE_AS, &title, dir, name) {
            let def = self
                .model
                .cur()
                .path
                .clone()
                .unwrap_or_else(|| String::from("/Artan/Users/note.txt"));
            let body = self
                .loc
                .tr("notepad.save_prompt", "Enter VFS file path to save:");
            let ok = self.loc.tr("notepad.save", "Save");
            self.modal
                .open_prompt(TAG_SAVE_AS, &title, &body, &def, "/Artan/Users/...", &ok);
        }
    }

    fn open_context_menu(&mut self, x: i32, y: i32, win_w: i32, win_h: i32) {
        let l_cut = self.loc.tr("common.cut", "Cut");
        let l_copy = self.loc.tr("common.copy", "Copy");
        let l_paste = self.loc.tr("common.paste", "Paste");
        let l_selall = self.loc.tr("common.select_all", "Select All");
        let l_save = self.loc.tr("notepad.save", "Save");
        self.ctx_menu.show(
            x,
            y,
            win_w,
            win_h,
            vec![
                MenuEntry::item(CTX_CUT, &l_cut)
                    .with_icon(IconId::Cut)
                    .with_shortcut("Ctrl+X"),
                MenuEntry::item(CTX_COPY, &l_copy)
                    .with_icon(IconId::Copy)
                    .with_shortcut("Ctrl+C"),
                MenuEntry::item(CTX_PASTE, &l_paste)
                    .with_icon(IconId::Paste)
                    .with_shortcut("Ctrl+V"),
                MenuEntry::item(CTX_SELECT_ALL, &l_selall)
                    .with_icon(IconId::CheckCircle)
                    .with_shortcut("Ctrl+A")
                    .with_divider(),
                MenuEntry::item(CTX_SAVE, &l_save)
                    .with_icon(IconId::Download)
                    .with_shortcut("Ctrl+S"),
            ],
        );
    }

    fn open_file_menu(&mut self, x: i32, y: i32, win_w: i32, win_h: i32) {
        let l_new = self.loc.tr("notepad.new_tab", "New Tab");
        let l_open = self.loc.tr("notepad.open", "Open");
        let l_save = self.loc.tr("notepad.save", "Save");
        let l_save_as = self.loc.tr("notepad.save_as", "Save As");
        let l_close = self.loc.tr("notepad.close_tab", "Close Tab");
        let can_close = self.model.tabs.len() > 1;
        self.ctx_menu.show(
            x,
            y,
            win_w,
            win_h,
            vec![
                MenuEntry::item(CTX_NEW_TAB, &l_new)
                    .with_icon(IconId::FilePlus)
                    .with_shortcut("Ctrl+N"),
                MenuEntry::item(CTX_OPEN, &l_open)
                    .with_icon(IconId::Folder)
                    .with_shortcut("Ctrl+O"),
                MenuEntry::item(CTX_SAVE, &l_save)
                    .with_icon(IconId::Download)
                    .with_shortcut("Ctrl+S")
                    .with_divider(),
                MenuEntry::item(CTX_SAVE_AS, &l_save_as).with_icon(IconId::Edit),
                MenuEntry::item(CTX_CLOSE_TAB, &l_close)
                    .with_icon(IconId::Close)
                    .with_shortcut("Ctrl+W")
                    .with_divider()
                    .with_disabled(!can_close),
            ],
        );
    }

    fn open_edit_menu(&mut self, x: i32, y: i32, win_w: i32, win_h: i32) {
        let l_undo = self.loc.tr("notepad.undo", "Undo");
        let l_redo = self.loc.tr("notepad.redo", "Redo");
        let l_cut = self.loc.tr("common.cut", "Cut");
        let l_copy = self.loc.tr("common.copy", "Copy");
        let l_paste = self.loc.tr("common.paste", "Paste");
        let l_selall = self.loc.tr("common.select_all", "Select All");
        let l_find = self.loc.tr("notepad.find_replace", "Find & Replace");
        self.ctx_menu.show(
            x,
            y,
            win_w,
            win_h,
            vec![
                MenuEntry::item(CTX_UNDO, &l_undo)
                    .with_icon(IconId::Refresh)
                    .with_shortcut("Ctrl+Z"),
                MenuEntry::item(CTX_REDO, &l_redo)
                    .with_icon(IconId::Refresh)
                    .with_shortcut("Ctrl+Y"),
                MenuEntry::item(CTX_CUT, &l_cut)
                    .with_icon(IconId::Cut)
                    .with_shortcut("Ctrl+X")
                    .with_divider(),
                MenuEntry::item(CTX_COPY, &l_copy)
                    .with_icon(IconId::Copy)
                    .with_shortcut("Ctrl+C"),
                MenuEntry::item(CTX_PASTE, &l_paste)
                    .with_icon(IconId::Paste)
                    .with_shortcut("Ctrl+V"),
                MenuEntry::item(CTX_SELECT_ALL, &l_selall)
                    .with_icon(IconId::CheckCircle)
                    .with_shortcut("Ctrl+A"),
                MenuEntry::item(CTX_FIND, &l_find)
                    .with_icon(IconId::Search)
                    .with_shortcut("Ctrl+F")
                    .with_divider(),
            ],
        );
    }

    fn open_settings_menu(&mut self, right_x: i32, y: i32, win_w: i32, win_h: i32) {
        let show_ln = self.model.cur().editor.show_line_numbers;
        let word_wrap = self.model.cur().editor.word_wrap;
        let case_sens = self.model.cur().editor.case_sensitive;
        let l_ln = self.loc.tr("notepad.show_line_nums", "Show Line Numbers");
        let l_wrap = self.loc.tr("notepad.word_wrap", "Word Wrap");
        let l_case = self
            .loc
            .tr("notepad.case_sensitive", "Case-Sensitive Search");
        let l_find = self.loc.tr("notepad.find_replace", "Find & Replace");
        self.ctx_menu.show_anchored_right(
            right_x,
            y,
            win_w,
            win_h,
            vec![
                MenuEntry::item(CTX_LINE_NUMS, &l_ln)
                    .with_icon(IconId::ListView)
                    .with_checked(show_ln),
                MenuEntry::item(CTX_WORD_WRAP, &l_wrap)
                    .with_icon(IconId::Sliders)
                    .with_checked(word_wrap),
                MenuEntry::item(CTX_CASE_SENSITIVE, &l_case)
                    .with_icon(IconId::Search)
                    .with_checked(case_sens),
                MenuEntry::item(CTX_FIND, &l_find)
                    .with_icon(IconId::Search)
                    .with_shortcut("Ctrl+F")
                    .with_divider(),
            ],
        );
    }
}
