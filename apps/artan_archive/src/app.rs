//! # Archive Manager Application Window Bridge (`src/app.rs`)

use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan_ui::{
    ctrl_held, keys, AppHandler, ArtanApp, ArtanWindow, Breadcrumb, Canvas, ContextMenuState,
    CsdState, DragRegionState, ModalDialog, NumberInput, PointerEvent, Rect, ScrollState,
    SortDirection, TableView, TextInput, Theme, UiState, ViewTree, WidgetEvent, WindowConfig,
    CSD_HEADER_H,
};

use crate::id;
use crate::layouts::archive_layout::ArchiveLayout;
use crate::models::archive_model::*;
use crate::views::settings_view;

pub(crate) enum InitMode {
    None,
    OpenPath(String),
    ExtractTo(String),
    PackEncrypted(Vec<String>),
}

pub(crate) struct ArchiveApp {
    pub(crate) loc: LocaleCatalog,
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) modal: ModalDialog,
    pub(crate) filter: TextInput,
    pub(crate) table: TableView,
    pub(crate) breadcrumb: Breadcrumb,
    pub(crate) settings_store: AppSettings,
    pub(crate) prefs: ArchivePrefs,
    pub(crate) settings_open: bool,
    pub(crate) settings_cat: ArchiveSettingsCat,
    pub(crate) settings_scroll: ScrollState,
    pub(crate) num_row_height: NumberInput,
    pub(crate) archive_path: String,
    pub(crate) raw_bytes: Vec<u8>,
    pub(crate) archive_password: Option<String>,
    pub(crate) awaiting_header_unlock: bool,
    pub(crate) parsed: Option<ParsedArchive>,
    pub(crate) cur_dir: String,
    pub(crate) rows: Vec<BrowserRow>,
    pub(crate) pending_pack_fmt: CreateFormat,
    pub(crate) pending_pack_src: String,
    pub(crate) pending_pack_sources: Vec<String>,
    pub(crate) pending_pack_pw: Option<String>,
    pub(crate) status: String,
    pub(crate) status_warn: bool,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
    pub(crate) init_mode: InitMode,
    pub(crate) tree: ViewTree,
}

impl ArchiveApp {
    fn new(init_mode: InitMode) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.archive");
        let settings_store = AppSettings::load("artan.archive");
        let prefs = ArchivePrefs::load(&settings_store);

        let ph = loc.tr("archive.filter_placeholder", "Filter entries...");
        let mut filter = TextInput::new(&ph).with_max_len(64);
        filter.leading_icon = Some("search");
        filter.show_clear_btn = true;

        let empty = loc.tr("archive.empty_folder", "No matching entries in this view.");
        let mut table = TableView::new().with_empty_text(empty);
        table.row_height = prefs.row_height;
        table.sort_col = Some(0);
        table.sort_dir = SortDirection::Ascending;

        let num_row_height = NumberInput::new(prefs.row_height, 28, 52)
            .with_step(2)
            .with_suffix("px");

        Self {
            loc,
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            filter,
            table,
            breadcrumb: Breadcrumb::new().with_editable(false),
            settings_store,
            prefs,
            settings_open: false,
            settings_cat: ArchiveSettingsCat::General,
            settings_scroll: ScrollState::new(),
            num_row_height,
            archive_path: String::new(),
            raw_bytes: Vec::new(),
            archive_password: None,
            awaiting_header_unlock: false,
            parsed: None,
            cur_dir: String::new(),
            rows: Vec::new(),
            pending_pack_fmt: CreateFormat::Zip,
            pending_pack_src: String::new(),
            pending_pack_sources: Vec::new(),
            pending_pack_pw: None,
            status: String::new(),
            status_warn: false,
            win_w: 880,
            win_h: 580,
            init_mode,
            tree: ViewTree::new(),
        }
    }

    pub(crate) fn has_locked(&self) -> bool {
        self.awaiting_header_unlock || self.parsed.as_ref().map(|a| a.locked).unwrap_or(false)
    }

    pub(crate) fn settings_area(&self) -> Rect {
        Rect::new(
            10,
            CSD_HEADER_H + 10,
            (self.win_w - 20).max(200),
            (self.win_h - CSD_HEADER_H - 20).max(160),
        )
    }

    pub(crate) fn rebuild_layout(&mut self) {
        let locked = self.has_locked();
        ArchiveLayout::build(
            &mut self.tree,
            self.win_w,
            self.win_h,
            self.parsed.is_some(),
            locked,
            self.prefs.folder_browse,
            self.prefs.show_preview,
        );
    }

    pub(crate) fn apply_prefs(&mut self, save: bool) {
        self.table.row_height = self.prefs.row_height;
        if save {
            self.prefs.save(&mut self.settings_store);
        }
        self.rebuild_layout();
        self.rebuild_browser_rows();
    }
}

impl AppHandler for ArchiveApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        self.rebuild_layout();
        let mode = core::mem::replace(&mut self.init_mode, InitMode::None);
        match mode {
            InitMode::None => {}
            InitMode::OpenPath(p) => {
                if !p.is_empty() {
                    self.open_archive(win, &p);
                }
            }
            InitMode::ExtractTo(p) => {
                if !p.is_empty() {
                    self.open_archive(win, &p);
                    if self.parsed.is_some() && !self.has_locked() {
                        self.prompt_extract(win, false);
                    }
                }
            }
            InitMode::PackEncrypted(srcs) => {
                if !srcs.is_empty() {
                    self.pending_pack_fmt = CreateFormat::ZipEncrypted;
                    self.pending_pack_sources = srcs;
                    self.pending_pack_src.clear();
                    self.pending_pack_pw = None;
                    self.prompt_pack_password(win);
                }
            }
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
        self.filter.placeholder = self.loc.tr("archive.filter_placeholder", "Filter entries...");
        self.rebuild_browser_rows();
    }

    fn onDialogResult(
        &mut self,
        win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if !accepted {
            return false;
        }
        match tag {
            TAG_OPEN if !value.trim().is_empty() => {
                self.open_archive(win, value);
                true
            }
            TAG_UNLOCK_PASSWORD => {
                self.submit_unlock_password(win, value);
                true
            }
            TAG_PACK_PASSWORD => {
                if !value.is_empty() {
                    self.pending_pack_pw = Some(String::from(value));
                    if !self.pending_pack_sources.is_empty() {
                        let out = Self::derive_pack_output_path(
                            &self.pending_pack_sources,
                            self.pending_pack_fmt,
                        );
                        self.finish_create_archive(win, &out);
                    } else {
                        self.prompt_save_archive_dialog(win);
                    }
                }
                true
            }
            TAG_SAVE_ARCHIVE if !value.trim().is_empty() => {
                self.finish_create_archive(win, value.trim());
                true
            }
            TAG_EXTRACT_ALL if !value.trim().is_empty() => {
                self.extract_entries(value, false);
                true
            }
            TAG_EXTRACT_ONE if !value.trim().is_empty() => {
                self.extract_entries(value, true);
                true
            }
            TAG_PACK_SRC if !value.trim().is_empty() => {
                self.on_pack_src_confirmed(win, value);
                true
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

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        if self.settings_open {
            let area = self.settings_area();
            let (dirty, changed) = settings_view::scroll_settings_wheel(
                area,
                self.settings_cat,
                &mut self.prefs,
                &mut self.num_row_height,
                &mut self.settings_scroll,
                x,
                y,
                delta_y,
            );
            if changed {
                self.apply_prefs(true);
            }
            return dirty;
        }
        if self.parsed.is_some() {
            let tr = self.tree.rectOf(id::MAIN_TABLE);
            let inner = Rect::new(tr.x + 1, tr.y + 1, (tr.w - 2).max(80), (tr.h - 2).max(60));
            return self.table.on_scroll(inner, delta_y);
        }
        false
    }

    fn onDrop(
        &mut self,
        win: &mut ArtanWindow,
        _x: i32,
        _y: i32,
        _mime: u32,
        payload: &str,
    ) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if !first.is_empty() {
            self.settings_open = false;
            self.open_archive(win, first);
            return true;
        }
        false
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            if self.handle_modal_result(win, res) {
                return true;
            }
            return dirty;
        }

        if self.settings_open {
            if ch == keys::ESC {
                self.settings_open = false;
                return true;
            }
            let (consumed, changed) = settings_view::handle_settings_key(
                &mut self.prefs,
                self.settings_cat,
                &mut self.num_row_height,
                ch,
            );
            if changed {
                self.apply_prefs(true);
            }
            return consumed;
        }

        if self.filter.focused {
            if ch == keys::ESC {
                self.filter.focused = false;
                return true;
            }
            let fr = self.tree.rectOf(id::FILTER_INPUT);
            match self.filter.handle_key_ex(Some(fr), ch) {
                WidgetEvent::TextChanged => {
                    self.rebuild_browser_rows();
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }

        // Global Ctrl shortcuts
        if ctrl_held() {
            match ch.to_ascii_lowercase() {
                'o' => {
                    self.open_dialog(win);
                    return true;
                }
                'n' => {
                    self.start_create_flow(self.prefs.default_create_format());
                    return true;
                }
                'e' if self.parsed.is_some() => {
                    self.prompt_extract(win, false);
                    return true;
                }
                'f' => {
                    let fr = self.tree.rectOf(id::FILTER_INPUT);
                    if fr.w > 0 {
                        self.filter.focused = true;
                        self.filter.select_all_text();
                        return true;
                    }
                }
                'u' if self.has_locked() => {
                    self.prompt_unlock_password(win, false);
                    return true;
                }
                ',' => {
                    self.settings_open = !self.settings_open;
                    return true;
                }
                _ => {}
            }
        }

        // Navigation & table keyboard shortcuts
        if self.parsed.is_some() {
            if ch == keys::BACKSPACE && self.prefs.folder_browse && !self.cur_dir.is_empty() {
                self.navigate_up();
                return true;
            }
            if ch == keys::ENTER {
                if let Some(BrowserRow::Folder { full_prefix, .. }) =
                    self.table.selected.and_then(|i| self.rows.get(i)).cloned()
                {
                    self.navigate_into(&full_prefix);
                    return true;
                }
            }
            let tr = self.tree.rectOf(id::MAIN_TABLE);
            let inner = Rect::new(tr.x + 1, tr.y + 1, (tr.w - 2).max(80), (tr.h - 2).max(60));
            if self.table.handle_key(inner, ch).is_dirty() {
                return true;
            }
        }

        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.render_main(canvas, theme);
    }
}

pub fn run(args: &str) -> i32 {
    let tokens = libartan::ctx_menu::parse_cli_args(args);
    let init_mode = if let Some(first) = tokens.first().map(|s| s.as_str()) {
        let rest: Vec<String> = tokens.iter().skip(1).cloned().collect();
        match first {
            "--pack-zip" if !rest.is_empty() => {
                return ArchiveApp::run_headless_pack(CreateFormat::Zip, &rest, None);
            }
            "--pack-targz" if !rest.is_empty() => {
                return ArchiveApp::run_headless_pack(CreateFormat::TarGz, &rest, None);
            }
            "--pack-tar" if !rest.is_empty() => {
                return ArchiveApp::run_headless_pack(CreateFormat::Tar, &rest, None);
            }
            "--extract-here" if !rest.is_empty() => {
                match ArchiveApp::run_headless_extract_here(&rest[0]) {
                    Ok(()) => return 0,
                    Err(true) => InitMode::OpenPath(rest[0].clone()),
                    Err(false) => return 1,
                }
            }
            "--pack-zip-enc" if !rest.is_empty() => InitMode::PackEncrypted(rest),
            "--extract-to" if !rest.is_empty() => InitMode::ExtractTo(rest[0].clone()),
            _ => InitMode::OpenPath(String::from(args.trim())),
        }
    } else {
        InitMode::None
    };

    let loc = LocaleCatalog::for_current_app("artan.archive");
    let title = loc.tr("archive.title", "Archive Manager");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.archive",
            title: &title,
            width: 880,
            height: 580,
            min_width: 640,
            min_height: 440,
        },
        ArchiveApp::new(init_mode),
    )
}
