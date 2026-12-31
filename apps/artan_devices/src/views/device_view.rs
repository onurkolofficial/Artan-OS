use alloc::format;
use alloc::string::String;

use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_label, draw_outline_icon,
    draw_sidebar_footer_divider, draw_sidebar_item_styled, draw_sidebar_panel_styled,
    draw_sidebar_section_styled, ButtonVariant, Canvas, Color, CsdState, IconId, Rect,
    SidebarStyle, TextAlign, TextTone, Theme, UiState, WidgetId, CSD_HEADER_H,
};

use crate::app::DevicesWindow;
use crate::id;
use crate::models::device_model::{DeviceSection, SIDEBAR_W};
use crate::views::{detail_view, settings_view};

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

fn badge_colors(theme: &Theme, badge: &str, running: Option<bool>) -> (Color, Color) {
    let up = badge.to_ascii_uppercase();
    if running == Some(true)
        || up == "ONLINE"
        || up == "RUNNING"
        || up == "ACTIVE"
        || up == "UP"
        || up == "READY"
    {
        (theme.ok_green.with_alpha(40), theme.ok_green)
    } else if running == Some(false) || up == "STOPPED" || up == "DOWN" || up == "OFF" {
        (theme.warn_amber.with_alpha(40), theme.warn_amber)
    } else {
        (
            theme.accent.with_alpha(38),
            if theme.is_light {
                theme.accent.darken(10)
            } else {
                theme.accent.lighten(24)
            },
        )
    }
}

impl DevicesWindow {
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

        draw_icon(canvas, theme, IconId::DeviceManager, 14, 11, 22, 255);
        let title = self.loc.tr("devices.title", "Hardware Manager");
        canvas.draw_text(44, 14, &title, theme.text_primary, 200);

        // Live Driver & Inventory status pill
        let title_w = Canvas::measure_text(&title, 1);
        let drv_lbl = self.loc.tr("devices.tab.drivers", "Drivers");
        let pill_txt = format!(
            "{}/{} {} · {}",
            self.overview.drivers_running,
            self.overview.drivers_total,
            drv_lbl,
            self.overview.total_entries
        );
        let px = 44 + title_w + 14;
        let pw = (Canvas::measure_text_px(&pill_txt, 12) + 26).clamp(110, 220);
        let ref_btn = self.header_refresh_btn();
        if px + pw < ref_btn.x - 12 {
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
            let dot = if self.overview.drivers_running > 0 {
                theme.ok_green
            } else {
                theme.warn_amber
            };
            canvas.fill_circle(pr.x + 11, pr.y + 12, 3, dot);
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
            id::HDR_BTN_REFRESH,
            ref_btn,
            IconId::Refresh,
            false,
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

    fn draw_sidebar(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let side = self.tree.rectOf(id::SIDEBAR);
        draw_sidebar_panel_styled(canvas, theme, side, SidebarStyle::Docked);

        let hdr = self.loc.tr("devices.sidebar.heading", "HARDWARE");
        draw_sidebar_section_styled(
            canvas,
            theme,
            Rect::new(side.x + 2, CSD_HEADER_H + 8, SIDEBAR_W - 12, 24),
            &hdr,
            SidebarStyle::Docked,
        );

        let vp = self.sidebar_viewport();
        let sb_track = self.sidebar_sb_track();
        self.sidebar_scroll
            .set_bounds(Self::sidebar_content_h(), vp.h);

        canvas.set_clip(Some(vp));
        for i in 0..DeviceSection::COUNT {
            let sec = DeviceSection::from_index(i);
            let r = self.sidebar_item_rect(i);
            if r.bottom() < vp.y || r.y > vp.bottom() {
                continue;
            }
            let (key, fallback) = sec.locale_key();
            let lbl = self.loc.tr(key, fallback);
            draw_sidebar_item_styled(
                canvas,
                theme,
                &self.ui,
                id::side_section(i),
                r,
                &lbl,
                sec.icon(),
                self.section == sec,
                false,
                SidebarStyle::Docked,
            );
        }
        canvas.set_clip(None);
        self.sidebar_scroll.draw_scrollbar(canvas, theme, sb_track);

        let set_r = self.sidebar_settings_rect();
        draw_sidebar_footer_divider(canvas, theme, side, set_r.y - 8);
        let set_lbl = self.loc.tr("devices.sidebar.settings", "Settings");
        draw_sidebar_item_styled(
            canvas,
            theme,
            &self.ui,
            id::SIDE_SETTINGS,
            set_r,
            &set_lbl,
            IconId::Settings,
            false,
            false,
            SidebarStyle::Docked,
        );
    }

    fn draw_overview(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let (banner, btn_ref, btn_exp, ov_vp, ov_sb, cards, content_h) = self.overview_layout();
        self.overview_scroll.set_bounds(content_h, ov_vp.h);

        // Hero Banner Card
        draw_card(canvas, theme, banner, 12);
        let icon_box = Rect::new(banner.x + 14, banner.y + 15, 44, 44);
        canvas.fill_rounded_rect(icon_box, 11, theme.accent.with_alpha(44));
        draw_icon(
            canvas,
            theme,
            IconId::DeviceManager,
            icon_box.x + 10,
            icon_box.y + 10,
            24,
            255,
        );

        let hero_title = if self.overview.cpu_brand.is_empty() {
            self.loc
                .tr("devices.ov.system_hw", "Artan OS Hardware Inventory")
        } else {
            self.overview.cpu_brand.clone()
        };
        let hero_sub = if self.overview.cpu_cores.is_empty() {
            self.loc.tr(
                "devices.ov.sub",
                "Live PCI, USB, ACPI, and modular .artdrv telemetry",
            )
        } else {
            self.overview.cpu_cores.clone()
        };
        let max_tw = (btn_ref.x - icon_box.right() - 22).max(80);
        canvas.draw_text_px(
            icon_box.right() + 12,
            banner.y + 16,
            &hero_title,
            theme.text_primary,
            15,
            max_tw,
        );
        canvas.draw_text_px(
            icon_box.right() + 12,
            banner.y + 40,
            &hero_sub,
            theme.text_muted,
            12,
            max_tw,
        );

        let ref_lbl = self.loc.tr("common.refresh", "Refresh");
        let exp_lbl = self.loc.tr("devices.copy_report", "Copy Report");
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::OV_BTN_REFRESH,
            btn_ref,
            &ref_lbl,
            ButtonVariant::Standard,
            1,
        );
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::OV_BTN_EXPORT,
            btn_exp,
            &exp_lbl,
            ButtonVariant::Primary,
            1,
        );

        // 12 Individual Category Summary Cards (scrollable 2x6 grid)
        let net_badge = if self.overview.net_online {
            "ONLINE"
        } else {
            "IDLE"
        };
        let bt_badge = if self.overview.bt_ready {
            "READY"
        } else {
            "BT"
        };
        let cam_badge = if self.overview.camera_ready {
            "READY"
        } else {
            "IDLE"
        };

        let specs = [
            (
                IconId::Cpu,
                Color::rgb(59, 130, 246),
                self.loc.tr("devices.tab.cpu", "Processor"),
                String::from("SMP"),
                if self.overview.cpu_cores.is_empty() {
                    self.loc.tr("devices.ov.cpu_fallback", "x86_64 Processor")
                } else {
                    self.overview.cpu_cores.clone()
                },
            ),
            (
                IconId::Battery,
                Color::rgb(34, 197, 94),
                self.loc.tr("devices.tab.power", "Power"),
                String::from("ACPI"),
                if self.overview.battery_summary.is_empty() {
                    self.loc
                        .tr("devices.ov.power_fallback", "ACPI Power Management Active")
                } else {
                    self.overview.battery_summary.clone()
                },
            ),
            (
                IconId::Network,
                Color::rgb(16, 185, 129),
                self.loc.tr("devices.tab.network", "Network"),
                String::from(net_badge),
                if self.overview.net_summary.is_empty() {
                    self.loc
                        .tr("devices.ov.net_fallback", "No active Ethernet adapter")
                } else {
                    self.overview.net_summary.clone()
                },
            ),
            (
                IconId::Bluetooth,
                Color::rgb(56, 189, 248),
                self.loc.tr("devices.tab.bluetooth", "Bluetooth"),
                String::from(bt_badge),
                if self.overview.bt_summary.is_empty() {
                    self.loc
                        .tr("devices.ov.bt_fallback", "Bluetooth HCI subsystem")
                } else {
                    self.overview.bt_summary.clone()
                },
            ),
            (
                IconId::Audio,
                Color::rgb(139, 92, 246),
                self.loc.tr("devices.tab.audio", "Audio"),
                String::from("AUDIO"),
                if self.overview.audio_summary.is_empty() {
                    self.loc
                        .tr("devices.ov.audio_fallback", "Audio subsystem ready")
                } else {
                    self.overview.audio_summary.clone()
                },
            ),
            (
                IconId::Display,
                Color::rgb(245, 158, 11),
                self.loc.tr("devices.tab.display", "Display"),
                String::from("GOP"),
                if self.overview.display_summary.is_empty() {
                    self.loc
                        .tr("devices.ov.disp_fallback", "UEFI GOP Framebuffer")
                } else {
                    self.overview.display_summary.clone()
                },
            ),
            (
                IconId::Gpu,
                Color::rgb(249, 115, 22),
                self.loc.tr("devices.tab.gpu", "GPU"),
                format!("{} GPU", self.overview.gpu_count.max(1)),
                if self.overview.gpu_summary.is_empty() {
                    self.loc
                        .tr("devices.ov.gpu_fallback", "Graphics adapter active")
                } else {
                    self.overview.gpu_summary.clone()
                },
            ),
            (
                IconId::Camera,
                Color::rgb(239, 68, 68),
                self.loc.tr("devices.tab.camera", "Camera"),
                String::from(cam_badge),
                if self.overview.camera_summary.is_empty() {
                    if self.overview.camera_ready {
                        self.loc.tr("devices.ov.cam_ready", "Camera: Ready")
                    } else {
                        self.loc.tr("devices.ov.cam_standby", "Camera: Standby")
                    }
                } else {
                    self.overview.camera_summary.clone()
                },
            ),
            (
                IconId::Disk,
                Color::rgb(6, 182, 212),
                self.loc.tr("devices.tab.storage", "Storage"),
                format!("{}", self.overview.storage_count),
                if self.overview.storage_summary.is_empty() {
                    self.loc
                        .tr("devices.ov.storage_fallback", "AHCI / NVMe block devices")
                } else {
                    self.overview.storage_summary.clone()
                },
            ),
            (
                IconId::Usb,
                Color::rgb(99, 102, 241),
                self.loc.tr("devices.tab.usb", "USB & Input"),
                format!("{} USB", self.overview.usb_count),
                if self.overview.usb_summary.is_empty() {
                    self.loc
                        .tr("devices.ov.usb_fallback", "xHCI USB controllers & HID")
                } else {
                    self.overview.usb_summary.clone()
                },
            ),
            (
                IconId::Layers,
                Color::rgb(168, 85, 247),
                self.loc.tr("devices.tab.pci", "PCI Bus"),
                format!("{} PCI", self.overview.pci_count),
                self.loc
                    .tr("devices.ov.pci_hint", "Enumerated PCI Express & legacy bus tree"),
            ),
            (
                IconId::Package,
                Color::rgb(236, 72, 153),
                self.loc.tr("devices.tab.drivers", "Drivers"),
                format!(
                    "{}/{}",
                    self.overview.drivers_running, self.overview.drivers_total
                ),
                self.loc.tr(
                    "devices.ov.drv_sub",
                    "Ring 3 modular .artdrv hardware drivers",
                ),
            ),
        ];

        canvas.set_clip(Some(ov_vp));
        for (idx, (ic, tint, title, badge, line1)) in specs.iter().enumerate() {
            let r = cards[idx];
            if r.bottom() < ov_vp.y || r.y > ov_vp.bottom() {
                continue;
            }
            let wid = id::overview_card(idx);
            let hov = self.ui.is_hovered(wid);
            draw_card(canvas, theme, r, 12);
            if hov {
                canvas.stroke_rounded_rect(r, 12, theme.accent.with_alpha(175));
            }

            let ib = Rect::new(r.x + 12, r.y + 12, 34, 34);
            canvas.fill_rounded_rect(ib, 9, tint.with_alpha(44));
            draw_icon(canvas, theme, *ic, ib.x + 8, ib.y + 8, 18, 255);

            let bw = (Canvas::measure_text_px(badge, 11) + 16).clamp(44, 78);
            let br = Rect::new(r.right() - bw - 12, r.y + 14, bw, 22);
            let (bbg, bfg) = badge_colors(theme, badge, None);
            canvas.fill_rounded_rect(br, 7, bbg);
            canvas.draw_text_centered(br, badge, bfg, 1);

            canvas.draw_text_px(
                ib.right() + 10,
                r.y + 18,
                title,
                theme.text_primary,
                14,
                (br.x - ib.right() - 16).max(40),
            );
            canvas.draw_text_px(
                r.x + 14,
                r.y + 54,
                line1,
                theme.text_primary.mix(theme.text_muted, 34),
                12,
                (r.w - 28).max(60),
            );
        }
        canvas.set_clip(None);
        self.overview_scroll.draw_scrollbar(canvas, theme, ov_sb);
    }

    fn draw_inspector(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let insp = self.tree.rectOf(id::INSPECTOR);
        draw_card(canvas, theme, insp, 12);

        if let Some(ent) = self.selected.and_then(|i| self.entries.get(i)) {
            let icon_box = Rect::new(insp.x + 12, insp.y + 12, 36, 36);
            canvas.fill_rounded_rect(icon_box, 9, theme.accent.with_alpha(38));
            draw_icon(
                canvas,
                theme,
                ent.icon,
                icon_box.x + 8,
                icon_box.y + 8,
                20,
                255,
            );

            let bw = (Canvas::measure_text_px(&ent.badge, 11) + 16).clamp(52, 86);
            let br = Rect::new(insp.right() - bw - 12, insp.y + 14, bw, 22);
            let (bbg, bfg) = badge_colors(theme, &ent.badge, ent.running);
            canvas.fill_rounded_rect(br, 7, bbg);
            canvas.draw_text_centered(br, &ent.badge, bfg, 1);

            let tx = icon_box.right() + 10;
            let tw = (br.x - tx - 8).max(40);
            canvas.draw_text_px(tx, insp.y + 14, &ent.title, theme.text_primary, 14, tw);
            canvas.draw_text_px(
                tx,
                insp.y + 34,
                &ent.subtitle,
                theme.text_muted,
                11,
                (insp.right() - tx - 12).max(40),
            );
            draw_divider(canvas, theme, insp.x + 12, insp.y + 56, insp.w - 24);

            // Scrollable parsed properties list
            let vp = self.inspector_props_viewport();
            let row_h = 26;
            let raw_block_h = if self.prefs.show_raw_line { 48 } else { 0 };
            let total_h = 6 + (ent.props.len() as i32) * (row_h + 4) + raw_block_h + 8;
            self.inspector_scroll.set_bounds(total_h, vp.h);

            let sb_track = Rect::new(vp.right() - 7, vp.y + 4, 5, (vp.h - 8).max(16));
            let content_w = (vp.w - 24).max(100);

            canvas.set_clip(Some(vp));
            let mut py = vp.y + 6 - self.inspector_scroll.offset;
            for (idx, (k, v)) in ent.props.iter().enumerate() {
                let row = Rect::new(vp.x + 10, py, content_w, row_h);
                if row.bottom() >= vp.y && row.y <= vp.bottom() {
                    if idx % 2 == 0 {
                        canvas.fill_rounded_rect(
                            row,
                            6,
                            if theme.is_light {
                                Color::rgba(0, 0, 0, 7)
                            } else {
                                Color::rgba(255, 255, 255, 10)
                            },
                        );
                    }
                    let kw = (content_w * 36 / 100).clamp(64, 108);
                    canvas.draw_text_px(row.x + 8, row.y + 6, k, theme.text_muted, 11, kw - 6);
                    canvas.draw_text_px(
                        row.x + kw + 4,
                        row.y + 6,
                        v,
                        theme.text_primary,
                        12,
                        (row.w - kw - 12).max(40),
                    );
                }
                py += row_h + 4;
            }

            if self.prefs.show_raw_line {
                let raw_r = Rect::new(vp.x + 10, py + 4, content_w, 40);
                if raw_r.bottom() >= vp.y && raw_r.y <= vp.bottom() {
                    canvas.fill_rounded_rect(
                        raw_r,
                        8,
                        if theme.is_light {
                            Color::rgba(0, 0, 0, 9)
                        } else {
                            theme.bg.with_alpha(150)
                        },
                    );
                    let raw_lbl = self.loc.tr("devices.insp.raw", "Raw Telemetry");
                    canvas.draw_text_px(
                        raw_r.x + 8,
                        raw_r.y + 5,
                        &raw_lbl,
                        theme.text_muted,
                        10,
                        raw_r.w - 16,
                    );
                    canvas.draw_text_px(
                        raw_r.x + 8,
                        raw_r.y + 20,
                        &ent.raw,
                        theme.text_primary,
                        11,
                        raw_r.w - 16,
                    );
                }
            }
            canvas.set_clip(None);
            self.inspector_scroll.draw_scrollbar(canvas, theme, sb_track);
        } else {
            let hint = self.loc.tr(
                "devices.select_hint",
                "Select any hardware entry to inspect details",
            );
            draw_label(
                canvas,
                theme,
                Rect::new(insp.x + 14, insp.y + 24, insp.w - 28, 36),
                &hint,
                TextTone::Muted,
                TextAlign::Center,
            );
        }

        // Bottom contextual actions inside inspector
        draw_divider(canvas, theme, insp.x + 12, insp.bottom() - 150, insp.w - 24);
        let det_lbl = self.loc.tr("devices.insp.open_detail", "Details & Settings");
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_OPEN_DETAIL,
            self.tree.rectOf(id::BTN_OPEN_DETAIL),
            &det_lbl,
            ButtonVariant::Primary,
            1,
        );

        let copy_one = self.loc.tr("devices.insp.copy", "Copy Entry");
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_INSP_COPY,
            self.tree.rectOf(id::BTN_INSP_COPY),
            &copy_one,
            ButtonVariant::Subtle,
            1,
        );

        let rects = self.action_rects();
        let labels = self.action_labels();
        for (i, wid) in [id::BTN_ACT_1, id::BTN_ACT_2, id::BTN_ACT_3]
            .iter()
            .enumerate()
        {
            let var = if self.section == DeviceSection::Drivers && i == 1 {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Standard
            };
            draw_button(canvas, theme, &self.ui, *wid, rects[i], &labels[i], var, 1);
        }
    }

    fn draw_master_detail(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let (_, r_filter, r_copy) = self.toolbar_rects();
        let f_hov = r_filter.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.filter
            .draw_styled(canvas, theme, r_filter, self.filter.focused, f_hov, true);

        let copy_lbl = self.loc.tr("devices.copy_report", "Copy Report");
        draw_button(
            canvas,
            theme,
            &self.ui,
            id::BTN_COPY,
            r_copy,
            &copy_lbl,
            ButtonVariant::Standard,
            1,
        );

        let lr = self.tree.rectOf(id::DEVICE_LIST);
        self.list.draw(canvas, theme, lr, true);

        self.draw_inspector(canvas, theme);
    }

    pub(crate) fn render_main(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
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
                &self.sel_startup,
                &self.num_refresh_secs,
                &mut self.settings_scroll,
                &self.loc,
            );
            return;
        }

        if self.detail_open {
            if let Some(idx) = self.detail_entry_idx {
                if let Some(ent) = self.entries.get(idx) {
                    let area = self.detail_area();
                    detail_view::render_detail(
                        canvas,
                        theme,
                        &self.ui,
                        area,
                        ent,
                        &self.detail_state,
                        &self.prefs,
                        &self.detail_feedback,
                        &mut self.detail_scroll,
                        &self.num_audio_vol,
                        &self.num_mic_vol,
                        &self.num_brightness,
                        &self.sel_disp_res,
                        &self.sel_kbd,
                        &self.loc,
                    );
                    return;
                }
            }
            self.detail_open = false;
        }

        self.draw_sidebar(canvas, theme);

        if self.section == DeviceSection::Overview {
            self.draw_overview(canvas, theme);
        } else {
            self.draw_master_detail(canvas, theme);
        }

        // Slim Footer inside CONTENT column
        let c = self.tree.rectOf(id::CONTENT);
        draw_divider(canvas, theme, c.x, c.bottom() - 21, c.w);
        let items_lbl = self.loc.tr("common.items", "items");
        let count = if self.section == DeviceSection::Overview {
            self.overview.total_entries
        } else {
            self.visible_indices.len()
        };
        let foot = if self.prefs.auto_refresh {
            format!(
                "{}  ({} {})  ·  Auto {}s",
                self.status, count, items_lbl, self.prefs.refresh_secs
            )
        } else {
            format!("{}  ({} {})", self.status, count, items_lbl)
        };
        draw_label(
            canvas,
            theme,
            Rect::new(c.x + 2, c.bottom() - 18, c.w - 4, 18),
            &foot,
            TextTone::Muted,
            TextAlign::Left,
        );

        self.ctx_menu.draw(canvas, theme);
    }
}
