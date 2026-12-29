//! # Declarative Settings Page Renderer (`src/views/page_view.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan_ui::{
    draw_button, draw_button_styled, draw_card, draw_icon, draw_option_list, draw_option_row,
    draw_outline_icon, draw_progress_bar, draw_section_header, draw_segmented_control, draw_slider,
    draw_spinner, draw_stacked_bar, draw_subpage_nav_row, BarSegment, ButtonVariant, Canvas, Color,
    IconId, OptionListItem, Rect, SubPage, Theme, CSD_HEADER_H,
};

use crate::app::SettingsWindow;
use crate::data::storage_scanner::{
    format_bytes_human, STOR_CAT_APPS, STOR_CAT_ARCHIVES, STOR_CAT_AUDIO, STOR_CAT_COUNT,
    STOR_CAT_DOCS, STOR_CAT_IMAGES, STOR_CAT_OTHER, STOR_CAT_SYSTEM, STOR_CAT_TEMP,
    STOR_CAT_VIDEOS,
};
use crate::models::blocks::*;
use crate::models::settings_model::*;

impl SettingsWindow {
    pub(crate) fn draw_page(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        if self.page == PAGE_APPEARANCE && !self.wallpapers_loaded {
            self.ensure_wallpapers_loaded();
        }
        let content = self.page_content_rect();
        draw_card(canvas, theme, content, 14);
        cursor_stroke(canvas, theme, content, 14);

        let accent = category_accent(theme, self.page);
        if self.sub_screen != SubScreen::None {
            let sub_title = self.sub_screen_title(self.sub_screen);
            let sub_icon = match self.sub_screen {
                SubScreen::WifiAdvanced
                | SubScreen::EthernetAdvanced
                | SubScreen::VpnAdvanced
                | SubScreen::BluetoothAdvanced => IconId::Sliders,
                SubScreen::WifiSavedNetworks | SubScreen::WifiNetworkDetail => IconId::Wifi,
                SubScreen::AppDetail => IconId::GridView,
                SubScreen::PermissionsHub | SubScreen::AppPermissions => IconId::ShieldAdmin,
                SubScreen::BackupSnapshotDetail => IconId::Refresh,
                SubScreen::UpdateHistory => IconId::Clock,
                _ => IconId::Cpu,
            };
            let crumb = format!("{}  /  {}", category_title(&self.loc, self.page), sub_title);
            let toggle_lbl = if self.sub_hide_sidebar {
                self.loc.tr("settings.subpage.show_sidebar", "Show Sidebar")
            } else {
                self.loc.tr("settings.subpage.hide_sidebar", "Hide Sidebar")
            };
            let sp = SubPage::new(ID_SUB_BACK, &sub_title)
                .breadcrumb(&crumb)
                .icon(sub_icon)
                .accent(accent)
                .hide_sidebar(self.sub_hide_sidebar)
                .sidebar_toggle(ID_SUB_TOGGLE_SIDEBAR, &toggle_lbl);
            sp.draw_header(canvas, theme, &self.ui, content);
        } else {
            let title = category_title(&self.loc, self.page);
            let desc = category_desc(&self.loc, self.page);
            let icon = CATEGORIES[self.page % PAGE_COUNT].icon;
            let tile = Rect::new(content.x + 16, content.y + 16, 44, 44);
            canvas.fill_rounded_rect(tile, 12, accent.with_alpha(44));
            canvas.stroke_rounded_rect(tile, 12, accent.with_alpha(92));
            draw_outline_icon(
                canvas,
                icon,
                tile.x + 12,
                tile.y + 12,
                20,
                std_icon_color(theme),
                255,
            );

            let text_x = tile.right() + 14;
            let max_w = (content.right() - 18 - text_x).max(80);
            canvas.draw_text_scaled(text_x, content.y + 13, &title, theme.text_primary, 2, max_w);
            canvas.draw_text(text_x, content.y + 48, &desc, theme.text_muted, max_w);
        }

        let vp = self.page_viewport_rect();
        let (_, total_h) = self.build_page_blocks(self.page, vp, 0);
        self.page_scroll.set_bounds(total_h, vp.h);
        let (blocks, _) = self.build_page_blocks(self.page, vp, self.page_scroll.offset);

        canvas.set_clip(Some(vp));
        let mut open_res_anchor: Option<Rect> = None;
        let mut open_tz_anchor: Option<Rect> = None;
        let mut open_drive_anchor: Option<Rect> = None;
        for block in &blocks {
            match block {
                Block::ResSelect { select_rect, .. } if self.res_select.open => {
                    open_res_anchor = Some(*select_rect);
                }
                Block::SelectRow { select_rect, .. } if self.tz_select.open => {
                    open_tz_anchor = Some(*select_rect);
                }
                Block::StorageDriveSelect { select_rect, .. } if self.drive_select.open => {
                    open_drive_anchor = Some(*select_rect);
                }
                _ => {}
            }
            let r = block_rect(block);
            if r.bottom() <= vp.y || r.y >= vp.bottom() {
                continue;
            }
            self.draw_block(canvas, theme, block, vp);
        }
        canvas.set_clip(None);

        // Render any open SelectBox dropdown popup ABOVE all clipped page cards.
        let popup_bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H - 26);
        if let Some(anchor) = open_res_anchor {
            let labels = self.display_mode_labels();
            self.res_select
                .draw_popup(canvas, theme, anchor, &labels, popup_bounds);
        }
        if let Some(anchor) = open_tz_anchor {
            let labels: Vec<String> = TZ_CHOICES.iter().map(|(_, n)| String::from(*n)).collect();
            self.tz_select
                .draw_popup(canvas, theme, anchor, &labels, popup_bounds);
        }
        if let Some(anchor) = open_drive_anchor {
            let labels = self.storage_drive_labels();
            self.drive_select
                .draw_popup(canvas, theme, anchor, &labels, popup_bounds);
        }

        let track = Rect::new(vp.right() - 6, vp.y, 6, vp.h);
        self.page_scroll.draw_scrollbar(canvas, theme, track);
    }

    fn draw_block(&mut self, canvas: &mut Canvas<'_>, theme: &Theme, block: &Block, vp: Rect) {
        match block {
            Block::Section {
                rect,
                title,
                subtitle,
            } => {
                if !title.is_empty() {
                    draw_section_header(canvas, theme, *rect, title, subtitle.as_deref());
                }
            }
            Block::Toggle {
                rect,
                id,
                title,
                desc,
                icon,
                app_icon,
                checked,
                ..
            } => {
                if *app_icon {
                    let hovered = self.ui.is_hovered(*id);
                    let pressed = self.ui.is_active(*id);
                    let bg = if pressed {
                        theme.accent.with_alpha(46)
                    } else if hovered {
                        if theme.is_light {
                            Color::rgb(255, 255, 255).mix(theme.accent, 14).with_alpha(190)
                        } else {
                            theme.surface_alt.lighten(10).with_alpha(138)
                        }
                    } else if theme.is_light {
                        Color::rgb(255, 255, 255).mix(theme.surface, 30).with_alpha(150)
                    } else {
                        theme.surface_alt.mix(theme.surface, 95).with_alpha(86)
                    };
                    canvas.fill_rounded_rect(*rect, 12, bg);
                    let rim = if hovered {
                        theme.accent.with_alpha(if theme.is_light { 122 } else { 114 })
                    } else if theme.is_light {
                        theme.border.with_alpha(52)
                    } else {
                        Color::rgba(255, 255, 255, 18)
                    };
                    canvas.stroke_rounded_rect(*rect, 12, rim);

                    draw_icon(
                        canvas,
                        theme,
                        *icon,
                        rect.x + 14,
                        rect.y + (rect.h - 34) / 2,
                        34,
                        255,
                    );
                    let tx = rect.x + 60;
                    let max_tw = (rect.right() - 14 - 48 - 14 - tx).max(60);
                    canvas.draw_text(tx, rect.y + 12, title, theme.text_primary, max_tw);
                    canvas.draw_text_px(tx, rect.y + 36, desc, theme.text_muted, 13, max_tw);
                } else {
                    draw_option_row(
                        canvas,
                        theme,
                        &self.ui,
                        *id,
                        *rect,
                        title,
                        desc,
                        Some(*icon),
                        54,
                        true,
                    );
                }
                let sw = Rect::new(
                    rect.right() - 14 - 48,
                    rect.y + (rect.h - 26) / 2,
                    48,
                    26,
                );
                draw_compact_switch(
                    canvas,
                    theme,
                    sw,
                    *checked,
                    self.ui.is_hovered(*id),
                    self.ui.is_active(*id),
                );
            }
            Block::Button {
                rect,
                action_rect,
                id,
                title,
                desc,
                icon,
                label,
                variant,
                ..
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    *id,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    BUTTON_W,
                    false,
                );
                draw_button(canvas, theme, &self.ui, *id, *action_rect, label, *variant, 1);
            }
            Block::Choice {
                rect,
                title,
                desc,
                icon,
                options,
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255)
                        .mix(theme.surface, 38)
                        .with_alpha(142)
                } else {
                    theme
                        .surface_alt
                        .mix(theme.surface, 108)
                        .with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                let tile = Rect::new(rect.x + 12, rect.y + 9, 30, 30);
                canvas.fill_rounded_rect(tile, 9, theme.accent.with_alpha(34));
                canvas.stroke_rounded_rect(tile, 9, theme.accent.with_alpha(66));
                draw_outline_icon(
                    canvas,
                    *icon,
                    tile.x + (30 - 18) / 2,
                    tile.y + (30 - 18) / 2,
                    18,
                    std_icon_color(theme),
                    255,
                );
                let text_x = tile.right() + 10;
                let max_w = (rect.right() - 14 - text_x).max(40);
                canvas.draw_text(text_x, rect.y + 10, title, theme.text_primary, max_w);
                canvas.draw_text(text_x, rect.y + 28, desc, theme.text_muted, max_w);
                for opt in options {
                    draw_button(
                        canvas,
                        theme,
                        &self.ui,
                        opt.id,
                        opt.rect,
                        &opt.label,
                        opt.variant,
                        1,
                    );
                }
            }
            Block::OptionList { rect, items } => {
                let ui_items: Vec<OptionListItem<'_>> = items
                    .iter()
                    .map(|it| OptionListItem {
                        id: it.id,
                        title: it.title.as_str(),
                        subtitle: it.subtitle.as_str(),
                        badge: it.badge.as_str(),
                        icon: it.icon,
                        selected: it.selected,
                    })
                    .collect();
                draw_option_list(canvas, theme, &self.ui, *rect, &ui_items);
            }
            Block::Segmented {
                rect,
                seg_rect,
                id_base,
                title,
                desc,
                icon,
                labels,
                selected,
                ..
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 38).with_alpha(142)
                } else {
                    theme.surface_alt.mix(theme.surface, 108).with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                let tile = Rect::new(rect.x + 12, rect.y + 9, 30, 30);
                canvas.fill_rounded_rect(tile, 9, theme.accent.with_alpha(34));
                draw_outline_icon(
                    canvas,
                    *icon,
                    tile.x + 6,
                    tile.y + 6,
                    18,
                    std_icon_color(theme),
                    255,
                );
                let tx = tile.right() + 10;
                let max_w = (rect.right() - 14 - tx).max(40);
                canvas.draw_text(tx, rect.y + 10, title, theme.text_primary, max_w);
                canvas.draw_text_px(tx, rect.y + 28, desc, theme.text_muted, 13, max_w);
                let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                draw_segmented_control(canvas, theme, &self.ui, *id_base, *seg_rect, &refs, *selected);
            }
            Block::Slider {
                rect,
                slider_rect,
                id,
                title,
                desc,
                icon,
                value,
                min,
                max,
                suffix,
                ..
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    0,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    slider_rect.w,
                    false,
                );
                let cur_v = if self.active_slider_id == Some(*id) {
                    self.active_slider_val
                } else {
                    *value
                };
                draw_slider(canvas, theme, &self.ui, *id, *slider_rect, cur_v, *min, *max, suffix);
            }
            Block::WallpaperGrid { rect } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 38).with_alpha(128)
                } else {
                    theme.surface_alt.mix(theme.surface, 108).with_alpha(58)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                self.wallpaper_grid.draw_clipped(canvas, theme, rect.inset(8, 8), vp);
                canvas.set_clip(Some(vp));
            }
            Block::ColorPickerBox { rect, reset_rect } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 38).with_alpha(142)
                } else {
                    theme.surface_alt.mix(theme.surface, 108).with_alpha(72)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                self.accent_picker.draw(canvas, theme, *rect);
                let reset_lbl = self.loc.tr("settings.appearance.reset_accent", "Reset");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_ACCENT_RESET,
                    *reset_rect,
                    &reset_lbl,
                    ButtonVariant::Standard,
                    1,
                );
            }
            Block::ResSelect {
                rect,
                select_rect,
                detect_rect,
                title,
                desc,
                icon,
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    0,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    select_rect.w + detect_rect.w + 18,
                    false,
                );
                let labels = self.display_mode_labels();
                let cur_lbl = labels
                    .get(self.res_select.selected)
                    .map(|s| s.as_str())
                    .unwrap_or(self.disp_mon1_res.as_str());
                let sel_hov = select_rect.contains(self.ui.mouse_x, self.ui.mouse_y);
                self.res_select
                    .draw_header(canvas, theme, *select_rect, cur_lbl, sel_hov);
                let det_lbl = self.loc.tr("settings.display.detect_btn", "Auto Detect");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_RES_DETECT,
                    *detect_rect,
                    &det_lbl,
                    ButtonVariant::Subtle,
                    1,
                );
            }
            Block::SelectRow {
                rect,
                select_rect,
                title,
                desc,
                icon,
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    0,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    select_rect.w + 8,
                    false,
                );
                let sel_hov = select_rect.contains(self.ui.mouse_x, self.ui.mouse_y);
                let cur = TZ_CHOICES
                    .get(self.tz_select.selected)
                    .map(|(_, n)| *n)
                    .unwrap_or("UTC+03:00 (Istanbul)");
                self.tz_select
                    .draw_header(canvas, theme, *select_rect, cur, sel_hov);
            }
            Block::StorageDriveSelect {
                rect,
                select_rect,
                rescan_rect,
                title,
                desc,
                icon,
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    0,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    select_rect.w + rescan_rect.w + 18,
                    false,
                );
                let labels = self.storage_drive_labels();
                let cur_lbl = labels
                    .get(self.drive_select.selected)
                    .map(|s| s.as_str())
                    .unwrap_or("ARTAN_OS (/) · AFS");
                let sel_hov = select_rect.contains(self.ui.mouse_x, self.ui.mouse_y);
                self.drive_select
                    .draw_header(canvas, theme, *select_rect, cur_lbl, sel_hov);
                let rescan_lbl = self.loc.tr("settings.storage.rescan_btn", "Rescan");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_STOR_RESCAN,
                    *rescan_rect,
                    &rescan_lbl,
                    ButtonVariant::Subtle,
                    1,
                );
            }
            Block::StorageChart { rect } => {
                draw_card(canvas, theme, *rect, 12);
                let vol = self.selected_storage_volume();
                let v_label = vol.map(|v| v.label.as_str()).unwrap_or("ARTAN_OS");
                let v_fs = vol.map(|v| v.fs_kind.as_str()).unwrap_or("AFS");
                let total_b = vol
                    .map(|v| v.total_bytes)
                    .unwrap_or(0)
                    .max(self.storage_scan.total_scanned_bytes)
                    .max(1);
                let free_b = vol
                    .map(|v| v.free_bytes)
                    .unwrap_or_else(|| total_b.saturating_sub(self.storage_scan.total_scanned_bytes));
                let used_b = total_b.saturating_sub(free_b).max(self.storage_scan.total_scanned_bytes);
                let used_pct = (((used_b as u128) * 100) / (total_b as u128)).min(100) as u32;

                let header = format!("{} ({})", v_label, v_fs);
                canvas.draw_text(rect.x + 16, rect.y + 14, &header, theme.text_primary, rect.w / 2);

                if self.storage_scan.scanning {
                    let sp_x = rect.right() - 22;
                    let sp_y = rect.y + 22;
                    draw_spinner(canvas, sp_x, sp_y, 7, theme.accent, self.anim_tick_ms);
                    let scan_txt = format!(
                        "{} · {} {} ({})",
                        self.loc.tr("settings.storage.scanning", "Scanning"),
                        self.storage_scan.files_scanned,
                        self.loc.tr("settings.storage.files_word", "files"),
                        format_bytes_human(self.storage_scan.total_scanned_bytes)
                    );
                    canvas.draw_text_right(
                        Rect::new(rect.x + rect.w / 3, rect.y + 14, rect.w * 2 / 3 - 26, 20),
                        &scan_txt,
                        theme.accent,
                        1,
                        10,
                    );
                } else {
                    let stats = format!(
                        "{} / {} ({}% {})",
                        format_bytes_human(used_b),
                        format_bytes_human(total_b),
                        used_pct,
                        self.loc.tr("settings.storage.used_word", "used")
                    );
                    canvas.draw_text_right(
                        Rect::new(rect.x + rect.w / 3, rect.y + 14, rect.w * 2 / 3 - 14, 20),
                        &stats,
                        theme.text_muted,
                        1,
                        2,
                    );
                }

                // Multi-segment color-coded capacity bar
                let segments: [BarSegment; STOR_CAT_COUNT] = [
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_APPS], color: Color::rgb(56, 189, 248) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_SYSTEM], color: Color::rgb(129, 140, 248) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_IMAGES], color: Color::rgb(52, 211, 153) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_VIDEOS], color: Color::rgb(192, 132, 252) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_AUDIO], color: Color::rgb(244, 114, 182) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_DOCS], color: Color::rgb(251, 191, 36) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_ARCHIVES], color: Color::rgb(251, 146, 60) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_TEMP], color: Color::rgb(248, 113, 113) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_OTHER], color: Color::rgb(148, 163, 184) },
                ];
                let bar_r = Rect::new(rect.x + 16, rect.y + 44, (rect.w - 32).max(80), 24);
                draw_stacked_bar(canvas, theme, bar_r, total_b, &segments, 8);

                // Compact color legend + Free space summary on bottom row
                let legend_y = rect.y + 82;
                let legend_items: [(Color, &str, &str); 5] = [
                    (Color::rgb(56, 189, 248), "settings.storage.cat.apps", "Apps"),
                    (Color::rgb(129, 140, 248), "settings.storage.cat.system", "System"),
                    (Color::rgb(52, 211, 153), "settings.storage.cat.images", "Images"),
                    (Color::rgb(192, 132, 252), "settings.storage.cat.videos", "Videos"),
                    (Color::rgb(251, 191, 36), "settings.storage.cat.docs", "Docs"),
                ];
                let mut lx = rect.x + 18;
                let max_lx = rect.right() - 180;
                for (col, k, d) in &legend_items {
                    if lx + 82 > max_lx {
                        break;
                    }
                    canvas.fill_circle(lx + 4, legend_y + 7, 4, *col);
                    let lbl = self.loc.tr(k, d);
                    let short: String = lbl.chars().take(12).collect();
                    canvas.draw_text(lx + 13, legend_y, &short, theme.text_muted, 84);
                    lx += (short.chars().count() as i32) * 7 + 26;
                }
                let free_lbl = format!(
                    "{}: {}",
                    self.loc.tr("settings.storage.free_space", "Free"),
                    format_bytes_human(free_b)
                );
                canvas.draw_text_right(
                    Rect::new(rect.right() - 180, legend_y, 164, 18),
                    &free_lbl,
                    theme.ok_green,
                    1,
                    0,
                );
            }
            Block::StorageCategoryRow {
                rect,
                id,
                title,
                subtitle,
                size_label,
                pct,
                color,
                icon,
                ..
            } => {
                let hovered = self.ui.is_hovered(*id);
                let bg = if hovered {
                    theme.surface_alt.mix(*color, 18).with_alpha(if theme.is_light { 190 } else { 118 })
                } else if theme.is_light {
                    Color::rgba(255, 255, 255, 165)
                } else {
                    theme.surface.with_alpha(92)
                };
                canvas.fill_rounded_rect(*rect, 10, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    10,
                    if hovered { color.with_alpha(150) } else { theme.border.with_alpha(95) },
                );

                // Color-tinted icon badge
                let badge = Rect::new(rect.x + 12, rect.y + (rect.h - 32) / 2, 32, 32);
                canvas.fill_rounded_rect(badge, 8, color.with_alpha(40));
                draw_outline_icon(canvas, *icon, badge.x + 7, badge.y + 7, 18, *color, 255);

                let text_x = badge.right() + 12;
                let right_w = 132;
                let text_w = (rect.right() - right_w - text_x - 8).max(80);
                canvas.draw_text(text_x, rect.y + 9, title, theme.text_primary, text_w);
                canvas.draw_text(text_x, rect.y + 29, subtitle, theme.text_muted, text_w);

                // Right-aligned size + percentage + thin category color bar
                let rx = rect.right() - right_w - 10;
                let pct_str = format!("{} ({}%)", size_label, pct);
                canvas.draw_text_right(
                    Rect::new(rx, rect.y + 10, right_w, 18),
                    &pct_str,
                    theme.text_primary,
                    1,
                    0,
                );
                let bar_w = right_w - 8;
                let mini_track = Rect::new(rx + 8, rect.y + 34, bar_w, 6);
                let track_c = if theme.is_light {
                    Color::rgba(15, 23, 42, 24)
                } else {
                    Color::rgba(255, 255, 255, 24)
                };
                canvas.fill_rounded_rect(mini_track, 3, track_c);
                let fill_w = ((bar_w * (*pct as i32)) / 100).max(if *pct > 0 { 4 } else { 0 });
                if fill_w > 0 {
                    canvas.fill_rounded_rect(
                        Rect::new(mini_track.x, mini_track.y, fill_w.min(bar_w), 6),
                        3,
                        *color,
                    );
                }
            }
            Block::MonitorArrange { rect } => {
                self.draw_monitor_arrange(canvas, theme, *rect);
            }
            Block::AboutHero { rect } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.accent, 14).with_alpha(170)
                } else {
                    theme.surface_alt.mix(theme.accent, 22).with_alpha(112)
                };
                canvas.fill_rounded_rect(*rect, 14, bg);
                canvas.stroke_rounded_rect(*rect, 14, theme.accent.with_alpha(90));
                let badge = Rect::new(rect.x + 18, rect.y + 18, 56, 56);
                canvas.fill_rounded_rect(badge, 14, theme.accent.with_alpha(40));
                draw_outline_icon(
                    canvas,
                    IconId::ArtanLogo,
                    badge.x + 12,
                    badge.y + 12,
                    32,
                    std_icon_color(theme),
                    255,
                );
                let tx = badge.right() + 16;
                let max_w = (rect.right() - 18 - tx).max(80);
                let heading = format!("Artan OS {}", libartan::ARTAN_OS_VERSION);
                canvas.draw_text_scaled(tx, rect.y + 18, &heading, theme.text_primary, 2, max_w);
                let sub = self.loc.tr(
                    "settings.about.tagline",
                    "64-bit Bare-Metal Rust Operating System · UEFI x86_64 · Zero External Crates",
                );
                canvas.draw_text_px(tx, rect.y + 56, &sub, theme.text_muted, 13, max_w);
            }
            Block::AppSearchBar {
                input_rect,
                refresh_rect,
                ..
            } => {
                self.app_search.draw(canvas, theme, *input_rect);
                let ref_lbl = self.loc.tr("common.refresh", "Refresh");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_APPS_REFRESH,
                    *refresh_rect,
                    &ref_lbl,
                    ButtonVariant::Standard,
                    1,
                );
            }
            Block::AppRow {
                rect,
                id,
                icon,
                name,
                subtitle,
                badge,
                running,
                is_critical,
                ..
            } => {
                let hovered = self.ui.is_hovered(*id);
                let pressed = self.ui.is_active(*id);
                let bg = if pressed {
                    theme.accent.with_alpha(46)
                } else if hovered {
                    if theme.is_light {
                        Color::rgb(255, 255, 255).mix(theme.accent, 14).with_alpha(190)
                    } else {
                        theme.surface_alt.lighten(10).with_alpha(138)
                    }
                } else if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 30).with_alpha(150)
                } else {
                    theme.surface_alt.mix(theme.surface, 95).with_alpha(86)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                cursor_stroke(canvas, theme, *rect, 12);

                draw_icon(
                    canvas,
                    theme,
                    *icon,
                    rect.x + 14,
                    rect.y + (rect.h - 34) / 2,
                    34,
                    255,
                );

                let badge_w = (Canvas::measure_text(badge, 1) + 20).clamp(64, 176);
                let badge_r = Rect::new(
                    rect.right() - 32 - badge_w,
                    rect.y + (rect.h - 24) / 2,
                    badge_w,
                    24,
                );
                let badge_bg = if *running {
                    Color::rgb(34, 197, 94).with_alpha(46)
                } else if theme.is_light {
                    Color::rgba(0, 0, 0, 14)
                } else {
                    Color::rgba(255, 255, 255, 20)
                };
                let badge_fg = if *running {
                    if theme.is_light {
                        Color::rgb(21, 128, 61)
                    } else {
                        Color::rgb(134, 239, 172)
                    }
                } else {
                    theme.text_muted
                };
                canvas.fill_rounded_rect(badge_r, 8, badge_bg);
                canvas.draw_text_centered(badge_r, badge, badge_fg, 1);

                // Chevron `>`
                canvas.draw_text(
                    rect.right() - 22,
                    rect.y + (rect.h - 16) / 2,
                    ">",
                    theme.text_muted,
                    16,
                );

                let tx = rect.x + 60;
                let max_tw = (badge_r.x - 12 - tx).max(60);
                let title_disp = if *is_critical {
                    format!(
                        "{}  [{}]",
                        name,
                        self.loc.tr("settings.apps.system_tag", "System")
                    )
                } else {
                    name.clone()
                };
                canvas.draw_text(tx, rect.y + 12, &title_disp, theme.text_primary, max_tw);
                canvas.draw_text_px(tx, rect.y + 36, subtitle, theme.text_muted, 13, max_tw);
            }
            Block::AppHero {
                rect,
                icon,
                name,
                app_id,
                version,
                running_pid,
                is_critical,
                signature,
                actions,
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.accent, 12).with_alpha(172)
                } else {
                    theme.surface_alt.mix(theme.accent, 16).with_alpha(108)
                };
                let rim = if theme.is_light {
                    theme.accent.with_alpha(78)
                } else {
                    Color::rgba(255, 255, 255, 28)
                };
                canvas.fill_rounded_rect(*rect, 14, bg);
                canvas.stroke_rounded_rect(*rect, 14, rim);

                let badge = Rect::new(rect.x + 18, rect.y + 18, 60, 60);
                canvas.fill_rounded_rect(badge, 14, theme.accent.with_alpha(30));
                canvas.stroke_rounded_rect(badge, 14, theme.accent.with_alpha(86));
                draw_icon(canvas, theme, *icon, badge.x + 8, badge.y + 8, 44, 255);

                let tx = badge.right() + 16;
                let max_w = (rect.right() - 18 - tx).max(80);
                canvas.draw_text_scaled(tx, rect.y + 14, name, theme.text_primary, 2, max_w);
                let meta = format!("{}  ·  v{}  ·  {}", app_id, version, signature);
                canvas.draw_text_px(tx, rect.y + 44, &meta, theme.text_muted, 13, max_w);

                // Two sleek status pills: Running/Stopped + System/User Application
                let pill_y = rect.y + 64;
                let pill_h = 22;
                let (st_lbl, st_bg, st_rim, st_fg, st_running) = if *running_pid > 0 {
                    let lbl = self.loc.tr_fmt(
                        "settings.apps.status_running_pill",
                        "Running (PID {pid})",
                        &[("pid", &format!("{}", running_pid))],
                    );
                    let fg = if theme.is_light {
                        Color::rgb(21, 128, 61)
                    } else {
                        Color::rgb(134, 239, 172)
                    };
                    (
                        lbl,
                        Color::rgb(34, 197, 94).with_alpha(if theme.is_light { 34 } else { 42 }),
                        Color::rgb(34, 197, 94).with_alpha(110),
                        fg,
                        true,
                    )
                } else {
                    let lbl = self.loc.tr("settings.apps.status_stopped", "Stopped");
                    (
                        lbl,
                        if theme.is_light {
                            Color::rgba(0, 0, 0, 12)
                        } else {
                            Color::rgba(255, 255, 255, 16)
                        },
                        if theme.is_light {
                            theme.border.with_alpha(80)
                        } else {
                            Color::rgba(255, 255, 255, 34)
                        },
                        theme.text_muted,
                        false,
                    )
                };
                let st_w = (Canvas::measure_text(&st_lbl, 1) + 28).clamp(72, 184);
                let st_r = Rect::new(tx, pill_y, st_w, pill_h);
                canvas.fill_rounded_rect(st_r, 6, st_bg);
                canvas.stroke_rounded_rect(st_r, 6, st_rim);
                let dot_r = Rect::new(st_r.x + 8, st_r.y + (pill_h - 7) / 2, 7, 7);
                if st_running {
                    canvas.fill_rounded_rect(dot_r, 3, st_fg);
                } else {
                    canvas.stroke_rounded_rect(dot_r, 3, st_fg);
                }
                canvas.draw_text_px(
                    st_r.x + 19,
                    st_r.y + 4,
                    &st_lbl,
                    st_fg,
                    12,
                    (st_r.w - 24).max(20),
                );

                let (ty_lbl, ty_bg, ty_rim, ty_fg) = if *is_critical {
                    let lbl = self
                        .loc
                        .tr("settings.apps.system_app_pill", "System Application");
                    let fg = if theme.is_light {
                        theme.accent.darken(18)
                    } else {
                        theme.accent.lighten(28)
                    };
                    (
                        lbl,
                        theme.accent.with_alpha(if theme.is_light { 28 } else { 36 }),
                        theme.accent.with_alpha(112),
                        fg,
                    )
                } else {
                    let lbl = self
                        .loc
                        .tr("settings.apps.user_app_pill", "User Application");
                    (
                        lbl,
                        if theme.is_light {
                            Color::rgba(99, 102, 241, 24)
                        } else {
                            Color::rgba(129, 140, 248, 32)
                        },
                        Color::rgba(129, 140, 248, 96),
                        if theme.is_light {
                            Color::rgb(67, 56, 202)
                        } else {
                            Color::rgb(199, 210, 254)
                        },
                    )
                };
                let ty_w = (Canvas::measure_text(&ty_lbl, 1) + 18).clamp(84, 188);
                let ty_x = st_r.right() + 8;
                if ty_x + ty_w <= rect.right() - 14 {
                    let ty_r = Rect::new(ty_x, pill_y, ty_w, pill_h);
                    canvas.fill_rounded_rect(ty_r, 6, ty_bg);
                    canvas.stroke_rounded_rect(ty_r, 6, ty_rim);
                    canvas.draw_text_px(
                        ty_r.x + 9,
                        ty_r.y + 4,
                        &ty_lbl,
                        ty_fg,
                        12,
                        (ty_r.w - 16).max(20),
                    );
                }

                // Inline horizontal action pills
                for act in actions {
                    let hov_t = if !act.disabled && self.ui.is_hovered(act.id) {
                        255
                    } else {
                        0
                    };
                    let active = !act.disabled && self.ui.is_active(act.id);
                    draw_button_styled(
                        canvas,
                        theme,
                        act.rect,
                        "",
                        act.variant,
                        1,
                        hov_t,
                        active,
                        act.disabled,
                        255,
                    );
                    let base_fg = match act.variant {
                        ButtonVariant::Primary => {
                            if theme.is_light {
                                Color::rgb(255, 255, 255)
                            } else {
                                Color::rgb(8, 16, 28)
                            }
                        }
                        ButtonVariant::Operator => {
                            theme.accent.lighten(if theme.is_light { 0 } else { 24 })
                        }
                        ButtonVariant::Danger => {
                            theme.danger_red.lighten(if theme.is_light { 0 } else { 64 })
                        }
                        ButtonVariant::Standard | ButtonVariant::Subtle => theme.text_primary,
                    };
                    let fg = if act.disabled {
                        base_fg.with_alpha(115)
                    } else {
                        base_fg
                    };
                    let tw = Canvas::measure_text(&act.label, 1);
                    let icon_sz = 14;
                    let gap = 6;
                    let content_w = (icon_sz + gap + tw).min(act.rect.w - 12);
                    let sx = act.rect.x + ((act.rect.w - content_w) / 2).max(8);
                    let y_off = if active && !act.disabled { 1 } else { 0 };
                    draw_outline_icon(
                        canvas,
                        act.icon,
                        sx,
                        act.rect.y + (act.rect.h - icon_sz) / 2 + y_off,
                        icon_sz,
                        fg,
                        fg.a(),
                    );
                    let text_max = (act.rect.right() - 8 - (sx + icon_sz + gap)).max(20);
                    canvas.draw_text(
                        sx + icon_sz + gap,
                        act.rect.y + (act.rect.h - 16) / 2 + y_off,
                        &act.label,
                        fg,
                        text_max,
                    );
                }
            }
            Block::DetailCard {
                rect,
                rows,
                buttons,
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(152)
                } else {
                    theme.surface_alt.mix(theme.surface, 104).with_alpha(84)
                };
                let rim = if theme.is_light {
                    theme.border.with_alpha(64)
                } else {
                    Color::rgba(255, 255, 255, 22)
                };
                let div_col = if theme.is_light {
                    theme.border.with_alpha(52)
                } else {
                    Color::rgba(255, 255, 255, 18)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(*rect, 12, rim);

                let row_h = 56;
                let tx = rect.x + 16;
                let max_w = (rect.w - 32).max(60);
                for (i, row) in rows.iter().enumerate() {
                    let ry = rect.y + (i as i32) * row_h;
                    canvas.draw_text(tx, ry + 10, &row.label, theme.text_primary, max_w);
                    let val_col = match row.value_accent {
                        Some(c) if theme.is_light => c.darken(36),
                        Some(c) => c,
                        None => theme.text_muted,
                    };
                    canvas.draw_text_px(tx, ry + 32, &row.value, val_col, 13, max_w);
                    if i + 1 < rows.len() || !buttons.is_empty() {
                        canvas.fill_rect(Rect::new(rect.x + 16, ry + row_h - 1, rect.w - 32, 1), div_col);
                    }
                }
                for btn in buttons {
                    draw_button(
                        canvas,
                        theme,
                        &self.ui,
                        btn.id,
                        btn.rect,
                        &btn.label,
                        btn.variant,
                        1,
                    );
                }
            }
            Block::ActionGroupCard { rect, rows } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(152)
                } else {
                    theme.surface_alt.mix(theme.surface, 104).with_alpha(84)
                };
                let rim = if theme.is_light {
                    theme.border.with_alpha(64)
                } else {
                    Color::rgba(255, 255, 255, 22)
                };
                let div_col = if theme.is_light {
                    theme.border.with_alpha(52)
                } else {
                    Color::rgba(255, 255, 255, 18)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(*rect, 12, rim);

                let row_h = 68;
                let tx = rect.x + 16;
                for (i, row) in rows.iter().enumerate() {
                    let ry = rect.y + (i as i32) * row_h;
                    let hovered = self.ui.is_hovered(row.id);
                    let pressed = self.ui.is_active(row.id);
                    if pressed || hovered {
                        let inner = row.row_rect.inset(2, 2);
                        let hl = if pressed {
                            theme.accent.with_alpha(if theme.is_light { 38 } else { 44 })
                        } else if theme.is_light {
                            Color::rgba(0, 0, 0, 10)
                        } else {
                            Color::rgba(255, 255, 255, 14)
                        };
                        canvas.fill_rounded_rect(inner, 10, hl);
                    }

                    let stat_w = (Canvas::measure_text(&row.stat_label, 1) + 22).clamp(72, 168);
                    let stat_r = Rect::new(
                        rect.right() - 32 - stat_w,
                        ry + (row_h - 26) / 2,
                        stat_w,
                        26,
                    );
                    let (sbg, srim, sfg) = match row.stat_color {
                        Some(c) => (
                            c.with_alpha(if theme.is_light { 30 } else { 40 }),
                            c.with_alpha(if theme.is_light { 96 } else { 104 }),
                            if theme.is_light { c.darken(32) } else { c.lighten(44) },
                        ),
                        None => (
                            if theme.is_light {
                                Color::rgba(0, 0, 0, 12)
                            } else {
                                Color::rgba(255, 255, 255, 18)
                            },
                            if theme.is_light {
                                theme.border.with_alpha(72)
                            } else {
                                Color::rgba(255, 255, 255, 32)
                            },
                            theme.text_muted,
                        ),
                    };
                    canvas.fill_rounded_rect(stat_r, 8, sbg);
                    canvas.stroke_rounded_rect(stat_r, 8, srim);
                    canvas.draw_text_centered(stat_r, &row.stat_label, sfg, 1);

                    // Chevron `>`
                    canvas.draw_text(
                        rect.right() - 22,
                        ry + (row_h - 16) / 2,
                        ">",
                        theme.text_muted,
                        16,
                    );

                    let max_w = (stat_r.x - 14 - tx).max(60);
                    canvas.draw_text(tx, ry + 13, &row.title, theme.text_primary, max_w);
                    canvas.draw_text_px(tx, ry + 38, &row.desc, theme.text_muted, 13, max_w);

                    if i + 1 < rows.len() {
                        canvas.fill_rect(Rect::new(rect.x + 16, ry + row_h - 1, rect.w - 32, 1), div_col);
                    }
                }
            }
            Block::SubNavRow {
                rect,
                id,
                title,
                desc,
                badge,
                icon,
                ..
            } => {
                draw_subpage_nav_row(canvas, theme, &self.ui, *id, *rect, title, desc, badge, *icon);
            }
            Block::DeveloperCredits { rect, btn_rect } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(148)
                } else {
                    theme.surface_alt.mix(theme.surface, 104).with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                let tx = rect.x + 16;
                let max_w = (btn_rect.x - 16 - tx).max(120);
                let dev_line = self.loc.tr(
                    "settings.about.dev_line",
                    "Developer: Onur Kol (Artan OS Project)",
                );
                let country_line = self.loc.tr(
                    "settings.about.country_line",
                    "Developed in: Türkiye  •  Pure Rust #![no_std] & x86_64 Assembly",
                );
                let lic1 = self.loc.tr(
                    "settings.about.lic_line3",
                    "License: MIT License — Copyright (c) 2026 Onur (Artan OS Project)",
                );
                let lic2 = self.loc.tr(
                    "settings.about.lic_line2",
                    "UI Framework: Unified Artan UI Toolkit + Hybrid Ring 3 Desktop Shell",
                );
                canvas.draw_text(tx, rect.y + 14, &dev_line, theme.text_primary, max_w);
                canvas.draw_text_px(tx, rect.y + 38, &country_line, theme.accent, 13, max_w);
                canvas.draw_text_px(tx, rect.y + 62, &lic1, theme.text_muted, 13, max_w);
                canvas.draw_text_px(tx, rect.y + 82, &lic2, theme.text_muted, 13, max_w);

                let btn_lbl = self.loc.tr("settings.about.gen_report", "Generate System Report");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_ABOUT_GEN_REPORT,
                    *btn_rect,
                    &btn_lbl,
                    ButtonVariant::Standard,
                    1,
                );
            }
            Block::AiNotice { rect } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(148)
                } else {
                    theme.surface_alt.mix(theme.surface, 104).with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                let badge = Rect::new(rect.x + 16, rect.y + (rect.h - 40) / 2, 40, 40);
                canvas.fill_rounded_rect(badge, 11, theme.accent.with_alpha(44));
                canvas.stroke_rounded_rect(badge, 11, theme.accent.with_alpha(96));
                draw_outline_icon(
                    canvas,
                    IconId::Sparkles,
                    badge.x + 10,
                    badge.y + 10,
                    20,
                    std_icon_color(theme),
                    255,
                );

                let tx = badge.right() + 14;
                let max_w = (rect.right() - 16 - tx).max(100);
                let title = self.loc.tr("settings.about.ai_title", "Artificial Intelligence Models");
                let desc = self.loc.tr(
                    "settings.about.ai_desc",
                    "Artificial intelligence models were utilized during the development stages of this project.",
                );
                canvas.draw_text(tx, rect.y + 16, &title, theme.text_primary, max_w);
                canvas.draw_text_px(tx, rect.y + 40, &desc, theme.text_muted, 13, max_w);
            }
            Block::QuickSettingsConfig {
                rect,
                row1_rect,
                tog_rect,
                seg_rect,
                fullscreen,
                cols,
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(148)
                } else {
                    theme.surface_alt.mix(theme.surface, 104).with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );

                // Row 1: Fullscreen Panel toggle
                if self.ui.is_hovered(ID_QS_FULLSCREEN_TOG) {
                    canvas.fill_rounded_rect(
                        row1_rect.inset(2, 2),
                        10,
                        if theme.is_light {
                            Color::rgba(0, 0, 0, 10)
                        } else {
                            Color::rgba(255, 255, 255, 14)
                        },
                    );
                }
                let tx = rect.x + 16;
                let r1_max = (tog_rect.x - 16 - tx).max(80);
                let fs_title = self.loc.tr("settings.quick.fullscreen_panel", "Fullscreen Panel");
                let fs_desc = self.loc.tr(
                    "settings.quick.fullscreen_desc",
                    "Makes quick settings panel height fullscreen, fits content when off",
                );
                canvas.draw_text(tx, row1_rect.y + 14, &fs_title, theme.text_primary, r1_max);
                canvas.draw_text_px(tx, row1_rect.y + 38, &fs_desc, theme.text_muted, 13, r1_max);
                draw_compact_switch(
                    canvas,
                    theme,
                    *tog_rect,
                    *fullscreen,
                    self.ui.is_hovered(ID_QS_FULLSCREEN_TOG),
                    self.ui.is_active(ID_QS_FULLSCREEN_TOG),
                );

                // Internal horizontal hairline divider
                canvas.fill_rect(
                    Rect::new(rect.x + 16, row1_rect.bottom(), (rect.w - 32).max(20), 1),
                    if theme.is_light {
                        theme.border.with_alpha(68)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );

                // Row 2: Button Column Count [1 | 2 | 3]
                let r2_y = row1_rect.bottom() + 1;
                let r2_max = (seg_rect.x - 16 - tx).max(80);
                let col_title = self.loc.tr("settings.quick.col_count", "Button Column Count");
                let col_desc = self.loc.tr(
                    "settings.quick.col_count_desc",
                    "Number of buttons displayed per row in quick settings grid",
                );
                canvas.draw_text(tx, r2_y + 14, &col_title, theme.text_primary, r2_max);
                canvas.draw_text_px(tx, r2_y + 38, &col_desc, theme.text_muted, 13, r2_max);
                let col_labels = ["1", "2", "3"];
                draw_segmented_control(
                    canvas,
                    theme,
                    &self.ui,
                    ID_SEG_QS_COLS,
                    *seg_rect,
                    &col_labels,
                    Some(((*cols).clamp(1, 3) - 1) as usize),
                );
            }
            Block::Meter {
                rect,
                title,
                desc,
                icon,
                value,
                danger,
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255)
                        .mix(theme.surface, 38)
                        .with_alpha(142)
                } else {
                    theme
                        .surface_alt
                        .mix(theme.surface, 108)
                        .with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                let tile = Rect::new(rect.x + 12, rect.y + 10, 32, 32);
                let meter_col = if *danger {
                    theme.danger_red
                } else {
                    std_icon_color(theme)
                };
                canvas.fill_rounded_rect(tile, 10, meter_col.with_alpha(34));
                canvas.stroke_rounded_rect(tile, 10, meter_col.with_alpha(66));
                draw_outline_icon(
                    canvas,
                    *icon,
                    tile.x + (32 - 18) / 2,
                    tile.y + (32 - 18) / 2,
                    18,
                    meter_col,
                    255,
                );
                let text_x = tile.right() + 10;
                let value_label = format!("{}%", value);
                let max_w = (rect.right() - 84 - text_x).max(60);
                canvas.draw_text(text_x, rect.y + 10, title, theme.text_primary, max_w);
                canvas.draw_text(text_x, rect.y + 28, desc, theme.text_muted, max_w);
                let value_color = if *danger { theme.danger_red } else { theme.accent };
                let value_rect = Rect::new(rect.right() - 78, rect.y + 8, 64, 20);
                canvas.draw_text_right(value_rect, &value_label, value_color, 1, 0);
                let bar = Rect::new(rect.x + 14, rect.bottom() - 22, (rect.w - 28).max(40), 10);
                draw_progress_bar(canvas, theme, bar, *value, value_color);
            }
            Block::Info {
                rect, title, icon, lines, ..
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255)
                        .mix(theme.surface, 36)
                        .with_alpha(152)
                } else {
                    theme
                        .surface_alt
                        .mix(theme.surface, 104)
                        .with_alpha(84)
                };
                let rim = if theme.is_light {
                    theme.border.with_alpha(64)
                } else {
                    Color::rgba(255, 255, 255, 22)
                };
                let div_col = if theme.is_light {
                    theme.border.with_alpha(52)
                } else {
                    Color::rgba(255, 255, 255, 18)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(*rect, 12, rim);

                let mut ly = if !title.is_empty() {
                    draw_outline_icon(
                        canvas,
                        *icon,
                        rect.x + 16,
                        rect.y + 11,
                        18,
                        std_icon_color(theme),
                        245,
                    );
                    canvas.draw_text(
                        rect.x + 42,
                        rect.y + 12,
                        title,
                        theme.accent,
                        (rect.w - 58).max(40),
                    );
                    canvas.fill_rect(
                        Rect::new(rect.x + 16, rect.y + 38, (rect.w - 32).max(12), 1),
                        div_col,
                    );
                    rect.y + 48
                } else {
                    rect.y + 14
                };

                let lbl_col = if theme.is_light {
                    theme.text_muted.darken(12)
                } else {
                    theme.text_muted.lighten(16)
                };
                let val_col = theme.text_primary;
                let col_w = ((rect.w - 60) / 2).max(160);
                let lx = rect.x + 18;
                let rx = lx + col_w + 24;
                let rows = parse_info_rows(lines, rect.w);

                for row in &rows {
                    match row {
                        InfoGridRow::Pair {
                            l_key,
                            l_val,
                            r_key,
                            r_val,
                        } => {
                            let lk = format!("{}:", l_key);
                            let rk = format!("{}:", r_key);
                            canvas.draw_text(lx, ly, &lk, lbl_col, INFO_LBL_MAX_W);
                            canvas.draw_text(
                                lx + INFO_VAL_OFFSET,
                                ly,
                                l_val,
                                val_col,
                                (col_w - INFO_VAL_OFFSET).max(60),
                            );
                            canvas.draw_text(rx, ly, &rk, lbl_col, INFO_LBL_MAX_W);
                            canvas.draw_text(
                                rx + INFO_VAL_OFFSET,
                                ly,
                                r_val,
                                val_col,
                                (col_w - INFO_VAL_OFFSET).max(60),
                            );
                        }
                        InfoGridRow::SingleKv { key, val } => {
                            let fk = format!("{}:", key);
                            canvas.draw_text(lx, ly, &fk, lbl_col, INFO_LBL_MAX_W);
                            canvas.draw_text(
                                lx + INFO_VAL_OFFSET,
                                ly,
                                val,
                                val_col,
                                (rect.w - 36 - INFO_VAL_OFFSET).max(80),
                            );
                        }
                        InfoGridRow::Plain(text) => {
                            canvas.draw_text(
                                lx,
                                ly,
                                text,
                                theme.text_primary.mix(theme.text_muted, 18),
                                (rect.w - 36).max(80),
                            );
                        }
                    }
                    ly += 28;
                }
            }
            Block::Note { rect, text } => {
                canvas.draw_text(
                    rect.x + 4,
                    rect.y + 5,
                    text,
                    theme.text_muted,
                    (rect.w - 8).max(40),
                );
            }
        }
    }

    fn display_mode_labels(&self) -> Vec<String> {
        let nat_tag = self.loc.tr("settings.display.native_tag", "Recommended");
        self.disp_modes
            .iter()
            .map(|m| {
                if *m == self.disp_native {
                    format!("{} ({})", m, nat_tag)
                } else {
                    m.clone()
                }
            })
            .collect()
    }

    pub(crate) fn monitor_tile_rects(&self, area: Rect) -> (Rect, Rect) {
        let cx = area.x + area.w / 2;
        let cy = area.y + (area.h - 24) / 2;
        let w1 = 152;
        let h1 = 84;
        let w2 = 136;
        let h2 = 76;
        if !self.disp_second || self.disp_layout == 0 {
            let r1 = Rect::new(cx - w1 / 2, cy - h1 / 2, w1, h1);
            return (r1, Rect::new(0, 0, 0, 0));
        }
        if self.disp_layout == 2 {
            // Mirror mode: overlapping centered dual screen badge
            let r1 = Rect::new(cx - w1 / 2, cy - h1 / 2, w1, h1);
            return (r1, r1);
        }
        let gap = 10;
        let total = w1 + gap + w2;
        let left_x = cx - total / 2;
        if self.disp_second_left {
            let r2 = Rect::new(left_x, cy - h2 / 2, w2, h2);
            let r1 = Rect::new(left_x + w2 + gap, cy - h1 / 2, w1, h1);
            (r1, r2)
        } else {
            let r1 = Rect::new(left_x, cy - h1 / 2, w1, h1);
            let r2 = Rect::new(left_x + w1 + gap, cy - h2 / 2, w2, h2);
            (r1, r2)
        }
    }

    fn draw_monitor_arrange(&self, canvas: &mut Canvas<'_>, theme: &Theme, rect: Rect) {
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(132)
        } else {
            theme.surface_alt.mix(theme.bg, 90).with_alpha(72)
        };
        canvas.fill_rounded_rect(rect, 12, bg);
        canvas.stroke_rounded_rect(
            rect,
            12,
            if theme.is_light {
                theme.border.with_alpha(64)
            } else {
                Color::rgba(255, 255, 255, 22)
            },
        );

        let (mut r1, mut r2) = self.monitor_tile_rects(rect);
        if self.mon_drag_idx == Some(1) {
            r1.x += self.mon_drag_dx;
        } else if self.mon_drag_idx == Some(2) {
            r2.x += self.mon_drag_dx;
        }

        let draw_mon = |canvas: &mut Canvas<'_>, r: Rect, num: &str, res: &str, primary: bool, dragged: bool| {
            let fill = if dragged {
                theme.accent.with_alpha(if theme.is_light { 92 } else { 112 })
            } else if primary {
                theme.accent.with_alpha(if theme.is_light { 58 } else { 76 })
            } else {
                theme.surface_alt.with_alpha(if theme.is_light { 210 } else { 165 })
            };
            let rim = if primary || dragged {
                theme.accent.with_alpha(220)
            } else {
                theme.border.with_alpha(150)
            };
            canvas.fill_rounded_rect(r, 10, fill);
            canvas.stroke_rounded_rect(r, 10, rim);
            // Stand base
            let stand_w = 34;
            canvas.fill_rounded_rect(
                Rect::new(r.x + (r.w - stand_w) / 2, r.bottom() + 2, stand_w, 4),
                2,
                rim.with_alpha(140),
            );
            let nw = Canvas::measure_text(num, 2);
            canvas.draw_text_scaled(
                r.x + (r.w - nw) / 2,
                r.y + 12,
                num,
                theme.text_primary,
                2,
                r.w - 12,
            );
            let rw = Canvas::measure_text(res, 1);
            canvas.draw_text_px(
                r.x + (r.w - rw) / 2,
                r.bottom() - 24,
                res,
                theme.text_muted,
                13,
                r.w - 12,
            );
        };

        if !self.disp_second || self.disp_layout == 0 {
            draw_mon(canvas, r1, "1", &self.disp_mon1_res, true, false);
        } else if self.disp_layout == 2 {
            let tag = "1 | 2";
            draw_mon(canvas, r1, tag, &self.disp_mon1_res, true, false);
        } else {
            // Draw non-dragged first, dragged on top
            if self.mon_drag_idx == Some(1) {
                draw_mon(canvas, r2, "2", &self.disp_mon2_res, self.disp_primary == 2, false);
                draw_mon(canvas, r1, "1", &self.disp_mon1_res, self.disp_primary == 1, true);
            } else {
                draw_mon(canvas, r1, "1", &self.disp_mon1_res, self.disp_primary == 1, false);
                draw_mon(canvas, r2, "2", &self.disp_mon2_res, self.disp_primary == 2, self.mon_drag_idx == Some(2));
            }
        }

        let hint = if !self.disp_second || self.disp_layout == 0 {
            self.loc.tr(
                "settings.display.hint_single",
                "Single display active — enable Second Display below to arrange or mirror",
            )
        } else if self.disp_layout == 2 {
            self.loc.tr(
                "settings.display.hint_mirror",
                "Mirror mode: Display 1 and Display 2 show the same desktop",
            )
        } else {
            self.loc.tr(
                "settings.display.hint_drag",
                "Extend mode: drag Display 1 or Display 2 left/right to reorder screens",
            )
        };
        let hw = Canvas::measure_text(&hint, 1);
        let hx = rect.x + ((rect.w - hw) / 2).max(12);
        canvas.draw_text_px(hx, rect.bottom() - 20, &hint, theme.text_muted, 13, rect.w - 24);
    }
}

fn cursor_stroke(canvas: &mut Canvas<'_>, theme: &Theme, rect: Rect, radius: i32) {
    canvas.stroke_rounded_rect(
        rect,
        radius,
        if theme.is_light {
            theme.border.with_alpha(74)
        } else {
            Color::rgba(255, 255, 255, 26)
        },
    );
}

fn draw_compact_switch(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    rect: Rect,
    checked: bool,
    hovered: bool,
    pressed: bool,
) {
    let track = if checked {
        if pressed {
            theme.accent.darken(18)
        } else if hovered {
            theme.accent.lighten(14)
        } else {
            theme.accent
        }
    } else if pressed {
        theme.surface_alt.lighten(18)
    } else if hovered {
        theme.surface_alt.lighten(if theme.is_light { 0 } else { 22 })
    } else if theme.is_light {
        theme.border.with_alpha(210)
    } else {
        theme.text_muted.with_alpha(76)
    };
    canvas.fill_rounded_rect(rect, rect.h / 2, track);
    let knob_d = (rect.h - 6).max(8);
    let knob_x = if checked {
        rect.right() - 3 - knob_d
    } else {
        rect.x + 3
    };
    let knob = Rect::new(knob_x, rect.y + 3, knob_d, knob_d);
    canvas.fill_rounded_rect(knob, knob_d / 2, Color::rgb(248, 250, 252));
}

fn std_icon_color(theme: &Theme) -> Color {
    if theme.is_light {
        theme.accent.darken(16)
    } else {
        theme.accent.lighten(24)
    }
}

