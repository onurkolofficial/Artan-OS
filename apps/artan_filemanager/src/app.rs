//! # File Manager Application Window Bridge (`src/app.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan::{
    clipboard_clear_if_cut, clipboard_mime, create_dir, cursor_kind, file_op_status, fop_kind,
    shell_cmd, spawn_app, stat_path, submit_file_op, sync, uptime_ms,
};
use libartan_ui::{
    ctrl_held, keys, shift_held, AppHandler, ArtanApp, ArtanWindow, Breadcrumb, BreadcrumbAction,
    Canvas, ContextMenuState, CsdState, DragRegionState, GridView, ModalDialog, ModalResult,
    NumberInput, PointerEvent, Rect, ScrollState, SortDirection, TabStrip, TableView, TextInput,
    Theme, Tooltip, UiState, ViewTree, WidgetEvent, WindowConfig, CSD_HEADER_H,
};

use crate::data::fs_service::{active_user_home_and_admin, is_same_or_descendant, parent_dir_of};
use crate::id;
use crate::layouts::fm_layout::FmLayout;
use crate::models::file_model::*;
use crate::views::settings_view;

pub(crate) struct FileManagerWindow {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) home_dir: String,
    pub(crate) trash_dir: String,
    pub(crate) launched_as_admin: bool,
    pub(crate) tabs: Vec<FmTab>,
    pub(crate) active_tab: usize,
    pub(crate) tab_strip: TabStrip,
    pub(crate) rows: Vec<FileRow>,
    pub(crate) visible_indices: Vec<usize>,
    pub(crate) table: TableView,
    pub(crate) grid: GridView,
    pub(crate) grid_marquee: Option<(i32, i32, i32, i32)>,
    pub(crate) grid_marquee_base: Vec<usize>,
    pub(crate) grid_marquee_additive: bool,
    pub(crate) grid_anchor: Option<usize>,
    pub(crate) grid_pending_collapse: Option<usize>,
    pub(crate) view_grid: bool,
    pub(crate) show_hidden: bool,
    pub(crate) breadcrumb: Breadcrumb,
    pub(crate) tooltip: Tooltip,
    pub(crate) search: TextInput,
    pub(crate) thumb_cache: Vec<(String, u32, u32, Vec<u32>)>,
    pub(crate) drives: Vec<SidebarPlace>,
    pub(crate) sidebar_scroll: ScrollState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) modal: ModalDialog,
    pub(crate) loc: LocaleCatalog,
    pub(crate) settings: AppSettings,
    pub(crate) prefs: FmPrefs,
    pub(crate) settings_open: bool,
    pub(crate) settings_cat: FmSettingsCat,
    pub(crate) settings_scroll: ScrollState,
    pub(crate) cache_cleared_note: bool,
    pub(crate) num_grid_tile: NumberInput,
    pub(crate) num_row_height: NumberInput,
    pub(crate) num_cache_limit: NumberInput,
    pub(crate) internal_drag: Option<InternalDrag>,
    pub(crate) sidebar_drop_path: Option<(String, String)>,
    pub(crate) inline_rename: Option<InlineRenameState>,
    pub(crate) pending_deletes: Vec<String>,
    pub(crate) pending_admin_target: String,
    pub(crate) dnd_refresh_at_ms: Option<u64>,
    pub(crate) dnd_refresh_second_ms: Option<u64>,
    pub(crate) last_drive_poll_ms: u64,
    pub(crate) last_fop_poll_ms: u64,
    pub(crate) last_fop_gen: u64,
    pub(crate) had_active_fop: bool,
    pub(crate) ctx_drive_path: Option<String>,
    pub(crate) ctx_ext_actions: Vec<(u32, String, String)>,
    pub(crate) status_note: String,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) tree: ViewTree,
}

impl FileManagerWindow {
    fn parse_initial_args(raw: &str) -> (bool, String) {
        let trimmed = raw.trim();
        if trimmed == "--admin" {
            return (true, String::new());
        }
        if let Some(rest) = trimmed.strip_prefix("--admin ") {
            return (true, String::from(rest.trim()));
        }
        if let Some(rest) = trimmed.strip_suffix(" --admin") {
            return (true, String::from(rest.trim()));
        }
        (false, String::from(trimmed))
    }

    fn new(initial_arg: &str) -> Self {
        let settings = AppSettings::load("artan.filemanager");
        let prefs = FmPrefs::load(&settings);
        let (want_admin, clean_arg) = Self::parse_initial_args(initial_arg);
        let (home_dir, admin_active) = active_user_home_and_admin();
        let launched_as_admin = want_admin && admin_active;
        let trash_dir = format!("{}/.Trash", home_dir);
        let start = if clean_arg.starts_with('/') {
            clean_arg
        } else {
            match prefs.startup_mode {
                StartupFolderMode::Home => home_dir.clone(),
                StartupFolderMode::System => String::from("/"),
                StartupFolderMode::Last => settings.get("cwd").unwrap_or(&home_dir).into(),
            }
        };
        let loc = LocaleCatalog::for_current_app("artan.filemanager");
        let empty = loc.tr("filemanager.empty_dir", "This folder is empty.");
        let ph = loc.tr("filemanager.search_placeholder", "Search files... (Ctrl+F)");
        let mut search = TextInput::new(&ph).with_max_len(48);
        search.leading_icon = Some("search");
        search.show_clear_btn = true;

        let mut table = TableView::new()
            .with_multi_select(true)
            .with_empty_text(empty.clone());
        table.row_height = prefs.table_row_height;
        table.sort_col = Some(prefs.default_sort_col.min(3));
        table.sort_dir = if prefs.default_sort_asc {
            SortDirection::Ascending
        } else {
            SortDirection::Descending
        };
        let grid_cell_h = (prefs.grid_tile_size * 4 / 5).max(84);
        let grid = GridView::new()
            .with_cell_size(prefs.grid_tile_size, grid_cell_h, 10)
            .with_empty_text(empty);

        let num_grid_tile = NumberInput::new(prefs.grid_tile_size, 96, 200)
            .with_step(8)
            .with_suffix("px");
        let num_row_height = NumberInput::new(prefs.table_row_height, 28, 52)
            .with_step(2)
            .with_suffix("px");
        let num_cache_limit = NumberInput::new(prefs.thumb_cache_limit, 8, 64).with_step(4);
        let init_view_grid = prefs.default_grid_view;
        let init_show_hidden = prefs.show_hidden;

        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            home_dir,
            trash_dir,
            launched_as_admin,
            tabs: vec![FmTab::new(start)],
            active_tab: 0,
            tab_strip: TabStrip::new(id::TAB_STRIP),
            rows: Vec::new(),
            visible_indices: Vec::new(),
            table,
            grid,
            grid_marquee: None,
            grid_marquee_base: Vec::new(),
            grid_marquee_additive: false,
            grid_anchor: None,
            grid_pending_collapse: None,
            view_grid: init_view_grid,
            show_hidden: init_show_hidden,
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
            prefs,
            settings_open: false,
            settings_cat: FmSettingsCat::Appearance,
            settings_scroll: ScrollState::new(),
            cache_cleared_note: false,
            num_grid_tile,
            num_row_height,
            num_cache_limit,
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
            ctx_ext_actions: Vec::new(),
            status_note: String::new(),
            width: 940,
            height: 580,
            tree: ViewTree::new(),
        };
        let _ = create_dir(&s.trash_dir);
        s.refresh_drives();
        s.rebuild_layout();
        s.refresh();
        s
    }

    pub(crate) fn admin_badge_width(&self) -> i32 {
        if !self.launched_as_admin {
            return 0;
        }
        let lbl = self.loc.tr("filemanager.admin_badge", "Admin");
        (Canvas::measure_text_px(&lbl, 13) + 34).clamp(68, 124)
    }

    pub(crate) fn sync_window_title(&self, win: &ArtanWindow) {
        let title = if self.launched_as_admin {
            self.loc
                .tr("filemanager.title_admin", "File Manager (Administrator)")
        } else {
            self.loc.tr("filemanager.title", "File Manager")
        };
        win.setTitle(&title);
    }

    #[inline]
    pub(crate) fn rebuild_layout(&mut self) {
        let in_tr = self.in_trash();
        let badge_w = self.admin_badge_width();
        FmLayout::build(&mut self.tree, self.width, self.height, in_tr, badge_w);
    }

    #[inline]
    pub(crate) fn settings_area(&self) -> Rect {
        Rect::new(
            10,
            CSD_HEADER_H + 8,
            (self.width - 20).max(160),
            (self.height - CSD_HEADER_H - 16).max(120),
        )
    }

    pub(crate) fn apply_prefs_live(&mut self) {
        self.view_grid = self.prefs.default_grid_view;
        self.show_hidden = self.prefs.show_hidden;
        self.table.row_height = self.prefs.table_row_height.clamp(28, 52);
        self.grid.min_cell_w = self.prefs.grid_tile_size.clamp(96, 200);
        self.grid.cell_h = (self.grid.min_cell_w * 4 / 5).max(84);
        self.table.sort_col = Some(self.prefs.default_sort_col.min(3));
        self.table.sort_dir = if self.prefs.default_sort_asc {
            SortDirection::Ascending
        } else {
            SortDirection::Descending
        };
        let cap = self.prefs.thumb_cache_limit.clamp(8, 64) as usize;
        while self.thumb_cache.len() > cap {
            self.thumb_cache.remove(0);
        }
        self.prefs.save(&mut self.settings);
        self.refresh();
    }
}

impl AppHandler for FileManagerWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        self.rebuild_layout();
        self.sync_window_title(win);
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.search.placeholder = self
            .loc
            .tr("filemanager.search_placeholder", "Search files... (Ctrl+F)");
        let empty = self.loc.tr("filemanager.empty_dir", "This folder is empty.");
        self.table.empty_text = empty.clone();
        self.grid.empty_text = empty;
        self.rebuild_layout();
        self.sync_window_title(win);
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
        self.rebuild_layout();
        let zone = self.tree.rectOf(id::TAB_STRIP);
        self.tab_strip
            .ensure_visible(zone, self.tabs.len(), self.active_tab, self.tabs.len() < MAX_TABS);
        self.table.scroll.clamp();
        let side = self.tree.rectOf(id::SIDEBAR);
        if side.w > 0 {
            let total_h = self.sidebar_content_height();
            self.sidebar_scroll.set_bounds(total_h, side.h);
        }
        self.sidebar_scroll.clamp();
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, left_held: bool) -> bool {
        if left_held
            && !self.settings_open
            && !self.modal.open
            && !self.ctx_menu.open
            && self.inline_rename.is_none()
        {
            if let Some(ref mut drag) = self.internal_drag {
                drag.cur_x = x;
                drag.cur_y = y;
                if !drag.active && (x - drag.start_x).abs() + (y - drag.start_y).abs() >= 8 {
                    drag.active = true;
                    self.table.cancel_pending_collapse();
                    self.grid_pending_collapse = None;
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
                        let grid_vp = self.tree.rectOf(id::GRID_VIEWPORT);
                        if let Some(vis) = self.grid.item_at(grid_vp, x, y) {
                            if let Some((fdir, _)) = self.folder_target_for_vis(vis) {
                                if self.can_drop_paths_into(&paths, &fdir) {
                                    self.grid.drop_target = Some(vis);
                                }
                            }
                        }
                    } else {
                        let main_r = self.tree.rectOf(id::MAIN_PANE);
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
                let grid_vp = self.tree.rectOf(id::GRID_VIEWPORT);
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
                let main_r = self.tree.rectOf(id::MAIN_PANE);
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

        if !target_is_trash
            && (!move_batch.is_empty() || !copy_batch.is_empty())
            && !self.ensure_write_permission(win, &target_dir)
        {
            return true;
        }
        for src in trash_batch.iter().chain(move_batch.iter()) {
            if !self.ensure_write_permission(win, src) {
                return true;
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
                let _ = spawn_app(&target, "--admin");
                self.status_note = format!("Launched elevated: {}", target);
                return true;
            }
        }
        false
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        let dirty = self.dispatch_pointer(win, PointerEvent::Down { x, y, button });
        if button == 1
            && !self.settings_open
            && !ctrl_held()
            && !shift_held()
            && !self.modal.open
            && !self.ctx_menu.open
            && self.inline_rename.is_none()
        {
            let hit_vis = if self.view_grid {
                let grid_vp = self.tree.rectOf(id::GRID_VIEWPORT);
                self.grid.item_at(grid_vp, x, y)
            } else {
                let main_r = self.tree.rectOf(id::MAIN_PANE);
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
                    let _ = self.move_paths_into(win, &drag.paths, &tdir, &tlbl);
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
        if y >= 0 && y < CSD_HEADER_H {
            let zone = self.tree.rectOf(id::TAB_STRIP);
            return self.tab_strip.scroll_wheel(
                zone,
                self.tabs.len(),
                self.tabs.len() < MAX_TABS,
                x,
                y,
                delta_y,
            );
        }
        if self.settings_open {
            let area = self.settings_area();
            let (dirty, prefs_changed) = settings_view::scroll_settings_wheel(
                area,
                self.settings_cat,
                &mut self.prefs,
                &mut self.num_grid_tile,
                &mut self.num_row_height,
                &mut self.num_cache_limit,
                &mut self.settings_scroll,
                x,
                y,
                delta_y,
            );
            if prefs_changed {
                self.apply_prefs_live();
            }
            return dirty;
        }
        let side = self.tree.rectOf(id::SIDEBAR);
        if side.w > 0 && side.contains(x, y) {
            let total_h = self.sidebar_content_height();
            self.sidebar_scroll.set_bounds(total_h, side.h);
            return self.sidebar_scroll.scroll_wheel(delta_y, 34);
        }
        if self.view_grid {
            let grid_vp = self.tree.rectOf(id::GRID_VIEWPORT);
            self.grid.scroll_wheel(grid_vp, delta_y)
        } else {
            let main_r = self.tree.rectOf(id::MAIN_PANE);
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
                    let cur = String::from(self.cwd());
                    if !self.ensure_write_permission(win, &cur) {
                        return true;
                    }
                    let clean = name.trim().trim_matches('/');
                    if !clean.is_empty() {
                        let p = self.join_path(clean);
                        if create_dir(&p) {
                            let _ = sync();
                            self.refresh();
                            self.status_note = format!("Created folder: {}", clean);
                        } else {
                            self.notify_write_failed(win, &cur);
                        }
                    }
                    return true;
                }
                ModalResult::Confirmed(TAG_ADMIN_WARN, _) => return true,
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

        if ch == ',' && ctrl_held() {
            self.settings_open = !self.settings_open;
            self.cache_cleared_note = false;
            self.internal_drag = None;
            return true;
        }

        if self.settings_open {
            let (consumed, prefs_changed) = settings_view::handle_settings_key(
                &mut self.prefs,
                self.settings_cat,
                &mut self.num_grid_tile,
                &mut self.num_row_height,
                &mut self.num_cache_limit,
                ch,
            );
            if prefs_changed {
                self.apply_prefs_live();
            }
            if consumed {
                return true;
            }
            if ch == keys::ESC {
                self.settings_open = false;
                return true;
            }
            return false;
        }

        if self.inline_rename.is_some() {
            if ch == keys::ESC {
                self.inline_rename = None;
                return true;
            }
            if ch == keys::ENTER || ch == '\r' {
                return self.commit_inline_rename(win);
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
                    return self.begin_inline_rename(win, vis);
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
            keys::CTRL_N => self.create_new_folder_inline(win),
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
        self.render_main(canvas, theme);
    }
}

pub fn run(args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.filemanager",
            title: "File Manager",
            width: 940,
            height: 580,
            min_width: 600,
            min_height: 380,
        },
        FileManagerWindow::new(args),
    )
}
