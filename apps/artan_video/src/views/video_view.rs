use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_outline_icon, ButtonVariant, Canvas,
    Color, CsdState, IconId, Rect, Theme, UiState, WidgetId, CSD_HEADER_H,
};

use crate::app::VideoApp;
use crate::data::video_store::format_bytes;
use crate::id;
use crate::models::video_model::{VideoScaleMode, VideoSidePanel, SPEED_LABELS};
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

fn draw_icon_label_btn(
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

impl VideoApp {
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

        draw_icon(canvas, theme, IconId::VideoApp, 14, 11, 22, 255);
        let title = self.loc.tr("video.title", "Video Player");
        canvas.draw_text(44, 14, &title, theme.text_primary, 150);

        // Live metadata or home library pill
        let title_w = Canvas::measure_text(&title, 1);
        let home_btn = self.header_home_btn();
        let px = 44 + title_w + 14;
        let max_pill_w = home_btn.x - px - 12;
        if max_pill_w >= 100 {
            let (dot_col, pill_txt) = if self.home_mode {
                let total: usize = self.home_counts.iter().sum();
                let unit = self.loc.tr("video.count_unit", "videos");
                (theme.accent, format!("{} {}", total, unit))
            } else if let Some(m) = &self.meta {
                let fname = self
                    .playlist
                    .get(self.cur_idx)
                    .and_then(|p| p.rsplit('/').next())
                    .unwrap_or("Video");
                let dot = if self.playing {
                    theme.ok_green
                } else if m.playable {
                    theme.accent
                } else {
                    theme.warn_amber
                };
                (
                    dot,
                    format!("{} · {} {}x{}", fname, m.codec, m.width, m.height),
                )
            } else {
                (theme.text_muted, self.loc.tr("video.no_media", "No Video"))
            };
            let pw = (Canvas::measure_text_px(&pill_txt, 12) + 28).clamp(88, max_pill_w);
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
            id::HDR_BTN_INFO,
            self.header_info_btn(),
            IconId::Info,
            !self.settings_open && !self.home_mode && self.side_panel == VideoSidePanel::Info,
        );
        draw_header_icon_btn(
            canvas,
            theme,
            &self.ui,
            id::HDR_BTN_PLAYLIST,
            self.header_playlist_btn(),
            IconId::ListView,
            !self.settings_open && !self.home_mode && self.side_panel == VideoSidePanel::Playlist,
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
        let (hero, btn_open, cards, list_r) = self.home_layout();

        // 1. Hero Welcome Banner
        draw_card(canvas, theme, hero, 12);
        let ib = Rect::new(hero.x + 14, hero.y + 15, 44, 44);
        canvas.fill_rounded_rect(ib, 11, theme.accent.with_alpha(44));
        draw_icon(canvas, theme, IconId::VideoApp, ib.x + 10, ib.y + 10, 24, 255);

        let h_title = self.loc.tr("video.home.welcome", "Video Library");
        let total: usize = self.home_counts.iter().sum();
        let n_str = format!("{}", total);
        let h_sub = self.loc.tr_fmt(
            "video.home.sub",
            "{n} videos ready — AVI, MJPEG, Y4M, ARTVid & container metadata",
            &[("n", &n_str)],
        );
        let max_tw = (btn_open.x - ib.right() - 20).max(100);
        canvas.draw_text_px(ib.right() + 12, hero.y + 16, &h_title, theme.text_primary, 15, max_tw);
        canvas.draw_text_px(ib.right() + 12, hero.y + 40, &h_sub, theme.text_muted, 12, max_tw);

        let open_cta = self.loc.tr("video.open_cta", "Open Video...");
        draw_icon_label_btn(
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

        // 2. 3 Library Folder Cards
        let card_specs = [
            (
                IconId::FileVideo,
                Color::rgb(139, 92, 246),
                self.loc.tr("video.home.dir_videos", "Videos"),
            ),
            (
                IconId::Display,
                Color::rgb(59, 130, 246),
                self.loc.tr("video.home.dir_desktop", "Desktop"),
            ),
            (
                IconId::Download,
                Color::rgb(16, 185, 129),
                self.loc.tr("video.home.dir_downloads", "Downloads"),
            ),
        ];
        let unit = self.loc.tr("video.count_unit", "videos");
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

        // 3. Available Videos List
        let sec_lbl = self.loc.tr("video.home.recent", "Available Videos");
        canvas.draw_text_px(
            list_r.x + 2,
            list_r.y - 24,
            &sec_lbl,
            theme.text_primary,
            13,
            list_r.w - 8,
        );
        if self.home_videos.is_empty() {
            draw_card(canvas, theme, list_r, 12);
            let hint = self.loc.tr(
                "video.home.empty",
                "No videos found yet — record one with PrtSc Capture or click Open Video.",
            );
            canvas.draw_text_centered(list_r, &hint, theme.text_muted, 1);
        } else {
            self.home_list.draw(canvas, theme, list_r, true);
        }
    }

    fn draw_video_frame(&self, canvas: &mut Canvas<'_>, vp: Rect, radius: i32) {
        let stage_bg = Color::rgb(10, 13, 20);
        if radius > 0 {
            canvas.fill_rounded_rect(vp, radius, stage_bg);
        } else {
            canvas.fill_rect(vp, stage_bg);
        }

        if self.frame_w == 0 || self.frame_h == 0 || self.frame_pixels.is_empty() {
            return;
        }
        let inner = if radius > 0 { vp.inset(3, 3) } else { vp };
        if inner.w < 16 || inner.h < 16 {
            return;
        }
        let sw = self.frame_w as i64;
        let sh = self.frame_h as i64;
        let iw = inner.w as i64;
        let ih = inner.h as i64;

        let (dw, dh) = match self.scale_mode {
            VideoScaleMode::Fill => {
                if sw * ih >= sh * iw {
                    let h = ih;
                    let w = ((sw * h) / sh.max(1)).max(1);
                    (w as i32, h as i32)
                } else {
                    let w = iw;
                    let h = ((sh * w) / sw.max(1)).max(1);
                    (w as i32, h as i32)
                }
            }
            VideoScaleMode::Fit => {
                if sw * ih >= sh * iw {
                    let w = iw;
                    let h = ((sh * w) / sw.max(1)).max(1);
                    (w as i32, h as i32)
                } else {
                    let h = ih;
                    let w = ((sw * h) / sh.max(1)).max(1);
                    (w as i32, h as i32)
                }
            }
        };

        let dst = Rect::new(
            inner.x + (inner.w - dw) / 2,
            inner.y + (inner.h - dh) / 2,
            dw,
            dh,
        );
        canvas.blit_argb32_scaled_clipped(
            dst,
            inner,
            self.frame_w as i32,
            self.frame_h as i32,
            &self.frame_pixels,
            false,
        );

        if radius > 0 {
            canvas.stroke_rounded_rect(vp, radius, Color::rgba(255, 255, 255, 26));
        }
    }

    fn draw_stage(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let vp = self.viewport_rect();
        if let Some(m) = &self.meta {
            if m.playable && self.frame_w > 0 && self.frame_h > 0 {
                self.draw_video_frame(canvas, vp, 12);

                // Subtle centered Play overlay circle when paused
                if !self.playing {
                    let cx = vp.x + vp.w / 2;
                    let cy = vp.y + vp.h / 2;
                    canvas.fill_circle(cx, cy, 28, Color::rgba(14, 18, 28, 178));
                    canvas.stroke_rounded_rect(
                        Rect::new(cx - 28, cy - 28, 56, 56),
                        28,
                        Color::rgba(255, 255, 255, 76),
                    );
                    draw_outline_icon(
                        canvas,
                        IconId::Play,
                        cx - 10,
                        cy - 10,
                        20,
                        Color::rgb(248, 250, 255),
                        255,
                    );
                }

                // Optional top-right translucent OSD pill
                if self.prefs.show_osd {
                    let sc_lbl = match self.scale_mode {
                        VideoScaleMode::Fit => self.loc.tr("video.scale_fit", "Fit"),
                        VideoScaleMode::Fill => self.loc.tr("video.scale_fill", "Fill"),
                    };
                    let osd = format!(
                        "{} · {} fps · {} · {}",
                        m.codec, m.fps, SPEED_LABELS[self.speed_idx], sc_lbl
                    );
                    let ow = (Canvas::measure_text_px(&osd, 11) + 20).min(vp.w - 24);
                    let or = Rect::new(vp.right() - ow - 12, vp.y + 12, ow, 24);
                    canvas.fill_rounded_rect(or, 8, Color::rgba(12, 16, 26, 176));
                    canvas.stroke_rounded_rect(or, 8, Color::rgba(255, 255, 255, 36));
                    canvas.draw_text_px(
                        or.x + 10,
                        or.y + 6,
                        &osd,
                        Color::rgb(232, 238, 248),
                        11,
                        or.w - 16,
                    );
                }
            } else {
                draw_card(canvas, theme, vp, 12);
                let cx = vp.x + vp.w / 2;
                let cy = vp.y + vp.h / 2 - 48;
                canvas.fill_circle(cx, cy, 30, theme.accent.with_alpha(38));
                draw_icon(canvas, theme, IconId::FileVideo, cx - 15, cy - 15, 30, 255);

                let fname = self
                    .playlist
                    .get(self.cur_idx)
                    .and_then(|p| p.rsplit('/').next())
                    .unwrap_or("Video");
                canvas.draw_text_centered(
                    Rect::new(vp.x + 20, cy + 40, vp.w - 40, 26),
                    fname,
                    theme.text_primary,
                    1,
                );
                let size_str = self
                    .file_stats
                    .map(|s| format!(" · {}", format_bytes(s.size)))
                    .unwrap_or_default();
                let spec = format!(
                    "{} · {}x{} · {} fps · {}.{:02}s{}",
                    m.codec,
                    m.width,
                    m.height,
                    m.fps,
                    m.duration_ms / 1000,
                    (m.duration_ms % 1000) / 10,
                    size_str
                );
                canvas.draw_text_centered(
                    Rect::new(vp.x + 20, cy + 68, vp.w - 40, 22),
                    &spec,
                    theme.accent,
                    1,
                );
                let note = self.loc.tr(
                    "video.meta_only",
                    "Container metadata probed (software decoder supports AVI/MJPEG/Y4M/ARTVid).",
                );
                canvas.draw_text_centered(
                    Rect::new(vp.x + 24, cy + 96, vp.w - 48, 22),
                    &note,
                    theme.text_muted,
                    1,
                );
            }
        } else {
            draw_card(canvas, theme, vp, 12);
            let cx = vp.x + vp.w / 2;
            let cy = vp.y + vp.h / 2 - 44;
            canvas.fill_circle(cx, cy, 34, theme.accent.with_alpha(38));
            draw_icon(canvas, theme, IconId::VideoApp, cx - 18, cy - 18, 36, 255);

            let empty_h = self.loc.tr("video.empty_title", "No Video Loaded");
            let empty_s = self.loc.tr(
                "video.empty",
                "Record a clip with PrtSc Capture, drop a file here, or click Open.",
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
            let open_cta = self.loc.tr("video.open_cta", "Open Video...");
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
    }

    fn draw_side_drawer(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let dr = self.drawer_rect();
        if dr.w <= 0 || dr.h <= 0 {
            return;
        }
        draw_card(canvas, theme, dr, 12);

        match self.side_panel {
            VideoSidePanel::None => {}
            VideoSidePanel::Playlist => {
                let hdr = self.loc.tr("video.playlist_title", "Playlist");
                canvas.draw_text_px(dr.x + 12, dr.y + 13, &hdr, theme.text_primary, 14, dr.w - 88);
                let cnt = format!("{}", self.playlist.len());
                let cw = (Canvas::measure_text_px(&cnt, 11) + 14).max(26);
                let ref_r = self.drawer_refresh_rect();
                let cr = Rect::new(ref_r.x - cw - 6, dr.y + 11, cw, 20);
                canvas.fill_rounded_rect(cr, 7, theme.accent.with_alpha(38));
                canvas.draw_text_centered(cr, &cnt, theme.accent, 1);

                draw_header_icon_btn(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_DRAWER_REFRESH,
                    ref_r,
                    IconId::Refresh,
                    false,
                );
                draw_divider(canvas, theme, dr.x + 10, dr.y + 39, dr.w - 20);

                let lr = self.drawer_list_rect();
                self.list_view.draw(canvas, theme, lr, false);
            }
            VideoSidePanel::Info => {
                let hdr = self.loc.tr("video.info_title", "Media Info");
                canvas.draw_text_px(dr.x + 12, dr.y + 13, &hdr, theme.text_primary, 14, dr.w - 24);
                draw_divider(canvas, theme, dr.x + 10, dr.y + 39, dr.w - 20);

                let mut rows: Vec<(String, String)> = Vec::new();
                if let Some(path) = self.playlist.get(self.cur_idx) {
                    let fname = path.rsplit('/').next().unwrap_or(path.as_str());
                    let folder = path
                        .rsplit_once('/')
                        .map(|(p, _)| if p.is_empty() { "/" } else { p })
                        .unwrap_or("/");
                    rows.push((self.loc.tr("video.info.file", "File"), String::from(fname)));
                    rows.push((self.loc.tr("video.info.folder", "Folder"), String::from(folder)));
                }
                if let Some(m) = &self.meta {
                    rows.push((self.loc.tr("video.info.codec", "Codec"), m.codec.clone()));
                    rows.push((
                        self.loc.tr("video.info.resolution", "Resolution"),
                        format!("{} x {}", m.width, m.height),
                    ));
                    rows.push((
                        self.loc.tr("video.info.fps", "Frame Rate"),
                        format!("{} fps", m.fps),
                    ));
                    rows.push((
                        self.loc.tr("video.info.frames", "Frames"),
                        format!("{}", m.frame_count),
                    ));
                    rows.push((
                        self.loc.tr("video.info.duration", "Duration"),
                        Self::fmt_timecode(m.frame_count, m.fps.max(1)),
                    ));
                    rows.push((
                        self.loc.tr("video.info.decoder", "Playback"),
                        if m.playable {
                            self.loc.tr("video.info.playable", "Software Decoder")
                        } else {
                            self.loc.tr("video.info.meta_only_tag", "Metadata Only")
                        },
                    ));
                }
                if let Some(st) = self.file_stats {
                    rows.push((
                        self.loc.tr("video.info.size", "File Size"),
                        format_bytes(st.size),
                    ));
                    if let Some((y, mo, d, h, mi)) = st.mtime {
                        rows.push((
                            self.loc.tr("video.info.modified", "Modified"),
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
                    let none_lbl = self.loc.tr("video.no_media", "No Video");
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

                draw_divider(canvas, theme, dr.x + 10, dr.bottom() - 48, dr.w - 20);
                let cp_lbl = self.loc.tr("video.info.copy_path", "Copy Path");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    id::BTN_INFO_COPY,
                    self.info_copy_btn_rect(),
                    &cp_lbl,
                    ButtonVariant::Subtle,
                    1,
                );
            }
        }
    }

    fn draw_transport_dock(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let (dock, btns) = self.transport_rects();
        draw_card(canvas, theme, dock, 12);

        // Top strip: Timecode left, interactive scrubber center, duration/frame counter right
        let sc = self.scrubber_rect();
        let (total, fps) = self
            .meta
            .as_ref()
            .map(|m| (m.frame_count, m.fps.max(1)))
            .unwrap_or((0, 8));

        let cur_tc = Self::fmt_timecode(self.cur_frame, fps);
        canvas.draw_text_px(dock.x + 12, dock.y + 10, &cur_tc, theme.text_primary, 12, 46);

        let right_tc = if self.prefs.show_frame_counter {
            format!(
                "{} · {}/{}",
                Self::fmt_timecode(total, fps),
                self.cur_frame + if total > 0 { 1 } else { 0 },
                total
            )
        } else {
            Self::fmt_timecode(total, fps)
        };
        canvas.draw_text_right(
            Rect::new(
                sc.right() + 6,
                dock.y + 8,
                (dock.right() - sc.right() - 16).max(36),
                18,
            ),
            &right_tc,
            theme.text_muted,
            1,
            0,
        );

        let track_y = sc.y + (sc.h - 6) / 2;
        let track_r = Rect::new(sc.x, track_y, sc.w, 6);
        canvas.fill_rounded_rect(
            track_r,
            3,
            if theme.is_light {
                Color::rgba(0, 0, 0, 26)
            } else {
                Color::rgba(255, 255, 255, 28)
            },
        );
        let sc_hov = sc.contains(self.ui.mouse_x, self.ui.mouse_y) || self.scrubbing;
        if total > 1 {
            let fill_w = ((track_r.w as u64 * self.cur_frame as u64) / (total - 1) as u64) as i32;
            let fill_clamped = fill_w.clamp(4, track_r.w);
            canvas.fill_rounded_rect(
                Rect::new(track_r.x, track_r.y, fill_clamped, track_r.h),
                3,
                theme.accent,
            );
            let kx = (track_r.x + fill_w).clamp(track_r.x + 5, track_r.right() - 5);
            let ky = track_r.y + 3;
            let kr = if sc_hov { 6 } else { 5 };
            canvas.fill_circle(kx, ky, kr + 1, theme.accent.with_alpha(96));
            canvas.fill_circle(kx, ky, kr, Color::rgb(250, 252, 255));
        }

        // Bottom controls row — crisp SVG outline icons!
        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_PREV_VID, btns[0], IconId::SkipBack, false);
        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_PREV_F, btns[1], IconId::StepBack, false);

        let p_lbl = if self.playing {
            self.loc.tr("video.pause", "Pause")
        } else {
            self.loc.tr("video.play", "Play")
        };
        draw_icon_label_btn(
            canvas,
            theme,
            &self.ui,
            id::BTN_PLAY,
            btns[2],
            if self.playing { IconId::Pause } else { IconId::Play },
            &p_lbl,
            ButtonVariant::Primary,
            Some(Color::rgb(250, 252, 255)),
        );

        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_NEXT_F, btns[3], IconId::StepForward, false);
        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_NEXT_VID, btns[4], IconId::SkipForward, false);

        // Right cluster: Loop (SVG Repeat), Speed pill, Fit/Fill (SVG Maximize/Minimize)
        draw_dock_icon_btn(canvas, theme, &self.ui, id::BTN_LOOP, btns[5], IconId::Repeat, self.looping);
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_SPEED,
            btns[6],
            SPEED_LABELS[self.speed_idx],
            if self.speed_idx != 3 {
                ButtonVariant::Operator
            } else {
                ButtonVariant::Subtle
            },
            1,
        );
        draw_dock_icon_btn(
            canvas,
            theme,
            &self.ui,
            id::BTN_SCALE,
            btns[7],
            if self.scale_mode == VideoScaleMode::Fill {
                IconId::Maximize
            } else {
                IconId::Minimize
            },
            self.scale_mode == VideoScaleMode::Fill,
        );
    }

    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        if self.fullscreen {
            canvas.clear(Color::rgb(0, 0, 0));
            let vp = self.viewport_rect();
            if self.meta.as_ref().map(|m| m.playable).unwrap_or(false) {
                self.draw_video_frame(canvas, vp, 0);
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
            let exit_lbl = self.loc.tr("video.exit_fs", "Exit Fullscreen");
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
                &self.sel_speed,
                &self.num_seek_step,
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

        self.draw_stage(canvas, theme);
        self.draw_side_drawer(canvas, theme);
        self.draw_transport_dock(canvas, theme);

        self.modal.draw(canvas, theme, &self.ui);
        self.ctx_menu.draw(canvas, theme);
    }
}
