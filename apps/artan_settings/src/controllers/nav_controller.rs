//! # System Settings Navigation & AppRouter Controller (`src/controllers/nav_controller.rs`)

use alloc::string::String;
use alloc::vec::Vec;

use crate::app::SettingsWindow;
use crate::models::settings_model::*;

impl SettingsWindow {
    pub(crate) fn selected_app(&self) -> Option<&AppRecord> {
        if self.selected_app_id.is_empty() {
            return None;
        }
        self.apps
            .iter()
            .find(|a| a.id.eq_ignore_ascii_case(&self.selected_app_id))
    }

    pub(crate) fn open_app_detail_by_id(&mut self, app_id: &str) -> bool {
        let clean = app_id.trim();
        if clean.is_empty() {
            return false;
        }
        self.refresh_apps();
        let matched = self
            .apps
            .iter()
            .find(|a| a.id.eq_ignore_ascii_case(clean) || a.name.eq_ignore_ascii_case(clean))
            .map(|a| a.id.clone());
        let Some(id) = matched else {
            self.navigate(PAGE_APPS);
            return true;
        };
        self.selected_app_id = id;
        self.refresh_selected_app_sizes();
        self.sub_hide_sidebar = false;
        if self.page != PAGE_APPS {
            self.router.push(SettingsRoute::new(PAGE_APPS, SubScreen::None));
        }
        self.router
            .push(SettingsRoute::new(PAGE_APPS, SubScreen::AppDetail));
        self.set_page_and_sub(PAGE_APPS, SubScreen::AppDetail);
        true
    }


    pub(crate) fn is_app_notif_allowed(&self, app_id: &str) -> bool {
        !self
            .blocked_notif_apps
            .iter()
            .any(|b| b.eq_ignore_ascii_case(app_id.trim()))
    }


    pub(crate) fn is_app_loc_allowed(&self, app_id: &str) -> bool {
        !self
            .blocked_loc_apps
            .iter()
            .any(|b| b.eq_ignore_ascii_case(app_id.trim()))
    }


    pub(crate) fn selected_user_record(&self) -> Option<&UserRecord> {
        if self.selected_user.is_empty() {
            return None;
        }
        self.users
            .iter()
            .find(|u| u.username.eq_ignore_ascii_case(&self.selected_user))
    }

    pub(crate) fn selected_wifi_profile(&self) -> Option<&WifiProfileRecord> {
        if self.selected_wifi_ssid.is_empty() {
            return None;
        }
        self.wifi_profiles
            .iter()
            .find(|p| p.ssid.eq_ignore_ascii_case(&self.selected_wifi_ssid))
    }

    pub(crate) fn selected_backup_snapshot(&self) -> Option<&BackupSnapshotRecord> {
        if self.selected_backup_id.is_empty() {
            return None;
        }
        self.backup_snapshots
            .iter()
            .find(|s| s.id.eq_ignore_ascii_case(&self.selected_backup_id))
    }

    pub(crate) fn open_user_detail(&mut self, username: &str) {
        let clean = username.trim();
        if clean.is_empty() {
            return;
        }
        self.refresh_users();
        self.selected_user = String::from(clean);
        self.sub_hide_sidebar = false;
        self.open_sub_screen(SubScreen::UserDetail);
    }

    pub(crate) fn handle_launch_args(&mut self, args: &str) -> bool {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(rest) = trimmed.strip_prefix("--app ") {
            return self.open_app_detail_by_id(rest.trim());
        }
        if let Some(rest) = trimmed.strip_prefix("app:") {
            return self.open_app_detail_by_id(rest.trim());
        }
        if trimmed.eq_ignore_ascii_case("--apps") {
            self.navigate(PAGE_APPS);
            return true;
        }
        if trimmed.eq_ignore_ascii_case("--backup") {
            self.navigate(PAGE_BACKUP);
            return true;
        }
        if trimmed.eq_ignore_ascii_case("--update") {
            self.navigate(PAGE_UPDATE);
            return true;
        }
        false
    }


    pub(crate) fn get(&self, key: &str) -> &str {
        self.cfg
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }

    pub(crate) fn get_i32(&self, key: &str, default: i32) -> i32 {
        self.get(key).parse::<i32>().unwrap_or(default)
    }


    pub(crate) fn update_search_placeholder(&mut self) {
        self.search.placeholder = self.loc.tr(
            "settings.search.placeholder",
            "Search settings...",
        );
    }

    pub(crate) fn sub_screen_title(&self, sub: SubScreen) -> String {
        match sub {
            SubScreen::None => String::new(),
            SubScreen::HardwareSpecs => {
                self.loc.tr("settings.about.hw_section", "Hardware Specifications")
            }
            SubScreen::WifiAdvanced => {
                self.loc.tr("settings.wifi.advanced", "Advanced Wi-Fi Settings")
            }
            SubScreen::WifiHardware => {
                self.loc.tr("settings.common.hw_info", "Hardware Information")
            }
            SubScreen::WifiSavedNetworks => {
                self.loc.tr("settings.network.profiles", "Saved Wireless Networks")
            }
            SubScreen::WifiNetworkDetail => {
                let det = self.loc.tr("settings.wifi.detail_title", "Network Details");
                if self.selected_wifi_ssid.is_empty() {
                    det
                } else {
                    alloc::format!("{} — {}", self.selected_wifi_ssid, det)
                }
            }
            SubScreen::EthernetAdvanced => {
                self.loc.tr("settings.ethernet.advanced", "Advanced Ethernet Settings")
            }
            SubScreen::EthernetHardware => {
                self.loc.tr("settings.common.hw_info", "Hardware Information")
            }
            SubScreen::TlsCertificates => {
                self.loc.tr("settings.tls.title", "TLS Certificates & Root CAs")
            }
            SubScreen::VpnAdvanced => {
                self.loc.tr("settings.vpn.advanced", "Advanced VPN Settings")
            }
            SubScreen::VpnHardware => {
                self.loc.tr("settings.common.hw_info", "Hardware Information")
            }
            SubScreen::BluetoothAdvanced => {
                self.loc.tr("settings.bluetooth.advanced", "Advanced Bluetooth Settings")
            }
            SubScreen::StorageMaintenance => {
                self.loc.tr("settings.storage.maint", "Storage Maintenance")
            }
            SubScreen::AppDetail => self
                .selected_app()
                .map(|a| a.name.clone())
                .unwrap_or_else(|| self.loc.tr("settings.apps.detail", "Application Details")),
            SubScreen::PermissionsHub => {
                self.loc.tr("settings.apps.perms_hub_title", "App Permissions")
            }
            SubScreen::AppPermissions => {
                let perms_lbl = self.loc.tr("settings.apps.perms_title", "Permissions");
                match self.selected_app() {
                    Some(a) => alloc::format!("{} — {}", a.name, perms_lbl),
                    None => perms_lbl,
                }
            }
            SubScreen::UserDetail => self
                .selected_user_record()
                .map(|u| u.display_name.clone())
                .unwrap_or_else(|| self.loc.tr("settings.users.detail", "User Account")),
            SubScreen::BackupSnapshotDetail => self
                .selected_backup_snapshot()
                .map(|s| s.name.clone())
                .unwrap_or_else(|| {
                    self.loc
                        .tr("settings.backup.detail_title", "Restore Point Details")
                }),
            SubScreen::UpdateHistory => {
                self.loc.tr("settings.update.history_title", "Update History")
            }
            SubScreen::BluetoothHardware
            | SubScreen::LocationHardware
            | SubScreen::DisplayHardware
            | SubScreen::SoundHardware
            | SubScreen::MouseHardware
            | SubScreen::PowerHardware
            | SubScreen::StorageHardware => {
                self.loc.tr("settings.common.hw_info", "Hardware Information")
            }
        }
    }

    pub(crate) fn page_title(&self) -> String {
        if self.page == PAGE_HOME {
            self.loc.tr("settings.home.page", "Home Page")
        } else {
            let base = category_title(&self.loc, self.page);
            match self.sub_screen {
                SubScreen::None => base,
                sub => alloc::format!("{} / {}", base, self.sub_screen_title(sub)),
            }
        }
    }

    pub(crate) fn query_lower(&self) -> String {
        self.search.text.trim().to_ascii_lowercase()
    }

    pub(crate) fn category_matches(&self, page: usize, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let def = &CATEGORIES[page % PAGE_COUNT];
        let title = category_title(&self.loc, page);
        let desc = category_desc(&self.loc, page);
        let group = group_title(&self.loc, def.group);
        contains_query(&title, query)
            || contains_query(&desc, query)
            || contains_query(&group, query)
    }

    pub(crate) fn matching_categories(&self) -> Vec<usize> {
        let q = self.query_lower();
        (0..PAGE_COUNT)
            .filter(|&p| self.category_matches(p, &q))
            .collect()
    }

    pub(crate) fn reset_search_scrolls(&mut self) {
        self.home_scroll.offset = 0;
        self.sidebar_scroll.offset = 0;
        self.page_scroll.offset = 0;
    }

    pub(crate) fn set_page_and_sub(&mut self, page: usize, sub: SubScreen) {
        self.page = page;
        self.sub_screen = sub;
        self.page_scroll.offset = 0;
        self.home_scroll.offset = 0;
        self.search.clear();
        self.search.focused = false;
        self.res_select.open = false;
        self.tz_select.open = false;
        self.drive_select.open = false;
        self.mon_drag_idx = None;
        self.reload();
        if page == PAGE_APPEARANCE {
            self.ensure_wallpapers_loaded();
            self.sync_wallpaper_selection();
            self.sync_accent_from_cfg();
        }
        if is_live_page(page)
            || matches!(
                sub,
                SubScreen::HardwareSpecs
                    | SubScreen::WifiHardware
                    | SubScreen::WifiNetworkDetail
                    | SubScreen::EthernetHardware
                    | SubScreen::TlsCertificates
                    | SubScreen::VpnHardware
                    | SubScreen::BluetoothHardware
                    | SubScreen::LocationHardware
                    | SubScreen::DisplayHardware
                    | SubScreen::SoundHardware
                    | SubScreen::MouseHardware
                    | SubScreen::PowerHardware
                    | SubScreen::StorageMaintenance
                    | SubScreen::StorageHardware
            )
        {
            self.refresh_hw_status();
        }
        if page == PAGE_WIFI {
            self.refresh_wifi_profiles();
        }
        if page == PAGE_APPS || page == PAGE_NOTIFICATIONS || page == PAGE_PERMISSIONS {
            self.refresh_apps();
            self.refresh_notif_policy();
            self.refresh_loc_policy();
            self.refresh_perm_overrides();
        }
        if page == PAGE_LOCATION {
            self.refresh_apps();
            self.refresh_loc_policy();
        }
        if page == PAGE_USERS || page == PAGE_ADMIN {
            self.refresh_users();
        }
        if page == PAGE_BACKUP || sub == SubScreen::BackupSnapshotDetail {
            self.refresh_backup_state();
        }
        if page == PAGE_UPDATE || sub == SubScreen::UpdateHistory {
            self.refresh_update_state();
        }
        if page == PAGE_STORAGE && sub == SubScreen::None {
            let want_mp = self
                .selected_storage_volume()
                .map(|v| v.mount_point.clone())
                .unwrap_or_else(|| String::from("/"));
            if !self.storage_scan.done || self.storage_scan.mount_point != want_mp {
                self.start_storage_scan();
            }
        }
    }


    pub(crate) fn navigate(&mut self, page: usize) {
        if page == self.page && self.sub_screen == SubScreen::None {
            return;
        }
        self.router.push(SettingsRoute::new(page, SubScreen::None));
        self.set_page_and_sub(page, SubScreen::None);
    }

    pub(crate) fn open_sub_screen(&mut self, sub: SubScreen) {
        if self.sub_screen == sub {
            return;
        }
        self.router.push(SettingsRoute::new(self.page, sub));
        self.set_page_and_sub(self.page, sub);
    }

    #[inline]
    pub(crate) fn is_sidebar_hidden(&self) -> bool {
        self.sub_screen != SubScreen::None && self.sub_hide_sidebar
    }

    pub(crate) fn leave_sub_screen(&mut self) {
        if self.sub_screen != SubScreen::None {
            if self.router.can_back() {
                self.go_back();
            } else {
                self.navigate(self.page);
            }
        }
    }

    pub(crate) fn go_back(&mut self) {
        if self.router.back() {
            let r = self.router.current();
            self.set_page_and_sub(r.page, r.sub);
        }
    }

    pub(crate) fn go_forward(&mut self) {
        if self.router.forward() {
            let r = self.router.current();
            self.set_page_and_sub(r.page, r.sub);
        }
    }

    pub(crate) fn submit_search(&mut self) {
        if let Some(&first) = self.matching_categories().first() {
            if first != self.page {
                self.navigate(first);
            } else {
                self.search.focused = false;
            }
        }
    }
}
