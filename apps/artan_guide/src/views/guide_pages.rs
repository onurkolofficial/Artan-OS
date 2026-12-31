//! # Artan OS System Guide & Design Language Pages (`src/views/guide_pages.rs`)
//!
//! Renders the 5 scrollable guide subpages inside the right content card:
//! - `PAGE_QUICKSTART`: Desktop tour, panels, workspaces, Snap Layouts, context menus
//! - `PAGE_APPS`: Built-in application cards with working one-click "Open" buttons
//! - `PAGE_SHORTCUTS`: Grouped keyboard shortcut cards with crisp keycap pills
//! - `PAGE_SECURITY`: ARTAN_RECOVERY, Safe Mode, Ed25519 signing, UAC, OTA updates
//! - `PAGE_UI_PRINCIPLES`: Frosted glass, Dark/Light design tokens, live swatches & Ring 3 telemetry

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_outline_icon, draw_section_header,
    ButtonVariant, Canvas, Color, IconId, Rect, Theme, WidgetId,
};

use crate::app::UiKitWindow;
use crate::id::{self, ID_LAUNCH_APP_BASE};
use crate::models::uikit_model::*;

const HDR_H: i32 = 58;

impl UiKitWindow {
    pub(crate) fn content_card_layout(&self) -> (Rect, Rect, Rect, Rect, i32) {
        let card = self.tree.rectOf(id::CONTENT);
        let hdr = Rect::new(card.x + 16, card.y + 10, (card.w - 32).max(120), 42);
        let view = Rect::new(
            card.x + 1,
            card.y + HDR_H + 1,
            (card.w - 2).max(120),
            (card.h - HDR_H - 2).max(60),
        );
        let track = Rect::new(view.right() - 9, view.y + 6, 6, (view.h - 12).max(16));
        let inner_w = (view.w - 32).max(160);
        (card, hdr, view, track, inner_w)
    }

    pub(crate) fn guide_page_content_h(&self, page: usize) -> i32 {
        match page {
            PAGE_QUICKSTART => 12 + 4 * (104 + 10) + 12,
            PAGE_APPS => 12 + (BUILTIN_APPS.len() as i32) * (66 + 8) + 12,
            PAGE_SHORTCUTS => 12 + 216 + 10 + 184 + 10 + 184 + 12,
            PAGE_SECURITY => 12 + 4 * (100 + 10) + 12,
            PAGE_UI_PRINCIPLES => 12 + 126 + 10 + 124 + 10 + 154 + 10 + 110 + 12,
            _ => 420,
        }
    }

    pub(crate) fn app_launch_btn_rects(&self) -> Vec<(usize, Rect)> {
        if self.page != PAGE_APPS {
            return Vec::new();
        }
        let (_, _, view, _, inner_w) = self.content_card_layout();
        let x0 = view.x + 14;
        let sy = self.page_scroll.offset;
        let mut out = Vec::with_capacity(BUILTIN_APPS.len());
        let mut y = 12;
        for i in 0..BUILTIN_APPS.len() {
            let row = Rect::new(x0, view.y + y - sy, inner_w, 66);
            let btn = Rect::new(row.right() - 96, row.y + (row.h - 32) / 2, 84, 32);
            out.push((i, intersect_rect(btn, view)));
            y += 66 + 8;
        }
        out
    }

    fn draw_info_card(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        rect: Rect,
        icon: IconId,
        accent: Color,
        title: &str,
        lines: &[&str],
    ) {
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(152)
        } else {
            theme.surface_alt.with_alpha(76)
        };
        let bd = if theme.is_light {
            theme.border.with_alpha(74)
        } else {
            Color::rgba(255, 255, 255, 22)
        };
        canvas.fill_rounded_rect(rect, 12, bg);
        canvas.stroke_rounded_rect(rect, 12, bd);

        let badge = Rect::new(rect.x + 12, rect.y + 12, 34, 34);
        canvas.fill_rounded_rect(
            badge,
            10,
            accent.with_alpha(if theme.is_light { 30 } else { 38 }),
        );
        draw_outline_icon(canvas, icon, badge.x + 9, badge.y + 9, 16, accent, 255);

        let tx = badge.right() + 12;
        let tw = (rect.right() - tx - 14).max(80);
        canvas.draw_text_px(tx, rect.y + 12, title, theme.text_primary, 14, tw);

        let mut ly = rect.y + 34;
        for line in lines {
            if ly + 16 > rect.bottom() - 6 {
                break;
            }
            canvas.draw_text_px(tx, ly, line, theme.text_muted, 12, tw);
            ly += 19;
        }
    }

    fn draw_shortcut_group_card(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        rect: Rect,
        title: &str,
        rows: &[(&str, String)],
    ) {
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(152)
        } else {
            theme.surface_alt.with_alpha(76)
        };
        let bd = if theme.is_light {
            theme.border.with_alpha(74)
        } else {
            Color::rgba(255, 255, 255, 22)
        };
        canvas.fill_rounded_rect(rect, 12, bg);
        canvas.stroke_rounded_rect(rect, 12, bd);

        canvas.draw_text_px(rect.x + 14, rect.y + 12, title, theme.accent, 13, rect.w - 28);
        draw_divider(canvas, theme, rect.x + 12, rect.y + 34, rect.w - 24);

        let chip_bg = if theme.is_light {
            Color::rgba(0, 0, 0, 12)
        } else {
            Color::rgba(255, 255, 255, 16)
        };
        let mut y = rect.y + 42;
        for (keys_txt, desc) in rows {
            if y + 26 > rect.bottom() - 4 {
                break;
            }
            canvas.draw_text_px(
                rect.x + 14,
                y + 5,
                desc,
                theme.text_primary,
                13,
                (rect.w - 150).max(80),
            );
            let kw = (Canvas::measure_text(keys_txt, 1) + 16).clamp(64, 126);
            let kr = Rect::new(rect.right() - kw - 14, y + 1, kw, 24);
            canvas.fill_rounded_rect(kr, 6, chip_bg);
            canvas.stroke_rounded_rect(kr, 6, theme.border.with_alpha(72));
            canvas.draw_text_centered(kr, keys_txt, theme.accent, 1);
            y += 30;
        }
    }

    pub(crate) fn draw_guide_page(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let (card, hdr, view, track, inner_w) = self.content_card_layout();
        draw_card(canvas, theme, card, 14);

        let title = topic_title(&self.loc, self.page);
        let sub = topic_desc(&self.loc, self.page);
        draw_section_header(canvas, theme, hdr, &title, Some(&sub));
        draw_divider(canvas, theme, card.x + 14, card.y + HDR_H, (card.w - 28).max(16));

        let total_h = self.guide_page_content_h(self.page);
        self.page_scroll.set_bounds(total_h, view.h);
        let sy = self.page_scroll.offset;
        let x0 = view.x + 14;

        canvas.set_clip(Some(view));
        match self.page {
            PAGE_QUICKSTART => {
                let mut y = 12;
                let t1 = self.loc.tr("uikit.qs.desktop_t", "Desktop, Top Panel & Dockbar");
                let l1a = self.loc.tr("uikit.qs.desktop_1", "• Use the Start Launcher or Dockbar to open apps and switch between 4 virtual workspaces.");
                let l1b = self.loc.tr("uikit.qs.desktop_2", "• Click Quick Settings on the top-right to toggle Wi-Fi, Audio, Theme, Location, and Night Mode.");
                let l1c = self.loc.tr("uikit.qs.desktop_3", "• Right-click the Desktop or files to access quick actions and side-opening app submenus.");
                self.draw_info_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 104),
                    IconId::Display,
                    theme.accent,
                    &t1,
                    &[&l1a, &l1b, &l1c],
                );
                y += 114;

                let t2 = self.loc.tr("uikit.qs.snap_t", "Window Management & Snap Layouts");
                let l2a = self.loc.tr("uikit.qs.snap_1", "• Drag any CSD titlebar to the screen edges or hover the Maximize button for 11-zone Snap Layouts.");
                let l2b = self.loc.tr("uikit.qs.snap_2", "• Press F11 for borderless Fullscreen, Alt+Tab to switch windows, or pin windows Always-on-Top.");
                let l2c = self.loc.tr("uikit.qs.snap_3", "• Drag files across File Manager tabs, Desktop icons, or drop archives directly into Archive Manager.");
                self.draw_info_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 104),
                    IconId::Layers,
                    Color::rgb(139, 92, 246),
                    &t2,
                    &[&l2a, &l2b, &l2c],
                );
                y += 114;

                let t3 = self.loc.tr("uikit.qs.files_t", "Files, Archives & Background Progress");
                let l3a = self.loc.tr("uikit.qs.files_1", "• Copy, Move, Trash, and Archive operations run asynchronously in the bottom-right progress card.");
                let l3b = self.loc.tr("uikit.qs.files_2", "• Right-click any file or folder -> Archive Manager to compress to ZIP, AES-256 ZIP, TAR.GZ, or TAR.");
                let l3c = self.loc.tr("uikit.qs.files_3", "• Click Pause, Resume, Cancel, or Hide-to-Panel directly on active progress cards.");
                self.draw_info_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 104),
                    IconId::ArchiveApp,
                    theme.warn_amber,
                    &t3,
                    &[&l3a, &l3b, &l3c],
                );
                y += 114;

                let t4 = self.loc.tr("uikit.qs.store_t", "Personalization & Application Store");
                let l4a = self.loc.tr("uikit.qs.store_1", "• Open Control Center to switch Dark/Light themes, accent colors, wallpapers, blur, and language (TR/EN).");
                let l4b = self.loc.tr("uikit.qs.store_2", "• Use Artan Store to browse, verify Ed25519 signatures, and install standalone .artapp packages.");
                let l4c = self.loc.tr("uikit.qs.store_3", "• Every core app (Notepad, Terminal, Files, Monitor, Archive) includes unified in-app Settings.");
                self.draw_info_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 104),
                    IconId::Sparkles,
                    theme.ok_green,
                    &t4,
                    &[&l4a, &l4b, &l4c],
                );
            }
            PAGE_APPS => {
                let open_lbl = self.loc.tr("common.open", "Open");
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(152)
                } else {
                    theme.surface_alt.with_alpha(76)
                };
                let bd = if theme.is_light {
                    theme.border.with_alpha(74)
                } else {
                    Color::rgba(255, 255, 255, 22)
                };
                let mut y = 12;
                for (i, app) in BUILTIN_APPS.iter().enumerate() {
                    let row = Rect::new(x0, view.y + y - sy, inner_w, 66);
                    canvas.fill_rounded_rect(row, 12, bg);
                    canvas.stroke_rounded_rect(row, 12, bd);
                    draw_icon(canvas, theme, app.icon, row.x + 14, row.y + 15, 36, 255);
                    let t = self.loc.tr(app.title_key, app.title_def);
                    let d = self.loc.tr(app.desc_key, app.desc_def);
                    let max_tw = (row.w - 170).max(80);
                    canvas.draw_text_px(row.x + 62, row.y + 14, &t, theme.text_primary, 14, max_tw);
                    canvas.draw_text_px(row.x + 62, row.y + 36, &d, theme.text_muted, 12, max_tw);
                    let btn_r = Rect::new(row.right() - 96, row.y + (row.h - 32) / 2, 84, 32);
                    draw_button(
                        canvas,
                        theme,
                        &self.ui,
                        ID_LAUNCH_APP_BASE + i as WidgetId,
                        btn_r,
                        &open_lbl,
                        ButtonVariant::Standard,
                        1,
                    );
                    y += 74;
                }
            }
            PAGE_SHORTCUTS => {
                let mut y = 12;
                let g1 = self.loc.tr("uikit.keys.sys_group", "System & Window Management");
                let r1 = [
                    ("Alt + Tab", self.loc.tr("uikit.keys.alttab", "Switch between open windows")),
                    ("F11", self.loc.tr("uikit.keys.f11", "Toggle edge-to-edge Fullscreen")),
                    ("Ctrl + Alt + Del", self.loc.tr("uikit.keys.monitor", "Open System Monitor")),
                    ("F8 (Boot)", self.loc.tr("uikit.keys.f8", "Start Artan OS in Safe Mode")),
                    ("F9 (Boot)", self.loc.tr("uikit.keys.f9", "Enter Ring 0 Kernel Recovery")),
                ];
                self.draw_shortcut_group_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 216),
                    &g1,
                    &r1,
                );
                y += 226;

                let g2 = self.loc.tr("uikit.keys.fm_group", "File Manager & Desktop");
                let r2 = [
                    ("Ctrl + T / W", self.loc.tr("uikit.keys.tabs", "Open new tab / close current tab")),
                    ("F2 / Del", self.loc.tr("uikit.keys.rename_del", "Rename inline / Move to Trash")),
                    ("Ctrl + X / C / V", self.loc.tr("uikit.keys.clip", "Cut, Copy, and Paste files asynchronously")),
                    ("Ctrl + F / F5", self.loc.tr("uikit.keys.search_ref", "Search folder / Refresh directory")),
                ];
                self.draw_shortcut_group_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 184),
                    &g2,
                    &r2,
                );
                y += 194;

                let g3 = self.loc.tr("uikit.keys.apps_group", "Archive Manager, Notepad & Terminal");
                let r3 = [
                    ("Ctrl + O / N", self.loc.tr("uikit.keys.open_new", "Open file or archive / Create new")),
                    ("Ctrl + E / U", self.loc.tr("uikit.keys.arc_eu", "Extract all / Unlock encrypted archive")),
                    ("Ctrl + ,", self.loc.tr("uikit.keys.settings", "Open unified in-app Settings")),
                    ("Alt + Left / Esc", self.loc.tr("uikit.keys.back", "Navigate back or close active modal")),
                ];
                self.draw_shortcut_group_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 184),
                    &g3,
                    &r3,
                );
            }
            PAGE_SECURITY => {
                let mut y = 12;
                let t1 = self.loc.tr("uikit.sec.recovery_t", "Hidden ARTAN_RECOVERY Partition");
                let l1a = self.loc.tr("uikit.sec.recovery_1", "• A dedicated 64 MiB hidden AFS partition stores system snapshots and factory repair files.");
                let l1b = self.loc.tr("uikit.sec.recovery_2", "• Press F9 during boot or use Control Center -> System Backup & Restore to repair or reset.");
                self.draw_info_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 100),
                    IconId::ShieldAdmin,
                    theme.ok_green,
                    &t1,
                    &[&l1a, &l1b],
                );
                y += 110;

                let t2 = self.loc.tr("uikit.sec.signing_t", "Ed25519 Signed .artapp & .artupd Containers");
                let l2a = self.loc.tr("uikit.sec.signing_1", "• Apps (.artapp) and OTA updates (.artupd) carry CRC32 + SHA-256 + RFC 8032 Ed25519 signatures.");
                let l2b = self.loc.tr("uikit.sec.signing_2", "• Each Ring 3 app runs in its own private CR3 address space with strict capability checks.");
                self.draw_info_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 100),
                    IconId::Lock,
                    theme.accent,
                    &t2,
                    &[&l2a, &l2b],
                );
                y += 110;

                let t3 = self.loc.tr("uikit.sec.uac_t", "Administrator Elevation (UAC) & Safe Mode");
                let l3a = self.loc.tr("uikit.sec.uac_1", "• Privileged system changes request native Layer 5 Administrator authentication before executing.");
                let l3b = self.loc.tr("uikit.sec.uac_2", "• Press F8 at startup for one-shot Safe Mode (--syssafemode) to troubleshoot without data loss.");
                self.draw_info_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 100),
                    IconId::Warning,
                    theme.warn_amber,
                    &t3,
                    &[&l3a, &l3b],
                );
                y += 110;

                let t4 = self.loc.tr("uikit.sec.ota_t", "Offline Atomic OTA Updates & Auto-Rollback");
                let l4a = self.loc.tr("uikit.sec.ota_1", "• Verified updates stage offline, create an automatic pre_update snapshot, and protect /Artan/Users.");
                let l4b = self.loc.tr("uikit.sec.ota_2", "• Manage updates via Control Center -> System Update or the 'update' command in Terminal.");
                self.draw_info_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 100),
                    IconId::Download,
                    Color::rgb(14, 165, 233),
                    &t4,
                    &[&l4a, &l4b],
                );
            }
            PAGE_UI_PRINCIPLES => {
                let mut y = 12;
                let t1 = self.loc.tr("uikit.des.arch_t", "Artan UI Unified Cross-Ring Architecture");
                let l1a = self.loc.tr("uikit.des.arch_1", "• Pure-integer #![no_std] + alloc toolkit shared identically by Ring 0 overlays and Ring 3 apps.");
                let l1b = self.loc.tr("uikit.des.arch_2", "• Zero floating-point math, zero external crates, live Dark/Light themes, and frosted glass blur.");
                let l1c = self.loc.tr("uikit.des.arch_3", "• Standardized 44px CSD headers, 38px cascading context menus, and 2-column sidebar App Settings.");
                self.draw_info_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 126),
                    IconId::Palette,
                    Color::rgb(236, 72, 153),
                    &t1,
                    &[&l1a, &l1b, &l1c],
                );
                y += 136;

                // Live Theme Palette Swatches Card
                let pal_r = Rect::new(x0, view.y + y - sy, inner_w, 124);
                let cbg = if theme.is_light {
                    Color::rgb(255, 255, 255).with_alpha(152)
                } else {
                    theme.surface_alt.with_alpha(76)
                };
                let cbd = if theme.is_light {
                    theme.border.with_alpha(74)
                } else {
                    Color::rgba(255, 255, 255, 22)
                };
                canvas.fill_rounded_rect(pal_r, 12, cbg);
                canvas.stroke_rounded_rect(pal_r, 12, cbd);
                let pal_hdr = self.loc.tr("uikit.des.palette", "Active Theme Semantic Tokens");
                canvas.draw_text_px(pal_r.x + 14, pal_r.y + 12, &pal_hdr, theme.text_primary, 13, pal_r.w - 28);
                let swatches = [
                    ("Accent", theme.accent),
                    ("Success", theme.ok_green),
                    ("Warning", theme.warn_amber),
                    ("Danger", theme.danger_red),
                ];
                let sw = ((pal_r.w - 28 - 18) / 4).max(60);
                for (i, (name, col)) in swatches.iter().enumerate() {
                    let sr = Rect::new(pal_r.x + 14 + (i as i32) * (sw + 6), pal_r.y + 42, sw, 64);
                    canvas.fill_rounded_rect(sr, 10, *col);
                    canvas.draw_text_centered(
                        Rect::new(sr.x, sr.y + 14, sr.w, 20),
                        name,
                        Color::rgb(255, 255, 255),
                        1,
                    );
                    let hx = format!("#{:02X}{:02X}{:02X}", col.r(), col.g(), col.b());
                    canvas.draw_text_centered(
                        Rect::new(sr.x, sr.y + 36, sr.w, 18),
                        &hx,
                        Color::rgba(255, 255, 255, 215),
                        1,
                    );
                }
                y += 134;

                // Live Ring 3 Telemetry Card
                let tel_r = Rect::new(x0, view.y + y - sy, inner_w, 154);
                canvas.fill_rounded_rect(tel_r, 12, cbg);
                canvas.stroke_rounded_rect(tel_r, 12, cbd);
                let tel_hdr = self.loc.tr("uikit.des.telemetry", "Live Ring 3 Process Telemetry");
                canvas.draw_text_px(tel_r.x + 14, tel_r.y + 12, &tel_hdr, theme.accent, 13, tel_r.w - 28);
                let pid = libartan::getpid();
                let mode = if theme.is_light { "Artan Light" } else { "Artan Dark" };
                let metrics = [
                    format!("Process PID     : {} (CPL = 3, Isolated CR3)", pid),
                    format!("Active Theme    : {}", mode),
                    format!("Window Surface  : {} x {} px (SHM ARGB32)", self.width, self.height),
                    String::from("Package Path    : /System/Apps/uikit.artapp"),
                    format!("OS Release      : Artan OS {}", libartan::ARTAN_OS_VERSION),
                ];
                for (idx, line) in metrics.iter().enumerate() {
                    canvas.draw_text_px(
                        tel_r.x + 14,
                        tel_r.y + 40 + (idx as i32) * 21,
                        line,
                        if idx < 3 { theme.text_primary } else { theme.text_muted },
                        12,
                        tel_r.w - 28,
                    );
                }
                y += 164;

                let t4 = self.loc.tr("uikit.des.metrics_t", "Standard UI Metrics");
                let l4a = self.loc.tr("uikit.des.metrics_1", "• CSD Header: 44px  |  Context Menu Row: 38px  |  ListView Row: 44px  |  Card Radius: 12–18px");
                let l4b = self.loc.tr("uikit.des.metrics_2", "• NumberInput: 32px  |  Toggle / OptionRow: 44–48px  |  Sidebar Width: 180–220px");
                self.draw_info_card(
                    canvas,
                    theme,
                    Rect::new(x0, view.y + y - sy, inner_w, 110),
                    IconId::Sliders,
                    theme.accent,
                    &t4,
                    &[&l4a, &l4b],
                );
            }
            _ => {}
        }
        canvas.set_clip(None);
        self.page_scroll.draw_scrollbar(canvas, theme, track);
    }
}
