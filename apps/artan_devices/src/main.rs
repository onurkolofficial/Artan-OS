//! # Artan Hardware / Device Manager (`devices.artapp` — Artan UI CSD)
//!
//! Modern Client-Side Decorated (`HIDE_TITLEBAR`) hardware inspector with integrated
//! Chrome-style 4-tab CSD header (`CPU & Power`, `Net & Audio`, `Display & GPU`, `Storage & PCI`),
//! scrollable PCI/USB/SMP/NVMe inventory (`ScrollState`), clipboard export (`Copy Report`),
//! quick hardware actions, and free-area window dragging.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{clipboard_set, cursor_kind, exec_shell, notify, notify_tone, query_hw};
use libartan_ui::{
    draw_button, draw_card, draw_divider, AppHandler, ArtanApp, ArtanWindow, ButtonVariant, Canvas,
    Color, CsdAction, CsdState, DragRegionState, PointerEvent, Rect, ScrollState, Theme, UiState,
    WidgetId, WindowConfig, BUTTON_HEIGHT, CSD_HEADER_H,
};

libartan::entry_point!(run);

const ID_ACT_1: WidgetId = 20;
const ID_ACT_2: WidgetId = 21;
const ID_ACT_3: WidgetId = 22;
const ID_COPY: WidgetId = 23;

struct DevicesWindow {
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    scroll: ScrollState,
    loc: LocaleCatalog,
    tab: usize,
    lines: Vec<String>,
    status: String,
    width: i32,
    height: i32,
}

impl DevicesWindow {
    fn new() -> Self {
        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            scroll: ScrollState::new(),
            loc: LocaleCatalog::for_current_app("artan.devices"),
            tab: 0,
            lines: Vec::new(),
            status: String::from("Hardware inventory synchronized"),
            width: 660,
            height: 450,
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

    fn reload(&mut self) {
        let raw = query_hw(self.tab as u64);
        self.lines = raw.lines().map(String::from).collect();
        self.scroll.offset = 0;
    }

    fn run_action(&mut self, cmd: &str) {
        let out = exec_shell(cmd);
        self.status = out.lines().next().unwrap_or("Command applied").trim().into();
        self.reload();
    }

    fn action_labels(&self) -> [&'static str; 3] {
        match self.tab {
            0 => ["Performance", "Balanced", "SMP Ping"],
            1 => ["Renew DHCP", "Ping Gateway", "Audio Test"],
            2 => ["Night Light", "1280x720", "1600x900"],
            _ => ["Refresh Bus", "Sync Disk", "List USB"],
        }
    }

    fn action_cmds(&self) -> [&'static str; 3] {
        match self.tab {
            0 => ["battery perf", "battery balanced", "smp ping"],
            1 => ["net dhcp", "net ping 10.0.2.2", "audio beep"],
            2 => ["display night toggle", "display mode 1280x720", "display mode 1600x900"],
            _ => ["lspci", "sync", "usb"],
        }
    }

    fn body_rect(&self) -> Rect {
        Rect::new(14, CSD_HEADER_H + 12, (self.width - 28).max(200), (self.height - CSD_HEADER_H - 98).max(120))
    }

    fn action_rects(&self) -> [Rect; 4] {
        let btn_y = self.height - 70;
        let bw = ((self.width - 52) / 4).max(76);
        [
            Rect::new(14, btn_y, bw, BUTTON_HEIGHT),
            Rect::new(22 + bw, btn_y, bw, BUTTON_HEIGHT),
            Rect::new(30 + bw * 2, btn_y, bw, BUTTON_HEIGHT),
            Rect::new(38 + bw * 3, btn_y, bw, BUTTON_HEIGHT),
        ]
    }

    fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if let CsdAction::TabSelected(t) =
            self.csd.interact_tabs(win, &mut self.ui, ev, 4, false, false)
        {
            self.tab = t;
            self.reload();
            let _ = self.ui.finish(ev);
            return true;
        }

        let mut acted = false;
        let body = self.body_rect();
        let sb_track = Rect::new(body.right() - 12, body.y + 8, 8, body.h - 16);
        self.scroll.set_bounds((self.lines.len() as i32) * 22 + 12, body.h - 16);
        if self.scroll.interact_scrollbar(sb_track, ev) {
            acted = true;
        }

        let rects = self.action_rects();
        let cmds = self.action_cmds();
        for (i, id) in [ID_ACT_1, ID_ACT_2, ID_ACT_3].iter().enumerate() {
            if self.ui.interact(*id, rects[i], ev) {
                self.run_action(cmds[i]);
                acted = true;
            }
        }
        if self.ui.interact(ID_COPY, rects[3], ev) {
            let mut report = String::new();
            for l in &self.lines {
                report.push_str(l);
                report.push('\n');
            }
            let _ = clipboard_set(&report);
            self.status = format!("Copied {} hardware lines to clipboard", self.lines.len());
            let _ = notify(&self.loc.tr("devices.title", "Device Manager"), &self.status, notify_tone::INFO);
            acted = true;
        }

        // Empty action footer or body margins allow free-area window dragging!
        let foot_band = Rect::new(0, self.height - 76, self.width, 76);
        if self.drag.interact(win, foot_band, ev, &rects, false) {
            let _ = self.ui.finish(ev);
            return true;
        }

        win.setCursor(if self.ui.hovered.is_some() { cursor_kind::HAND } else { cursor_kind::ARROW });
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
        self.scroll.scroll_wheel(delta_y, 44)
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
            &[tabs[0].as_str(), tabs[1].as_str(), tabs[2].as_str(), tabs[3].as_str()],
            self.tab,
            false,
            false,
        );

        let body = self.body_rect();
        draw_card(canvas, theme, body, 12);
        self.scroll.set_bounds((self.lines.len() as i32) * 22 + 12, body.h - 16);

        let first = (self.scroll.offset / 22).max(0) as usize;
        let vis = ((body.h - 16) / 22 + 2).max(1) as usize;
        for i in first..(first + vis).min(self.lines.len()) {
            let py = body.y + 10 + (i as i32) * 22 - self.scroll.offset;
            if py + 20 < body.y + 6 || py > body.bottom() - 16 {
                continue;
            }
            let line = &self.lines[i];
            let col = if line.starts_with('[')
                || line.starts_with("CPU")
                || line.starts_with("SMP")
                || line.starts_with("Ethernet")
                || line.starts_with("Audio")
                || line.starts_with("Display")
            {
                theme.accent
            } else {
                theme.text_primary
            };
            canvas.draw_text(body.x + 14, py, line, col, body.w - 34);
        }
        self.scroll
            .draw_scrollbar(canvas, theme, Rect::new(body.right() - 12, body.y + 8, 8, body.h - 16));

        let rects = self.action_rects();
        let labels = self.action_labels();
        for (i, id) in [ID_ACT_1, ID_ACT_2, ID_ACT_3].iter().enumerate() {
            draw_button(
                canvas,
                theme,
                &self.ui,
                *id,
                rects[i],
                labels[i],
                if i == 0 { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
        }
        draw_button(canvas, theme, &self.ui, ID_COPY, rects[3], "Copy Report", ButtonVariant::Primary, 1);

        draw_divider(canvas, theme, 14, h - 30, w - 28);
        canvas.draw_text(16, h - 22, &self.status, theme.text_muted, w - 32);
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.devices",
            title: "Hardware Manager",
            width: 660,
            height: 450,
            min_width: 480,
            min_height: 320,
        },
        DevicesWindow::new(),
    )
}
