//! # System Settings Application Window Bridge (`src/app.rs`)

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::{available_locales, LocaleCatalog, LocaleInfo};
use libartan::{get_sysinfo, SystemInfoSnapshot};
use libartan_ui::{
    AppHandler, AppRouter, ArtanWindow, Canvas, Color, ColorPicker, CsdState, DragRegionState,
    GridView, PointerEvent, ScrollState, SelectBox, TextInput, Theme, UiState, ViewTree,
    WidgetEvent, WindowConfig,
};

use crate::data::storage_scanner::{StorageScanState, StorageVolumeInfo};
use crate::layouts::settings_layout::SettingsLayout;
use crate::models::settings_model::*;

pub(crate) struct SettingsWindow {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) loc: LocaleCatalog,
    pub(crate) locales: Vec<LocaleInfo>,
    pub(crate) page: usize,
    pub(crate) sub_screen: SubScreen,
    pub(crate) sub_hide_sidebar: bool,
    pub(crate) router: AppRouter<SettingsRoute>,
    pub(crate) tree: ViewTree,
    pub(crate) cfg: Vec<(String, String)>,
    pub(crate) raw_cfg: String,
    pub(crate) audio_vol: u8,
    pub(crate) audio_muted: bool,
    pub(crate) mixer_channels: Vec<(u32, String, u8, bool, bool)>,
    pub(crate) display_info: String,
    pub(crate) audio_info: String,
    pub(crate) hw_tabs: Vec<Vec<String>>,
    pub(crate) net_lines: Vec<String>,
    pub(crate) ndp_lines: Vec<String>,
    pub(crate) ca_lines: Vec<String>,
    pub(crate) bt_lines: Vec<String>,
    pub(crate) last_sync_ms: u64,
    pub(crate) status: String,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) search: TextInput,
    pub(crate) home_scroll: ScrollState,
    pub(crate) page_scroll: ScrollState,
    pub(crate) sidebar_scroll: ScrollState,
    pub(crate) wallpaper_grid: GridView,
    pub(crate) wallpaper_paths: Vec<String>,
    pub(crate) wallpapers_loaded: bool,
    pub(crate) accent_picker: ColorPicker,
    pub(crate) accent_last_apply_ms: u64,
    pub(crate) slider_last_apply_ms: u64,
    pub(crate) active_slider_id: Option<u32>,
    pub(crate) active_slider_val: i32,
    pub(crate) res_select: SelectBox,
    pub(crate) tz_select: SelectBox,
    pub(crate) drive_select: SelectBox,
    pub(crate) storage_volumes: Vec<StorageVolumeInfo>,
    pub(crate) storage_scan: StorageScanState,
    pub(crate) anim_tick_ms: u64,
    pub(crate) disp_modes: Vec<String>,
    pub(crate) disp_native: String,
    pub(crate) disp_layout: u8, // 0 = Single, 1 = Extend, 2 = Mirror
    pub(crate) disp_second: bool,
    pub(crate) disp_second_left: bool,
    pub(crate) disp_primary: u8,
    pub(crate) disp_mon1_res: String,
    pub(crate) disp_mon2_res: String,
    pub(crate) mon_drag_idx: Option<u8>,
    pub(crate) mon_drag_start_x: i32,
    pub(crate) mon_drag_dx: i32,
    pub(crate) mount_lines: Vec<String>,
    pub(crate) sec_lines: Vec<String>,
    pub(crate) trash_items: usize,
    pub(crate) trash_bytes: u64,
    pub(crate) sys_snap: Option<SystemInfoSnapshot>,
    pub(crate) app_search: TextInput,
    pub(crate) apps: Vec<AppRecord>,
    pub(crate) apps_loaded: bool,
    pub(crate) selected_app_id: String,
    pub(crate) selected_app_data_bytes: u64,
    pub(crate) selected_app_cache_bytes: u64,
    pub(crate) users: Vec<UserRecord>,
    pub(crate) users_loaded: bool,
    pub(crate) selected_user: String,
    pub(crate) pending_new_user: String,
    pub(crate) blocked_notif_apps: Vec<String>,
    pub(crate) blocked_loc_apps: Vec<String>,
    pub(crate) perm_overrides: Vec<(String, String, bool)>,
    pub(crate) wifi_profiles: Vec<WifiProfileRecord>,
    pub(crate) selected_wifi_ssid: String,
    pub(crate) backup_status: BackupStatusRecord,
    pub(crate) backup_snapshots: Vec<BackupSnapshotRecord>,
    pub(crate) backup_create_full: bool,
    pub(crate) selected_backup_id: String,
    pub(crate) update_status: UpdateStatusRecord,
    pub(crate) update_history: Vec<UpdateHistoryRecord>,
}

impl SettingsWindow {
    pub(crate) fn new(initial_args: &str) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.settings");
        let status = loc.tr("settings.status.synced", "Settings synced with Artan OS");
        let mut search = TextInput::new(&loc.tr(
            "settings.search.placeholder",
            "Search settings...",
        ))
        .with_max_len(64);
        search.leading_icon = Some("search");
        search.show_clear_btn = true;

        let mut app_search = TextInput::new(&loc.tr(
            "settings.apps.search_placeholder",
            "Search applications...",
        ))
        .with_max_len(64);
        app_search.leading_icon = Some("search");
        app_search.show_clear_btn = true;

        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            loc,
            locales: available_locales(),
            page: PAGE_HOME,
            sub_screen: SubScreen::None,
            sub_hide_sidebar: false,
            router: AppRouter::new(SettingsRoute::new(PAGE_HOME, SubScreen::None)),
            tree: ViewTree::new(),
            cfg: Vec::new(),
            raw_cfg: String::new(),
            audio_vol: 80,
            audio_muted: false,
            mixer_channels: Vec::new(),
            display_info: String::from("1280x720"),
            audio_info: String::from("Hardware DMA Audio"),
            hw_tabs: Vec::new(),
            net_lines: Vec::new(),
            ndp_lines: Vec::new(),
            ca_lines: Vec::new(),
            bt_lines: Vec::new(),
            last_sync_ms: 0,
            status,
            width: 1060,
            height: 650,
            search,
            home_scroll: ScrollState::new(),
            page_scroll: ScrollState::new(),
            sidebar_scroll: ScrollState::new(),
            wallpaper_grid: GridView::new().with_cell_size(132, 92, 10),
            wallpaper_paths: Vec::new(),
            wallpapers_loaded: false,
            accent_picker: ColorPicker::from_rgb24(0x38BDF8),
            accent_last_apply_ms: 0,
            slider_last_apply_ms: 0,
            active_slider_id: None,
            active_slider_val: 0,
            res_select: SelectBox::new(1),
            tz_select: SelectBox::new(4),
            drive_select: SelectBox::new(0),
            storage_volumes: Vec::new(),
            storage_scan: StorageScanState::new(),
            anim_tick_ms: 0,
            disp_modes: vec![
                String::from("1024x768"),
                String::from("1280x720"),
                String::from("1366x768"),
                String::from("1440x900"),
                String::from("1600x900"),
                String::from("1920x1080"),
            ],
            disp_native: String::from("1280x720"),
            disp_layout: 0,
            disp_second: false,
            disp_second_left: false,
            disp_primary: 1,
            disp_mon1_res: String::from("1280x720"),
            disp_mon2_res: String::from("1280x720"),
            mon_drag_idx: None,
            mon_drag_start_x: 0,
            mon_drag_dx: 0,
            mount_lines: Vec::new(),
            sec_lines: Vec::new(),
            trash_items: 0,
            trash_bytes: 0,
            sys_snap: get_sysinfo(),
            app_search,
            apps: Vec::new(),
            apps_loaded: false,
            selected_app_id: String::new(),
            selected_app_data_bytes: 0,
            selected_app_cache_bytes: 0,
            users: Vec::new(),
            users_loaded: false,
            selected_user: String::new(),
            pending_new_user: String::new(),
            blocked_notif_apps: Vec::new(),
            blocked_loc_apps: Vec::new(),
            perm_overrides: Vec::new(),
            wifi_profiles: Vec::new(),
            selected_wifi_ssid: String::new(),
            backup_status: BackupStatusRecord::default(),
            backup_snapshots: Vec::new(),
            backup_create_full: false,
            selected_backup_id: String::new(),
            update_status: UpdateStatusRecord::default(),
            update_history: Vec::new(),
        };
        s.rebuild_layout();
        s.reload();
        s.sync_accent_from_cfg();
        s.refresh_hw_status();
        let _ = s.handle_launch_args(initial_args);
        s
    }


    pub(crate) fn rebuild_layout(&mut self) {
        let hide_sb = self.is_sidebar_hidden();
        SettingsLayout::build(&mut self.tree, self.width, self.height, self.page, hide_sb);
    }
}

impl AppHandler for SettingsWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        self.rebuild_layout();
        win.setTitle(&self.loc.tr("settings.title", "System Settings"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
        self.rebuild_layout();
        self.home_scroll.clamp();
        self.page_scroll.clamp();
        self.sidebar_scroll.clamp();
    }

    fn onThemeChanged(&mut self, _win: &mut ArtanWindow) {
        self.reload();
    }

    fn onFontChanged(&mut self, _win: &mut ArtanWindow) {
        self.reload();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.locales = available_locales();
        self.reload();
        self.update_search_placeholder();
        self.app_search.placeholder = self
            .loc
            .tr("settings.apps.search_placeholder", "Search applications...");
        if self.apps_loaded {
            self.refresh_apps();
        }
        win.setTitle(&self.loc.tr("settings.title", "System Settings"));
        self.status = self
            .loc
            .tr("settings.status.synced", "Settings synced with Artan OS");
    }

    fn onResume(&mut self, _win: &mut ArtanWindow) {
        let _ = self.reload();
    }

    fn onOpenArgs(&mut self, _win: &mut ArtanWindow, args: &str) -> bool {
        self.handle_launch_args(args)
    }

    fn onDialogResult(
        &mut self,
        win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        color_rgb: u32,
        value: &str,
    ) -> bool {
        self.handle_dialog_result(win, tag, accepted, color_rgb, value)
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.dispatch_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(
        &mut self,
        _win: &mut ArtanWindow,
        x: i32,
        y: i32,
        delta_y: i32,
    ) -> bool {
        if delta_y == 0 {
            return false;
        }
        if self.page == PAGE_HOME {
            let vp = self.home_viewport_rect();
            if vp.contains(x, y) {
                return self.home_scroll.scroll_wheel(delta_y, 48);
            }
            return false;
        }
        if !self.is_sidebar_hidden() {
            let sidebar_nav = self.sidebar_nav_rect();
            if sidebar_nav.contains(x, y) {
                return self.sidebar_scroll.scroll_wheel(delta_y, 40);
            }
        }
        let page_vp = self.page_viewport_rect();
        if page_vp.contains(x, y) {
            return self.page_scroll.scroll_wheel(delta_y, 48);
        }
        false
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if (self.page == PAGE_APPS || self.page == PAGE_PERMISSIONS)
            && self.sub_screen == SubScreen::None
            && self.app_search.focused
        {
            match self.app_search.handle_key_ex(None, ch) {
                WidgetEvent::TextChanged => {
                    self.page_scroll.offset = 0;
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }
        if !self.search.focused {
            return false;
        }
        let rect = self.active_search_rect();
        match self.search.handle_key_ex(Some(rect), ch) {
            WidgetEvent::TextChanged => {
                self.reset_search_scrolls();
                true
            }
            WidgetEvent::Submitted => {
                self.submit_search();
                true
            }
            ev => ev.is_dirty(),
        }
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, uptime: u64) -> bool {
        self.anim_tick_ms = uptime;
        let interactive_busy = self.active_slider_id.is_some()
            || self.mon_drag_idx.is_some()
            || self.res_select.open
            || self.tz_select.open
            || self.drive_select.open;

        let mut dirty = false;
        if self.page == PAGE_STORAGE
            && self.sub_screen == SubScreen::None
            && self.storage_scan.scanning
            && !self.drive_select.open
            && uptime.saturating_sub(self.storage_scan.last_tick_ms) >= 60
        {
            self.storage_scan.last_tick_ms = uptime;
            if self.step_storage_scan(4) {
                dirty = true;
            }
        }

        let live_telemetry_page = matches!(self.page, PAGE_POWER | PAGE_LOCATION | PAGE_SOUND);
        if live_telemetry_page
            && !interactive_busy
            && uptime.saturating_sub(self.last_sync_ms) >= 5000
        {
            self.last_sync_ms = uptime;
            if self.reload() {
                dirty = true;
            }
        }
        dirty
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        // Keep background 100% transparent so Ring 0 frosted-glass blur & window opacity shine cleanly!
        canvas.clear(Color::TRANSPARENT);

        self.draw_topbar(canvas, theme);

        if self.page == PAGE_HOME {
            self.draw_home(canvas, theme);
        } else {
            if !self.is_sidebar_hidden() {
                self.draw_sidebar(canvas, theme);
            }
            self.draw_page(canvas, theme);
        }

        self.draw_status_footer(canvas, theme);
    }
}

/// Convenience constructor used by the app entry point.

pub fn run(args: &str) -> i32 {
    libartan_ui::ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.settings",
            title: "System Settings",
            width: 1060,
            height: 650,
            min_width: 760,
            min_height: 500,
        },
        SettingsWindow::new(args),
    )
}
