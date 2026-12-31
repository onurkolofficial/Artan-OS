//! # File Manager Operations, Inline Rename, Clipboard & Context Menu Controller (`src/controllers/ops_controller.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{
    clipboard_clear_if_cut, clipboard_get_files, clipboard_set_files, create_dir, fop_kind,
    is_editable_text_or_script, list_dir_entries, move_tree, path_exists, read_file,
    read_file_vec, remove, rename_path, shell_open_path, spawn_app, stat_path, submit_file_op,
    sync, uptime_ms, write_file, VfsEntry,
};
use libartan_ui::{ArtanWindow, BreadcrumbItem, IconId, MenuEntry, Rect, TextInput, WidgetId};

use crate::app::FileManagerWindow;
use crate::data::fs_service::{
    is_hidden_system_volume, is_same_or_descendant, normalize_vfs_path, parent_dir_of,
};
use crate::id;
use crate::models::file_model::*;

impl FileManagerWindow {
    /// Returns `true` when mutating `path` requires File Manager to run in
    /// Administrator mode (`/` system root, `/System`, `/Boot`, `/Data` outside
    /// `/Data/Temp`, `/Artan` outside own home directory, `/Volumes` root, and
    /// hidden EFI system partitions).
    pub(crate) fn requires_admin_for_path(&self, path: &str) -> bool {
        let norm = normalize_vfs_path(path);
        let home = normalize_vfs_path(&self.home_dir);
        if is_same_or_descendant(&home, &norm) {
            return false;
        }
        if is_same_or_descendant("/Data/Temp", &norm) {
            return false;
        }
        if norm.len() > 9 && norm[..9].eq_ignore_ascii_case("/Volumes/") {
            let rest = &norm[9..];
            let vol = rest.split('/').next().unwrap_or("");
            if !vol.is_empty() && !is_hidden_system_volume(vol) {
                return false;
            }
        }
        true
    }

    /// Ensures the current File Manager session has permission to modify
    /// `target_path`. When blocked, displays a native Security warning dialog
    /// and updates the footer status note.
    pub(crate) fn ensure_write_permission(&mut self, win: &ArtanWindow, target_path: &str) -> bool {
        if !self.requires_admin_for_path(target_path) || self.launched_as_admin {
            return true;
        }
        let disp = normalize_vfs_path(target_path);
        let title = self
            .loc
            .tr("filemanager.admin_required_title", "Administrator Privileges Required");
        let body = self.loc.tr_fmt(
            "filemanager.admin_required_body",
            "Administrator privileges are required to modify '{path}'. Launch File Manager with 'Run as Administrator'.",
            &[("path", &disp)],
        );
        let status = self
            .loc
            .tr("filemanager.admin_required_status", "Administrator privileges required");
        let ok_lbl = self.loc.tr("common.ok", "OK");
        self.status_note = status;
        if !win.messageDialog(TAG_ADMIN_WARN, 4, &title, &body) {
            self.modal.open_confirm(TAG_ADMIN_WARN, &title, &body, &ok_lbl);
        }
        false
    }

    /// Displays a localized warning dialog when the kernel rejects a write
    /// operation (e.g. immutable `/Boot` or `/System/Apps`, or read-only NTFS).
    pub(crate) fn notify_write_failed(&mut self, win: &ArtanWindow, target_path: &str) {
        let disp = normalize_vfs_path(target_path);
        let title = self
            .loc
            .tr("filemanager.write_failed_title", "Action Not Permitted");
        let body = self.loc.tr_fmt(
            "filemanager.write_failed_body",
            "Cannot modify '{path}'. This location is read-only or write-protected by the system.",
            &[("path", &disp)],
        );
        let ok_lbl = self.loc.tr("common.ok", "OK");
        self.status_note = title.clone();
        if !win.messageDialog(TAG_ADMIN_WARN, 1, &title, &body) {
            self.modal.open_confirm(TAG_ADMIN_WARN, &title, &body, &ok_lbl);
        }
    }

    pub(crate) fn move_paths_into(
        &mut self,
        win: &ArtanWindow,
        paths: &[String],
        target_dir: &str,
        target_label: &str,
    ) -> usize {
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
        if !target_is_trash && !self.ensure_write_permission(win, target_dir) {
            return 0;
        }
        for src in &valid {
            if !self.ensure_write_permission(win, src) {
                return 0;
            }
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

    pub(crate) fn submit_delete_or_trash(&mut self, targets: Vec<String>) -> bool {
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

    pub(crate) fn restore_from_trash(&mut self, win: &ArtanWindow, name: &str) -> bool {
        let src = format!("{}/{}", self.trash_dir, name);
        let info = format!("{}.trashinfo", src);
        let orig_path = read_file_vec(&info)
            .and_then(|b| core::str::from_utf8(&b).ok().map(String::from))
            .and_then(|txt| {
                txt.lines()
                    .find_map(|l| l.strip_prefix("orig=").map(|v| String::from(v.trim())))
            })
            .unwrap_or_else(|| format!("{}/{}", self.home_dir, name));
        if !self.ensure_write_permission(win, &orig_path) {
            return false;
        }
        if move_tree(&src, &orig_path) {
            let _ = remove(&info);
            let _ = sync();
            self.status_note = format!("Restored -> {}", orig_path);
            return true;
        }
        self.notify_write_failed(win, &orig_path);
        false
    }

    pub(crate) fn empty_trash(&mut self) {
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

    pub(crate) fn inline_rename_rect(&self, vis_idx: usize) -> Option<Rect> {
        if vis_idx >= self.visible_indices.len() {
            return None;
        }
        if self.view_grid {
            let grid_vp = self.tree.rectOf(id::GRID_VIEWPORT);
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
            let main_r = self.tree.rectOf(id::MAIN_PANE);
            let labels = self.table_col_labels();
            let cols = self.table_col_specs(main_r.w, &labels);
            let cell = self.table.cell_rect(main_r, vis_idx, 0, &cols)?;
            let x = cell.x + 40;
            let w = (cell.w - 48).clamp(112, 360);
            Some(Rect::new(x, cell.y + (cell.h - 28) / 2, w, 28))
        }
    }

    pub(crate) fn begin_inline_rename(&mut self, win: &ArtanWindow, vis_idx: usize) -> bool {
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
        let target = self.join_path(&ent.name);
        if !self.ensure_write_permission(win, &target) {
            return true;
        }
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

    pub(crate) fn commit_inline_rename(&mut self, win: &ArtanWindow) -> bool {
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
        if !self.ensure_write_permission(win, &old_full)
            || !self.ensure_write_permission(win, &new_full)
        {
            return true;
        }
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
            self.notify_write_failed(win, &old_full);
        }
        true
    }

    pub(crate) fn create_new_folder_inline(&mut self, win: &ArtanWindow) -> bool {
        if self.in_trash() {
            return false;
        }
        let cur = String::from(self.cwd());
        if !self.ensure_write_permission(win, &cur) {
            return true;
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
                self.begin_inline_rename(win, vis);
            }
            self.status_note = format!("Created folder: {}", cand);
            return true;
        }
        self.notify_write_failed(win, &cur);
        true
    }

    pub(crate) fn create_new_text_file_inline(&mut self, win: &ArtanWindow) -> bool {
        if self.in_trash() {
            return false;
        }
        let cur = String::from(self.cwd());
        if !self.ensure_write_permission(win, &cur) {
            return true;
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
                self.begin_inline_rename(win, vis);
            }
            self.status_note = format!("Created file: {}", cand);
            return true;
        }
        self.notify_write_failed(win, &cur);
        true
    }

    pub(crate) fn open_terminal_at(&mut self, dir: &str) {
        let target = if dir.trim().is_empty() { "/" } else { dir.trim() };
        let arg = if self.launched_as_admin {
            format!("--admin {}", target)
        } else {
            String::from(target)
        };
        match spawn_app("/System/Apps/terminal.artapp", &arg) {
            Some(_) => self.status_note = format!("Opened Terminal -> {}", target),
            None => self.status_note = String::from("Failed to launch Terminal"),
        }
    }

    pub(crate) fn enter_path_edit(&mut self) {
        self.search.focused = false;
        self.inline_rename = None;
        let _ = self.tooltip.clear();
        let cur = String::from(self.cwd());
        self.breadcrumb.begin_edit(&cur);
    }

    pub(crate) fn commit_path_value(&mut self, raw: &str) {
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

    pub(crate) fn sync_breadcrumb(&mut self) {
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

    pub(crate) fn update_toolbar_tooltip(&mut self, mx: i32, my: i32) -> bool {
        if self.modal.open || self.ctx_menu.open || self.breadcrumb.editing || self.internal_drag.is_some() {
            return self.tooltip.clear();
        }
        let now = uptime_ms();
        if self.launched_as_admin {
            let badge_r = self.tree.rectOf(id::ADMIN_BADGE);
            if badge_r.w > 0 && badge_r.contains(mx, my) {
                let txt = self.loc.tr(
                    "filemanager.tip.admin_badge",
                    "Running with Administrator privileges",
                );
                return self
                    .tooltip
                    .set_hover(id::ADMIN_BADGE, badge_r, &txt, None, now);
            }
        }
        let zone = self.tree.rectOf(id::TAB_STRIP);
        if let Some(plus_r) = self
            .tab_strip
            .layout(zone, self.tabs.len(), self.tabs.len() < MAX_TABS)
            .plus_btn
        {
            if plus_r.contains(mx, my) {
                let txt = self.loc.tr("filemanager.tip.new_tab", "New Tab");
                return self.tooltip.set_hover(
                    self.tab_strip.id_new_tab(),
                    plus_r,
                    &txt,
                    Some("Ctrl+T"),
                    now,
                );
            }
        }
        if self.settings_open {
            return self.tooltip.clear();
        }
        let (_, nav, _, _, right_btns, _) = self.toolbar_rects();
        let targets: [(WidgetId, Rect, &str, &str, Option<&str>); 7] = [
            (id::BTN_BACK, nav[0], "filemanager.tip.back", "Back", None),
            (id::BTN_FWD, nav[1], "filemanager.tip.forward", "Forward", None),
            (id::BTN_UP, nav[2], "filemanager.tip.up", "Parent Folder", Some("Backspace")),
            (id::BTN_REFRESH, nav[3], "filemanager.tip.refresh", "Refresh", Some("F5")),
            (id::BTN_TABLE_VIEW, right_btns[0], "filemanager.tip.table_view", "Details View", None),
            (id::BTN_GRID_VIEW, right_btns[1], "filemanager.tip.grid_view", "Grid View", None),
            (id::BTN_MORE_MENU, right_btns[2], "filemanager.tip.more_menu", "View & Options", None),
        ];
        for (id, r, key, def, sc) in targets {
            if r.contains(mx, my) {
                let txt = self.loc.tr(key, def);
                return self.tooltip.set_hover(id, r, &txt, sc, now);
            }
        }
        self.tooltip.clear()
    }

    pub(crate) fn build_more_dropdown_menu(&self) -> Vec<MenuEntry> {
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
        let l_set = self.loc.tr("filemanager.settings.menu_item", "Settings...");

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
            MenuEntry::item(CTX_OPEN_SETTINGS, &l_set)
                .with_icon(IconId::Settings)
                .with_shortcut("Ctrl+,")
                .with_divider(),
        ];
        if in_tr {
            let l_empty = self.loc.tr("filemanager.empty_trash", "Empty Trash");
            v.push(MenuEntry::danger(CTX_EMPTY_TRASH, &l_empty));
        }
        v
    }

    pub(crate) fn copy_selected_files(&mut self, is_cut: bool) -> bool {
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

    pub(crate) fn paste_into_cwd(&mut self, win: &mut ArtanWindow) -> bool {
        if self.in_trash() {
            return false;
        }
        let Some((paths, is_cut)) = clipboard_get_files() else {
            return false;
        };
        let cur = String::from(self.cwd());
        if !self.ensure_write_permission(win, &cur) {
            return true;
        }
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
        if is_cut {
            for src in &valid {
                if !self.ensure_write_permission(win, src) {
                    return true;
                }
            }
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

    pub(crate) fn prompt_delete_selected(&mut self, win: &mut ArtanWindow) -> bool {
        let entries = self.selected_entries();
        if entries.is_empty() {
            return false;
        }
        let targets: Vec<String> = entries.iter().map(|e| self.join_path(&e.name)).collect();
        for t in &targets {
            if !self.ensure_write_permission(win, t) {
                return true;
            }
        }
        let permanent = self.in_trash();
        if !permanent && !self.prefs.confirm_trash {
            return self.submit_delete_or_trash(targets);
        }
        self.pending_deletes = targets;
        let cnt_s = format!("{}", entries.len());
        let (title, body, ok_lbl) = if permanent {
            let t = if entries.len() == 1 {
                self.loc.tr("dialog.delete.perm_one", "Delete Permanently")
            } else {
                self.loc.tr_fmt(
                    "dialog.delete.perm_many",
                    "Delete {count} Items Permanently",
                    &[("count", &cnt_s)],
                )
            };
            let b = if entries.len() == 1 {
                self.loc.tr_fmt(
                    "dialog.delete.perm_body_one",
                    "Are you sure you want to permanently delete '{name}'? This cannot be undone.",
                    &[("name", &entries[0].name)],
                )
            } else {
                self.loc.tr_fmt(
                    "dialog.delete.perm_body_many",
                    "Are you sure you want to permanently delete {count} selected items? This cannot be undone.",
                    &[("count", &cnt_s)],
                )
            };
            (t, b, self.loc.tr("common.delete", "Delete"))
        } else {
            let t = if entries.len() == 1 {
                self.loc.tr("dialog.delete.trash_one", "Move to Trash")
            } else {
                self.loc.tr_fmt(
                    "dialog.delete.trash_many",
                    "Move {count} Items to Trash",
                    &[("count", &cnt_s)],
                )
            };
            let b = if entries.len() == 1 {
                self.loc.tr_fmt(
                    "dialog.delete.trash_body_one",
                    "Move '{name}' to Trash?",
                    &[("name", &entries[0].name)],
                )
            } else {
                self.loc.tr_fmt(
                    "dialog.delete.trash_body_many",
                    "Move {count} selected items to Trash?",
                    &[("count", &cnt_s)],
                )
            };
            (t, b, self.loc.tr("dialog.delete.move_trash", "Move to Trash"))
        };
        if !win.deleteConfirmDialog(TAG_DELETE, permanent, &title, &body, &self.pending_deletes) {
            self.modal.open_confirm(TAG_DELETE, &title, &body, &ok_lbl);
        }
        true
    }

    pub(crate) fn open_entry(&mut self, ent: &VfsEntry) {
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
                        if cut.kind == libartan::artcut::ArtCutKind::Folder {
                            self.navigate_to(String::from(cut.target), true);
                            return;
                        }
                    }
                }
            }
            let _ = shell_open_path(&target);
            self.status_note = format!("Opened {}", ent.name);
        } else {
            // Route through the unified kernel file-association resolver so user defaults
            // saved via "Open With" apply identically on Desktop & File Manager, and unknown
            // or extensionless files automatically open the "Open With" dialog.
            let _ = shell_open_path(&target);
            self.status_note = format!("Opened {}", ent.name);
        }
    }

    pub(crate) fn build_item_context_menu(&mut self, ent: &VfsEntry) -> Vec<MenuEntry> {
        self.ctx_ext_actions.clear();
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

        let is_script = !ent.is_dir && ent.name.to_ascii_lowercase().ends_with(".artsc");
        let l_primary = if is_script {
            self.loc.tr("filemanager.ctx.run_script", "Run Script")
        } else {
            l_open
        };
        let primary_icon = if is_script {
            IconId::Terminal
        } else {
            IconId::ExternalOpen
        };

        let mut v = vec![MenuEntry::item(CTX_OPEN, &l_primary)
            .with_icon(primary_icon)
            .with_shortcut("Enter")];
        if !ent.is_dir {
            let low = ent.name.to_ascii_lowercase();
            if low.ends_with(".artapp") || low.ends_with(".elf") {
                let l_run_admin = self
                    .loc
                    .tr("desktop.ctx.run_admin", "Run as Administrator");
                v.push(
                    MenuEntry::item(CTX_RUN_ADMIN, &l_run_admin)
                        .with_icon(IconId::ShieldAdmin),
                );
            } else {
                let l_open_with = self.loc.tr("dialog.open_with.title", "Open With");
                v.push(MenuEntry::item(CTX_OPEN_WITH, &l_open_with).with_icon(IconId::ExternalOpen));
                if is_editable_text_or_script(&ent.name) {
                    let l_edit = self.loc.tr("common.edit", "Edit");
                    v.push(MenuEntry::item(CTX_NOTEPAD, &l_edit).with_icon(IconId::Edit));
                }
            }
        }

        // Dynamic & Manifest-Declared SDK Application Context-Menu Extensions
        let mut sel_entries = self.selected_entries();
        if sel_entries.is_empty() {
            sel_entries.push(ent.clone());
        }
        let mut sel_pairs: Vec<(String, bool)> = Vec::with_capacity(sel_entries.len());
        let mut sel_paths: Vec<String> = Vec::with_capacity(sel_entries.len());
        for se in &sel_entries {
            let full = self.join_path(&se.name);
            sel_pairs.push((full.clone(), se.is_dir));
            sel_paths.push(full);
        }
        let ext_groups = libartan::ctx_menu::query_context_menu_groups(&sel_pairs);
        let mut next_ext_id = CTX_EXT_BASE;
        let mut added_ext_divider = false;
        for group in ext_groups {
            if !group.group_label.is_empty() {
                let mut children = Vec::with_capacity(group.items.len());
                for item in group.items {
                    let cmd_id = next_ext_id;
                    next_ext_id += 1;
                    let args =
                        libartan::ctx_menu::format_context_args(&item.args_template, &sel_paths);
                    self.ctx_ext_actions.push((cmd_id, item.app_path, args));
                    children.push(
                        MenuEntry::item(cmd_id, &item.label)
                            .with_icon(libartan_ui::icon_from_name(&item.item_icon)),
                    );
                }
                if !children.is_empty() {
                    let mut sub = MenuEntry::submenu(&group.group_label, children)
                        .with_icon(libartan_ui::icon_from_name(&group.group_icon));
                    if !added_ext_divider {
                        sub = sub.with_divider();
                        added_ext_divider = true;
                    }
                    v.push(sub);
                }
            } else {
                for item in group.items {
                    let cmd_id = next_ext_id;
                    next_ext_id += 1;
                    let args =
                        libartan::ctx_menu::format_context_args(&item.args_template, &sel_paths);
                    self.ctx_ext_actions.push((cmd_id, item.app_path, args));
                    let mut me = MenuEntry::item(cmd_id, &item.label)
                        .with_icon(libartan_ui::icon_from_name(&item.item_icon));
                    if !added_ext_divider {
                        me = me.with_divider();
                        added_ext_divider = true;
                    }
                    v.push(me);
                }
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
                .with_icon(IconId::Rename)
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

    pub(crate) fn build_empty_context_menu(&self) -> Vec<MenuEntry> {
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
            MenuEntry::item(CTX_REFRESH, &l_ref)
                .with_icon(IconId::Refresh)
                .with_shortcut("F5"),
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

}
