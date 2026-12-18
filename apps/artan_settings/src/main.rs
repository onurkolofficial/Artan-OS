//! # Artan Appearance & Settings — Standalone Ring 3 `.artapp` Application
//!
//! Live system control panel backed by `.artloc` localization (`libartan::locale`),
//! including dynamic discovery & live switching of `/System/Languages/*.artloc` packs.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::{available_locales, locale_eq, LocaleCatalog, LocaleInfo};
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
const ID_POWER_SAVER_TOG: WidgetId = 29;
const ID_PANEL_BLUR_DEC: WidgetId = 30;
const ID_PANEL_BLUR_INC: WidgetId = 31;
const ID_PANEL_ALPHA_DEC: WidgetId = 32;
const ID_PANEL_ALPHA_INC: WidgetId = 33;
const ID_WIN_BLUR_DEC: WidgetId = 35;
const ID_WIN_BLUR_INC: WidgetId = 36;
const ID_WIN_ALPHA_DEC: WidgetId = 37;
const ID_WIN_ALPHA_INC: WidgetId = 38;
const ID_LNCH_BLUR_DEC: WidgetId = 70;
const ID_LNCH_BLUR_INC: WidgetId = 71;
const ID_LNCH_ALPHA_DEC: WidgetId = 72;
const ID_LNCH_ALPHA_INC: WidgetId = 73;
const ID_FX_RESET: WidgetId = 34;
const ID_LANG_BASE: WidgetId = 60;
const ID_KBD_TRQ: WidgetId = 40;
const ID_KBD_TRF: WidgetId = 41;
const ID_KBD_US: WidgetId = 42;
const ID_FONT_NEXT: WidgetId = 43;
const ID_LOCK_NOW: WidgetId = 44;
const ID_RECOVERY_OPEN: WidgetId = 45;
const ID_SWITCH_USER: WidgetId = 46;
const ID_SIGN_OUT: WidgetId = 47;
const ID_BOOT_LOGIN_TOG: WidgetId = 48;

struct SettingsWindow {
    ui: UiState,
    loc: LocaleCatalog,
    locales: Vec<LocaleInfo>,
    tab: usize,
    cfg: Vec<(String, String)>,
    raw_cfg: String,
    last_sync_ms: u64,
    status: String,
    width: i32,
    height: i32,
}

impl SettingsWindow {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.settings");
        let status = loc.tr("settings.status.synced", "Settings synced with Artan OS");
        let mut s = Self {
            ui: UiState::new(),
            loc,
            locales: available_locales(),
            tab: 0,
            cfg: Vec::new(),
            raw_cfg: String::new(),
            last_sync_ms: 0,
            status,
            width: 520,
            height: 486,
        };
        s.reload();
        s
    }

    fn reload(&mut self) -> bool {
        let raw = sys_config();
        if raw == self.raw_cfg && !self.cfg.is_empty() {
            return false;
        }
        self.raw_cfg = raw;
        self.cfg.clear();
        for line in self.raw_cfg.lines() {
            if let Some((k, v)) = line.split_once('=') {
                self.cfg.push((String::from(k.trim()), String::from(v.trim())));
            }
        }
        self.locales = available_locales();
        true
    }

    fn tab_labels(&self) -> [String; 3] {
        [
            self.loc.tr("settings.tab.appearance", "Appearance"),
            self.loc.tr("settings.tab.effects", "Effects FX"),
            self.loc.tr("settings.tab.system", "System"),
        ]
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
        let fallback = self.loc.tr("settings.status.updated", "Updated");
        self.status = out.lines().next().unwrap_or(&fallback).trim().into();
        self.reload();
    }

    fn dispatch_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;

        let tabs = self.tab_labels();
        let tab_refs = [tabs[0].as_str(), tabs[1].as_str(), tabs[2].as_str()];
        let tab_r = Rect::new(14, 10, (self.width - 28).max(200), 34);
        if let Some(t) = interact_tab_bar(ID_TABS, tab_r, &tab_refs, &mut self.ui, ev) {
            self.tab = t;
            self.reload();
            acted = true;
        } else {
            let w = self.width;
            if self.tab == 0 {
                let hw = ((w - 52) / 2).max(90);
                let pw = ((w - 60) / 3).max(70);
                if self.ui.interact(ID_THEME_DARK, Rect::new(22, 86, hw, 30), ev) {
                    self.apply("theme dark");
                    acted = true;
                } else if self.ui.interact(ID_THEME_LIGHT, Rect::new(30 + hw, 86, hw, 30), ev) {
                    self.apply("theme light");
                    acted = true;
                } else if self.ui.interact(ID_PANEL_TOP, Rect::new(22, 152, pw, 30), ev) {
                    self.apply("panel top");
                    acted = true;
                } else if self.ui.interact(ID_PANEL_BOT, Rect::new(30 + pw, 152, pw, 30), ev) {
                    self.apply("panel bottom");
                    acted = true;
                } else if self.ui.interact(ID_PANEL_BOTH, Rect::new(38 + pw * 2, 152, pw, 30), ev) {
                    self.apply("panel both");
                    acted = true;
                } else if self.ui.interact(ID_FLOAT_TOG, Rect::new(22, 194, w - 44, 30), ev) {
                    let next = if self.get("floating") == "true" {
                        "panel float off"
                    } else {
                        "panel float on"
                    };
                    self.apply(next);
                    acted = true;
                } else if self.ui.interact(ID_DOCK_TOG, Rect::new(22, 230, w - 44, 30), ev) {
                    let next = if self.get("dock") == "icon_only" {
                        "panel dock title"
                    } else {
                        "panel dock icon"
                    };
                    self.apply(next);
                    acted = true;
                } else if self.ui.interact(ID_DOCK_W_FULL, Rect::new(22, 294, hw, 30), ev) {
                    self.apply("panel dockwidth full");
                    acted = true;
                } else if self.ui.interact(ID_DOCK_W_CONTENT, Rect::new(30 + hw, 294, hw, 30), ev) {
                    self.apply("panel dockwidth content");
                    acted = true;
                } else if self.ui.interact(ID_DOCK_A_LEFT, Rect::new(22, 356, pw, 30), ev) {
                    self.apply("panel dockalign left");
                    acted = true;
                } else if self.ui.interact(ID_DOCK_A_CENTER, Rect::new(30 + pw, 356, pw, 30), ev) {
                    self.apply("panel dockalign center");
                    acted = true;
                } else if self.ui.interact(ID_DOCK_A_RIGHT, Rect::new(38 + pw * 2, 356, pw, 30), ev) {
                    self.apply("panel dockalign right");
                    acted = true;
                }
            } else if self.tab == 1 {
                if self.ui.interact(ID_POWER_SAVER_TOG, Rect::new(22, 82, w - 44, 28), ev) {
                    let next = if self.get("power_saver") == "true" {
                        "power balanced"
                    } else {
                        "power powersaver"
                    };
                    self.apply(next);
                    acted = true;
                } else {
                    let groups: [(&str, &str, &str, i32, i32, i32, WidgetId, WidgetId, WidgetId, WidgetId); 3] = [
                        (
                            "panel",
                            "panel_blur",
                            "panel_alpha",
                            8,
                            198,
                            136,
                            ID_PANEL_BLUR_DEC,
                            ID_PANEL_BLUR_INC,
                            ID_PANEL_ALPHA_DEC,
                            ID_PANEL_ALPHA_INC,
                        ),
                        (
                            "window",
                            "window_blur",
                            "window_alpha",
                            8,
                            216,
                            223,
                            ID_WIN_BLUR_DEC,
                            ID_WIN_BLUR_INC,
                            ID_WIN_ALPHA_DEC,
                            ID_WIN_ALPHA_INC,
                        ),
                        (
                            "launcher",
                            "launcher_blur",
                            "launcher_alpha",
                            8,
                            214,
                            310,
                            ID_LNCH_BLUR_DEC,
                            ID_LNCH_BLUR_INC,
                            ID_LNCH_ALPHA_DEC,
                            ID_LNCH_ALPHA_INC,
                        ),
                    ];
                    let mut cmd_to_run: Option<String> = None;
                    for (surf, bkey, akey, bdef, adef, base_y, b_dec, b_inc, a_dec, a_inc) in groups {
                        let bv = self.get_i32(bkey, bdef);
                        let av = self.get_i32(akey, adef);
                        let by = base_y + 19;
                        let ay = base_y + 48;
                        if self.ui.interact(b_dec, Rect::new(w - 154, by, 60, 25), ev) {
                            cmd_to_run = Some(format!("fx {} blur {}", surf, (bv - 2).max(0)));
                            break;
                        } else if self.ui.interact(b_inc, Rect::new(w - 86, by, 60, 25), ev) {
                            cmd_to_run = Some(format!("fx {} blur {}", surf, (bv + 2).min(16)));
                            break;
                        } else if self.ui.interact(a_dec, Rect::new(w - 154, ay, 60, 25), ev) {
                            cmd_to_run = Some(format!("fx {} alpha {}", surf, (av - 12).max(96)));
                            break;
                        } else if self.ui.interact(a_inc, Rect::new(w - 86, ay, 60, 25), ev) {
                            cmd_to_run = Some(format!("fx {} alpha {}", surf, (av + 12).min(255)));
                            break;
                        }
                    }
                    if let Some(cmd) = cmd_to_run {
                        self.apply(&cmd);
                        acted = true;
                    } else if self.ui.interact(ID_FX_RESET, Rect::new(22, 400, 196, 30), ev) {
                        self.apply("fx reset");
                        acted = true;
                    }
                }
            } else {
                // Dynamic `.artloc` language selector buttons (`y = 86`)
                let lcount = self.locales.len().clamp(1, 4);
                let lw = ((w - 44 - (lcount as i32 - 1) * 8) / lcount as i32).max(70);
                let mut picked_lang: Option<String> = None;
                for i in 0..self.locales.len().min(4) {
                    let r = Rect::new(22 + (i as i32) * (lw + 8), 86, lw, 30);
                    if self.ui.interact(ID_LANG_BASE + i as WidgetId, r, ev) {
                        picked_lang = Some(self.locales[i].code.clone());
                    }
                }
                if let Some(code) = picked_lang {
                    self.apply(&format!("lang set {}", code));
                    self.loc.reload();
                    acted = true;
                } else {
                    let kw = ((w - 60) / 3).max(70);
                    if self.ui.interact(ID_KBD_TRQ, Rect::new(22, 152, kw, 30), ev) {
                        self.apply("kbd trq");
                        acted = true;
                    } else if self.ui.interact(ID_KBD_TRF, Rect::new(30 + kw, 152, kw, 30), ev) {
                        self.apply("kbd trf");
                        acted = true;
                    } else if self.ui.interact(ID_KBD_US, Rect::new(38 + kw * 2, 152, kw, 30), ev) {
                        self.apply("kbd us");
                        acted = true;
                    } else if self.ui.interact(ID_FONT_NEXT, Rect::new(22, 218, 200, 30), ev) {
                        self.apply("font next");
                        acted = true;
                    } else if self.ui.interact(ID_BOOT_LOGIN_TOG, Rect::new(22, 286, w - 44, 30), ev) {
                        let next = if self.get("boot_login") == "true" {
                            "session bootlogin off"
                        } else {
                            "session bootlogin on"
                        };
                        self.apply(next);
                        acted = true;
                    } else {
                        let sw3 = ((w - 60) / 3).max(80);
                        if self.ui.interact(ID_LOCK_NOW, Rect::new(22, 326, sw3, 30), ev) {
                            self.apply("lock");
                            acted = true;
                        } else if self.ui.interact(ID_SWITCH_USER, Rect::new(30 + sw3, 326, sw3, 30), ev) {
                            self.apply("switchuser");
                            acted = true;
                        } else if self.ui.interact(ID_SIGN_OUT, Rect::new(38 + sw3 * 2, 326, sw3, 30), ev) {
                            self.apply("logout");
                            acted = true;
                        } else if self.ui.interact(
                            ID_RECOVERY_OPEN,
                            Rect::new(22, 366, (w - 44).max(200), 30),
                            ev,
                        ) {
                            self.apply("recovery enter");
                            acted = true;
                        }
                    }
                }
            }
        }

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for SettingsWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        win.setTitle(&self.loc.tr("settings.title", "Appearance & Settings"));
    }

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

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.reload();
        win.setTitle(&self.loc.tr("settings.title", "Appearance & Settings"));
        self.status = self.loc.tr("settings.status.synced", "Settings synced with Artan OS");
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

    fn onTick(&mut self, _win: &mut ArtanWindow, uptime_ms: u64) -> bool {
        if uptime_ms.saturating_sub(self.last_sync_ms) >= 400 {
            self.last_sync_ms = uptime_ms;
            return self.reload();
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();

        let tabs = self.tab_labels();
        let tab_refs = [tabs[0].as_str(), tabs[1].as_str(), tabs[2].as_str()];
        let tab_r = Rect::new(14, 10, (w - 28).max(200), 34);
        draw_tab_bar(canvas, theme, &self.ui, ID_TABS, tab_r, &tab_refs, self.tab);

        let body = Rect::new(14, 52, (w - 28).max(200), (h - 90).max(120));
        draw_card(canvas, theme, body, 12);

        if self.tab == 0 {
            let lbl_theme = self.loc.tr("settings.theme.section", "System Color Theme:");
            canvas.draw_text(22, 64, &lbl_theme, theme.accent, w - 44);
            let hw = ((w - 52) / 2).max(90);
            let is_light = self.get("theme") == "light";
            let lbl_dark = self.loc.tr("settings.theme.dark", "Artan Dark");
            let lbl_light = self.loc.tr("settings.theme.light", "Artan Light");
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_THEME_DARK,
                Rect::new(22, 86, hw, 30),
                &lbl_dark,
                if !is_light { ButtonVariant::Primary } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_THEME_LIGHT,
                Rect::new(30 + hw, 86, hw, 30),
                &lbl_light,
                if is_light { ButtonVariant::Primary } else { ButtonVariant::Standard },
                1,
            );

            let lbl_panel = self.loc.tr("settings.panel.section", "Panel Layout:");
            canvas.draw_text(22, 130, &lbl_panel, theme.accent, w - 44);
            let pw = ((w - 60) / 3).max(70);
            let pmode = self.get("panel");
            let lbl_top = self.loc.tr("settings.panel.top", "Top Only");
            let lbl_bot = self.loc.tr("settings.panel.bottom", "Bottom Only");
            let lbl_both = self.loc.tr("settings.panel.both", "Top + Bottom");
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_PANEL_TOP,
                Rect::new(22, 152, pw, 30),
                &lbl_top,
                if pmode == "top" { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_PANEL_BOT,
                Rect::new(30 + pw, 152, pw, 30),
                &lbl_bot,
                if pmode == "bottom" { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_PANEL_BOTH,
                Rect::new(38 + pw * 2, 152, pw, 30),
                &lbl_both,
                if pmode == "both" { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );

            let lbl_float = self.loc.tr("settings.panel.floating", "Floating Inset Panels");
            let lbl_compact = self.loc.tr("settings.panel.compact_dock", "Compact Icon-Only Dockbar");
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_FLOAT_TOG,
                Rect::new(22, 194, w - 44, 30),
                &lbl_float,
                self.get("floating") == "true",
            );
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_TOG,
                Rect::new(22, 230, w - 44, 30),
                &lbl_compact,
                self.get("dock") == "icon_only",
            );

            draw_divider(canvas, theme, 22, 266, w - 44);
            let lbl_dw = self.loc.tr("settings.dock.width", "Dockbar Width:");
            let lbl_full = self.loc.tr("settings.dock.full", "Full Width");
            let lbl_cont = self.loc.tr("settings.dock.content", "Fit Content");
            canvas.draw_text(22, 274, &lbl_dw, theme.accent, w - 44);
            let is_content = self.get("dock_width") == "content";
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_W_FULL,
                Rect::new(22, 294, hw, 30),
                &lbl_full,
                if !is_content { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_W_CONTENT,
                Rect::new(30 + hw, 294, hw, 30),
                &lbl_cont,
                if is_content { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );

            let align_lbl = if is_content {
                self.loc.tr("settings.dock.position", "Dockbar Position:")
            } else {
                self.loc.tr("settings.dock.alignment", "Dockbar Icon Alignment:")
            };
            canvas.draw_text(22, 336, &align_lbl, theme.accent, w - 44);
            let dalign = self.get("dock_align");
            let lbl_left = self.loc.tr("settings.align.left", "Left");
            let lbl_center = self.loc.tr("settings.align.center", "Center");
            let lbl_right = self.loc.tr("settings.align.right", "Right");
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_A_LEFT,
                Rect::new(22, 356, pw, 30),
                &lbl_left,
                if dalign == "left" { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_A_CENTER,
                Rect::new(30 + pw, 356, pw, 30),
                &lbl_center,
                if dalign == "center" || dalign.is_empty() {
                    ButtonVariant::Operator
                } else {
                    ButtonVariant::Standard
                },
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_DOCK_A_RIGHT,
                Rect::new(38 + pw * 2, 356, pw, 30),
                &lbl_right,
                if dalign == "right" { ButtonVariant::Operator } else { ButtonVariant::Standard },
                1,
            );
        } else if self.tab == 1 {
            let lbl_fx = self.loc.tr("settings.fx.section", "Artan UI Frosted Glass Engine:");
            canvas.draw_text(22, 60, &lbl_fx, theme.accent, w - 44);

            let power_saver = self.get("power_saver") == "true";
            let lbl_ps = self.loc.tr(
                "settings.fx.power_saver",
                "Power Saver (Disable Blur, Transparency & Shadows)",
            );
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_POWER_SAVER_TOG,
                Rect::new(22, 82, w - 44, 28),
                &lbl_ps,
                power_saver,
            );
            if power_saver {
                let lbl_warn = self.loc.tr(
                    "settings.fx.power_saver_active",
                    "Power Saver active — blur, transparency & shadows paused",
                );
                canvas.draw_text(22, 114, &lbl_warn, theme.warn_amber, w - 44);
            } else {
                draw_divider(canvas, theme, 22, 122, w - 44);
            }

            let surf_groups: [(&str, &str, &str, &str, i32, i32, i32, WidgetId, WidgetId, WidgetId, WidgetId); 3] = [
                (
                    "settings.fx.panels",
                    "Panels",
                    "panel_blur",
                    "panel_alpha",
                    8,
                    198,
                    136,
                    ID_PANEL_BLUR_DEC,
                    ID_PANEL_BLUR_INC,
                    ID_PANEL_ALPHA_DEC,
                    ID_PANEL_ALPHA_INC,
                ),
                (
                    "settings.fx.windows",
                    "Application Windows",
                    "window_blur",
                    "window_alpha",
                    8,
                    216,
                    223,
                    ID_WIN_BLUR_DEC,
                    ID_WIN_BLUR_INC,
                    ID_WIN_ALPHA_DEC,
                    ID_WIN_ALPHA_INC,
                ),
                (
                    "settings.fx.launcher",
                    "Launcher & Start Menu",
                    "launcher_blur",
                    "launcher_alpha",
                    8,
                    214,
                    310,
                    ID_LNCH_BLUR_DEC,
                    ID_LNCH_BLUR_INC,
                    ID_LNCH_ALPHA_DEC,
                    ID_LNCH_ALPHA_INC,
                ),
            ];
            let row_fg = if power_saver {
                theme.text_muted
            } else {
                theme.text_primary
            };
            for (gi, (tkey, tdef, bkey, akey, bdef, adef, base_y, b_dec, b_inc, a_dec, a_inc)) in
                surf_groups.iter().enumerate()
            {
                if gi > 0 {
                    draw_divider(canvas, theme, 22, base_y - 8, w - 44);
                }
                let heading = self.loc.tr(tkey, tdef);
                canvas.draw_text(22, *base_y, &heading, theme.accent, w - 44);

                let bv = self.get_i32(bkey, *bdef);
                let av = self.get_i32(akey, *adef);
                let b_str = format!("{}", bv);
                let a_str = format!("{}", av);
                let pct_str = format!("{}", (av * 100 + 127) / 255);

                let blur_lbl = self.loc.tr_fmt(
                    "settings.fx.blur_row",
                    "Blur Radius : {val} px",
                    &[("val", &b_str)],
                );
                let alpha_lbl = self.loc.tr_fmt(
                    "settings.fx.alpha_row",
                    "Opacity : {pct}% ({val})",
                    &[("pct", &pct_str), ("val", &a_str)],
                );

                let by = base_y + 19;
                let ay = base_y + 48;
                canvas.draw_text(28, by + 4, &blur_lbl, row_fg, w - 194);
                draw_button(canvas, theme, &self.ui, *b_dec, Rect::new(w - 154, by, 60, 25), "-2", ButtonVariant::Standard, 1);
                draw_button(canvas, theme, &self.ui, *b_inc, Rect::new(w - 86, by, 60, 25), "+2", ButtonVariant::Operator, 1);

                canvas.draw_text(28, ay + 4, &alpha_lbl, row_fg, w - 194);
                draw_button(canvas, theme, &self.ui, *a_dec, Rect::new(w - 154, ay, 60, 25), "-12", ButtonVariant::Standard, 1);
                draw_button(canvas, theme, &self.ui, *a_inc, Rect::new(w - 86, ay, 60, 25), "+12", ButtonVariant::Operator, 1);
            }

            draw_divider(canvas, theme, 22, 390, w - 44);
            let lbl_reset = self.loc.tr("settings.fx.reset", "Reset Defaults");
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_FX_RESET,
                Rect::new(22, 400, 196, 30),
                &lbl_reset,
                ButtonVariant::Danger,
                1,
            );
        } else {
            // Live `.artloc` System Language Selector
            let cur_code = self.get("lang");
            let cur_name = self.get("lang_name");
            let lang_disp = if cur_name.is_empty() {
                String::from(self.loc.locale())
            } else {
                format!("{} ({})", cur_name, cur_code)
            };
            let lang_lbl = self.loc.tr_fmt(
                "settings.system.language",
                "System Language: {lang}",
                &[("lang", &lang_disp)],
            );
            canvas.draw_text(22, 64, &lang_lbl, theme.accent, w - 44);

            let lcount = self.locales.len().clamp(1, 4);
            let lw = ((w - 44 - (lcount as i32 - 1) * 8) / lcount as i32).max(70);
            for (i, info) in self.locales.iter().take(4).enumerate() {
                let r = Rect::new(22 + (i as i32) * (lw + 8), 86, lw, 30);
                let is_active = locale_eq(&info.code, self.loc.locale());
                let btn_txt = format!("{} ({})", info.name, info.code);
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_LANG_BASE + i as WidgetId,
                    r,
                    &btn_txt,
                    if is_active { ButtonVariant::Primary } else { ButtonVariant::Standard },
                    1,
                );
            }

            let kbd_lbl = self.loc.tr_fmt(
                "settings.system.keyboard",
                "Keyboard Layout: {kbd}",
                &[("kbd", self.get("kbd"))],
            );
            canvas.draw_text(22, 130, &kbd_lbl, theme.accent, w - 44);
            let kw = ((w - 60) / 3).max(70);
            let lbl_trq = self.loc.tr("settings.system.kbd_trq", "Turkish Q");
            let lbl_trf = self.loc.tr("settings.system.kbd_trf", "Turkish F");
            let lbl_us = self.loc.tr("settings.system.kbd_us", "US QWERTY");
            draw_button(canvas, theme, &self.ui, ID_KBD_TRQ, Rect::new(22, 152, kw, 30), &lbl_trq, ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_KBD_TRF, Rect::new(30 + kw, 152, kw, 30), &lbl_trf, ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_KBD_US, Rect::new(38 + kw * 2, 152, kw, 30), &lbl_us, ButtonVariant::Standard, 1);

            let f_lbl = self.loc.tr_fmt(
                "settings.system.font",
                "Active Font: {font}",
                &[("font", self.get("font"))],
            );
            let lbl_fnext = self.loc.tr("settings.system.font_next", "Switch Next Font");
            canvas.draw_text(22, 196, &f_lbl, theme.text_primary, w - 44);
            draw_button(canvas, theme, &self.ui, ID_FONT_NEXT, Rect::new(22, 218, 200, 30), &lbl_fnext, ButtonVariant::Operator, 1);

            draw_divider(canvas, theme, 22, 258, w - 44);
            let u_lbl = self.loc.tr_fmt(
                "settings.system.user",
                "Active User: {user} ({role})",
                &[("user", self.get("user")), ("role", self.get("role"))],
            );
            let lbl_boot_login = self.loc.tr(
                "settings.system.boot_login",
                "Require Sign-In Screen on Boot",
            );
            let lbl_lock = self.loc.tr("settings.system.lock", "Lock");
            let lbl_switch = self.loc.tr("settings.system.switch_user", "Switch User");
            let lbl_signout = self.loc.tr("settings.system.sign_out", "Sign Out");
            let lbl_rec = self.loc.tr("settings.system.recovery", "Kernel Recovery Tools");
            canvas.draw_text(22, 266, &u_lbl, theme.text_muted, w - 44);
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_BOOT_LOGIN_TOG,
                Rect::new(22, 286, w - 44, 30),
                &lbl_boot_login,
                self.get("boot_login") == "true",
            );
            let sw3 = ((w - 60) / 3).max(80);
            draw_button(canvas, theme, &self.ui, ID_LOCK_NOW, Rect::new(22, 326, sw3, 30), &lbl_lock, ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_SWITCH_USER, Rect::new(30 + sw3, 326, sw3, 30), &lbl_switch, ButtonVariant::Operator, 1);
            draw_button(canvas, theme, &self.ui, ID_SIGN_OUT, Rect::new(38 + sw3 * 2, 326, sw3, 30), &lbl_signout, ButtonVariant::Danger, 1);
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_RECOVERY_OPEN,
                Rect::new(22, 366, (w - 44).max(200), 30),
                &lbl_rec,
                ButtonVariant::Standard,
                1,
            );
        }

        draw_divider(canvas, theme, 16, h - 30, w - 32);
        canvas.draw_text(18, h - 22, &self.status, theme.text_muted, w - 36);
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.settings",
            title: "Appearance & Settings",
            width: 520,
            height: 486,
            min_width: 460,
            min_height: 472,
        },
        SettingsWindow::new(),
    )
}
