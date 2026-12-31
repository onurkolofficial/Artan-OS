use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_outline_icon, ButtonVariant, Canvas,
    Color, CsdState, IconId, Rect, Theme, UiState, WidgetId, CSD_HEADER_H,
};

use crate::app::PhotosApp;
use crate::data::photo_store::format_bytes;
use crate::id;
use crate::views::settings_view;

fn draw_header_icon_btn(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: WidgetId,
    rect: Rect,
    icon: IconId,
    toggled: bool,
) {
    let hovered = ui.is_hovered(wid);
    let active = ui.is_active(wid);
    let bg = if toggled {
        theme.accent.with_alpha(if theme.is_light { 42 } else { 58 })
    } else if active {
        theme.accent.with_alpha(if theme.is_light { 36 } else { 44 })
    } else if hovered {
        if theme.is_light {
            Color::rgba(0, 0, 0, 16)
        } else {
            Color::rgba(255, 255, 255, 28)
        }
    } else {
        Color::TRANSPARENT
    };
    if bg.a() > 0 {
        canvas.fill_rounded_rect(rect, 8, bg);
    }
    if toggled {
        canvas.stroke_rounded_rect(rect, 8, theme.accent.with_alpha(140));
    }
    let fg = if toggled {
        theme.accent
    } else if hovered || active {
        theme.text_primary
    } else {
        theme.text_primary.mix(theme.text_muted, 54)
    };
    draw_outline_icon(
        canvas,
        icon,
        rect.x + (rect.w - 16) / 2,
        rect.y + (rect.h - 16) / 2,
        16,
        fg,
        255,
    );
}

fn draw_dock_icon_btn(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: WidgetId,
    rect: Rect,
    icon: IconId,
    active_state: bool,
) {
    let var = if active_state {
        ButtonVariant::Operator
    } else {
        ButtonVariant::Subtle
    };
    draw_button(canvas, theme, ui, wid, rect, "", var, 1);
    let fg = if active_state {
        if theme.is_light {
            theme.accent.darken(12)
        } else {
            theme.accent.lighten(28)
        }
    } else {
        theme.text_primary
    };
    draw_outline_icon(
        canvas,
        icon,
        rect.x + (rect.w - 16) / 2,
        rect.y + (rect.h - 16) / 2,
        16,
        fg,
        255,
    );
}

fn draw_dock_icon_label_btn(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: WidgetId,
    rect: Rect,
    icon: IconId,
    label: &str,
    var: ButtonVariant,
    fg_override: Option<Color>,
) {
    draw_button(canvas, theme, ui, wid, rect, "", var, 1);
    let fg = fg_override.unwrap_or(theme.text_primary);
    let icon_sz = 14;
    let tw = Canvas::measure_text_px(label, 12);
    let content_w = icon_sz + 5 + tw;
    let sx = rect.x + ((rect.w - content_w) / 2).max(6);
    draw_outline_icon(
        canvas,
        icon,
        sx,
        rect.y + (rect.h - icon_sz) / 2,
        icon_sz,
        fg,
        255,
    );
    canvas.draw_text_px(
        sx + icon_sz + 5,
        rect.y + (rect.h - 13) / 2,
        label,
        fg,
        12,
        (rect.right() - (sx + icon_sz + 5) - 6).max(16),
    );
}

fn draw_floating_nav_btn(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    ui: &UiState,
    wid: WidgetId,
    rect: Rect,
    icon: IconId,
) {
    let hov = ui.is_hovered(wid);
    let act = ui.is_active(wid);
    let bg = if act {
        theme.accent.with_alpha(220)
    } else if hov {
        Color::rgba(24, 32, 48, 214)
    } else {
        Color::rgba(14, 18, 28, 152)
    };
    let rim = if hov || act {
        theme.accent.with_alpha(190)
    } else {
        Color::rgba(255, 255, 255, 48)
    };
    canvas.fill_rounded_rect(rect, rect.h / 2, bg);
    canvas.stroke_rounded_rect(rect, rect.h / 2, rim);
    draw_outline_icon(
        canvas,
        icon,
        rect.x + (rect.w - 16) / 2,
        rect.y + (rect.h - 16) / 2,
        16,
        Color::rgb(248, 250, 255),
        255,
    );
}

impl PhotosApp {
    fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(126)
        } else {
            theme.bg.mix(theme.surface_alt, 38).with_alpha(96)
        };
        canvas.fill_rect(Rect::new(0, 0, w, CSD_HEADER_H), bg);
        canvas.fill_rect(
            Rect::new(0, CSD_HEADER_H - 1, w, 1),
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 24)
            },
        );

        draw_icon(canvas, theme, IconId::PhotosApp, 14, 11, 22, 255);
        let title = self.loc.tr("photos.title", "Photos");
        canvas.draw_text(44, 14, &title, theme.text_primary, 145);

        // Live photo metadata or home/gallery status pill
        let title_w = Canvas::measure_text(&title, 1);
        let home_btn = self.header_home_btn();
        let px = 44 + title_w + 14;
        let max_pw = home_btn.x - px - 12;
        if max_pw >= 100 {
            let (dot_col, pill_txt) = if self.home_mode {
                let total: usize = self.home_counts.iter().sum();
                let unit = self.loc.tr("photos.count_unit", "photos");
                (theme.accent, format!("{} {}", total, unit))
            } else if self.grid_mode {
                let lbl = self.loc.tr("photos.count_unit", "photos");
                (theme.accent, format!("{} {}", self.gallery.len(), lbl))
            } else if let Some(m) = &self.meta {
                let fname = self
                    .gallery
                    .get(self.cur_idx)
                    .and_then(|p| p.rsplit('/').next())
                    .unwrap_or("Image");
                let dot = if self.slideshow {
                    theme.ok_green
                } else {
                    theme.accent
                };
                let anim = if m.frame_count > 1 {
                    format!(" ({}f)", m.frame_count)
                } else {
                    String::new()
                };
                (
                    dot,
                    format!(
                        "{} · {}{} {}x{}",
                        fname, m.format, anim, m.orig_width, m.orig_height
                    ),
                )
            } else {
                (theme.text_muted, self.loc.tr("photos.no_media", "No Photos"))
            };
            let pw = (Canvas::measure_text_px(&pill_txt, 12) + 28).clamp(88, max_pw);
            let pr = Rect::new(px, 10, pw, 24);
            let pbg = if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(170)
            } else {
                theme.surface_alt.with_alpha(128)
            };
            let prim = if theme.is_light {
                theme.border.with_alpha(76)
            } else {
                Color::rgba(255, 255, 255, 26)
            };
            canvas.fill_rounded_rect(pr, 8, pbg);
            canvas.stroke_rounded_rect(pr, 8, prim);
            canvas.fill_circle(pr.x + 11, pr.y + 12, 3, dot_col);
            canvas.draw_text_px(
                pr.x + 20,
                pr.y + 5,
                &pill_txt,
                theme.text_primary,
                12,
                pr.w - 24,
            );
        }

        draw_header_icon_btn(
            canvas,
            theme,
            &self.ui,
            id::HDR_BTN_HOME,
            self.header_home_btn(),
            IconId::Home,
            !self.settings_open && self.home_mode,
        );
        draw_header_icon_btn(
            canvas,
            theme,
            &self.ui,
            id::HDR_BTN_OPEN,
            self.header_open_btn(),
            IconId::Folder,
            false,
        );
        draw_header_icon_btn(
            canvas,
            theme,
            &self.ui,
            id::HDR_BTN_GRID,
            self.header_grid_btn(),
            if self.grid_mode {
                IconId::FileImage
            } else {
                IconId::GridView
            },
            !self.settings_open && !self.home_mode && self.grid_mode,
        );
        draw_header_icon_btn(
            canvas,
            theme,
            &self.ui,
            id::HDR_BTN_INFO,
            self.header_info_btn(),
            IconId::Info,
            !self.settings_open && !self.home_mode && self.show_info,
        );
        draw_header_icon_btn(
            canvas,
            theme,
            &self.ui,
            id::HDR_BTN_FS,
            self.header_fs_btn(),
            IconId::Fullscreen,
            self.fullscreen,
        );
        draw_header_icon_btn(
            canvas,
            theme,
            &self.ui,
            id::HDR_BTN_SETTINGS,
            self.header_settings_btn(),
            IconId::Settings,
            self.settings_open,
        );

        canvas.fill_rect(
            Rect::new(w - 112, 13, 1, 18),
            if theme.is_light {
                theme.border.with_alpha(86)
            } else {
                Color::rgba(255, 255, 255, 32)
            },
        );
        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }

    fn draw_home(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let (hero, btn_open, cards, grid_r) = self.home_layout();

        // 1. Hero Welcome Banner
        draw_card(canvas, theme, hero, 12);
        let ib = Rect::new(hero.x + 14, hero.y + 15, 44, 44);
        canvas.fill_rounded_rect(ib, 11, theme.accent.with_alpha(44));
        draw_icon(canvas, theme, IconId::PhotosApp, ib.x + 10, ib.y + 10, 24, 255);

        let h_title = self.loc.tr("photos.home.welcome", "Photos Library");
        let total: usize = self.home_counts.iter().sum();
        let n_str = format!("{}", total);
        let h_sub = self.loc.tr_fmt(
            "photos.home.sub",
            "{n} photos across your folders — PNG, JPEG, GIF, WebP, BMP & more",
            &[("n", &n_str)],
        );
        let max_tw = (btn_open.x - ib.right() - 20).max(100);
        canvas.draw_text_px(ib.right() + 12, hero.y + 16, &h_title, theme.text_primary, 15, max_tw);
        canvas.draw_text_px(ib.right() + 12, hero.y + 40, &h_sub, theme.text_muted, 12, max_tw);

        let open_cta = self.loc.tr("photos.open_cta", "Open Image...");
        draw_dock_icon_label_btn(
            canvas,
            theme,
            &self.ui,
            id::BTN_HOME_OPEN,
            btn_open,
            IconId::Folder,
            &open_cta,
            ButtonVariant::Primary,
            Some(Color::rgb(250, 252, 255)),
        );

        // 2. 4 Library Folder Quick Cards
        let card_specs = [
            (
                IconId::FileImage,
                Color::rgb(20, 184, 166),
                self.loc.tr("photos.settings.dir_pictures", "Pictures"),
            ),
            (
                IconId::Display,
                Color::rgb(59, 130, 246),
                self.loc.tr("photos.settings.dir_wallpapers", "Wallpapers"),
            ),
            (
                IconId::Capture,
                Color::rgb(245, 158, 11),
                self.loc.tr("photos.settings.dir_screenshots", "Screenshots"),
            ),
            (
                IconId::Folder,
                Color::rgb(139, 92, 246),
                self.loc.tr("photos.settings.dir_sys_images", "System Images"),
            ),
        ];
        let unit = self.loc.tr("photos.count_unit", "photos");
        for (idx, (ic, tint, title)) in card_specs.iter().enumerate() {
            let r = cards[idx];
            let wid = id::home_card(idx);
            let hov = self.ui.is_hovered(wid);
            draw_card(canvas, theme, r, 11);
            if hov {
                canvas.stroke_rounded_rect(r, 11, theme.accent.with_alpha(180));
            }
            let c_ib = Rect::new(r.x + 12, r.y + (r.h - 36) / 2, 36, 36);
            canvas.fill_rounded_rect(c_ib, 9, tint.with_alpha(44));
            draw_outline_icon(canvas, *ic, c_ib.x + 9, c_ib.y + 9, 18, *tint, 255);

            let tx = c_ib.right() + 10;
            let tw = (r.right() - tx - 10).max(40);
            canvas.draw_text_px(tx, r.y + 15, title, theme.text_primary, 13, tw);
            let cnt = format!("{} {}", self.home_counts[idx], unit);
            canvas.draw_text_px(tx, r.y + 37, &cnt, theme.text_muted, 11, tw);
        }

        // 3. Featured / Library Photos Preview Grid
        let sec_lbl = self.loc.tr("photos.home.recent", "Library Photos");
        canvas.draw_text_px(
            grid_r.x + 2,
            grid_r.y - 24,
            &sec_lbl,
            theme.text_primary,
            13,
            grid_r.w - 8,
        );
        if self.home_items.is_empty() {
            draw_card(canvas, theme, grid_r, 12);
            let hint = self.loc.tr(
                "photos.home.empty",
                "No photos found in standard folders — click Open Image or drop a file here.",
            );
            canvas.draw_text_centered(grid_r, &hint, theme.text_muted, 1);
        } else {
            self.home_grid.draw(canvas, theme, grid_r);
        }
    }

    fn draw_lightbox_image(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        vp: Rect,
        src_w: u32,
        src_h: u32,
        pixels: &[u32],
        has_alpha: bool,
        radius: i32,
    ) {
        let stage_bg = if self.fullscreen {
            Color::rgb(0, 0, 0)
        } else if theme.is_light {
            Color::rgba(235, 239, 246, 212)
        } else {
            Color::rgba(14, 18, 28, 192)
        };
        if radius > 0 {
            canvas.fill_rounded_rect(vp, radius, stage_bg);
            canvas.stroke_rounded_rect(
                vp,
                radius,
                if theme.is_light {
                    theme.border.with_alpha(72)
                } else {
                    Color::rgba(255, 255, 255, 24)
                },
            );
        } else {
            canvas.fill_rect(vp, stage_bg);
        }

        if src_w == 0 || src_h == 0 || pixels.is_empty() || vp.w < 16 || vp.h < 16 {
            return;
        }

        let inner = if radius > 0 { vp.inset(6, 6) } else { vp };
        let (fit_w, fit_h) = if (src_w as i64) * (inner.h as i64) >= (src_h as i64) * (inner.w as i64)
        {
            let w = inner.w.min(src_w as i32).max(1);
            let h = (((src_h as i64) * (w as i64)) / (src_w as i64)).max(1) as i32;
            (w, h)
        } else {
            let h = inner.h.min(src_h as i32).max(1);
            let w = (((src_w as i64) * (h as i64)) / (src_h as i64)).max(1) as i32;
            (w, h)
        };

        let zp = self.zoom_pct.clamp(25, 400);
        let dw = ((fit_w as i64 * zp as i64) / 100).max(8) as i32;
        let dh = ((fit_h as i64 * zp as i64) / 100).max(8) as i32;
        let dst = Rect::new(
            inner.x + (inner.w - dw) / 2 + self.pan_x,
            inner.y + (inner.h - dh) / 2 + self.pan_y,
            dw,
            dh,
        );

        if has_alpha && self.prefs.show_checkerboard {
            let cx0 = dst.x.max(inner.x);
            let cy0 = dst.y.max(inner.y);
            let cx1 = dst.right().min(inner.right());
            let cy1 = dst.bottom().min(inner.bottom());
            let c_a = if theme.is_light {
                Color::rgb(228, 232, 238)
            } else {
                Color::rgb(34, 40, 54)
            };
            let c_b = if theme.is_light {
                Color::rgb(206, 212, 222)
            } else {
                Color::rgb(46, 54, 72)
            };
            let tile = 10;
            let mut py = cy0;
            while py < cy1 {
                let th = (cy1 - py).min(tile);
                let mut px = cx0;
                while px < cx1 {
                    let tw = (cx1 - px).min(tile);
                    let odd = (((px - cx0) / tile) + ((py - cy0) / tile)) & 1 != 0;
                    canvas.fill_rect(Rect::new(px, py, tw, th), if odd { c_b } else { c_a });
                    px += tile;
                }
                py += tile;
            }
        }

        canvas.blit_argb32_scaled_clipped(
            dst,
            inner,
            src_w as i32,
            src_h as i32,
            pixels,
            has_alpha,
        );
    }

    fn draw_grid_view(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let gh = self.grid_header_rect();
        draw_card(canvas, theme, gh, 10);

        let folder = self
            .gallery
            .first()
            .and_then(|p| p.rsplit_once('/').map(|(d, _)| if d.is_empty() { "/" } else { d }))
            .unwrap_or("/");
        let unit = self.loc.tr("photos.count_unit", "photos");
        let hdr_txt = format!("{}  ·  {} {}", folder, self.gallery.len(), unit);
        canvas.draw_text_px(
            gh.x + 12,
            gh.y + 11,
            &hdr_txt,
            theme.text_primary,
            12,
            (gh.w - 58).max(80),
        );
        draw_header_icon_btn(
            canvas,
            theme,
            &self.ui,
            id::BTN_GRID_REFRESH,
            self.grid_refresh_btn_rect(),
            IconId::Refresh,
            false,
        );

        self.ensure_grid_thumbs();
        self.grid.draw(canvas, theme, self.grid_body_rect());
    }

    fn draw_info_panel(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let ir = self.info_rect();
        if ir.w <= 0 || ir.h <= 0 {
            return;
        }
        draw_card(canvas, theme, ir, 12);
        let hdr = self.loc.tr("photos.info_title", "Photo Info");
        canvas.draw_text_px(ir.x + 12, ir.y + 13, &hdr, theme.text_primary, 14, ir.w - 24);
        draw_divider(canvas, theme, ir.x + 10, ir.y + 39, ir.w - 20);

        let mut rows: Vec<(String, String)> = Vec::new();
        if let Some(path) = self.gallery.get(self.cur_idx) {
            let fname = path.rsplit('/').next().unwrap_or(path.as_str());
            let folder = path
                .rsplit_once('/')
                .map(|(p, _)| if p.is_empty() { "/" } else { p })
                .unwrap_or("/");
            rows.push((self.loc.tr("photos.info.file", "File"), String::from(fname)));
            rows.push((self.loc.tr("photos.info.folder", "Folder"), String::from(folder)));
        }
        if let Some(m) = &self.meta {
            rows.push((self.loc.tr("photos.info.format", "Format"), m.format.clone()));
            rows.push((
                self.loc.tr("photos.info.dimensions", "Dimensions"),
                format!("{} x {} px", m.orig_width, m.orig_height),
            ));
            rows.push((
                self.loc.tr("photos.info.alpha", "Transparency"),
                if m.has_alpha {
                    self.loc.tr("common.yes", "Yes")
                } else {
                    self.loc.tr("common.no", "No")
                },
            ));
            if m.frame_count > 1 {
                rows.push((
                    self.loc.tr("photos.info.animation", "Animation"),
                    format!("{}f · {} ms", m.frame_count, m.delay_ms),
                ));
            }
            let deg = (self.rot_steps as u32) * 90;
            let xform = match (deg > 0, self.flip_h, self.flip_v) {
                (false, false, false) => self.loc.tr("photos.info.original", "Original"),
                _ => {
                    let mut parts = Vec::new();
                    if deg > 0 {
                        parts.push(format!("{}°", deg));
                    }
                    if self.flip_h {
                        parts.push(String::from("Flip H"));
                    }
                    if self.flip_v {
                        parts.push(String::from("Flip V"));
                    }
                    parts.join(" · ")
                }
            };
            rows.push((self.loc.tr("photos.info.transform", "Transform"), xform));
        }
        if let Some(st) = self.file_stats {
            rows.push((
                self.loc.tr("photos.info.size", "File Size"),
                format_bytes(st.size),
            ));
            if let Some((y, mo, d, h, mi)) = st.mtime {
                rows.push((
                    self.loc.tr("photos.info.modified", "Modified"),
                    format!("{:04}-{:02}-{:02} {:02}:{:02}", y, mo, d, h, mi),
                ));
            }
        }

        let vp = self.info_viewport_rect();
        let row_h = 34;
        let total_h = 6 + (rows.len() as i32) * (row_h + 4) + 6;
        self.info_scroll.set_bounds(total_h, vp.h);
        let sb_track = Rect::new(vp.right() - 6, vp.y + 4, 4, (vp.h - 8).max(16));
        let cw = (vp.w - 18).max(80);

        canvas.set_clip(Some(vp));
        if rows.is_empty() {
            let none_lbl = self.loc.tr("photos.no_media", "No Photos");
            canvas.draw_text_px(vp.x + 12, vp.y + 12, &none_lbl, theme.text_muted, 12, cw);
        } else {
            let mut py = vp.y + 6 - self.info_scroll.offset;
            for (idx, (k, v)) in rows.iter().enumerate() {
                let rr = Rect::new(vp.x + 8, py, cw, row_h);
                if rr.bottom() >= vp.y && rr.y <= vp.bottom() {
                    if idx % 2 == 0 {
                        canvas.fill_rounded_rect(
                            rr,
                            6,
                            if theme.is_light {
                                Color::rgba(0, 0, 0, 7)
                            } else {
                                Color::rgba(255, 255, 255, 10)
                            },
                        );
                    }
                    canvas.draw_text_px(rr.x + 8, rr.y + 3, k, theme.text_muted, 10, rr.w - 16);
                    canvas.draw_text_px(rr.x + 8, rr.y + 16, v, theme.text_primary, 12, rr.w - 16);
                }
                py += row_h + 4;
            }
        }
        canvas.set_clip(None);
        self.info_scroll.draw_scrollbar(canvas, theme, sb_track);

        draw_divider(canvas, theme, ir.x + 10, ir.bottom() - 80, ir.w - 20);
        let cp_lbl = self.loc.tr("photos.info.copy_path", "Copy Path");
        let wp_lbl = self.loc.tr("photos.set_wallpaper", "Set Wallpaper");
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_INSP_COPY,
            self.info_copy_btn_rect(),
            &cp_lbl,
            ButtonVariant::Subtle,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_INSP_WP,
            self.info_wp_btn_rect(),
            &wp_lbl,
            ButtonVariant::Primary,
            1,
        );
    }

    fn draw_dock(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let (dock, counter, btns) = self.dock_rects();
        draw_card(canvas, theme, dock, 12);

        // Left: Prev / Counter / Next (SVG chevrons)
        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_PREV, btns[0], IconId::ChevronLeft, false);

        let cnt_txt = if self.gallery.is_empty() {
            String::from("0/0")
        } else {
            format!("{}/{}", self.cur_idx + 1, self.gallery.len())
        };
        canvas.draw_text_centered(counter, &cnt_txt, theme.text_muted, 1);

        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_NEXT, btns[1], IconId::ChevronRight, false);

        // Center: SVG Zoom & Transform Icons (ZoomOut / Fit / ZoomIn | RotCCW / RotCW / FlipH / FlipV)
        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_ZOUT, btns[2], IconId::ZoomOut, false);
        let zoom_lbl = if self.zoom_pct == 100 {
            self.loc.tr("photos.fit", "Fit")
        } else {
            format!("{}%", self.zoom_pct)
        };
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_ZFIT,
            btns[3],
            &zoom_lbl,
            if self.zoom_pct != 100 {
                ButtonVariant::Operator
            } else {
                ButtonVariant::Subtle
            },
            1,
        );
        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_ZIN, btns[4], IconId::ZoomIn, false);

        // Subtle vertical separator between Zoom and Transform
        canvas.fill_rect(
            Rect::new(btns[4].right() + 7, dock.y + 12, 1, dock.h - 24),
            if theme.is_light {
                theme.border.with_alpha(86)
            } else {
                Color::rgba(255, 255, 255, 28)
            },
        );

        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_ROT_CCW, btns[5], IconId::RotateLeft, false);
        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_ROT_CW, btns[6], IconId::RotateRight, false);
        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_FLIP_H, btns[7], IconId::FlipHorizontal, self.flip_h);
        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_FLIP_V, btns[8], IconId::FlipVertical, self.flip_v);

        // Right: Slideshow + Set Wallpaper (with SVG icons)
        let l_slide = if self.slideshow {
            self.loc.tr("photos.stop", "Stop")
        } else {
            self.loc.tr("photos.slideshow", "Slideshow")
        };
        let l_wp = if dock.w >= 760 {
            self.loc.tr("photos.set_wallpaper", "Set Wallpaper")
        } else {
            self.loc.tr("photos.wp_short", "Wallpaper")
        };
        draw_dock_icon_label_btn(
            canvas,
            theme,
            &self.ui,
            id::BTN_SLIDE,
            btns[9],
            if self.slideshow { IconId::Stop } else { IconId::Play },
            &l_slide,
            if self.slideshow {
                ButtonVariant::Operator
            } else {
                ButtonVariant::Standard
            },
            None,
        );
        draw_dock_icon_label_btn(
            canvas,
            theme,
            &self.ui,
            id::BTN_WP,
            btns[10],
            IconId::Display,
            &l_wp,
            ButtonVariant::Primary,
            Some(Color::rgb(250, 252, 255)),
        );
    }

    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let active_px: &[u32] = if self.rot_steps == 0 && !self.flip_h && !self.flip_v {
            &self.pixels
        } else {
            &self.xform_pixels
        };
        let (disp_w, disp_h) = if self.rot_steps == 0 && !self.flip_h && !self.flip_v {
            self.meta
                .as_ref()
                .map(|m| (m.width, m.height))
                .unwrap_or((0, 0))
        } else {
            (self.xform_w, self.xform_h)
        };

        if self.fullscreen {
            canvas.clear(Color::rgb(0, 0, 0));
            let vp = self.viewport_rect();
            if let Some(m) = &self.meta {
                self.draw_lightbox_image(
                    canvas,
                    theme,
                    vp,
                    disp_w,
                    disp_h,
                    active_px,
                    m.has_alpha,
                    0,
                );
            }
            let exit_r = self.fs_exit_btn_rect();
            let hov = self.ui.is_hovered(id::BTN_FS_EXIT);
            canvas.fill_rounded_rect(
                exit_r,
                9,
                if hov {
                    Color::rgba(32, 42, 64, 224)
                } else {
                    Color::rgba(14, 18, 28, 168)
                },
            );
            canvas.stroke_rounded_rect(
                exit_r,
                9,
                if hov {
                    theme.accent.with_alpha(180)
                } else {
                    Color::rgba(255, 255, 255, 48)
                },
            );
            let fg = Color::rgb(245, 248, 255);
            draw_outline_icon(
                canvas,
                IconId::ExitFullscreen,
                exit_r.x + 10,
                exit_r.y + (exit_r.h - 14) / 2,
                14,
                fg,
                255,
            );
            let exit_lbl = self.loc.tr("photos.exit_fs", "Exit Fullscreen");
            canvas.draw_text_px(
                exit_r.x + 28,
                exit_r.y + (exit_r.h - 13) / 2,
                &exit_lbl,
                fg,
                12,
                exit_r.w - 34,
            );
            self.ctx_menu.draw(canvas, theme);
            return;
        }

        canvas.clear(Color::TRANSPARENT);
        self.draw_topbar(canvas, theme);

        if self.settings_open {
            let area = self.settings_area();
            settings_view::render_settings(
                canvas,
                theme,
                &self.ui,
                area,
                &self.prefs,
                self.settings_cat,
                &self.sel_default_dir,
                &self.num_zoom_step,
                &self.num_slide_secs,
                &mut self.settings_scroll,
                &self.loc,
            );
            return;
        }

        if self.home_mode {
            self.draw_home(canvas, theme);
            self.modal.draw(canvas, theme, &self.ui);
            return;
        }

        let vp = self.viewport_rect();
        if self.grid_mode {
            self.draw_grid_view(canvas, theme);
        } else if let Some(m) = &self.meta {
            self.draw_lightbox_image(canvas, theme, vp, disp_w, disp_h, active_px, m.has_alpha, 12);

            if self.gallery.len() > 1 {
                draw_floating_nav_btn(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_NAV_PREV,
                    self.nav_prev_rect(),
                    IconId::ChevronLeft,
                );
                draw_floating_nav_btn(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_NAV_NEXT,
                    self.nav_next_rect(),
                    IconId::ChevronRight,
                );
            }

            if self.slideshow {
                let s_lbl = format!(
                    "{} ({}s)",
                    self.loc.tr("photos.slideshow", "Slideshow"),
                    self.prefs.slideshow_secs
                );
                let pw = (Canvas::measure_text_px(&s_lbl, 11) + 28).min(vp.w - 24);
                let pr = Rect::new(vp.right() - pw - 12, vp.y + 12, pw, 24);
                canvas.fill_rounded_rect(pr, 8, Color::rgba(14, 18, 28, 186));
                canvas.stroke_rounded_rect(pr, 8, theme.ok_green.with_alpha(140));
                canvas.fill_circle(pr.x + 11, pr.y + 12, 3, theme.ok_green);
                canvas.draw_text_px(
                    pr.x + 20,
                    pr.y + 6,
                    &s_lbl,
                    Color::rgb(240, 245, 255),
                    11,
                    pr.w - 24,
                );
            }
        } else {
            draw_card(canvas, theme, vp, 12);
            let cx = vp.x + vp.w / 2;
            let cy = vp.y + vp.h / 2 - 44;
            canvas.fill_circle(cx, cy, 34, theme.accent.with_alpha(38));
            draw_icon(canvas, theme, IconId::PhotosApp, cx - 18, cy - 18, 36, 255);

            let empty_h = self.loc.tr("photos.empty_title", "No Photos Found");
            let empty_s = self.loc.tr(
                "photos.empty",
                "Click Open or drag and drop an image file here.",
            );
            canvas.draw_text_centered(
                Rect::new(vp.x + 20, cy + 44, vp.w - 40, 24),
                &empty_h,
                theme.text_primary,
                1,
            );
            canvas.draw_text_px(
                vp.x + ((vp.w - Canvas::measure_text_px(&empty_s, 12).min(vp.w - 40)) / 2),
                cy + 70,
                &empty_s,
                theme.text_muted,
                12,
                (vp.w - 40).max(80),
            );
            let open_cta = self.loc.tr("photos.open_cta", "Open Image...");
            draw_button(
                canvas,
                theme,
                &self.ui,
                id::BTN_EMPTY_OPEN,
                self.empty_open_btn_rect(),
                &open_cta,
                ButtonVariant::Primary,
                1,
            );
        }

        self.draw_info_panel(canvas, theme);
        self.draw_dock(canvas, theme);

        self.modal.draw(canvas, theme, &self.ui);
        self.ctx_menu.draw(canvas, theme);
    }
}
