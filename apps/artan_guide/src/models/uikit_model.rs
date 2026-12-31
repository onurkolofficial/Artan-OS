//! # Artan Guide & UI Studio Domain Models (`src/models/uikit_model.rs`)

use alloc::string::String;

use libartan::locale::LocaleCatalog;
use libartan_ui::{Color, IconId, Rect, Theme};

pub const PAGE_HOME: usize = 0;
pub const PAGE_QUICKSTART: usize = 1;
pub const PAGE_APPS: usize = 2;
pub const PAGE_SHORTCUTS: usize = 3;
pub const PAGE_SECURITY: usize = 4;
pub const PAGE_UI_PRINCIPLES: usize = 5;
pub const PAGE_UI_CONTROLS: usize = 6;
pub const PAGE_UI_VIEWS: usize = 7;
pub const PAGE_UI_DIALOGS: usize = 8;

pub const TOPIC_COUNT: usize = 8;

pub const TAG_DLG_FILE: u32 = 1;
pub const TAG_DLG_CONFIRM: u32 = 2;
pub const TAG_DLG_MSG: u32 = 3;
pub const TAG_DLG_PW: u32 = 4;

pub const GROUPS: [(&str, &str); 2] = [
    ("uikit.group.system", "GETTING STARTED & SYSTEM"),
    ("uikit.group.studio", "ARTAN UI DESIGN & STUDIO"),
];

pub struct TopicMeta {
    pub page: usize,
    pub group: usize,
    pub icon: IconId,
    pub title_key: &'static str,
    pub title_def: &'static str,
    pub desc_key: &'static str,
    pub desc_def: &'static str,
    pub keywords: &'static str,
}

pub const TOPICS: [TopicMeta; TOPIC_COUNT] = [
    TopicMeta {
        page: PAGE_QUICKSTART,
        group: 0,
        icon: IconId::Rocket,
        title_key: "uikit.topic.quickstart",
        title_def: "Quick Start",
        desc_key: "uikit.topic.quickstart_desc",
        desc_def: "Desktop tour, Dockbar, workspaces, Snap Layouts, and context menus",
        keywords: "quick start desktop panel dock snap workspace tour hizli baslangic masaustu",
    },
    TopicMeta {
        page: PAGE_APPS,
        group: 0,
        icon: IconId::StoreApp,
        title_key: "uikit.topic.apps",
        title_def: "Built-in Applications",
        desc_key: "uikit.topic.apps_desc",
        desc_def: "Overview and one-click launch for Files, Archive, Notepad, Terminal & more",
        keywords: "apps files archive notepad terminal store monitor settings uygulamalar dosya arsiv",
    },
    TopicMeta {
        page: PAGE_SHORTCUTS,
        group: 0,
        icon: IconId::Keyboard,
        title_key: "uikit.topic.shortcuts",
        title_def: "Keyboard Shortcuts",
        desc_key: "uikit.topic.shortcuts_desc",
        desc_def: "System, window management, File Manager, Archive, and Terminal hotkeys",
        keywords: "keyboard shortcuts hotkeys ctrl alt f2 f5 f8 f9 klavye kisayollar",
    },
    TopicMeta {
        page: PAGE_SECURITY,
        group: 0,
        icon: IconId::ShieldAdmin,
        title_key: "uikit.topic.security",
        title_def: "Recovery, Security & OTA",
        desc_key: "uikit.topic.security_desc",
        desc_def: "Hidden ARTAN_RECOVERY, Safe Mode, Ed25519 signing, UAC, and OTA updates",
        keywords: "recovery backup safe mode security uac ed25519 ota update kurtarma guvenlik guncelleme",
    },
    TopicMeta {
        page: PAGE_UI_PRINCIPLES,
        group: 1,
        icon: IconId::Palette,
        title_key: "uikit.topic.design",
        title_def: "Design Language & Theme",
        desc_key: "uikit.topic.design_desc",
        desc_def: "Frosted glass surfaces, Dark/Light tokens, typography, and Ring 3 telemetry",
        keywords: "design theme glass blur light dark colors typography metrics tasarim tema cam renk",
    },
    TopicMeta {
        page: PAGE_UI_CONTROLS,
        group: 1,
        icon: IconId::Sliders,
        title_key: "uikit.topic.controls",
        title_def: "Interactive Controls",
        desc_key: "uikit.topic.controls_desc",
        desc_def: "Live playground for buttons, NumberInput, sliders, toggles, SelectBox & more",
        keywords: "controls buttons slider toggle checkbox radio selectbox number input kontroller bilesen",
    },
    TopicMeta {
        page: PAGE_UI_VIEWS,
        group: 1,
        icon: IconId::Layers,
        title_key: "uikit.topic.views",
        title_def: "Views & Layouts",
        desc_key: "uikit.topic.views_desc",
        desc_def: "Interactive SplitPane, 44px ListView, GridView, and scrollable TextView",
        keywords: "views layouts splitpane listview gridview textview gorunum duzen liste",
    },
    TopicMeta {
        page: PAGE_UI_DIALOGS,
        group: 1,
        icon: IconId::Code,
        title_key: "uikit.topic.dialogs",
        title_def: "Dialogs, Color & SDK",
        desc_key: "uikit.topic.dialogs_desc",
        desc_def: "ColorPicker, Layer 5 system dialogs, context-menu extensions & FileOpProgress",
        keywords: "dialogs color picker password sdk context menu fileop progress diyalog renk",
    },
];

pub struct BuiltinAppCard {
    pub path: &'static str,
    pub icon: IconId,
    pub title_key: &'static str,
    pub title_def: &'static str,
    pub desc_key: &'static str,
    pub desc_def: &'static str,
}

pub const BUILTIN_APPS: [BuiltinAppCard; 8] = [
    BuiltinAppCard {
        path: "/System/Apps/filemanager.artapp",
        icon: IconId::FileManager,
        title_key: "uikit.app.files",
        title_def: "File Manager",
        desc_key: "uikit.app.files_desc",
        desc_def: "Multi-tab VFS browser, drag-and-drop, Trash, and SDK context menus",
    },
    BuiltinAppCard {
        path: "/System/Apps/archive.artapp",
        icon: IconId::ArchiveApp,
        title_key: "uikit.app.archive",
        title_def: "Archive Manager",
        desc_key: "uikit.app.archive_desc",
        desc_def: "ZIP/AES-256, TAR, TAR.GZ, ISO 9660, RAR4/5, GZIP, and CPIO browser & packer",
    },
    BuiltinAppCard {
        path: "/System/Apps/notepad.artapp",
        icon: IconId::Notes,
        title_key: "uikit.app.notepad",
        title_def: "Notepad",
        desc_key: "uikit.app.notepad_desc",
        desc_def: "Multi-tab UTF-8 editor with rich Markdown preview, find/replace, and settings",
    },
    BuiltinAppCard {
        path: "/System/Apps/terminal.artapp",
        icon: IconId::Terminal,
        title_key: "uikit.app.terminal",
        title_def: "Terminal",
        desc_key: "uikit.app.terminal_desc",
        desc_def: "Interactive Ring 3 shell, .artsc automation scripts, and system commands",
    },
    BuiltinAppCard {
        path: "/System/Apps/store.artapp",
        icon: IconId::StoreApp,
        title_key: "uikit.app.store",
        title_def: "Artan Store",
        desc_key: "uikit.app.store_desc",
        desc_def: "Discover, verify, install, and update signed .artapp applications",
    },
    BuiltinAppCard {
        path: "/System/Apps/monitor.artapp",
        icon: IconId::SystemMonitor,
        title_key: "uikit.app.monitor",
        title_def: "System Monitor",
        desc_key: "uikit.app.monitor_desc",
        desc_def: "Live CPU, RAM, Disk % telemetry, running tasks, and New Task launcher",
    },
    BuiltinAppCard {
        path: "/System/Apps/settings.artapp",
        icon: IconId::Settings,
        title_key: "uikit.app.settings",
        title_def: "Control Center",
        desc_key: "uikit.app.settings_desc",
        desc_def: "Themes, frosted glass blur, display, sound, network, backup, and updates",
    },
    BuiltinAppCard {
        path: "/System/Apps/devices.artapp",
        icon: IconId::DeviceManager,
        title_key: "uikit.app.devices",
        title_def: "Device Manager",
        desc_key: "uikit.app.devices_desc",
        desc_def: "Inspect PCI, storage, network, audio, display, USB, and .artdrv drivers",
    },
];

pub fn topic_for_page(page: usize) -> Option<&'static TopicMeta> {
    TOPICS.iter().find(|t| t.page == page)
}

pub fn topic_title(loc: &LocaleCatalog, page: usize) -> String {
    if let Some(t) = topic_for_page(page) {
        loc.tr(t.title_key, t.title_def)
    } else {
        loc.tr("uikit.title", "Artan Guide & UI Studio")
    }
}

pub fn topic_desc(loc: &LocaleCatalog, page: usize) -> String {
    if let Some(t) = topic_for_page(page) {
        loc.tr(t.desc_key, t.desc_def)
    } else {
        String::new()
    }
}

pub fn topic_accent(theme: &Theme, page: usize) -> Color {
    match page {
        PAGE_QUICKSTART => theme.accent,
        PAGE_APPS => Color::rgb(14, 165, 233),
        PAGE_SHORTCUTS => Color::rgb(139, 92, 246),
        PAGE_SECURITY => theme.ok_green,
        PAGE_UI_PRINCIPLES => Color::rgb(236, 72, 153),
        PAGE_UI_CONTROLS => theme.accent,
        PAGE_UI_VIEWS => theme.warn_amber,
        PAGE_UI_DIALOGS => Color::rgb(99, 102, 241),
        _ => theme.accent,
    }
}

pub fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = a.right().min(b.right());
    let y2 = a.bottom().min(b.bottom());
    Rect::new(x1, y1, (x2 - x1).max(0), (y2 - y1).max(0))
}
