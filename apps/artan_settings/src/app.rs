//! Main Artan Settings window shell: lifecycle, navigation, top bar, search, and event routing.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::{available_locales, LocaleCatalog, LocaleInfo};
use libartan::{
    cursor_kind, exec_shell, get_sysinfo, image_decode, is_image_extension, list_dir_entries,
    query_hw, sys_config, SystemInfoSnapshot,
};
use libartan_ui::{
    draw_outline_icon, AppHandler, ArtanWindow, Canvas, Color, ColorPicker, CsdState,
    DragRegionState, GridItem, GridView, IconId, PointerEvent, Rect, ScrollState, SelectBox,
    TextInput, Theme, UiState, WidgetEvent, WindowConfig, CSD_HEADER_H,
};

use crate::model::*;

pub(crate) const STOR_CAT_COUNT: usize = 9;
pub(crate) const STOR_CAT_APPS: usize = 0;
pub(crate) const STOR_CAT_SYSTEM: usize = 1;
pub(crate) const STOR_CAT_IMAGES: usize = 2;
pub(crate) const STOR_CAT_VIDEOS: usize = 3;
pub(crate) const STOR_CAT_AUDIO: usize = 4;
pub(crate) const STOR_CAT_DOCS: usize = 5;
pub(crate) const STOR_CAT_ARCHIVES: usize = 6;
pub(crate) const STOR_CAT_TEMP: usize = 7;
pub(crate) const STOR_CAT_OTHER: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StorageVolumeInfo {
    pub mount_point: String,
    pub label: String,
    pub fs_kind: String,
    pub writable: bool,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub source: String,
}

pub(crate) struct StorageScanState {
    pub mount_point: String,
    pub queue: VecDeque<(String, u8)>,
    pub other_mount_prefixes: Vec<String>,
    pub scanning: bool,
    pub done: bool,
    pub dirs_scanned: u32,
    pub files_scanned: u32,
    pub cat_bytes: [u64; STOR_CAT_COUNT],
    pub cat_files: [u32; STOR_CAT_COUNT],
    pub total_scanned_bytes: u64,
    pub last_tick_ms: u64,
}

impl StorageScanState {
    pub fn new() -> Self {
        Self {
            mount_point: String::new(),
            queue: VecDeque::new(),
            other_mount_prefixes: Vec::new(),
            scanning: false,
            done: false,
            dirs_scanned: 0,
            files_scanned: 0,
            cat_bytes: [0; STOR_CAT_COUNT],
            cat_files: [0; STOR_CAT_COUNT],
            total_scanned_bytes: 0,
            last_tick_ms: 0,
        }
    }
}

pub(crate) fn format_bytes_human(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        let tenths = (bytes * 10) / (1024 * 1024 * 1024);
        format!("{}.{} GiB", tenths / 10, tenths % 10)
    } else if bytes >= 1024 * 1024 {
        let tenths = (bytes * 10) / (1024 * 1024);
        format!("{}.{} MiB", tenths / 10, tenths % 10)
    } else if bytes >= 1024 {
        let tenths = (bytes * 10) / 1024;
        format!("{}.{} KiB", tenths / 10, tenths % 10)
    } else {
        format!("{} B", bytes)
    }
}

fn parse_entry_size_bytes(size_label: &str) -> u64 {
    let s = size_label.trim();
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    let Ok(n) = digits.parse::<u64>() else {
        return 0;
    };
    let rest = s[digits.len()..].trim().to_ascii_lowercase();
    if rest.starts_with("gb") || rest.starts_with("gib") {
        n.saturating_mul(1024 * 1024 * 1024)
    } else if rest.starts_with("mb") || rest.starts_with("mib") {
        n.saturating_mul(1024 * 1024)
    } else if rest.starts_with("kb") || rest.starts_with("kib") {
        n.saturating_mul(1024)
    } else {
        n
    }
}

fn classify_storage_file(full_path: &str, name: &str) -> usize {
    let path_low = full_path.to_ascii_lowercase();
    let name_low = name.to_ascii_lowercase();
    let ext = name_low.rsplit('.').next().unwrap_or("");

    if path_low.contains("/.trash")
        || path_low.starts_with("/data/temp")
        || path_low.starts_with("/data/logs")
        || path_low.starts_with("/system/logs")
        || matches!(ext, "tmp" | "log" | "trashinfo")
    {
        return STOR_CAT_TEMP;
    }
    if ext == "artapp"
        || path_low.starts_with("/system/apps/")
        || path_low.starts_with("/artan/apps/")
        || path_low.starts_with("/data/apps/")
    {
        return STOR_CAT_APPS;
    }
    if matches!(ext, "artdrv" | "elf" | "efi" | "ttf" | "artloc" | "ca" | "fw" | "cur")
        || path_low.starts_with("/boot/")
        || path_low.starts_with("/efi/")
        || path_low.starts_with("/system/drivers/")
        || path_low.starts_with("/system/fonts/")
        || path_low.starts_with("/system/languages/")
        || path_low.starts_with("/system/security/")
        || path_low.starts_with("/system/ui/")
    {
        return STOR_CAT_SYSTEM;
    }
    if matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tga" | "pnm" | "ppm" | "svg"
    ) {
        return STOR_CAT_IMAGES;
    }
    if matches!(
        ext,
        "avi" | "mp4" | "mkv" | "webm" | "mov" | "mjpeg" | "mjpg" | "y4m" | "artvid"
    ) {
        return STOR_CAT_VIDEOS;
    }
    if matches!(
        ext,
        "mp3" | "ogg" | "wav" | "flac" | "opus" | "aac" | "m4a" | "aiff" | "au" | "artau"
    ) {
        return STOR_CAT_AUDIO;
    }
    if matches!(
        ext,
        "txt"
            | "md"
            | "pdf"
            | "doc"
            | "docx"
            | "xls"
            | "xlsx"
            | "csv"
            | "cfg"
            | "json"
            | "toml"
            | "rs"
            | "py"
            | "c"
            | "h"
            | "sh"
            | "ps1"
            | "artcut"
    ) {
        return STOR_CAT_DOCS;
    }
    if matches!(ext, "zip" | "tar" | "gz" | "bz2" | "xz" | "7z") {
        return STOR_CAT_ARCHIVES;
    }
    STOR_CAT_OTHER
}

pub(crate) struct SettingsWindow {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) loc: LocaleCatalog,
    pub(crate) locales: Vec<LocaleInfo>,
    pub(crate) page: usize,
    pub(crate) sub_screen: SubScreen,
    pub(crate) sub_hide_sidebar: bool,
    pub(crate) history: Vec<(usize, SubScreen)>,
    pub(crate) history_pos: usize,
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
            history: vec![(PAGE_HOME, SubScreen::None)],
            history_pos: 0,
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
        };
        s.reload();
        s.sync_accent_from_cfg();
        s.refresh_hw_status();
        let _ = s.handle_launch_args(initial_args);
        s
    }

    fn dir_size_bytes(dir: &str, depth: usize) -> u64 {
        if depth >= 4 {
            return 0;
        }
        let mut total = 0u64;
        for ent in list_dir_entries(dir) {
            if ent.is_dir {
                let sub = format!("{}/{}", dir.trim_end_matches('/'), ent.name);
                total = total.saturating_add(Self::dir_size_bytes(&sub, depth + 1));
            } else {
                total = total.saturating_add(parse_entry_size_bytes(&ent.size_label));
            }
        }
        total
    }

    pub(crate) fn refresh_selected_app_sizes(&mut self) {
        if self.selected_app_id.is_empty() {
            self.selected_app_data_bytes = 0;
            self.selected_app_cache_bytes = 0;
            return;
        }
        let id = self.selected_app_id.clone();
        self.selected_app_data_bytes = Self::dir_size_bytes(&format!("/Data/Apps/{}", id), 0);
        let c1 = Self::dir_size_bytes(&format!("/Data/Apps/{}/cache", id), 0);
        let c2 = Self::dir_size_bytes(&format!("/Data/Logs/{}", id), 0);
        self.selected_app_cache_bytes = c1.saturating_add(c2);
    }

    pub(crate) fn refresh_apps(&mut self) {
        let raw = exec_shell("artapp list_raw");
        let mut list = Vec::new();
        for line in raw.lines() {
            let Some(rest) = line.trim().strip_prefix("APP|") else {
                continue;
            };
            let cols: Vec<&str> = rest.split('|').collect();
            if cols.len() >= 11 {
                list.push(AppRecord {
                    id: String::from(cols[0]),
                    name: String::from(cols[1]),
                    version: String::from(cols[2]),
                    category: String::from(cols[3]),
                    path: String::from(cols[4]),
                    file_size: cols[5].parse::<u64>().unwrap_or(0),
                    is_critical: cols[6] == "1",
                    running_pid: cols[7].parse::<u64>().unwrap_or(0),
                    permissions: String::from(cols[8]),
                    description: String::from(cols[9]),
                    signature: String::from(cols[10]),
                });
            }
        }
        list.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
        self.apps = list;
        self.apps_loaded = true;
        if !self.selected_app_id.is_empty() {
            self.refresh_selected_app_sizes();
        }
    }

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
        if self.history_pos + 1 < self.history.len() {
            self.history.truncate(self.history_pos + 1);
        }
        if self.page != PAGE_APPS {
            self.history.push((PAGE_APPS, SubScreen::None));
        }
        self.history.push((PAGE_APPS, SubScreen::AppDetail));
        self.history_pos = self.history.len() - 1;
        self.set_page_and_sub(PAGE_APPS, SubScreen::AppDetail);
        true
    }

    pub(crate) fn refresh_notif_policy(&mut self) {
        let raw = exec_shell("notify policy_raw");
        let mut blocked = Vec::new();
        for line in raw.lines() {
            if let Some(id) = line.trim().strip_prefix("BLOCKED|") {
                let clean = id.trim();
                if !clean.is_empty() {
                    blocked.push(String::from(clean));
                }
            }
        }
        self.blocked_notif_apps = blocked;
    }

    pub(crate) fn is_app_notif_allowed(&self, app_id: &str) -> bool {
        !self
            .blocked_notif_apps
            .iter()
            .any(|b| b.eq_ignore_ascii_case(app_id.trim()))
    }

    pub(crate) fn refresh_loc_policy(&mut self) {
        let raw = exec_shell("location policy_raw");
        let mut blocked = Vec::new();
        for line in raw.lines() {
            if let Some(id) = line.trim().strip_prefix("BLOCKED|") {
                let clean = id.trim();
                if !clean.is_empty() {
                    blocked.push(String::from(clean));
                }
            }
        }
        self.blocked_loc_apps = blocked;
    }

    pub(crate) fn is_app_loc_allowed(&self, app_id: &str) -> bool {
        !self
            .blocked_loc_apps
            .iter()
            .any(|b| b.eq_ignore_ascii_case(app_id.trim()))
    }

    pub(crate) fn refresh_users(&mut self) {
        let raw = exec_shell("users list_raw");
        let mut list = Vec::new();
        for line in raw.lines() {
            let Some(rest) = line.trim().strip_prefix("USER|") else {
                continue;
            };
            let cols: Vec<&str> = rest.split('|').collect();
            if cols.len() >= 6 {
                list.push(UserRecord {
                    username: String::from(cols[0]),
                    display_name: String::from(cols[1]),
                    role: String::from(cols[2]),
                    home_dir: String::from(cols[3]),
                    has_password: cols[4] == "1",
                    is_active: cols[5] == "1",
                });
            }
        }
        self.users = list;
        self.users_loaded = true;
    }

    pub(crate) fn selected_user_record(&self) -> Option<&UserRecord> {
        if self.selected_user.is_empty() {
            return None;
        }
        self.users
            .iter()
            .find(|u| u.username.eq_ignore_ascii_case(&self.selected_user))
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
        false
    }

    pub(crate) fn sync_accent_from_cfg(&mut self) {
        let raw = self.get("accent").trim().trim_start_matches('#');
        if raw.len() == 6 {
            if let Ok(rgb) = u32::from_str_radix(raw, 16) {
                self.accent_picker.set_rgb24(rgb & 0x00FF_FFFF);
            }
        }
    }

    pub(crate) fn ensure_wallpapers_loaded(&mut self) {
        if self.wallpapers_loaded {
            return;
        }
        self.wallpapers_loaded = true;
        let mut items = Vec::new();
        let mut paths = Vec::new();

        // Card 0: Artan Procedural signature gradient
        items.push(
            GridItem::swatch(0, self.loc.tr("settings.appearance.procedural", "Artan Default"), Color::rgb(26, 78, 168))
                .with_accent(self.accent_picker.color()),
        );
        paths.push(String::new());

        let entries = list_dir_entries("/System/ui/Wallpapers");
        let mut buf = vec![0u32; 128 * 72];
        let mut idx = 1u32;
        for ent in entries {
            if ent.is_dir || !is_image_extension(&ent.name) {
                continue;
            }
            let full = alloc::format!("/System/ui/Wallpapers/{}", ent.name);
            let short = ent.name.split('.').next().unwrap_or(&ent.name);
            if let Some(meta) = image_decode(&full, 128, 72, &mut buf) {
                let n = (meta.width as usize) * (meta.height as usize);
                if n > 0 && n <= buf.len() {
                    items.push(GridItem::thumb(
                        idx,
                        short,
                        meta.width,
                        meta.height,
                        buf[..n].to_vec(),
                    ));
                    paths.push(full);
                    idx += 1;
                }
            }
            if idx >= 12 {
                break;
            }
        }
        self.wallpaper_paths = paths;
        self.wallpaper_grid.set_items(items);
        self.sync_wallpaper_selection();
    }

    pub(crate) fn active_user_home_dir(&self) -> String {
        let u = self.get("user").trim();
        let uname = if u.is_empty() { "artan" } else { u };
        alloc::format!("/Artan/Users/{}", uname)
    }

    pub(crate) fn add_or_select_custom_wallpaper(&mut self, path: &str) {
        self.ensure_wallpapers_loaded();
        if let Some(pos) = self
            .wallpaper_paths
            .iter()
            .position(|p| p.eq_ignore_ascii_case(path))
        {
            self.wallpaper_grid.selected = Some(pos);
            return;
        }
        let mut buf = vec![0u32; 128 * 72];
        let short = path
            .rsplit('/')
            .next()
            .unwrap_or(path)
            .split('.')
            .next()
            .unwrap_or("Custom");
        let idx = self.wallpaper_paths.len() as u32;
        if let Some(meta) = image_decode(path, 128, 72, &mut buf) {
            let n = (meta.width as usize) * (meta.height as usize);
            if n > 0 && n <= buf.len() {
                self.wallpaper_grid.items.push(GridItem::thumb(
                    idx,
                    short,
                    meta.width,
                    meta.height,
                    buf[..n].to_vec(),
                ));
                self.wallpaper_paths.push(String::from(path));
                self.wallpaper_grid.selected = Some(self.wallpaper_paths.len() - 1);
            }
        }
    }

    pub(crate) fn sync_wallpaper_selection(&mut self) {
        let cur = String::from(self.get("wallpaper").trim());
        if cur.is_empty() || cur.eq_ignore_ascii_case("procedural") {
            self.wallpaper_grid.selected = Some(0);
        } else if let Some(pos) = self
            .wallpaper_paths
            .iter()
            .position(|p| p.eq_ignore_ascii_case(&cur))
        {
            self.wallpaper_grid.selected = Some(pos);
        } else {
            self.add_or_select_custom_wallpaper(&cur);
        }
    }

    pub(crate) fn reload(&mut self) -> bool {
        let raw = sys_config();
        if raw == self.raw_cfg && !self.cfg.is_empty() {
            return false;
        }
        self.raw_cfg = raw;
        self.cfg.clear();
        for line in self.raw_cfg.lines() {
            if let Some((k, v)) = line.split_once('=') {
                self.cfg
                    .push((String::from(k.trim()), String::from(v.trim())));
            }
        }
        self.locales = available_locales();
        if let Ok(v) = self.get("volume").parse::<u8>() {
            self.audio_vol = v.min(100);
        }
        let am = self.get("audio_muted");
        if am == "true" || am == "false" {
            self.audio_muted = am == "true";
        }
        self.mixer_channels.clear();
        for line in libartan::audio_get_mixer().lines() {
            let p: Vec<&str> = line.split('|').collect();
            if p.len() >= 5 {
                if let Ok(id) = p[0].parse::<u32>() {
                    self.mixer_channels.push((
                        id,
                        String::from(p[1]),
                        p[2].parse().unwrap_or(100),
                        p[3] == "1",
                        p[4] == "1",
                    ));
                }
            }
        }
        let tz = self.get_i32("tz_mins", 180);
        self.tz_select.selected = match tz {
            -480 => 0,
            -300 => 1,
            0 => 2,
            60 => 3,
            180 => 4,
            330 => 5,
            540 => 6,
            _ => 4,
        };
        true
    }

    pub(crate) fn refresh_hw_status(&mut self) -> bool {
        let mut changed = false;
        let disp = exec_shell("display");
        for (idx, line) in disp.lines().enumerate() {
            let t = line.trim();
            if idx == 0 && !t.is_empty() && t != self.display_info {
                self.display_info = String::from(t);
                changed = true;
            }
            if let Some(p) = t.find("Native:") {
                let nat = t[p + 7..].split('|').next().unwrap_or("").trim();
                if !nat.is_empty() && nat != self.disp_native {
                    self.disp_native = String::from(nat);
                    changed = true;
                }
            }
            if let Some(p) = t.find("Modes:") {
                let parsed: Vec<String> = t[p + 6..]
                    .split(',')
                    .map(|m| String::from(m.trim()))
                    .filter(|m| !m.is_empty())
                    .collect();
                if !parsed.is_empty() && parsed != self.disp_modes {
                    self.disp_modes = parsed;
                    changed = true;
                }
            }
            if t.starts_with("Topology:") {
                for tok in t.split_whitespace().skip(1) {
                    if let Some((k, v)) = tok.split_once('=') {
                        match k {
                            "layout" => {
                                let l = match v {
                                    "extend" => 1,
                                    "mirror" => 2,
                                    _ => 0,
                                };
                                if l != self.disp_layout {
                                    self.disp_layout = l;
                                    changed = true;
                                }
                            }
                            "primary" => {
                                let pm = if v == "2" { 2 } else { 1 };
                                if pm != self.disp_primary {
                                    self.disp_primary = pm;
                                    changed = true;
                                }
                            }
                            "second" => {
                                let sec = v == "on";
                                if sec != self.disp_second {
                                    self.disp_second = sec;
                                    changed = true;
                                }
                            }
                            "side" => {
                                let left = v == "left";
                                if left != self.disp_second_left {
                                    self.disp_second_left = left;
                                    changed = true;
                                }
                            }
                            "mon1" => {
                                let res = v.split('@').next().unwrap_or("1280x720");
                                if res != self.disp_mon1_res {
                                    self.disp_mon1_res = String::from(res);
                                    changed = true;
                                }
                            }
                            "mon2" => {
                                let res = v.split('@').next().unwrap_or("1280x720");
                                if res != self.disp_mon2_res {
                                    self.disp_mon2_res = String::from(res);
                                    changed = true;
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        if let Some(sel) = self
            .disp_modes
            .iter()
            .position(|m| self.display_info.contains(m.as_str()) || self.disp_mon1_res == *m)
        {
            self.res_select.selected = sel;
        }
        self.sys_snap = get_sysinfo();
        let aud = exec_shell("audio");
        if let Some(first) = aud.lines().next() {
            let t = first.trim();
            if !t.is_empty() && t != self.audio_info {
                self.audio_info = String::from(t);
                changed = true;
            }
        }
        for line in aud.lines() {
            if let Some(p) = line.find("Volume") {
                for tok in line[p..].split(|c: char| !c.is_ascii_digit()) {
                    if let Ok(v) = tok.parse::<u8>() {
                        if v <= 100 {
                            if v != self.audio_vol {
                                self.audio_vol = v;
                                changed = true;
                            }
                            break;
                        }
                    }
                }
            }
            let low = line.to_ascii_lowercase();
            let muted_on = low.contains("muted: true")
                || low.contains("muted: yes")
                || low.contains("muted=true")
                || low.contains("muted=yes");
            let muted_off = low.contains("muted: false")
                || low.contains("muted: no")
                || low.contains("muted=false")
                || low.contains("muted=no");
            if muted_on && !self.audio_muted {
                self.audio_muted = true;
                changed = true;
            } else if muted_off && self.audio_muted {
                self.audio_muted = false;
                changed = true;
            }
        }

        let mut hw_tabs = Vec::with_capacity(4);
        for cat in 0u64..4u64 {
            let raw = query_hw(cat);
            let lines: Vec<String> = raw
                .lines()
                .map(|l| String::from(l.trim_end()))
                .filter(|l| !l.trim().is_empty())
                .collect();
            hw_tabs.push(lines);
        }
        if hw_tabs != self.hw_tabs {
            self.hw_tabs = hw_tabs;
            changed = true;
        }

        let net_raw = exec_shell("net");
        let net_lines: Vec<String> = net_raw
            .lines()
            .map(|l| String::from(l.trim()))
            .filter(|l| !l.is_empty())
            .collect();
        if net_lines != self.net_lines {
            self.net_lines = net_lines;
            changed = true;
        }

        let ndp_raw = exec_shell("net ndp");
        let ndp_lines: Vec<String> = ndp_raw
            .lines()
            .map(|l| String::from(l.trim()))
            .filter(|l| !l.is_empty())
            .collect();
        if ndp_lines != self.ndp_lines {
            self.ndp_lines = ndp_lines;
            changed = true;
        }

        let ca_raw = exec_shell("crypto ca list");
        let ca_lines: Vec<String> = ca_raw
            .lines()
            .map(|l| String::from(l.trim()))
            .filter(|l| !l.is_empty())
            .collect();
        if ca_lines != self.ca_lines {
            self.ca_lines = ca_lines;
            changed = true;
        }

        let bt_raw = exec_shell("bt list");
        let bt_lines: Vec<String> = bt_raw
            .lines()
            .map(|l| String::from(l.trim()))
            .filter(|l| !l.is_empty())
            .collect();
        if bt_lines != self.bt_lines {
            self.bt_lines = bt_lines;
            changed = true;
        }

        let mnt_raw = exec_shell("mount");
        let mount_lines: Vec<String> = mnt_raw
            .lines()
            .map(|l| String::from(l.trim()))
            .filter(|l| !l.is_empty())
            .collect();
        if mount_lines != self.mount_lines {
            self.mount_lines = mount_lines;
            changed = true;
        }

        let mnt_raw_struct = exec_shell("mount raw");
        let mut vols = Vec::new();
        for line in mnt_raw_struct.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("MOUNT|") {
                let p: Vec<&str> = rest.split('|').collect();
                if p.len() >= 7 {
                    vols.push(StorageVolumeInfo {
                        mount_point: String::from(p[0]),
                        label: String::from(p[1]),
                        fs_kind: String::from(p[2]),
                        writable: p[3] == "rw",
                        total_bytes: p[4].parse::<u64>().unwrap_or(0),
                        free_bytes: p[5].parse::<u64>().unwrap_or(0),
                        source: String::from(p[6]),
                    });
                }
            }
        }
        if vols.is_empty() {
            vols.push(StorageVolumeInfo {
                mount_point: String::from("/"),
                label: String::from("ARTAN_OS"),
                fs_kind: String::from("AFS"),
                writable: true,
                total_bytes: 192 * 1024 * 1024,
                free_bytes: 128 * 1024 * 1024,
                source: String::from("AHCI SATA"),
            });
        }
        if vols != self.storage_volumes {
            self.storage_volumes = vols;
            if self.drive_select.selected >= self.storage_volumes.len() {
                self.drive_select.selected = 0;
            }
            changed = true;
        }

        let sec_raw = exec_shell("secinfo");
        let sec_lines: Vec<String> = sec_raw
            .lines()
            .map(|l| String::from(l.trim()))
            .filter(|l| !l.is_empty())
            .collect();
        if sec_lines != self.sec_lines {
            self.sec_lines = sec_lines;
            changed = true;
        }

        let trash_dir = alloc::format!("{}/.Trash", self.active_user_home_dir());
        let mut t_cnt = 0usize;
        let mut t_bytes = 0u64;
        for ent in list_dir_entries(&trash_dir) {
            if !ent.name.ends_with(".trashinfo") {
                t_cnt += 1;
                let s = ent.size_label.trim();
                let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(n) = digits.parse::<u64>() {
                    let mult = if s.ends_with("MB") || s.ends_with("MiB") {
                        1024 * 1024
                    } else if s.ends_with("KB") || s.ends_with("KiB") {
                        1024
                    } else {
                        1
                    };
                    t_bytes = t_bytes.saturating_add(n.saturating_mul(mult));
                }
            }
        }
        if t_cnt != self.trash_items || t_bytes != self.trash_bytes {
            self.trash_items = t_cnt;
            self.trash_bytes = t_bytes;
            changed = true;
        }
        changed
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

    pub(crate) fn apply(&mut self, cmd: &str) {
        let out = exec_shell(cmd);
        let fallback = self.loc.tr("settings.status.updated", "Updated");
        self.status = out.lines().next().unwrap_or(&fallback).trim().into();
        self.reload();
        if cmd.starts_with("display")
            || cmd.starts_with("audio")
            || cmd.starts_with("power")
            || cmd.starts_with("bt")
            || cmd.starts_with("wifi")
            || cmd.starts_with("net")
            || cmd.starts_with("vpn")
            || cmd.starts_with("dhcp")
            || cmd.starts_with("ping")
            || cmd.starts_with("ntp")
            || cmd.starts_with("mouse")
            || cmd.starts_with("notify")
            || cmd.starts_with("sync")
            || cmd.starts_with("fsck")
            || cmd.starts_with("recovery")
        {
            self.refresh_hw_status();
        }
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
            SubScreen::UserDetail => self
                .selected_user_record()
                .map(|u| u.display_name.clone())
                .unwrap_or_else(|| self.loc.tr("settings.users.detail", "User Account")),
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
        self.sidebar_scroll.offset = 0;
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
        if page == PAGE_APPS || page == PAGE_NOTIFICATIONS {
            self.refresh_apps();
            self.refresh_notif_policy();
        }
        if page == PAGE_LOCATION {
            self.refresh_apps();
            self.refresh_loc_policy();
        }
        if page == PAGE_USERS || page == PAGE_ADMIN {
            self.refresh_users();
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

    pub(crate) fn selected_storage_volume(&self) -> Option<&StorageVolumeInfo> {
        self.storage_volumes
            .get(self.drive_select.selected)
            .or_else(|| self.storage_volumes.first())
    }

    pub(crate) fn storage_drive_labels(&self) -> Vec<String> {
        self.storage_volumes
            .iter()
            .map(|v| {
                let cap = format_bytes_human(v.total_bytes);
                format!("{} ({}) · {} · {}", v.label, v.mount_point, v.fs_kind, cap)
            })
            .collect()
    }

    pub(crate) fn start_storage_scan(&mut self) {
        let mp = self
            .selected_storage_volume()
            .map(|v| v.mount_point.clone())
            .unwrap_or_else(|| String::from("/"));
        let mut excludes = Vec::new();
        if mp == "/" {
            for v in &self.storage_volumes {
                if v.mount_point != "/" {
                    excludes.push(v.mount_point.clone());
                }
            }
        }
        let mut scan = StorageScanState::new();
        scan.mount_point = mp.clone();
        scan.other_mount_prefixes = excludes;
        scan.queue.push_back((mp, 0));
        scan.scanning = true;
        scan.done = false;
        scan.last_tick_ms = 0;
        self.storage_scan = scan;
        // Run a tiny 2-directory seed batch immediately so the first frame already shows live data.
        self.step_storage_scan(2);
    }

    pub(crate) fn step_storage_scan(&mut self, max_dirs: usize) -> bool {
        if !self.storage_scan.scanning {
            return false;
        }
        let mut processed = 0usize;
        while processed < max_dirs && self.storage_scan.dirs_scanned < 512 {
            let Some((dir, depth)) = self.storage_scan.queue.pop_front() else {
                self.storage_scan.scanning = false;
                self.storage_scan.done = true;
                return true;
            };
            self.storage_scan.dirs_scanned += 1;
            processed += 1;

            let entries = list_dir_entries(&dir);
            for ent in entries {
                if ent.name == "." || ent.name == ".." {
                    continue;
                }
                let child = if dir == "/" {
                    format!("/{}", ent.name)
                } else {
                    format!("{}/{}", dir.trim_end_matches('/'), ent.name)
                };
                if self
                    .storage_scan
                    .other_mount_prefixes
                    .iter()
                    .any(|ex| child.eq_ignore_ascii_case(ex))
                {
                    continue;
                }
                if ent.is_dir {
                    if depth < 12 && self.storage_scan.queue.len() < 512 {
                        self.storage_scan.queue.push_back((child, depth + 1));
                    }
                } else {
                    let sz = parse_entry_size_bytes(&ent.size_label);
                    let cat = classify_storage_file(&child, &ent.name);
                    self.storage_scan.cat_bytes[cat] =
                        self.storage_scan.cat_bytes[cat].saturating_add(sz);
                    self.storage_scan.cat_files[cat] =
                        self.storage_scan.cat_files[cat].saturating_add(1);
                    self.storage_scan.total_scanned_bytes =
                        self.storage_scan.total_scanned_bytes.saturating_add(sz);
                    self.storage_scan.files_scanned =
                        self.storage_scan.files_scanned.saturating_add(1);
                }
            }
        }
        if self.storage_scan.queue.is_empty() || self.storage_scan.dirs_scanned >= 512 {
            self.storage_scan.scanning = false;
            self.storage_scan.done = true;
        }
        true
    }

    pub(crate) fn navigate(&mut self, page: usize) {
        if page == self.page && self.sub_screen == SubScreen::None {
            return;
        }
        if self.history_pos + 1 < self.history.len() {
            self.history.truncate(self.history_pos + 1);
        }
        self.history.push((page, SubScreen::None));
        self.history_pos = self.history.len() - 1;
        if self.history.len() > 48 {
            self.history.remove(0);
            self.history_pos = self.history_pos.saturating_sub(1);
        }
        self.set_page_and_sub(page, SubScreen::None);
    }

    pub(crate) fn open_sub_screen(&mut self, sub: SubScreen) {
        if self.sub_screen == sub {
            return;
        }
        if self.history_pos + 1 < self.history.len() {
            self.history.truncate(self.history_pos + 1);
        }
        self.history.push((self.page, sub));
        self.history_pos = self.history.len() - 1;
        if self.history.len() > 48 {
            self.history.remove(0);
            self.history_pos = self.history_pos.saturating_sub(1);
        }
        self.set_page_and_sub(self.page, sub);
    }

    #[inline]
    pub(crate) fn is_sidebar_hidden(&self) -> bool {
        self.sub_screen != SubScreen::None && self.sub_hide_sidebar
    }

    pub(crate) fn leave_sub_screen(&mut self) {
        if self.sub_screen != SubScreen::None {
            self.navigate(self.page);
        }
    }

    pub(crate) fn go_back(&mut self) {
        if self.history_pos > 0 {
            self.history_pos -= 1;
            let (page, sub) = self.history[self.history_pos];
            self.set_page_and_sub(page, sub);
        }
    }

    pub(crate) fn go_forward(&mut self) {
        if self.history_pos + 1 < self.history.len() {
            self.history_pos += 1;
            let (page, sub) = self.history[self.history_pos];
            self.set_page_and_sub(page, sub);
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

    // ── Top bar & search geometry ──────────────────────────────────────────

    pub(crate) fn top_button_rects(&self) -> (Rect, Rect, Rect) {
        (
            Rect::new(12, 7, 32, 30),
            Rect::new(50, 7, 32, 30),
            Rect::new(88, 7, 32, 30),
        )
    }

    pub(crate) fn top_search_rect(&self) -> Rect {
        let w = self.width;
        if self.page == PAGE_HOME {
            let sw = (w - 420).clamp(220, 380);
            Rect::new((w - sw) / 2, 7, sw, 30)
        } else {
            let sw = (w - 460).clamp(220, 340);
            Rect::new(w - 126 - sw, 7, sw, 30)
        }
    }

    pub(crate) fn active_search_rect(&self) -> Rect {
        self.top_search_rect()
    }

    pub(crate) fn handle_search(&mut self, ev: PointerEvent) -> bool {
        let rect = self.top_search_rect();
        let (dirty, _inside) = self.search.interact(rect, ev);
        if dirty {
            self.reset_search_scrolls();
        }
        dirty
    }

    pub(crate) fn handle_header_buttons(&mut self, ev: PointerEvent) -> bool {
        let (rb, rf, rh) = self.top_button_rects();
        let can_back = self.history_pos > 0;
        let can_fwd = self.history_pos + 1 < self.history.len();
        let mut acted = false;
        if self.ui.interact(ID_TOP_BACK, rb, ev) && can_back {
            self.go_back();
            acted = true;
        }
        if self.ui.interact(ID_TOP_FWD, rf, ev) && can_fwd {
            self.go_forward();
            acted = true;
        }
        if self.ui.interact(ID_TOP_HOME, rh, ev) && self.page != PAGE_HOME {
            self.navigate(PAGE_HOME);
            acted = true;
        }
        acted
    }

    pub(crate) fn update_cursor(&mut self, win: &mut ArtanWindow) {
        let (x, y) = (self.ui.mouse_x, self.ui.mouse_y);
        let top = self.top_search_rect();
        if top.contains(x, y) {
            win.setCursor(cursor_kind::IBEAM);
        } else if self.ui.hovered.is_some() {
            win.setCursor(cursor_kind::HAND);
        } else {
            win.setCursor(cursor_kind::ARROW);
        }
    }

    pub(crate) fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = self.handle_search(ev);
        let (_mx, my) = ev.coords();

        if my < CSD_HEADER_H && my >= 0 {
            if self.handle_header_buttons(ev) {
                acted = true;
            }
            let (rb, rf, rh) = self.top_button_rects();
            let excludes = [rb, rf, rh, self.top_search_rect()];
            if self.csd.interact_header(win, &mut self.ui, ev, &excludes) {
                acted = true;
            }
            let visual_dirty = self.ui.finish(ev);
            self.update_cursor(win);
            return acted || visual_dirty;
        }

        if self.page == PAGE_HOME {
            if self.interact_home(ev) {
                acted = true;
            }
        } else {
            if !self.is_sidebar_hidden() && self.interact_sidebar(ev) {
                let visual_dirty = self.ui.finish(ev);
                self.update_cursor(win);
                return acted || visual_dirty;
            }
            if self.interact_page(win, ev) {
                acted = true;
            }
        }

        // Status bar acts as a free-area drag strip.
        let status_rect = Rect::new(0, self.height - 26, self.width, 26);
        if self
            .drag
            .interact(win, status_rect, ev, &[], false)
        {
            let _ = self.ui.finish(ev);
            return true;
        }

        let visual_dirty = self.ui.finish(ev);
        self.update_cursor(win);
        acted || visual_dirty
    }

    // ── Rendering: background, custom CSD top bar, status footer ───────────

    fn draw_topbar(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let bar = Rect::new(0, 0, w, CSD_HEADER_H);
        let bar_bg = if theme.is_light {
            Color::rgb(255, 255, 255).with_alpha(96)
        } else {
            theme.bg.mix(theme.surface_alt, 38).with_alpha(64)
        };
        canvas.fill_rect(bar, bar_bg);
        canvas.fill_rect(
            Rect::new(0, CSD_HEADER_H - 1, w, 1),
            if theme.is_light {
                theme.border.with_alpha(84)
            } else {
                Color::rgba(255, 255, 255, 28)
            },
        );

        let (rb, rf, rh) = self.top_button_rects();
        let can_back = self.history_pos > 0;
        let can_fwd = self.history_pos + 1 < self.history.len();
        self.draw_nav_button(canvas, theme, rb, true, can_back, self.ui.is_hovered(ID_TOP_BACK));
        self.draw_nav_button(canvas, theme, rf, false, can_fwd, self.ui.is_hovered(ID_TOP_FWD));
        self.draw_home_button(canvas, theme, rh, self.page == PAGE_HOME, self.ui.is_hovered(ID_TOP_HOME));

        let title = self.page_title();
        let search = self.top_search_rect();
        let title_max = (search.x - 12 - 128).max(48);
        canvas.draw_text(128, 14, &title, theme.text_primary, title_max);

        let top_focus = self.search.focused;
        let top_hover = search.contains(self.ui.mouse_x, self.ui.mouse_y);
        self.search
            .draw_styled(canvas, theme, search, top_focus, top_hover, true);

        CsdState::draw_window_controls(canvas, theme, &self.ui);
    }

    fn draw_nav_button(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        rect: Rect,
        left: bool,
        enabled: bool,
        hovered: bool,
    ) {
        if hovered && enabled {
            canvas.fill_rounded_rect(rect, 9, theme.accent.with_alpha(if theme.is_light { 42 } else { 44 }));
        }
        let fg = if !enabled {
            theme.text_muted.with_alpha(110)
        } else if hovered {
            theme.accent.lighten(if theme.is_light { 0 } else { 22 })
        } else {
            theme.text_primary.mix(theme.text_muted, 42)
        };
        let cx = rect.x + rect.w / 2;
        let cy = rect.y + rect.h / 2;
        if left {
            canvas.draw_line(cx + 3, cy - 5, cx - 3, cy, 2, fg);
            canvas.draw_line(cx - 3, cy, cx + 3, cy + 5, 2, fg);
        } else {
            canvas.draw_line(cx - 3, cy - 5, cx + 3, cy, 2, fg);
            canvas.draw_line(cx + 3, cy, cx - 3, cy + 5, 2, fg);
        }
    }

    fn draw_home_button(
        &self,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        rect: Rect,
        active: bool,
        hovered: bool,
    ) {
        if active {
            canvas.fill_rounded_rect(rect, 9, theme.accent.with_alpha(if theme.is_light { 44 } else { 48 }));
            canvas.stroke_rounded_rect(rect, 9, theme.accent.with_alpha(86));
        } else if hovered {
            canvas.fill_rounded_rect(rect, 9, theme.accent.with_alpha(if theme.is_light { 34 } else { 38 }));
        }
        let tint = if active || hovered {
            theme.accent.lighten(if theme.is_light { 0 } else { 26 })
        } else {
            theme.text_primary.mix(theme.text_muted, 50)
        };
        draw_outline_icon(
            canvas,
            IconId::Home,
            rect.x + (rect.w - 16) / 2,
            rect.y + (rect.h - 16) / 2,
            16,
            tint,
            255,
        );
        if active {
            canvas.fill_rounded_rect(
                Rect::new(rect.x + 9, rect.bottom() - 2, rect.w - 18, 2),
                1,
                tint,
            );
        }
    }

    fn draw_status_footer(&self, canvas: &mut Canvas<'_>, theme: &Theme) {
        let w = canvas.width();
        let h = canvas.height();
        let footer_y = h - 26;
        canvas.fill_rect(
            Rect::new(0, footer_y, w, 26),
            if theme.is_light {
                Color::rgb(255, 255, 255).with_alpha(86)
            } else {
                theme.bg.with_alpha(68)
            },
        );
        canvas.fill_rect(
            Rect::new(0, footer_y, w, 1),
            if theme.is_light {
                theme.border.with_alpha(64)
            } else {
                Color::rgba(255, 255, 255, 22)
            },
        );
        canvas.fill_circle(16, footer_y + 13, 3, theme.ok_green);
        canvas.draw_text(26, footer_y + 5, &self.status, theme.text_muted, (w - 42).max(40));
    }

    pub(crate) fn handle_action_done(&mut self) {
        self.reload();
    }
}

impl AppHandler for SettingsWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        win.setTitle(&self.loc.tr("settings.title", "System Settings"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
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

    fn onOpenArgs(&mut self, _win: &mut ArtanWindow, args: &str) -> bool {
        self.handle_launch_args(args)
    }

    fn onDialogResult(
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
            self.reload();
            self.status = self.loc.tr(
                "settings.admin.perms_reset",
                "Saved application permissions reset",
            );
            return true;
        }
        false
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
        if self.page == PAGE_APPS && self.sub_screen == SubScreen::None && self.app_search.focused {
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

        if !interactive_busy && uptime.saturating_sub(self.last_sync_ms) >= 3000 {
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
pub(crate) fn run_settings(args: &str) -> i32 {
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
