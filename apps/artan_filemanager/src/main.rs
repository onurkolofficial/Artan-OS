//! # Artan File Manager (`filemanager.artapp` — Artan UI CSD + 44px ListView + MIME)
//!
//! Modern Client-Side Decorated (`HIDE_TITLEBAR`) file browser with:
//! - CSD header + navigation toolbar (`Up`, `Home`, `Refresh`, `New Folder`) + Free-Area Dragging
//! - Places sidebar + unified `44px` [`ListView`] with semantic icons, file-type subtitles, and sizes
//! - Right-click `ContextMenuState` (`Open`, `Edit in Notepad`, `Copy Path`, `New Folder`, `Delete`)
//! - `ModalDialog` for `New Folder` and `Delete` confirmation
//! - Full Phase 19D MIME File Type Association launching (`.txt` -> `notepad.artapp`, 8-format
//!   images -> `photos.artapp`, video -> `video.artapp`, audio -> `media.artapp`,
//!   `.zip`/`.tar` -> `archive.artapp`, `.artapp` -> direct launch, `.artcut` -> resolved launch)
//! - Cross-App Drag-and-Drop (`beginDrag`) and `Ctrl+C`/`Ctrl+V` file clipboard.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan::{
    clipboard_get_with_mime, clipboard_mime, clipboard_set_with_mime, create_dir, cursor_kind,
    image_decode, is_archive_extension, is_audio_extension, is_image_extension, is_text_extension,
    is_video_extension, list_dir_entries, read_file, read_file_vec, remove, spawn_app, sync,
    write_file, VfsEntry,
};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_label, keys, AppHandler, ArtanApp, ArtanWindow,
    ButtonVariant, Canvas, Color, ContextMenuState, CsdState, DragRegionState, GridAction,
    GridItem, GridView, IconId, ListAction, ListItem, ListView, MenuEntry, ModalDialog,
    ModalResult, PointerEvent, Rect, TextAlign, TextInput, TextTone, Theme, UiState, WidgetEvent,
    WidgetId, WindowConfig, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
};

libartan::entry_point!(run);

const ID_BTN_UP: WidgetId = 10;
const ID_BTN_HOME: WidgetId = 11;
const ID_BTN_REFRESH: WidgetId = 12;
const ID_BTN_NEWDIR: WidgetId = 13;
const ID_BTN_VIEW: WidgetId = 14;
const ID_BTN_EMPTY_TRASH: WidgetId = 15;
const ID_PLACE_BASE: WidgetId = 20;

const CTX_OPEN: u32 = 1;
const CTX_NOTEPAD: u32 = 2;
const CTX_COPY_PATH: u32 = 3;
const CTX_NEW_DIR: u32 = 4;
const CTX_DELETE: u32 = 5;
const CTX_RUN_ADMIN: u32 = 6;
const CTX_RESTORE: u32 = 7;

const TAG_NEW_DIR: u32 = 1;
const TAG_DELETE: u32 = 2;
const TAG_RUN_ADMIN: u32 = 3;
const TAG_EMPTY_TRASH: u32 = 4;

const TRASH_DIR: &str = "/Artan/Users/artan/.Trash";

const PLACES: [(&str, &str); 10] = [
    ("Root /", "/"),
    ("Home", "/Artan/Users/artan"),
    ("Desktop", "/Artan/Users/artan/Desktop"),
    ("Documents", "/Artan/Users/artan/Documents"),
    ("Pictures", "/Artan/Users/artan/Pictures"),
    ("Music", "/Artan/Users/artan/Music"),
    ("Videos", "/Artan/Users/artan/Videos"),
    ("Trash", TRASH_DIR),
    ("Sys Apps", "/System/Apps"),
    ("Wallpapers", "/System/ui/Wallpapers"),
];

struct FileManagerWindow {
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    list: ListView,
    grid: GridView,
    view_grid: bool,
    search: TextInput,
    thumb_cache: Vec<(String, u32, u32, Vec<u32>)>,
    ctx_menu: ContextMenuState,
    modal: ModalDialog,
    loc: LocaleCatalog,
    settings: AppSettings,
    cwd: String,
    entries: Vec<VfsEntry>,
    visible_indices: Vec<usize>,
    drag_candidate: Option<(String, i32, i32)>,
    pending_delete: String,
    preview: String,
    width: i32,
    height: i32,
}

impl FileManagerWindow {
    fn new(initial_arg: &str) -> Self {
        let settings = AppSettings::load("artan.filemanager");
        let arg_clean = initial_arg.trim();
        let start = if arg_clean.starts_with('/') {
            String::from(arg_clean)
        } else {
            settings.get("cwd").unwrap_or("/Artan/Users/artan").into()
        };
        let loc = LocaleCatalog::for_current_app("artan.filemanager");
        let empty = loc.tr("filemanager.empty_dir", "This folder is empty.");
        let mut search = TextInput::new("Filter...").with_max_len(48);
        search.leading_icon = Some("search");
        search.show_clear_btn = true;
        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            list: ListView::new().with_empty_text(empty.clone()),
            grid: GridView::new().with_cell_size(128, 102, 10).with_empty_text(empty),
            view_grid: false,
            search,
            thumb_cache: Vec::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            loc,
            settings,
            cwd: start,
            entries: Vec::new(),
            visible_indices: Vec::new(),
            drag_candidate: None,
            pending_delete: String::new(),
            preview: String::from("Click to select, double-click or right-click to open"),
            width: 720,
            height: 520,
        };
        let _ = create_dir(TRASH_DIR);
        s.refresh();
        s
    }

    #[inline]
    fn in_trash(&self) -> bool {
        self.cwd.trim_end_matches('/') == TRASH_DIR
    }

    fn delete_or_trash(&mut self, full_path: &str) -> bool {
        let name = full_path.rsplit('/').next().unwrap_or(full_path);
        let is_dir = self
            .entries
            .iter()
            .find(|e| e.name == name)
            .map(|e| e.is_dir)
            .unwrap_or(false);
        if self.in_trash() || is_dir {
            let ok = remove(full_path);
            if self.in_trash() {
                let _ = remove(&format!("{}/{}.trashinfo", TRASH_DIR, name));
            }
            if ok {
                let _ = sync();
                self.preview = format!("Deleted permanently: {}", name);
            }
            return ok;
        }
        let _ = create_dir(TRASH_DIR);
        if let Some(bytes) = read_file_vec(full_path) {
            let dst = format!("{}/{}", TRASH_DIR, name);
            let info = format!("{}.trashinfo", dst);
            let meta = format!("orig={}\n", full_path);
            if write_file(&dst, &bytes).is_some() && write_file(&info, meta.as_bytes()).is_some() {
                if remove(full_path) {
                    let _ = sync();
                    self.preview = format!("Moved to Trash: {}", name);
                    return true;
                }
            }
        }
        false
    }

    fn restore_from_trash(&mut self, name: &str) -> bool {
        let src = format!("{}/{}", TRASH_DIR, name);
        let info = format!("{}.trashinfo", src);
        let orig_path = read_file_vec(&info)
            .and_then(|b| core::str::from_utf8(&b).ok().map(String::from))
            .and_then(|txt| {
                txt.lines()
                    .find_map(|l| l.strip_prefix("orig=").map(|v| String::from(v.trim())))
            })
            .unwrap_or_else(|| format!("/Artan/Users/artan/{}", name));
        if let Some(bytes) = read_file_vec(&src) {
            if write_file(&orig_path, &bytes).is_some() {
                let _ = remove(&src);
                let _ = remove(&info);
                let _ = sync();
                self.preview = format!("Restored -> {}", orig_path);
                return true;
            }
        }
        false
    }

    fn empty_trash(&mut self) {
        let items = list_dir_entries(TRASH_DIR);
        let mut count = 0usize;
        for it in items {
            let p = format!("{}/{}", TRASH_DIR, it.name);
            if remove(&p) {
                count += 1;
            }
        }
        let _ = sync();
        self.preview = format!("Trash emptied ({} items removed)", count);
    }

    fn lookup_thumb(&mut self, full_path: &str) -> Option<(u32, u32, Vec<u32>)> {
        if let Some(pos) = self.thumb_cache.iter().position(|(p, _, _, _)| p == full_path) {
            let (_, w, h, ref px) = self.thumb_cache[pos];
            return Some((w, h, px.clone()));
        }
        if self.thumb_cache.len() >= 24 {
            return None;
        }
        let mut buf = vec![0u32; 112 * 68];
        let meta = image_decode(full_path, 112, 68, &mut buf)?;
        let n = (meta.width as usize) * (meta.height as usize);
        if n == 0 || n > buf.len() {
            return None;
        }
        let px = buf[..n].to_vec();
        self.thumb_cache.push((String::from(full_path), meta.width, meta.height, px.clone()));
        Some((meta.width, meta.height, px))
    }

    fn sync_list_items(&mut self, theme: &Theme) {
        let q = self.search.text.trim().to_ascii_lowercase();
        let in_trash = self.in_trash();
        self.visible_indices.clear();
        let mut list_items = Vec::new();
        let mut grid_items = Vec::new();
        let paths: Vec<(usize, String, VfsEntry)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, ent)| {
                if in_trash && ent.name.ends_with(".trashinfo") {
                    return false;
                }
                if q.is_empty() {
                    true
                } else {
                    ent.name.to_ascii_lowercase().contains(&q)
                }
            })
            .map(|(i, e)| (i, self.join_path(&e.name), e.clone()))
            .collect();

        for (orig_idx, full_path, ent) in paths {
            self.visible_indices.push(orig_idx);
            let (tag, col, icon) = Self::file_meta(&ent, theme);
            let disp_name = if ent.is_dir {
                format!("{}/", ent.name)
            } else {
                ent.name.clone()
            };
            list_items.push(
                ListItem::new(disp_name.clone(), ent.size_label.clone())
                    .with_subtitle(tag)
                    .with_icon(icon)
                    .with_title_color(col),
            );
            if self.view_grid {
                if !ent.is_dir && is_image_extension(&ent.name) {
                    if let Some((tw, th, px)) = self.lookup_thumb(&full_path) {
                        grid_items.push(GridItem::thumb(orig_idx as u32, ent.name.clone(), tw, th, px));
                        continue;
                    }
                }
                grid_items.push(
                    GridItem::icon(orig_idx as u32, disp_name, ent.size_label.clone(), icon)
                        .with_accent(col),
                );
            }
        }
        self.list.set_items(list_items);
        self.grid.set_items(grid_items);
    }

    fn selected_entry(&self) -> Option<VfsEntry> {
        let vis = if self.view_grid {
            self.grid.selected
        } else {
            self.list.selected
        }?;
        let orig = *self.visible_indices.get(vis)?;
        self.entries.get(orig).cloned()
    }

    fn refresh(&mut self) {
        self.thumb_cache.clear();
        self.entries = list_dir_entries(&self.cwd);
        self.entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
            (true, false) => core::cmp::Ordering::Less,
            (false, true) => core::cmp::Ordering::Greater,
            _ => a.name.cmp(&b.name),
        });
        let theme = libartan_ui::current_theme();
        self.sync_list_items(&theme);
    }

    fn navigate_up(&mut self) {
        if self.cwd == "/" {
            return;
        }
        let t = self.cwd.trim_end_matches('/');
        self.cwd = match t.rfind('/') {
            Some(0) | None => String::from("/"),
            Some(i) => String::from(&t[..i]),
        };
        self.list.selected = None;
        self.list.scroll.offset = 0;
        self.refresh();
    }

    fn join_path(&self, name: &str) -> String {
        if self.cwd == "/" {
            format!("/{}", name)
        } else {
            format!("{}/{}", self.cwd.trim_end_matches('/'), name)
        }
    }

    /// Phase 19D MIME File Type Association router inside File Manager.
    fn open_entry(&mut self, ent: &VfsEntry) {
        let target = self.join_path(&ent.name);
        if ent.is_dir {
            self.cwd = target;
            self.list.selected = None;
            self.list.scroll.offset = 0;
            self.refresh();
            return;
        }
        let low = ent.name.to_ascii_lowercase();
        if low.ends_with(".artapp") || low.ends_with(".elf") {
            match spawn_app(&target, "") {
                Some(pid) => self.preview = format!("Launched {} (PID={})", ent.name, pid),
                None => self.preview = format!("Failed to launch {}", target),
            }
        } else if low.ends_with(".artdrv") {
            self.preview = format!("Artan Driver package: {} (use 'drv info' or 'drv load')", ent.name);
        } else if low.ends_with(".artcut") {
            let mut buf = [0u8; 1024];
            if let Some(n) = read_file(&target, &mut buf) {
                if let Ok(txt) = core::str::from_utf8(&buf[..n]) {
                    if let Some(cut) = libartan::artcut::ArtCutRef::parse(txt) {
                        match cut.kind {
                            libartan::artcut::ArtCutKind::Folder => {
                                self.cwd = String::from(cut.target);
                                self.list.selected = None;
                                self.list.scroll.offset = 0;
                                self.refresh();
                            }
                            libartan::artcut::ArtCutKind::App => {
                                let _ = spawn_app(cut.target, cut.args);
                                self.preview = format!("Launched shortcut '{}'", cut.name);
                            }
                            libartan::artcut::ArtCutKind::File => {
                                let _ = spawn_app("/System/Apps/notepad.artapp", cut.target);
                                self.preview = format!("Opened '{}'", cut.target);
                            }
                        }
                    }
                }
            }
        } else if is_image_extension(&low) {
            let _ = spawn_app("/System/Apps/photos.artapp", &target);
            self.preview = format!("Opened {} in Artan Photos", ent.name);
        } else if is_video_extension(&low) {
            let _ = spawn_app("/System/Apps/video.artapp", &target);
            self.preview = format!("Opened {} in Artan Video Player", ent.name);
        } else if is_audio_extension(&low) {
            let _ = spawn_app("/System/Apps/media.artapp", &target);
            self.preview = format!("Opened {} in Artan Media Player", ent.name);
        } else if is_archive_extension(&low) {
            let _ = spawn_app("/System/Apps/archive.artapp", &target);
            self.preview = format!("Opened {} in Artan Archive Manager", ent.name);
        } else if is_text_extension(&low) {
            let _ = spawn_app("/System/Apps/notepad.artapp", &target);
            self.preview = format!("Opened {} in Artan Notepad", ent.name);
        } else {
            // Fallback: open UTF-8 readable files in Notepad, otherwise show binary summary.
            let mut sample = [0u8; 256];
            if let Some(n) = read_file(&target, &mut sample) {
                if core::str::from_utf8(&sample[..n]).is_ok() {
                    let _ = spawn_app("/System/Apps/notepad.artapp", &target);
                    self.preview = format!("Opened {} in Artan Notepad", ent.name);
                } else {
                    self.preview = format!("Binary file: {} ({})", ent.name, ent.size_label);
                }
            }
        }
    }

    fn layout_rects(&self) -> (Rect, [Rect; 5], Rect, Rect, Rect, Rect, Rect) {
        let tbar = Rect::new(0, CSD_HEADER_H, self.width, 44);
        let ty = tbar.y + (tbar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let tbtns = [
            Rect::new(12, ty, 50, BUTTON_HEIGHT_COMPACT),
            Rect::new(66, ty, 54, BUTTON_HEIGHT_COMPACT),
            Rect::new(124, ty, 60, BUTTON_HEIGHT_COMPACT),
            Rect::new((self.width - 100).max(320), ty, 88, BUTTON_HEIGHT_COMPACT),
            Rect::new((self.width - 156).max(264), ty, 50, BUTTON_HEIGHT_COMPACT),
        ];
        let search_w = (self.width * 22 / 100).clamp(116, 176);
        let search_r = Rect::new((tbtns[4].x - search_w - 8).max(260), ty, search_w, BUTTON_HEIGHT_COMPACT);
        let path_r = Rect::new(192, ty, (search_r.x - 200).max(70), BUTTON_HEIGHT_COMPACT);

        let body_y = tbar.bottom() + 6;
        let body_h = (self.height - body_y - 34).max(100);
        let side_w = if self.width >= 480 { 134 } else { 0 };
        let side_r = Rect::new(12, body_y, side_w, body_h);
        let list_x = if side_w > 0 { 12 + side_w + 10 } else { 12 };
        let list_r = Rect::new(list_x, body_y, (self.width - list_x - 12).max(140), body_h);
        let foot_r = Rect::new(12, self.height - 26, (self.width - 24).max(120), 20);
        (tbar, tbtns, path_r, search_r, side_r, list_r, foot_r)
    }

    fn file_meta(ent: &VfsEntry, theme: &Theme) -> (&'static str, Color, IconId) {
        if ent.is_dir {
            return ("Folder", theme.warn_amber, IconId::Folder);
        }
        let low = ent.name.to_ascii_lowercase();
        if low.ends_with(".artapp") {
            ("Artan Application", theme.accent, IconId::Package)
        } else if low.ends_with(".artdrv") {
            ("Artan Driver", Color::rgb(96, 200, 255), IconId::DeviceManager)
        } else if low.ends_with(".artcut") {
            ("Shortcut", theme.ok_green, IconId::Rocket)
        } else if is_image_extension(&low) {
            ("Image", theme.ok_green, IconId::FileImage)
        } else if is_video_extension(&low) {
            ("Video", Color::rgb(176, 130, 255), IconId::FileVideo)
        } else if is_audio_extension(&low) {
            ("Audio", Color::rgb(64, 210, 224), IconId::Audio)
        } else if is_archive_extension(&low) {
            ("Archive", Color::rgb(129, 140, 248), IconId::Package)
        } else if is_text_extension(&low) {
            ("Text Document", theme.text_primary, IconId::FileText)
        } else {
            ("Binary File", theme.text_muted, IconId::FileBinary)
        }
    }

    fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.modal.open {
            let res = self.modal.interact(self.width, self.height, &mut self.ui, ev);
            let vis = self.ui.finish(ev);
            match res {
                ModalResult::Confirmed(TAG_NEW_DIR, name) => {
                    let clean = name.trim().trim_matches('/');
                    if !clean.is_empty() {
                        let p = self.join_path(clean);
                        if create_dir(&p) {
                            let _ = sync();
                            self.refresh();
                            self.preview = format!("Created folder: {}", p);
                        }
                    }
                    return true;
                }
                ModalResult::Confirmed(TAG_DELETE, _) => {
                    if !self.pending_delete.is_empty() && remove(&self.pending_delete) {
                        let _ = sync();
                        self.list.selected = None;
                        self.refresh();
                        self.preview = format!("Deleted: {}", self.pending_delete);
                    }
                    return true;
                }
                ModalResult::Cancelled => return true,
                _ => return vis,
            }
        }

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(cmd) = picked {
                match cmd {
                    CTX_OPEN => {
                        if let Some(ent) = self.selected_entry() {
                            self.open_entry(&ent);
                        }
                    }
                    CTX_NOTEPAD => {
                        if let Some(ent) = self.selected_entry() {
                            if !ent.is_dir {
                                let p = self.join_path(&ent.name);
                                let _ = spawn_app("/System/Apps/notepad.artapp", &p);
                            }
                        }
                    }
                    CTX_COPY_PATH => {
                        if let Some(ent) = self.selected_entry() {
                            let p = self.join_path(&ent.name);
                            let _ = clipboard_set_with_mime(&p, clipboard_mime::FILE_PATHS);
                            self.preview = format!("Copied path: {}", p);
                        }
                    }
                    CTX_NEW_DIR => {
                        let title = self.loc.tr("filemanager.new_folder", "New Folder");
                        self.modal.open_prompt(TAG_NEW_DIR, &title, "Enter folder name:", "NewFolder", "Folder name...", "Create");
                    }
                    CTX_RESTORE => {
                        if let Some(ent) = self.selected_entry() {
                            if self.restore_from_trash(&ent.name) {
                                self.refresh();
                            }
                        }
                    }
                    CTX_DELETE => {
                        if let Some(ent) = self.selected_entry() {
                            self.pending_delete = self.join_path(&ent.name);
                            let (title, body, ok_lbl) = if self.in_trash() {
                                (
                                    "Delete Permanently",
                                    format!("Permanently delete '{}'?", ent.name),
                                    "Delete",
                                )
                            } else {
                                (
                                    "Move to Trash",
                                    format!("Move '{}' to Trash?", ent.name),
                                    "Move to Trash",
                                )
                            };
                            if !win.confirmDialog(TAG_DELETE, 1, title, &body, ok_lbl) {
                                self.modal.open_confirm(TAG_DELETE, title, &body, ok_lbl);
                            }
                        }
                    }
                    CTX_RUN_ADMIN => {
                        if let Some(ent) = self.selected_entry() {
                            let target = self.join_path(&ent.name);
                            self.pending_delete = target.clone();
                            let _ = win.adminAuthDialog(
                                TAG_RUN_ADMIN,
                                "Administrator Authentication",
                                "Enter Administrator password to run this application:",
                                &target,
                            );
                        }
                    }
                    _ => {}
                }
                let _ = self.ui.finish(ev);
                return true;
            }
            if consumed {
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let (tbar, tbtns, path_r, search_r, side_r, list_r, _) = self.layout_rects();
        let mut acted = false;

        let (s_dirty, _) = self.search.interact(search_r, ev);
        if s_dirty {
            let theme = libartan_ui::current_theme();
            self.sync_list_items(&theme);
            acted = true;
        }

        if self.ui.interact(ID_BTN_UP, tbtns[0], ev) {
            self.navigate_up();
            acted = true;
        }
        if self.ui.interact(ID_BTN_HOME, tbtns[1], ev) {
            self.cwd = String::from("/Artan/Users/artan");
            self.list.selected = None;
            self.grid.selected = None;
            self.list.scroll.offset = 0;
            self.refresh();
            acted = true;
        }
        if self.ui.interact(ID_BTN_REFRESH, tbtns[2], ev) {
            self.refresh();
            acted = true;
        }
        if self.in_trash() {
            if self.ui.interact(ID_BTN_EMPTY_TRASH, tbtns[3], ev) {
                if !win.confirmDialog(
                    TAG_EMPTY_TRASH,
                    1,
                    "Empty Trash",
                    "Permanently delete all items in Trash?",
                    "Empty Trash",
                ) {
                    self.modal.open_confirm(
                        TAG_EMPTY_TRASH,
                        "Empty Trash",
                        "Permanently delete all items in Trash?",
                        "Empty Trash",
                    );
                }
                acted = true;
            }
        } else if self.ui.interact(ID_BTN_NEWDIR, tbtns[3], ev) {
            let title = self.loc.tr("filemanager.new_folder", "New Folder");
            self.modal.open_prompt(TAG_NEW_DIR, &title, "Enter folder name:", "NewFolder", "Folder name...", "Create");
            acted = true;
        }
        if self.ui.interact(ID_BTN_VIEW, tbtns[4], ev) {
            self.view_grid = !self.view_grid;
            let theme = libartan_ui::current_theme();
            self.sync_list_items(&theme);
            acted = true;
        }

        // Toolbar empty space + path bar allows free-area window dragging!
        let mut tbar_ex = Vec::from(tbtns);
        tbar_ex.push(path_r);
        tbar_ex.push(search_r);
        if self.drag.interact(win, tbar, ev, &tbar_ex, true) {
            let _ = self.ui.finish(ev);
            return true;
        }

        // Places sidebar
        let mut side_btns = Vec::new();
        if side_r.w > 0 {
            let mut place_clicked = None;
            for (i, &(_, p)) in PLACES.iter().enumerate() {
                let r = Rect::new(side_r.x + 6, side_r.y + 8 + (i as i32) * 28, side_r.w - 12, 24);
                if r.bottom() > side_r.bottom() - 6 {
                    break;
                }
                side_btns.push(r);
                if self.ui.interact(ID_PLACE_BASE + i as WidgetId, r, ev) {
                    place_clicked = Some(p);
                }
            }
            if let Some(p) = place_clicked {
                self.cwd = String::from(p);
                self.list.selected = None;
                self.list.scroll.offset = 0;
                self.refresh();
                acted = true;
            } else if self.drag.interact(win, side_r, ev, &side_btns, false) {
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        // Unified Artan UI GridView (Thumbnails) or 44px ListView
        let (mx, my) = ev.coords();
        if self.view_grid {
            let (dirty_g, gact) = self.grid.interact(list_r, ev);
            if dirty_g {
                acted = true;
            }
            match gact {
                GridAction::Selected(vis_idx) => {
                    if let Some(ent) = self.visible_indices.get(vis_idx).and_then(|&i| self.entries.get(i)) {
                        self.preview = format!(
                            "{} ({}) — double-click to open",
                            self.join_path(&ent.name),
                            ent.size_label
                        );
                    }
                    acted = true;
                }
                GridAction::Activated(vis_idx) => {
                    if let Some(ent) = self.visible_indices.get(vis_idx).and_then(|&i| self.entries.get(i)).cloned() {
                        self.open_entry(&ent);
                    }
                    acted = true;
                }
                GridAction::ContextMenu(vis_idx, cx, cy) => {
                    self.grid.selected = Some(vis_idx);
                    if let Some(ent) = self.visible_indices.get(vis_idx).and_then(|&i| self.entries.get(i)).cloned() {
                        let items = if self.in_trash() {
                            vec![
                                MenuEntry::item(CTX_RESTORE, "Restore").with_icon(IconId::Reboot),
                                MenuEntry::danger(CTX_DELETE, "Delete Permanently").with_shortcut("Del"),
                            ]
                        } else {
                            let mut v = vec![
                                MenuEntry::item(CTX_OPEN, "Open").with_icon(IconId::Folder),
                                MenuEntry::item(CTX_COPY_PATH, "Copy VFS Path")
                                    .with_icon(IconId::FileText)
                                    .with_shortcut("Ctrl+C"),
                            ];
                            if !ent.is_dir {
                                let low = ent.name.to_ascii_lowercase();
                                if low.ends_with(".artapp") || low.ends_with(".elf") {
                                    v.insert(1, MenuEntry::item(CTX_RUN_ADMIN, "Run as Administrator").with_icon(IconId::ShieldAdmin));
                                } else {
                                    v.insert(1, MenuEntry::item(CTX_NOTEPAD, "Open in Notepad").with_icon(IconId::Notes));
                                }
                            }
                            v.push(MenuEntry::danger(CTX_DELETE, "Move to Trash").with_shortcut("Del"));
                            v
                        };
                        self.ctx_menu.show(cx, cy, self.width, self.height, items);
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                }
                GridAction::None => {}
            }
        } else {
        match self.list.interact(list_r, ev) {
            ListAction::Selected(vis_idx) => {
                if let Some(ent) = self.visible_indices.get(vis_idx).and_then(|&i| self.entries.get(i)).cloned() {
                    if ent.is_dir {
                        self.open_entry(&ent);
                    } else {
                        self.preview = format!(
                            "{} ({}) — double-click to open",
                            self.join_path(&ent.name),
                            ent.size_label
                        );
                    }
                }
                acted = true;
            }
            ListAction::Activated(vis_idx) => {
                if let Some(ent) = self.visible_indices.get(vis_idx).and_then(|&i| self.entries.get(i)).cloned() {
                    self.open_entry(&ent);
                }
                acted = true;
            }
            ListAction::RightClicked(vis_idx) => {
                self.list.selected = Some(vis_idx);
                let items = if self.in_trash() {
                    vec![
                        MenuEntry::item(CTX_RESTORE, "Restore").with_icon(IconId::Reboot),
                        MenuEntry::danger(CTX_DELETE, "Delete Permanently").with_shortcut("Del"),
                    ]
                } else {
                    let mut v = vec![
                        MenuEntry::item(CTX_OPEN, "Open").with_icon(IconId::Folder),
                        MenuEntry::item(CTX_COPY_PATH, "Copy VFS Path")
                            .with_icon(IconId::FileText)
                            .with_shortcut("Ctrl+C"),
                        MenuEntry::item(CTX_NEW_DIR, "New Folder").with_icon(IconId::Folder),
                    ];
                    if let Some(ent) = self.visible_indices.get(vis_idx).and_then(|&i| self.entries.get(i)) {
                        if !ent.is_dir {
                            let low = ent.name.to_ascii_lowercase();
                            if low.ends_with(".artapp") || low.ends_with(".elf") {
                                v.insert(
                                    1,
                                    MenuEntry::item(CTX_RUN_ADMIN, "Run as Administrator")
                                        .with_icon(IconId::ShieldAdmin),
                                );
                            } else {
                                v.insert(
                                    1,
                                    MenuEntry::item(CTX_NOTEPAD, "Open in Notepad")
                                        .with_icon(IconId::Notes),
                                );
                            }
                        }
                    }
                    v.push(
                        MenuEntry::danger(CTX_DELETE, "Move to Trash").with_shortcut("Del"),
                    );
                    v
                };
                self.ctx_menu.show(mx, my, self.width, self.height, items);
                let _ = self.ui.finish(ev);
                return true;
            }
            ListAction::Redraw => acted = true,
            ListAction::None => {
                // Right-click on empty file list space
                if let PointerEvent::Down { x, y, button: 2 } = ev {
                    if list_r.contains(x, y) && !self.ctx_menu.open {
                        self.ctx_menu.show(
                            x,
                            y,
                            self.width,
                            self.height,
                            vec![
                                MenuEntry::item(CTX_NEW_DIR, "New Folder")
                                    .with_icon(IconId::Folder),
                                MenuEntry::item(CTX_COPY_PATH, "Copy Folder Path")
                                    .with_icon(IconId::FileText),
                            ],
                        );
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                }
            }
        }
        }

        win.setCursor(if self.ui.hovered.is_some() || self.list.hovered_row.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });
        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for FileManagerWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        win.setTitle(&self.loc.tr("filemanager.title", "File Manager"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.list.empty_text = self.loc.tr("filemanager.empty_dir", "This folder is empty.");
        win.setTitle(&self.loc.tr("filemanager.title", "File Manager"));
    }

    fn onThemeChanged(&mut self, _win: &mut ArtanWindow) {
        let theme = libartan_ui::current_theme();
        self.sync_list_items(&theme);
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, left_held: bool) -> bool {
        if left_held && !self.modal.open && !self.ctx_menu.open {
            if let Some((path, sx, sy)) = self.drag_candidate.clone() {
                if (x - sx).abs() + (y - sy).abs() >= 10 {
                    self.drag_candidate = None;
                    let _ = win.beginDrag(&path, clipboard_mime::FILE_PATHS);
                    self.preview = format!("Dragging: {}", path);
                    return true;
                }
            }
        } else {
            self.drag_candidate = None;
        }
        self.dispatch_pointer(win, PointerEvent::Move { x, y })
    }

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        _value: &str,
    ) -> bool {
        if !accepted {
            return false;
        }
        if tag == TAG_EMPTY_TRASH {
            self.empty_trash();
            self.refresh();
            return true;
        }
        if self.pending_delete.is_empty() {
            return false;
        }
        if tag == TAG_DELETE {
            let target = core::mem::take(&mut self.pending_delete);
            if self.delete_or_trash(&target) {
                self.list.selected = None;
                self.grid.selected = None;
                self.refresh();
            }
            return true;
        }
        if tag == TAG_RUN_ADMIN {
            let target = core::mem::take(&mut self.pending_delete);
            let _ = spawn_app(&target, "");
            self.preview = format!("Launched elevated: {}", target);
            return true;
        }
        false
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        if button == 1 && !self.modal.open && !self.ctx_menu.open && !self.view_grid {
            let (_, _, _, _, _, list_r, _) = self.layout_rects();
            if let Some(vis) = self.list.item_at(list_r, x, y) {
                if let Some(ent) = self.visible_indices.get(vis).and_then(|&i| self.entries.get(i)) {
                    let full = self.join_path(&ent.name);
                    self.drag_candidate = Some((full, x, y));
                }
            }
        }
        self.dispatch_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.drag_candidate = None;
        self.dispatch_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        if self.modal.open || self.ctx_menu.open {
            return false;
        }
        let (_, _, _, _, _, list_r, _) = self.layout_rects();
        if self.view_grid {
            self.grid.scroll_wheel(list_r, delta_y)
        } else {
            self.list.on_scroll(list_r, delta_y)
        }
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            match res {
                ModalResult::Confirmed(TAG_NEW_DIR, name) => {
                    let clean = name.trim().trim_matches('/');
                    if !clean.is_empty() {
                        let p = self.join_path(clean);
                        if create_dir(&p) {
                            let _ = sync();
                            self.refresh();
                            self.preview = format!("Created folder: {}", p);
                        }
                    }
                    return true;
                }
                ModalResult::Confirmed(TAG_DELETE, _) => {
                    let target = core::mem::take(&mut self.pending_delete);
                    if !target.is_empty() && self.delete_or_trash(&target) {
                        self.list.selected = None;
                        self.grid.selected = None;
                        self.refresh();
                    }
                    return true;
                }
                ModalResult::Confirmed(TAG_EMPTY_TRASH, _) => {
                    self.empty_trash();
                    self.refresh();
                    return true;
                }
                ModalResult::Cancelled => return true,
                _ => return dirty,
            }
        }
        let (_, _, _, search_r, _, list_r, _) = self.layout_rects();
        if self.search.focused {
            match self.search.handle_key_ex(Some(search_r), ch) {
                WidgetEvent::TextChanged => {
                    let theme = libartan_ui::current_theme();
                    self.sync_list_items(&theme);
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }
        match ch {
            keys::ENTER => {
                if let Some(ent) = self.selected_entry() {
                    self.open_entry(&ent);
                    return true;
                }
                false
            }
            keys::BACKSPACE => {
                self.navigate_up();
                true
            }
            keys::UP | keys::DOWN | keys::HOME | keys::END => {
                matches!(self.list.handle_key(list_r, ch), WidgetEvent::Selected(_))
            }
            keys::CTRL_C => {
                if let Some(ent) = self.selected_entry() {
                    let path = self.join_path(&ent.name);
                    let _ = clipboard_set_with_mime(&path, clipboard_mime::FILE_PATHS);
                    self.preview = format!("Copied path: {}", path);
                    return true;
                }
                false
            }
            keys::CTRL_V => {
                let (clip, mime) = clipboard_get_with_mime();
                let src = clip.lines().next().unwrap_or("").trim();
                if mime == clipboard_mime::FILE_PATHS && src.starts_with('/') {
                    let mut buf = vec![0u8; 512 * 1024];
                    if let Some(n) = read_file(src, &mut buf) {
                        let base = src.rsplit('/').next().unwrap_or("pasted.bin");
                        let dst = self.join_path(base);
                        let dst_final = if dst == src { self.join_path(&format!("copy_{}", base)) } else { dst };
                        if write_file(&dst_final, &buf[..n]).is_some() {
                            let _ = sync();
                            self.refresh();
                            self.preview = format!("Pasted -> {} ({} B)", dst_final, n);
                            return true;
                        }
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn onSaveState(&mut self) {
        self.settings.set("cwd", &self.cwd);
        let _ = self.settings.save();
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("filemanager.title", "File Manager");
        let badge = format!("{} items", self.visible_indices.len());
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        let (tbar, tbtns, path_r, search_r, side_r, list_r, foot_r) = self.layout_rects();
        let l_up = self.loc.tr("filemanager.up_btn", "Up");
        let l_home = self.loc.tr("filemanager.home_btn", "Home");
        let l_ref = self.loc.tr("filemanager.refresh_btn", "Refresh");
        draw_button(canvas, theme, &self.ui, ID_BTN_UP, tbtns[0], &l_up, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_BTN_HOME, tbtns[1], &l_home, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_BTN_REFRESH, tbtns[2], &l_ref, ButtonVariant::Subtle, 1);
        if self.in_trash() {
            draw_button(canvas, theme, &self.ui, ID_BTN_EMPTY_TRASH, tbtns[3], "Empty Trash", ButtonVariant::Danger, 1);
        } else {
            let l_new = self.loc.tr("filemanager.new_folder", "New Folder");
            draw_button(canvas, theme, &self.ui, ID_BTN_NEWDIR, tbtns[3], &l_new, ButtonVariant::Primary, 1);
        }
        draw_button(
            canvas,
            theme,
            &self.ui,
            ID_BTN_VIEW,
            tbtns[4],
            if self.view_grid { "List" } else { "Grid" },
            ButtonVariant::Standard,
            1,
        );
        self.search.draw(canvas, theme, search_r);

        canvas.fill_rounded_rect(
            path_r,
            8,
            if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(152)
            } else {
                theme.bg.with_alpha(106)
            },
        );
        canvas.stroke_rounded_rect(
            path_r,
            8,
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 26)
            },
        );
        canvas.draw_text(path_r.x + 10, path_r.y + (path_r.h - 16) / 2, &self.cwd, theme.accent, path_r.w - 20);
        draw_divider(canvas, theme, 8, tbar.bottom() - 1, self.width - 16);

        if side_r.w > 0 {
            draw_card(canvas, theme, side_r, 10);
            for (i, &(lbl, p)) in PLACES.iter().enumerate() {
                let r = Rect::new(side_r.x + 6, side_r.y + 8 + (i as i32) * 28, side_r.w - 12, 24);
                if r.bottom() > side_r.bottom() - 6 {
                    break;
                }
                let active = self.cwd == p;
                let hov = self.ui.is_hovered(ID_PLACE_BASE + i as WidgetId);
                if active {
                    canvas.fill_rounded_rect(r, 7, theme.accent.with_alpha(52));
                } else if hov {
                    canvas.fill_rounded_rect(r, 7, theme.surface_alt.with_alpha(150));
                }
                canvas.draw_text(
                    r.x + 8,
                    r.y + 4,
                    lbl,
                    if active { theme.accent } else { theme.text_primary },
                    r.w - 14,
                );
            }
        }

        // Unified Artan UI GridView (thumbnails) or 44px ListView for directory entries
        if self.view_grid {
            self.grid.draw(canvas, theme, list_r);
        } else {
            self.list.draw(canvas, theme, list_r, true);
        }

        draw_label(canvas, theme, foot_r, &self.preview, TextTone::Muted, TextAlign::Left);
        self.ctx_menu.draw(canvas, theme);
        self.modal.draw(canvas, theme, &self.ui);
    }
}

fn run(args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.filemanager",
            title: "File Manager",
            width: 720,
            height: 520,
            min_width: 500,
            min_height: 360,
        },
        FileManagerWindow::new(args),
    )
}
