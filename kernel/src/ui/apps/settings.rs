//! # Gorunum ve Duvar Kagidi / Wallpaper & Appearance App (`kernel/src/ui/apps/settings.rs`)
//!
//! Interactive desktop personalization utility implementing [`DesktopApp`]:
//! 1. **Theme Mode:** Live toggle between **Koyu Tema (`ThemeMode::Dark`)** and
//!    **Aydınlık Tema (`ThemeMode::Light`)**.
//! 2. **Panel Layout:** Live selection across `Sadece Ust`, `Sadece Alt`, and `Ust ve Alt`.
//! 3. **Wallpaper Picker:** Dynamically enumerates `/System/ui/Wallpapers/*`, previews
//!    selected JPEG/PNG thumbnails on a frosted-glass inspector card, applies them live
//!    to the desktop, and persists choices in `/Data/System/desktop.cfg` & `vitre.cfg`.

#![allow(non_snake_case)]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::framebuffer::RgbColor;
use crate::fs::{self, VfsNodeKind};
use crate::ui::compositor::{Compositor, UI_CHAR_W};
use crate::ui::effects::GlassStyle;
use crate::ui::image::ImageBuffer;
use crate::ui::lifecycle::{AppContext, AppMouseEvent, DesktopAction, DesktopApp};
use crate::ui::panel::{self, PanelMode};
use crate::ui::theme::{DesktopConfig, Rect, ThemeMode, VitreTheme};

const WALLPAPERS_DIR: &str = "/System/ui/Wallpapers";

struct WallpaperEntry {
    label: String,
    /// `None` = procedural Vitre backdrop, `Some(full_path)` = VFS image.
    path: Option<String>,
}

/// Interactive `Gorunum ve Duvar Kagidi` desktop application.
pub struct SettingsApp {
    instance_index: u32,
    entries: Vec<WallpaperEntry>,
    selected_idx: usize,
    preview_thumb: Option<ImageBuffer>,
    preview_info: String,
}

impl SettingsApp {
    /// Creates a new `SettingsApp` instance.
    pub fn new(instance_index: u32) -> Self {
        Self {
            instance_index,
            entries: Vec::new(),
            selected_idx: 0,
            preview_thumb: None,
            preview_info: String::from("Vitre Isik & Izgara"),
        }
    }

    fn scan_wallpapers(&mut self) {
        self.entries.clear();
        self.entries.push(WallpaperEntry {
            label: String::from("Vitre Varsayilan"),
            path: None,
        });

        if let Ok(mut list) = fs::list_dir(WALLPAPERS_DIR) {
            list.sort_by(|a, b| a.name.cmp(&b.name));
            for item in list {
                if item.kind != VfsNodeKind::File {
                    continue;
                }
                let lower_jpg = item.name.len() > 4
                    && (item.name[item.name.len() - 4..].eq_ignore_ascii_case(".jpg")
                        || item.name[item.name.len() - 4..].eq_ignore_ascii_case(".png"));
                let lower_jpeg = item.name.len() > 5
                    && item.name[item.name.len() - 5..].eq_ignore_ascii_case(".jpeg");
                if !lower_jpg && !lower_jpeg {
                    continue;
                }

                // Short display label (`wallpaper_01.jpg` -> `Duvar Kagidi 01`)
                let short_label = if let Some(rest) = item.name.strip_prefix("wallpaper_") {
                    let num = rest.split('.').next().unwrap_or(rest);
                    format!("Duvar Kagidi {}", num)
                } else {
                    item.name.clone()
                };
                self.entries.push(WallpaperEntry {
                    label: short_label,
                    path: Some(format!("{}/{}", WALLPAPERS_DIR, item.name)),
                });
            }
        }
    }

    fn load_preview_for_selected(&mut self) {
        let Some(ent) = self.entries.get(self.selected_idx) else {
            return;
        };
        match &ent.path {
            None => {
                self.preview_thumb = None;
                self.preview_info = String::from("Prosedurel Vitre");
            }
            Some(path) => match ImageBuffer::load_from_vfs_fit(path, 148, 84) {
                Ok(img) => {
                    self.preview_info = format!("{}x{} {}", img.orig_width, img.orig_height, img.format.as_str());
                    self.preview_thumb = Some(img);
                }
                Err(_) => {
                    self.preview_thumb = None;
                    self.preview_info = String::from("Onizleme yuklenemedi");
                }
            },
        }
    }

    fn theme_card_rect(w: i32, idx: usize) -> Rect {
        let card_w = ((w - 20) / 2).max(80);
        let x = 6 + (idx as i32) * (card_w + 8);
        Rect::new(x, 24, card_w, 30)
    }

    fn panel_card_rect(w: i32, idx: usize) -> Rect {
        let card_w = ((w - 24) / 3).max(60);
        let x = 6 + (idx as i32) * (card_w + 6);
        Rect::new(x, 84, card_w, 28)
    }

    fn wp_tile_rect(w: i32, idx: usize) -> Rect {
        let preview_col_w = if w >= 440 { 168 } else { 0 };
        let grid_w = (w - 16 - preview_col_w).max(160);
        let col_w = ((grid_w - 8) / 2).max(76);
        let col = (idx % 2) as i32;
        let row = (idx / 2) as i32;
        Rect::new(6 + col * (col_w + 8), 144 + row * 32, col_w, 26)
    }
}

impl DesktopApp for SettingsApp {
    fn app_id(&self) -> &'static str {
        "artan.settings"
    }

    fn default_title(&self) -> &str {
        "Gorunum ve Duvar Kagidi"
    }

    fn min_size(&self) -> (i32, i32) {
        (456, 360)
    }

    fn onCreate(&mut self, ctx: &mut AppContext) {
        if self.instance_index > 1 {
            ctx.set_title(format!("Gorunum ve Duvar Kagidi #{}", self.instance_index));
        }
        self.scan_wallpapers();

        let saved = DesktopConfig::load();
        if let Some(saved_wp) = &saved.wallpaper_path {
            if let Some(pos) = self
                .entries
                .iter()
                .position(|e| e.path.as_deref() == Some(saved_wp.as_str()))
            {
                self.selected_idx = pos;
            }
        }
        self.load_preview_for_selected();
    }

    fn onMouse(&mut self, ctx: &mut AppContext, ev: AppMouseEvent) -> bool {
        if !ev.left_pressed {
            return false;
        }

        // 1. Theme mode cards (`Koyu Tema` | `Aydinlik Tema`)
        let modes = [ThemeMode::Dark, ThemeMode::Light];
        for (i, &mode) in modes.iter().enumerate() {
            if Self::theme_card_rect(ev.client_w, i).contains(ev.x, ev.y) {
                ctx.emit(DesktopAction::SetThemeMode(mode));
                return true;
            }
        }

        // 2. Panel layout cards (`Sadece Ust` | `Sadece Alt` | `Ust ve Alt`)
        let pmodes = [
            PanelMode::TopOnly,
            PanelMode::BottomOnly,
            PanelMode::TopAndBottom,
        ];
        for (i, &pm) in pmodes.iter().enumerate() {
            if Self::panel_card_rect(ev.client_w, i).contains(ev.x, ev.y) {
                ctx.emit(DesktopAction::SetPanelMode(pm));
                return true;
            }
        }

        // 3. Wallpaper tiles (`0..entries.len()`)
        for idx in 0..self.entries.len().min(10) {
            if Self::wp_tile_rect(ev.client_w, idx).contains(ev.x, ev.y) {
                self.selected_idx = idx;
                self.load_preview_for_selected();
                let target = self.entries[idx].path.clone();
                ctx.emit(DesktopAction::SetWallpaper(target));
                return true;
            }
        }

        false
    }

    fn onRender(
        &self,
        comp: &mut Compositor,
        theme: &VitreTheme,
        rect: Rect,
        _is_focused: bool,
        _tick: u64,
    ) {
        let ox = rect.x;
        let oy = rect.y;
        let w = rect.w;
        let h = rect.h;

        comp.fill_rounded_rect_alpha(ox, oy, w, h, 5, theme.canvas, 208);
        comp.stroke_rect(ox, oy, w, h, theme.border_inactive);

        // --- Section 1: Theme Mode ---
        comp.draw_text_clipped(
            ox + 8,
            oy + 5,
            "1. Sistem Temasi (Anlik ve Kalici):",
            theme.dir_cyan,
            w - 16,
        );
        let theme_opts = [
            (ThemeMode::Dark, "Koyu Tema (Vitre Dark)"),
            (ThemeMode::Light, "Aydinlik Tema (Light)"),
        ];
        for (i, &(mode, label)) in theme_opts.iter().enumerate() {
            let local = Self::theme_card_rect(w, i);
            let r = Rect::new(ox + local.x, oy + local.y, local.w, local.h);
            let active = theme.mode == mode;
            let (bg, fg, border) = if active {
                (theme.accent, RgbColor::new(255, 255, 255), theme.border_active)
            } else {
                (theme.surface_alt, theme.text_primary, theme.border_inactive)
            };
            comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 5, bg, 228);
            comp.stroke_rect(r.x, r.y, r.w, r.h, border);
            let tw = (label.len() as i32) * UI_CHAR_W;
            comp.draw_text_clipped(
                r.x + ((r.w - tw) / 2).max(6),
                r.y + 7,
                label,
                fg,
                r.w - 10,
            );
        }

        // --- Section 2: Panel Mode ---
        comp.draw_text_clipped(
            ox + 8,
            oy + 64,
            "2. Masaustu Panel Duzeni:",
            theme.dir_cyan,
            w - 16,
        );
        let cur_panel = panel::current_mode();
        let panel_opts = [
            (PanelMode::TopOnly, "Sadece Ust"),
            (PanelMode::BottomOnly, "Sadece Alt"),
            (PanelMode::TopAndBottom, "Ust ve Alt"),
        ];
        for (i, &(pm, label)) in panel_opts.iter().enumerate() {
            let local = Self::panel_card_rect(w, i);
            let r = Rect::new(ox + local.x, oy + local.y, local.w, local.h);
            let active = cur_panel == pm;
            let (bg, fg, border) = if active {
                (theme.accent, RgbColor::new(255, 255, 255), theme.border_active)
            } else {
                (theme.surface_alt, theme.text_primary, theme.border_inactive)
            };
            comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 5, bg, 228);
            comp.stroke_rect(r.x, r.y, r.w, r.h, border);
            let tw = (label.len() as i32) * UI_CHAR_W;
            comp.draw_text_clipped(
                r.x + ((r.w - tw) / 2).max(6),
                r.y + 6,
                label,
                fg,
                r.w - 10,
            );
        }

        // --- Section 3: Wallpaper Picker ---
        comp.draw_text_clipped(
            ox + 8,
            oy + 122,
            "3. Duvar Kagidi Secimi (/System/ui/Wallpapers):",
            theme.dir_cyan,
            w - 16,
        );

        for (idx, ent) in self.entries.iter().take(10).enumerate() {
            let local = Self::wp_tile_rect(w, idx);
            let r = Rect::new(ox + local.x, oy + local.y, local.w, local.h);
            if r.bottom() > oy + h - 4 {
                break;
            }
            let selected = idx == self.selected_idx;
            let (bg, fg, border) = if selected {
                (theme.accent, RgbColor::new(255, 255, 255), theme.border_active)
            } else {
                (theme.surface_alt, theme.text_primary, theme.border_inactive)
            };
            comp.fill_rounded_rect_alpha(r.x, r.y, r.w, r.h, 4, bg, 224);
            comp.stroke_rect(r.x, r.y, r.w, r.h, border);
            comp.draw_text_clipped(r.x + 8, r.y + 5, &ent.label, fg, r.w - 12);
        }

        // Right-hand live wallpaper preview card when width permits (`w >= 440`)
        if w >= 440 {
            let card_x = ox + w - 166;
            let card_y = oy + 144;
            let card_w = 160;
            let card_h = (h - 152).clamp(132, 160);

            comp.draw_glass_surface(
                card_x,
                card_y,
                card_w,
                card_h,
                GlassStyle::frosted_card(theme.surface_alt, theme.border_active, theme.is_light()),
            );

            let box_x = card_x + 6;
            let box_y = card_y + 6;
            let box_w = card_w - 12;
            let box_h = 84;

            if let Some(thumb) = &self.preview_thumb {
                comp.fill_rect(box_x, box_y, box_w, box_h, RgbColor::new(14, 20, 30));
                let tx = box_x + (box_w - thumb.width as i32).max(0) / 2;
                let ty = box_y + (box_h - thumb.height as i32).max(0) / 2;
                comp.blit_image(thumb, tx, ty, 255);
            } else {
                let sw_col = if theme.is_light() {
                    RgbColor::new(186, 212, 242)
                } else {
                    RgbColor::new(18, 34, 62)
                };
                comp.fill_rect(box_x, box_y, box_w, box_h, sw_col);
                comp.draw_text_clipped(
                    box_x + 22,
                    box_y + 34,
                    "VITRE AURORA",
                    if theme.is_light() {
                        RgbColor::new(20, 42, 74)
                    } else {
                        RgbColor::new(180, 220, 255)
                    },
                    box_w - 24,
                );
            }
            comp.stroke_rect(box_x, box_y, box_w, box_h, theme.border_inactive);

            if let Some(ent) = self.entries.get(self.selected_idx) {
                comp.draw_text_clipped(
                    card_x + 8,
                    box_y + box_h + 6,
                    &ent.label,
                    theme.text_primary,
                    card_w - 16,
                );
            }
            comp.draw_text_clipped(
                card_x + 8,
                box_y + box_h + 24,
                &self.preview_info,
                theme.ok_green,
                card_w - 16,
            );
        }
    }
}
