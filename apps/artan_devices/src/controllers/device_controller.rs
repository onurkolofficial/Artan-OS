use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{clipboard_set, cursor_kind, exec_shell, notify, notify_tone, spawn_app};
use libartan_ui::{
    ArtanWindow, IconId, ListAction, ListItem, MenuEntry, PointerEvent, Rect,
};

use crate::app::DevicesWindow;
use crate::data::hw_store::{
    build_full_report, build_overview, load_section_lines, parse_properties, probe_detail_state,
};
use crate::id;
use crate::models::device_model::*;
use crate::views::detail_view::{self, DetailAction};
use crate::views::settings_view;

impl DevicesWindow {
    pub(crate) fn toolbar_rects(&self) -> (Rect, Rect, Rect) {
        (
            self.tree.rectOf(id::TOOLBAR),
            self.tree.rectOf(id::SEARCH_INPUT),
            self.tree.rectOf(id::BTN_COPY),
        )
    }

    pub(crate) fn action_rects(&self) -> [Rect; 3] {
        [
            self.tree.rectOf(id::BTN_ACT_1),
            self.tree.rectOf(id::BTN_ACT_2),
            self.tree.rectOf(id::BTN_ACT_3),
        ]
    }

    pub(crate) fn set_section(&mut self, sec: DeviceSection) {
        if self.section != sec {
            self.section = sec;
            self.router.push(sec);
            self.selected = None;
            self.inspector_scroll.offset = 0;
            self.overview_scroll.offset = 0;
            self.filter.focused = false;
            self.detail_open = false;
            self.detail_entry_idx = None;
            self.reload_section();
        }
    }

    pub(crate) fn save_prefs(&mut self) {
        self.prefs.save(&mut self.settings_store);
        self.list.row_height = if self.prefs.compact_rows { 36 } else { 46 };
        self.sync_list();
    }

    pub(crate) fn toggle_settings(&mut self) {
        if self.settings_open {
            if settings_view::commit_numbers(&mut self.prefs, &mut self.num_refresh_secs) {
                self.save_prefs();
            }
            self.sel_startup.open = false;
            self.settings_open = false;
        } else {
            self.sel_startup.selected = self.prefs.startup_section_idx;
            self.sel_startup.open = false;
            self.num_refresh_secs.set_value(self.prefs.refresh_secs);
            self.num_refresh_secs.focused = false;
            self.settings_scroll.offset = 0;
            self.ctx_menu.close();
            detail_view::close_popups(&mut self.sel_disp_res, &mut self.sel_kbd);
            self.settings_open = true;
        }
    }

    pub(crate) fn open_detail(&mut self, entry_idx: usize) {
        if entry_idx >= self.entries.len() {
            return;
        }
        self.selected = Some(entry_idx);
        self.detail_entry_idx = Some(entry_idx);
        self.detail_open = true;
        self.detail_scroll.offset = 0;
        self.detail_feedback.clear();
        self.ctx_menu.close();
        self.filter.focused = false;
        self.refresh_detail_state();
    }

    pub(crate) fn close_detail(&mut self) {
        detail_view::close_popups(&mut self.sel_disp_res, &mut self.sel_kbd);
        self.num_audio_vol.focused = false;
        self.num_mic_vol.focused = false;
        self.num_brightness.focused = false;
        self.detail_open = false;
    }

    pub(crate) fn refresh_detail_state(&mut self) {
        let Some(kind) = self
            .detail_entry_idx
            .and_then(|i| self.entries.get(i))
            .map(|e| e.kind)
        else {
            return;
        };
        self.detail_state = probe_detail_state(kind);
        self.num_audio_vol.set_value(self.detail_state.audio_vol);
        self.num_mic_vol.set_value(self.detail_state.mic_vol);
        self.num_brightness
            .set_value(self.detail_state.disp_brightness);
        self.sel_disp_res.selected = self.detail_state.disp_mode_idx;
        self.sel_kbd.selected = self.detail_state.kbd_idx;
        detail_view::close_popups(&mut self.sel_disp_res, &mut self.sel_kbd);
    }

    pub(crate) fn apply_detail_action(&mut self, action: DetailAction) {
        match action {
            DetailAction::None => {}
            DetailAction::Close => self.close_detail(),
            DetailAction::Refresh => {
                let prev_title = self
                    .detail_entry_idx
                    .and_then(|i| self.entries.get(i))
                    .map(|e| e.title.clone());
                self.reload_all();
                if let Some(t) = prev_title {
                    if let Some(new_idx) = self.entries.iter().position(|e| e.title == t) {
                        self.detail_entry_idx = Some(new_idx);
                        self.selected = Some(new_idx);
                    }
                }
                self.refresh_detail_state();
                self.detail_feedback = self
                    .loc
                    .tr("devices.synced", "Hardware inventory synchronized");
            }
            DetailAction::CopyEntry => {
                self.copy_report(true);
                self.detail_feedback = self.status.clone();
            }
            DetailAction::ExecShell(cmd) => {
                let prev_title = self
                    .detail_entry_idx
                    .and_then(|i| self.entries.get(i))
                    .map(|e| e.title.clone());
                let out = exec_shell(&cmd);
                let line = out
                    .lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .unwrap_or("Command applied");
                self.detail_feedback = String::from(line);
                self.status = String::from(line);
                self.reload_all();
                if let Some(t) = prev_title {
                    if let Some(new_idx) = self.entries.iter().position(|e| e.title == t) {
                        self.detail_entry_idx = Some(new_idx);
                        self.selected = Some(new_idx);
                    }
                }
                self.refresh_detail_state();
            }
            DetailAction::SpawnCamera => {
                if spawn_app("/System/Apps/camera.artapp", "").is_some() {
                    let msg = self
                        .loc
                        .tr("devices.det.cam_launched", "Launched Camera Studio");
                    self.detail_feedback = msg.clone();
                    self.status = msg;
                } else {
                    let msg = self.loc.tr(
                        "devices.det.cam_launch_fail",
                        "Unable to launch Camera Studio",
                    );
                    self.detail_feedback = msg.clone();
                    self.status = msg;
                }
            }
        }
    }

    pub(crate) fn classify_line(
        sec: DeviceSection,
        line: &str,
    ) -> (IconId, HardwareKind, &'static str, bool) {
        let low = line.to_ascii_lowercase();
        if sec == DeviceSection::Drivers {
            let ic = if low.contains("net") || low.contains("e1000") || low.contains("wifi") {
                IconId::Network
            } else if low.contains("audio") || low.contains("hda") {
                IconId::Audio
            } else if low.contains("usb") || low.contains("hid") {
                IconId::Usb
            } else if low.contains("ahci") || low.contains("nvme") || low.contains("disk") {
                IconId::Disk
            } else if low.contains("gpu") || low.contains("disp") {
                IconId::Gpu
            } else {
                IconId::Package
            };
            return (ic, HardwareKind::Driver, "DRV", true);
        }
        if low.contains("bluetooth") || low.contains("hci") {
            (IconId::Bluetooth, HardwareKind::Bluetooth, "BT", true)
        } else if low.contains("wi-fi") || low.contains("wifi") {
            (IconId::Wifi, HardwareKind::Network, "WI-FI", true)
        } else if low.contains("ethernet")
            || low.contains("net")
            || low.contains("e1000")
            || low.contains("virtio-net")
            || low.contains("ipv4")
            || low.starts_with("mac:")
        {
            (IconId::Network, HardwareKind::Network, "NET", true)
        } else if low.contains("microphone") || low.contains("mic") {
            (IconId::Mic, HardwareKind::Audio, "MIC", true)
        } else if low.contains("audio")
            || low.contains("hda")
            || low.contains("ac'97")
            || low.contains("codec")
        {
            (IconId::Audio, HardwareKind::Audio, "AUDIO", true)
        } else if low.contains("camera") || low.contains("uvc") {
            (IconId::Camera, HardwareKind::Camera, "CAM", true)
        } else if low.contains("battery")
            || low.contains("power")
            || low.contains("acpi")
            || low.contains("thermal")
        {
            (IconId::Battery, HardwareKind::Power, "POWER", true)
        } else if low.contains("gpu") || low.contains("vga") || low.contains("3d ") {
            (IconId::Gpu, HardwareKind::Gpu, "GPU", true)
        } else if low.contains("display")
            || low.contains("monitor")
            || low.contains("gop")
            || low.contains("framebuffer")
        {
            (IconId::Display, HardwareKind::Display, "DISPLAY", true)
        } else if low.contains("keyboard") || low.contains("mouse") || low.contains("input:") {
            (IconId::Keyboard, HardwareKind::Input, "INPUT", true)
        } else if low.contains("usb") || low.contains("xhci") || low.contains("hid") {
            (IconId::Usb, HardwareKind::Usb, "USB", false)
        } else if low.contains("ahci")
            || low.contains("nvme")
            || low.contains("sata")
            || low.contains("ata")
            || low.contains("disk")
            || low.contains("storage")
        {
            (IconId::Disk, HardwareKind::Storage, "STORAGE", true)
        } else if low.contains("cpu")
            || low.contains("smp")
            || low.contains("apic")
            || low.contains("hpet")
            || low.contains("core")
            || low.starts_with("features:")
        {
            (IconId::Cpu, HardwareKind::Cpu, "CPU", true)
        } else {
            let (ic, kind, tag) = match sec {
                DeviceSection::Cpu => (IconId::Cpu, HardwareKind::Cpu, "CPU"),
                DeviceSection::Power => (IconId::Battery, HardwareKind::Power, "POWER"),
                DeviceSection::Network => (IconId::Network, HardwareKind::Network, "NET"),
                DeviceSection::Bluetooth => (IconId::Bluetooth, HardwareKind::Bluetooth, "BT"),
                DeviceSection::Audio => (IconId::Audio, HardwareKind::Audio, "AUDIO"),
                DeviceSection::Display => (IconId::Display, HardwareKind::Display, "DISPLAY"),
                DeviceSection::Gpu => (IconId::Gpu, HardwareKind::Gpu, "GPU"),
                DeviceSection::Camera => (IconId::Camera, HardwareKind::Camera, "CAM"),
                DeviceSection::Storage => (IconId::Disk, HardwareKind::Storage, "STORAGE"),
                DeviceSection::Usb => (IconId::Usb, HardwareKind::Usb, "USB"),
                DeviceSection::Pci => (IconId::Layers, HardwareKind::Pci, "PCI"),
                DeviceSection::Drivers => (IconId::Package, HardwareKind::Driver, "DRV"),
                DeviceSection::Overview => (IconId::DeviceManager, HardwareKind::Pci, "HW"),
            };
            (ic, kind, tag, false)
        }
    }

    pub(crate) fn parse_entry(sec: DeviceSection, raw: &str) -> DeviceEntry {
        let trimmed = raw.trim();
        let (icon, kind, default_badge, accented) = Self::classify_line(sec, trimmed);
        let (title, subtitle) = if let Some((k, v)) = trimmed.split_once(':') {
            let kt = k.trim();
            let vt = v.trim();
            if !kt.is_empty() && !vt.is_empty() {
                (String::from(kt), String::from(vt))
            } else {
                (String::from(trimmed), String::from("Hardware telemetry"))
            }
        } else if let Some((k, v)) = trimmed.split_once('|') {
            (String::from(k.trim()), String::from(v.trim()))
        } else {
            (String::from(trimmed), String::from("Enumerated device"))
        };

        let badge = if trimmed.contains("ONLINE")
            || trimmed.contains("Active")
            || trimmed.contains("Link=UP")
            || trimmed.contains("link=true")
        {
            String::from("ONLINE")
        } else if trimmed.contains("Link=DOWN") {
            String::from("DOWN")
        } else if trimmed.contains("Ready=Yes") {
            String::from("READY")
        } else if trimmed.contains("DMA=Ready") || trimmed.contains("DMA=true") {
            String::from("DMA")
        } else if let Some(b0) = trimmed.find('[') {
            if let Some(b1) = trimmed[b0 + 1..].find(']') {
                let inner = &trimmed[b0 + 1..b0 + 1 + b1];
                if inner.len() <= 12 {
                    String::from(inner)
                } else {
                    String::from(default_badge)
                }
            } else {
                String::from(default_badge)
            }
        } else {
            String::from(default_badge)
        };

        let props = parse_properties(trimmed);

        DeviceEntry {
            title,
            subtitle,
            badge,
            raw: String::from(trimmed),
            service_id: None,
            running: None,
            icon,
            kind,
            accented,
            props,
        }
    }

    pub(crate) fn parse_driver_line(raw: &str) -> Option<DeviceEntry> {
        let trimmed = raw.trim();
        let (tag_part, rest) = trimmed.split_once(']')?;
        let tag = tag_part.trim_start_matches('[').trim();
        let mut toks = rest.split_whitespace();
        let id = toks.next()?;
        if id == "artan.desktop" || id == "artan.shell" {
            return None;
        }
        let state = toks.next().unwrap_or("Stopped");
        let pid_tok = toks.next().unwrap_or("-");
        let detail: Vec<&str> = toks.collect();
        let desc = if detail.is_empty() {
            format!("[{}] {}", tag, pid_tok)
        } else {
            format!("[{}] {} — {}", tag, pid_tok, detail.join(" "))
        };
        let (icon, _, _, _) = Self::classify_line(DeviceSection::Drivers, trimmed);
        let running = state.eq_ignore_ascii_case("Running");

        let mut props = Vec::new();
        props.push((String::from("Driver ID"), String::from(id)));
        props.push((String::from("State"), String::from(state)));
        props.push((String::from("Protection"), String::from(tag)));
        props.push((String::from("PID"), String::from(pid_tok)));
        if !detail.is_empty() {
            props.push((String::from("Details"), detail.join(" ")));
        }

        Some(DeviceEntry {
            title: String::from(id),
            subtitle: desc,
            badge: String::from(state),
            raw: String::from(trimmed),
            service_id: Some(String::from(id)),
            running: Some(running),
            icon,
            kind: HardwareKind::Driver,
            accented: running,
            props,
        })
    }

    pub(crate) fn reload_all(&mut self) {
        self.overview = build_overview();
        self.reload_section();
    }

    pub(crate) fn reload_section(&mut self) {
        match self.section {
            DeviceSection::Overview => {
                self.raw_lines.clear();
                self.entries.clear();
                self.visible_indices.clear();
                self.selected = None;
            }
            DeviceSection::Drivers => {
                self.raw_lines = load_section_lines(DeviceSection::Drivers);
                self.entries = self
                    .raw_lines
                    .iter()
                    .filter_map(|l| Self::parse_driver_line(l))
                    .collect();
                self.sync_list();
            }
            other => {
                self.raw_lines = load_section_lines(other);
                self.entries = self
                    .raw_lines
                    .iter()
                    .map(|l| Self::parse_entry(other, l))
                    .collect();
                self.sync_list();
            }
        }
    }

    pub(crate) fn sync_list(&mut self) {
        let q = self.filter.text.trim().to_ascii_lowercase();
        self.visible_indices.clear();
        let mut items = Vec::new();
        for (i, e) in self.entries.iter().enumerate() {
            if !q.is_empty() && !e.raw.to_ascii_lowercase().contains(&q) {
                continue;
            }
            self.visible_indices.push(i);
            let badge = if self.prefs.show_badges {
                e.badge.clone()
            } else {
                String::new()
            };
            let mut item = ListItem::new(e.title.clone(), badge)
                .with_subtitle(e.subtitle.clone())
                .with_icon(e.icon);
            if e.accented {
                item = item.accented();
            }
            items.push(item);
        }
        self.list.set_items(items);
        self.selected = self
            .selected
            .filter(|&sel| self.visible_indices.contains(&sel))
            .or_else(|| self.visible_indices.first().copied());
        self.list.selected = self
            .selected
            .and_then(|sel| self.visible_indices.iter().position(|&idx| idx == sel));
    }

    pub(crate) fn run_action(&mut self, cmd: &str) {
        let out = exec_shell(cmd);
        self.status = out
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("Command applied")
            .into();
        self.reload_all();
    }

    pub(crate) fn copy_report(&mut self, only_selected: bool) {
        let (text, line_count) = if only_selected {
            let t = self
                .selected
                .and_then(|i| self.entries.get(i))
                .map(|e| e.raw.clone())
                .unwrap_or_default();
            (t, 1usize)
        } else if self.section == DeviceSection::Overview || self.prefs.export_all_categories {
            let full = build_full_report();
            let lines = full.lines().count();
            (full, lines)
        } else {
            let mut report = String::new();
            for l in &self.raw_lines {
                report.push_str(l);
                report.push('\n');
            }
            (report, self.raw_lines.len())
        };
        if !text.is_empty() {
            let _ = clipboard_set(&text);
            self.status = if only_selected {
                self.loc.tr(
                    "devices.copied_one",
                    "Copied selected hardware line to clipboard",
                )
            } else {
                let n = format!("{}", line_count);
                self.loc.tr_fmt(
                    "devices.copied_all",
                    "Copied {n} hardware lines to clipboard",
                    &[("n", &n)],
                )
            };
            if self.prefs.notify_on_copy {
                let _ = notify(
                    &self.loc.tr("devices.title", "Hardware Manager"),
                    &self.status,
                    notify_tone::INFO,
                );
            }
        }
    }

    pub(crate) fn action_labels(&self) -> [String; 3] {
        match self.section {
            DeviceSection::Cpu => [
                self.loc.tr("devices.act.smp_ping", "SMP Ping"),
                self.loc.tr("devices.det.btn_acpi", "ACPI Status"),
                self.loc.tr("devices.det.btn_thermal", "Thermal Info"),
            ],
            DeviceSection::Power => [
                self.loc.tr("devices.act.perf", "Performance"),
                self.loc.tr("devices.act.balanced", "Balanced"),
                self.loc.tr("devices.det.prof_saver", "Power Saver"),
            ],
            DeviceSection::Network => [
                self.loc.tr("devices.act.dhcp", "Renew DHCP"),
                self.loc.tr("devices.act.ping_gw", "Ping Gateway"),
                self.loc.tr("devices.act.wifi_on", "Wi-Fi On"),
            ],
            DeviceSection::Bluetooth => [
                self.loc.tr("devices.act.bt_on", "BT On"),
                self.loc.tr("devices.det.bt_discover", "Discoverable"),
                self.loc.tr("devices.det.bt_list", "List Devices"),
            ],
            DeviceSection::Audio => [
                self.loc.tr("devices.act.chime", "Audio Chime"),
                self.loc.tr("devices.act.mute", "Mute Toggle"),
                self.loc.tr("devices.act.out_auto", "Auto Output"),
            ],
            DeviceSection::Display => [
                self.loc.tr("devices.act.auto_disp", "Auto Detect"),
                self.loc.tr("devices.act.night_light", "Night Light"),
                String::from("1600x900"),
            ],
            DeviceSection::Gpu => [
                self.loc.tr("devices.act.lspci", "Refresh PCI"),
                self.loc.tr("devices.act.auto_disp", "Auto Detect"),
                String::from("1600x900"),
            ],
            DeviceSection::Camera => [
                self.loc.tr("devices.det.open_camera", "Open Camera"),
                self.loc.tr("devices.det.cam_probe", "Probe Camera"),
                self.loc.tr("devices.act.lspci", "Refresh PCI"),
            ],
            DeviceSection::Storage => [
                self.loc.tr("devices.act.sync", "Flush Disks"),
                self.loc.tr("devices.act.lspci", "Refresh PCI"),
                self.loc.tr("devices.det.eject", "Eject Media"),
            ],
            DeviceSection::Usb => [
                self.loc.tr("devices.act.usb", "List USB"),
                String::from("TR-Q"),
                String::from("US"),
            ],
            DeviceSection::Pci => [
                self.loc.tr("devices.act.lspci", "Refresh PCI"),
                self.loc.tr("devices.act.sync", "Flush Disks"),
                self.loc.tr("devices.act.usb", "List USB"),
            ],
            DeviceSection::Drivers => [
                self.loc.tr("devices.drv.start", "Start Driver"),
                self.loc.tr("devices.drv.stop", "Stop Driver"),
                self.loc.tr("devices.drv.restart", "Restart Driver"),
            ],
            DeviceSection::Overview => [String::new(), String::new(), String::new()],
        }
    }

    pub(crate) fn run_section_action(&mut self, idx: usize) {
        if self.section == DeviceSection::Drivers {
            let Some(drv_id) = self
                .selected
                .and_then(|i| self.entries.get(i))
                .and_then(|e| e.service_id.clone())
            else {
                self.status = self
                    .loc
                    .tr("devices.drv.select", "Select a driver entry first");
                return;
            };
            let verb = match idx {
                0 => "start",
                1 => "stop",
                _ => "restart",
            };
            self.run_action(&format!("service {} {}", verb, drv_id));
            return;
        }
        if self.section == DeviceSection::Camera && idx == 0 {
            self.apply_detail_action(DetailAction::SpawnCamera);
            return;
        }
        let cmds = match self.section {
            DeviceSection::Cpu => ["smp ping", "acpi", "thermal"],
            DeviceSection::Power => ["battery performance", "battery balanced", "battery saver"],
            DeviceSection::Network => ["dhcp", "ping 10.0.2.2", "wifi on"],
            DeviceSection::Bluetooth => ["bt on", "bt discoverable", "bt list"],
            DeviceSection::Audio => ["audio chime", "audio mute", "audio output auto"],
            DeviceSection::Display => ["display auto", "display night", "display mode 1600x900"],
            DeviceSection::Gpu => ["lspci", "display auto", "display mode 1600x900"],
            DeviceSection::Camera => ["camera status", "camera status", "lspci"],
            DeviceSection::Storage => ["sync", "lspci", "eject"],
            DeviceSection::Usb => ["usb", "kbd trq", "kbd us"],
            DeviceSection::Pci => ["lspci", "sync", "usb"],
            _ => return,
        };
        self.run_action(cmds[idx.min(2)]);
    }

    pub(crate) fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(act) = picked {
                match act {
                    CTX_OPEN_DETAIL => {
                        if let Some(sel) = self.selected {
                            self.open_detail(sel);
                        }
                    }
                    CTX_COPY_LINE => self.copy_report(true),
                    CTX_COPY_ALL => self.copy_report(false),
                    CTX_REFRESH => {
                        self.reload_all();
                        self.status = self
                            .loc
                            .tr("devices.synced", "Hardware inventory synchronized");
                    }
                    CTX_DRV_START => self.run_section_action(0),
                    CTX_DRV_STOP => self.run_section_action(1),
                    CTX_DRV_RESTART => self.run_section_action(2),
                    _ => {}
                }
                let _ = self.ui.finish(ev);
                return true;
            }
            if consumed {
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        let ref_btn = self.header_refresh_btn();
        let set_btn = self.header_settings_btn();
        if self
            .csd
            .interact_header(win, &mut self.ui, ev, &[ref_btn, set_btn])
        {
            let _ = self.ui.finish(ev);
            win.setCursor(cursor_kind::ARROW);
            return true;
        }

        let mut acted = false;
        let mut over_ibeam = false;
        let (mx, my) = ev.coords();

        if self.ui.interact(id::HDR_BTN_REFRESH, ref_btn, ev) {
            if self.detail_open {
                self.apply_detail_action(DetailAction::Refresh);
            } else {
                self.reload_all();
                let n = format!("{}", self.overview.total_entries);
                self.status = self.loc.tr_fmt(
                    "devices.enumerated",
                    "Enumerated {n} hardware item(s)",
                    &[("n", &n)],
                );
            }
            acted = true;
        } else if self.ui.interact(id::HDR_BTN_SETTINGS, set_btn, ev) {
            self.toggle_settings();
            acted = true;
        } else if self.settings_open {
            let area = self.settings_area();
            let res = settings_view::handle_settings_pointer(
                area,
                &mut self.ui,
                &mut self.prefs,
                &mut self.settings_cat,
                &mut self.sel_startup,
                &mut self.num_refresh_secs,
                &mut self.settings_scroll,
                ev,
            );
            acted |= res.dirty;
            over_ibeam = res.over_ibeam;
            if res.prefs_changed {
                self.save_prefs();
            }
            if res.close_settings {
                self.settings_open = false;
            }
        } else if self.detail_open {
            if let Some(idx) = self.detail_entry_idx {
                if idx < self.entries.len() {
                    let area = self.detail_area();
                    let res = detail_view::handle_detail_pointer(
                        area,
                        &mut self.ui,
                        &self.entries[idx],
                        &mut self.detail_state,
                        &self.prefs,
                        &self.detail_feedback,
                        &mut self.detail_scroll,
                        &mut self.num_audio_vol,
                        &mut self.num_mic_vol,
                        &mut self.num_brightness,
                        &mut self.sel_disp_res,
                        &mut self.sel_kbd,
                        ev,
                    );
                    acted |= res.dirty;
                    over_ibeam = res.over_ibeam;
                    if !matches!(res.action, DetailAction::None) {
                        self.apply_detail_action(res.action);
                        acted = true;
                    }
                } else {
                    self.detail_open = false;
                }
            }
        } else {
            // Left Scrollable Sidebar navigation
            let side_vp = self.sidebar_viewport();
            let side_sb = self.sidebar_sb_track();
            self.sidebar_scroll
                .set_bounds(Self::sidebar_content_h(), side_vp.h);
            if self.sidebar_scroll.interact_scrollbar(side_sb, ev) {
                acted = true;
            }
            if side_vp.contains(mx, my) && !side_sb.contains(mx, my) {
                for i in 0..DeviceSection::COUNT {
                    let r = self.sidebar_item_rect(i);
                    if r.bottom() < side_vp.y || r.y > side_vp.bottom() {
                        continue;
                    }
                    if self.ui.interact(id::side_section(i), r, ev) {
                        self.set_section(DeviceSection::from_index(i));
                        acted = true;
                    }
                }
            }
            if self
                .ui
                .interact(id::SIDE_SETTINGS, self.sidebar_settings_rect(), ev)
            {
                self.toggle_settings();
                acted = true;
            }

            if self.section == DeviceSection::Overview {
                let (_banner, ov_ref, ov_exp, ov_vp, ov_sb, cards, content_h) =
                    self.overview_layout();
                self.overview_scroll.set_bounds(content_h, ov_vp.h);
                if self.overview_scroll.interact_scrollbar(ov_sb, ev) {
                    acted = true;
                }
                if self.ui.interact(id::OV_BTN_REFRESH, ov_ref, ev) {
                    self.reload_all();
                    let n = format!("{}", self.overview.total_entries);
                    self.status = self.loc.tr_fmt(
                        "devices.enumerated",
                        "Enumerated {n} hardware item(s)",
                        &[("n", &n)],
                    );
                    acted = true;
                }
                if self.ui.interact(id::OV_BTN_EXPORT, ov_exp, ev) {
                    self.copy_report(false);
                    acted = true;
                }
                if ov_vp.contains(mx, my) && !ov_sb.contains(mx, my) {
                    for (idx, r) in cards.iter().enumerate() {
                        if r.bottom() < ov_vp.y || r.y > ov_vp.bottom() {
                            continue;
                        }
                        if self.ui.interact(id::overview_card(idx), *r, ev) {
                            self.set_section(DeviceSection::from_index(idx + 1));
                            acted = true;
                        }
                    }
                }
            } else {
                let (tbar, r_filter, r_copy) = self.toolbar_rects();
                if r_filter.contains(mx, my) {
                    over_ibeam = true;
                }
                let (f_dirty, _) = self.filter.interact(r_filter, ev);
                if f_dirty {
                    self.sync_list();
                    acted = true;
                }
                if self.ui.interact(id::BTN_COPY, r_copy, ev) {
                    self.copy_report(false);
                    acted = true;
                }

                let lr = self.tree.rectOf(id::DEVICE_LIST);
                if let PointerEvent::Down { x, y, button: 2 } = ev {
                    if lr.contains(x, y) {
                        let l_det = self.loc.tr("devices.insp.open_detail", "Details & Settings");
                        let l_one = self.loc.tr("devices.ctx.copy_one", "Copy Selected Entry");
                        let l_all = self.loc.tr("devices.ctx.copy_all", "Copy Full Report");
                        let l_ref = self.loc.tr("devices.ctx.refresh", "Refresh Hardware");
                        let mut menu = vec![
                            MenuEntry::item(CTX_OPEN_DETAIL, &l_det).with_icon(IconId::Sliders),
                            MenuEntry::item(CTX_COPY_LINE, &l_one)
                                .with_icon(IconId::Copy)
                                .with_divider(),
                            MenuEntry::item(CTX_COPY_ALL, &l_all).with_icon(IconId::FileText),
                        ];
                        if self.section == DeviceSection::Drivers {
                            let l_st = self.loc.tr("devices.drv.start", "Start Driver");
                            let l_sp = self.loc.tr("devices.drv.stop", "Stop Driver");
                            let l_rs = self.loc.tr("devices.drv.restart", "Restart Driver");
                            menu.push(
                                MenuEntry::item(CTX_DRV_START, &l_st)
                                    .with_icon(IconId::Package)
                                    .with_divider(),
                            );
                            menu.push(MenuEntry::item(CTX_DRV_STOP, &l_sp).with_icon(IconId::Close));
                            menu.push(
                                MenuEntry::item(CTX_DRV_RESTART, &l_rs).with_icon(IconId::Refresh),
                            );
                        }
                        menu.push(
                            MenuEntry::item(CTX_REFRESH, &l_ref)
                                .with_icon(IconId::Refresh)
                                .with_divider(),
                        );
                        self.ctx_menu.show(x, y, self.width, self.height, menu);
                        let _ = self.ui.finish(ev);
                        return true;
                    }
                }

                match self.list.interact(lr, ev) {
                    ListAction::Selected(vis_idx) => {
                        if let Some(&orig) = self.visible_indices.get(vis_idx) {
                            if self.selected != Some(orig) {
                                self.selected = Some(orig);
                                self.inspector_scroll.offset = 0;
                            }
                        }
                        acted = true;
                    }
                    ListAction::Activated(vis_idx) => {
                        if let Some(&orig) = self.visible_indices.get(vis_idx) {
                            self.open_detail(orig);
                        }
                        acted = true;
                    }
                    ListAction::Redraw => acted = true,
                    _ => {}
                }

                // Inspector scrollbar + actions
                let vp = self.inspector_props_viewport();
                let sb_track = Rect::new(vp.right() - 7, vp.y + 4, 5, (vp.h - 8).max(16));
                if self.inspector_scroll.interact_scrollbar(sb_track, ev) {
                    acted = true;
                }

                if self.ui.interact(
                    id::BTN_OPEN_DETAIL,
                    self.tree.rectOf(id::BTN_OPEN_DETAIL),
                    ev,
                ) {
                    if let Some(sel) = self.selected {
                        self.open_detail(sel);
                    }
                    acted = true;
                }
                if self
                    .ui
                    .interact(id::BTN_INSP_COPY, self.tree.rectOf(id::BTN_INSP_COPY), ev)
                {
                    self.copy_report(true);
                    acted = true;
                }
                let rects = self.action_rects();
                for (i, wid) in [id::BTN_ACT_1, id::BTN_ACT_2, id::BTN_ACT_3]
                    .iter()
                    .enumerate()
                {
                    if self.ui.interact(*wid, rects[i], ev) {
                        self.run_section_action(i);
                        acted = true;
                    }
                }

                if !acted
                    && self
                        .drag
                        .interact(win, tbar, ev, &[r_filter, r_copy], true)
                {
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }
        }

        let over_hand =
            ref_btn.contains(mx, my) || set_btn.contains(mx, my) || self.ui.hovered.is_some();
        win.setCursor(if over_ibeam {
            cursor_kind::IBEAM
        } else if over_hand {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}
