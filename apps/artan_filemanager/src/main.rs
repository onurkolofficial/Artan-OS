//! # Artan File Manager (`filemanager.artapp` — Multi-Tab CSD + Sortable Details Table + Grid View)
//!
//! Modern Client-Side Decorated (`HIDE_TITLEBAR`) file browser built on the unified Artan UI kit:
//! - Multi-tab CSD header (`Home ×` + `+`, `Ctrl+T` / `Ctrl+W`, native drag & window controls)
//! - History navigation toolbar (`<` Back, `>` Forward, `^` Up, `↻` Refresh), rounded Path Bar,
//!   `Search files... (Ctrl+F)` filter, Details Table / Grid view toggles, and New Folder / Empty Trash
//! - Left sidebar with `PLACES` (`Home`, `Desktop`, `Documents`, `Downloads`, `Music`, `Pictures`,
//!   `Videos`, `Trash`) and `DRIVES` (`System Drive` + mounted `/Volumes/*`)
//! - Sortable 4-column Details Table (`Name | Type | Modified Date | Size`) + Thumbnail Grid View
//! - Windows-style Inline Rename (`F2`), unified Copy/Cut/Paste (`Ctrl+C/X/V`), Drag-and-Drop,
//!   right-click Context Menus, Trash & Restore, and MIME File Type Association launching.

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
    clipboard_clear_if_cut, clipboard_get_files, clipboard_mime, clipboard_set_files, create_dir,
    cursor_kind, exec_shell, file_op_status, fop_kind, image_decode, is_archive_extension,
    is_audio_extension, is_image_extension, is_text_extension, is_video_extension,
    list_dir_entries, move_tree, path_exists, read_file, read_file_vec, remove, rename_path,
    shell_cmd, spawn_app, stat_path, submit_file_op, sync, sys_config, uptime_ms, write_file,
    VfsEntry,
};
use libartan_ui::{
    draw_button, draw_icon, draw_label, draw_outline_icon, draw_sidebar_item_styled,
    draw_sidebar_panel_styled, draw_sidebar_section_styled, keys, AppHandler, ArtanApp,
    ArtanWindow, Breadcrumb, BreadcrumbAction, BreadcrumbItem, ButtonVariant, Canvas, Color,
    ContextMenuState, CsdState, DragRegionState, GridAction, GridItem, GridView, IconId, MenuEntry,
    ModalDialog, ModalResult, PointerEvent, Rect, ScrollState, SidebarStyle, SortDirection,
    TableAction,
    TableColSpec, TableRowData, TableView, TextAlign, TextInput, TextTone, Theme, Tooltip, UiState,
    WidgetEvent, WidgetId, WindowConfig, CSD_HEADER_H,
};

libartan::entry_point!(run);

const ID_BTN_BACK: WidgetId = 10;
const ID_BTN_FWD: WidgetId = 11;
const ID_BTN_UP: WidgetId = 12;
const ID_BTN_REFRESH: WidgetId = 13;
const ID_BTN_TABLE_VIEW: WidgetId = 14;
const ID_BTN_GRID_VIEW: WidgetId = 15;
const ID_BTN_MORE_MENU: WidgetId = 16;
const ID_BTN_EMPTY_TRASH: WidgetId = 17;
const ID_TAB_NEW: WidgetId = 20;
const ID_TAB_BASE: WidgetId = 30;
const ID_TAB_CLOSE_BASE: WidgetId = 50;
const ID_PLACE_BASE: WidgetId = 70;
const ID_DRIVE_BASE: WidgetId = 90;
const ID_SYSTEM_BASE: WidgetId = 110;

const CTX_OPEN: u32 = 1;
const CTX_NOTEPAD: u32 = 2;
const CTX_NEW_DIR: u32 = 4;
const CTX_DELETE: u32 = 5;
const CTX_RUN_ADMIN: u32 = 6;
const CTX_RESTORE: u32 = 7;
const CTX_CUT: u32 = 8;
const CTX_COPY: u32 = 9;
const CTX_PASTE: u32 = 10;
const CTX_RENAME: u32 = 11;
const CTX_REFRESH: u32 = 12;
const CTX_NEW_TEXT: u32 = 13;
const CTX_OPEN_TERMINAL: u32 = 14;
const CTX_SORT_NAME: u32 = 15;
const CTX_SORT_TYPE: u32 = 16;
const CTX_SORT_MOD: u32 = 17;
const CTX_SORT_SIZE: u32 = 18;
const CTX_TOGGLE_HIDDEN: u32 = 19;
const CTX_EMPTY_TRASH: u32 = 20;
const CTX_EJECT_DRIVE: u32 = 21;
const CTX_PROPERTIES: u32 = 22;

const TAG_NEW_DIR: u32 = 1;
const TAG_DELETE: u32 = 2;
const TAG_RUN_ADMIN: u32 = 3;
const TAG_EMPTY_TRASH: u32 = 4;
const TAG_PROPERTIES: u32 = 5;

const MAX_TABS: usize = 6;
const TOOLBAR_H: i32 = 44;
const SIDEBAR_W: i32 = 176;
const FOOTER_H: i32 = 28;

struct InternalDrag {
    paths: Vec<String>,
    label: String,
    start_x: i32,
    start_y: i32,
    cur_x: i32,
    cur_y: i32,
    active: bool,
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

fn normalized_rect(x0: i32, y0: i32, x1: i32, y1: i32) -> Rect {
    Rect::new(x0.min(x1), y0.min(y1), (x0 - x1).abs(), (y0 - y1).abs())
}

fn is_same_or_descendant(src: &str, target_dir: &str) -> bool {
    let s = src.trim_end_matches('/');
    let t = target_dir.trim_end_matches('/');
    if s.is_empty() || t.is_empty() {
        return false;
    }
    if t.eq_ignore_ascii_case(s) {
        return true;
    }
    if t.len() > s.len() && t.as_bytes().get(s.len()) == Some(&b'/') {
        return t[..s.len()].eq_ignore_ascii_case(s);
    }
    false
}

fn parent_dir_of(path: &str) -> &str {
    let clean = path.trim_end_matches('/');
    match clean.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &clean[..i],
    }
}

fn is_hidden_system_volume(name: &str) -> bool {
    name.eq_ignore_ascii_case("ARTAN_EFI")
        || name.eq_ignore_ascii_case("EFI")
        || name.eq_ignore_ascii_case("ESP")
        || name.eq_ignore_ascii_case("EFI_SYSTEM")
}

#[derive(Clone)]
struct FmTab {
    cwd: String,
    back_stack: Vec<String>,
    fwd_stack: Vec<String>,
    selected: Option<usize>,
    scroll_offset: i32,
}

impl FmTab {
    fn new(cwd: String) -> Self {
        Self {
            cwd,
            back_stack: Vec::new(),
            fwd_stack: Vec::new(),
            selected: None,
            scroll_offset: 0,
        }
    }
}

#[derive(Clone)]
struct FileRow {
    entry: VfsEntry,
    type_label: String,
    mtime_str: String,
    mtime_key: u64,
    raw_size: u64,
    size_str: String,
    icon: IconId,
    is_cut: bool,
}

struct InlineRenameState {
    vis_idx: usize,
    orig_name: String,
    input: TextInput,
}

struct SidebarPlace {
    label: String,
    path: String,
    icon: IconId,
}

fn active_user_home() -> String {
    let raw = sys_config();
    for line in raw.lines() {
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == "user" {
                let u = v.trim();
                if !u.is_empty() {
                    return format!("/Artan/Users/{}", u);
                }
            }
        }
    }
    String::from("/Artan/Users/artan")
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{} B", bytes)
    } else if bytes < 1024 * 1024 {
        let kb10 = (bytes * 10) / 1024;
        if kb10 % 10 == 0 {
            format!("{} KB", kb10 / 10)
        } else {
            format!("{}.{} KB", kb10 / 10, kb10 % 10)
        }
    } else {
        let mb10 = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MB", mb10 / 10, mb10 % 10)
    }
}

fn parse_size_fallback(label: &str) -> u64 {
    let s = label.trim();
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    let n = digits.parse::<u64>().unwrap_or(0);
    if s.ends_with("MB") || s.ends_with("MiB") {
        n.saturating_mul(1024 * 1024)
    } else if s.ends_with("KB") || s.ends_with("KiB") {
        n.saturating_mul(1024)
    } else {
        n
    }
}

struct FileManagerWindow {
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    home_dir: String,
    trash_dir: String,
    tabs: Vec<FmTab>,
    active_tab: usize,
    rows: Vec<FileRow>,
    visible_indices: Vec<usize>,
    table: TableView,
    grid: GridView,
    grid_marquee: Option<(i32, i32, i32, i32)>,
    view_grid: bool,
    show_hidden: bool,
    breadcrumb: Breadcrumb,
    tooltip: Tooltip,
    search: TextInput,
    thumb_cache: Vec<(String, u32, u32, Vec<u32>)>,
    drives: Vec<SidebarPlace>,
    sidebar_scroll: ScrollState,
    ctx_menu: ContextMenuState,
    modal: ModalDialog,
    loc: LocaleCatalog,
    settings: AppSettings,
    internal_drag: Option<InternalDrag>,
    sidebar_drop_path: Option<(String, String)>,
    inline_rename: Option<InlineRenameState>,
    pending_deletes: Vec<String>,
    pending_admin_target: String,
    dnd_refresh_at_ms: Option<u64>,
    dnd_refresh_second_ms: Option<u64>,
    last_drive_poll_ms: u64,
    last_fop_poll_ms: u64,
    last_fop_gen: u64,
    had_active_fop: bool,
    ctx_drive_path: Option<String>,
    status_note: String,
    width: i32,
    height: i32,
}

impl FileManagerWindow {
    fn new(initial_arg: &str) -> Self {
        let settings = AppSettings::load("artan.filemanager");
        let home_dir = active_user_home();
        let trash_dir = format!("{}/.Trash", home_dir);
        let arg_clean = initial_arg.trim();
        let start = if arg_clean.starts_with('/') {
            String::from(arg_clean)
        } else {
            settings.get("cwd").unwrap_or(&home_dir).into()
        };
        let loc = LocaleCatalog::for_current_app("artan.filemanager");
        let empty = loc.tr("filemanager.empty_dir", "This folder is empty.");
        let ph = loc.tr("filemanager.search_placeholder", "Search files... (Ctrl+F)");
        let mut search = TextInput::new(&ph).with_max_len(48);
        search.leading_icon = Some("search");
        search.show_clear_btn = true;

        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            home_dir,
            trash_dir,
            tabs: vec![FmTab::new(start)],
            active_tab: 0,
            rows: Vec::new(),
            visible_indices: Vec::new(),
            table: TableView::new()
                .with_multi_select(true)
                .with_empty_text(empty.clone()),
            grid: GridView::new().with_cell_size(128, 102, 10).with_empty_text(empty),
            grid_marquee: None,
            view_grid: false,
            show_hidden: false,
            breadcrumb: Breadcrumb::new().with_editable(true),
            tooltip: Tooltip::new(),
            search,
            thumb_cache: Vec::new(),
            drives: Vec::new(),
            sidebar_scroll: ScrollState::new(),
            ctx_menu: ContextMenuState::new(),
            modal: ModalDialog::new(),
            loc,
            settings,
            internal_drag: None,
            sidebar_drop_path: None,
            inline_rename: None,
            pending_deletes: Vec::new(),
            pending_admin_target: String::new(),
            dnd_refresh_at_ms: None,
            dnd_refresh_second_ms: None,
            last_drive_poll_ms: uptime_ms(),
            last_fop_poll_ms: uptime_ms(),
            last_fop_gen: file_op_status().map(|s| s.1).unwrap_or(0),
            had_active_fop: false,
            ctx_drive_path: None,
            status_note: String::new(),
            width: 940,
            height: 580,
        };
        let _ = create_dir(&s.trash_dir);
        s.refresh_drives();
        s.refresh();
        s
    }

    #[inline]
    fn cwd(&self) -> &str {
        self.tabs
            .get(self.active_tab)
            .map(|t| t.cwd.as_str())
            .unwrap_or("/")
    }

    #[inline]
    fn in_trash(&self) -> bool {
        self.cwd().trim_end_matches('/') == self.trash_dir
    }

    fn places(&self) -> Vec<SidebarPlace> {
        vec![
            SidebarPlace {
                label: self.loc.tr("filemanager.place.home", "Home"),
                path: self.home_dir.clone(),
                icon: IconId::Home,
            },
            SidebarPlace {
                label: self.loc.tr("filemanager.place.desktop", "Desktop"),
                path: format!("{}/Desktop", self.home_dir),
                icon: IconId::Display,
            },
            SidebarPlace {
                label: self.loc.tr("filemanager.place.documents", "Documents"),
                path: format!("{}/Documents", self.home_dir),
                icon: IconId::FileDoc,
            },
            SidebarPlace {
                label: self.loc.tr("filemanager.place.downloads", "Downloads"),
                path: format!("{}/Downloads", self.home_dir),
                icon: IconId::Download,
            },
            SidebarPlace {
                label: self.loc.tr("filemanager.place.music", "Music"),
                path: format!("{}/Music", self.home_dir),
                icon: IconId::Audio,
            },
            SidebarPlace {
                label: self.loc.tr("filemanager.place.pictures", "Pictures"),
                path: format!("{}/Pictures", self.home_dir),
                icon: IconId::FileImage,
            },
            SidebarPlace {
                label: self.loc.tr("filemanager.place.videos", "Videos"),
                path: format!("{}/Videos", self.home_dir),
                icon: IconId::FileVideo,
            },
            SidebarPlace {
                label: self.loc.tr("filemanager.place.trash", "Trash"),
                path: self.trash_dir.clone(),
                icon: IconId::Trash,
            },
        ]
    }

    fn system_places(&self) -> Vec<SidebarPlace> {
        vec![SidebarPlace {
            label: self.loc.tr("filemanager.drive.apps", "System Apps"),
            path: String::from("/System/Apps"),
            icon: IconId::Package,
        }]
    }

    fn sidebar_content_height(&self) -> i32 {
        let places_n = self.places().len() as i32;
        let drives_n = self.drives.len() as i32;
        let sys_n = self.system_places().len() as i32;
        30 + places_n * 34 + 32 + drives_n * 34 + 32 + sys_n * 34 + 8
    }

    #[inline]
    fn sidebar_scrollbar_track(side: Rect) -> Rect {
        Rect::new(side.right() - 8, side.y + 4, 5, (side.h - 8).max(16))
    }

    fn refresh_drives(&mut self) {
        self.drives.clear();
        self.drives.push(SidebarPlace {
            label: self.loc.tr("filemanager.drive.system", "System Drive"),
            path: String::from("/"),
            icon: IconId::Disk,
        });
        for ent in list_dir_entries("/Volumes") {
            if ent.is_dir && !is_hidden_system_volume(&ent.name) {
                self.drives.push(SidebarPlace {
                    label: ent.name.clone(),
                    path: format!("/Volumes/{}", ent.name),
                    icon: IconId::Disk,
                });
            }
        }
    }

    fn tab_display_name(&self, path: &str) -> String {
        let clean = path.trim_end_matches('/');
        if clean.is_empty() {
            return self.loc.tr("filemanager.drive.system", "System Drive");
        }
        if clean == self.home_dir {
            return self.loc.tr("filemanager.place.home", "Home");
        }
        if clean == self.trash_dir {
            return self.loc.tr("filemanager.place.trash", "Trash");
        }
        String::from(clean.rsplit('/').next().unwrap_or(clean))
    }

    fn friendly_path(&self) -> String {
        let clean = self.cwd().trim_end_matches('/');
        if clean == self.home_dir {
            self.loc.tr("filemanager.place.home", "Home")
        } else if clean == self.trash_dir {
            self.loc.tr("filemanager.place.trash", "Trash")
        } else if let Some(rel) = clean.strip_prefix(&self.home_dir) {
            if rel.starts_with('/') {
                format!("{}{}", self.loc.tr("filemanager.place.home", "Home"), rel)
            } else {
                String::from(self.cwd())
            }
        } else if clean.is_empty() {
            String::from("/")
        } else {
            String::from(clean)
        }
    }

    fn save_active_tab_view(&mut self) {
        if let Some(t) = self.tabs.get_mut(self.active_tab) {
            t.scroll_offset = self.table.scroll.offset;
        }
    }

    fn navigate_to(&mut self, dest: String, push_history: bool) {
        let cur = String::from(self.cwd());
        if cur == dest {
            self.refresh();
            return;
        }
        self.inline_rename = None;
        self.grid_marquee = None;
        self.table.cancel_marquee();
        self.search.clear();
        if let Some(t) = self.tabs.get_mut(self.active_tab) {
            if push_history {
                t.back_stack.push(cur);
                if t.back_stack.len() > 32 {
                    t.back_stack.remove(0);
                }
                t.fwd_stack.clear();
            }
            t.cwd = dest;
            t.selected = None;
            t.scroll_offset = 0;
        }
        self.table.scroll.offset = 0;
        self.table.clear_selection();
        self.grid.selected = None;
        self.grid.multi_selected.clear();
        self.refresh();
    }

    fn navigate_back(&mut self) {
        let prev = self
            .tabs
            .get_mut(self.active_tab)
            .and_then(|t| t.back_stack.pop());
        if let Some(prev_path) = prev {
            let cur = String::from(self.cwd());
            if let Some(t) = self.tabs.get_mut(self.active_tab) {
                t.fwd_stack.push(cur);
                t.cwd = prev_path;
                t.selected = None;
                t.scroll_offset = 0;
            }
            self.inline_rename = None;
            self.grid_marquee = None;
            self.table.scroll.offset = 0;
            self.table.clear_selection();
            self.grid.selected = None;
            self.grid.multi_selected.clear();
            self.refresh();
        }
    }

    fn navigate_forward(&mut self) {
        let next = self
            .tabs
            .get_mut(self.active_tab)
            .and_then(|t| t.fwd_stack.pop());
        if let Some(next_path) = next {
            let cur = String::from(self.cwd());
            if let Some(t) = self.tabs.get_mut(self.active_tab) {
                t.back_stack.push(cur);
                t.cwd = next_path;
                t.selected = None;
                t.scroll_offset = 0;
            }
            self.inline_rename = None;
            self.grid_marquee = None;
            self.table.scroll.offset = 0;
            self.table.clear_selection();
            self.grid.selected = None;
            self.grid.multi_selected.clear();
            self.refresh();
        }
    }

    fn navigate_up(&mut self) {
        let cur = String::from(self.cwd());
        if cur == "/" {
            return;
        }
        let t = cur.trim_end_matches('/');
        let parent = match t.rfind('/') {
            Some(0) | None => String::from("/"),
            Some(i) => String::from(&t[..i]),
        };
        self.navigate_to(parent, true);
    }

    fn open_new_tab(&mut self, dir: String) {
        if self.tabs.len() >= MAX_TABS {
            return;
        }
        self.save_active_tab_view();
        self.inline_rename = None;
        self.grid_marquee = None;
        self.tabs.push(FmTab::new(dir));
        self.active_tab = self.tabs.len() - 1;
        self.table.scroll.offset = 0;
        self.table.clear_selection();
        self.grid.selected = None;
        self.grid.multi_selected.clear();
        self.refresh();
    }

    fn switch_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() || idx == self.active_tab {
            return;
        }
        self.save_active_tab_view();
        self.inline_rename = None;
        self.grid_marquee = None;
        self.active_tab = idx;
        self.table.scroll.offset = self.tabs[idx].scroll_offset;
        self.table.clear_selection();
        if let Some(s) = self.tabs[idx].selected {
            self.table.selected = Some(s);
            self.table.multi_selected.push(s);
        }
        self.grid.selected = self.tabs[idx].selected;
        self.grid.multi_selected = self.table.multi_selected.clone();
        self.refresh();
    }

    fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        self.inline_rename = None;
        self.grid_marquee = None;
        self.tabs.remove(idx);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if idx < self.active_tab {
            self.active_tab -= 1;
        }
        self.table.scroll.offset = self.tabs[self.active_tab].scroll_offset;
        self.table.clear_selection();
        if let Some(s) = self.tabs[self.active_tab].selected {
            self.table.selected = Some(s);
            self.table.multi_selected.push(s);
        }
        self.grid.selected = self.tabs[self.active_tab].selected;
        self.grid.multi_selected = self.table.multi_selected.clone();
        self.refresh();
    }

    fn join_path(&self, name: &str) -> String {
        let cur = self.cwd();
        if cur == "/" {
            format!("/{}", name)
        } else {
            format!("{}/{}", cur.trim_end_matches('/'), name)
        }
    }

    fn file_meta(&self, ent: &VfsEntry) -> (String, IconId) {
        if ent.is_dir {
            return (self.loc.tr("filemanager.type.folder", "Folder"), IconId::Folder);
        }
        let low = ent.name.to_ascii_lowercase();
        if low.ends_with(".artapp") {
            (self.loc.tr("filemanager.type.app", "Application"), IconId::Package)
        } else if low.ends_with(".artdrv") {
            (self.loc.tr("filemanager.type.driver", "System Driver"), IconId::DeviceManager)
        } else if low.ends_with(".artcut") {
            (self.loc.tr("filemanager.type.shortcut", "Shortcut"), IconId::Rocket)
        } else if is_image_extension(&low) {
            (self.loc.tr("filemanager.type.image", "Image"), IconId::FileImage)
        } else if is_video_extension(&low) {
            (self.loc.tr("filemanager.type.video", "Video"), IconId::FileVideo)
        } else if is_audio_extension(&low) {
            (self.loc.tr("filemanager.type.audio", "Audio"), IconId::Audio)
        } else if is_archive_extension(&low) {
            (self.loc.tr("filemanager.type.archive", "Archive"), IconId::Package)
        } else if is_text_extension(&low) {
            (self.loc.tr("filemanager.type.document", "Text Document"), IconId::FileText)
        } else {
            (self.loc.tr("filemanager.type.file", "File"), IconId::FileBinary)
        }
    }

    fn refresh(&mut self) {
        self.thumb_cache.clear();
        let cur = String::from(self.cwd());
        let raw_entries = list_dir_entries(&cur);
        let in_trash = self.in_trash();
        let in_volumes = cur.trim_end_matches('/').eq_ignore_ascii_case("/Volumes");
        let cut_paths: Vec<String> = match clipboard_get_files() {
            Some((paths, true)) => paths,
            _ => Vec::new(),
        };

        self.rows.clear();
        for ent in raw_entries {
            if in_trash && ent.name.ends_with(".trashinfo") {
                continue;
            }
            if !in_trash && !self.show_hidden && ent.name.starts_with('.') {
                continue;
            }
            if in_volumes && !self.show_hidden && is_hidden_system_volume(&ent.name) {
                continue;
            }
            let full = self.join_path(&ent.name);
            let st = stat_path(&full);
            let raw_size = if ent.is_dir {
                0
            } else {
                st.map(|s| s.size)
                    .unwrap_or_else(|| parse_size_fallback(&ent.size_label))
            };
            let size_str = if ent.is_dir {
                String::from("—")
            } else {
                format_bytes(raw_size)
            };
            let (mtime_str, mtime_key) = match st.and_then(|s| s.mtime) {
                Some((yr, mo, da, hr, mi)) => (
                    format!("{:02}.{:02}.{:04} {:02}:{:02}", da, mo, yr, hr, mi),
                    ((yr as u64) << 32)
                        | ((mo as u64) << 24)
                        | ((da as u64) << 16)
                        | ((hr as u64) << 8)
                        | (mi as u64),
                ),
                None => (String::from("—"), 0),
            };
            let (type_label, icon) = self.file_meta(&ent);
            let is_cut = cut_paths.iter().any(|p| p.eq_ignore_ascii_case(&full));
            self.rows.push(FileRow {
                entry: ent,
                type_label,
                mtime_str,
                mtime_key,
                raw_size,
                size_str,
                icon,
                is_cut,
            });
        }
        self.sort_and_filter();
        self.sync_breadcrumb();
    }

    fn sort_and_filter(&mut self) {
        let asc = self.table.sort_dir == SortDirection::Ascending;
        let col = self.table.sort_col.unwrap_or(0);
        self.rows.sort_by(|a, b| {
            // Keep directories grouped cleanly on top
            match (a.entry.is_dir, b.entry.is_dir) {
                (true, false) => return core::cmp::Ordering::Less,
                (false, true) => return core::cmp::Ordering::Greater,
                _ => {}
            }
            let ord = match col {
                1 => a
                    .type_label
                    .to_ascii_lowercase()
                    .cmp(&b.type_label.to_ascii_lowercase())
                    .then_with(|| {
                        a.entry
                            .name
                            .to_ascii_lowercase()
                            .cmp(&b.entry.name.to_ascii_lowercase())
                    }),
                2 => a
                    .mtime_key
                    .cmp(&b.mtime_key)
                    .then_with(|| a.entry.name.cmp(&b.entry.name)),
                3 => a
                    .raw_size
                    .cmp(&b.raw_size)
                    .then_with(|| a.entry.name.cmp(&b.entry.name)),
                _ => a
                    .entry
                    .name
                    .to_ascii_lowercase()
                    .cmp(&b.entry.name.to_ascii_lowercase()),
            };
            if asc { ord } else { ord.reverse() }
        });

        let q = self.search.text.trim().to_ascii_lowercase();
        let cut_paths: Vec<String> = match clipboard_get_files() {
            Some((paths, true)) => paths,
            _ => Vec::new(),
        };
        let cur = String::from(self.cwd());
        self.visible_indices.clear();
        for (i, row) in self.rows.iter_mut().enumerate() {
            let full = if cur == "/" {
                format!("/{}", row.entry.name)
            } else {
                format!("{}/{}", cur.trim_end_matches('/'), row.entry.name)
            };
            row.is_cut = cut_paths.iter().any(|p| p.eq_ignore_ascii_case(&full));
            if q.is_empty() || row.entry.name.to_ascii_lowercase().contains(&q) {
                self.visible_indices.push(i);
            }
        }
        if let Some(sel) = self.selected_vis_idx() {
            if sel >= self.visible_indices.len() {
                self.set_selected_vis_idx(None);
            }
        }
        self.rebuild_table_rows();
        if self.view_grid {
            self.rebuild_grid_items();
        }
    }

    fn rebuild_table_rows(&mut self) {
        let mut trows = Vec::with_capacity(self.visible_indices.len());
        for &orig in &self.visible_indices {
            let r = &self.rows[orig];
            let name_lbl = if r.is_cut {
                format!("{} [Cut]", r.entry.name)
            } else {
                r.entry.name.clone()
            };
            let mut tr = TableRowData::new(
                orig as u64,
                vec![
                    name_lbl,
                    r.type_label.clone(),
                    r.mtime_str.clone(),
                    r.size_str.clone(),
                ],
            )
            .with_icon(r.icon)
            .with_icon_alpha(if r.is_cut { 128 } else { 255 })
            .with_dimmed(r.is_cut);
            let _ = &mut tr;
            trows.push(tr);
        }
        self.table.set_rows(trows);
    }

    fn table_col_labels(&self) -> (String, String, String, String) {
        (
            self.loc.tr("filemanager.col.name", "Name"),
            self.loc.tr("filemanager.col.type", "Type"),
            self.loc.tr("filemanager.col.modified", "Modified Date"),
            self.loc.tr("filemanager.col.size", "Size"),
        )
    }

    fn table_col_specs<'a>(
        &self,
        total_w: i32,
        labels: &'a (String, String, String, String),
    ) -> [TableColSpec<'a>; 4] {
        let avail = (total_w - 14).max(320);
        let w_size = if avail >= 520 { 88 } else { 68 };
        let w_mod = if avail >= 560 { 148 } else { 114 };
        let w_type = if avail >= 480 { 124 } else { 80 };
        [
            TableColSpec::flex(&labels.0),
            TableColSpec::new(&labels.1, w_type, false, true),
            TableColSpec::new(&labels.2, w_mod, false, true),
            TableColSpec::new(&labels.3, w_size, true, true),
        ]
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
        self.thumb_cache
            .push((String::from(full_path), meta.width, meta.height, px.clone()));
        Some((meta.width, meta.height, px))
    }

    fn rebuild_grid_items(&mut self) {
        let vis = self.visible_indices.clone();
        let mut grid_items = Vec::with_capacity(vis.len());
        let theme = libartan_ui::current_theme();
        for &orig in &vis {
            let row = self.rows[orig].clone();
            let full = self.join_path(&row.entry.name);
            if !row.entry.is_dir && is_image_extension(&row.entry.name) {
                if let Some((tw, th, px)) = self.lookup_thumb(&full) {
                    grid_items.push(GridItem::thumb(orig as u32, row.entry.name, tw, th, px));
                    continue;
                }
            }
            let accent = if row.is_cut {
                theme.text_muted
            } else if row.entry.is_dir {
                theme.warn_amber
            } else {
                theme.accent
            };
            grid_items.push(
                GridItem::icon(orig as u32, row.entry.name, row.size_str, row.icon)
                    .with_accent(accent),
            );
        }
        self.grid.set_items(grid_items);
        self.grid.selected = self.selected_vis_idx();
        self.grid.multi_selected = self.table.selected_indices();
    }

    #[inline]
    fn selected_vis_idx(&self) -> Option<usize> {
        if self.view_grid {
            self.grid
                .selected
                .or_else(|| self.grid.multi_selected.first().copied())
        } else {
            self.table
                .selected
                .or_else(|| self.table.multi_selected.first().copied())
        }
        .or_else(|| self.tabs.get(self.active_tab).and_then(|t| t.selected))
    }

    fn selected_vis_indices(&self) -> Vec<usize> {
        if self.view_grid {
            if !self.grid.multi_selected.is_empty() {
                self.grid.multi_selected.clone()
            } else if let Some(s) = self.grid.selected {
                vec![s]
            } else {
                Vec::new()
            }
        } else {
            self.table.selected_indices()
        }
    }

    fn sync_tab_selection(&mut self) {
        let first = if self.view_grid {
            self.grid
                .selected
                .or_else(|| self.grid.multi_selected.first().copied())
        } else {
            self.table
                .selected
                .or_else(|| self.table.multi_selected.first().copied())
        };
        if let Some(t) = self.tabs.get_mut(self.active_tab) {
            t.selected = first;
        }
        if self.view_grid {
            self.table.selected = self.grid.selected;
            self.table.multi_selected = self.grid.multi_selected.clone();
        } else {
            self.grid.selected = self.table.selected;
            self.grid.multi_selected = self.table.multi_selected.clone();
        }
    }

    fn set_selected_vis_idx(&mut self, idx: Option<usize>) {
        if let Some(t) = self.tabs.get_mut(self.active_tab) {
            t.selected = idx;
        }
        match idx {
            Some(i) => {
                self.table.select_single(i);
                self.grid.selected = Some(i);
                self.grid.multi_selected.clear();
                self.grid.multi_selected.push(i);
            }
            None => {
                self.table.clear_selection();
                self.grid.selected = None;
                self.grid.multi_selected.clear();
            }
        }
    }

    fn select_vis_idx(&mut self, vis_idx: usize) {
        self.set_selected_vis_idx(Some(vis_idx));
        let main_r = self.main_pane_rect();
        self.table.ensure_visible(vis_idx, main_r);
    }

    fn select_all_visible(&mut self) -> bool {
        if self.visible_indices.is_empty() {
            return false;
        }
        self.table.select_all();
        self.grid.multi_selected = (0..self.visible_indices.len()).collect();
        self.grid.selected = Some(0);
        if let Some(t) = self.tabs.get_mut(self.active_tab) {
            t.selected = Some(0);
        }
        true
    }

    fn select_by_name(&mut self, name: &str) {
        if let Some(vis) = self.visible_indices.iter().position(|&orig| {
            self.rows
                .get(orig)
                .map(|r| r.entry.name.eq_ignore_ascii_case(name))
                .unwrap_or(false)
        }) {
            self.select_vis_idx(vis);
        }
    }

    fn selected_entry(&self) -> Option<VfsEntry> {
        let vis = self.selected_vis_idx()?;
        let orig = *self.visible_indices.get(vis)?;
        self.rows.get(orig).map(|r| r.entry.clone())
    }

    fn selected_entries(&self) -> Vec<VfsEntry> {
        let mut out = Vec::new();
        for vis in self.selected_vis_indices() {
            if let Some(&orig) = self.visible_indices.get(vis) {
                if let Some(r) = self.rows.get(orig) {
                    out.push(r.entry.clone());
                }
            }
        }
        out
    }

    fn folder_target_for_vis(&self, vis: usize) -> Option<(String, String)> {
        let &orig = self.visible_indices.get(vis)?;
        let row = self.rows.get(orig)?;
        let full = self.join_path(&row.entry.name);
        if row.entry.is_dir {
            return Some((full, row.entry.name.clone()));
        }
        if row.entry.name.to_ascii_lowercase().ends_with(".artcut") {
            let mut buf = [0u8; 1024];
            if let Some(n) = read_file(&full, &mut buf) {
                if let Ok(txt) = core::str::from_utf8(&buf[..n]) {
                    if let Some(cut) = libartan::artcut::ArtCutRef::parse(txt) {
                        if cut.kind == libartan::artcut::ArtCutKind::Folder
                            && stat_path(cut.target).map(|s| s.is_dir).unwrap_or(false)
                        {
                            return Some((String::from(cut.target), String::from(cut.name)));
                        }
                    }
                }
            }
        }
        None
    }

    fn sidebar_hit_path(&self, x: i32, y: i32) -> Option<(String, String)> {
        let side_r = self.sidebar_rect();
        if side_r.w <= 0 || !side_r.contains(x, y) {
            return None;
        }
        let item_w = side_r.w - 20;
        let mut cy = side_r.y - self.sidebar_scroll.offset + 30;
        for pl in self.places() {
            let r = Rect::new(side_r.x + 10, cy, item_w, 32);
            if r.bottom() > side_r.y && r.y < side_r.bottom() && r.contains(x, y) {
                return Some((pl.path, pl.label));
            }
            cy += 34;
        }
        cy += 32;
        for dr in &self.drives {
            let r = Rect::new(side_r.x + 10, cy, item_w, 32);
            if r.bottom() > side_r.y && r.y < side_r.bottom() && r.contains(x, y) {
                return Some((dr.path.clone(), dr.label.clone()));
            }
            cy += 34;
        }
        cy += 32;
        for sp in self.system_places() {
            let r = Rect::new(side_r.x + 10, cy, item_w, 32);
            if r.bottom() > side_r.y && r.y < side_r.bottom() && r.contains(x, y) {
                return Some((sp.path, sp.label));
            }
            cy += 34;
        }
        None
    }

    fn can_drop_paths_into(&self, paths: &[String], target_dir: &str) -> bool {
        let t_clean = target_dir.trim_end_matches('/');
        if t_clean.is_empty() && target_dir != "/" {
            return false;
        }
        for p in paths {
            if is_same_or_descendant(p, target_dir) {
                return false;
            }
            if parent_dir_of(p).eq_ignore_ascii_case(if t_clean.is_empty() { "/" } else { t_clean }) {
                return false;
            }
        }
        !paths.is_empty()
    }

    fn move_paths_into(&mut self, paths: &[String], target_dir: &str, target_label: &str) -> usize {
        let target_is_trash = target_dir.trim_end_matches('/') == self.trash_dir;
        let mut valid: Vec<String> = Vec::new();
        for src in paths {
            if src.is_empty() || is_same_or_descendant(src, target_dir) {
                continue;
            }
            if !target_is_trash {
                let t_clean = target_dir.trim_end_matches('/');
                let t_norm = if t_clean.is_empty() { "/" } else { t_clean };
                if parent_dir_of(src).eq_ignore_ascii_case(t_norm) {
                    continue;
                }
            }
            if stat_path(src).is_some() {
                valid.push(src.clone());
            }
        }
        if valid.is_empty() {
            return 0;
        }
        let kind = if target_is_trash {
            fop_kind::TRASH
        } else {
            fop_kind::MOVE
        };
        let dst = if target_is_trash {
            self.trash_dir.as_str()
        } else {
            target_dir
        };
        if submit_file_op(kind, &valid, dst).is_some() {
            let n = valid.len();
            self.had_active_fop = true;
            self.set_selected_vis_idx(None);
            self.status_note = if target_is_trash {
                format!("Moving {} item(s) to Trash...", n)
            } else {
                format!("Moving {} item(s) -> {}...", n, target_label)
            };
            return n;
        }
        0
    }

    // ── Trash / Copy / Cut / Paste / Inline Rename ──────────────────────────

    fn submit_delete_or_trash(&mut self, targets: Vec<String>) -> bool {
        let valid: Vec<String> = targets
            .into_iter()
            .filter(|p| !p.is_empty() && stat_path(p).is_some())
            .collect();
        if valid.is_empty() {
            return false;
        }
        let n = valid.len();
        let ok = if self.in_trash() {
            submit_file_op(fop_kind::DELETE, &valid, "").is_some()
        } else {
            let _ = create_dir(&self.trash_dir);
            submit_file_op(fop_kind::TRASH, &valid, &self.trash_dir).is_some()
        };
        if ok {
            self.had_active_fop = true;
            self.set_selected_vis_idx(None);
            self.status_note = if self.in_trash() {
                format!("Deleting {} item(s)...", n)
            } else {
                format!("Moving {} item(s) to Trash...", n)
            };
        }
        ok
    }

    fn restore_from_trash(&mut self, name: &str) -> bool {
        let src = format!("{}/{}", self.trash_dir, name);
        let info = format!("{}.trashinfo", src);
        let orig_path = read_file_vec(&info)
            .and_then(|b| core::str::from_utf8(&b).ok().map(String::from))
            .and_then(|txt| {
                txt.lines()
                    .find_map(|l| l.strip_prefix("orig=").map(|v| String::from(v.trim())))
            })
            .unwrap_or_else(|| format!("{}/{}", self.home_dir, name));
        if move_tree(&src, &orig_path) {
            let _ = remove(&info);
            let _ = sync();
            self.status_note = format!("Restored -> {}", orig_path);
            return true;
        }
        false
    }

    fn empty_trash(&mut self) {
        let items = list_dir_entries(&self.trash_dir);
        let mut real_paths: Vec<String> = Vec::new();
        let mut orphan_info: Vec<String> = Vec::new();
        for it in &items {
            if !it.name.ends_with(".trashinfo") {
                real_paths.push(format!("{}/{}", self.trash_dir, it.name));
            }
        }
        for it in &items {
            if let Some(stem) = it.name.strip_suffix(".trashinfo") {
                let paired = format!("{}/{}", self.trash_dir, stem);
                if !real_paths.iter().any(|p| p == &paired) {
                    orphan_info.push(format!("{}/{}", self.trash_dir, it.name));
                }
            }
        }
        real_paths.extend(orphan_info);
        if real_paths.is_empty() {
            return;
        }
        let cnt = real_paths.len();
        if submit_file_op(fop_kind::DELETE, &real_paths, "").is_some() {
            self.had_active_fop = true;
            self.status_note = format!("Emptying Trash ({} items)...", cnt);
        }
    }

    fn inline_rename_rect(&self, vis_idx: usize) -> Option<Rect> {
        if vis_idx >= self.visible_indices.len() {
            return None;
        }
        if self.view_grid {
            let grid_vp = self.grid_viewport();
            let cell = self.grid.cell_rect(grid_vp, vis_idx);
            if cell.bottom() < grid_vp.y || cell.y > grid_vp.bottom() {
                return None;
            }
            Some(Rect::new(
                cell.x + 4,
                cell.bottom() - 28,
                (cell.w - 8).max(68),
                24,
            ))
        } else {
            let main_r = self.main_pane_rect();
            let labels = self.table_col_labels();
            let cols = self.table_col_specs(main_r.w, &labels);
            let cell = self.table.cell_rect(main_r, vis_idx, 0, &cols)?;
            let x = cell.x + 40;
            let w = (cell.w - 48).clamp(112, 360);
            Some(Rect::new(x, cell.y + (cell.h - 28) / 2, w, 28))
        }
    }

    fn begin_inline_rename(&mut self, vis_idx: usize) -> bool {
        if self.in_trash() {
            return false;
        }
        let Some(ent) = self
            .visible_indices
            .get(vis_idx)
            .and_then(|&i| self.rows.get(i))
            .map(|r| r.entry.clone())
        else {
            return false;
        };
        self.select_vis_idx(vis_idx);
        let mut input = TextInput::new("").with_max_len(200).with_value(&ent.name);
        input.select_filename_stem(ent.is_dir);
        self.search.focused = false;
        self.inline_rename = Some(InlineRenameState {
            vis_idx,
            orig_name: ent.name,
            input,
        });
        true
    }

    fn commit_inline_rename(&mut self) -> bool {
        let Some(st) = self.inline_rename.take() else {
            return false;
        };
        let clean = st.input.text.trim().trim_matches('/');
        if clean.is_empty() || clean.contains('/') || clean == "." || clean == ".." {
            self.status_note = String::from("Rename cancelled");
            return true;
        }
        if clean == st.orig_name {
            return true;
        }
        let old_full = self.join_path(&st.orig_name);
        let new_full = self.join_path(clean);
        let case_only = st.orig_name.eq_ignore_ascii_case(clean);
        if !case_only && path_exists(&new_full) {
            self.status_note = format!("'{}' already exists", clean);
            return true;
        }
        if rename_path(&old_full, &new_full) {
            let _ = sync();
            self.refresh();
            self.select_by_name(clean);
            self.status_note = format!("Renamed -> {}", clean);
        } else {
            self.status_note = format!("Rename failed: {}", st.orig_name);
        }
        true
    }

    fn create_new_folder_inline(&mut self) -> bool {
        if self.in_trash() {
            return false;
        }
        let base = self.loc.tr("filemanager.new_folder_default", "New Folder");
        let mut cand = base.clone();
        if path_exists(&self.join_path(&cand)) {
            for n in 2..=999u32 {
                let try_name = format!("{} ({})", base, n);
                if !path_exists(&self.join_path(&try_name)) {
                    cand = try_name;
                    break;
                }
            }
        }
        let full = self.join_path(&cand);
        if create_dir(&full) {
            let _ = sync();
            self.search.clear();
            self.refresh();
            if let Some(vis) = self.visible_indices.iter().position(|&orig| {
                self.rows
                    .get(orig)
                    .map(|r| r.entry.name.eq_ignore_ascii_case(&cand))
                    .unwrap_or(false)
            }) {
                self.begin_inline_rename(vis);
            }
            self.status_note = format!("Created folder: {}", cand);
            return true;
        }
        false
    }

    fn create_new_text_file_inline(&mut self) -> bool {
        if self.in_trash() {
            return false;
        }
        let base = self
            .loc
            .tr("filemanager.new_text_default", "New Text Document.txt");
        let mut cand = base.clone();
        if path_exists(&self.join_path(&cand)) {
            let (stem, ext) = match base.rfind('.') {
                Some(dot) if dot > 0 => (&base[..dot], &base[dot..]),
                _ => (base.as_str(), ""),
            };
            for n in 2..=999u32 {
                let try_name = format!("{} ({}){}", stem, n, ext);
                if !path_exists(&self.join_path(&try_name)) {
                    cand = try_name;
                    break;
                }
            }
        }
        let full = self.join_path(&cand);
        if write_file(&full, b"").is_some() {
            let _ = sync();
            self.search.clear();
            self.refresh();
            if let Some(vis) = self.visible_indices.iter().position(|&orig| {
                self.rows
                    .get(orig)
                    .map(|r| r.entry.name.eq_ignore_ascii_case(&cand))
                    .unwrap_or(false)
            }) {
                self.begin_inline_rename(vis);
            }
            self.status_note = format!("Created file: {}", cand);
            return true;
        }
        false
    }

    fn open_terminal_at(&mut self, dir: &str) {
        let target = if dir.trim().is_empty() { "/" } else { dir.trim() };
        match spawn_app("/System/Apps/terminal.artapp", target) {
            Some(_) => self.status_note = format!("Opened Terminal -> {}", target),
            None => self.status_note = String::from("Failed to launch Terminal"),
        }
    }

    fn enter_path_edit(&mut self) {
        self.search.focused = false;
        self.inline_rename = None;
        let _ = self.tooltip.clear();
        let cur = String::from(self.cwd());
        self.breadcrumb.begin_edit(&cur);
    }

    fn commit_path_value(&mut self, raw: &str) {
        let raw = raw.trim();
        if raw.is_empty() {
            return;
        }
        let resolved = if raw == "~" {
            self.home_dir.clone()
        } else if let Some(rest) = raw.strip_prefix("~/") {
            format!("{}/{}", self.home_dir.trim_end_matches('/'), rest)
        } else if raw.starts_with('/') {
            String::from(raw)
        } else {
            self.join_path(raw)
        };
        let normalized = if resolved.len() > 1 {
            String::from(resolved.trim_end_matches('/'))
        } else {
            resolved
        };
        if let Some(st) = stat_path(&normalized) {
            if st.is_dir {
                self.navigate_to(normalized, true);
                return;
            }
            let parent = String::from(parent_dir_of(&normalized));
            let leaf = String::from(normalized.rsplit('/').next().unwrap_or(""));
            self.navigate_to(parent, true);
            if !leaf.is_empty() {
                self.select_by_name(&leaf);
            }
            return;
        }
        let nf = self.loc.tr("filemanager.path_not_found", "Folder not found");
        self.status_note = format!("{}: {}", nf, normalized);
    }

    fn sync_breadcrumb(&mut self) {
        let clean = self.cwd().trim_end_matches('/');
        let mut items = Vec::new();
        if clean == self.trash_dir || clean.starts_with(&format!("{}/", self.trash_dir)) {
            items.push(
                BreadcrumbItem::new(
                    self.loc.tr("filemanager.place.trash", "Trash"),
                    self.trash_dir.clone(),
                )
                .with_icon(IconId::Trash),
            );
            let rel = clean
                .strip_prefix(&self.trash_dir)
                .unwrap_or("")
                .trim_start_matches('/');
            let mut acc = self.trash_dir.clone();
            for part in rel.split('/').filter(|p| !p.is_empty()) {
                acc = format!("{}/{}", acc, part);
                items.push(BreadcrumbItem::new(part, acc.clone()));
            }
        } else if clean == self.home_dir || clean.starts_with(&format!("{}/", self.home_dir)) {
            items.push(
                BreadcrumbItem::new(
                    self.loc.tr("filemanager.place.home", "Home"),
                    self.home_dir.clone(),
                )
                .with_icon(IconId::Home),
            );
            let rel = clean
                .strip_prefix(&self.home_dir)
                .unwrap_or("")
                .trim_start_matches('/');
            let mut acc = self.home_dir.clone();
            for part in rel.split('/').filter(|p| !p.is_empty()) {
                acc = format!("{}/{}", acc, part);
                items.push(BreadcrumbItem::new(part, acc.clone()));
            }
        } else {
            items.push(
                BreadcrumbItem::new(
                    self.loc.tr("filemanager.drive.system", "System Drive"),
                    "/",
                )
                .with_icon(IconId::Disk),
            );
            let mut acc = String::new();
            for part in clean.split('/').filter(|p| !p.is_empty()) {
                acc = format!("{}/{}", acc, part);
                items.push(BreadcrumbItem::new(part, acc.clone()));
            }
        }
        self.breadcrumb.set_items(items);
    }

    fn update_toolbar_tooltip(&mut self, mx: i32, my: i32) -> bool {
        if self.modal.open || self.ctx_menu.open || self.breadcrumb.editing || self.internal_drag.is_some() {
            return self.tooltip.clear();
        }
        let now = uptime_ms();
        let (_, _, plus_r) = self.tab_strip_rects();
        if plus_r.w > 0 && plus_r.contains(mx, my) {
            let txt = self.loc.tr("filemanager.tip.new_tab", "New Tab");
            return self
                .tooltip
                .set_hover(ID_TAB_NEW, plus_r, &txt, Some("Ctrl+T"), now);
        }
        let (_, nav, _, _, right_btns, _) = self.toolbar_rects();
        let targets: [(WidgetId, Rect, &str, &str, Option<&str>); 7] = [
            (ID_BTN_BACK, nav[0], "filemanager.tip.back", "Back", None),
            (ID_BTN_FWD, nav[1], "filemanager.tip.forward", "Forward", None),
            (ID_BTN_UP, nav[2], "filemanager.tip.up", "Parent Folder", Some("Backspace")),
            (ID_BTN_REFRESH, nav[3], "filemanager.tip.refresh", "Refresh", Some("F5")),
            (ID_BTN_TABLE_VIEW, right_btns[0], "filemanager.tip.table_view", "Details View", None),
            (ID_BTN_GRID_VIEW, right_btns[1], "filemanager.tip.grid_view", "Grid View", None),
            (ID_BTN_MORE_MENU, right_btns[2], "filemanager.tip.more_menu", "View & Options", None),
        ];
        for (id, r, key, def, sc) in targets {
            if r.contains(mx, my) {
                let txt = self.loc.tr(key, def);
                return self.tooltip.set_hover(id, r, &txt, sc, now);
            }
        }
        self.tooltip.clear()
    }

    fn build_more_dropdown_menu(&self) -> Vec<MenuEntry> {
        let in_tr = self.in_trash();
        let cur_col = self.table.sort_col.unwrap_or(0);
        let l_new_dir = self.loc.tr("filemanager.ctx.new_folder", "Create New Folder");
        let l_new_txt = self.loc.tr("filemanager.ctx.new_text_file", "New Text File");
        let l_s_name = self.loc.tr("filemanager.menu.sort_name", "Sort by Name");
        let l_s_type = self.loc.tr("filemanager.menu.sort_type", "Sort by Type");
        let l_s_mod = self.loc.tr("filemanager.menu.sort_modified", "Sort by Modified Date");
        let l_s_size = self.loc.tr("filemanager.menu.sort_size", "Sort by Size");
        let l_hidden = self.loc.tr("filemanager.menu.show_hidden", "Show Hidden Files");
        let l_term = self.loc.tr("filemanager.ctx.open_terminal", "Open This Folder in Terminal");

        let mut v = vec![
            MenuEntry::item(CTX_NEW_DIR, &l_new_dir)
                .with_icon(IconId::FolderPlus)
                .with_shortcut("Ctrl+N")
                .with_disabled(in_tr),
            MenuEntry::item(CTX_NEW_TEXT, &l_new_txt)
                .with_icon(IconId::FilePlus)
                .with_disabled(in_tr),
            MenuEntry::item(CTX_SORT_NAME, &l_s_name)
                .with_icon(IconId::SortAlpha)
                .with_checked(cur_col == 0)
                .with_divider(),
            MenuEntry::item(CTX_SORT_TYPE, &l_s_type)
                .with_icon(IconId::SortAlpha)
                .with_checked(cur_col == 1),
            MenuEntry::item(CTX_SORT_MOD, &l_s_mod)
                .with_icon(IconId::Clock)
                .with_checked(cur_col == 2),
            MenuEntry::item(CTX_SORT_SIZE, &l_s_size)
                .with_icon(IconId::Disk)
                .with_checked(cur_col == 3),
            MenuEntry::item(CTX_TOGGLE_HIDDEN, &l_hidden)
                .with_icon(IconId::Eye)
                .with_checked(self.show_hidden)
                .with_divider(),
            MenuEntry::item(CTX_OPEN_TERMINAL, &l_term).with_icon(IconId::Terminal),
        ];
        if in_tr {
            let l_empty = self.loc.tr("filemanager.empty_trash", "Empty Trash");
            v.push(MenuEntry::danger(CTX_EMPTY_TRASH, &l_empty));
        }
        v
    }

    fn copy_selected_files(&mut self, is_cut: bool) -> bool {
        let entries = self.selected_entries();
        if entries.is_empty() {
            return false;
        }
        let paths: Vec<String> = entries.iter().map(|e| self.join_path(&e.name)).collect();
        if clipboard_set_files(&paths, is_cut) {
            self.sort_and_filter();
            self.status_note = if paths.len() == 1 {
                if is_cut {
                    format!("Cut: {}", entries[0].name)
                } else {
                    format!("Copied: {}", entries[0].name)
                }
            } else if is_cut {
                format!("Cut {} items", paths.len())
            } else {
                format!("Copied {} items", paths.len())
            };
            return true;
        }
        false
    }

    fn paste_into_cwd(&mut self, _win: &mut ArtanWindow) -> bool {
        if self.in_trash() {
            return false;
        }
        let Some((paths, is_cut)) = clipboard_get_files() else {
            return false;
        };
        let cur = String::from(self.cwd());
        let cur_norm = {
            let t = cur.trim_end_matches('/');
            if t.is_empty() { "/" } else { t }
        };
        let mut valid: Vec<String> = Vec::new();
        for src in &paths {
            if stat_path(src).is_none() {
                continue;
            }
            if is_cut && parent_dir_of(src).eq_ignore_ascii_case(cur_norm) {
                continue;
            }
            valid.push(src.clone());
        }
        if valid.is_empty() {
            return false;
        }
        let kind = if is_cut { fop_kind::MOVE } else { fop_kind::COPY };
        let cnt = valid.len();
        if submit_file_op(kind, &valid, &cur).is_some() {
            if is_cut {
                clipboard_clear_if_cut();
            }
            self.had_active_fop = true;
            self.status_note = if is_cut {
                format!("Moving {} item(s)...", cnt)
            } else {
                format!("Copying {} item(s)...", cnt)
            };
            return true;
        }
        false
    }

    fn prompt_delete_selected(&mut self, win: &mut ArtanWindow) -> bool {
        let entries = self.selected_entries();
        if entries.is_empty() {
            return false;
        }
        self.pending_deletes = entries.iter().map(|e| self.join_path(&e.name)).collect();
        let (title, body, ok_lbl) = if self.in_trash() {
            let msg = if entries.len() == 1 {
                format!("Permanently delete '{}'?", entries[0].name)
            } else {
                format!("Permanently delete {} selected items?", entries.len())
            };
            ("Delete Permanently", msg, "Delete")
        } else {
            let msg = if entries.len() == 1 {
                format!("Move '{}' to Trash?", entries[0].name)
            } else {
                format!("Move {} selected items to Trash?", entries.len())
            };
            ("Move to Trash", msg, "Move to Trash")
        };
        if !win.confirmDialog(TAG_DELETE, 1, title, &body, ok_lbl) {
            self.modal.open_confirm(TAG_DELETE, title, &body, ok_lbl);
        }
        true
    }

    fn open_entry(&mut self, ent: &VfsEntry) {
        let target = self.join_path(&ent.name);
        if ent.is_dir {
            self.navigate_to(target, true);
            return;
        }
        let low = ent.name.to_ascii_lowercase();
        if low.ends_with(".artapp") || low.ends_with(".elf") {
            match spawn_app(&target, "") {
                Some(pid) => self.status_note = format!("Launched {} (PID={})", ent.name, pid),
                None => self.status_note = format!("Failed to launch {}", ent.name),
            }
        } else if low.ends_with(".artdrv") {
            self.status_note = format!("Artan Driver: {}", ent.name);
        } else if low.ends_with(".artcut") {
            let mut buf = [0u8; 1024];
            if let Some(n) = read_file(&target, &mut buf) {
                if let Ok(txt) = core::str::from_utf8(&buf[..n]) {
                    if let Some(cut) = libartan::artcut::ArtCutRef::parse(txt) {
                        match cut.kind {
                            libartan::artcut::ArtCutKind::Folder => {
                                self.navigate_to(String::from(cut.target), true);
                            }
                            libartan::artcut::ArtCutKind::App => {
                                let _ = spawn_app(cut.target, cut.args);
                                self.status_note = format!("Launched '{}'", cut.name);
                            }
                            libartan::artcut::ArtCutKind::File => {
                                let _ = spawn_app("/System/Apps/notepad.artapp", cut.target);
                                self.status_note = format!("Opened '{}'", cut.target);
                            }
                        }
                    }
                }
            }
        } else if is_image_extension(&low) {
            let _ = spawn_app("/System/Apps/photos.artapp", &target);
            self.status_note = format!("Opened {} in Photos", ent.name);
        } else if is_video_extension(&low) {
            let _ = spawn_app("/System/Apps/video.artapp", &target);
            self.status_note = format!("Opened {} in Video Player", ent.name);
        } else if is_audio_extension(&low) {
            let _ = spawn_app("/System/Apps/media.artapp", &target);
            self.status_note = format!("Opened {} in Media Player", ent.name);
        } else if is_archive_extension(&low) {
            let _ = spawn_app("/System/Apps/archive.artapp", &target);
            self.status_note = format!("Opened {} in Archive Manager", ent.name);
        } else if is_text_extension(&low) {
            let _ = spawn_app("/System/Apps/notepad.artapp", &target);
            self.status_note = format!("Opened {} in Notepad", ent.name);
        } else {
            let mut sample = [0u8; 256];
            if let Some(n) = read_file(&target, &mut sample) {
                if core::str::from_utf8(&sample[..n]).is_ok() {
                    let _ = spawn_app("/System/Apps/notepad.artapp", &target);
                    self.status_note = format!("Opened {} in Notepad", ent.name);
                } else {
                    self.status_note = format!("Binary file: {}", ent.name);
                }
            }
        }
    }

    fn build_item_context_menu(&self, ent: &VfsEntry) -> Vec<MenuEntry> {
        if self.in_trash() {
            return vec![
                MenuEntry::item(CTX_RESTORE, "Restore").with_icon(IconId::Refresh),
                MenuEntry::danger(CTX_DELETE, "Delete Permanently").with_shortcut("Del"),
            ];
        }
        let l_open = self.loc.tr("common.open", "Open");
        let l_cut = self.loc.tr("common.cut", "Cut");
        let l_copy = self.loc.tr("common.copy", "Copy");
        let l_paste = self.loc.tr("common.paste", "Paste");
        let l_rename = self.loc.tr("common.rename", "Rename");
        let l_term = self.loc.tr("filemanager.ctx.open_terminal", "Open This Folder in Terminal");
        let l_del = self.loc.tr("common.delete", "Move to Trash");
        let has_clip = clipboard_get_files().is_some();

        let mut v = vec![MenuEntry::item(CTX_OPEN, &l_open)
            .with_icon(IconId::ExternalOpen)
            .with_shortcut("Enter")];
        if !ent.is_dir {
            let low = ent.name.to_ascii_lowercase();
            if low.ends_with(".artapp") || low.ends_with(".elf") {
                v.push(
                    MenuEntry::item(CTX_RUN_ADMIN, "Run as Administrator")
                        .with_icon(IconId::ShieldAdmin),
                );
            } else {
                v.push(MenuEntry::item(CTX_NOTEPAD, "Open in Notepad").with_icon(IconId::Edit));
            }
        }
        v.push(
            MenuEntry::item(CTX_CUT, &l_cut)
                .with_icon(IconId::Cut)
                .with_shortcut("Ctrl+X")
                .with_divider(),
        );
        v.push(
            MenuEntry::item(CTX_COPY, &l_copy)
                .with_icon(IconId::Copy)
                .with_shortcut("Ctrl+C"),
        );
        v.push(
            MenuEntry::item(CTX_PASTE, &l_paste)
                .with_icon(IconId::Paste)
                .with_shortcut("Ctrl+V")
                .with_disabled(!has_clip),
        );
        v.push(
            MenuEntry::item(CTX_RENAME, &l_rename)
                .with_icon(IconId::Edit)
                .with_shortcut("F2")
                .with_divider(),
        );
        v.push(
            MenuEntry::item(CTX_OPEN_TERMINAL, &l_term)
                .with_icon(IconId::Terminal)
                .with_divider(),
        );
        v.push(MenuEntry::danger(CTX_DELETE, &l_del).with_shortcut("Del"));
        let l_props = self.loc.tr("common.properties", "Properties");
        v.push(
            MenuEntry::item(CTX_PROPERTIES, &l_props)
                .with_icon(IconId::Info)
                .with_divider(),
        );
        v
    }

    fn build_empty_context_menu(&self) -> Vec<MenuEntry> {
        let in_tr = self.in_trash();
        let has_sel = !self.selected_vis_indices().is_empty();
        let has_clip = clipboard_get_files().is_some();
        let l_new_dir = self.loc.tr("filemanager.ctx.new_folder", "Create New Folder");
        let l_new_txt = self.loc.tr("filemanager.ctx.new_text_file", "New Text File");
        let l_cut = self.loc.tr("common.cut", "Cut");
        let l_copy = self.loc.tr("common.copy", "Copy");
        let l_paste = self.loc.tr("common.paste", "Paste");
        let l_ref = self.loc.tr("common.refresh", "Refresh");
        let l_term = self.loc.tr("filemanager.ctx.open_terminal", "Open This Folder in Terminal");
        let l_props = self.loc.tr("common.properties", "Properties");

        vec![
            MenuEntry::item(CTX_NEW_DIR, &l_new_dir)
                .with_icon(IconId::FolderPlus)
                .with_shortcut("Ctrl+N")
                .with_disabled(in_tr),
            MenuEntry::item(CTX_NEW_TEXT, &l_new_txt)
                .with_icon(IconId::FilePlus)
                .with_disabled(in_tr),
            MenuEntry::item(CTX_CUT, &l_cut)
                .with_icon(IconId::Cut)
                .with_shortcut("Ctrl+X")
                .with_disabled(in_tr || !has_sel)
                .with_divider(),
            MenuEntry::item(CTX_COPY, &l_copy)
                .with_icon(IconId::Copy)
                .with_shortcut("Ctrl+C")
                .with_disabled(in_tr || !has_sel),
            MenuEntry::item(CTX_PASTE, &l_paste)
                .with_icon(IconId::Paste)
                .with_shortcut("Ctrl+V")
                .with_disabled(in_tr || !has_clip),
            MenuEntry::item(CTX_REFRESH, &l_ref)
                .with_icon(IconId::Refresh)
                .with_shortcut("F5")
                .with_divider(),
            MenuEntry::item(CTX_OPEN_TERMINAL, &l_term)
                .with_icon(IconId::Terminal)
                .with_divider(),
            MenuEntry::item(CTX_PROPERTIES, &l_props)
                .with_icon(IconId::Info)
                .with_divider()
                .with_disabled(in_tr),
        ]
    }

    // ── Layout Geometry ─────────────────────────────────────────────────────

    fn tab_strip_rects(&self) -> (Vec<Rect>, Vec<Rect>, Rect) {
        let left_x = 46;
        let right_lim = (self.width - 122).max(left_x + 80);
        let n = self.tabs.len().max(1) as i32;
        let avail = (right_lim - left_x - 36).max(60);
        let tab_w = (avail / n).clamp(96, 174);
        let mut tabs = Vec::with_capacity(self.tabs.len());
        let mut closes = Vec::with_capacity(self.tabs.len());
        let mut x = left_x;
        for _ in 0..self.tabs.len() {
            let r = Rect::new(x, 6, tab_w - 4, CSD_HEADER_H - 12);
            let cr = Rect::new(r.right() - 22, r.y + (r.h - 18) / 2, 18, 18);
            tabs.push(r);
            closes.push(cr);
            x += tab_w;
        }
        let plus_r = if self.tabs.len() < MAX_TABS {
            Rect::new((x + 2).min(right_lim - 28), 8, 28, 28)
        } else {
            Rect::default()
        };
        (tabs, closes, plus_r)
    }

    fn toolbar_rects(&self) -> (Rect, [Rect; 4], Rect, Rect, [Rect; 3], Option<Rect>) {
        let bar = Rect::new(0, CSD_HEADER_H, self.width, TOOLBAR_H);
        let by = bar.y + (bar.h - 30) / 2;
        let nav = [
            Rect::new(12, by, 30, 30),
            Rect::new(46, by, 30, 30),
            Rect::new(80, by, 30, 30),
            Rect::new(114, by, 30, 30),
        ];
        let r_more = Rect::new((self.width - 12 - 30).max(400), by, 30, 30);
        let r_grid = Rect::new(r_more.x - 36, by, 30, 30);
        let r_tbl = Rect::new(r_grid.x - 36, by, 30, 30);
        let right_btns = [r_tbl, r_grid, r_more];

        let (empty_trash_r, right_edge) = if self.in_trash() {
            let et = Rect::new((r_tbl.x - 102).max(320), by, 94, 30);
            (Some(et), et.x)
        } else {
            (None, r_tbl.x)
        };
        let search_w = (self.width * 22 / 100).clamp(136, 224);
        let search_r = Rect::new((right_edge - 10 - search_w).max(260), by, search_w, 30);
        let path_r = Rect::new(154, by, (search_r.x - 164).max(96), 30);
        (bar, nav, path_r, search_r, right_btns, empty_trash_r)
    }

    fn sidebar_rect(&self) -> Rect {
        let top = CSD_HEADER_H + TOOLBAR_H;
        let h = (self.height - top - FOOTER_H).max(80);
        let w = if self.width >= 560 { SIDEBAR_W } else { 0 };
        Rect::new(0, top, w, h)
    }

    fn main_pane_rect(&self) -> Rect {
        let side = self.sidebar_rect();
        let top = CSD_HEADER_H + TOOLBAR_H;
        let h = (self.height - top - FOOTER_H).max(80);
        Rect::new(side.right(), top, (self.width - side.right()).max(180), h)
    }

    #[inline]
    fn grid_viewport(&self) -> Rect {
        self.main_pane_rect().inset(8, 8)
    }

    // ── Pointer Dispatch ────────────────────────────────────────────────────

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
                            self.status_note = format!("Created folder: {}", clean);
                        }
                    }
                    return true;
                }
                ModalResult::Confirmed(TAG_DELETE, _) => {
                    let targets = core::mem::take(&mut self.pending_deletes);
                    let _ = self.submit_delete_or_trash(targets);
                    return true;
                }
                ModalResult::Confirmed(TAG_EMPTY_TRASH, _) => {
                    self.empty_trash();
                    self.refresh();
                    return true;
                }
                ModalResult::Cancelled => return true,
                _ => return vis,
            }
        }

        if self.inline_rename.is_some() {
            let edit_r = self
                .inline_rename
                .as_ref()
                .and_then(|st| self.inline_rename_rect(st.vis_idx));
            let (px, py) = ev.coords();
            let inside_edit = edit_r.map(|r| r.contains(px, py)).unwrap_or(false);
            match ev {
                PointerEvent::Down { .. } => {
                    if inside_edit {
                        if let (Some(r), Some(ref mut st)) = (edit_r, self.inline_rename.as_mut()) {
                            let _ = st.input.interact(r, ev);
                            win.setCursor(cursor_kind::IBEAM);
                            let _ = self.ui.finish(ev);
                            return true;
                        }
                    } else {
                        let _ = self.commit_inline_rename();
                    }
                }
                PointerEvent::Move { .. } | PointerEvent::Up { .. } => {
                    if let (Some(r), Some(ref mut st)) = (edit_r, self.inline_rename.as_mut()) {
                        let (dirty, _) = st.input.interact(r, ev);
                        if inside_edit {
                            win.setCursor(cursor_kind::IBEAM);
                            let _ = self.ui.finish(ev);
                            return dirty;
                        }
                        if dirty {
                            let _ = self.ui.finish(ev);
                            return true;
                        }
                    }
                }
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
                    CTX_CUT => {
                        let _ = self.copy_selected_files(true);
                    }
                    CTX_COPY => {
                        let _ = self.copy_selected_files(false);
                    }
                    CTX_PASTE => {
                        let _ = self.paste_into_cwd(win);
                    }
                    CTX_RENAME => {
                        if let Some(vis) = self.selected_vis_idx() {
                            let _ = self.begin_inline_rename(vis);
                        }
                    }
                    CTX_REFRESH => self.refresh(),
                    CTX_NEW_DIR => {
                        let _ = self.create_new_folder_inline();
                    }
                    CTX_NEW_TEXT => {
                        let _ = self.create_new_text_file_inline();
                    }
                    CTX_OPEN_TERMINAL => {
                        let target_dir = self
                            .selected_entry()
                            .filter(|e| e.is_dir)
                            .map(|e| self.join_path(&e.name))
                            .unwrap_or_else(|| String::from(self.cwd()));
                        self.open_terminal_at(&target_dir);
                    }
                    CTX_SORT_NAME => {
                        self.table.toggle_sort(0);
                        self.sort_and_filter();
                    }
                    CTX_SORT_TYPE => {
                        self.table.toggle_sort(1);
                        self.sort_and_filter();
                    }
                    CTX_SORT_MOD => {
                        self.table.toggle_sort(2);
                        self.sort_and_filter();
                    }
                    CTX_SORT_SIZE => {
                        self.table.toggle_sort(3);
                        self.sort_and_filter();
                    }
                    CTX_TOGGLE_HIDDEN => {
                        self.show_hidden = !self.show_hidden;
                        self.refresh();
                    }
                    CTX_EMPTY_TRASH => {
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
                    }
                    CTX_EJECT_DRIVE => {
                        if let Some(dp) = self.ctx_drive_path.take() {
                            let res = exec_shell(&format!("eject {}", dp));
                            let cur = String::from(self.cwd());
                            if is_same_or_descendant(&dp, &cur) {
                                let home = self.home_dir.clone();
                                self.navigate_to(home, true);
                            }
                            self.refresh_drives();
                            if self.cwd().trim_end_matches('/').eq_ignore_ascii_case("/Volumes") {
                                self.refresh();
                            }
                            let msg = res.trim();
                            self.status_note = if msg.is_empty() {
                                format!("Ejected {}", dp)
                            } else {
                                String::from(msg.lines().next().unwrap_or(msg))
                            };
                        }
                    }
                    CTX_RESTORE => {
                        if let Some(ent) = self.selected_entry() {
                            if self.restore_from_trash(&ent.name) {
                                self.refresh();
                            }
                        }
                    }
                    CTX_DELETE => {
                        let _ = self.prompt_delete_selected(win);
                    }
                    CTX_RUN_ADMIN => {
                        if let Some(ent) = self.selected_entry() {
                            let target = self.join_path(&ent.name);
                            self.pending_admin_target = target.clone();
                            let _ = win.adminAuthDialog(
                                TAG_RUN_ADMIN,
                                "",
                                "",
                                &target,
                            );
                        }
                    }
                    CTX_PROPERTIES => {
                        let target = self
                            .selected_entry()
                            .map(|e| self.join_path(&e.name))
                            .unwrap_or_else(|| String::from(self.cwd()));
                        let _ = win.propertiesDialog(TAG_PROPERTIES, &target);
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

        // Top Multi-Tab CSD Header
        let (mx, my) = ev.coords();
        if my >= 0 && my < CSD_HEADER_H {
            let (tabs, closes, plus_r) = self.tab_strip_rects();
            let mut excludes = Vec::with_capacity(tabs.len() + 1);
            for r in &tabs {
                excludes.push(*r);
            }
            if plus_r.w > 0 {
                excludes.push(plus_r);
            }
            if plus_r.w > 0 && self.ui.interact(ID_TAB_NEW, plus_r, ev) {
                self.open_new_tab(self.home_dir.clone());
                let _ = self.ui.finish(ev);
                return true;
            }
            for i in 0..tabs.len() {
                if tabs.len() > 1 && closes[i].contains(mx, my) {
                    if self.ui.interact(ID_TAB_CLOSE_BASE + i as WidgetId, closes[i], ev) {
                        self.close_tab(i);
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                } else if self.ui.interact(ID_TAB_BASE + i as WidgetId, tabs[i], ev) {
                    self.switch_tab(i);
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }
            if self.csd.interact_header(win, &mut self.ui, ev, &excludes) {
                let _ = self.ui.finish(ev);
                return true;
            }
            let dirty = self.ui.finish(ev);
            win.setCursor(if self.ui.hovered.is_some() {
                cursor_kind::HAND
            } else {
                cursor_kind::ARROW
            });
            return dirty;
        }

        // Navigation + Unified Breadcrumb + Search + View/More Toolbar
        let (tbar, nav, path_r, search_r, right_btns, empty_trash_r) = self.toolbar_rects();
        let mut acted = false;
        if matches!(ev, PointerEvent::Down { .. }) {
            if self.tooltip.clear() {
                acted = true;
            }
        } else if let PointerEvent::Move { x, y } = ev {
            if self.update_toolbar_tooltip(x, y) {
                acted = true;
            }
        }

        let cur_cwd = String::from(self.cwd());
        match self.breadcrumb.interact(path_r, &cur_cwd, ev) {
            BreadcrumbAction::Clicked(_, dest) => {
                self.navigate_to(dest, true);
                let _ = self.ui.finish(ev);
                return true;
            }
            BreadcrumbAction::EnteredEdit => {
                self.search.focused = false;
                self.inline_rename = None;
                let _ = self.tooltip.clear();
                win.setCursor(cursor_kind::IBEAM);
                let _ = self.ui.finish(ev);
                return true;
            }
            BreadcrumbAction::Redraw => {
                if self.breadcrumb.editing && path_r.contains(mx, my) {
                    win.setCursor(cursor_kind::IBEAM);
                    let _ = self.ui.finish(ev);
                    return true;
                }
                acted = true;
            }
            BreadcrumbAction::CancelledEdit => {
                acted = true;
            }
            _ => {}
        }

        let (s_dirty, _) = self.search.interact(search_r, ev);
        if s_dirty {
            self.sort_and_filter();
            acted = true;
        }
        let can_back = self
            .tabs
            .get(self.active_tab)
            .map(|t| !t.back_stack.is_empty())
            .unwrap_or(false);
        let can_fwd = self
            .tabs
            .get(self.active_tab)
            .map(|t| !t.fwd_stack.is_empty())
            .unwrap_or(false);
        let can_up = self.cwd() != "/";

        if self.ui.interact(ID_BTN_BACK, nav[0], ev) && can_back {
            self.navigate_back();
            acted = true;
        }
        if self.ui.interact(ID_BTN_FWD, nav[1], ev) && can_fwd {
            self.navigate_forward();
            acted = true;
        }
        if self.ui.interact(ID_BTN_UP, nav[2], ev) && can_up {
            self.navigate_up();
            acted = true;
        }
        if self.ui.interact(ID_BTN_REFRESH, nav[3], ev) {
            self.refresh_drives();
            self.refresh();
            acted = true;
        }
        if self.ui.interact(ID_BTN_TABLE_VIEW, right_btns[0], ev) && self.view_grid {
            self.inline_rename = None;
            self.view_grid = false;
            acted = true;
        }
        if self.ui.interact(ID_BTN_GRID_VIEW, right_btns[1], ev) && !self.view_grid {
            self.inline_rename = None;
            self.view_grid = true;
            self.rebuild_grid_items();
            acted = true;
        }
        if self.ui.interact(ID_BTN_MORE_MENU, right_btns[2], ev) {
            let items = self.build_more_dropdown_menu();
            self.ctx_menu.show_anchored_right(
                right_btns[2].right(),
                right_btns[2].bottom() + 4,
                self.width,
                self.height,
                items,
            );
            let _ = self.ui.finish(ev);
            return true;
        }
        if let Some(et_r) = empty_trash_r {
            if self.ui.interact(ID_BTN_EMPTY_TRASH, et_r, ev) {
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
        }

        let mut tbar_ex = vec![
            nav[0],
            nav[1],
            nav[2],
            nav[3],
            path_r,
            search_r,
            right_btns[0],
            right_btns[1],
            right_btns[2],
        ];
        if let Some(et_r) = empty_trash_r {
            tbar_ex.push(et_r);
        }
        if self.drag.interact(win, tbar, ev, &tbar_ex, true) {
            let _ = self.ui.finish(ev);
            return true;
        }

        // Left Sidebar (PLACES + DRIVES + SYSTEM, scrollable)
        let side_r = self.sidebar_rect();
        if side_r.w > 0 {
            let total_h = self.sidebar_content_height();
            self.sidebar_scroll.set_bounds(total_h, side_r.h);
            let sb_track = Self::sidebar_scrollbar_track(side_r);
            if self.sidebar_scroll.interact_scrollbar(sb_track, ev) {
                acted = true;
            } else if side_r.contains(mx, my) {
                let places = self.places();
                let sys_items = self.system_places();
                let item_w = side_r.w - 20;
                let mut y = side_r.y - self.sidebar_scroll.offset + 30;
                let mut clicked_path: Option<String> = None;
                let mut side_btns = Vec::new();
                for (i, pl) in places.iter().enumerate() {
                    let r = Rect::new(side_r.x + 10, y, item_w, 32);
                    if r.bottom() > side_r.y && r.y < side_r.bottom() {
                        side_btns.push(r);
                        if self.ui.interact(ID_PLACE_BASE + i as WidgetId, r, ev) {
                            clicked_path = Some(pl.path.clone());
                        }
                    }
                    y += 34;
                }
                y += 32; // DRIVES section heading
                let mut right_clicked_drive: Option<(String, i32, i32)> = None;
                for (i, dr) in self.drives.iter().enumerate() {
                    let r = Rect::new(side_r.x + 10, y, item_w, 32);
                    if r.bottom() > side_r.y && r.y < side_r.bottom() {
                        side_btns.push(r);
                        if let PointerEvent::Down { x, y: py, button: 2 } = ev {
                            if r.contains(x, py)
                                && dr.path.len() > 9
                                && dr.path[..9].eq_ignore_ascii_case("/Volumes/")
                            {
                                right_clicked_drive = Some((dr.path.clone(), x, py));
                            }
                        }
                        if self.ui.interact(ID_DRIVE_BASE + i as WidgetId, r, ev) {
                            clicked_path = Some(dr.path.clone());
                        }
                    }
                    y += 34;
                }
                if let Some((dp, rx, ry)) = right_clicked_drive {
                    self.ctx_drive_path = Some(dp);
                    let lbl = self.loc.tr("filemanager.ctx.eject", "Safe Eject");
                    let items = vec![MenuEntry::item(CTX_EJECT_DRIVE, &lbl)
                        .with_icon(IconId::Disk)];
                    self.ctx_menu.show(rx, ry, self.width, self.height, items);
                    let _ = self.ui.finish(ev);
                    return true;
                }
                y += 32; // SYSTEM section heading
                for (i, sp) in sys_items.iter().enumerate() {
                    let r = Rect::new(side_r.x + 10, y, item_w, 32);
                    if r.bottom() > side_r.y && r.y < side_r.bottom() {
                        side_btns.push(r);
                        if self.ui.interact(ID_SYSTEM_BASE + i as WidgetId, r, ev) {
                            clicked_path = Some(sp.path.clone());
                        }
                    }
                    y += 34;
                }
                if let Some(p) = clicked_path {
                    self.navigate_to(p, true);
                    acted = true;
                } else if self.drag.interact(win, side_r, ev, &side_btns, false) {
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }
        }

        // Main Pane: Unified Sortable TableView OR GridView with Marquee Selection
        let main_r = self.main_pane_rect();
        if self.view_grid {
            let grid_vp = self.grid_viewport();
            if let Some((x0, y0, _, _)) = self.grid_marquee {
                match ev {
                    PointerEvent::Move { x, y } => {
                        let cx = x.clamp(grid_vp.x, grid_vp.right());
                        let cy = y.clamp(grid_vp.y, grid_vp.bottom());
                        self.grid_marquee = Some((x0, y0, cx, cy));
                        let mbox = normalized_rect(x0, y0, cx, cy);
                        self.grid.multi_selected.clear();
                        for i in 0..self.grid.items.len() {
                            if rects_overlap(mbox, self.grid.cell_rect(grid_vp, i)) {
                                self.grid.multi_selected.push(i);
                            }
                        }
                        self.grid.selected = self.grid.multi_selected.first().copied();
                        self.sync_tab_selection();
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                    PointerEvent::Up { .. } => {
                        self.grid_marquee = None;
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                    _ => {}
                }
            }

            if let PointerEvent::Down { x, y, button: 1 } = ev {
                if grid_vp.contains(x, y)
                    && x < grid_vp.right() - 10
                    && self.grid.item_at(grid_vp, x, y).is_none()
                {
                    self.set_selected_vis_idx(None);
                    self.grid_marquee = Some((x, y, x, y));
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }

            let prev_multi = self.grid.multi_selected.clone();
            let (dirty_g, gact) = self.grid.interact(grid_vp, ev);
            if dirty_g {
                acted = true;
            }
            match gact {
                GridAction::Selected(vis_idx) => {
                    if prev_multi.len() > 1 && prev_multi.contains(&vis_idx) {
                        self.grid.multi_selected = prev_multi;
                        self.grid.selected = Some(vis_idx);
                        self.sync_tab_selection();
                    } else {
                        self.set_selected_vis_idx(Some(vis_idx));
                    }
                    acted = true;
                }
                GridAction::Activated(vis_idx) => {
                    if let Some(ent) = self
                        .visible_indices
                        .get(vis_idx)
                        .and_then(|&i| self.rows.get(i))
                        .map(|r| r.entry.clone())
                    {
                        self.open_entry(&ent);
                    }
                    acted = true;
                }
                GridAction::ContextMenu(vis_idx, cx, cy) => {
                    if !self.grid.multi_selected.contains(&vis_idx) {
                        self.set_selected_vis_idx(Some(vis_idx));
                    }
                    if let Some(ent) = self
                        .visible_indices
                        .get(vis_idx)
                        .and_then(|&i| self.rows.get(i))
                        .map(|r| r.entry.clone())
                    {
                        let items = self.build_item_context_menu(&ent);
                        self.ctx_menu.show(cx, cy, self.width, self.height, items);
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                }
                GridAction::None => {
                    if let PointerEvent::Down { x, y, button: 2 } = ev {
                        if main_r.contains(x, y) && !self.ctx_menu.open {
                            let items = self.build_empty_context_menu();
                            self.ctx_menu.show(x, y, self.width, self.height, items);
                            let _ = self.ui.finish(ev);
                            return true;
                        }
                    }
                }
            }
        } else {
            let labels = self.table_col_labels();
            let cols = self.table_col_specs(main_r.w, &labels);
            match self.table.interact(main_r, &cols, ev) {
                TableAction::HeaderClicked(_) => {
                    self.sort_and_filter();
                    acted = true;
                }
                TableAction::Selected(_) | TableAction::SelectionChanged => {
                    self.sync_tab_selection();
                    acted = true;
                }
                TableAction::Activated(vis) => {
                    self.sync_tab_selection();
                    if let Some(ent) = self
                        .visible_indices
                        .get(vis)
                        .and_then(|&i| self.rows.get(i))
                        .map(|r| r.entry.clone())
                    {
                        self.open_entry(&ent);
                    }
                    acted = true;
                }
                TableAction::RightClicked(vis, rx, ry) => {
                    self.sync_tab_selection();
                    if let Some(ent) = self
                        .visible_indices
                        .get(vis)
                        .and_then(|&i| self.rows.get(i))
                        .map(|r| r.entry.clone())
                    {
                        let items = self.build_item_context_menu(&ent);
                        self.ctx_menu.show(rx, ry, self.width, self.height, items);
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                }
                TableAction::EmptyRightClicked(rx, ry) => {
                    let items = self.build_empty_context_menu();
                    self.ctx_menu.show(rx, ry, self.width, self.height, items);
                    let _ = self.ui.finish(ev);
                    return true;
                }
                TableAction::Redraw => {
                    acted = true;
                }
                TableAction::None => {}
            }
        }

        let item_hovered = if self.view_grid {
            self.grid.hovered.is_some()
        } else {
            self.table.hovered_row.is_some() || self.table.hovered_col.is_some()
        };
        win.setCursor(if search_r.contains(mx, my) || self.breadcrumb.is_over_edit_area(path_r, mx, my) {
            cursor_kind::IBEAM
        } else if self.ui.hovered.is_some() || item_hovered || self.breadcrumb.is_over_segment() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });
        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }

    // ── Custom Drawing Helpers ──────────────────────────────────────────────

    fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bar_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(126)
        } else {
            theme.bg.mix(theme.surface_alt, 38).with_alpha(96)
        };
        canvas.fill_rect(Rect::new(0, 0, w, CSD_HEADER_H), bar_bg);
        draw_icon(canvas, theme, IconId::Folder, 14, 12, 20, 255);

        let (tabs, closes, plus_r) = self.tab_strip_rects();
        for (i, t) in self.tabs.iter().enumerate() {
            let r = tabs[i];
            let active = i == self.active_tab;
            let hov = self.ui.is_hovered(ID_TAB_BASE + i as WidgetId);
            if active {
                let tbg = if theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(200)
                } else {
                    theme.surface_alt.with_alpha(164)
                };
                canvas.fill_rounded_rect(r, 9, tbg);
                canvas.stroke_rounded_rect(r, 9, theme.accent.with_alpha(140));
                canvas.fill_rounded_rect(
                    Rect::new(r.x + 10, r.bottom() - 2, (r.w - 20).max(12), 2),
                    1,
                    theme.accent,
                );
            } else if hov {
                canvas.fill_rounded_rect(
                    r,
                    9,
                    if theme.is_light {
                        Color::rgba(0, 0, 0, 14)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
            }
            let ic = if t.cwd.trim_end_matches('/') == self.home_dir {
                IconId::Home
            } else if t.cwd.trim_end_matches('/') == self.trash_dir {
                IconId::Trash
            } else {
                IconId::Folder
            };
            draw_icon(canvas, theme, ic, r.x + 9, r.y + (r.h - 15) / 2, 15, 245);
            let lbl = self.tab_display_name(&t.cwd);
            let max_tw = (r.w - if self.tabs.len() > 1 { 48 } else { 32 }).max(24);
            canvas.draw_text_px(
                r.x + 30,
                r.y + (r.h - 14) / 2,
                &lbl,
                if active { theme.text_primary } else { theme.text_muted },
                14,
                max_tw,
            );
            if self.tabs.len() > 1 {
                let cr = closes[i];
                let chov = self.ui.is_hovered(ID_TAB_CLOSE_BASE + i as WidgetId);
                if chov {
                    canvas.fill_rounded_rect(cr, 5, theme.danger_red.with_alpha(190));
                }
                canvas.draw_text_centered(
                    cr,
                    "x",
                    if chov { Color::rgb(255, 255, 255) } else { theme.text_muted },
                    1,
                );
            }
        }
        if plus_r.w > 0 {
            let phov = self.ui.is_hovered(ID_TAB_NEW);
            if phov {
                canvas.fill_rounded_rect(plus_r, 8, theme.accent.with_alpha(48));
            }
            canvas.draw_text_centered(
                plus_r,
                "+",
                if phov { theme.accent } else { theme.accent.mix(theme.text_muted, 80) },
                1,
            );
        }

        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }

    fn draw_toolbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let (bar, nav, path_r, search_r, right_btns, empty_trash_r) = self.toolbar_rects();
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(106)
        } else {
            theme.bg.mix(theme.surface, 44).with_alpha(86)
        };
        canvas.fill_rect(bar, bg);

        let can_back = self
            .tabs
            .get(self.active_tab)
            .map(|t| !t.back_stack.is_empty())
            .unwrap_or(false);
        let can_fwd = self
            .tabs
            .get(self.active_tab)
            .map(|t| !t.fwd_stack.is_empty())
            .unwrap_or(false);
        let can_up = self.cwd() != "/";
        let nav_states = [
            (ID_BTN_BACK, can_back, IconId::ChevronLeft),
            (ID_BTN_FWD, can_fwd, IconId::ChevronRight),
            (ID_BTN_UP, can_up, IconId::ChevronUp),
            (ID_BTN_REFRESH, true, IconId::Refresh),
        ];
        for (idx, (id, en, icon)) in nav_states.iter().enumerate() {
            let r = nav[idx];
            let hov = *en && self.ui.is_hovered(*id);
            if hov {
                canvas.fill_rounded_rect(r, 8, theme.accent.with_alpha(42));
            }
            let (fg, alpha) = if !*en {
                (theme.text_muted, 96)
            } else if hov {
                (theme.accent, 255)
            } else {
                (theme.text_primary, 240)
            };
            draw_outline_icon(canvas, *icon, r.x + (r.w - 16) / 2, r.y + (r.h - 16) / 2, 16, fg, alpha);
        }

        // Unified Interactive Breadcrumb / Editable Path Bar
        self.breadcrumb
            .draw(canvas, theme, path_r, self.ui.mouse_x, self.ui.mouse_y);

        // Search input
        let s_hov = search_r.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.search
            .draw_styled(canvas, theme, search_r, self.search.focused, s_hov, true);

        if let Some(et_r) = empty_trash_r {
            let lbl = self.loc.tr("filemanager.empty_trash", "Empty Trash");
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_BTN_EMPTY_TRASH,
                et_r,
                &lbl,
                ButtonVariant::Danger,
                1,
            );
        }

        // View toggles & Options Dropdown Menu button
        let draw_icon_toggle = |canvas: &mut Canvas<'_>, id: WidgetId, r: Rect, active: bool, icon: IconId| {
            let hov = self.ui.is_hovered(id);
            if active {
                canvas.fill_rounded_rect(r, 8, theme.accent.with_alpha(52));
                canvas.stroke_rounded_rect(r, 8, theme.accent.with_alpha(120));
            } else if hov {
                canvas.fill_rounded_rect(r, 8, theme.surface_alt.with_alpha(140));
            }
            let fg = if active || hov { theme.accent } else { theme.text_primary };
            draw_outline_icon(canvas, icon, r.x + (r.w - 16) / 2, r.y + (r.h - 16) / 2, 16, fg, 245);
        };
        draw_icon_toggle(canvas, ID_BTN_TABLE_VIEW, right_btns[0], !self.view_grid, IconId::ListView);
        draw_icon_toggle(canvas, ID_BTN_GRID_VIEW, right_btns[1], self.view_grid, IconId::GridView);
        draw_icon_toggle(canvas, ID_BTN_MORE_MENU, right_btns[2], self.ctx_menu.open, IconId::Sliders);

        // Bottom hairline divider
        canvas.fill_rect(
            Rect::new(0, bar.bottom() - 1, bar.w, 1),
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );
    }

    fn draw_sidebar(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let side = self.sidebar_rect();
        if side.w <= 0 {
            return;
        }
        draw_sidebar_panel_styled(canvas, theme, side, SidebarStyle::Docked);

        let total_h = self.sidebar_content_height();
        self.sidebar_scroll.set_bounds(total_h, side.h);

        let cur = String::from(self.cwd().trim_end_matches('/'));
        let drop_p = self
            .sidebar_drop_path
            .as_ref()
            .map(|(p, _)| String::from(p.trim_end_matches('/')));
        let places = self.places();
        let sys_items = self.system_places();
        let item_w = side.w - 20;

        canvas.set_clip(Some(side));

        let mut y = side.y - self.sidebar_scroll.offset;
        let places_hdr = self.loc.tr("filemanager.section.places", "PLACES");
        let hdr_r = Rect::new(side.x + 10, y + 4, item_w, 24);
        if hdr_r.bottom() > side.y && hdr_r.y < side.bottom() {
            draw_sidebar_section_styled(canvas, theme, hdr_r, &places_hdr, SidebarStyle::Docked);
        }
        y += 30;
        for (i, pl) in places.iter().enumerate() {
            let r = Rect::new(side.x + 10, y, item_w, 32);
            if r.bottom() > side.y && r.y < side.bottom() {
                let p_clean = pl.path.trim_end_matches('/');
                let active = cur.as_str() == p_clean;
                let is_drop = drop_p.as_deref() == Some(p_clean);
                draw_sidebar_item_styled(
                    canvas,
                    theme,
                    &self.ui,
                    ID_PLACE_BASE + i as WidgetId,
                    r,
                    &pl.label,
                    pl.icon,
                    active,
                    is_drop,
                    SidebarStyle::Docked,
                );
            }
            y += 34;
        }

        let drv_hdr = self.loc.tr("filemanager.section.drives", "DRIVES");
        let drv_hdr_r = Rect::new(side.x + 10, y + 6, item_w, 24);
        if drv_hdr_r.bottom() > side.y && drv_hdr_r.y < side.bottom() {
            draw_sidebar_section_styled(canvas, theme, drv_hdr_r, &drv_hdr, SidebarStyle::Docked);
        }
        y += 32;
        for (i, dr) in self.drives.iter().enumerate() {
            let r = Rect::new(side.x + 10, y, item_w, 32);
            if r.bottom() > side.y && r.y < side.bottom() {
                let p_clean = dr.path.trim_end_matches('/');
                let active = cur.as_str() == p_clean;
                let is_drop = drop_p.as_deref() == Some(p_clean);
                draw_sidebar_item_styled(
                    canvas,
                    theme,
                    &self.ui,
                    ID_DRIVE_BASE + i as WidgetId,
                    r,
                    &dr.label,
                    dr.icon,
                    active,
                    is_drop,
                    SidebarStyle::Docked,
                );
            }
            y += 34;
        }

        let sys_hdr = self.loc.tr("filemanager.section.system", "SYSTEM");
        let sys_hdr_r = Rect::new(side.x + 10, y + 6, item_w, 24);
        if sys_hdr_r.bottom() > side.y && sys_hdr_r.y < side.bottom() {
            draw_sidebar_section_styled(canvas, theme, sys_hdr_r, &sys_hdr, SidebarStyle::Docked);
        }
        y += 32;
        for (i, sp) in sys_items.iter().enumerate() {
            let r = Rect::new(side.x + 10, y, item_w, 32);
            if r.bottom() > side.y && r.y < side.bottom() {
                let p_clean = sp.path.trim_end_matches('/');
                let active = cur.as_str() == p_clean;
                let is_drop = drop_p.as_deref() == Some(p_clean);
                draw_sidebar_item_styled(
                    canvas,
                    theme,
                    &self.ui,
                    ID_SYSTEM_BASE + i as WidgetId,
                    r,
                    &sp.label,
                    sp.icon,
                    active,
                    is_drop,
                    SidebarStyle::Docked,
                );
            }
            y += 34;
        }

        canvas.set_clip(None);
        let track = Self::sidebar_scrollbar_track(side);
        self.sidebar_scroll.draw_scrollbar(canvas, theme, track);
    }

    fn draw_details_table(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let main_r = self.main_pane_rect();
        let labels = self.table_col_labels();
        let cols = self.table_col_specs(main_r.w, &labels);
        self.table.draw(canvas, theme, main_r, &cols);
    }

    fn draw_footer(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let foot = Rect::new(0, self.height - FOOTER_H, self.width, FOOTER_H);
        let fbg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(96)
        } else {
            theme.bg.with_alpha(86)
        };
        canvas.fill_rect(foot, fbg);
        canvas.fill_rect(
            Rect::new(0, foot.y, foot.w, 1),
            if theme.is_light {
                theme.border.with_alpha(68)
            } else {
                Color::rgba(255, 255, 255, 22)
            },
        );
        let cnt = self.visible_indices.len();
        let sel_cnt = self.selected_vis_indices().len();
        let items_lbl = if sel_cnt > 1 {
            self.loc.tr_fmt(
                "filemanager.items_selected",
                "{count} items ({sel} selected)",
                &[
                    ("count", &format!("{}", cnt)),
                    ("sel", &format!("{}", sel_cnt)),
                ],
            )
        } else {
            self.loc.tr_fmt(
                "filemanager.items_count",
                "{count} items",
                &[("count", &format!("{}", cnt))],
            )
        };
        draw_label(
            canvas,
            theme,
            Rect::new(14, foot.y + 5, 260, 18),
            &items_lbl,
            TextTone::Muted,
            TextAlign::Left,
        );
        if !self.status_note.is_empty() {
            draw_label(
                canvas,
                theme,
                Rect::new(280, foot.y + 5, (self.width - 294).max(40), 18),
                &self.status_note,
                TextTone::Muted,
                TextAlign::Right,
            );
        }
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
        self.search.placeholder = self
            .loc
            .tr("filemanager.search_placeholder", "Search files... (Ctrl+F)");
        let empty = self.loc.tr("filemanager.empty_dir", "This folder is empty.");
        self.table.empty_text = empty.clone();
        self.grid.empty_text = empty;
        win.setTitle(&self.loc.tr("filemanager.title", "File Manager"));
        self.refresh_drives();
        self.refresh();
    }

    fn onThemeChanged(&mut self, _win: &mut ArtanWindow) {
        if self.view_grid {
            self.rebuild_grid_items();
        }
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
        self.table.scroll.clamp();
        let side = self.sidebar_rect();
        if side.w > 0 {
            let total_h = self.sidebar_content_height();
            self.sidebar_scroll.set_bounds(total_h, side.h);
        }
        self.sidebar_scroll.clamp();
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, left_held: bool) -> bool {
        if left_held && !self.modal.open && !self.ctx_menu.open && self.inline_rename.is_none() {
            if let Some(ref mut drag) = self.internal_drag {
                drag.cur_x = x;
                drag.cur_y = y;
                if !drag.active && (x - drag.start_x).abs() + (y - drag.start_y).abs() >= 8 {
                    drag.active = true;
                }
                if drag.active {
                    let paths = drag.paths.clone();
                    // Hand off to system cross-app drag when cursor crosses the window edge
                    if x <= 4 || y <= 4 || x >= self.width - 4 || y >= self.height - 4 {
                        self.internal_drag = None;
                        self.table.drop_target_row = None;
                        self.grid.drop_target = None;
                        self.sidebar_drop_path = None;
                        let any_sys = paths
                            .iter()
                            .any(|p| p.to_ascii_lowercase().starts_with("/system/"));
                        let mime = if any_sys {
                            clipboard_mime::FILE_PATHS
                        } else {
                            clipboard_mime::FILE_CUT
                        };
                        let joined = paths.join("\n");
                        let _ = win.beginDrag(&joined, mime);
                        self.status_note = if paths.len() == 1 {
                            format!("Dragging: {}", paths[0])
                        } else {
                            format!("Dragging {} items", paths.len())
                        };
                        return true;
                    }

                    // Internal drop-target hit testing (sidebar places/drives/trash & folders)
                    self.table.drop_target_row = None;
                    self.grid.drop_target = None;
                    self.sidebar_drop_path = None;

                    if let Some((sp, slbl)) = self.sidebar_hit_path(x, y) {
                        if self.can_drop_paths_into(&paths, &sp) {
                            self.sidebar_drop_path = Some((sp, slbl));
                        }
                    } else if self.view_grid {
                        let grid_vp = self.grid_viewport();
                        if let Some(vis) = self.grid.item_at(grid_vp, x, y) {
                            if let Some((fdir, _)) = self.folder_target_for_vis(vis) {
                                if self.can_drop_paths_into(&paths, &fdir) {
                                    self.grid.drop_target = Some(vis);
                                }
                            }
                        }
                    } else {
                        let main_r = self.main_pane_rect();
                        if let Some(vis) = self.table.row_at(main_r, x, y) {
                            if let Some((fdir, _)) = self.folder_target_for_vis(vis) {
                                if self.can_drop_paths_into(&paths, &fdir) {
                                    self.table.drop_target_row = Some(vis);
                                }
                            }
                        }
                    }
                    win.setCursor(cursor_kind::HAND);
                    return true;
                }
            }
        } else if self.internal_drag.is_some() {
            self.internal_drag = None;
            self.table.drop_target_row = None;
            self.grid.drop_target = None;
            self.sidebar_drop_path = None;
        }
        self.dispatch_pointer(win, PointerEvent::Move { x, y })
    }

    fn onDrop(&mut self, win: &mut ArtanWindow, x: i32, y: i32, mime: u32, payload: &str) -> bool {
        if mime != clipboard_mime::FILE_PATHS && mime != clipboard_mime::FILE_CUT {
            return false;
        }
        let is_cut = mime == clipboard_mime::FILE_CUT;

        // Resolve drop target: hovered sidebar place/drive/Trash, hovered folder row/tile, or CWD
        let (target_dir, target_label, target_is_trash) =
            if let Some((sp, slbl)) = self.sidebar_hit_path(x, y) {
                let is_tr = sp.trim_end_matches('/') == self.trash_dir;
                (sp, slbl, is_tr)
            } else if self.view_grid {
                let grid_vp = self.grid_viewport();
                if let Some(vis) = self.grid.item_at(grid_vp, x, y) {
                    if let Some((fdir, flbl)) = self.folder_target_for_vis(vis) {
                        (fdir, flbl, false)
                    } else {
                        (String::from(self.cwd()), self.friendly_path(), self.in_trash())
                    }
                } else {
                    (String::from(self.cwd()), self.friendly_path(), self.in_trash())
                }
            } else {
                let main_r = self.main_pane_rect();
                if let Some(vis) = self.table.row_at(main_r, x, y) {
                    if let Some((fdir, flbl)) = self.folder_target_for_vis(vis) {
                        (fdir, flbl, false)
                    } else {
                        (String::from(self.cwd()), self.friendly_path(), self.in_trash())
                    }
                } else {
                    (String::from(self.cwd()), self.friendly_path(), self.in_trash())
                }
            };

        if self.in_trash() && !target_is_trash && target_dir == self.cwd() {
            return false;
        }

        let mut trash_batch: Vec<String> = Vec::new();
        let mut move_batch: Vec<String> = Vec::new();
        let mut copy_batch: Vec<String> = Vec::new();
        let t_clean = target_dir.trim_end_matches('/');
        let t_norm = if t_clean.is_empty() { "/" } else { t_clean };

        for line in payload.lines() {
            let src = line.trim();
            if !src.starts_with('/') || stat_path(src).is_none() {
                continue;
            }
            if target_is_trash {
                trash_batch.push(String::from(src));
                continue;
            }
            if is_same_or_descendant(src, &target_dir) {
                continue;
            }
            let is_sys = src.to_ascii_lowercase().starts_with("/system/");
            let do_move = is_cut && !is_sys;
            if do_move && parent_dir_of(src).eq_ignore_ascii_case(t_norm) {
                continue;
            }
            if do_move {
                move_batch.push(String::from(src));
            } else {
                copy_batch.push(String::from(src));
            }
        }

        let mut submitted = 0usize;
        if !trash_batch.is_empty()
            && submit_file_op(fop_kind::TRASH, &trash_batch, &self.trash_dir).is_some()
        {
            submitted += trash_batch.len();
        }
        if !move_batch.is_empty()
            && submit_file_op(fop_kind::MOVE, &move_batch, &target_dir).is_some()
        {
            submitted += move_batch.len();
        }
        if !copy_batch.is_empty()
            && submit_file_op(fop_kind::COPY, &copy_batch, &target_dir).is_some()
        {
            submitted += copy_batch.len();
        }
        let _ = win;
        if submitted > 0 {
            self.had_active_fop = true;
            self.status_note = format!("Queued {} item(s) -> {}", submitted, target_label);
            return true;
        }
        false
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
        if tag == TAG_PROPERTIES {
            self.refresh();
            self.status_note = self.loc.tr("dialog.props.updated", "Properties updated");
            return true;
        }
        if tag == TAG_DELETE {
            let targets = core::mem::take(&mut self.pending_deletes);
            return self.submit_delete_or_trash(targets);
        }
        if tag == TAG_RUN_ADMIN {
            let target = core::mem::take(&mut self.pending_admin_target);
            if !target.is_empty() {
                let _ = spawn_app(&target, "");
                self.status_note = format!("Launched elevated: {}", target);
                return true;
            }
        }
        false
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        let dirty = self.dispatch_pointer(win, PointerEvent::Down { x, y, button });
        if button == 1 && !self.modal.open && !self.ctx_menu.open && self.inline_rename.is_none() {
            let hit_vis = if self.view_grid {
                let grid_vp = self.grid_viewport();
                self.grid.item_at(grid_vp, x, y)
            } else {
                let main_r = self.main_pane_rect();
                self.table.row_at(main_r, x, y)
            };
            if let Some(vis) = hit_vis {
                let sel = self.selected_vis_indices();
                let drag_vis: Vec<usize> = if sel.len() > 1 && sel.contains(&vis) {
                    sel
                } else {
                    vec![vis]
                };
                let mut paths = Vec::with_capacity(drag_vis.len());
                let mut first_name = String::new();
                for dv in drag_vis {
                    if let Some(row) = self.visible_indices.get(dv).and_then(|&i| self.rows.get(i)) {
                        if first_name.is_empty() {
                            first_name = row.entry.name.clone();
                        }
                        paths.push(self.join_path(&row.entry.name));
                    }
                }
                if !paths.is_empty() {
                    let label = if paths.len() == 1 {
                        first_name
                    } else {
                        format!("{} items", paths.len())
                    };
                    self.internal_drag = Some(InternalDrag {
                        paths,
                        label,
                        start_x: x,
                        start_y: y,
                        cur_x: x,
                        cur_y: y,
                        active: false,
                    });
                }
            }
        }
        dirty
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        if let Some(drag) = self.internal_drag.take() {
            let drop_side = self.sidebar_drop_path.take();
            let drop_tbl = self.table.drop_target_row.take();
            let drop_grid = self.grid.drop_target.take();
            if drag.active {
                let target = if let Some((sp, slbl)) = drop_side {
                    Some((sp, slbl))
                } else if let Some(vis) = drop_tbl.or(drop_grid) {
                    self.folder_target_for_vis(vis)
                } else {
                    None
                };
                if let Some((tdir, tlbl)) = target {
                    let _ = self.move_paths_into(&drag.paths, &tdir, &tlbl);
                }
                return true;
            }
        }
        self.dispatch_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        if self.modal.open || self.ctx_menu.open {
            return false;
        }
        let side = self.sidebar_rect();
        if side.w > 0 && side.contains(x, y) {
            let total_h = self.sidebar_content_height();
            self.sidebar_scroll.set_bounds(total_h, side.h);
            return self.sidebar_scroll.scroll_wheel(delta_y, 34);
        }
        if self.view_grid {
            let grid_vp = self.grid_viewport();
            self.grid.scroll_wheel(grid_vp, delta_y)
        } else {
            let main_r = self.main_pane_rect();
            self.table.on_scroll(main_r, delta_y)
        }
    }

    fn onShellCommand(&mut self, _win: &mut ArtanWindow, cmd: i32) -> bool {
        if cmd == shell_cmd::DND_SOURCE_REFRESH {
            let now = uptime_ms();
            self.dnd_refresh_at_ms = Some(now.saturating_add(180));
            self.dnd_refresh_second_ms = Some(now.saturating_add(550));
            return false;
        }
        false
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        let mut dirty = false;
        if let Some(at) = self.dnd_refresh_at_ms {
            if now_ms >= at {
                self.dnd_refresh_at_ms = None;
                self.refresh();
                dirty = true;
            }
        }
        if let Some(at2) = self.dnd_refresh_second_ms {
            if now_ms >= at2 {
                self.dnd_refresh_second_ms = None;
                self.refresh();
                dirty = true;
            }
        }
        if now_ms.saturating_sub(self.last_fop_poll_ms) >= 240 {
            self.last_fop_poll_ms = now_ms;
            if let Some((active, gen)) = file_op_status() {
                let finished = gen != self.last_fop_gen || (self.had_active_fop && active == 0);
                self.last_fop_gen = gen;
                self.had_active_fop = active > 0;
                if finished {
                    self.refresh();
                    dirty = true;
                }
            }
        }
        if now_ms.saturating_sub(self.last_drive_poll_ms) >= 2000 {
            self.last_drive_poll_ms = now_ms;
            let prev_paths: Vec<String> = self.drives.iter().map(|d| d.path.clone()).collect();
            self.refresh_drives();
            let changed = prev_paths.len() != self.drives.len()
                || prev_paths
                    .iter()
                    .zip(self.drives.iter())
                    .any(|(a, b)| a != &b.path);
            if changed {
                if self.cwd().trim_end_matches('/').eq_ignore_ascii_case("/Volumes") {
                    self.refresh();
                }
                dirty = true;
            }
        }
        if self.tooltip.update(now_ms) {
            dirty = true;
        }
        dirty
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        let _ = self.tooltip.clear();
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
                            self.status_note = format!("Created folder: {}", clean);
                        }
                    }
                    return true;
                }
                ModalResult::Confirmed(TAG_DELETE, _) => {
                    let targets = core::mem::take(&mut self.pending_deletes);
                    let _ = self.submit_delete_or_trash(targets);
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

        if self.inline_rename.is_some() {
            if ch == keys::ESC {
                self.inline_rename = None;
                return true;
            }
            if ch == keys::ENTER || ch == '\r' {
                return self.commit_inline_rename();
            }
            let edit_r = self
                .inline_rename
                .as_ref()
                .and_then(|st| self.inline_rename_rect(st.vis_idx));
            if let Some(ref mut st) = self.inline_rename {
                let _ = st.input.handle_key_ex(edit_r, ch);
                return true;
            }
            return true;
        }

        let (_, _, path_r, search_r, _, _) = self.toolbar_rects();
        if self.breadcrumb.editing {
            match self.breadcrumb.handle_key(path_r, ch) {
                BreadcrumbAction::CommittedEdit(val) => {
                    self.commit_path_value(&val);
                    return true;
                }
                BreadcrumbAction::CancelledEdit | BreadcrumbAction::Redraw => return true,
                _ => return false,
            }
        }
        if self.search.focused {
            if ch == keys::ESC {
                self.search.focused = false;
                return true;
            }
            match self.search.handle_key_ex(Some(search_r), ch) {
                WidgetEvent::TextChanged => {
                    self.sort_and_filter();
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }

        match ch {
            '\x0c' => {
                self.enter_path_edit();
                true
            }
            keys::CTRL_F => {
                self.search.focused = true;
                true
            }
            keys::CTRL_T => {
                self.open_new_tab(self.home_dir.clone());
                true
            }
            keys::CTRL_W => {
                if self.tabs.len() > 1 {
                    self.close_tab(self.active_tab);
                    return true;
                }
                false
            }
            keys::ESC => {
                if self.ctx_menu.open {
                    self.ctx_menu.open = false;
                    return true;
                }
                clipboard_clear_if_cut();
                self.sort_and_filter();
                true
            }
            keys::F2 => {
                if let Some(vis) = self.selected_vis_idx() {
                    return self.begin_inline_rename(vis);
                }
                false
            }
            keys::F5 => {
                self.refresh_drives();
                self.refresh();
                self.status_note = format!("Refreshed: {}", self.friendly_path());
                true
            }
            keys::CTRL_A => self.select_all_visible(),
            keys::CTRL_N => self.create_new_folder_inline(),
            keys::CTRL_C => self.copy_selected_files(false),
            keys::CTRL_X => self.copy_selected_files(true),
            keys::CTRL_V => self.paste_into_cwd(win),
            keys::DELETE => self.prompt_delete_selected(win),
            keys::ENTER | '\r' => {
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
            keys::UP | keys::DOWN | keys::LEFT | keys::RIGHT | keys::HOME | keys::END => {
                let count = self.visible_indices.len();
                if count == 0 {
                    return false;
                }
                let cur = self.selected_vis_idx().unwrap_or(0);
                let next = match ch {
                    keys::UP | keys::LEFT => cur.saturating_sub(1),
                    keys::DOWN | keys::RIGHT => (cur + 1).min(count - 1),
                    keys::HOME => 0,
                    keys::END => count - 1,
                    _ => cur,
                };
                self.select_vis_idx(next);
                true
            }
            _ => false,
        }
    }

    fn onSaveState(&mut self) {
        let cur = String::from(self.cwd());
        self.settings.set("cwd", &cur);
        let _ = self.settings.save();
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        self.draw_topbar(canvas, theme);
        self.draw_toolbar(canvas, theme);
        self.draw_sidebar(canvas, theme);

        let main_r = self.main_pane_rect();
        if self.view_grid {
            let grid_vp = self.grid_viewport();
            self.grid.draw(canvas, theme, grid_vp);
            if let Some((x0, y0, x1, y1)) = self.grid_marquee {
                let mbox = normalized_rect(x0, y0, x1, y1);
                if mbox.w > 3 || mbox.h > 3 {
                    canvas.set_clip(Some(grid_vp));
                    canvas.fill_rounded_rect(mbox, 6, theme.accent.with_alpha(52));
                    canvas.stroke_rounded_rect(mbox, 6, theme.accent.with_alpha(215));
                    canvas.set_clip(None);
                }
            }
        } else {
            self.draw_details_table(canvas, theme);
        }

        // Windows-style inline rename editor directly over the active item
        if let Some(ref st) = self.inline_rename {
            if let Some(edit_r) = self.inline_rename_rect(st.vis_idx) {
                let clip_bounds = if self.view_grid {
                    self.grid_viewport()
                } else {
                    self.table.rows_rect(main_r)
                };
                let clipped = edit_r.intersect(clip_bounds);
                if clipped.w > 24 && clipped.h > 16 {
                    let solid_bg = if theme.is_light {
                        Color::rgb(255, 255, 255)
                    } else {
                        theme.surface.with_alpha(248)
                    };
                    canvas.fill_rounded_rect(clipped, 7, solid_bg);
                    st.input.draw(canvas, theme, clipped);
                }
            }
        }

        // Translucent floating drag badge when dragging files internally into a folder/sidebar
        if let Some(ref drag) = self.internal_drag {
            if drag.active {
                let target_hint = self
                    .sidebar_drop_path
                    .as_ref()
                    .map(|(_, l)| l.clone())
                    .or_else(|| {
                        self.table
                            .drop_target_row
                            .or(self.grid.drop_target)
                            .and_then(|vis| self.folder_target_for_vis(vis).map(|(_, l)| l))
                    });
                let text = match target_hint {
                    Some(ref dst) => format!("{} -> {}", drag.label, dst),
                    None => drag.label.clone(),
                };
                let tw = Canvas::measure_text(&text, 1).clamp(64, 280);
                let pw = tw + 36;
                let ph = 30;
                let px = (drag.cur_x + 14).clamp(6, (self.width - pw - 6).max(6));
                let py = (drag.cur_y + 12).clamp(6, (self.height - ph - 6).max(6));
                let pr = Rect::new(px, py, pw, ph);
                let pbg = if theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(232)
                } else {
                    theme.surface_alt.with_alpha(228)
                };
                canvas.fill_rounded_rect(pr, 9, pbg);
                canvas.stroke_rounded_rect(pr, 9, theme.accent.with_alpha(220));
                draw_icon(canvas, theme, IconId::Folder, pr.x + 8, pr.y + 7, 16, 255);
                canvas.draw_text_px(
                    pr.x + 28,
                    pr.y + 7,
                    &text,
                    theme.text_primary,
                    13,
                    (pr.w - 34).max(24),
                );
            }
        }

        self.draw_footer(canvas, theme);
        self.ctx_menu.draw(canvas, theme);
        self.modal.draw(canvas, theme, &self.ui);
        if !self.ctx_menu.open && !self.modal.open {
            self.tooltip
                .draw(canvas, theme, Rect::new(0, 0, self.width, self.height));
        }
    }
}

fn run(args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.filemanager",
            title: "File Manager",
            width: 940,
            height: 580,
            min_width: 640,
            min_height: 420,
        },
        FileManagerWindow::new(args),
    )
}
