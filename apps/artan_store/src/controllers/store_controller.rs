//! # Artan Store Input, Navigation & Dialog Controller (`src/controllers/store_controller.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{cursor_kind, exec_shell};
use libartan_ui::{keys, ArtanWindow, PointerEvent, Rect, WidgetEvent, CSD_HEADER_H};

use crate::app::StoreWindow;
use crate::id;
use crate::models::store_model::*;

#[inline]
fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    Rect::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
}

impl StoreWindow {
    fn update_cursor(&self, win: &mut ArtanWindow, over_ibeam: bool, over_interactive: bool) {
        if over_ibeam {
            win.setCursor(cursor_kind::IBEAM);
        } else if over_interactive || self.ui.hovered.is_some() {
            win.setCursor(cursor_kind::HAND);
        } else {
            win.setCursor(cursor_kind::ARROW);
        }
    }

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
                if !self.dev_session.logged_in && self.server_offline {
                    self.refresh_catalog();
                }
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
            if !self.dev_session.logged_in {
                self.refresh_catalog();
            }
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
        if ch == keys::F5 {
            self.retry_connection();
            return true;
        }
        if ch == keys::CTRL_F
            && matches!(self.route, StoreRoute::Tab(TAB_DISCOVER))
            && !self.server_offline
        {
            self.search.focused = true;
            self.search.select_all_text();
            return true;
        }
        if ch == keys::ESC {
            if self.search.focused {
                self.search.focused = false;
                self.search.clear_selection();
                return true;
            }
            if !matches!(self.route, StoreRoute::Tab(_)) {
                self.navigate_back();
                return true;
            }
        }
        if matches!(self.route, StoreRoute::Tab(TAB_DISCOVER))
            && !self.server_offline
            && self.search.focused
        {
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
        self.ui.begin(ev);
        let (mx, my) = ev.coords();
        let mut acted = false;
        let mut over_ibeam = false;
        let mut over_interactive = false;

        let vp = self.tree.rectOf(id::VIEWPORT);
        let sb_track = Rect::new(vp.right() - 6, vp.y, 6, vp.h);

        // 1. Continue active scrollbar dragging smoothly across the window
        if self.content_scroll.is_dragging() {
            let dirty = self.content_scroll.interact_scrollbar(sb_track, ev);
            let vis = self.ui.finish(ev);
            self.update_cursor(win, false, true);
            return dirty || vis;
        }

        // 2. CSD Header: window controls (min/max/close with full hover/press), @dev badge, drag & menu
        if my >= 0 && my < CSD_HEADER_H {
            let mut excludes = Vec::new();
            if let Some(badge_r) = self.dev_badge_rect() {
                excludes.push(badge_r);
                if self.ui.interact(id::DEV_BADGE, badge_r, ev) {
                    self.navigate_tab(TAB_DEV_STUDIO);
                    acted = true;
                }
            }
            if self.csd.interact_header(win, &mut self.ui, ev, &excludes) {
                acted = true;
            }
            let visual_dirty = self.ui.finish(ev);
            self.update_cursor(win, false, false);
            return acted || visual_dirty;
        }

        // 3. Docked Left Sidebar: tabs, Settings & empty-area window drag
        let side = self.tree.rectOf(id::SIDEBAR);
        if side.contains(mx, my) {
            let mut side_btns = Vec::with_capacity(5);
            for i in 0..4 {
                let r = self.tree.rectOf(id::side_tab(i));
                side_btns.push(r);
                if self.ui.interact(id::side_tab(i), r, ev) {
                    self.navigate_tab(i);
                    acted = true;
                }
            }
            let set_r = self.tree.rectOf(id::SIDE_SETTINGS);
            side_btns.push(set_r);
            if self.ui.interact(id::SIDE_SETTINGS, set_r, ev) {
                self.navigate_tab(TAB_SETTINGS);
                acted = true;
            }
            if !acted && self.drag.interact(win, side, ev, &side_btns, false) {
                let _ = self.ui.finish(ev);
                return true;
            }
        }

        // 4. Status Footer: free-area drag strip
        let footer = self.tree.rectOf(id::FOOTER);
        if footer.contains(mx, my) && self.drag.interact(win, footer, ev, &[], false) {
            let _ = self.ui.finish(ev);
            return true;
        }

        // 5. Discover Search Input & Refresh Button (when online on Discover tab)
        let show_search =
            matches!(self.route, StoreRoute::Tab(TAB_DISCOVER)) && !self.server_offline;
        if show_search {
            let sr = self.tree.rectOf(id::SEARCH_INPUT);
            if sr.contains(mx, my) {
                self.ui.hovered = Some(id::SEARCH_INPUT);
                over_ibeam = true;
            }
            let prev_text = self.search.text.clone();
            let (s_dirty, _inside) = self.search.interact(sr, ev);
            if s_dirty {
                acted = true;
                if prev_text != self.search.text {
                    self.content_scroll.offset = 0;
                    self.refresh_catalog();
                }
            }
            let rr = self.tree.rectOf(id::BTN_REFRESH);
            if self.ui.interact(id::BTN_REFRESH, rr, ev) {
                self.refresh_catalog();
                self.refresh_installed();
                acted = true;
            }
        }

        // 6. Scrollable Viewport scrollbar + interactive hit regions
        if self.content_scroll.interact_scrollbar(sb_track, ev) {
            acted = true;
            over_interactive = true;
        } else if vp.contains(mx, my) {
            if sb_track.contains(mx, my) && self.content_scroll.max_offset() > 0 {
                over_interactive = true;
            } else {
                // Reverse order so inner buttons/links take priority over outer card backgrounds
                let mut chosen: Option<HitAction> = None;
                for h in self.hits.iter().rev() {
                    let vis = intersect_rect(h.rect, vp);
                    if vis.w > 0 && vis.h > 0 && vis.contains(mx, my) {
                        if self.ui.interact(h.id, vis, ev) {
                            chosen = Some(h.action.clone());
                        }
                        break;
                    }
                }
                if let Some(action) = chosen {
                    self.run_action(win, action);
                    acted = true;
                }
            }
        }

        let visual_dirty = self.ui.finish(ev);
        self.update_cursor(win, over_ibeam, over_interactive);
        acted || visual_dirty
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
                self.start_bg_job(
                    &format!("store install {}", app_id),
                    PendingJobKind::InstallApp(app_id),
                );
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
            HitAction::RetryConnection => {
                if self.pending_job.is_none() {
                    self.retry_connection();
                }
            }
            HitAction::OpenSettings => {
                self.navigate_tab(TAB_SETTINGS);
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
                self.start_bg_job(&cmd, PendingJobKind::DevRegister);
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
                    self.start_bg_job(&cmd, PendingJobKind::DevLogin);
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
                    self.start_bg_job(&cmd, PendingJobKind::DevPublish);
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
                    if !self.server_offline && !out.trim().is_empty() {
                        self.status = String::from(out.trim());
                    }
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
