use alloc::format;
use alloc::string::String;

use artan_shared::artapp::{find_section, section_kind, verify_package};
use libartan::spawn_app;
use libartan_ui::{ArtanWindow, PointerEvent, Rect, BUTTON_HEIGHT, TOGGLE_HEIGHT};

use crate::app::InstallerWindow;
use crate::data::pkg_store::{install_package, read_package_bytes};
use crate::id;
use crate::models::installer_model::*;

impl InstallerWindow {
    pub(crate) fn load_metadata(&mut self) {
        self.pkg_loc_bundle = None;
        self.app_name = String::from("Artan Application");
        self.app_name_key.clear();
        self.app_version = String::from(libartan::ARTAN_OS_VERSION);
        self.app_author = String::from("Unknown");
        self.app_category = String::from("Apps");
        self.app_desc = String::from("Select or drop a .artapp package to install.");
        self.app_desc_key.clear();
        self.app_entry = String::from("app");
        self.app_perms = String::from("standard");
        self.pkg_size = 0;

        if self.pkg_path.is_empty() {
            self.stage = WizardStage::PickFile;
            self.status_msg = self
                .loc
                .tr("installer.status.pick_pkg", "Choose or drop a .artapp package to begin.");
            return;
        }
        let Some(bytes) = read_package_bytes(&self.pkg_path) else {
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
        self.stage = WizardStage::Ready;
        self.status_msg = self
            .loc
            .tr("installer.status.ready", "Ready to install verified package");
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
                self.pkg_loc_bundle = Some(String::from(bundle));
                self.loc.load_artloc_str(bundle);
            }
        }
    }

    pub(crate) fn display_app_name(&self) -> String {
        if !self.app_name_key.is_empty() {
            self.loc.tr(&self.app_name_key, &self.app_name)
        } else {
            self.loc.tr("app.name", &self.app_name)
        }
    }

    pub(crate) fn display_app_desc(&self) -> String {
        if !self.app_desc_key.is_empty() {
            self.loc.tr(&self.app_desc_key, &self.app_desc)
        } else {
            self.loc.tr("app.description", &self.app_desc)
        }
    }

    pub(crate) fn dest_path(&self) -> String {
        format!("/Artan/Apps/{}.artapp", self.app_entry)
    }

    pub(crate) fn window_title(&self) -> String {
        let name = self.display_app_name();
        self.loc.tr_fmt(
            "installer.setup_title",
            "Setup - {name}",
            &[("name", &name)],
        )
    }

    pub(crate) fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;
        let w = self.width;
        let h = self.height;

        if self.stage == WizardStage::Ready {
            if self.ui.interact(id::TOG_SHORTCUT, Rect::new(20, 198, w - 40, TOGGLE_HEIGHT), ev) {
                self.create_shortcut = !self.create_shortcut;
                acted = true;
            }
        }

        let sec_r = Rect::new(w - 224, h - 46, 98, BUTTON_HEIGHT);
        let pri_r = Rect::new(w - 118, h - 46, 102, BUTTON_HEIGHT);

        if self.ui.interact(id::BTN_SECONDARY, sec_r, ev) {
            win.requestClose();
            acted = true;
        } else if self.ui.interact(id::BTN_PRIMARY, pri_r, ev) {
            match self.stage {
                WizardStage::PickFile => {
                    let title = self.loc.tr("installer.browse_title", "Open .artapp Package");
                    let _ = win.openFileDialog(TAG_BROWSE_PKG, &title, "/Artan/Users");
                    acted = true;
                }
                WizardStage::Ready => {
                    if install_package(&self.pkg_path, self.create_shortcut) {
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
                    let title = self.loc.tr("installer.browse_title", "Open .artapp Package");
                    let _ = win.openFileDialog(TAG_BROWSE_PKG, &title, "/Artan/Users");
                    acted = true;
                }
            }
        }

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}
