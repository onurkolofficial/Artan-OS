//! # Artan Notepad (`notepad.artapp`)
//!
//! Multi-tab UTF-8 text & code editor built on Artan UI (`libartan-ui`) with:
//! - Google Chrome–style Client-Side Decorated (`HIDE_TITLEBAR`) integrated tab titlebar
//! - Free-Area window dragging from empty tab strip & toolbar regions
//! - Line numbers, mouse drag selection, 32-level Undo/Redo (`Ctrl+Z`/`Y`),
//!   System Clipboard (`Ctrl+C`/`X`/`V`/`A`), Find & Replace (`Ctrl+F`/`H`),
//!   in-app Open / Save As modal dialogs, and Drag-and-Drop file opening.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{cursor_kind, notify, notify_tone, read_file_vec, sync, write_file};
use libartan_ui::{
    draw_button, draw_divider, keys, AppHandler, ArtanApp, ArtanWindow, ButtonVariant, Canvas,
    Color, ContextMenuState, CsdAction, CsdState, DragRegionState, IconId, MenuEntry, ModalDialog,
    ModalResult, PointerEvent, Rect, TextBox, TextInput, Theme, UiState, WidgetId, WindowConfig,
    BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
};

libartan::entry_point!(main);

const ID_NEW: WidgetId = 10;
const ID_OPEN: WidgetId = 11;
const ID_SAVE: WidgetId = 12;
const ID_SAVE_AS: WidgetId = 13;
const ID_UNDO: WidgetId = 14;
const ID_REDO: WidgetId = 15;
const ID_FIND: WidgetId = 16;
const ID_LN: WidgetId = 17;
const ID_FIND_NEXT: WidgetId = 20;
const ID_REPLACE_ALL: WidgetId = 21;
const ID_FIND_CLOSE: WidgetId = 22;

const TAG_OPEN: u32 = 1;
const TAG_SAVE_AS: u32 = 2;

const CTX_CUT: u32 = 1;
const CTX_COPY: u32 = 2;
const CTX_PASTE: u32 = 3;
const CTX_SELECT_ALL: u32 = 4;
const CTX_SAVE: u32 = 5;

struct DocTab {
    title: String,
    path: Option<String>,
    editor: TextBox,
}

impl DocTab {
    fn untitled(n: usize, loc: &LocaleCatalog) -> Self {
        let base = loc.tr("notepad.untitled", "Untitled");
        Self {
            title: format!("{} {}", base, n),
            path: None,
            editor: TextBox::new(),
        }
    }

    fn display_label(&self) -> String {
        if self.editor.modified {
            format!("* {}", self.title)
        } else {
            self.title.clone()
        }
    }
}

struct NotepadApp {
    loc: LocaleCatalog,
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    ctx_menu: ContextMenuState,
    modal: ModalDialog,
    tabs: Vec<DocTab>,
    active_tab: usize,
    next_untitled: usize,
    show_find: bool,
    find_input: TextInput,
    replace_input: TextInput,
    status: String,
    win_w: i32,
    win_h: i32,
    init_arg: String,
}

impl NotepadApp {
    fn new(arg: &str) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.notepad");
        let ready = loc.tr("notepad.ready", "Ready");
        let first = DocTab::untitled(1, &loc);
        let find_ph = loc.tr("notepad.find", "Find");
        let repl_ph = loc.tr("notepad.replace", "Replace");
        Self {
            loc,
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            tabs: alloc::vec![first],
            active_tab: 0,
            next_untitled: 2,
            show_find: false,
            find_input: TextInput::new(&find_ph),
            replace_input: TextInput::new(&repl_ph),
            status: ready,
            win_w: 800,
            win_h: 540,
            init_arg: String::from(arg.trim()),
        }
    }

    fn cur(&self) -> &DocTab {
        &self.tabs[self.active_tab.min(self.tabs.len() - 1)]
    }

    fn cur_mut(&mut self) -> &mut DocTab {
        let i = self.active_tab.min(self.tabs.len() - 1);
        &mut self.tabs[i]
    }

    fn new_tab(&mut self) {
        if self.tabs.len() >= 8 {
            return;
        }
        let t = DocTab::untitled(self.next_untitled, &self.loc);
        self.next_untitled += 1;
        self.tabs.push(t);
        self.active_tab = self.tabs.len() - 1;
    }

    fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
    }

    fn open_path(&mut self, path: &str) -> bool {
        let clean = path.trim();
        if clean.is_empty() {
            return false;
        }
        // Switch if already open
        if let Some(pos) = self
            .tabs
            .iter()
            .position(|t| t.path.as_deref() == Some(clean))
        {
            self.active_tab = pos;
            return true;
        }
        let Some(bytes) = read_file_vec(clean) else {
            self.status = format!("Cannot open {}", clean);
            return false;
        };
        let text = core::str::from_utf8(&bytes).unwrap_or("[Binary or non-UTF-8 file]");
        let fname = clean.rsplit('/').next().unwrap_or(clean);

        // Reuse pristine empty initial tab if unmodified
        let reuse = self.tabs.len() == 1
            && self.tabs[0].path.is_none()
            && !self.tabs[0].editor.modified
            && self.tabs[0].editor.char_count() == 0;
        let idx = if reuse {
            0
        } else {
            if self.tabs.len() >= 8 {
                self.tabs.len() - 1
            } else {
                let t = DocTab::untitled(self.next_untitled, &self.loc);
                self.next_untitled += 1;
                self.tabs.push(t);
                self.tabs.len() - 1
            }
        };
        self.tabs[idx].title = String::from(fname);
        self.tabs[idx].path = Some(String::from(clean));
        self.tabs[idx].editor.set_text(text);
        self.active_tab = idx;
        self.status = format!("{}: {} ({} B)", self.loc.tr("notepad.opened", "Opened"), fname, bytes.len());
        true
    }

    fn save_current(&mut self, win: &ArtanWindow) -> bool {
        let path_opt = self.cur().path.clone();
        if let Some(p) = path_opt {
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
        let data = self.cur().editor.to_string_text();
        if write_file(clean, data.as_bytes()).is_some() {
            let _ = sync();
            let fname = String::from(clean.rsplit('/').next().unwrap_or(clean));
            let t = self.cur_mut();
            t.path = Some(String::from(clean));
            t.title = fname.clone();
            t.editor.modified = false;
            self.status = format!("{}: {} ({} B)", self.loc.tr("notepad.saved", "Saved"), fname, data.len());
            let _ = notify(&self.loc.tr("notepad.title", "Artan Notepad"), &self.status, notify_tone::SUCCESS);
            true
        } else {
            self.status = format!("Save failed: {}", clean);
            false
        }
    }

    fn prompt_open(&mut self, win: &ArtanWindow) {
        let dir = self
            .cur()
            .path
            .as_deref()
            .and_then(|p| p.rfind('/').map(|i| if i == 0 { "/" } else { &p[..i] }))
            .unwrap_or("/Artan/Users");
        let title = self.loc.tr("notepad.open", "Open File");
        if !win.openFileDialog(TAG_OPEN, &title, dir) {
            let def = self
                .cur()
                .path
                .clone()
                .unwrap_or_else(|| String::from("/Artan/Users/ReadMe.txt"));
            let body = self.loc.tr("notepad.open_prompt", "Enter VFS file path to open:");
            self.modal
                .open_prompt(TAG_OPEN, &title, &body, &def, "/Artan/Users/...", &title);
        }
    }

    fn prompt_save_as(&mut self, win: &ArtanWindow) {
        let (dir, name) = match self.cur().path.as_deref() {
            Some(p) => match p.rfind('/') {
                Some(0) => ("/", &p[1..]),
                Some(i) => (&p[..i], &p[i + 1..]),
                None => ("/Artan/Users", p),
            },
            None => ("/Artan/Users", "note.txt"),
        };
        let title = self.loc.tr("notepad.save_as", "Save As");
        if !win.saveFileDialog(TAG_SAVE_AS, &title, dir, name) {
            let def = self
                .cur()
                .path
                .clone()
                .unwrap_or_else(|| String::from("/Artan/Users/note.txt"));
            let body = self.loc.tr("notepad.save_prompt", "Enter VFS file path to save:");
            let ok = self.loc.tr("notepad.save", "Save");
            self.modal
                .open_prompt(TAG_SAVE_AS, &title, &body, &def, "/Artan/Users/...", &ok);
        }
    }

    fn toolbar_rects(&self) -> (Rect, [Rect; 8]) {
        let bar = Rect::new(0, CSD_HEADER_H, self.win_w, 44);
        let y = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let mut x = 10;
        let widths = [52, 50, 62, 100, 62, 58, 50, 60];
        let mut out = [Rect::default(); 8];
        for i in 0..8 {
            out[i] = Rect::new(x, y, widths[i], BUTTON_HEIGHT_COMPACT);
            x += widths[i] + 6;
        }
        (bar, out)
    }

    fn find_bar_rects(&self) -> (Rect, Rect, Rect, Rect, Rect, Rect) {
        let bar = Rect::new(10, CSD_HEADER_H + 48, (self.win_w - 20).max(240), 38);
        let iw = ((bar.w - 228) / 2).clamp(90, 220);
        let y = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let f_in = Rect::new(bar.x + 6, y, iw, BUTTON_HEIGHT_COMPACT);
        let r_in = Rect::new(f_in.right() + 6, y, iw, BUTTON_HEIGHT_COMPACT);
        let next_r = Rect::new(r_in.right() + 6, y, 58, BUTTON_HEIGHT_COMPACT);
        let repl_r = Rect::new(next_r.right() + 6, y, 96, BUTTON_HEIGHT_COMPACT);
        let close_r = Rect::new(bar.right() - 34, y, 28, BUTTON_HEIGHT_COMPACT);
        (bar, f_in, r_in, next_r, repl_r, close_r)
    }

    fn editor_rect(&self) -> Rect {
        let top = CSD_HEADER_H + 48 + if self.show_find { 44 } else { 0 };
        Rect::new(10, top, (self.win_w - 20).max(160), (self.win_h - top - 32).max(100))
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(id) = picked {
                match id {
                    CTX_CUT => {
                        let _ = self.cur_mut().editor.handle_key(keys::CTRL_X);
                    }
                    CTX_COPY => {
                        let _ = self.cur_mut().editor.handle_key(keys::CTRL_C);
                    }
                    CTX_PASTE => {
                        let _ = self.cur_mut().editor.handle_key(keys::CTRL_V);
                    }
                    CTX_SELECT_ALL => {
                        let _ = self.cur_mut().editor.handle_key(keys::CTRL_A);
                    }
                    CTX_SAVE => {
                        self.save_current(win);
                    }
                    _ => {}
                }
                return true;
            }
            if consumed {
                return true;
            }
        }

        self.ui.begin(ev);

        if self.modal.open {
            let res = self.modal.interact(self.win_w, self.win_h, &mut self.ui, ev);
            let vis = self.ui.finish(ev);
            match res {
                ModalResult::Confirmed(TAG_OPEN, val) => {
                    self.open_path(&val);
                    return true;
                }
                ModalResult::Confirmed(TAG_SAVE_AS, val) => {
                    self.save_to_path(&val);
                    return true;
                }
                ModalResult::Cancelled => return true,
                _ => return vis,
            }
        }

        // 1. Chrome-style CSD Tab Bar
        match self.csd.interact_tabs(win, &mut self.ui, ev, self.tabs.len(), true, true) {
            CsdAction::TabSelected(i) => {
                self.active_tab = i.min(self.tabs.len() - 1);
                let _ = self.ui.finish(ev);
                return true;
            }
            CsdAction::TabClosed(i) => {
                self.close_tab(i);
                let _ = self.ui.finish(ev);
                return true;
            }
            CsdAction::NewTab => {
                self.new_tab();
                let _ = self.ui.finish(ev);
                return true;
            }
            CsdAction::None => {}
        }

        // 2. Toolbar buttons + Free-Area Window Drag on remaining empty toolbar space!
        let (tbar, btns) = self.toolbar_rects();
        let mut dirty = false;
        if self.ui.interact(ID_NEW, btns[0], ev) {
            self.new_tab();
            dirty = true;
        }
        if self.ui.interact(ID_OPEN, btns[1], ev) {
            self.prompt_open(win);
            dirty = true;
        }
        if self.ui.interact(ID_SAVE, btns[2], ev) {
            self.save_current(win);
            dirty = true;
        }
        if self.ui.interact(ID_SAVE_AS, btns[3], ev) {
            self.prompt_save_as(win);
            dirty = true;
        }
        if self.ui.interact(ID_UNDO, btns[4], ev) {
            dirty |= self.cur_mut().editor.undo();
        }
        if self.ui.interact(ID_REDO, btns[5], ev) {
            dirty |= self.cur_mut().editor.redo();
        }
        if self.ui.interact(ID_FIND, btns[6], ev) {
            self.show_find = !self.show_find;
            if self.show_find {
                self.find_input.focused = true;
                self.replace_input.focused = false;
            }
            dirty = true;
        }
        if self.ui.interact(ID_LN, btns[7], ev) {
            let ln = !self.cur().editor.show_line_numbers;
            self.cur_mut().editor.show_line_numbers = ln;
            dirty = true;
        }
        if self.drag.interact(win, tbar, ev, &btns, true) {
            let _ = self.ui.finish(ev);
            return true;
        }

        // 3. Find/Replace bar
        let mut over_text_input = false;
        if self.show_find {
            let (_, f_in, r_in, next_r, repl_r, close_r) = self.find_bar_rects();
            let (fc, fi) = self.find_input.interact(f_in, ev);
            let (rc, ri) = self.replace_input.interact(r_in, ev);
            dirty |= fc | rc;
            over_text_input = fi || ri;
            if self.ui.interact(ID_FIND_NEXT, next_r, ev) {
                let q = self.find_input.text.clone();
                if !self.cur_mut().editor.find_next(&q) {
                    self.status = self.loc.tr("notepad.not_found", "No matches found");
                }
                dirty = true;
            }
            if self.ui.interact(ID_REPLACE_ALL, repl_r, ev) {
                let q = self.find_input.text.clone();
                let r = self.replace_input.text.clone();
                let n = self.cur_mut().editor.replace_all(&q, &r);
                self.status = format!("{}: {}", self.loc.tr("notepad.replaced", "Replaced"), n);
                dirty = true;
            }
            if self.ui.interact(ID_FIND_CLOSE, close_r, ev) {
                self.show_find = false;
                self.cur_mut().editor.find_query.clear();
                dirty = true;
            }
        }

        // 4. Editor TextBox + 44px Right-Click Context Menu
        let er = self.editor_rect();
        if let PointerEvent::Down { x, y, button: 2 } = ev {
            if er.contains(x, y) {
                self.ctx_menu.show(
                    x,
                    y,
                    self.win_w,
                    self.win_h,
                    alloc::vec![
                        MenuEntry::item(CTX_CUT, "Cut").with_icon(IconId::FileText).with_shortcut("Ctrl+X"),
                        MenuEntry::item(CTX_COPY, "Copy").with_icon(IconId::FileText).with_shortcut("Ctrl+C"),
                        MenuEntry::item(CTX_PASTE, "Paste").with_icon(IconId::Notes).with_shortcut("Ctrl+V"),
                        MenuEntry::item(CTX_SELECT_ALL, "Select All").with_icon(IconId::CheckCircle).with_shortcut("Ctrl+A").with_divider(),
                        MenuEntry::item(CTX_SAVE, "Save").with_icon(IconId::Download).with_shortcut("Ctrl+S"),
                    ],
                );
                let _ = self.ui.finish(ev);
                return true;
            }
        }
        if self.cur_mut().editor.interact(win, er, ev) {
            self.find_input.focused = false;
            self.replace_input.focused = false;
            dirty = true;
        } else if over_text_input {
            win.setCursor(cursor_kind::IBEAM);
        } else if self.ui.hovered.is_some() {
            win.setCursor(cursor_kind::HAND);
        }

        let vis = self.ui.finish(ev);
        dirty || vis
    }
}

impl AppHandler for NotepadApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        if !self.init_arg.is_empty() {
            let p = self.init_arg.clone();
            self.open_path(&p);
        }
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("notepad.title", "Artan Notepad"));
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.handle_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        if self.modal.open {
            return false;
        }
        self.cur_mut().editor.scroll_wheel(delta_y)
    }

    fn onDrop(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _mime: u32, payload: &str) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            return self.open_path(first);
        }
        false
    }

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if !accepted || value.is_empty() {
            return false;
        }
        match tag {
            TAG_OPEN => self.open_path(value),
            TAG_SAVE_AS => self.save_to_path(value),
            _ => false,
        }
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            match res {
                ModalResult::Confirmed(TAG_OPEN, val) => {
                    self.open_path(&val);
                    return true;
                }
                ModalResult::Confirmed(TAG_SAVE_AS, val) => {
                    self.save_to_path(&val);
                    return true;
                }
                ModalResult::Cancelled => return true,
                _ => return dirty,
            }
        }

        match ch {
            keys::CTRL_S => return self.save_current(win),
            keys::CTRL_O => {
                self.prompt_open(win);
                return true;
            }
            keys::CTRL_N => {
                self.new_tab();
                return true;
            }
            keys::CTRL_W => {
                let idx = self.active_tab;
                self.close_tab(idx);
                return true;
            }
            keys::CTRL_F | keys::CTRL_H => {
                self.show_find = true;
                self.find_input.focused = true;
                self.replace_input.focused = false;
                return true;
            }
            keys::ESC if self.show_find => {
                self.show_find = false;
                self.find_input.focused = false;
                self.replace_input.focused = false;
                self.cur_mut().editor.find_query.clear();
                return true;
            }
            _ => {}
        }

        if self.show_find && self.find_input.focused {
            let (dirty, enter) = self.find_input.handle_key(ch);
            if enter {
                let q = self.find_input.text.clone();
                if !self.cur_mut().editor.find_next(&q) {
                    self.status = self.loc.tr("notepad.not_found", "No matches found");
                }
                return true;
            }
            return dirty;
        }
        if self.show_find && self.replace_input.focused {
            let (dirty, enter) = self.replace_input.handle_key(ch);
            if enter {
                let q = self.find_input.text.clone();
                let r = self.replace_input.text.clone();
                let n = self.cur_mut().editor.replace_all(&q, &r);
                self.status = format!("{}: {}", self.loc.tr("notepad.replaced", "Replaced"), n);
                return true;
            }
            return dirty;
        }

        self.cur_mut().editor.handle_key(ch)
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        // 1. Chrome-style CSD Tab Bar
        let labels_owned: Vec<String> = self.tabs.iter().map(|t| t.display_label()).collect();
        let labels_ref: Vec<&str> = labels_owned.iter().map(|s| s.as_str()).collect();
        CsdState::draw_tabs(canvas, theme, &self.ui, &labels_ref, self.active_tab, true, true);

        // 2. Toolbar
        let (tbar, btns) = self.toolbar_rects();
        let l_new = self.loc.tr("notepad.new", "New");
        let l_open = self.loc.tr("notepad.open", "Open");
        let l_save = self.loc.tr("notepad.save", "Save");
        let l_saveas = self.loc.tr("notepad.save_as", "Save As");
        let l_undo = self.loc.tr("notepad.undo", "Undo");
        let l_redo = self.loc.tr("notepad.redo", "Redo");
        let l_find = self.loc.tr("notepad.find", "Find");
        let l_ln = self.loc.tr("notepad.line_nums", "Ln #");
        let show_ln = self.cur().editor.show_line_numbers;

        draw_button(canvas, theme, &self.ui, ID_NEW, btns[0], &l_new, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_OPEN, btns[1], &l_open, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_SAVE, btns[2], &l_save, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, ID_SAVE_AS, btns[3], &l_saveas, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_UNDO, btns[4], &l_undo, ButtonVariant::Subtle, 1);
        draw_button(canvas, theme, &self.ui, ID_REDO, btns[5], &l_redo, ButtonVariant::Subtle, 1);
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_FIND,
            btns[6],
            &l_find,
            if self.show_find { ButtonVariant::Operator } else { ButtonVariant::Subtle },
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_LN,
            btns[7],
            &l_ln,
            if show_ln { ButtonVariant::Operator } else { ButtonVariant::Subtle },
            1,
        );
        draw_divider(canvas, theme, 8, tbar.bottom() - 1, self.win_w - 16);

        // 3. Optional Find/Replace Bar
        if self.show_find {
            let (fbar, f_in, r_in, next_r, repl_r, close_r) = self.find_bar_rects();
            canvas.fill_rounded_rect(
                fbar,
                8,
                theme.surface_alt.with_alpha(if theme.is_light { 135 } else { 102 }),
            );
            self.find_input.draw(canvas, theme, f_in);
            self.replace_input.draw(canvas, theme, r_in);
            let l_next = self.loc.tr("notepad.next", "Next");
            let l_rall = self.loc.tr("notepad.replace_all", "Replace All");
            draw_button(canvas, theme, &self.ui, ID_FIND_NEXT, next_r, &l_next, ButtonVariant::Operator, 1);
            draw_button(canvas, theme, &self.ui, ID_REPLACE_ALL, repl_r, &l_rall, ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_FIND_CLOSE, close_r, "x", ButtonVariant::Subtle, 1);
        }

        // 4. Multi-line TextBox
        let er = self.editor_rect();
        self.cur_mut().editor.draw(canvas, theme, er);

        // 5. Status Bar
        let sy = self.win_h - 24;
        let path_txt = self
            .cur()
            .path
            .as_deref()
            .unwrap_or(self.status.as_str());
        canvas.draw_text(14, sy, path_txt, theme.text_muted, (self.win_w - 250).max(80));
        let stats = format!(
            "Ln {}, Col {}  |  {} lines  |  UTF-8",
            self.cur().editor.cur_line + 1,
            self.cur().editor.cur_col + 1,
            self.cur().editor.line_count()
        );
        canvas.draw_text_right(
            Rect::new(0, sy - 2, self.win_w, 20),
            &stats,
            theme.text_muted,
            1,
            14,
        );

        // 6. Modal overlay (Open / Save As) + Context Menu
        self.ctx_menu.draw(canvas, theme);
        self.modal.draw(canvas, theme, &self.ui);
    }
}

fn main(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.notepad");
    let title = loc.tr("notepad.title", "Artan Notepad");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.notepad",
            title: &title,
            width: 800,
            height: 540,
            min_width: 520,
            min_height: 360,
        },
        NotepadApp::new(args),
    )
}
