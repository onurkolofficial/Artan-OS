//! # File Manager Navigation, Tabs, Filtering & Thumbnails Controller (`src/controllers/nav_controller.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{
    clipboard_get_files, image_decode, is_archive_extension, is_audio_extension,
    is_image_extension, is_text_extension, is_video_extension, list_dir_entries, read_file,
    stat_path, VfsEntry,
};
use libartan_ui::{GridItem, IconId, Rect, SortDirection, TableColSpec, TableRowData};

use crate::app::FileManagerWindow;
use crate::data::fs_service::{
    format_bytes, is_hidden_system_volume, is_same_or_descendant, parent_dir_of,
    parse_size_fallback,
};
use crate::id;
use crate::models::file_model::*;

impl FileManagerWindow {
    pub(crate) fn toolbar_rects(&self) -> (Rect, [Rect; 4], Rect, Rect, [Rect; 3], Option<Rect>) {
        let bar = self.tree.rectOf(id::TOOLBAR);
        let nav = [
            self.tree.rectOf(id::BTN_BACK),
            self.tree.rectOf(id::BTN_FWD),
            self.tree.rectOf(id::BTN_UP),
            self.tree.rectOf(id::BTN_REFRESH),
        ];
        let path_r = self.tree.rectOf(id::PATH_BAR);
        let search_r = self.tree.rectOf(id::SEARCH_INPUT);
        let right_btns = [
            self.tree.rectOf(id::BTN_TABLE_VIEW),
            self.tree.rectOf(id::BTN_GRID_VIEW),
            self.tree.rectOf(id::BTN_MORE_MENU),
        ];
        let et = if self.tree.isVisible(id::BTN_EMPTY_TRASH) {
            Some(self.tree.rectOf(id::BTN_EMPTY_TRASH))
        } else {
            None
        };
        (bar, nav, path_r, search_r, right_btns, et)
    }

    pub(crate) fn cwd(&self) -> &str {
        self.tabs
            .get(self.active_tab)
            .map(|t| t.cwd.as_str())
            .unwrap_or("/")
    }

    #[inline]
    pub(crate) fn in_trash(&self) -> bool {
        self.cwd().trim_end_matches('/') == self.trash_dir
    }

    pub(crate) fn places(&self) -> Vec<SidebarPlace> {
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

    pub(crate) fn system_places(&self) -> Vec<SidebarPlace> {
        vec![SidebarPlace {
            label: self.loc.tr("filemanager.drive.apps", "System Apps"),
            path: String::from("/System/Apps"),
            icon: IconId::Package,
        }]
    }

    pub(crate) fn sidebar_content_height(&self) -> i32 {
        let places_n = self.places().len() as i32;
        let drives_n = self.drives.len() as i32;
        let sys_n = self.system_places().len() as i32;
        30 + places_n * 34 + 32 + drives_n * 34 + 32 + sys_n * 34 + 8
    }

    #[inline]
    pub(crate) fn sidebar_scrollbar_track(side: Rect) -> Rect {
        Rect::new(side.right() - 8, side.y + 4, 5, (side.h - 8).max(16))
    }

    pub(crate) fn refresh_drives(&mut self) {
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

    pub(crate) fn tab_display_name(&self, path: &str) -> String {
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

    pub(crate) fn friendly_path(&self) -> String {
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

    pub(crate) fn save_active_tab_view(&mut self) {
        if let Some(t) = self.tabs.get_mut(self.active_tab) {
            t.scroll_offset = self.table.scroll.offset;
        }
    }

    pub(crate) fn navigate_to(&mut self, dest: String, push_history: bool) {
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
        self.rebuild_layout();
        self.refresh();
    }

    pub(crate) fn navigate_back(&mut self) {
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

    pub(crate) fn navigate_forward(&mut self) {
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

    pub(crate) fn navigate_up(&mut self) {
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

    pub(crate) fn open_new_tab(&mut self, dir: String) {
        if self.tabs.len() >= MAX_TABS {
            return;
        }
        self.save_active_tab_view();
        self.settings_open = false;
        self.inline_rename = None;
        self.grid_marquee = None;
        self.tabs.push(FmTab::new(dir));
        self.active_tab = self.tabs.len() - 1;
        self.table.scroll.offset = 0;
        self.table.clear_selection();
        self.grid.selected = None;
        self.grid.multi_selected.clear();
        self.rebuild_layout();
        let zone = self.tree.rectOf(id::TAB_STRIP);
        self.tab_strip
            .ensure_visible(zone, self.tabs.len(), self.active_tab, self.tabs.len() < MAX_TABS);
        self.refresh();
    }

    pub(crate) fn switch_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() || idx == self.active_tab {
            return;
        }
        self.save_active_tab_view();
        self.settings_open = false;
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
        self.rebuild_layout();
        let zone = self.tree.rectOf(id::TAB_STRIP);
        self.tab_strip
            .ensure_visible(zone, self.tabs.len(), self.active_tab, self.tabs.len() < MAX_TABS);
        self.refresh();
    }

    pub(crate) fn close_tab(&mut self, idx: usize) {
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
        self.rebuild_layout();
        let zone = self.tree.rectOf(id::TAB_STRIP);
        self.tab_strip
            .ensure_visible(zone, self.tabs.len(), self.active_tab, self.tabs.len() < MAX_TABS);
        self.refresh();
    }

    pub(crate) fn join_path(&self, name: &str) -> String {
        let cur = self.cwd();
        if cur == "/" {
            format!("/{}", name)
        } else {
            format!("{}/{}", cur.trim_end_matches('/'), name)
        }
    }

    pub(crate) fn file_meta(&self, ent: &VfsEntry) -> (String, IconId) {
        if ent.is_dir {
            return (self.loc.tr("filemanager.type.folder", "Folder"), IconId::Folder);
        }
        let low = ent.name.to_ascii_lowercase();
        if low.ends_with(".artapp") {
            (self.loc.tr("filemanager.type.app", "Application"), IconId::Package)
        } else if low.ends_with(".artsc") {
            (self.loc.tr("filemanager.type.script", "Artan Script"), IconId::FileScript)
        } else if low.ends_with(".artdrv") {
            (self.loc.tr("filemanager.type.driver", "System Driver"), IconId::DeviceManager)
        } else if low.ends_with(".artcut") {
            (self.loc.tr("filemanager.type.shortcut", "Shortcut"), IconId::Rocket)
        } else if low.ends_with(".pdf") {
            (self.loc.tr("filemanager.type.document", "PDF Document"), IconId::FilePdf)
        } else if is_image_extension(&low) {
            (self.loc.tr("filemanager.type.image", "Image"), IconId::FileImage)
        } else if is_video_extension(&low) {
            (self.loc.tr("filemanager.type.video", "Video"), IconId::FileVideo)
        } else if is_audio_extension(&low) {
            (self.loc.tr("filemanager.type.audio", "Audio"), IconId::Audio)
        } else if is_archive_extension(&low) {
            (self.loc.tr("filemanager.type.archive", "Archive"), IconId::Package)
        } else if low.ends_with(".rs")
            || low.ends_with(".py")
            || low.ends_with(".js")
            || low.ends_with(".c")
            || low.ends_with(".h")
            || low.ends_with(".sh")
            || low.ends_with(".json")
            || low.ends_with(".toml")
            || low.ends_with(".xml")
            || low.ends_with(".html")
            || low.ends_with(".css")
            || low.ends_with(".yaml")
            || low.ends_with(".yml")
        {
            (self.loc.tr("filemanager.type.document", "Source Code"), IconId::FileCode)
        } else if is_text_extension(&low) {
            (self.loc.tr("filemanager.type.document", "Text Document"), IconId::FileText)
        } else {
            (self.loc.tr("filemanager.type.file", "File"), IconId::FileBinary)
        }
    }

    pub(crate) fn refresh(&mut self) {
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

    pub(crate) fn sort_and_filter(&mut self) {
        let asc = self.table.sort_dir == SortDirection::Ascending;
        let col = self.table.sort_col.unwrap_or(0);
        let folders_first = self.prefs.folders_first;
        self.rows.sort_by(|a, b| {
            // Keep directories grouped cleanly on top when enabled
            if folders_first {
                match (a.entry.is_dir, b.entry.is_dir) {
                    (true, false) => return core::cmp::Ordering::Less,
                    (false, true) => return core::cmp::Ordering::Greater,
                    _ => {}
                }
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

    pub(crate) fn rebuild_table_rows(&mut self) {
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

    pub(crate) fn table_col_labels(&self) -> (String, String, String, String) {
        (
            self.loc.tr("filemanager.col.name", "Name"),
            self.loc.tr("filemanager.col.type", "Type"),
            self.loc.tr("filemanager.col.modified", "Modified Date"),
            self.loc.tr("filemanager.col.size", "Size"),
        )
    }

    pub(crate) fn table_col_specs<'a>(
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

    pub(crate) fn lookup_thumb(&mut self, full_path: &str) -> Option<(u32, u32, Vec<u32>)> {
        if let Some(pos) = self.thumb_cache.iter().position(|(p, _, _, _)| p == full_path) {
            // Move accessed entry to the MRU tail so active folder thumbnails stay hot.
            let entry = self.thumb_cache.remove(pos);
            let res = (entry.1, entry.2, entry.3.clone());
            self.thumb_cache.push(entry);
            return Some(res);
        }
        let mut buf = vec![0u32; 112 * 68];
        let meta = image_decode(full_path, 112, 68, &mut buf)?;
        let n = (meta.width as usize) * (meta.height as usize);
        if n == 0 || n > buf.len() {
            return None;
        }
        let px = buf[..n].to_vec();
        let cap = self.prefs.thumb_cache_limit.clamp(8, 64) as usize;
        while self.thumb_cache.len() >= cap {
            self.thumb_cache.remove(0);
        }
        self.thumb_cache
            .push((String::from(full_path), meta.width, meta.height, px.clone()));
        Some((meta.width, meta.height, px))
    }

    pub(crate) fn rebuild_grid_items(&mut self) {
        let vis = self.visible_indices.clone();
        let mut grid_items = Vec::with_capacity(vis.len());
        let theme = libartan_ui::current_theme();
        for &orig in &vis {
            let row = self.rows[orig].clone();
            let full = self.join_path(&row.entry.name);
            if self.prefs.show_thumbnails && !row.entry.is_dir && is_image_extension(&row.entry.name) {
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
    pub(crate) fn selected_vis_idx(&self) -> Option<usize> {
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

    pub(crate) fn selected_vis_indices(&self) -> Vec<usize> {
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

    pub(crate) fn sync_tab_selection(&mut self) {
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

    pub(crate) fn set_selected_vis_idx(&mut self, idx: Option<usize>) {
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

    pub(crate) fn select_vis_idx(&mut self, vis_idx: usize) {
        self.set_selected_vis_idx(Some(vis_idx));
        let main_r = self.tree.rectOf(id::MAIN_PANE);
        self.table.ensure_visible(vis_idx, main_r);
    }

    pub(crate) fn select_all_visible(&mut self) -> bool {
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

    pub(crate) fn select_by_name(&mut self, name: &str) {
        if let Some(vis) = self.visible_indices.iter().position(|&orig| {
            self.rows
                .get(orig)
                .map(|r| r.entry.name.eq_ignore_ascii_case(name))
                .unwrap_or(false)
        }) {
            self.select_vis_idx(vis);
        }
    }

    pub(crate) fn selected_entry(&self) -> Option<VfsEntry> {
        let vis = self.selected_vis_idx()?;
        let orig = *self.visible_indices.get(vis)?;
        self.rows.get(orig).map(|r| r.entry.clone())
    }

    pub(crate) fn selected_entries(&self) -> Vec<VfsEntry> {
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

    pub(crate) fn folder_target_for_vis(&self, vis: usize) -> Option<(String, String)> {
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

    pub(crate) fn sidebar_hit_path(&self, x: i32, y: i32) -> Option<(String, String)> {
        let side_r = self.tree.rectOf(id::SIDEBAR);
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

    pub(crate) fn can_drop_paths_into(&self, paths: &[String], target_dir: &str) -> bool {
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

}
