//! # Archive Manager Controller — Multi-Format, Encryption, Virtual Folders & Extraction (`src/controllers/archive_controller.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{
    clipboard_set, create_dir, cursor_kind, fop_kind, is_archive_extension, is_image_extension,
    list_dir_entries, notify, notify_tone, read_file_vec, spawn_app, stat_path, sync, sys_config,
    uptime_ms, write_file, FileOpProgress,
};
use libartan_ui::{
    ArtanWindow, BreadcrumbAction, BreadcrumbItem, IconId, MenuEntry, ModalResult, PointerEvent,
    Rect, SortDirection, TableAction, TableColSpec, TableRowData,
};

use crate::app::ArchiveApp;
use crate::data::codec::{build_archive_with_progress, parse_archive_with_password};
use crate::data::crypto::crc32;
use crate::id;
use crate::models::archive_model::*;
use crate::views::settings_view;

impl ArchiveApp {
    pub(crate) fn user_docs_dir() -> String {
        let cfg = sys_config();
        for line in cfg.lines() {
            if let Some(u) = line.strip_prefix("user=") {
                let name = u.trim();
                if !name.is_empty() {
                    return format!("/Artan/Users/{}/Documents", name);
                }
            }
        }
        String::from("/Artan/Users/artan/Documents")
    }

    pub(crate) fn fmt_size(bytes: u64) -> String {
        if bytes >= 1024 * 1024 * 1024 {
            let tenths = (bytes * 10) / (1024 * 1024 * 1024);
            format!("{}.{} GiB", tenths / 10, tenths % 10)
        } else if bytes >= 1024 * 1024 {
            let tenths = (bytes * 10) / (1024 * 1024);
            format!("{}.{} MiB", tenths / 10, tenths % 10)
        } else if bytes >= 1024 {
            let tenths = (bytes * 10) / 1024;
            format!("{}.{} KiB", tenths / 10, tenths % 10)
        } else {
            format!("{} B", bytes)
        }
    }

    pub(crate) fn icon_for_name(name: &str, is_dir: bool) -> IconId {
        if is_dir {
            return IconId::Folder;
        }
        if is_image_extension(name) {
            return IconId::FileImage;
        }
        if is_archive_extension(name) || name.ends_with(".artapp") {
            return IconId::Package;
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".pdf") {
            IconId::FilePdf
        } else if lower.ends_with(".rs")
            || lower.ends_with(".c")
            || lower.ends_with(".h")
            || lower.ends_with(".py")
            || lower.ends_with(".js")
            || lower.ends_with(".ts")
            || lower.ends_with(".json")
            || lower.ends_with(".toml")
        {
            IconId::FileCode
        } else if lower.ends_with(".sh") || lower.ends_with(".bat") || lower.ends_with(".ps1") {
            IconId::FileScript
        } else if lower.ends_with(".mp4") || lower.ends_with(".mkv") || lower.ends_with(".webm") {
            IconId::FileVideo
        } else if lower.ends_with(".bin") || lower.ends_with(".elf") || lower.ends_with(".exe") {
            IconId::FileBinary
        } else {
            IconId::FileText
        }
    }

    pub(crate) fn type_label_for(name: &str, is_dir: bool, locked: bool) -> String {
        if is_dir {
            return String::from("Folder");
        }
        let base = name.rsplit('/').next().unwrap_or(name);
        let ext = base
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_uppercase())
            .filter(|e| !e.is_empty() && e.len() <= 6)
            .unwrap_or_else(|| String::from("File"));
        if locked {
            format!("{} *", ext)
        } else {
            ext
        }
    }

    pub(crate) fn normalize_entry_path(name: &str) -> String {
        let mut s = String::with_capacity(name.len());
        for ch in name.chars() {
            s.push(if ch == '\\' { '/' } else { ch });
        }
        let trimmed = s.trim_start_matches('/').trim_start_matches("./").trim_end_matches('/');
        String::from(trimmed)
    }

    pub(crate) fn table_col_labels(&self) -> [String; 5] {
        [
            self.loc.tr("archive.col.name", "Name"),
            self.loc.tr("archive.col.type", "Type"),
            self.loc.tr("archive.col.size", "Size"),
            self.loc.tr("archive.col.packed", "Packed"),
            self.loc.tr("archive.col.method", "Method"),
        ]
    }

    pub(crate) fn selected_entry_index(&self) -> Option<usize> {
        match self.table.selected.and_then(|i| self.rows.get(i)) {
            Some(BrowserRow::Entry(idx)) => Some(*idx),
            Some(BrowserRow::Folder { .. }) => Some(usize::MAX),
            None => None,
        }
    }

    fn sync_breadcrumb(&mut self) {
        let root_name = self
            .archive_path
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("Archive");
        let mut items = vec![BreadcrumbItem::new(root_name, "").with_icon(IconId::ArchiveApp)];
        if !self.cur_dir.is_empty() {
            let mut acc = String::new();
            for part in self.cur_dir.split('/').filter(|p| !p.is_empty()) {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(part);
                items.push(BreadcrumbItem::new(part, acc.clone()));
            }
        }
        self.breadcrumb.set_items(items);
    }

    pub(crate) fn rebuild_browser_rows(&mut self) {
        self.rows.clear();
        let q = self.filter.text.trim().to_ascii_lowercase();
        let use_tree = self.prefs.folder_browse && q.is_empty();

        if let Some(arc) = &self.parsed {
            if use_tree {
                let prefix = if self.cur_dir.is_empty() {
                    String::new()
                } else {
                    format!("{}/", self.cur_dir)
                };
                // (dir_name, full_prefix, item_count, total_size)
                let mut folders: Vec<(String, String, usize, u64)> = Vec::new();
                let mut files: Vec<usize> = Vec::new();

                for (i, ent) in arc.entries.iter().enumerate() {
                    let norm = Self::normalize_entry_path(&ent.name);
                    if norm.is_empty() {
                        continue;
                    }
                    let rest = if prefix.is_empty() {
                        norm.as_str()
                    } else if let Some(r) = norm.strip_prefix(prefix.as_str()) {
                        r
                    } else {
                        continue;
                    };
                    if rest.is_empty() {
                        continue;
                    }
                    if let Some((dir_part, _tail)) = rest.split_once('/') {
                        let full = if self.cur_dir.is_empty() {
                            String::from(dir_part)
                        } else {
                            format!("{}/{}", self.cur_dir, dir_part)
                        };
                        if let Some(f) = folders.iter_mut().find(|x| x.0 == dir_part) {
                            if !ent.is_dir {
                                f.2 += 1;
                                f.3 = f.3.saturating_add(ent.size);
                            }
                        } else {
                            folders.push((
                                String::from(dir_part),
                                full,
                                if ent.is_dir { 0 } else { 1 },
                                if ent.is_dir { 0 } else { ent.size },
                            ));
                        }
                    } else if ent.is_dir {
                        let full = if self.cur_dir.is_empty() {
                            String::from(rest)
                        } else {
                            format!("{}/{}", self.cur_dir, rest)
                        };
                        if !folders.iter().any(|x| x.0 == rest) {
                            folders.push((String::from(rest), full, 0, 0));
                        }
                    } else {
                        files.push(i);
                    }
                }

                for (name, full_prefix, item_count, total_size) in folders {
                    self.rows.push(BrowserRow::Folder {
                        name,
                        full_prefix,
                        item_count,
                        total_size,
                    });
                }
                for idx in files {
                    self.rows.push(BrowserRow::Entry(idx));
                }
            } else {
                for (i, ent) in arc.entries.iter().enumerate() {
                    if !q.is_empty() && !ent.name.to_ascii_lowercase().contains(&q) {
                        continue;
                    }
                    self.rows.push(BrowserRow::Entry(i));
                }
            }

            // Sort rows according to TableView sort column & direction (folders always first)
            let sort_col = self.table.sort_col.unwrap_or(0);
            let asc = self.table.sort_dir == SortDirection::Ascending;
            let entries = &arc.entries;
            self.rows.sort_by(|a, b| {
                let a_dir = match a {
                    BrowserRow::Folder { .. } => true,
                    BrowserRow::Entry(i) => entries[*i].is_dir,
                };
                let b_dir = match b {
                    BrowserRow::Folder { .. } => true,
                    BrowserRow::Entry(i) => entries[*i].is_dir,
                };
                if a_dir != b_dir {
                    return if a_dir {
                        core::cmp::Ordering::Less
                    } else {
                        core::cmp::Ordering::Greater
                    };
                }
                let ord = match sort_col {
                    1 => {
                        let ta = match a {
                            BrowserRow::Folder { .. } => String::from("Folder"),
                            BrowserRow::Entry(i) => {
                                Self::type_label_for(&entries[*i].name, entries[*i].is_dir, entries[*i].locked)
                            }
                        };
                        let tb = match b {
                            BrowserRow::Folder { .. } => String::from("Folder"),
                            BrowserRow::Entry(i) => {
                                Self::type_label_for(&entries[*i].name, entries[*i].is_dir, entries[*i].locked)
                            }
                        };
                        ta.cmp(&tb)
                    }
                    2 => {
                        let sa = match a {
                            BrowserRow::Folder { total_size, .. } => *total_size,
                            BrowserRow::Entry(i) => entries[*i].size,
                        };
                        let sb = match b {
                            BrowserRow::Folder { total_size, .. } => *total_size,
                            BrowserRow::Entry(i) => entries[*i].size,
                        };
                        sa.cmp(&sb)
                    }
                    3 => {
                        let pa = match a {
                            BrowserRow::Folder { total_size, .. } => *total_size,
                            BrowserRow::Entry(i) => entries[*i].packed_size,
                        };
                        let pb = match b {
                            BrowserRow::Folder { total_size, .. } => *total_size,
                            BrowserRow::Entry(i) => entries[*i].packed_size,
                        };
                        pa.cmp(&pb)
                    }
                    4 => {
                        let ma = match a {
                            BrowserRow::Folder { .. } => "Folder",
                            BrowserRow::Entry(i) => entries[*i].method,
                        };
                        let mb = match b {
                            BrowserRow::Folder { .. } => "Folder",
                            BrowserRow::Entry(i) => entries[*i].method,
                        };
                        ma.cmp(mb)
                    }
                    _ => {
                        let na = match a {
                            BrowserRow::Folder { name, .. } => name.to_ascii_lowercase(),
                            BrowserRow::Entry(i) => {
                                let nm = if use_tree {
                                    entries[*i]
                                        .name
                                        .trim_end_matches('/')
                                        .rsplit('/')
                                        .next()
                                        .unwrap_or(&entries[*i].name)
                                } else {
                                    entries[*i].name.as_str()
                                };
                                nm.to_ascii_lowercase()
                            }
                        };
                        let nb = match b {
                            BrowserRow::Folder { name, .. } => name.to_ascii_lowercase(),
                            BrowserRow::Entry(i) => {
                                let nm = if use_tree {
                                    entries[*i]
                                        .name
                                        .trim_end_matches('/')
                                        .rsplit('/')
                                        .next()
                                        .unwrap_or(&entries[*i].name)
                                } else {
                                    entries[*i].name.as_str()
                                };
                                nm.to_ascii_lowercase()
                            }
                        };
                        na.cmp(&nb)
                    }
                };
                if asc { ord } else { ord.reverse() }
            });

            let mut table_rows = Vec::with_capacity(self.rows.len());
            for (row_i, row) in self.rows.iter().enumerate() {
                match row {
                    BrowserRow::Folder {
                        name,
                        item_count,
                        total_size,
                        ..
                    } => {
                        let items_str = format!("{} items", item_count);
                        let sz_str = if *total_size > 0 {
                            Self::fmt_size(*total_size)
                        } else {
                            String::from("--")
                        };
                        let tr = TableRowData::new(
                            row_i as u64,
                            vec![
                                name.clone(),
                                self.loc.tr("archive.type.folder", "Folder"),
                                sz_str,
                                String::from("--"),
                                items_str,
                            ],
                        )
                        .with_icon(IconId::Folder);
                        table_rows.push(tr);
                    }
                    BrowserRow::Entry(idx) => {
                        let ent = &arc.entries[*idx];
                        let disp = if use_tree {
                            let clean = Self::normalize_entry_path(&ent.name);
                            String::from(clean.rsplit('/').next().unwrap_or(&clean))
                        } else {
                            ent.name.clone()
                        };
                        let tlabel = Self::type_label_for(&ent.name, ent.is_dir, ent.locked);
                        let sz = if ent.is_dir {
                            String::from("--")
                        } else {
                            Self::fmt_size(ent.size)
                        };
                        let pk = if ent.is_dir {
                            String::from("--")
                        } else {
                            Self::fmt_size(ent.packed_size)
                        };
                        let mstr = if ent.locked {
                            format!("{} (Locked)", ent.method)
                        } else {
                            String::from(ent.method)
                        };
                        let ic = if ent.locked {
                            IconId::Lock
                        } else {
                            Self::icon_for_name(&ent.name, ent.is_dir)
                        };
                        let mut tr = TableRowData::new(
                            row_i as u64,
                            vec![disp, tlabel, sz, pk, mstr],
                        )
                        .with_icon(ic);
                        if ent.locked || ent.unsupported_extract {
                            tr = tr.with_dimmed(true);
                        }
                        table_rows.push(tr);
                    }
                }
            }
            self.table.set_rows(table_rows);
            if self.table.selected.is_none() && !self.rows.is_empty() {
                self.table.select_single(0);
            }
        } else {
            self.table.set_rows(Vec::new());
        }

        self.sync_breadcrumb();
    }

    pub(crate) fn navigate_into(&mut self, prefix: &str) {
        self.cur_dir = String::from(prefix.trim_matches('/'));
        self.table.clear_selection();
        self.table.scroll.offset = 0;
        self.rebuild_browser_rows();
    }

    pub(crate) fn navigate_up(&mut self) {
        if self.cur_dir.is_empty() {
            return;
        }
        if let Some((parent, _)) = self.cur_dir.rsplit_once('/') {
            self.cur_dir = String::from(parent);
        } else {
            self.cur_dir.clear();
        }
        self.table.clear_selection();
        self.table.scroll.offset = 0;
        self.rebuild_browser_rows();
    }

    pub(crate) fn open_archive(&mut self, win: &ArtanWindow, path: &str) {
        let clean = path.trim();
        if clean.is_empty() {
            return;
        }
        let Some(bytes) = read_file_vec(clean) else {
            self.status = self.loc.tr_fmt(
                "archive.err.read",
                "Cannot read {path}",
                &[("path", clean)],
            );
            self.status_warn = true;
            return;
        };
        self.archive_path = String::from(clean);
        self.raw_bytes = bytes;
        self.archive_password = None;
        self.awaiting_header_unlock = false;
        self.cur_dir.clear();
        self.filter.set_text("");
        self.try_parse_loaded(win, None);
    }

    pub(crate) fn try_parse_loaded(&mut self, win: &ArtanWindow, password: Option<&str>) {
        let fname = self
            .archive_path
            .rsplit('/')
            .next()
            .unwrap_or("archive");
        match parse_archive_with_password(&self.raw_bytes, fname, password) {
            Ok(arc) => {
                let count = arc.entries.len();
                let locked = arc.locked;
                let kind = arc.kind;
                let cipher = arc.cipher_label;
                self.awaiting_header_unlock = false;
                self.parsed = Some(arc);
                self.rebuild_layout();
                self.rebuild_browser_rows();
                if locked {
                    self.status = if cipher.is_empty() {
                        format!("{} ({} entries) — Password required to decrypt", kind, count)
                    } else {
                        format!("{} · {} ({} entries) — Password required", kind, cipher, count)
                    };
                    self.status_warn = true;
                    if password.is_none() {
                        self.prompt_unlock_password(win, false);
                    }
                } else {
                    self.status = format!(
                        "{} · {} entries · {}",
                        kind,
                        count,
                        Self::fmt_size(self.raw_bytes.len() as u64)
                    );
                    self.status_warn = false;
                }
            }
            Err(ArchiveError::PasswordRequired) => {
                self.awaiting_header_unlock = true;
                self.parsed = None;
                self.rebuild_layout();
                self.rebuild_browser_rows();
                self.status = self.loc.tr(
                    "archive.err.pw_required",
                    "Encrypted archive headers require a password to open.",
                );
                self.status_warn = true;
                self.prompt_unlock_password(win, false);
            }
            Err(ArchiveError::WrongPassword) => {
                self.status = self.loc.tr(
                    "archive.err.wrong_pw",
                    "Incorrect password. Try again to unlock this archive.",
                );
                self.status_warn = true;
                self.prompt_unlock_password(win, true);
            }
            Err(ArchiveError::Unsupported(msg)) | Err(ArchiveError::Corrupt(msg)) => {
                self.awaiting_header_unlock = false;
                self.parsed = None;
                self.rebuild_layout();
                self.rebuild_browser_rows();
                self.status = format!("Error: {}", msg);
                self.status_warn = true;
            }
        }
    }

    pub(crate) fn prompt_unlock_password(&mut self, win: &ArtanWindow, retry: bool) {
        let title = self.loc.tr("archive.pw.title", "Unlock Encrypted Archive");
        let prompt = if retry {
            self.loc.tr(
                "archive.pw.wrong_prompt",
                "Incorrect password. Please enter the archive password:",
            )
        } else {
            self.loc.tr(
                "archive.pw.prompt",
                "Enter password to decrypt and unlock this archive:",
            )
        };
        if !win.passwordDialog(TAG_UNLOCK_PASSWORD, 4, &title, &prompt) {
            let ok = self.loc.tr("archive.unlock", "Unlock");
            self.modal
                .open_prompt(TAG_UNLOCK_PASSWORD, &title, &prompt, "", "••••••••", &ok);
            self.modal.input.password_mode = true;
        }
    }

    pub(crate) fn submit_unlock_password(&mut self, win: &ArtanWindow, pw: &str) {
        if pw.is_empty() {
            return;
        }
        self.archive_password = Some(String::from(pw));
        self.try_parse_loaded(win, Some(pw));
    }

    pub(crate) fn ensure_parents(path: &str) {
        let mut acc = String::new();
        let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        for p in parts.iter().take(parts.len().saturating_sub(1)) {
            acc.push('/');
            acc.push_str(p);
            let _ = create_dir(&acc);
        }
    }

    pub(crate) fn prompt_extract(&mut self, win: &ArtanWindow, only_selected: bool) {
        let Some(arc) = &self.parsed else {
            return;
        };
        // Block extracting locked data and prompt for password first
        let needs_unlock = if only_selected {
            match self.table.selected.and_then(|i| self.rows.get(i)) {
                Some(BrowserRow::Entry(idx)) => arc.entries.get(*idx).map(|e| e.locked).unwrap_or(false),
                Some(BrowserRow::Folder { full_prefix, .. }) => {
                    let pref = format!("{}/", full_prefix);
                    arc.entries.iter().any(|e| {
                        let norm = Self::normalize_entry_path(&e.name);
                        e.locked && (norm == *full_prefix || norm.starts_with(&pref))
                    })
                }
                None => false,
            }
        } else {
            arc.locked
        };

        if needs_unlock {
            self.status = self.loc.tr(
                "archive.err.unlock_first",
                "Unlock the encrypted archive with its password before extracting.",
            );
            self.status_warn = true;
            self.prompt_unlock_password(win, false);
            return;
        }

        let docs = Self::user_docs_dir();
        let stem = self
            .archive_path
            .rsplit('/')
            .next()
            .and_then(|n| n.split('.').next())
            .filter(|s| !s.is_empty())
            .unwrap_or("extracted");
        let def_ex = format!("{}/{}", docs, stem);
        let (tag, title) = if only_selected {
            (TAG_EXTRACT_ONE, self.loc.tr("archive.extract_one", "Extract"))
        } else {
            (TAG_EXTRACT_ALL, self.loc.tr("archive.extract_all", "Extract All"))
        };
        let body = self.loc.tr(
            "archive.extract_prompt",
            "Extract archive entries into destination folder:",
        );
        self.modal
            .open_prompt(tag, &title, &body, &def_ex, "/Artan/Users/...", &title);
    }

    pub(crate) fn extract_entries(&mut self, dest_dir: &str, only_selected: bool) {
        let Some(arc) = &self.parsed else {
            return;
        };
        let base = dest_dir.trim().trim_end_matches('/');
        if base.is_empty() {
            return;
        }
        let _ = create_dir(base);

        let selected_row = if only_selected {
            self.table.selected.and_then(|i| self.rows.get(i)).cloned()
        } else {
            None
        };
        if only_selected && selected_row.is_none() {
            return;
        }

        let mut written = 0usize;
        let mut skipped_locked = 0usize;
        let mut skipped_unsupported = 0usize;

        // Pre-compute totals for the bottom-corner File Operations progress card
        let mut total_items = 0u32;
        let mut total_bytes = 0u64;
        for (i, ent) in arc.entries.iter().enumerate() {
            let include = match &selected_row {
                None => true,
                Some(BrowserRow::Entry(idx)) => i == *idx,
                Some(BrowserRow::Folder { full_prefix, .. }) => {
                    let norm = Self::normalize_entry_path(&ent.name);
                    let pref = format!("{}/", full_prefix);
                    norm == *full_prefix || norm.starts_with(&pref)
                }
            };
            if include && !ent.locked && !ent.unsupported_extract {
                total_items = total_items.saturating_add(1);
                if !ent.is_dir {
                    total_bytes = total_bytes.saturating_add(ent.data.len() as u64);
                }
            }
        }
        let dest_leaf = base.rsplit('/').next().unwrap_or(base);
        let arc_leaf = self
            .archive_path
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("archive");
        let mut prog = FileOpProgress::start(
            fop_kind::ARCHIVE_EXTRACT,
            arc_leaf,
            dest_leaf,
            total_items.max(1),
            total_bytes,
        );
        let mut done_items = 0u32;
        let mut done_bytes = 0u64;
        let mut cancelled = false;

        for (i, ent) in arc.entries.iter().enumerate() {
            let include = match &selected_row {
                None => true,
                Some(BrowserRow::Entry(idx)) => i == *idx,
                Some(BrowserRow::Folder { full_prefix, .. }) => {
                    let norm = Self::normalize_entry_path(&ent.name);
                    let pref = format!("{}/", full_prefix);
                    norm == *full_prefix || norm.starts_with(&pref)
                }
            };
            if !include {
                continue;
            }
            if ent.locked {
                skipped_locked += 1;
                continue;
            }
            if ent.unsupported_extract {
                skipped_unsupported += 1;
                continue;
            }
            let norm = Self::normalize_entry_path(&ent.name);
            if norm.is_empty() || norm.contains("..") {
                continue;
            }
            if !prog.report(&norm, done_items, total_items.max(1), done_bytes, total_bytes) {
                cancelled = true;
                break;
            }
            let rel_out = if self.prefs.preserve_paths {
                norm
            } else {
                String::from(norm.rsplit('/').next().unwrap_or(&norm))
            };
            let out_p = format!("{}/{}", base, rel_out);
            if ent.is_dir {
                if self.prefs.preserve_paths {
                    let _ = create_dir(&out_p);
                }
            } else {
                Self::ensure_parents(&out_p);
                if write_file(&out_p, &ent.data).is_some() {
                    written += 1;
                }
                done_bytes = done_bytes.saturating_add(ent.data.len() as u64);
            }
            done_items = done_items.saturating_add(1);
        }
        let _ = sync();
        if cancelled {
            prog.cancel();
            self.status = self.loc.tr("fop.cancelled", "Cancelled");
            self.status_warn = true;
            return;
        }
        prog.finish(arc_leaf, total_items.max(1), total_bytes);

        if skipped_locked > 0 || skipped_unsupported > 0 {
            self.status = format!(
                "{}: {} file(s) -> {} ({} locked, {} unsupported skipped)",
                self.loc.tr("archive.extracted", "Extracted"),
                written,
                base,
                skipped_locked,
                skipped_unsupported
            );
            self.status_warn = true;
        } else {
            self.status = format!(
                "{}: {} file(s) -> {}",
                self.loc.tr("archive.extracted", "Extracted successfully"),
                written,
                base
            );
            self.status_warn = false;
        }

        let _ = notify(
            &self.loc.tr("archive.title", "Archive Manager"),
            &self.status,
            if self.status_warn {
                notify_tone::WARNING
            } else {
                notify_tone::SUCCESS
            },
        );

        if self.prefs.auto_open_extracted && written > 0 {
            let _ = spawn_app("/System/Apps/filemanager.artapp", base);
        }
    }

    pub(crate) fn test_archive_integrity(&mut self) {
        let Some(arc) = &self.parsed else {
            return;
        };
        let mut ok = 0usize;
        let mut bad = 0usize;
        let mut locked = 0usize;
        let mut unsupported = 0usize;

        for ent in &arc.entries {
            if ent.is_dir {
                continue;
            }
            if ent.locked {
                locked += 1;
            } else if ent.unsupported_extract {
                unsupported += 1;
            } else if ent.crc32 != 0 && crc32(&ent.data) != ent.crc32 {
                bad += 1;
            } else {
                ok += 1;
            }
        }

        if bad > 0 {
            self.status = format!(
                "Integrity test FAILED: {} corrupted, {} OK ({} locked)",
                bad, ok, locked
            );
            self.status_warn = true;
        } else if locked > 0 || unsupported > 0 {
            self.status = format!(
                "Integrity partial: {} OK, {} locked, {} unsupported",
                ok, locked, unsupported
            );
            self.status_warn = true;
        } else {
            self.status = format!("Integrity test PASSED: {} file(s) verified OK", ok);
            self.status_warn = false;
        }

        let _ = notify(
            &self.loc.tr("archive.title", "Archive Manager"),
            &self.status,
            if bad > 0 {
                notify_tone::ERROR
            } else if self.status_warn {
                notify_tone::WARNING
            } else {
                notify_tone::SUCCESS
            },
        );
    }

    pub(crate) fn collect_files_recursive(
        src: &str,
        prefix: &str,
        out: &mut Vec<(String, Vec<u8>)>,
        depth: u8,
    ) {
        if depth > 12 || out.len() >= 256 {
            return;
        }
        let clean = src.trim().trim_end_matches('/');
        if clean.is_empty() {
            return;
        }
        let ents = list_dir_entries(clean);
        if !ents.is_empty() {
            for ent in ents {
                if out.len() >= 256 {
                    break;
                }
                if ent.name == "." || ent.name == ".." {
                    continue;
                }
                let full = format!("{}/{}", clean, ent.name);
                let rel = if prefix.is_empty() {
                    ent.name.clone()
                } else {
                    format!("{}/{}", prefix, ent.name)
                };
                if ent.is_dir {
                    Self::collect_files_recursive(&full, &rel, out, depth + 1);
                } else if let Some(bytes) = read_file_vec(&full) {
                    out.push((rel, bytes));
                }
            }
            return;
        }
        if let Some(bytes) = read_file_vec(clean) {
            let name = if prefix.is_empty() {
                String::from(clean.rsplit('/').next().unwrap_or("file"))
            } else {
                String::from(prefix)
            };
            out.push((name, bytes));
        }
    }

    pub(crate) fn collect_sources_recursive(
        sources: &[String],
        out: &mut Vec<(String, Vec<u8>)>,
    ) {
        let multi = sources.len() > 1;
        for src in sources {
            let clean = src.trim().trim_end_matches('/');
            if clean.is_empty() {
                continue;
            }
            let leaf = clean.rsplit('/').next().unwrap_or("item");
            let is_dir = stat_path(clean).map(|m| m.is_dir).unwrap_or(false);
            let prefix = if is_dir && multi { leaf } else { "" };
            Self::collect_files_recursive(clean, prefix, out, 0);
        }
    }

    pub(crate) fn unique_archive_path(dir: &str, stem: &str, ext: &str) -> String {
        let base_dir = dir.trim().trim_end_matches('/');
        let clean_stem = if stem.trim().is_empty() { "archive" } else { stem.trim() };
        let direct = if base_dir.is_empty() {
            format!("/{}.{}", clean_stem, ext)
        } else {
            format!("{}/{}.{}", base_dir, clean_stem, ext)
        };
        if stat_path(&direct).is_none() {
            return direct;
        }
        for n in 2..=999u32 {
            let cand = if base_dir.is_empty() {
                format!("/{} ({}).{}", clean_stem, n, ext)
            } else {
                format!("{}/{} ({}).{}", base_dir, clean_stem, n, ext)
            };
            if stat_path(&cand).is_none() {
                return cand;
            }
        }
        direct
    }

    pub(crate) fn unique_extract_dir(dir: &str, stem: &str) -> String {
        let base_dir = dir.trim().trim_end_matches('/');
        let clean_stem = if stem.trim().is_empty() { "extracted" } else { stem.trim() };
        let direct = if base_dir.is_empty() {
            format!("/{}", clean_stem)
        } else {
            format!("{}/{}", base_dir, clean_stem)
        };
        if stat_path(&direct).is_none() {
            return direct;
        }
        for n in 2..=999u32 {
            let cand = if base_dir.is_empty() {
                format!("/{} ({})", clean_stem, n)
            } else {
                format!("{}/{} ({})", base_dir, clean_stem, n)
            };
            if stat_path(&cand).is_none() {
                return cand;
            }
        }
        direct
    }

    pub(crate) fn derive_pack_output_path(sources: &[String], fmt: CreateFormat) -> String {
        let first = sources.first().map(|s| s.trim().trim_end_matches('/')).unwrap_or("");
        let parent = match first.rfind('/') {
            Some(0) | None => "/",
            Some(i) => &first[..i],
        };
        let leaf = first.rsplit('/').next().unwrap_or("archive");
        let stem = if sources.len() == 1 {
            let is_dir = stat_path(first).map(|m| m.is_dir).unwrap_or(false);
            if !is_dir {
                match leaf.rfind('.') {
                    Some(dot) if dot > 0 => &leaf[..dot],
                    _ => leaf,
                }
            } else {
                leaf
            }
        } else {
            parent.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or("archive")
        };
        Self::unique_archive_path(parent, stem, fmt.ext())
    }

    /// Headless quick-pack triggered from File Manager / Desktop context menu.
    /// Reports live progress into the bottom-corner File Operations progress overlay.
    pub(crate) fn run_headless_pack(
        fmt: CreateFormat,
        sources: &[String],
        password: Option<&str>,
    ) -> i32 {
        let loc = libartan::locale::LocaleCatalog::for_current_app("artan.archive");
        let store = libartan::settings::AppSettings::load("artan.archive");
        let prefs = ArchivePrefs::load(&store);
        let out_path = Self::derive_pack_output_path(sources, fmt);
        let out_leaf = out_path.rsplit('/').next().unwrap_or("archive");
        let mut prog = FileOpProgress::start(
            fop_kind::ARCHIVE_CREATE,
            out_leaf,
            out_leaf,
            sources.len().max(1) as u32,
            0,
        );

        let mut files = Vec::new();
        Self::collect_sources_recursive(sources, &mut files);
        if files.is_empty() {
            prog.fail(out_leaf);
            let _ = notify(
                &loc.tr("archive.title", "Archive Manager"),
                &loc.tr("archive.no_files", "No readable files found"),
                notify_tone::WARNING,
            );
            return 1;
        }

        let total_files = files.len() as u32;
        let total_bytes: u64 = files.iter().map(|(_, d)| d.len() as u64).sum();
        let tar_stem = out_leaf.trim_end_matches(".gz").trim_end_matches(".tgz");
        let tar_name = if tar_stem.ends_with(".tar") {
            String::from(tar_stem)
        } else {
            format!("{}.tar", tar_stem)
        };
        let seed = uptime_ms() ^ ((files.len() as u64) << 17) ^ 0xA5A5_5A5A_1234_5678;

        let mut on_progress = |done: usize, total: usize, dbytes: u64, tbytes: u64, name: &str| {
            prog.report(name, done as u32, total.max(1) as u32, dbytes, tbytes)
        };
        let Some(bytes) = build_archive_with_progress(
            fmt,
            &files,
            prefs.zip_compress,
            password,
            prefs.zip_aes256,
            seed,
            &tar_name,
            &mut on_progress,
        ) else {
            prog.cancel();
            return 0;
        };

        Self::ensure_parents(&out_path);
        if write_file(&out_path, &bytes).is_some() {
            let _ = sync();
            prog.finish(out_leaf, total_files, total_bytes);
            0
        } else {
            prog.fail(out_leaf);
            let _ = notify(
                &loc.tr("archive.title", "Archive Manager"),
                &format!("Failed writing {}", out_path),
                notify_tone::ERROR,
            );
            1
        }
    }

    /// Headless quick-extract (`--extract-here`) with bottom-corner File Operations progress.
    /// Returns `Err(true)` when the archive requires a password so `run()` opens the GUI prompt.
    pub(crate) fn run_headless_extract_here(archive_path: &str) -> Result<(), bool> {
        let clean = archive_path.trim();
        let Some(bytes) = read_file_vec(clean) else {
            return Err(false);
        };
        let fname = clean.rsplit('/').next().unwrap_or("archive");
        let arc = match parse_archive_with_password(&bytes, fname, None) {
            Ok(a) if a.locked => return Err(true),
            Ok(a) => a,
            Err(ArchiveError::PasswordRequired) => return Err(true),
            Err(_) => return Err(false),
        };

        let store = libartan::settings::AppSettings::load("artan.archive");
        let prefs = ArchivePrefs::load(&store);
        let parent = match clean.trim_end_matches('/').rfind('/') {
            Some(0) | None => "/",
            Some(i) => &clean[..i],
        };
        let stem = fname
            .strip_suffix(".tar.gz")
            .or_else(|| fname.strip_suffix(".tgz"))
            .or_else(|| fname.rsplit_once('.').map(|(s, _)| s))
            .unwrap_or("extracted");
        let dest_dir = Self::unique_extract_dir(parent, stem);
        let dest_leaf = dest_dir.rsplit('/').next().unwrap_or("extracted");
        let _ = create_dir(&dest_dir);

        let total_items = arc
            .entries
            .iter()
            .filter(|e| !e.locked && !e.unsupported_extract)
            .count()
            .max(1) as u32;
        let total_bytes: u64 = arc
            .entries
            .iter()
            .filter(|e| !e.is_dir && !e.locked && !e.unsupported_extract)
            .map(|e| e.data.len() as u64)
            .sum();
        let mut prog = FileOpProgress::start(
            fop_kind::ARCHIVE_EXTRACT,
            fname,
            dest_leaf,
            total_items,
            total_bytes,
        );

        let mut done_items = 0u32;
        let mut done_bytes = 0u64;
        for ent in &arc.entries {
            if ent.locked || ent.unsupported_extract {
                continue;
            }
            let norm = Self::normalize_entry_path(&ent.name);
            if norm.is_empty() || norm.contains("..") {
                continue;
            }
            if !prog.report(&norm, done_items, total_items, done_bytes, total_bytes) {
                prog.cancel();
                let _ = sync();
                return Ok(());
            }
            let rel_out = if prefs.preserve_paths {
                norm
            } else {
                String::from(norm.rsplit('/').next().unwrap_or(&norm))
            };
            let out_p = format!("{}/{}", dest_dir, rel_out);
            if ent.is_dir {
                if prefs.preserve_paths {
                    let _ = create_dir(&out_p);
                }
            } else {
                Self::ensure_parents(&out_p);
                let _ = write_file(&out_p, &ent.data);
                done_bytes = done_bytes.saturating_add(ent.data.len() as u64);
            }
            done_items = done_items.saturating_add(1);
        }
        let _ = sync();
        prog.finish(fname, total_items, total_bytes);
        if prefs.auto_open_extracted {
            let _ = spawn_app("/System/Apps/filemanager.artapp", &dest_dir);
        }
        Ok(())
    }

    pub(crate) fn start_create_flow(&mut self, fmt: CreateFormat) {
        self.pending_pack_fmt = fmt;
        self.pending_pack_src.clear();
        self.pending_pack_sources.clear();
        self.pending_pack_pw = None;
        let docs = Self::user_docs_dir();
        let title = match fmt {
            CreateFormat::Zip => self.loc.tr("archive.create_zip", "Create ZIP"),
            CreateFormat::ZipEncrypted => {
                self.loc.tr("archive.create_zip_enc", "Create Encrypted ZIP")
            }
            CreateFormat::TarGz => self.loc.tr("archive.create_targz", "Create TAR.GZ"),
            CreateFormat::Tar => self.loc.tr("archive.create_tar", "Create TAR"),
        };
        let body = self.loc.tr(
            "archive.pack_prompt",
            "Enter VFS file or folder path to archive:",
        );
        self.modal
            .open_prompt(TAG_PACK_SRC, &title, &body, &docs, "/Artan/Users/...", &title);
    }

    pub(crate) fn on_pack_src_confirmed(&mut self, win: &ArtanWindow, src: &str) {
        let clean = src.trim();
        if clean.is_empty() {
            return;
        }
        self.pending_pack_src = String::from(clean);
        if self.pending_pack_fmt == CreateFormat::ZipEncrypted {
            self.prompt_pack_password(win);
        } else {
            self.prompt_save_archive_dialog(win);
        }
    }

    pub(crate) fn prompt_pack_password(&mut self, win: &ArtanWindow) {
        let title = self.loc.tr("archive.pack_pw.title", "Set Archive Password");
        let cipher = if self.prefs.zip_aes256 {
            "AES-256"
        } else {
            "ZipCrypto"
        };
        let prompt = self.loc.tr_fmt(
            "archive.pack_pw.prompt",
            "Enter password to encrypt the new ZIP archive ({cipher}):",
            &[("cipher", cipher)],
        );
        if !win.passwordDialog(TAG_PACK_PASSWORD, 4, &title, &prompt) {
            let ok = self.loc.tr("archive.continue", "Continue");
            self.modal
                .open_prompt(TAG_PACK_PASSWORD, &title, &prompt, "", "••••••••", &ok);
            self.modal.input.password_mode = true;
        }
    }

    pub(crate) fn prompt_save_archive_dialog(&mut self, win: &ArtanWindow) {
        let src = self.pending_pack_src.clone();
        let stem = src
            .trim()
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("archive");
        let def_name = format!("{}.{}", stem, self.pending_pack_fmt.ext());
        let docs = Self::user_docs_dir();
        let _ = create_dir(&docs);
        let title = match self.pending_pack_fmt {
            CreateFormat::Zip | CreateFormat::ZipEncrypted => {
                self.loc.tr("archive.save_zip", "Save ZIP Archive")
            }
            CreateFormat::TarGz => self.loc.tr("archive.save_targz", "Save TAR.GZ Archive"),
            CreateFormat::Tar => self.loc.tr("archive.save_tar", "Save TAR Archive"),
        };
        if !win.saveFileDialog(TAG_SAVE_ARCHIVE, &title, &docs, &def_name) {
            let fallback = format!("{}/{}", docs, def_name);
            self.finish_create_archive(win, &fallback);
        }
    }

    pub(crate) fn finish_create_archive(&mut self, win: &ArtanWindow, out_path: &str) {
        let mut sources = self.pending_pack_sources.clone();
        if sources.is_empty() && !self.pending_pack_src.is_empty() {
            sources.push(self.pending_pack_src.clone());
        }
        if sources.is_empty() || out_path.trim().is_empty() {
            return;
        }
        let clean_out = out_path.trim();
        let out_leaf = clean_out.rsplit('/').next().unwrap_or("archive");
        let mut prog = FileOpProgress::start(
            fop_kind::ARCHIVE_CREATE,
            out_leaf,
            out_leaf,
            sources.len().max(1) as u32,
            0,
        );

        let mut files = Vec::new();
        Self::collect_sources_recursive(&sources, &mut files);
        if files.is_empty() {
            prog.fail(out_leaf);
            self.status = self.loc.tr_fmt(
                "archive.no_files",
                "No readable files found at {path}",
                &[("path", sources.first().map(|s| s.as_str()).unwrap_or(""))],
            );
            self.status_warn = true;
            return;
        }

        let total_files = files.len() as u32;
        let total_bytes: u64 = files.iter().map(|(_, d)| d.len() as u64).sum();
        Self::ensure_parents(clean_out);
        let tar_stem = out_leaf.trim_end_matches(".gz").trim_end_matches(".tgz");
        let tar_name = if tar_stem.ends_with(".tar") {
            String::from(tar_stem)
        } else {
            format!("{}.tar", tar_stem)
        };
        let seed = uptime_ms() ^ ((files.len() as u64) << 17) ^ 0xA5A5_5A5A_1234_5678;
        let pw = self.pending_pack_pw.clone();

        let mut on_progress = |done: usize, total: usize, dbytes: u64, tbytes: u64, name: &str| {
            prog.report(name, done as u32, total.max(1) as u32, dbytes, tbytes)
        };
        let Some(bytes) = build_archive_with_progress(
            self.pending_pack_fmt,
            &files,
            self.prefs.zip_compress,
            pw.as_deref(),
            self.prefs.zip_aes256,
            seed,
            &tar_name,
            &mut on_progress,
        ) else {
            prog.cancel();
            self.status = self.loc.tr("fop.cancelled", "Cancelled");
            self.status_warn = true;
            return;
        };

        if write_file(clean_out, &bytes).is_some() {
            let _ = sync();
            prog.finish(out_leaf, total_files, total_bytes);
            let created_msg = format!(
                "{}: {} ({} files, {})",
                self.loc.tr("archive.created", "Archive created"),
                clean_out,
                files.len(),
                Self::fmt_size(bytes.len() as u64)
            );
            let _ = notify(
                &self.loc.tr("archive.title", "Archive Manager"),
                &created_msg,
                notify_tone::SUCCESS,
            );

            // Open the newly created archive immediately (with its password if encrypted)
            self.archive_path = String::from(clean_out);
            self.raw_bytes = bytes;
            self.cur_dir.clear();
            self.filter.set_text("");
            self.archive_password = pw.clone();
            self.try_parse_loaded(win, pw.as_deref());
            self.status = created_msg;
            self.status_warn = false;
        } else {
            prog.fail(out_leaf);
            self.status = format!("Failed writing {}", clean_out);
            self.status_warn = true;
        }
    }

    pub(crate) fn open_dialog(&mut self, win: &ArtanWindow) {
        let title = self.loc.tr("archive.open", "Open Archive");
        let docs = Self::user_docs_dir();
        if !win.openFileDialog(TAG_OPEN, &title, &docs) {
            let body = self.loc.tr(
                "archive.open_prompt",
                "Enter archive path (.zip, .tar, .tar.gz, .gz, .iso, .rar, .cpio):",
            );
            self.modal
                .open_prompt(TAG_OPEN, &title, &body, &docs, "/Artan/Users/...", &title);
        }
    }

    pub(crate) fn show_new_archive_menu(&mut self, anchor: Rect) {
        let l_zip = self.loc.tr("archive.menu.new_zip", "ZIP Archive (.zip)");
        let l_zipe = self.loc.tr("archive.menu.new_zip_enc", "Encrypted ZIP (.zip · AES-256)");
        let l_tgz = self.loc.tr("archive.menu.new_targz", "GZip TAR Archive (.tar.gz)");
        let l_tar = self.loc.tr("archive.menu.new_tar", "TAR Archive (.tar)");
        self.ctx_menu.show(
            anchor.x,
            anchor.bottom() + 4,
            self.win_w,
            self.win_h,
            vec![
                MenuEntry::item(CTX_NEW_ZIP, &l_zip).with_icon(IconId::Package),
                MenuEntry::item(CTX_NEW_ZIP_ENC, &l_zipe).with_icon(IconId::Lock),
                MenuEntry::item(CTX_NEW_TARGZ, &l_tgz)
                    .with_icon(IconId::Package)
                    .with_divider(),
                MenuEntry::item(CTX_NEW_TAR, &l_tar).with_icon(IconId::Folder),
            ],
        );
    }

    pub(crate) fn handle_modal_result(&mut self, win: &ArtanWindow, res: ModalResult) -> bool {
        match res {
            ModalResult::Confirmed(TAG_OPEN, val) => {
                self.open_archive(win, &val);
                true
            }
            ModalResult::Confirmed(TAG_EXTRACT_ALL, val) => {
                self.extract_entries(&val, false);
                true
            }
            ModalResult::Confirmed(TAG_EXTRACT_ONE, val) => {
                self.extract_entries(&val, true);
                true
            }
            ModalResult::Confirmed(TAG_PACK_SRC, val) => {
                self.on_pack_src_confirmed(win, &val);
                true
            }
            ModalResult::Confirmed(TAG_PACK_PASSWORD, val) => {
                if !val.is_empty() {
                    self.pending_pack_pw = Some(val);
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
            ModalResult::Confirmed(TAG_UNLOCK_PASSWORD, val) => {
                self.submit_unlock_password(win, &val);
                true
            }
            ModalResult::Confirmed(TAG_SAVE_ARCHIVE, val) => {
                self.finish_create_archive(win, &val);
                true
            }
            ModalResult::Cancelled => true,
            ModalResult::Confirmed(_, _) | ModalResult::None => false,
        }
    }

    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        // 1. Open Context / Dropdown Menu
        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(act) = picked {
                match act {
                    CTX_EX_ONE if self.parsed.is_some() => self.prompt_extract(win, true),
                    CTX_EX_ALL if self.parsed.is_some() => self.prompt_extract(win, false),
                    CTX_UNLOCK if self.has_locked() => self.prompt_unlock_password(win, false),
                    CTX_COPY_NAME => {
                        let copied = match self.table.selected.and_then(|i| self.rows.get(i)) {
                            Some(BrowserRow::Folder { full_prefix, .. }) => Some(full_prefix.clone()),
                            Some(BrowserRow::Entry(idx)) => self
                                .parsed
                                .as_ref()
                                .and_then(|a| a.entries.get(*idx))
                                .map(|e| e.name.clone()),
                            None => None,
                        };
                        if let Some(name) = copied {
                            let _ = clipboard_set(&name);
                            self.status = format!("Copied: {}", name);
                            self.status_warn = false;
                        }
                    }
                    CTX_OPEN => self.open_dialog(win),
                    CTX_NEW_ZIP => self.start_create_flow(CreateFormat::Zip),
                    CTX_NEW_ZIP_ENC => self.start_create_flow(CreateFormat::ZipEncrypted),
                    CTX_NEW_TARGZ => self.start_create_flow(CreateFormat::TarGz),
                    CTX_NEW_TAR => self.start_create_flow(CreateFormat::Tar),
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

        // 2. Fallback Modal Dialog
        if self.modal.open {
            let res = self.modal.interact(self.win_w, self.win_h, &mut self.ui, ev);
            let vis = self.ui.finish(ev);
            if self.handle_modal_result(win, res) {
                return true;
            }
            return vis;
        }

        // 3. Topbar Header Buttons + CSD Drag/Controls
        let set_r = self.tree.rectOf(id::BTN_HDR_SETTINGS);
        let hdr_unlock_r = self.tree.rectOf(id::BTN_HDR_UNLOCK);
        let mut hdr_excl = vec![set_r];
        if hdr_unlock_r.w > 0 && !self.settings_open {
            hdr_excl.push(hdr_unlock_r);
        }

        if self.ui.interact(id::BTN_HDR_SETTINGS, set_r, ev) {
            self.settings_open = !self.settings_open;
            self.filter.focused = false;
            let _ = self.ui.finish(ev);
            return true;
        }
        if hdr_unlock_r.w > 0
            && !self.settings_open
            && self.ui.interact(id::BTN_HDR_UNLOCK, hdr_unlock_r, ev)
        {
            self.prompt_unlock_password(win, false);
            let _ = self.ui.finish(ev);
            return true;
        }
        if self.csd.interact_header(win, &mut self.ui, ev, &hdr_excl) {
            let _ = self.ui.finish(ev);
            return true;
        }

        // 4. Categorized In-App Settings Screen
        if self.settings_open {
            let area = self.settings_area();
            let out = settings_view::handle_settings_pointer(
                area,
                &mut self.ui,
                &mut self.prefs,
                &mut self.settings_cat,
                &mut self.num_row_height,
                &mut self.settings_scroll,
                ev,
            );
            if out.prefs_changed {
                self.apply_prefs(true);
            }
            if out.close_settings {
                self.settings_open = false;
            }
            win.setCursor(if out.over_ibeam {
                cursor_kind::IBEAM
            } else if self.ui.hovered.is_some() {
                cursor_kind::HAND
            } else {
                cursor_kind::ARROW
            });
            let vis = self.ui.finish(ev);
            return out.dirty || vis;
        }

        // 5. Action Toolbar
        let mut dirty = false;
        let tbar = self.tree.rectOf(id::TOOLBAR);
        let r_open = self.tree.rectOf(id::BTN_OPEN);
        let r_new = self.tree.rectOf(id::BTN_NEW_ARCHIVE);
        let r_exall = self.tree.rectOf(id::BTN_EXTRACT_ALL);
        let r_exone = self.tree.rectOf(id::BTN_EXTRACT_ONE);
        let r_test = self.tree.rectOf(id::BTN_TEST);
        let r_vm = self.tree.rectOf(id::BTN_VIEW_MODE);
        let r_filter = self.tree.rectOf(id::FILTER_INPUT);

        if r_filter.w > 0 {
            let (f_dirty, _) = self.filter.interact(r_filter, ev);
            if f_dirty {
                self.rebuild_browser_rows();
                dirty = true;
            }
        }
        if self.ui.interact(id::BTN_OPEN, r_open, ev) {
            self.open_dialog(win);
            dirty = true;
        }
        if self.ui.interact(id::BTN_NEW_ARCHIVE, r_new, ev) {
            self.show_new_archive_menu(r_new);
            dirty = true;
        }
        if self.ui.interact(id::BTN_EXTRACT_ALL, r_exall, ev) && self.parsed.is_some() {
            self.prompt_extract(win, false);
            dirty = true;
        }
        if self.ui.interact(id::BTN_EXTRACT_ONE, r_exone, ev) && self.selected_entry_index().is_some()
        {
            self.prompt_extract(win, true);
            dirty = true;
        }
        if self.ui.interact(id::BTN_TEST, r_test, ev) && self.parsed.is_some() {
            self.test_archive_integrity();
            dirty = true;
        }
        if r_vm.w > 0 && self.ui.interact(id::BTN_VIEW_MODE, r_vm, ev) {
            self.prefs.folder_browse = !self.prefs.folder_browse;
            self.apply_prefs(true);
            dirty = true;
        }

        let excl = [r_open, r_new, r_exall, r_exone, r_test, r_vm, r_filter];
        if !dirty && self.drag.interact(win, tbar, ev, &excl, true) {
            let _ = self.ui.finish(ev);
            return true;
        }

        // 6. Virtual-Folder Breadcrumb Sub-bar
        let sub_r = self.tree.rectOf(id::SUB_BAR);
        if sub_r.w > 0 && sub_r.h > 0 {
            let up_r = self.tree.rectOf(id::BTN_UP_DIR);
            if !self.cur_dir.is_empty() && self.ui.interact(id::BTN_UP_DIR, up_r, ev) {
                self.navigate_up();
                dirty = true;
            }
            let bc_r = self.tree.rectOf(id::ARCHIVE_BREADCRUMB);
            match self.breadcrumb.interact(bc_r, &self.cur_dir, ev) {
                BreadcrumbAction::Clicked(_, target) => {
                    self.navigate_into(&target);
                    dirty = true;
                }
                BreadcrumbAction::Redraw => dirty = true,
                _ => {}
            }
        }

        // 7. Welcome / Empty State vs Open Archive Workspace
        if self.parsed.is_none() {
            let w_open = self.tree.rectOf(id::WELCOME_OPEN);
            let w_create = self.tree.rectOf(id::WELCOME_CREATE);
            if w_open.w > 0 && self.ui.interact(id::WELCOME_OPEN, w_open, ev) {
                if self.awaiting_header_unlock {
                    self.prompt_unlock_password(win, false);
                } else {
                    self.open_dialog(win);
                }
                dirty = true;
            }
            if w_create.w > 0 && self.ui.interact(id::WELCOME_CREATE, w_create, ev) {
                self.show_new_archive_menu(w_create);
                dirty = true;
            }
        } else {
            let side_unlock = self.tree.rectOf(id::BTN_SIDE_UNLOCK);
            if side_unlock.w > 0 && self.ui.interact(id::BTN_SIDE_UNLOCK, side_unlock, ev) {
                self.prompt_unlock_password(win, false);
                dirty = true;
            }

            let table_r = self.tree.rectOf(id::MAIN_TABLE);
            let inner = Rect::new(
                table_r.x + 1,
                table_r.y + 1,
                (table_r.w - 2).max(80),
                (table_r.h - 2).max(60),
            );
            let lbls = self.table_col_labels();
            let cols = [
                TableColSpec::flex(&lbls[0]),
                TableColSpec::new(&lbls[1], 76, false, true),
                TableColSpec::new(&lbls[2], 82, true, true),
                TableColSpec::new(&lbls[3], 82, true, true),
                TableColSpec::new(&lbls[4], 96, false, true),
            ];
            match self.table.interact(inner, &cols, ev) {
                TableAction::HeaderClicked(col) => {
                    self.table.toggle_sort(col);
                    self.rebuild_browser_rows();
                    dirty = true;
                }
                TableAction::Selected(_) | TableAction::SelectionChanged | TableAction::Redraw => {
                    dirty = true;
                }
                TableAction::Activated(row_idx) => {
                    if let Some(BrowserRow::Folder { full_prefix, .. }) =
                        self.rows.get(row_idx).cloned()
                    {
                        self.navigate_into(&full_prefix);
                    } else if let Some(BrowserRow::Entry(idx)) = self.rows.get(row_idx) {
                        let is_locked = self
                            .parsed
                            .as_ref()
                            .and_then(|a| a.entries.get(*idx))
                            .map(|e| e.locked)
                            .unwrap_or(false);
                        if is_locked {
                            self.prompt_unlock_password(win, false);
                        }
                    }
                    dirty = true;
                }
                TableAction::RightClicked(row_idx, x, y) => {
                    self.table.select_single(row_idx);
                    self.show_table_context_menu(x, y);
                    dirty = true;
                }
                TableAction::EmptyRightClicked(x, y) => {
                    self.show_table_context_menu(x, y);
                    dirty = true;
                }
                TableAction::None => {}
            }
        }

        let (mx, my) = ev.coords();
        let over_table = self.parsed.is_some() && self.tree.rectOf(id::MAIN_TABLE).contains(mx, my);
        win.setCursor(if r_filter.w > 0 && r_filter.contains(mx, my) {
            cursor_kind::IBEAM
        } else if self.ui.hovered.is_some() || self.breadcrumb.is_over_segment() || over_table {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });
        let vis = self.ui.finish(ev);
        dirty || vis
    }

    fn show_table_context_menu(&mut self, x: i32, y: i32) {
        let l_ex1 = self.loc.tr("archive.ctx.extract_one", "Extract Selected...");
        let l_exa = self.loc.tr("archive.ctx.extract_all", "Extract All...");
        let l_unl = self.loc.tr("archive.ctx.unlock", "Unlock with Password...");
        let l_cp = self.loc.tr("archive.ctx.copy_name", "Copy Path");
        let l_op = self.loc.tr("archive.ctx.open", "Open Archive...");

        let mut items = vec![
            MenuEntry::item(CTX_EX_ONE, &l_ex1).with_icon(IconId::Package),
            MenuEntry::item(CTX_EX_ALL, &l_exa).with_icon(IconId::Folder),
        ];
        if self.has_locked() {
            items.push(MenuEntry::item(CTX_UNLOCK, &l_unl).with_icon(IconId::Lock));
        }
        items.push(
            MenuEntry::item(CTX_COPY_NAME, &l_cp)
                .with_icon(IconId::Copy)
                .with_divider(),
        );
        items.push(MenuEntry::item(CTX_OPEN, &l_op).with_icon(IconId::Folder));
        self.ctx_menu.show(x, y, self.win_w, self.win_h, items);
    }
}
