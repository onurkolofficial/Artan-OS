//! # Dosya Yoneticisi / File Manager Application (`kernel/src/ui/apps/filemanager.rs`)
//!
//! Responsive graphical file manager implementing [`DesktopApp`]:
//! - Restores its last visited directory from `/Data/Artan/filemanager.state` in `onCreate`
//!   and saves it automatically in `onSaveState`.
//! - Dynamically adapts its visible directory row count to any resized/maximized window height.
//! - Launches `.elf` binaries via [`DesktopAction::RunElfInTerminal`] and previews PNG/JPEG images.

#![allow(non_snake_case)]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::timer;
use crate::framebuffer::RgbColor;
use crate::fs::{self, VfsDirEntry, VfsNodeKind};
use crate::ui::compositor::Compositor;
use crate::ui::effects::GlassStyle;
use crate::ui::image::ImageBuffer;
use crate::ui::lifecycle::{AppContext, AppMouseEvent, DesktopAction, DesktopApp};
use crate::ui::theme::{ArtanTheme, Rect};

/// Persistent file storing the user's last visited directory in `Dosya Yoneticisi`.
const FILEMANAGER_STATE_PATH: &str = "/Data/Artan/filemanager.state";

#[inline]
fn is_image_filename(name: &str) -> bool {
    let lower_ok = |ext: &str| -> bool {
        name.len() > ext.len() && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext)
    };
    lower_ok(".png") || lower_ok(".jpg") || lower_ok(".jpeg")
}

/// Interactive `Dosya Yoneticisi` (File Manager) desktop application.
pub struct FileManagerApp {
    instance_index: u32,
    current_path: String,
    entries: Vec<VfsDirEntry>,
    preview_title: String,
    preview_line: String,
    preview_meta: String,
    preview_thumb: Option<ImageBuffer>,
    client_w: i32,
    client_h: i32,
}

impl FileManagerApp {
    /// Creates a new `FileManagerApp` instance.
    pub fn new(instance_index: u32) -> Self {
        Self {
            instance_index,
            current_path: String::from("/"),
            entries: Vec::new(),
            preview_title: String::from("Ipucu"),
            preview_line: String::from("Klasor, .elf veya gorsel tiklayin"),
            preview_meta: String::new(),
            preview_thumb: None,
            client_w: 436,
            client_h: 320,
        }
    }

    fn refresh(&mut self) {
        self.entries = fs::list_dir(&self.current_path).unwrap_or_default();
    }

    fn navigate_up(&mut self) {
        if self.current_path == "/" {
            return;
        }
        let trimmed = self.current_path.trim_end_matches('/');
        let parent = match trimmed.rfind('/') {
            Some(0) | None => String::from("/"),
            Some(idx) => String::from(&trimmed[..idx]),
        };
        self.current_path = parent;
        self.refresh();
    }

    fn compute_max_rows(&self, height: i32) -> usize {
        let footer_h = if self.preview_thumb.is_some() { 90 } else { 38 };
        let list_h = (height - 36 - footer_h).max(40);
        ((list_h - 8) / 20).max(1) as usize
    }
}

impl DesktopApp for FileManagerApp {
    fn app_id(&self) -> &'static str {
        "artan.filemanager"
    }

    fn default_title(&self) -> &str {
        "Dosya Yoneticisi"
    }

    fn min_size(&self) -> (i32, i32) {
        (360, 240)
    }

    fn onCreate(&mut self, ctx: &mut AppContext) {
        if self.instance_index > 1 {
            ctx.set_title(format!("Dosya Yoneticisi #{}", self.instance_index));
        }

        // Restore previously saved directory from `/Data/Artan/filemanager.state` if valid.
        if let Ok(bytes) = fs::read_file(FILEMANAGER_STATE_PATH) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                if let Some(first) = txt.lines().next() {
                    let saved = first.trim().strip_prefix("path=").unwrap_or(first.trim());
                    if !saved.is_empty() && fs::dir_exists(saved) {
                        self.current_path = String::from(saved);
                    }
                }
            }
        }
        self.refresh();
    }

    fn onStart(&mut self, _ctx: &mut AppContext) {
        self.refresh();
    }

    fn onResume(&mut self, _ctx: &mut AppContext) {
        self.refresh();
    }

    fn onPause(&mut self, _ctx: &mut AppContext) {}

    fn onSaveState(&mut self, _ctx: &mut AppContext) {
        let payload = format!("path={}\n", self.current_path);
        let _ = fs::write_file(FILEMANAGER_STATE_PATH, payload.as_bytes());
    }

    fn onClose(&mut self, _ctx: &mut AppContext) -> bool {
        true
    }

    fn onResize(&mut self, _ctx: &mut AppContext, width: i32, height: i32) {
        self.client_w = width;
        self.client_h = height;
    }

    fn onAsyncOutput(&mut self, _msg: &str, _theme: &ArtanTheme) -> bool {
        self.refresh();
        false
    }

    fn onMouse(&mut self, ctx: &mut AppContext, ev: AppMouseEvent) -> bool {
        if !ev.left_pressed {
            return false;
        }

        // `[ < Ust ]` parent directory button in top-right of client area
        if (0..26).contains(&ev.y) && ev.x >= ev.client_w - 74 {
            self.navigate_up();
            return true;
        }

        // Directory / file list rows starting at `y = 34`
        if ev.y >= 34 {
            let max_vis = self.compute_max_rows(ev.client_h);
            let row = ((ev.y - 34) / 20) as usize;
            if row < self.entries.len().min(max_vis) {
                let entry = self.entries[row].clone();
                let full_path = if self.current_path == "/" {
                    format!("/{}", entry.name)
                } else {
                    format!("{}/{}", self.current_path, entry.name)
                };

                match entry.kind {
                    VfsNodeKind::Directory => {
                        self.current_path = full_path;
                        self.refresh();
                    }
                    VfsNodeKind::File => {
                        if entry.name.ends_with(".elf") || entry.name.ends_with(".ELF") {
                            self.preview_thumb = None;
                            self.preview_title = entry.name.clone();
                            self.preview_line = format!("Calistirildi: {}", full_path);
                            ctx.emit(DesktopAction::RunElfInTerminal {
                                path: full_path,
                                args: String::new(),
                            });
                        } else if is_image_filename(&entry.name) {
                            let t0 = timer::ticks();
                            match ImageBuffer::load_from_vfs_fit(&full_path, 148, 72) {
                                Ok(img) => {
                                    let dt_ms = timer::ticks().saturating_sub(t0) * 10;
                                    self.preview_title = entry.name.clone();
                                    self.preview_line = format!(
                                        "{} {}x{} ({}ms)",
                                        img.format.as_str(),
                                        img.orig_width,
                                        img.orig_height,
                                        dt_ms
                                    );
                                    self.preview_meta = format!(
                                        "Alfa: {} | {} KB",
                                        if img.has_alpha { "Evet" } else { "Hayir" },
                                        (entry.size + 512) / 1024
                                    );
                                    self.preview_thumb = Some(img);
                                }
                                Err(err) => {
                                    self.preview_thumb = None;
                                    self.preview_title = entry.name.clone();
                                    self.preview_line = format!("Cozme hatasi: {}", err);
                                }
                            }
                        } else if let Ok(bytes) = fs::read_file(&full_path) {
                            self.preview_thumb = None;
                            self.preview_title =
                                if let Some((yr, mo, da, hr, mi, _)) = fs::modified_timestamp(&full_path) {
                                    format!(
                                        "{} ({:04}-{:02}-{:02} {:02}:{:02})",
                                        entry.name, yr, mo, da, hr, mi
                                    )
                                } else {
                                    entry.name.clone()
                                };
                            if let Ok(txt) = core::str::from_utf8(&bytes) {
                                let first = txt.lines().next().unwrap_or("(bos metin dosyasi)");
                                self.preview_line = String::from(first);
                            } else {
                                self.preview_line = format!("Ikili dosya ({} bayt)", bytes.len());
                            }
                        }
                    }
                }
                return true;
            }
        }
        false
    }

    fn onRender(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        rect: Rect,
        _is_focused: bool,
        _tick: u64,
    ) {
        let x = rect.x;
        let y = rect.y;
        let w = rect.w;
        let h = rect.h;

        comp.fill_rounded_rect_alpha(x, y, (w - 76).max(40), 24, 4, theme.canvas, 206);
        comp.stroke_rect(x, y, (w - 76).max(40), 24, theme.border_inactive);
        let loc = format!("Konum: {}", self.current_path);
        comp.draw_text_clipped(x + 8, y + 4, &loc, theme.dir_cyan, (w - 90).max(24));

        let up_x = x + w - 70;
        comp.fill_rounded_rect_alpha(up_x, y, 70, 24, 4, theme.surface_alt, 220);
        comp.stroke_rect(up_x, y, 70, 24, theme.border_inactive);
        comp.draw_text_clipped(up_x + 8, y + 4, "< Ust", theme.text_primary, 58);

        let has_thumb = self.preview_thumb.is_some();
        let footer_h = if has_thumb { 90 } else { 38 };
        let list_y = y + 30;
        let list_h = (h - 36 - footer_h).max(40);

        comp.fill_rounded_rect_alpha(x, list_y, w, list_h, 4, theme.canvas, 204);
        comp.stroke_rect(x, list_y, w, list_h, theme.border_inactive);

        let max_items = self.compute_max_rows(h);
        let name_col_w = ((w - 160) / 9).clamp(14, 48) as usize;

        for (i, ent) in self.entries.iter().take(max_items).enumerate() {
            let ry = list_y + 4 + (i as i32) * 20;
            if i % 2 == 1 {
                comp.fill_rect_alpha(x + 2, ry - 1, w - 4, 19, theme.surface_alt, 118);
            }
            match ent.kind {
                VfsNodeKind::Directory => {
                    let label = format!("[DIR]  {}/", ent.name);
                    comp.draw_text_clipped(x + 8, ry + 1, &label, theme.dir_cyan, w - 16);
                }
                VfsNodeKind::File => {
                    let is_app = ent.name.ends_with(".elf") || ent.name.ends_with(".ELF");
                    let is_img = is_image_filename(&ent.name);
                    let (tag, col) = if is_app {
                        ("[APP]", theme.ok_green)
                    } else if is_img {
                        ("[IMG]", theme.warn_amber)
                    } else {
                        ("[DOS]", theme.text_primary)
                    };
                    let label = format!(
                        "{}  {:<width$} {:>7} B",
                        tag,
                        ent.name,
                        ent.size,
                        width = name_col_w
                    );
                    comp.draw_text_clipped(x + 8, ry + 1, &label, col, w - 16);
                }
            }
        }

        let foot_y = list_y + list_h + 6;
        if let Some(thumb) = &self.preview_thumb {
            comp.draw_glass_surface(
                x,
                foot_y,
                w,
                footer_h,
                GlassStyle::frosted_card(theme.surface_alt, theme.border_active, theme.is_light()),
            );

            let box_x = x + 8;
            let box_y = foot_y + 8;
            let box_w = 152;
            let box_h = footer_h - 16;
            for cy in (0..box_h).step_by(8) {
                for cx in (0..box_w).step_by(8) {
                    let dark = ((cx / 8) + (cy / 8)) % 2 == 0;
                    let c = if dark {
                        RgbColor::new(22, 28, 40)
                    } else {
                        RgbColor::new(38, 48, 66)
                    };
                    comp.fill_rect(
                        box_x + cx,
                        box_y + cy,
                        (box_w - cx).min(8),
                        (box_h - cy).min(8),
                        c,
                    );
                }
            }
            comp.stroke_rect(box_x, box_y, box_w, box_h, theme.border_inactive);

            let tx = box_x + (box_w - thumb.width as i32).max(0) / 2;
            let ty = box_y + (box_h - thumb.height as i32).max(0) / 2;
            comp.blit_image(thumb, tx, ty, 255);

            let info_x = box_x + box_w + 12;
            let info_w = (w - (box_w + 28)).max(40);
            comp.draw_text_clipped(
                info_x,
                foot_y + 12,
                &self.preview_title,
                theme.text_primary,
                info_w,
            );
            comp.draw_text_clipped(
                info_x,
                foot_y + 34,
                &self.preview_line,
                theme.dir_cyan,
                info_w,
            );
            comp.draw_text_clipped(
                info_x,
                foot_y + 56,
                &self.preview_meta,
                theme.text_muted,
                info_w,
            );
        } else {
            comp.fill_rounded_rect_alpha(x, foot_y, w, footer_h, 4, theme.surface_recessed, 214);
            comp.stroke_rect(x, foot_y, w, footer_h, theme.border_inactive);
            let preview = format!("{}: {}", self.preview_title, self.preview_line);
            comp.draw_text_clipped(x + 8, foot_y + 11, &preview, theme.text_muted, w - 16);
        }
    }
}
