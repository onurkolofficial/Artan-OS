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
        KEY_ALT_RELEASE, KEY_ALT_SHIFT_TAB, KEY_ALT_TAB, KEY_DOWN, KEY_LEFT, KEY_RIGHT, KEY_UP,
    },
    mouse::MouseState,
    timer,
};
use crate::framebuffer::RgbColor;
use crate::security;
use crate::serial_println;
use crate::ui::apps;
use crate::ui::calendar_popup::{CalendarClick, CalendarPopup};
use crate::ui::compositor::{Compositor, CursorShape};
use crate::ui::context_menu::{ContextMenu, ContextMenuClick, ContextMenuCommand, ContextMenuItem};
use crate::ui::dialog::{DialogManager, DialogRequest, DialogResult, DialogTone};
use crate::ui::dock_preview::{DockPreview, DockPreviewClick};
use crate::ui::icons::{AppIcon, IconId};
use crate::ui::image::ImageBuffer;
use crate::ui::lifecycle::{BuiltinAppKind, DesktopAction};
use crate::ui::lock_screen::LockScreen;
use crate::ui::panel::{DockAlignment, DockDisplayMode, DockWidthMode, PanelHit, PanelManager, PanelMode};
use crate::ui::quick_settings::{QuickSettingsClick, QuickSettingsPopup};
use crate::ui::start_menu::{StartMenu, StartMenuClick};
use crate::ui::surface::{DesktopSurface, FocusTarget};
use crate::ui::task_switcher::{SwitcherClick, TaskSwitcher};
use crate::ui::theme::{ArtanTheme, DesktopConfig, Rect, ThemeMode};
use crate::ui::window::{WindowDiagnostic, WindowManager};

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
    dock_preview: DockPreview,
    context_menu: ContextMenu,
    task_switcher: TaskSwitcher,
    dialog: DialogManager,
    lock_screen: LockScreen,
    pending_crash_restart: Option<(String, String)>,
    pending_wallpaper_sync: Option<Option<String>>,
    hovered_panel: PanelHit,
    prev_left_btn: bool,
    prev_right_btn: bool,
    startup_term_placed: bool,
    startup_mon_placed: bool,
    startup_fm_placed: bool,
}

impl ArtanDesktop {
    /// Initializes persistent `DesktopConfig`, Light/Dark theme, panels, Start Menu, and initial windows.
    pub fn new(screen_w: i32, screen_h: i32) -> Self {
        let config = DesktopConfig::load();
        let theme = ArtanTheme::for_mode(config.theme_mode);
        crate::ui::ipc::publish_theme(&theme, false);
        serial_println!(
            "[UI] Loaded DesktopConfig: theme='{}', panel='{}', wallpaper='{}'.",
            config.theme_mode.as_cfg_str(),
            config.panel_mode.as_cfg_str(),
            config.wallpaper_path.as_deref().unwrap_or("procedural")
        );

        let brand_icon = match ImageBuffer::load_from_vfs("/System/ui/Images/artan-icon.png") {
            Ok(raw) => {
                serial_println!(
                    "[UI] Decoded '/System/ui/Images/artan-icon.png' ({}x{} PNG, alpha={}).",
                    raw.orig_width,
                    raw.orig_height,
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
        );
        if panel.mode() != config.panel_mode {
            panel.set_mode(config.panel_mode);
        }
        let wa = panel.work_area(screen_w, screen_h);
        let surface = DesktopSurface::new(wa);
        let wm = WindowManager::new();
        let start_menu = StartMenu::new();
        let dock_preview = DockPreview::new();
        let context_menu = ContextMenu::new();
        let task_switcher = TaskSwitcher::new();
        let dialog = DialogManager::new();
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
            dock_preview,
            context_menu,
            task_switcher,
            dialog,
            lock_screen,
            pending_crash_restart: None,
            pending_wallpaper_sync: initial_wp,
            hovered_panel: PanelHit::Outside,
            prev_left_btn: false,
            prev_right_btn: false,
            startup_term_placed: false,
            startup_mon_placed: false,
            startup_fm_placed: false,
        };

        // Launch only user-enabled startup `.artapp` entries from `/Data/System/autostart.cfg` (0 by default).
        let _ = crate::task::autostart::launch_enabled_entries();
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
        let _ = self.calendar_popup.close();
        let _ = self.quick_settings.close();
        let _ = self.dock_preview.dismiss(now);
        let _ = self.context_menu.close();
        self.hovered_panel = PanelHit::Outside;
        let _ = self.wm.clear_hover();
        let _ = self.surface.clear_hover();
        self.dialog.open(req);
    }

    /// Displays the Artan 1.0 graphical Crash Feedback Dialog for an isolated Ring 3 crash.
    pub fn on_app_crash(&mut self, report: crate::crash::CrashReport) {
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
                title: String::from("Application Stopped Unexpectedly"),
                body,
                ok_label: String::from("Restart"),
            });
        } else {
            self.pending_crash_restart = None;
            self.show_dialog(DialogRequest::Message {
                tag: String::from("crash_info"),
                tone: DialogTone::Error,
                title: String::from("Application Stopped Unexpectedly"),
                body,
            });
        }
    }

    /// Engages the Phase 10 full-screen Lock / Switch-User overlay (`Layer 6`).
    pub fn lock_session(&mut self) {
        let now = timer::ticks();
        self.start_menu.close(now);
        let _ = self.calendar_popup.close();
        let _ = self.quick_settings.close();
        let _ = self.dock_preview.dismiss(now);
        let _ = self.context_menu.close();
        let _ = self.task_switcher.cancel(now);
        self.hovered_panel = PanelHit::Outside;
        let _ = self.wm.clear_hover();
        let _ = self.surface.clear_hover();
        self.lock_screen.lock();
    }

    fn handle_dialog_result(&mut self, res: DialogResult) {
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
                } else {
                    self.push_async_output(&alloc::format!("[Dialog '{}'] Input: {}\n", tag, value));
                }
            }
            DialogResult::SelectedPath { tag, path } => {
                serial_println!("[DIALOG] SelectedPath tag='{}' path='{}'", tag, path);
                self.push_async_output(&alloc::format!("[FileDialog '{}'] Selected: {}\n", tag, path));
            }
            DialogResult::Cancelled { tag } => {
                serial_println!("[DIALOG] Cancelled tag='{}'", tag);
                if tag == "crash_restart" {
                    self.pending_crash_restart = None;
                }
            }
        }
    }

    /// Toggles the Artan Start Menu open/closed with slide/fade animation.
    pub fn toggle_start_menu(&mut self) {
        let now = timer::ticks();
        let _ = self.dock_preview.dismiss(now);
        self.calendar_popup.close();
        self.quick_settings.close();
        self.start_menu.toggle(now);
    }

    /// Toggles the Artan 1.0 frosted Calendar popup open/closed.
    pub fn toggle_calendar_popup(&mut self) {
        let now = timer::ticks();
        self.start_menu.close(now);
        self.quick_settings.close();
        let _ = self.dock_preview.dismiss(now);
        let _ = self.context_menu.close();
        self.calendar_popup.toggle();
    }

    /// Toggles the Artan 1.0 frosted Quick Settings Control Center popup open/closed.
    pub fn toggle_quick_settings(&mut self) {
        let now = timer::ticks();
        self.start_menu.close(now);
        self.calendar_popup.close();
        let _ = self.dock_preview.dismiss(now);
        let _ = self.context_menu.close();
        self.quick_settings.toggle();
    }

    /// Returns `true` if any window, ghost, Start Menu, dockbar preview, or Alt+Tab tween is active.
    pub fn has_active_animations(&mut self, now_tick: u64) -> bool {
        self.start_menu.is_animating(now_tick)
            || self.dock_preview.is_animating(now_tick)
            || self.task_switcher.is_animating(now_tick)
            || self.wm.has_active_animations(now_tick)
    }

    /// Spawns a desktop window hosting a standalone Ring 3 SHM GUI application (`SYS_WIN_CREATE`).
    pub fn spawn_remote_window(&mut self, spawn: crate::ui::ipc::PendingRemoteSpawn) {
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

        let is_boot_phase = timer::ticks() < 350;
        let (target_rect, should_focus) = if spawn.app_id == "artan.terminal" && !self.startup_term_placed {
            self.startup_term_placed = true;
            (Rect::new(term_x, wa.y + 16, term_w, term_h), true)
        } else if spawn.app_id == "artan.monitor" && !self.startup_mon_placed {
            self.startup_mon_placed = true;
            (Rect::new(right_col_x, wa.y + 16, right_col_w, mon_h), !is_boot_phase)
        } else if spawn.app_id == "artan.filemanager" && !self.startup_fm_placed {
            self.startup_fm_placed = true;
            (Rect::new(right_col_x, fm_y, right_col_w, fm_h), !is_boot_phase)
        } else {
            let cascade = ((self.wm.window_count() as i32) % 6) * 26;
            let outer_w = (spawn.width + 16).clamp(220, wa.w - 32);
            let outer_h = (spawn.height + 46).clamp(180, wa.h - 32);
            let x = (wa.x + (wa.w - outer_w) / 2 + cascade - 30)
                .clamp(wa.x + left_margin, (wa.right() - outer_w - 8).max(wa.x + 12));
            let y = (wa.y + (wa.h - outer_h) / 2 + cascade - 24)
                .clamp(wa.y + 12, (wa.bottom() - outer_h - 8).max(wa.y + 12));
            (Rect::new(x, y, outer_w, outer_h), true)
        };

        let app = alloc::boxed::Box::new(apps::remote_window::RemoteWindowApp::new(
            spawn.handle,
            spawn.owner_pid,
            spawn.app_id,
            spawn.title,
            spawn.min_width,
            spawn.min_height,
            spawn.custom_icon,
        ));
        let (_, actions) = self.wm.spawn_window(app, target_rect, should_focus, wa);
        self.process_actions(actions);
        self.sync_surface_focus();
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
        self.surface.onWorkAreaChanged(new_wa);
        let actions = self.wm.on_work_area_changed(new_wa);
        self.process_actions(actions);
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
        self.surface.onWorkAreaChanged(new_wa);
        let actions = self.wm.on_work_area_changed(new_wa);
        self.process_actions(actions);
    }

    /// Switches Dockbar window display between `IconAndTitle` and `IconOnly` live & persists (Phase 8A).
    pub fn set_dock_display_mode(&mut self, mode: DockDisplayMode) {
        if self.panel.dock_mode() == mode {
            return;
        }
        self.panel.set_dock_mode(mode);
        self.config.dock_mode = mode;
        let _ = self.config.save();
    }

    /// Switches Dockbar width between `FullWidth` and `ContentWidth` live & persists.
    pub fn set_dock_width_mode(&mut self, mode: DockWidthMode) {
        if self.panel.dock_width() == mode {
            return;
        }
        self.panel.set_dock_width(mode);
        self.config.dock_width = mode;
        let _ = self.config.save();
    }

    /// Switches Dockbar horizontal alignment (`Left`, `Center`, `Right`) live & persists.
    pub fn set_dock_alignment(&mut self, align: DockAlignment) {
        if self.panel.dock_align() == align {
            return;
        }
        self.panel.set_dock_align(align);
        self.config.dock_align = align;
        let _ = self.config.save();
    }

    /// Switches between **Koyu Tema (`Dark`)** and **Aydınlık Tema (`Light`)** live & persists.
    pub fn set_theme_mode(&mut self, mode: ThemeMode, custom_wp_active: bool) {
        if self.theme.mode == mode {
            return;
        }
        self.theme = ArtanTheme::for_mode(mode);
        crate::ui::ipc::publish_theme(&self.theme, true);
        self.config.theme_mode = mode;
        let saved = self.config.save();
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
                }
                DesktopAction::ShowDialog(req) => {
                    self.show_dialog(req);
                }
                DesktopAction::LockSession => {
                    self.lock_session();
                }
                DesktopAction::LaunchArtApp { path, args } => {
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
            }
        }
        self.sync_surface_focus();
    }

    /// Returns `true` if a window move/resize drag or desktop pointer capture is active.
    #[inline]
    pub fn is_dragging(&self) -> bool {
        self.wm.is_dragging() || self.surface.is_pointer_captured()
    }

    /// Returns the appropriate cursor sprite shape (`Arrow` vs 8-way resize arrows) at `(mx, my)`.
    pub fn cursor_shape_at(&self, mx: i32, my: i32) -> CursorShape {
        if self.lock_screen.is_locked()
            || self.dialog.is_open()
            || self.context_menu.is_open()
            || self.calendar_popup.is_open()
            || self.quick_settings.is_open()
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
        let entries = self.wm.taskbar_entries();
        if self
            .panel
            .hit_test(mx, my, self.screen_w, self.screen_h, &entries)
            != PanelHit::Outside
        {
            return CursorShape::Arrow;
        }
        self.wm.cursor_shape_at(mx, my)
    }

    /// Routes asynchronous system/dialog messages to Ring 3 `terminal.artapp` via `CONSOLE_OUTPUT_QUEUE`.
    pub fn push_async_output(&mut self, msg: &str) {
        crate::task::enqueue_console_output(msg);
    }

    /// Routes keyboard input (`Alt+Tab` live preview switcher, `Esc`, `Tab`, and focused window input).
    pub fn handle_key(&mut self, ch: char) -> bool {
        let now = timer::ticks();
        let wa = self.panel.work_area(self.screen_w, self.screen_h);

        // 0a. Phase 10 Lock Screen (`Layer 6`) captures all keyboard input while locked.
        if self.lock_screen.is_locked() {
            return self.lock_screen.handle_key(ch, self.screen_w, self.screen_h);
        }

        // 0b. Phase 9 Modal Dialog (`Layer 5`) captures keyboard input exclusively when open.
        if self.dialog.is_open() {
            let (dirty, res) = self.dialog.handle_key(ch, self.screen_w, self.screen_h);
            if let Some(r) = res {
                self.handle_dialog_result(r);
            }
            return dirty;
        }

        if ch == '\x1b' {
            if self.context_menu.close()
                || self.calendar_popup.close()
                || self.quick_settings.close()
            {
                return true;
            }
        }

        // 1. Live-Preview `Alt+Tab` / `Alt+Shift+Tab` Task Switcher (`Layer 5`).
        if ch == KEY_ALT_TAB || ch == KEY_ALT_SHIFT_TAB {
            self.start_menu.close(now);
            let _ = self.dock_preview.dismiss(now);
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

        if self.start_menu.is_open() {
            if ch == '\x1b' {
                self.start_menu.close(now);
                return true;
            }
            if let Some(action) = self.start_menu.handle_key(ch, now) {
                self.process_actions(vec![action]);
            }
            return true;
        }

        if ch == '\t' {
            self.start_menu.close(now);
            let actions = self.wm.cycle_focus(wa);
            self.process_actions(actions);
            return true;
        }

        match self.focus_target() {
            FocusTarget::Window(_) => {
                let (dirty, actions) = self.wm.handle_key(ch, wa);
                self.process_actions(actions);
                dirty
            }
            FocusTarget::Desktop => {
                let (dirty, actions) = self.surface.onKey(ch);
                self.process_actions(actions);
                dirty
            }
        }
    }

    /// Delivers `100 ms` periodic ticks to open applications (`onTick`) and dockbar hover dwell timers.
    pub fn handle_tick(&mut self, tick: u64) -> bool {
        let (mut dirty, actions) = self.wm.handle_tick(tick);
        self.process_actions(actions);
        let entries = self.wm.taskbar_entries();
        if self.dock_preview.on_tick(&entries, self.screen_w, tick) {
            dirty = true;
        }
        dirty
    }

    /// Handles mouse events across Start Menu / Dock Preview (`L4`), Panels (`L3`), Windows (`L2`), and Desktop (`L1`).
    pub fn handle_mouse(&mut self, mouse: MouseState, tick: u64) -> bool {
        let just_pressed = mouse.left && !self.prev_left_btn;
        let just_released = !mouse.left && self.prev_left_btn;
        let just_right_pressed = mouse.right && !self.prev_right_btn;
        self.prev_left_btn = mouse.left;
        self.prev_right_btn = mouse.right;

        let wa = self.panel.work_area(self.screen_w, self.screen_h);

        // 0a. Lock Screen (`Layer 6`) intercepts all mouse input when engaged.
        if self.lock_screen.is_locked() {
            return self.lock_screen.handle_mouse(
                mouse.x,
                mouse.y,
                just_pressed,
                mouse.left,
                just_released,
                self.screen_w,
                self.screen_h,
            );
        }

        // 0b. Modal Dialog (`Layer 5`) intercepts all mouse input when active.
        if self.dialog.is_open() {
            let (dirty, res) = self.dialog.handle_mouse(
                mouse.x,
                mouse.y,
                just_pressed,
                mouse.left,
                just_released,
                self.screen_w,
                self.screen_h,
            );
            if let Some(r) = res {
                self.handle_dialog_result(r);
            }
            return dirty;
        }

        // 0c. Right-click Context Menu (`Layer 4`) when open.
        if self.context_menu.is_open() {
            if just_pressed {
                match self.context_menu.handle_click(mouse.x, mouse.y) {
                    ContextMenuClick::Command(cmd) => {
                        self.run_context_command(cmd);
                        return true;
                    }
                    ContextMenuClick::ConsumedInside => return false,
                    ContextMenuClick::Outside => return true,
                }
            }
            if just_right_pressed {
                let _ = self.context_menu.close();
            } else {
                return self.context_menu.on_mouse_move(mouse.x, mouse.y);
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

        // 1. Ongoing window move/resize drag.
        if self.wm.is_dragging() {
            let _ = self.dock_preview.dismiss(tick);
            let (dirty, _, actions) =
                self.wm
                    .handle_mouse(mouse, just_pressed, just_right_pressed, wa, tick);
            self.process_actions(actions);
            return dirty;
        }

        // 2. Ongoing desktop pointer capture (future marquee drag).
        if self.surface.is_pointer_captured() {
            let _ = self.dock_preview.dismiss(tick);
            let (dirty, actions) = self.surface.onMouse(mouse, just_pressed, just_right_pressed);
            self.process_actions(actions);
            return dirty;
        }

        // 2b. Track Dockbar Hover Preview (`Layer 4`) on pointer movement & clicks when Start Menu is closed.
        let entries = self.wm.taskbar_entries();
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
            if self.dock_preview.on_mouse_move(
                mouse.x,
                mouse.y,
                hovered_pill,
                self.panel.mode(),
                self.screen_w,
                self.screen_h,
                tick,
            ) {
                preview_dirty = true;
            }
        }

        // 3. Check Start Menu (`Layer 4`) and `ARTAN OS` Brand Button first!
        let mut menu_closed_dirty = preview_dirty;
        if just_pressed {
            let pills = self
                .panel
                .all_pill_rects(self.screen_w, self.screen_h, &entries);
            self.wm.sync_pill_rects(&pills);

            let phit = self
                .panel
                .hit_test(mouse.x, mouse.y, self.screen_w, self.screen_h, &entries);

            if phit == PanelHit::BrandButton {
                let _ = self.dock_preview.dismiss(tick);
                let _ = self.calendar_popup.close();
                let _ = self.quick_settings.close();
                self.start_menu.toggle(tick);
                return true;
            }
            if phit == PanelHit::Clock {
                let _ = self.dock_preview.dismiss(tick);
                self.start_menu.close(tick);
                let _ = self.quick_settings.close();
                self.calendar_popup.toggle();
                return true;
            }
            if phit == PanelHit::QuickTray {
                let _ = self.dock_preview.dismiss(tick);
                self.start_menu.close(tick);
                let _ = self.calendar_popup.close();
                self.quick_settings.toggle();
                return true;
            }

            if self.calendar_popup.is_open() {
                match self.calendar_popup.handle_click(
                    mouse.x,
                    mouse.y,
                    self.panel.mode(),
                    self.panel.floating(),
                    self.screen_w,
                    self.screen_h,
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
                ) {
                    QuickSettingsClick::Consumed => return true,
                    QuickSettingsClick::Action {
                        action,
                        close_popup,
                    } => {
                        if close_popup {
                            let _ = self.quick_settings.close();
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
                | PanelHit::Clock
                | PanelHit::QuickTray => {}
                PanelHit::PanelBackground => {
                    let _ = self.dock_preview.dismiss(tick);
                    return menu_closed_dirty;
                }
                PanelHit::QuickLaunch(kind) => {
                    let _ = self.dock_preview.dismiss(tick);
                    self.spawn_builtin(kind);
                    return true;
                }
                PanelHit::WindowPill(wid) => {
                    let _ = self.dock_preview.dismiss(tick);
                    let actions = self.wm.toggle_taskbar_pill(wid, wa);
                    self.process_actions(actions);
                    return true;
                }
                PanelHit::CyclePanelMode => {
                    let _ = self.dock_preview.dismiss(tick);
                    let next = self.panel.mode().cycle_next();
                    self.set_panel_mode(next);
                    return true;
                }
            }
        } else if (mouse.left || just_released) && self.start_menu.is_search_dragging() {
            return self.start_menu.handle_search_drag(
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
            if self.calendar_popup.close() || self.quick_settings.close() {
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
                if self.start_menu.on_mouse_move(mouse.x, mouse.y, pmode, pfloat, self.screen_w, self.screen_h) {
                    hover_dirty = true;
                }
                if self.start_menu.bounds(pmode, pfloat, self.screen_w, self.screen_h).contains(mouse.x, mouse.y) {
                    popup_consumed_hover = true;
                }
            }
            if !popup_consumed_hover && self.calendar_popup.is_open() {
                if self.calendar_popup.on_mouse_move(mouse.x, mouse.y, pmode, pfloat, self.screen_w, self.screen_h) {
                    hover_dirty = true;
                }
                if self.calendar_popup.contains(mouse.x, mouse.y, pmode, pfloat, self.screen_w, self.screen_h) {
                    popup_consumed_hover = true;
                }
            }
            if !popup_consumed_hover && self.quick_settings.is_open() {
                let tray_anchor = self.panel.tray_rect(self.screen_w, self.screen_h);
                if self.quick_settings.on_mouse_move(mouse.x, mouse.y, pmode, pfloat, tray_anchor, self.screen_w, self.screen_h) {
                    hover_dirty = true;
                }
                if self.quick_settings.contains(mouse.x, mouse.y, pmode, pfloat, tray_anchor, self.screen_w, self.screen_h) {
                    popup_consumed_hover = true;
                }
            }
            if popup_consumed_hover {
                if self.hovered_panel != PanelHit::Outside {
                    self.hovered_panel = PanelHit::Outside;
                    hover_dirty = true;
                }
                if self.wm.clear_hover() {
                    hover_dirty = true;
                }
                if self.surface.clear_hover() {
                    hover_dirty = true;
                }
                return hover_dirty;
            }

            // 3b. Layer 3 panels (`Artan`, Clock, Quick Tray, Mode pill, Pinned icons, Window pills).
            let phit = self.panel.hit_test(mouse.x, mouse.y, self.screen_w, self.screen_h, &entries);
            if phit != self.hovered_panel {
                self.hovered_panel = phit;
                hover_dirty = true;
            }
            if phit != PanelHit::Outside {
                if self.wm.clear_hover() {
                    hover_dirty = true;
                }
                if self.surface.clear_hover() {
                    hover_dirty = true;
                }
                return hover_dirty;
            }
            menu_closed_dirty = hover_dirty;
        }

        // 4. Hit-test visible windows (`Layer 2`).
        let (win_dirty, hit_window, actions) =
            self.wm
                .handle_mouse(mouse, just_pressed, just_right_pressed, wa, tick);
        if hit_window {
            let cleared_surf = self.surface.clear_hover();
            self.process_actions(actions);
            return win_dirty || menu_closed_dirty || cleared_surf;
        }

        // 5. Missed Panels and Windows -> event landed on `DesktopSurface` (`Layer 1`)!
        let mut desktop_dirty = menu_closed_dirty;
        if just_pressed || just_right_pressed {
            if self.focus_desktop() {
                desktop_dirty = true;
            }
        }
        if just_right_pressed {
            let on_shortcut = self.surface.select_on_right_click(mouse.x, mouse.y);
            self.open_desktop_context_menu(mouse.x, mouse.y, on_shortcut);
            return true;
        }
        let (surf_dirty, surf_actions) =
            self.surface
                .onMouse(mouse, just_pressed, just_right_pressed);
        self.process_actions(surf_actions);
        desktop_dirty || surf_dirty
    }

    fn open_desktop_context_menu(&mut self, mx: i32, my: i32, on_shortcut: bool) {
        let mut items = Vec::new();
        if on_shortcut || self.surface.has_selection() {
            items.push(ContextMenuItem::Action {
                icon: IconId::ArtanLogo,
                label: String::from("Open Selected Shortcuts"),
                action: ContextMenuCommand::OpenSelectedShortcuts,
            });
            items.push(ContextMenuItem::Separator);
        }
        items.push(ContextMenuItem::Action {
            icon: IconId::Terminal,
            label: String::from("Open Terminal"),
            action: ContextMenuCommand::Desktop(DesktopAction::SpawnApp(BuiltinAppKind::Terminal)),
        });
        items.push(ContextMenuItem::Action {
            icon: IconId::FileManager,
            label: String::from("Open File Manager"),
            action: ContextMenuCommand::Desktop(DesktopAction::SpawnApp(BuiltinAppKind::FileManager)),
        });
        items.push(ContextMenuItem::Action {
            icon: IconId::Settings,
            label: String::from("Appearance & Settings"),
            action: ContextMenuCommand::Desktop(DesktopAction::SpawnApp(BuiltinAppKind::Appearance)),
        });
        items.push(ContextMenuItem::Separator);
        items.push(ContextMenuItem::Action {
            icon: IconId::Display,
            label: String::from("Toggle Theme"),
            action: ContextMenuCommand::ToggleTheme,
        });
        items.push(ContextMenuItem::Action {
            icon: IconId::UiKit,
            label: String::from("Toggle Floating Panel"),
            action: ContextMenuCommand::ToggleFloatingPanel,
        });
        items.push(ContextMenuItem::Action {
            icon: IconId::Folder,
            label: String::from("Arrange Desktop Icons"),
            action: ContextMenuCommand::ResetDesktopShortcuts,
        });
        items.push(ContextMenuItem::Separator);
        items.push(ContextMenuItem::Action {
            icon: IconId::Lock,
            label: String::from("Lock Session"),
            action: ContextMenuCommand::Desktop(DesktopAction::LockSession),
        });
        items.push(ContextMenuItem::Action {
            icon: IconId::Info,
            label: String::from("About Artan OS"),
            action: ContextMenuCommand::ShowAboutDialog,
        });
        self.context_menu
            .open_at(mx, my, self.screen_w, self.screen_h, items);
    }

    fn run_context_command(&mut self, cmd: ContextMenuCommand) {
        match cmd {
            ContextMenuCommand::Desktop(action) => self.process_actions(vec![action]),
            ContextMenuCommand::OpenSelectedShortcuts => {
                let acts = self.surface.launch_selected();
                self.process_actions(acts);
            }
            ContextMenuCommand::ResetDesktopShortcuts => {
                self.surface.reset_shortcuts();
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
                self.show_dialog(DialogRequest::Message {
                    tag: String::from("about"),
                    tone: DialogTone::Info,
                    title: String::from("About Artan OS"),
                    body: alloc::format!(
                        "Artan OS 64-bit (Artan UI)\nBare-metal UEFI + Rust Kernel\nActive User: {} ({})",
                        u.display_name,
                        u.role.label()
                    ),
                });
            }
        }
    }

    /// Composes the 5-layer cursor-free desktop frame:
    /// `Wallpaper (L0) -> DesktopSurface (L1) -> Windows (L2) -> Panels (L3) -> DockPreview & StartMenu (L4)`.
    pub fn render_scene(&mut self, comp: &mut Compositor, tick: u64) {
        comp.restore_wallpaper();
        self.surface.onRender(comp, &self.theme, tick);

        let preview_wid = self
            .task_switcher
            .selected_window_id()
            .or_else(|| self.dock_preview.visible_window_id());
        self.wm.render_windows(comp, &self.theme, tick, preview_wid);

        let entries = self.wm.taskbar_entries();
        self.panel.render(
            comp,
            &self.theme,
            self.brand_icon.as_ref(),
            &entries,
            self.start_menu.is_open(),
            self.calendar_popup.is_open(),
            self.quick_settings.is_open(),
            self.dock_preview.hovered_pill_id(),
            self.hovered_panel,
        );

        let preview_thumb = self
            .dock_preview
            .render_window_id()
            .and_then(|id| self.wm.preview_thumbnail(id));
        self.dock_preview.render(
            comp,
            &self.theme,
            self.panel.mode(),
            &entries,
            preview_thumb,
            tick,
        );
        self.start_menu
            .render(comp, &self.theme, self.panel.mode(), self.panel.floating(), tick);
        self.calendar_popup
            .render(comp, &self.theme, self.panel.mode(), self.panel.floating());
        let tray_anchor = self.panel.tray_rect(self.screen_w, self.screen_h);
        self.quick_settings.render(
            comp,
            &self.theme,
            self.panel.mode(),
            self.panel.floating(),
            tray_anchor,
        );
        self.context_menu.render(comp, &self.theme);
        self.task_switcher.render(
            comp,
            &self.theme,
            |id| self.wm.preview_thumbnail(id),
            tick,
        );
        self.dialog.render(comp, &self.theme, tick);
        self.lock_screen.render(comp, &self.theme, tick);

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
