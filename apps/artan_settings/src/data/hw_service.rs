//! # Domain-Scoped Hardware, System Config, App & User Data Service (`src/data/hw_service.rs`)

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{
    exec_shell, get_sysinfo, image_decode, is_image_extension, list_dir_entries, query_hw,
    sys_config,
};
use libartan_ui::{Color, GridItem};

use crate::app::SettingsWindow;
use crate::data::storage_scanner::StorageVolumeInfo;
use crate::models::settings_model::*;

impl SettingsWindow {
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


    pub(crate) fn refresh_backup_state(&mut self) {
        let mut st = BackupStatusRecord::default();
        let raw_st = exec_shell("backup status --raw");
        for line in raw_st.lines() {
            if let Some((k, v)) = line.trim().split_once('=') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "mounted" => st.mounted = val.eq_ignore_ascii_case("true"),
                    "label" => st.label = String::from(val),
                    "source" => st.source = String::from(val),
                    "total_bytes" => st.total_bytes = val.parse::<u64>().unwrap_or(0),
                    "free_bytes" => st.free_bytes = val.parse::<u64>().unwrap_or(0),
                    "used_bytes" => st.used_bytes = val.parse::<u64>().unwrap_or(0),
                    "factory_present" => st.factory_present = val.eq_ignore_ascii_case("true"),
                    "factory_version" => st.factory_version = String::from(val),
                    "factory_files" => st.factory_files = val.parse::<u32>().unwrap_or(0),
                    "factory_bytes" => st.factory_bytes = val.parse::<u64>().unwrap_or(0),
                    "snapshot_count" => st.snapshot_count = val.parse::<usize>().unwrap_or(0),
                    "pending_op" => st.pending_op = String::from(val),
                    "pending_target" => st.pending_target = String::from(val),
                    "pending_note" => st.pending_note = String::from(val),
                    "pending_at" => st.pending_at = String::from(val),
                    _ => {}
                }
            }
        }
        self.backup_status = st;

        let mut snaps = Vec::new();
        let raw_list = exec_shell("backup list --raw");
        for line in raw_list.lines() {
            let cols: Vec<&str> = line.trim().split('|').collect();
            if cols.len() >= 7 && !cols[0].is_empty() {
                snaps.push(BackupSnapshotRecord {
                    id: String::from(cols[0]),
                    name: String::from(cols[1]),
                    scope: String::from(cols[2]),
                    created: String::from(cols[3]),
                    os_version: String::from(cols[4]),
                    file_count: cols[5].parse::<u32>().unwrap_or(0),
                    total_bytes: cols[6].parse::<u64>().unwrap_or(0),
                });
            }
        }
        self.backup_snapshots = snaps;
    }

    pub(crate) fn refresh_update_state(&mut self) {
        let prev_err = self.update_status.last_error.clone();
        let mut st = UpdateStatusRecord::default();
        st.last_error = prev_err;
        st.channel = String::from("stable");
        st.auto_check = true;
        st.auto_backup = true;
        st.compatible = true;

        let raw_st = exec_shell("update status --raw");
        for line in raw_st.lines() {
            if let Some((k, v)) = line.trim().split_once('=') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "current_version" => st.current_version = String::from(val),
                    "server_url" => st.server_url = String::from(val),
                    "channel" => st.channel = String::from(val),
                    "auto_check" => st.auto_check = val.eq_ignore_ascii_case("true"),
                    "auto_backup" => st.auto_backup = val.eq_ignore_ascii_case("true"),
                    "pending_op" => st.pending_boot_op = val.eq_ignore_ascii_case("system_update"),
                    "dl_active" => st.dl_active = val.eq_ignore_ascii_case("true"),
                    "dl_bytes" => st.dl_bytes = val.parse::<u64>().unwrap_or(0),
                    "dl_total" => st.dl_total = val.parse::<u64>().unwrap_or(0),
                    "dl_pct" => st.dl_pct = val.parse::<u8>().unwrap_or(0),
                    "latest_version" => st.latest_version = String::from(val),
                    "update_available" => st.update_available = val.eq_ignore_ascii_case("true"),
                    "compatible" => st.compatible = val.eq_ignore_ascii_case("true"),
                    "summary" => st.summary = String::from(val),
                    "notes" => st.notes = String::from(val),
                    "released_at" => st.released_at = String::from(val),
                    "package_size" => st.package_size = val.parse::<u64>().unwrap_or(0),
                    "signature" => st.signature = String::from(val),
                    "staged_present" => st.staged_present = val.eq_ignore_ascii_case("true"),
                    "staged_version" => st.staged_version = String::from(val),
                    "staged_files" => st.staged_files = val.parse::<u32>().unwrap_or(0),
                    "staged_bytes" => st.staged_bytes = val.parse::<u64>().unwrap_or(0),
                    "staged_signature" => st.staged_signature = String::from(val),
                    "staged_kernel" => st.staged_kernel = val.eq_ignore_ascii_case("true"),
                    _ => {}
                }
            }
        }
        self.update_status = st;

        let mut hist = Vec::new();
        let raw_hist = exec_shell("update history --raw");
        for line in raw_hist.lines() {
            let cols: Vec<&str> = line.trim().split('|').collect();
            if cols.len() >= 6 && !cols[0].is_empty() {
                hist.push(UpdateHistoryRecord {
                    timestamp: String::from(cols[0]),
                    from_version: String::from(cols[1]),
                    to_version: String::from(cols[2]),
                    channel: String::from(cols[3]),
                    file_count: cols[4].parse::<u32>().unwrap_or(0),
                    summary: String::from(cols[5]),
                });
            }
        }
        self.update_history = hist;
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

    pub(crate) fn refresh_perm_overrides(&mut self) {
        let raw = exec_shell("perm list_raw");
        let mut rules = Vec::new();
        for line in raw.lines() {
            let Some(rest) = line.trim().strip_prefix("PERM|") else {
                continue;
            };
            let cols: Vec<&str> = rest.split('|').collect();
            if cols.len() >= 3 {
                rules.push((
                    String::from(cols[0].trim()),
                    String::from(cols[1].trim()),
                    cols[2].trim() == "1",
                ));
            }
        }
        self.perm_overrides = rules;
    }

    pub(crate) fn refresh_wifi_profiles(&mut self) {
        let raw = exec_shell("wifi saved");
        let mut profiles = Vec::new();
        for line in raw.lines() {
            let Some(rest) = line.trim().strip_prefix("WIFI|") else {
                continue;
            };
            let cols: Vec<&str> = rest.split('|').collect();
            if cols.len() >= 5 {
                let ssid = cols[0].trim();
                if ssid.is_empty() {
                    continue;
                }
                profiles.push(WifiProfileRecord {
                    ssid: String::from(ssid),
                    security: String::from(cols[1].trim()),
                    band: String::from(cols[2].trim()),
                    signal_pct: cols[3].trim().parse::<u8>().unwrap_or(85).min(100),
                    autoconnect: cols[4].trim() != "0" && cols[4].trim() != "false",
                });
            }
        }
        self.wifi_profiles = profiles;
    }

    /// Resolves whether `cap` is currently allowed for `app` and whether a runtime override exists.
    pub(crate) fn effective_app_cap(&self, app: &AppRecord, cap: &str) -> (bool, Option<bool>) {
        if let Some((_, _, allow)) = self
            .perm_overrides
            .iter()
            .find(|(a, c, _)| a.eq_ignore_ascii_case(&app.id) && c.eq_ignore_ascii_case(cap))
        {
            return (*allow, Some(*allow));
        }
        let declared = Self::manifest_has_cap(&app.permissions, cap);
        (declared, None)
    }

    pub(crate) fn manifest_has_cap(perms_csv: &str, cap: &str) -> bool {
        for raw in perms_csv.split(',') {
            let t = raw.trim();
            if t.is_empty() {
                continue;
            }
            if t.eq_ignore_ascii_case("all") {
                return true;
            }
            let matched = match cap {
                "fs.read" => {
                    t.eq_ignore_ascii_case("fs.read")
                        || t.eq_ignore_ascii_case("storage.read")
                        || t.eq_ignore_ascii_case("fs.write")
                        || t.eq_ignore_ascii_case("storage.write")
                        || t.eq_ignore_ascii_case("fs.apps")
                        || t.eq_ignore_ascii_case("storage.apps")
                }
                "fs.write" => {
                    t.eq_ignore_ascii_case("fs.write") || t.eq_ignore_ascii_case("storage.write")
                }
                "fs.apps" => {
                    t.eq_ignore_ascii_case("fs.apps") || t.eq_ignore_ascii_case("storage.apps")
                }
                "net" => t.eq_ignore_ascii_case("net") || t.eq_ignore_ascii_case("network"),
                "audio" => t.eq_ignore_ascii_case("audio"),
                "camera" => t.eq_ignore_ascii_case("camera"),
                "capture" => t.eq_ignore_ascii_case("capture") || t.eq_ignore_ascii_case("video"),
                "hw" => {
                    t.eq_ignore_ascii_case("hw")
                        || t.eq_ignore_ascii_case("hardware")
                        || t.eq_ignore_ascii_case("hardware.read")
                        || t.eq_ignore_ascii_case("hardware.control")
                }
                "sys.cfg" => {
                    t.eq_ignore_ascii_case("sys.cfg") || t.eq_ignore_ascii_case("system.config")
                }
                "proc" => {
                    t.eq_ignore_ascii_case("proc")
                        || t.eq_ignore_ascii_case("process.kill")
                        || t.eq_ignore_ascii_case("process.spawn")
                }
                "shell" => t.eq_ignore_ascii_case("shell") || t.eq_ignore_ascii_case("shell.exec"),
                "desktop" => {
                    t.eq_ignore_ascii_case("desktop")
                        || t.eq_ignore_ascii_case("desktop.shortcuts")
                }
                "telemetry" => {
                    t.eq_ignore_ascii_case("telemetry")
                        || t.eq_ignore_ascii_case("system.telemetry")
                }
                _ => t.eq_ignore_ascii_case(cap),
            };
            if matched {
                return true;
            }
        }
        false
    }

    pub(crate) fn count_app_granted_perms(&self, app: &AppRecord) -> (usize, usize) {
        const CAPS: &[&str] = &[
            "fs.read", "fs.write", "fs.apps", "net", "audio", "camera", "capture", "hw",
            "sys.cfg", "proc", "shell", "desktop", "telemetry",
        ];
        let mut granted = 0usize;
        if self.is_app_notif_allowed(&app.id) {
            granted += 1;
        }
        if self.is_app_loc_allowed(&app.id) {
            granted += 1;
        }
        for cap in CAPS {
            if self.effective_app_cap(app, cap).0 {
                granted += 1;
            }
        }
        (granted, CAPS.len() + 2)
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
        if let Ok(v) = self.get("volume").parse::<u8>() {
            self.audio_vol = v.min(100);
        }
        let am = self.get("audio_muted");
        if am == "true" || am == "false" {
            self.audio_muted = am == "true";
        }
        if self.page == PAGE_SOUND {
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

    pub(crate) fn refresh_display_hw(&mut self) -> bool {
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
        changed
    }

    pub(crate) fn refresh_audio_hw(&mut self) -> bool {
        let mut changed = false;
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
        changed
    }

    pub(crate) fn refresh_net_hw(&mut self) -> bool {
        let mut changed = false;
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
        changed
    }

    pub(crate) fn refresh_bt_hw(&mut self) -> bool {
        let bt_raw = exec_shell("bt list");
        let bt_lines: Vec<String> = bt_raw
            .lines()
            .map(|l| String::from(l.trim()))
            .filter(|l| !l.is_empty())
            .collect();
        if bt_lines != self.bt_lines {
            self.bt_lines = bt_lines;
            true
        } else {
            false
        }
    }

    pub(crate) fn refresh_storage_hw(&mut self) -> bool {
        let mut changed = false;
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

    pub(crate) fn refresh_sec_hw(&mut self) -> bool {
        let sec_raw = exec_shell("secinfo");
        let sec_lines: Vec<String> = sec_raw
            .lines()
            .map(|l| String::from(l.trim()))
            .filter(|l| !l.is_empty())
            .collect();
        if sec_lines != self.sec_lines {
            self.sec_lines = sec_lines;
            true
        } else {
            false
        }
    }

    pub(crate) fn refresh_hw_tabs(&mut self) -> bool {
        self.sys_snap = get_sysinfo();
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
            true
        } else {
            false
        }
    }

    pub(crate) fn refresh_hw_status(&mut self) -> bool {
        let mut changed = false;
        changed |= self.refresh_display_hw();
        changed |= self.refresh_audio_hw();
        changed |= self.refresh_hw_tabs();
        changed |= self.refresh_net_hw();
        changed |= self.refresh_bt_hw();
        changed |= self.refresh_storage_hw();
        changed |= self.refresh_sec_hw();
        changed
    }

    pub(crate) fn refresh_hw_status_for_cmd(&mut self, cmd: &str) {
        if cmd.starts_with("display") {
            self.refresh_display_hw();
        } else if cmd.starts_with("audio") {
            self.refresh_audio_hw();
        } else if cmd.starts_with("bt") {
            self.refresh_bt_hw();
        } else if cmd.starts_with("wifi")
            || cmd.starts_with("hotspot")
            || cmd.starts_with("net")
            || cmd.starts_with("vpn")
            || cmd.starts_with("dhcp")
            || cmd.starts_with("ping")
            || cmd.starts_with("ntp")
            || cmd.starts_with("crypto")
        {
            self.refresh_net_hw();
            if cmd.starts_with("wifi") {
                self.refresh_wifi_profiles();
            }
        } else if cmd.starts_with("sync") || cmd.starts_with("fsck") || cmd.starts_with("mount") {
            self.refresh_storage_hw();
        } else if cmd.starts_with("recovery") || cmd.starts_with("sec") {
            self.refresh_sec_hw();
        } else if cmd.starts_with("power") || cmd.starts_with("mouse") {
            self.refresh_hw_tabs();
        }
    }

}
