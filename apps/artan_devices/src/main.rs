//! # Artan Hardware / Device Manager (`devices.artapp` — Artan UI CSD)
//!
//! Modern Client-Side Decorated (`HIDE_TITLEBAR`) hardware inspector featuring:
//! - Chrome-style 4-tab CSD header (`CPU & Power`, `Net & Audio`, `Display & GPU`, `Storage & PCI`)
//! - Live search/filter `TextInput` + structured `44px` [`ListView`] with semantic [`IconId`]s & badges
//! - Selected-device detail inspector card + tab-contextual hardware quick actions
//! - Right-click [`ContextMenuState`] (`Copy Device Info`, `Copy Full Report`, `Refresh`) & Free-Area Drag.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{clipboard_set, cursor_kind, exec_shell, notify, notify_tone, query_hw};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_icon, draw_label, AppHandler, ArtanApp, ArtanWindow,
    ButtonVariant, Canvas, Color, ContextMenuState, CsdAction, CsdState, DragRegionState, IconId,
    ListAction, ListItem, ListView, MenuEntry, PointerEvent, Rect, TextAlign, TextInput, TextTone,
    Theme, UiState, WidgetEvent, WidgetId, WindowConfig, BUTTON_HEIGHT_COMPACT, CSD_HEADER_H,
};

libartan::entry_point!(run);

const ID_REFRESH: WidgetId = 18;
const ID_COPY: WidgetId = 19;
const ID_ACT_1: WidgetId = 20;
const ID_ACT_2: WidgetId = 21;
const ID_ACT_3: WidgetId = 22;

const CTX_COPY_LINE: u32 = 1;
const CTX_COPY_ALL: u32 = 2;
const CTX_REFRESH: u32 = 3;

struct DeviceEntry {
    title: String,
    subtitle: String,
    badge: String,
    raw: String,
    icon: IconId,
    accented: bool,
}

struct DevicesWindow {
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    ctx_menu: ContextMenuState,
    filter: TextInput,
    list: ListView,
    loc: LocaleCatalog,
    tab: usize,
    raw_lines: Vec<String>,
    entries: Vec<DeviceEntry>,
    visible_indices: Vec<usize>,
    selected: Option<usize>,
    status: String,
    width: i32,
    height: i32,
}

impl DevicesWindow {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.devices");
        let mut filter = TextInput::new(&loc.tr("devices.filter", "Filter devices, PCI IDs, drivers..."))
            .with_max_len(48);
        filter.leading_icon = Some("search");
        filter.show_clear_btn = true;
        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            filter,
            list: ListView::new().with_empty_text("No matching hardware entries"),
            loc,
            tab: 0,
            raw_lines: Vec::new(),
            entries: Vec::new(),
            visible_indices: Vec::new(),
            selected: None,
            status: String::from("Hardware inventory synchronized"),
            width: 760,
            height: 520,
        };
        s.reload();
        s
    }

    fn tab_labels(&self) -> [String; 4] {
        [
            self.loc.tr("devices.tab.cpu", "CPU & Power"),
            self.loc.tr("devices.tab.net", "Net & Audio"),
            self.loc.tr("devices.tab.display", "Display & GPU"),
            self.loc.tr("devices.tab.storage", "Storage & PCI"),
        ]
    }

    fn classify_line(tab: usize, line: &str) -> (IconId, &'static str, bool) {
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

    fn parse_entry(tab: usize, raw: &str) -> DeviceEntry {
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
            icon,
            accented,
        }
    }

    fn reload(&mut self) {
        let raw = query_hw(self.tab as u64);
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
        self.sync_list();
    }

    fn sync_list(&mut self) {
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

    fn run_action(&mut self, cmd: &str) {
        let out = exec_shell(cmd);
        self.status = out.lines().next().unwrap_or("Command applied").trim().into();
        self.reload();
    }

    fn copy_report(&mut self, only_selected: bool) {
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
                String::from("Copied selected hardware line to clipboard")
            } else {
                format!("Copied {} hardware lines to clipboard", self.raw_lines.len())
            };
            let _ = notify(
                &self.loc.tr("devices.title", "Device Manager"),
                &self.status,
                notify_tone::INFO,
            );
        }
    }

    fn action_labels(&self) -> [&'static str; 3] {
        match self.tab {
            0 => ["Performance", "Balanced", "SMP Ping"],
            1 => ["Renew DHCP", "Ping Gateway", "Audio Chime"],
            2 => ["Auto Detect", "Night Light", "1600x900"],
            _ => ["Refresh PCI", "Flush Disks", "List USB"],
        }
    }

    fn action_cmds(&self) -> [&'static str; 3] {
        match self.tab {
            0 => ["battery performance", "battery balanced", "smp ping"],
            1 => ["dhcp", "ping 10.0.2.2", "audio chime"],
            2 => ["display auto", "display night toggle", "display mode 1600x900"],
            _ => ["lspci", "sync", "usb"],
        }
    }

    fn toolbar_rects(&self) -> (Rect, Rect, Rect, Rect) {
        let bar = Rect::new(0, CSD_HEADER_H, self.width, 46);
        let copy_w = 104;
        let ref_w = 84;
        let by = bar.y + (bar.h - BUTTON_HEIGHT_COMPACT) / 2;
        let r_copy = Rect::new(self.width - 14 - copy_w, by, copy_w, BUTTON_HEIGHT_COMPACT);
        let r_ref = Rect::new(r_copy.x - 8 - ref_w, by, ref_w, BUTTON_HEIGHT_COMPACT);
        let r_filter = Rect::new(14, bar.y + 8, (r_ref.x - 24).max(140), 30);
        (bar, r_filter, r_ref, r_copy)
    }

    fn list_rect(&self) -> Rect {
        let y = CSD_HEADER_H + 52;
        let h = (self.height - y - 134).max(120);
        Rect::new(14, y, (self.width - 28).max(200), h)
    }

    fn inspector_rect(&self) -> Rect {
        let lr = self.list_rect();
        Rect::new(14, lr.bottom() + 8, (self.width - 28).max(200), 92)
    }

    fn action_rects(&self) -> [Rect; 3] {
        let insp = self.inspector_rect();
        let y = insp.bottom() - BUTTON_HEIGHT_COMPACT - 10;
        let bw = ((insp.w - 40) / 3).max(90);
        [
            Rect::new(insp.x + 12, y, bw, BUTTON_HEIGHT_COMPACT),
            Rect::new(insp.x + 20 + bw, y, bw, BUTTON_HEIGHT_COMPACT),
            Rect::new(insp.x + 28 + bw * 2, y, bw, BUTTON_HEIGHT_COMPACT),
        ]
    }

    fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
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
            self.csd.interact_tabs(win, &mut self.ui, ev, 4, false, false)
        {
            if self.tab != t {
                self.tab = t;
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
        if self.ui.interact(ID_REFRESH, r_ref, ev) {
            self.reload();
            self.status = format!("Enumerated {} hardware item(s)", self.entries.len());
            acted = true;
        }
        if self.ui.interact(ID_COPY, r_copy, ev) {
            self.copy_report(false);
            acted = true;
        }

        let lr = self.list_rect();
        if let PointerEvent::Down { x, y, button: 2 } = ev {
            if lr.contains(x, y) {
                self.ctx_menu.show(
                    x,
                    y,
                    self.width,
                    self.height,
                    vec![
                        MenuEntry::item(CTX_COPY_LINE, "Copy Selected Entry").with_icon(IconId::Notes),
                        MenuEntry::item(CTX_COPY_ALL, "Copy Full Tab Report").with_icon(IconId::FileText),
                        MenuEntry::item(CTX_REFRESH, "Refresh Hardware")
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
        let cmds = self.action_cmds();
        for (i, id) in [ID_ACT_1, ID_ACT_2, ID_ACT_3].iter().enumerate() {
            if self.ui.interact(*id, rects[i], ev) {
                self.run_action(cmds[i]);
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

impl AppHandler for DevicesWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        win.setTitle(&self.loc.tr("devices.title", "Device Manager"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.filter.placeholder = self.loc.tr("devices.filter", "Filter devices, PCI IDs, drivers...");
        win.setTitle(&self.loc.tr("devices.title", "Device Manager"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.dispatch_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        let lr = self.list_rect();
        self.list.on_scroll(lr, delta_y)
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.filter.focused {
            let (_, r_filter, _, _) = self.toolbar_rects();
            match self.filter.handle_key_ex(Some(r_filter), ch) {
                WidgetEvent::TextChanged => {
                    self.sync_list();
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }
        let lr = self.list_rect();
        if let WidgetEvent::Selected(vis_idx) = self.list.handle_key(lr, ch) {
            if let Some(&orig) = self.visible_indices.get(vis_idx) {
                self.selected = Some(orig);
            }
            return true;
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();

        let tabs = self.tab_labels();
        CsdState::draw_tabs(
            canvas,
            theme,
            &self.ui,
            &[
                tabs[0].as_str(),
                tabs[1].as_str(),
                tabs[2].as_str(),
                tabs[3].as_str(),
            ],
            self.tab,
            false,
            false,
        );

        let (_, r_filter, r_ref, r_copy) = self.toolbar_rects();
        let f_hov = r_filter.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.filter
            .draw_styled(canvas, theme, r_filter, self.filter.focused, f_hov, true);
        let ref_lbl = self.loc.tr("settings.action.refresh", "Refresh");
        draw_button(canvas, theme, &self.ui, ID_REFRESH, r_ref, &ref_lbl, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_COPY, r_copy, "Copy Report", ButtonVariant::Operator, 1);

        let lr = self.list_rect();
        self.list.draw(canvas, theme, lr, true);

        let insp = self.inspector_rect();
        draw_card(canvas, theme, insp, 12);
        if let Some(ent) = self.selected.and_then(|i| self.entries.get(i)) {
            draw_icon(canvas, theme, ent.icon, insp.x + 14, insp.y + 12, 22, 255);
            canvas.draw_text(insp.x + 44, insp.y + 10, &ent.title, theme.accent, insp.w - 140);
            canvas.draw_text_px(insp.x + 44, insp.y + 28, &ent.raw, theme.text_primary, 13, insp.w - 58);
            let badge_r = Rect::new(insp.right() - 88, insp.y + 10, 76, 20);
            canvas.fill_rounded_rect(badge_r, 8, theme.accent.with_alpha(38));
            canvas.draw_text_centered(badge_r, &ent.badge, theme.accent, 1);
        } else {
            draw_label(
                canvas,
                theme,
                Rect::new(insp.x + 14, insp.y + 14, insp.w - 28, 22),
                "Select any hardware entry above to inspect details",
                TextTone::Muted,
                TextAlign::Left,
            );
        }

        let rects = self.action_rects();
        let labels = self.action_labels();
        for (i, id) in [ID_ACT_1, ID_ACT_2, ID_ACT_3].iter().enumerate() {
            let var = if i == 0 {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Standard
            };
            draw_button(canvas, theme, &self.ui, *id, rects[i], labels[i], var, 1);
        }

        draw_divider(canvas, theme, 14, h - 26, w - 28);
        let foot = format!(
            "{}  ({} items)",
            self.status,
            self.visible_indices.len()
        );
        draw_label(
            canvas,
            theme,
            Rect::new(16, h - 22, w - 32, 18),
            &foot,
            TextTone::Muted,
            TextAlign::Left,
        );

        self.ctx_menu.draw(canvas, theme);
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.devices",
            title: "Device Manager",
            width: 760,
            height: 520,
            min_width: 560,
            min_height: 400,
        },
        DevicesWindow::new(),
    )
}
