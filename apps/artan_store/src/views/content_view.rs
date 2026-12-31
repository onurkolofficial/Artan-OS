//! # Artan Store Viewport Content Views (`src/views/content_view.rs`)
//!
//! Renders Discover, Installed & Updates, Developers Directory, Developer Profile Page,
//! App Detail, in-app Developer Studio, and Store Settings while populating `self.hits`
//! for exact scrolled pointer hit-testing.

use alloc::format;
use alloc::string::String;

use libartan_ui::{
    draw_button, draw_card, draw_icon, draw_outline_icon, draw_section_header, draw_spinner,
    ButtonVariant, Canvas, Color, IconId, Rect, Theme, WidgetId,
};

use crate::app::StoreWindow;
use crate::data::store_service::format_bytes;
use crate::id;
use crate::models::store_model::*;

fn icon_for_store_app(app_id: &str, category: &str) -> IconId {
    let low = app_id.to_ascii_lowercase();
    if low.contains("terminal") {
        IconId::Terminal
    } else if low.contains("filemanager") {
        IconId::FileManager
    } else if low.contains("monitor") {
        IconId::SystemMonitor
    } else if low.contains("settings") {
        IconId::Settings
    } else if low.contains("notepad") || low.contains("note") {
        IconId::Notes
    } else if low.contains("calculator") || low.contains("calc") {
        IconId::Calculator
    } else if low.contains("clock") {
        IconId::ClockApp
    } else if low.contains("camera") {
        IconId::CameraApp
    } else if low.contains("capture") {
        IconId::CaptureApp
    } else if low.contains("photos") {
        IconId::PhotosApp
    } else if low.contains("video") {
        IconId::VideoApp
    } else if low.contains("media") || low.contains("music") {
        IconId::MediaApp
    } else if low.contains("archive") {
        IconId::ArchiveApp
    } else if low.contains("devices") {
        IconId::DeviceManager
    } else if low.contains("uikit") {
        IconId::UiKit
    } else if low.contains("store") {
        IconId::StoreApp
    } else {
        match category {
            "Media" => IconId::MediaApp,
            "Developer" => IconId::Terminal,
            "Graphics" => IconId::PhotosApp,
            "System" => IconId::Settings,
            "Internet" => IconId::Globe,
            _ => IconId::Package,
        }
    }
}

fn draw_pill(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    text: &str,
    fg: Color,
    bg: Color,
    border: Color,
) {
    canvas.fill_rounded_rect(rect, rect.h / 2, bg);
    canvas.stroke_rounded_rect(rect, rect.h / 2, border);
    canvas.draw_text_px(
        rect.x + 10,
        rect.y + (rect.h - 14) / 2,
        text,
        fg,
        12,
        (rect.w - 16).max(20),
    );
}

impl StoreWindow {
    fn push_hit(&mut self, next_id: &mut WidgetId, rect: Rect, action: HitAction) -> WidgetId {
        let wid = *next_id;
        *next_id += 1;
        self.hits.push(HitRect {
            id: wid,
            rect,
            action,
        });
        wid
    }

    pub(crate) fn draw_content(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let content = self.tree.rectOf(id::CONTENT);
        let bg = if theme.is_light {
            Color::rgb(248, 250, 252).with_alpha(120)
        } else {
            theme.bg.mix(theme.surface, 26).with_alpha(110)
        };
        canvas.fill_rect(content, bg);

        if matches!(self.route, StoreRoute::Tab(TAB_DISCOVER)) && !self.server_offline {
            let sr = self.tree.rectOf(id::SEARCH_INPUT);
            let s_hov = sr.contains(self.ui.mouse_x, self.ui.mouse_y);
            self.search
                .draw_styled(canvas, theme, sr, self.search.focused, s_hov, true);
            let rr = self.tree.rectOf(id::BTN_REFRESH);
            let ref_lbl = self.loc.tr("store.action.refresh", "Refresh");
            draw_button(
                canvas,
                theme,
                &self.ui,
                id::BTN_REFRESH,
                rr,
                &ref_lbl,
                ButtonVariant::Standard,
                1,
            );
        }

        let vp = self.tree.rectOf(id::VIEWPORT);
        self.hits.clear();
        let mut next_id = HIT_ID_BASE;
        let x = vp.x;
        let w = (vp.w - 10).max(240);
        let mut y = vp.y - self.content_scroll.offset;

        canvas.set_clip(Some(vp));

        let route_clone = self.route.clone();
        let needs_online = !matches!(
            route_clone,
            StoreRoute::Tab(TAB_INSTALLED) | StoreRoute::Tab(TAB_SETTINGS)
        );
        if self.server_offline && needs_online {
            self.draw_offline_screen(canvas, theme, vp, &mut next_id);
            canvas.set_clip(None);
            self.content_scroll.set_bounds(vp.h, vp.h);
            return;
        }

        match route_clone {
            StoreRoute::Tab(TAB_DISCOVER) => {
                self.draw_discover(canvas, theme, x, w, &mut y, &mut next_id);
            }
            StoreRoute::Tab(TAB_INSTALLED) => {
                self.draw_installed(canvas, theme, x, w, &mut y, &mut next_id);
            }
            StoreRoute::Tab(TAB_DEVELOPERS) => {
                self.draw_developers_dir(canvas, theme, x, w, &mut y, &mut next_id);
            }
            StoreRoute::Tab(TAB_DEV_STUDIO) => {
                self.draw_dev_studio(canvas, theme, x, w, &mut y, &mut next_id);
            }
            StoreRoute::Tab(TAB_SETTINGS) => {
                self.draw_settings(canvas, theme, x, w, &mut y, &mut next_id);
            }
            StoreRoute::AppDetail(_) => {
                self.draw_app_detail(canvas, theme, x, w, &mut y, &mut next_id);
            }
            StoreRoute::DeveloperPage(_) => {
                self.draw_developer_page(canvas, theme, x, w, &mut y, &mut next_id);
            }
            _ => {}
        }

        canvas.set_clip(None);

        let total_h = (y - (vp.y - self.content_scroll.offset) + 16).max(1);
        self.content_scroll.set_bounds(total_h, vp.h);
        let track = Rect::new(vp.right() - 6, vp.y, 6, vp.h);
        self.content_scroll.draw_scrollbar(canvas, theme, track);
    }

    fn draw_offline_screen(
        &mut self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        vp: Rect,
        next_id: &mut WidgetId,
    ) {
        let card_w = (vp.w - 32).clamp(320, 520);
        let card_h = 284;
        let cx = vp.x + (vp.w - card_w) / 2;
        let cy = vp.y + ((vp.h - card_h) / 2).max(12);
        let card_r = Rect::new(cx, cy, card_w, card_h);
        let mid_x = card_r.x + card_r.w / 2;
        let inner_w = (card_w - 48).max(180);

        draw_card(canvas, theme, card_r, 16);

        // Centered Wi-Fi Off icon medallion
        let badge_sz = 72;
        let badge_r = Rect::new(mid_x - badge_sz / 2, card_r.y + 26, badge_sz, badge_sz);
        let badge_bg = theme
            .danger_red
            .with_alpha(if theme.is_light { 24 } else { 34 });
        let badge_rim = theme
            .danger_red
            .with_alpha(if theme.is_light { 84 } else { 104 });
        canvas.fill_rounded_rect(badge_r, badge_sz / 2, badge_bg);
        canvas.stroke_rounded_rect(badge_r, badge_sz / 2, badge_rim);
        draw_outline_icon(
            canvas,
            IconId::WifiOff,
            badge_r.x + (badge_sz - 34) / 2,
            badge_r.y + (badge_sz - 34) / 2,
            34,
            theme.danger_red,
            255,
        );

        // Title: "İnternet Bağlantısı Yok" / "No Internet Connection"
        let title = self
            .loc
            .tr("store.offline.title", "No Internet Connection");
        let tw = Canvas::measure_text_px(&title, 20).min(inner_w);
        let ty = badge_r.bottom() + 18;
        canvas.draw_text_px(mid_x - tw / 2, ty, &title, theme.text_primary, 20, inner_w);

        // Friendly two-line explanation
        let desc1 = self.loc.tr(
            "store.offline.desc_1",
            "Could not connect to the Artan Store server.",
        );
        let desc2 = self.loc.tr(
            "store.offline.desc_2",
            "Check your internet connection or server settings and try again.",
        );
        let d1w = Canvas::measure_text_px(&desc1, 13).min(inner_w);
        let d2w = Canvas::measure_text_px(&desc2, 13).min(inner_w);
        canvas.draw_text_px(
            mid_x - d1w / 2,
            ty + 30,
            &desc1,
            theme.text_muted,
            13,
            inner_w,
        );
        canvas.draw_text_px(
            mid_x - d2w / 2,
            ty + 48,
            &desc2,
            theme.text_muted,
            13,
            inner_w,
        );

        // Server / diagnostic pill
        let info_txt = if !self.offline_reason.is_empty() {
            format!("{}  ·  {}", self.server_url, self.offline_reason)
        } else {
            self.server_url.clone()
        };
        let pw = (Canvas::measure_text_px(&info_txt, 12) + 24).clamp(140, inner_w);
        let pr = Rect::new(mid_x - pw / 2, ty + 76, pw, 26);
        draw_pill(
            canvas,
            pr,
            &info_txt,
            theme.text_muted,
            if theme.is_light {
                Color::rgba(0, 0, 0, 10)
            } else {
                theme.surface_alt.with_alpha(120)
            },
            if theme.is_light {
                theme.border.with_alpha(72)
            } else {
                Color::rgba(255, 255, 255, 26)
            },
        );

        // Action buttons: Retry (Primary, shows spinner while reconnecting) + Store Settings (Standard)
        let retrying = self.pending_job.is_some();
        let retry_lbl = if retrying {
            self.loc.tr("store.offline.retrying", "Connecting...")
        } else {
            self.loc.tr("store.offline.retry", "Try Again")
        };
        let set_lbl = self.loc.tr("store.offline.settings", "Store Settings");
        let rw = (Canvas::measure_text(&retry_lbl, 1) + if retrying { 48 } else { 32 }).clamp(124, 186);
        let sw = (Canvas::measure_text(&set_lbl, 1) + 28).clamp(124, 186);
        let gap = 12;
        let total_bw = rw + gap + sw;
        let bx = mid_x - total_bw / 2;
        let by = card_r.bottom() - 54;

        let retry_r = Rect::new(bx, by, rw, 34);
        if retrying {
            canvas.fill_rounded_rect(retry_r, 8, theme.accent.with_alpha(64));
            canvas.stroke_rounded_rect(retry_r, 8, theme.accent.with_alpha(140));
            draw_spinner(canvas, retry_r.x + 18, retry_r.y + 17, 7, theme.accent, self.anim_ms);
            canvas.draw_text_px(
                retry_r.x + 34,
                retry_r.y + 9,
                &retry_lbl,
                theme.text_primary,
                13,
                retry_r.w - 40,
            );
        } else {
            let retry_id = self.push_hit(next_id, retry_r, HitAction::RetryConnection);
            draw_button(
                canvas,
                theme,
                &self.ui,
                retry_id,
                retry_r,
                &retry_lbl,
                ButtonVariant::Primary,
                1,
            );
        }

        let set_r = Rect::new(retry_r.right() + gap, by, sw, 34);
        let set_id = self.push_hit(next_id, set_r, HitAction::OpenSettings);
        draw_button(
            canvas,
            theme,
            &self.ui,
            set_id,
            set_r,
            &set_lbl,
            ButtonVariant::Standard,
            1,
        );
    }

    fn draw_app_cards_grid(
        &mut self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        apps: &[StoreAppItem],
        x: i32,
        w: i32,
        y: &mut i32,
        next_id: &mut WidgetId,
    ) {
        let gap = 12;
        let cols = if w >= 620 { 2 } else { 1 };
        let card_w = (w - gap * (cols - 1)) / cols;
        let card_h = 148;

        for (i, app) in apps.iter().enumerate() {
            let col = (i as i32) % cols;
            let row = (i as i32) / cols;
            let cx = x + col * (card_w + gap);
            let cy = *y + row * (card_h + gap);
            let cr = Rect::new(cx, cy, card_w, card_h);

            draw_card(canvas, theme, cr, 12);

            // Card background click opens App Detail
            let open_id = self.push_hit(next_id, cr, HitAction::OpenApp(app.app_id.clone()));
            if self.ui.is_active(open_id) {
                canvas.fill_rounded_rect(cr, 12, theme.accent.with_alpha(if theme.is_light { 26 } else { 32 }));
                canvas.stroke_rounded_rect(cr, 12, theme.accent.with_alpha(175));
            } else if self.ui.is_hovered(open_id) {
                canvas.fill_rounded_rect(
                    cr,
                    12,
                    if theme.is_light {
                        Color::rgb(255, 255, 255).with_alpha(46)
                    } else {
                        Color::rgba(255, 255, 255, 12)
                    },
                );
                canvas.stroke_rounded_rect(cr, 12, theme.accent.with_alpha(128));
            }

            // App icon tile
            let ic_box = Rect::new(cx + 14, cy + 14, 44, 44);
            canvas.fill_rounded_rect(ic_box, 10, theme.accent.with_alpha(34));
            draw_icon(
                canvas,
                theme,
                icon_for_store_app(&app.app_id, &app.category),
                ic_box.x + 5,
                ic_box.y + 5,
                34,
                255,
            );

            // Name & version
            let tx = ic_box.right() + 12;
            let max_tw = (cr.right() - 14 - tx).max(80);
            canvas.draw_text(tx, cy + 14, &app.name, theme.text_primary, max_tw);

            // Clickable developer link
            let dev_label = if app.dev_name.is_empty() {
                format!("@{}", app.dev_handle)
            } else {
                format!("{} (@{})", app.dev_name, app.dev_handle)
            };
            let dev_txt = if app.dev_verified {
                format!("{} ✓ · v{}", dev_label, app.version)
            } else {
                format!("{} · v{}", dev_label, app.version)
            };
            let dev_w = (Canvas::measure_text_px(&dev_txt, 13) + 8).min(max_tw);
            let dev_r = Rect::new(tx, cy + 36, dev_w.max(40), 18);
            let dev_hit = self.push_hit(next_id, dev_r, HitAction::OpenDevPage(app.dev_handle.clone()));
            let dev_col = if self.ui.is_hovered(dev_hit) {
                theme.accent.lighten(24)
            } else {
                theme.accent
            };
            canvas.draw_text_px(dev_r.x, dev_r.y, &dev_txt, dev_col, 13, dev_r.w);

            // Summary text
            canvas.draw_text_px(
                cx + 14,
                cy + 68,
                &app.summary,
                theme.text_muted,
                13,
                card_w - 28,
            );

            // Footer metadata pill & primary CTA button
            let meta_lbl = format!(
                "{} · {} · {} ↓",
                app.category,
                format_bytes(app.size),
                app.downloads
            );
            let meta_w = (Canvas::measure_text_px(&meta_lbl, 12) + 20).min((card_w - 132).max(80));
            let meta_r = Rect::new(cx + 14, cy + card_h - 40, meta_w, 24);
            let trusted = app.sig_status.contains("Trusted");
            draw_pill(
                canvas,
                meta_r,
                &meta_lbl,
                if trusted { Color::rgb(52, 211, 153) } else { theme.text_muted },
                if trusted { Color::rgba(52, 211, 153, 28) } else { theme.surface_alt.with_alpha(120) },
                if trusted { Color::rgba(52, 211, 153, 84) } else { theme.border.with_alpha(64) },
            );

            let (btn_lbl, btn_var, btn_act) = if app.update_available {
                (
                    self.loc.tr("store.btn.update", "Update"),
                    ButtonVariant::Primary,
                    HitAction::InstallApp(app.app_id.clone()),
                )
            } else if !app.installed_version.is_empty() {
                if let Some(p) = self.find_local_app_path(&app.app_id) {
                    (
                        self.loc.tr("store.btn.open", "Open"),
                        ButtonVariant::Standard,
                        HitAction::LaunchApp(p),
                    )
                } else {
                    (
                        self.loc.tr("store.btn.installed", "Installed"),
                        ButtonVariant::Standard,
                        HitAction::OpenApp(app.app_id.clone()),
                    )
                }
            } else {
                (
                    self.loc.tr("store.btn.install", "Install"),
                    ButtonVariant::Primary,
                    HitAction::InstallApp(app.app_id.clone()),
                )
            };
            let bw = (Canvas::measure_text(&btn_lbl, 1) + 24).clamp(84, 114);
            let br = Rect::new(cr.right() - 14 - bw, cy + card_h - 44, bw, 30);
            let bid = self.push_hit(next_id, br, btn_act);
            draw_button(canvas, theme, &self.ui, bid, br, &btn_lbl, btn_var, 1);
        }

        let rows = ((apps.len() as i32) + cols - 1) / cols;
        if rows > 0 {
            *y += rows * (card_h + gap);
        }
    }

    fn draw_discover(
        &mut self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        x: i32,
        w: i32,
        y: &mut i32,
        next_id: &mut WidgetId,
    ) {
        // Category filter pills row
        let mut px = x;
        let py = *y;
        let ph = 28;
        for (idx, &cat) in CATEGORIES.iter().enumerate() {
            let lbl = self.loc.tr(&format!("store.cat.{}", cat.to_ascii_lowercase()), cat);
            let pw = (Canvas::measure_text_px(&lbl, 13) + 22).clamp(56, 128);
            if px + pw > x + w {
                break;
            }
            let pr = Rect::new(px, py, pw, ph);
            let active = self.selected_cat == idx;
            let pid = self.push_hit(next_id, pr, HitAction::SelectCategory(idx));
            let hov = self.ui.is_hovered(pid);
            let prs = self.ui.is_active(pid);
            let bg = if active {
                theme.accent.with_alpha(if prs { 72 } else if hov { 62 } else { 54 })
            } else if prs {
                theme.surface_alt.with_alpha(190)
            } else if hov {
                theme.surface_alt.with_alpha(150)
            } else {
                theme.surface_alt.with_alpha(90)
            };
            let fg = if active { theme.accent } else { theme.text_primary };
            let rim = if active {
                theme.accent.with_alpha(140)
            } else {
                theme.border.with_alpha(64)
            };
            canvas.fill_rounded_rect(pr, ph / 2, bg);
            canvas.stroke_rounded_rect(pr, ph / 2, rim);
            canvas.draw_text_px(pr.x + 11, pr.y + 6, &lbl, fg, 13, pr.w - 16);
            px += pw + 8;
        }
        *y += ph + 14;

        let sec_title = self.loc.tr("store.discover.heading", "Discover Applications");
        let sec_sub = self.loc.tr(
            "store.discover.sub",
            "Signed .artapp packages published by Artan OS and community developers",
        );
        draw_section_header(canvas, theme, Rect::new(x, *y, w, 40), &sec_title, Some(&sec_sub));
        *y += 46;

        if self.catalog.is_empty() {
            let empty_r = Rect::new(x, *y, w, 88);
            draw_card(canvas, theme, empty_r, 12);
            if self.pending_job.is_some() {
                draw_spinner(canvas, x + 32, *y + 44, 12, theme.accent, self.anim_ms);
                let msg = self
                    .loc
                    .tr("store.status.connecting", "Connecting to Artan Store server...");
                canvas.draw_text(x + 56, *y + 24, &msg, theme.text_primary, w - 72);
                canvas.draw_text_px(x + 56, *y + 48, &self.server_url, theme.text_muted, 13, w - 72);
            } else {
                let msg = if !self.last_error.is_empty() {
                    self.last_error.clone()
                } else {
                    self.loc.tr(
                        "store.discover.empty",
                        "No applications found. Check your Store server URL or publish your first .artapp in Developer Studio.",
                    )
                };
                canvas.draw_text(x + 16, *y + 20, &msg, theme.text_muted, w - 32);
                let srv_note = format!(
                    "{}: {}",
                    self.loc.tr("store.settings.server_url", "Store Server URL"),
                    self.server_url
                );
                canvas.draw_text_px(x + 16, *y + 48, &srv_note, theme.accent, 13, w - 32);
            }
            *y += 100;
            return;
        }

        let apps = self.catalog.clone();
        self.draw_app_cards_grid(canvas, theme, &apps, x, w, y, next_id);
    }

    fn draw_installed(
        &mut self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        x: i32,
        w: i32,
        y: &mut i32,
        next_id: &mut WidgetId,
    ) {
        let upd_cnt = self.installed.iter().filter(|a| a.update_available).count();
        let title = self.loc.tr("store.installed.heading", "Installed Applications & Updates");
        let sub = self.loc.tr_fmt(
            "store.installed.sub",
            "{total} installed · {updates} update(s) available",
            &[
                ("total", &format!("{}", self.installed.len())),
                ("updates", &format!("{}", upd_cnt)),
            ],
        );
        draw_section_header(canvas, theme, Rect::new(x, *y, w, 40), &title, Some(&sub));
        *y += 48;

        if self.server_offline {
            let br = Rect::new(x, *y, w, 54);
            draw_card(canvas, theme, br, 12);
            canvas.stroke_rounded_rect(br, 12, theme.danger_red.with_alpha(96));
            draw_outline_icon(canvas, IconId::WifiOff, x + 14, *y + 17, 20, theme.danger_red, 255);
            let retry_lbl = self.loc.tr("store.offline.retry", "Try Again");
            let rw = (Canvas::measure_text(&retry_lbl, 1) + 24).clamp(96, 136);
            let msg = self.loc.tr(
                "store.offline.installed_banner",
                "No internet connection — showing locally installed apps only.",
            );
            canvas.draw_text_px(
                x + 44,
                *y + 19,
                &msg,
                theme.text_primary,
                13,
                (w - 64 - rw).max(120),
            );
            let rr = Rect::new(br.right() - 12 - rw, *y + 12, rw, 30);
            let rid = self.push_hit(next_id, rr, HitAction::RetryConnection);
            draw_button(canvas, theme, &self.ui, rid, rr, &retry_lbl, ButtonVariant::Primary, 1);
            *y += 64;
        }

        let list = self.installed.clone();
        for app in &list {
            let rr = Rect::new(x, *y, w, 66);
            draw_card(canvas, theme, rr, 12);

            draw_icon(
                canvas,
                theme,
                icon_for_store_app(&app.app_id, &app.category),
                x + 14,
                *y + 15,
                36,
                255,
            );
            let tx = x + 62;
            let meta = if app.update_available {
                format!(
                    "v{} → v{} · {} · {}",
                    app.version,
                    app.store_version,
                    app.category,
                    format_bytes(app.size)
                )
            } else {
                format!(
                    "v{} · {} · {}",
                    app.version,
                    app.category,
                    format_bytes(app.size)
                )
            };
            canvas.draw_text(tx, *y + 12, &app.name, theme.text_primary, (w - 290).max(100));
            canvas.draw_text_px(
                tx,
                *y + 36,
                &meta,
                if app.update_available {
                    theme.accent
                } else {
                    theme.text_muted
                },
                13,
                (w - 290).max(100),
            );

            let mut rx = rr.right() - 12;
            if !app.is_critical {
                let un_lbl = self.loc.tr("store.btn.uninstall", "Uninstall");
                let uw = (Canvas::measure_text(&un_lbl, 1) + 22).clamp(84, 112);
                rx -= uw;
                let ur = Rect::new(rx, *y + 18, uw, 30);
                let uid = self.push_hit(
                    next_id,
                    ur,
                    HitAction::UninstallPrompt(app.app_id.clone(), app.name.clone()),
                );
                draw_button(canvas, theme, &self.ui, uid, ur, &un_lbl, ButtonVariant::Danger, 1);
                rx -= 8;
            }
            if app.update_available {
                let up_lbl = self.loc.tr("store.btn.update", "Update");
                let upw = (Canvas::measure_text(&up_lbl, 1) + 22).clamp(80, 110);
                rx -= upw;
                let upr = Rect::new(rx, *y + 18, upw, 30);
                let upid = self.push_hit(next_id, upr, HitAction::InstallApp(app.app_id.clone()));
                draw_button(canvas, theme, &self.ui, upid, upr, &up_lbl, ButtonVariant::Primary, 1);
                rx -= 8;
            }
            let op_lbl = self.loc.tr("store.btn.open", "Open");
            let ow = (Canvas::measure_text(&op_lbl, 1) + 22).clamp(72, 98);
            rx -= ow;
            let or = Rect::new(rx, *y + 18, ow, 30);
            let oid = self.push_hit(next_id, or, HitAction::LaunchApp(app.path.clone()));
            draw_button(canvas, theme, &self.ui, oid, or, &op_lbl, ButtonVariant::Standard, 1);

            *y += 74;
        }
    }

    fn draw_developers_dir(
        &mut self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        x: i32,
        w: i32,
        y: &mut i32,
        next_id: &mut WidgetId,
    ) {
        let title = self.loc.tr("store.devs.heading", "Artan OS Developers");
        let sub = self.loc.tr(
            "store.devs.sub",
            "Select any developer to open their public Developer Page and published apps",
        );
        draw_section_header(canvas, theme, Rect::new(x, *y, w, 40), &title, Some(&sub));
        *y += 48;

        if self.developers.is_empty() {
            let r = Rect::new(x, *y, w, 64);
            draw_card(canvas, theme, r, 12);
            if self.pending_job.is_some() {
                draw_spinner(canvas, x + 28, *y + 32, 10, theme.accent, self.anim_ms);
                let msg = self
                    .loc
                    .tr("store.status.connecting", "Connecting to Artan Store server...");
                canvas.draw_text(x + 48, *y + 22, &msg, theme.text_primary, w - 64);
            } else {
                let msg = self.loc.tr(
                    "store.devs.empty",
                    "No developers registered on this server yet. Create an account in Developer Studio!",
                );
                canvas.draw_text(x + 16, *y + 22, &msg, theme.text_muted, w - 32);
            }
            *y += 76;
            return;
        }

        let devs = self.developers.clone();
        let gap = 12;
        let cols = if w >= 600 { 2 } else { 1 };
        let cw = (w - gap * (cols - 1)) / cols;
        let ch = 124;

        for (i, d) in devs.iter().enumerate() {
            let col = (i as i32) % cols;
            let row = (i as i32) / cols;
            let cx = x + col * (cw + gap);
            let cy = *y + row * (ch + gap);
            let cr = Rect::new(cx, cy, cw, ch);
            draw_card(canvas, theme, cr, 12);

            let hid = self.push_hit(next_id, cr, HitAction::OpenDevPage(d.handle.clone()));
            if self.ui.is_active(hid) {
                canvas.fill_rounded_rect(cr, 12, theme.accent.with_alpha(if theme.is_light { 26 } else { 32 }));
                canvas.stroke_rounded_rect(cr, 12, theme.accent.with_alpha(175));
            } else if self.ui.is_hovered(hid) {
                canvas.fill_rounded_rect(
                    cr,
                    12,
                    if theme.is_light {
                        Color::rgb(255, 255, 255).with_alpha(46)
                    } else {
                        Color::rgba(255, 255, 255, 12)
                    },
                );
                canvas.stroke_rounded_rect(cr, 12, theme.accent.with_alpha(128));
            }

            let av = Rect::new(cx + 14, cy + 16, 40, 40);
            canvas.fill_rounded_rect(av, 20, theme.accent.with_alpha(44));
            draw_outline_icon(canvas, IconId::User, av.x + 10, av.y + 10, 20, theme.accent, 255);

            let tx = av.right() + 12;
            let name_txt = if d.verified {
                format!("{} ✓", d.display_name)
            } else {
                d.display_name.clone()
            };
            canvas.draw_text(tx, cy + 15, &name_txt, theme.text_primary, cw - 76);
            let mut sub_txt = format!("@{}", d.handle);
            if !d.country.is_empty() {
                sub_txt.push_str(&format!(" · {}", d.country));
            }
            if !d.website.is_empty() {
                sub_txt.push_str(&format!(" · {}", d.website));
            }
            canvas.draw_text_px(tx, cy + 38, &sub_txt, theme.accent, 13, cw - 76);

            let bio_txt = if d.bio.is_empty() {
                self.loc.tr("store.devs.default_bio", "Artan OS Software Developer")
            } else {
                d.bio.clone()
            };
            canvas.draw_text_px(cx + 14, cy + 66, &bio_txt, theme.text_muted, 13, cw - 28);

            let stat = self.loc.tr_fmt(
                "store.devs.stats",
                "{apps} app(s) · {downloads} download(s)",
                &[
                    ("apps", &format!("{}", d.app_count)),
                    ("downloads", &format!("{}", d.total_downloads)),
                ],
            );
            let sw = (Canvas::measure_text_px(&stat, 12) + 20).min(cw - 28);
            draw_pill(
                canvas,
                Rect::new(cx + 14, cy + ch - 34, sw, 22),
                &stat,
                theme.accent,
                theme.accent.with_alpha(28),
                theme.accent.with_alpha(78),
            );
        }

        let rows = ((devs.len() as i32) + cols - 1) / cols;
        *y += rows * (ch + gap);
    }

    fn draw_back_bar(
        &mut self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        crumb: &str,
        x: i32,
        w: i32,
        y: &mut i32,
        next_id: &mut WidgetId,
    ) {
        let back_lbl = self.loc.tr("store.action.back", "Back");
        let bw = (Canvas::measure_text(&back_lbl, 1) + 26).clamp(74, 110);
        let br = Rect::new(x, *y, bw, 30);
        let bid = self.push_hit(next_id, br, HitAction::Back);
        draw_button(canvas, theme, &self.ui, bid, br, &back_lbl, ButtonVariant::Standard, 1);
        canvas.draw_text(br.right() + 14, *y + 6, crumb, theme.text_muted, (w - bw - 20).max(80));
        *y += 42;
    }

    fn draw_developer_page(
        &mut self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        x: i32,
        w: i32,
        y: &mut i32,
        next_id: &mut WidgetId,
    ) {
        let Some(dev) = self.dev_page.clone() else {
            let back_crumb = self.loc.tr("store.tab.developers", "Developers");
            self.draw_back_bar(canvas, theme, &back_crumb, x, w, y, next_id);
            let r = Rect::new(x, *y, w, 56);
            draw_card(canvas, theme, r, 12);
            let msg = self.loc.tr("store.devs.not_found", "Developer profile not found.");
            canvas.draw_text(x + 16, *y + 18, &msg, theme.text_muted, w - 32);
            *y += 68;
            return;
        };

        let crumb = format!(
            "{}  /  @{}",
            self.loc.tr("store.tab.developers", "Developers"),
            dev.handle
        );
        self.draw_back_bar(canvas, theme, &crumb, x, w, y, next_id);

        // Developer Hero Card
        let hero_h = if dev.ed25519_pubkey.is_empty() { 138 } else { 160 };
        let hr = Rect::new(x, *y, w, hero_h);
        draw_card(canvas, theme, hr, 14);

        let av = Rect::new(x + 18, *y + 18, 56, 56);
        canvas.fill_rounded_rect(av, 28, theme.accent.with_alpha(52));
        canvas.stroke_rounded_rect(av, 28, theme.accent.with_alpha(110));
        draw_outline_icon(canvas, IconId::User, av.x + 14, av.y + 14, 28, theme.accent, 255);

        let tx = av.right() + 16;
        let name_txt = if dev.verified {
            format!("{}  ✓", dev.display_name)
        } else {
            dev.display_name.clone()
        };
        canvas.draw_text_scaled(tx, *y + 14, &name_txt, theme.text_primary, 2, (w - 110).max(120));

        let mut meta = format!("@{}", dev.handle);
        if !dev.country.is_empty() {
            meta.push_str(&format!(" · {}", dev.country));
        }
        if !dev.website.is_empty() {
            meta.push_str(&format!(" · {}", dev.website));
        }
        canvas.draw_text_px(tx, *y + 48, &meta, theme.accent, 13, (w - 110).max(120));

        let bio = if dev.bio.is_empty() {
            self.loc.tr("store.devs.default_bio", "Artan OS Software Developer")
        } else {
            dev.bio.clone()
        };
        canvas.draw_text(x + 18, *y + 86, &bio, theme.text_primary, w - 36);

        let stat = self.loc.tr_fmt(
            "store.devs.stats",
            "{apps} app(s) · {downloads} download(s)",
            &[
                ("apps", &format!("{}", dev.app_count)),
                ("downloads", &format!("{}", dev.total_downloads)),
            ],
        );
        let sw = (Canvas::measure_text_px(&stat, 12) + 22).min(w - 36);
        draw_pill(
            canvas,
            Rect::new(x + 18, *y + 110, sw, 22),
            &stat,
            Color::rgb(52, 211, 153),
            Color::rgba(52, 211, 153, 28),
            Color::rgba(52, 211, 153, 84),
        );
        if !dev.ed25519_pubkey.is_empty() {
            let pk_short = &dev.ed25519_pubkey[..dev.ed25519_pubkey.len().min(24)];
            canvas.draw_text_px(
                x + 18,
                *y + 138,
                &format!("Ed25519 Publisher Key: {}...", pk_short),
                theme.text_muted,
                12,
                w - 36,
            );
        }
        *y += hero_h + 16;

        let apps_sec = self.loc.tr("store.devs.published_apps", "Published Applications");
        draw_section_header(canvas, theme, Rect::new(x, *y, w, 30), &apps_sec, None);
        *y += 36;

        if dev.apps.is_empty() {
            let r = Rect::new(x, *y, w, 54);
            draw_card(canvas, theme, r, 12);
            let msg = self.loc.tr("store.devs.no_apps", "This developer has not published any apps yet.");
            canvas.draw_text(x + 16, *y + 18, &msg, theme.text_muted, w - 32);
            *y += 66;
        } else {
            self.draw_app_cards_grid(canvas, theme, &dev.apps, x, w, y, next_id);
        }
    }

    fn draw_app_detail(
        &mut self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        x: i32,
        w: i32,
        y: &mut i32,
        next_id: &mut WidgetId,
    ) {
        let Some(d) = self.app_detail.clone() else {
            let crumb = self.loc.tr("store.tab.discover", "Discover");
            self.draw_back_bar(canvas, theme, &crumb, x, w, y, next_id);
            return;
        };

        let crumb = format!("{}  /  {}", self.loc.tr("store.title", "Store"), d.name);
        self.draw_back_bar(canvas, theme, &crumb, x, w, y, next_id);

        // Hero Card
        let hr = Rect::new(x, *y, w, 134);
        draw_card(canvas, theme, hr, 14);
        let ic_r = Rect::new(x + 18, *y + 18, 60, 60);
        canvas.fill_rounded_rect(ic_r, 14, theme.accent.with_alpha(38));
        draw_icon(
            canvas,
            theme,
            icon_for_store_app(&d.app_id, &d.category),
            ic_r.x + 8,
            ic_r.y + 8,
            44,
            255,
        );

        let tx = ic_r.right() + 16;
        canvas.draw_text_scaled(tx, *y + 14, &d.name, theme.text_primary, 2, (w - 280).max(120));

        // Clickable developer button
        let dev_lbl = if d.dev_verified {
            format!("{} (@{}) ✓", d.dev_name, d.dev_handle)
        } else {
            format!("{} (@{})", d.dev_name, d.dev_handle)
        };
        let dw = (Canvas::measure_text_px(&dev_lbl, 13) + 12).min((w - 280).max(100));
        let dr = Rect::new(tx, *y + 50, dw, 20);
        let did = self.push_hit(next_id, dr, HitAction::OpenDevPage(d.dev_handle.clone()));
        let dcol = if self.ui.is_hovered(did) {
            theme.accent.lighten(24)
        } else {
            theme.accent
        };
        canvas.draw_text_px(dr.x, dr.y, &dev_lbl, dcol, 13, dr.w);

        // Badges row
        let badge_txt = format!(
            "v{} · {} · {} · {} ↓ · {}",
            d.version,
            d.category,
            format_bytes(d.package_size),
            d.downloads,
            d.signature_status
        );
        let trusted = d.signature_status.contains("Trusted");
        let bw_p = (Canvas::measure_text_px(&badge_txt, 12) + 22).min(w - 36);
        draw_pill(
            canvas,
            Rect::new(x + 18, *y + 94, bw_p, 24),
            &badge_txt,
            if trusted { Color::rgb(52, 211, 153) } else { theme.accent },
            if trusted { Color::rgba(52, 211, 153, 28) } else { theme.accent.with_alpha(28) },
            if trusted { Color::rgba(52, 211, 153, 84) } else { theme.accent.with_alpha(78) },
        );

        // Action buttons top-right
        let (cta_lbl, cta_var, cta_act) = if d.update_available {
            (
                self.loc.tr("store.btn.update", "Update"),
                ButtonVariant::Primary,
                HitAction::InstallApp(d.app_id.clone()),
            )
        } else if !d.installed_version.is_empty() {
            if let Some(p) = self.find_local_app_path(&d.app_id) {
                (
                    self.loc.tr("store.btn.open", "Open"),
                    ButtonVariant::Primary,
                    HitAction::LaunchApp(p),
                )
            } else {
                (
                    self.loc.tr("store.btn.reinstall", "Reinstall"),
                    ButtonVariant::Standard,
                    HitAction::InstallApp(d.app_id.clone()),
                )
            }
        } else {
            (
                self.loc.tr("store.btn.install", "Install"),
                ButtonVariant::Primary,
                HitAction::InstallApp(d.app_id.clone()),
            )
        };
        let cw = (Canvas::measure_text(&cta_lbl, 1) + 28).clamp(96, 132);
        let cr_btn = Rect::new(hr.right() - 18 - cw, *y + 22, cw, 34);
        let cid = self.push_hit(next_id, cr_btn, cta_act);
        draw_button(canvas, theme, &self.ui, cid, cr_btn, &cta_lbl, cta_var, 1);

        if !d.installed_version.is_empty() {
            let un_lbl = self.loc.tr("store.btn.uninstall", "Uninstall");
            let uw = (Canvas::measure_text(&un_lbl, 1) + 24).clamp(90, 124);
            let ur = Rect::new(cr_btn.x - 10 - uw, *y + 22, uw, 34);
            let uid = self.push_hit(
                next_id,
                ur,
                HitAction::UninstallPrompt(d.app_id.clone(), d.name.clone()),
            );
            draw_button(canvas, theme, &self.ui, uid, ur, &un_lbl, ButtonVariant::Danger, 1);
        }

        *y += 148;

        // Description Card
        let desc_sec = self.loc.tr("store.detail.about", "About This Application");
        draw_section_header(canvas, theme, Rect::new(x, *y, w, 28), &desc_sec, None);
        *y += 34;
        let dr_card = Rect::new(x, *y, w, 88);
        draw_card(canvas, theme, dr_card, 12);
        canvas.draw_text(x + 16, *y + 14, &d.summary, theme.text_primary, w - 32);
        canvas.draw_text_px(x + 16, *y + 42, &d.description, theme.text_muted, 13, w - 32);
        *y += 100;

        // Technical Details Card
        let tech_sec = self.loc.tr("store.detail.info", "Package & Security Information");
        draw_section_header(canvas, theme, Rect::new(x, *y, w, 28), &tech_sec, None);
        *y += 34;
        let perms = if d.permissions.is_empty() {
            self.loc.tr("store.detail.perms_none", "Standard sandbox")
        } else {
            d.permissions.clone()
        };
        let mut rows = alloc::vec![
            (self.loc.tr("store.detail.app_id", "Package ID"), d.app_id.clone()),
            (self.loc.tr("store.detail.min_os", "Minimum Artan OS"), format!("v{}", d.min_os_version)),
            (self.loc.tr("store.detail.perms", "Permissions"), perms),
            (self.loc.tr("store.detail.updated", "Last Updated"), d.updated_at.clone()),
        ];
        if !d.website.is_empty() {
            rows.push((self.loc.tr("store.studio.edit_web", "Website"), d.website.clone()));
        }
        let tr_card = Rect::new(x, *y, w, (rows.len() as i32) * 27 + 18);
        draw_card(canvas, theme, tr_card, 12);
        for (ri, (k, v)) in rows.iter().enumerate() {
            let ry = *y + 12 + (ri as i32) * 27;
            canvas.draw_text_px(x + 16, ry, k, theme.text_muted, 13, 170);
            canvas.draw_text_px(x + 196, ry, v, theme.text_primary, 13, (w - 212).max(100));
        }
        *y += tr_card.h + 12;

        // Release History
        if !d.releases.is_empty() {
            let rel_sec = self.loc.tr("store.detail.releases", "Release History");
            draw_section_header(canvas, theme, Rect::new(x, *y, w, 28), &rel_sec, None);
            *y += 34;
            let rh = (d.releases.len().min(6) as i32) * 32 + 16;
            draw_card(canvas, theme, Rect::new(x, *y, w, rh), 12);
            for (i, r) in d.releases.iter().take(6).enumerate() {
                let ry = *y + 12 + (i as i32) * 32;
                let line = format!(
                    "v{} ({}) · {} — {}",
                    r.version,
                    r.released_at,
                    format_bytes(r.size),
                    r.changelog
                );
                canvas.draw_text_px(x + 16, ry, &line, theme.text_primary, 13, w - 32);
            }
            *y += rh + 12;
        }
    }

    fn draw_dev_studio(
        &mut self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        x: i32,
        w: i32,
        y: &mut i32,
        next_id: &mut WidgetId,
    ) {
        let title = self.loc.tr("store.studio.heading", "Artan Developer Studio");
        let sub = self.loc.tr(
            "store.studio.sub",
            "Manage your developer account, public Developer Page, and published .artapp packages",
        );
        draw_section_header(canvas, theme, Rect::new(x, *y, w, 40), &title, Some(&sub));
        *y += 48;

        if self.server_is_static {
            let card = Rect::new(x, *y, w, 214);
            draw_card(canvas, theme, card, 14);
            let h1 = self
                .loc
                .tr("store.studio.github_title", "Publish Applications via GitHub");
            let d1 = self.loc.tr(
                "store.studio.github_desc_1",
                "Artan Store is connected to the free GitHub Pages & GitHub Releases distribution repository.",
            );
            let d2 = self.loc.tr(
                "store.studio.github_desc_2",
                "To publish a signed .artapp package, upload it to GitHub Releases and submit a Pull Request to store/apps.json.",
            );
            let repo_note = self.loc.tr(
                "store.studio.github_repo_note",
                "GitHub Repository: https://github.com/onurkolofficial/Artan-OS",
            );
            canvas.draw_text_scaled(x + 18, *y + 16, &h1, theme.text_primary, 2, w - 36);
            canvas.draw_text_px(x + 18, *y + 52, &d1, theme.text_muted, 13, w - 36);
            canvas.draw_text_px(x + 18, *y + 72, &d2, theme.text_muted, 13, w - 36);

            let pw = (Canvas::measure_text_px(&repo_note, 12) + 24).min(w - 36);
            draw_pill(
                canvas,
                Rect::new(x + 18, *y + 102, pw, 26),
                &repo_note,
                theme.accent,
                theme.accent.with_alpha(28),
                theme.accent.with_alpha(84),
            );

            let sw_lbl = self
                .loc
                .tr("store.studio.switch_server_btn", "Configure Custom Server");
            let sw = (Canvas::measure_text(&sw_lbl, 1) + 28).clamp(170, 250);
            let sr = Rect::new(x + 18, *y + 152, sw, 36);
            let sid = self.push_hit(next_id, sr, HitAction::OpenSettings);
            draw_button(
                canvas,
                theme,
                &self.ui,
                sid,
                sr,
                &sw_lbl,
                ButtonVariant::Standard,
                1,
            );
            *y += 228;
            return;
        }

        if !self.dev_session.logged_in {
            let card = Rect::new(x, *y, w, 178);
            draw_card(canvas, theme, card, 14);
            let h1 = self.loc.tr("store.studio.welcome", "Publish Native Apps to Artan Store");
            let d1 = self.loc.tr(
                "store.studio.welcome_desc",
                "Sign in or create a Developer Account to upload signed .artapp packages, track downloads, and customize your public Developer Page.",
            );
            let note = self.loc.tr(
                "store.studio.enroll_note",
                "Preview access is free during development (one-time paid developer enrollment planned for public launch).",
            );
            canvas.draw_text_scaled(x + 18, *y + 16, &h1, theme.text_primary, 2, w - 36);
            canvas.draw_text_px(x + 18, *y + 52, &d1, theme.text_muted, 13, w - 36);
            canvas.draw_text_px(x + 18, *y + 78, &note, theme.accent, 12, w - 36);

            let login_lbl = self.loc.tr("store.studio.sign_in", "Sign In");
            let reg_lbl = self.loc.tr("store.studio.create_account", "Create Developer Account");
            let lw = (Canvas::measure_text(&login_lbl, 1) + 28).clamp(110, 160);
            let rw = (Canvas::measure_text(&reg_lbl, 1) + 28).clamp(180, 260);
            let lr = Rect::new(x + 18, *y + 120, lw, 36);
            let rr = Rect::new(lr.right() + 12, *y + 120, rw, 36);
            let lid = self.push_hit(next_id, lr, HitAction::DevLoginStart);
            let rid = self.push_hit(next_id, rr, HitAction::DevRegisterStart);
            draw_button(canvas, theme, &self.ui, lid, lr, &login_lbl, ButtonVariant::Primary, 1);
            draw_button(canvas, theme, &self.ui, rid, rr, &reg_lbl, ButtonVariant::Standard, 1);

            *y += 192;
            return;
        }

        // Signed-In Developer Dashboard
        let me = self.dev_me.clone().unwrap_or_else(|| DeveloperPageData {
            handle: self.dev_session.handle.clone(),
            display_name: self.dev_session.display_name.clone(),
            email: self.dev_session.email.clone(),
            verified: self.dev_session.verified,
            ..DeveloperPageData::default()
        });

        let prof_r = Rect::new(x, *y, w, 146);
        draw_card(canvas, theme, prof_r, 14);
        let name_txt = if me.verified {
            format!("{} (@{}) ✓", me.display_name, me.handle)
        } else {
            format!("{} (@{})", me.display_name, me.handle)
        };
        canvas.draw_text_scaled(x + 18, *y + 14, &name_txt, theme.text_primary, 2, w - 160);
        let stat_line = format!(
            "{} · {} app(s) · {} download(s)",
            me.email, me.app_count, me.total_downloads
        );
        canvas.draw_text_px(x + 18, *y + 48, &stat_line, theme.accent, 13, w - 36);
        let bio_line = if me.bio.is_empty() {
            self.loc.tr("store.studio.no_bio", "No bio set yet — click Edit Bio to personalize your Developer Page.")
        } else {
            me.bio.clone()
        };
        canvas.draw_text_px(x + 18, *y + 72, &bio_line, theme.text_muted, 13, w - 36);

        let mut bx = x + 18;
        let by = *y + 102;
        let actions: [(String, ButtonVariant, HitAction); 5] = [
            (self.loc.tr("store.studio.view_page", "Public Page"), ButtonVariant::Primary, HitAction::DevOpenMyPage),
            (self.loc.tr("store.studio.edit_name", "Edit Name"), ButtonVariant::Standard, HitAction::DevEditName),
            (self.loc.tr("store.studio.edit_bio", "Edit Bio"), ButtonVariant::Standard, HitAction::DevEditBio),
            (self.loc.tr("store.studio.edit_web", "Website"), ButtonVariant::Standard, HitAction::DevEditWebsite),
            (self.loc.tr("store.studio.sign_out", "Sign Out"), ButtonVariant::Danger, HitAction::DevLogout),
        ];
        for (lbl, var, act) in actions {
            let bw = (Canvas::measure_text(&lbl, 1) + 22).clamp(80, 132);
            if bx + bw > prof_r.right() - 12 {
                break;
            }
            let br = Rect::new(bx, by, bw, 30);
            let bid = self.push_hit(next_id, br, act);
            draw_button(canvas, theme, &self.ui, bid, br, &lbl, var, 1);
            bx += bw + 8;
        }
        *y += 160;

        // Publish `.artapp` Action Card
        let pub_r = Rect::new(x, *y, w, 74);
        draw_card(canvas, theme, pub_r, 12);
        let pub_t = self.loc.tr("store.studio.publish_title", "Publish New App or Update (.artapp)");
        let pub_d = self.loc.tr(
            "store.studio.publish_desc",
            "Select a verified .artapp package from local storage to stream directly to Artan Cloud",
        );
        canvas.draw_text(x + 16, *y + 14, &pub_t, theme.text_primary, (w - 200).max(120));
        canvas.draw_text_px(x + 16, *y + 38, &pub_d, theme.text_muted, 13, (w - 200).max(120));
        let up_lbl = self.loc.tr("store.studio.upload_btn", "Upload .artapp...");
        let uw = (Canvas::measure_text(&up_lbl, 1) + 26).clamp(132, 176);
        let ur = Rect::new(pub_r.right() - 14 - uw, *y + 20, uw, 34);
        let uid = self.push_hit(next_id, ur, HitAction::DevPublishPick);
        draw_button(canvas, theme, &self.ui, uid, ur, &up_lbl, ButtonVariant::Primary, 1);
        *y += 88;

        // My Uploaded Applications
        let my_sec = self.loc.tr("store.studio.my_apps", "My Uploaded Applications");
        draw_section_header(canvas, theme, Rect::new(x, *y, w, 30), &my_sec, None);
        *y += 36;

        if self.dev_my_apps.is_empty() {
            let er = Rect::new(x, *y, w, 54);
            draw_card(canvas, theme, er, 12);
            let msg = self.loc.tr("store.studio.my_apps_empty", "You have not uploaded any applications yet.");
            canvas.draw_text(x + 16, *y + 18, &msg, theme.text_muted, w - 32);
            *y += 66;
            return;
        }

        let mine = self.dev_my_apps.clone();
        for a in &mine {
            let rr = Rect::new(x, *y, w, 66);
            draw_card(canvas, theme, rr, 12);
            draw_icon(
                canvas,
                theme,
                icon_for_store_app(&a.app_id, &a.category),
                x + 14,
                *y + 15,
                36,
                255,
            );
            let st_txt = if a.published {
                self.loc.tr("store.studio.published", "Published")
            } else {
                self.loc.tr("store.studio.unlisted", "Unlisted")
            };
            let sub_txt = format!(
                "{} · v{} · {} · {} ↓ · {}",
                a.app_id, a.version, st_txt, a.downloads, a.sig_status
            );
            canvas.draw_text(x + 62, *y + 12, &a.name, theme.text_primary, (w - 280).max(100));
            canvas.draw_text_px(
                x + 62,
                *y + 36,
                &sub_txt,
                if a.published { theme.text_muted } else { Color::rgb(251, 191, 36) },
                13,
                (w - 280).max(100),
            );

            let mut rx = rr.right() - 12;
            if a.published {
                let ul = self.loc.tr("store.studio.unpublish", "Unpublish");
                let ulw = (Canvas::measure_text(&ul, 1) + 20).clamp(84, 114);
                rx -= ulw;
                let ur = Rect::new(rx, *y + 18, ulw, 30);
                let uid = self.push_hit(
                    next_id,
                    ur,
                    HitAction::DevUnpublishPrompt(a.app_id.clone(), a.name.clone()),
                );
                draw_button(canvas, theme, &self.ui, uid, ur, &ul, ButtonVariant::Danger, 1);
                rx -= 8;
            }
            let vl = self.loc.tr("store.studio.view", "View");
            let vw = (Canvas::measure_text(&vl, 1) + 22).clamp(68, 92);
            rx -= vw;
            let vr = Rect::new(rx, *y + 18, vw, 30);
            let vid = self.push_hit(next_id, vr, HitAction::OpenApp(a.app_id.clone()));
            draw_button(canvas, theme, &self.ui, vid, vr, &vl, ButtonVariant::Standard, 1);

            *y += 74;
        }
    }

    fn draw_settings(
        &mut self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        x: i32,
        w: i32,
        y: &mut i32,
        next_id: &mut WidgetId,
    ) {
        let title = self.loc.tr("store.tab.settings", "Store Settings");
        let sub = self.loc.tr(
            "store.settings.sub",
            "Configure the GitHub Pages or Artan Cloud (HTTPS) repository used for applications and updates",
        );
        draw_section_header(canvas, theme, Rect::new(x, *y, w, 40), &title, Some(&sub));
        *y += 48;

        let cr = Rect::new(x, *y, w, 86);
        draw_card(canvas, theme, cr, 12);
        let lbl = self.loc.tr("store.settings.server_url", "Store Server URL");
        let mode_lbl = if self.server_is_static {
            self.loc
                .tr("store.settings.mode_github", "GitHub Pages (Static)")
        } else {
            self.loc
                .tr("store.settings.mode_server", "Artan Cloud Server")
        };
        canvas.draw_text(x + 16, *y + 12, &lbl, theme.text_primary, (w - 170).max(120));
        canvas.draw_text_px(x + 16, *y + 36, &self.server_url, theme.accent, 13, (w - 170).max(120));
        let mw = (Canvas::measure_text_px(&mode_lbl, 12) + 20).min((w - 170).max(100));
        draw_pill(
            canvas,
            Rect::new(x + 16, *y + 56, mw, 22),
            &mode_lbl,
            if self.server_is_static {
                theme.ok_green
            } else {
                theme.accent
            },
            if self.server_is_static {
                theme.ok_green.with_alpha(28)
            } else {
                theme.accent.with_alpha(28)
            },
            if self.server_is_static {
                theme.ok_green.with_alpha(84)
            } else {
                theme.accent.with_alpha(84)
            },
        );
        let btn_lbl = self.loc.tr("store.settings.change_btn", "Change");
        let bw = (Canvas::measure_text(&btn_lbl, 1) + 26).clamp(90, 128);
        let br = Rect::new(cr.right() - 14 - bw, *y + 26, bw, 34);
        let bid = self.push_hit(next_id, br, HitAction::EditServerUrl);
        draw_button(canvas, theme, &self.ui, bid, br, &btn_lbl, ButtonVariant::Primary, 1);
        *y += 98;

        // Connection status & test card
        let st_r = Rect::new(x, *y, w, 74);
        draw_card(canvas, theme, st_r, 12);
        let st_title = self
            .loc
            .tr("store.settings.conn_status", "Server Connection");
        let (st_desc, st_col) = if self.server_offline {
            (
                self.loc
                    .tr("store.offline.title", "No Internet Connection"),
                theme.danger_red,
            )
        } else {
            (
                self.loc.tr("store.status.ready", "Connected to Artan Store"),
                theme.ok_green,
            )
        };
        canvas.fill_circle(x + 22, *y + 22, 4, st_col);
        canvas.draw_text(x + 34, *y + 14, &st_title, theme.text_primary, (w - 180).max(120));
        canvas.draw_text_px(x + 16, *y + 40, &st_desc, st_col, 13, (w - 180).max(120));
        let test_lbl = self.loc.tr("store.offline.retry", "Try Again");
        let tw = (Canvas::measure_text(&test_lbl, 1) + 26).clamp(96, 140);
        let tr = Rect::new(st_r.right() - 14 - tw, *y + 20, tw, 34);
        let tid = self.push_hit(next_id, tr, HitAction::RetryConnection);
        draw_button(canvas, theme, &self.ui, tid, tr, &test_lbl, ButtonVariant::Standard, 1);
        *y += 88;

        let info_r = Rect::new(x, *y, w, 86);
        draw_card(canvas, theme, info_r, 12);
        let (h, d) = if self.server_is_static {
            (
                self.loc
                    .tr("store.settings.github_title", "GitHub Pages & Releases Distribution"),
                self.loc.tr(
                    "store.settings.github_desc",
                    "Catalog metadata is served statically via GitHub Pages and verified .artapp packages stream directly from GitHub Releases.",
                ),
            )
        } else {
            (
                self.loc.tr("store.settings.cloud_title", "Artan Cloud Web Portal"),
                self.loc.tr(
                    "store.settings.cloud_desc",
                    "Developers can also manage accounts and upload .artapp builds from any browser at <server_url>/developer.",
                ),
            )
        };
        canvas.draw_text(x + 16, *y + 16, &h, theme.text_primary, w - 32);
        canvas.draw_text_px(x + 16, *y + 44, &d, theme.text_muted, 13, w - 32);
        *y += 98;
    }
}
