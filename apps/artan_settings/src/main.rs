//! # Artan Appearance & Settings (`settings.artapp` — Artan UI CSD)
//!
//! Modern Client-Side Decorated (`HIDE_TITLEBAR`) system control panel with integrated
//! 4-tab Chrome-style header (`Appearance`, `Effects FX`, `Display & Audio`, `System`),
//! live Display Resolution switching (`1024x768`..`1920x1080`), hardware DMA Audio volume,
//! per-surface glass FX, Power Saver override, dynamic `.artloc` language packs, and free-area dragging.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::{available_locales, locale_eq, LocaleCatalog, LocaleInfo};
use libartan::{audio_play_tone, cursor_kind, exec_shell, sys_config};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_progress_bar, draw_toggle, AppHandler, ArtanApp,
    ArtanWindow, ButtonVariant, Canvas, Color, CsdAction, CsdState, DragRegionState, PointerEvent,
    Rect, Theme, UiState, WidgetId, WindowConfig, BUTTON_HEIGHT, BUTTON_HEIGHT_COMPACT,
    CSD_HEADER_H, TOGGLE_HEIGHT,
};

libartan::entry_point!(run);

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

// Display & Audio Tab
const ID_RES_1024: WidgetId = 80;
const ID_RES_1280: WidgetId = 81;
const ID_RES_1600: WidgetId = 82;
const ID_RES_1920: WidgetId = 83;
const ID_NIGHT_TOG: WidgetId = 84;
const ID_BRIGHT_70: WidgetId = 85;
const ID_BRIGHT_85: WidgetId = 86;
const ID_BRIGHT_100: WidgetId = 87;
const ID_AUD_VOLDN: WidgetId = 88;
const ID_AUD_VOLUP: WidgetId = 89;
const ID_AUD_MUTE: WidgetId = 90;
const ID_AUD_CHIME: WidgetId = 91;

// System Tab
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
    csd: CsdState,
    drag: DragRegionState,
    loc: LocaleCatalog,
    locales: Vec<LocaleInfo>,
    tab: usize,
    cfg: Vec<(String, String)>,
    raw_cfg: String,
    audio_vol: u8,
    audio_muted: bool,
    display_info: String,
    audio_info: String,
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
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            loc,
            locales: available_locales(),
            tab: 0,
            cfg: Vec::new(),
            raw_cfg: String::new(),
            audio_vol: 80,
            audio_muted: false,
            display_info: String::from("1280x720"),
            audio_info: String::from("Hardware DMA Audio"),
            last_sync_ms: 0,
            status,
            width: 580,
            height: 526,
        };
        s.reload();
        s.refresh_hw_status();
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

    fn refresh_hw_status(&mut self) {
        let disp = exec_shell("display");
        if let Some(first) = disp.lines().next() {
            self.display_info = String::from(first.trim());
        }
        let aud = exec_shell("audio");
        if let Some(first) = aud.lines().next() {
            self.audio_info = String::from(first.trim());
        }
        for line in aud.lines() {
            if let Some(p) = line.find("Volume") {
                for tok in line[p..].split(|c: char| !c.is_ascii_digit()) {
                    if let Ok(v) = tok.parse::<u8>() {
                        if v <= 100 {
                            self.audio_vol = v;
                            break;
                        }
                    }
                }
            }
            if line.contains("Muted: Yes") || line.contains("Muted=Yes") {
                self.audio_muted = true;
            } else if line.contains("Muted: No") || line.contains("Muted=No") {
                self.audio_muted = false;
            }
        }
    }

    fn tab_labels(&self) -> [String; 4] {
        [
            self.loc.tr("settings.tab.appearance", "Appearance"),
            self.loc.tr("settings.tab.effects", "Effects FX"),
            self.loc.tr("settings.tab.display", "Display & Audio"),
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
        if cmd.starts_with("display") || cmd.starts_with("audio") {
            self.refresh_hw_status();
        }
    }

    fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if let CsdAction::TabSelected(t) =
            self.csd.interact_tabs(win, &mut self.ui, ev, 4, false, false)
        {
            self.tab = t;
            self.reload();
            if self.tab == 2 {
                self.refresh_hw_status();
            }
            let _ = self.ui.finish(ev);
            return true;
        }

        let mut acted = false;
        let mut hit_rects: Vec<Rect> = Vec::new();
        let w = self.width;
        let y0 = CSD_HEADER_H + 14;
        let body = Rect::new(14, y0, (w - 28).max(200), (self.height - y0 - 36).max(160));

        if self.tab == 0 {
            let hw = ((w - 56) / 2).max(90);
            let pw = ((w - 64) / 3).max(70);
            let r_dark = Rect::new(24, y0 + 34, hw, BUTTON_HEIGHT);
            let r_light = Rect::new(32 + hw, y0 + 34, hw, BUTTON_HEIGHT);
            let r_ptop = Rect::new(24, y0 + 102, pw, BUTTON_HEIGHT);
            let r_pbot = Rect::new(32 + pw, y0 + 102, pw, BUTTON_HEIGHT);
            let r_pboth = Rect::new(40 + pw * 2, y0 + 102, pw, BUTTON_HEIGHT);
            let r_float = Rect::new(24, y0 + 146, w - 48, TOGGLE_HEIGHT);
            let r_dock = Rect::new(24, y0 + 198, w - 48, TOGGLE_HEIGHT);
            let r_dwf = Rect::new(24, y0 + 280, hw, BUTTON_HEIGHT);
            let r_dwc = Rect::new(32 + hw, y0 + 280, hw, BUTTON_HEIGHT);
            let r_dal = Rect::new(24, y0 + 346, pw, BUTTON_HEIGHT);
            let r_dac = Rect::new(32 + pw, y0 + 346, pw, BUTTON_HEIGHT);
            let r_dar = Rect::new(40 + pw * 2, y0 + 346, pw, BUTTON_HEIGHT);
            hit_rects.extend_from_slice(&[
                r_dark, r_light, r_ptop, r_pbot, r_pboth, r_float, r_dock, r_dwf, r_dwc, r_dal,
                r_dac, r_dar,
            ]);

            if self.ui.interact(ID_THEME_DARK, r_dark, ev) {
                self.apply("theme dark");
                acted = true;
            } else if self.ui.interact(ID_THEME_LIGHT, r_light, ev) {
                self.apply("theme light");
                acted = true;
            } else if self.ui.interact(ID_PANEL_TOP, r_ptop, ev) {
                self.apply("panel top");
                acted = true;
            } else if self.ui.interact(ID_PANEL_BOT, r_pbot, ev) {
                self.apply("panel bottom");
                acted = true;
            } else if self.ui.interact(ID_PANEL_BOTH, r_pboth, ev) {
                self.apply("panel both");
                acted = true;
            } else if self.ui.interact(ID_FLOAT_TOG, r_float, ev) {
                self.apply(if self.get("floating") == "true" { "panel float off" } else { "panel float on" });
                acted = true;
            } else if self.ui.interact(ID_DOCK_TOG, r_dock, ev) {
                self.apply(if self.get("dock") == "icon_only" { "panel dock title" } else { "panel dock icon" });
                acted = true;
            } else if self.ui.interact(ID_DOCK_W_FULL, r_dwf, ev) {
                self.apply("panel dockwidth full");
                acted = true;
            } else if self.ui.interact(ID_DOCK_W_CONTENT, r_dwc, ev) {
                self.apply("panel dockwidth content");
                acted = true;
            } else if self.ui.interact(ID_DOCK_A_LEFT, r_dal, ev) {
                self.apply("panel dockalign left");
                acted = true;
            } else if self.ui.interact(ID_DOCK_A_CENTER, r_dac, ev) {
                self.apply("panel dockalign center");
                acted = true;
            } else if self.ui.interact(ID_DOCK_A_RIGHT, r_dar, ev) {
                self.apply("panel dockalign right");
                acted = true;
            }
        } else if self.tab == 1 {
            let r_ps = Rect::new(24, y0 + 32, w - 48, TOGGLE_HEIGHT);
            hit_rects.push(r_ps);
            if self.ui.interact(ID_POWER_SAVER_TOG, r_ps, ev) {
                self.apply(if self.get("power_saver") == "true" { "power balanced" } else { "power powersaver" });
                acted = true;
            } else {
                let groups: [(&str, &str, &str, i32, i32, i32, WidgetId, WidgetId, WidgetId, WidgetId); 3] = [
                    ("panel", "panel_blur", "panel_alpha", 8, 198, y0 + 100, ID_PANEL_BLUR_DEC, ID_PANEL_BLUR_INC, ID_PANEL_ALPHA_DEC, ID_PANEL_ALPHA_INC),
                    ("window", "window_blur", "window_alpha", 8, 216, y0 + 194, ID_WIN_BLUR_DEC, ID_WIN_BLUR_INC, ID_WIN_ALPHA_DEC, ID_WIN_ALPHA_INC),
                    ("launcher", "launcher_blur", "launcher_alpha", 8, 214, y0 + 288, ID_LNCH_BLUR_DEC, ID_LNCH_BLUR_INC, ID_LNCH_ALPHA_DEC, ID_LNCH_ALPHA_INC),
                ];
                let mut cmd_to_run: Option<String> = None;
                for (surf, bkey, akey, bdef, adef, base_y, b_dec, b_inc, a_dec, a_inc) in groups {
                    let bv = self.get_i32(bkey, bdef);
                    let av = self.get_i32(akey, adef);
                    let r_bd = Rect::new(w - 156, base_y + 18, 60, BUTTON_HEIGHT_COMPACT);
                    let r_bi = Rect::new(w - 88, base_y + 18, 60, BUTTON_HEIGHT_COMPACT);
                    let r_ad = Rect::new(w - 156, base_y + 52, 60, BUTTON_HEIGHT_COMPACT);
                    let r_ai = Rect::new(w - 88, base_y + 52, 60, BUTTON_HEIGHT_COMPACT);
                    hit_rects.extend_from_slice(&[r_bd, r_bi, r_ad, r_ai]);
                    if self.ui.interact(b_dec, r_bd, ev) {
                        cmd_to_run = Some(format!("fx {} blur {}", surf, (bv - 2).max(0)));
                        break;
                    } else if self.ui.interact(b_inc, r_bi, ev) {
                        cmd_to_run = Some(format!("fx {} blur {}", surf, (bv + 2).min(16)));
                        break;
                    } else if self.ui.interact(a_dec, r_ad, ev) {
                        cmd_to_run = Some(format!("fx {} alpha {}", surf, (av - 12).max(96)));
                        break;
                    } else if self.ui.interact(a_inc, r_ai, ev) {
                        cmd_to_run = Some(format!("fx {} alpha {}", surf, (av + 12).min(255)));
                        break;
                    }
                }
                let r_rst = Rect::new(24, y0 + 384, 196, BUTTON_HEIGHT);
                hit_rects.push(r_rst);
                if let Some(cmd) = cmd_to_run {
                    self.apply(&cmd);
                    acted = true;
                } else if self.ui.interact(ID_FX_RESET, r_rst, ev) {
                    self.apply("fx reset");
                    acted = true;
                }
            }
        } else if self.tab == 2 {
            // Display Modesetting + Hardware DMA Audio
            let rw = ((w - 72) / 4).max(80);
            let res_btns = [
                (ID_RES_1024, "display mode 1024x768", Rect::new(24, y0 + 58, rw, 32)),
                (ID_RES_1280, "display mode 1280x720", Rect::new(32 + rw, y0 + 58, rw, 32)),
                (ID_RES_1600, "display mode 1600x900", Rect::new(40 + rw * 2, y0 + 58, rw, 32)),
                (ID_RES_1920, "display mode 1920x1080", Rect::new(48 + rw * 3, y0 + 58, rw, 32)),
            ];
            for &(id, cmd, r) in &res_btns {
                hit_rects.push(r);
                if self.ui.interact(id, r, ev) {
                    self.apply(cmd);
                    acted = true;
                }
            }
            let r_nl = Rect::new(24, y0 + 102, w - 48, TOGGLE_HEIGHT);
            let bw = ((w - 64) / 3).max(80);
            let r_b70 = Rect::new(24, y0 + 158, bw, BUTTON_HEIGHT);
            let r_b85 = Rect::new(32 + bw, y0 + 158, bw, BUTTON_HEIGHT);
            let r_b100 = Rect::new(40 + bw * 2, y0 + 158, bw, BUTTON_HEIGHT);
            hit_rects.extend_from_slice(&[r_nl, r_b70, r_b85, r_b100]);
            if self.ui.interact(ID_NIGHT_TOG, r_nl, ev) {
                self.apply("display night toggle");
                acted = true;
            } else if self.ui.interact(ID_BRIGHT_70, r_b70, ev) {
                self.apply("display bright 70");
                acted = true;
            } else if self.ui.interact(ID_BRIGHT_85, r_b85, ev) {
                self.apply("display bright 85");
                acted = true;
            } else if self.ui.interact(ID_BRIGHT_100, r_b100, ev) {
                self.apply("display bright 100");
                acted = true;
            }

            let ay = y0 + 270;
            let aw = ((w - 72) / 4).max(80);
            let r_vd = Rect::new(24, ay, aw, 32);
            let r_vu = Rect::new(32 + aw, ay, aw, 32);
            let r_mt = Rect::new(40 + aw * 2, ay, aw, 32);
            let r_ch = Rect::new(48 + aw * 3, ay, aw, 32);
            hit_rects.extend_from_slice(&[r_vd, r_vu, r_mt, r_ch]);
            if self.ui.interact(ID_AUD_VOLDN, r_vd, ev) {
                self.audio_vol = self.audio_vol.saturating_sub(10);
                let c = format!("audio volume {}", self.audio_vol);
                self.apply(&c);
                acted = true;
            } else if self.ui.interact(ID_AUD_VOLUP, r_vu, ev) {
                self.audio_vol = (self.audio_vol + 10).min(100);
                let c = format!("audio volume {}", self.audio_vol);
                self.apply(&c);
                acted = true;
            } else if self.ui.interact(ID_AUD_MUTE, r_mt, ev) {
                self.audio_muted = !self.audio_muted;
                self.apply(if self.audio_muted { "audio mute on" } else { "audio mute off" });
                acted = true;
            } else if self.ui.interact(ID_AUD_CHIME, r_ch, ev) {
                let _ = audio_play_tone(587, 140);
                let _ = audio_play_tone(880, 180);
                self.status = String::from("Played hardware DMA audio test chime");
                acted = true;
            }
        } else {
            // System Tab
            let lcount = self.locales.len().clamp(1, 4);
            let lw = ((w - 48 - (lcount as i32 - 1) * 8) / lcount as i32).max(70);
            let mut picked_lang: Option<String> = None;
            for i in 0..self.locales.len().min(4) {
                let r = Rect::new(24 + (i as i32) * (lw + 8), y0 + 34, lw, BUTTON_HEIGHT);
                hit_rects.push(r);
                if self.ui.interact(ID_LANG_BASE + i as WidgetId, r, ev) {
                    picked_lang = Some(self.locales[i].code.clone());
                }
            }
            if let Some(code) = picked_lang {
                self.apply(&format!("lang set {}", code));
                self.loc.reload();
                acted = true;
            } else {
                let kw = ((w - 64) / 3).max(70);
                let r_trq = Rect::new(24, y0 + 102, kw, BUTTON_HEIGHT);
                let r_trf = Rect::new(32 + kw, y0 + 102, kw, BUTTON_HEIGHT);
                let r_us = Rect::new(40 + kw * 2, y0 + 102, kw, BUTTON_HEIGHT);
                let r_font = Rect::new(24, y0 + 170, 200, BUTTON_HEIGHT);
                let r_bl = Rect::new(24, y0 + 238, w - 48, TOGGLE_HEIGHT);
                let r_lock = Rect::new(24, y0 + 292, kw, BUTTON_HEIGHT);
                let r_sw = Rect::new(32 + kw, y0 + 292, kw, BUTTON_HEIGHT);
                let r_so = Rect::new(40 + kw * 2, y0 + 292, kw, BUTTON_HEIGHT);
                let r_rec = Rect::new(24, y0 + 334, (w - 48).max(200), BUTTON_HEIGHT);
                hit_rects.extend_from_slice(&[
                    r_trq, r_trf, r_us, r_font, r_bl, r_lock, r_sw, r_so, r_rec,
                ]);

                if self.ui.interact(ID_KBD_TRQ, r_trq, ev) {
                    self.apply("kbd trq");
                    acted = true;
                } else if self.ui.interact(ID_KBD_TRF, r_trf, ev) {
                    self.apply("kbd trf");
                    acted = true;
                } else if self.ui.interact(ID_KBD_US, r_us, ev) {
                    self.apply("kbd us");
                    acted = true;
                } else if self.ui.interact(ID_FONT_NEXT, r_font, ev) {
                    self.apply("font next");
                    acted = true;
                } else if self.ui.interact(ID_BOOT_LOGIN_TOG, r_bl, ev) {
                    self.apply(if self.get("boot_login") == "true" { "session bootlogin off" } else { "session bootlogin on" });
                    acted = true;
                } else if self.ui.interact(ID_LOCK_NOW, r_lock, ev) {
                    self.apply("lock");
                    acted = true;
                } else if self.ui.interact(ID_SWITCH_USER, r_sw, ev) {
                    self.apply("switchuser");
                    acted = true;
                } else if self.ui.interact(ID_SIGN_OUT, r_so, ev) {
                    self.apply("logout");
                    acted = true;
                } else if self.ui.interact(ID_RECOVERY_OPEN, r_rec, ev) {
                    self.apply("recovery enter");
                    acted = true;
                }
            }
        }

        // Empty body space allows free-area window dragging!
        if self.drag.interact(win, body, ev, &hit_rects, false) {
            let _ = self.ui.finish(ev);
            return true;
        }

        win.setCursor(if self.ui.hovered.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for SettingsWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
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

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.dispatch_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, uptime_ms: u64) -> bool {
        if uptime_ms.saturating_sub(self.last_sync_ms) >= 500 {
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
        CsdState::draw_tabs(
            canvas,
            theme,
            &self.ui,
            &[tabs[0].as_str(), tabs[1].as_str(), tabs[2].as_str(), tabs[3].as_str()],
            self.tab,
            false,
            false,
        );

        let y0 = CSD_HEADER_H + 14;
        let body = Rect::new(14, y0, (w - 28).max(200), (h - y0 - 36).max(160));
        draw_card(canvas, theme, body, 12);

        if self.tab == 0 {
            canvas.draw_text(24, y0 + 12, &self.loc.tr("settings.theme.section", "System Color Theme:"), theme.accent, w - 48);
            let hw = ((w - 56) / 2).max(90);
            let is_light = self.get("theme") == "light";
            draw_button(canvas, theme, &self.ui, ID_THEME_DARK, Rect::new(24, y0 + 34, hw, BUTTON_HEIGHT), &self.loc.tr("settings.theme.dark", "Artan Dark"), if !is_light { ButtonVariant::Primary } else { ButtonVariant::Standard }, 1);
            draw_button(canvas, theme, &self.ui, ID_THEME_LIGHT, Rect::new(32 + hw, y0 + 34, hw, BUTTON_HEIGHT), &self.loc.tr("settings.theme.light", "Artan Light"), if is_light { ButtonVariant::Primary } else { ButtonVariant::Standard }, 1);

            canvas.draw_text(24, y0 + 80, &self.loc.tr("settings.panel.section", "Panel Layout:"), theme.accent, w - 48);
            let pw = ((w - 64) / 3).max(70);
            let pmode = self.get("panel");
            draw_button(canvas, theme, &self.ui, ID_PANEL_TOP, Rect::new(24, y0 + 102, pw, BUTTON_HEIGHT), &self.loc.tr("settings.panel.top", "Top Only"), if pmode == "top" { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);
            draw_button(canvas, theme, &self.ui, ID_PANEL_BOT, Rect::new(32 + pw, y0 + 102, pw, BUTTON_HEIGHT), &self.loc.tr("settings.panel.bottom", "Bottom Only"), if pmode == "bottom" { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);
            draw_button(canvas, theme, &self.ui, ID_PANEL_BOTH, Rect::new(40 + pw * 2, y0 + 102, pw, BUTTON_HEIGHT), &self.loc.tr("settings.panel.both", "Top + Bottom"), if pmode == "both" { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);

            draw_toggle(canvas, theme, &self.ui, ID_FLOAT_TOG, Rect::new(24, y0 + 146, w - 48, TOGGLE_HEIGHT), &self.loc.tr("settings.panel.floating", "Floating Inset Panels"), self.get("floating") == "true");
            draw_toggle(canvas, theme, &self.ui, ID_DOCK_TOG, Rect::new(24, y0 + 198, w - 48, TOGGLE_HEIGHT), &self.loc.tr("settings.panel.compact_dock", "Compact Icon-Only Dockbar"), self.get("dock") == "icon_only");

            draw_divider(canvas, theme, 24, y0 + 252, w - 48);
            canvas.draw_text(24, y0 + 260, &self.loc.tr("settings.dock.width", "Dockbar Width:"), theme.accent, w - 48);
            let is_content = self.get("dock_width") == "content";
            draw_button(canvas, theme, &self.ui, ID_DOCK_W_FULL, Rect::new(24, y0 + 280, hw, BUTTON_HEIGHT), &self.loc.tr("settings.dock.full", "Full Width"), if !is_content { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);
            draw_button(canvas, theme, &self.ui, ID_DOCK_W_CONTENT, Rect::new(32 + hw, y0 + 280, hw, BUTTON_HEIGHT), &self.loc.tr("settings.dock.content", "Fit Content"), if is_content { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);

            let align_lbl = if is_content {
                self.loc.tr("settings.dock.position", "Dockbar Position:")
            } else {
                self.loc.tr("settings.dock.alignment", "Dockbar Icon Alignment:")
            };
            canvas.draw_text(24, y0 + 324, &align_lbl, theme.accent, w - 48);
            let dalign = self.get("dock_align");
            draw_button(canvas, theme, &self.ui, ID_DOCK_A_LEFT, Rect::new(24, y0 + 346, pw, BUTTON_HEIGHT), &self.loc.tr("settings.align.left", "Left"), if dalign == "left" { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);
            draw_button(canvas, theme, &self.ui, ID_DOCK_A_CENTER, Rect::new(32 + pw, y0 + 346, pw, BUTTON_HEIGHT), &self.loc.tr("settings.align.center", "Center"), if dalign == "center" || dalign.is_empty() { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);
            draw_button(canvas, theme, &self.ui, ID_DOCK_A_RIGHT, Rect::new(40 + pw * 2, y0 + 346, pw, BUTTON_HEIGHT), &self.loc.tr("settings.align.right", "Right"), if dalign == "right" { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);
        } else if self.tab == 1 {
            canvas.draw_text(24, y0 + 10, &self.loc.tr("settings.fx.section", "Artan UI Frosted Glass Engine:"), theme.accent, w - 48);
            let power_saver = self.get("power_saver") == "true";
            draw_toggle(canvas, theme, &self.ui, ID_POWER_SAVER_TOG, Rect::new(24, y0 + 32, w - 48, TOGGLE_HEIGHT), &self.loc.tr("settings.fx.power_saver", "Power Saver (Disable Blur, Transparency & Shadows)"), power_saver);
            if power_saver {
                canvas.draw_text(24, y0 + 80, &self.loc.tr("settings.fx.power_saver_active", "Power Saver active — blur, transparency & shadows paused"), theme.warn_amber, w - 48);
            } else {
                draw_divider(canvas, theme, 24, y0 + 88, w - 48);
            }

            let surf_groups: [(&str, &str, &str, &str, i32, i32, i32, WidgetId, WidgetId, WidgetId, WidgetId); 3] = [
                ("settings.fx.panels", "Panels", "panel_blur", "panel_alpha", 8, 198, y0 + 100, ID_PANEL_BLUR_DEC, ID_PANEL_BLUR_INC, ID_PANEL_ALPHA_DEC, ID_PANEL_ALPHA_INC),
                ("settings.fx.windows", "Application Windows", "window_blur", "window_alpha", 10, 196, y0 + 194, ID_WIN_BLUR_DEC, ID_WIN_BLUR_INC, ID_WIN_ALPHA_DEC, ID_WIN_ALPHA_INC),
                ("settings.fx.launcher", "Launcher & Start Menu", "launcher_blur", "launcher_alpha", 8, 214, y0 + 288, ID_LNCH_BLUR_DEC, ID_LNCH_BLUR_INC, ID_LNCH_ALPHA_DEC, ID_LNCH_ALPHA_INC),
            ];
            for (title_k, title_def, bkey, akey, bdef, adef, base_y, b_dec, b_inc, a_dec, a_inc) in surf_groups {
                let title = self.loc.tr(title_k, title_def);
                canvas.draw_text(24, base_y, &title, theme.accent, w - 48);
                let bv = self.get_i32(bkey, bdef);
                let av = self.get_i32(akey, adef);
                let pct = ((av * 100) / 255).clamp(0, 100);
                let b_s = format!("{}", bv);
                let a_s = format!("{}", av);
                let p_s = format!("{}", pct);
                let lbl_b = self.loc.tr_fmt("settings.fx.blur_row", "Blur Radius : {val} px", &[("val", &b_s)]);
                let lbl_a = self.loc.tr_fmt("settings.fx.alpha_row", "Opacity : {pct}% ({val})", &[("pct", &p_s), ("val", &a_s)]);
                canvas.draw_text(28, base_y + 24, &lbl_b, theme.text_primary, w - 196);
                draw_button(canvas, theme, &self.ui, b_dec, Rect::new(w - 156, base_y + 18, 60, BUTTON_HEIGHT_COMPACT), "-2", ButtonVariant::Standard, 1);
                draw_button(canvas, theme, &self.ui, b_inc, Rect::new(w - 88, base_y + 18, 60, BUTTON_HEIGHT_COMPACT), "+2", ButtonVariant::Standard, 1);
                canvas.draw_text(28, base_y + 58, &lbl_a, theme.text_primary, w - 196);
                draw_button(canvas, theme, &self.ui, a_dec, Rect::new(w - 156, base_y + 52, 60, BUTTON_HEIGHT_COMPACT), "-12", ButtonVariant::Standard, 1);
                draw_button(canvas, theme, &self.ui, a_inc, Rect::new(w - 88, base_y + 52, 60, BUTTON_HEIGHT_COMPACT), "+12", ButtonVariant::Standard, 1);
            }
            draw_button(canvas, theme, &self.ui, ID_FX_RESET, Rect::new(24, y0 + 384, 196, BUTTON_HEIGHT), &self.loc.tr("settings.fx.reset", "Reset Defaults"), ButtonVariant::Standard, 1);
        } else if self.tab == 2 {
            canvas.draw_text(24, y0 + 12, "Display Resolution & Modesetting (BGA / VMSVGA):", theme.accent, w - 48);
            canvas.draw_text(24, y0 + 34, &self.display_info, theme.text_muted, w - 48);
            let rw = ((w - 72) / 4).max(80);
            let modes = [
                (ID_RES_1024, "1024x768"),
                (ID_RES_1280, "1280x720"),
                (ID_RES_1600, "1600x900"),
                (ID_RES_1920, "1920x1080"),
            ];
            for (i, &(id, lbl)) in modes.iter().enumerate() {
                let active = self.display_info.contains(lbl);
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    id,
                    Rect::new(24 + (i as i32) * (rw + 8), y0 + 58, rw, BUTTON_HEIGHT),
                    lbl,
                    if active { ButtonVariant::Primary } else { ButtonVariant::Standard },
                    1,
                );
            }

            draw_toggle(canvas, theme, &self.ui, ID_NIGHT_TOG, Rect::new(24, y0 + 102, w - 48, TOGGLE_HEIGHT), "Night Light (Warm Eye Comfort)", self.display_info.contains("NightLight=ON"));
            let bw = ((w - 64) / 3).max(80);
            draw_button(canvas, theme, &self.ui, ID_BRIGHT_70, Rect::new(24, y0 + 158, bw, BUTTON_HEIGHT), "Brightness 70%", ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_BRIGHT_85, Rect::new(32 + bw, y0 + 158, bw, BUTTON_HEIGHT), "Brightness 85%", ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_BRIGHT_100, Rect::new(40 + bw * 2, y0 + 158, bw, BUTTON_HEIGHT), "Brightness 100%", ButtonVariant::Operator, 1);

            draw_divider(canvas, theme, 24, y0 + 202, w - 48);
            canvas.draw_text(24, y0 + 212, "Hardware Audio Output (Intel HDA / AC'97 DMA):", theme.accent, w - 48);
            canvas.draw_text(24, y0 + 234, &self.audio_info, theme.text_muted, w - 210);
            draw_progress_bar(
                canvas,
                theme,
                Rect::new(w - 180, y0 + 236, 154, 12),
                if self.audio_muted { 0 } else { self.audio_vol },
                if self.audio_muted { theme.danger_red } else { theme.accent },
            );

            let aw = ((w - 72) / 4).max(80);
            draw_button(canvas, theme, &self.ui, ID_AUD_VOLDN, Rect::new(24, y0 + 270, aw, BUTTON_HEIGHT), "Vol -10%", ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_AUD_VOLUP, Rect::new(32 + aw, y0 + 270, aw, BUTTON_HEIGHT), "Vol +10%", ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_AUD_MUTE, Rect::new(40 + aw * 2, y0 + 270, aw, BUTTON_HEIGHT), if self.audio_muted { "Unmute" } else { "Mute" }, if self.audio_muted { ButtonVariant::Danger } else { ButtonVariant::Standard }, 1);
            draw_button(canvas, theme, &self.ui, ID_AUD_CHIME, Rect::new(48 + aw * 3, y0 + 270, aw, BUTTON_HEIGHT), "Test Chime", ButtonVariant::Primary, 1);
        } else {
            let cur_lang = self.get("lang");
            canvas.draw_text(24, y0 + 12, &self.loc.tr_fmt("settings.system.language", "System Language: {lang}", &[("lang", cur_lang)]), theme.accent, w - 48);
            let lcount = self.locales.len().clamp(1, 4);
            let lw = ((w - 48 - (lcount as i32 - 1) * 8) / lcount as i32).max(70);
            for (i, loc_info) in self.locales.iter().take(4).enumerate() {
                let is_act = locale_eq(cur_lang, &loc_info.code);
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_LANG_BASE + i as WidgetId,
                    Rect::new(24 + (i as i32) * (lw + 8), y0 + 34, lw, BUTTON_HEIGHT),
                    &loc_info.name,
                    if is_act { ButtonVariant::Primary } else { ButtonVariant::Standard },
                    1,
                );
            }

            let cur_kbd = self.get("kbd");
            canvas.draw_text(24, y0 + 80, &self.loc.tr_fmt("settings.system.keyboard", "Keyboard Layout: {kbd}", &[("kbd", cur_kbd)]), theme.accent, w - 48);
            let kw = ((w - 64) / 3).max(70);
            draw_button(canvas, theme, &self.ui, ID_KBD_TRQ, Rect::new(24, y0 + 102, kw, BUTTON_HEIGHT), &self.loc.tr("settings.system.kbd_trq", "Turkish Q"), if cur_kbd == "trq" { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);
            draw_button(canvas, theme, &self.ui, ID_KBD_TRF, Rect::new(32 + kw, y0 + 102, kw, BUTTON_HEIGHT), &self.loc.tr("settings.system.kbd_trf", "Turkish F"), if cur_kbd == "trf" { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);
            draw_button(canvas, theme, &self.ui, ID_KBD_US, Rect::new(40 + kw * 2, y0 + 102, kw, BUTTON_HEIGHT), &self.loc.tr("settings.system.kbd_us", "US QWERTY"), if cur_kbd == "us" { ButtonVariant::Operator } else { ButtonVariant::Standard }, 1);

            let cur_font = self.get("font");
            canvas.draw_text(24, y0 + 148, &self.loc.tr_fmt("settings.system.font", "Active Font: {font}", &[("font", cur_font)]), theme.accent, w - 48);
            draw_button(canvas, theme, &self.ui, ID_FONT_NEXT, Rect::new(24, y0 + 170, 200, BUTTON_HEIGHT), &self.loc.tr("settings.system.font_next", "Switch Next Font"), ButtonVariant::Standard, 1);

            draw_divider(canvas, theme, 24, y0 + 210, w - 48);
            let u_lbl = self.loc.tr_fmt("settings.system.user", "Active User: {user} ({role})", &[("user", self.get("user")), ("role", self.get("role"))]);
            canvas.draw_text(24, y0 + 218, &u_lbl, theme.text_primary, w - 48);
            draw_toggle(canvas, theme, &self.ui, ID_BOOT_LOGIN_TOG, Rect::new(24, y0 + 238, w - 48, TOGGLE_HEIGHT), &self.loc.tr("settings.system.boot_login", "Require Sign-In Screen on Boot"), self.get("boot_login") == "true");
            draw_button(canvas, theme, &self.ui, ID_LOCK_NOW, Rect::new(24, y0 + 292, kw, BUTTON_HEIGHT), &self.loc.tr("settings.system.lock", "Lock"), ButtonVariant::Standard, 1);
            draw_button(canvas, theme, &self.ui, ID_SWITCH_USER, Rect::new(32 + kw, y0 + 292, kw, BUTTON_HEIGHT), &self.loc.tr("settings.system.switch_user", "Switch User"), ButtonVariant::Operator, 1);
            draw_button(canvas, theme, &self.ui, ID_SIGN_OUT, Rect::new(40 + kw * 2, y0 + 292, kw, BUTTON_HEIGHT), &self.loc.tr("settings.system.sign_out", "Sign Out"), ButtonVariant::Danger, 1);
            draw_button(canvas, theme, &self.ui, ID_RECOVERY_OPEN, Rect::new(24, y0 + 334, (w - 48).max(200), BUTTON_HEIGHT), &self.loc.tr("settings.system.recovery", "Kernel Recovery Tools"), ButtonVariant::Subtle, 1);
        }

        // Status footer
        canvas.draw_text(16, h - 24, &self.status, theme.text_muted, w - 32);
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.settings",
            title: "Appearance & Settings",
            width: 580,
            height: 584,
            min_width: 500,
            min_height: 540,
        },
        SettingsWindow::new(),
    )
}
