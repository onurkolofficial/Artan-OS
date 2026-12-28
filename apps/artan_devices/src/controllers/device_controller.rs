use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{clipboard_set, cursor_kind, exec_shell, notify, notify_tone};
use libartan_ui::{
    ArtanWindow, CsdAction, IconId, ListAction, ListItem, MenuEntry, PointerEvent, Rect,
};

use crate::app::DevicesWindow;
use crate::data::hw_store::{query_category, query_services_raw};
use crate::id;
use crate::models::device_model::*;

impl DevicesWindow {
    pub(crate) fn toolbar_rects(&self) -> (Rect, Rect, Rect, Rect) {
        (
            self.tree.rectOf(id::TOOLBAR),
            self.tree.rectOf(id::SEARCH_INPUT),
            self.tree.rectOf(id::BTN_REFRESH),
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

    pub(crate) fn tab_labels(&self) -> [String; 5] {
        [
            self.loc.tr("devices.tab.cpu", "CPU & Power"),
            self.loc.tr("devices.tab.net", "Net & Audio"),
            self.loc.tr("devices.tab.display", "Display & GPU"),
            self.loc.tr("devices.tab.storage", "Storage & PCI"),
            self.loc.tr("devices.tab.drivers", "Drivers"),
        ]
    }

    pub(crate) fn classify_line(tab: usize, line: &str) -> (IconId, &'static str, bool) {
        let low = line.to_ascii_lowercase();
        if low.contains("bluetooth") || low.contains("hci") {
            (IconId::Bluetooth, "BT", true)
        } else if low.contains("wi-fi") || low.contains("wifi") {
            (IconId::Wifi, "WI-FI", true)
        } else if low.contains("ethernet") || low.contains("net") || low.contains("e1000") || low.contains("virtio") || low.contains("ipv4") {
            (IconId::Network, "NET", true)
        } else if low.contains("audio") || low.contains("hda") || low.contains("ac'97") || low.contains("codec") {
            (IconId::Audio, "AUDIO", true)
        } else if low.contains("battery") || low.contains("power") || low.contains("acpi") {
            (IconId::Battery, "POWER", true)
        } else if low.contains("display") || low.contains("monitor") || low.contains("gpu") || low.contains("gop") || low.contains("vga") {
            (IconId::Display, "VIDEO", true)
        } else if low.contains("usb") || low.contains("xhci") || low.contains("hid") || low.contains("mouse") || low.contains("keyboard") {
            (IconId::Usb, "USB/HID", false)
        } else if low.contains("ahci") || low.contains("nvme") || low.contains("sata") || low.contains("ata") || low.contains("disk") || low.contains("storage") {
            (IconId::Disk, "STORAGE", true)
        } else if low.contains("cpu") || low.contains("smp") || low.contains("apic") || low.contains("hpet") || low.contains("core") {
            (IconId::Cpu, "CPU", true)
        } else {
            let fallback_ic = match tab {
                0 => IconId::Cpu,
                1 => IconId::Network,
                2 => IconId::Display,
                _ => IconId::DeviceManager,
            };
            (fallback_ic, "PCI/HW", false)
        }
    }

    pub(crate) fn parse_entry(tab: usize, raw: &str) -> DeviceEntry {
        let trimmed = raw.trim();
        let (icon, default_badge, accented) = Self::classify_line(tab, trimmed);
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

        let badge = if trimmed.contains("ONLINE") || trimmed.contains("Active") || trimmed.contains("link=true") {
            String::from("ONLINE")
        } else if trimmed.contains("DMA=true") || trimmed.contains("DMA") {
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

        DeviceEntry {
            title,
            subtitle,
            badge,
            raw: String::from(trimmed),
            service_id: None,
            icon,
            accented,
        }
    }

    pub(crate) fn parse_driver_line(raw: &str) -> Option<DeviceEntry> {
        let trimmed = raw.trim();
        let (tag_part, rest) = trimmed.split_once(']')?;
        let tag = tag_part.trim_start_matches('[').trim();
        let mut toks = rest.split_whitespace();
        let id = toks.next()?;
        // Show .artdrv drivers (skip desktop/panel shell services which live in System Monitor)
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
        let (icon, _, _) = Self::classify_line(4, trimmed);
        let running = state.eq_ignore_ascii_case("Running");
        Some(DeviceEntry {
            title: String::from(id),
            subtitle: desc,
            badge: String::from(state),
            raw: String::from(trimmed),
            service_id: Some(String::from(id)),
            icon,
            accented: running,
        })
    }

    pub(crate) fn reload(&mut self) {
        if self.tab == 4 {
            let raw = query_services_raw();
            self.raw_lines = raw
                .lines()
                .map(|l| String::from(l.trim()))
                .filter(|l| l.starts_with('['))
                .collect();
            self.entries = self
                .raw_lines
                .iter()
                .filter_map(|l| Self::parse_driver_line(l))
                .collect();
        } else {
            let raw = query_category(self.tab as u64);
            self.raw_lines = raw
                .lines()
                .map(|l| String::from(l.trim()))
                .filter(|l| !l.is_empty())
                .collect();
            self.entries = self
                .raw_lines
                .iter()
                .map(|l| Self::parse_entry(self.tab, l))
                .collect();
        }
        self.sync_list();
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
            let mut item = ListItem::new(e.title.clone(), e.badge.clone())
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
        self.status = out.lines().next().unwrap_or("Command applied").trim().into();
        self.reload();
    }

    pub(crate) fn copy_report(&mut self, only_selected: bool) {
        let text = if only_selected {
            self.selected
                .and_then(|i| self.entries.get(i))
                .map(|e| e.raw.clone())
                .unwrap_or_default()
        } else {
            let mut report = String::new();
            for l in &self.raw_lines {
                report.push_str(l);
                report.push('\n');
            }
            report
        };
        if !text.is_empty() {
            let _ = clipboard_set(&text);
            self.status = if only_selected {
                self.loc.tr("devices.copied_one", "Copied selected hardware line to clipboard")
            } else {
                let n = format!("{}", self.raw_lines.len());
                self.loc.tr_fmt(
                    "devices.copied_all",
                    "Copied {n} hardware lines to clipboard",
                    &[("n", &n)],
                )
            };
            let _ = notify(
                &self.loc.tr("devices.title", "Device Manager"),
                &self.status,
                notify_tone::INFO,
            );
        }
    }

    pub(crate) fn action_labels(&self) -> [String; 3] {
        match self.tab {
            0 => [
                self.loc.tr("devices.act.perf", "Performance"),
                self.loc.tr("devices.act.balanced", "Balanced"),
                self.loc.tr("devices.act.smp_ping", "SMP Ping"),
            ],
            1 => [
                self.loc.tr("devices.act.dhcp", "Renew DHCP"),
                self.loc.tr("devices.act.ping_gw", "Ping Gateway"),
                self.loc.tr("devices.act.chime", "Audio Chime"),
            ],
            2 => [
                self.loc.tr("devices.act.auto_disp", "Auto Detect"),
                self.loc.tr("devices.act.night_light", "Night Light"),
                String::from("1600x900"),
            ],
            3 => [
                self.loc.tr("devices.act.lspci", "Refresh PCI"),
                self.loc.tr("devices.act.sync", "Flush Disks"),
                self.loc.tr("devices.act.usb", "List USB"),
            ],
            _ => [
                self.loc.tr("devices.drv.start", "Start Driver"),
                self.loc.tr("devices.drv.stop", "Stop Driver"),
                self.loc.tr("devices.drv.restart", "Restart Driver"),
            ],
        }
    }

    pub(crate) fn run_tab_action(&mut self, idx: usize) {
        if self.tab == 4 {
            let Some(drv_id) = self
                .selected
                .and_then(|i| self.entries.get(i))
                .and_then(|e| e.service_id.clone())
            else {
                self.status = self.loc.tr("devices.drv.select", "Select a driver entry first");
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
        let cmds = match self.tab {
            0 => ["battery performance", "battery balanced", "smp ping"],
            1 => ["dhcp", "ping 10.0.2.2", "audio chime"],
            2 => ["display auto", "display night toggle", "display mode 1600x900"],
            _ => ["lspci", "sync", "usb"],
        };
        self.run_action(cmds[idx.min(2)]);
    }


    pub(crate) fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if self.ctx_menu.open {
            let (consumed, picked) = self.ctx_menu.interact(ev);
            if let Some(act) = picked {
                match act {
                    CTX_COPY_LINE => self.copy_report(true),
                    CTX_COPY_ALL => self.copy_report(false),
                    CTX_REFRESH => {
                        self.reload();
                        self.status = String::from("Hardware inventory refreshed");
                    }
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

        if let CsdAction::TabSelected(t) =
            self.csd.interact_tabs(win, &mut self.ui, ev, 5, false, false)
        {
            if self.tab != t {
                self.tab = t;
                self.router.push(DeviceTab::from_index(t));
                self.selected = None;
                self.reload();
            }
            let _ = self.ui.finish(ev);
            return true;
        }

        let (tbar, r_filter, r_ref, r_copy) = self.toolbar_rects();
        let mut acted = false;
        let (f_dirty, _) = self.filter.interact(r_filter, ev);
        if f_dirty {
            self.sync_list();
            acted = true;
        }
        if self.ui.interact(id::BTN_REFRESH, r_ref, ev) {
            self.reload();
            let n = format!("{}", self.entries.len());
            self.status = self.loc.tr_fmt(
                "devices.enumerated",
                "Enumerated {n} hardware item(s)",
                &[("n", &n)],
            );
            acted = true;
        }
        if self.ui.interact(id::BTN_COPY, r_copy, ev) {
            self.copy_report(false);
            acted = true;
        }

        let lr = self.tree.rectOf(id::DEVICE_LIST);
        if let PointerEvent::Down { x, y, button: 2 } = ev {
            if lr.contains(x, y) {
                let l_one = self.loc.tr("devices.ctx.copy_one", "Copy Selected Entry");
                let l_all = self.loc.tr("devices.ctx.copy_all", "Copy Full Tab Report");
                let l_ref = self.loc.tr("devices.ctx.refresh", "Refresh Hardware");
                self.ctx_menu.show(
                    x,
                    y,
                    self.width,
                    self.height,
                    vec![
                        MenuEntry::item(CTX_COPY_LINE, &l_one).with_icon(IconId::Notes),
                        MenuEntry::item(CTX_COPY_ALL, &l_all).with_icon(IconId::FileText),
                        MenuEntry::item(CTX_REFRESH, &l_ref)
                            .with_icon(IconId::DeviceManager)
                            .with_divider(),
                    ],
                );
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        match self.list.interact(lr, ev) {
            ListAction::Selected(vis_idx) | ListAction::Activated(vis_idx) => {
                if let Some(&orig) = self.visible_indices.get(vis_idx) {
                    self.selected = Some(orig);
                }
                acted = true;
            }
            ListAction::Redraw => acted = true,
            _ => {}
        }

        let rects = self.action_rects();
        for (i, id) in [id::BTN_ACT_1, id::BTN_ACT_2, id::BTN_ACT_3].iter().enumerate() {
            if self.ui.interact(*id, rects[i], ev) {
                self.run_tab_action(i);
                acted = true;
            }
        }

        if !acted && self.drag.interact(win, tbar, ev, &[r_filter, r_ref, r_copy], true) {
            let _ = self.ui.finish(ev);
            return true;
        }

        let (mx, my) = ev.coords();
        win.setCursor(if r_filter.contains(mx, my) {
            cursor_kind::IBEAM
        } else if self.ui.hovered.is_some() || lr.contains(mx, my) {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });
        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}
