//! # Parsed Ring 3 Shell State & Spotlight Integer Math (`apps/artan_shell/src/state.rs`)

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::{shell_get_state_raw, translate_system};
use libartan_ui::{IconId, ToastTone};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelMode {
    TopOnly,
    BottomOnly,
    TopAndBottom,
}

impl PanelMode {
    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "top" => Self::TopOnly,
            "bottom" => Self::BottomOnly,
            _ => Self::TopAndBottom,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockDisplayMode {
    IconAndTitle,
    IconOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockWidthMode {
    FullWidth,
    ContentWidth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherDisplay {
    Panel,
    FullScreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherView {
    List,
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherSort {
    Flat,
    Alphabet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherIconSize {
    Small,
    Medium,
    Large,
}

impl LauncherIconSize {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Small => "small",
            Self::Medium => "medium",
            Self::Large => "large",
        }
    }

    pub const fn cycle(self) -> Self {
        match self {
            Self::Small => Self::Medium,
            Self::Medium => Self::Large,
            Self::Large => Self::Small,
        }
    }
}

#[derive(Clone)]
pub struct ShellWindow {
    pub id: u32,
    pub focused: bool,
    pub minimized: bool,
    pub app_id: String,
    pub title: String,
}

#[derive(Clone)]
pub struct AppTrayIcon {
    pub win_handle: u64,
    pub icon_name: String,
    #[allow(dead_code)]
    pub tooltip: String,
}

#[derive(Clone)]
pub struct MixerRow {
    pub id: u32,
    pub app_name: String,
    pub vol: u8,
    pub muted: bool,
    pub active: bool,
}

#[derive(Clone)]
pub struct LiveToast {
    pub id: u64,
    pub tone: ToastTone,
    pub pct: u8,
    pub title: String,
    pub body: String,
}

#[derive(Clone)]
pub struct NotifEntry {
    pub id: u64,
    pub tone: ToastTone,
    pub read: bool,
    pub time: String,
    pub source: String,
    pub title: String,
    pub body: String,
}

#[derive(Clone)]
pub struct FileOpCard {
    pub id: u64,
    pub kind: u32,
    pub state: u32,
    pub pct: u8,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub done_items: u32,
    pub total_items: u32,
    pub current_name: String,
    pub dest_label: String,
}

pub struct ShellState {
    pub panel_mode: PanelMode,
    pub floating: bool,
    pub dock_mode: DockDisplayMode,
    pub dock_width: DockWidthMode,
    pub dock_align: DockAlign,
    pub dock_order: Vec<String>,
    pub launcher_display: LauncherDisplay,
    pub launcher_view: LauncherView,
    pub launcher_sort: LauncherSort,
    pub launcher_size: LauncherIconSize,
    pub qs_fullscreen: bool,
    pub qs_columns: u8,
    pub active_ws: u8,
    pub ws_counts: [usize; 4],
    pub is_light: bool,
    pub focused_title: String,

    pub wifi_on: bool,
    pub wifi_signal_pct: u8,
    pub wifi_ssid: String,
    pub ip_str: String,
    pub eth_up: bool,
    pub bt_on: bool,
    pub airplane_on: bool,
    pub hotspot_on: bool,
    pub mirror_on: bool,
    pub audio_vol: u8,
    pub audio_muted: bool,
    pub hp_plugged: bool,
    pub active_out_hp: bool,
    pub audio_out_mode: String,
    pub mic_present: bool,
    pub mic_muted: bool,
    pub mic_vol: u8,
    pub mic_active: bool,
    pub mic_peak: u8,
    pub cam_active: bool,
    pub bat_pct: u8,
    pub bat_ac: bool,
    pub power_saver: bool,
    pub power_profile: String,
    pub brightness: u8,
    pub night_light: bool,
    pub kbd_badge: String,
    pub date_fmt: String,
    pub time_fmt: String,
    pub clock_show_seconds: bool,
    pub panel_show_kbd: bool,
    pub panel_show_bat_pct: bool,
    pub location_on: bool,
    pub location_active: bool,
    pub safe_mode: bool,
    pub recording: bool,
    pub rec_secs: u32,
    pub dnd: bool,
    pub unread_notif: usize,
    pub username: String,
    pub display_name: String,
    pub is_admin: bool,

    pub windows: Vec<ShellWindow>,
    pub toasts: Vec<LiveToast>,
    pub notifications: Vec<NotifEntry>,
    pub tray_icons: Vec<AppTrayIcon>,
    pub mixer_rows: Vec<MixerRow>,
    pub file_ops: Vec<FileOpCard>,
}

impl ShellState {
    pub fn new() -> Self {
        Self {
            panel_mode: PanelMode::TopAndBottom,
            floating: true,
            dock_mode: DockDisplayMode::IconOnly,
            dock_width: DockWidthMode::FullWidth,
            dock_align: DockAlign::Center,
            dock_order: vec![
                String::from("filemanager"),
                String::from("terminal"),
                String::from("devices"),
                String::from("settings"),
            ],
            launcher_display: LauncherDisplay::Panel,
            launcher_view: LauncherView::List,
            launcher_sort: LauncherSort::Alphabet,
            launcher_size: LauncherIconSize::Medium,
            qs_fullscreen: false,
            qs_columns: 2,
            active_ws: 0,
            ws_counts: [0; 4],
            is_light: false,
            focused_title: String::from("Desktop"),
            wifi_on: false,
            wifi_signal_pct: 88,
            wifi_ssid: String::from("Artan-5G"),
            ip_str: String::from("10.0.2.15"),
            eth_up: true,
            bt_on: true,
            airplane_on: false,
            hotspot_on: false,
            mirror_on: false,
            audio_vol: 75,
            audio_muted: false,
            hp_plugged: false,
            active_out_hp: false,
            audio_out_mode: String::from("auto"),
            mic_present: false,
            mic_muted: false,
            mic_vol: 85,
            mic_active: false,
            mic_peak: 0,
            cam_active: false,
            bat_pct: 100,
            bat_ac: true,
            power_saver: false,
            power_profile: String::from("bal"),
            brightness: 100,
            night_light: false,
            kbd_badge: String::from("TR-Q"),
            date_fmt: String::from("dmy"),
            time_fmt: String::from("24h"),
            clock_show_seconds: true,
            panel_show_kbd: false,
            panel_show_bat_pct: true,
            location_on: false,
            location_active: false,
            safe_mode: false,
            recording: false,
            rec_secs: 0,
            dnd: false,
            unread_notif: 0,
            username: String::from("artan"),
            display_name: String::from("Artan Administrator"),
            is_admin: true,
            windows: Vec::new(),
            toasts: Vec::new(),
            notifications: Vec::new(),
            tray_icons: Vec::new(),
            mixer_rows: Vec::new(),
            file_ops: Vec::new(),
        }
    }

    pub fn refresh(&mut self) {
        let raw = shell_get_state_raw();
        if raw.is_empty() {
            return;
        }
        self.windows.clear();
        self.toasts.clear();
        self.notifications.clear();
        self.tray_icons.clear();
        self.mixer_rows.clear();
        self.file_ops.clear();

        let parse_tone = |s: &str| match s {
            "1" => ToastTone::Success,
            "2" => ToastTone::Warning,
            "3" => ToastTone::Error,
            _ => ToastTone::Info,
        };

        for line in raw.lines() {
            let p: Vec<&str> = line.split('|').collect();
            if p.is_empty() {
                continue;
            }
            match p[0] {
                "CFG" if p.len() >= 12 => {
                    self.panel_mode = PanelMode::from_str(p[1]);
                    self.floating = p[2] == "1";
                    self.dock_mode = if matches!(p[3], "icon_only" | "icon" | "icons" | "icononly") {
                        DockDisplayMode::IconOnly
                    } else {
                        DockDisplayMode::IconAndTitle
                    };
                    self.dock_width = if p[4] == "content" {
                        DockWidthMode::ContentWidth
                    } else {
                        DockWidthMode::FullWidth
                    };
                    self.dock_align = match p[5] {
                        "left" => DockAlign::Left,
                        "right" => DockAlign::Right,
                        _ => DockAlign::Center,
                    };
                    let ord: Vec<String> = p[6]
                        .split(',')
                        .map(|s| String::from(s.trim()))
                        .filter(|s| !s.is_empty())
                        .collect();
                    if !ord.is_empty() {
                        self.dock_order = ord;
                    }
                    let lparts: Vec<&str> = p[7].split(',').collect();
                    if lparts.len() == 4 {
                        self.launcher_display = if lparts[0] == "fullscreen" {
                            LauncherDisplay::FullScreen
                        } else {
                            LauncherDisplay::Panel
                        };
                        self.launcher_view = if lparts[1] == "grid" {
                            LauncherView::Grid
                        } else {
                            LauncherView::List
                        };
                        self.launcher_sort = if lparts[2] == "flat" {
                            LauncherSort::Flat
                        } else {
                            LauncherSort::Alphabet
                        };
                        self.launcher_size = match lparts[3] {
                            "small" => LauncherIconSize::Small,
                            "large" => LauncherIconSize::Large,
                            _ => LauncherIconSize::Medium,
                        };
                    }
                    self.active_ws = p[8].parse::<u8>().unwrap_or(0).min(3);
                    let wsc: Vec<usize> = p[9].split(',').map(|x| x.parse().unwrap_or(0)).collect();
                    if wsc.len() == 4 {
                        self.ws_counts = [wsc[0], wsc[1], wsc[2], wsc[3]];
                    }
                    self.is_light = p[10] == "1";
                    self.focused_title = String::from(p[11]);
                    if p.len() >= 14 {
                        self.qs_fullscreen = p[12] == "1";
                        self.qs_columns = p[13].parse::<u8>().unwrap_or(2).clamp(1, 3);
                    }
                }
                "SYS" if p.len() >= 20 => {
                    self.wifi_on = p[1] == "1";
                    self.eth_up = p[2] == "1";
                    self.bt_on = p[3] == "1";
                    self.audio_vol = p[4].parse().unwrap_or(75);
                    self.audio_muted = p[5] == "1";
                    self.bat_pct = p[6].parse().unwrap_or(100);
                    self.bat_ac = p[7] == "1";
                    self.power_saver = p[8] == "1";
                    self.brightness = p[9].parse().unwrap_or(100);
                    self.night_light = p[10] == "1";
                    self.kbd_badge = String::from(p[11]);
                    self.safe_mode = p[12] == "1";
                    self.recording = p[13] == "1";
                    self.rec_secs = p[14].parse().unwrap_or(0);
                    self.dnd = p[15] == "1";
                    self.unread_notif = p[16].parse().unwrap_or(0);
                    self.username = String::from(p[17]);
                    self.display_name = String::from(p[18]);
                    self.is_admin = p[19] == "admin";
                    if p.len() >= 24 {
                        self.wifi_signal_pct = p[20].parse().unwrap_or(88);
                        self.power_profile = String::from(p[21]);
                        self.wifi_ssid = String::from(p[22]);
                        self.ip_str = String::from(p[23]);
                    }
                    if p.len() >= 27 {
                        self.airplane_on = p[24] == "1";
                        self.hotspot_on = p[25] == "1";
                        self.mirror_on = p[26] == "1";
                    }
                    if p.len() >= 36 {
                        self.hp_plugged = p[27] == "1";
                        self.active_out_hp = p[28] == "1";
                        self.audio_out_mode = String::from(p[29]);
                        self.mic_present = p[30] == "1";
                        self.mic_muted = p[31] == "1";
                        self.mic_vol = p[32].parse().unwrap_or(85);
                        self.mic_active = p[33] == "1";
                        self.mic_peak = p[34].parse().unwrap_or(0);
                        self.cam_active = p[35] == "1";
                    }
                    if p.len() >= 41 {
                        self.date_fmt = String::from(p[36]);
                        self.time_fmt = String::from(p[37]);
                        self.clock_show_seconds = p[38] == "1";
                        self.panel_show_kbd = p[39] == "1";
                        self.panel_show_bat_pct = p[40] == "1";
                    }
                    if p.len() >= 43 {
                        self.location_on = p[41] == "1";
                        self.location_active = p[42] == "1";
                    }
                }
                "MX" if p.len() >= 6 => {
                    if let Ok(id) = p[1].parse::<u32>() {
                        self.mixer_rows.push(MixerRow {
                            id,
                            app_name: String::from(p[2]),
                            vol: p[3].parse().unwrap_or(100),
                            muted: p[4] == "1",
                            active: p[5] == "1",
                        });
                    }
                }
                "TR" if p.len() >= 4 => {
                    if let Ok(h) = p[1].parse::<u64>() {
                        self.tray_icons.push(AppTrayIcon {
                            win_handle: h,
                            icon_name: String::from(p[2]),
                            tooltip: String::from(p[3]),
                        });
                    }
                }
                "W" if p.len() >= 7 => {
                    if let Ok(id) = p[1].parse::<u32>() {
                        self.windows.push(ShellWindow {
                            id,
                            focused: p[3] == "1",
                            minimized: p[4] == "1",
                            app_id: String::from(p[5]),
                            title: String::from(p[6]),
                        });
                    }
                }
                "T" if p.len() >= 6 => {
                    if let Ok(id) = p[1].parse::<u64>() {
                        self.toasts.push(LiveToast {
                            id,
                            tone: parse_tone(p[2]),
                            pct: p[3].parse().unwrap_or(100),
                            title: String::from(p[4]),
                            body: String::from(p[5]),
                        });
                    }
                }
                "N" if p.len() >= 8 => {
                    if let Ok(id) = p[1].parse::<u64>() {
                        self.notifications.push(NotifEntry {
                            id,
                            tone: parse_tone(p[2]),
                            read: p[3] == "1",
                            time: String::from(p[4]),
                            source: String::from(p[5]),
                            title: String::from(p[6]),
                            body: String::from(p[7]),
                        });
                    }
                }
                "FOP" if p.len() >= 11 => {
                    if let Ok(id) = p[1].parse::<u64>() {
                        self.file_ops.push(FileOpCard {
                            id,
                            kind: p[2].parse().unwrap_or(1),
                            state: p[3].parse().unwrap_or(0),
                            pct: p[4].parse().unwrap_or(0),
                            done_bytes: p[5].parse().unwrap_or(0),
                            total_bytes: p[6].parse().unwrap_or(0),
                            done_items: p[7].parse().unwrap_or(0),
                            total_items: p[8].parse().unwrap_or(1),
                            current_name: String::from(p[9]),
                            dest_label: String::from(p[10]),
                        });
                    }
                }
                _ => {}
            }
        }
    }
}

pub fn tr(key: &str, fallback: &str) -> String {
    translate_system(key).unwrap_or_else(|| String::from(fallback))
}

pub fn icon_for_app_id(app_id: &str) -> IconId {
    let low = app_id.to_ascii_lowercase();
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
    } else if low.contains("installer") {
        IconId::Installer
    } else if low.contains("camera") {
        IconId::CameraApp
    } else if low.contains("capture") {
        IconId::CaptureApp
    } else if low.contains("photos") {
        IconId::PhotosApp
    } else if low.contains("video") {
        IconId::VideoApp
    } else if low.contains("media") {
        IconId::MediaApp
    } else if low.contains("clock") {
        IconId::ClockApp
    } else if low.contains("archive") {
        IconId::ArchiveApp
    } else {
        IconId::ArtanLogo
    }
}

pub fn pinned_app_meta(key: &str) -> (&'static str, &'static str, &'static str, IconId) {
    match key {
        "filemanager" => ("artan.filemanager", "/System/Apps/filemanager.artapp", "shortcut.files", IconId::FileManager),
        "terminal" => ("artan.terminal", "/System/Apps/terminal.artapp", "shortcut.terminal", IconId::Terminal),
        "devices" => ("artan.devices", "/System/Apps/devices.artapp", "shortcut.devices", IconId::DeviceManager),
        "settings" => ("artan.settings", "/System/Apps/settings.artapp", "shortcut.settings", IconId::Settings),
        "monitor" => ("artan.monitor", "/System/Apps/monitor.artapp", "shortcut.monitor", IconId::SystemMonitor),
        _ => ("artan.terminal", "/System/Apps/terminal.artapp", "shortcut.terminal", IconId::Terminal),
    }
}

/// Pure-integer Spotlight inline calculator (`+`, `-`, `*`, `/`, `%`, parentheses). Zero floats, zero panics.
pub fn eval_spotlight_math(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() || !s.bytes().any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'%')) {
        return None;
    }
    let bytes = s.as_bytes();
    let mut pos = 0usize;
    let val = parse_add(bytes, &mut pos)?;
    skip_ws(bytes, &mut pos);
    if pos == bytes.len() {
        Some(val)
    } else {
        None
    }
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while *pos < b.len() && b[*pos].is_ascii_whitespace() {
        *pos += 1;
    }
}

fn parse_add(b: &[u8], pos: &mut usize) -> Option<i64> {
    let mut lhs = parse_mul(b, pos)?;
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'+' => {
                *pos += 1;
                lhs = lhs.checked_add(parse_mul(b, pos)?)?;
            }
            b'-' => {
                *pos += 1;
                lhs = lhs.checked_sub(parse_mul(b, pos)?)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_mul(b: &[u8], pos: &mut usize) -> Option<i64> {
    let mut lhs = parse_unary(b, pos)?;
    loop {
        skip_ws(b, pos);
        if *pos >= b.len() {
            break;
        }
        match b[*pos] {
            b'*' => {
                *pos += 1;
                lhs = lhs.checked_mul(parse_unary(b, pos)?)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_unary(b, pos)?;
                if rhs == 0 {
                    return None;
                }
                lhs = lhs.checked_div(rhs)?;
            }
            b'%' => {
                *pos += 1;
                let rhs = parse_unary(b, pos)?;
                if rhs == 0 {
                    return None;
                }
                lhs = lhs.checked_rem(rhs)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_unary(b: &[u8], pos: &mut usize) -> Option<i64> {
    skip_ws(b, pos);
    if *pos < b.len() && b[*pos] == b'-' {
        *pos += 1;
        return parse_unary(b, pos)?.checked_neg();
    }
    if *pos < b.len() && b[*pos] == b'+' {
        *pos += 1;
        return parse_unary(b, pos);
    }
    parse_atom(b, pos)
}

fn parse_atom(b: &[u8], pos: &mut usize) -> Option<i64> {
    skip_ws(b, pos);
    if *pos >= b.len() {
        return None;
    }
    if b[*pos] == b'(' {
        *pos += 1;
        let v = parse_add(b, pos)?;
        skip_ws(b, pos);
        if *pos >= b.len() || b[*pos] != b')' {
            return None;
        }
        *pos += 1;
        return Some(v);
    }
    let start = *pos;
    let mut val: i64 = 0;
    while *pos < b.len() && b[*pos].is_ascii_digit() {
        val = val.checked_mul(10)?.checked_add((b[*pos] - b'0') as i64)?;
        *pos += 1;
    }
    if *pos == start {
        None
    } else {
        Some(val)
    }
}
