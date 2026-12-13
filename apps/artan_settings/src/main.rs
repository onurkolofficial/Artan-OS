//! # Artan Appearance & Settings — Standalone Ring 3 `.artapp` Application

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{exec_shell, sys_config};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_tab_bar, draw_toggle, interact_tab_bar, AppHandler,
    ArtanApp, ArtanWindow, ButtonVariant, Canvas, Color, PointerEvent, Rect, Theme, UiState,
    WidgetId, WindowConfig,
};

libartan::entry_point!(run);

const ID_TABS: WidgetId = 10;
const ID_THEME_DARK: WidgetId = 20;
const ID_THEME_LIGHT: WidgetId = 21;
const ID_PANEL_TOP: WidgetId = 22;
const ID_PANEL_BOT: WidgetId = 23;
const ID_PANEL_BOTH: WidgetId = 24;
const ID_FLOAT_TOG: WidgetId = 25;
const ID_DOCK_TOG: WidgetId = 26;
const ID_DOCK_W_FULL: WidgetId = 27;
const ID_DOCK_W_CONTENT: WidgetId = 28;
const ID_DOCK_A_LEFT: WidgetId = 50;
const ID_DOCK_A_CENTER: WidgetId = 51;
const ID_DOCK_A_RIGHT: WidgetId = 52;
const ID_BLUR_DEC: WidgetId = 30;
const ID_BLUR_INC: WidgetId = 31;
const ID_ALPHA_DEC: WidgetId = 32;
const ID_ALPHA_INC: WidgetId = 33;
const ID_FX_RESET: WidgetId = 34;
const ID_KBD_TRQ: WidgetId = 40;
const ID_KBD_TRF: WidgetId = 41;
const ID_KBD_US: WidgetId = 42;
const ID_FONT_NEXT: WidgetId = 43;
const ID_LOCK_NOW: WidgetId = 44;

const TABS: [&str; 3] = ["Appearance", "Effects FX", "System"];

struct SettingsWindow {
    ui: UiState,
    tab: usize,
    cfg: Vec<(String, String)>,
    status: String,
    width: i32,
    height: i32,
}

impl SettingsWindow {
    fn new() -> Self {
        let mut s = Self {
            ui: UiState::new(),
            tab: 0,
            cfg: Vec::new(),
            status: String::from("Settings synced with Artan OS"),
            width: 520,
            height: 444,
        };
        s.reload();
        s
    }

    fn reload(&mut self) {
        self.cfg.clear();
        let raw = sys_config();
        for line in raw.lines() {
            if let Some((k, v)) = line.split_once('=') {
                self.cfg.push((String::from(k.trim()), String::from(v.trim())));
            }
        }
    }

    fn get(&self, key: &str) -> &str {
        self.cfg
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }

    fn get_i32(&self, key: &str, default: i32) -> i32 {
        self.get(key).parse::<i32>().unwrap_or(default)
    }

    fn apply(&mut self, cmd: &str) {
        let out = exec_shell(cmd);
        self.status = out.lines().next().unwrap_or("Updated").trim().into();
        self.reload();
    }

    fn dispatch_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;

        let tab_r = Rect::new(10, 8, (self.width - 20).max(200), 28);
        if let Some(t) = interact_tab_bar(ID_TABS, tab_r, &TABS, &mut self.ui, ev) {
            self.tab = t;
            self.reload();
            acted = true;
        } else {
            let w = self.width;
            if self.tab == 0 {
                let hw = ((w - 42) / 2).max(90);
                let pw = ((w - 48) / 3).max(70);
                if self.ui.interact(ID_THEME_DARK, Rect::new(18, 78, hw, 28), ev) {
                    self.apply("theme dark");
                    acted = true;
                } else if self.ui.interact(ID_THEME_LIGHT, Rect::new(24 + hw, 78, hw, 28), ev) {
                    self.apply("theme light");
                    acted = true;
                } else if self.ui.interact(ID_PANEL_TOP, Rect::new(18, 138, pw, 28), ev) {
                    self.apply("panel top");
                    acted = true;
                } else if self.ui.interact(ID_PANEL_BOT, Rect::new(24 + pw, 138, pw, 28), ev) {
                    self.apply("panel bottom");
                    acted = true;
                } else if self.ui.interact(ID_PANEL_BOTH, Rect::new(30 + pw * 2, 138, pw, 28), ev) {
                    self.apply("panel both");
                    acted = true;
                } else if self.ui.interact(ID_FLOAT_TOG, Rect::new(18, 184, w - 36, 28), ev) {
                    let next = if self.get("floating") == "true" {
                        "panel float off"
                    } else {
                        "panel float on"
                    };
                    self.apply(next);
                    acted = true;
                } else if self.ui.interact(ID_DOCK_TOG, Rect::new(18, 220, w - 36, 28), ev) {
                    let next = if self.get("dock") == "icon_only" {
                        "panel dock title"
                    } else {
                        "panel dock icon"
                    };
                    self.apply(next);
                    acted = true;
                } else if self.ui.interact(ID_DOCK_W_FULL, Rect::new(18, 276, hw, 28), ev) {
                    self.apply("panel dockwidth full");
                    acted = true;
                } else if self.ui.interact(ID_DOCK_W_CONTENT, Rect::new(24 + hw, 276, hw, 28), ev) {
                    self.apply("panel dockwidth content");
                    acted = true;
                } else if self.ui.interact(ID_DOCK_A_LEFT, Rect::new(18, 336, pw, 28), ev) {
                    self.apply("panel dockalign left");
                    acted = true;
                } else if self.ui.interact(ID_DOCK_A_CENTER, Rect::new(24 + pw, 336, pw, 28), ev) {
                    self.apply("panel dockalign center");
                    acted = true;
                } else if self.ui.interact(ID_DOCK_A_RIGHT, Rect::new(30 + pw * 2, 336, pw, 28), ev) {
                    self.apply("panel dockalign right");
                    acted = true;
                }
            } else if self.tab == 1 {
                let blur = self.get_i32("blur", 8);
                let alpha = self.get_i32("alpha", 216);
                if self.ui.interact(ID_BLUR_DEC, Rect::new(w - 150, 78, 60, 26), ev) {
                    self.apply(&format!("fx blur {}", (blur - 2).max(0)));
                    acted = true;
                } else if self.ui.interact(ID_BLUR_INC, Rect::new(w - 84, 78, 60, 26), ev) {
                    self.apply(&format!("fx blur {}", (blur + 2).min(16)));
                    acted = true;
                } else if self.ui.interact(ID_ALPHA_DEC, Rect::new(w - 150, 122, 60, 26), ev) {
                    self.apply(&format!("fx alpha {}", (alpha - 12).max(96)));
                    acted = true;
                } else if self.ui.interact(ID_ALPHA_INC, Rect::new(w - 84, 122, 60, 26), ev) {
                    self.apply(&format!("fx alpha {}", (alpha + 12).min(255)));
                    acted = true;
                } else if self.ui.interact(ID_FX_RESET, Rect::new(18, 178, 180, 28), ev) {
                    self.apply("fx reset");
                    acted = true;
                }
            } else {
                let kw = ((w - 48) / 3).max(70);
                if self.ui.interact(ID_KBD_TRQ, Rect::new(18, 84, kw, 28), ev) {
                    self.apply("kbd trq");
                    acted = true;
                } else if self.ui.interact(ID_KBD_TRF, Rect::new(24 + kw, 84, kw, 28), ev) {
                    self.apply("kbd trf");
                    acted = true;
                } else if self.ui.interact(ID_KBD_US, Rect::new(30 + kw * 2, 84, kw, 28), ev) {
                    self.apply("kbd us");
                    acted = true;
                } else if self.ui.interact(ID_FONT_NEXT, Rect::new(18, 148, 180, 28), ev) {
                    self.apply("font next");
                    acted = true;
                } else if self.ui.interact(ID_LOCK_NOW, Rect::new(18, 210, 180, 28), ev) {
                    self.apply("lock");
                    acted = true;
                }
            }
        }

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for SettingsWindow {
    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
    }

    fn onThemeChanged(&mut self, _win: &mut ArtanWindow) {
        self.reload();
    }

    fn onFontChanged(&mut self, _win: &mut ArtanWindow) {
        self.reload();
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

        let tab_r = Rect::new(10, 8, (w - 20).max(200), 28);
        draw_tab_bar(canvas, theme, &self.ui, ID_TABS, tab_r, &TABS, self.tab);

        let body = Rect::new(10, 44, (w - 20).max(200), (h - 80).max(120));
        draw_card(canvas, theme, body, 10);

        if self.tab == 0 {
            canvas.draw_text(18, 56, "System Color Theme:", theme.accent, w - 36);
            let hw = ((w - 42) / 2).max(90);
            let is_light = self.get("theme") == "light";
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_THEME_DARK,
                Rect::new(18, 78, hw, 28),
                "Artan Dark",
                if !is_light { ButtonVariant::Primary } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_THEME_LIGHT,
                Rect::new(24 + hw, 78, hw, 28),
                "Artan Light",
                if is_light { ButtonVariant::Primary } else { ButtonVariant::Standard },
                1,
            );

            canvas.draw_text(18, 116, "Panel Layout:", theme.accent, w - 36);
            let pw = ((w - 48) / 3).max(70);
            let pmode = self.get("panel");
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_PANEL_TOP,
                Rect::new(18, 138, pw, 28),
                "Top Only",
                if pmode == "top" { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_PANEL_BOT,
                Rect::new(24 + pw, 138, pw, 28),
                "Bottom Only",
                if pmode == "bottom" { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_PANEL_BOTH,
                Rect::new(30 + pw * 2, 138, pw, 28),
                "Top + Bottom",
                if pmode == "both" { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );

            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_FLOAT_TOG,
                Rect::new(18, 184, w - 36, 28),
                "Floating Inset Panels",
                self.get("floating") == "true",
            );
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_TOG,
                Rect::new(18, 220, w - 36, 28),
                "Compact Icon-Only Dockbar",
                self.get("dock") == "icon_only",
            );

            canvas.draw_text(18, 256, "Dockbar Width:", theme.accent, w - 36);
            let is_content = self.get("dock_width") == "content";
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_W_FULL,
                Rect::new(18, 276, hw, 28),
                "Full Width",
                if !is_content { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_W_CONTENT,
                Rect::new(24 + hw, 276, hw, 28),
                "Fit Content",
                if is_content { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );

            let align_lbl = if is_content {
                "Dockbar Position:"
            } else {
                "Dockbar Icon Alignment:"
            };
            canvas.draw_text(18, 316, align_lbl, theme.accent, w - 36);
            let dalign = self.get("dock_align");
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_A_LEFT,
                Rect::new(18, 336, pw, 28),
                "Left",
                if dalign == "left" { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_A_CENTER,
                Rect::new(24 + pw, 336, pw, 28),
                "Center",
                if dalign == "center" || dalign.is_empty() { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_A_RIGHT,
                Rect::new(30 + pw * 2, 336, pw, 28),
                "Right",
                if dalign == "right" { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
        } else if self.tab == 1 {
            canvas.draw_text(18, 56, "Artan UI Frosted Glass Engine:", theme.accent, w - 36);
            let blur_lbl = format!("Backdrop Blur Radius : {} px", self.get("blur"));
            let alpha_lbl = format!("Window Glass Alpha   : {} / 255", self.get("alpha"));
            canvas.draw_text(18, 82, &blur_lbl, theme.text_primary, w - 180);
            draw_button(canvas, theme, &self.ui, ID_BLUR_DEC, Rect::new(w - 150, 78, 60, 26), "-2", ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_BLUR_INC, Rect::new(w - 84, 78, 60, 26), "+2", ButtonVariant::Operator, 1);

            canvas.draw_text(18, 126, &alpha_lbl, theme.text_primary, w - 180);
            draw_button(canvas, theme, &self.ui, ID_ALPHA_DEC, Rect::new(w - 150, 122, 60, 26), "-12", ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_ALPHA_INC, Rect::new(w - 84, 122, 60, 26), "+12", ButtonVariant::Operator, 1);

            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_FX_RESET,
                Rect::new(18, 178, 180, 28),
                "Reset Defaults",
                ButtonVariant::Danger,
                1,
            );
        } else {
            let kbd_lbl = format!("Keyboard Layout: {}", self.get("kbd"));
            canvas.draw_text(18, 58, &kbd_lbl, theme.accent, w - 36);
            let kw = ((w - 48) / 3).max(70);
            draw_button(canvas, theme, &self.ui, ID_KBD_TRQ, Rect::new(18, 84, kw, 28), "Turkish Q", ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_KBD_TRF, Rect::new(24 + kw, 84, kw, 28), "Turkish F", ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_KBD_US, Rect::new(30 + kw * 2, 84, kw, 28), "US QWERTY", ButtonVariant::Standard, 1);

            let f_lbl = format!("Active Font: {}", self.get("font"));
            canvas.draw_text(18, 124, &f_lbl, theme.text_primary, w - 36);
            draw_button(canvas, theme, &self.ui, ID_FONT_NEXT, Rect::new(18, 148, 180, 28), "Switch Next Font", ButtonVariant::Operator, 1);

            let u_lbl = format!("Active User: {} ({})", self.get("user"), self.get("role"));
            canvas.draw_text(18, 188, &u_lbl, theme.text_muted, w - 36);
            draw_button(canvas, theme, &self.ui, ID_LOCK_NOW, Rect::new(18, 210, 180, 28), "Lock Session", ButtonVariant::Danger, 1);
        }

        draw_divider(canvas, theme, 12, h - 30, w - 24);
        canvas.draw_text(14, h - 22, &self.status, theme.text_muted, w - 28);
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.settings",
            title: "Appearance & Settings",
            width: 520,
            height: 444,
            min_width: 420,
            min_height: 390,
        },
        SettingsWindow::new(),
    )
}
