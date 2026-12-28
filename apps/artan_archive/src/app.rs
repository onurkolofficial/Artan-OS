use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, ContextMenuState, CsdState, DragRegionState,
    ListView, ModalDialog, ModalResult, PointerEvent, TextInput, Theme, UiState, ViewTree,
    WidgetEvent, WindowConfig,
};

use crate::id;
use crate::layouts::archive_layout::ArchiveLayout;
use crate::models::archive_model::*;

pub(crate) struct ArchiveApp {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) modal: ModalDialog,
    pub(crate) filter: TextInput,
    pub(crate) list: ListView,
    pub(crate) archive_path: String,
    pub(crate) pending_pack_src: String,
    pub(crate) pending_pack_zip: bool,
    pub(crate) parsed: Option<ParsedArchive>,
    pub(crate) visible_indices: Vec<usize>,
    pub(crate) selected: usize,
    pub(crate) status: String,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
    pub(crate) init_arg: String,
    pub(crate) tree: ViewTree,
}

impl ArchiveApp {
    fn new(arg: &str) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.archive");
        let mut filter = TextInput::new("Filter archive entries...").with_max_len(48);
        filter.leading_icon = Some("search");
        filter.show_clear_btn = true;
        Self {
            loc,
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            filter,
            list: ListView::new().with_empty_text("Open or drop any .zip or .tar archive"),
            archive_path: String::new(),
            pending_pack_src: String::new(),
            pending_pack_zip: true,
            parsed: None,
            visible_indices: Vec::new(),
            selected: 0,
            status: String::new(),
            win_w: 800,
            win_h: 540,
            init_arg: String::from(arg.trim()),
            tree: ViewTree::new(),
        }
    }


    pub(crate) fn rebuild_layout(&mut self) {
        ArchiveLayout::build(&mut self.tree, self.win_w, self.win_h);
    }
}

impl AppHandler for ArchiveApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        self.rebuild_layout();
        let arg = self.init_arg.clone();
        if !arg.is_empty() {
            self.open_archive(&arg);
        }
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
        self.rebuild_layout();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("archive.title", "Archive Manager"));
    }

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if !accepted || value.trim().is_empty() {
            return false;
        }
        match tag {
            TAG_OPEN => {
                self.open_archive(value);
                true
            }
            TAG_SAVE_ARCHIVE => {
                let src = self.pending_pack_src.clone();
                let is_zip = self.pending_pack_zip;
                if !src.is_empty() {
                    self.create_archive_to(&src, value.trim(), is_zip);
                    return true;
                }
                false
            }
            _ => false,
        }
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
        let lr = self.tree.rectOf(id::ARCHIVE_LIST);
        self.list.on_scroll(lr, delta_y)
    }

    fn onDrop(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, _mime: u32, payload: &str) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            self.open_archive(first);
            return true;
        }
        false
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            match res {
                ModalResult::Confirmed(TAG_OPEN, val) => { self.open_archive(&val); return true; }
                ModalResult::Confirmed(TAG_EXTRACT_ALL, val) => { self.extract_entries(&val, false); return true; }
                ModalResult::Confirmed(TAG_EXTRACT_ONE, val) => { self.extract_entries(&val, true); return true; }
                ModalResult::Confirmed(TAG_PACK_ZIP, val) => { self.begin_create_archive(win, &val, true); return true; }
                ModalResult::Confirmed(TAG_PACK_TAR, val) => { self.begin_create_archive(win, &val, false); return true; }
                ModalResult::Cancelled => return true,
                _ => return dirty,
            }
        }
        if self.filter.focused {
            let (_, _, fr) = self.toolbar_rects();
            match self.filter.handle_key_ex(Some(fr), ch) {
                WidgetEvent::TextChanged => {
                    self.sync_list();
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.render_main(canvas, theme);
    }
}

pub fn run(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.archive");
    let title = loc.tr("archive.title", "Archive Manager");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.archive",
            title: &title,
            width: 800,
            height: 540,
            min_width: 620,
            min_height: 400,
        },
        ArchiveApp::new(args),
    )
}
