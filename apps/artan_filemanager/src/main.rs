//! # Artan File Manager — Standalone Ring 3 `.artapp` Application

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
    clipboard_get_with_mime, clipboard_mime, clipboard_set_with_mime, list_dir, read_file,
    spawn_app, write_file,
};
use libartan_ui::{
    draw_button, draw_card, AppHandler, ArtanApp, ArtanWindow, ButtonVariant, Canvas, Color,
    PointerEvent, Rect, Theme, UiState, WidgetId, WindowConfig,
};

libartan::entry_point!(run);

const ID_BTN_UP: WidgetId = 10;
const ID_PLACE_BASE: WidgetId = 20;
const ID_ROW_BASE: WidgetId = 100;

const PLACES: [(&str, &str); 7] = [
    ("Root /", "/"),
    ("Users", "/Artan/Users"),
    ("User Apps", "/Artan/Apps"),
    ("Sys Apps", "/System/Apps"),
    ("Data", "/Data"),
    ("Wallpapers", "/System/ui/Wallpapers"),
    ("Fonts", "/System/Fonts"),
];

#[derive(Clone)]
struct DirEntry {
    name: String,
    is_dir: bool,
    size_label: String,
}

struct FileManagerWindow {
    ui: UiState,
    loc: LocaleCatalog,
    settings: AppSettings,
    cwd: String,
    entries: Vec<DirEntry>,
    selected_idx: Option<usize>,
    drag_candidate: Option<(String, i32, i32)>,
    preview: String,
    width: i32,
    height: i32,
}

impl FileManagerWindow {
    fn new() -> Self {
        let settings = AppSettings::load("artan.filemanager");
        let start = settings.get("cwd").unwrap_or("/").into();
        let mut s = Self {
            ui: UiState::new(),
            loc: LocaleCatalog::for_current_app("artan.filemanager"),
            settings,
            cwd: start,
            entries: Vec::new(),
            selected_idx: None,
            drag_candidate: None,
            preview: String::from("Click a folder or .artapp to open"),
            width: 500,
            height: 370,
        };
        s.refresh();
        s
    }

    fn refresh(&mut self) {
        self.entries.clear();
        let mut buf = vec![0u8; 16 * 1024];
        if let Some(n) = list_dir(&self.cwd, &mut buf) {
            if let Ok(text) = core::str::from_utf8(&buf[..n]) {
                for line in text.lines() {
                    let t = line.trim();
                    if let Some(rest) = t.strip_prefix("[DIR]") {
                        let name = rest.trim().trim_end_matches('/');
                        if !name.is_empty() {
                            self.entries.push(DirEntry {
                                name: String::from(name),
                                is_dir: true,
                                size_label: String::from("DIR"),
                            });
                        }
                    } else if let Some(rest) = t.strip_prefix("[FILE]") {
                        let r = rest.trim();
                        if let Some(idx) = r.rfind('(') {
                            let name = r[..idx].trim();
                            let sz = r[idx..].trim_matches(|c| c == '(' || c == ')').trim();
                            self.entries.push(DirEntry {
                                name: String::from(name),
                                is_dir: false,
                                size_label: String::from(sz),
                            });
                        } else if !r.is_empty() {
                            self.entries.push(DirEntry {
                                name: String::from(r),
                                is_dir: false,
                                size_label: String::new(),
                            });
                        }
                    }
                }
            }
        }
        self.entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
            (true, false) => core::cmp::Ordering::Less,
            (false, true) => core::cmp::Ordering::Greater,
            _ => a.name.cmp(&b.name),
        });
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
        self.refresh();
    }

    fn join_path(&self, name: &str) -> String {
        if self.cwd == "/" {
            format!("/{}", name)
        } else {
            format!("{}/{}", self.cwd, name)
        }
    }

    fn layout_rects(&self) -> (Rect, Rect, Rect, Rect, Rect) {
        let path_r = Rect::new(8, 8, (self.width - 96).max(120), 26);
        let up_r = Rect::new(self.width - 80, 8, 72, 26);
        let foot_h = 34;
        let body_y = 42;
        let body_h = (self.height - body_y - foot_h - 14).max(80);
        let side_w = if self.width >= 380 { 116 } else { 0 };
        let side_r = Rect::new(8, body_y, side_w, body_h);
        let list_x = if side_w > 0 { 8 + side_w + 8 } else { 8 };
        let list_r = Rect::new(list_x, body_y, (self.width - list_x - 8).max(120), body_h);
        let foot_r = Rect::new(8, self.height - foot_h - 6, (self.width - 16).max(120), foot_h);
        (path_r, up_r, side_r, list_r, foot_r)
    }

    fn dispatch_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;
        let (_path_r, up_r, side_r, list_r, _foot_r) = self.layout_rects();

        if self.ui.interact(ID_BTN_UP, up_r, ev) {
            self.navigate_up();
            acted = true;
        } else {
            let mut place_clicked = None;
            if side_r.w > 0 {
                for (i, &(_, p)) in PLACES.iter().enumerate() {
                    let r = Rect::new(side_r.x + 4, side_r.y + 4 + (i as i32) * 24, side_r.w - 8, 22);
                    if r.bottom() > side_r.bottom() {
                        break;
                    }
                    if self.ui.interact(ID_PLACE_BASE + i as WidgetId, r, ev) {
                        place_clicked = Some(p);
                    }
                }
            }
            if let Some(p) = place_clicked {
                self.cwd = String::from(p);
                self.refresh();
                acted = true;
            } else {
                let max_rows = ((list_r.h - 8) / 21).max(0) as usize;
                let mut row_clicked: Option<(usize, DirEntry)> = None;
                for (i, ent) in self.entries.iter().take(max_rows).enumerate() {
                    let r = Rect::new(list_r.x + 4, list_r.y + 4 + (i as i32) * 21, list_r.w - 8, 20);
                    if self.ui.interact(ID_ROW_BASE + i as WidgetId, r, ev) {
                        row_clicked = Some((i, ent.clone()));
                    }
                }
                if let Some((idx, ent)) = row_clicked {
                    self.selected_idx = Some(idx);
                    let target = self.join_path(&ent.name);
                    if ent.is_dir {
                        self.cwd = target;
                        self.selected_idx = None;
                        self.refresh();
                    } else {
                        let low = ent.name.to_ascii_lowercase();
                        if low.ends_with(".artapp") || low.ends_with(".elf") {
                            match spawn_app(&target, "") {
                                Some(pid) => {
                                    self.preview = format!("Launched {} (PID={})", ent.name, pid);
                                }
                                None => {
                                    self.preview = format!("Failed to launch {}", target);
                                }
                            }
                        } else {
                            let mut sample = [0u8; 256];
                            if let Some(n) = read_file(&target, &mut sample) {
                                if let Ok(txt) = core::str::from_utf8(&sample[..n]) {
                                    let first = txt.lines().next().unwrap_or("(empty)");
                                    self.preview = format!("{}: {}", ent.name, first);
                                } else {
                                    self.preview = format!("{} ({} binary)", ent.name, ent.size_label);
                                }
                            } else {
                                self.preview = format!("Selected: {}", target);
                            }
                        }
                    }
                    acted = true;
                }
            }
        }

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for FileManagerWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        win.setTitle(&self.loc.tr("filemanager.title", "File Manager"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("filemanager.title", "File Manager"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, left_held: bool) -> bool {
        if left_held {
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
        self.dispatch_pointer(PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        if button == 1 {
            let (_, _, _, list_r, _) = self.layout_rects();
            if list_r.contains(x, y) {
                let row = (y - list_r.y - 4) / 21;
                if row >= 0 && (row as usize) < self.entries.len() {
                    let idx = row as usize;
                    self.selected_idx = Some(idx);
                    let full = self.join_path(&self.entries[idx].name);
                    self.drag_candidate = Some((full, x, y));
                }
            }
        }
        self.dispatch_pointer(PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.drag_candidate = None;
        self.dispatch_pointer(PointerEvent::Up { x, y, button })
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        match ch {
            '\x03' => {
                // Ctrl+C: copy selected file/folder full VFS path to the system clipboard.
                if let Some(idx) = self.selected_idx {
                    if let Some(ent) = self.entries.get(idx) {
                        let path = self.join_path(&ent.name);
                        let _ = clipboard_set_with_mime(&path, clipboard_mime::FILE_PATHS);
                        self.preview = format!("Copied path: {}", path);
                        return true;
                    }
                }
                false
            }
            '\x05' => {
                // Ctrl+V: paste/duplicate a clipboard VFS file into the current directory.
                let (clip, mime) = clipboard_get_with_mime();
                let src = clip.lines().next().unwrap_or("").trim();
                if mime == clipboard_mime::FILE_PATHS && src.starts_with('/') {
                    let mut buf = vec![0u8; 256 * 1024];
                    if let Some(n) = read_file(src, &mut buf) {
                        let base = src.rsplit('/').next().unwrap_or("pasted.bin");
                        let dst = self.join_path(base);
                        let dst_final = if dst == src {
                            self.join_path(&format!("copy_{}", base))
                        } else {
                            dst
                        };
                        if write_file(&dst_final, &buf[..n]).is_some() {
                            self.refresh();
                            self.preview = format!("Pasted -> {} ({} B)", dst_final, n);
                            return true;
                        }
                    }
                    self.preview = format!("Cannot paste: {}", src);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let (path_r, up_r, side_r, list_r, foot_r) = self.layout_rects();

        draw_card(canvas, theme, path_r, 7);
        let plbl = self.loc.tr_fmt("dialog.path", "Path: {path}", &[("path", &self.cwd)]);
        canvas.draw_text(path_r.x + 8, path_r.y + 5, &plbl, theme.accent, path_r.w - 16);
        let up_lbl = self.loc.tr("dialog.up", "< Up");
        draw_button(canvas, theme, &self.ui, ID_BTN_UP, up_r, &up_lbl, ButtonVariant::Standard, 1);

        if side_r.w > 0 {
            draw_card(canvas, theme, side_r, 8);
            for (i, &(lbl, p)) in PLACES.iter().enumerate() {
                let r = Rect::new(side_r.x + 4, side_r.y + 4 + (i as i32) * 24, side_r.w - 8, 22);
                if r.bottom() > side_r.bottom() {
                    break;
                }
                let active = self.cwd == p;
                let hov = self.ui.is_hovered(ID_PLACE_BASE + i as WidgetId);
                if active {
                    canvas.fill_rounded_rect(r, 6, theme.accent.with_alpha(58));
                    canvas.stroke_rounded_rect(r, 6, theme.accent.with_alpha(200));
                } else if hov {
                    canvas.fill_rounded_rect(r, 6, theme.surface_alt.with_alpha(180));
                }
                let col = if active { theme.accent } else { theme.text_primary };
                canvas.draw_text(r.x + 6, r.y + 3, lbl, col, r.w - 12);
            }
        }

        draw_card(canvas, theme, list_r, 8);
        let max_rows = ((list_r.h - 8) / 21).max(0) as usize;
        for (i, ent) in self.entries.iter().take(max_rows).enumerate() {
            let r = Rect::new(list_r.x + 4, list_r.y + 4 + (i as i32) * 21, list_r.w - 8, 20);
            let hov = self.ui.is_hovered(ID_ROW_BASE + i as WidgetId);
            if hov {
                canvas.fill_rounded_rect(r, 6, theme.accent.with_alpha(54));
                canvas.stroke_rounded_rect(r, 6, theme.accent.with_alpha(160));
            } else if i % 2 == 1 {
                canvas.fill_rounded_rect(r, 4, theme.bg.with_alpha(90));
            }

            let low = ent.name.to_ascii_lowercase();
            let (tag, col) = if ent.is_dir {
                ("[DIR]", theme.warn_amber)
            } else if low.ends_with("-setup.artapp") {
                ("[SET]", theme.ok_green)
            } else if low.ends_with(".artapp") {
                ("[APP]", theme.accent)
            } else if low.ends_with(".png")
                || low.ends_with(".jpg")
                || low.ends_with(".jpeg")
                || low.ends_with(".gif")
                || low.ends_with(".webp")
                || low.ends_with(".bmp")
                || low.ends_with(".ico")
                || low.ends_with(".tga")
                || low.ends_with(".ppm")
                || low.ends_with(".pgm")
                || low.ends_with(".pbm")
                || low.ends_with(".pnm")
            {
                ("[IMG]", theme.ok_green)
            } else {
                ("[FIL]", theme.text_primary)
            };
            canvas.draw_text(r.x + 6, r.y + 2, tag, col, 46);
            let name_txt = if ent.is_dir {
                format!("{}/", ent.name)
            } else {
                ent.name.clone()
            };
            canvas.draw_text(r.x + 54, r.y + 2, &name_txt, col, (r.w - 126).max(32));
            if !ent.is_dir {
                canvas.draw_text_right(r, &ent.size_label, theme.text_muted, 1, 6);
            }
        }

        draw_card(canvas, theme, foot_r, 8);
        canvas.draw_text(foot_r.x + 10, foot_r.y + 9, &self.preview, theme.text_muted, foot_r.w - 20);
    }

    fn onSaveState(&mut self) {
        self.settings.set("cwd", self.cwd.clone());
        let _ = self.settings.save();
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.filemanager",
            title: "File Manager",
            width: 500,
            height: 370,
            min_width: 360,
            min_height: 260,
        },
        FileManagerWindow::new(),
    )
}
