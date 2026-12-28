//! Notifications, Users, Admin, Recovery, About & Apps settings page builders.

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
                    push_toggle(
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
                        let det_h = 38 + det_lines.len() as i32 * 18 + 12;
                        blocks.push(Block::Info {
                            rect: Rect::new(x, y, w, det_h),
                            title: u.display_name.clone(),
                            icon: if is_adm { IconId::ShieldAdmin } else { IconId::User },
                            lines: det_lines,
                        });
                        y += det_h + BLOCK_GAP;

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
                    let acct_h = 38 + acct_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, acct_h),
                        title: self.loc.tr("settings.users.profile", "User Profile"),
                        icon: IconId::User,
                        lines: acct_lines,
                    });
                    y += acct_h + BLOCK_GAP;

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
                let uac_confirm = self.get("uac_mode").eq_ignore_ascii_case("confirm");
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
                let info_h = 38 + info_lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, info_h),
                    title: self
                        .loc
                        .tr("settings.admin.status_card", "Privilege Summary"),
                    icon: IconId::ShieldAdmin,
                    lines: info_lines,
                });
                y += info_h + BLOCK_GAP;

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
                let sec_h = 38 + sec_lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, sec_h),
                    title: self.loc.tr("settings.recovery.security_card", "Kernel Security & Sandbox"),
                    icon: IconId::ShieldAdmin,
                    lines: sec_lines,
                });
                y += sec_h + BLOCK_GAP;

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
                    let cpu_h = 38 + cpu_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, cpu_h),
                        title: self.loc.tr("settings.about.hw_cpu_card", "CPU, SMP & Physical Memory"),
                        icon: IconId::Cpu,
                        lines: cpu_lines,
                    });
                    y += cpu_h + BLOCK_GAP;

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
                    let disp_h = 38 + disp_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, disp_h),
                        title: self.loc.tr("settings.about.hw_gpu_card", "Display, GPU & Input"),
                        icon: IconId::Gpu,
                        lines: disp_lines,
                    });
                    y += disp_h + BLOCK_GAP;

                    let mut net_aud_lines = self.hw_tabs.get(1).cloned().unwrap_or_default();
                    if net_aud_lines.is_empty() {
                        net_aud_lines.push(self.audio_info.clone());
                    }
                    let na_h = 38 + net_aud_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, na_h),
                        title: self.loc.tr("settings.about.hw_io_card", "Network, Bluetooth & Audio"),
                        icon: IconId::Network,
                        lines: net_aud_lines,
                    });
                    y += na_h + BLOCK_GAP;

                    let mut bus_lines = self.hw_tabs.get(3).cloned().unwrap_or_default();
                    for m in self.mount_lines.iter().take(6) {
                        bus_lines.push(m.clone());
                    }
                    if bus_lines.is_empty() {
                        bus_lines.push(String::from("No PCI/storage inventory reported"));
                    }
                    let bus_h = 38 + bus_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, bus_h),
                        title: self.loc.tr("settings.about.hw_bus_card", "Storage, Mounts, USB & PCI Bus"),
                        icon: IconId::Disk,
                        lines: bus_lines,
                    });
                    y += bus_h + BLOCK_GAP;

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
                    let os_h = 38 + os_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, os_h),
                        title: self.loc.tr("settings.about.os_section", "Operating System"),
                        icon: IconId::ArtanLogo,
                        lines: os_lines,
                    });
                    y += os_h + BLOCK_GAP;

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
            PAGE_APPS => {
                if self.sub_screen == SubScreen::AppDetail {
                    if let Some(app) = self.selected_app().cloned() {
                        let hero_h = 96;
                        blocks.push(Block::AppHero {
                            rect: Rect::new(x, y, w, hero_h),
                            icon: icon_for_app_id(&app.id),
                            name: app.name.clone(),
                            app_id: app.id.clone(),
                            version: app.version.clone(),
                            running_pid: app.running_pid,
                            is_critical: app.is_critical,
                            signature: app.signature.clone(),
                        });
                        y += hero_h + BLOCK_GAP + 4;

                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc.tr("settings.apps.actions_section", "Application Controls"),
                            Some(self.loc.tr(
                                "settings.apps.actions_sub",
                                "Launch, stop active process, or manage local data and cache",
                            )),
                        );

                        // 1. Open Application
                        blocks.push(Block::Button {
                            rect: Rect::new(x, y, w, ROW_H),
                            action_rect: Rect::new(x + w - BUTTON_W - 14, y + (ROW_H - 36) / 2, BUTTON_W, 36),
                            id: ID_APP_OPEN,
                            title: self.loc.tr("settings.apps.open", "Open Application"),
                            desc: app.path.clone(),
                            icon: IconId::ExternalOpen,
                            label: self.loc.tr("launcher.ctx.open", "Open"),
                            variant: ButtonVariant::Primary,
                            action: PageAction::AppOpen(app.path.clone()),
                        });
                        y += ROW_H + BLOCK_GAP;

                        // 2. Force Stop (process stop)
                        let stop_desc = if app.running_pid > 0 {
                            self.loc.tr_fmt(
                                "settings.apps.running_pid",
                                "Currently running (PID {pid})",
                                &[("pid", &format!("{}", app.running_pid))],
                            )
                        } else {
                            self.loc.tr("settings.apps.stopped", "Not currently running")
                        };
                        blocks.push(Block::Button {
                            rect: Rect::new(x, y, w, ROW_H),
                            action_rect: Rect::new(x + w - BUTTON_W - 14, y + (ROW_H - 36) / 2, BUTTON_W, 36),
                            id: ID_APP_STOP,
                            title: self.loc.tr("settings.apps.force_stop", "Force Stop"),
                            desc: stop_desc,
                            icon: IconId::Close,
                            label: self.loc.tr("settings.apps.stop_btn", "Stop"),
                            variant: if app.running_pid > 0 {
                                ButtonVariant::Danger
                            } else {
                                ButtonVariant::Standard
                            },
                            action: PageAction::AppForceStop(app.id.clone()),
                        });
                        y += ROW_H + BLOCK_GAP;

                        // 3. Clear Data
                        let data_str = format_bytes_human(self.selected_app_data_bytes);
                        blocks.push(Block::Button {
                            rect: Rect::new(x, y, w, ROW_H),
                            action_rect: Rect::new(x + w - BUTTON_W - 14, y + (ROW_H - 36) / 2, BUTTON_W, 36),
                            id: ID_APP_CLEAR_DATA,
                            title: self.loc.tr("settings.apps.clear_data", "Clear Data"),
                            desc: self.loc.tr_fmt(
                                "settings.apps.clear_data_desc",
                                "Erase saved settings & app data (/Data/Apps/{id} · {size})",
                                &[("id", &app.id), ("size", &data_str)],
                            ),
                            icon: IconId::Trash,
                            label: self.loc.tr("settings.apps.clear_btn", "Clear"),
                            variant: ButtonVariant::Standard,
                            action: PageAction::AppClearDataConfirm(app.id.clone(), app.name.clone()),
                        });
                        y += ROW_H + BLOCK_GAP;

                        // 4. Clear Cache
                        let cache_str = format_bytes_human(self.selected_app_cache_bytes);
                        blocks.push(Block::Button {
                            rect: Rect::new(x, y, w, ROW_H),
                            action_rect: Rect::new(x + w - BUTTON_W - 14, y + (ROW_H - 36) / 2, BUTTON_W, 36),
                            id: ID_APP_CLEAR_CACHE,
                            title: self.loc.tr("settings.apps.clear_cache", "Clear Cache"),
                            desc: self.loc.tr_fmt(
                                "settings.apps.clear_cache_desc",
                                "Remove temporary cache & diagnostic logs ({size})",
                                &[("size", &cache_str)],
                            ),
                            icon: IconId::Refresh,
                            label: self.loc.tr("settings.apps.clear_btn", "Clear"),
                            variant: ButtonVariant::Standard,
                            action: PageAction::AppClearCache(app.id.clone()),
                        });
                        y += ROW_H + BLOCK_GAP;

                        // 4b. Per-App Notification Permission Toggle
                        let notif_allowed = self.is_app_notif_allowed(&app.id);
                        push_toggle(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_APP_NOTIF_TOG,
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

                        // 5. Uninstall (non-critical apps only)
                        if !app.is_critical {
                            blocks.push(Block::Button {
                                rect: Rect::new(x, y, w, ROW_H),
                                action_rect: Rect::new(x + w - BUTTON_W - 14, y + (ROW_H - 36) / 2, BUTTON_W, 36),
                                id: ID_APP_UNINSTALL,
                                title: self.loc.tr("launcher.ctx.uninstall", "Uninstall Application"),
                                desc: self.loc.tr(
                                    "settings.apps.uninstall_desc",
                                    "Remove this application package and its desktop shortcut",
                                ),
                                icon: IconId::Trash,
                                label: self.loc.tr("settings.apps.uninstall_btn", "Uninstall"),
                                variant: ButtonVariant::Danger,
                                action: PageAction::AppUninstallConfirm(
                                    app.id.clone(),
                                    app.name.clone(),
                                ),
                            });
                            y += ROW_H + BLOCK_GAP;
                        } else {
                            blocks.push(Block::Note {
                                rect: Rect::new(x, y, w, 38),
                                text: self.loc.tr(
                                    "settings.apps.protected_note",
                                    "Core system application — protected from uninstallation.",
                                ),
                            });
                            y += 38 + BLOCK_GAP;
                        }

                        // 6. Metadata & Storage Breakdown Card
                        let perm_disp = if app.permissions.is_empty() {
                            String::from("sandbox")
                        } else {
                            app.permissions.clone()
                        };
                        let info_lines = vec![
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.apps.info_path", "Package Path"),
                                app.path
                            ),
                            format!(
                                "{}: {}  ·  {}: {}  ·  {}: {}",
                                self.loc.tr("settings.apps.info_pkg_size", "Package Size"),
                                format_bytes_human(app.file_size),
                                self.loc.tr("settings.apps.info_data_size", "Data"),
                                data_str,
                                self.loc.tr("settings.apps.info_cache_size", "Cache"),
                                cache_str
                            ),
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.apps.info_perms", "Permissions"),
                                perm_disp
                            ),
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.apps.info_desc", "Description"),
                                app.description
                            ),
                        ];
                        let info_h = 46 + (info_lines.len() as i32) * 20;
                        blocks.push(Block::Info {
                            rect: Rect::new(x, y, w, info_h),
                            title: self.loc.tr("settings.apps.details_card", "Package & Storage Info"),
                            icon: IconId::Info,
                            lines: info_lines,
                        });
                    } else {
                        blocks.push(Block::Note {
                            rect: Rect::new(x, y, w, 40),
                            text: self.loc.tr("settings.apps.not_found", "Application not found."),
                        });
                    }
                } else {
                    // Main Applications List page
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
}
