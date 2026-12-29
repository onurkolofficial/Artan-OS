//! Notifications, Users, Admin, Recovery, About, Permissions & Apps settings page builders.

use libartan_ui::Canvas;

use super::*;

impl SettingsWindow {
    pub(super) fn build_system_page(&self, page: usize, blocks_out: &mut Vec<Block>, x: i32, w: i32, y_out: &mut i32) {
        let mut blocks = core::mem::take(blocks_out);
        let mut y = *y_out;
        match page {
            PAGE_NOTIFICATIONS => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.notif.prefs_section", "Notification Preferences"),
                    Some(self.loc.tr(
                        "settings.notif.prefs_sub",
                        "Manage Do Not Disturb, Notification Center and per-application alerts",
                    )),
                );
                let dnd = self.get("dnd") == "true";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_NOTIF_DND_TOG,
                    self.loc.tr("settings.quick.dnd", "Do Not Disturb"),
                    self.loc.tr(
                        "settings.quick.dnd_desc",
                        "Silence incoming toast popups while keeping Notification Center history",
                    ),
                    IconId::Moon,
                    dnd,
                    PageAction::DndToggle,
                );
                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_QUICK_NOTIF,
                    self.loc.tr("settings.quick.center", "Notification Center"),
                    self.loc.tr(
                        "settings.quick.notif_desc",
                        "Open or close the Notification Center overlay",
                    ),
                    IconId::Bell,
                    self.loc.tr("settings.action.toggle", "Toggle"),
                    ButtonVariant::Standard,
                    PageAction::OpenNotifications,
                );
                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_QUICK_CLEAR,
                    self.loc.tr("settings.quick.clear", "Clear Notifications"),
                    self.loc.tr(
                        "settings.quick.clear_desc",
                        "Dismiss all notifications in the Notification Center",
                    ),
                    IconId::Trash,
                    self.loc.tr("settings.action.clear", "Clear"),
                    ButtonVariant::Danger,
                    PageAction::NotificationsClear,
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.notif.apps_section", "Application Notifications"),
                    Some(self.loc.tr(
                        "settings.notif.apps_sub",
                        "Applications with disabled permission will not display any notifications",
                    )),
                );

                for (i, app) in self.apps.iter().enumerate() {
                    let allowed = self.is_app_notif_allowed(&app.id);
                    let desc = if allowed {
                        self.loc.tr("settings.notif.app_allowed", "Notifications allowed")
                    } else {
                        self.loc.tr(
                            "settings.notif.app_blocked",
                            "Notifications blocked — suppressed by system",
                        )
                    };
                    push_app_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_NOTIF_APP_TOG_BASE + i as WidgetId,
                        app.name.clone(),
                        desc,
                        icon_for_app_id(&app.id),
                        allowed,
                        PageAction::ToggleAppNotif(app.id.clone(), !allowed),
                    );
                }

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_NOTIF_RESET_ALL,
                    self.loc.tr("settings.notif.reset_all", "Allow All Applications"),
                    self.loc.tr(
                        "settings.notif.reset_all_desc",
                        "Restore default notification permission for every installed application",
                    ),
                    IconId::Refresh,
                    self.loc.tr("settings.admin.reset_btn", "Reset"),
                    ButtonVariant::Standard,
                    PageAction::ResetAppNotifs,
                );
            }
            PAGE_USERS => {
                if self.sub_screen == SubScreen::UserDetail {
                    let user_opt = self.selected_user_record().cloned();
                    let admin_count = self
                        .users
                        .iter()
                        .filter(|u| u.role.eq_ignore_ascii_case("admin"))
                        .count();
                    if let Some(u) = user_opt {
                        let is_adm = u.role.eq_ignore_ascii_case("admin");
                        let role_lbl = if is_adm {
                            self.loc.tr("user.role.admin", "Administrator")
                        } else {
                            self.loc.tr("user.role.standard", "Standard User")
                        };
                        let pw_lbl = if u.has_password {
                            self.loc.tr("settings.users.pw_set", "Password protected")
                        } else {
                            self.loc.tr("settings.users.pw_none", "No password set")
                        };
                        let det_lines = vec![
                            format!(
                                "{}: {} (@{})",
                                self.loc.tr("settings.users.account", "Account"),
                                u.display_name,
                                u.username
                            ),
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.users.role_label", "Account Role"),
                                role_lbl
                            ),
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.users.home_dir", "Home Directory"),
                                u.home_dir
                            ),
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.users.password_state", "Password"),
                                pw_lbl
                            ),
                        ];
                        push_info_card(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            u.display_name.clone(),
                            if is_adm { IconId::ShieldAdmin } else { IconId::User },
                            det_lines,
                        );

                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc.tr("settings.users.manage_sec", "Account Management"),
                            None,
                        );

                        push_button(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_USER_PASSWD,
                            self.loc.tr("settings.users.change_pw", "Change Password"),
                            self.loc.tr(
                                "settings.users.change_pw_desc",
                                "Set or update the login password for this account",
                            ),
                            IconId::Lock,
                            self.loc.tr("settings.users.change_pw_btn", "Change"),
                            ButtonVariant::Primary,
                            PageAction::UserChangePasswordPrompt(u.username.clone()),
                        );

                        push_segmented(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_USER_ROLE_SEG,
                            self.loc.tr("settings.users.role_label", "Account Role"),
                            self.loc.tr(
                                "settings.users.role_desc",
                                "Administrators can modify system settings, users and protected files",
                            ),
                            IconId::ShieldAdmin,
                            vec![
                                self.loc.tr("user.role.standard", "Standard User"),
                                self.loc.tr("user.role.admin", "Administrator"),
                            ],
                            Some(if is_adm { 1 } else { 0 }),
                            vec![
                                PageAction::UserSetRole(u.username.clone(), String::from("standard")),
                                PageAction::UserSetRole(u.username.clone(), String::from("admin")),
                            ],
                        );

                        if !u.is_active {
                            push_button(
                                &mut blocks,
                                x,
                                w,
                                &mut y,
                                ID_USER_SWITCH,
                                self.loc.tr("settings.system.switch_user", "Switch User"),
                                self.loc.tr(
                                    "settings.users.switch_to_desc",
                                    "Open the sign-in screen to switch to this account",
                                ),
                                IconId::UserSwitch,
                                self.loc.tr("settings.system.switch_user", "Switch User"),
                                ButtonVariant::Standard,
                                PageAction::Command(String::from("switchuser")),
                            );
                        }

                        let can_delete = !u.is_active && (!is_adm || admin_count > 1);
                        if can_delete {
                            push_button(
                                &mut blocks,
                                x,
                                w,
                                &mut y,
                                ID_USER_DELETE,
                                self.loc.tr("settings.users.delete_title", "Delete Account"),
                                self.loc.tr(
                                    "settings.users.delete_desc",
                                    "Remove this local user account from Artan OS",
                                ),
                                IconId::Trash,
                                self.loc.tr("settings.users.delete_btn", "Delete"),
                                ButtonVariant::Danger,
                                PageAction::UserDeleteConfirm(
                                    u.username.clone(),
                                    u.display_name.clone(),
                                ),
                            );
                        }
                    } else {
                        blocks.push(Block::Note {
                            rect: Rect::new(x, y, w, 40),
                            text: self
                                .loc
                                .tr("settings.users.not_found", "Selected user account not found."),
                        });
                    }
                } else {
                    let uname = self.get("user");
                    let dname = self.get("display_name");
                    let disp = if dname.is_empty() { uname } else { dname };
                    let urole = self.get("role");
                    let u_lbl = self.loc.tr_fmt(
                        "settings.system.user",
                        "Active User: {user} ({role})",
                        &[("user", uname), ("role", urole)],
                    );
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.users.section", "Active Session"),
                        Some(u_lbl),
                    );

                    let acct_lines = vec![
                        format!(
                            "{}: {} (@{})",
                            self.loc.tr("settings.users.account", "Account"),
                            disp,
                            uname
                        ),
                        format!(
                            "{}: {}",
                            self.loc.tr("settings.users.role_label", "Account Role"),
                            urole
                        ),
                        format!(
                            "{}: {}",
                            self.loc.tr("settings.users.home_dir", "Home Directory"),
                            self.active_user_home_dir()
                        ),
                        format!(
                            "{}: {}",
                            self.loc.tr("settings.users.session_state", "Session State"),
                            self.get("session")
                        ),
                    ];
                    push_info_card(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.users.profile", "User Profile"),
                        IconId::User,
                        acct_lines,
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.users.accounts_sec", "Local User Accounts"),
                        Some(self.loc.tr(
                            "settings.users.accounts_sub",
                            "Select an account to change password, role, or remove it",
                        )),
                    );

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_USER_ADD,
                        self.loc.tr("settings.users.add_title", "Add New User"),
                        self.loc.tr(
                            "settings.users.add_desc",
                            "Create a new local user account with its own home directory",
                        ),
                        IconId::User,
                        self.loc.tr("settings.users.add_btn", "Add User"),
                        ButtonVariant::Primary,
                        PageAction::UserAddPrompt,
                    );

                    let user_items: Vec<ListEntry> = self
                        .users
                        .iter()
                        .enumerate()
                        .map(|(i, u)| {
                            let is_adm = u.role.eq_ignore_ascii_case("admin");
                            let role_short = if is_adm {
                                self.loc.tr("user.role.admin", "Administrator")
                            } else {
                                self.loc.tr("user.role.standard", "Standard User")
                            };
                            let badge = if u.is_active {
                                format!(
                                    "{} · {}",
                                    role_short,
                                    self.loc.tr("settings.users.active_badge", "Active")
                                )
                            } else {
                                role_short
                            };
                            ListEntry {
                                id: ID_USER_ROW_BASE + i as WidgetId,
                                title: u.display_name.clone(),
                                subtitle: format!("@{} · {}", u.username, u.home_dir),
                                badge,
                                icon: Some(if is_adm {
                                    IconId::ShieldAdmin
                                } else {
                                    IconId::User
                                }),
                                selected: u.is_active,
                                action: PageAction::OpenUserDetail(u.username.clone()),
                            }
                        })
                        .collect();
                    if !user_items.is_empty() {
                        push_option_list(&mut blocks, x, w, &mut y, user_items);
                    }

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.users.signin_sec", "Sign-In & Session"),
                        None,
                    );

                    let boot = self.get("boot_login") == "true";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BOOT_LOGIN_TOG,
                        self.loc.tr(
                            "settings.system.boot_login",
                            "Require Sign-In Screen on Boot",
                        ),
                        self.loc.tr(
                            "settings.system.boot_login_desc",
                            "Ask for a user account and password when Artan OS starts",
                        ),
                        IconId::UserSwitch,
                        boot,
                        PageAction::Command(String::from(if boot {
                            "session bootlogin off"
                        } else {
                            "session bootlogin on"
                        })),
                    );
                    let rect = Rect::new(x, y, w, CHOICE_H);
                    let labels = vec![
                        self.loc.tr("settings.system.lock", "Lock"),
                        self.loc.tr("settings.system.switch_user", "Switch User"),
                        self.loc.tr("settings.system.sign_out", "Sign Out"),
                    ];
                    let selected = vec![false; 3];
                    let variants = vec![
                        ButtonVariant::Standard,
                        ButtonVariant::Operator,
                        ButtonVariant::Danger,
                    ];
                    let ids = [ID_LOCK_NOW, ID_SWITCH_USER, ID_SIGN_OUT];
                    let actions = vec![
                        PageAction::Command(String::from("lock")),
                        PageAction::Command(String::from("switchuser")),
                        PageAction::Command(String::from("logout")),
                    ];
                    let opts = choice_option_rects(
                        rect,
                        labels.len(),
                        &labels,
                        &selected,
                        &variants,
                        actions,
                        &ids,
                    );
                    push_choice(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.users.actions", "Session Actions"),
                        self.loc.tr(
                            "settings.system.session_desc",
                            "Lock the workstation, switch accounts or end the session",
                        ),
                        IconId::UserSwitch,
                        opts,
                    );
                }
            }
            PAGE_ADMIN => {
                let uac_confirm = !self.get("uac_mode").eq_ignore_ascii_case("password");
                let admin_active = self.get("admin_active") == "true";
                let perm_cnt = self.get("perm_count");
                let perm_cnt_s = if perm_cnt.is_empty() { "0" } else { perm_cnt };

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr(
                        "settings.admin.uac_section",
                        "Administrator Permission Verification",
                    ),
                    Some(self.loc.tr(
                        "settings.admin.uac_sub",
                        "Applies to all administrator, Run as Admin, sudo and app permission dialogs",
                    )),
                );

                let uac_items = vec![
                    ListEntry {
                        id: ID_UAC_MODE_LIST,
                        title: self
                            .loc
                            .tr("settings.admin.mode_password", "Password Required"),
                        subtitle: self.loc.tr(
                            "settings.admin.mode_password_desc",
                            "Ask for the Administrator password before granting elevated permissions",
                        ),
                        badge: if !uac_confirm {
                            self.loc.tr("settings.admin.active_mode", "Active")
                        } else {
                            String::new()
                        },
                        icon: Some(IconId::Lock),
                        selected: !uac_confirm,
                        action: PageAction::Command(String::from("session uac password")),
                    },
                    ListEntry {
                        id: ID_UAC_MODE_LIST + 1,
                        title: self
                            .loc
                            .tr("settings.admin.mode_confirm", "Confirm Only"),
                        subtitle: self.loc.tr(
                            "settings.admin.mode_confirm_desc",
                            "Show a Security confirmation dialog (Cancel / Allow) without typing a password",
                        ),
                        badge: if uac_confirm {
                            self.loc.tr("settings.admin.active_mode", "Active")
                        } else {
                            String::new()
                        },
                        icon: Some(IconId::ShieldAdmin),
                        selected: uac_confirm,
                        action: PageAction::Command(String::from("session uac confirm")),
                    },
                ];
                push_option_list(&mut blocks, x, w, &mut y, uac_items);

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.admin.session_sec", "Session Privilege Status"),
                    None,
                );

                let mode_str = if uac_confirm {
                    self.loc.tr("settings.admin.mode_confirm", "Confirm Only")
                } else {
                    self.loc.tr("settings.admin.mode_password", "Password Required")
                };
                let priv_str = if admin_active {
                    self.loc
                        .tr("settings.admin.clearance_yes", "Administrator Clearance Active")
                } else {
                    self.loc
                        .tr("settings.admin.clearance_no", "Standard User (Elevation Required)")
                };
                let info_lines = vec![
                    format!(
                        "{}: {} ({})",
                        self.loc.tr("settings.users.account", "Account"),
                        self.get("user"),
                        self.get("role")
                    ),
                    format!(
                        "{}: {}",
                        self.loc.tr("settings.admin.clearance_lbl", "Privileges"),
                        priv_str
                    ),
                    format!(
                        "{}: {}",
                        self.loc.tr("settings.admin.mode_lbl", "Verification Mode"),
                        mode_str
                    ),
                    format!(
                        "{}: {}",
                        self.loc
                            .tr("settings.admin.perm_rules_lbl", "Saved App Permission Rules"),
                        perm_cnt_s
                    ),
                ];
                push_info_card(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc
                        .tr("settings.admin.status_card", "Privilege Summary"),
                    IconId::ShieldAdmin,
                    info_lines,
                );

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_ADMIN_TEST,
                    self.loc
                        .tr("settings.admin.test_title", "Test Administrator Dialog"),
                    self.loc.tr(
                        "settings.admin.test_desc",
                        "Preview the active administrator permission dialog right now",
                    ),
                    IconId::ShieldAdmin,
                    self.loc.tr("settings.admin.test_btn", "Test Prompt"),
                    ButtonVariant::Primary,
                    PageAction::AdminTestPrompt,
                );

                if admin_active {
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ADMIN_DROP,
                        self.loc
                            .tr("settings.admin.drop_title", "Drop Temporary Elevation"),
                        self.loc.tr(
                            "settings.admin.drop_desc",
                            "Return an elevated Standard session back to normal privileges",
                        ),
                        IconId::LogOut,
                        self.loc.tr("settings.admin.drop_btn", "Drop"),
                        ButtonVariant::Standard,
                        PageAction::Command(String::from("sudo drop")),
                    );
                } else {
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ADMIN_ELEVATE,
                        self.loc
                            .tr("settings.admin.elevate_title", "Elevate Current Session"),
                        self.loc.tr(
                            "settings.admin.elevate_desc",
                            "Request temporary Administrator privileges for this session",
                        ),
                        IconId::ShieldAdmin,
                        self.loc.tr("settings.admin.elevate_btn", "Elevate"),
                        ButtonVariant::Operator,
                        PageAction::Command(String::from("sudo")),
                    );
                }

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc
                        .tr("settings.admin.perms_sec", "Application Permission Overrides"),
                    None,
                );

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_ADMIN_RESET_PERM,
                    self.loc
                        .tr("settings.admin.reset_perms", "Reset Saved App Permissions"),
                    self.loc.tr(
                        "settings.admin.reset_perms_desc",
                        "Clear all remembered Allow/Deny runtime permission decisions",
                    ),
                    IconId::Refresh,
                    self.loc.tr("settings.admin.reset_btn", "Reset"),
                    ButtonVariant::Danger,
                    PageAction::AdminResetPermsConfirm,
                );
            }
            PAGE_UPDATE => {
                if self.sub_screen == SubScreen::UpdateHistory {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc
                            .tr("settings.update.history_sec", "Applied System Updates"),
                        Some(self.loc.tr(
                            "settings.update.history_sub",
                            "Verified Artan OS OTA updates installed on this device",
                        )),
                    );

                    if self.update_history.is_empty() {
                        blocks.push(Block::Note {
                            rect: Rect::new(x, y, w, 46),
                            text: self.loc.tr(
                                "settings.update.history_empty",
                                "No system updates have been installed yet.",
                            ),
                        });
                        y += 46 + BLOCK_GAP;
                    } else {
                        let mut rows = Vec::new();
                        for h in &self.update_history {
                            let label = format!(
                                "v{} → v{}  ·  {}  ·  {}",
                                h.from_version, h.to_version, h.channel, h.timestamp
                            );
                            let val = if h.summary.is_empty() {
                                self.loc.tr_fmt(
                                    "settings.backup.files_count",
                                    "{count} file(s)",
                                    &[("count", &format!("{}", h.file_count))],
                                )
                            } else {
                                format!(
                                    "{} ({})",
                                    h.summary,
                                    self.loc.tr_fmt(
                                        "settings.backup.files_count",
                                        "{count} file(s)",
                                        &[("count", &format!("{}", h.file_count))],
                                    )
                                )
                            };
                            rows.push(DetailRow {
                                label,
                                value: val,
                                value_accent: Some(Color::rgb(52, 211, 153)),
                            });
                        }
                        let card_h = (rows.len() as i32) * 56 + 4;
                        blocks.push(Block::DetailCard {
                            rect: Rect::new(x, y, w, card_h),
                            rows,
                            buttons: Vec::new(),
                        });
                        y += card_h + BLOCK_GAP;
                    }
                } else {
                    let st = &self.update_status;
                    let cur_ver = if st.current_version.is_empty() {
                        String::from("1.0.0.2701")
                    } else {
                        st.current_version.clone()
                    };

                    // ── Section 1: System Update Status ──
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc
                            .tr("settings.update.sec_status", "Artan OS Software Update"),
                        Some(self.loc.tr(
                            "settings.update.sec_status_sub",
                            "Receive signed OTA updates verified with Ed25519 over TLS 1.3",
                        )),
                    );

                    let (state_val, state_col) = if st.pending_boot_op {
                        let v = if !st.staged_version.is_empty() {
                            st.staged_version.as_str()
                        } else {
                            st.latest_version.as_str()
                        };
                        (
                            self.loc.tr_fmt(
                                "settings.update.state_pending_reboot",
                                "Scheduled for next restart (v{version})",
                                &[("version", v)],
                            ),
                            Some(Color::rgb(251, 191, 36)),
                        )
                    } else if st.staged_present {
                        (
                            self.loc.tr_fmt(
                                "settings.update.state_staged",
                                "Downloaded & verified (v{version}) — ready to install",
                                &[("version", &st.staged_version)],
                            ),
                            Some(Color::rgb(52, 211, 153)),
                        )
                    } else if st.update_available {
                        (
                            self.loc.tr_fmt(
                                "settings.update.state_available",
                                "Update available: Artan OS v{version}",
                                &[("version", &st.latest_version)],
                            ),
                            Some(Color::rgb(56, 189, 248)),
                        )
                    } else if !st.latest_version.is_empty() {
                        (
                            self.loc.tr_fmt(
                                "settings.update.state_uptodate",
                                "Up to date (latest v{version})",
                                &[("version", &st.latest_version)],
                            ),
                            Some(Color::rgb(52, 211, 153)),
                        )
                    } else {
                        (
                            self.loc
                                .tr("settings.update.state_unchecked", "Not checked yet"),
                            None,
                        )
                    };

                    let ch_lbl = if st.channel.eq_ignore_ascii_case("beta") {
                        self.loc.tr("settings.update.channel_beta", "Beta")
                    } else {
                        self.loc.tr("settings.update.channel_stable", "Stable")
                    };
                    let srv_lbl = if st.server_url.is_empty() {
                        String::from("https://updates.artanos.org")
                    } else {
                        st.server_url.clone()
                    };

                    let mut status_rows = vec![
                        DetailRow {
                            label: self.loc.tr("settings.update.lbl_current", "Installed Version"),
                            value: format!("Artan OS v{}", cur_ver),
                            value_accent: None,
                        },
                        DetailRow {
                            label: self.loc.tr("settings.update.lbl_status", "Update Status"),
                            value: state_val,
                            value_accent: state_col,
                        },
                        DetailRow {
                            label: self.loc.tr("settings.update.lbl_source", "Channel & Cloud Server"),
                            value: format!("{} · {}", ch_lbl, srv_lbl),
                            value_accent: None,
                        },
                    ];

                    if st.dl_active {
                        status_rows.push(DetailRow {
                            label: self.loc.tr("settings.update.lbl_progress", "Download Progress"),
                            value: format!(
                                "{}% ({} / {})",
                                st.dl_pct,
                                format_bytes_human(st.dl_bytes),
                                format_bytes_human(st.dl_total)
                            ),
                            value_accent: Some(Color::rgb(56, 189, 248)),
                        });
                    }

                    if !st.last_error.is_empty() {
                        status_rows.push(DetailRow {
                            label: self.loc.tr("settings.update.lbl_error", "Last Message"),
                            value: st.last_error.clone(),
                            value_accent: Some(Color::rgb(248, 113, 113)),
                        });
                    }

                    let chk_lbl = self
                        .loc
                        .tr("settings.update.check_btn", "Check for Updates");
                    let chk_bw = (Canvas::measure_text(&chk_lbl, 1) + 28).clamp(136, 220);
                    let ref_lbl = self.loc.tr("settings.action.refresh", "Refresh");
                    let ref_bw = (Canvas::measure_text(&ref_lbl, 1) + 28).clamp(96, 160);
                    let btn_y = y + (status_rows.len() as i32) * 56 + 12;
                    let status_card_h = (btn_y + 34 - y) + 14;
                    blocks.push(Block::DetailCard {
                        rect: Rect::new(x, y, w, status_card_h),
                        rows: status_rows,
                        buttons: vec![
                            CardInlineBtn {
                                id: ID_UPDATE_CHECK,
                                rect: Rect::new(x + 16, btn_y, chk_bw, 34),
                                label: chk_lbl,
                                variant: ButtonVariant::Primary,
                                action: PageAction::UpdateCheck,
                            },
                            CardInlineBtn {
                                id: ID_UPDATE_REFRESH,
                                rect: Rect::new(x + 16 + chk_bw + 10, btn_y, ref_bw, 34),
                                label: ref_lbl,
                                variant: ButtonVariant::Standard,
                                action: PageAction::UpdateRefresh,
                            },
                        ],
                    });
                    y += status_card_h + BLOCK_GAP + 4;

                    // ── Section 2: Available or Staged Release Details ──
                    if st.update_available || st.staged_present {
                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            if st.staged_present {
                                self.loc
                                    .tr("settings.update.sec_staged", "Ready to Install")
                            } else {
                                self.loc
                                    .tr("settings.update.sec_available", "Available Update")
                            },
                            Some(self.loc.tr(
                                "settings.update.sec_release_sub",
                                "Cryptographically signed package verified against the official Artan OS key",
                            )),
                        );

                        let target_ver = if st.staged_present {
                            st.staged_version.as_str()
                        } else {
                            st.latest_version.as_str()
                        };
                        let pkg_bytes = if st.staged_present {
                            st.staged_bytes
                        } else {
                            st.package_size
                        };
                        let sig_txt = if st.staged_present && !st.staged_signature.is_empty() {
                            st.staged_signature.clone()
                        } else if !st.signature.is_empty() {
                            st.signature.clone()
                        } else {
                            String::from("Trusted (Artan Official)")
                        };

                        let mut rel_rows = vec![DetailRow {
                            label: self.loc.tr("settings.update.lbl_target", "Release Version"),
                            value: if st.released_at.is_empty() {
                                format!("Artan OS v{}", target_ver)
                            } else {
                                format!("Artan OS v{} ({})", target_ver, st.released_at)
                            },
                            value_accent: Some(Color::rgb(56, 189, 248)),
                        }];
                        if !st.summary.is_empty() {
                            rel_rows.push(DetailRow {
                                label: self.loc.tr("settings.update.lbl_summary", "Summary"),
                                value: st.summary.clone(),
                                value_accent: None,
                            });
                        }
                        if !st.notes.is_empty() {
                            rel_rows.push(DetailRow {
                                label: self.loc.tr("settings.update.lbl_notes", "Release Notes"),
                                value: st.notes.clone(),
                                value_accent: None,
                            });
                        }
                        let size_val = if st.staged_present && st.staged_files > 0 {
                            format!(
                                "{} · {}",
                                format_bytes_human(pkg_bytes),
                                self.loc.tr_fmt(
                                    "settings.backup.files_count",
                                    "{count} file(s)",
                                    &[("count", &format!("{}", st.staged_files))],
                                )
                            )
                        } else {
                            format_bytes_human(pkg_bytes)
                        };
                        rel_rows.push(DetailRow {
                            label: self.loc.tr("settings.update.lbl_size", "Package Size"),
                            value: size_val,
                            value_accent: None,
                        });
                        rel_rows.push(DetailRow {
                            label: self.loc.tr("settings.update.lbl_sig", "Ed25519 Signature"),
                            value: sig_txt,
                            value_accent: Some(Color::rgb(52, 211, 153)),
                        });
                        if st.staged_kernel {
                            rel_rows.push(DetailRow {
                                label: self.loc.tr("settings.update.lbl_scope", "Update Scope"),
                                value: self.loc.tr(
                                    "settings.update.scope_kernel",
                                    "Includes Kernel / UEFI Bootloader update",
                                ),
                                value_accent: Some(Color::rgb(251, 191, 36)),
                            });
                        }

                        let rel_card_h = (rel_rows.len() as i32) * 56 + 4;
                        blocks.push(Block::DetailCard {
                            rect: Rect::new(x, y, w, rel_card_h),
                            rows: rel_rows,
                            buttons: Vec::new(),
                        });
                        y += rel_card_h + BLOCK_GAP;

                        if st.staged_present {
                            push_button(
                                &mut blocks,
                                x,
                                w,
                                &mut y,
                                ID_UPDATE_INSTALL_REBOOT,
                                self.loc.tr(
                                    "settings.update.install_title",
                                    "Restart & Install Update",
                                ),
                                self.loc.tr(
                                    "settings.update.install_desc",
                                    "Restart into Ring 0 to safely apply the verified update with automatic rollback",
                                ),
                                IconId::Reboot,
                                self.loc.tr("settings.update.install_btn", "Restart & Install"),
                                ButtonVariant::Primary,
                                PageAction::UpdateInstallRebootPrompt,
                            );
                            push_button(
                                &mut blocks,
                                x,
                                w,
                                &mut y,
                                ID_UPDATE_CANCEL,
                                self.loc
                                    .tr("settings.update.cancel_title", "Cancel Staged Update"),
                                self.loc.tr(
                                    "settings.update.cancel_desc",
                                    "Remove downloaded .artupd package and clear pending boot installation",
                                ),
                                IconId::Trash,
                                self.loc.tr("settings.update.cancel_btn", "Cancel Update"),
                                ButtonVariant::Danger,
                                PageAction::UpdateCancelPrompt,
                            );
                        } else if st.update_available {
                            let dl_desc = if st.compatible {
                                self.loc.tr(
                                    "settings.update.download_desc",
                                    "Stream signed .artupd package to disk and verify SHA-256 & Ed25519 signature",
                                )
                            } else {
                                self.loc.tr(
                                    "settings.update.incompatible_desc",
                                    "This release requires a newer minimum Artan OS version",
                                )
                            };
                            push_button(
                                &mut blocks,
                                x,
                                w,
                                &mut y,
                                ID_UPDATE_DOWNLOAD,
                                self.loc.tr(
                                    "settings.update.download_title",
                                    "Download & Verify Update",
                                ),
                                dl_desc,
                                IconId::Download,
                                self.loc.tr("settings.update.download_btn", "Download"),
                                ButtonVariant::Primary,
                                PageAction::UpdateDownload,
                            );
                        }
                    }

                    // ── Section 3: Cloud Server & Update Preferences ──
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc
                            .tr("settings.update.sec_prefs", "Update Source & Preferences"),
                        Some(self.loc.tr(
                            "settings.update.sec_prefs_sub",
                            "Configure Google Cloud Run server endpoint, release channel and safety options",
                        )),
                    );

                    let is_beta = st.channel.eq_ignore_ascii_case("beta");
                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_UPDATE_CHANNEL,
                        self.loc.tr("settings.update.channel_title", "Release Channel"),
                        self.loc.tr(
                            "settings.update.channel_desc",
                            "Choose Stable for production releases or Beta for early testing builds",
                        ),
                        IconId::Sliders,
                        vec![
                            self.loc.tr("settings.update.channel_stable", "Stable"),
                            self.loc.tr("settings.update.channel_beta", "Beta"),
                        ],
                        Some(if is_beta { 1 } else { 0 }),
                        vec![
                            PageAction::UpdateSetChannel(String::from("stable")),
                            PageAction::UpdateSetChannel(String::from("beta")),
                        ],
                    );

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_UPDATE_EDIT_URL,
                        self.loc
                            .tr("settings.update.server_title", "Update Server URL"),
                        srv_lbl,
                        IconId::Globe,
                        self.loc.tr("settings.users.change_pw_btn", "Change"),
                        ButtonVariant::Standard,
                        PageAction::UpdateEditUrlPrompt,
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_UPDATE_AUTO_CHECK_TOG,
                        self.loc
                            .tr("settings.update.auto_check_title", "Automatic Update Checks"),
                        self.loc.tr(
                            "settings.update.auto_check_desc",
                            "Periodically check the configured server for signed Artan OS releases",
                        ),
                        IconId::Refresh,
                        st.auto_check,
                        PageAction::UpdateToggleAutoCheck(!st.auto_check),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_UPDATE_AUTO_BACKUP_TOG,
                        self.loc.tr(
                            "settings.update.auto_backup_title",
                            "Automatic Pre-Update Restore Point",
                        ),
                        self.loc.tr(
                            "settings.update.auto_backup_desc",
                            "Save a system restore point to hidden ARTAN_RECOVERY before installing updates",
                        ),
                        IconId::ShieldAdmin,
                        st.auto_backup,
                        PageAction::UpdateToggleAutoBackup(!st.auto_backup),
                    );

                    // ── Section 4: Offline Package, History & Backup ──
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc
                            .tr("settings.update.sec_tools", "Offline Packages & History"),
                        None,
                    );

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_UPDATE_LOCAL_STAGE,
                        self.loc.tr(
                            "settings.update.local_title",
                            "Install from Local .artupd File",
                        ),
                        self.loc.tr(
                            "settings.update.local_desc",
                            "Select a signed .artupd update package from local storage or USB drive",
                        ),
                        IconId::Package,
                        self.loc.tr("settings.update.local_btn", "Browse..."),
                        ButtonVariant::Standard,
                        PageAction::UpdateStageLocalPrompt,
                    );

                    let hist_badge = format!("{}", self.update_history.len());
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_UPDATE_HISTORY_SUB,
                        title: self
                            .loc
                            .tr("settings.update.history_title", "Update History"),
                        desc: self.loc.tr(
                            "settings.update.history_row_desc",
                            "View previously installed Artan OS updates and timestamps",
                        ),
                        badge: hist_badge,
                        icon: IconId::Clock,
                        sub: SubScreen::UpdateHistory,
                    });
                    y += ROW_H + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_UPDATE_OPEN_BACKUP,
                        self.loc
                            .tr("settings.cat.backup.title", "System Backup & Restore"),
                        self.loc.tr(
                            "settings.update.open_backup_desc",
                            "Manage restore points on hidden ARTAN_RECOVERY or roll back system changes",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.apps.open_btn", "Open"),
                        ButtonVariant::Standard,
                        PageAction::NavigatePage(PAGE_BACKUP),
                    );
                }
            }
            PAGE_BACKUP => {
                if self.sub_screen == SubScreen::BackupSnapshotDetail {
                    if let Some(snap) = self.selected_backup_snapshot().cloned() {
                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc
                                .tr("settings.backup.detail_sec", "Restore Point Information"),
                            None,
                        );
                        let scope_lbl = if snap.scope.eq_ignore_ascii_case("full") {
                            self.loc
                                .tr("settings.backup.scope_full", "Full (+ Personal Files)")
                        } else {
                            self.loc
                                .tr("settings.backup.scope_sys", "System & Settings")
                        };
                        let rows = vec![
                            DetailRow {
                                label: self.loc.tr("settings.backup.lbl_name", "Restore Point Name"),
                                value: snap.name.clone(),
                                value_accent: None,
                            },
                            DetailRow {
                                label: self.loc.tr("settings.backup.lbl_id", "Snapshot ID"),
                                value: snap.id.clone(),
                                value_accent: None,
                            },
                            DetailRow {
                                label: self.loc.tr("settings.backup.lbl_scope", "Backup Scope"),
                                value: scope_lbl,
                                value_accent: Some(Color::rgb(56, 189, 248)),
                            },
                            DetailRow {
                                label: self.loc.tr("settings.backup.lbl_created", "Created"),
                                value: snap.created.clone(),
                                value_accent: None,
                            },
                            DetailRow {
                                label: self.loc.tr("settings.backup.lbl_version", "Artan OS Version"),
                                value: format!("v{}", snap.os_version),
                                value_accent: None,
                            },
                            DetailRow {
                                label: self.loc.tr("settings.backup.lbl_size", "Files & Size"),
                                value: format!(
                                    "{} · {}",
                                    self.loc.tr_fmt(
                                        "settings.backup.files_count",
                                        "{count} file(s)",
                                        &[("count", &format!("{}", snap.file_count))],
                                    ),
                                    format_bytes_human(snap.total_bytes)
                                ),
                                value_accent: None,
                            },
                        ];
                        let card_h = (rows.len() as i32) * 56 + 4;
                        blocks.push(Block::DetailCard {
                            rect: Rect::new(x, y, w, card_h),
                            rows,
                            buttons: Vec::new(),
                        });
                        y += card_h + BLOCK_GAP + 6;

                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc.tr("settings.backup.detail_actions", "Restore Point Actions"),
                            Some(self.loc.tr(
                                "settings.backup.detail_actions_desc",
                                "Restoring restarts Artan OS into Ring 0 to apply the backup safely before the desktop opens",
                            )),
                        );

                        push_button(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_BACKUP_DETAIL_RESTORE,
                            self.loc
                                .tr("settings.backup.restore_btn_title", "Restore System to This Point"),
                            self.loc.tr(
                                "settings.backup.restore_btn_desc",
                                "Schedule offline Ring 0 restore and restart Artan OS immediately",
                            ),
                            IconId::Refresh,
                            self.loc.tr("settings.backup.restore_btn", "Restore"),
                            ButtonVariant::Primary,
                            PageAction::BackupRestorePrompt(snap.id.clone()),
                        );

                        push_button(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_BACKUP_DETAIL_DELETE,
                            self.loc
                                .tr("settings.backup.delete_btn_title", "Delete Restore Point"),
                            self.loc.tr(
                                "settings.backup.delete_btn_desc",
                                "Permanently delete this backup from hidden ARTAN_RECOVERY",
                            ),
                            IconId::Trash,
                            self.loc.tr("settings.users.delete_btn", "Delete"),
                            ButtonVariant::Danger,
                            PageAction::BackupDeletePrompt(snap.id),
                        );
                    } else {
                        blocks.push(Block::Note {
                            rect: Rect::new(x, y, w, 42),
                            text: self
                                .loc
                                .tr("settings.backup.not_found", "Selected restore point was not found."),
                        });
                    }
                } else {
                    let st = &self.backup_status;

                    // ── Section 1: Hidden Recovery Partition Telemetry ──
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc
                            .tr("settings.backup.sec_partition", "Hidden Recovery Partition"),
                        Some(self.loc.tr(
                            "settings.backup.sec_partition_sub",
                            "Dedicated AFS partition isolated inside Ring 0 (hidden from File Manager and user apps)",
                        )),
                    );

                    let (part_val, part_col) = if st.mounted {
                        let lbl = if st.label.is_empty() { "ARTAN_RECOVERY" } else { st.label.as_str() };
                        (
                            format!(
                                "{} · {} ({})",
                                self.loc.tr("settings.backup.state_ready", "Active & Hidden"),
                                lbl,
                                st.source
                            ),
                            Some(Color::rgb(74, 222, 128)),
                        )
                    } else {
                        (
                            self.loc.tr("settings.backup.state_missing", "Not Detected"),
                            Some(Color::rgb(248, 113, 113)),
                        )
                    };

                    let cap_val = if st.mounted {
                        format!(
                            "{} / {}  ({} {})",
                            format_bytes_human(st.used_bytes),
                            format_bytes_human(st.total_bytes),
                            format_bytes_human(st.free_bytes),
                            self.loc.tr("settings.backup.free_lbl", "free")
                        )
                    } else {
                        String::from("-")
                    };

                    let (fac_val, fac_col) = if st.factory_present {
                        (
                            format!(
                                "{} · v{} · {} ({})",
                                self.loc.tr("settings.backup.factory_ok", "Verified"),
                                st.factory_version,
                                self.loc.tr_fmt(
                                    "settings.backup.files_count",
                                    "{count} file(s)",
                                    &[("count", &format!("{}", st.factory_files))],
                                ),
                                format_bytes_human(st.factory_bytes)
                            ),
                            Some(Color::rgb(56, 189, 248)),
                        )
                    } else {
                        (
                            self.loc.tr("settings.backup.factory_missing", "Not Present"),
                            Some(Color::rgb(251, 191, 36)),
                        )
                    };

                    let status_rows = vec![
                        DetailRow {
                            label: self.loc.tr("settings.backup.lbl_partition", "Recovery Volume"),
                            value: part_val,
                            value_accent: part_col,
                        },
                        DetailRow {
                            label: self.loc.tr("settings.backup.lbl_capacity", "Recovery Storage"),
                            value: cap_val,
                            value_accent: None,
                        },
                        DetailRow {
                            label: self.loc.tr("settings.backup.lbl_factory", "Factory System Image"),
                            value: fac_val,
                            value_accent: fac_col,
                        },
                        DetailRow {
                            label: self.loc.tr("settings.backup.lbl_snap_count", "Saved Restore Points"),
                            value: format!("{}", self.backup_snapshots.len()),
                            value_accent: None,
                        },
                    ];
                    let ref_lbl = self.loc.tr("settings.action.refresh", "Refresh");
                    let ref_bw = (Canvas::measure_text(&ref_lbl, 1) + 28).clamp(96, 180);
                    let ref_by = y + (status_rows.len() as i32) * 56 + 12;
                    let status_card_h = (ref_by + 34 - y) + 14;
                    blocks.push(Block::DetailCard {
                        rect: Rect::new(x, y, w, status_card_h),
                        rows: status_rows,
                        buttons: vec![CardInlineBtn {
                            id: ID_BACKUP_REFRESH,
                            rect: Rect::new(x + 16, ref_by, ref_bw, 34),
                            label: ref_lbl,
                            variant: ButtonVariant::Standard,
                            action: PageAction::BackupRefresh,
                        }],
                    });
                    y += status_card_h + BLOCK_GAP + 4;

                    let has_pending = !st.pending_op.is_empty()
                        && !st.pending_op.eq_ignore_ascii_case("none");
                    if has_pending {
                        let pend_desc = format!(
                            "{}: {} ({})",
                            st.pending_op,
                            if st.pending_note.is_empty() {
                                st.pending_target.as_str()
                            } else {
                                st.pending_note.as_str()
                            },
                            st.pending_at
                        );
                        push_button(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_BACKUP_CANCEL_PENDING,
                            self.loc
                                .tr("settings.backup.pending_title", "Scheduled Boot Operation"),
                            pend_desc,
                            IconId::Clock,
                            self.loc.tr("common.cancel", "Cancel"),
                            ButtonVariant::Danger,
                            PageAction::BackupCancelPending,
                        );
                    }

                    // ── Section 2: System Restore Points ──
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc
                            .tr("settings.backup.sec_snapshots", "System Restore Points"),
                        Some(self.loc.tr(
                            "settings.backup.sec_snapshots_sub",
                            "Create snapshots stored safely in hidden ARTAN_RECOVERY and roll back whenever needed",
                        )),
                    );

                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_BACKUP_SCOPE,
                        self.loc.tr("settings.backup.scope_title", "Backup Scope"),
                        self.loc.tr(
                            "settings.backup.scope_desc",
                            "Choose whether new restore points include personal files in /Artan/Users",
                        ),
                        IconId::Disk,
                        vec![
                            self.loc
                                .tr("settings.backup.scope_sys", "System & Settings"),
                            self.loc
                                .tr("settings.backup.scope_full", "Full (+ Personal Files)"),
                        ],
                        Some(if self.backup_create_full { 1 } else { 0 }),
                        vec![
                            PageAction::BackupSetScope(false),
                            PageAction::BackupSetScope(true),
                        ],
                    );

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BACKUP_CREATE,
                        self.loc
                            .tr("settings.backup.create_title", "Create Restore Point"),
                        self.loc.tr(
                            "settings.backup.create_desc",
                            "Take a new backup snapshot of your current Artan OS state right now",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.backup.create_btn", "Create"),
                        ButtonVariant::Primary,
                        PageAction::BackupCreatePrompt,
                    );

                    if self.backup_snapshots.is_empty() {
                        blocks.push(Block::Note {
                            rect: Rect::new(x, y, w, 44),
                            text: self.loc.tr(
                                "settings.backup.empty_list",
                                "No restore points saved yet. Click 'Create' above to save your first backup.",
                            ),
                        });
                        y += 44 + BLOCK_GAP;
                    } else {
                        let snap_items: Vec<ListEntry> = self
                            .backup_snapshots
                            .iter()
                            .enumerate()
                            .map(|(i, s)| {
                                let sc = if s.scope.eq_ignore_ascii_case("full") {
                                    self.loc.tr("settings.backup.scope_full_short", "Full")
                                } else {
                                    self.loc.tr("settings.backup.scope_sys_short", "System")
                                };
                                ListEntry {
                                    id: ID_BACKUP_SNAP_ROW_BASE + i as WidgetId,
                                    title: s.name.clone(),
                                    subtitle: format!(
                                        "{} · {} · {}",
                                        s.created,
                                        sc,
                                        self.loc.tr_fmt(
                                            "settings.backup.files_count",
                                            "{count} file(s)",
                                            &[("count", &format!("{}", s.file_count))],
                                        )
                                    ),
                                    badge: format_bytes_human(s.total_bytes),
                                    icon: Some(IconId::Refresh),
                                    selected: false,
                                    action: PageAction::BackupOpenSnapshot(s.id.clone()),
                                }
                            })
                            .collect();
                        push_option_list(&mut blocks, x, w, &mut y, snap_items);
                    }

                    // ── Section 3: System Repair & Factory Reset ──
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc
                            .tr("settings.backup.sec_reset", "System Repair & Factory Reset"),
                        Some(self.loc.tr(
                            "settings.backup.sec_reset_sub",
                            "Factory reset restarts into Ring 0 to apply changes cleanly before the desktop loads",
                        )),
                    );

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BACKUP_REPAIR,
                        self.loc
                            .tr("settings.backup.repair_title", "Repair System Files"),
                        self.loc.tr(
                            "settings.backup.repair_desc",
                            "Verify /System against the hidden factory image and restore corrupt files",
                        ),
                        IconId::CheckCircle,
                        self.loc.tr("settings.backup.repair_btn", "Repair"),
                        ButtonVariant::Standard,
                        PageAction::BackupRepairPrompt,
                    );

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BACKUP_RESET_SOFT,
                        self.loc.tr(
                            "settings.backup.reset_soft_title",
                            "Factory Reset (Keep Personal Files)",
                        ),
                        self.loc.tr(
                            "settings.backup.reset_soft_desc",
                            "Reset system configs and app data on restart while keeping /Artan/Users safe",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.backup.reset_btn", "Reset"),
                        ButtonVariant::Operator,
                        PageAction::BackupResetSoftPrompt,
                    );

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BACKUP_RESET_FULL,
                        self.loc.tr(
                            "settings.backup.reset_full_title",
                            "Full Factory Reset (Erase All Data)",
                        ),
                        self.loc.tr(
                            "settings.backup.reset_full_desc",
                            "Erase all user files, local accounts and settings and return to clean factory state",
                        ),
                        IconId::Trash,
                        self.loc.tr("settings.backup.reset_full_btn", "Erase All"),
                        ButtonVariant::Danger,
                        PageAction::BackupResetFullPrompt,
                    );

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BACKUP_ENTER_REC,
                        self.loc
                            .tr("settings.system.recovery", "Kernel Recovery Tools"),
                        self.loc.tr(
                            "settings.backup.enter_rec_desc",
                            "Open the standalone Ring 0 Kernel Recovery Environment now",
                        ),
                        IconId::ShieldAdmin,
                        self.loc.tr("settings.recovery.enter", "Enter Recovery"),
                        ButtonVariant::Standard,
                        PageAction::Command(String::from("recovery enter")),
                    );
                }
            }
            PAGE_RECOVERY => {
                if self.sub_screen == SubScreen::TlsCertificates {
                    self.push_tls_certs_subpage(&mut blocks, x, w, &mut y);
                } else {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.recovery.section", "Kernel Recovery & Security"),
                    Some(self.loc.tr(
                        "settings.recovery.subtitle",
                        "Hardware isolation, TLS Root CAs, package verification, and recovery controls",
                    )),
                );
                let ca_count = {
                    let s = self.get("root_ca_count");
                    if s.is_empty() { "0" } else { s }
                };
                blocks.push(Block::SubNavRow {
                    rect: Rect::new(x, y, w, ROW_H),
                    id: ID_REC_TLS_SUB,
                    title: self.loc.tr("settings.tls.title", "TLS Certificates & Root CAs"),
                    desc: self.loc.tr(
                        "settings.tls.nav_desc",
                        "Manage TLS 1.3 X.509 verification and /System/Security/roots.ca",
                    ),
                    badge: format!("{} CAs", ca_count),
                    icon: IconId::Lock,
                    sub: SubScreen::TlsCertificates,
                });
                y += ROW_H + BLOCK_GAP;

                let sec_lines = if self.sec_lines.is_empty() {
                    vec![String::from("Ring 3 ASLR + W^X + 4 KiB Guard Pages + Ed25519 Package Verification")]
                } else {
                    compact_str(&self.sec_lines, 8)
                };
                push_info_card(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.recovery.security_card", "Kernel Security & Sandbox"),
                    IconId::ShieldAdmin,
                    sec_lines,
                );

                let rrect = Rect::new(x, y, w, CHOICE_H);
                let rlabels = vec![
                    self.loc.tr("settings.recovery.verify", "Verify Packages"),
                    self.loc.tr("settings.recovery.safe_once", "Next Boot: Safe"),
                    self.loc.tr("settings.recovery.normal", "Normal Boot"),
                    self.loc.tr("settings.recovery.reset_ui", "Reset UI"),
                ];
                let rsel = vec![false; 4];
                let rvars = vec![
                    ButtonVariant::Primary,
                    ButtonVariant::Operator,
                    ButtonVariant::Standard,
                    ButtonVariant::Subtle,
                ];
                let rids = [ID_REC_VERIFY, ID_REC_SAFE, ID_REC_NORMAL, ID_REC_RESET_UI];
                let racts = vec![
                    PageAction::Command(String::from("recovery verify")),
                    PageAction::Command(String::from("recovery safe-once")),
                    PageAction::Command(String::from("recovery normal")),
                    PageAction::Command(String::from("recovery reset-ui")),
                ];
                let ropts = choice_option_rects(rrect, 4, &rlabels, &rsel, &rvars, racts, &rids);
                push_choice(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.recovery.tools", "Maintenance & Boot Options"),
                    self.loc.tr(
                        "settings.recovery.tools_desc",
                        "Verify system packages, schedule Safe Mode, or reset UI defaults",
                    ),
                    IconId::ShieldAdmin,
                    ropts,
                );

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_RECOVERY_OPEN,
                    self.loc.tr("settings.system.recovery", "Kernel Recovery Tools"),
                    self.loc.tr(
                        "settings.system.recovery_desc",
                        "Enter the kernel recovery environment for diagnostics and repair",
                    ),
                    IconId::ShieldAdmin,
                    self.loc.tr("settings.recovery.enter", "Enter Recovery"),
                    ButtonVariant::Danger,
                    PageAction::Command(String::from("recovery enter")),
                );
                }
            }
            PAGE_ABOUT => {
                if self.sub_screen == SubScreen::HardwareSpecs {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.hw_cpu_mem", "Processor & Memory"),
                        Some(self.loc.tr(
                            "settings.about.hw_sub_desc",
                            "Live hardware inventory reported by Artan Kernel & .artdrv drivers",
                        )),
                    );
                    let mut cpu_lines = self.hw_tabs.first().cloned().unwrap_or_default();
                    if let Some(ref snap) = self.sys_snap {
                        let total_mib = snap.total_ram_kib / 1024;
                        let used_mib = snap.used_ram_kib / 1024;
                        let free_mib = snap.total_ram_kib.saturating_sub(snap.used_ram_kib) / 1024;
                        cpu_lines.push(format!(
                            "{}: {} MiB / {} MiB ({} MiB free)  |  Heap: {} KiB",
                            self.loc.tr("settings.about.memory", "Memory (RAM)"),
                            used_mib,
                            total_mib,
                            free_mib,
                            snap.heap_used_kib
                        ));
                        cpu_lines.push(format!(
                            "{}: {} CPU cores  |  {} tasks  |  {} syscalls",
                            self.loc.tr("settings.about.runtime", "Runtime"),
                            snap.cpu_cores,
                            snap.active_tasks,
                            snap.syscall_count
                        ));
                    }
                    if cpu_lines.is_empty() {
                        cpu_lines.push(String::from("x86_64 SMP Processor"));
                    }
                    push_info_card(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.hw_cpu_card", "CPU, SMP & Physical Memory"),
                        IconId::Cpu,
                        cpu_lines,
                    );

                    let mut disp_lines = vec![format!(
                        "{}: {} ({} native)",
                        self.loc.tr("settings.about.display", "Display"),
                        self.disp_mon1_res,
                        self.disp_native
                    )];
                    if let Some(t) = self.hw_tabs.get(2) {
                        for l in t {
                            disp_lines.push(l.clone());
                        }
                    }
                    push_info_card(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.hw_gpu_card", "Display, GPU & Input"),
                        IconId::Gpu,
                        disp_lines,
                    );

                    let mut net_aud_lines = self.hw_tabs.get(1).cloned().unwrap_or_default();
                    if net_aud_lines.is_empty() {
                        net_aud_lines.push(self.audio_info.clone());
                    }
                    push_info_card(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.hw_io_card", "Network, Bluetooth & Audio"),
                        IconId::Network,
                        net_aud_lines,
                    );

                    let mut bus_lines = self.hw_tabs.get(3).cloned().unwrap_or_default();
                    for m in self.mount_lines.iter().take(6) {
                        bus_lines.push(m.clone());
                    }
                    if bus_lines.is_empty() {
                        bus_lines.push(String::from("No PCI/storage inventory reported"));
                    }
                    push_info_card(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.hw_bus_card", "Storage, Mounts, USB & PCI Bus"),
                        IconId::Disk,
                        bus_lines,
                    );

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.about.refresh_hw", "Refresh Hardware Specifications"),
                        self.loc.tr(
                            "settings.about.refresh_hw_desc",
                            "Re-query processor, display, storage, and PCI telemetry",
                        ),
                        IconId::Reboot,
                        self.loc.tr("common.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    blocks.push(Block::AboutHero {
                        rect: Rect::new(x, y, w, 92),
                    });
                    y += 92 + BLOCK_GAP;

                    let mut os_lines = Vec::new();
                    os_lines.push(format!(
                        "{}: Artan OS {}",
                        self.loc.tr("settings.about.os_name", "Operating System"),
                        libartan::ARTAN_OS_VERSION
                    ));
                    os_lines.push(format!(
                        "{}: Artan Kernel {} (x86_64 UEFI #![no_std])",
                        self.loc.tr("settings.about.kernel", "Kernel"),
                        libartan::ARTAN_KERNEL_VERSION
                    ));
                    let user = {
                        let u = self.get("user");
                        if u.is_empty() { "artan" } else { u }
                    };
                    let loc_code = {
                        let l = self.get("lang");
                        if l.is_empty() { "en-US" } else { l }
                    };
                    let up_sec = self.sys_snap.as_ref().map(|s| s.uptime_ms / 1000).unwrap_or(0);
                    os_lines.push(format!(
                        "{}: {}   |   {}: {}   |   {}: {}m {}s",
                        self.loc.tr("settings.about.user", "User"),
                        user,
                        self.loc.tr("settings.about.locale", "Locale"),
                        loc_code,
                        self.loc.tr("settings.about.uptime", "Uptime"),
                        up_sec / 60,
                        up_sec % 60
                    ));
                    push_info_card(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.os_section", "Operating System"),
                        IconId::ArtanLogo,
                        os_lines,
                    );

                    // Sub-screen navigation row to dedicated Hardware Specifications screen
                    let hw_badge = if let Some(ref snap) = self.sys_snap {
                        format!("{} Cores · {} MiB", snap.cpu_cores, snap.total_ram_kib / 1024)
                    } else {
                        self.loc.tr("settings.about.view_details", "Details")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_ABOUT_HW_SUB,
                        title: self.loc.tr("settings.about.hw_section", "Hardware Specifications"),
                        desc: self.loc.tr(
                            "settings.about.hw_nav_desc",
                            "View processor, memory, graphics, storage, and PCI bus details",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::HardwareSpecs,
                    });
                    y += ROW_H + BLOCK_GAP + 4;

                    // Developer and Legal Credits section (Country: Türkiye + Generate System Report)
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.dev_section", "Developer and Legal Credits"),
                        None,
                    );
                    let dev_h = 112;
                    let dev_rect = Rect::new(x, y, w, dev_h);
                    let rep_w = 186;
                    let btn_rect = Rect::new(
                        dev_rect.right() - 16 - rep_w,
                        dev_rect.y + (dev_h - 36) / 2,
                        rep_w,
                        36,
                    );
                    blocks.push(Block::DeveloperCredits {
                        rect: dev_rect,
                        btn_rect,
                    });
                    y += dev_h + BLOCK_GAP + 4;

                    // Artificial Intelligence development notice section
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.ai_section", "Artificial Intelligence"),
                        None,
                    );
                    let ai_h = 74;
                    blocks.push(Block::AiNotice {
                        rect: Rect::new(x, y, w, ai_h),
                    });
                }
            }
            PAGE_PERMISSIONS => {
                if self.sub_screen == SubScreen::AppPermissions {
                    self.build_app_permissions_blocks(&mut blocks, x, w, &mut y);
                } else {
                    self.build_permissions_hub_blocks(&mut blocks, x, w, &mut y);
                }
            }
            PAGE_APPS => {
                if self.sub_screen == SubScreen::AppDetail {
                    if let Some(app) = self.selected_app().cloned() {
                        // ── 1. Elevated Hero Card with status badges & split left/right action pills ──
                        type HeroSpec = (WidgetId, IconId, String, ButtonVariant, bool, PageAction);
                        let mut left_specs: Vec<HeroSpec> = Vec::new();
                        left_specs.push((
                            ID_APP_OPEN,
                            IconId::ExternalOpen,
                            self.loc.tr("launcher.ctx.open", "Open"),
                            ButtonVariant::Primary,
                            false,
                            PageAction::AppOpen(app.path.clone()),
                        ));
                        left_specs.push((
                            ID_APP_STOP,
                            IconId::Close,
                            self.loc.tr("settings.apps.force_stop", "Force Stop"),
                            if app.running_pid > 0 {
                                ButtonVariant::Danger
                            } else {
                                ButtonVariant::Standard
                            },
                            app.running_pid == 0,
                            PageAction::AppForceStop(app.id.clone()),
                        ));
                        if !app.is_critical {
                            left_specs.push((
                                ID_APP_UNINSTALL,
                                IconId::Trash,
                                self.loc.tr("settings.apps.uninstall_btn", "Uninstall"),
                                ButtonVariant::Danger,
                                false,
                                PageAction::AppUninstallConfirm(app.id.clone(), app.name.clone()),
                            ));
                        }
                        let right_specs: Vec<HeroSpec> = vec![
                            (
                                ID_APP_HERO_NOTIF,
                                IconId::Bell,
                                self.loc.tr("settings.cat.notifications.title", "Notifications"),
                                ButtonVariant::Operator,
                                false,
                                PageAction::NavigatePage(PAGE_NOTIFICATIONS),
                            ),
                            (
                                ID_APP_HERO_PERMS,
                                IconId::ShieldAdmin,
                                self.loc.tr("settings.apps.perms_title", "Permissions"),
                                ButtonVariant::Operator,
                                false,
                                PageAction::OpenAppPermissions(app.id.clone()),
                            ),
                        ];

                        let pill_h = 34;
                        let gap = 8;
                        let left_x = x + 18;
                        let right_lim = x + w - 18;
                        let inner_w = (right_lim - left_x).max(160);
                        let row_y = y + 102;
                        let measure_pill = |lbl: &str| -> i32 {
                            (14 + 6 + Canvas::measure_text(lbl, 1) + 28).clamp(88, 210)
                        };
                        let left_widths: Vec<i32> =
                            left_specs.iter().map(|s| measure_pill(&s.2)).collect();
                        let right_widths: Vec<i32> =
                            right_specs.iter().map(|s| measure_pill(&s.2)).collect();
                        let left_total_w: i32 = left_widths.iter().sum::<i32>()
                            + gap * (left_widths.len().saturating_sub(1) as i32);
                        let right_total_w: i32 = right_widths.iter().sum::<i32>()
                            + gap * (right_widths.len().saturating_sub(1) as i32);

                        let mut actions: Vec<HeroAction> =
                            Vec::with_capacity(left_specs.len() + right_specs.len());
                        let max_bottom = if left_total_w + 16 + right_total_w <= inner_w {
                            let mut lx = left_x;
                            for ((id, icon, label, variant, disabled, action), bw) in
                                left_specs.into_iter().zip(left_widths.into_iter())
                            {
                                actions.push(HeroAction {
                                    id,
                                    rect: Rect::new(lx, row_y, bw, pill_h),
                                    icon,
                                    label,
                                    variant,
                                    disabled,
                                    action,
                                });
                                lx += bw + gap;
                            }
                            let mut rx = right_lim - right_total_w;
                            for ((id, icon, label, variant, disabled, action), bw) in
                                right_specs.into_iter().zip(right_widths.into_iter())
                            {
                                actions.push(HeroAction {
                                    id,
                                    rect: Rect::new(rx, row_y, bw, pill_h),
                                    icon,
                                    label,
                                    variant,
                                    disabled,
                                    action,
                                });
                                rx += bw + gap;
                            }
                            row_y + pill_h
                        } else {
                            let mut bx = left_x;
                            let mut by = row_y;
                            for ((id, icon, label, variant, disabled, action), bw) in
                                left_specs.into_iter().zip(left_widths.into_iter())
                            {
                                if bx + bw > right_lim && bx > left_x {
                                    bx = left_x;
                                    by += pill_h + gap;
                                }
                                actions.push(HeroAction {
                                    id,
                                    rect: Rect::new(bx, by, bw, pill_h),
                                    icon,
                                    label,
                                    variant,
                                    disabled,
                                    action,
                                });
                                bx += bw + gap;
                            }
                            by += pill_h + gap;
                            if right_total_w <= inner_w {
                                let mut rx = right_lim - right_total_w;
                                for ((id, icon, label, variant, disabled, action), bw) in
                                    right_specs.into_iter().zip(right_widths.into_iter())
                                {
                                    actions.push(HeroAction {
                                        id,
                                        rect: Rect::new(rx, by, bw, pill_h),
                                        icon,
                                        label,
                                        variant,
                                        disabled,
                                        action,
                                    });
                                    rx += bw + gap;
                                }
                            } else {
                                let mut rx = left_x;
                                for ((id, icon, label, variant, disabled, action), bw) in
                                    right_specs.into_iter().zip(right_widths.into_iter())
                                {
                                    if rx + bw > right_lim && rx > left_x {
                                        rx = left_x;
                                        by += pill_h + gap;
                                    }
                                    actions.push(HeroAction {
                                        id,
                                        rect: Rect::new(rx, by, bw, pill_h),
                                        icon,
                                        label,
                                        variant,
                                        disabled,
                                        action,
                                    });
                                    rx += bw + gap;
                                }
                            }
                            by + pill_h
                        };
                        let hero_h = (max_bottom - y) + 16;
                        blocks.push(Block::AppHero {
                            rect: Rect::new(x, y, w, hero_h),
                            icon: icon_for_app_id(&app.id),
                            name: app.name.clone(),
                            app_id: app.id.clone(),
                            version: app.version.clone(),
                            running_pid: app.running_pid,
                            is_critical: app.is_critical,
                            signature: app.signature.clone(),
                            actions,
                        });
                        y += hero_h + BLOCK_GAP + 6;

                        // ── 2. Application Information (Grouped Card with thin dividers) ──
                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc.tr("settings.apps.info_section", "Application Information"),
                            None,
                        );
                        let (status_val, status_col) = if app.running_pid > 0 {
                            (
                                self.loc.tr_fmt(
                                    "settings.apps.status_running_pill",
                                    "Running (PID {pid})",
                                    &[("pid", &format!("{}", app.running_pid))],
                                ),
                                Some(Color::rgb(74, 222, 128)),
                            )
                        } else {
                            (
                                self.loc.tr("settings.apps.status_not_running", "Not Running"),
                                None,
                            )
                        };
                        let mut info_rows = vec![
                            DetailRow {
                                label: self.loc.tr("settings.apps.info_path", "Package Path"),
                                value: app.path.clone(),
                                value_accent: None,
                            },
                            DetailRow {
                                label: self.loc.tr("settings.apps.info_id_ver", "Application ID & Version"),
                                value: format!("{}  ·  v{}", app.id, app.version),
                                value_accent: None,
                            },
                            DetailRow {
                                label: self.loc.tr("settings.apps.info_category", "Category"),
                                value: app.category.clone(),
                                value_accent: None,
                            },
                            DetailRow {
                                label: self.loc.tr("settings.apps.info_status", "Process Status"),
                                value: status_val,
                                value_accent: status_col,
                            },
                        ];
                        if !app.description.trim().is_empty() {
                            info_rows.push(DetailRow {
                                label: self.loc.tr("settings.apps.info_desc", "Description"),
                                value: app.description.clone(),
                                value_accent: None,
                            });
                        }
                        let info_h = (info_rows.len() as i32) * 56 + 4;
                        blocks.push(Block::DetailCard {
                            rect: Rect::new(x, y, w, info_h),
                            rows: info_rows,
                            buttons: Vec::new(),
                        });
                        y += info_h + BLOCK_GAP + 6;

                        // ── 3. Storage & Cache (Grouped Card + inline action buttons) ──
                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc.tr("settings.apps.storage_section", "Storage & Cache"),
                            None,
                        );
                        let pkg_str = format_bytes_human(app.file_size);
                        let cache_str = format_bytes_human(self.selected_app_cache_bytes);
                        let data_str = format_bytes_human(self.selected_app_data_bytes);
                        let total_bytes = app
                            .file_size
                            .saturating_add(self.selected_app_data_bytes)
                            .saturating_add(self.selected_app_cache_bytes);
                        let total_str = format_bytes_human(total_bytes);
                        let stor_rows = vec![
                            DetailRow {
                                label: self.loc.tr("settings.apps.info_pkg_size", "Package Size"),
                                value: pkg_str,
                                value_accent: None,
                            },
                            DetailRow {
                                label: self.loc.tr("settings.apps.storage_cache", "Application Cache"),
                                value: cache_str,
                                value_accent: None,
                            },
                            DetailRow {
                                label: self.loc.tr("settings.apps.storage_data", "User Data & Config"),
                                value: format!("{}  ·  /Data/Apps/{}", data_str, app.id),
                                value_accent: None,
                            },
                            DetailRow {
                                label: self.loc.tr("settings.apps.storage_total", "Total Disk Usage"),
                                value: total_str,
                                value_accent: None,
                            },
                        ];
                        let clear_cache_lbl = self.loc.tr("settings.apps.clear_cache", "Clear Cache");
                        let clear_data_lbl = self.loc.tr(
                            "settings.apps.clear_data_cache_btn",
                            "Clear Data & Cache",
                        );
                        let mut sbx = x + 16;
                        let mut sby = y + (stor_rows.len() as i32) * 56 + 12;
                        let sbtn_h = 34;
                        let sright_lim = x + w - 16;
                        let mut stor_btns = Vec::new();
                        for (bid, blbl, bact) in [
                            (
                                ID_APP_CLEAR_CACHE,
                                clear_cache_lbl,
                                PageAction::AppClearCache(app.id.clone()),
                            ),
                            (
                                ID_APP_CLEAR_DATA,
                                clear_data_lbl,
                                PageAction::AppClearDataConfirm(app.id.clone(), app.name.clone()),
                            ),
                        ] {
                            let bw = (Canvas::measure_text(&blbl, 1) + 28).clamp(108, 260);
                            if sbx + bw > sright_lim && sbx > x + 16 {
                                sbx = x + 16;
                                sby += sbtn_h + 8;
                            }
                            stor_btns.push(CardInlineBtn {
                                id: bid,
                                rect: Rect::new(sbx, sby, bw, sbtn_h),
                                label: blbl,
                                variant: ButtonVariant::Standard,
                                action: bact,
                            });
                            sbx += bw + 10;
                        }
                        let stor_h = (sby + sbtn_h - y) + 14;
                        blocks.push(Block::DetailCard {
                            rect: Rect::new(x, y, w, stor_h),
                            rows: stor_rows,
                            buttons: stor_btns,
                        });
                        y += stor_h + BLOCK_GAP + 6;

                        // ── 4. Permissions & Notifications (Grouped Stat Summary Card) ──
                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc.tr(
                                "settings.apps.perms_notif_section",
                                "Permissions & Notifications",
                            ),
                            None,
                        );
                        let notif_allowed = self.is_app_notif_allowed(&app.id);
                        let notif_active_n = if notif_allowed { "1" } else { "0" };
                        let notif_stat = self.loc.tr_fmt(
                            "settings.apps.stat_active_count",
                            "{active}/{total} Active",
                            &[("active", notif_active_n), ("total", "1")],
                        );
                        let notif_col = if notif_allowed {
                            Some(Color::rgb(34, 197, 94))
                        } else {
                            Some(Color::rgb(239, 68, 68))
                        };
                        let notif_desc = if notif_allowed {
                            self.loc.tr(
                                "settings.apps.notif_card_desc",
                                "Configure desktop notification settings for this application",
                            )
                        } else {
                            self.loc.tr(
                                "settings.notif.app_blocked",
                                "Notifications blocked — suppressed by system",
                            )
                        };
                        let (granted_n, total_n) = self.count_app_granted_perms(&app);
                        let perms_stat = self.loc.tr_fmt(
                            "settings.apps.stat_active_count",
                            "{active}/{total} Active",
                            &[
                                ("active", &format!("{}", granted_n)),
                                ("total", &format!("{}", total_n)),
                            ],
                        );
                        let perms_col = if granted_n > 0 {
                            Some(Color::rgb(56, 189, 248))
                        } else {
                            None
                        };
                        let act_row_h = 68;
                        let pn_rows = vec![
                            ActionGroupRow {
                                id: ID_APP_CARD_NOTIF_BTN,
                                row_rect: Rect::new(x, y, w, act_row_h),
                                title: self
                                    .loc
                                    .tr("settings.cat.notifications.title", "Notifications"),
                                desc: notif_desc,
                                stat_label: notif_stat,
                                stat_color: notif_col,
                                action: PageAction::NavigatePage(PAGE_NOTIFICATIONS),
                            },
                            ActionGroupRow {
                                id: ID_APP_CARD_PERMS_BTN,
                                row_rect: Rect::new(x, y + act_row_h, w, act_row_h),
                                title: self.loc.tr("settings.apps.perms_title", "Permissions"),
                                desc: self.loc.tr(
                                    "settings.apps.perms_card_desc",
                                    "Manage hardware, storage, and privacy access permissions",
                                ),
                                stat_label: perms_stat,
                                stat_color: perms_col,
                                action: PageAction::OpenAppPermissions(app.id.clone()),
                            },
                        ];
                        let pn_h = (pn_rows.len() as i32) * act_row_h;
                        blocks.push(Block::ActionGroupCard {
                            rect: Rect::new(x, y, w, pn_h),
                            rows: pn_rows,
                        });
                        y += pn_h + BLOCK_GAP;

                        if app.is_critical {
                            blocks.push(Block::Note {
                                rect: Rect::new(x, y, w, 38),
                                text: self.loc.tr(
                                    "settings.apps.protected_note",
                                    "Core system application — protected from uninstallation.",
                                ),
                            });
                            y += 38 + BLOCK_GAP;
                        }
                    } else {
                        blocks.push(Block::Note {
                            rect: Rect::new(x, y, w, 40),
                            text: self.loc.tr("settings.apps.not_found", "Application not found."),
                        });
                    }
                } else if self.sub_screen == SubScreen::PermissionsHub {
                    self.build_permissions_hub_blocks(&mut blocks, x, w, &mut y);
                } else if self.sub_screen == SubScreen::AppPermissions {
                    self.build_app_permissions_blocks(&mut blocks, x, w, &mut y);
                } else {
                    // Main Applications List page — top Permissions hub navigation row
                    let ov_total = self.perm_overrides.len();
                    let perm_badge = if ov_total > 0 {
                        self.loc.tr_fmt(
                            "settings.apps.perms_rules_badge",
                            "{count} rule(s)",
                            &[("count", &format!("{}", ov_total))],
                        )
                    } else {
                        format!("{}", self.apps.len())
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_APPS_PERMS_NAV,
                        title: self.loc.tr("settings.apps.perms_title", "Permissions"),
                        desc: self.loc.tr(
                            "settings.apps.perms_nav_desc",
                            "Manage file, network, camera, location and notification permissions for apps",
                        ),
                        badge: perm_badge,
                        icon: IconId::ShieldAdmin,
                        sub: SubScreen::PermissionsHub,
                    });
                    y += ROW_H + BLOCK_GAP + 4;

                    let bar_h = 42;
                    let ref_w = 112;
                    blocks.push(Block::AppSearchBar {
                        rect: Rect::new(x, y, w, bar_h),
                        input_rect: Rect::new(x, y + 3, (w - ref_w - 10).max(160), 36),
                        refresh_rect: Rect::new(x + w - ref_w, y + 3, ref_w, 36),
                    });
                    y += bar_h + BLOCK_GAP + 2;

                    let q = self.app_search.text.trim().to_ascii_lowercase();
                    let filtered: Vec<AppRecord> = self
                        .apps
                        .iter()
                        .filter(|a| {
                            q.is_empty()
                                || a.name.to_ascii_lowercase().contains(&q)
                                || a.id.to_ascii_lowercase().contains(&q)
                                || a.category.to_ascii_lowercase().contains(&q)
                                || a.description.to_ascii_lowercase().contains(&q)
                        })
                        .cloned()
                        .collect();

                    let count_lbl = self.loc.tr_fmt(
                        "settings.apps.count",
                        "{count} installed application(s)",
                        &[("count", &format!("{}", filtered.len()))],
                    );
                    push_section(&mut blocks, x, w, &mut y, count_lbl, None);

                    if filtered.is_empty() {
                        blocks.push(Block::Note {
                            rect: Rect::new(x, y, w, 42),
                            text: self.loc.tr(
                                "settings.apps.no_match",
                                "No installed applications match your search.",
                            ),
                        });
                    } else {
                        for (idx, app) in filtered.iter().enumerate() {
                            let badge = if app.running_pid > 0 {
                                format!("PID {}", app.running_pid)
                            } else {
                                format_bytes_human(app.file_size)
                            };
                            let sub = format!("v{} · {} · {}", app.version, app.category, app.id);
                            blocks.push(Block::AppRow {
                                rect: Rect::new(x, y, w, ROW_H),
                                id: ID_APP_ROW_BASE + (idx as WidgetId),
                                icon: icon_for_app_id(&app.id),
                                name: app.name.clone(),
                                subtitle: sub,
                                badge,
                                running: app.running_pid > 0,
                                is_critical: app.is_critical,
                                app_id: app.id.clone(),
                                action: PageAction::OpenAppDetail(app.id.clone()),
                            });
                            y += ROW_H + BLOCK_GAP;
                        }
                    }
                }
            }
            _ => {}
        }
        *blocks_out = blocks;
        *y_out = y;
    }

    fn build_permissions_hub_blocks(&self, blocks: &mut Vec<Block>, x: i32, w: i32, y: &mut i32) {
        let bar_h = 42;
        let ref_w = 112;
        blocks.push(Block::AppSearchBar {
            rect: Rect::new(x, *y, w, bar_h),
            input_rect: Rect::new(x, *y + 3, (w - ref_w - 10).max(160), 36),
            refresh_rect: Rect::new(x + w - ref_w, *y + 3, ref_w, 36),
        });
        *y += bar_h + BLOCK_GAP + 2;

        push_section(
            blocks,
            x,
            w,
            y,
            self.loc
                .tr("settings.apps.perms_hub_sec", "Application Permissions"),
            Some(self.loc.tr(
                "settings.apps.perms_hub_sub",
                "Select an application to customize its allowed system capabilities and privacy access",
            )),
        );

        let q = self.app_search.text.trim().to_ascii_lowercase();
        let filtered: Vec<AppRecord> = self
            .apps
            .iter()
            .filter(|a| {
                q.is_empty()
                    || a.name.to_ascii_lowercase().contains(&q)
                    || a.id.to_ascii_lowercase().contains(&q)
                    || a.category.to_ascii_lowercase().contains(&q)
            })
            .cloned()
            .collect();

        if filtered.is_empty() {
            blocks.push(Block::Note {
                rect: Rect::new(x, *y, w, 42),
                text: self.loc.tr(
                    "settings.apps.no_match",
                    "No installed applications match your search.",
                ),
            });
            *y += 42 + BLOCK_GAP;
        } else {
            for (idx, app) in filtered.iter().enumerate() {
                let (granted, total) = self.count_app_granted_perms(app);
                let ov_cnt = self
                    .perm_overrides
                    .iter()
                    .filter(|(a, _, _)| a.eq_ignore_ascii_case(&app.id))
                    .count();
                let badge = if ov_cnt > 0 {
                    format!(
                        "{}/{} · {}",
                        granted,
                        total,
                        self.loc.tr_fmt(
                            "settings.apps.perms_rules_badge",
                            "{count} rule(s)",
                            &[("count", &format!("{}", ov_cnt))],
                        )
                    )
                } else {
                    format!("{}/{}", granted, total)
                };
                blocks.push(Block::AppRow {
                    rect: Rect::new(x, *y, w, ROW_H),
                    id: ID_PERM_HUB_ROW_BASE + (idx as WidgetId),
                    icon: icon_for_app_id(&app.id),
                    name: app.name.clone(),
                    subtitle: format!("{} · {}", app.category, app.id),
                    badge,
                    running: ov_cnt > 0,
                    is_critical: app.is_critical,
                    app_id: app.id.clone(),
                    action: PageAction::OpenAppPermissions(app.id.clone()),
                });
                *y += ROW_H + BLOCK_GAP;
            }
        }

        push_button(
            blocks,
            x,
            w,
            y,
            ID_PERM_HUB_RESET_ALL,
            self.loc
                .tr("settings.admin.reset_perms", "Reset Saved App Permissions"),
            self.loc.tr(
                "settings.admin.reset_perms_desc",
                "Clear all remembered Allow/Deny runtime permission decisions",
            ),
            IconId::Refresh,
            self.loc.tr("settings.admin.reset_btn", "Reset"),
            ButtonVariant::Danger,
            PageAction::AdminResetPermsConfirm,
        );
    }

    fn build_app_permissions_blocks(&self, blocks: &mut Vec<Block>, x: i32, w: i32, y: &mut i32) {
        if let Some(app) = self.selected_app().cloned() {
            let hero_h = 104;
            blocks.push(Block::AppHero {
                rect: Rect::new(x, *y, w, hero_h),
                icon: icon_for_app_id(&app.id),
                name: app.name.clone(),
                app_id: app.id.clone(),
                version: app.version.clone(),
                running_pid: app.running_pid,
                is_critical: app.is_critical,
                signature: app.signature.clone(),
                actions: Vec::new(),
            });
            *y += hero_h + BLOCK_GAP + 4;

            push_section(
                blocks,
                x,
                w,
                y,
                self.loc
                    .tr("settings.apps.perms_privacy_sec", "Privacy & Alerts"),
                None,
            );

            let notif_allowed = self.is_app_notif_allowed(&app.id);
            push_toggle(
                blocks,
                x,
                w,
                y,
                ID_APP_PERM_NOTIF_TOG,
                self.loc.tr("settings.apps.allow_notif", "Allow Notifications"),
                if notif_allowed {
                    self.loc.tr(
                        "settings.apps.allow_notif_desc",
                        "Allow this application to display banners and Notification Center alerts",
                    )
                } else {
                    self.loc.tr(
                        "settings.notif.app_blocked",
                        "Notifications blocked — suppressed by system",
                    )
                },
                IconId::Bell,
                notif_allowed,
                PageAction::ToggleAppNotif(app.id.clone(), !notif_allowed),
            );

            let loc_allowed = self.is_app_loc_allowed(&app.id);
            push_toggle(
                blocks,
                x,
                w,
                y,
                ID_APP_PERM_LOC_TOG,
                self.loc
                    .tr("settings.apps.perms_allow_loc", "Location Access (GPS)"),
                if loc_allowed {
                    self.loc.tr(
                        "settings.apps.perms_allow_loc_desc",
                        "Allow this application to read system GPS coordinates",
                    )
                } else {
                    self.loc.tr(
                        "settings.location.app_blocked",
                        "Location access blocked",
                    )
                },
                IconId::Location,
                loc_allowed,
                PageAction::ToggleAppLocation(app.id.clone(), !loc_allowed),
            );

            push_section(
                blocks,
                x,
                w,
                y,
                self.loc
                    .tr("settings.apps.perms_caps_sec", "System Capabilities"),
                Some(self.loc.tr(
                    "settings.apps.perms_caps_sub",
                    "Changes take effect immediately and persist across reboots",
                )),
            );

            const CAP_SPECS: &[(&str, &str, &str, IconId)] = &[
                ("fs.read", "settings.apps.cap.fs_read", "Read Storage", IconId::Folder),
                ("fs.write", "settings.apps.cap.fs_write", "Write Storage", IconId::Edit),
                ("fs.apps", "settings.apps.cap.fs_apps", "Manage Applications", IconId::Package),
                ("net", "settings.apps.cap.net", "Network & Internet", IconId::Globe),
                ("audio", "settings.apps.cap.audio", "Audio & Microphone", IconId::Audio),
                ("camera", "settings.apps.cap.camera", "Camera", IconId::Camera),
                ("capture", "settings.apps.cap.capture", "Screen Capture", IconId::Capture),
                ("hw", "settings.apps.cap.hw", "Hardware Control", IconId::Cpu),
                ("sys.cfg", "settings.apps.cap.sys_cfg", "System Configuration", IconId::Sliders),
                ("proc", "settings.apps.cap.proc", "Process Control", IconId::SystemMonitor),
                ("shell", "settings.apps.cap.shell", "Shell Execution", IconId::Terminal),
                ("desktop", "settings.apps.cap.desktop", "Desktop Shortcuts", IconId::Display),
                ("telemetry", "settings.apps.cap.telemetry", "System Telemetry", IconId::Info),
            ];

            for (ci, &(cap, key, def_title, icon)) in CAP_SPECS.iter().enumerate() {
                let (allowed, ov) = self.effective_app_cap(&app, cap);
                let state_desc = match ov {
                    Some(true) => self.loc.tr(
                        "settings.apps.perms_state_allow_ov",
                        "Allowed (custom rule)",
                    ),
                    Some(false) => self.loc.tr(
                        "settings.apps.perms_state_deny_ov",
                        "Denied (custom rule)",
                    ),
                    None if allowed => self.loc.tr(
                        "settings.apps.perms_state_default",
                        "Allowed by app manifest",
                    ),
                    None => self.loc.tr("settings.apps.perms_state_off", "Not granted"),
                };
                push_toggle(
                    blocks,
                    x,
                    w,
                    y,
                    ID_APP_PERM_TOG_BASE + (ci as WidgetId),
                    self.loc.tr(key, def_title),
                    format!("{} · {}", state_desc, cap),
                    icon,
                    allowed,
                    PageAction::ToggleAppCap(app.id.clone(), String::from(cap), !allowed),
                );
            }

            push_button(
                blocks,
                x,
                w,
                y,
                ID_APP_PERMS_RESET,
                self.loc
                    .tr("settings.apps.perms_reset_app", "Reset App Permissions"),
                self.loc.tr(
                    "settings.apps.perms_reset_app_desc",
                    "Restore default manifest, notification and location permissions for this app",
                ),
                IconId::Refresh,
                self.loc.tr("settings.admin.reset_btn", "Reset"),
                ButtonVariant::Standard,
                PageAction::ResetSingleAppPerms(app.id.clone()),
            );
        } else {
            blocks.push(Block::Note {
                rect: Rect::new(x, *y, w, 40),
                text: self.loc.tr("settings.apps.not_found", "Application not found."),
            });
            *y += 40 + BLOCK_GAP;
        }
    }
}
