//! # Artan Store Input, Navigation & Dialog Controller (`src/controllers/store_controller.rs`)

use alloc::format;
use alloc::string::String;

use libartan::{exec_shell, notify};
use libartan_ui::{ArtanWindow, PointerEvent, WidgetEvent};

use crate::app::StoreWindow;
use crate::id;
use crate::models::store_model::*;

impl StoreWindow {
    pub(crate) fn navigate_tab(&mut self, tab: usize) {
        self.back_stack.clear();
        self.route = StoreRoute::Tab(tab);
        self.content_scroll.offset = 0;
        self.search.focused = false;
        self.rebuild_layout();
        match tab {
            TAB_DISCOVER => {
                self.refresh_catalog();
                self.refresh_installed();
            }
            TAB_INSTALLED => {
                self.refresh_catalog();
                self.refresh_installed();
            }
            TAB_DEVELOPERS => {
                self.refresh_developers();
            }
            TAB_DEV_STUDIO => {
                self.refresh_dev_studio();
            }
            TAB_SETTINGS => {
                self.refresh_status();
            }
            _ => {}
        }
    }

    pub(crate) fn navigate_app_detail(&mut self, app_id: &str) {
        self.back_stack.push(self.route.clone());
        self.route = StoreRoute::AppDetail(String::from(app_id));
        self.content_scroll.offset = 0;
        self.search.focused = false;
        self.rebuild_layout();
        let _ = self.load_app_detail(app_id);
        self.refresh_installed();
    }

    pub(crate) fn navigate_dev_page(&mut self, handle: &str) {
        self.back_stack.push(self.route.clone());
        self.route = StoreRoute::DeveloperPage(String::from(handle));
        self.content_scroll.offset = 0;
        self.search.focused = false;
        self.rebuild_layout();
        let _ = self.load_developer_page(handle);
    }

    pub(crate) fn navigate_back(&mut self) {
        if let Some(prev) = self.back_stack.pop() {
            self.route = prev;
            self.content_scroll.offset = 0;
            self.rebuild_layout();
        } else {
            self.navigate_tab(TAB_DISCOVER);
        }
    }

    pub(crate) fn handle_launch_args(&mut self, args: &str) -> bool {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return false;
        }
        if trimmed.eq_ignore_ascii_case("--dev") || trimmed.eq_ignore_ascii_case("--studio") {
            self.navigate_tab(TAB_DEV_STUDIO);
            return true;
        }
        if let Some(rest) = trimmed.strip_prefix("--developer ") {
            self.navigate_dev_page(rest.trim());
            return true;
        }
        if let Some(rest) = trimmed.strip_prefix("--app ") {
            self.navigate_app_detail(rest.trim());
            return true;
        }
        false
    }

    pub(crate) fn handle_key(&mut self, ch: char) -> bool {
        if ch == '\x1b' {
            if !matches!(self.route, StoreRoute::Tab(_)) {
                self.navigate_back();
                return true;
            }
        }
        if matches!(self.route, StoreRoute::Tab(TAB_DISCOVER)) && self.search.focused {
            let sr = self.tree.rectOf(id::SEARCH_INPUT);
            match self.search.handle_key_ex(Some(sr), ch) {
                WidgetEvent::Submitted => {
                    self.content_scroll.offset = 0;
                    self.refresh_catalog();
                    return true;
                }
                WidgetEvent::TextChanged => {
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }
        false
    }

    pub(crate) fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        let (x, y) = match ev {
            PointerEvent::Move { x, y }
            | PointerEvent::Down { x, y, .. }
            | PointerEvent::Up { x, y, .. } => (x, y),
        };

        // 1. CSD header window controls & dragging
        if self.csd.interact_header(win, &mut self.ui, ev, &[]) {
            return true;
        }

        let vp = self.tree.rectOf(id::VIEWPORT);

        match ev {
            PointerEvent::Move { .. } => {
                let prev = self.ui.hovered;
                self.ui.hovered = None;
                for i in 0..4 {
                    if self.tree.rectOf(id::side_tab(i)).contains(x, y) {
                        self.ui.hovered = Some(id::side_tab(i));
                    }
                }
                if self.tree.rectOf(id::SIDE_SETTINGS).contains(x, y) {
                    self.ui.hovered = Some(id::SIDE_SETTINGS);
                }
                if matches!(self.route, StoreRoute::Tab(TAB_DISCOVER))
                    && self.tree.rectOf(id::BTN_REFRESH).contains(x, y)
                {
                    self.ui.hovered = Some(id::BTN_REFRESH);
                }
                if vp.contains(x, y) {
                    // Reverse order so inner buttons win over card background
                    for h in self.hits.iter().rev() {
                        if h.rect.contains(x, y) {
                            self.ui.hovered = Some(h.id);
                            break;
                        }
                    }
                }
                return self.ui.hovered != prev;
            }
            PointerEvent::Down { button: 0, .. } => {
                // Search input focus & click
                if matches!(self.route, StoreRoute::Tab(TAB_DISCOVER)) {
                    let sr = self.tree.rectOf(id::SEARCH_INPUT);
                    if sr.contains(x, y) {
                        self.search.focused = true;
                        let _ = self.search.handle_pointer_ex(sr, x, y, true, false, false);
                        return true;
                    } else if self.search.focused {
                        self.search.focused = false;
                    }
                    if self.tree.rectOf(id::BTN_REFRESH).contains(x, y) {
                        self.ui.active = Some(id::BTN_REFRESH);
                        return true;
                    }
                }
                for i in 0..4 {
                    if self.tree.rectOf(id::side_tab(i)).contains(x, y) {
                        self.ui.active = Some(id::side_tab(i));
                        return true;
                    }
                }
                if self.tree.rectOf(id::SIDE_SETTINGS).contains(x, y) {
                    self.ui.active = Some(id::SIDE_SETTINGS);
                    return true;
                }
                if vp.contains(x, y) {
                    for h in self.hits.iter().rev() {
                        if h.rect.contains(x, y) {
                            self.ui.active = Some(h.id);
                            return true;
                        }
                    }
                }
                return false;
            }
            PointerEvent::Up { button: 0, .. } => {
                let Some(act_id) = self.ui.active.take() else {
                    return false;
                };
                for i in 0..4 {
                    if act_id == id::side_tab(i) && self.tree.rectOf(id::side_tab(i)).contains(x, y)
                    {
                        self.navigate_tab(i);
                        return true;
                    }
                }
                if act_id == id::SIDE_SETTINGS
                    && self.tree.rectOf(id::SIDE_SETTINGS).contains(x, y)
                {
                    self.navigate_tab(TAB_SETTINGS);
                    return true;
                }
                if act_id == id::BTN_REFRESH
                    && self.tree.rectOf(id::BTN_REFRESH).contains(x, y)
                {
                    self.refresh_catalog();
                    self.refresh_installed();
                    return true;
                }
                if vp.contains(x, y) {
                    let chosen = self
                        .hits
                        .iter()
                        .rev()
                        .find(|h| h.id == act_id && h.rect.contains(x, y))
                        .map(|h| h.action.clone());
                    if let Some(action) = chosen {
                        self.run_action(win, action);
                        return true;
                    }
                }
                return true;
            }
            _ => false,
        }
    }

    fn run_action(&mut self, win: &mut ArtanWindow, action: HitAction) {
        match action {
            HitAction::Back => self.navigate_back(),
            HitAction::SelectCategory(idx) => {
                self.selected_cat = idx;
                self.content_scroll.offset = 0;
                self.refresh_catalog();
            }
            HitAction::OpenApp(app_id) => {
                self.navigate_app_detail(&app_id);
            }
            HitAction::OpenDevPage(handle) => {
                self.navigate_dev_page(&handle);
            }
            HitAction::InstallApp(app_id) => {
                let out = exec_shell(&format!("store install {}", app_id));
                let first = out.lines().next().unwrap_or("").trim();
                let ntitle = self.loc.tr("store.title", "Store");
                if first.to_ascii_lowercase().contains("store install failed:") {
                    self.last_error = String::from(first);
                    self.status = String::from(first);
                } else {
                    self.last_error.clear();
                    self.status = if first.is_empty() {
                        self.loc.tr("store.status.installed", "Application installed successfully")
                    } else {
                        String::from(first)
                    };
                    let _ = notify(&ntitle, &self.status, 1);
                    self.refresh_catalog();
                    self.refresh_installed();
                    if let StoreRoute::AppDetail(ref cur_id) = self.route.clone() {
                        let _ = self.load_app_detail(cur_id);
                    }
                }
            }
            HitAction::UninstallPrompt(app_id, app_name) => {
                self.pending_action_id = app_id;
                let title = self.loc.tr("store.dialog.uninstall_title", "Uninstall Application");
                let body = self.loc.tr_fmt(
                    "store.dialog.uninstall_body",
                    "Remove '{name}' from Artan OS?",
                    &[("name", &app_name)],
                );
                let ok_lbl = self.loc.tr("store.btn.uninstall", "Uninstall");
                let _ = win.confirmDialog(TAG_APP_UNINSTALL, 1, &title, &body, &ok_lbl);
            }
            HitAction::LaunchApp(path) => {
                let _ = exec_shell(&format!("run {}", path));
                self.status = self.loc.tr("store.status.launched", "Launching application...");
            }
            HitAction::DevRegisterStart => {
                self.wiz_handle.clear();
                self.wiz_email.clear();
                self.wiz_pass.clear();
                let title = self
                    .loc
                    .tr("store.dialog.reg_handle_title", "Create Developer Account (1/4)");
                let prompt = self.loc.tr(
                    "store.dialog.reg_handle_prompt",
                    "Choose your developer handle (3-24 lowercase letters, digits, _ or -):",
                );
                let _ = win.inputDialog(TAG_DEV_REG_HANDLE, 4, &title, &prompt, "");
            }
            HitAction::DevLoginStart => {
                self.wiz_login_id.clear();
                let title = self.loc.tr("store.dialog.login_title", "Developer Sign In (1/2)");
                let prompt = self
                    .loc
                    .tr("store.dialog.login_id_prompt", "Enter your developer handle or email:");
                let _ = win.inputDialog(TAG_DEV_LOGIN_ID, 4, &title, &prompt, "");
            }
            HitAction::DevLogout => {
                let _ = exec_shell("store dev logout");
                self.refresh_dev_studio();
                self.status = self.loc.tr("store.studio.signed_out", "Signed out of Developer Studio");
            }
            HitAction::DevPublishPick => {
                self.wiz_pub_path.clear();
                let title = self
                    .loc
                    .tr("store.dialog.publish_pick", "Select Signed .artapp Package to Publish");
                let _ = win.openFileDialog(TAG_DEV_PUB_FILE, &title, "/Artan/Users");
            }
            HitAction::DevEditName => {
                let cur = self
                    .dev_me
                    .as_ref()
                    .map(|d| d.display_name.clone())
                    .unwrap_or_default();
                let title = self.loc.tr("store.studio.edit_name", "Edit Name");
                let prompt = self
                    .loc
                    .tr("store.dialog.edit_name_prompt", "Enter your public studio / developer display name:");
                let _ = win.inputDialog(TAG_DEV_EDIT_NAME, 4, &title, &prompt, &cur);
            }
            HitAction::DevEditBio => {
                let cur = self.dev_me.as_ref().map(|d| d.bio.clone()).unwrap_or_default();
                let title = self.loc.tr("store.studio.edit_bio", "Edit Bio");
                let prompt = self
                    .loc
                    .tr("store.dialog.edit_bio_prompt", "Enter a short bio for your public Developer Page:");
                let _ = win.inputDialog(TAG_DEV_EDIT_BIO, 4, &title, &prompt, &cur);
            }
            HitAction::DevEditWebsite => {
                let cur = self
                    .dev_me
                    .as_ref()
                    .map(|d| d.website.clone())
                    .unwrap_or_default();
                let title = self.loc.tr("store.studio.edit_web", "Website");
                let prompt = self
                    .loc
                    .tr("store.dialog.edit_web_prompt", "Enter your developer website URL (e.g. https://...):");
                let _ = win.inputDialog(TAG_DEV_EDIT_WEB, 4, &title, &prompt, &cur);
            }
            HitAction::DevUnpublishPrompt(app_id, app_name) => {
                self.pending_action_id = app_id;
                let title = self
                    .loc
                    .tr("store.dialog.unpublish_title", "Unpublish Application");
                let body = self.loc.tr_fmt(
                    "store.dialog.unpublish_body",
                    "Hide '{name}' from the public Artan Store catalog?",
                    &[("name", &app_name)],
                );
                let ok_lbl = self.loc.tr("store.studio.unpublish", "Unpublish");
                let _ = win.confirmDialog(TAG_DEV_UNPUBLISH, 1, &title, &body, &ok_lbl);
            }
            HitAction::DevOpenMyPage => {
                if !self.dev_session.handle.is_empty() {
                    let h = self.dev_session.handle.clone();
                    self.navigate_dev_page(&h);
                }
            }
            HitAction::EditServerUrl => {
                let title = self
                    .loc
                    .tr("store.settings.server_url", "Store Server URL");
                let prompt = self.loc.tr(
                    "store.dialog.server_url_prompt",
                    "Enter Artan Cloud (Google Cloud Run or HTTPS) base URL:",
                );
                let cur = self.server_url.clone();
                let _ = win.inputDialog(TAG_STORE_URL, 4, &title, &prompt, &cur);
            }
        }
    }

    pub(crate) fn handle_dialog_result(
        &mut self,
        win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        value: &str,
    ) -> bool {
        if !accepted {
            return false;
        }
        let val = value.trim();
        match tag {
            TAG_DEV_REG_HANDLE => {
                if !val.is_empty() {
                    self.wiz_handle = String::from(val);
                    let title = self
                        .loc
                        .tr("store.dialog.reg_email_title", "Create Developer Account (2/4)");
                    let prompt = self
                        .loc
                        .tr("store.dialog.reg_email_prompt", "Enter your developer email address:");
                    let _ = win.inputDialog(TAG_DEV_REG_EMAIL, 4, &title, &prompt, "");
                }
                true
            }
            TAG_DEV_REG_EMAIL => {
                if !val.is_empty() {
                    self.wiz_email = String::from(val);
                    let title = self
                        .loc
                        .tr("store.dialog.reg_pass_title", "Create Developer Account (3/4)");
                    let prompt = self
                        .loc
                        .tr("store.dialog.reg_pass_prompt", "Choose a password (minimum 6 characters):");
                    let _ = win.passwordDialog(TAG_DEV_REG_PASS, 4, &title, &prompt);
                }
                true
            }
            TAG_DEV_REG_PASS => {
                if !val.is_empty() {
                    self.wiz_pass = String::from(val);
                    let title = self
                        .loc
                        .tr("store.dialog.reg_name_title", "Create Developer Account (4/4)");
                    let prompt = self
                        .loc
                        .tr("store.dialog.reg_name_prompt", "Enter your Studio or Developer display name:");
                    let def = self.wiz_handle.clone();
                    let _ = win.inputDialog(TAG_DEV_REG_NAME, 4, &title, &prompt, &def);
                }
                true
            }
            TAG_DEV_REG_NAME => {
                let dname = if val.is_empty() {
                    self.wiz_handle.clone()
                } else {
                    String::from(val)
                };
                let cmd = format!(
                    "store dev register {} {} {} {}",
                    self.wiz_handle, self.wiz_email, self.wiz_pass, dname
                );
                self.wiz_pass.clear();
                let out = exec_shell(&cmd);
                let first = out.lines().next().unwrap_or("").trim();
                if first.to_ascii_lowercase().contains("failed:") {
                    self.last_error = String::from(first);
                    self.status = String::from(first);
                } else {
                    self.last_error.clear();
                    self.refresh_dev_studio();
                    self.status = String::from(first);
                    let _ = notify(&self.loc.tr("store.studio.heading", "Artan Developer Studio"), &self.status, 1);
                }
                true
            }
            TAG_DEV_LOGIN_ID => {
                if !val.is_empty() {
                    self.wiz_login_id = String::from(val);
                    let title = self.loc.tr("store.dialog.login_pw_title", "Developer Sign In (2/2)");
                    let prompt = self
                        .loc
                        .tr("store.dialog.login_pw_prompt", "Enter your developer account password:");
                    let _ = win.passwordDialog(TAG_DEV_LOGIN_PASS, 4, &title, &prompt);
                }
                true
            }
            TAG_DEV_LOGIN_PASS => {
                if !val.is_empty() && !self.wiz_login_id.is_empty() {
                    let cmd = format!("store dev login {} {}", self.wiz_login_id, val);
                    let out = exec_shell(&cmd);
                    let first = out.lines().next().unwrap_or("").trim();
                    if first.to_ascii_lowercase().contains("failed:") {
                        self.last_error = String::from(first);
                        self.status = String::from(first);
                    } else {
                        self.last_error.clear();
                        self.refresh_dev_studio();
                        self.status = String::from(first);
                    }
                }
                true
            }
            TAG_DEV_PUB_FILE => {
                if !val.to_ascii_lowercase().ends_with(".artapp") {
                    self.status = self
                        .loc
                        .tr("store.dialog.publish_invalid", "Selected file must be a .artapp package");
                } else {
                    self.wiz_pub_path = String::from(val);
                    let title = self.loc.tr("store.studio.publish_title", "Publish New App or Update (.artapp)");
                    let prompt = self.loc.tr(
                        "store.dialog.publish_summary_prompt",
                        "Enter a short store summary (leave blank to use app.manifest description):",
                    );
                    let _ = win.inputDialog(TAG_DEV_PUB_SUMMARY, 4, &title, &prompt, "");
                }
                true
            }
            TAG_DEV_PUB_SUMMARY => {
                if !self.wiz_pub_path.is_empty() {
                    let cmd = if val.is_empty() {
                        format!("store dev publish {}", self.wiz_pub_path)
                    } else {
                        format!("store dev publish {} {}", self.wiz_pub_path, val)
                    };
                    let out = exec_shell(&cmd);
                    let first = out.lines().next().unwrap_or("").trim();
                    if first.to_ascii_lowercase().contains("failed:") {
                        self.last_error = String::from(first);
                        self.status = String::from(first);
                    } else {
                        self.last_error.clear();
                        self.refresh_dev_studio();
                        self.refresh_catalog();
                        self.status = String::from(first);
                        let _ = notify(&self.loc.tr("store.studio.heading", "Artan Developer Studio"), &self.status, 1);
                    }
                }
                true
            }
            TAG_DEV_EDIT_NAME => {
                if !val.is_empty() {
                    let _ = exec_shell(&format!("store dev profile name {}", val));
                    self.refresh_dev_studio();
                }
                true
            }
            TAG_DEV_EDIT_BIO => {
                let _ = exec_shell(&format!("store dev profile bio {}", val));
                self.refresh_dev_studio();
                true
            }
            TAG_DEV_EDIT_WEB => {
                let _ = exec_shell(&format!("store dev profile website {}", val));
                self.refresh_dev_studio();
                true
            }
            TAG_STORE_URL => {
                if val.starts_with("https://") || val.starts_with("http://") {
                    let out = exec_shell(&format!("store config url {}", val));
                    self.last_error.clear();
                    self.refresh_status();
                    self.refresh_catalog();
                    self.status = String::from(out.trim());
                } else {
                    self.status = self
                        .loc
                        .tr("store.settings.url_invalid", "Server URL must start with https:// or http://");
                }
                true
            }
            TAG_APP_UNINSTALL => {
                let id = core::mem::take(&mut self.pending_action_id);
                if !id.is_empty() {
                    let out = exec_shell(&format!("store uninstall {}", id));
                    self.status = String::from(out.lines().next().unwrap_or("").trim());
                    self.refresh_installed();
                    self.refresh_catalog();
                    if let StoreRoute::AppDetail(ref cur_id) = self.route.clone() {
                        let _ = self.load_app_detail(cur_id);
                    }
                }
                true
            }
            TAG_DEV_UNPUBLISH => {
                let id = core::mem::take(&mut self.pending_action_id);
                if !id.is_empty() {
                    let out = exec_shell(&format!("store dev unpublish {}", id));
                    self.status = String::from(out.lines().next().unwrap_or("").trim());
                    self.refresh_dev_studio();
                    self.refresh_catalog();
                }
                true
            }
            _ => false,
        }
    }
}
