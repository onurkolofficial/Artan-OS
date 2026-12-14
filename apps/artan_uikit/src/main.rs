//! # Artan UI Showcase — Standalone Ring 3 `.artapp` Application

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_progress_bar, draw_tab_bar, draw_toggle,
    interact_tab_bar, AppHandler, ArtanApp, ArtanWindow, ButtonVariant, Canvas, Color,
    PointerEvent, Rect, Theme, UiState, WidgetId, WindowConfig,
};

libartan::entry_point!(run);

const ID_TABS: WidgetId = 10;
const ID_BTN_PRIMARY: WidgetId = 20;
const ID_BTN_OPER: WidgetId = 21;
const ID_BTN_STD: WidgetId = 22;
const ID_BTN_DANGER: WidgetId = 23;
const ID_TOG_GLASS: WidgetId = 30;
const ID_TOG_ANIM: WidgetId = 31;
const ID_PROG_DEC: WidgetId = 40;
const ID_PROG_INC: WidgetId = 41;

const TABS: [&str; 2] = ["Controls & States", "Theme & Metrics"];

struct UiKitWindow {
    ui: UiState,
    loc: LocaleCatalog,
    tab: usize,
    clicks: u32,
    progress: u8,
    glass_preview: bool,
    anim_enabled: bool,
    width: i32,
    height: i32,
}

impl UiKitWindow {
    fn new() -> Self {
        Self {
            ui: UiState::new(),
            loc: LocaleCatalog::for_current_app("artan.uikit"),
            tab: 0,
            clicks: 0,
            progress: 65,
            glass_preview: true,
            anim_enabled: true,
            width: 500,
            height: 360,
        }
    }

    fn dispatch_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;

        let tab_r = Rect::new(10, 8, (self.width - 20).max(160), 28);
        if let Some(t) = interact_tab_bar(ID_TABS, tab_r, &TABS, &mut self.ui, ev) {
            self.tab = t;
            acted = true;
        } else if self.tab == 0 {
            let bw = ((self.width - 44) / 4).max(60);
            let y1 = 84;
            for (i, id) in [ID_BTN_PRIMARY, ID_BTN_OPER, ID_BTN_STD, ID_BTN_DANGER]
                .iter()
                .enumerate()
            {
                let r = Rect::new(16 + (i as i32) * (bw + 6), y1, bw, 30);
                if self.ui.interact(*id, r, ev) {
                    if *id == ID_BTN_DANGER {
                        self.clicks = 0;
                    } else {
                        self.clicks = self.clicks.saturating_add(1);
                    }
                    acted = true;
                }
            }
            if self.ui.interact(ID_TOG_GLASS, Rect::new(16, 152, self.width - 32, 28), ev) {
                self.glass_preview = !self.glass_preview;
                acted = true;
            }
            if self.ui.interact(ID_TOG_ANIM, Rect::new(16, 186, self.width - 32, 28), ev) {
                self.anim_enabled = !self.anim_enabled;
                acted = true;
            }
            if self.ui.interact(ID_PROG_DEC, Rect::new(16, 268, 92, 26), ev) {
                self.progress = self.progress.saturating_sub(10);
                acted = true;
            }
            if self.ui.interact(ID_PROG_INC, Rect::new(116, 268, 92, 26), ev) {
                self.progress = (self.progress + 10).min(100);
                acted = true;
            }
        }

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for UiKitWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        win.setTitle(&self.loc.tr("uikit.title", "Artan UI Kit"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("uikit.title", "Artan UI Kit"));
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

        let tab_r = Rect::new(10, 8, (w - 20).max(160), 28);
        draw_tab_bar(canvas, theme, &self.ui, ID_TABS, tab_r, &TABS, self.tab);

        let body = Rect::new(10, 44, (w - 20).max(160), (h - 54).max(120));
        draw_card(canvas, theme, body, 10);

        if self.tab == 0 {
            let hdr = format!("Artan 1.0 Ring 3 UI Toolkit  (Clicks: {})", self.clicks);
            canvas.draw_text(18, 56, &hdr, theme.accent, w - 36);

            let bw = ((w - 44) / 4).max(60);
            let y1 = 84;
            let specs = [
                (ID_BTN_PRIMARY, "Primary", ButtonVariant::Primary),
                (ID_BTN_OPER, "Accent", ButtonVariant::Operator),
                (ID_BTN_STD, "Standard", ButtonVariant::Standard),
                (ID_BTN_DANGER, "Reset", ButtonVariant::Danger),
            ];
            for (i, (id, lbl, var)) in specs.iter().enumerate() {
                let r = Rect::new(16 + (i as i32) * (bw + 6), y1, bw, 30);
                draw_button(canvas, theme, &self.ui, *id, r, lbl, *var, 1);
            }

            draw_divider(canvas, theme, 18, 132, w - 36);
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_TOG_GLASS,
                Rect::new(16, 152, w - 32, 28),
                "Frosted Glass Surface Pass-Through",
                self.glass_preview,
            );
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_TOG_ANIM,
                Rect::new(16, 186, w - 32, 28),
                "Smooth Hover & Press Feedback",
                self.anim_enabled,
            );

            draw_divider(canvas, theme, 18, 224, w - 36);
            let plbl = format!("Progress Meter: {}%", self.progress);
            canvas.draw_text(18, 232, &plbl, theme.text_muted, w - 36);
            draw_progress_bar(
                canvas,
                theme,
                Rect::new(16, 250, w - 32, 12),
                self.progress,
                theme.accent,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_PROG_DEC,
                Rect::new(16, 268, 92, 26),
                "-10%",
                ButtonVariant::Standard,
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_PROG_INC,
                Rect::new(116, 268, 92, 26),
                "+10%",
                ButtonVariant::Operator,
                1,
            );
        } else {
            let pid = libartan::getpid();
            let mode = if theme.is_light { "Light Theme" } else { "Dark Theme" };
            canvas.draw_text(20, 58, "Isolated Ring 3 Application Telemetry", theme.accent, w - 40);
            let l1 = format!("Process PID    : {} (CPL = 3, Private CR3)", pid);
            let l2 = format!("Active Theme   : {}", mode);
            let l3 = format!("Client Surface : {} x {} px (SHM ARGB32)", w, h);
            let l4 = "Package Format : /System/Apps/uikit.artapp";
            canvas.draw_text(20, 88, &l1, theme.text_primary, w - 40);
            canvas.draw_text(20, 110, &l2, theme.text_primary, w - 40);
            canvas.draw_text(20, 132, &l3, theme.text_primary, w - 40);
            canvas.draw_text(20, 154, l4, theme.text_muted, w - 40);

            let swatches = [
                ("Accent", theme.accent),
                ("Success", theme.ok_green),
                ("Warning", theme.warn_amber),
                ("Danger", theme.danger_red),
            ];
            let sw = ((w - 56) / 4).max(60);
            for (i, (name, col)) in swatches.iter().enumerate() {
                let r = Rect::new(20 + (i as i32) * (sw + 6), 192, sw, 46);
                canvas.fill_rounded_rect(r, 8, *col);
                canvas.draw_text_centered(r, name, Color::rgb(10, 15, 28), 1);
            }
        }
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.uikit",
            title: "Artan UI Showcase",
            width: 500,
            height: 356,
            min_width: 380,
            min_height: 310,
        },
        UiKitWindow::new(),
    )
}
