use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{
    clipboard_set, create_dir, cursor_kind, is_image_extension, list_dir_entries, notify,
    notify_tone, read_file_vec, sync, sys_config, write_file,
};
use libartan_ui::{
    ArtanWindow, IconId, ListAction, ListItem, MenuEntry, ModalResult, PointerEvent, Rect,
};

use crate::app::ArchiveApp;
use crate::data::codec::{build_tar, build_zip, parse_archive};
use crate::id;
use crate::models::archive_model::*;

impl ArchiveApp {
    pub(crate) fn toolbar_rects(&self) -> (Rect, [Rect; 5], Rect) {
        let bar = self.tree.rectOf(id::TOOLBAR);
        let btns = [
            self.tree.rectOf(id::BTN_OPEN),
            self.tree.rectOf(id::BTN_EXTRACT_ALL),
            self.tree.rectOf(id::BTN_EXTRACT_ONE),
            self.tree.rectOf(id::BTN_NEW_ZIP),
            self.tree.rectOf(id::BTN_NEW_TAR),
        ];
        (bar, btns, bar)
    }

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
        if bytes >= 1024 * 1024 {
            format!("{} MiB", bytes / (1024 * 1024))
        } else if bytes >= 1024 {
            format!("{} KiB", bytes / 1024)
        } else {
            format!("{} B", bytes)
        }
    }

    pub(crate) fn sync_list(&mut self) {
        let q = self.filter.text.trim().to_ascii_lowercase();
        self.visible_indices.clear();
        let mut items = Vec::new();
        if let Some(arc) = &self.parsed {
            for (i, ent) in arc.entries.iter().enumerate() {
                if !q.is_empty() && !ent.name.to_ascii_lowercase().contains(&q) {
                    continue;
                }
                self.visible_indices.push(i);
                let icon = if ent.is_dir {
                    IconId::Folder
                } else if is_image_extension(&ent.name) {
                    IconId::FileImage
                } else if ent.name.ends_with(".zip") || ent.name.ends_with(".tar") || ent.name.ends_with(".artapp") {
                    IconId::Package
                } else {
                    IconId::FileText
                };
                let sub = format!(
                    "{}  |  Packed: {}  |  CRC32: {:08X}",
                    ent.method,
                    Self::fmt_size(ent.packed_size as u64),
                    ent.crc32
                );
                let badge = if ent.is_dir {
                    String::from("DIR")
                } else {
                    Self::fmt_size(ent.size as u64)
                };
                let mut item = ListItem::new(ent.name.clone(), badge)
                    .with_subtitle(sub)
                    .with_icon(icon);
                if ent.is_dir {
                    item = item.accented();
                }
                items.push(item);
            }
        }
        self.list.set_items(items);
        self.list.selected = self.visible_indices.iter().position(|&idx| idx == self.selected);
    }

    pub(crate) fn open_archive(&mut self, path: &str) {
        let clean = path.trim();
        if clean.is_empty() {
            return;
        }
        let Some(bytes) = read_file_vec(clean) else {
            self.status = format!("Cannot read {}", clean);
            return;
        };
        match parse_archive(&bytes) {
            Ok(arc) => {
                let count = arc.entries.len();
                self.archive_path = String::from(clean);
                self.status = format!("Loaded {} ({} entries, {})", arc.kind, count, Self::fmt_size(bytes.len() as u64));
                self.parsed = Some(arc);
                self.selected = 0;
                self.sync_list();
            }
            Err(e) => {
                self.status = format!("Parse error: {}", e);
                self.parsed = None;
                self.sync_list();
            }
        }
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

    pub(crate) fn extract_entries(&mut self, dest_dir: &str, only_selected: bool) {
        let Some(arc) = &self.parsed else {
            return;
        };
        let base = dest_dir.trim().trim_end_matches('/');
        if base.is_empty() {
            return;
        }
        let _ = create_dir(base);
        let mut written = 0usize;
        for (i, ent) in arc.entries.iter().enumerate() {
            if only_selected && i != self.selected {
                continue;
            }
            let rel = ent.name.trim_start_matches('/').trim_start_matches("./");
            if rel.is_empty() || rel.contains("..") {
                continue;
            }
            let out_p = format!("{}/{}", base, rel.trim_end_matches('/'));
            if ent.is_dir {
                let _ = create_dir(&out_p);
            } else {
                Self::ensure_parents(&out_p);
                if write_file(&out_p, &ent.data).is_some() {
                    written += 1;
                }
            }
        }
        let _ = sync();
        self.status = format!(
            "{}: {} file(s) -> {}",
            self.loc.tr("archive.extracted", "Extracted successfully"),
            written,
            base
        );
        let _ = notify(
            &self.loc.tr("archive.title", "Archive Manager"),
            &self.status,
            notify_tone::SUCCESS,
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

    pub(crate) fn begin_create_archive(&mut self, win: &ArtanWindow, src: &str, is_zip: bool) {
        let stem = src.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("archive");
        let ext = if is_zip { "zip" } else { "tar" };
        let def_name = format!("{}.{}", stem, ext);
        let docs = Self::user_docs_dir();
        let _ = create_dir(&docs);
        self.pending_pack_src = String::from(src.trim());
        self.pending_pack_zip = is_zip;
        let title = if is_zip {
            self.loc.tr("archive.save_zip", "Save ZIP Archive")
        } else {
            self.loc.tr("archive.save_tar", "Save TAR Archive")
        };
        if !win.saveFileDialog(TAG_SAVE_ARCHIVE, &title, &docs, &def_name) {
            let fallback = format!("{}/{}", docs, def_name);
            self.create_archive_to(src, &fallback, is_zip);
        }
    }

    pub(crate) fn create_archive_to(&mut self, src: &str, out_path: &str, is_zip: bool) {
        let mut files = Vec::new();
        Self::collect_files_recursive(src, "", &mut files, 0);
        if files.is_empty() {
            self.status = self.loc.tr_fmt(
                "archive.no_files",
                "No readable files found at {path}",
                &[("path", src)],
            );
            return;
        }
        Self::ensure_parents(out_path);
        let bytes = if is_zip { build_zip(&files) } else { build_tar(&files) };
        if write_file(out_path, &bytes).is_some() {
            let _ = sync();
            self.status = format!(
                "{}: {} ({} files, {})",
                self.loc.tr("archive.created", "Archive created"),
                out_path,
                files.len(),
                Self::fmt_size(bytes.len() as u64)
            );
            let _ = notify(
                &self.loc.tr("archive.title", "Archive Manager"),
                &self.status,
                notify_tone::SUCCESS,
            );
            self.open_archive(out_path);
        } else {
            self.status = format!("Failed writing {}", out_path);
        }
    }

    pub(crate) fn open_dialog(&mut self, win: &ArtanWindow) {
        let title = self.loc.tr("archive.open", "Open Archive");
        let docs = Self::user_docs_dir();
        if !win.openFileDialog(TAG_OPEN, &title, &docs) {
            let body = self.loc.tr("archive.open_prompt", "Enter VFS .zip or .tar archive path:");
            self.modal.open_prompt(TAG_OPEN, &title, &body, &docs, "/Artan/Users/...", &title);
        }
    }


    pub(crate) fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(act) = picked {
                let docs = Self::user_docs_dir();
                let def_ex = format!("{}/extracted", docs);
                match act {
                    CTX_EX_ONE if self.parsed.is_some() => {
                        let title = self.loc.tr("archive.extract_one", "Extract File");
                        let body = self.loc.tr("archive.extract_prompt", "Extract archive entries into destination folder:");
                        self.modal.open_prompt(TAG_EXTRACT_ONE, &title, &body, &def_ex, "/Artan/Users/...", &title);
                    }
                    CTX_EX_ALL if self.parsed.is_some() => {
                        let title = self.loc.tr("archive.extract_all", "Extract All");
                        let body = self.loc.tr("archive.extract_prompt", "Extract archive entries into destination folder:");
                        self.modal.open_prompt(TAG_EXTRACT_ALL, &title, &body, &def_ex, "/Artan/Users/...", &title);
                    }
                    CTX_COPY_NAME => {
                        if let Some(ent) = self.parsed.as_ref().and_then(|a| a.entries.get(self.selected)) {
                            let _ = clipboard_set(&ent.name);
                            self.status = format!("Copied entry name: {}", ent.name);
                        }
                    }
                    CTX_OPEN => self.open_dialog(win),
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

        if self.modal.open {
            let res = self.modal.interact(self.win_w, self.win_h, &mut self.ui, ev);
            let vis = self.ui.finish(ev);
            match res {
                ModalResult::Confirmed(TAG_OPEN, val) => {
                    self.open_archive(&val);
                    return true;
                }
                ModalResult::Confirmed(TAG_EXTRACT_ALL, val) => {
                    self.extract_entries(&val, false);
                    return true;
                }
                ModalResult::Confirmed(TAG_EXTRACT_ONE, val) => {
                    self.extract_entries(&val, true);
                    return true;
                }
                ModalResult::Confirmed(TAG_PACK_ZIP, val) => {
                    self.begin_create_archive(win, &val, true);
                    return true;
                }
                ModalResult::Confirmed(TAG_PACK_TAR, val) => {
                    self.begin_create_archive(win, &val, false);
                    return true;
                }
                ModalResult::Cancelled => return true,
                _ => return vis,
            }
        }

        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let (tbar, btns, filter_r) = self.toolbar_rects();
        let mut dirty = false;
        let docs = Self::user_docs_dir();
        let def_ex = format!("{}/extracted", docs);

        let (f_dirty, _) = self.filter.interact(filter_r, ev);
        if f_dirty {
            self.sync_list();
            dirty = true;
        }
        if self.ui.interact(id::BTN_OPEN, btns[0], ev) {
            self.open_dialog(win);
            dirty = true;
        }
        if self.ui.interact(id::BTN_EXTRACT_ALL, btns[1], ev) && self.parsed.is_some() {
            let title = self.loc.tr("archive.extract_all", "Extract All");
            let body = self.loc.tr("archive.extract_prompt", "Extract archive entries into destination folder:");
            self.modal.open_prompt(TAG_EXTRACT_ALL, &title, &body, &def_ex, "/Artan/Users/...", &title);
            dirty = true;
        }
        if self.ui.interact(id::BTN_EXTRACT_ONE, btns[2], ev) && self.parsed.is_some() {
            let title = self.loc.tr("archive.extract_one", "Extract File");
            let body = self.loc.tr("archive.extract_prompt", "Extract archive entries into destination folder:");
            self.modal.open_prompt(TAG_EXTRACT_ONE, &title, &body, &def_ex, "/Artan/Users/...", &title);
            dirty = true;
        }
        if self.ui.interact(id::BTN_NEW_ZIP, btns[3], ev) {
            let title = self.loc.tr("archive.create_zip", "Create ZIP");
            let body = self.loc.tr("archive.pack_prompt", "Enter VFS file or folder path to archive:");
            self.modal.open_prompt(TAG_PACK_ZIP, &title, &body, &docs, "/Artan/Users/...", &title);
            dirty = true;
        }
        if self.ui.interact(id::BTN_NEW_TAR, btns[4], ev) {
            let title = self.loc.tr("archive.create_tar", "Create TAR");
            let body = self.loc.tr("archive.pack_prompt", "Enter VFS file or folder path to archive:");
            self.modal.open_prompt(TAG_PACK_TAR, &title, &body, &docs, "/Artan/Users/...", &title);
            dirty = true;
        }

        let mut excl = btns.to_vec();
        excl.push(filter_r);
        if !dirty && self.drag.interact(win, tbar, ev, &excl, true) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let lr = self.tree.rectOf(id::ARCHIVE_LIST);
        if let PointerEvent::Down { x, y, button: 2 } = ev {
            if lr.contains(x, y) {
                let l_ex1 = self.loc.tr("archive.ctx.extract_one", "Extract Selected Entry...");
                let l_exa = self.loc.tr("archive.ctx.extract_all", "Extract All Entries...");
                let l_cp = self.loc.tr("archive.ctx.copy_name", "Copy Entry Name");
                let l_op = self.loc.tr("archive.ctx.open", "Open Archive...");
                self.ctx_menu.show(
                    x,
                    y,
                    self.win_w,
                    self.win_h,
                    vec![
                        MenuEntry::item(CTX_EX_ONE, &l_ex1).with_icon(IconId::Package),
                        MenuEntry::item(CTX_EX_ALL, &l_exa).with_icon(IconId::Folder),
                        MenuEntry::item(CTX_COPY_NAME, &l_cp).with_icon(IconId::Notes).with_divider(),
                        MenuEntry::item(CTX_OPEN, &l_op).with_icon(IconId::Folder),
                    ],
                );
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        match self.list.interact(lr, ev) {
            ListAction::Selected(vis_idx) | ListAction::Activated(vis_idx) => {
                if let Some(&orig) = self.visible_indices.get(vis_idx) {
                    self.selected = orig;
                }
                dirty = true;
            }
            ListAction::Redraw => dirty = true,
            _ => {}
        }

        let (mx, my) = ev.coords();
        win.setCursor(if filter_r.contains(mx, my) {
            cursor_kind::IBEAM
        } else if self.ui.hovered.is_some() || lr.contains(mx, my) {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });
        let vis = self.ui.finish(ev);
        dirty || vis
    }
}
