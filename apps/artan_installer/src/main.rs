//! # Artan OS Application Setup Wizard (`/System/Apps/installer.artapp`)
//!
//! Graphical `setup.exe`-style wizard automatically launched when the user opens
//! an `.artapp` Installer package (`ARTAPP_FLAG_INSTALLER`). Validates CRC32,
//! displays package metadata & permissions, installs into `/Artan/Apps/`,
//! updates Start Menu + Desktop Shortcuts live, and offers **Launch Now**.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;

use artan_shared::artapp::{find_section, section_kind, verify_package};
use libartan::{install_app, read_file_vec, spawn_app};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_progress_bar, draw_toggle, AppHandler, ArtanApp,
    ArtanWindow, ButtonVariant, Canvas, Color, PointerEvent, Rect, Theme, UiState, WidgetId,
    WindowConfig,
};

libartan::entry_point!(run);

const ID_TOG_SHORTCUT: WidgetId = 10;
const ID_BTN_PRIMARY: WidgetId = 20;
const ID_BTN_SECONDARY: WidgetId = 21;

#[derive(Clone, Copy, PartialEq, Eq)]
enum WizardStage {
    Ready,
    Installed,
    Error,
}

struct InstallerWindow {
    ui: UiState,
    pkg_path: String,
    app_name: String,
    app_version: String,
    app_author: String,
    app_category: String,
    app_desc: String,
    app_entry: String,
    app_perms: String,
    pkg_size: usize,
    create_shortcut: bool,
    stage: WizardStage,
    status_msg: String,
    width: i32,
    height: i32,
}

impl InstallerWindow {
    fn new(pkg_path: &str) -> Self {
        let mut w = Self {
            ui: UiState::new(),
            pkg_path: String::from(pkg_path.trim()),
            app_name: String::from("Artan Application"),
            app_version: String::from("1.0.0"),
            app_author: String::from("Unknown"),
            app_category: String::from("Apps"),
            app_desc: String::from("Select a .artapp installer package to install."),
            app_entry: String::from("app"),
            app_perms: String::from("standard"),
            pkg_size: 0,
            create_shortcut: true,
            stage: WizardStage::Ready,
            status_msg: String::from("Ready to install verified package"),
            width: 470,
            height: 334,
        };
        w.load_metadata();
        w
    }

    fn load_metadata(&mut self) {
        if self.pkg_path.is_empty() {
            self.stage = WizardStage::Error;
            self.status_msg = String::from("No installer package path provided.");
            return;
        }
        let Some(bytes) = read_file_vec(&self.pkg_path) else {
            self.stage = WizardStage::Error;
            self.status_msg = format!("Cannot read '{}'", self.pkg_path);
            return;
        };
        self.pkg_size = bytes.len();
        if let Err(err) = verify_package(&bytes) {
            self.stage = WizardStage::Error;
            self.status_msg = format!("Integrity check failed: {}", err);
            return;
        }
        if let Some(m_bytes) = find_section(&bytes, section_kind::MANIFEST) {
            if let Ok(text) = core::str::from_utf8(m_bytes) {
                for line in text.lines() {
                    if let Some((k, v)) = line.trim().split_once('=') {
                        let val = v.trim();
                        match k.trim() {
                            "name" => self.app_name = String::from(val),
                            "version" => self.app_version = String::from(val),
                            "author" => self.app_author = String::from(val),
                            "category" => self.app_category = String::from(val),
                            "description" => self.app_desc = String::from(val),
                            "entry" => self.app_entry = String::from(val),
                            "permissions" => self.app_perms = String::from(val),
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    fn dest_path(&self) -> String {
        format!("/Artan/Apps/{}.artapp", self.app_entry)
    }

    fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;
        let w = self.width;
        let h = self.height;

        if self.stage == WizardStage::Ready {
            if self.ui.interact(ID_TOG_SHORTCUT, Rect::new(20, 206, w - 40, 28), ev) {
                self.create_shortcut = !self.create_shortcut;
                acted = true;
            }
        }

        let sec_r = Rect::new(w - 224, h - 42, 98, 28);
        let pri_r = Rect::new(w - 118, h - 42, 102, 28);

        if self.ui.interact(ID_BTN_SECONDARY, sec_r, ev) {
            win.requestClose();
            acted = true;
        } else if self.ui.interact(ID_BTN_PRIMARY, pri_r, ev) {
            match self.stage {
                WizardStage::Ready => {
                    if install_app(&self.pkg_path, self.create_shortcut) {
                        self.stage = WizardStage::Installed;
                        self.status_msg = format!("Installed to {}", self.dest_path());
                    } else {
                        self.stage = WizardStage::Error;
                        self.status_msg = String::from("Installation failed (check storage)");
                    }
                    acted = true;
                }
                WizardStage::Installed => {
                    let _ = spawn_app(&self.dest_path(), "");
                    win.requestClose();
                    acted = true;
                }
                WizardStage::Error => {
                    win.requestClose();
                    acted = true;
                }
            }
        }

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for InstallerWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        let title = format!("Setup - {}", self.app_name);
        win.setTitle(&title);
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

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();

        let card = Rect::new(12, 10, (w - 24).max(200), (h - 64).max(160));
        draw_card(canvas, theme, card, 12);

        // Header banner
        let hdr = format!("Install {} (v{})", self.app_name, self.app_version);
        canvas.draw_text(22, 22, &hdr, theme.accent, w - 44);
        canvas.draw_text(22, 44, &self.app_desc, theme.text_muted, w - 44);
        draw_divider(canvas, theme, 22, 68, w - 44);

        // Package metadata rows
        let l1 = format!("Publisher   : {}   |   Category: {}", self.app_author, self.app_category);
        let l2 = format!("Destination : {}", self.dest_path());
        let l3 = format!("Permissions : {}", self.app_perms);
        let l4 = format!("Package     : {} ({} KiB, CRC32 Verified)", self.pkg_path, (self.pkg_size + 512) / 1024);

        canvas.draw_text(22, 80, &l1, theme.text_primary, w - 44);
        canvas.draw_text(22, 104, &l2, theme.text_primary, w - 44);
        canvas.draw_text(22, 128, &l3, theme.text_muted, w - 44);
        canvas.draw_text(22, 152, &l4, theme.text_muted, w - 44);

        draw_divider(canvas, theme, 22, 180, w - 44);

        if self.stage == WizardStage::Ready {
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_TOG_SHORTCUT,
                Rect::new(20, 206, w - 40, 28),
                "Create Desktop Shortcut & Add to Start Menu",
                self.create_shortcut,
            );
        } else {
            let pct = if self.stage == WizardStage::Installed { 100 } else { 0 };
            let col = if self.stage == WizardStage::Installed {
                theme.ok_green
            } else {
                theme.danger_red
            };
            canvas.draw_text(22, 194, &self.status_msg, col, w - 44);
            draw_progress_bar(canvas, theme, Rect::new(22, 220, w - 44, 14), pct, col);
        }

        let sec_r = Rect::new(w - 224, h - 42, 98, 28);
        let pri_r = Rect::new(w - 118, h - 42, 102, 28);
        let (sec_lbl, pri_lbl, pri_var) = match self.stage {
            WizardStage::Ready => ("Cancel", "Install", ButtonVariant::Primary),
            WizardStage::Installed => ("Finish", "Launch Now", ButtonVariant::Primary),
            WizardStage::Error => ("Close", "OK", ButtonVariant::Danger),
        };
        draw_button(canvas, theme, &self.ui, ID_BTN_SECONDARY, sec_r, sec_lbl, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_BTN_PRIMARY, pri_r, pri_lbl, pri_var, 1);
    }
}

fn run(args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.installer",
            title: "Artan App Installer",
            width: 470,
            height: 334,
            min_width: 410,
            min_height: 300,
        },
        InstallerWindow::new(args),
    )
}
