//! # Artan OS Application Setup Wizard (`/System/Apps/installer.artapp`)
//!
//! Graphical `setup.exe`-style wizard automatically launched when the user opens
//! an `.artapp` Installer package (`ARTAPP_FLAG_INSTALLER`). Validates CRC32,
//! displays localized package metadata & permissions via `.artloc`, installs into
//! `/Artan/Apps/`, updates Start Menu + Desktop Shortcuts live, and offers **Launch Now**.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;

use artan_shared::artapp::{find_section, section_kind, verify_package};
use libartan::locale::LocaleCatalog;
use libartan::{install_app, read_file_vec, spawn_app};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_progress_bar, draw_toggle, AppHandler, ArtanApp,
    ArtanWindow, ButtonVariant, Canvas, Color, PointerEvent, Rect, Theme, UiState, WidgetId,
    WindowConfig, BUTTON_HEIGHT, TOGGLE_HEIGHT,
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
    loc: LocaleCatalog,
    pkg_path: String,
    app_name: String,
    app_name_key: String,
    app_version: String,
    app_author: String,
    app_category: String,
    app_desc: String,
    app_desc_key: String,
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
        let loc = LocaleCatalog::for_current_app("artan.installer");
        let ready_msg = loc.tr("installer.status.ready", "Ready to install verified package");
        let mut w = Self {
            ui: UiState::new(),
            loc,
            pkg_path: String::from(pkg_path.trim()),
            app_name: String::from("Artan Application"),
            app_name_key: String::new(),
            app_version: String::from(libartan::ARTAN_OS_VERSION),
            app_author: String::from("Unknown"),
            app_category: String::from("Apps"),
            app_desc: String::from("Select a .artapp installer package to install."),
            app_desc_key: String::new(),
            app_entry: String::from("app"),
            app_perms: String::from("standard"),
            pkg_size: 0,
            create_shortcut: true,
            stage: WizardStage::Ready,
            status_msg: ready_msg,
            width: 470,
            height: 334,
        };
        w.load_metadata();
        w
    }

    fn load_metadata(&mut self) {
        if self.pkg_path.is_empty() {
            self.stage = WizardStage::Error;
            self.status_msg = self
                .loc
                .tr("installer.status.no_path", "No installer package path provided.");
            return;
        }
        let Some(bytes) = read_file_vec(&self.pkg_path) else {
            self.stage = WizardStage::Error;
            self.status_msg = self.loc.tr_fmt(
                "installer.status.read_err",
                "Cannot read '{path}'",
                &[("path", &self.pkg_path)],
            );
            return;
        };
        self.pkg_size = bytes.len();
        if let Err(err) = verify_package(&bytes) {
            self.stage = WizardStage::Error;
            self.status_msg = self.loc.tr_fmt(
                "installer.status.crc_err",
                "Integrity check failed: {err}",
                &[("err", err)],
            );
            return;
        }
        if let Some(m_bytes) = find_section(&bytes, section_kind::MANIFEST) {
            if let Ok(text) = core::str::from_utf8(m_bytes) {
                for line in text.lines() {
                    if let Some((k, v)) = line.trim().split_once('=') {
                        let val = v.trim();
                        match k.trim() {
                            "name" => self.app_name = String::from(val),
                            "name_key" => self.app_name_key = String::from(val),
                            "version" => self.app_version = String::from(val),
                            "author" => self.app_author = String::from(val),
                            "category" => self.app_category = String::from(val),
                            "description" => self.app_desc = String::from(val),
                            "description_key" => self.app_desc_key = String::from(val),
                            "entry" => self.app_entry = String::from(val),
                            "permissions" => self.app_perms = String::from(val),
                            _ => {}
                        }
                    }
                }
            }
        }
        // Load embedded `.artloc` bundle from outer package or inner runnable payload so app name/desc localize!
        let loc_bytes = find_section(&bytes, section_kind::LOCALES).or_else(|| {
            find_section(&bytes, section_kind::INSTALL_PAYLOAD)
                .and_then(|inner| find_section(inner, section_kind::LOCALES))
        });
        if let Some(lb) = loc_bytes {
            if let Ok(bundle) = core::str::from_utf8(lb) {
                self.loc.load_artloc_str(bundle);
            }
        }
    }

    fn display_app_name(&self) -> String {
        if !self.app_name_key.is_empty() {
            self.loc.tr(&self.app_name_key, &self.app_name)
        } else {
            self.loc.tr("app.name", &self.app_name)
        }
    }

    fn display_app_desc(&self) -> String {
        if !self.app_desc_key.is_empty() {
            self.loc.tr(&self.app_desc_key, &self.app_desc)
        } else {
            self.loc.tr("app.description", &self.app_desc)
        }
    }

    fn dest_path(&self) -> String {
        format!("/Artan/Apps/{}.artapp", self.app_entry)
    }

    fn window_title(&self) -> String {
        let name = self.display_app_name();
        self.loc.tr_fmt(
            "installer.setup_title",
            "Setup - {name}",
            &[("name", &name)],
        )
    }

    fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;
        let w = self.width;
        let h = self.height;

        if self.stage == WizardStage::Ready {
            if self.ui.interact(ID_TOG_SHORTCUT, Rect::new(20, 198, w - 40, TOGGLE_HEIGHT), ev) {
                self.create_shortcut = !self.create_shortcut;
                acted = true;
            }
        }

        let sec_r = Rect::new(w - 224, h - 46, 98, BUTTON_HEIGHT);
        let pri_r = Rect::new(w - 118, h - 46, 102, BUTTON_HEIGHT);

        if self.ui.interact(ID_BTN_SECONDARY, sec_r, ev) {
            win.requestClose();
            acted = true;
        } else if self.ui.interact(ID_BTN_PRIMARY, pri_r, ev) {
            match self.stage {
                WizardStage::Ready => {
                    if install_app(&self.pkg_path, self.create_shortcut) {
                        self.stage = WizardStage::Installed;
                        let dest = self.dest_path();
                        self.status_msg = self.loc.tr_fmt(
                            "installer.status.installed",
                            "Installed to {path}",
                            &[("path", &dest)],
                        );
                    } else {
                        self.stage = WizardStage::Error;
                        self.status_msg = self.loc.tr(
                            "installer.status.failed",
                            "Installation failed (check storage)",
                        );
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
        win.setTitle(&self.window_title());
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.window_title());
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

        let card = Rect::new(12, 10, (w - 24).max(200), (h - 68).max(160));
        draw_card(canvas, theme, card, 12);

        // Header banner
        let disp_name = self.display_app_name();
        let disp_desc = self.display_app_desc();
        let hdr = self.loc.tr_fmt(
            "installer.header",
            "Install {name} (v{version})",
            &[("name", &disp_name), ("version", &self.app_version)],
        );
        canvas.draw_text(22, 22, &hdr, theme.accent, w - 44);
        canvas.draw_text(22, 44, &disp_desc, theme.text_muted, w - 44);
        draw_divider(canvas, theme, 22, 68, w - 44);

        // Package metadata rows
        let dest = self.dest_path();
        let kib = format!("{}", (self.pkg_size + 512) / 1024);
        let l1 = self.loc.tr_fmt(
            "installer.publisher",
            "Publisher   : {author}   |   Category: {category}",
            &[("author", &self.app_author), ("category", &self.app_category)],
        );
        let l2 = self.loc.tr_fmt(
            "installer.destination",
            "Destination : {path}",
            &[("path", &dest)],
        );
        let l3 = self.loc.tr_fmt(
            "installer.permissions",
            "Permissions : {perms}",
            &[("perms", &self.app_perms)],
        );
        let l4 = self.loc.tr_fmt(
            "installer.package",
            "Package     : {path} ({kib} KiB, CRC32 Verified)",
            &[("path", &self.pkg_path), ("kib", &kib)],
        );

        canvas.draw_text(22, 80, &l1, theme.text_primary, w - 44);
        canvas.draw_text(22, 104, &l2, theme.text_primary, w - 44);
        canvas.draw_text(22, 128, &l3, theme.text_muted, w - 44);
        canvas.draw_text(22, 152, &l4, theme.text_muted, w - 44);

        draw_divider(canvas, theme, 22, 180, w - 44);

        if self.stage == WizardStage::Ready {
            let tog_lbl = self.loc.tr(
                "installer.shortcut_toggle",
                "Create Desktop Shortcut & Add to Start Menu",
            );
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_TOG_SHORTCUT,
                Rect::new(20, 198, w - 40, TOGGLE_HEIGHT),
                &tog_lbl,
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

        let sec_r = Rect::new(w - 224, h - 46, 98, BUTTON_HEIGHT);
        let pri_r = Rect::new(w - 118, h - 46, 102, BUTTON_HEIGHT);
        let (sec_lbl, pri_lbl, pri_var) = match self.stage {
            WizardStage::Ready => (
                self.loc.tr("common.cancel", "Cancel"),
                self.loc.tr("common.install", "Install"),
                ButtonVariant::Primary,
            ),
            WizardStage::Installed => (
                self.loc.tr("common.finish", "Finish"),
                self.loc.tr("common.launch_now", "Launch Now"),
                ButtonVariant::Primary,
            ),
            WizardStage::Error => (
                self.loc.tr("common.close", "Close"),
                self.loc.tr("common.ok", "OK"),
                ButtonVariant::Danger,
            ),
        };
        draw_button(canvas, theme, &self.ui, ID_BTN_SECONDARY, sec_r, &sec_lbl, ButtonVariant::Standard, 1);
        draw_button(canvas, theme, &self.ui, ID_BTN_PRIMARY, pri_r, &pri_lbl, pri_var, 1);
    }
}

fn run(args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.installer",
            title: "Artan App Installer",
            width: 470,
            height: 360,
            min_width: 410,
            min_height: 320,
        },
        InstallerWindow::new(args),
    )
}
