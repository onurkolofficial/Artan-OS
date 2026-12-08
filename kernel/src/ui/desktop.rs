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
use crate::serial_println;
use crate::ui::apps;
use crate::ui::compositor::{Compositor, CursorShape};
use crate::ui::dock_preview::{DockPreview, DockPreviewClick};
use crate::ui::image::ImageBuffer;
use crate::ui::lifecycle::{BuiltinAppKind, DesktopAction};
use crate::ui::panel::{PanelHit, PanelManager, PanelMode};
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
    dock_preview: DockPreview,
    task_switcher: TaskSwitcher,
    pending_wallpaper_sync: Option<Option<String>>,
    prev_left_btn: bool,
    prev_right_btn: bool,
    term_instances: u32,
    fm_instances: u32,
    mon_instances: u32,
    set_instances: u32,
    uikit_instances: u32,
}

impl ArtanDesktop {
    /// Initializes persistent `DesktopConfig`, Light/Dark theme, panels, Start Menu, and initial windows.
    pub fn new(screen_w: i32, screen_h: i32) -> Self {
        let config = DesktopConfig::load();
        let theme = ArtanTheme::for_mode(config.theme_mode);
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

        let mut panel = PanelManager::new(config.panel_floating);
        if panel.mode() != config.panel_mode {
            panel.set_mode(config.panel_mode);
        }
        let wa = panel.work_area(screen_w, screen_h);
        let surface = DesktopSurface::new(wa);
        let wm = WindowManager::new();
        let start_menu = StartMenu::new();
        let dock_preview = DockPreview::new();
        let task_switcher = TaskSwitcher::new();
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
            dock_preview,
            task_switcher,
            pending_wallpaper_sync: initial_wp,
            prev_left_btn: false,
            prev_right_btn: false,
            term_instances: 0,
            fm_instances: 0,
            mon_instances: 0,
            set_instances: 0,
            uikit_instances: 0,
        };

        // Compute clean default startup layout inside the active `WorkArea`.
        let right_col_w = 456.min(wa.w / 2 - 24);
        let right_col_x = (wa.right() - right_col_w - 16).max(400);
        let term_w = (right_col_x - wa.x - 30).max(460);
        let term_h = (wa.h - 32).max(300);

        let mon_h = 264.min((wa.h - 44) / 2);
        let fm_y = wa.y + 16 + mon_h + 14;
        let fm_h = (wa.bottom() - fm_y - 16).max(240);

        desktop.term_instances += 1;
        let (term_id, mut init_actions) = desktop.wm.spawn_window(
            apps::create_builtin_app(BuiltinAppKind::Terminal, desktop.term_instances),
            Rect::new(wa.x + 16, wa.y + 16, term_w, term_h),
            true,
            wa,
        );

        desktop.fm_instances += 1;
        let (_, a2) = desktop.wm.spawn_window(
            apps::create_builtin_app(BuiltinAppKind::FileManager, desktop.fm_instances),
            Rect::new(right_col_x, fm_y, right_col_w, fm_h),
            false,
            wa,
        );
        init_actions.extend(a2);

        desktop.mon_instances += 1;
        let (_, a3) = desktop.wm.spawn_window(
            apps::create_builtin_app(BuiltinAppKind::SystemMonitor, desktop.mon_instances),
            Rect::new(right_col_x, wa.y + 16, right_col_w, mon_h),
            false,
            wa,
        );
        init_actions.extend(a3);

        init_actions.extend(desktop.wm.focus_window(term_id, wa));
        desktop.process_actions(init_actions);
        desktop.sync_surface_focus();

        desktop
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

    /// Toggles the Artan Start Menu open/closed with slide/fade animation.
    pub fn toggle_start_menu(&mut self) {
        let now = timer::ticks();
        let _ = self.dock_preview.dismiss(now);
        self.start_menu.toggle(now);
    }

    /// Returns `true` if any window, ghost, Start Menu, dockbar preview, or Alt+Tab tween is active.
    pub fn has_active_animations(&mut self, now_tick: u64) -> bool {
        self.start_menu.is_animating(now_tick)
            || self.dock_preview.is_animating(now_tick)
            || self.task_switcher.is_animating(now_tick)
            || self.wm.has_active_animations(now_tick)
    }

    /// Spawns a new dynamic window instance for `kind` (focuses existing instance for `Appearance`).
    pub fn spawn_builtin(&mut self, kind: BuiltinAppKind) {
        let wa = self.panel.work_area(self.screen_w, self.screen_h);

        if kind == BuiltinAppKind::Appearance {
            if let Some(existing_id) = self.wm.find_by_app_id("artan.settings") {
                let actions = self.wm.focus_window(existing_id, wa);
                self.process_actions(actions);
                self.sync_surface_focus();
                return;
            }
        }

        let cascade = ((self.wm.window_count() as i32) % 6) * 26;
        let (instance_idx, default_rect) = match kind {
            BuiltinAppKind::Terminal => {
                self.term_instances += 1;
                (
                    self.term_instances,
                    Rect::new(wa.x + 36 + cascade, wa.y + 28 + cascade, 680, 420),
                )
            }
            BuiltinAppKind::FileManager => {
                self.fm_instances += 1;
                (
                    self.fm_instances,
                    Rect::new(wa.x + 120 + cascade, wa.y + 44 + cascade, 480, 380),
                )
            }
            BuiltinAppKind::SystemMonitor => {
                self.mon_instances += 1;
                (
                    self.mon_instances,
                    Rect::new(wa.x + 180 + cascade, wa.y + 40 + cascade, 468, 300),
                )
            }
            BuiltinAppKind::Appearance => {
                self.set_instances += 1;
                (
                    self.set_instances,
                    Rect::new(wa.x + 210 + cascade, wa.y + 38 + cascade, 548, 412),
                )
            }
            BuiltinAppKind::UiKitDemo => {
                self.uikit_instances += 1;
                (
                    self.uikit_instances,
                    Rect::new(wa.x + 170 + cascade, wa.y + 34 + cascade, 544, 416),
                )
            }
        };

        let app = apps::create_builtin_app(kind, instance_idx);
        let (_, actions) = self.wm.spawn_window(app, default_rect, true, wa);
        self.process_actions(actions);
        self.sync_surface_focus();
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

    /// Switches between **Koyu Tema (`Dark`)** and **Aydınlık Tema (`Light`)** live & persists.
    pub fn set_theme_mode(&mut self, mode: ThemeMode, custom_wp_active: bool) {
        if self.theme.mode == mode {
            return;
        }
        self.theme = ArtanTheme::for_mode(mode);
        self.config.theme_mode = mode;
        let saved = self.config.save();
        serial_println!(
            "[THEME] Switched theme -> '{}' ({}, persisted={}).",
            mode.as_cfg_str(),
            mode.label_tr(),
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
                DesktopAction::RunElfInTerminal { path, args } => {
                    let wa = self.panel.work_area(self.screen_w, self.screen_h);
                    let (handled, more) =
                        self.wm
                            .run_elf_in_existing_terminal(&path, &args, &self.theme, wa);
                    queue.extend(more);
                    if !handled {
                        self.spawn_builtin(BuiltinAppKind::Terminal);
                        let (_, more2) =
                            self.wm
                                .run_elf_in_existing_terminal(&path, &args, &self.theme, wa);
                        queue.extend(more2);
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

    /// Appends asynchronous Ring 3 / background console output to an open `TerminalApp`.
    pub fn push_async_output(&mut self, msg: &str) {
        let _ = self.wm.push_async_output(msg, &self.theme);
    }

    /// Routes keyboard input (`Alt+Tab` live preview switcher, `Esc`, `Tab`, and focused window input).
    pub fn handle_key(&mut self, ch: char) -> bool {
        let now = timer::ticks();
        let wa = self.panel.work_area(self.screen_w, self.screen_h);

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

        if ch == '\x1b' && self.start_menu.is_open() {
            self.start_menu.close(now);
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
        let just_right_pressed = mouse.right && !self.prev_right_btn;
        self.prev_left_btn = mouse.left;
        self.prev_right_btn = mouse.right;

        let wa = self.panel.work_area(self.screen_w, self.screen_h);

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
                self.start_menu.toggle(tick);
                return true;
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
                        return false;
                    }
                    StartMenuClick::ClickedOutside => {
                        self.start_menu.close(tick);
                        menu_closed_dirty = true;
                    }
                }
            }

            match phit {
                PanelHit::Outside | PanelHit::BrandButton => {}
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
                PanelHit::CycleMode => {
                    let _ = self.dock_preview.dismiss(tick);
                    let next = self.panel.mode().next();
                    self.set_panel_mode(next);
                    return true;
                }
            }
        } else if just_right_pressed {
            if self.dock_preview.dismiss(tick) {
                menu_closed_dirty = true;
            }
            if self.start_menu.is_open() {
                self.start_menu.close(tick);
                menu_closed_dirty = true;
            }
        }

        // 4. Hit-test visible windows (`Layer 2`).
        let (win_dirty, hit_window, actions) =
            self.wm
                .handle_mouse(mouse, just_pressed, just_right_pressed, wa, tick);
        if hit_window {
            self.process_actions(actions);
            return win_dirty || menu_closed_dirty;
        }

        // 5. Missed Panels and Windows -> event landed on `DesktopSurface` (`Layer 1`)!
        let mut desktop_dirty = menu_closed_dirty;
        if just_pressed || just_right_pressed {
            if self.focus_desktop() {
                desktop_dirty = true;
            }
        }
        let (surf_dirty, surf_actions) =
            self.surface
                .onMouse(mouse, just_pressed, just_right_pressed);
        self.process_actions(surf_actions);
        desktop_dirty || surf_dirty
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
            self.dock_preview.hovered_pill_id(),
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
        self.task_switcher.render(
            comp,
            &self.theme,
            |id| self.wm.preview_thumbnail(id),
            tick,
        );
    }
}
