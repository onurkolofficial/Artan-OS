//! # Artan UI Desktop Coordinator (`kernel/src/ui/desktop.rs`)
//!
//! Unites the 5-layer Artan UI Desktop Environment:
//! - **Layer 0 — Wallpaper Backdrop** (`Compositor::restore_wallpaper`, procedural or JPEG/PNG)
//! - **Layer 1 — Desktop Workspace Surface** ([`crate::ui::surface::DesktopSurface`])
//! - **Layer 2 — Floating / Maximized Windows** ([`crate::ui::window::WindowManager`])
//! - **Layer 3 — System Panels** ([`crate::ui::panel::PanelManager`])
//! - **Layer 4 — Start Menu Overlay** ([`crate::ui::start_menu::StartMenu`])

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::arch::power;
use crate::drivers::{
    keyboard::{
        KEY_ALT_F4, KEY_ALT_RELEASE, KEY_ALT_SHIFT_TAB, KEY_ALT_TAB, KEY_BRIGHT_DOWN,
        KEY_BRIGHT_UP, KEY_DOWN, KEY_F11, KEY_LEFT, KEY_PRINTSCREEN, KEY_RIGHT,
        KEY_SHIFT_PRINTSCREEN, KEY_SNAP_DOWN, KEY_SNAP_LEFT, KEY_SNAP_RIGHT, KEY_SNAP_UP,
        KEY_SUPER_D, KEY_SUPER_L, KEY_SUPER_TAP, KEY_UP, KEY_VOL_DOWN, KEY_VOL_MUTE, KEY_VOL_UP,
        KEY_WS_1, KEY_WS_2, KEY_WS_3, KEY_WS_4, KEY_WS_MOVE_1, KEY_WS_MOVE_2, KEY_WS_MOVE_3,
        KEY_WS_MOVE_4,
    },
    mouse::MouseState,
    timer,
};
use crate::framebuffer::RgbColor;
use crate::security;
use crate::serial_println;
use crate::ui::animation::{Easing, ScalarTween};
use crate::ui::apps;
use crate::ui::calendar_popup::{CalendarClick, CalendarPopup};
use crate::ui::compositor::{Compositor, CursorShape};
use crate::ui::context_menu::{ContextMenu, ContextMenuClick, ContextMenuCommand, ContextMenuItem};
use crate::ui::dialog::{DialogManager, DialogRequest, DialogResult, DialogTone};
use crate::ui::dock_preview::{DockPreview, DockPreviewClick};
use crate::ui::effects;
use crate::ui::icons::{AppIcon, IconId};
use crate::image::ImageBuffer;
use crate::ui::lifecycle::{BuiltinAppKind, DesktopAction};
use crate::ui::lock_screen::{LockScreen, LockScreenEvent};
use crate::ui::notifications::{self, NotificationCenter, NotifyClick, NotifyTone};
use crate::ui::panel::{
    DockAlignment, DockDisplayMode, DockDragUpdate, DockWidthMode, PanelHit, PanelManager, PanelMode,
};
use crate::ui::quick_settings::{QuickSettingsClick, QuickSettingsPopup};
use crate::ui::snap_flyout::{SnapFlyoutClick, SnapLayoutsFlyout};
use crate::ui::start_menu::{LauncherConfig, StartMenu, StartMenuClick};
use crate::ui::surface::{DesktopSurface, FocusTarget};
use crate::ui::task_switcher::{SwitcherClick, TaskSwitcher};
use crate::ui::theme::{ArtanTheme, DesktopConfig, Rect, ThemeMode};
use crate::ui::window::{SnapZone, WindowDiagnostic, WindowManager};

/// Granularity of visual updates requested by [`ArtanDesktop::handle_tick_kind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickDirty {
    None,
    ClockBarOnly,
    Full,
}

/// Top-level coordinator for the Artan UI Desktop session.
pub struct ArtanDesktop {
    screen_w: i32,
    screen_h: i32,
    config: DesktopConfig,
    theme: ArtanTheme,
    brand_icon: Option<ImageBuffer>,
    panel: PanelManager,
    surface: DesktopSurface,
    wm: WindowManager,
    start_menu: StartMenu,
    calendar_popup: CalendarPopup,
    quick_settings: QuickSettingsPopup,
    notifications: NotificationCenter,
    dock_preview: DockPreview,
    snap_flyout: SnapLayoutsFlyout,
    context_menu: ContextMenu,
    task_switcher: TaskSwitcher,
    dialog: DialogManager,
    osd: crate::ui::osd::OsdOverlay,
    win_tooltip: artan_ui::Tooltip,
    lock_screen: LockScreen,
    screenshot_region_mode: bool,
    screenshot_drag: Option<(i32, i32, i32, i32)>,
    pending_screenshot: Option<Option<Rect>>,
    shutter_flash: ScalarTween,
    pending_crash_restart: Option<(String, String)>,
    pending_uac_launch: Option<String>,
    pending_wallpaper_sync: Option<Option<String>>,
    prev_left_btn: bool,
    prev_right_btn: bool,
    layer1_capture: bool,
    ring3_dock_hover: Option<(Vec<crate::ui::lifecycle::WindowId>, Rect)>,
    startup_term_placed: bool,
    startup_mon_placed: bool,
    startup_fm_placed: bool,
    last_clock_second: u8,
    last_display_fx: (u8, bool),
    show_desktop_saved: Vec<crate::ui::lifecycle::WindowId>,
}

impl ArtanDesktop {
    /// Initializes persistent `DesktopConfig`, Light/Dark theme, panels, Start Menu, and initial windows.
    pub fn new(screen_w: i32, screen_h: i32) -> Self {
        let safe_mode = crate::recovery::is_safe_mode();
        let config = if safe_mode {
            DesktopConfig::safe_defaults()
        } else {
            DesktopConfig::load()
        };
        effects::apply_config(config.effects);
        crate::ui::sync_panel_indicators_from_config(
            config.panel_show_kbd,
            config.panel_show_battery_pct,
        );
        let theme = ArtanTheme::for_mode_with_accent(config.theme_mode, config.accent_rgb);
        crate::ui::ipc::publish_theme(&theme, false);
        serial_println!(
            "[UI] Loaded DesktopConfig (safe_mode={}): theme='{}', panel='{}', wallpaper='{}'.",
            safe_mode,
            config.theme_mode.as_cfg_str(),
            config.panel_mode.as_cfg_str(),
            config.wallpaper_path.as_deref().unwrap_or("procedural")
        );

        let brand_icon = match ImageBuffer::load_from_vfs("/System/ui/Images/artan-icon.png") {
            Ok(raw) => {
                serial_println!(
                    "[UI] Decoded '/System/ui/Images/artan-icon.png' ({}x{} {}, alpha={}).",
                    raw.orig_width,
                    raw.orig_height,
                    raw.format.as_str(),
                    raw.has_alpha
                );
                Some(raw.scale_smooth(20, 20))
            }
            Err(err) => {
                serial_println!("[UI] Warning: could not load artan-icon.png ({})", err);
                None
            }
        };

        let mut panel = PanelManager::new(
            config.panel_floating,
            config.dock_mode,
            config.dock_width,
            config.dock_align,
            &config.dock_order,
        );
        if panel.mode() != config.panel_mode {
            panel.set_mode(config.panel_mode);
        }
        let wa = panel.work_area(screen_w, screen_h);
        let surface = DesktopSurface::new(wa);
        let wm = WindowManager::new();
        let start_menu = StartMenu::new(config.launcher);
        let dock_preview = DockPreview::new();
        let snap_flyout = SnapLayoutsFlyout::new();
        let context_menu = ContextMenu::new();
        let task_switcher = TaskSwitcher::new();
        let dialog = DialogManager::new();
        let osd = crate::ui::osd::OsdOverlay::new();
        let win_tooltip = artan_ui::Tooltip::new();
        let lock_screen = LockScreen::new();
        let initial_wp = config.wallpaper_path.clone().map(Some);

        let mut desktop = Self {
            screen_w,
            screen_h,
            config,
            theme,
            brand_icon,
            panel,
            surface,
            wm,
            start_menu,
            calendar_popup: CalendarPopup::new(),
            quick_settings: QuickSettingsPopup::new(),
            notifications: NotificationCenter::new(),
            dock_preview,
            snap_flyout,
            context_menu,
            task_switcher,
            dialog,
            osd,
            win_tooltip,
            lock_screen,
            screenshot_region_mode: false,
            screenshot_drag: None,
            pending_screenshot: None,
            shutter_flash: ScalarTween::settled(0),
            pending_crash_restart: None,
            pending_uac_launch: None,
            pending_wallpaper_sync: initial_wp,
            prev_left_btn: false,
            prev_right_btn: false,
            layer1_capture: false,
            ring3_dock_hover: None,
            startup_term_placed: false,
            startup_mon_placed: false,
            startup_fm_placed: false,
            last_clock_second: crate::drivers::rtc::now_local().second,
            last_display_fx: (
                crate::drivers::display::brightness(),
                crate::drivers::display::night_light(),
            ),
            show_desktop_saved: Vec::new(),
        };

        // Publish initial WorkArea geometry for Hybrid Layer-Shell services (`Phase 22`).
        crate::ui::shell_svc::set_geometry(wa, screen_w, screen_h, 0);

        // If boot sign-in is required, open directly on the full-screen Sign-In screen (apps start after login).
        if security::require_login_on_boot() {
            serial_println!("[SESSION] Boot sign-in enabled — presenting full-screen Sign-In screen.");
            desktop.lock_screen.open_sign_in(false);
        } else {
            desktop.publish_panel_state(false);
            crate::ui::shell_svc::start_all_shells();
            if safe_mode {
                serial_println!("[SAFE MODE] Skipping all autostart .artapp entries and custom wallpapers.");
            } else {
                let _ = crate::task::autostart::launch_enabled_entries();
            }
        }
        desktop.sync_surface_focus();

        desktop
    }

    /// Registers a desktop shortcut for a newly installed `.artapp` package.
    pub fn add_artapp_shortcut(&mut self, id: String, label: String, icon: AppIcon, path: String) {
        self.surface.add_artapp_shortcut(id, label, icon, path);
    }

    /// Initial theme mode loaded from persistent config.
    #[inline]
    pub const fn theme_mode(&self) -> ThemeMode {
        self.theme.mode
    }

    /// Re-layouts the desktop, wallpaper, panels, icons, and open windows after a live Phase 16D resolution change.
    pub fn resize(&mut self, new_w: i32, new_h: i32, comp: &mut Compositor) {
        self.screen_w = new_w;
        self.screen_h = new_h;
        let now = timer::ticks();
        self.start_menu.close(now);
        self.calendar_popup.close(now);
        self.quick_settings.close(now);
        self.notifications.close(now);
        self.context_menu.close(now);
        self.snap_flyout.dismiss(now);

        let new_wa = self.panel.work_area(self.screen_w, self.screen_h);
        crate::ui::shell_svc::set_geometry(
            new_wa,
            self.screen_w,
            self.screen_h,
            self.wm.active_workspace(),
        );
        self.surface.onWorkAreaChanged(new_wa);
        let actions = self.wm.on_work_area_changed(new_wa);
        self.process_actions(actions);

        self.pending_wallpaper_sync = Some(self.config.wallpaper_path.clone());
        let _ = self.sync_compositor(comp);
    }

    /// Synchronizes any pending wallpaper or procedural Light/Dark backdrop change onto `comp`.
    pub fn sync_compositor(&mut self, comp: &mut Compositor) -> bool {
        let Some(req) = self.pending_wallpaper_sync.take() else {
            return false;
        };
        match req {
            None => {
                comp.reset_procedural_wallpaper(self.theme.mode);
                true
            }
            Some(path) => {
                match ImageBuffer::load_from_vfs_cover(
                    &path,
                    comp.width() as u32,
                    comp.height() as u32,
                ) {
                    Ok(img) => {
                        comp.set_wallpaper_image(&img);
                        serial_println!(
                            "[UI] Applied crisp bicubic wallpaper '{}' ({}x{} -> {}x{}).",
                            path,
                            img.orig_width,
                            img.orig_height,
                            img.width,
                            img.height
                        );
                        true
                    }
                    Err(err) => {
                        serial_println!("[UI] Wallpaper load failed '{}': {}", path, err);
                        false
                    }
                }
            }
        }
    }

    fn sync_surface_focus(&mut self) {
        let focused_h = self.wm.focused_ipc_handle();
        if crate::ui::ipc::focused_ipc_handle() != focused_h {
            crate::drivers::mouse::set_pointer_locked(false);
        }
        crate::ui::ipc::set_focused_ipc_handle(focused_h);
        if self.wm.focused_window_id().is_some() {
            self.surface.onBlur();
        } else {
            self.surface.onFocus();
        }
    }

    /// Returns the active [`FocusTarget`] (`FocusTarget::Desktop` vs `FocusTarget::Window(id)`).
    pub fn focus_target(&self) -> FocusTarget {
        match self.wm.focused_window_id() {
            Some(wid) => FocusTarget::Window(wid),
            None => FocusTarget::Desktop,
        }
    }

    /// Explicitly shifts focus to the Desktop workspace (`FocusTarget::Desktop`), pausing all windows.
    pub fn focus_desktop(&mut self) -> bool {
        let (dirty, actions) = self.wm.unfocus_all();
        self.process_actions(actions);
        self.sync_surface_focus();
        dirty
    }

    /// Opens a Phase 9 Artan UI modal dialog on `Layer 5`.
    pub fn show_dialog(&mut self, req: DialogRequest) {
        let now = timer::ticks();
        self.start_menu.close(now);
        let _ = self.calendar_popup.close(now);
        let _ = self.quick_settings.close(now);
        let _ = self.notifications.close(now);
        let _ = self.dock_preview.dismiss(now);
        let _ = self.snap_flyout.dismiss(now);
        let _ = self.context_menu.close(now);
        self.screenshot_region_mode = false;
        self.screenshot_drag = None;
        let _ = self.panel.clear_hover(now);
        let _ = self.wm.clear_hover();
        let _ = self.surface.clear_hover();
        crate::drivers::mouse::set_pointer_locked(false);
        self.dialog.open(req);
    }

    /// Opens a native System Dialog on behalf of a Ring 3 window (`SYS_DIALOG::OPEN`).
    pub fn show_remote_dialog(&mut self, req: DialogRequest, handle: u64, user_tag: u32) {
        let now = timer::ticks();
        self.start_menu.close(now);
        let _ = self.calendar_popup.close(now);
        let _ = self.quick_settings.close(now);
        let _ = self.notifications.close(now);
        let _ = self.dock_preview.dismiss(now);
        let _ = self.snap_flyout.dismiss(now);
        let _ = self.context_menu.close(now);
        self.screenshot_region_mode = false;
        self.screenshot_drag = None;
        let _ = self.panel.clear_hover(now);
        let _ = self.wm.clear_hover();
        let _ = self.surface.clear_hover();
        crate::drivers::mouse::set_pointer_locked(false);
        self.dialog.open_for_remote(req, handle, user_tag);
    }

    /// Displays the Artan graphical Crash Feedback Dialog for an isolated Ring 3 crash.
    pub fn on_app_crash(&mut self, report: crate::crash::CrashReport) {
        if crate::ui::shell_svc::is_managed_shell_path(&report.exec_path) {
            serial_println!(
                "[SHELL-WATCHDOG] Logged crash for '{}' (PID={}, cause='{}') — auto-recovery active.",
                report.app_name,
                report.pid,
                report.reason
            );
            return;
        }
        let log_line = match &report.log_path {
            Some(p) => alloc::format!("Log: {}", p),
            None => String::from("Log: written to serial console"),
        };
        let detail_short: String = if report.detail.chars().count() > 44 {
            let mut s: String = report.detail.chars().take(41).collect();
            s.push_str("...");
            s
        } else {
            report.detail.clone()
        };
        let body = alloc::format!(
            "App: {} (PID {})\nCause: {}\n{}\n{}",
            report.app_name,
            report.pid,
            report.reason,
            detail_short,
            log_line
        );

        if !report.exec_path.is_empty() {
            self.pending_crash_restart = Some((report.exec_path, report.cmdline_args));
            self.show_dialog(DialogRequest::Confirm {
                tag: String::from("crash_restart"),
                tone: DialogTone::Error,
                title: crate::i18n::tr("desktop.crash.title", "Application Stopped Unexpectedly"),
                body,
                ok_label: crate::i18n::tr("desktop.crash.restart", "Restart App"),
            });
        } else {
            self.pending_crash_restart = None;
            self.show_dialog(DialogRequest::Message {
                tag: String::from("crash_info"),
                tone: DialogTone::Error,
                title: crate::i18n::tr("desktop.crash.title", "Application Stopped Unexpectedly"),
                body,
            });
        }
    }

    fn dismiss_transient_overlays(&mut self) {
        let now = timer::ticks();
        self.start_menu.close(now);
        let _ = self.calendar_popup.close(now);
        let _ = self.quick_settings.close(now);
        let _ = self.notifications.close(now);
        let _ = self.dock_preview.dismiss(now);
        let _ = self.snap_flyout.dismiss(now);
        let _ = self.context_menu.close(now);
        let _ = self.task_switcher.cancel(now);
        let _ = self.panel.cancel_dock_drag();
        self.screenshot_region_mode = false;
        self.screenshot_drag = None;
        let _ = self.panel.clear_hover(now);
        let _ = self.wm.clear_hover();
        let _ = self.surface.clear_hover();
    }

    /// Engages the privacy-first full-screen Lock Screen (open apps paused & hidden behind pure wallpaper).
    pub fn lock_session(&mut self) {
        self.dismiss_transient_overlays();
        security::set_locked(true);
        self.lock_screen.open_locked();
        serial_println!(
            "[SESSION] Locked session for '{}'.",
            security::active_user().username
        );
    }

    /// Opens the full-screen Lock Screen pre-targeted at switching to another user account.
    pub fn switch_user_session(&mut self) {
        let cur = security::active_user();
        self.dismiss_transient_overlays();
        self.surface.save_positions();
        let _ = self.config.save_for_user(&cur.username);
        security::set_locked(true);
        self.lock_screen.open_switch_user();
        serial_println!(
            "[SESSION] Switch-user screen opened from '{}'.",
            cur.username
        );
    }

    /// Cleanly tears down all open windows and Ring 3 apps, signs out the current user, and opens Sign-In.
    pub fn sign_out_session(&mut self) {
        let prev = security::active_user();
        self.dismiss_transient_overlays();
        self.surface.save_positions();
        let _ = self.config.save_for_user(&prev.username);
        self.wm.close_all_windows();
        let _ = crate::task::terminate_all_user_tasks();
        crate::ui::ipc::discard_pending_spawns();
        self.startup_term_placed = false;
        self.startup_mon_placed = false;
        self.startup_fm_placed = false;
        security::sign_out();
        self.lock_screen.open_sign_in(true);
        self.sync_surface_focus();
        serial_println!("[SESSION] Signed out '{}' cleanly -> Sign-In screen.", prev.username);
    }

    /// Reloads per-user desktop configuration, theme, panels, wallpaper, and shortcuts for the active user.
    pub fn reload_session_for_active_user(&mut self, play_welcome: bool) {
        let user = security::active_user();
        let safe_mode = crate::recovery::is_safe_mode();
        let next_cfg = if safe_mode {
            DesktopConfig::safe_defaults()
        } else {
            DesktopConfig::load_for_user(&user.username)
        };

        self.config = next_cfg.clone();
        effects::apply_config(self.config.effects);
        crate::ui::sync_panel_indicators_from_config(
            self.config.panel_show_kbd,
            self.config.panel_show_battery_pct,
        );
        self.theme = ArtanTheme::for_mode(self.config.theme_mode);
        crate::ui::ipc::publish_theme(&self.theme, true);

        self.panel.set_mode(self.config.panel_mode);
        self.panel.set_floating(self.config.panel_floating);
        self.panel.set_dock_mode(self.config.dock_mode);
        self.panel.set_dock_width(self.config.dock_width);
        self.panel.set_dock_align(self.config.dock_align);
        self.panel.set_pinned_order(&self.config.dock_order);
        self.start_menu.set_config(self.config.launcher);

        let new_wa = self.panel.work_area(self.screen_w, self.screen_h);
        crate::ui::shell_svc::set_geometry(
            new_wa,
            self.screen_w,
            self.screen_h,
            self.wm.active_workspace(),
        );
        self.surface.onWorkAreaChanged(new_wa);
        self.surface.reload_for_active_user();
        if crate::ui::shell_svc::is_desktop_shell_active() {
            crate::ui::shell_svc::bump_user_gen();
        } else {
            crate::ui::shell_svc::on_user_session_started();
        }
        let actions = self.wm.on_work_area_changed(new_wa);
        self.process_actions(actions);

        self.pending_wallpaper_sync = Some(self.config.wallpaper_path.clone());
        self.startup_term_placed = false;
        self.startup_mon_placed = false;
        self.startup_fm_placed = false;

        if !safe_mode && play_welcome {
            let _ = crate::task::autostart::launch_enabled_entries();
        }
        if play_welcome {
            crate::ui::request_session_welcome();
        }
        self.sync_surface_focus();
        self.publish_panel_state(true);
        serial_println!(
            "[SESSION] Loaded desktop profile for '{}' (theme={}, panel={}, wp={}).",
            user.username,
            self.config.theme_mode.as_cfg_str(),
            self.config.panel_mode.as_cfg_str(),
            self.config.wallpaper_path.as_deref().unwrap_or("procedural")
        );
    }

    fn handle_lock_screen_event(&mut self, ev: LockScreenEvent) {
        match ev {
            LockScreenEvent::None => {}
            LockScreenEvent::UnlockedSameUser => {
                security::set_locked(false);
                serial_println!(
                    "[SESSION] Unlocked session for '{}'.",
                    security::active_user().username
                );
            }
            LockScreenEvent::SignedInNewSession {
                username,
                switched_from_active,
            } => {
                if switched_from_active {
                    self.wm.close_all_windows();
                    let _ = crate::task::terminate_all_user_tasks();
                    crate::ui::ipc::discard_pending_spawns();
                }
                serial_println!(
                    "[SESSION] Starting new session for '{}' (switched={}).",
                    username,
                    switched_from_active
                );
                self.reload_session_for_active_user(true);
            }
            LockScreenEvent::ToggleTheme => {
                let next = self.theme.mode.toggle();
                let custom = self.config.wallpaper_path.is_some();
                self.set_theme_mode(next, custom);
            }
            LockScreenEvent::CycleLanguage => {
                let _ = security::with_system_write(crate::i18n::cycle_locale);
                self.lock_screen.refresh_locale();
            }
            LockScreenEvent::CycleKeyboard => {
                let next = crate::drivers::keyboard::layout().cycle_next();
                security::with_system_write(|| crate::drivers::keyboard::set_layout(next));
            }
            LockScreenEvent::PowerReboot => {
                self.save_all_states();
                let _ = self.config.save();
                power::reboot();
            }
            LockScreenEvent::PowerShutdown => {
                self.save_all_states();
                let _ = self.config.save();
                power::shutdown();
            }
        }
    }

    fn handle_dialog_result(&mut self, res: DialogResult) {
        if let DialogResult::OpenWithChosen {
            tag,
            path,
            handler,
            always,
        } = &res
        {
            serial_println!(
                "[DIALOG] OpenWithChosen tag='{}' path='{}' always={}",
                tag,
                path,
                always
            );
            if *always {
                if let Some(ext) = crate::ui::file_assoc::extract_extension(path) {
                    let _ = crate::ui::file_assoc::set_user_assoc(&ext, handler);
                }
            }
            let _ = crate::ui::file_assoc::launch_with_handler(handler, path);
            if let Some((handle, user_tag)) = self.dialog.take_requester() {
                crate::ui::ipc::push_dialog_result(handle, user_tag, true, 0, path.clone());
            }
            return;
        }
        if let Some((handle, user_tag)) = self.dialog.take_requester() {
            match res {
                DialogResult::Confirmed { .. } | DialogResult::AdminAuthenticated { .. } => {
                    crate::ui::ipc::push_dialog_result(handle, user_tag, true, 0, String::new());
                }
                DialogResult::SubmittedText { value, .. } => {
                    crate::ui::ipc::push_dialog_result(handle, user_tag, true, 0, value);
                }
                DialogResult::SelectedPath { path, .. } => {
                    crate::ui::ipc::push_dialog_result(handle, user_tag, true, 0, path);
                }
                DialogResult::SelectedColor { rgb24, .. } => {
                    crate::ui::ipc::push_dialog_result(handle, user_tag, true, rgb24, String::new());
                }
                DialogResult::OpenWithChosen { path, .. } => {
                    crate::ui::ipc::push_dialog_result(handle, user_tag, true, 0, path);
                }
                DialogResult::Cancelled { .. } => {
                    crate::ui::ipc::push_dialog_result(handle, user_tag, false, 0, String::new());
                }
            }
            return;
        }
        match res {
            DialogResult::Confirmed { tag } => {
                serial_println!("[DIALOG] Confirmed tag='{}'", tag);
                if tag == "confirm_shutdown" {
                    self.save_all_states();
                    let _ = self.config.save();
                    power::shutdown();
                } else if tag == "confirm_reboot" {
                    self.save_all_states();
                    let _ = self.config.save();
                    power::reboot();
                } else if let Some(perm_spec) = tag.strip_prefix("perm:") {
                    if let Some((app_id, cap_name)) = perm_spec.split_once(':') {
                        if let Some(flag) = security::cap_flag_from_name(cap_name) {
                            let _ = security::set_runtime_permission(app_id, flag, true);
                        }
                        security::clear_pending_prompt(app_id, cap_name);
                        notifications::push(
                            &crate::i18n::tr("perm.sec_app", "Security"),
                            &crate::i18n::tr("perm.granted_title", "Permission Granted"),
                            &crate::i18n::tr_fmt(
                                "perm.granted_body",
                                "Allowed '{cap}' for {app}",
                                &[("cap", cap_name), ("app", app_id)],
                            ),
                            NotifyTone::Success,
                        );
                    }
                } else if let Some(app_id) = tag.strip_prefix("uninstall_app:") {
                    match crate::task::artapp::uninstall_artapp(app_id) {
                        Ok(app_name) => {
                            notifications::push(
                                "Applications",
                                &crate::i18n::tr("launcher.ctx.uninstall", "Uninstall Application"),
                                &alloc::format!("{} ({})", app_name, app_id),
                                NotifyTone::Success,
                            );
                        }
                        Err(err) => {
                            notifications::push(
                                "Applications",
                                &crate::i18n::tr("launcher.ctx.uninstall", "Uninstall Application"),
                                err,
                                NotifyTone::Error,
                            );
                        }
                    }
                } else if tag == "crash_restart" {
                    if let Some((path, args)) = self.pending_crash_restart.take() {
                        serial_println!(
                            "[CRASH] User requested restart of '{}' (args='{}')",
                            path,
                            args
                        );
                        let res = if crate::task::artapp::is_artapp_path(&path) {
                            crate::task::artapp::spawn_artapp_from_vfs(&path, &args)
                        } else {
                            crate::task::elf_loader::spawn_elf_from_vfs(&path, &args)
                        };
                        match res {
                            Ok((pid, _)) => {
                                self.push_async_output(&alloc::format!(
                                    "[CRASH] Restarted '{}' (PID={}).\n",
                                    path,
                                    pid
                                ));
                            }
                            Err(err) => {
                                self.push_async_output(&alloc::format!(
                                    "[CRASH] Failed to restart '{}': {}\n",
                                    path,
                                    err
                                ));
                            }
                        }
                    }
                }
            }
            DialogResult::SubmittedText { tag, value } => {
                serial_println!("[DIALOG] SubmittedText tag='{}' len={}", tag, value.len());
                if tag == "admin_elevate" {
                    match security::elevate(&value) {
                        Ok(()) => self.show_dialog(DialogRequest::Message {
                            tag: String::from("info"),
                            tone: DialogTone::Security,
                            title: String::from("Administrator Access Granted"),
                            body: String::from("Session elevated to Administrator\nprivileges successfully."),
                        }),
                        Err(err) => self.show_dialog(DialogRequest::Message {
                            tag: String::from("err"),
                            tone: DialogTone::Error,
                            title: String::from("Authentication Failed"),
                            body: String::from(err),
                        }),
                    }
                } else if tag == "uac_launch_app" {
                    let target_path = self.pending_uac_launch.take();
                    if security::elevate(&value).is_ok() {
                        notifications::push(
                            "Security",
                            &crate::i18n::tr("uac.title", "Administrator Authentication"),
                            &crate::i18n::tr("uac.granted", "Running with elevated privileges."),
                            NotifyTone::Success,
                        );
                        if let Some(path) = target_path {
                            self.process_actions(vec![DesktopAction::LaunchArtApp {
                                path,
                                args: String::new(),
                            }]);
                        }
                    } else {
                        self.show_dialog(DialogRequest::Message {
                            tag: String::from("err"),
                            tone: DialogTone::Error,
                            title: crate::i18n::tr("uac.title", "Administrator Authentication"),
                            body: crate::i18n::tr(
                                "uac.denied",
                                "Incorrect administrator password.",
                            ),
                        });
                    }
                } else if tag == "uac_run_selected" {
                    let ok = security::elevate(&value).is_ok();
                    if ok {
                        notifications::push(
                            "Security",
                            &crate::i18n::tr("uac.title", "Administrator Authentication"),
                            &crate::i18n::tr("uac.granted", "Running with elevated privileges."),
                            NotifyTone::Success,
                        );
                        if crate::ui::shell_svc::is_desktop_shell_active() {
                            crate::ui::shell_svc::send_shell_cmd(
                                artan_shared::shell_cmd::OPEN_SELECTED,
                            );
                        } else {
                            let acts = self.surface.launch_selected();
                            self.process_actions(acts);
                        }
                    } else {
                        self.show_dialog(DialogRequest::Message {
                            tag: String::from("err"),
                            tone: DialogTone::Error,
                            title: crate::i18n::tr("uac.title", "Administrator Authentication"),
                            body: crate::i18n::tr(
                                "uac.denied",
                                "Incorrect administrator password.",
                            ),
                        });
                    }
                } else if tag == "desktop_new_folder" {
                    let clean = value.trim().trim_matches('/');
                    if !clean.is_empty() && !clean.contains('/') && !clean.contains("..") {
                        let home = security::active_user().home_dir;
                        let target = alloc::format!("{}/Desktop/{}", home, clean);
                        match crate::fs::create_dir(&target) {
                            Ok(()) => {
                                self.surface.sync_from_desktop_dir();
                                notifications::push(
                                    "Desktop",
                                    &crate::i18n::tr("desktop.ctx.new_folder", "New Folder"),
                                    &target,
                                    NotifyTone::Success,
                                );
                            }
                            Err(err) => {
                                notifications::push(
                                    "Desktop",
                                    &crate::i18n::tr("desktop.ctx.new_folder", "New Folder"),
                                    err,
                                    NotifyTone::Error,
                                );
                            }
                        }
                    }
                } else if tag == "desktop_new_text_file" {
                    let raw_clean = value.trim().trim_matches('/');
                    if !raw_clean.is_empty() && !raw_clean.contains('/') && !raw_clean.contains("..") {
                        let fname = if raw_clean.contains('.') {
                            String::from(raw_clean)
                        } else {
                            alloc::format!("{}.txt", raw_clean)
                        };
                        let home = security::active_user().home_dir;
                        let target = alloc::format!("{}/Desktop/{}", home, fname);
                        match crate::fs::write_file(&target, b"") {
                            Ok(()) => {
                                self.surface.sync_from_desktop_dir();
                                notifications::push(
                                    "Desktop",
                                    &crate::i18n::tr("desktop.ctx.new_text_file", "New Text File"),
                                    &target,
                                    NotifyTone::Success,
                                );
                            }
                            Err(err) => {
                                notifications::push(
                                    "Desktop",
                                    &crate::i18n::tr("desktop.ctx.new_text_file", "New Text File"),
                                    err,
                                    NotifyTone::Error,
                                );
                            }
                        }
                    }
                } else {
                    self.push_async_output(&alloc::format!("[Dialog '{}'] Input: {}\n", tag, value));
                }
            }
            DialogResult::SelectedPath { tag, path } => {
                serial_println!("[DIALOG] SelectedPath tag='{}' path='{}'", tag, path);
                self.push_async_output(&alloc::format!("[FileDialog '{}'] Selected: {}\n", tag, path));
            }
            DialogResult::SelectedColor { tag, rgb24 } => {
                serial_println!("[DIALOG] SelectedColor tag='{}' #{:06X}", tag, rgb24);
                if tag == "accent_picker" {
                    self.set_accent_color(Some(rgb24));
                }
            }
            DialogResult::AdminAuthenticated { tag } => {
                serial_println!("[DIALOG] AdminAuthenticated tag='{}'", tag);
                if tag == "admin_elevate" {
                    self.show_dialog(DialogRequest::Message {
                        tag: String::from("info"),
                        tone: DialogTone::Security,
                        title: crate::i18n::tr("uac.granted_title", "Administrator Access Granted"),
                        body: crate::i18n::tr(
                            "uac.granted_body",
                            "Session elevated to Administrator privileges successfully.",
                        ),
                    });
                } else if tag == "uac_launch_app" {
                    let target_path = self.pending_uac_launch.take();
                    notifications::push(
                        "Security",
                        &crate::i18n::tr("uac.title", "Administrator Authentication"),
                        &crate::i18n::tr("uac.granted", "Running with elevated privileges."),
                        NotifyTone::Success,
                    );
                    if let Some(path) = target_path {
                        self.process_actions(vec![DesktopAction::LaunchArtApp {
                            path,
                            args: String::new(),
                        }]);
                    }
                } else if tag == "uac_run_selected" {
                    notifications::push(
                        "Security",
                        &crate::i18n::tr("uac.title", "Administrator Authentication"),
                        &crate::i18n::tr("uac.granted", "Running with elevated privileges."),
                        NotifyTone::Success,
                    );
                    if crate::ui::shell_svc::is_desktop_shell_active() {
                        crate::ui::shell_svc::send_shell_cmd(
                            artan_shared::shell_cmd::OPEN_SELECTED,
                        );
                    } else {
                        let acts = self.surface.launch_selected();
                        self.process_actions(acts);
                    }
                } else if let Some(perm_spec) = tag.strip_prefix("perm:") {
                    if let Some((app_id, cap_name)) = perm_spec.split_once(':') {
                        if let Some(flag) = security::cap_flag_from_name(cap_name) {
                            let _ = security::set_runtime_permission(app_id, flag, true);
                        }
                        security::clear_pending_prompt(app_id, cap_name);
                        notifications::push(
                            &crate::i18n::tr("perm.sec_app", "Security"),
                            &crate::i18n::tr("perm.granted_title", "Permission Granted"),
                            &crate::i18n::tr_fmt(
                                "perm.granted_body",
                                "Allowed '{cap}' for {app}",
                                &[("cap", cap_name), ("app", app_id)],
                            ),
                            NotifyTone::Success,
                        );
                    }
                }
            }
            DialogResult::OpenWithChosen { .. } => {}
            DialogResult::Cancelled { tag } => {
                serial_println!("[DIALOG] Cancelled tag='{}'", tag);
                if let Some(perm_spec) = tag.strip_prefix("perm:") {
                    if let Some((app_id, cap_name)) = perm_spec.split_once(':') {
                        if let Some(flag) = security::cap_flag_from_name(cap_name) {
                            let _ = security::set_runtime_permission(app_id, flag, false);
                        }
                        security::clear_pending_prompt(app_id, cap_name);
                        notifications::push(
                            &crate::i18n::tr("perm.sec_app", "Security"),
                            &crate::i18n::tr("perm.denied_title", "Permission Denied"),
                            &crate::i18n::tr_fmt(
                                "perm.denied_body",
                                "Denied '{cap}' for {app}",
                                &[("cap", cap_name), ("app", app_id)],
                            ),
                            NotifyTone::Warning,
                        );
                    }
                } else if tag == "uac_launch_app" {
                    self.pending_uac_launch = None;
                } else if tag == "crash_restart" {
                    self.pending_crash_restart = None;
                }
            }
        }
    }

    /// Toggles the Artan Start Menu open/closed with slide/fade animation.
    pub fn toggle_start_menu(&mut self) {
        if crate::ui::shell_svc::is_panel_managed_by_ring3() {
            if crate::ui::shell_svc::is_panel_shell_ready() {
                let _ = self.dock_preview.dismiss(timer::ticks());
                self.ring3_dock_hover = None;
                crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::TOGGLE_START_MENU);
            }
            return;
        }
        let now = timer::ticks();
        let _ = self.dock_preview.dismiss(now);
        let _ = self.calendar_popup.close(now);
        let _ = self.quick_settings.close(now);
        let _ = self.notifications.close(now);
        let _ = self.context_menu.close(now);
        self.start_menu.toggle(now);
    }

    /// Explicitly opens or closes the Artan Start Menu overlay.
    pub fn set_start_menu_open(&mut self, open: bool) {
        if crate::ui::shell_svc::is_panel_managed_by_ring3() {
            if crate::ui::shell_svc::is_panel_shell_ready() {
                let _ = self.dock_preview.dismiss(timer::ticks());
                self.ring3_dock_hover = None;
                crate::ui::shell_svc::send_panel_cmd(if open {
                    artan_shared::shell_cmd::TOGGLE_START_MENU
                } else {
                    artan_shared::shell_cmd::DISMISS_OVERLAYS
                });
            }
            return;
        }
        let now = timer::ticks();
        if open {
            let _ = self.dock_preview.dismiss(now);
            let _ = self.calendar_popup.close(now);
            let _ = self.quick_settings.close(now);
            let _ = self.notifications.close(now);
            let _ = self.context_menu.close(now);
            self.start_menu.open(now);
        } else {
            self.start_menu.close(now);
        }
    }

    /// Returns the active Start Menu / Launcher configuration.
    #[inline]
    pub const fn launcher_config(&self) -> LauncherConfig {
        self.start_menu.config()
    }

    /// Applies and persists Start Menu layout preferences (`Panel`/`FullScreen`, `List`/`Grid`, `Alphabet`/`Flat`, icon size).
    pub fn set_launcher_config(&mut self, cfg: LauncherConfig) {
        self.start_menu.set_config(cfg);
        if self.config.launcher != cfg {
            self.config.launcher = cfg;
            let saved = self.config.save();
            self.publish_panel_state(true);
            serial_println!(
                "[START] Launcher config updated -> mode={}, view={}, sort={}, size={} (persisted={}).",
                cfg.display.as_cfg_str(),
                cfg.view.as_cfg_str(),
                cfg.sort.as_cfg_str(),
                cfg.icon_size.as_cfg_str(),
                saved
            );
        }
    }

    /// Toggles the Artan frosted Calendar popup open/closed with slide/fade animation.
    pub fn toggle_calendar_popup(&mut self) {
        if crate::ui::shell_svc::is_panel_managed_by_ring3() {
            if crate::ui::shell_svc::is_panel_shell_ready() {
                let _ = self.dock_preview.dismiss(timer::ticks());
                self.ring3_dock_hover = None;
                crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::TOGGLE_CALENDAR);
            }
            return;
        }
        let now = timer::ticks();
        self.start_menu.close(now);
        let _ = self.quick_settings.close(now);
        let _ = self.notifications.close(now);
        let _ = self.dock_preview.dismiss(now);
        let _ = self.snap_flyout.dismiss(now);
        let _ = self.context_menu.close(now);
        self.calendar_popup.toggle(now);
    }

    /// Toggles the Artan frosted Quick Settings Control Center popup open/closed with slide/fade animation.
    pub fn toggle_quick_settings(&mut self) {
        if crate::ui::shell_svc::is_panel_managed_by_ring3() {
            if crate::ui::shell_svc::is_panel_shell_ready() {
                let _ = self.dock_preview.dismiss(timer::ticks());
                self.ring3_dock_hover = None;
                crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::TOGGLE_QUICK_SETTINGS);
            }
            return;
        }
        let now = timer::ticks();
        self.start_menu.close(now);
        let _ = self.calendar_popup.close(now);
        let _ = self.notifications.close(now);
        let _ = self.dock_preview.dismiss(now);
        let _ = self.context_menu.close(now);
        self.quick_settings.toggle(now);
    }

    /// Phase 17B: Toggles the frosted-glass Notification Center drawer.
    pub fn toggle_notifications(&mut self) {
        if crate::ui::shell_svc::is_panel_managed_by_ring3() {
            if crate::ui::shell_svc::is_panel_shell_ready() {
                let _ = self.dock_preview.dismiss(timer::ticks());
                self.ring3_dock_hover = None;
                crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::TOGGLE_NOTIFICATIONS);
            }
            return;
        }
        let now = timer::ticks();
        self.start_menu.close(now);
        let _ = self.calendar_popup.close(now);
        let _ = self.quick_settings.close(now);
        let _ = self.notifications.close(now);
        let _ = self.dock_preview.dismiss(now);
        let _ = self.snap_flyout.dismiss(now);
        let _ = self.context_menu.close(now);
        self.notifications.toggle(now);
    }

    /// Phase 17D: Requests a full-screen (`region=false`) or interactive region (`region=true`) PNG screenshot.
    pub fn request_screenshot(&mut self, region: bool) {
        if region {
            self.begin_region_selection(1, 8, false);
        } else {
            let now = timer::ticks();
            self.start_menu.close(now);
            let _ = self.calendar_popup.close(now);
            let _ = self.quick_settings.close(now);
            let _ = self.notifications.close(now);
            let _ = self.dock_preview.dismiss(now);
            let _ = self.snap_flyout.dismiss(now);
            let _ = self.context_menu.close(now);
            self.screenshot_region_mode = false;
            self.screenshot_drag = None;
            self.pending_screenshot = Some(None);
        }
    }

    /// Focuses and restores an already-open application window matching `app_id` (single-instance).
    pub fn focus_app_by_id(&mut self, app_id: &str) -> bool {
        let now = timer::ticks();
        self.start_menu.close(now);
        let _ = self.calendar_popup.close(now);
        let _ = self.quick_settings.close(now);
        let _ = self.notifications.close(now);
        let _ = self.dock_preview.dismiss(now);
        let _ = self.snap_flyout.dismiss(now);
        let _ = self.context_menu.close(now);
        if crate::ui::shell_svc::is_panel_shell_ready() {
            crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::DISMISS_OVERLAYS);
        }
        let wa = self.panel.work_area(self.screen_w, self.screen_h);
        if let Some(actions) = self.wm.focus_window_by_app_id(app_id, wa) {
            self.process_actions(actions);
            self.sync_surface_focus();
            self.publish_panel_state(true);
            return true;
        }
        false
    }

    /// Opens or focuses `/System/Apps/capture.artapp` (triggered by `PrintScreen`, Spotlight, or Video Player).
    pub fn open_capture_app(&mut self, args: &str) {
        let now = timer::ticks();
        self.start_menu.close(now);
        let _ = self.calendar_popup.close(now);
        let _ = self.quick_settings.close(now);
        let _ = self.notifications.close(now);
        let _ = self.dock_preview.dismiss(now);
        let _ = self.snap_flyout.dismiss(now);
        let _ = self.context_menu.close(now);
        let wa = self.panel.work_area(self.screen_w, self.screen_h);
        if args.is_empty() {
            if let Some(actions) = self.wm.focus_window_by_app_id("artan.capture", wa) {
                self.process_actions(actions);
                return;
            }
        }
        let _ = crate::task::artapp::spawn_artapp_from_vfs("/System/Apps/capture.artapp", args);
    }

    /// Starts interactive crosshair screen region selection (`after_action: 0=store, 1=screenshot, 2=record`).
    pub fn begin_region_selection(&mut self, after_action: u8, fps: u32, hide_capture: bool) {
        let now = timer::ticks();
        self.start_menu.close(now);
        let _ = self.calendar_popup.close(now);
        let _ = self.quick_settings.close(now);
        let _ = self.notifications.close(now);
        let _ = self.dock_preview.dismiss(now);
        let _ = self.snap_flyout.dismiss(now);
        let _ = self.context_menu.close(now);
        crate::video::set_selecting_region(true, after_action, fps, hide_capture);
        self.screenshot_region_mode = true;
        self.screenshot_drag = None;
        self.set_capture_hide_self(true);
    }

    /// Temporarily excludes `artan.capture` window during a clean full-screen PNG snapshot.
    pub fn set_capture_hide_self(&mut self, hide: bool) {
        self.wm
            .set_render_exclude_app(if hide { Some("artan.capture") } else { None });
    }

    /// Pops any pending PNG screenshot capture request (`Some(None)` = full screen, `Some(Some(r))` = region).
    pub fn take_pending_screenshot(&mut self) -> Option<Option<Rect>> {
        self.pending_screenshot.take()
    }

    /// Plays a brief subtle white camera shutter flash after saving a screenshot.
    pub fn trigger_shutter_flash(&mut self, now_tick: u64) {
        self.shutter_flash = ScalarTween::animate(140, 0, now_tick, 18, Easing::CubicOut);
    }

    /// Returns `true` if any window, popup, menu, morph, or hover animation is currently in flight.
    pub fn has_active_animations(&mut self, now_tick: u64) -> bool {
        if self.lock_screen.is_locked() {
            return self.lock_screen.is_animating(now_tick);
        }
        let dlg_anim = self.dialog.is_animating(now_tick);
        let wm_anim = self.wm.has_active_animations(now_tick);
        dlg_anim
            || wm_anim
            || self.start_menu.is_animating(now_tick)
            || self.calendar_popup.is_animating(now_tick)
            || self.quick_settings.is_animating(now_tick)
            || self.notifications.is_animating(now_tick)
            || self.shutter_flash.is_active(now_tick)
            || self.context_menu.is_animating(now_tick)
            || self.dock_preview.is_animating(now_tick)
            || self.snap_flyout.is_animating(now_tick)
            || self.task_switcher.is_animating(now_tick)
            || self.osd.is_animating(now_tick)
            || self.panel.is_animating(now_tick)
            || self.surface.is_animating(now_tick)
    }

    /// Spawns a desktop window hosting a standalone Ring 3 SHM GUI application (`SYS_WIN_CREATE`).
    pub fn spawn_remote_window(&mut self, spawn: crate::ui::ipc::PendingRemoteSpawn) {
        if (spawn.flags & artan_shared::win_flags::LAYER_BACKGROUND) != 0 {
            crate::ui::shell_svc::attach_background_surface(spawn.owner_pid, spawn.handle);
            return;
        }
        if (spawn.flags & artan_shared::win_flags::LAYER_PANEL) != 0 {
            self.publish_panel_state(false);
            crate::ui::shell_svc::attach_panel_surface(spawn.owner_pid, spawn.handle);
            return;
        }
        crate::ui::notify_app_window_ready(spawn.owner_pid);
        let wa = self.panel.work_area(self.screen_w, self.screen_h);
        let left_margin = 114;
        let right_col_w = 436.min((wa.w - left_margin) / 2 - 20);
        let right_col_x = (wa.right() - right_col_w - 16).max(left_margin + 440);
        let term_x = wa.x + left_margin;
        let term_w = (right_col_x - term_x - 16).max(420);
        let term_h = (wa.h - 32).max(300);
        let mon_h = 264.min((wa.h - 44) / 2);
        let fm_y = wa.y + 16 + mon_h + 14;
        let fm_h = (wa.bottom() - fm_y - 16).max(240);

        let is_borderless = (spawn.flags & artan_shared::win_flags::BORDERLESS) != 0;
        let is_csd = !is_borderless && (spawn.flags & artan_shared::win_flags::HIDE_TITLEBAR) != 0;
        let no_chrome = is_borderless || is_csd;
        let is_top_center = (spawn.flags & artan_shared::win_flags::TOP_CENTER) != 0;
        let is_boot_phase = timer::ticks() < 350;
        let (target_rect, should_focus) = if is_top_center {
            let max_w = (wa.w - 16).max(160);
            let max_h = (wa.h - 16).max(40);
            let outer_w = if no_chrome {
                spawn.width.clamp(160, max_w)
            } else {
                (spawn.width + 16).clamp(220.min(max_w), max_w)
            };
            let outer_h = if no_chrome {
                spawn.height.clamp(40, max_h)
            } else {
                (spawn.height + 46).clamp(120.min(max_h), max_h)
            };
            let x = wa.x + (wa.w - outer_w) / 2;
            let y = wa.y + 12;
            (Rect::new(x, y, outer_w, outer_h), true)
        } else if spawn.app_id == "artan.terminal" && !self.startup_term_placed && is_boot_phase {
            self.startup_term_placed = true;
            (Rect::new(term_x, wa.y + 16, term_w, term_h), true)
        } else if spawn.app_id == "artan.monitor" && !self.startup_mon_placed && is_boot_phase {
            self.startup_mon_placed = true;
            (Rect::new(right_col_x, wa.y + 16, right_col_w, mon_h), false)
        } else if spawn.app_id == "artan.filemanager" && !self.startup_fm_placed && is_boot_phase {
            self.startup_fm_placed = true;
            (Rect::new(right_col_x, fm_y, right_col_w, fm_h), false)
        } else {
            let cascade = ((self.wm.window_count() as i32) % 6) * 26;
            let max_w = (wa.w - 32).max(160);
            let max_h = (wa.h - 32).max(40);
            let outer_w = if no_chrome {
                (spawn.width + 2).clamp(160, max_w)
            } else {
                (spawn.width + 16).clamp(220.min(max_w), max_w)
            };
            let outer_h = if no_chrome {
                (spawn.height + 2).clamp(40, max_h)
            } else {
                (spawn.height + 46).clamp(180.min(max_h), max_h)
            };
            let max_x = (wa.right() - outer_w - 8).max(wa.x + 12);
            let min_x = (wa.x + left_margin).min(max_x);
            let x = (wa.x + (wa.w - outer_w) / 2 + cascade - 30).clamp(min_x, max_x);
            let max_y = (wa.bottom() - outer_h - 8).max(wa.y + 12);
            let y = (wa.y + (wa.h - outer_h) / 2 + cascade - 24).clamp(wa.y + 12, max_y);
            (Rect::new(x, y, outer_w, outer_h), true)
        };

        let app = alloc::boxed::Box::new(apps::remote_window::RemoteWindowApp::new(
            spawn.handle,
            spawn.owner_pid,
            spawn.app_id,
            spawn.title,
            spawn.min_width,
            spawn.min_height,
            is_csd,
            spawn.custom_icon,
        ));
        let (_, actions) =
            self.wm
                .spawn_window_with_flags(app, target_rect, should_focus, wa, spawn.flags);
        self.process_actions(actions);
        self.sync_surface_focus();
        self.publish_panel_state(true);
    }

    /// Executes a Ring 3 `SYS_WIN_CTL` window-control command (free-area drag, minimize, maximize, close, pin, menu).
    pub fn handle_win_ctl(
        &mut self,
        req: crate::ui::ipc::WinCtlReq,
        mouse: MouseState,
    ) -> bool {
        let wa = self.panel.work_area(self.screen_w, self.screen_h);
        let (dirty, actions) = self
            .wm
            .handle_win_ctl(req.handle, req.op, req.arg, mouse, self.screen_w, self.screen_h, wa);
        if !actions.is_empty() {
            self.process_actions(actions);
        }
        if let Some((wid, cx, cy)) = self.wm.take_title_context_menu() {
            self.open_window_context_menu(wid, cx, cy);
            return true;
        }
        if dirty {
            self.sync_surface_focus();
            self.publish_panel_state(true);
        }
        dirty
    }

    /// Spawns a system application window by launching its isolated Ring 3 `.artapp` package.
    pub fn spawn_builtin(&mut self, kind: BuiltinAppKind) {
        let pkg_path = match kind {
            BuiltinAppKind::Terminal => "/System/Apps/terminal.artapp",
            BuiltinAppKind::FileManager => "/System/Apps/filemanager.artapp",
            BuiltinAppKind::SystemMonitor => "/System/Apps/monitor.artapp",
            BuiltinAppKind::Appearance => "/System/Apps/settings.artapp",
            BuiltinAppKind::UiKitDemo => "/System/Apps/uikit.artapp",
            BuiltinAppKind::DeviceManager => "/System/Apps/devices.artapp",
        };
        if let Err(err) = crate::task::artapp::spawn_artapp_from_vfs(pkg_path, "") {
            self.show_dialog(DialogRequest::Message {
                tag: String::from("artapp_err"),
                tone: DialogTone::Error,
                title: String::from("System Application Missing"),
                body: alloc::format!("Package: {}\nError: {}", pkg_path, err),
            });
        }
    }

    /// Switches the desktop panel arrangement (`TopOnly`, `BottomOnly`, `TopAndBottom`) live & persists.
    pub fn set_panel_mode(&mut self, mode: PanelMode) {
        if self.panel.mode() == mode {
            return;
        }
        self.panel.set_mode(mode);
        self.config.panel_mode = mode;
        let _ = self.config.save();
        let new_wa = self.panel.work_area(self.screen_w, self.screen_h);
        crate::ui::shell_svc::set_geometry(
            new_wa,
            self.screen_w,
            self.screen_h,
            self.wm.active_workspace(),
        );
        self.surface.onWorkAreaChanged(new_wa);
        let actions = self.wm.on_work_area_changed(new_wa);
        self.process_actions(actions);
        self.publish_panel_state(true);
    }

    /// Toggles floating inset panel mode (edge margins + rounded corners) live & persists.
    pub fn set_panel_floating(&mut self, floating: bool) {
        if self.panel.floating() == floating {
            return;
        }
        self.panel.set_floating(floating);
        self.config.panel_floating = floating;
        let _ = self.config.save();
        let new_wa = self.panel.work_area(self.screen_w, self.screen_h);
        crate::ui::shell_svc::set_geometry(
            new_wa,
            self.screen_w,
            self.screen_h,
            self.wm.active_workspace(),
        );
        self.surface.onWorkAreaChanged(new_wa);
        let actions = self.wm.on_work_area_changed(new_wa);
        self.process_actions(actions);
        self.publish_panel_state(true);
    }

    /// Switches Dockbar window display between `IconAndTitle` and `IconOnly` live & persists (Phase 8A).
    pub fn set_dock_display_mode(&mut self, mode: DockDisplayMode) {
        if self.panel.dock_mode() == mode {
            return;
        }
        self.panel.set_dock_mode(mode);
        self.config.dock_mode = mode;
        let _ = self.config.save();
        self.publish_panel_state(true);
    }

    /// Switches Dockbar width between `FullWidth` and `ContentWidth` live & persists.
    pub fn set_dock_width_mode(&mut self, mode: DockWidthMode) {
        if self.panel.dock_width() == mode {
            return;
        }
        self.panel.set_dock_width(mode);
        self.config.dock_width = mode;
        let _ = self.config.save();
        self.publish_panel_state(true);
    }

    /// Switches Dockbar horizontal alignment (`Left`, `Center`, `Right`) live & persists.
    pub fn set_dock_alignment(&mut self, align: DockAlignment) {
        if self.panel.dock_align() == align {
            return;
        }
        self.panel.set_dock_align(align);
        self.config.dock_align = align;
        let _ = self.config.save();
        self.publish_panel_state(true);
    }

    /// Switches between **Koyu Tema (`Dark`)** and **Aydınlık Tema (`Light`)** live & persists.
    pub fn set_theme_mode(&mut self, mode: ThemeMode, custom_wp_active: bool) {
        if self.theme.mode == mode {
            return;
        }
        self.theme = ArtanTheme::for_mode_with_accent(mode, self.config.accent_rgb);
        crate::ui::ipc::publish_theme(&self.theme, true);
        self.config.theme_mode = mode;
        let saved = self.config.save();
        self.publish_panel_state(true);
        serial_println!(
            "[THEME] Switched theme -> '{}' ({}, persisted={}).",
            mode.as_cfg_str(),
            mode.label(),
            saved
        );
        if !custom_wp_active && self.config.wallpaper_path.is_none() {
            self.pending_wallpaper_sync = Some(None);
        }
    }

    /// Applies and persists a custom system accent color (`None` resets to theme default).
    pub fn set_accent_color(&mut self, rgb: Option<u32>) {
        self.config.accent_rgb = rgb.map(|v| v & 0x00FF_FFFF);
        self.theme = ArtanTheme::for_mode_with_accent(self.config.theme_mode, self.config.accent_rgb);
        crate::ui::ipc::publish_theme(&self.theme, true);
        let _ = self.config.save();
        self.publish_panel_state(true);
        serial_println!(
            "[THEME] Accent color -> {}",
            match self.config.accent_rgb {
                Some(v) => alloc::format!("#{:06X}", v),
                None => String::from("default"),
            }
        );
    }

    /// Applies and persists a new wallpaper (`None` = procedural Artan UI, `Some(path)` = VFS image).
    pub fn set_wallpaper(&mut self, wp: Option<String>) {
        self.config.wallpaper_path = wp.clone();
        let saved = self.config.save();
        serial_println!(
            "[WALLPAPER] Selected '{}' (persisted={}).",
            wp.as_deref().unwrap_or("procedural"),
            saved
        );
        self.pending_wallpaper_sync = Some(wp);
    }

    /// Invokes `onSaveState` on every open window.
    pub fn save_all_states(&mut self) {
        let actions = self.wm.save_all_states();
        self.process_actions(actions);
    }

    /// Snapshots open windows for shell diagnostics (`wm` / `windows`).
    pub fn diagnostics(&self) -> Vec<WindowDiagnostic> {
        self.wm.diagnostics()
    }

    fn process_actions(&mut self, mut queue: Vec<DesktopAction>) {
        let mut idx = 0;
        while idx < queue.len() {
            let action = queue[idx].clone();
            idx += 1;

            match action {
                DesktopAction::SpawnApp(kind) => {
                    self.spawn_builtin(kind);
                }
                DesktopAction::SetPanelMode(mode) => {
                    self.set_panel_mode(mode);
                }
                DesktopAction::SetPanelFloating(floating) => {
                    self.set_panel_floating(floating);
                }
                DesktopAction::SetDockDisplayMode(mode) => {
                    self.set_dock_display_mode(mode);
                }
                DesktopAction::SetDockWidthMode(mode) => {
                    self.set_dock_width_mode(mode);
                }
                DesktopAction::SetDockAlignment(align) => {
                    self.set_dock_alignment(align);
                }
                DesktopAction::SetThemeMode(mode) => {
                    let custom_wp = self.config.wallpaper_path.is_some();
                    self.set_theme_mode(mode, custom_wp);
                }
                DesktopAction::SetLauncherConfig(cfg) => {
                    self.set_launcher_config(cfg);
                }
                DesktopAction::SetWallpaper(wp) => {
                    self.set_wallpaper(wp);
                }
                DesktopAction::PowerShutdown => {
                    self.save_all_states();
                    let _ = self.config.save();
                    power::shutdown();
                }
                DesktopAction::PowerReboot => {
                    self.save_all_states();
                    let _ = self.config.save();
                    power::reboot();
                }
                DesktopAction::CloseSelf(wid) => {
                    let wa = self.panel.work_area(self.screen_w, self.screen_h);
                    let more = self.wm.close_window(wid, wa);
                    queue.extend(more);
                    self.publish_panel_state(true);
                }
                DesktopAction::ShowDialog(req) => {
                    self.show_dialog(req);
                }
                DesktopAction::LockSession => {
                    self.lock_session();
                }
                DesktopAction::SwitchUser => {
                    self.switch_user_session();
                }
                DesktopAction::SignOut => {
                    self.sign_out_session();
                }
                DesktopAction::LaunchArtApp { path, args } => {
                    crate::ui::notify_background_busy(700);
                    match crate::task::artapp::spawn_artapp_from_vfs(&path, &args) {
                        Ok((pid, _)) => {
                            self.push_async_output(&alloc::format!(
                                "[ARTAPP] Launched '{}' (PID={}).\n",
                                path,
                                pid
                            ));
                        }
                        Err(err) => {
                            self.show_dialog(DialogRequest::Message {
                                tag: String::from("artapp_err"),
                                tone: DialogTone::Error,
                                title: String::from("Failed to Launch Application"),
                                body: alloc::format!("Package: {}\nError: {}", path, err),
                            });
                        }
                    }
                }
                DesktopAction::ToggleNotifications => {
                    self.toggle_notifications();
                }
                DesktopAction::TakeScreenshot { region } => {
                    self.request_screenshot(region);
                }
                DesktopAction::CopyToClipboard(text) => {
                    crate::ui::ipc::clipboard_set(&text, artan_shared::clipboard_mime::TEXT_UTF8);
                    notifications::push(
                        "Spotlight",
                        &crate::i18n::tr("spotlight.cat.calc", "Calculate"),
                        &crate::i18n::tr_fmt(
                            "spotlight.copied",
                            "Copied to clipboard: {val}",
                            &[("val", &text)],
                        ),
                        NotifyTone::Success,
                    );
                }
                DesktopAction::OpenVfsPath(path) => {
                    let low = path.to_ascii_lowercase();
                    if low.ends_with(".artapp") {
                        queue.push(DesktopAction::LaunchArtApp {
                            path,
                            args: String::new(),
                        });
                    } else if low.ends_with(".elf") {
                        let _ = crate::task::elf_loader::spawn_elf_from_vfs(&path, "");
                    } else if low.ends_with(".artcut") {
                        if let Ok(bytes) = crate::fs::read_file(&path) {
                            if let Ok(text) = core::str::from_utf8(&bytes) {
                                if let Some(cut) = artan_shared::artcut::ArtCutRef::parse(text) {
                                    match cut.kind {
                                        artan_shared::artcut::ArtCutKind::App => {
                                            queue.push(DesktopAction::LaunchArtApp {
                                                path: String::from(cut.target),
                                                args: String::from(cut.args),
                                            });
                                        }
                                        artan_shared::artcut::ArtCutKind::Folder
                                        | artan_shared::artcut::ArtCutKind::File => {
                                            queue.push(DesktopAction::OpenVfsPath(String::from(
                                                cut.target,
                                            )));
                                        }
                                    }
                                }
                            }
                        }
                    } else if crate::fs::dir_exists(&path) {
                        let _ = crate::task::artapp::spawn_artapp_from_vfs(
                            crate::constants::PATH.APP.FILE_MANAGER,
                            &path,
                        );
                    } else if let Some(handler) = crate::ui::file_assoc::resolve_file_handler(&path)
                    {
                        let _ = crate::ui::file_assoc::launch_with_handler(&handler, &path);
                    } else {
                        self.show_dialog(DialogRequest::OpenWith {
                            tag: String::from("open_with"),
                            path,
                        });
                    }
                }
            }
        }
        self.sync_surface_focus();
    }

    /// Returns `true` if a window move/resize drag, desktop pointer capture, dockbar drag, region capture, or cross-app DnD is active.
    #[inline]
    pub fn is_dragging(&self) -> bool {
        self.wm.is_dragging()
            || self.surface.is_pointer_captured()
            || self.panel.is_dock_dragging()
            || self.screenshot_drag.is_some()
            || crate::ui::ipc::dnd_is_active()
    }

    /// Returns the appropriate cursor sprite shape (`Arrow`, 8-way resize arrows, or animated `AppStarting`/`Wait`) at `(mx, my)`.
    pub fn cursor_shape_at(&self, mx: i32, my: i32) -> CursorShape {
        let base = self.base_cursor_shape_at(mx, my);
        if !self.lock_screen.is_locked()
            && !self.is_dragging()
            && matches!(base, CursorShape::Arrow | CursorShape::Hand)
            && crate::ui::is_cursor_busy(timer::ticks())
        {
            return CursorShape::AppStarting;
        }
        base
    }

    fn base_cursor_shape_at(&self, mx: i32, my: i32) -> CursorShape {
        if self.lock_screen.is_locked()
            || self.dialog.is_open()
            || self.screenshot_region_mode
            || self.context_menu.is_open()
            || self.snap_flyout.contains_point(mx, my)
            || self.calendar_popup.is_open()
            || self.quick_settings.is_open()
            || self.notifications.contains_point(
                mx,
                my,
                self.panel.mode(),
                self.panel.floating(),
                self.screen_w,
                self.screen_h,
            )
            || self.panel.has_dock_drag()
        {
            return CursorShape::Arrow;
        }
        if self.wm.is_dragging() {
            return self.wm.cursor_shape_at(mx, my);
        }
        if self.task_switcher.is_open() {
            return CursorShape::Arrow;
        }
        if self.start_menu.is_open()
            && self
                .start_menu
                .bounds(
                    self.panel.mode(),
                    self.panel.floating(),
                    self.screen_w,
                    self.screen_h,
                )
                .contains(mx, my)
        {
            return CursorShape::Arrow;
        }
        if self.dock_preview.contains_point(
            mx,
            my,
            self.panel.mode(),
            self.screen_w,
            self.screen_h,
            timer::ticks(),
        ) {
            return CursorShape::Arrow;
        }
        if self.surface.is_pointer_captured() {
            return CursorShape::Arrow;
        }
        if crate::ui::shell_svc::is_panel_shell_ready()
            && (crate::ui::shell_svc::panel_contains_point(mx, my)
                || crate::ui::shell_svc::has_panel_modal_overlay())
        {
            return match crate::ui::shell_svc::panel_cursor_kind() {
                artan_shared::cursor_kind::HAND => CursorShape::Hand,
                artan_shared::cursor_kind::IBEAM => CursorShape::IBeam,
                artan_shared::cursor_kind::APP_STARTING => CursorShape::AppStarting,
                artan_shared::cursor_kind::WAIT => CursorShape::Wait,
                _ => CursorShape::Arrow,
            };
        }
        let entries = self.wm.taskbar_entries();
        if self
            .panel
            .hit_test(mx, my, self.screen_w, self.screen_h, &entries)
            != PanelHit::Outside
        {
            return CursorShape::Arrow;
        }
        let wm_cur = self.wm.cursor_shape_at(mx, my);
        if wm_cur != CursorShape::Arrow {
            return wm_cur;
        }
        if crate::ui::shell_svc::is_desktop_shell_active() {
            return match crate::ui::shell_svc::cursor_kind() {
                artan_shared::cursor_kind::HAND => CursorShape::Hand,
                artan_shared::cursor_kind::IBEAM => CursorShape::IBeam,
                artan_shared::cursor_kind::APP_STARTING => CursorShape::AppStarting,
                artan_shared::cursor_kind::WAIT => CursorShape::Wait,
                _ => CursorShape::Arrow,
            };
        }
        CursorShape::Arrow
    }

    /// Publishes current panel/dock/workspace/window state to Ring 3 `artan.shell` (`GET_SHELL_STATE`).
    pub fn publish_panel_state(&self, notify: bool) {
        let entries = self.wm.taskbar_entries();
        let active_ws = self.wm.active_workspace();
        let ws_counts = self.wm.workspace_window_counts();
        let focused_title = entries
            .iter()
            .find(|e| e.is_focused && !e.is_minimized)
            .map(|e| e.title.clone())
            .unwrap_or_else(|| String::from("Desktop"));
        let windows = entries
            .into_iter()
            .map(|e| crate::ui::shell_svc::ShellWinEntry {
                id: e.id as u32,
                workspace: active_ws,
                focused: e.is_focused,
                minimized: e.is_minimized,
                app_id: e.app_id,
                title: e.title,
            })
            .collect();
        let dock_order: Vec<String> = self
            .panel
            .pinned_order()
            .iter()
            .map(|k| {
                String::from(match k {
                    BuiltinAppKind::FileManager => "filemanager",
                    BuiltinAppKind::Terminal => "terminal",
                    BuiltinAppKind::DeviceManager => "devices",
                    BuiltinAppKind::Appearance => "settings",
                    BuiltinAppKind::SystemMonitor => "monitor",
                    BuiltinAppKind::UiKitDemo => "uikit",
                })
            })
            .collect();
        crate::ui::shell_svc::set_visible_window_rects(self.wm.visible_window_rects());
        crate::ui::shell_svc::publish_shell_state(
            crate::ui::shell_svc::ShellStateCache {
                panel_mode: self.panel.mode(),
                floating: self.panel.floating(),
                dock_mode: self.panel.dock_mode(),
                dock_width: self.panel.dock_width(),
                dock_align: self.panel.dock_align(),
                dock_order,
                launcher: self.config.launcher,
                qs_fullscreen: self.config.qs_fullscreen,
                qs_columns: self.config.qs_columns.clamp(1, 3),
                active_ws,
                ws_counts: [
                    ws_counts[0] as usize,
                    ws_counts[1] as usize,
                    ws_counts[2] as usize,
                    ws_counts[3] as usize,
                ],
                focused_title,
                is_light: self.theme.is_light(),
                windows,
            },
            notify,
        );
    }

    /// Updates Quick Settings overlay height mode & grid column count (`1..=3`) and persists `desktop.cfg`.
    pub fn set_quick_settings_config(&mut self, fullscreen: Option<bool>, columns: Option<u8>) {
        if let Some(fs) = fullscreen {
            self.config.qs_fullscreen = fs;
        }
        if let Some(cols) = columns {
            self.config.qs_columns = cols.clamp(1, 3);
        }
        let _ = self.config.save();
        self.publish_panel_state(true);
    }

    fn apply_shell_mutate(&mut self, raw: &str, wa: Rect) {
        let trimmed = raw.trim();
        let mut parts = trimmed.splitn(2, ' ');
        let verb = parts.next().unwrap_or("");
        let arg = parts.next().unwrap_or("").trim();
        match verb {
            "ws" => {
                if let Ok(ws) = arg.parse::<u8>() {
                    self.switch_workspace(ws.min(3));
                }
            }
            "win" => {
                let mut sub = arg.split_whitespace();
                let op = sub.next().unwrap_or("");
                if let Some(id) = sub.next().and_then(|s| s.parse::<usize>().ok()) {
                    let wid = id as crate::ui::lifecycle::WindowId;
                    let acts = match op {
                        "toggle" => self.wm.toggle_taskbar_pill(wid, wa),
                        "focus" => self.wm.focus_window(wid, wa),
                        "minimize" => self.wm.minimize_window(wid, wa),
                        "close" => self.wm.close_window(wid, wa),
                        _ => Vec::new(),
                    };
                    self.process_actions(acts);
                    self.sync_surface_focus();
                }
            }
            "panel" => {
                if arg == "cycle" {
                    let next = self.panel.mode().cycle_next();
                    self.set_panel_mode(next);
                } else if arg == "float_toggle" {
                    let next = !self.panel.floating();
                    self.set_panel_floating(next);
                }
            }
            "dock_hover" => {
                let now = timer::ticks();
                let m = crate::drivers::mouse::state();
                if arg == "dismiss" {
                    self.ring3_dock_hover = None;
                    let _ = self.dock_preview.dismiss(now);
                    return;
                }
                let mut toks = arg.split_whitespace();
                let ids_tok = toks.next().unwrap_or("0");
                let wids: Vec<crate::ui::lifecycle::WindowId> = ids_tok
                    .split(',')
                    .filter_map(|s| s.parse::<usize>().ok())
                    .filter(|&id| id > 0)
                    .map(|id| id as crate::ui::lifecycle::WindowId)
                    .collect();
                if wids.is_empty() {
                    self.ring3_dock_hover = None;
                    let _ = self.dock_preview.on_mouse_move(
                        m.x,
                        m.y,
                        None,
                        self.panel.mode(),
                        self.screen_w,
                        self.screen_h,
                        now,
                    );
                } else if let (Some(x), Some(y), Some(w), Some(h)) = (
                    toks.next().and_then(|s| s.parse::<i32>().ok()),
                    toks.next().and_then(|s| s.parse::<i32>().ok()),
                    toks.next().and_then(|s| s.parse::<i32>().ok()),
                    toks.next().and_then(|s| s.parse::<i32>().ok()),
                ) {
                    let pill = Rect::new(x, y, w, h);
                    self.ring3_dock_hover = Some((wids, pill));
                    let hov_ref = self
                        .ring3_dock_hover
                        .as_ref()
                        .map(|(ids, r)| (ids.as_slice(), *r));
                    let _ = self.dock_preview.on_mouse_move(
                        m.x,
                        m.y,
                        hov_ref,
                        self.panel.mode(),
                        self.screen_w,
                        self.screen_h,
                        now,
                    );
                }
                return;
            }
            "dock_order" => {
                let order: Vec<BuiltinAppKind> = arg
                    .split(',')
                    .filter_map(|s| match s.trim() {
                        "filemanager" => Some(BuiltinAppKind::FileManager),
                        "terminal" => Some(BuiltinAppKind::Terminal),
                        "devices" => Some(BuiltinAppKind::DeviceManager),
                        "settings" => Some(BuiltinAppKind::Appearance),
                        "monitor" => Some(BuiltinAppKind::SystemMonitor),
                        "uikit" => Some(BuiltinAppKind::UiKitDemo),
                        _ => None,
                    })
                    .collect();
                if !order.is_empty() {
                    self.panel.set_pinned_order(&order);
                    self.config.dock_order = self.panel.pinned_order().to_vec();
                    let _ = self.config.save();
                }
            }
            "launcher_cfg" => {
                let items: Vec<&str> = arg.split(',').collect();
                if items.len() == 4 {
                    let mut cfg = self.config.launcher;
                    if let Some(d) = crate::ui::start_menu::LauncherDisplayMode::from_name(items[0]) {
                        cfg.display = d;
                    }
                    if let Some(v) = crate::ui::start_menu::LauncherViewMode::from_name(items[1]) {
                        cfg.view = v;
                    }
                    if let Some(s) = crate::ui::start_menu::LauncherSortMode::from_name(items[2]) {
                        cfg.sort = s;
                    }
                    if let Some(z) = crate::ui::start_menu::LauncherIconSize::from_name(items[3]) {
                        cfg.icon_size = z;
                    }
                    self.set_launcher_config(cfg);
                }
            }
            "qs" => {
                let mut sub = arg.split_whitespace();
                match sub.next().unwrap_or("") {
                    "wifi" => {
                        let on = !crate::drivers::net::snapshot().wifi_enabled;
                        crate::drivers::net::set_wifi_enabled(on);
                    }
                    "wifi_connect" => {
                        let ssid = sub.next().unwrap_or("Artan-5G");
                        crate::drivers::net::set_wifi_enabled(true);
                        let _ = crate::drivers::net::connect_wifi_profile(ssid);
                    }
                    "dhcp" => {
                        crate::ui::notify_background_busy(600);
                        let _ = crate::drivers::net::run_dhcp();
                    }
                    "bt" => {
                        let on = !crate::drivers::bluetooth::snapshot().powered;
                        if on {
                            crate::drivers::net::set_airplane_mode(false);
                        }
                        crate::drivers::bluetooth::set_powered(on);
                    }
                    "airplane" => {
                        let next = !crate::drivers::net::airplane_mode();
                        crate::drivers::net::set_airplane_mode(next);
                    }
                    "hotspot" => {
                        let next = !crate::drivers::net::hotspot_enabled();
                        crate::drivers::net::set_hotspot_enabled(next);
                    }
                    "location" => {
                        let next = !crate::drivers::location::is_enabled();
                        crate::drivers::location::set_enabled(next);
                    }
                    "dnd" => {
                        let _ = notifications::toggle_dnd();
                    }
                    "mirror" => {
                        let cur = crate::drivers::display::topology().layout;
                        let next = if cur == crate::drivers::display::DisplayLayoutMode::Mirror {
                            crate::drivers::display::DisplayLayoutMode::Single
                        } else {
                            crate::drivers::display::DisplayLayoutMode::Mirror
                        };
                        crate::drivers::display::set_layout_mode(next);
                    }
                    "record" => {
                        if crate::video::is_recording() {
                            crate::video::queue_request(crate::video::CaptureRequest::StopRecording);
                        } else {
                            crate::video::queue_request(
                                crate::video::CaptureRequest::StartRecording {
                                    region: None,
                                    fps: 8,
                                },
                            );
                        }
                    }
                    "power" => {
                        let prof = match sub.next().unwrap_or("bal") {
                            "perf" => crate::drivers::battery::PowerProfile::Performance,
                            "save" => crate::drivers::battery::PowerProfile::PowerSaver,
                            _ => crate::drivers::battery::PowerProfile::Balanced,
                        };
                        crate::drivers::battery::set_profile(prof);
                    }
                    "night" => {
                        crate::drivers::display::set_night_light(
                            !crate::drivers::display::night_light(),
                        );
                    }
                    "theme" => {
                        let next = self.theme.mode.toggle();
                        let custom = self.config.wallpaper_path.is_some();
                        self.set_theme_mode(next, custom);
                    }
                    "powersaver" => {
                        let next = if crate::drivers::battery::is_power_saver() {
                            crate::drivers::battery::PowerProfile::Balanced
                        } else {
                            crate::drivers::battery::PowerProfile::PowerSaver
                        };
                        crate::drivers::battery::set_profile(next);
                    }
                    "float" => {
                        let next = !self.panel.floating();
                        self.set_panel_floating(next);
                    }
                    "vol" => {
                        if let Some(v) = sub.next().and_then(|s| s.parse::<u8>().ok()) {
                            crate::drivers::audio::set_volume(v.min(100));
                        }
                    }
                    "mute" => {
                        crate::drivers::audio::set_muted(!crate::drivers::audio::is_muted());
                    }
                    "mic_mute" => {
                        crate::drivers::audio::set_mic_muted(
                            !crate::drivers::audio::is_mic_muted(),
                        );
                    }
                    "mic_vol" => {
                        if let Some(v) = sub.next().and_then(|s| s.parse::<u8>().ok()) {
                            crate::drivers::audio::set_mic_volume(v.min(100));
                        }
                    }
                    "audio_out" => {
                        let m = crate::drivers::audio::AudioOutputMode::from_str(
                            sub.next().unwrap_or("auto"),
                        );
                        crate::drivers::audio::set_output_mode(m);
                    }
                    "app_vol" => {
                        if let (Some(id), Some(v)) = (
                            sub.next().and_then(|s| s.parse::<u32>().ok()),
                            sub.next().and_then(|s| s.parse::<u8>().ok()),
                        ) {
                            let _ = crate::drivers::audio::set_channel_volume(id, v.min(100));
                        }
                    }
                    "app_mute" => {
                        if let Some(id) = sub.next().and_then(|s| s.parse::<u32>().ok()) {
                            let _ = crate::drivers::audio::toggle_channel_muted(id);
                        }
                    }
                    "bright" => {
                        if let Some(v) = sub.next().and_then(|s| s.parse::<u8>().ok()) {
                            crate::drivers::display::set_brightness(v.clamp(40, 100));
                        }
                    }
                    "kbd" => {
                        let next = crate::drivers::keyboard::layout().cycle_next();
                        security::with_system_write(|| crate::drivers::keyboard::set_layout(next));
                    }
                    _ => {}
                }
            }
            "notif" => {
                let mut sub = arg.split_whitespace();
                match sub.next().unwrap_or("") {
                    "dnd" => {
                        let _ = notifications::toggle_dnd();
                    }
                    "clear" => notifications::clear_all(),
                    "markread" => {
                        notifications::mark_all_read();
                        notifications::dismiss_all_toasts();
                    }
                    "dismiss_toast" => {
                        if let Some(id) = sub.next().and_then(|s| s.parse::<u64>().ok()) {
                            notifications::dismiss_toast(id);
                        }
                    }
                    "remove" => {
                        if let Some(id) = sub.next().and_then(|s| s.parse::<u64>().ok()) {
                            notifications::remove_item(id);
                        }
                    }
                    _ => {}
                }
            }
            "rec" => {
                if arg == "stop" {
                    crate::video::queue_request(crate::video::CaptureRequest::StopRecording);
                }
            }
            "fop" => {
                let mut sub = arg.split_whitespace();
                let ctl = match sub.next().unwrap_or("") {
                    "pause" => artan_shared::fop_ctl::PAUSE,
                    "resume" => artan_shared::fop_ctl::RESUME,
                    "cancel" => artan_shared::fop_ctl::CANCEL,
                    "dismiss" => artan_shared::fop_ctl::DISMISS,
                    _ => 0,
                };
                if ctl != 0 {
                    if let Some(id) = sub.next().and_then(|s| s.parse::<u64>().ok()) {
                        let _ = crate::fs::fileops::control_job(id, ctl);
                    }
                }
            }
            "launch" => {
                if !arg.is_empty() {
                    self.process_actions(vec![DesktopAction::LaunchArtApp {
                        path: String::from(arg),
                        args: String::new(),
                    }]);
                }
            }
            "open_path" => {
                if !arg.is_empty() {
                    self.process_actions(vec![DesktopAction::OpenVfsPath(String::from(arg))]);
                }
            }
            "copy" => {
                if !arg.is_empty() {
                    self.process_actions(vec![DesktopAction::CopyToClipboard(String::from(arg))]);
                }
            }
            "tray_click" => {
                if let Ok(h) = arg.trim().parse::<u64>() {
                    crate::ui::shell_svc::activate_tray_icon(h);
                }
            }
            "ctx_panel" => {
                let mut parts = arg.split_whitespace();
                let x = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(self.screen_w / 2);
                let y = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(self.screen_h / 2);
                self.open_panel_context_menu(x, y);
                return;
            }
            "ctx_dock" => {
                // Format: `ctx_dock <app_id>|<path>|<pinned_key_or_empty>|<win_ids_csv> <x> <y>`
                let mut parts = arg.rsplitn(3, ' ');
                let y = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(self.screen_h - 60);
                let x = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(self.screen_w / 2);
                let spec = parts.next().unwrap_or("");
                self.open_dock_context_menu(spec, x, y);
                return;
            }
            "ctx_launcher" => {
                // Format: `ctx_launcher <app_id>|<path>|<name> <x> <y>`
                let mut parts = arg.rsplitn(3, ' ');
                let y = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(self.screen_h / 2);
                let x = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(self.screen_w / 2);
                let spec = parts.next().unwrap_or("");
                self.open_launcher_app_context_menu(spec, x, y);
                return;
            }
            "ctx_power" => {
                // Format: `ctx_power <right_x> <bottom_y>`
                let mut parts = arg.split_whitespace();
                let rx = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(self.screen_w / 2);
                let by = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(self.screen_h - 80);
                self.open_launcher_power_context_menu(rx, by);
                return;
            }
            "screenshot" => {
                crate::ui::notify_background_busy(450);
                self.request_screenshot(false);
            }
            "screenshot_region" => self.request_screenshot(true),
            "lock" => self.lock_session(),
            "switch_user" => self.switch_user_session(),
            "sign_out" => self.sign_out_session(),
            "reboot" => crate::ui::request_power_reboot(),
            "shutdown" => crate::ui::request_power_shutdown(),
            _ => {}
        }
        self.publish_panel_state(true);
    }

    /// Drains asynchronous `SYS_SHELL_OP` requests emitted by Ring 3 Layer-Shell services (`artan.desktop`, `artan.shell`).
    pub fn process_shell_svc_actions(&mut self) -> bool {
        let pending = crate::ui::shell_svc::take_pending_actions();
        if pending.is_empty() {
            return false;
        }
        let wa = self.panel.work_area(self.screen_w, self.screen_h);
        for act in pending {
            match act {
                crate::ui::shell_svc::ShellPendingAction::OpenPath(path) => {
                    self.process_actions(vec![DesktopAction::OpenVfsPath(path)]);
                }
                crate::ui::shell_svc::ShellPendingAction::OpenDesktopMenu {
                    x,
                    y,
                    on_shortcut,
                    can_edit,
                    can_open_with,
                } => {
                    self.open_desktop_context_menu(x, y, on_shortcut, can_edit, can_open_with);
                }
                crate::ui::shell_svc::ShellPendingAction::TriggerAction(code) => {
                    use artan_shared::shell_action;
                    match code {
                        shell_action::LOCK_SESSION => self.lock_session(),
                        shell_action::SWITCH_USER => self.switch_user_session(),
                        shell_action::SIGN_OUT => self.sign_out_session(),
                        shell_action::TOGGLE_THEME => {
                            let next = self.theme.mode.toggle();
                            let custom = self.config.wallpaper_path.is_some();
                            self.set_theme_mode(next, custom);
                        }
                        shell_action::TOGGLE_FLOATING => {
                            let next = !self.panel.floating();
                            self.set_panel_floating(next);
                        }
                        shell_action::TAKE_SCREENSHOT => self.request_screenshot(false),
                        shell_action::NEW_FOLDER_DIALOG => {
                            self.run_context_command(ContextMenuCommand::NewDesktopFolder);
                        }
                        shell_action::ABOUT_DIALOG => {
                            self.run_context_command(ContextMenuCommand::ShowAboutDialog);
                        }
                        shell_action::TOGGLE_START_MENU => self.toggle_start_menu(),
                        _ => {}
                    }
                }
                crate::ui::shell_svc::ShellPendingAction::ControlWindow { win_id, op } => {
                    let wid = win_id as crate::ui::lifecycle::WindowId;
                    let acts = match op {
                        1 => self.wm.focus_window(wid, wa),
                        2 => self.wm.minimize_window(wid, wa),
                        3 => self.wm.close_window(wid, wa),
                        _ => Vec::new(),
                    };
                    self.process_actions(acts);
                    self.publish_panel_state(true);
                }
                crate::ui::shell_svc::ShellPendingAction::ShellMutate(cmd) => {
                    self.apply_shell_mutate(&cmd, wa);
                }
            }
        }
        true
    }

    /// Routes asynchronous system/dialog messages to Ring 3 `terminal.artapp` via `CONSOLE_OUTPUT_QUEUE`.
    pub fn push_async_output(&mut self, msg: &str) {
        crate::task::enqueue_console_output(msg);
    }

    /// Routes keyboard input (`Alt+Tab` live preview switcher, `Esc`, `Tab`, and focused window input).
    pub fn handle_key(&mut self, ch: char) -> bool {
        let now = timer::ticks();
        let wa = self.panel.work_area(self.screen_w, self.screen_h);

        // 0a. Full-Screen Lock / Sign-In Screen (`Layer 6`) captures all keyboard input while active.
        if self.lock_screen.is_locked() {
            let (dirty, ev) = self.lock_screen.handle_key(ch, self.screen_w, self.screen_h);
            self.handle_lock_screen_event(ev);
            return dirty;
        }

        // 0b. Phase 9 Modal Dialog (`Layer 5`) captures keyboard input exclusively when open.
        if self.dialog.is_open() {
            let (dirty, res) = self.dialog.handle_key(ch, self.screen_w, self.screen_h);
            if let Some(r) = res {
                self.handle_dialog_result(r);
            }
            return dirty;
        }

        // 0c. Phase 17D interactive Screenshot/Video Region Selection cancels on Esc.
        if self.screenshot_region_mode {
            if ch == '\x1b' {
                self.screenshot_region_mode = false;
                self.screenshot_drag = None;
                self.set_capture_hide_self(false);
                let _ = crate::video::finish_region_selection(None);
                return true;
            }
            return false;
        }

        // Global F11 -> toggle edge-to-edge Fullscreen on focused window.
        if ch == KEY_F11 {
            if let Some(fid) = self.wm.focused_window_id() {
                let acts = self
                    .wm
                    .toggle_fullscreen(fid, self.screen_w, self.screen_h, wa);
                self.process_actions(acts);
                self.publish_panel_state(true);
                return true;
            }
        }

        // Global Alt+F4 -> close the currently focused window.
        if ch == KEY_ALT_F4 {
            if let Some(fid) = self.wm.focused_window_id() {
                let acts = self.wm.close_window(fid, wa);
                self.process_actions(acts);
                self.publish_panel_state(true);
                return true;
            }
            return false;
        }

        // Global Super tap -> toggle Start Menu / Application Launcher.
        if ch == KEY_SUPER_TAP {
            self.toggle_start_menu();
            return true;
        }

        // Global Super+L -> immediately lock the active session (also zeroizes Home Vault).
        if ch == KEY_SUPER_L {
            self.lock_session();
            return true;
        }

        // Global Super+D -> toggle Show Desktop (minimize all open windows / restore saved batch).
        if ch == KEY_SUPER_D {
            let entries = self.wm.taskbar_entries();
            let visible_ids: Vec<crate::ui::lifecycle::WindowId> = entries
                .iter()
                .filter(|e| !e.is_minimized)
                .map(|e| e.id)
                .collect();
            if !visible_ids.is_empty() {
                self.show_desktop_saved = visible_ids.clone();
                for wid in visible_ids {
                    let acts = self.wm.minimize_window(wid, wa);
                    self.process_actions(acts);
                }
            } else if !self.show_desktop_saved.is_empty() {
                let to_restore = core::mem::take(&mut self.show_desktop_saved);
                for wid in to_restore {
                    let acts = self.wm.restore_window_normal(wid, wa);
                    self.process_actions(acts);
                }
            }
            self.publish_panel_state(true);
            return true;
        }

        // Global PrintScreen / Shift+PrintScreen -> open Artan Capture (Screenshot + Screen Video Recorder).
        if ch == KEY_PRINTSCREEN {
            self.open_capture_app("");
            return true;
        }
        if ch == KEY_SHIFT_PRINTSCREEN {
            self.open_capture_app("--region");
            return true;
        }

        // Global Fn+ / Multimedia Volume & Brightness hotkeys with frosted-glass OSD (`Layer 5`).
        match ch {
            KEY_VOL_MUTE => {
                let next_muted = !crate::drivers::audio::is_muted();
                crate::drivers::audio::set_muted(next_muted);
                let vol = crate::drivers::audio::volume();
                let kind = if next_muted || vol == 0 {
                    artan_ui::OsdKind::VolumeMuted
                } else {
                    artan_ui::OsdKind::Volume
                };
                self.osd.show(kind, if next_muted { 0 } else { vol }, now);
                self.publish_panel_state(true);
                return true;
            }
            KEY_VOL_DOWN => {
                let cur = crate::drivers::audio::volume();
                let next = cur.saturating_sub(5);
                crate::drivers::audio::set_muted(false);
                crate::drivers::audio::set_volume(next);
                let kind = if next == 0 {
                    artan_ui::OsdKind::VolumeMuted
                } else {
                    artan_ui::OsdKind::Volume
                };
                self.osd.show(kind, next, now);
                self.publish_panel_state(true);
                return true;
            }
            KEY_VOL_UP => {
                let cur = crate::drivers::audio::volume();
                let next = cur.saturating_add(5).min(100);
                crate::drivers::audio::set_muted(false);
                crate::drivers::audio::set_volume(next);
                self.osd.show(artan_ui::OsdKind::Volume, next, now);
                self.publish_panel_state(true);
                return true;
            }
            KEY_BRIGHT_DOWN => {
                let cur = crate::drivers::display::brightness();
                let next = cur.saturating_sub(5).clamp(40, 100);
                crate::drivers::display::set_brightness(next);
                self.osd.show(artan_ui::OsdKind::Brightness, next, now);
                self.publish_panel_state(true);
                return true;
            }
            KEY_BRIGHT_UP => {
                let cur = crate::drivers::display::brightness();
                let next = cur.saturating_add(5).clamp(40, 100);
                crate::drivers::display::set_brightness(next);
                self.osd.show(artan_ui::OsdKind::Brightness, next, now);
                self.publish_panel_state(true);
                return true;
            }
            _ => {}
        }

        if ch == '\x1b' {
            if crate::drivers::mouse::is_pointer_locked() {
                crate::drivers::mouse::set_pointer_locked(false);
                return true;
            }
            if crate::ui::ipc::dnd_cancel()
                || self.snap_flyout.dismiss(now)
                || self.context_menu.close(now)
                || self.calendar_popup.close(now)
                || self.quick_settings.close(now)
                || self.notifications.close(now)
            {
                return true;
            }
        }

        // 1. Live-Preview `Alt+Tab` / `Alt+Shift+Tab` Task Switcher (`Layer 5`).
        if ch == KEY_ALT_TAB || ch == KEY_ALT_SHIFT_TAB {
            crate::drivers::mouse::set_pointer_locked(false);
            self.start_menu.close(now);
            let _ = self.dock_preview.dismiss(now);
            let _ = self.snap_flyout.dismiss(now);
            let mru = self.wm.mru_entries();
            return self
                .task_switcher
                .step(mru, ch == KEY_ALT_SHIFT_TAB, now);
        }
        if ch == KEY_ALT_RELEASE {
            if let Some(wid) = self.task_switcher.commit(now) {
                let entries = self.wm.taskbar_entries();
                let pills = self.panel.all_pill_rects(self.screen_w, self.screen_h, &entries);
                self.wm.sync_pill_rects(&pills);
                let actions = self.wm.focus_window(wid, wa);
                self.process_actions(actions);
                return true;
            }
            return false;
        }
        if self.task_switcher.is_open() {
            return match ch {
                KEY_RIGHT | '\t' => self.task_switcher.move_grid(1, 0),
                KEY_LEFT => self.task_switcher.move_grid(-1, 0),
                KEY_DOWN => self.task_switcher.move_grid(0, 1),
                KEY_UP => self.task_switcher.move_grid(0, -1),
                '\n' => {
                    if let Some(wid) = self.task_switcher.commit(now) {
                        let entries = self.wm.taskbar_entries();
                        let pills =
                            self.panel.all_pill_rects(self.screen_w, self.screen_h, &entries);
                        self.wm.sync_pill_rects(&pills);
                        let actions = self.wm.focus_window(wid, wa);
                        self.process_actions(actions);
                    }
                    true
                }
                '\x1b' => self.task_switcher.cancel(now),
                _ => false,
            };
        }

        if ch == '\x1b' && self.panel.cancel_dock_drag() {
            return true;
        }

        if self.start_menu.is_open() {
            if ch == '\x1b' {
                self.start_menu.close(now);
                return true;
            }
            if let Some(action) = self.start_menu.handle_key(
                ch,
                self.panel.mode(),
                self.panel.floating(),
                self.screen_w,
                self.screen_h,
                now,
            ) {
                self.process_actions(vec![action]);
            }
            return true;
        }

        // Phase 17C: Global Virtual Workspace (`Super/Alt+1..4`) & Window Snapping (`Super/Ctrl+Alt+Arrows`) shortcuts.
        match ch {
            KEY_WS_1 => {
                self.switch_workspace(0);
                return true;
            }
            KEY_WS_2 => {
                self.switch_workspace(1);
                return true;
            }
            KEY_WS_3 => {
                self.switch_workspace(2);
                return true;
            }
            KEY_WS_4 => {
                self.switch_workspace(3);
                return true;
            }
            KEY_WS_MOVE_1 => {
                self.move_focused_to_workspace(0, true);
                return true;
            }
            KEY_WS_MOVE_2 => {
                self.move_focused_to_workspace(1, true);
                return true;
            }
            KEY_WS_MOVE_3 => {
                self.move_focused_to_workspace(2, true);
                return true;
            }
            KEY_WS_MOVE_4 => {
                self.move_focused_to_workspace(3, true);
                return true;
            }
            KEY_SNAP_LEFT | KEY_SNAP_RIGHT | KEY_SNAP_UP | KEY_SNAP_DOWN => {
                let actions = self.wm.snap_focused_arrow(ch, wa);
                self.process_actions(actions);
                return true;
            }
            _ => {}
        }

        // Stage B: When Ring 3 `artan.shell` has an active modal overlay (Start Menu / Spotlight / Popups),
        // route keyboard input directly into `artan.shell` (`Esc` dismisses, typing searches Spotlight).
        if crate::ui::shell_svc::has_panel_modal_overlay() {
            crate::ui::shell_svc::forward_panel_key(ch);
            return false;
        }

        match self.focus_target() {
            FocusTarget::Window(_) => {
                let (dirty, actions) = self.wm.handle_key(ch, wa);
                self.process_actions(actions);
                dirty
            }
            FocusTarget::Desktop => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::forward_key(ch);
                    false
                } else if ch == crate::drivers::keyboard::KEY_F5 {
                    self.surface.sync_from_desktop_dir();
                    true
                } else {
                    let (dirty, actions) = self.surface.onKey(ch);
                    self.process_actions(actions);
                    dirty
                }
            }
        }
    }

    /// Delivers `100 ms` periodic ticks to open applications (`onTick`) and dockbar hover dwell timers.
    pub fn handle_tick(&mut self, tick: u64) -> bool {
        self.handle_tick_kind(tick) != TickDirty::None
    }

    /// Phase 16D granular periodic tick: avoids redrawing when idle and isolates 1 Hz RTC clock ticks
    /// to a localized panel strip whenever no overlapping popup/window requires a full redraw.
    pub fn handle_tick_kind(&mut self, tick: u64) -> TickDirty {
        let (mut full_dirty, actions) = self.wm.handle_tick(tick);
        self.process_actions(actions);
        let entries = self.wm.taskbar_entries();
        if self.dock_preview.on_tick(&entries, self.screen_w, tick) {
            full_dirty = true;
        }
        if self.snap_flyout.on_tick(
            |wid| entries.iter().any(|e| e.id == wid && !e.is_minimized),
            self.screen_w,
            self.screen_h,
            tick,
        ) {
            full_dirty = true;
        }
        if self.notifications.on_tick(tick) {
            full_dirty = true;
        }
        if self.osd.on_tick(tick) {
            full_dirty = true;
        }
        if self.win_tooltip.update(tick.saturating_mul(10)) {
            full_dirty = true;
        }
        if crate::ui::shell_svc::tick_watchdog_and_sync(tick) {
            full_dirty = true;
        }
        if self.process_shell_svc_actions() {
            full_dirty = true;
        }
        if !crate::ui::shell_svc::is_desktop_shell_active() && self.surface.poll_fs_sync() {
            full_dirty = true;
        }

        let cur_fx = (
            crate::drivers::display::brightness(),
            crate::drivers::display::night_light(),
        );
        if cur_fx != self.last_display_fx {
            self.last_display_fx = cur_fx;
            full_dirty = true;
        }

        let cur_sec = crate::drivers::rtc::now_local().second;
        let clock_changed = cur_sec != self.last_clock_second;
        if clock_changed {
            self.last_clock_second = cur_sec;
        }

        if full_dirty {
            return TickDirty::Full;
        }
        if !clock_changed {
            return TickDirty::None;
        }
        if crate::ui::shell_svc::is_panel_managed_by_ring3() {
            return TickDirty::None;
        }

        // Only use the ultra-fast partial clock-bar repaint when no modal/overlay/filter overlaps the bar.
        let bar_rect = self.panel.clock_bar_dirty_rect(self.screen_w, self.screen_h);
        let can_partial = !self.lock_screen.is_locked()
            && !self.start_menu.is_open()
            && !self.calendar_popup.is_open()
            && !self.quick_settings.is_open()
            && !self.notifications.is_open()
            && !self.notifications.has_visible_toasts()
            && !self.screenshot_region_mode
            && !crate::video::is_recording()
            && !self.context_menu.is_open()
            && !self.task_switcher.is_open()
            && !self.dialog.is_open()
            && !self.snap_flyout.is_open()
            && !self.osd.is_visible(tick)
            && !self.win_tooltip.is_visible()
            && self.dock_preview.visible_window_ids().is_empty()
            && !self.has_active_animations(tick)
            && cur_fx.0 == 100
            && !cur_fx.1
            && !self.wm.any_window_intersects(bar_rect);

        if can_partial {
            TickDirty::ClockBarOnly
        } else {
            TickDirty::Full
        }
    }

    /// Phase 17C: Switches the active Virtual Workspace (`0..4`) cleanly, dismissing open popups.
    pub fn switch_workspace(&mut self, target: u8) {
        let now = timer::ticks();
        let wa = self.panel.work_area(self.screen_w, self.screen_h);
        self.start_menu.close(now);
        let _ = self.calendar_popup.close(now);
        let _ = self.quick_settings.close(now);
        let _ = self.notifications.close(now);
        let _ = self.dock_preview.dismiss(now);
        let _ = self.snap_flyout.dismiss(now);
        let _ = self.context_menu.close(now);
        let actions = self.wm.switch_workspace(target, wa);
        self.process_actions(actions);
        self.publish_panel_state(true);
    }

    /// Phase 17C: Moves the currently focused window to workspace `target` (`0..4`).
    pub fn move_focused_to_workspace(&mut self, target: u8, follow: bool) {
        if let Some(fid) = self.wm.focused_window_id() {
            let wa = self.panel.work_area(self.screen_w, self.screen_h);
            let actions = self.wm.move_window_to_workspace(fid, target, follow, wa);
            self.process_actions(actions);
            self.publish_panel_state(true);
        }
    }

    /// Phase 17C: Applies a snap/restore/pin operation to the currently focused window (used by `snap` CLI).
    pub fn apply_snap_to_focused(&mut self, zone: Option<SnapZone>, toggle_pin: bool) -> bool {
        let Some(fid) = self.wm.focused_window_id() else {
            return false;
        };
        if toggle_pin {
            return self.wm.toggle_always_on_top(fid);
        }
        let wa = self.panel.work_area(self.screen_w, self.screen_h);
        let actions = match zone {
            Some(z) => self.wm.snap_window(fid, z, wa),
            None => self.wm.restore_window_normal(fid, wa),
        };
        self.process_actions(actions);
        true
    }

    /// Returns the active Virtual Workspace index (`0..4`).
    #[inline]
    pub const fn active_workspace(&self) -> u8 {
        self.wm.active_workspace()
    }

    /// Phase 16D localized clock-bar repaint: restores wallpaper ONLY under the active clock panel strip
    /// and redraws that bar without touching windows, shadows, or desktop icons.
    pub fn render_clock_bar_only(&mut self, comp: &mut Compositor, tick: u64) -> Rect {
        let bar_rect = self.panel.clock_bar_dirty_rect(self.screen_w, self.screen_h);
        comp.restore_wallpaper_rect(bar_rect);
        let entries = self.wm.taskbar_entries();
        self.panel.render_clock_bar_only(
            comp,
            &self.theme,
            self.brand_icon.as_ref(),
            &entries,
            self.wm.active_workspace(),
            self.wm.workspace_window_counts(),
            self.start_menu.is_open(),
            self.calendar_popup.is_open(),
            self.quick_settings.is_open(),
            self.notifications.is_open(),
            self.dock_preview.hovered_pill_id(),
            tick,
        );
        bar_rect
    }

    /// Updates or clears the centralized window-button hover tooltip (`Minimize` / `Close`,
    /// explicitly excluding Maximize which is reserved for `SnapLayoutsFlyout`).
    fn update_window_btn_tooltip(&mut self, mx: i32, my: i32, tick: u64, allow: bool) -> bool {
        if !allow
            || self.snap_flyout.is_open()
            || self.context_menu.is_open()
            || self.task_switcher.is_open()
            || self.dialog.is_open()
            || self.lock_screen.is_locked()
        {
            return self.win_tooltip.clear();
        }
        if let Some((wid, btn_kind, btn_rect)) = self.wm.tooltip_window_btn_at(mx, my) {
            let id = 0x5700_0000u32 ^ ((wid as u32) << 4) ^ (btn_kind as u32);
            let label = match btn_kind {
                0 => crate::i18n::tr("win.tip.minimize", "Minimize"),
                _ => crate::i18n::tr("win.tip.close", "Close"),
            };
            return self.win_tooltip.set_hover(
                id,
                crate::ui::bridge::to_ui_rect(btn_rect),
                &label,
                None,
                tick.saturating_mul(10),
            );
        }
        self.win_tooltip.clear()
    }

    /// Handles mouse events across Start Menu / Dock Preview (`L4`), Panels (`L3`), Windows (`L2`), and Desktop (`L1`).
    pub fn handle_mouse(&mut self, mouse: MouseState, tick: u64) -> bool {
        let just_pressed = mouse.left && !self.prev_left_btn;
        let just_released = !mouse.left && self.prev_left_btn;
        let just_right_pressed = mouse.right && !self.prev_right_btn;
        self.prev_left_btn = mouse.left;
        self.prev_right_btn = mouse.right;

        let wa = self.panel.work_area(self.screen_w, self.screen_h);

        // 0a. Full-Screen Lock / Sign-In Screen (`Layer 6`) intercepts all mouse input when active.
        if self.lock_screen.is_locked() {
            let (dirty, ev) = self.lock_screen.handle_mouse(
                mouse.x,
                mouse.y,
                just_pressed,
                mouse.left,
                just_released,
                self.screen_w,
                self.screen_h,
            );
            self.handle_lock_screen_event(ev);
            return dirty;
        }

        // 0b. Modal Dialog (`Layer 5`) intercepts all mouse input when active.
        if self.dialog.is_open() {
            let (dirty, res) = self.dialog.handle_mouse(
                mouse.x,
                mouse.y,
                just_pressed,
                mouse.left,
                just_released,
                mouse.scroll_y as i32,
                self.screen_w,
                self.screen_h,
            );
            if let Some(r) = res {
                self.handle_dialog_result(r);
            }
            return dirty;
        }

        // 0b2. Interactive Screenshot / Video Region Selection overlay (`Layer 5`).
        if self.screenshot_region_mode {
            if just_right_pressed {
                self.screenshot_region_mode = false;
                self.screenshot_drag = None;
                self.set_capture_hide_self(false);
                let _ = crate::video::finish_region_selection(None);
                return true;
            }
            if just_pressed {
                self.screenshot_drag = Some((mouse.x, mouse.y, mouse.x, mouse.y));
                return true;
            }
            if let Some((sx, sy, _, _)) = self.screenshot_drag {
                if just_released || !mouse.left {
                    let x0 = sx.min(mouse.x).clamp(0, self.screen_w);
                    let y0 = sy.min(mouse.y).clamp(0, self.screen_h);
                    let x1 = sx.max(mouse.x).clamp(0, self.screen_w);
                    let y1 = sy.max(mouse.y).clamp(0, self.screen_h);
                    self.screenshot_region_mode = false;
                    self.screenshot_drag = None;
                    self.set_capture_hide_self(false);
                    if x1 - x0 >= 8 && y1 - y0 >= 8 {
                        let sel = Rect::new(x0, y0, x1 - x0, y1 - y0);
                        let follow = crate::video::finish_region_selection(Some(sel));
                        if follow != crate::video::CaptureRequest::None {
                            crate::video::queue_request(follow);
                        } else if let Some(acts) = self.wm.focus_window_by_app_id("artan.capture", wa) {
                            self.process_actions(acts);
                        }
                    } else {
                        let _ = crate::video::finish_region_selection(None);
                    }
                    return true;
                }
                self.screenshot_drag = Some((sx, sy, mouse.x, mouse.y));
                return true;
            }
            return false;
        }

        // 0c. Right-click Context Menu (`Layer 4`) when open.
        if self.context_menu.is_open() {
            self.layer1_capture = false;
            if just_pressed {
                match self.context_menu.handle_click(mouse.x, mouse.y, tick) {
                    ContextMenuClick::Command(cmd) => {
                        self.run_context_command(cmd);
                        return true;
                    }
                    ContextMenuClick::ConsumedInside => return false,
                    ContextMenuClick::Outside => return true,
                }
            }
            if just_right_pressed {
                let _ = self.context_menu.close(tick);
            } else {
                return self.context_menu.on_mouse_move(mouse.x, mouse.y, tick);
            }
        }

        // 0. Modal `Alt+Tab` Task Switcher (`Layer 5`) gets top mouse priority when open.
        if self.task_switcher.is_open() {
            if just_pressed {
                match self
                    .task_switcher
                    .handle_click(mouse.x, mouse.y, self.screen_w, self.screen_h, tick)
                {
                    SwitcherClick::SelectWindow(wid) => {
                        let entries = self.wm.taskbar_entries();
                        let pills =
                            self.panel.all_pill_rects(self.screen_w, self.screen_h, &entries);
                        self.wm.sync_pill_rects(&pills);
                        let actions = self.wm.focus_window(wid, wa);
                        self.process_actions(actions);
                        return true;
                    }
                    SwitcherClick::ConsumedInside => return false,
                    SwitcherClick::ClickedOutside => return true,
                }
            }
            if just_right_pressed {
                return self.task_switcher.cancel(tick);
            }
            return self
                .task_switcher
                .on_mouse_move(mouse.x, mouse.y, self.screen_w, self.screen_h);
        }

        // 0d. Phase 17A Cross-App Drag-and-Drop tracking (`SYS_DND_BEGIN` -> drop onto target window or Desktop).
        if crate::ui::ipc::dnd_is_active() {
            self.layer1_capture = false;
            self.wm.clear_client_capture();
            if just_right_pressed {
                let _ = crate::ui::ipc::dnd_cancel();
                return true;
            }
            if just_released || !mouse.left {
                let is_shortcut_drag = crate::ui::ipc::dnd_active_mime()
                    == Some(artan_shared::clipboard_mime::APP_SHORTCUT);
                let over_panel = crate::ui::shell_svc::is_panel_shell_ready()
                    && crate::ui::shell_svc::panel_contains_point(mouse.x, mouse.y);

                if is_shortcut_drag {
                    if !over_panel && wa.contains(mouse.x, mouse.y) {
                        if let Some(desk_h) = crate::ui::shell_svc::desktop_handle() {
                            let lx = (mouse.x - wa.x).max(0);
                            let ly = (mouse.y - wa.y).max(0);
                            let _ = crate::ui::ipc::dnd_deliver_drop(desk_h, lx, ly);
                        } else {
                            let _ = crate::ui::ipc::dnd_cancel();
                        }
                    } else {
                        let _ = crate::ui::ipc::dnd_cancel();
                    }
                } else if let Some((target_wid, handle, lx, ly)) =
                    self.wm.remote_drop_target_at(mouse.x, mouse.y)
                {
                    if crate::ui::ipc::dnd_deliver_drop(handle, lx, ly) {
                        let actions = self.wm.focus_window(target_wid, wa);
                        self.process_actions(actions);
                    }
                } else if !over_panel && wa.contains(mouse.x, mouse.y) {
                    if let Some(desk_h) = crate::ui::shell_svc::desktop_handle() {
                        let lx = (mouse.x - wa.x).max(0);
                        let ly = (mouse.y - wa.y).max(0);
                        let _ = crate::ui::ipc::dnd_deliver_drop(desk_h, lx, ly);
                    } else {
                        let _ = crate::ui::ipc::dnd_cancel();
                    }
                } else {
                    let _ = crate::ui::ipc::dnd_cancel();
                }
                return true;
            }
            // Keep redrawing the floating DnD ghost pill following the pointer!
            return true;
        }

        // 0e. Maximize-Hover Snap Layouts Flyout (`Layer 4`) click handling when open.
        let mut snap_flyout_closed_dirty = false;
        if self.snap_flyout.is_open() {
            if just_pressed {
                match self.snap_flyout.handle_click(mouse.x, mouse.y, tick) {
                    SnapFlyoutClick::SelectZone { window_id, zone } => {
                        let mut actions = self.wm.focus_window(window_id, wa);
                        actions.extend(self.wm.snap_window(window_id, zone, wa));
                        self.process_actions(actions);
                        return true;
                    }
                    SnapFlyoutClick::ConsumedInside => return true,
                    SnapFlyoutClick::Outside => {
                        snap_flyout_closed_dirty = true;
                    }
                }
            } else if just_right_pressed {
                if self.snap_flyout.dismiss(tick) {
                    snap_flyout_closed_dirty = true;
                }
            }
        }

        // 1. Ongoing window move/resize drag.
        if self.wm.is_dragging() {
            let _ = self.dock_preview.dismiss(tick);
            let _ = self.snap_flyout.dismiss(tick);
            let (dirty, _, actions) =
                self.wm
                    .handle_mouse(mouse, just_pressed, just_right_pressed, wa, tick);
            self.process_actions(actions);
            if dirty || !self.wm.is_dragging() {
                crate::ui::shell_svc::set_visible_window_rects(self.wm.visible_window_rects());
            }
            return dirty;
        }

        // 1b. Stage B Ring 3 Panel/Dock/Launcher/Popups (`artan.shell`, Layers 3 & 4)!
        //     Also suppresses legacy Ring 0 panel input when `artan.shell` is intentionally Stopped,
        //     and bypasses panel hit-testing during edge-to-edge F11 Fullscreen (unless modal overlay open).
        if crate::ui::shell_svc::is_panel_managed_by_ring3()
            && (!self.wm.has_focused_fullscreen()
                || crate::ui::shell_svc::has_panel_modal_overlay())
        {
            let panel_ready = crate::ui::shell_svc::is_panel_shell_ready();
            let modal_open = panel_ready && crate::ui::shell_svc::has_panel_modal_overlay();

            // Live Dockbar Window Thumbnail Preview (`Layer 4`) click & hover over card/close `[x]`
            if !modal_open {
                if just_pressed {
                    match self.dock_preview.handle_click(
                        mouse.x,
                        mouse.y,
                        self.panel.mode(),
                        self.screen_w,
                        self.screen_h,
                        tick,
                    ) {
                        DockPreviewClick::FocusWindow(wid) => {
                            self.ring3_dock_hover = None;
                            let actions = self.wm.focus_window(wid, wa);
                            self.process_actions(actions);
                            self.publish_panel_state(true);
                            return true;
                        }
                        DockPreviewClick::CloseWindow(wid) => {
                            self.ring3_dock_hover = None;
                            let actions = self.wm.close_window(wid, wa);
                            self.process_actions(actions);
                            self.publish_panel_state(true);
                            return true;
                        }
                        DockPreviewClick::Outside => {}
                    }
                }
                if self.dock_preview.contains_point(
                    mouse.x,
                    mouse.y,
                    self.panel.mode(),
                    self.screen_w,
                    self.screen_h,
                    tick,
                ) {
                    self.ring3_dock_hover = None;
                    let _ = self.wm.clear_hover();
                    let _ = self.surface.clear_hover();
                    crate::ui::shell_svc::clear_hover();
                    crate::ui::shell_svc::clear_panel_hover();
                    return self.dock_preview.on_mouse_move(
                        mouse.x,
                        mouse.y,
                        None,
                        self.panel.mode(),
                        self.screen_w,
                        self.screen_h,
                        tick,
                    );
                }
            } else {
                self.ring3_dock_hover = None;
                let _ = self.dock_preview.dismiss(tick);
            }

            if panel_ready {
                let captured = crate::ui::shell_svc::is_panel_pointer_captured();
                let in_panel = crate::ui::shell_svc::panel_contains_point(mouse.x, mouse.y);
                if captured || in_panel {
                    let tip_cleared = self.win_tooltip.clear();
                    let _ = self.wm.clear_hover();
                    let _ = self.surface.clear_hover();
                    crate::ui::shell_svc::clear_hover();
                    crate::ui::shell_svc::forward_panel_mouse(
                        mouse,
                        just_pressed,
                        just_right_pressed,
                        just_released,
                    );
                    let mut p_dirty = tip_cleared;
                    if just_pressed || just_right_pressed || captured || modal_open {
                        self.ring3_dock_hover = None;
                        if self.dock_preview.dismiss(tick) {
                            p_dirty = true;
                        }
                    } else {
                        let hov_ref = self
                            .ring3_dock_hover
                            .as_ref()
                            .map(|(ids, r)| (ids.as_slice(), *r));
                        if self.dock_preview.on_mouse_move(
                            mouse.x,
                            mouse.y,
                            hov_ref,
                            self.panel.mode(),
                            self.screen_w,
                            self.screen_h,
                            tick,
                        ) {
                            p_dirty = true;
                        }
                    }
                    return p_dirty;
                }
                if modal_open {
                    let tip_cleared = self.win_tooltip.clear();
                    if just_pressed || just_right_pressed {
                        crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::DISMISS_OVERLAYS);
                        return tip_cleared;
                    }
                    crate::ui::shell_svc::clear_panel_hover();
                    return tip_cleared;
                }
                crate::ui::shell_svc::clear_panel_hover();
            }

            self.ring3_dock_hover = None;
            let preview_dirty = self.dock_preview.on_mouse_move(
                mouse.x,
                mouse.y,
                None,
                self.panel.mode(),
                self.screen_w,
                self.screen_h,
                tick,
            );

            // Skip Ring 0 panel/popup hit-testing -> go straight to Layer 2 (Windows) & Layer 1 (`desktop.artapp`)!
            if self.layer1_capture {
                if !mouse.left {
                    self.layer1_capture = false;
                }
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::forward_mouse(
                        mouse,
                        just_pressed,
                        just_right_pressed,
                        just_released,
                        wa,
                    );
                    return preview_dirty;
                }
            }

            let hovered_max = if self.snap_flyout.contains_point(mouse.x, mouse.y) {
                None
            } else {
                self.wm.max_button_at(mouse.x, mouse.y)
            };
            let snap_dirty = self.snap_flyout.on_mouse_move(
                mouse.x,
                mouse.y,
                hovered_max,
                wa,
                self.screen_w,
                self.screen_h,
                tick,
            );
            if self.snap_flyout.is_open() && just_pressed {
                let _ = self.win_tooltip.clear();
                match self.snap_flyout.handle_click(mouse.x, mouse.y, tick) {
                    SnapFlyoutClick::SelectZone { window_id, zone } => {
                        let mut actions = self.wm.focus_window(window_id, wa);
                        actions.extend(self.wm.snap_window(window_id, zone, wa));
                        self.process_actions(actions);
                        self.publish_panel_state(true);
                        return true;
                    }
                    SnapFlyoutClick::ConsumedInside => return true,
                    SnapFlyoutClick::Outside => {}
                }
            }
            if self.snap_flyout.contains_point(mouse.x, mouse.y) {
                let tip_dirty = self.win_tooltip.clear();
                let _ = self.wm.clear_hover();
                crate::ui::shell_svc::clear_hover();
                return snap_dirty || preview_dirty || tip_dirty;
            }

            let tip_dirty = self.update_window_btn_tooltip(
                mouse.x,
                mouse.y,
                tick,
                !just_pressed && !just_right_pressed && !mouse.left,
            );

            let (win_dirty, hit_window, actions) =
                self.wm
                    .handle_mouse(mouse, just_pressed, just_right_pressed, wa, tick);
            if hit_window {
                let cleared_surf = self.surface.clear_hover();
                crate::ui::shell_svc::clear_hover();
                let had_acts = !actions.is_empty();
                self.process_actions(actions);
                if just_pressed || had_acts {
                    self.publish_panel_state(true);
                }
                if let Some((ctx_wid, cx, cy)) = self.wm.take_title_context_menu() {
                    let _ = self.win_tooltip.clear();
                    self.open_window_context_menu(ctx_wid, cx, cy);
                    return true;
                }
                return win_dirty || snap_dirty || cleared_surf || preview_dirty || tip_dirty;
            }

            let mut desktop_dirty = snap_dirty || preview_dirty || tip_dirty;
            if just_pressed || just_right_pressed {
                if self.focus_desktop() {
                    desktop_dirty = true;
                    self.publish_panel_state(true);
                }
            }
            if crate::ui::shell_svc::is_desktop_shell_active() {
                if just_pressed {
                    self.layer1_capture = true;
                }
                crate::ui::shell_svc::forward_mouse(
                    mouse,
                    just_pressed,
                    just_right_pressed,
                    just_released,
                    wa,
                );
                return desktop_dirty;
            }
            if just_right_pressed {
                self.open_desktop_context_menu(mouse.x, mouse.y, false, false, false);
                return true;
            }
            return desktop_dirty;
        }

        // 2. Ongoing desktop pointer capture (future marquee drag).
        if self.surface.is_pointer_captured() {
            let _ = self.dock_preview.dismiss(tick);
            let (dirty, actions) = self.surface.onMouse(mouse, just_pressed, just_right_pressed);
            self.process_actions(actions);
            return dirty;
        }

        // 2a. Ongoing Dockbar icon press / horizontal drag-to-reorder!
        let entries = self.wm.taskbar_entries();
        if self.panel.has_dock_drag() {
            if just_right_pressed {
                let _ = self.panel.cancel_dock_drag();
                return true;
            }
            match self.panel.update_dock_drag(
                mouse.x,
                mouse.left,
                self.screen_w,
                self.screen_h,
                &entries,
            ) {
                DockDragUpdate::InProgress { dirty, started_drag } => {
                    let mut d = dirty;
                    if started_drag && self.dock_preview.dismiss(tick) {
                        d = true;
                    }
                    return d;
                }
                DockDragUpdate::Click(hit) => {
                    let _ = self.dock_preview.dismiss(tick);
                    let pills = self.panel.all_pill_rects(self.screen_w, self.screen_h, &entries);
                    self.wm.sync_pill_rects(&pills);
                    match hit {
                        PanelHit::QuickLaunch(kind) => {
                            self.spawn_builtin(kind);
                        }
                        PanelHit::WindowPill(wid) => {
                            let actions = self.wm.toggle_taskbar_pill(wid, wa);
                            self.process_actions(actions);
                        }
                        _ => {}
                    }
                    return true;
                }
                DockDragUpdate::Dropped { pinned_changed } => {
                    if pinned_changed {
                        self.config.dock_order = self.panel.pinned_order().to_vec();
                        let _ = self.config.save();
                    }
                    let pills = self.panel.all_pill_rects(self.screen_w, self.screen_h, &entries);
                    self.wm.sync_pill_rects(&pills);
                    return true;
                }
            }
        }

        // 2b. Track Dockbar Hover Preview (`Layer 4`) on pointer movement & clicks when Start Menu is closed.
        let mut preview_dirty = false;
        if just_pressed {
            match self.dock_preview.handle_click(
                mouse.x,
                mouse.y,
                self.panel.mode(),
                self.screen_w,
                self.screen_h,
                tick,
            ) {
                DockPreviewClick::FocusWindow(wid) => {
                    let pills = self
                        .panel
                        .all_pill_rects(self.screen_w, self.screen_h, &entries);
                    self.wm.sync_pill_rects(&pills);
                    let actions = self.wm.focus_window(wid, wa);
                    self.process_actions(actions);
                    return true;
                }
                DockPreviewClick::CloseWindow(wid) => {
                    let actions = self.wm.close_window(wid, wa);
                    self.process_actions(actions);
                    return true;
                }
                DockPreviewClick::Outside => {}
            }
        } else if !self.start_menu.is_open() {
            let hovered_pill =
                self.panel
                    .pill_at(mouse.x, mouse.y, self.screen_w, self.screen_h, &entries);
            let single_buf;
            let hov_slice = match hovered_pill {
                Some((wid, pr)) => {
                    single_buf = [wid];
                    Some((single_buf.as_slice(), pr))
                }
                None => None,
            };
            if self.dock_preview.on_mouse_move(
                mouse.x,
                mouse.y,
                hov_slice,
                self.panel.mode(),
                self.screen_w,
                self.screen_h,
                tick,
            ) {
                preview_dirty = true;
            }
        }

        // 3. Check Notification Center & Start Menu (`Layer 4`) scroll wheel, Full-Screen exclusive capture, and `ARTAN OS` Brand Button!
        if self.notifications.is_open() && mouse.scroll_y != 0 {
            return self.notifications.handle_scroll(mouse.scroll_y);
        }
        if self.start_menu.is_open() && mouse.scroll_y != 0 {
            let scrolled = self.start_menu.handle_scroll(
                mouse.scroll_y,
                self.panel.mode(),
                self.panel.floating(),
                self.screen_w,
                self.screen_h,
            );
            let hovered = self.start_menu.on_mouse_move(
                mouse.x,
                mouse.y,
                self.panel.mode(),
                self.panel.floating(),
                self.screen_w,
                self.screen_h,
                tick,
            );
            return scrolled || hovered;
        }

        let mut menu_closed_dirty = preview_dirty || snap_flyout_closed_dirty;
        if just_pressed {
            // When Full-Screen Start Menu is open, it sits above all panels (`Layer 4` > `Layer 3`)
            // and exclusively handles clicks across the whole viewport!
            if self.start_menu.is_open() && self.start_menu.is_fullscreen() {
                match self.start_menu.handle_click(
                    mouse.x,
                    mouse.y,
                    self.panel.mode(),
                    self.panel.floating(),
                    self.screen_w,
                    self.screen_h,
                    &self.theme,
                ) {
                    StartMenuClick::Action { action, close_menu } => {
                        if close_menu {
                            self.start_menu.close(tick);
                        }
                        self.process_actions(vec![action]);
                        return true;
                    }
                    StartMenuClick::ConsumedInside => {
                        return true;
                    }
                    StartMenuClick::ClickedOutside => {
                        self.start_menu.close(tick);
                        return true;
                    }
                }
            }

            let pills = self
                .panel
                .all_pill_rects(self.screen_w, self.screen_h, &entries);
            self.wm.sync_pill_rects(&pills);

            let phit = self
                .panel
                .hit_test(mouse.x, mouse.y, self.screen_w, self.screen_h, &entries);

            if phit == PanelHit::BrandButton {
                let _ = self.dock_preview.dismiss(tick);
                let _ = self.calendar_popup.close(tick);
                let _ = self.quick_settings.close(tick);
                let _ = self.notifications.close(tick);
                self.start_menu.toggle(tick);
                return true;
            }
            if let PanelHit::Workspace(ws) = phit {
                self.switch_workspace(ws);
                return true;
            }
            if phit == PanelHit::Clock {
                let _ = self.dock_preview.dismiss(tick);
                self.start_menu.close(tick);
                let _ = self.quick_settings.close(tick);
                let _ = self.notifications.close(tick);
                self.calendar_popup.toggle(tick);
                return true;
            }
            if phit == PanelHit::QuickTray {
                let _ = self.dock_preview.dismiss(tick);
                self.start_menu.close(tick);
                let _ = self.calendar_popup.close(tick);
                let _ = self.notifications.close(tick);
                self.quick_settings.toggle(tick);
                return true;
            }
            if phit == PanelHit::NotificationBell {
                let _ = self.dock_preview.dismiss(tick);
                self.start_menu.close(tick);
                let _ = self.calendar_popup.close(tick);
                let _ = self.quick_settings.close(tick);
                self.notifications.toggle(tick);
                return true;
            }
            if phit == PanelHit::StopRecording {
                crate::video::queue_request(crate::video::CaptureRequest::StopRecording);
                return true;
            }

            if self.notifications.is_open() || self.notifications.has_visible_toasts() {
                match self.notifications.handle_click(
                    mouse.x,
                    mouse.y,
                    self.panel.mode(),
                    self.panel.floating(),
                    self.screen_w,
                    self.screen_h,
                    tick,
                ) {
                    NotifyClick::Consumed => return true,
                    NotifyClick::Outside => {
                        if !self.notifications.is_open() {
                            menu_closed_dirty = true;
                        }
                    }
                }
            }

            if self.calendar_popup.is_open() {
                match self.calendar_popup.handle_click(
                    mouse.x,
                    mouse.y,
                    self.panel.mode(),
                    self.panel.floating(),
                    self.screen_w,
                    self.screen_h,
                    tick,
                ) {
                    CalendarClick::Consumed => return true,
                    CalendarClick::Outside => menu_closed_dirty = true,
                }
            }

            if self.quick_settings.is_open() {
                let tray_anchor = self.panel.tray_rect(self.screen_w, self.screen_h);
                match self.quick_settings.handle_mouse(
                    mouse.x,
                    mouse.y,
                    true,
                    mouse.left,
                    self.panel.mode(),
                    self.panel.floating(),
                    tray_anchor,
                    self.screen_w,
                    self.screen_h,
                    &self.theme,
                    tick,
                ) {
                    QuickSettingsClick::Consumed => return true,
                    QuickSettingsClick::Action {
                        action,
                        close_popup,
                    } => {
                        if close_popup {
                            let _ = self.quick_settings.close(tick);
                        }
                        self.process_actions(vec![action]);
                        return true;
                    }
                    QuickSettingsClick::Outside => menu_closed_dirty = true,
                }
            }

            if self.start_menu.is_open() {
                match self.start_menu.handle_click(
                    mouse.x,
                    mouse.y,
                    self.panel.mode(),
                    self.panel.floating(),
                    self.screen_w,
                    self.screen_h,
                    &self.theme,
                ) {
                    StartMenuClick::Action { action, close_menu } => {
                        if close_menu {
                            self.start_menu.close(tick);
                        }
                        self.process_actions(vec![action]);
                        return true;
                    }
                    StartMenuClick::ConsumedInside => {
                        return true;
                    }
                    StartMenuClick::ClickedOutside => {
                        self.start_menu.close(tick);
                        menu_closed_dirty = true;
                    }
                }
            }

            match phit {
                PanelHit::Outside
                | PanelHit::BrandButton
                | PanelHit::Workspace(_)
                | PanelHit::Clock
                | PanelHit::QuickTray
                | PanelHit::NotificationBell
                | PanelHit::StopRecording => {}
                PanelHit::PanelBackground => {
                    let _ = self.dock_preview.dismiss(tick);
                    return menu_closed_dirty;
                }
                PanelHit::QuickLaunch(_) | PanelHit::WindowPill(_) => {
                    let _ = self.dock_preview.dismiss(tick);
                    let _ = self.panel.begin_dock_drag(
                        phit,
                        mouse.x,
                        self.screen_w,
                        self.screen_h,
                        &entries,
                    );
                    return true;
                }
                PanelHit::CyclePanelMode => {
                    let _ = self.dock_preview.dismiss(tick);
                    let next = self.panel.mode().cycle_next();
                    self.set_panel_mode(next);
                    return true;
                }
            }
        } else if (mouse.left || just_released) && self.start_menu.is_pointer_dragging() {
            return self.start_menu.handle_pointer_drag(
                mouse.x,
                mouse.y,
                mouse.left,
                just_released,
                self.panel.mode(),
                self.panel.floating(),
                self.screen_w,
                self.screen_h,
            );
        } else if mouse.left && self.quick_settings.is_open() {
            // Allow live slider dragging inside Quick Settings popup!
            let tray_anchor = self.panel.tray_rect(self.screen_w, self.screen_h);
            let _ = self.quick_settings.handle_mouse(
                mouse.x,
                mouse.y,
                false,
                true,
                self.panel.mode(),
                self.panel.floating(),
                tray_anchor,
                self.screen_w,
                self.screen_h,
                &self.theme,
                tick,
            );
            return true;
        } else if just_right_pressed {
            if self.dock_preview.dismiss(tick) {
                menu_closed_dirty = true;
            }
            if self.start_menu.is_open() {
                self.start_menu.close(tick);
                menu_closed_dirty = true;
            }
            if self.calendar_popup.close(tick)
                || self.quick_settings.close(tick)
                || self.notifications.close(tick)
            {
                menu_closed_dirty = true;
            }
        } else if !mouse.left {
            // Pure mouse-move hover dispatch in strict z-order (`Layer 4 Popups -> Layer 3 Panels -> Layer 2 Windows -> Layer 1 Desktop`).
            let mut hover_dirty = menu_closed_dirty;
            let pmode = self.panel.mode();
            let pfloat = self.panel.floating();

            // 3a. Layer 4 popups intercept hover when pointer is inside their bounds.
            let mut popup_consumed_hover = false;
            if self.start_menu.is_open() {
                if self.start_menu.on_mouse_move(
                    mouse.x,
                    mouse.y,
                    pmode,
                    pfloat,
                    self.screen_w,
                    self.screen_h,
                    tick,
                ) {
                    hover_dirty = true;
                }
                if self
                    .start_menu
                    .bounds(pmode, pfloat, self.screen_w, self.screen_h)
                    .contains(mouse.x, mouse.y)
                {
                    popup_consumed_hover = true;
                }
            }
            if !popup_consumed_hover && self.calendar_popup.is_open() {
                if self.calendar_popup.on_mouse_move(
                    mouse.x,
                    mouse.y,
                    pmode,
                    pfloat,
                    self.screen_w,
                    self.screen_h,
                    tick,
                ) {
                    hover_dirty = true;
                }
                if self
                    .calendar_popup
                    .contains(mouse.x, mouse.y, pmode, pfloat, self.screen_w, self.screen_h)
                {
                    popup_consumed_hover = true;
                }
            }
            if !popup_consumed_hover && self.quick_settings.is_open() {
                let tray_anchor = self.panel.tray_rect(self.screen_w, self.screen_h);
                if self.quick_settings.on_mouse_move(
                    mouse.x,
                    mouse.y,
                    pmode,
                    pfloat,
                    tray_anchor,
                    self.screen_w,
                    self.screen_h,
                    tick,
                ) {
                    hover_dirty = true;
                }
                if self.quick_settings.contains(
                    mouse.x,
                    mouse.y,
                    pmode,
                    pfloat,
                    tray_anchor,
                    self.screen_w,
                    self.screen_h,
                ) {
                    popup_consumed_hover = true;
                }
            }
            if !popup_consumed_hover
                && (self.notifications.is_open() || self.notifications.has_visible_toasts())
            {
                if self.notifications.on_mouse_move(
                    mouse.x,
                    mouse.y,
                    pmode,
                    pfloat,
                    self.screen_w,
                    self.screen_h,
                    tick,
                ) {
                    hover_dirty = true;
                }
                if self.notifications.contains_point(
                    mouse.x,
                    mouse.y,
                    pmode,
                    pfloat,
                    self.screen_w,
                    self.screen_h,
                ) {
                    popup_consumed_hover = true;
                }
            }
            if popup_consumed_hover {
                let _ = self.snap_flyout.dismiss(tick);
                if self.panel.clear_hover(tick) {
                    hover_dirty = true;
                }
                if self.wm.clear_hover() {
                    hover_dirty = true;
                }
                if self.surface.clear_hover() {
                    hover_dirty = true;
                }
                crate::ui::shell_svc::clear_hover();
                return hover_dirty;
            }

            // 3b. Layer 3 panels (`Artan`, Workspaces `1..4`, Clock, Quick Tray, Mode pill, Pinned icons, Window pills).
            let phit = self.panel.hit_test(mouse.x, mouse.y, self.screen_w, self.screen_h, &entries);
            if matches!(phit, PanelHit::Workspace(_)) && mouse.scroll_y != 0 {
                let cur = self.wm.active_workspace() as i32;
                let next = (cur + if mouse.scroll_y > 0 { 1 } else { -1 }).clamp(0, 3) as u8;
                if next != self.wm.active_workspace() {
                    self.switch_workspace(next);
                    return true;
                }
            }
            if self.panel.set_hover(phit, tick) {
                hover_dirty = true;
            }
            if phit != PanelHit::Outside {
                if self.win_tooltip.clear() {
                    hover_dirty = true;
                }
                if self.snap_flyout.on_mouse_move(
                    mouse.x,
                    mouse.y,
                    None,
                    wa,
                    self.screen_w,
                    self.screen_h,
                    tick,
                ) {
                    hover_dirty = true;
                }
                if self.wm.clear_hover() {
                    hover_dirty = true;
                }
                if self.surface.clear_hover() {
                    hover_dirty = true;
                }
                crate::ui::shell_svc::clear_hover();
                return hover_dirty;
            }

            // 3c. Maximize-Hover Snap Layouts Flyout tracking (`Layer 4`).
            let hovered_max = if self.snap_flyout.contains_point(mouse.x, mouse.y) {
                None
            } else {
                self.wm.max_button_at(mouse.x, mouse.y)
            };
            if self.snap_flyout.on_mouse_move(
                mouse.x,
                mouse.y,
                hovered_max,
                wa,
                self.screen_w,
                self.screen_h,
                tick,
            ) {
                hover_dirty = true;
            }
            if self.snap_flyout.contains_point(mouse.x, mouse.y) {
                if self.win_tooltip.clear() {
                    hover_dirty = true;
                }
                if self.wm.clear_hover() {
                    hover_dirty = true;
                }
                if self.surface.clear_hover() {
                    hover_dirty = true;
                }
                crate::ui::shell_svc::clear_hover();
                return hover_dirty;
            }
            menu_closed_dirty = hover_dirty;
        }

        // 1. If a Layer 1 Ring 3 Desktop Shell drag (marquee or multi-icon drag) is captured,
        //    keep routing pointer updates until mouse release so crossing a panel never sticks the drag.
        if self.layer1_capture {
            if !mouse.left {
                self.layer1_capture = false;
            }
            if crate::ui::shell_svc::is_desktop_shell_active() {
                crate::ui::shell_svc::forward_mouse(
                    mouse,
                    just_pressed,
                    just_right_pressed,
                    just_released,
                    wa,
                );
                return false;
            }
        }

        // 4. Hit-test visible windows (`Layer 2`).
        let tip_dirty = self.update_window_btn_tooltip(
            mouse.x,
            mouse.y,
            tick,
            !just_pressed && !just_right_pressed && !mouse.left,
        );
        let (win_dirty, hit_window, actions) =
            self.wm
                .handle_mouse(mouse, just_pressed, just_right_pressed, wa, tick);
        if hit_window {
            let cleared_surf = self.surface.clear_hover();
            crate::ui::shell_svc::clear_hover();
            self.process_actions(actions);
            if let Some((ctx_wid, cx, cy)) = self.wm.take_title_context_menu() {
                let _ = self.win_tooltip.clear();
                self.open_window_context_menu(ctx_wid, cx, cy);
                return true;
            }
            return win_dirty || menu_closed_dirty || cleared_surf || tip_dirty;
        }

        // 5. Missed Panels and Windows -> event landed on `Layer 1` Desktop Workspace!
        let mut desktop_dirty = menu_closed_dirty || tip_dirty;
        if just_pressed || just_right_pressed {
            if self.focus_desktop() {
                desktop_dirty = true;
            }
        }
        if crate::ui::shell_svc::is_desktop_shell_active() {
            if just_pressed {
                self.layer1_capture = true;
            }
            crate::ui::shell_svc::forward_mouse(
                mouse,
                just_pressed,
                just_right_pressed,
                just_released,
                wa,
            );
            return desktop_dirty;
        }
        if just_right_pressed {
            self.open_desktop_context_menu(mouse.x, mouse.y, false, false, false);
            return true;
        }
        desktop_dirty
    }

    fn current_desktop_icon_size(&self) -> u8 {
        let home = security::active_user().home_dir;
        let path = alloc::format!("{}/Data/desktop_icon_size.cfg", home);
        if let Ok(bytes) = crate::fs::read_file(&path) {
            if let Ok(txt) = core::str::from_utf8(&bytes) {
                let low = txt.trim().to_ascii_lowercase();
                if low.contains("small") || low == "0" {
                    return 0;
                }
                if low.contains("large") || low == "2" {
                    return 2;
                }
            }
        }
        1
    }

    fn open_desktop_context_menu(
        &mut self,
        mx: i32,
        my: i32,
        on_shortcut: bool,
        can_edit: bool,
        can_open_with: bool,
    ) {
        let (clip_text, clip_mime, _) = crate::ui::ipc::clipboard_get();
        let has_file_clip = !clip_text.trim().is_empty()
            && (clip_mime == artan_shared::clipboard_mime::FILE_PATHS
                || clip_mime == artan_shared::clipboard_mime::FILE_CUT);
        let mut items = Vec::new();
        let has_sel = on_shortcut || self.surface.has_selection();
        if has_sel {
            items.push(ContextMenuItem::action(
                IconId::ExternalOpen,
                crate::i18n::tr("desktop.ctx.open_selected", "Open"),
                ContextMenuCommand::OpenSelectedShortcuts,
            ));
            if can_open_with {
                items.push(ContextMenuItem::action(
                    IconId::ExternalOpen,
                    crate::i18n::tr("dialog.open_with.title", "Open With"),
                    ContextMenuCommand::DesktopOpenWithSelected,
                ));
            }
            if can_edit {
                items.push(ContextMenuItem::action(
                    IconId::Edit,
                    crate::i18n::tr("common.edit", "Edit"),
                    ContextMenuCommand::DesktopEditSelected,
                ));
            }
            items.push(ContextMenuItem::action(
                IconId::ShieldAdmin,
                crate::i18n::tr("desktop.ctx.run_admin", "Run as Administrator"),
                ContextMenuCommand::RunSelectedAsAdmin,
            ));
            items.push(ContextMenuItem::Separator);
            items.push(
                ContextMenuItem::action(
                    IconId::Cut,
                    crate::i18n::tr("common.cut", "Cut"),
                    ContextMenuCommand::DesktopCutSelected,
                )
                .with_disabled(!has_sel),
            );
            items.push(
                ContextMenuItem::action(
                    IconId::Copy,
                    crate::i18n::tr("common.copy", "Copy"),
                    ContextMenuCommand::DesktopCopySelected,
                )
                .with_disabled(!has_sel),
            );
            items.push(
                ContextMenuItem::action(
                    IconId::Paste,
                    crate::i18n::tr("common.paste", "Paste"),
                    ContextMenuCommand::DesktopPaste,
                )
                .with_disabled(!has_file_clip),
            );
            items.push(ContextMenuItem::Separator);
            items.push(ContextMenuItem::action(
                IconId::Edit,
                crate::i18n::tr("common.rename", "Rename"),
                ContextMenuCommand::DesktopRenameSelected,
            ));
            items.push(ContextMenuItem::action(
                IconId::Trash,
                crate::i18n::tr("common.delete", "Delete"),
                ContextMenuCommand::DesktopDeleteSelected,
            ));
            items.push(ContextMenuItem::Separator);
            items.push(ContextMenuItem::action(
                IconId::Info,
                crate::i18n::tr("common.properties", "Properties"),
                ContextMenuCommand::DesktopPropertiesSelected,
            ));
        } else {
            let icon_sz = self.current_desktop_icon_size();
            let is_light = self.theme.is_light();
            let pmode = self.panel.mode();

            items.push(ContextMenuItem::action(
                IconId::FolderPlus,
                crate::i18n::tr("desktop.ctx.new_folder", "New Folder"),
                ContextMenuCommand::NewDesktopFolder,
            ));
            items.push(ContextMenuItem::action(
                IconId::FilePlus,
                crate::i18n::tr("desktop.ctx.new_text_file", "New Text File"),
                ContextMenuCommand::NewDesktopTextFile,
            ));
            items.push(ContextMenuItem::action(
                IconId::Refresh,
                crate::i18n::tr("common.refresh", "Refresh"),
                ContextMenuCommand::DesktopRefresh,
            ));
            items.push(ContextMenuItem::Separator);
            items.push(
                ContextMenuItem::action(
                    IconId::Paste,
                    crate::i18n::tr("desktop.ctx.paste", "Paste"),
                    ContextMenuCommand::DesktopPaste,
                )
                .with_disabled(!has_file_clip),
            );
            items.push(ContextMenuItem::Separator);
            items.push(ContextMenuItem::Submenu {
                icon: IconId::IconSize,
                label: crate::i18n::tr("desktop.ctx.icon_size", "Icon Size"),
                children: vec![
                    ContextMenuItem::action_checked(
                        IconId::IconSize,
                        crate::i18n::tr("desktop.ctx.size_small", "Small"),
                        ContextMenuCommand::SetDesktopIconSize(0),
                        icon_sz == 0,
                    ),
                    ContextMenuItem::action_checked(
                        IconId::IconSize,
                        crate::i18n::tr("desktop.ctx.size_medium", "Medium"),
                        ContextMenuCommand::SetDesktopIconSize(1),
                        icon_sz == 1,
                    ),
                    ContextMenuItem::action_checked(
                        IconId::IconSize,
                        crate::i18n::tr("desktop.ctx.size_large", "Large"),
                        ContextMenuCommand::SetDesktopIconSize(2),
                        icon_sz == 2,
                    ),
                ],
            });
            items.push(ContextMenuItem::Submenu {
                icon: IconId::Palette,
                label: crate::i18n::tr("desktop.ctx.appearance", "Appearance"),
                children: vec![
                    ContextMenuItem::action_checked(
                        IconId::Sun,
                        crate::i18n::tr("desktop.ctx.light_theme", "Light Theme"),
                        ContextMenuCommand::SetThemeMode(ThemeMode::Light),
                        is_light,
                    ),
                    ContextMenuItem::action_checked(
                        IconId::Moon,
                        crate::i18n::tr("desktop.ctx.dark_theme", "Dark Theme"),
                        ContextMenuCommand::SetThemeMode(ThemeMode::Dark),
                        !is_light,
                    ),
                ],
            });
            items.push(ContextMenuItem::Submenu {
                icon: IconId::Sliders,
                label: crate::i18n::tr("desktop.ctx.panel", "Panel"),
                children: vec![
                    ContextMenuItem::action_checked(
                        IconId::Display,
                        crate::i18n::tr("desktop.ctx.panel_top", "Top"),
                        ContextMenuCommand::PanelSetMode(PanelMode::TopOnly),
                        pmode == PanelMode::TopOnly,
                    ),
                    ContextMenuItem::action_checked(
                        IconId::Display,
                        crate::i18n::tr("desktop.ctx.panel_bottom", "Bottom"),
                        ContextMenuCommand::PanelSetMode(PanelMode::BottomOnly),
                        pmode == PanelMode::BottomOnly,
                    ),
                    ContextMenuItem::action_checked(
                        IconId::Display,
                        crate::i18n::tr("desktop.ctx.panel_dual", "Dual"),
                        ContextMenuCommand::PanelSetMode(PanelMode::TopAndBottom),
                        pmode == PanelMode::TopAndBottom,
                    ),
                ],
            });
            items.push(ContextMenuItem::Separator);
            items.push(ContextMenuItem::action(
                IconId::Terminal,
                crate::i18n::tr("desktop.ctx.open_terminal", "Open in Terminal"),
                ContextMenuCommand::OpenTerminalAtDesktop,
            ));
        }
        let now = timer::ticks();
        let _ = self.panel.clear_hover(now);
        let _ = self.wm.clear_hover();
        let _ = self.surface.clear_hover();
        self.context_menu
            .open_at(mx, my, self.screen_w, self.screen_h, items, now);
    }

    fn open_panel_context_menu(&mut self, mx: i32, my: i32) {
        let mut items = Vec::new();
        items.push(ContextMenuItem::action_checked(
            IconId::Layers,
            crate::i18n::tr("desktop.ctx.toggle_floating", "Toggle Floating Panels"),
            ContextMenuCommand::ToggleFloatingPanel,
            self.panel.floating(),
        ));
        items.push(ContextMenuItem::action_checked(
            IconId::Display,
            crate::i18n::tr("panel.ctx.top", "Top Panel Only"),
            ContextMenuCommand::PanelSetMode(PanelMode::TopOnly),
            self.panel.mode() == PanelMode::TopOnly,
        ));
        items.push(ContextMenuItem::action_checked(
            IconId::Display,
            crate::i18n::tr("panel.ctx.bottom", "Bottom Panel Only"),
            ContextMenuCommand::PanelSetMode(PanelMode::BottomOnly),
            self.panel.mode() == PanelMode::BottomOnly,
        ));
        items.push(ContextMenuItem::action_checked(
            IconId::Display,
            crate::i18n::tr("panel.ctx.both", "Top & Bottom Panels"),
            ContextMenuCommand::PanelSetMode(PanelMode::TopAndBottom),
            self.panel.mode() == PanelMode::TopAndBottom,
        ));
        items.push(ContextMenuItem::action(
            IconId::Sliders,
            crate::i18n::tr("panel.ctx.dock_mode", "Toggle Icon / Title Mode"),
            ContextMenuCommand::PanelToggleDockMode,
        ));
        items.push(ContextMenuItem::Separator);
        items.push(ContextMenuItem::action(
            IconId::SystemMonitor,
            crate::i18n::tr("shortcut.monitor", "System Monitor"),
            ContextMenuCommand::Desktop(DesktopAction::SpawnApp(BuiltinAppKind::SystemMonitor)),
        ));
        items.push(ContextMenuItem::action(
            IconId::Settings,
            crate::i18n::tr("desktop.ctx.settings", "System Settings"),
            ContextMenuCommand::Desktop(DesktopAction::SpawnApp(BuiltinAppKind::Appearance)),
        ));
        let now = timer::ticks();
        let _ = self.panel.clear_hover(now);
        let _ = self.wm.clear_hover();
        self.context_menu
            .open_at(mx, my, self.screen_w, self.screen_h, items, now);
    }

    fn open_dock_context_menu(&mut self, spec: &str, mx: i32, my: i32) {
        let mut fields = spec.split('|');
        let app_id = fields.next().unwrap_or("").trim();
        let launch_path = fields.next().unwrap_or("").trim();
        let pinned_key = fields.next().unwrap_or("").trim();
        let win_csv = fields.next().unwrap_or("").trim();

        let win_ids: Vec<crate::ui::lifecycle::WindowId> = win_csv
            .split(',')
            .filter_map(|s| s.trim().parse::<crate::ui::lifecycle::WindowId>().ok())
            .collect();

        let mut items = Vec::new();
        if !launch_path.is_empty() {
            items.push(ContextMenuItem::action(
                IconId::ExternalOpen,
                if win_ids.is_empty() {
                    crate::i18n::tr("common.open", "Open")
                } else {
                    crate::i18n::tr("dock.ctx.open_new", "Open New Window")
                },
                ContextMenuCommand::DockLaunch(String::from(launch_path)),
            ));
        }
        let pin_id = if !pinned_key.is_empty() { pinned_key } else { app_id };
        if !pin_id.is_empty() {
            let is_pinned = !pinned_key.is_empty();
            items.push(ContextMenuItem::action(
                if is_pinned { IconId::Trash } else { IconId::Pin },
                if is_pinned {
                    crate::i18n::tr("dock.ctx.unpin", "Unpin from Dockbar")
                } else {
                    crate::i18n::tr("dock.ctx.pin", "Pin to Dockbar")
                },
                ContextMenuCommand::DockTogglePin {
                    app_id: String::from(pin_id),
                    pinned: is_pinned,
                },
            ));
        }
        if !win_ids.is_empty() {
            items.push(ContextMenuItem::Separator);
            items.push(ContextMenuItem::action(
                IconId::Minimize,
                crate::i18n::tr("dock.ctx.toggle_window", "Show / Minimize"),
                ContextMenuCommand::DockToggleWindow(win_ids[0]),
            ));
            items.push(ContextMenuItem::action(
                IconId::Fullscreen,
                crate::i18n::tr("win.ctx.fullscreen", "Fullscreen (F11)"),
                ContextMenuCommand::WindowToggleFullscreen(win_ids[0]),
            ));
            items.push(ContextMenuItem::action(
                IconId::Close,
                if win_ids.len() > 1 {
                    crate::i18n::tr("dock.ctx.close_all", "Close All Windows")
                } else {
                    crate::i18n::tr("win.ctx.close", "Close Window")
                },
                ContextMenuCommand::DockCloseWindows(win_ids),
            ));
        }
        if items.is_empty() {
            return;
        }
        let now = timer::ticks();
        let _ = self.panel.clear_hover(now);
        let _ = self.wm.clear_hover();
        self.context_menu
            .open_at(mx, my, self.screen_w, self.screen_h, items, now);
    }

    fn open_window_context_menu(&mut self, wid: crate::ui::lifecycle::WindowId, mx: i32, my: i32) {
        let mut items = Vec::new();
        if self.wm.is_window_maximized_or_snapped(wid) {
            items.push(ContextMenuItem::action(
                IconId::Restore,
                crate::i18n::tr("win.ctx.restore", "Restore Window"),
                ContextMenuCommand::WindowRestore(wid),
            ));
        } else {
            items.push(ContextMenuItem::action(
                IconId::Maximize,
                crate::i18n::tr("win.ctx.maximize", "Maximize Window"),
                ContextMenuCommand::WindowSnap(wid, SnapZone::Maximized),
            ));
        }
        items.push(ContextMenuItem::action(
            IconId::Fullscreen,
            crate::i18n::tr("win.ctx.fullscreen", "Fullscreen (F11)"),
            ContextMenuCommand::WindowToggleFullscreen(wid),
        ));
        let pin_lbl = if self.wm.is_always_on_top(wid) {
            crate::i18n::tr("win.ctx.unpin_top", "Unpin Always on Top")
        } else {
            crate::i18n::tr("win.ctx.always_on_top", "Always on Top")
        };
        items.push(ContextMenuItem::action_checked(
            IconId::Pin,
            pin_lbl,
            ContextMenuCommand::WindowToggleOnTop(wid),
            self.wm.is_always_on_top(wid),
        ));
        items.push(ContextMenuItem::Separator);
        let cur_ws = self.wm.active_workspace();
        for ws in 0..4u8 {
            if ws == cur_ws {
                continue;
            }
            let ws_str = alloc::format!("{}", ws + 1);
            items.push(ContextMenuItem::action(
                IconId::Layers,
                crate::i18n::tr_fmt(
                    "win.ctx.move_ws",
                    "Move to Workspace {n}",
                    &[("n", &ws_str)],
                ),
                ContextMenuCommand::WindowMoveWorkspace(wid, ws),
            ));
        }
        items.push(ContextMenuItem::Separator);
        items.push(ContextMenuItem::action(
            IconId::Close,
            crate::i18n::tr("win.ctx.close", "Close Window"),
            ContextMenuCommand::WindowClose(wid),
        ));

        let now = timer::ticks();
        let _ = self.panel.clear_hover(now);
        let _ = self.wm.clear_hover();
        self.context_menu
            .open_at(mx, my, self.screen_w, self.screen_h, items, now);
    }

    fn open_launcher_app_context_menu(&mut self, spec: &str, mx: i32, my: i32) {
        let mut fields = spec.splitn(3, '|');
        let app_id = fields.next().unwrap_or("").trim();
        let path = fields.next().unwrap_or("").trim();
        let name = fields.next().unwrap_or(app_id).trim();
        if app_id.is_empty() || path.is_empty() {
            return;
        }
        let mut items = vec![
            ContextMenuItem::action(
                IconId::ExternalOpen,
                crate::i18n::tr("launcher.ctx.open", "Open"),
                ContextMenuCommand::LauncherOpen(String::from(path)),
            ),
            ContextMenuItem::action(
                IconId::ShieldAdmin,
                crate::i18n::tr("launcher.ctx.run_admin", "Run as Administrator"),
                ContextMenuCommand::LauncherRunAsAdmin {
                    path: String::from(path),
                    name: String::from(name),
                },
            ),
            ContextMenuItem::Separator,
            ContextMenuItem::action(
                IconId::Settings,
                crate::i18n::tr("launcher.ctx.properties", "Properties"),
                ContextMenuCommand::LauncherProperties(String::from(app_id)),
            ),
        ];
        if !crate::task::artapp::is_system_critical_app(app_id) {
            items.push(ContextMenuItem::action(
                IconId::Trash,
                crate::i18n::tr("launcher.ctx.uninstall", "Uninstall Application"),
                ContextMenuCommand::LauncherUninstall {
                    app_id: String::from(app_id),
                    name: String::from(name),
                },
            ));
        }
        let now = timer::ticks();
        let _ = self.panel.clear_hover(now);
        let _ = self.wm.clear_hover();
        self.context_menu
            .open_at(mx, my, self.screen_w, self.screen_h, items, now);
    }

    fn open_launcher_power_context_menu(&mut self, right_x: i32, bottom_y: i32) {
        let items = vec![
            ContextMenuItem::action(
                IconId::Lock,
                crate::i18n::tr("startmenu.lock_tooltip", "Lock Session"),
                ContextMenuCommand::LauncherPower(DesktopAction::LockSession),
            ),
            ContextMenuItem::action(
                IconId::LogOut,
                crate::i18n::tr("startmenu.sign_out_tooltip", "Sign Out"),
                ContextMenuCommand::LauncherPower(DesktopAction::SignOut),
            ),
            ContextMenuItem::action(
                IconId::UserSwitch,
                crate::i18n::tr("startmenu.switch_user_tooltip", "Switch User"),
                ContextMenuCommand::LauncherPower(DesktopAction::SwitchUser),
            ),
            ContextMenuItem::Separator,
            ContextMenuItem::action(
                IconId::Reboot,
                crate::i18n::tr("startmenu.reboot_tooltip", "Restart System"),
                ContextMenuCommand::LauncherPower(DesktopAction::PowerReboot),
            ),
            ContextMenuItem::action(
                IconId::PowerOff,
                crate::i18n::tr("startmenu.power_tooltip", "Shut Down"),
                ContextMenuCommand::LauncherPower(DesktopAction::PowerShutdown),
            ),
        ];
        let now = timer::ticks();
        let _ = self.panel.clear_hover(now);
        let _ = self.wm.clear_hover();
        self.context_menu.open_above_anchor(
            right_x,
            bottom_y,
            self.screen_w,
            self.screen_h,
            items,
            now,
        );
    }

    fn run_context_command(&mut self, cmd: ContextMenuCommand) {
        let wa = self.panel.work_area(self.screen_w, self.screen_h);
        match cmd {
            ContextMenuCommand::Desktop(action) => self.process_actions(vec![action]),
            ContextMenuCommand::WindowSnap(wid, zone) => {
                let actions = self.wm.snap_window(wid, zone, wa);
                self.process_actions(actions);
            }
            ContextMenuCommand::WindowRestore(wid) => {
                let actions = self.wm.restore_window_normal(wid, wa);
                self.process_actions(actions);
            }
            ContextMenuCommand::WindowToggleFullscreen(wid) => {
                let actions = self
                    .wm
                    .toggle_fullscreen(wid, self.screen_w, self.screen_h, wa);
                self.process_actions(actions);
                self.publish_panel_state(true);
            }
            ContextMenuCommand::WindowToggleOnTop(wid) => {
                let _ = self.wm.toggle_always_on_top(wid);
            }
            ContextMenuCommand::WindowMoveWorkspace(wid, ws) => {
                let actions = self.wm.move_window_to_workspace(wid, ws, false, wa);
                self.process_actions(actions);
            }
            ContextMenuCommand::WindowClose(wid) => {
                let actions = self.wm.close_window(wid, wa);
                self.process_actions(actions);
            }
            ContextMenuCommand::OpenSelectedShortcuts => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::OPEN_SELECTED);
                } else {
                    let acts = self.surface.launch_selected();
                    self.process_actions(acts);
                }
            }
            ContextMenuCommand::DesktopOpenWithSelected => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(
                        artan_shared::shell_cmd::OPEN_WITH_SELECTED,
                    );
                }
            }
            ContextMenuCommand::DesktopEditSelected => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::EDIT_SELECTED);
                }
            }
            ContextMenuCommand::DesktopCutSelected => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::CUT_SELECTED);
                }
            }
            ContextMenuCommand::DesktopCopySelected => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::COPY_SELECTED);
                }
            }
            ContextMenuCommand::DesktopRenameSelected => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::RENAME_SELECTED);
                }
            }
            ContextMenuCommand::DesktopDeleteSelected => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::DELETE_SELECTED);
                }
            }
            ContextMenuCommand::DesktopPropertiesSelected => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(
                        artan_shared::shell_cmd::PROPERTIES_SELECTED,
                    );
                } else {
                    let desk = alloc::format!("{}/Desktop", security::active_user().home_dir);
                    self.show_dialog(DialogRequest::Properties {
                        tag: String::from("desk_props"),
                        path: desk,
                    });
                }
            }
            ContextMenuCommand::RunSelectedAsAdmin => {
                self.show_dialog(DialogRequest::AdminAuth {
                    tag: String::from("uac_run_selected"),
                    title: crate::i18n::tr("uac.title", "Administrator Authentication"),
                    prompt: crate::i18n::tr(
                        "uac.run_selected_prompt",
                        "Allow the selected item to run with administrator privileges?",
                    ),
                    app_name: String::new(),
                });
            }
            ContextMenuCommand::PanelSetMode(mode) => {
                self.set_panel_mode(mode);
            }
            ContextMenuCommand::PanelToggleDockMode => {
                let next = match self.panel.dock_mode() {
                    DockDisplayMode::IconOnly => DockDisplayMode::IconAndTitle,
                    DockDisplayMode::IconAndTitle => DockDisplayMode::IconOnly,
                };
                self.set_dock_display_mode(next);
            }
            ContextMenuCommand::DockLaunch(path) => {
                self.process_actions(vec![DesktopAction::LaunchArtApp {
                    path,
                    args: String::new(),
                }]);
            }
            ContextMenuCommand::LauncherOpen(path) => {
                self.start_menu.close(timer::ticks());
                if crate::ui::shell_svc::is_panel_shell_ready() {
                    crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::DISMISS_OVERLAYS);
                }
                self.process_actions(vec![DesktopAction::LaunchArtApp {
                    path,
                    args: String::new(),
                }]);
            }
            ContextMenuCommand::LauncherRunAsAdmin { path, name } => {
                self.start_menu.close(timer::ticks());
                if crate::ui::shell_svc::is_panel_shell_ready() {
                    crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::DISMISS_OVERLAYS);
                }
                self.pending_uac_launch = Some(path);
                self.show_dialog(DialogRequest::AdminAuth {
                    tag: String::from("uac_launch_app"),
                    title: crate::i18n::tr("uac.title", "Administrator Authentication"),
                    prompt: crate::i18n::tr(
                        "uac.run_app_prompt",
                        "Allow this application to run with administrator privileges?",
                    ),
                    app_name: name,
                });
            }
            ContextMenuCommand::LauncherProperties(app_id) => {
                self.start_menu.close(timer::ticks());
                if crate::ui::shell_svc::is_panel_shell_ready() {
                    crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::DISMISS_OVERLAYS);
                }
                self.process_actions(vec![DesktopAction::LaunchArtApp {
                    path: String::from("/System/Apps/settings.artapp"),
                    args: alloc::format!("--app {}", app_id),
                }]);
            }
            ContextMenuCommand::LauncherUninstall { app_id, name } => {
                self.start_menu.close(timer::ticks());
                if crate::ui::shell_svc::is_panel_shell_ready() {
                    crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::DISMISS_OVERLAYS);
                }
                let body = crate::i18n::tr_fmt(
                    "launcher.ctx.uninstall_body",
                    "Remove '{name}' ({id}) from Artan OS?\nUser files outside the app package will not be affected.",
                    &[("name", &name), ("id", &app_id)],
                );
                self.show_dialog(DialogRequest::Confirm {
                    tag: alloc::format!("uninstall_app:{}", app_id),
                    tone: DialogTone::Warning,
                    title: crate::i18n::tr("launcher.ctx.uninstall_title", "Uninstall Application"),
                    body,
                    ok_label: crate::i18n::tr("launcher.ctx.uninstall", "Uninstall Application"),
                });
            }
            ContextMenuCommand::LauncherPower(act) => {
                self.start_menu.close(timer::ticks());
                if crate::ui::shell_svc::is_panel_shell_ready() {
                    crate::ui::shell_svc::send_panel_cmd(artan_shared::shell_cmd::DISMISS_OVERLAYS);
                }
                self.process_actions(vec![act]);
            }
            ContextMenuCommand::DockTogglePin { app_id, pinned } => {
                let short = app_id.strip_prefix("artan.").unwrap_or(&app_id);
                if let Some(kind) =
                    BuiltinAppKind::from_name(short).or_else(|| BuiltinAppKind::from_name(&app_id))
                {
                    let mut order = self.panel.pinned_order().to_vec();
                    if pinned {
                        order.retain(|k| *k != kind);
                    } else if !order.contains(&kind) {
                        order.push(kind);
                    }
                    self.panel.set_pinned_order(&order);
                    self.config.dock_order = order;
                    let _ = self.config.save();
                    self.publish_panel_state(true);
                }
            }
            ContextMenuCommand::DockToggleWindow(wid) => {
                let actions = self.wm.toggle_taskbar_pill(wid, wa);
                self.process_actions(actions);
                self.publish_panel_state(true);
            }
            ContextMenuCommand::DockCloseWindows(wids) => {
                for wid in wids {
                    let actions = self.wm.close_window(wid, wa);
                    self.process_actions(actions);
                }
                self.publish_panel_state(true);
            }
            ContextMenuCommand::NewDesktopFolder => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::NEW_FOLDER_INLINE);
                } else {
                    self.show_dialog(DialogRequest::Input {
                        tag: String::from("desktop_new_folder"),
                        tone: DialogTone::Info,
                        title: crate::i18n::tr("desktop.ctx.new_folder", "New Folder"),
                        prompt: crate::i18n::tr(
                            "desktop.ctx.new_folder_prompt",
                            "Folder name (in Desktop):",
                        ),
                        initial: String::from("New Folder"),
                        password: false,
                        ok_label: crate::i18n::tr("common.ok", "OK"),
                    });
                }
            }
            ContextMenuCommand::NewDesktopTextFile => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::NEW_TEXT_INLINE);
                } else {
                    self.show_dialog(DialogRequest::Input {
                        tag: String::from("desktop_new_text_file"),
                        tone: DialogTone::Info,
                        title: crate::i18n::tr("desktop.ctx.new_text_file", "New Text File"),
                        prompt: crate::i18n::tr(
                            "desktop.ctx.new_text_prompt",
                            "Text file name (in Desktop):",
                        ),
                        initial: crate::i18n::tr("desktop.ctx.new_text_default", "New Text Document.txt"),
                        password: false,
                        ok_label: crate::i18n::tr("common.ok", "OK"),
                    });
                }
            }
            ContextMenuCommand::DesktopRefresh => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::RELOAD_DESKTOP);
                } else {
                    self.surface.sync_from_desktop_dir();
                }
            }
            ContextMenuCommand::DesktopPaste => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::PASTE_AT_DESKTOP);
                    return;
                }
                let home = security::active_user().home_dir;
                let desk = alloc::format!("{}/Desktop", home);
                let _ = crate::fs::create_dir(&desk);
                let (clip_text, _mime, _seq) = crate::ui::ipc::clipboard_get();
                if !clip_text.is_empty() {
                    let text = clip_text.trim();
                    if text.starts_with('/') && crate::fs::exists(text) {
                        let base = text.rsplit('/').next().unwrap_or("pasted_file");
                        let mut dst = alloc::format!("{}/{}", desk, base);
                        if crate::fs::exists(&dst) {
                            dst = alloc::format!("{}/copy_{}", desk, base);
                        }
                        if let Ok(bytes) = crate::fs::read_file(text) {
                            let _ = crate::fs::write_file(&dst, &bytes);
                            self.surface.sync_from_desktop_dir();
                            notifications::push(
                                "Desktop",
                                &crate::i18n::tr("desktop.ctx.paste", "Paste"),
                                &dst,
                                NotifyTone::Success,
                            );
                        }
                    } else {
                        let mut dst = alloc::format!("{}/Clipboard.txt", desk);
                        if crate::fs::exists(&dst) {
                            for n in 1..=99u32 {
                                let c = alloc::format!("{}/Clipboard_{}.txt", desk, n);
                                if !crate::fs::exists(&c) {
                                    dst = c;
                                    break;
                                }
                            }
                        }
                        let _ = crate::fs::write_file(&dst, clip_text.as_bytes());
                        self.surface.sync_from_desktop_dir();
                        notifications::push(
                            "Desktop",
                            &crate::i18n::tr("desktop.ctx.paste", "Paste"),
                            &dst,
                            NotifyTone::Success,
                        );
                    }
                } else {
                    notifications::push(
                        "Desktop",
                        &crate::i18n::tr("desktop.ctx.paste", "Paste"),
                        &crate::i18n::tr("desktop.ctx.paste_empty", "Clipboard is empty"),
                        NotifyTone::Info,
                    );
                }
            }
            ContextMenuCommand::SetDesktopIconSize(sz) => {
                let home = security::active_user().home_dir;
                let data_dir = alloc::format!("{}/Data", home);
                let _ = crate::fs::create_dir(&data_dir);
                let path = alloc::format!("{}/desktop_icon_size.cfg", data_dir);
                let val = match sz {
                    0 => "small\n",
                    2 => "large\n",
                    _ => "medium\n",
                };
                let _ = crate::fs::write_file(&path, val.as_bytes());
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::send_shell_cmd(artan_shared::shell_cmd::RELOAD_DESKTOP);
                }
            }
            ContextMenuCommand::SetThemeMode(mode) => {
                let custom = self.config.wallpaper_path.is_some();
                self.set_theme_mode(mode, custom);
                self.publish_panel_state(true);
            }
            ContextMenuCommand::OpenTerminalAtDesktop => {
                let home = security::active_user().home_dir;
                let desk = alloc::format!("{}/Desktop", home);
                self.process_actions(vec![DesktopAction::LaunchArtApp {
                    path: String::from("/System/Apps/terminal.artapp"),
                    args: desk,
                }]);
            }
            ContextMenuCommand::ResetDesktopShortcuts => {
                if crate::ui::shell_svc::is_desktop_shell_active() {
                    crate::ui::shell_svc::request_reset_shortcuts();
                } else {
                    self.surface.reset_shortcuts();
                }
            }
            ContextMenuCommand::ToggleTheme => {
                let next = self.theme.mode.toggle();
                let custom = self.config.wallpaper_path.is_some();
                self.set_theme_mode(next, custom);
            }
            ContextMenuCommand::ToggleFloatingPanel => {
                let next = !self.panel.floating();
                self.set_panel_floating(next);
            }
            ContextMenuCommand::ShowAboutDialog => {
                let u = security::active_user();
                let role_lbl = if u.role == security::UserRole::Admin {
                    crate::i18n::tr("user.role.admin", "Administrator")
                } else {
                    crate::i18n::tr("user.role.standard", "Standard User")
                };
                let body = alloc::format!(
                    "{}\nKernel: {} | FS: AFS, FAT32, NTFS, ext4\n{}",
                    crate::i18n::tr(
                        "desktop.about.body",
                        "Artan OS 1.0.0.2701 (64-bit Bare-Metal Rust)\nArtan UI Frosted-Glass Desktop"
                    ),
                    artan_shared::ARTAN_KERNEL_VERSION,
                    crate::i18n::tr_fmt(
                        "settings.system.user",
                        "Active User: {user} ({role})",
                        &[("user", &u.display_name), ("role", &role_lbl)],
                    )
                );
                self.show_dialog(DialogRequest::Message {
                    tag: String::from("about"),
                    tone: DialogTone::Info,
                    title: crate::i18n::tr("desktop.about.title", "About Artan OS"),
                    body,
                });
            }
        }
    }

    /// Snapshots live per-surface effects settings into `DesktopConfig` and persists per user.
    pub fn sync_and_save_effects(&mut self) {
        let cur = effects::config();
        if self.config.effects != cur {
            self.config.effects = cur;
            let _ = self.config.save();
        }
    }

    /// Snapshots live panel status capsule indicator toggles into `DesktopConfig` and persists per user.
    pub fn sync_and_save_panel_indicators(&mut self) {
        let show_kbd = crate::ui::panel_show_kbd();
        let show_bat = crate::ui::panel_show_battery_pct();
        if self.config.panel_show_kbd != show_kbd || self.config.panel_show_battery_pct != show_bat {
            self.config.panel_show_kbd = show_kbd;
            self.config.panel_show_battery_pct = show_bat;
            let _ = self.config.save();
        }
        self.publish_panel_state(true);
    }

    /// Applies lightweight Safe Mode graphics settings live (used when transitioning from Recovery -> Safe Mode).
    pub fn apply_safe_mode_live(&mut self) {
        effects::apply_config(DesktopConfig::safe_defaults().effects);
        self.set_theme_mode(ThemeMode::Dark, false);
        self.pending_wallpaper_sync = Some(None);
    }

    /// Composes the cursor-free frame:
    /// - When locked or signed out: renders ONLY `Wallpaper (L0) -> Full-Screen Lock/Sign-In Screen (L6)`
    ///   so zero open applications, windows, panels, or desktop icons leak behind the lock screen!
    /// - When active: `Wallpaper (L0) -> DesktopSurface (L1) -> Windows (L2) -> Panels (L3) -> Popups/Dialogs (L4-L5)`.
    pub fn render_scene(&mut self, comp: &mut Compositor, tick: u64) {
        comp.restore_wallpaper();

        if self.lock_screen.is_locked() {
            self.lock_screen
                .render(comp, &self.theme, self.brand_icon.as_ref(), tick);
        } else {
            let wa = self.panel.work_area(self.screen_w, self.screen_h);
            let _ = crate::ui::shell_svc::render_layer1(comp, wa);

            let mut preview_targets: Vec<crate::ui::lifecycle::WindowId> =
                self.dock_preview.visible_window_ids().to_vec();
            if let Some(swid) = self.task_switcher.selected_window_id() {
                if !preview_targets.contains(&swid) {
                    preview_targets.push(swid);
                }
            }
            self.wm.render_windows(comp, &self.theme, tick, &preview_targets);
            self.snap_flyout.render_desktop_preview(comp, &self.theme, tick);

            let entries = self.wm.taskbar_entries();
            let fs_active = self.wm.has_focused_fullscreen()
                && !crate::ui::shell_svc::has_panel_modal_overlay()
                && !self.start_menu.is_open();
            let ring3_panel_owned = crate::ui::shell_svc::is_panel_managed_by_ring3();
            let ring3_panel_drawn = !fs_active
                && crate::ui::shell_svc::render_layer3_4(comp, &self.theme, self.panel.floating());
            if !fs_active && !ring3_panel_owned && !ring3_panel_drawn {
                self.panel.render(
                    comp,
                    &self.theme,
                    self.brand_icon.as_ref(),
                    &entries,
                    self.wm.active_workspace(),
                    self.wm.workspace_window_counts(),
                    self.start_menu.is_open(),
                    self.calendar_popup.is_open(),
                    self.quick_settings.is_open(),
                    self.notifications.is_open(),
                    self.dock_preview.hovered_pill_id(),
                    tick,
                );
            }
            if !fs_active && !crate::ui::shell_svc::has_panel_modal_overlay() && !self.start_menu.is_open() {
                self.dock_preview.render(
                    comp,
                    &self.theme,
                    self.panel.mode(),
                    &entries,
                    |id| self.wm.preview_thumbnail(id),
                    tick,
                );
            }
            if !fs_active && !ring3_panel_owned && !ring3_panel_drawn {
                self.start_menu
                    .render(comp, &self.theme, self.panel.mode(), self.panel.floating(), tick);
                self.calendar_popup
                    .render(comp, &self.theme, self.panel.mode(), self.panel.floating(), tick);
                let tray_anchor = self.panel.tray_rect(self.screen_w, self.screen_h);
                self.quick_settings.render(
                    comp,
                    &self.theme,
                    self.panel.mode(),
                    self.panel.floating(),
                    tray_anchor,
                    tick,
                );
                self.notifications.render_drawer(
                    comp,
                    &self.theme,
                    self.panel.mode(),
                    self.panel.floating(),
                    tick,
                );
                self.notifications.render_toasts(
                    comp,
                    &self.theme,
                    self.panel.mode(),
                    self.panel.floating(),
                    tick,
                );
            }
            self.context_menu.render(comp, &self.theme, tick);
            self.snap_flyout.render(comp, &self.theme, tick);
            if !self.snap_flyout.is_open()
                && !self.context_menu.is_open()
                && !self.task_switcher.is_open()
            {
                let ui_theme = crate::ui::bridge::to_ui_theme(&self.theme);
                let bounds = artan_ui::Rect::new(0, 0, self.screen_w, self.screen_h);
                let mut painter = crate::ui::bridge::KernelPainter(comp);
                self.win_tooltip.draw(&mut painter, &ui_theme, bounds);
            }
            self.task_switcher.render(
                comp,
                &self.theme,
                |id| self.wm.preview_thumbnail(id),
                tick,
            );
            self.dialog.render(comp, &self.theme, tick);
            let bottom_offset = (self.screen_h - wa.bottom()).max(0);
            self.osd.render(
                comp,
                &self.theme,
                self.screen_w,
                self.screen_h,
                bottom_offset,
                tick,
            );

            // Phase 17D: Interactive Screenshot Region Selection Overlay (`Layer 5`).
            if self.screenshot_region_mode {
                let veil = RgbColor::new(6, 10, 18);
                if let Some((sx, sy, cx, cy)) = self.screenshot_drag {
                    let x0 = sx.min(cx).clamp(0, self.screen_w);
                    let y0 = sy.min(cy).clamp(0, self.screen_h);
                    let x1 = sx.max(cx).clamp(0, self.screen_w);
                    let y1 = sy.max(cy).clamp(0, self.screen_h);
                    comp.fill_rect_alpha(0, 0, self.screen_w, y0, veil, 128);
                    comp.fill_rect_alpha(0, y1, self.screen_w, self.screen_h - y1, veil, 128);
                    comp.fill_rect_alpha(0, y0, x0, y1 - y0, veil, 128);
                    comp.fill_rect_alpha(x1, y0, self.screen_w - x1, y1 - y0, veil, 128);
                    let rw = (x1 - x0).max(2);
                    let rh = (y1 - y0).max(2);
                    comp.stroke_rounded_rect_alpha(x0, y0, rw, rh, 2, self.theme.accent, 250);
                    let dim_txt = alloc::format!("{} x {} px", rw, rh);
                    let dw = Compositor::measure_text_px(&dim_txt) + 18;
                    let dx = x0.clamp(8, (self.screen_w - dw - 8).max(8));
                    let dy = if y0 >= 34 { y0 - 30 } else { (y1 + 6).min(self.screen_h - 30) };
                    comp.fill_rounded_rect_alpha(dx, dy, dw, 24, 8, self.theme.surface, 232);
                    comp.draw_text_clipped(dx + 9, dy + 4, &dim_txt, self.theme.text_primary, dw - 12);
                } else {
                    comp.fill_rect_alpha(0, 0, self.screen_w, self.screen_h, veil, 96);
                }
                let hint = crate::i18n::tr(
                    "screenshot.region_hint",
                    "Drag to capture screen region  |  Esc or Right-Click to cancel",
                );
                let hw = (Compositor::measure_text_px(&hint) + 32).min(self.screen_w - 24);
                let hx = (self.screen_w - hw) / 2;
                let hy = 52;
                comp.draw_soft_shadow(hx, hy, hw, 32, 12, 8, self.theme.shadow_focused);
                comp.fill_rounded_rect_alpha(hx, hy, hw, 32, 12, self.theme.surface, 236);
                comp.stroke_rounded_rect_alpha(hx, hy, hw, 32, 12, self.theme.accent, 180);
                comp.draw_text_clipped(hx + 16, hy + 8, &hint, self.theme.text_primary, hw - 24);
            }

            // Phase 17D: Subtle camera shutter flash right after saving a PNG screenshot.
            let flash_a = self.shutter_flash.value(tick).clamp(0, 255) as u8;
            if flash_a > 4 {
                comp.fill_rect_alpha(
                    0,
                    0,
                    self.screen_w,
                    self.screen_h,
                    RgbColor::new(255, 255, 255),
                    flash_a,
                );
            }

            // Phase 17A: Floating frosted-glass Drag-and-Drop Ghost Pill following the cursor.
            if let Some((dnd_label, dnd_mime, dnd_icon)) = crate::ui::ipc::dnd_active_badge() {
                let m = crate::drivers::mouse::state();
                let is_shortcut = dnd_mime == artan_shared::clipboard_mime::APP_SHORTCUT;
                let icon_id = if is_shortcut {
                    let low = dnd_icon.to_ascii_lowercase();
                    if low.contains("terminal") {
                        IconId::Terminal
                    } else if low.contains("filemanager") || low.contains("files") {
                        IconId::FileManager
                    } else if low.contains("monitor") {
                        IconId::SystemMonitor
                    } else if low.contains("settings") || low.contains("appearance") {
                        IconId::Settings
                    } else if low.contains("uikit") {
                        IconId::UiKit
                    } else if low.contains("devices") {
                        IconId::DeviceManager
                    } else if low.contains("notepad") || low.contains("note") {
                        IconId::Notes
                    } else if low.contains("calculator") {
                        IconId::Calculator
                    } else if low.contains("photos") {
                        IconId::PhotosApp
                    } else if low.contains("clock") {
                        IconId::ClockApp
                    } else if low.contains("video") {
                        IconId::VideoApp
                    } else if low.contains("media") {
                        IconId::MediaApp
                    } else if low.contains("archive") {
                        IconId::ArchiveApp
                    } else if low.contains("camera") {
                        IconId::CameraApp
                    } else if low.contains("capture") {
                        IconId::CaptureApp
                    } else if low.contains("installer") {
                        IconId::Installer
                    } else {
                        IconId::Package
                    }
                } else if dnd_mime == artan_shared::clipboard_mime::FILE_PATHS
                    || dnd_mime == artan_shared::clipboard_mime::FILE_CUT
                {
                    IconId::Folder
                } else {
                    IconId::Notes
                };
                let tw = Compositor::measure_text_px(&dnd_label);
                let extra_w = if is_shortcut { 58 } else { 38 };
                let pw = (tw + extra_w).clamp(96, 300);
                let ph = 30;
                let px = (m.x + 16).clamp(8, (self.screen_w - pw - 8).max(8));
                let py = (m.y + 18).clamp(8, (self.screen_h - ph - 8).max(8));
                let border_col = if is_shortcut {
                    RgbColor::new(34, 197, 94)
                } else {
                    self.theme.accent
                };
                comp.draw_soft_shadow(px, py, pw, ph, 10, 6, self.theme.shadow_focused);
                comp.fill_rounded_rect_alpha(px, py, pw, ph, 10, self.theme.surface, 236);
                comp.stroke_rounded_rect_alpha(px, py, pw, ph, 10, border_col, 220);
                crate::ui::icons::draw_icon(comp, &self.theme, icon_id, px + 8, py + 7, 16, 255);
                comp.draw_text_clipped(
                    px + 28,
                    py + 7,
                    &dnd_label,
                    self.theme.text_primary,
                    pw - extra_w + 6,
                );
                if is_shortcut {
                    // Crisp green `+` shortcut badge on the right side of the ghost pill
                    let bx = px + pw - 22;
                    let by = py + 7;
                    comp.fill_rounded_rect_alpha(bx, by, 16, 16, 8, RgbColor::new(34, 197, 94), 235);
                    comp.fill_rect(bx + 4, by + 7, 8, 2, RgbColor::new(255, 255, 255));
                    comp.fill_rect(bx + 7, by + 4, 2, 8, RgbColor::new(255, 255, 255));
                }
            }

            // Phase 15A: Unmistakable amber Safe Mode indicator pill in top-right desktop corner.
            if crate::recovery::is_safe_mode() {
                let badge_txt = crate::i18n::tr("recovery.safe_badge", "SAFE MODE");
                let tw = Compositor::measure_text_px(&badge_txt);
                let bw = tw + 24;
                let bx = (self.screen_w - bw - 14).max(12);
                let fy = if self.panel.floating() {
                    crate::ui::panel::PANEL_FLOAT_MARGIN_Y
                } else {
                    0
                };
                let by = match self.panel.mode() {
                    PanelMode::BottomOnly => 12,
                    PanelMode::TopOnly => crate::ui::panel::TOP_ONLY_BAR_H + fy + 10,
                    PanelMode::TopAndBottom => crate::ui::panel::DUAL_TOP_BAR_H + fy + 10,
                };
                comp.fill_rounded_rect_alpha(bx, by, bw, 24, 12, RgbColor::new(72, 42, 8), 228);
                comp.draw_text_clipped(bx + 12, by + 4, &badge_txt, RgbColor::new(253, 224, 71), bw - 16);
            }
        }

        // Phase 13E: Live Display Brightness & Night-Light warmth filter (zero overhead at 100%)
        let bright = crate::drivers::display::brightness();
        if bright < 100 {
            let dim_alpha = (((100 - bright) as u32 * 255) / 100).min(165) as u8;
            comp.fill_rect_alpha(
                0,
                0,
                self.screen_w,
                self.screen_h,
                RgbColor::new(0, 0, 0),
                dim_alpha,
            );
        }
        if crate::drivers::display::night_light() {
            comp.fill_rect_alpha(
                0,
                0,
                self.screen_w,
                self.screen_h,
                RgbColor::new(255, 168, 76),
                28,
            );
        }
    }
}
