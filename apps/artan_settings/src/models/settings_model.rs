//! Settings app data model: category catalog, grouping, widget IDs, and layout helpers.

use libartan_ui::{Color, IconId, Rect, Theme, WidgetId};

use alloc::string::String;

// ── Navigation widget IDs ──────────────────────────────────────────────────
pub const ID_HOME_CARD_BASE: WidgetId = 900;
pub const ID_SIDEBAR_HOME: WidgetId = 220;
pub const ID_SIDEBAR_NAV_BASE: WidgetId = 230;

// ── Appearance & Theme ─────────────────────────────────────────────────────
pub const ID_POWER_SAVER_TOG: WidgetId = 29;
pub const ID_PANEL_BLUR_DEC: WidgetId = 30;
pub const ID_PANEL_BLUR_INC: WidgetId = 31;
pub const ID_PANEL_ALPHA_DEC: WidgetId = 32;
pub const ID_PANEL_ALPHA_INC: WidgetId = 33;
pub const ID_FX_RESET: WidgetId = 34;
pub const ID_WIN_BLUR_DEC: WidgetId = 35;
pub const ID_WIN_BLUR_INC: WidgetId = 36;
pub const ID_WIN_ALPHA_DEC: WidgetId = 37;
pub const ID_WIN_ALPHA_INC: WidgetId = 38;
pub const ID_LNCH_BLUR_DEC: WidgetId = 70;
pub const ID_LNCH_BLUR_INC: WidgetId = 71;
pub const ID_LNCH_ALPHA_DEC: WidgetId = 72;
pub const ID_LNCH_ALPHA_INC: WidgetId = 73;
pub const ID_ACCENT_PICKER: WidgetId = 74;
pub const ID_ACCENT_RESET: WidgetId = 75;
pub const ID_WP_BROWSE: WidgetId = 76;
pub const ID_SLIDER_RADIUS: WidgetId = 77;
pub const ID_SLIDER_SHADOW: WidgetId = 78;
pub const ID_ANIM_TOG: WidgetId = 79;
pub const ID_SLIDER_VOLUME: WidgetId = 94;
pub const ID_SLIDER_BRIGHT: WidgetId = 95;
pub const ID_SLIDER_MOUSE: WidgetId = 96;
pub const ID_MOUSE_NAT_TOG: WidgetId = 97;
pub const ID_SEG_THEME: WidgetId = 150;
pub const ID_SEG_PANEL: WidgetId = 155;
pub const ID_SEG_DOCK_W: WidgetId = 160;
pub const ID_SEG_DOCK_A: WidgetId = 165;
pub const ID_SEG_FSIZE: WidgetId = 170;
pub const ID_LIST_KBD: WidgetId = 175;
pub const ID_SEG_MOUSE_BTN: WidgetId = 185;
pub const ID_LIST_PWR_PROF: WidgetId = 190;
pub const ID_SEG_DESK_ICON: WidgetId = 265;
pub const ID_SEG_LNCH_MODE: WidgetId = 270;
pub const ID_SEG_LNCH_VIEW: WidgetId = 275;
pub const ID_SEG_TIMEFMT: WidgetId = 280;
pub const ID_SEG_DATEFMT: WidgetId = 285;
pub const ID_CLOCK_SECONDS_TOG: WidgetId = 289;
pub const ID_PANEL_KBD_TOG: WidgetId = 299;
pub const ID_PANEL_BAT_PCT_TOG: WidgetId = 305;
pub const ID_POWER_BAT_PCT_TOG: WidgetId = 306;
pub const ID_KBD_PANEL_TOG: WidgetId = 307;

pub const TAG_WP_OPEN: u32 = 101;
pub const TAG_APP_CLEAR_DATA: u32 = 102;
pub const TAG_APP_UNINSTALL: u32 = 103;
pub const TAG_USER_ADD_NAME: u32 = 104;
pub const TAG_USER_ADD_PASS: u32 = 105;
pub const TAG_USER_PASSWD: u32 = 106;
pub const TAG_USER_DELETE: u32 = 107;
pub const TAG_ADMIN_TEST: u32 = 108;
pub const TAG_ADMIN_RESET_PERM: u32 = 109;
pub const TAG_WIFI_ADD_SSID: u32 = 110;
pub const TAG_WIFI_FORGET: u32 = 111;
pub const TAG_HOTSPOT_SSID: u32 = 112;
pub const TAG_HOTSPOT_PASS: u32 = 113;
pub const TAG_BACKUP_CREATE_NAME: u32 = 114;
pub const TAG_BACKUP_RESTORE_ADMIN: u32 = 115;
pub const TAG_BACKUP_DELETE_CONFIRM: u32 = 116;
pub const TAG_BACKUP_RESET_SOFT_ADMIN: u32 = 117;
pub const TAG_BACKUP_RESET_FULL_ADMIN: u32 = 118;
pub const TAG_BACKUP_REPAIR_CONFIRM: u32 = 119;
pub const TAG_UPDATE_URL_INPUT: u32 = 120;
pub const TAG_UPDATE_INSTALL_ADMIN: u32 = 121;
pub const TAG_UPDATE_LOCAL_PKG: u32 = 122;
pub const TAG_UPDATE_CANCEL_CONFIRM: u32 = 123;

// ── Applications Manager ───────────────────────────────────────────────────
pub const ID_APPS_REFRESH: WidgetId = 480;
pub const ID_APP_OPEN: WidgetId = 481;
pub const ID_APP_STOP: WidgetId = 482;
pub const ID_APP_CLEAR_DATA: WidgetId = 483;
pub const ID_APP_CLEAR_CACHE: WidgetId = 484;
pub const ID_APP_UNINSTALL: WidgetId = 485;
pub const ID_APPS_PERMS_NAV: WidgetId = 487;
pub const ID_APP_PERMS_RESET: WidgetId = 489;
pub const ID_PERM_HUB_RESET_ALL: WidgetId = 490;
pub const ID_APP_HERO_NOTIF: WidgetId = 491;
pub const ID_APP_HERO_PERMS: WidgetId = 492;
pub const ID_APP_CARD_NOTIF_BTN: WidgetId = 493;
pub const ID_APP_CARD_PERMS_BTN: WidgetId = 494;
pub const ID_APP_ROW_BASE: WidgetId = 500;
pub const ID_NOTIF_DND_TOG: WidgetId = 655;
pub const ID_NOTIF_RESET_ALL: WidgetId = 656;
pub const ID_NOTIF_APP_TOG_BASE: WidgetId = 660;
pub const ID_APP_PERM_LOC_TOG: WidgetId = 738;
pub const ID_APP_PERM_NOTIF_TOG: WidgetId = 739;
pub const ID_APP_PERM_TOG_BASE: WidgetId = 740;
pub const ID_PERM_HUB_ROW_BASE: WidgetId = 780;

// ── Users & Administrator Settings ─────────────────────────────────────────
pub const ID_USER_ADD: WidgetId = 600;
pub const ID_USER_PASSWD: WidgetId = 602;
pub const ID_USER_ROLE_SEG: WidgetId = 603;
pub const ID_USER_DELETE: WidgetId = 606;
pub const ID_USER_SWITCH: WidgetId = 607;
pub const ID_USER_ROW_BASE: WidgetId = 610;
pub const ID_UAC_MODE_LIST: WidgetId = 640;
pub const ID_ADMIN_TEST: WidgetId = 645;
pub const ID_ADMIN_ELEVATE: WidgetId = 646;
pub const ID_ADMIN_DROP: WidgetId = 647;
pub const ID_ADMIN_RESET_PERM: WidgetId = 648;

#[derive(Debug, Clone)]
pub struct UserRecord {
    pub username: String,
    pub display_name: String,
    pub role: String,
    pub home_dir: String,
    pub has_password: bool,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub struct WifiProfileRecord {
    pub ssid: String,
    pub security: String,
    pub band: String,
    pub signal_pct: u8,
    pub autoconnect: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BackupStatusRecord {
    pub mounted: bool,
    pub label: String,
    pub source: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
    pub factory_present: bool,
    pub factory_version: String,
    pub factory_files: u32,
    pub factory_bytes: u64,
    pub snapshot_count: usize,
    pub pending_op: String,
    pub pending_target: String,
    pub pending_note: String,
    pub pending_at: String,
}

#[derive(Debug, Clone)]
pub struct BackupSnapshotRecord {
    pub id: String,
    pub name: String,
    pub scope: String,
    pub created: String,
    pub os_version: String,
    pub file_count: u32,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateStatusRecord {
    pub current_version: String,
    pub server_url: String,
    pub channel: String,
    pub auto_check: bool,
    pub auto_backup: bool,
    pub pending_boot_op: bool,
    pub dl_active: bool,
    pub dl_bytes: u64,
    pub dl_total: u64,
    pub dl_pct: u8,
    pub latest_version: String,
    pub update_available: bool,
    pub compatible: bool,
    pub summary: String,
    pub notes: String,
    pub released_at: String,
    pub package_size: u64,
    pub signature: String,
    pub staged_present: bool,
    pub staged_version: String,
    pub staged_files: u32,
    pub staged_bytes: u64,
    pub staged_signature: String,
    pub staged_kernel: bool,
    pub last_error: String,
}

#[derive(Debug, Clone)]
pub struct UpdateHistoryRecord {
    pub timestamp: String,
    pub from_version: String,
    pub to_version: String,
    pub channel: String,
    pub file_count: u32,
    pub summary: String,
}

#[derive(Debug, Clone)]
pub struct AppRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    pub category: String,
    pub path: String,
    pub file_size: u64,
    pub is_critical: bool,
    pub running_pid: u64,
    pub permissions: String,
    pub description: String,
    pub signature: String,
}

// ── Desktop & Panel ────────────────────────────────────────────────────────
pub const ID_FLOAT_TOG: WidgetId = 25;
pub const ID_DOCK_TOG: WidgetId = 26;

// ── Display ────────────────────────────────────────────────────────────────
pub const ID_RES_DETECT: WidgetId = 81;
pub const ID_DISP_SECOND_TOG: WidgetId = 82;
pub const ID_NIGHT_TOG: WidgetId = 84;
pub const ID_SEG_DISP_LAYOUT: WidgetId = 180;
pub const ID_SEG_DISP_SCALE: WidgetId = 460;

// ── Sound ──────────────────────────────────────────────────────────────────
pub const ID_AUD_CHIME: WidgetId = 91;
pub const ID_LIST_AUD_OUT: WidgetId = 410;
pub const ID_MIC_MUTE_TOG: WidgetId = 415;
pub const ID_SLIDER_MIC: WidgetId = 416;
pub const ID_MIXER_SLIDER_BASE: WidgetId = 420;

// ── Language / Keyboard / Fonts / Session ─────────────────────────────────
pub const ID_LANG_BASE: WidgetId = 60;
pub const ID_LOCK_NOW: WidgetId = 44;
pub const ID_RECOVERY_OPEN: WidgetId = 45;
pub const ID_SWITCH_USER: WidgetId = 46;
pub const ID_SIGN_OUT: WidgetId = 47;
pub const ID_BOOT_LOGIN_TOG: WidgetId = 48;

// ── System / service pages ─────────────────────────────────────────────────
pub const ID_REFRESH_HW: WidgetId = 120;
pub const ID_BT_ON: WidgetId = 126;
pub const ID_BT_DISC_TOG: WidgetId = 127;
pub const ID_BT_PAIR1: WidgetId = 128;
pub const ID_BT_PAIR2: WidgetId = 129;
pub const ID_BT_PAIR3: WidgetId = 134;
pub const ID_QUICK_TOGGLE: WidgetId = 130;
pub const ID_QUICK_NOTIF: WidgetId = 131;
pub const ID_QUICK_CLEAR: WidgetId = 133;
pub const ID_WIFI_TOG: WidgetId = 135;
pub const ID_NET_DHCP: WidgetId = 139;
pub const ID_NET_PING: WidgetId = 140;
pub const ID_NET_NTP: WidgetId = 141;
pub const ID_AUD_MUTE_TOG: WidgetId = 142;
pub const ID_AUD_DND_TOG: WidgetId = 143;
pub const ID_AUD_BELL: WidgetId = 144;
pub const ID_AUD_BASS: WidgetId = 145;
pub const ID_STOR_TRASH: WidgetId = 198;
pub const ID_STOR_SYNC: WidgetId = 199;
pub const ID_STOR_FSCK: WidgetId = 260;
pub const ID_STOR_OPEN_FM: WidgetId = 261;
pub const ID_STOR_MAINT_SUB: WidgetId = 262;
pub const ID_STOR_RESCAN: WidgetId = 263;
pub const ID_STOR_CLEAR_TEMP: WidgetId = 264;
pub const ID_STOR_CAT_BASE: WidgetId = 440;
pub const ID_REC_VERIFY: WidgetId = 290;
pub const ID_REC_SAFE: WidgetId = 291;
pub const ID_REC_NORMAL: WidgetId = 292;
pub const ID_REC_RESET_UI: WidgetId = 293;
pub const ID_SUB_BACK: WidgetId = 294;
pub const ID_ABOUT_HW_SUB: WidgetId = 295;
pub const ID_ABOUT_GEN_REPORT: WidgetId = 296;
pub const ID_QS_FULLSCREEN_TOG: WidgetId = 297;
pub const ID_SUB_TOGGLE_SIDEBAR: WidgetId = 298;
pub const ID_SEG_QS_COLS: WidgetId = 300;

// ── Connections: Wi-Fi, Ethernet, VPN, Bluetooth Advanced & Hardware ───────
pub const ID_WIFI_AIRPLANE_TOG: WidgetId = 320;
pub const ID_WIFI_AUTOCONN_TOG: WidgetId = 322;
pub const ID_WIFI_RANDMAC_TOG: WidgetId = 323;
pub const ID_SEG_WIFI_BAND: WidgetId = 325;
pub const ID_WIFI_ADV_SUB: WidgetId = 330;
pub const ID_WIFI_HW_SUB: WidgetId = 331;
pub const ID_WIFI_SAVED_SUB: WidgetId = 820;
pub const ID_WIFI_ADD_BTN: WidgetId = 821;
pub const ID_WIFI_HOTSPOT_NAV: WidgetId = 822;
pub const ID_WIFI_DETAIL_CONN: WidgetId = 823;
pub const ID_WIFI_DETAIL_AUTO: WidgetId = 824;
pub const ID_WIFI_DETAIL_FORGET: WidgetId = 825;
pub const ID_WIFI_SAVED_ROW_BASE: WidgetId = 830;
pub const ID_HOTSPOT_TOG: WidgetId = 850;
pub const ID_HOTSPOT_SSID_BTN: WidgetId = 851;
pub const ID_HOTSPOT_PASS_BTN: WidgetId = 852;
pub const ID_SEG_HOTSPOT_BAND: WidgetId = 853;
pub const ID_SEG_HOTSPOT_SEC: WidgetId = 856;
pub const ID_SEG_HOTSPOT_SRC: WidgetId = 860;
pub const ID_SEG_HOTSPOT_MAX: WidgetId = 863;

// ── System Backup & Restore ────────────────────────────────────────────────
pub const ID_BACKUP_REFRESH: WidgetId = 870;
pub const ID_BACKUP_CREATE: WidgetId = 871;
pub const ID_SEG_BACKUP_SCOPE: WidgetId = 872;
pub const ID_BACKUP_CANCEL_PENDING: WidgetId = 876;
pub const ID_BACKUP_REPAIR: WidgetId = 877;
pub const ID_BACKUP_RESET_SOFT: WidgetId = 878;
pub const ID_BACKUP_RESET_FULL: WidgetId = 879;
pub const ID_BACKUP_ENTER_REC: WidgetId = 880;
pub const ID_BACKUP_DETAIL_RESTORE: WidgetId = 881;
pub const ID_BACKUP_DETAIL_DELETE: WidgetId = 882;
pub const ID_BACKUP_SNAP_ROW_BASE: WidgetId = 940;

// ── System Update (OTA) ────────────────────────────────────────────────────
pub const ID_UPDATE_CHECK: WidgetId = 1000;
pub const ID_UPDATE_REFRESH: WidgetId = 1001;
pub const ID_UPDATE_DOWNLOAD: WidgetId = 1002;
pub const ID_UPDATE_INSTALL_REBOOT: WidgetId = 1003;
pub const ID_UPDATE_CANCEL: WidgetId = 1004;
pub const ID_UPDATE_LOCAL_STAGE: WidgetId = 1005;
pub const ID_SEG_UPDATE_CHANNEL: WidgetId = 1006;
pub const ID_UPDATE_EDIT_URL: WidgetId = 1010;
pub const ID_UPDATE_AUTO_CHECK_TOG: WidgetId = 1011;
pub const ID_UPDATE_AUTO_BACKUP_TOG: WidgetId = 1012;
pub const ID_UPDATE_HISTORY_SUB: WidgetId = 1013;
pub const ID_UPDATE_OPEN_BACKUP: WidgetId = 1014;

pub const ID_ETH_METERED_TOG: WidgetId = 335;
pub const ID_ETH_AUTODHCP_TOG: WidgetId = 336;
pub const ID_ETH_IPV6_TOG: WidgetId = 337;
pub const ID_ETH_SLAAC_BTN: WidgetId = 338;
pub const ID_NET_PING6: WidgetId = 339;
pub const ID_LIST_ETH_DNS: WidgetId = 340;
pub const ID_ETH_ADV_SUB: WidgetId = 345;
pub const ID_ETH_HW_SUB: WidgetId = 346;
pub const ID_NET_TLS_SUB: WidgetId = 347;
pub const ID_TLS_STRICT_TOG: WidgetId = 348;
pub const ID_TLS_RELOAD_CA: WidgetId = 349;
pub const ID_TLS_SELF_TEST: WidgetId = 388;
pub const ID_REC_TLS_SUB: WidgetId = 389;

pub const ID_VPN_TOG: WidgetId = 350;
pub const ID_VPN_P1: WidgetId = 351;
pub const ID_VPN_P2: WidgetId = 352;
pub const ID_VPN_P3: WidgetId = 353;
pub const ID_VPN_KILLSWITCH_TOG: WidgetId = 354;
pub const ID_VPN_AUTOCONN_TOG: WidgetId = 355;
pub const ID_VPN_DNSPROT_TOG: WidgetId = 356;
pub const ID_LIST_VPN_PROTO: WidgetId = 360;
pub const ID_VPN_ADV_SUB: WidgetId = 365;
pub const ID_VPN_HW_SUB: WidgetId = 366;

pub const ID_BT_AUTOCONN_TOG: WidgetId = 370;
pub const ID_SEG_BT_PROFILE: WidgetId = 375;
pub const ID_BT_CLEAR: WidgetId = 379;
pub const ID_BT_ADV_SUB: WidgetId = 380;
pub const ID_BT_HW_SUB: WidgetId = 381;
pub const ID_LOC_MASTER_TOG: WidgetId = 382;
pub const ID_LOC_REFRESH_BTN: WidgetId = 383;
pub const ID_LOC_HW_SUB: WidgetId = 384;
pub const ID_LOC_RESET_APPS: WidgetId = 385;
pub const ID_LOC_MODE_LIST: WidgetId = 540;
pub const ID_LOC_PRESET_LIST: WidgetId = 550;
pub const ID_LOC_APP_TOG_BASE: WidgetId = 720;

// ── Device Hardware Information SubPages & Font List ──────────────────────
pub const ID_DISP_HW_SUB: WidgetId = 390;
pub const ID_SOUND_HW_SUB: WidgetId = 391;
pub const ID_MOUSE_HW_SUB: WidgetId = 392;
pub const ID_POWER_HW_SUB: WidgetId = 393;
pub const ID_STOR_HW_SUB: WidgetId = 394;
pub const ID_LIST_FONT: WidgetId = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubScreen {
    None,
    HardwareSpecs,
    WifiAdvanced,
    WifiHardware,
    WifiSavedNetworks,
    WifiNetworkDetail,
    EthernetAdvanced,
    EthernetHardware,
    TlsCertificates,
    VpnAdvanced,
    VpnHardware,
    BluetoothAdvanced,
    BluetoothHardware,
    LocationHardware,
    DisplayHardware,
    SoundHardware,
    MouseHardware,
    PowerHardware,
    StorageMaintenance,
    StorageHardware,
    AppDetail,
    PermissionsHub,
    AppPermissions,
    UserDetail,
    BackupSnapshotDetail,
    UpdateHistory,
}

pub const PAGE_WIFI: usize = 0;
pub const PAGE_ETHERNET: usize = 1;
pub const PAGE_VPN: usize = 2;
pub const PAGE_HOTSPOT: usize = 3;
pub const PAGE_BLUETOOTH: usize = 4;
pub const PAGE_LOCATION: usize = 5;
pub const PAGE_DISPLAY: usize = 6;
pub const PAGE_SOUND: usize = 7;
pub const PAGE_MOUSE: usize = 8;
pub const PAGE_POWER: usize = 9;
pub const PAGE_STORAGE: usize = 10;
pub const PAGE_APPEARANCE: usize = 11;
pub const PAGE_DESKTOP: usize = 12;
pub const PAGE_QUICK: usize = 13;
pub const PAGE_FONTS: usize = 14;
pub const PAGE_APPS: usize = 15;
pub const PAGE_NOTIFICATIONS: usize = 16;
pub const PAGE_PERMISSIONS: usize = 17;
pub const PAGE_USERS: usize = 18;
pub const PAGE_ADMIN: usize = 19;
pub const PAGE_LANGUAGE: usize = 20;
pub const PAGE_KEYBOARD: usize = 21;
pub const PAGE_UPDATE: usize = 22;
pub const PAGE_BACKUP: usize = 23;
pub const PAGE_RECOVERY: usize = 24;
pub const PAGE_ABOUT: usize = 25;
pub const PAGE_COUNT: usize = 26;
pub const PAGE_HOME: usize = PAGE_COUNT;

#[derive(Debug, Clone, Copy)]
pub struct CategoryDef {
    pub group: usize,
    pub title_key: &'static str,
    pub title_def: &'static str,
    pub desc_key: &'static str,
    pub desc_def: &'static str,
    pub icon: IconId,
}

pub const GROUPS: [(&str, &str); 6] = [
    ("settings.group.connections", "CONNECTIONS"),
    ("settings.group.devices", "DEVICES"),
    ("settings.group.personalization", "PERSONALIZATION"),
    ("settings.group.apps_notif", "APPS & NOTIFICATIONS"),
    ("settings.group.users", "USERS"),
    ("settings.group.system", "SYSTEM"),
];

pub const CATEGORIES: [CategoryDef; PAGE_COUNT] = [
    // Connections
    CategoryDef {
        group: 0,
        title_key: "settings.cat.wifi.title",
        title_def: "Wi-Fi",
        desc_key: "settings.cat.wifi.desc",
        desc_def: "Wireless networks, hotspot and airplane mode",
        icon: IconId::Wifi,
    },
    CategoryDef {
        group: 0,
        title_key: "settings.cat.ethernet.title",
        title_def: "Ethernet",
        desc_key: "settings.cat.ethernet.desc",
        desc_def: "Wired adapter, IPv4/IPv6, DHCP/SLAAC, DNS and TLS",
        icon: IconId::Network,
    },
    CategoryDef {
        group: 0,
        title_key: "settings.cat.vpn.title",
        title_def: "VPN",
        desc_key: "settings.cat.vpn.desc",
        desc_def: "Encrypted tunnels, WireGuard and kill switch",
        icon: IconId::Vpn,
    },
    CategoryDef {
        group: 0,
        title_key: "settings.cat.hotspot.title",
        title_def: "Hotspot",
        desc_key: "settings.cat.hotspot.desc",
        desc_def: "Share internet connection, SSID, security and band",
        icon: IconId::Hotspot,
    },
    CategoryDef {
        group: 0,
        title_key: "settings.cat.bluetooth.title",
        title_def: "Bluetooth",
        desc_key: "settings.cat.bluetooth.desc",
        desc_def: "Pair, manage and discover devices",
        icon: IconId::Bluetooth,
    },
    CategoryDef {
        group: 0,
        title_key: "settings.cat.location.title",
        title_def: "Location",
        desc_key: "settings.cat.location.desc",
        desc_def: "GPS receiver, accuracy mode and app location access",
        icon: IconId::Location,
    },
    // Devices
    CategoryDef {
        group: 1,
        title_key: "settings.cat.display.title",
        title_def: "Display",
        desc_key: "settings.cat.display.desc",
        desc_def: "Resolution, brightness, night light and visuals",
        icon: IconId::Display,
    },
    CategoryDef {
        group: 1,
        title_key: "settings.cat.sound.title",
        title_def: "Sound Settings",
        desc_key: "settings.cat.sound.desc",
        desc_def: "Output volume, mute and audio devices",
        icon: IconId::Audio,
    },
    CategoryDef {
        group: 1,
        title_key: "settings.cat.mouse.title",
        title_def: "Mouse & Touchpad",
        desc_key: "settings.cat.mouse.desc",
        desc_def: "Pointer and touchpad input devices",
        icon: IconId::Mouse,
    },
    CategoryDef {
        group: 1,
        title_key: "settings.cat.power.title",
        title_def: "Power Settings",
        desc_key: "settings.cat.power.desc",
        desc_def: "Battery, power profiles and saver mode",
        icon: IconId::Battery,
    },
    CategoryDef {
        group: 1,
        title_key: "settings.cat.storage.title",
        title_def: "Storage",
        desc_key: "settings.cat.storage.desc",
        desc_def: "Disks, filesystems and storage space",
        icon: IconId::Disk,
    },
    // Personalization
    CategoryDef {
        group: 2,
        title_key: "settings.cat.appearance.title",
        title_def: "Appearance & Theme",
        desc_key: "settings.cat.appearance.desc",
        desc_def: "Theme, glass blur, opacity and effects",
        icon: IconId::Palette,
    },
    CategoryDef {
        group: 2,
        title_key: "settings.cat.desktop.title",
        title_def: "Desktop & Panel",
        desc_key: "settings.cat.desktop.desc",
        desc_def: "Panel layout, dock geometry and alignment",
        icon: IconId::Sliders,
    },
    CategoryDef {
        group: 2,
        title_key: "settings.cat.quick.title",
        title_def: "Quick Settings",
        desc_key: "settings.cat.quick.desc",
        desc_def: "Quick Settings panel layout, columns and shortcuts",
        icon: IconId::Sliders,
    },
    CategoryDef {
        group: 2,
        title_key: "settings.cat.fonts.title",
        title_def: "Fonts & Typography",
        desc_key: "settings.cat.fonts.desc",
        desc_def: "System font family and text size",
        icon: IconId::Font,
    },
    // Apps & Notifications
    CategoryDef {
        group: 3,
        title_key: "settings.cat.apps.title",
        title_def: "Applications",
        desc_key: "settings.cat.apps.desc",
        desc_def: "Installed apps, process control, data and cache",
        icon: IconId::GridView,
    },
    CategoryDef {
        group: 3,
        title_key: "settings.cat.notifications.title",
        title_def: "Notifications",
        desc_key: "settings.cat.notifications.desc",
        desc_def: "Do Not Disturb, Notification Center and per-app permissions",
        icon: IconId::Bell,
    },
    CategoryDef {
        group: 3,
        title_key: "settings.cat.permissions.title",
        title_def: "Permissions",
        desc_key: "settings.cat.permissions.desc",
        desc_def: "App capabilities, location, camera and privacy rules",
        icon: IconId::ShieldAdmin,
    },
    // Users
    CategoryDef {
        group: 4,
        title_key: "settings.cat.users.title",
        title_def: "User Accounts",
        desc_key: "settings.cat.users.desc",
        desc_def: "Local accounts, passwords, sign-in and session controls",
        icon: IconId::User,
    },
    CategoryDef {
        group: 4,
        title_key: "settings.cat.admin.title",
        title_def: "Administrator Settings",
        desc_key: "settings.cat.admin.desc",
        desc_def: "Permission prompt mode (password or confirm) and privileges",
        icon: IconId::ShieldAdmin,
    },
    // System
    CategoryDef {
        group: 5,
        title_key: "settings.cat.language.title",
        title_def: "Language & Region",
        desc_key: "settings.cat.language.desc",
        desc_def: "System language and localization",
        icon: IconId::Globe,
    },
    CategoryDef {
        group: 5,
        title_key: "settings.cat.keyboard.title",
        title_def: "Keyboard & Input",
        desc_key: "settings.cat.keyboard.desc",
        desc_def: "Keyboard layouts and input devices",
        icon: IconId::Keyboard,
    },
    CategoryDef {
        group: 5,
        title_key: "settings.cat.update.title",
        title_def: "System Update",
        desc_key: "settings.cat.update.desc",
        desc_def: "OTA updates, GitHub / HTTPS server, release channel and history",
        icon: IconId::Download,
    },
    CategoryDef {
        group: 5,
        title_key: "settings.cat.backup.title",
        title_def: "System Backup & Restore",
        desc_key: "settings.cat.backup.desc",
        desc_def: "Restore points, hidden recovery partition and factory reset",
        icon: IconId::Refresh,
    },
    CategoryDef {
        group: 5,
        title_key: "settings.cat.recovery.title",
        title_def: "Recovery & Security",
        desc_key: "settings.cat.recovery.desc",
        desc_def: "Kernel recovery tools and privacy options",
        icon: IconId::ShieldAdmin,
    },
    CategoryDef {
        group: 5,
        title_key: "settings.cat.about.title",
        title_def: "About System",
        desc_key: "settings.cat.about.desc",
        desc_def: "OS version, hardware specs and license",
        icon: IconId::Info,
    },
];

/// Maps an `.artapp` identifier to its matching Artan UI application icon.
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
    } else if low.contains("store") {
        IconId::StoreApp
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

/// Returns the standardized system accent color used across Settings category cards and headers.
pub fn category_accent(theme: &Theme, _page: usize) -> Color {
    theme.accent
}

/// Returns the localized title for a category.
pub fn category_title(loc: &libartan::locale::LocaleCatalog, page: usize) -> String {
    let def = &CATEGORIES[page % PAGE_COUNT];
    loc.tr(def.title_key, def.title_def)
}

/// Returns the localized description for a category.
pub fn category_desc(loc: &libartan::locale::LocaleCatalog, page: usize) -> String {
    let def = &CATEGORIES[page % PAGE_COUNT];
    loc.tr(def.desc_key, def.desc_def)
}

/// Returns the localized uppercase group heading.
pub fn group_title(loc: &libartan::locale::LocaleCatalog, group: usize) -> String {
    let (key, def) = GROUPS[group % GROUPS.len()];
    loc.tr(key, def)
}

/// Clips `a` to `b`, returning an empty rect when there is no overlap.
pub fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = a.right().min(b.right());
    let y1 = a.bottom().min(b.bottom());
    Rect::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
}

/// Returns true for category pages backed by live kernel hardware telemetry.
pub fn is_live_page(page: usize) -> bool {
    matches!(
        page,
        PAGE_WIFI
            | PAGE_ETHERNET
            | PAGE_VPN
            | PAGE_HOTSPOT
            | PAGE_BLUETOOTH
            | PAGE_LOCATION
            | PAGE_DISPLAY
            | PAGE_SOUND
            | PAGE_MOUSE
            | PAGE_POWER
            | PAGE_STORAGE
            | PAGE_UPDATE
            | PAGE_BACKUP
            | PAGE_RECOVERY
            | PAGE_ABOUT
    )
}

/// Case-insensitive ASCII substring test used by settings search.
pub fn contains_query(haystack: &str, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    haystack.to_ascii_lowercase().contains(query_lower)
}


/// Navigation route stored in `AppRouter<SettingsRoute>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsRoute {
    pub page: usize,
    pub sub: SubScreen,
}

impl SettingsRoute {
    pub const fn new(page: usize, sub: SubScreen) -> Self {
        Self { page, sub }
    }
}
