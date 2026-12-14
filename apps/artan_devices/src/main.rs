//! # Artan Hardware Manager — Standalone Ring 3 `.artapp` Application

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{exec_shell, query_hw};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_tab_bar, interact_tab_bar, AppHandler, ArtanApp,
    ArtanWindow, ButtonVariant, Canvas, Color, PointerEvent, Rect, Theme, UiState, WidgetId,
    WindowConfig,
};

libartan::entry_point!(run);

const ID_TABS: WidgetId = 10;
const ID_ACT_1: WidgetId = 20;
const ID_ACT_2: WidgetId = 21;
const ID_ACT_3: WidgetId = 22;

struct DevicesWindow {
    ui: UiState,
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
            loc: LocaleCatalog::for_current_app("artan.devices"),
            tab: 0,
            lines: Vec::new(),
            status: String::from("Hardware inventory synchronized"),
            width: 560,
            height: 390,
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
    }

    fn run_action(&mut self, cmd: &str) {
        let out = exec_shell(cmd);
        self.status = out.lines().next().unwrap_or("Command applied").trim().into();
        self.reload();
    }

    fn action_labels(&self) -> [&'static str; 3] {
        match self.tab {
            0 => ["Performance", "Balanced", "Power Saver"],
            1 => ["Renew DHCP", "Ping Gateway", "Test Chime"],
            2 => ["Night Light", "Bright 100%", "Bright 70%"],
            _ => ["Refresh Bus", "Sync Disk", "List USB"],
        }
    }

    fn action_cmds(&self) -> [&'static str; 3] {
        match self.tab {
            0 => ["battery perf", "battery balanced", "battery saver"],
            1 => ["net dhcp", "net ping 10.0.2.2", "audio beep"],
            2 => ["display night toggle", "display bright 100", "display bright 70"],
            _ => ["lspci", "sync", "usb"],
        }
    }

    fn dispatch_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;

        let tabs = self.tab_labels();
        let tab_refs = [tabs[0].as_str(), tabs[1].as_str(), tabs[2].as_str(), tabs[3].as_str()];
        let tab_r = Rect::new(10, 8, (self.width - 20).max(200), 28);
        if let Some(t) = interact_tab_bar(ID_TABS, tab_r, &tab_refs, &mut self.ui, ev) {
            self.tab = t;
            self.reload();
            acted = true;
        } else {
            let btn_y = self.height - 64;
            let bw = ((self.width - 36) / 3).max(80);
            let cmds = self.action_cmds();
            for (i, id) in [ID_ACT_1, ID_ACT_2, ID_ACT_3].iter().enumerate() {
                let r = Rect::new(12 + (i as i32) * (bw + 6), btn_y, bw, 28);
                if self.ui.interact(*id, r, ev) {
                    self.run_action(cmds[i]);
                    acted = true;
                }
            }
        }

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for DevicesWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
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

    fn onMouseMove(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.dispatch_pointer(PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(PointerEvent::Up { x, y, button })
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();

        let tabs = self.tab_labels();
        let tab_refs = [tabs[0].as_str(), tabs[1].as_str(), tabs[2].as_str(), tabs[3].as_str()];
        let tab_r = Rect::new(10, 8, (w - 20).max(200), 28);
        draw_tab_bar(canvas, theme, &self.ui, ID_TABS, tab_r, &tab_refs, self.tab);

        let body = Rect::new(10, 44, (w - 20).max(200), (h - 118).max(100));
        draw_card(canvas, theme, body, 10);

        let max_lines = ((body.h - 18) / 20).max(1) as usize;
        for (i, line) in self.lines.iter().take(max_lines).enumerate() {
            let col = if line.starts_with('[')
                || line.starts_with("CPU")
                || line.starts_with("Ethernet")
                || line.starts_with("Display")
            {
                theme.accent
            } else {
                theme.text_primary
            };
            canvas.draw_text(
                body.x + 12,
                body.y + 10 + (i as i32) * 20,
                line,
                col,
                body.w - 24,
            );
        }

        let btn_y = h - 64;
        let bw = ((w - 36) / 3).max(80);
        let labels = self.action_labels();
        for (i, id) in [ID_ACT_1, ID_ACT_2, ID_ACT_3].iter().enumerate() {
            let r = Rect::new(12 + (i as i32) * (bw + 6), btn_y, bw, 28);
            let var = if i == 0 {
                ButtonVariant::Operator
            } else {
                ButtonVariant::Standard
            };
            draw_button(canvas, theme, &self.ui, *id, r, labels[i], var, 1);
        }

        draw_divider(canvas, theme, 12, h - 30, w - 24);
        canvas.draw_text(14, h - 22, &self.status, theme.text_muted, w - 28);
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.devices",
            title: "Hardware Manager",
            width: 560,
            height: 390,
            min_width: 420,
            min_height: 300,
        },
        DevicesWindow::new(),
    )
}
