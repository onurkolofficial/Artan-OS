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
pub const ID_THEME_DARK: WidgetId = 20;
pub const ID_THEME_LIGHT: WidgetId = 21;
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

// ── Desktop & Panel ────────────────────────────────────────────────────────
pub const ID_PANEL_TOP: WidgetId = 22;
pub const ID_PANEL_BOT: WidgetId = 23;
pub const ID_PANEL_BOTH: WidgetId = 24;
pub const ID_FLOAT_TOG: WidgetId = 25;
pub const ID_DOCK_TOG: WidgetId = 26;
pub const ID_DOCK_W_FULL: WidgetId = 27;
pub const ID_DOCK_W_CONTENT: WidgetId = 28;
pub const ID_DOCK_A_LEFT: WidgetId = 50;
pub const ID_DOCK_A_CENTER: WidgetId = 51;
pub const ID_DOCK_A_RIGHT: WidgetId = 52;

// ── Display ────────────────────────────────────────────────────────────────
pub const ID_RES_1024: WidgetId = 80;
pub const ID_RES_1280: WidgetId = 81;
pub const ID_RES_1600: WidgetId = 82;
pub const ID_RES_1920: WidgetId = 83;
pub const ID_NIGHT_TOG: WidgetId = 84;
pub const ID_BRIGHT_70: WidgetId = 85;
pub const ID_BRIGHT_85: WidgetId = 86;
pub const ID_BRIGHT_100: WidgetId = 87;

// ── Sound ──────────────────────────────────────────────────────────────────
pub const ID_AUD_VOLDN: WidgetId = 88;
pub const ID_AUD_VOLUP: WidgetId = 89;
pub const ID_AUD_MUTE: WidgetId = 90;
pub const ID_AUD_CHIME: WidgetId = 91;

// ── Language / Keyboard / Fonts / Session ─────────────────────────────────
pub const ID_LANG_BASE: WidgetId = 60;
pub const ID_KBD_TRQ: WidgetId = 40;
pub const ID_KBD_TRF: WidgetId = 41;
pub const ID_KBD_US: WidgetId = 42;
pub const ID_FONT_PREV: WidgetId = 49;
pub const ID_FONT_NEXT: WidgetId = 43;
pub const ID_FSIZE_SM: WidgetId = 53;
pub const ID_FSIZE_MD: WidgetId = 54;
pub const ID_FSIZE_LG: WidgetId = 55;
pub const ID_FSIZE_XL: WidgetId = 56;
pub const ID_LOCK_NOW: WidgetId = 44;
pub const ID_RECOVERY_OPEN: WidgetId = 45;
pub const ID_SWITCH_USER: WidgetId = 46;
pub const ID_SIGN_OUT: WidgetId = 47;
pub const ID_BOOT_LOGIN_TOG: WidgetId = 48;

// ── System / service pages ─────────────────────────────────────────────────
pub const ID_REFRESH_HW: WidgetId = 120;
pub const ID_POWER_REFRESH: WidgetId = 121;
pub const ID_POWER_PERF: WidgetId = 123;
pub const ID_POWER_BAL: WidgetId = 124;
pub const ID_POWER_SAVE: WidgetId = 125;
pub const ID_BT_ON: WidgetId = 126;
pub const ID_BT_OFF: WidgetId = 127;
pub const ID_QUICK_TOGGLE: WidgetId = 130;
pub const ID_QUICK_NOTIF: WidgetId = 131;
pub const ID_QUICK_DND: WidgetId = 132;
pub const ID_QUICK_CLEAR: WidgetId = 133;

pub const PAGE_NETWORK: usize = 0;
pub const PAGE_BLUETOOTH: usize = 1;
pub const PAGE_DISPLAY: usize = 2;
pub const PAGE_SOUND: usize = 3;
pub const PAGE_MOUSE: usize = 4;
pub const PAGE_POWER: usize = 5;
pub const PAGE_STORAGE: usize = 6;
pub const PAGE_APPEARANCE: usize = 7;
pub const PAGE_DESKTOP: usize = 8;
pub const PAGE_QUICK: usize = 9;
pub const PAGE_LANGUAGE: usize = 10;
pub const PAGE_KEYBOARD: usize = 11;
pub const PAGE_FONTS: usize = 12;
pub const PAGE_USERS: usize = 13;
pub const PAGE_RECOVERY: usize = 14;
pub const PAGE_COUNT: usize = 15;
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
        title_key: "settings.cat.network.title",
        title_def: "Network & Internet",
        desc_key: "settings.cat.network.desc",
        desc_def: "Ethernet, Wi-Fi, IP and link status",
        icon: IconId::Network,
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
        title_def: "Sound & PipeWire",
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
];

/// Returns the prominent accent color used for a category's icon tile and hover rim.
pub fn category_accent(theme: &Theme, page: usize) -> Color {
    let pal = [
        Color::rgb(80, 168, 255),
        Color::rgb(112, 130, 255),
        Color::rgb(100, 170, 255),
        Color::rgb(194, 128, 255),
        Color::rgb(110, 138, 255),
        Color::rgb(92, 188, 176),
        Color::rgb(255, 180, 84),
        Color::rgb(168, 120, 255),
        Color::rgb(82, 172, 255),
        Color::rgb(120, 196, 240),
        Color::rgb(255, 182, 98),
        Color::rgb(106, 154, 255),
        Color::rgb(198, 126, 245),
        Color::rgb(104, 204, 192),
        Color::rgb(126, 142, 255),
    ];
    let c = pal[page % pal.len()];
    if theme.is_light {
        c.darken(24)
    } else {
        c
    }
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
        PAGE_NETWORK
            | PAGE_BLUETOOTH
            | PAGE_DISPLAY
            | PAGE_SOUND
            | PAGE_MOUSE
            | PAGE_POWER
            | PAGE_STORAGE
    )
}

/// Case-insensitive ASCII substring test used by settings search.
pub fn contains_query(haystack: &str, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    haystack.to_ascii_lowercase().contains(query_lower)
}
