//! # System Settings Command & Action Controller (`src/controllers/action_controller.rs`)

use alloc::format;
use alloc::string::String;

use libartan::{
    audio_play_tone, create_dir, exec_shell, is_image_extension, list_dir_entries, notify, remove,
    spawn_app, sync, write_file,
};
use libartan_ui::ArtanWindow;

use crate::app::SettingsWindow;
use crate::models::blocks::PageAction;
use crate::models::settings_model::*;

impl SettingsWindow {
    pub(crate) fn apply(&mut self, cmd: &str) {
        let out = exec_shell(cmd);
        let fallback = self.loc.tr("settings.status.updated", "Updated");
        self.status = out.lines().next().unwrap_or(&fallback).trim().into();
        self.reload();
        self.refresh_hw_status_for_cmd(cmd);
        if cmd.starts_with("lang") {
            self.loc.reload();
            self.update_search_placeholder();
        }
        if cmd.starts_with("wallpaper") || cmd.starts_with("fx wp") {
            self.sync_wallpaper_selection();
        }
        if cmd.starts_with("theme accent") {
            self.sync_accent_from_cfg();
        }
    }


    pub(crate) fn execute_action(&mut self, win: &ArtanWindow, action: PageAction) {
        match action {
            PageAction::Command(cmd) => {
                self.apply(&cmd);
                self.handle_action_done();
            }
            PageAction::AudioChime => {
                let _ = audio_play_tone(587, 140);
                let _ = audio_play_tone(880, 180);
                self.status = self.loc.tr(
                    "settings.audio.chime_status",
                    "Played hardware DMA audio test chime",
                );
            }
            PageAction::AudioTone(hz, ms) => {
                let _ = audio_play_tone(hz, ms);
                self.status = format!("Played {} Hz hardware audio test tone ({} ms)", hz, ms);
            }
            PageAction::BrowseWallpaper => {
                let title = self
                    .loc
                    .tr("settings.appearance.wp_dialog_title", "Choose Custom Wallpaper");
                let start_dir = "/System/ui/Wallpapers";
                if !win.openFileDialog(TAG_WP_OPEN, &title, start_dir) {
                    self.status = self.loc.tr(
                        "settings.appearance.wp_dialog_err",
                        "Unable to open system file dialog",
                    );
                }
            }
            PageAction::EmptyTrash => {
                let trash_dir = format!("{}/.Trash", self.active_user_home_dir());
                let mut removed = 0usize;
                for ent in list_dir_entries(&trash_dir) {
                    let full = format!("{}/{}", trash_dir, ent.name);
                    if remove(&full) && !ent.name.ends_with(".trashinfo") {
                        removed += 1;
                    }
                }
                let _ = sync();
                self.refresh_hw_status();
                if self.page == PAGE_STORAGE {
                    self.start_storage_scan();
                }
                self.status = format!(
                    "{} ({})",
                    self.loc.tr("settings.storage.trash_emptied", "Trash emptied"),
                    removed
                );
            }
            PageAction::ClearTempFiles => {
                let mut removed = 0usize;
                for ent in list_dir_entries("/Data/Temp") {
                    if !ent.is_dir && ent.name != "welcome.txt" {
                        let full = format!("/Data/Temp/{}", ent.name);
                        if remove(&full) {
                            removed += 1;
                        }
                    }
                }
                let _ = sync();
                self.refresh_hw_status();
                self.start_storage_scan();
                self.status = format!(
                    "{} ({})",
                    self.loc.tr("settings.storage.temp_cleared", "Temporary files cleared"),
                    removed
                );
            }
            PageAction::RescanStorage => {
                self.refresh_hw_status();
                if self.sub_screen == SubScreen::StorageMaintenance {
                    self.sub_screen = SubScreen::None;
                    self.page_scroll.offset = 0;
                }
                self.start_storage_scan();
                self.status = self
                    .loc
                    .tr("settings.storage.scanning_status", "Scanning storage usage...");
            }
            PageAction::RefreshHw => {
                self.refresh_hw_status();
                self.reload();
                self.status = self
                    .loc
                    .tr("settings.status.refreshed", "Hardware status refreshed");
            }
            PageAction::SetLang(index) => {
                if let Some(info) = self.locales.get(index) {
                    let code = info.code.clone();
                    let cmd = format!("lang set {}", code);
                    self.apply(&cmd);
                    self.loc.reload();
                    self.update_search_placeholder();
                    self.handle_action_done();
                }
            }
            PageAction::OpenQuick => {
                self.apply("quick");
                self.handle_action_done();
            }
            PageAction::OpenNotifications => {
                self.apply("notify");
                self.handle_action_done();
            }
            PageAction::DndToggle => {
                self.apply("notify dnd");
                self.handle_action_done();
            }
            PageAction::NotificationsClear => {
                self.apply("notify clear");
                self.handle_action_done();
            }
            PageAction::OpenSubScreen(sub) => {
                self.open_sub_screen(sub);
            }
            PageAction::NavigatePage(target_page) => {
                self.navigate(target_page);
            }
            PageAction::GenerateSystemReport => {
                self.refresh_hw_status();
                let docs_dir = format!("{}/Documents", self.active_user_home_dir());
                let _ = create_dir(&docs_dir);
                let out_path = format!("{}/system-report.txt", docs_dir);
                let mut report = String::new();
                report.push_str("=== Artan OS System Report ===\n");
                report.push_str(&format!("Operating System : Artan OS {}\n", libartan::ARTAN_OS_VERSION));
                report.push_str(&format!("Kernel           : Artan Kernel {} (x86_64 UEFI)\n", libartan::ARTAN_KERNEL_VERSION));
                report.push_str("Developer        : Onur Kol (Artan OS Project)\n");
                report.push_str("Country          : Türkiye\n");
                report.push_str("License          : MIT License — Copyright (c) 2026 Onur\n");
                report.push_str("AI Disclosure    : Artificial intelligence models were utilized during development.\n\n");
                if let Some(ref snap) = self.sys_snap {
                    report.push_str(&format!(
                        "Memory           : {} MiB used / {} MiB total (Heap: {} KiB)\n",
                        snap.used_ram_kib / 1024,
                        snap.total_ram_kib / 1024,
                        snap.heap_used_kib
                    ));
                    report.push_str(&format!(
                        "Runtime          : {} CPU cores | {} tasks | {} syscalls\n",
                        snap.cpu_cores, snap.active_tasks, snap.syscall_count
                    ));
                }
                report.push_str(&format!(
                    "Display          : {} (Native: {})\n\n",
                    self.disp_mon1_res, self.disp_native
                ));
                for (i, sec) in self.hw_tabs.iter().enumerate() {
                    report.push_str(&format!("--- Hardware Section {} ---\n", i + 1));
                    for line in sec {
                        report.push_str(line);
                        report.push('\n');
                    }
                    report.push('\n');
                }
                if !self.mount_lines.is_empty() {
                    report.push_str("--- Mounted Filesystems ---\n");
                    for line in &self.mount_lines {
                        report.push_str(line);
                        report.push('\n');
                    }
                }
                if write_file(&out_path, report.as_bytes()).is_some() {
                    let _ = sync();
                    let msg = self.loc.tr_fmt(
                        "settings.about.report_saved",
                        "System report saved to {path}",
                        &[("path", &out_path)],
                    );
                    self.status = msg.clone();
                    let _ = notify(
                        &self.loc.tr("settings.about.report_title", "System Report Generated"),
                        &msg,
                        1,
                    );
                } else {
                    self.status = self.loc.tr(
                        "settings.about.report_err",
                        "Failed to write system report",
                    );
                }
            }
            PageAction::RefreshApps => {
                self.refresh_apps();
                self.status = self
                    .loc
                    .tr("settings.apps.refreshed", "Installed applications refreshed");
            }
            PageAction::OpenAppDetail(app_id) => {
                self.open_app_detail_by_id(&app_id);
            }
            PageAction::AppOpen(path) => {
                if spawn_app(&path, "").is_some() {
                    self.refresh_apps();
                    self.status = self
                        .loc
                        .tr("settings.apps.launched", "Application launched");
                }
            }
            PageAction::AppForceStop(app_id) => {
                let out = exec_shell(&format!("artapp stop {}", app_id));
                self.refresh_apps();
                let msg = out.trim();
                self.status = if msg.is_empty() {
                    self.loc.tr("settings.apps.stopped_status", "Process stopped")
                } else {
                    String::from(msg)
                };
            }
            PageAction::AppClearDataConfirm(app_id, app_name) => {
                let title = self.loc.tr("settings.apps.clear_data", "Clear Data");
                let body = self.loc.tr_fmt(
                    "settings.apps.clear_data_confirm",
                    "Delete all saved settings and data for '{name}' ({id})?",
                    &[("name", &app_name), ("id", &app_id)],
                );
                let ok_lbl = self.loc.tr("settings.apps.clear_btn", "Clear");
                if !win.confirmDialog(TAG_APP_CLEAR_DATA, 1, &title, &body, &ok_lbl) {
                    let _ = exec_shell(&format!("artapp clear_data {}", app_id));
                    let _ = exec_shell(&format!("artapp clear_cache {}", app_id));
                    self.refresh_apps();
                    self.status = self
                        .loc
                        .tr("settings.apps.data_cleared", "Application data cleared");
                }
            }
            PageAction::AppClearCache(app_id) => {
                let _ = exec_shell(&format!("artapp clear_cache {}", app_id));
                self.refresh_apps();
                self.status = self
                    .loc
                    .tr("settings.apps.cache_cleared", "Application cache cleared");
            }
            PageAction::AppUninstallConfirm(app_id, app_name) => {
                let title = self
                    .loc
                    .tr("launcher.ctx.uninstall_title", "Uninstall Application");
                let body = self.loc.tr_fmt(
                    "launcher.ctx.uninstall_body",
                    "Remove '{name}' ({id}) from Artan OS?\nUser files outside the app package will not be affected.",
                    &[("name", &app_name), ("id", &app_id)],
                );
                let ok_lbl = self.loc.tr("settings.apps.uninstall_btn", "Uninstall");
                if !win.confirmDialog(TAG_APP_UNINSTALL, 1, &title, &body, &ok_lbl) {
                    let _ = exec_shell(&format!("artapp uninstall {}", app_id));
                    self.selected_app_id.clear();
                    self.refresh_apps();
                    self.navigate(PAGE_APPS);
                    self.status = self
                        .loc
                        .tr("settings.apps.uninstalled", "Application uninstalled");
                }
            }
            PageAction::OpenUserDetail(username) => {
                self.open_user_detail(&username);
            }
            PageAction::UserAddPrompt => {
                let title = self.loc.tr("settings.users.add_title", "Add New User");
                let prompt = self.loc.tr(
                    "settings.users.add_name_prompt",
                    "Enter username for the new account:",
                );
                if !win.inputDialog(TAG_USER_ADD_NAME, 4, &title, &prompt, "") {
                    self.status = self.loc.tr(
                        "settings.appearance.wp_dialog_err",
                        "Unable to open system dialog",
                    );
                }
            }
            PageAction::UserChangePasswordPrompt(username) => {
                self.selected_user = username.clone();
                let title = self.loc.tr("settings.users.change_pw", "Change Password");
                let prompt = self.loc.tr_fmt(
                    "settings.users.change_pw_prompt",
                    "Enter new password for '{user}' (leave blank to remove password):",
                    &[("user", &username)],
                );
                let _ = win.passwordDialog(TAG_USER_PASSWD, 4, &title, &prompt);
            }
            PageAction::UserSetRole(username, role) => {
                let out = exec_shell(&format!("userrole {} {}", username, role));
                self.refresh_users();
                self.reload();
                let msg = out.trim();
                self.status = if msg.is_empty() {
                    self.loc.tr("settings.users.role_updated", "Account role updated")
                } else {
                    String::from(msg)
                };
            }
            PageAction::UserDeleteConfirm(username, display_name) => {
                self.selected_user = username.clone();
                let title = self.loc.tr("settings.users.delete_title", "Delete Account");
                let body = self.loc.tr_fmt(
                    "settings.users.delete_confirm",
                    "Remove local account '{name}' (@{user}) from Artan OS?",
                    &[("name", &display_name), ("user", &username)],
                );
                let ok_lbl = self.loc.tr("settings.users.delete_btn", "Delete");
                let _ = win.confirmDialog(TAG_USER_DELETE, 1, &title, &body, &ok_lbl);
            }
            PageAction::AdminTestPrompt => {
                let title = self
                    .loc
                    .tr("uac.title", "Administrator Authentication");
                let prompt = if !self.get("uac_mode").eq_ignore_ascii_case("password") {
                    self.loc.tr(
                        "uac.confirm_prompt",
                        "Allow this operation to proceed with administrator privileges?",
                    )
                } else {
                    self.loc.tr(
                        "uac.prompt",
                        "Enter Administrator password to continue:",
                    )
                };
                let app_lbl = self.loc.tr("settings.title", "System Settings");
                let _ = win.adminAuthDialog(TAG_ADMIN_TEST, &title, &prompt, &app_lbl);
            }
            PageAction::AdminResetPermsConfirm => {
                let title = self
                    .loc
                    .tr("settings.admin.reset_perms", "Reset Saved App Permissions");
                let body = self.loc.tr(
                    "settings.admin.reset_perms_confirm",
                    "Clear all saved application Allow/Deny runtime permission decisions?",
                );
                let ok_lbl = self.loc.tr("settings.admin.reset_btn", "Reset");
                let _ = win.confirmDialog(TAG_ADMIN_RESET_PERM, 1, &title, &body, &ok_lbl);
            }
            PageAction::ToggleAppNotif(app_id, allow) => {
                let cmd = if allow {
                    format!("notify allow {}", app_id)
                } else {
                    format!("notify block {}", app_id)
                };
                let _ = exec_shell(&cmd);
                self.refresh_notif_policy();
                self.status = if allow {
                    self.loc.tr(
                        "settings.notif.status_allowed",
                        "Application notifications enabled",
                    )
                } else {
                    self.loc.tr(
                        "settings.notif.status_blocked",
                        "Application notifications blocked",
                    )
                };
            }
            PageAction::ResetAppNotifs => {
                let _ = exec_shell("notify reset");
                self.refresh_notif_policy();
                self.status = self.loc.tr(
                    "settings.notif.status_reset",
                    "All application notifications enabled",
                );
            }
            PageAction::ToggleAppLocation(app_id, allow) => {
                let cmd = if allow {
                    format!("location allow {}", app_id)
                } else {
                    format!("location block {}", app_id)
                };
                let _ = exec_shell(&cmd);
                self.refresh_loc_policy();
                self.status = if allow {
                    self.loc.tr(
                        "settings.location.status_app_allowed",
                        "Application location access enabled",
                    )
                } else {
                    self.loc.tr(
                        "settings.location.status_app_blocked",
                        "Application location access blocked",
                    )
                };
            }
            PageAction::ResetAppLocations => {
                let _ = exec_shell("location reset");
                self.refresh_loc_policy();
                self.status = self.loc.tr(
                    "settings.location.status_apps_reset",
                    "All application location permissions reset",
                );
            }
            PageAction::OpenAppPermissions(app_id) => {
                self.selected_app_id = app_id;
                self.sub_hide_sidebar = false;
                self.open_sub_screen(SubScreen::AppPermissions);
            }
            PageAction::ToggleAppCap(app_id, cap, allow) => {
                let cmd = if allow {
                    format!("perm grant {} {}", app_id, cap)
                } else {
                    format!("perm revoke {} {}", app_id, cap)
                };
                let _ = exec_shell(&cmd);
                self.refresh_perm_overrides();
                self.reload();
                self.status = self.loc.tr(
                    "settings.apps.perms_updated",
                    "Application permission updated",
                );
            }
            PageAction::ResetSingleAppPerms(app_id) => {
                let _ = exec_shell(&format!("perm reset {}", app_id));
                let _ = exec_shell(&format!("notify allow {}", app_id));
                let _ = exec_shell(&format!("location allow {}", app_id));
                self.refresh_perm_overrides();
                self.refresh_notif_policy();
                self.refresh_loc_policy();
                self.reload();
                self.status = self.loc.tr(
                    "settings.apps.perms_app_reset",
                    "Application permissions restored to defaults",
                );
            }
            PageAction::OpenWifiNetworkDetail(ssid) => {
                self.selected_wifi_ssid = ssid;
                self.sub_hide_sidebar = false;
                self.open_sub_screen(SubScreen::WifiNetworkDetail);
            }
            PageAction::WifiAddPrompt => {
                let title = self.loc.tr("settings.wifi.add_network", "Add Wireless Network");
                let prompt = self.loc.tr(
                    "settings.wifi.add_prompt",
                    "Enter the wireless network name (SSID) to save and connect:",
                );
                let _ = win.inputDialog(TAG_WIFI_ADD_SSID, 4, &title, &prompt, "");
            }
            PageAction::WifiForgetConfirm(ssid) => {
                self.selected_wifi_ssid = ssid.clone();
                let title = self.loc.tr("settings.wifi.forget_title", "Forget Wireless Network");
                let body = self.loc.tr_fmt(
                    "settings.wifi.forget_confirm",
                    "Remove '{ssid}' from saved wireless networks?",
                    &[("ssid", &ssid)],
                );
                let ok_lbl = self.loc.tr("settings.wifi.forget_btn", "Forget");
                if !win.confirmDialog(TAG_WIFI_FORGET, 1, &title, &body, &ok_lbl) {
                    let _ = exec_shell(&format!("wifi forget {}", ssid));
                    self.selected_wifi_ssid.clear();
                    self.refresh_wifi_profiles();
                    self.reload();
                    self.leave_sub_screen();
                    self.status = self
                        .loc
                        .tr("settings.wifi.forgotten_status", "Wireless network forgotten");
                }
            }
            PageAction::HotspotEditSsidPrompt => {
                let title = self.loc.tr("settings.hotspot.ssid_title", "Network Name (SSID)");
                let prompt = self.loc.tr(
                    "settings.hotspot.ssid_prompt",
                    "Enter the broadcast name (SSID) for your Mobile Hotspot:",
                );
                let cur = {
                    let s = self.get("hotspot_ssid");
                    if s.is_empty() { "Artan-Hotspot" } else { s }
                };
                let _ = win.inputDialog(TAG_HOTSPOT_SSID, 4, &title, &prompt, cur);
            }
            PageAction::HotspotEditPassPrompt => {
                let title = self.loc.tr("settings.hotspot.pass_title", "Hotspot Password");
                let prompt = self.loc.tr(
                    "settings.hotspot.pass_prompt",
                    "Enter a new hotspot password (minimum 8 characters for WPA2/WPA3):",
                );
                let _ = win.passwordDialog(TAG_HOTSPOT_PASS, 4, &title, &prompt);
            }
            PageAction::BackupRefresh => {
                self.refresh_backup_state();
                self.status = self
                    .loc
                    .tr("settings.backup.refreshed", "Backup & recovery status refreshed");
            }
            PageAction::BackupSetScope(full) => {
                self.backup_create_full = full;
                self.status = if full {
                    self.loc.tr(
                        "settings.backup.scope_full_note",
                        "Backup scope: Full system & personal files",
                    )
                } else {
                    self.loc.tr(
                        "settings.backup.scope_sys_note",
                        "Backup scope: System settings & app data",
                    )
                };
            }
            PageAction::BackupCreatePrompt => {
                let title = self
                    .loc
                    .tr("settings.backup.create_title", "Create Restore Point");
                let prompt = self.loc.tr(
                    "settings.backup.create_prompt",
                    "Enter a name for this restore point (saved to hidden ARTAN_RECOVERY):",
                );
                let def_name = if self.backup_create_full {
                    self.loc
                        .tr("settings.backup.default_full_name", "Full System Backup")
                } else {
                    self.loc
                        .tr("settings.backup.default_sys_name", "System Restore Point")
                };
                if !win.inputDialog(TAG_BACKUP_CREATE_NAME, 4, &title, &prompt, &def_name) {
                    self.status = self.loc.tr(
                        "settings.appearance.wp_dialog_err",
                        "Unable to open system dialog",
                    );
                }
            }
            PageAction::BackupOpenSnapshot(id) => {
                self.selected_backup_id = id;
                self.sub_hide_sidebar = false;
                self.open_sub_screen(SubScreen::BackupSnapshotDetail);
            }
            PageAction::BackupRestorePrompt(id) => {
                self.selected_backup_id = id.clone();
                let title = self
                    .loc
                    .tr("settings.backup.restore_dialog_title", "Restore System Backup");
                let prompt = self.loc.tr_fmt(
                    "settings.backup.restore_dialog_body",
                    "Artan OS will restart into Ring 0 Recovery to restore '{id}'. Allow administrator permission to continue?",
                    &[("id", &id)],
                );
                let app_lbl = self
                    .loc
                    .tr("settings.cat.backup.title", "System Backup & Restore");
                let _ = win.adminAuthDialog(TAG_BACKUP_RESTORE_ADMIN, &title, &prompt, &app_lbl);
            }
            PageAction::BackupDeletePrompt(id) => {
                self.selected_backup_id = id.clone();
                let title = self
                    .loc
                    .tr("settings.backup.delete_dialog_title", "Delete Restore Point");
                let body = self.loc.tr_fmt(
                    "settings.backup.delete_dialog_body",
                    "Permanently delete restore point '{id}' from hidden ARTAN_RECOVERY?",
                    &[("id", &id)],
                );
                let ok_lbl = self.loc.tr("settings.users.delete_btn", "Delete");
                let _ = win.confirmDialog(TAG_BACKUP_DELETE_CONFIRM, 1, &title, &body, &ok_lbl);
            }
            PageAction::BackupRepairPrompt => {
                let title = self
                    .loc
                    .tr("settings.backup.repair_title", "Repair System Files");
                let body = self.loc.tr(
                    "settings.backup.repair_confirm",
                    "Verify /System against the hidden ARTAN_RECOVERY factory image and repair any missing or corrupt files?",
                );
                let ok_lbl = self.loc.tr("settings.backup.repair_btn", "Repair");
                let _ = win.confirmDialog(TAG_BACKUP_REPAIR_CONFIRM, 1, &title, &body, &ok_lbl);
            }
            PageAction::BackupResetSoftPrompt => {
                let title = self
                    .loc
                    .tr("settings.backup.reset_soft_title", "Factory Reset (Keep Personal Files)");
                let prompt = self.loc.tr(
                    "settings.backup.reset_soft_confirm",
                    "Artan OS will restart into Ring 0 to reset system settings and app data to factory defaults while keeping /Artan/Users. Continue?",
                );
                let app_lbl = self
                    .loc
                    .tr("settings.cat.backup.title", "System Backup & Restore");
                let _ = win.adminAuthDialog(TAG_BACKUP_RESET_SOFT_ADMIN, &title, &prompt, &app_lbl);
            }
            PageAction::BackupResetFullPrompt => {
                let title = self
                    .loc
                    .tr("settings.backup.reset_full_title", "Full Factory Reset (Erase All Data)");
                let prompt = self.loc.tr(
                    "settings.backup.reset_full_confirm",
                    "WARNING: Artan OS will restart into Ring 0 and erase ALL personal files, accounts and settings back to factory defaults. Continue?",
                );
                let app_lbl = self
                    .loc
                    .tr("settings.cat.backup.title", "System Backup & Restore");
                let _ = win.adminAuthDialog(TAG_BACKUP_RESET_FULL_ADMIN, &title, &prompt, &app_lbl);
            }
            PageAction::BackupCancelPending => {
                let out = exec_shell("backup cancel");
                self.refresh_backup_state();
                let msg = out.trim();
                self.status = if msg.is_empty() {
                    self.loc
                        .tr("settings.backup.pending_cancelled", "Pending operation cancelled")
                } else {
                    String::from(msg)
                };
            }
            PageAction::UpdateRefresh => {
                self.update_status.last_error.clear();
                self.refresh_update_state();
                self.status = self
                    .loc
                    .tr("settings.update.refreshed", "System update status refreshed");
            }
            PageAction::UpdateCheck => {
                let out = exec_shell("update check --raw");
                let first = out.lines().next().unwrap_or("").trim();
                if first.to_ascii_lowercase().contains("update check failed:") {
                    self.update_status.last_error = String::from(first);
                    self.status = String::from(first);
                } else {
                    self.update_status.last_error.clear();
                    self.refresh_update_state();
                    let ntitle = self
                        .loc
                        .tr("settings.cat.update.title", "System Update");
                    if self.update_status.update_available {
                        self.status = self.loc.tr_fmt(
                            "settings.update.status_available",
                            "Update available: Artan OS v{version}",
                            &[("version", &self.update_status.latest_version)],
                        );
                        let _ = notify(&ntitle, &self.status, 1);
                    } else {
                        self.status = self
                            .loc
                            .tr("settings.update.status_uptodate", "Artan OS is up to date");
                    }
                }
            }
            PageAction::UpdateDownload => {
                let out = exec_shell("update download");
                let first = out.lines().next().unwrap_or("").trim();
                if first.to_ascii_lowercase().contains("update download failed:") {
                    self.update_status.last_error = String::from(first);
                    self.status = String::from(first);
                } else {
                    self.update_status.last_error.clear();
                    self.refresh_update_state();
                    self.status = if first.is_empty() {
                        self.loc.tr(
                            "settings.update.status_downloaded",
                            "Update downloaded and verified",
                        )
                    } else {
                        String::from(first)
                    };
                    let ntitle = self
                        .loc
                        .tr("settings.cat.update.title", "System Update");
                    let _ = notify(&ntitle, &self.status, 1);
                }
            }
            PageAction::UpdateInstallRebootPrompt => {
                let ver = if !self.update_status.staged_version.is_empty() {
                    self.update_status.staged_version.clone()
                } else {
                    self.update_status.latest_version.clone()
                };
                let title = self
                    .loc
                    .tr("settings.update.install_dialog_title", "Restart & Install Update");
                let prompt = self.loc.tr_fmt(
                    "settings.update.install_dialog_body",
                    "Artan OS will restart into Ring 0 to verify and install Artan OS v{version} (creating a pre-update restore point if enabled). Continue?",
                    &[("version", &ver)],
                );
                let app_lbl = self
                    .loc
                    .tr("settings.cat.update.title", "System Update");
                let _ = win.adminAuthDialog(TAG_UPDATE_INSTALL_ADMIN, &title, &prompt, &app_lbl);
            }
            PageAction::UpdateCancelPrompt => {
                let title = self
                    .loc
                    .tr("settings.update.cancel_dialog_title", "Cancel Staged Update");
                let body = self.loc.tr(
                    "settings.update.cancel_dialog_body",
                    "Remove the downloaded update package and cancel scheduled installation on next restart?",
                );
                let ok_lbl = self
                    .loc
                    .tr("settings.update.cancel_btn", "Cancel Update");
                let _ = win.confirmDialog(TAG_UPDATE_CANCEL_CONFIRM, 1, &title, &body, &ok_lbl);
            }
            PageAction::UpdateStageLocalPrompt => {
                let title = self.loc.tr(
                    "settings.update.local_dialog_title",
                    "Select Signed Update Package (.artupd)",
                );
                let start_dir = self.active_user_home_dir();
                if !win.openFileDialog(TAG_UPDATE_LOCAL_PKG, &title, &start_dir) {
                    self.status = self.loc.tr(
                        "settings.appearance.wp_dialog_err",
                        "Unable to open system dialog",
                    );
                }
            }
            PageAction::UpdateSetChannel(ch) => {
                let out = exec_shell(&format!("update config channel {}", ch));
                self.update_status.last_error.clear();
                self.refresh_update_state();
                let msg = out.trim();
                self.status = if msg.is_empty() {
                    self.loc
                        .tr("settings.update.channel_updated", "Update channel updated")
                } else {
                    String::from(msg)
                };
            }
            PageAction::UpdateEditUrlPrompt => {
                let title = self
                    .loc
                    .tr("settings.update.url_dialog_title", "Update Server URL");
                let prompt = self.loc.tr(
                    "settings.update.url_dialog_prompt",
                    "Enter GitHub Pages or HTTPS update server base URL (e.g. https://onurkolofficial.github.io/Artan-OS):",
                );
                let cur = self.update_status.server_url.clone();
                if !win.inputDialog(TAG_UPDATE_URL_INPUT, 4, &title, &prompt, &cur) {
                    self.status = self.loc.tr(
                        "settings.appearance.wp_dialog_err",
                        "Unable to open system dialog",
                    );
                }
            }
            PageAction::UpdateToggleAutoCheck(en) => {
                let _ = exec_shell(if en {
                    "update config auto-check on"
                } else {
                    "update config auto-check off"
                });
                self.refresh_update_state();
                self.status = self
                    .loc
                    .tr("settings.update.prefs_saved", "Update preference saved");
            }
            PageAction::UpdateToggleAutoBackup(en) => {
                let _ = exec_shell(if en {
                    "update config auto-backup on"
                } else {
                    "update config auto-backup off"
                });
                self.refresh_update_state();
                self.status = self
                    .loc
                    .tr("settings.update.prefs_saved", "Update preference saved");
            }
        }
    }


    pub(crate) fn handle_dialog_result(
        &mut self,
        win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if tag == TAG_WP_OPEN && accepted {
            let trimmed = value.trim();
            if !trimmed.is_empty() && is_image_extension(trimmed) {
                self.add_or_select_custom_wallpaper(trimmed);
                self.apply(&alloc::format!("wallpaper {}", trimmed));
                return true;
            } else if !trimmed.is_empty() {
                self.status = self.loc.tr(
                    "settings.appearance.wp_invalid",
                    "Selected file is not a supported image format",
                );
                return true;
            }
        } else if tag == TAG_APP_CLEAR_DATA && accepted && !self.selected_app_id.is_empty() {
            let id = self.selected_app_id.clone();
            let _ = exec_shell(&format!("artapp clear_data {}", id));
            let _ = exec_shell(&format!("artapp clear_cache {}", id));
            self.refresh_apps();
            self.status = self.loc.tr(
                "settings.apps.data_cleared",
                "Application data cleared",
            );
            return true;
        } else if tag == TAG_APP_UNINSTALL && accepted && !self.selected_app_id.is_empty() {
            let id = self.selected_app_id.clone();
            let out = exec_shell(&format!("artapp uninstall {}", id));
            self.selected_app_id.clear();
            self.refresh_apps();
            self.navigate(PAGE_APPS);
            self.status = if out.to_ascii_lowercase().contains("failed") {
                String::from(out.trim())
            } else {
                self.loc.tr(
                    "settings.apps.uninstalled",
                    "Application uninstalled",
                )
            };
            return true;
        } else if tag == TAG_USER_ADD_NAME {
            if accepted {
                let clean: String = value
                    .trim()
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                    .collect();
                if clean.is_empty() {
                    self.status = self.loc.tr(
                        "settings.users.invalid_name",
                        "Please enter a valid username (letters, digits, _ or -)",
                    );
                } else {
                    self.pending_new_user = clean.clone();
                    let title = self.loc.tr("settings.users.add_pass_title", "Set Account Password");
                    let prompt = self.loc.tr_fmt(
                        "settings.users.add_pass_prompt",
                        "Enter a password for '{user}' (leave blank for no password):",
                        &[("user", &clean)],
                    );
                    let _ = win.passwordDialog(TAG_USER_ADD_PASS, 4, &title, &prompt);
                }
            } else {
                self.pending_new_user.clear();
            }
            return true;
        } else if tag == TAG_USER_ADD_PASS {
            let uname = core::mem::take(&mut self.pending_new_user);
            if accepted && !uname.is_empty() {
                let pass = value.trim();
                let cmd = if pass.is_empty() {
                    format!("useradd {} standard", uname)
                } else {
                    format!("useradd {} standard {}", uname, pass)
                };
                let out = exec_shell(&cmd);
                self.refresh_users();
                self.reload();
                let msg = out.trim();
                self.status = if msg.is_empty() {
                    self.loc.tr("settings.users.added", "User account created")
                } else {
                    String::from(msg)
                };
            }
            return true;
        } else if tag == TAG_USER_PASSWD && accepted && !self.selected_user.is_empty() {
            let uname = self.selected_user.clone();
            let pass = value.trim();
            let cmd = format!("passwd {} {}", uname, pass);
            let out = exec_shell(&cmd);
            self.refresh_users();
            let msg = out.trim();
            self.status = if msg.is_empty() {
                self.loc.tr("settings.users.passwd_updated", "Password updated")
            } else {
                String::from(msg)
            };
            return true;
        } else if tag == TAG_USER_DELETE && accepted && !self.selected_user.is_empty() {
            let uname = self.selected_user.clone();
            let out = exec_shell(&format!("userdel {}", uname));
            self.selected_user.clear();
            self.refresh_users();
            self.reload();
            self.navigate(PAGE_USERS);
            let msg = out.trim();
            self.status = if msg.is_empty() {
                self.loc.tr("settings.users.deleted", "User account removed")
            } else {
                String::from(msg)
            };
            return true;
        } else if tag == TAG_ADMIN_TEST {
            self.reload();
            self.status = if accepted {
                self.loc.tr(
                    "settings.admin.test_granted",
                    "Administrator permission granted",
                )
            } else {
                self.loc.tr(
                    "settings.admin.test_cancelled",
                    "Administrator permission cancelled",
                )
            };
            return true;
        } else if tag == TAG_ADMIN_RESET_PERM && accepted {
            let _ = exec_shell("perm reset");
            self.refresh_perm_overrides();
            self.reload();
            self.status = self.loc.tr(
                "settings.admin.perms_reset",
                "Saved application permissions reset",
            );
            return true;
        } else if tag == TAG_WIFI_ADD_SSID && accepted {
            let ssid = value.trim();
            if !ssid.is_empty() {
                let _ = exec_shell(&format!("wifi add {}", ssid));
                self.refresh_wifi_profiles();
                self.reload();
                self.status = self.loc.tr_fmt(
                    "settings.wifi.added_status",
                    "Saved wireless network '{ssid}'",
                    &[("ssid", ssid)],
                );
            }
            return true;
        } else if tag == TAG_WIFI_FORGET && accepted && !self.selected_wifi_ssid.is_empty() {
            let ssid = self.selected_wifi_ssid.clone();
            let _ = exec_shell(&format!("wifi forget {}", ssid));
            self.selected_wifi_ssid.clear();
            self.refresh_wifi_profiles();
            self.reload();
            self.leave_sub_screen();
            self.status = self
                .loc
                .tr("settings.wifi.forgotten_status", "Wireless network forgotten");
            return true;
        } else if tag == TAG_HOTSPOT_SSID && accepted {
            let name = value.trim();
            if !name.is_empty() {
                self.apply(&format!("hotspot ssid {}", name));
            }
            return true;
        } else if tag == TAG_HOTSPOT_PASS && accepted {
            let pass = value.trim();
            let sec = self.get("hotspot_security");
            if sec != "open" && pass.len() < 8 {
                self.status = self.loc.tr(
                    "settings.hotspot.pass_short_err",
                    "Password must be at least 8 characters for WPA2/WPA3",
                );
            } else {
                self.apply(&format!("hotspot password {}", pass));
            }
            return true;
        } else if tag == TAG_BACKUP_CREATE_NAME && accepted {
            let scope = if self.backup_create_full { "full" } else { "system" };
            let clean: String = value
                .trim()
                .chars()
                .filter(|c| !c.is_control() && *c != '|' && *c != '=')
                .collect();
            let cmd = if clean.is_empty() {
                format!("backup create {}", scope)
            } else {
                format!("backup create {} {}", scope, clean)
            };
            let out = exec_shell(&cmd);
            self.refresh_backup_state();
            let msg = out.lines().next().unwrap_or("").trim();
            self.status = if msg.is_empty() {
                self.loc
                    .tr("settings.backup.created_status", "Restore point created")
            } else {
                String::from(msg)
            };
            let ntitle = self
                .loc
                .tr("settings.cat.backup.title", "System Backup & Restore");
            let _ = notify(&ntitle, &self.status, 1);
            return true;
        } else if tag == TAG_BACKUP_RESTORE_ADMIN && accepted && !self.selected_backup_id.is_empty()
        {
            let id = self.selected_backup_id.clone();
            let out = exec_shell(&format!("backup restore {} --reboot", id));
            self.refresh_backup_state();
            let msg = out.trim();
            if !msg.is_empty() {
                self.status = String::from(msg);
            }
            return true;
        } else if tag == TAG_BACKUP_DELETE_CONFIRM
            && accepted
            && !self.selected_backup_id.is_empty()
        {
            let id = self.selected_backup_id.clone();
            let out = exec_shell(&format!("backup delete {}", id));
            self.selected_backup_id.clear();
            self.refresh_backup_state();
            self.leave_sub_screen();
            let msg = out.trim();
            self.status = if msg.is_empty() {
                self.loc
                    .tr("settings.backup.deleted_status", "Restore point deleted")
            } else {
                String::from(msg)
            };
            return true;
        } else if tag == TAG_BACKUP_REPAIR_CONFIRM && accepted {
            let out = exec_shell("backup repair");
            self.refresh_backup_state();
            let last_line = out.lines().last().unwrap_or("").trim();
            self.status = if last_line.is_empty() {
                self.loc
                    .tr("settings.backup.repair_done", "System file verification complete")
            } else {
                String::from(last_line)
            };
            let ntitle = self
                .loc
                .tr("settings.backup.repair_title", "Repair System Files");
            let _ = notify(&ntitle, &self.status, 1);
            return true;
        } else if tag == TAG_BACKUP_RESET_SOFT_ADMIN && accepted {
            let out = exec_shell("backup factory-reset soft --reboot");
            self.refresh_backup_state();
            if !out.trim().is_empty() {
                self.status = String::from(out.trim());
            }
            return true;
        } else if tag == TAG_BACKUP_RESET_FULL_ADMIN && accepted {
            let out = exec_shell("backup factory-reset full --reboot");
            self.refresh_backup_state();
            if !out.trim().is_empty() {
                self.status = String::from(out.trim());
            }
            return true;
        } else if tag == TAG_UPDATE_URL_INPUT && accepted {
            let url = value.trim();
            if !url.starts_with("https://") && !url.starts_with("http://") {
                self.status = self.loc.tr(
                    "settings.update.url_invalid",
                    "Server URL must start with https:// or http://",
                );
            } else {
                let out = exec_shell(&format!("update config url {}", url));
                self.update_status.last_error.clear();
                self.refresh_update_state();
                let msg = out.trim();
                self.status = if msg.is_empty() {
                    self.loc
                        .tr("settings.update.url_saved", "Update server URL updated")
                } else {
                    String::from(msg)
                };
            }
            return true;
        } else if tag == TAG_UPDATE_INSTALL_ADMIN && accepted {
            let out = exec_shell("update install --reboot");
            self.refresh_update_state();
            if !out.trim().is_empty() {
                self.status = String::from(out.trim());
            }
            return true;
        } else if tag == TAG_UPDATE_LOCAL_PKG && accepted {
            let trimmed = value.trim();
            if !trimmed.to_ascii_lowercase().ends_with(".artupd") {
                self.status = self.loc.tr(
                    "settings.update.local_invalid",
                    "Selected file must be a signed .artupd update package",
                );
            } else {
                let out = exec_shell(&format!("update stage {}", trimmed));
                let first = out.lines().next().unwrap_or("").trim();
                if first.to_ascii_lowercase().contains("update stage failed:") {
                    self.update_status.last_error = String::from(first);
                    self.status = String::from(first);
                } else {
                    self.update_status.last_error.clear();
                    self.refresh_update_state();
                    self.status = if first.is_empty() {
                        self.loc.tr(
                            "settings.update.local_staged",
                            "Local update package verified and staged",
                        )
                    } else {
                        String::from(first)
                    };
                    let ntitle = self
                        .loc
                        .tr("settings.cat.update.title", "System Update");
                    let _ = notify(&ntitle, &self.status, 1);
                }
            }
            return true;
        } else if tag == TAG_UPDATE_CANCEL_CONFIRM && accepted {
            let out = exec_shell("update cancel");
            self.update_status.last_error.clear();
            self.refresh_update_state();
            let msg = out.trim();
            self.status = if msg.is_empty() {
                self.loc
                    .tr("settings.update.cancelled", "Staged system update cancelled")
            } else {
                String::from(msg)
            };
            return true;
        }
        false
    }


    pub(crate) fn handle_action_done(&mut self) {
        self.reload();
    }
}
