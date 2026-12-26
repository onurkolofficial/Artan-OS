//! Settings app data model: category catalog, grouping, widget IDs, and layout helpers.

use libartan_ui::{Color, IconId, Rect, Theme, WidgetId};

use alloc::string::String;

// ── Header / navigation widget IDs ─────────────────────────────────────────
pub const ID_TOP_BACK: WidgetId = 100;
pub const ID_TOP_FWD: WidgetId = 101;
pub const ID_TOP_HOME: WidgetId = 102;

pub const ID_HOME_CARD_BASE: WidgetId = 200;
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

pub const TAG_WP_OPEN: u32 = 101;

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
pub const ID_QUICK_DND: WidgetId = 132;
pub const ID_QUICK_CLEAR: WidgetId = 133;
pub const ID_WIFI_TOG: WidgetId = 135;
pub const ID_WIFI_P1: WidgetId = 136;
pub const ID_WIFI_P2: WidgetId = 137;
pub const ID_WIFI_P3: WidgetId = 138;
pub const ID_NET_DHCP: WidgetId = 139;
pub const ID_NET_PING: WidgetId = 140;
pub const ID_NET_NTP: WidgetId = 141;
pub const ID_AUD_MUTE_TOG: WidgetId = 142;
pub const ID_AUD_DND_TOG: WidgetId = 143;
pub const ID_AUD_BELL: WidgetId = 144;
pub const ID_AUD_BASS: WidgetId = 145;
pub const ID_PWR_LOCK: WidgetId = 195;
pub const ID_PWR_REBOOT: WidgetId = 196;
pub const ID_PWR_SHUTDOWN: WidgetId = 197;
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
pub const ID_WIFI_HOTSPOT_TOG: WidgetId = 321;
pub const ID_WIFI_AUTOCONN_TOG: WidgetId = 322;
pub const ID_WIFI_RANDMAC_TOG: WidgetId = 323;
pub const ID_SEG_WIFI_BAND: WidgetId = 325;
pub const ID_WIFI_ADV_SUB: WidgetId = 330;
pub const ID_WIFI_HW_SUB: WidgetId = 331;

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
    EthernetAdvanced,
    EthernetHardware,
    TlsCertificates,
    VpnAdvanced,
    VpnHardware,
    BluetoothAdvanced,
    BluetoothHardware,
    DisplayHardware,
    SoundHardware,
    MouseHardware,
    PowerHardware,
    StorageMaintenance,
    StorageHardware,
}

pub const PAGE_WIFI: usize = 0;
pub const PAGE_ETHERNET: usize = 1;
pub const PAGE_VPN: usize = 2;
pub const PAGE_BLUETOOTH: usize = 3;
pub const PAGE_DISPLAY: usize = 4;
pub const PAGE_SOUND: usize = 5;
pub const PAGE_MOUSE: usize = 6;
pub const PAGE_POWER: usize = 7;
pub const PAGE_STORAGE: usize = 8;
pub const PAGE_APPEARANCE: usize = 9;
pub const PAGE_DESKTOP: usize = 10;
pub const PAGE_QUICK: usize = 11;
pub const PAGE_LANGUAGE: usize = 12;
pub const PAGE_KEYBOARD: usize = 13;
pub const PAGE_FONTS: usize = 14;
pub const PAGE_USERS: usize = 15;
pub const PAGE_RECOVERY: usize = 16;
pub const PAGE_ABOUT: usize = 17;
pub const PAGE_COUNT: usize = 18;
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

pub const GROUPS: [(&str, &str); 4] = [
    ("settings.group.connections", "CONNECTIONS"),
    ("settings.group.devices", "DEVICES"),
    ("settings.group.personalization", "PERSONALIZATION"),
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
        title_key: "settings.cat.bluetooth.title",
        title_def: "Bluetooth",
        desc_key: "settings.cat.bluetooth.desc",
        desc_def: "Pair, manage and discover devices",
        icon: IconId::Bluetooth,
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
        title_def: "Quick Settings & Notifications",
        desc_key: "settings.cat.quick.desc",
        desc_def: "Notification center and quick toggles",
        icon: IconId::Bell,
    },
    // System
    CategoryDef {
        group: 3,
        title_key: "settings.cat.language.title",
        title_def: "Language & Region",
        desc_key: "settings.cat.language.desc",
        desc_def: "System language and localization",
        icon: IconId::Globe,
    },
    CategoryDef {
        group: 3,
        title_key: "settings.cat.keyboard.title",
        title_def: "Keyboard & Input",
        desc_key: "settings.cat.keyboard.desc",
        desc_def: "Keyboard layouts and input devices",
        icon: IconId::Keyboard,
    },
    CategoryDef {
        group: 3,
        title_key: "settings.cat.fonts.title",
        title_def: "Fonts & Typography",
        desc_key: "settings.cat.fonts.desc",
        desc_def: "System font family and text size",
        icon: IconId::Font,
    },
    CategoryDef {
        group: 3,
        title_key: "settings.cat.users.title",
        title_def: "Users & Session",
        desc_key: "settings.cat.users.desc",
        desc_def: "Active user, sign-in and session controls",
        icon: IconId::UserSwitch,
    },
    CategoryDef {
        group: 3,
        title_key: "settings.cat.recovery.title",
        title_def: "Recovery & Security",
        desc_key: "settings.cat.recovery.desc",
        desc_def: "Kernel recovery tools and privacy options",
        icon: IconId::ShieldAdmin,
    },
    CategoryDef {
        group: 3,
        title_key: "settings.cat.about.title",
        title_def: "About System",
        desc_key: "settings.cat.about.desc",
        desc_def: "OS version, hardware specs and license",
        icon: IconId::Info,
    },
];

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
            | PAGE_BLUETOOTH
            | PAGE_DISPLAY
            | PAGE_SOUND
            | PAGE_MOUSE
            | PAGE_POWER
            | PAGE_STORAGE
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
