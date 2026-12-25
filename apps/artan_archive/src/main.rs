//! # Artan Archive Studio (`archive.artapp` — Artan UI CSD)
//!
//! Zero-dependency Ring 3 TAR (`ustar`) & ZIP (`Stored` + RFC 1951 `DEFLATE`) browser,
//! extractor, previewer, and archive creator built on Artan UI:
//! - Native `Layer 5` File Open dialog (`win.openFileDialog`) + active-user Documents discovery
//! - Archive summary strip + live entry filter `TextInput`
//! - `44px` `ListView` with file-type icons, compression method/CRC subtitles, and human sizes
//! - Built-in **Quick Entry Preview Card** (UTF-8 text preview or hex header summary) + right-click `ContextMenuState`.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

mod codec;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use codec::{build_tar, build_zip, parse_archive, ParsedArchive};
use libartan::locale::LocaleCatalog;
use libartan::{
    clipboard_set, create_dir, cursor_kind, is_image_extension, list_dir_entries, notify,
    notify_tone, read_file_vec, sync, sys_config, write_file,
};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_label, AppHandler, ArtanApp, ArtanWindow,
    ButtonVariant, Canvas, Color, ContextMenuState, CsdState, DragRegionState, IconId, ListAction,
    ListItem, ListView, MenuEntry, ModalDialog, ModalResult, PointerEvent, Rect, TextAlign,
    TextInput, TextTone, Theme, UiState, WidgetEvent, WidgetId, WindowConfig,
    BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
};

libartan::entry_point!(main);

const ID_OPEN: WidgetId = 10;
const ID_EXTRACT_ALL: WidgetId = 11;
const ID_EXTRACT_ONE: WidgetId = 12;
const ID_NEW_ZIP: WidgetId = 13;
const ID_NEW_TAR: WidgetId = 14;

const TAG_OPEN: u32 = 1;
const TAG_EXTRACT_ALL: u32 = 2;
const TAG_EXTRACT_ONE: u32 = 3;
const TAG_PACK_ZIP: u32 = 4;
const TAG_PACK_TAR: u32 = 5;

const CTX_EX_ONE: u32 = 1;
const CTX_EX_ALL: u32 = 2;
const CTX_COPY_NAME: u32 = 3;
const CTX_OPEN: u32 = 4;

struct ArchiveApp {
    loc: LocaleCatalog,
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    ctx_menu: ContextMenuState,
    modal: ModalDialog,
    filter: TextInput,
    list: ListView,
    archive_path: String,
    parsed: Option<ParsedArchive>,
    visible_indices: Vec<usize>,
    selected: usize,
    status: String,
    win_w: i32,
    win_h: i32,
    init_arg: String,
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
            parsed: None,
            visible_indices: Vec::new(),
            selected: 0,
            status: String::new(),
            win_w: 800,
            win_h: 540,
            init_arg: String::from(arg.trim()),
        }
    }

    fn user_docs_dir() -> String {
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

    fn fmt_size(bytes: u64) -> String {
        if bytes >= 1024 * 1024 {
            format!("{} MiB", bytes / (1024 * 1024))
        } else if bytes >= 1024 {
            format!("{} KiB", bytes / 1024)
        } else {
            format!("{} B", bytes)
        }
    }

    fn sync_list(&mut self) {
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

    fn open_archive(&mut self, path: &str) {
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

    fn ensure_parents(path: &str) {
        let mut acc = String::new();
        let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        for p in parts.iter().take(parts.len().saturating_sub(1)) {
            acc.push('/');
            acc.push_str(p);
            let _ = create_dir(&acc);
        }
    }

    fn extract_entries(&mut self, dest_dir: &str, only_selected: bool) {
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
            &self.loc.tr("archive.title", "Artan Archive Manager"),
            &self.status,
            notify_tone::SUCCESS,
        );
    }

    fn collect_files(src: &str, out: &mut Vec<(String, Vec<u8>)>) {
        let clean = src.trim().trim_end_matches('/');
        if clean.is_empty() {
            return;
        }
        let ents = list_dir_entries(clean);
        if !ents.is_empty() {
            for ent in ents {
                if !ent.is_dir {
                    let full = format!("{}/{}", clean, ent.name);
                    if let Some(bytes) = read_file_vec(&full) {
                        out.push((ent.name, bytes));
                    }
                }
            }
            return;
        }
        if let Some(bytes) = read_file_vec(clean) {
            let name = String::from(clean.rsplit('/').next().unwrap_or("file"));
            out.push((name, bytes));
        }
    }

    fn create_archive(&mut self, src: &str, is_zip: bool) {
        let mut files = Vec::new();
        Self::collect_files(src, &mut files);
        if files.is_empty() {
            self.status = format!("No readable files found at {}", src);
            return;
        }
        let stem = src.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("archive");
        let ext = if is_zip { "zip" } else { "tar" };
        let docs = Self::user_docs_dir();
        let _ = create_dir(&docs);
        let out_path = format!("{}/{}.{}", docs, stem, ext);
        let bytes = if is_zip { build_zip(&files) } else { build_tar(&files) };
        if write_file(&out_path, &bytes).is_some() {
            let _ = sync();
            self.status = format!(
                "{}: {} ({} files, {})",
                self.loc.tr("archive.created", "Archive created"),
                out_path,
                files.len(),
                Self::fmt_size(bytes.len() as u64)
            );
            let _ = notify(
                &self.loc.tr("archive.title", "Artan Archive Manager"),
                &self.status,
                notify_tone::SUCCESS,
            );
            self.open_archive(&out_path);
        } else {
            self.status = format!("Failed writing {}", out_path);
        }
    }

    fn open_dialog(&mut self, win: &ArtanWindow) {
        let title = self.loc.tr("archive.open", "Open Archive");
        let docs = Self::user_docs_dir();
        if !win.openFileDialog(TAG_OPEN, &title, &docs) {
            let body = self.loc.tr("archive.open_prompt", "Enter VFS .zip or .tar archive path:");
            self.modal.open_prompt(TAG_OPEN, &title, &body, &docs, "/Artan/Users/...", &title);
        }
    }

    fn toolbar_rects(&self) -> (Rect, [Rect; 5], Rect) {
        let bar = Rect::new(0, CSD_HEADER_H, self.win_w, 46);
        let y = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let btns = [
            Rect::new(14, y, 64, BUTTON_HEIGHT_COMPACT),
            Rect::new(84, y, 96, BUTTON_HEIGHT_COMPACT),
            Rect::new(186, y, 96, BUTTON_HEIGHT_COMPACT),
            Rect::new(292, y, 88, BUTTON_HEIGHT_COMPACT),
            Rect::new(386, y, 88, BUTTON_HEIGHT_COMPACT),
        ];
        let fx = 486;
        let filter_r = Rect::new(fx, bar.y + 8, (self.win_w - fx - 14).max(110), 30);
        (bar, btns, filter_r)
    }

    fn list_rect(&self) -> Rect {
        let y = CSD_HEADER_H + 54;
        Rect::new(14, y, (self.win_w - 28).max(200), (self.win_h - y - 134).max(120))
    }

    fn preview_rect(&self) -> Rect {
        let lr = self.list_rect();
        Rect::new(14, lr.bottom() + 8, (self.win_w - 28).max(200), 94)
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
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
                    self.create_archive(&val, true);
                    return true;
                }
                ModalResult::Confirmed(TAG_PACK_TAR, val) => {
                    self.create_archive(&val, false);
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
        if self.ui.interact(ID_OPEN, btns[0], ev) {
            self.open_dialog(win);
            dirty = true;
        }
        if self.ui.interact(ID_EXTRACT_ALL, btns[1], ev) && self.parsed.is_some() {
            let title = self.loc.tr("archive.extract_all", "Extract All");
            let body = self.loc.tr("archive.extract_prompt", "Extract archive entries into destination folder:");
            self.modal.open_prompt(TAG_EXTRACT_ALL, &title, &body, &def_ex, "/Artan/Users/...", &title);
            dirty = true;
        }
        if self.ui.interact(ID_EXTRACT_ONE, btns[2], ev) && self.parsed.is_some() {
            let title = self.loc.tr("archive.extract_one", "Extract File");
            let body = self.loc.tr("archive.extract_prompt", "Extract archive entries into destination folder:");
            self.modal.open_prompt(TAG_EXTRACT_ONE, &title, &body, &def_ex, "/Artan/Users/...", &title);
            dirty = true;
        }
        if self.ui.interact(ID_NEW_ZIP, btns[3], ev) {
            let title = self.loc.tr("archive.create_zip", "Create ZIP");
            let body = self.loc.tr("archive.pack_prompt", "Enter VFS file or folder path to archive:");
            self.modal.open_prompt(TAG_PACK_ZIP, &title, &body, &docs, "/Artan/Users/...", &title);
            dirty = true;
        }
        if self.ui.interact(ID_NEW_TAR, btns[4], ev) {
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

        let lr = self.list_rect();
        if let PointerEvent::Down { x, y, button: 2 } = ev {
            if lr.contains(x, y) {
                self.ctx_menu.show(
                    x,
                    y,
                    self.win_w,
                    self.win_h,
                    vec![
                        MenuEntry::item(CTX_EX_ONE, "Extract Selected Entry...").with_icon(IconId::Package),
                        MenuEntry::item(CTX_EX_ALL, "Extract All Entries...").with_icon(IconId::Folder),
                        MenuEntry::item(CTX_COPY_NAME, "Copy Entry Name").with_icon(IconId::Notes).with_divider(),
                        MenuEntry::item(CTX_OPEN, "Open Archive...").with_icon(IconId::Folder),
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

impl AppHandler for ArchiveApp {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        let arg = self.init_arg.clone();
        if !arg.is_empty() {
            self.open_archive(&arg);
        }
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("archive.title", "Artan Archive Manager"));
    }

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if accepted && tag == TAG_OPEN && !value.trim().is_empty() {
            self.open_archive(value);
            return true;
        }
        false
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
        let lr = self.list_rect();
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

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.modal.open {
            let (dirty, res) = self.modal.handle_key(ch);
            match res {
                ModalResult::Confirmed(TAG_OPEN, val) => { self.open_archive(&val); return true; }
                ModalResult::Confirmed(TAG_EXTRACT_ALL, val) => { self.extract_entries(&val, false); return true; }
                ModalResult::Confirmed(TAG_EXTRACT_ONE, val) => { self.extract_entries(&val, true); return true; }
                ModalResult::Confirmed(TAG_PACK_ZIP, val) => { self.create_archive(&val, true); return true; }
                ModalResult::Confirmed(TAG_PACK_TAR, val) => { self.create_archive(&val, false); return true; }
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
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("archive.title", "Artan Archive Manager");
        let badge = if let Some(arc) = &self.parsed {
            let tot_sz: u64 = arc.entries.iter().map(|e| e.size as u64).sum();
            format!("{} · {} items · {}", arc.kind, arc.entries.len(), Self::fmt_size(tot_sz))
        } else {
            String::from("ZIP / TAR")
        };
        CsdState::draw_header(canvas, theme, &self.ui, &title, &badge);

        let (tbar, btns, filter_r) = self.toolbar_rects();
        let l_open = self.loc.tr("archive.open", "Open");
        let l_exall = self.loc.tr("archive.extract_all", "Extract All");
        let l_exone = self.loc.tr("archive.extract_one", "Extract File");
        let l_zip = self.loc.tr("archive.create_zip", "Create ZIP");
        let l_tar = self.loc.tr("archive.create_tar", "Create TAR");
        draw_button(canvas, theme, &self.ui, ID_OPEN, btns[0], &l_open, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_EXTRACT_ALL, btns[1], &l_exall, ButtonVariant::Primary, 1);
        draw_button(canvas, theme, &self.ui, ID_EXTRACT_ONE, btns[2], &l_exone, ButtonVariant::Operator, 1);
        draw_button(canvas, theme, &self.ui, ID_NEW_ZIP, btns[3], &l_zip, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_NEW_TAR, btns[4], &l_tar, ButtonVariant::Standard, 1);
        let f_hov = filter_r.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.filter
            .draw_styled(canvas, theme, filter_r, self.filter.focused, f_hov, true);
        draw_divider(canvas, theme, 8, tbar.bottom() - 1, self.win_w - 16);

        let lr = self.list_rect();
        self.list.draw(canvas, theme, lr, true);

        // Quick Entry Preview Card
        let pr = self.preview_rect();
        draw_card(canvas, theme, pr, 12);
        if let Some(ent) = self.parsed.as_ref().and_then(|a| a.entries.get(self.selected)) {
            draw_icon(
                canvas,
                theme,
                if ent.is_dir { IconId::Folder } else { IconId::FileText },
                pr.x + 12,
                pr.y + 10,
                18,
                255,
            );
            let hdr = format!(
                "{}  ({} / {} packed · CRC {:08X})",
                ent.name,
                Self::fmt_size(ent.size as u64),
                Self::fmt_size(ent.packed_size as u64),
                ent.crc32
            );
            canvas.draw_text(pr.x + 36, pr.y + 11, &hdr, theme.accent, pr.w - 48);

            if ent.is_dir {
                canvas.draw_text_px(pr.x + 14, pr.y + 38, "Directory entry inside archive.", theme.text_muted, 13, pr.w - 28);
            } else if let Ok(txt) = core::str::from_utf8(&ent.data) {
                let mut ly = pr.y + 34;
                for line in txt.lines().take(3) {
                    canvas.draw_text_px(pr.x + 14, ly, line, theme.text_primary, 13, pr.w - 28);
                    ly += 18;
                }
            } else {
                let mut hex = String::from("Binary preview: ");
                for b in ent.data.iter().take(20) {
                    hex.push_str(&format!("{:02X} ", b));
                }
                canvas.draw_text_px(pr.x + 14, pr.y + 38, &hex, theme.text_muted, 13, pr.w - 28);
            }
        } else {
            draw_label(
                canvas,
                theme,
                Rect::new(pr.x + 14, pr.y + 36, pr.w - 28, 20),
                "Select an archive entry above for instant text or binary inspection",
                TextTone::Muted,
                TextAlign::Left,
            );
        }

        // Status footer
        let fy = self.win_h - 22;
        let msg = if self.status.is_empty() {
            &self.archive_path
        } else {
            &self.status
        };
        canvas.draw_text_px(14, fy, msg, theme.text_muted, 13, self.win_w - 28);

        self.modal.draw(canvas, theme, &self.ui);
        self.ctx_menu.draw(canvas, theme);
    }
}

fn main(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.archive");
    let title = loc.tr("archive.title", "Artan Archive Manager");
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
