//! # Artan Archive Manager (`archive.artapp`)
//!
//! Zero-dependency Ring 3 TAR (`ustar`) & ZIP (`Stored` + RFC 1951 `DEFLATE`) browser,
//! extractor, and archive creator built on Artan UI CSD.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

mod codec;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use codec::{build_tar, build_zip, parse_archive, ParsedArchive};
use libartan::locale::LocaleCatalog;
use libartan::{
    create_dir, cursor_kind, list_dir_entries, notify, notify_tone, read_file_vec, sync,
    write_file,
};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_table_header, draw_table_row, AppHandler, ArtanApp,
    ArtanWindow, ButtonVariant, Canvas, Color, CsdState, DragRegionState, ModalDialog, ModalResult,
    PointerEvent, Rect, ScrollState, TableColumn, Theme, UiState, WidgetId, WindowConfig,
    BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
};

libartan::entry_point!(main);

const ID_OPEN: WidgetId = 10;
const ID_EXTRACT_ALL: WidgetId = 11;
const ID_EXTRACT_ONE: WidgetId = 12;
const ID_NEW_ZIP: WidgetId = 13;
const ID_NEW_TAR: WidgetId = 14;
const ID_ROW_BASE: WidgetId = 100;

const TAG_OPEN: u32 = 1;
const TAG_EXTRACT_ALL: u32 = 2;
const TAG_EXTRACT_ONE: u32 = 3;
const TAG_PACK_ZIP: u32 = 4;
const TAG_PACK_TAR: u32 = 5;

struct ArchiveApp {
    loc: LocaleCatalog,
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    modal: ModalDialog,
    archive_path: String,
    parsed: Option<ParsedArchive>,
    selected: usize,
    scroll: ScrollState,
    status: String,
    win_w: i32,
    win_h: i32,
    init_arg: String,
}

impl ArchiveApp {
    fn new(arg: &str) -> Self {
        Self {
            loc: LocaleCatalog::for_current_app("artan.archive"),
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            modal: ModalDialog::new(),
            archive_path: String::new(),
            parsed: None,
            selected: 0,
            scroll: ScrollState::new(),
            status: String::new(),
            win_w: 760,
            win_h: 500,
            init_arg: String::from(arg.trim()),
        }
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
                self.status = format!("Loaded {} ({} entries, {} B)", arc.kind, count, bytes.len());
                self.parsed = Some(arc);
                self.selected = 0;
                self.scroll.offset = 0;
            }
            Err(e) => {
                self.status = format!("Parse error: {}", e);
                self.parsed = None;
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
        let _ = notify(&self.loc.tr("archive.title", "Artan Archive Manager"), &self.status, notify_tone::SUCCESS);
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
        let out_path = format!("/Artan/Users/artan/Documents/{}.{}", stem, ext);
        let bytes = if is_zip { build_zip(&files) } else { build_tar(&files) };
        if write_file(&out_path, &bytes).is_some() {
            let _ = sync();
            self.status = format!(
                "{}: {} ({} files, {} B)",
                self.loc.tr("archive.created", "Archive created"),
                out_path,
                files.len(),
                bytes.len()
            );
            let _ = notify(&self.loc.tr("archive.title", "Artan Archive Manager"), &self.status, notify_tone::SUCCESS);
            self.open_archive(&out_path);
        } else {
            self.status = format!("Failed writing {}", out_path);
        }
    }

    fn toolbar_rects(&self) -> (Rect, [Rect; 5]) {
        let bar = Rect::new(0, CSD_HEADER_H, self.win_w, 44);
        let y = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let btns = [
            Rect::new(14, y, 64, BUTTON_HEIGHT_COMPACT),
            Rect::new(84, y, 102, BUTTON_HEIGHT_COMPACT),
            Rect::new(192, y, 102, BUTTON_HEIGHT_COMPACT),
            Rect::new(306, y, 96, BUTTON_HEIGHT_COMPACT),
            Rect::new(408, y, 96, BUTTON_HEIGHT_COMPACT),
        ];
        (bar, btns)
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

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

        let (tbar, btns) = self.toolbar_rects();
        let mut dirty = false;
        if self.ui.interact(ID_OPEN, btns[0], ev) {
            let title = self.loc.tr("archive.open", "Open");
            let body = self.loc.tr("archive.open_prompt", "Enter VFS .zip or .tar archive path:");
            self.modal.open_prompt(TAG_OPEN, &title, &body, "/Artan/Users/artan/Documents/", "/Artan/Users/...", &title);
            dirty = true;
        }
        if self.ui.interact(ID_EXTRACT_ALL, btns[1], ev) && self.parsed.is_some() {
            let title = self.loc.tr("archive.extract_all", "Extract All");
            let body = self.loc.tr("archive.extract_prompt", "Extract archive entries into destination folder:");
            self.modal.open_prompt(TAG_EXTRACT_ALL, &title, &body, "/Artan/Users/artan/Documents/extracted", "/Artan/Users/...", &title);
            dirty = true;
        }
        if self.ui.interact(ID_EXTRACT_ONE, btns[2], ev) && self.parsed.is_some() {
            let title = self.loc.tr("archive.extract_one", "Extract File");
            let body = self.loc.tr("archive.extract_prompt", "Extract archive entries into destination folder:");
            self.modal.open_prompt(TAG_EXTRACT_ONE, &title, &body, "/Artan/Users/artan/Documents/extracted", "/Artan/Users/...", &title);
            dirty = true;
        }
        if self.ui.interact(ID_NEW_ZIP, btns[3], ev) {
            let title = self.loc.tr("archive.create_zip", "Create ZIP");
            let body = self.loc.tr("archive.pack_prompt", "Enter VFS file or folder path to archive:");
            self.modal.open_prompt(TAG_PACK_ZIP, &title, &body, "/Artan/Users/artan/Documents", "/Artan/Users/...", &title);
            dirty = true;
        }
        if self.ui.interact(ID_NEW_TAR, btns[4], ev) {
            let title = self.loc.tr("archive.create_tar", "Create TAR");
            let body = self.loc.tr("archive.pack_prompt", "Enter VFS file or folder path to archive:");
            self.modal.open_prompt(TAG_PACK_TAR, &title, &body, "/Artan/Users/artan/Documents", "/Artan/Users/...", &title);
            dirty = true;
        }

        if self.drag.interact(win, tbar, ev, &btns, true) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let card = Rect::new(14, CSD_HEADER_H + 50, self.win_w - 28, self.win_h - CSD_HEADER_H - 84);
        let rows_y0 = card.y + 38;
        let rows_h = (card.bottom() - rows_y0 - 8).max(28);
        let count = self.parsed.as_ref().map(|a| a.entries.len()).unwrap_or(0);
        self.scroll.set_bounds((count as i32) * 28, rows_h);
        if self.scroll.interact_scrollbar(Rect::new(card.right() - 12, rows_y0, 8, rows_h), ev) {
            dirty = true;
        }
        for i in 0..count {
            let ry = rows_y0 + (i as i32) * 28 - self.scroll.offset;
            if ry + 26 < rows_y0 || ry > card.bottom() - 8 {
                continue;
            }
            if self.ui.interact(ID_ROW_BASE + i as WidgetId, Rect::new(card.x + 8, ry, card.w - 24, 26), ev) {
                self.selected = i;
                dirty = true;
            }
        }

        win.setCursor(if self.ui.hovered.is_some() { cursor_kind::HAND } else { cursor_kind::ARROW });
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
        self.scroll.scroll_wheel(delta_y, 28)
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
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let title = self.loc.tr("archive.title", "Artan Archive Manager");
        let badge = self.parsed.as_ref().map(|a| a.kind).unwrap_or("ZIP / TAR");
        CsdState::draw_header(canvas, theme, &self.ui, &title, badge);

        let (tbar, btns) = self.toolbar_rects();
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
        draw_divider(canvas, theme, 8, tbar.bottom() - 1, self.win_w - 16);

        let card = Rect::new(14, CSD_HEADER_H + 50, self.win_w - 28, self.win_h - CSD_HEADER_H - 84);
        draw_card(canvas, theme, card, 12);

        let cols = [
            TableColumn { label: "Name", width: (card.w - 348).max(150), right_align: false },
            TableColumn { label: "Method", width: 72, right_align: false },
            TableColumn { label: "Size", width: 82, right_align: true },
            TableColumn { label: "Packed", width: 82, right_align: true },
            TableColumn { label: "CRC32", width: 92, right_align: true },
        ];
        draw_table_header(canvas, theme, Rect::new(card.x + 8, card.y + 8, card.w - 16, 26), &cols);

        if let Some(arc) = &self.parsed {
            let rows_y0 = card.y + 38;
            let rows_h = (card.bottom() - rows_y0 - 8).max(28);
            self.scroll.set_bounds((arc.entries.len() as i32) * 28, rows_h);
            for (i, ent) in arc.entries.iter().enumerate() {
                let ry = rows_y0 + (i as i32) * 28 - self.scroll.offset;
                if ry + 26 < rows_y0 || ry > card.bottom() - 8 {
                    continue;
                }
                let sz = format!("{} B", ent.size);
                let pk = format!("{} B", ent.packed_size);
                let crc = format!("{:08X}", ent.crc32);
                draw_table_row(
                    canvas,
                    theme,
                    Rect::new(card.x + 8, ry, card.w - 24, 26),
                    &cols,
                    &[&ent.name, ent.method, &sz, &pk, &crc],
                    i == self.selected,
                    self.ui.is_hovered(ID_ROW_BASE + i as WidgetId),
                    if ent.is_dir { Some(theme.accent) } else { None },
                );
            }
            self.scroll
                .draw_scrollbar(canvas, theme, Rect::new(card.right() - 12, rows_y0, 8, rows_h));
        } else {
            let empty = self.loc.tr("archive.empty", "Open or drop any .zip or .tar archive.");
            canvas.draw_text_centered(card, &empty, theme.text_muted, 1);
        }

        // Status footer
        let fy = self.win_h - 24;
        let msg = if self.status.is_empty() { &self.archive_path } else { &self.status };
        canvas.draw_text(14, fy, msg, theme.text_muted, self.win_w - 28);

        self.modal.draw(canvas, theme, &self.ui);
    }
}

fn main(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.archive");
    let title = loc.tr("archive.title", "Artan Archive Manager");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.archive",
            title: &title,
            width: 760,
            height: 500,
            min_width: 560,
            min_height: 360,
        },
        ArchiveApp::new(args),
    )
}
