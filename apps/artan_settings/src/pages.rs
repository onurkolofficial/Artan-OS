//! Declarative category-page content: settings blocks, rendering, search filtering, and actions.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::locale_eq;
use libartan::{
    audio_play_tone, create_dir, exec_shell, list_dir_entries, notify, remove, spawn_app, sync,
    uptime_ms, write_file,
};
use libartan_ui::{
    draw_button, draw_card, draw_icon, draw_option_list, draw_option_row, draw_outline_icon,
    draw_progress_bar, draw_section_header, draw_segmented_control, draw_slider, draw_spinner,
    draw_stacked_bar, draw_subpage_nav_row, interact_option_list, option_list_height, ArtanWindow,
    BarSegment, ButtonVariant, Canvas, Color, GridAction, IconId, OptionListItem, PointerEvent,
    Rect, SegmentedControl, Slider, SubPage, SubPageAction, Theme, WidgetId,
};
use libartan_ui::CSD_HEADER_H;

use crate::app::{
    format_bytes_human, SettingsWindow, STOR_CAT_APPS, STOR_CAT_ARCHIVES, STOR_CAT_AUDIO,
    STOR_CAT_COUNT, STOR_CAT_DOCS, STOR_CAT_IMAGES, STOR_CAT_OTHER, STOR_CAT_SYSTEM,
    STOR_CAT_TEMP, STOR_CAT_VIDEOS,
};
use crate::model::*;

const BLOCK_GAP: i32 = 8;
const ROW_H: i32 = 66;
const BUTTON_W: i32 = 132;
const CHOICE_H: i32 = 92;

#[derive(Clone)]
pub(crate) enum PageAction {
    Command(String),
    AudioChime,
    AudioTone(u32, u32),
    BrowseWallpaper,
    EmptyTrash,
    ClearTempFiles,
    RescanStorage,
    RefreshHw,
    SetLang(usize),
    OpenQuick,
    OpenNotifications,
    DndToggle,
    NotificationsClear,
    OpenSubScreen(SubScreen),
    GenerateSystemReport,
    RefreshApps,
    OpenAppDetail(String),
    AppOpen(String),
    AppForceStop(String),
    AppClearDataConfirm(String, String),
    AppClearCache(String),
    AppUninstallConfirm(String, String),
    OpenUserDetail(String),
    UserAddPrompt,
    UserChangePasswordPrompt(String),
    UserSetRole(String, String),
    UserDeleteConfirm(String, String),
    AdminTestPrompt,
    AdminResetPermsConfirm,
    ToggleAppNotif(String, bool),
    ResetAppNotifs,
    ToggleAppLocation(String, bool),
    ResetAppLocations,
}

const FONT_FAMILIES: [(&str, &str); 5] = [
    ("artan", "Artan Sans Regular"),
    ("artan-light", "Artan Sans Light"),
    ("artan-medium", "Artan Sans Medium"),
    ("artan-semibold", "Artan Sans SemiBold"),
    ("artan-bold", "Artan Sans Bold"),
];

const TZ_CHOICES: [(&str, &str); 7] = [
    ("-8", "UTC-08:00 (Pacific)"),
    ("-5", "UTC-05:00 (New York)"),
    ("0", "UTC+00:00 (London / UTC)"),
    ("+1", "UTC+01:00 (Berlin / CET)"),
    ("+3", "UTC+03:00 (Istanbul)"),
    ("+5:30", "UTC+05:30 (New Delhi)"),
    ("+9", "UTC+09:00 (Tokyo)"),
];

struct ChoiceOption {
    id: WidgetId,
    rect: Rect,
    label: String,
    variant: ButtonVariant,
    action: PageAction,
}

struct ListEntry {
    id: WidgetId,
    title: String,
    subtitle: String,
    badge: String,
    icon: Option<IconId>,
    selected: bool,
    action: PageAction,
}

enum Block {
    Section {
        rect: Rect,
        title: String,
        subtitle: Option<String>,
    },
    Toggle {
        rect: Rect,
        id: WidgetId,
        title: String,
        desc: String,
        icon: IconId,
        checked: bool,
        action: PageAction,
    },
    Button {
        rect: Rect,
        action_rect: Rect,
        id: WidgetId,
        title: String,
        desc: String,
        icon: IconId,
        label: String,
        variant: ButtonVariant,
        action: PageAction,
    },
    Choice {
        rect: Rect,
        title: String,
        desc: String,
        icon: IconId,
        options: Vec<ChoiceOption>,
    },
    OptionList {
        rect: Rect,
        items: Vec<ListEntry>,
    },
    Segmented {
        rect: Rect,
        seg_rect: Rect,
        id_base: WidgetId,
        title: String,
        desc: String,
        icon: IconId,
        labels: Vec<String>,
        selected: Option<usize>,
        actions: Vec<PageAction>,
    },
    Slider {
        rect: Rect,
        slider_rect: Rect,
        id: WidgetId,
        title: String,
        desc: String,
        icon: IconId,
        value: i32,
        min: i32,
        max: i32,
        suffix: String,
        cmd_prefix: String,
    },
    WallpaperGrid {
        rect: Rect,
    },
    ColorPickerBox {
        rect: Rect,
        reset_rect: Rect,
    },
    ResSelect {
        rect: Rect,
        select_rect: Rect,
        detect_rect: Rect,
        title: String,
        desc: String,
        icon: IconId,
    },
    SelectRow {
        rect: Rect,
        select_rect: Rect,
        title: String,
        desc: String,
        icon: IconId,
    },
    StorageDriveSelect {
        rect: Rect,
        select_rect: Rect,
        rescan_rect: Rect,
        title: String,
        desc: String,
        icon: IconId,
    },
    StorageChart {
        rect: Rect,
    },
    StorageCategoryRow {
        rect: Rect,
        id: WidgetId,
        title: String,
        subtitle: String,
        size_label: String,
        pct: u8,
        color: Color,
        icon: IconId,
        action: PageAction,
    },
    MonitorArrange {
        rect: Rect,
    },
    AboutHero {
        rect: Rect,
    },
    AppSearchBar {
        rect: Rect,
        input_rect: Rect,
        refresh_rect: Rect,
    },
    AppRow {
        rect: Rect,
        id: WidgetId,
        icon: IconId,
        name: String,
        subtitle: String,
        badge: String,
        running: bool,
        is_critical: bool,
        app_id: String,
    },
    AppHero {
        rect: Rect,
        icon: IconId,
        name: String,
        app_id: String,
        version: String,
        running_pid: u64,
        is_critical: bool,
        signature: String,
    },
    SubNavRow {
        rect: Rect,
        id: WidgetId,
        title: String,
        desc: String,
        badge: String,
        icon: IconId,
        sub: SubScreen,
    },
    DeveloperCredits {
        rect: Rect,
        btn_rect: Rect,
    },
    AiNotice {
        rect: Rect,
    },
    QuickSettingsConfig {
        rect: Rect,
        row1_rect: Rect,
        tog_rect: Rect,
        seg_rect: Rect,
        fullscreen: bool,
        cols: u8,
    },
    Meter {
        rect: Rect,
        title: String,
        desc: String,
        icon: IconId,
        value: u8,
        danger: bool,
    },
    Info {
        rect: Rect,
        title: String,
        icon: IconId,
        lines: Vec<String>,
    },
    Note {
        rect: Rect,
        text: String,
    },
}

fn block_rect(block: &Block) -> Rect {
    match block {
        Block::Section { rect, .. }
        | Block::Toggle { rect, .. }
        | Block::Button { rect, .. }
        | Block::Choice { rect, .. }
        | Block::OptionList { rect, .. }
        | Block::Segmented { rect, .. }
        | Block::Slider { rect, .. }
        | Block::WallpaperGrid { rect }
        | Block::ColorPickerBox { rect, .. }
        | Block::ResSelect { rect, .. }
        | Block::SelectRow { rect, .. }
        | Block::StorageDriveSelect { rect, .. }
        | Block::StorageChart { rect }
        | Block::StorageCategoryRow { rect, .. }
        | Block::MonitorArrange { rect }
        | Block::AboutHero { rect }
        | Block::AppSearchBar { rect, .. }
        | Block::AppRow { rect, .. }
        | Block::AppHero { rect, .. }
        | Block::SubNavRow { rect, .. }
        | Block::DeveloperCredits { rect, .. }
        | Block::AiNotice { rect }
        | Block::QuickSettingsConfig { rect, .. }
        | Block::Meter { rect, .. }
        | Block::Info { rect, .. }
        | Block::Note { rect, .. } => *rect,
    }
}

fn block_matches(block: &Block, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    let hit = |s: &str| contains_query(s, query);
    match block {
        Block::Section { title, subtitle, .. } => {
            hit(title) || subtitle.as_deref().map_or(false, hit)
        }
        Block::Toggle { title, desc, .. } => hit(title) || hit(desc),
        Block::Button {
            title, desc, label, ..
        } => hit(title) || hit(desc) || hit(label),
        Block::Choice {
            title,
            desc,
            options,
            ..
        } => hit(title) || hit(desc) || options.iter().any(|o| hit(&o.label)),
        Block::OptionList { items, .. } => items
            .iter()
            .any(|it| hit(&it.title) || hit(&it.subtitle) || hit(&it.badge)),
        Block::Segmented {
            title,
            desc,
            labels,
            ..
        } => hit(title) || hit(desc) || labels.iter().any(|l| hit(l)),
        Block::Slider { title, desc, .. } => hit(title) || hit(desc),
        Block::WallpaperGrid { .. } => hit("wallpaper") || hit("duvar"),
        Block::ColorPickerBox { .. } => hit("accent") || hit("color") || hit("renk") || hit("vurgu"),
        Block::ResSelect { title, desc, .. } => {
            hit(title) || hit(desc) || hit("resolution") || hit("cozunurluk") || hit("monitor")
        }
        Block::SelectRow { title, desc, .. } => hit(title) || hit(desc),
        Block::StorageDriveSelect { title, desc, .. } => {
            hit(title) || hit(desc) || hit("drive") || hit("disk") || hit("volume") || hit("birim")
        }
        Block::StorageChart { .. } => {
            hit("storage") || hit("disk") || hit("usage") || hit("depolama") || hit("grafik")
        }
        Block::StorageCategoryRow {
            title,
            subtitle,
            size_label,
            ..
        } => hit(title) || hit(subtitle) || hit(size_label),
        Block::AppSearchBar { .. } => true,
        Block::AppRow {
            name,
            subtitle,
            app_id,
            ..
        } => hit(name) || hit(subtitle) || hit(app_id),
        Block::AppHero { name, app_id, .. } => hit(name) || hit(app_id),
        Block::MonitorArrange { .. } => {
            hit("monitor") || hit("ekran") || hit("mirror") || hit("extend") || hit("yansit") || hit("genislet")
        }
        Block::AboutHero { .. } => hit("artan") || hit("about") || hit("hakkinda") || hit("version") || hit("surum"),
        Block::SubNavRow { title, desc, .. } => hit(title) || hit(desc),
        Block::DeveloperCredits { .. } => {
            hit("developer") || hit("license") || hit("turkiye") || hit("report") || hit("gelistirici") || hit("lisans") || hit("rapor")
        }
        Block::AiNotice { .. } => {
            hit("artificial") || hit("intelligence") || hit("ai") || hit("yapay") || hit("zeka")
        }
        Block::QuickSettingsConfig { .. } => {
            hit("quick") || hit("fullscreen") || hit("column") || hit("hizli") || hit("sutun") || hit("tam ekran")
        }
        Block::Meter { title, desc, .. } => hit(title) || hit(desc),
        Block::Info { title, lines, .. } => hit(title) || lines.iter().any(|l| hit(l)),
        Block::Note { text, .. } => hit(text),
    }
}

fn push_section(
    blocks: &mut Vec<Block>,
    x: i32,
    w: i32,
    y: &mut i32,
    title: String,
    subtitle: Option<String>,
) {
    let h = if subtitle.is_some() { 44 } else { 30 };
    blocks.push(Block::Section {
        rect: Rect::new(x, *y, w, h),
        title,
        subtitle,
    });
    *y += h + BLOCK_GAP;
}

#[allow(clippy::too_many_arguments)]
fn push_toggle(
    blocks: &mut Vec<Block>,
    x: i32,
    w: i32,
    y: &mut i32,
    id: WidgetId,
    title: String,
    desc: String,
    icon: IconId,
    checked: bool,
    action: PageAction,
) {
    blocks.push(Block::Toggle {
        rect: Rect::new(x, *y, w, ROW_H),
        id,
        title,
        desc,
        icon,
        checked,
        action,
    });
    *y += ROW_H + BLOCK_GAP;
}

#[allow(clippy::too_many_arguments)]
fn push_button(
    blocks: &mut Vec<Block>,
    x: i32,
    w: i32,
    y: &mut i32,
    id: WidgetId,
    title: String,
    desc: String,
    icon: IconId,
    label: String,
    variant: ButtonVariant,
    action: PageAction,
) {
    let rect = Rect::new(x, *y, w, ROW_H);
    let action_rect = Rect::new(
        rect.right() - 14 - BUTTON_W,
        rect.y + (rect.h - 32) / 2,
        BUTTON_W,
        32,
    );
    blocks.push(Block::Button {
        rect,
        action_rect,
        id,
        title,
        desc,
        icon,
        label,
        variant,
        action,
    });
    *y += ROW_H + BLOCK_GAP;
}

#[allow(clippy::too_many_arguments)]
fn push_segmented(
    blocks: &mut Vec<Block>,
    x: i32,
    w: i32,
    y: &mut i32,
    id_base: WidgetId,
    title: String,
    desc: String,
    icon: IconId,
    labels: Vec<String>,
    selected: Option<usize>,
    actions: Vec<PageAction>,
) {
    let rect = Rect::new(x, *y, w, 96);
    let seg_rect = Rect::new(x + 12, *y + 52, (w - 24).max(120), 34);
    blocks.push(Block::Segmented {
        rect,
        seg_rect,
        id_base,
        title,
        desc,
        icon,
        labels,
        selected,
        actions,
    });
    *y += 96 + BLOCK_GAP;
}

#[allow(clippy::too_many_arguments)]
fn push_slider(
    blocks: &mut Vec<Block>,
    x: i32,
    w: i32,
    y: &mut i32,
    id: WidgetId,
    title: String,
    desc: String,
    icon: IconId,
    value: i32,
    min: i32,
    max: i32,
    suffix: &str,
    cmd_prefix: &str,
) {
    let h = 64;
    let rect = Rect::new(x, *y, w, h);
    let slider_w = (w * 42 / 100).clamp(180, 320);
    let slider_rect = Rect::new(rect.right() - 14 - slider_w, rect.y + (h - 32) / 2, slider_w, 32);
    blocks.push(Block::Slider {
        rect,
        slider_rect,
        id,
        title,
        desc,
        icon,
        value: value.clamp(min, max),
        min,
        max,
        suffix: String::from(suffix),
        cmd_prefix: String::from(cmd_prefix),
    });
    *y += h + 6;
}

fn push_choice(
    blocks: &mut Vec<Block>,
    x: i32,
    w: i32,
    y: &mut i32,
    title: String,
    desc: String,
    icon: IconId,
    options: Vec<ChoiceOption>,
) {
    blocks.push(Block::Choice {
        rect: Rect::new(x, *y, w, CHOICE_H),
        title,
        desc,
        icon,
        options,
    });
    *y += CHOICE_H + BLOCK_GAP;
}

fn push_option_list(
    blocks: &mut Vec<Block>,
    x: i32,
    w: i32,
    y: &mut i32,
    items: Vec<ListEntry>,
) {
    let h = option_list_height(items.len());
    blocks.push(Block::OptionList {
        rect: Rect::new(x, *y, w, h),
        items,
    });
    *y += h + BLOCK_GAP;
}

/// Builds the horizontal rects for a choice row's option buttons.
fn choice_option_rects(
    rect: Rect,
    count: usize,
    labels: &[String],
    selected: &[bool],
    variants: &[ButtonVariant],
    actions: Vec<PageAction>,
    ids: &[WidgetId],
) -> Vec<ChoiceOption> {
    let n = count.max(1) as i32;
    let gap = 8;
    let avail = (rect.w - 24).max(40);
    let item_w = ((avail - gap * (n - 1)) / n).max(40);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let r = Rect::new(
            rect.x + 12 + (i as i32) * (item_w + gap),
            rect.y + 52,
            item_w,
            30,
        );
        let variant = if variants[i] != ButtonVariant::Standard {
            variants[i]
        } else if selected[i] {
            ButtonVariant::Primary
        } else {
            ButtonVariant::Standard
        };
        out.push(ChoiceOption {
            id: ids.get(i).copied().unwrap_or(0),
            rect: r,
            label: labels.get(i).cloned().unwrap_or_default(),
            variant,
            action: actions.get(i).cloned().unwrap_or(PageAction::RefreshHw),
        });
    }
    out
}

fn fallback_lines(loc: &libartan::locale::LocaleCatalog, key: &str, def: &str) -> Vec<String> {
    vec![loc.tr(key, def)]
}

fn compact_str(lines: &[String], limit: usize) -> Vec<String> {
    lines
        .iter()
        .take(limit)
        .map(|l| {
            let t = l.trim_end();
            if t.chars().count() > 120 {
                let s: String = t.chars().take(117).collect();
                format!("{}...", s)
            } else {
                String::from(t)
            }
        })
        .collect()
}

impl SettingsWindow {
    pub(crate) fn page_content_rect(&self) -> Rect {
        let body = Rect::new(0, CSD_HEADER_H + 8, self.width, (self.height - CSD_HEADER_H - 42).max(120));
        SubPage::content_rect(body, self.sidebar_rect(), self.is_sidebar_hidden(), 14)
    }

    pub(crate) fn page_viewport_rect(&self) -> Rect {
        SubPage::viewport_rect(self.page_content_rect())
    }

    fn display_contains(&self, needle: &str) -> bool {
        if self.display_info.contains(needle) {
            return true;
        }
        self.hw_tabs
            .get(2)
            .and_then(|lines| lines.first())
            .map_or(false, |l| l.contains(needle))
    }

    fn night_light_on(&self) -> bool {
        if self.get("night_light") == "true" {
            return true;
        }
        if self.get("night_light") == "false" {
            return false;
        }
        self.display_contains("NightLight=ON")
            || self.display_contains("Night Light: ON")
            || self.display_contains("Night Light: true")
    }

    fn bluetooth_on(&self) -> bool {
        let bt = self.get("bt");
        if bt == "true" || bt == "false" {
            return bt == "true";
        }
        self.bt_lines.first().map_or(false, |line| {
            line.contains("Guc=true")
                || line.contains("Powered=true")
                || line.contains("powered=true")
                || line.contains("Power=true")
        })
    }

    fn net_info_lines(&self) -> Vec<String> {
        if self.net_lines.is_empty() {
            fallback_lines(
                &self.loc,
                "settings.network.unavailable",
                "No network adapter telemetry available",
            )
        } else {
            compact_str(&self.net_lines, 8)
        }
    }

    fn bt_info_lines(&self) -> Vec<String> {
        if self.bt_lines.is_empty() {
            fallback_lines(
                &self.loc,
                "settings.bluetooth.unavailable",
                "No Bluetooth adapter telemetry available",
            )
        } else {
            compact_str(&self.bt_lines, 8)
        }
    }

    fn net_hw_lines(&self) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        if let Some(tab) = self.hw_tabs.get(1) {
            for line in tab {
                let low = line.to_ascii_lowercase();
                if low.contains("net")
                    || low.contains("eth")
                    || low.contains("e1000")
                    || low.contains("virtio")
                    || low.contains("rtl")
                    || low.contains("nic")
                    || low.contains("mac")
                    || low.contains("wi-fi")
                    || low.contains("wifi")
                {
                    hits.push(line.clone());
                }
            }
        }
        if hits.is_empty() {
            hits = self.net_info_lines();
        }
        compact_str(&hits, 10)
    }

    fn bt_hw_lines(&self) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        if let Some(tab) = self.hw_tabs.get(1) {
            for line in tab {
                let low = line.to_ascii_lowercase();
                if low.contains("bluetooth") || low.contains("hci") || low.contains("bt") {
                    hits.push(line.clone());
                }
            }
        }
        let prof = self.get("bt_profile");
        let prof_disp = if prof == "hfp" { "HFP (Hands-Free)" } else { "A2DP (High Quality)" };
        let auto_rec = self.get("bt_autoconnect") != "false";
        hits.push(format!(
            "{}: {} | {}: {}",
            self.loc.tr("settings.bluetooth.audio_profile", "Audio Profile"),
            prof_disp,
            self.loc.tr("settings.bluetooth.autoconnect", "Auto-Reconnect"),
            if auto_rec {
                self.loc.tr("settings.common.on", "On")
            } else {
                self.loc.tr("settings.common.off", "Off")
            }
        ));
        compact_str(&hits, 10)
    }

    fn push_net_diag_choice(&self, blocks: &mut Vec<Block>, x: i32, w: i32, y: &mut i32) {
        let drect = Rect::new(x, *y, w, CHOICE_H);
        let dlabels = vec![
            self.loc.tr("settings.network.dhcp", "Renew DHCP"),
            self.loc.tr("settings.network.slaac", "IPv6 SLAAC"),
            self.loc.tr("settings.network.ping", "Ping Gateway"),
            self.loc.tr("settings.network.ping6", "Ping6 Router"),
            self.loc.tr("settings.network.ntp", "Sync NTP"),
        ];
        let dsel = vec![false; 5];
        let dvars = vec![
            ButtonVariant::Primary,
            ButtonVariant::Standard,
            ButtonVariant::Standard,
            ButtonVariant::Standard,
            ButtonVariant::Standard,
        ];
        let dids = [ID_NET_DHCP, ID_ETH_SLAAC_BTN, ID_NET_PING, ID_NET_PING6, ID_NET_NTP];
        let dacts = vec![
            PageAction::Command(String::from("dhcp")),
            PageAction::Command(String::from("net slaac")),
            PageAction::Command(String::from("ping 10.0.2.2")),
            PageAction::Command(String::from("ping6")),
            PageAction::Command(String::from("ntp")),
        ];
        let dopts = choice_option_rects(drect, 5, &dlabels, &dsel, &dvars, dacts, &dids);
        push_choice(
            blocks,
            x,
            w,
            y,
            self.loc.tr("settings.network.diag", "Network Diagnostics & Tools"),
            self.loc.tr(
                "settings.network.diag_desc",
                "Lease IPv4 DHCP, solicit IPv6 SLAAC, test ICMP/ICMPv6 reachability, or sync SNTP",
            ),
            IconId::Network,
            dopts,
        );
    }

    fn push_tls_certs_subpage(&self, blocks: &mut Vec<Block>, x: i32, w: i32, y: &mut i32) {
        let tls_strict = self.get("tls_strict_verify") != "false";
        let ca_count = {
            let c = self.get("root_ca_count");
            if c.is_empty() { "0" } else { c }
        };
        push_section(
            blocks,
            x,
            w,
            y,
            self.loc.tr("settings.tls.title", "TLS Certificates & Root CAs"),
            Some(self.loc.tr(
                "settings.tls.subtitle",
                "RFC 8446 TLS 1.3 X.509 chain verification (RSA-PSS, ECDSA P-256) and /System/Security/roots.ca",
            )),
        );
        push_toggle(
            blocks,
            x,
            w,
            y,
            ID_TLS_STRICT_TOG,
            self.loc.tr("settings.tls.strict", "Strict TLS 1.3 X.509 Verification"),
            self.loc.tr(
                "settings.tls.strict_desc",
                "Enforce Root CA chain trust, SAN hostname matching and UTC validity on all HTTPS connections",
            ),
            IconId::ShieldAdmin,
            tls_strict,
            PageAction::Command(String::from(if tls_strict {
                "net tls relaxed"
            } else {
                "net tls strict"
            })),
        );
        push_button(
            blocks,
            x,
            w,
            y,
            ID_TLS_SELF_TEST,
            self.loc.tr("settings.tls.selftest", "Crypto & X.509 Self-Test"),
            self.loc.tr(
                "settings.tls.selftest_desc",
                "Verify SHA-384, RSA-PSS, PKCS#1 v1.5, ECDSA P-256 and X.509 chain test vectors",
            ),
            IconId::CheckCircle,
            self.loc.tr("settings.tls.run_test", "Run Tests"),
            ButtonVariant::Primary,
            PageAction::Command(String::from("crypto test")),
        );
        push_button(
            blocks,
            x,
            w,
            y,
            ID_TLS_RELOAD_CA,
            self.loc.tr("settings.tls.reload", "Reload Root CA Trust Store"),
            format!(
                "{} ({} Root CAs)",
                self.loc.tr("settings.tls.reload_desc", "Re-read /System/Security/roots.ca and custom anchors"),
                ca_count
            ),
            IconId::Refresh,
            self.loc.tr("settings.action.refresh", "Reload"),
            ButtonVariant::Standard,
            PageAction::Command(String::from("crypto ca reload")),
        );
        let ca_lines = if self.ca_lines.is_empty() {
            vec![String::from("/System/Security/roots.ca (click Reload to inspect)")]
        } else {
            compact_str(&self.ca_lines, 18)
        };
        let ch = 38 + ca_lines.len() as i32 * 18 + 12;
        blocks.push(Block::Info {
            rect: Rect::new(x, *y, w, ch),
            title: self.loc.tr("settings.tls.store_card", "Trusted Root CA Store (/System/Security/roots.ca)"),
            icon: IconId::Lock,
            lines: ca_lines,
        });
        *y += ch + BLOCK_GAP;
    }

    fn display_info_lines(&self) -> Vec<String> {
        let mut lines = vec![self.display_info.clone()];
        if let Some(first) = self.hw_tabs.get(2).and_then(|l| l.first()) {
            if first.trim() != self.display_info.trim() {
                lines.push(first.clone());
            }
        }
        compact_str(&lines, 3)
    }

    fn input_info_lines(&self) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        if let Some(tab) = self.hw_tabs.get(2) {
            for line in tab {
                if line.contains("Input:")
                    || line.contains("USB-HID")
                    || line.contains("HID")
                    || line.contains("Mouse")
                    || line.contains("Touchpad")
                {
                    hits.push(line.clone());
                }
            }
        }
        if hits.is_empty() {
            if let Some(tab) = self.hw_tabs.get(2) {
                hits.extend(tab.iter().take(4).cloned());
            }
        }
        if hits.is_empty() {
            fallback_lines(
                &self.loc,
                "settings.mouse.unavailable",
                "No HID input telemetry available",
            )
        } else {
            compact_str(&hits, 10)
        }
    }

    fn power_info_lines(&self) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        if let Some(tab) = self.hw_tabs.get(0) {
            for line in tab {
                if line.starts_with("Battery:") || line.starts_with("CPU Brand:") {
                    hits.push(line.clone());
                }
            }
        }
        if hits.is_empty() {
            if let Some(tab) = self.hw_tabs.get(0) {
                hits.extend(tab.iter().take(4).cloned());
            }
        }
        if hits.is_empty() {
            fallback_lines(
                &self.loc,
                "settings.power.unavailable",
                "No battery or power telemetry available",
            )
        } else {
            compact_str(&hits, 8)
        }
    }

    fn storage_info_lines(&self) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        if let Some(tab) = self.hw_tabs.get(3) {
            for line in tab {
                if line.starts_with('[') || line.contains("HID") || line.contains("Storage") {
                    hits.push(line.clone());
                }
            }
        }
        if hits.is_empty() {
            if let Some(tab) = self.hw_tabs.get(3) {
                hits.extend(tab.iter().take(12).cloned());
            }
        }
        if hits.is_empty() {
            fallback_lines(
                &self.loc,
                "settings.storage.unavailable",
                "No storage devices reported",
            )
        } else {
            compact_str(&hits, 16)
        }
    }

    fn build_page_blocks(&self, page: usize, viewport: Rect, offset: i32) -> (Vec<Block>, i32) {
        let x = viewport.x;
        let w = (viewport.w - 12).max(120);
        let mut blocks: Vec<Block> = Vec::new();
        let mut y = viewport.y - offset;

        match page {
            PAGE_WIFI => {
                let wifi_on = self.get("wifi") == "true";
                let cur_ssid = self.get("wifi_ssid");
                let wifi_auto = self.get("wifi_autoconnect") != "false";
                let wifi_rand_mac = self.get("wifi_rand_mac") == "true";
                let wifi_band = self.get("wifi_band");
                let band_idx = match wifi_band {
                    "5ghz" => 1,
                    "2.4ghz" => 2,
                    _ => 0,
                };
                let band_badge = match band_idx {
                    1 => String::from("5 GHz"),
                    2 => String::from("2.4 GHz"),
                    _ => self.loc.tr("settings.wifi.band_auto", "Auto"),
                };

                if self.sub_screen == SubScreen::WifiAdvanced {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.wifi.advanced", "Advanced Wi-Fi Settings"),
                        Some(self.loc.tr(
                            "settings.wifi.advanced_sub",
                            "Auto-connect policy, hardware MAC privacy, frequency band and diagnostics",
                        )),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_WIFI_AUTOCONN_TOG,
                        self.loc.tr("settings.wifi.autoconnect", "Auto-Connect to Known Networks"),
                        self.loc.tr(
                            "settings.wifi.autoconnect_desc",
                            "Automatically reconnect to saved wireless profiles on startup",
                        ),
                        IconId::Wifi,
                        wifi_auto,
                        PageAction::Command(String::from(if wifi_auto {
                            "wifi autoconnect off"
                        } else {
                            "wifi autoconnect on"
                        })),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_WIFI_RANDMAC_TOG,
                        self.loc.tr("settings.wifi.rand_mac", "Randomized Hardware Address (MAC)"),
                        self.loc.tr(
                            "settings.wifi.rand_mac_desc",
                            "Use a randomized MAC address when scanning and joining wireless networks",
                        ),
                        IconId::ShieldAdmin,
                        wifi_rand_mac,
                        PageAction::Command(String::from(if wifi_rand_mac {
                            "wifi randmac off"
                        } else {
                            "wifi randmac on"
                        })),
                    );
                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_WIFI_BAND,
                        self.loc.tr("settings.wifi.band", "Preferred Frequency Band"),
                        self.loc.tr(
                            "settings.wifi.band_desc",
                            "Select preferred wireless radio spectrum for dual-band access points",
                        ),
                        IconId::Sliders,
                        vec![
                            self.loc.tr("settings.wifi.band_auto", "Auto"),
                            String::from("5 GHz"),
                            String::from("2.4 GHz"),
                        ],
                        Some(band_idx),
                        vec![
                            PageAction::Command(String::from("wifi band auto")),
                            PageAction::Command(String::from("wifi band 5ghz")),
                            PageAction::Command(String::from("wifi band 2.4ghz")),
                        ],
                    );
                    self.push_net_diag_choice(&mut blocks, x, w, &mut y);
                } else if self.sub_screen == SubScreen::WifiHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.wifi.hw_sub",
                            "Wireless interface configuration, IPv4 lease and kernel driver telemetry",
                        )),
                    );
                    let mut lines = self.net_info_lines();
                    lines.push(format!(
                        "{}: {} | {}: {} | {}: {}",
                        self.loc.tr("settings.wifi.band", "Preferred Frequency Band"),
                        band_badge,
                        self.loc.tr("settings.wifi.autoconnect", "Auto-Connect"),
                        if wifi_auto {
                            self.loc.tr("settings.common.on", "On")
                        } else {
                            self.loc.tr("settings.common.off", "Off")
                        },
                        self.loc.tr("settings.wifi.rand_mac_short", "Random MAC"),
                        if wifi_rand_mac {
                            self.loc.tr("settings.common.on", "On")
                        } else {
                            self.loc.tr("settings.common.off", "Off")
                        }
                    ));
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.wifi.hw_card", "Wireless & Network Stack"),
                        icon: IconId::Wifi,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    let hw_lines = self.net_hw_lines();
                    let hh = 38 + hw_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, hh),
                        title: self.loc.tr("settings.common.hw_driver_card", "PCI Adapter & .artdrv Driver"),
                        icon: IconId::Cpu,
                        lines: hw_lines,
                    });
                    y += hh + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.network.refresh_desc",
                            "Query the kernel network stack and adapter link state",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.wifi.section", "Wi-Fi"),
                        Some(self.loc.tr(
                            "settings.wifi.subtitle",
                            "Manage wireless networks, mobile hotspot and airplane mode",
                        )),
                    );

                    let wifi_desc = if wifi_on && !cur_ssid.is_empty() {
                        format!(
                            "{}: {}",
                            self.loc.tr("settings.network.connected_ssid", "Connected SSID"),
                            cur_ssid
                        )
                    } else {
                        self.loc.tr(
                            "settings.network.wifi_desc",
                            "Enable or disable the wireless adapter profile",
                        )
                    };
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_WIFI_TOG,
                        self.loc.tr("settings.network.wifi_adapter", "Turn on Wi-Fi"),
                        wifi_desc,
                        IconId::Wifi,
                        wifi_on,
                        PageAction::Command(String::from(if wifi_on { "wifi off" } else { "wifi on" })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.network.profiles", "Saved Wireless Networks"),
                        Some(self.loc.tr(
                            "settings.network.profiles_desc",
                            "Select a wireless network to connect or switch instantly",
                        )),
                    );
                    let conn_badge = self.loc.tr("settings.common.connected", "Connected");
                    let wifi_entries = vec![
                        ListEntry {
                            id: ID_WIFI_P1,
                            title: String::from("Artan-5G"),
                            subtitle: self.loc.tr("settings.wifi.prof_5g", "WPA3 · 5 GHz · High Speed"),
                            badge: if wifi_on && cur_ssid == "Artan-5G" {
                                conn_badge.clone()
                            } else {
                                String::from("5 GHz")
                            },
                            icon: Some(IconId::Wifi),
                            selected: wifi_on && cur_ssid == "Artan-5G",
                            action: PageAction::Command(String::from("wifi connect Artan-5G")),
                        },
                        ListEntry {
                            id: ID_WIFI_P2,
                            title: String::from("Artan-Office"),
                            subtitle: self.loc.tr("settings.wifi.prof_office", "WPA2/WPA3 · 5 GHz · Enterprise"),
                            badge: if wifi_on && cur_ssid == "Artan-Office" {
                                conn_badge.clone()
                            } else {
                                String::from("5 GHz")
                            },
                            icon: Some(IconId::Wifi),
                            selected: wifi_on && cur_ssid == "Artan-Office",
                            action: PageAction::Command(String::from("wifi connect Artan-Office")),
                        },
                        ListEntry {
                            id: ID_WIFI_P3,
                            title: String::from("Artan-Guest"),
                            subtitle: self.loc.tr("settings.wifi.prof_guest", "WPA2 · 2.4 GHz · Guest Network"),
                            badge: if wifi_on && cur_ssid == "Artan-Guest" {
                                conn_badge
                            } else {
                                String::from("2.4 GHz")
                            },
                            icon: Some(IconId::Wifi),
                            selected: wifi_on && cur_ssid == "Artan-Guest",
                            action: PageAction::Command(String::from("wifi connect Artan-Guest")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, wifi_entries);

                    let airplane = self.get("airplane") == "true";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_WIFI_AIRPLANE_TOG,
                        self.loc.tr("settings.wifi.airplane", "Airplane Mode"),
                        self.loc.tr(
                            "settings.wifi.airplane_desc",
                            "Temporarily disable all wireless radios (Wi-Fi, Bluetooth and Hotspot)",
                        ),
                        IconId::Airplane,
                        airplane,
                        PageAction::Command(String::from(if airplane {
                            "wifi airplane off"
                        } else {
                            "wifi airplane on"
                        })),
                    );

                    let hotspot = self.get("hotspot") == "true";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_WIFI_HOTSPOT_TOG,
                        self.loc.tr("settings.wifi.hotspot", "Mobile Hotspot"),
                        self.loc.tr(
                            "settings.wifi.hotspot_desc",
                            "Share your Artan OS internet connection with nearby devices",
                        ),
                        IconId::Hotspot,
                        hotspot,
                        PageAction::Command(String::from(if hotspot {
                            "wifi hotspot off"
                        } else {
                            "wifi hotspot on"
                        })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.adv_hw_section", "Advanced & Hardware"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_WIFI_ADV_SUB,
                        title: self.loc.tr("settings.wifi.advanced", "Advanced Wi-Fi Settings"),
                        desc: self.loc.tr(
                            "settings.wifi.advanced_desc",
                            "Auto-connect, randomized MAC address, frequency band and tools",
                        ),
                        badge: band_badge,
                        icon: IconId::Sliders,
                        sub: SubScreen::WifiAdvanced,
                    });
                    y += ROW_H + BLOCK_GAP;

                    let hw_badge = if wifi_on && !cur_ssid.is_empty() {
                        String::from(cur_ssid)
                    } else if wifi_on {
                        self.loc.tr("settings.common.on", "On")
                    } else {
                        self.loc.tr("settings.common.off", "Off")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_WIFI_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.wifi.hw_desc",
                            "View wireless adapter telemetry, MAC address, IPv4 and driver details",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::WifiHardware,
                    });
                }
            }
            PAGE_ETHERNET => {
                let eth_auto_dhcp = self.get("eth_auto_dhcp") != "false";
                let eth_metered = self.get("eth_metered") == "true";
                let ipv6_on = self.get("ipv6_enabled") != "false";
                let ipv6_ll = {
                    let s = self.get("ipv6_link_local");
                    if s.is_empty() { "-" } else { s }
                };
                let ipv6_glob = {
                    let s = self.get("ipv6_global");
                    if s.is_empty() { "(unassigned)" } else { s }
                };
                let ipv6_gw = {
                    let s = self.get("ipv6_gateway");
                    if s.is_empty() { "-" } else { s }
                };
                let ipv6_dns = {
                    let s = self.get("ipv6_dns");
                    if s.is_empty() { "-" } else { s }
                };
                let ipv6_ndp = {
                    let s = self.get("ipv6_ndp_count");
                    if s.is_empty() { "0" } else { s }
                };
                let ca_count = {
                    let s = self.get("root_ca_count");
                    if s.is_empty() { "0" } else { s }
                };
                let cur_dns = {
                    let d = self.get("net_dns");
                    if d.is_empty() { "10.0.2.3" } else { d }
                };
                let dns_idx = match cur_dns {
                    "1.1.1.1" => 1,
                    "8.8.8.8" => 2,
                    _ => 0,
                };

                if self.sub_screen == SubScreen::TlsCertificates {
                    self.push_tls_certs_subpage(&mut blocks, x, w, &mut y);
                } else if self.sub_screen == SubScreen::EthernetAdvanced {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.ethernet.advanced", "Advanced Ethernet & IPv6 Settings"),
                        Some(self.loc.tr(
                            "settings.ethernet.advanced_sub",
                            "Configure IPv4 DHCP, IPv6 NDP/SLAAC, metered limits, DNS resolver and diagnostics",
                        )),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_AUTODHCP_TOG,
                        self.loc.tr("settings.ethernet.autodhcp", "Automatic IPv4 (DHCP)"),
                        self.loc.tr(
                            "settings.ethernet.autodhcp_desc",
                            "Obtain IPv4 address, gateway and subnet automatically from DHCP",
                        ),
                        IconId::Network,
                        eth_auto_dhcp,
                        PageAction::Command(String::from(if eth_auto_dhcp {
                            "net autodhcp off"
                        } else {
                            "net autodhcp on"
                        })),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_IPV6_TOG,
                        self.loc.tr("settings.ethernet.ipv6", "IPv6 Networking (NDP / SLAAC)"),
                        self.loc.tr(
                            "settings.ethernet.ipv6_desc",
                            "Enable dual-stack IPv6 link-local addressing, SLAAC router discovery and ICMPv6",
                        ),
                        IconId::Globe,
                        ipv6_on,
                        PageAction::Command(String::from(if ipv6_on {
                            "net ipv6 off"
                        } else {
                            "net ipv6 on"
                        })),
                    );
                    let v6_lines = vec![
                        format!("Link-Local : {}", ipv6_ll),
                        format!("Global IPv6: {} (SLAAC)", ipv6_glob),
                        format!("Router GW  : {} | RDNSS: {} | NDP: {}", ipv6_gw, ipv6_dns, ipv6_ndp),
                    ];
                    let v6h = 38 + v6_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, v6h),
                        title: self.loc.tr("settings.ethernet.ipv6_card", "IPv6 SLAAC & NDP State"),
                        icon: IconId::Globe,
                        lines: v6_lines,
                    });
                    y += v6h + BLOCK_GAP;

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_METERED_TOG,
                        self.loc.tr("settings.ethernet.metered", "Metered Connection"),
                        self.loc.tr(
                            "settings.ethernet.metered_desc",
                            "Reduce background traffic and updates on capped wired links",
                        ),
                        IconId::Sliders,
                        eth_metered,
                        PageAction::Command(String::from(if eth_metered {
                            "net metered off"
                        } else {
                            "net metered on"
                        })),
                    );
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.ethernet.dns", "DNS Resolver"),
                        Some(self.loc.tr(
                            "settings.ethernet.dns_desc",
                            "Choose the primary DNS server used by the kernel resolver",
                        )),
                    );
                    let act_badge = self.loc.tr("settings.common.active", "Active");
                    let dns_entries = vec![
                        ListEntry {
                            id: ID_LIST_ETH_DNS,
                            title: self.loc.tr("settings.ethernet.dns_auto", "Automatic (DHCP)"),
                            subtitle: String::from("10.0.2.3 · Gateway DNS"),
                            badge: if dns_idx == 0 { act_badge.clone() } else { String::from("DHCP") },
                            icon: Some(IconId::Globe),
                            selected: dns_idx == 0,
                            action: PageAction::Command(String::from("net dns 10.0.2.3")),
                        },
                        ListEntry {
                            id: ID_LIST_ETH_DNS + 1,
                            title: String::from("Cloudflare DNS"),
                            subtitle: String::from("1.1.1.1 · Fast & Privacy-First"),
                            badge: if dns_idx == 1 { act_badge.clone() } else { String::from("1.1.1.1") },
                            icon: Some(IconId::Globe),
                            selected: dns_idx == 1,
                            action: PageAction::Command(String::from("net dns 1.1.1.1")),
                        },
                        ListEntry {
                            id: ID_LIST_ETH_DNS + 2,
                            title: String::from("Google Public DNS"),
                            subtitle: String::from("8.8.8.8 · Global Anycast"),
                            badge: if dns_idx == 2 { act_badge } else { String::from("8.8.8.8") },
                            icon: Some(IconId::Globe),
                            selected: dns_idx == 2,
                            action: PageAction::Command(String::from("net dns 8.8.8.8")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, dns_entries);
                    self.push_net_diag_choice(&mut blocks, x, w, &mut y);
                } else if self.sub_screen == SubScreen::EthernetHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.ethernet.hw_sub",
                            "Wired NIC hardware state, MAC address, IPv4/IPv6 routes and NDP neighbors",
                        )),
                    );
                    let lines = self.net_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.network.adapter", "Network Adapter & Dual-Stack State"),
                        icon: IconId::Network,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    let ndp_lines = if self.ndp_lines.is_empty() {
                        vec![String::from("No IPv6 NDP neighbors cached")]
                    } else {
                        compact_str(&self.ndp_lines, 8)
                    };
                    let nh = 38 + ndp_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, nh),
                        title: self.loc.tr("settings.ethernet.ndp_card", "IPv6 NDP Neighbor Table"),
                        icon: IconId::Globe,
                        lines: ndp_lines,
                    });
                    y += nh + BLOCK_GAP;

                    let hw_lines = self.net_hw_lines();
                    let hh = 38 + hw_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, hh),
                        title: self.loc.tr("settings.common.hw_driver_card", "PCI Adapter & .artdrv Driver"),
                        icon: IconId::Cpu,
                        lines: hw_lines,
                    });
                    y += hh + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.network.refresh_desc",
                            "Query the kernel network stack and adapter link state",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.ethernet.section", "Ethernet & Network Manager"),
                        Some(self.loc.tr(
                            "settings.ethernet.subtitle",
                            "Wired adapter, IPv4/IPv6 SLAAC configuration, DNS and TLS trust",
                        )),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_AUTODHCP_TOG,
                        self.loc.tr("settings.ethernet.autodhcp", "Automatic IPv4 (DHCP)"),
                        self.loc.tr(
                            "settings.ethernet.autodhcp_desc",
                            "Obtain IPv4 address, gateway and subnet automatically from DHCP",
                        ),
                        IconId::Network,
                        eth_auto_dhcp,
                        PageAction::Command(String::from(if eth_auto_dhcp {
                            "net autodhcp off"
                        } else {
                            "net autodhcp on"
                        })),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_IPV6_TOG,
                        self.loc.tr("settings.ethernet.ipv6", "IPv6 Networking (NDP / SLAAC)"),
                        format!("{} · {}", ipv6_ll, ipv6_glob),
                        IconId::Globe,
                        ipv6_on,
                        PageAction::Command(String::from(if ipv6_on {
                            "net ipv6 off"
                        } else {
                            "net ipv6 on"
                        })),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_METERED_TOG,
                        self.loc.tr("settings.ethernet.metered", "Metered Connection"),
                        self.loc.tr(
                            "settings.ethernet.metered_desc",
                            "Reduce background traffic and updates on capped wired links",
                        ),
                        IconId::Sliders,
                        eth_metered,
                        PageAction::Command(String::from(if eth_metered {
                            "net metered off"
                        } else {
                            "net metered on"
                        })),
                    );

                    self.push_net_diag_choice(&mut blocks, x, w, &mut y);

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.adv_hw_section", "Advanced & Hardware"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_ETH_ADV_SUB,
                        title: self.loc.tr("settings.ethernet.advanced", "Advanced Ethernet & IPv6 Settings"),
                        desc: self.loc.tr(
                            "settings.ethernet.advanced_desc",
                            "IPv6 SLAAC state, DHCP automation, metered connection and DNS resolver",
                        ),
                        badge: String::from(cur_dns),
                        icon: IconId::Sliders,
                        sub: SubScreen::EthernetAdvanced,
                    });
                    y += ROW_H + BLOCK_GAP;

                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_NET_TLS_SUB,
                        title: self.loc.tr("settings.tls.title", "TLS Certificates & Root CAs"),
                        desc: self.loc.tr(
                            "settings.tls.nav_desc",
                            "Manage TLS 1.3 X.509 verification and /System/Security/roots.ca",
                        ),
                        badge: format!("{} CAs", ca_count),
                        icon: IconId::Lock,
                        sub: SubScreen::TlsCertificates,
                    });
                    y += ROW_H + BLOCK_GAP;

                    let eth_link_up = self
                        .net_lines
                        .first()
                        .map_or(false, |l| l.contains("link=true"));
                    let hw_badge = if eth_link_up {
                        self.loc.tr("settings.ethernet.link_up", "Connected")
                    } else {
                        self.loc.tr("settings.ethernet.link_down", "Offline")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_ETH_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.ethernet.hw_desc",
                            "View NIC model, MAC address, IPv6 NDP neighbors and packet statistics",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::EthernetHardware,
                    });
                }
            }
            PAGE_VPN => {
                let vpn_on = self.get("vpn") == "true";
                let vpn_prof = {
                    let p = self.get("vpn_profile");
                    if p.is_empty() { "Artan WireGuard" } else { p }
                };
                let vpn_proto = {
                    let p = self.get("vpn_protocol");
                    if p.is_empty() { "wireguard" } else { p }
                };
                let proto_idx = match vpn_proto {
                    "ikev2" => 1,
                    "openvpn" => 2,
                    _ => 0,
                };
                let proto_label = match proto_idx {
                    1 => "IKEv2",
                    2 => "OpenVPN",
                    _ => "WireGuard",
                };
                let vpn_ks = self.get("vpn_killswitch") == "true";
                let vpn_auto = self.get("vpn_autoconnect") == "true";
                let vpn_dns_prot = self.get("vpn_dns_protect") != "false";

                if self.sub_screen == SubScreen::VpnAdvanced {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.vpn.advanced", "Advanced VPN Settings"),
                        Some(self.loc.tr(
                            "settings.vpn.advanced_sub",
                            "Tunnel encryption protocol, kill switch, DNS leak protection and startup behavior",
                        )),
                    );
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.vpn.protocol", "Tunnel Protocol"),
                        Some(self.loc.tr(
                            "settings.vpn.protocol_desc",
                            "Select the cryptographic transport protocol used for VPN tunnels",
                        )),
                    );
                    let act_badge = self.loc.tr("settings.common.active", "Active");
                    let proto_entries = vec![
                        ListEntry {
                            id: ID_LIST_VPN_PROTO,
                            title: String::from("WireGuard"),
                            subtitle: self.loc.tr("settings.vpn.proto_wg_desc", "Modern ChaCha20-Poly1305 · Ultra-low latency"),
                            badge: if proto_idx == 0 { act_badge.clone() } else { String::from("UDP") },
                            icon: Some(IconId::Vpn),
                            selected: proto_idx == 0,
                            action: PageAction::Command(String::from("vpn protocol wireguard")),
                        },
                        ListEntry {
                            id: ID_LIST_VPN_PROTO + 1,
                            title: String::from("IKEv2 / IPsec"),
                            subtitle: self.loc.tr("settings.vpn.proto_ikev2_desc", "Fast mobility & corporate gateway compatibility"),
                            badge: if proto_idx == 1 { act_badge.clone() } else { String::from("IPsec") },
                            icon: Some(IconId::Vpn),
                            selected: proto_idx == 1,
                            action: PageAction::Command(String::from("vpn protocol ikev2")),
                        },
                        ListEntry {
                            id: ID_LIST_VPN_PROTO + 2,
                            title: String::from("OpenVPN"),
                            subtitle: self.loc.tr("settings.vpn.proto_ovpn_desc", "TLS-based tunnel with broad firewall traversal"),
                            badge: if proto_idx == 2 { act_badge } else { String::from("TLS") },
                            icon: Some(IconId::Vpn),
                            selected: proto_idx == 2,
                            action: PageAction::Command(String::from("vpn protocol openvpn")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, proto_entries);
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_VPN_KILLSWITCH_TOG,
                        self.loc.tr("settings.vpn.killswitch", "Kill Switch"),
                        self.loc.tr(
                            "settings.vpn.killswitch_desc",
                            "Block non-VPN internet traffic if the encrypted tunnel drops",
                        ),
                        IconId::ShieldAdmin,
                        vpn_ks,
                        PageAction::Command(String::from(if vpn_ks {
                            "vpn killswitch off"
                        } else {
                            "vpn killswitch on"
                        })),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_VPN_DNSPROT_TOG,
                        self.loc.tr("settings.vpn.dns_protect", "DNS Leak Protection"),
                        self.loc.tr(
                            "settings.vpn.dns_protect_desc",
                            "Route all DNS queries strictly through the encrypted VPN tunnel",
                        ),
                        IconId::Globe,
                        vpn_dns_prot,
                        PageAction::Command(String::from(if vpn_dns_prot {
                            "vpn dnsprotect off"
                        } else {
                            "vpn dnsprotect on"
                        })),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_VPN_AUTOCONN_TOG,
                        self.loc.tr("settings.vpn.autoconnect", "Auto-Connect on Startup"),
                        self.loc.tr(
                            "settings.vpn.autoconnect_desc",
                            "Establish the active VPN profile automatically after network initialization",
                        ),
                        IconId::Lock,
                        vpn_auto,
                        PageAction::Command(String::from(if vpn_auto {
                            "vpn autoconnect off"
                        } else {
                            "vpn autoconnect on"
                        })),
                    );
                } else if self.sub_screen == SubScreen::VpnHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.vpn.hw_sub",
                            "Encrypted virtual tunnel status and underlying network interface",
                        )),
                    );
                    let on_str = self.loc.tr("settings.common.on", "On");
                    let off_str = self.loc.tr("settings.common.off", "Off");
                    let vpn_lines = vec![
                        format!(
                            "{}: {} ({})",
                            self.loc.tr("settings.vpn.tunnel_state", "Tunnel State"),
                            if vpn_on {
                                self.loc.tr("settings.vpn.connected", "Connected")
                            } else {
                                self.loc.tr("settings.vpn.disconnected", "Disconnected")
                            },
                            proto_label
                        ),
                        format!(
                            "{}: {}",
                            self.loc.tr("settings.vpn.active_profile", "Active Profile"),
                            vpn_prof
                        ),
                        format!(
                            "{}: {} | {}: {} | {}: {}",
                            self.loc.tr("settings.vpn.killswitch", "Kill Switch"),
                            if vpn_ks { &on_str } else { &off_str },
                            self.loc.tr("settings.vpn.dns_protect", "DNS Leak Protection"),
                            if vpn_dns_prot { &on_str } else { &off_str },
                            self.loc.tr("settings.vpn.autoconnect", "Auto-Connect"),
                            if vpn_auto { &on_str } else { &off_str }
                        ),
                    ];
                    let vh = 38 + vpn_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, vh),
                        title: self.loc.tr("settings.vpn.hw_card", "Virtual VPN Tunnel Interface"),
                        icon: IconId::Vpn,
                        lines: vpn_lines,
                    });
                    y += vh + BLOCK_GAP;

                    let lines = self.net_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.vpn.underlying_nic", "Underlying Network Interface"),
                        icon: IconId::Network,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.network.refresh_desc",
                            "Query the kernel network stack and adapter link state",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.vpn.section", "VPN Connections"),
                        Some(self.loc.tr(
                            "settings.vpn.subtitle",
                            "Secure your network traffic through encrypted VPN tunnels",
                        )),
                    );

                    let vpn_desc = if vpn_on {
                        format!(
                            "{}: {} ({})",
                            self.loc.tr("settings.vpn.connected", "Connected"),
                            vpn_prof,
                            proto_label
                        )
                    } else {
                        self.loc.tr(
                            "settings.vpn.toggle_desc",
                            "Connect or disconnect the active encrypted VPN tunnel",
                        )
                    };
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_VPN_TOG,
                        self.loc.tr("settings.vpn.toggle", "Turn on VPN"),
                        vpn_desc,
                        IconId::Vpn,
                        vpn_on,
                        PageAction::Command(String::from(if vpn_on { "vpn off" } else { "vpn on" })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.vpn.profiles", "Saved VPN Profiles"),
                        Some(self.loc.tr(
                            "settings.vpn.profiles_desc",
                            "Select a saved tunnel profile to connect immediately",
                        )),
                    );
                    let conn_badge = self.loc.tr("settings.common.connected", "Connected");
                    let vpn_entries = vec![
                        ListEntry {
                            id: ID_VPN_P1,
                            title: String::from("Artan WireGuard"),
                            subtitle: self.loc.tr("settings.vpn.prof_wg", "WireGuard · Low-latency encrypted tunnel"),
                            badge: if vpn_on && vpn_prof == "Artan WireGuard" {
                                conn_badge.clone()
                            } else {
                                String::from("WireGuard")
                            },
                            icon: Some(IconId::Vpn),
                            selected: vpn_on && vpn_prof == "Artan WireGuard",
                            action: PageAction::Command(String::from("vpn profile Artan WireGuard")),
                        },
                        ListEntry {
                            id: ID_VPN_P2,
                            title: String::from("Artan Office"),
                            subtitle: self.loc.tr("settings.vpn.prof_office", "IKEv2 · Corporate private gateway"),
                            badge: if vpn_on && vpn_prof == "Artan Office" {
                                conn_badge.clone()
                            } else {
                                String::from("IKEv2")
                            },
                            icon: Some(IconId::Lock),
                            selected: vpn_on && vpn_prof == "Artan Office",
                            action: PageAction::Command(String::from("vpn profile Artan Office")),
                        },
                        ListEntry {
                            id: ID_VPN_P3,
                            title: String::from("Artan Privacy"),
                            subtitle: self.loc.tr("settings.vpn.prof_privacy", "OpenVPN · Multi-hop privacy exit"),
                            badge: if vpn_on && vpn_prof == "Artan Privacy" {
                                conn_badge
                            } else {
                                String::from("OpenVPN")
                            },
                            icon: Some(IconId::ShieldAdmin),
                            selected: vpn_on && vpn_prof == "Artan Privacy",
                            action: PageAction::Command(String::from("vpn profile Artan Privacy")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, vpn_entries);

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_VPN_KILLSWITCH_TOG,
                        self.loc.tr("settings.vpn.killswitch", "Kill Switch"),
                        self.loc.tr(
                            "settings.vpn.killswitch_desc",
                            "Block non-VPN internet traffic if the encrypted tunnel drops",
                        ),
                        IconId::ShieldAdmin,
                        vpn_ks,
                        PageAction::Command(String::from(if vpn_ks {
                            "vpn killswitch off"
                        } else {
                            "vpn killswitch on"
                        })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.adv_hw_section", "Advanced & Hardware"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_VPN_ADV_SUB,
                        title: self.loc.tr("settings.vpn.advanced", "Advanced VPN Settings"),
                        desc: self.loc.tr(
                            "settings.vpn.advanced_desc",
                            "Tunnel protocol, DNS leak protection, kill switch and startup options",
                        ),
                        badge: String::from(proto_label),
                        icon: IconId::Sliders,
                        sub: SubScreen::VpnAdvanced,
                    });
                    y += ROW_H + BLOCK_GAP;

                    let hw_badge = if vpn_on {
                        self.loc.tr("settings.vpn.connected", "Connected")
                    } else {
                        self.loc.tr("settings.common.off", "Off")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_VPN_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.vpn.hw_desc",
                            "View virtual tunnel details and underlying network adapter state",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::VpnHardware,
                    });
                }
            }
            PAGE_BLUETOOTH => {
                let is_on = self.bluetooth_on();
                let disc = self.get("bt_disc") == "true";
                let bt_auto = self.get("bt_autoconnect") != "false";
                let bt_prof = self.get("bt_profile");
                let bt_prof_idx = if bt_prof == "hfp" { 1 } else { 0 };
                let bt_prof_badge = if bt_prof_idx == 1 { "HFP" } else { "A2DP" };

                if self.sub_screen == SubScreen::BluetoothAdvanced {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.bluetooth.advanced", "Advanced Bluetooth Settings"),
                        Some(self.loc.tr(
                            "settings.bluetooth.advanced_sub",
                            "Visibility, automatic reconnection, audio profile and paired device cache",
                        )),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BT_DISC_TOG,
                        self.loc.tr("settings.bluetooth.discoverable", "Discoverable Mode"),
                        self.loc.tr(
                            "settings.bluetooth.discoverable_desc",
                            "Allow nearby Bluetooth peripherals to discover this Artan OS device",
                        ),
                        IconId::Bluetooth,
                        disc,
                        PageAction::Command(String::from(if disc {
                            "bt discoverable off"
                        } else {
                            "bt discoverable on"
                        })),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BT_AUTOCONN_TOG,
                        self.loc.tr("settings.bluetooth.autoconnect", "Auto-Reconnect Paired Devices"),
                        self.loc.tr(
                            "settings.bluetooth.autoconnect_desc",
                            "Reconnect trusted Bluetooth peripherals automatically when in range",
                        ),
                        IconId::Refresh,
                        bt_auto,
                        PageAction::Command(String::from(if bt_auto {
                            "bt autoconnect off"
                        } else {
                            "bt autoconnect on"
                        })),
                    );
                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_BT_PROFILE,
                        self.loc.tr("settings.bluetooth.audio_profile", "Bluetooth Audio Profile"),
                        self.loc.tr(
                            "settings.bluetooth.audio_profile_desc",
                            "Choose stereo high-fidelity playback (A2DP) or voice call mode (HFP)",
                        ),
                        IconId::Audio,
                        vec![
                            self.loc.tr("settings.bluetooth.profile_a2dp", "A2DP High Quality"),
                            self.loc.tr("settings.bluetooth.profile_hfp", "HFP Hands-Free"),
                        ],
                        Some(bt_prof_idx),
                        vec![
                            PageAction::Command(String::from("bt profile a2dp")),
                            PageAction::Command(String::from("bt profile hfp")),
                        ],
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BT_CLEAR,
                        self.loc.tr("settings.bluetooth.clear_cache", "Clear Paired Devices"),
                        self.loc.tr(
                            "settings.bluetooth.clear_cache_desc",
                            "Remove all saved peripherals from the Bluetooth HCI registry",
                        ),
                        IconId::Trash,
                        self.loc.tr("settings.bluetooth.clear_btn", "Clear All"),
                        ButtonVariant::Danger,
                        PageAction::Command(String::from("bt clear")),
                    );
                } else if self.sub_screen == SubScreen::BluetoothHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.bluetooth.hw_sub",
                            "Bluetooth HCI controller state, driver binding and paired peripheral addresses",
                        )),
                    );
                    let lines = self.bt_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.bluetooth.adapter", "Bluetooth HCI"),
                        icon: IconId::Bluetooth,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    let hw_lines = self.bt_hw_lines();
                    let hh = 38 + hw_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, hh),
                        title: self.loc.tr("settings.common.hw_driver_card", "PCI Adapter & .artdrv Driver"),
                        icon: IconId::Cpu,
                        lines: hw_lines,
                    });
                    y += hh + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.bluetooth.refresh_desc",
                            "Re-query the Bluetooth adapter and device list",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.bluetooth.section", "Bluetooth Adapter"),
                        Some(self.loc.tr(
                            "settings.bluetooth.subtitle",
                            "Controller state and paired devices reported by the kernel",
                        )),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BT_ON,
                        self.loc.tr("settings.bluetooth.power", "Turn on Bluetooth"),
                        self.loc.tr(
                            "settings.bluetooth.power_desc",
                            "Enable or disable the Bluetooth controller",
                        ),
                        IconId::Bluetooth,
                        is_on,
                        PageAction::Command(String::from(if is_on { "bt off" } else { "bt on" })),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BT_DISC_TOG,
                        self.loc.tr("settings.bluetooth.discoverable", "Discoverable Mode"),
                        self.loc.tr(
                            "settings.bluetooth.discoverable_desc",
                            "Allow nearby Bluetooth peripherals to discover this Artan OS device",
                        ),
                        IconId::Bluetooth,
                        disc,
                        PageAction::Command(String::from(if disc {
                            "bt discoverable off"
                        } else {
                            "bt discoverable on"
                        })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.bluetooth.quick_pair", "Nearby & Paired Devices"),
                        Some(self.loc.tr(
                            "settings.bluetooth.quick_pair_desc",
                            "Pair and connect a Bluetooth audio or HID device",
                        )),
                    );
                    let bt_paired = |name: &str| -> bool {
                        is_on
                            && self
                                .bt_lines
                                .iter()
                                .any(|l| l.contains(name) && (l.contains("bagli=true") || l.contains("connected=true")))
                    };
                    let conn_badge = self.loc.tr("settings.common.connected", "Connected");
                    let pair_badge = self.loc.tr("settings.bluetooth.pair_badge", "Pair");
                    let bt_entries = vec![
                        ListEntry {
                            id: ID_BT_PAIR1,
                            title: String::from("Artan-Headset"),
                            subtitle: self.loc.tr("settings.bluetooth.dev_headset", "Audio · A2DP Stereo Headset"),
                            badge: if bt_paired("Artan-Headset") { conn_badge.clone() } else { pair_badge.clone() },
                            icon: Some(IconId::Audio),
                            selected: bt_paired("Artan-Headset"),
                            action: PageAction::Command(String::from("bt pair Artan-Headset")),
                        },
                        ListEntry {
                            id: ID_BT_PAIR2,
                            title: String::from("Artan-Mouse"),
                            subtitle: self.loc.tr("settings.bluetooth.dev_mouse", "Input · Wireless HID Mouse"),
                            badge: if bt_paired("Artan-Mouse") { conn_badge.clone() } else { pair_badge.clone() },
                            icon: Some(IconId::Mouse),
                            selected: bt_paired("Artan-Mouse"),
                            action: PageAction::Command(String::from("bt pair Artan-Mouse")),
                        },
                        ListEntry {
                            id: ID_BT_PAIR3,
                            title: String::from("Artan-Speaker"),
                            subtitle: self.loc.tr("settings.bluetooth.dev_speaker", "Audio · Wireless Stereo Speaker"),
                            badge: if bt_paired("Artan-Speaker") { conn_badge } else { pair_badge },
                            icon: Some(IconId::Audio),
                            selected: bt_paired("Artan-Speaker"),
                            action: PageAction::Command(String::from("bt pair Artan-Speaker")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, bt_entries);

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.adv_hw_section", "Advanced & Hardware"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_BT_ADV_SUB,
                        title: self.loc.tr("settings.bluetooth.advanced", "Advanced Bluetooth Settings"),
                        desc: self.loc.tr(
                            "settings.bluetooth.advanced_desc",
                            "Auto-reconnect, A2DP/HFP audio profile and paired device management",
                        ),
                        badge: String::from(bt_prof_badge),
                        icon: IconId::Sliders,
                        sub: SubScreen::BluetoothAdvanced,
                    });
                    y += ROW_H + BLOCK_GAP;

                    let hw_badge = if is_on {
                        self.loc.tr("settings.common.on", "On")
                    } else {
                        self.loc.tr("settings.common.off", "Off")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_BT_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.bluetooth.hw_desc",
                            "View Bluetooth HCI controller, driver and paired device details",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::BluetoothHardware,
                    });
                }
            }
            PAGE_LOCATION => {
                let loc_on = self.get("location_enabled") == "true";
                let loc_fix = self.get("location_fix") == "true";
                let loc_mode = self.get("location_mode");
                let loc_preset = self.get("location_preset");
                let lat = self.get("location_lat");
                let lon = self.get("location_lon");
                let alt = self.get("location_alt");
                let acc = self.get("location_acc");
                let sats = self.get("location_sats");
                let provider = self.get("location_provider");
                let last_app = self.get("location_last_app");

                let lbl_lat = self.loc.tr("settings.location.latitude", "Latitude");
                let lbl_lon = self.loc.tr("settings.location.longitude", "Longitude");
                let lbl_alt = self.loc.tr("settings.location.altitude", "Altitude");
                let lbl_acc = self.loc.tr("settings.location.accuracy", "Accuracy");
                let lbl_sats = self.loc.tr("settings.location.satellites", "Satellites");
                let lbl_prov = self.loc.tr("settings.location.provider", "Provider");
                let lbl_last = self.loc.tr("settings.location.last_access", "Last Accessing App");
                let last_val = if last_app.is_empty() {
                    self.loc.tr("settings.location.none", "None yet")
                } else {
                    String::from(last_app)
                };

                if self.sub_screen == SubScreen::LocationHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.location.hw_sub",
                            "GNSS/GPS receiver hardware, NMEA-0183 feed and coordinate telemetry",
                        )),
                    );
                    let status_str = if loc_on && loc_fix {
                        self.loc.tr("settings.location.status_locked", "Locked (GPS/GNSS Active)")
                    } else {
                        self.loc.tr("settings.location.status_off", "Off")
                    };
                    let lines = vec![
                        format!("{}: {}", lbl_prov, if provider.is_empty() { "Artan GNSS / NMEA-0183" } else { provider }),
                        format!("Protocol: NMEA-0183 ($GPGGA / $GNGGA / $GPRMC)"),
                        format!("Fix: {}  |  {}: {}", status_str, lbl_sats, sats),
                        format!("{}: {}  |  {}: {}", lbl_lat, lat, lbl_lon, lon),
                        format!("{}: {}  |  {}: +-{} m", lbl_alt, alt, lbl_acc, acc),
                        format!("{}: {}", lbl_last, last_val),
                    ];
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.location.hw_card", "GNSS / GPS Receiver Hardware"),
                        icon: IconId::Location,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_LOC_REFRESH_BTN,
                        self.loc.tr("settings.location.refresh", "Refresh GPS Fix"),
                        self.loc.tr(
                            "settings.location.refresh_desc",
                            "Request a fresh coordinate and satellite telemetry reading",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Primary,
                        PageAction::Command(String::from("location refresh")),
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.location.section", "Location Services"),
                        Some(self.loc.tr(
                            "settings.location.subtitle",
                            "Manage the GPS / GNSS receiver, location accuracy and application access permissions",
                        )),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_LOC_MASTER_TOG,
                        self.loc.tr("settings.location.enable", "Location Access"),
                        self.loc.tr(
                            "settings.location.enable_desc",
                            "Allow the system and permitted apps to access GPS location; displays the location icon in the Quick Settings capsule",
                        ),
                        IconId::Location,
                        loc_on,
                        PageAction::Command(String::from(if loc_on {
                            "location off"
                        } else {
                            "location on"
                        })),
                    );

                    let pos_lines = if loc_on && loc_fix {
                        vec![
                            format!(
                                "{}: {}  |  {}: {}",
                                lbl_lat, lat, lbl_lon, lon
                            ),
                            format!(
                                "{}: {}  |  {}: +-{} m  |  {}: {}",
                                lbl_alt, alt, lbl_acc, acc, lbl_sats, sats
                            ),
                            format!("{}: {}", lbl_last, last_val),
                        ]
                    } else {
                        vec![
                            self.loc.tr("settings.location.status_off", "Off"),
                            format!("{}: {}", lbl_last, last_val),
                        ]
                    };
                    let info_h = 38 + pos_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, info_h),
                        title: self.loc.tr("settings.location.current_pos", "Current GPS Position"),
                        icon: IconId::Location,
                        lines: pos_lines,
                    });
                    y += info_h + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_LOC_REFRESH_BTN,
                        self.loc.tr("settings.location.refresh", "Refresh GPS Fix"),
                        self.loc.tr(
                            "settings.location.refresh_desc",
                            "Request a fresh coordinate and satellite telemetry reading",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::Command(String::from("location refresh")),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.location.mode_section", "Location Accuracy"),
                        Some(self.loc.tr(
                            "settings.location.mode_sub",
                            "Choose positioning providers and battery efficiency balance",
                        )),
                    );
                    let act_badge = self.loc.tr("settings.common.active", "Active");
                    let m_sel = if loc_mode == "battery" {
                        1
                    } else if loc_mode == "gps" {
                        2
                    } else {
                        0
                    };
                    let mode_entries = vec![
                        ListEntry {
                            id: ID_LOC_MODE_LIST,
                            title: self.loc.tr("settings.location.mode_high", "High Accuracy"),
                            subtitle: self.loc.tr(
                                "settings.location.mode_high_desc",
                                "GPS / GNSS satellites + Network assisted positioning (±5 m)",
                            ),
                            badge: if m_sel == 0 { act_badge.clone() } else { String::from("±5 m") },
                            icon: Some(IconId::Location),
                            selected: m_sel == 0,
                            action: PageAction::Command(String::from("location mode high")),
                        },
                        ListEntry {
                            id: ID_LOC_MODE_LIST + 1,
                            title: self.loc.tr("settings.location.mode_battery", "Battery Saving"),
                            subtitle: self.loc.tr(
                                "settings.location.mode_battery_desc",
                                "Wi-Fi and network-assisted positioning only (±80 m)",
                            ),
                            badge: if m_sel == 1 { act_badge.clone() } else { String::from("±80 m") },
                            icon: Some(IconId::Battery),
                            selected: m_sel == 1,
                            action: PageAction::Command(String::from("location mode battery")),
                        },
                        ListEntry {
                            id: ID_LOC_MODE_LIST + 2,
                            title: self.loc.tr("settings.location.mode_gps", "Device GPS Only"),
                            subtitle: self.loc.tr(
                                "settings.location.mode_gps_desc",
                                "Use local GNSS receiver only without network assistance (±12 m)",
                            ),
                            badge: if m_sel == 2 { act_badge.clone() } else { String::from("±12 m") },
                            icon: Some(IconId::Globe),
                            selected: m_sel == 2,
                            action: PageAction::Command(String::from("location mode gps")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, mode_entries);

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.location.preset_section", "Test Region (Virtual GNSS)"),
                        Some(self.loc.tr(
                            "settings.location.preset_sub",
                            "Select a simulated GPS coordinate region when running without physical GPS hardware",
                        )),
                    );
                    let presets: [(&str, &str, &str); 6] = [
                        ("istanbul", "Istanbul, Türkiye", "41.0082° N, 28.9784° E"),
                        ("ankara", "Ankara, Türkiye", "39.9334° N, 32.8597° E"),
                        ("izmir", "İzmir, Türkiye", "38.4237° N, 27.1428° E"),
                        ("london", "London, UK", "51.5074° N, 0.1278° W"),
                        ("newyork", "New York, USA", "40.7128° N, 74.0060° W"),
                        ("tokyo", "Tokyo, Japan", "35.6762° N, 139.6503° E"),
                    ];
                    let mut p_entries = Vec::with_capacity(presets.len());
                    for (i, &(slug, name, coord)) in presets.iter().enumerate() {
                        let is_sel = loc_preset.eq_ignore_ascii_case(slug);
                        p_entries.push(ListEntry {
                            id: ID_LOC_PRESET_LIST + i as WidgetId,
                            title: String::from(name),
                            subtitle: String::from(coord),
                            badge: if is_sel { act_badge.clone() } else { String::new() },
                            icon: Some(IconId::Location),
                            selected: is_sel,
                            action: PageAction::Command(format!("location preset {}", slug)),
                        });
                    }
                    push_option_list(&mut blocks, x, w, &mut y, p_entries);

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.location.apps_section", "Application Location Access"),
                        Some(self.loc.tr(
                            "settings.location.apps_sub",
                            "Applications with disabled permission are denied GPS coordinates by the kernel",
                        )),
                    );
                    for (i, app) in self.apps.iter().enumerate() {
                        let allowed = self.is_app_loc_allowed(&app.id);
                        let desc = if allowed {
                            self.loc.tr("settings.location.app_allowed", "Location access allowed")
                        } else {
                            self.loc.tr("settings.location.app_blocked", "Location access blocked")
                        };
                        push_toggle(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_LOC_APP_TOG_BASE + i as WidgetId,
                            app.name.clone(),
                            desc,
                            icon_for_app_id(&app.id),
                            allowed,
                            PageAction::ToggleAppLocation(app.id.clone(), !allowed),
                        );
                    }
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_LOC_RESET_APPS,
                        self.loc.tr("settings.location.reset_all", "Allow All Applications"),
                        self.loc.tr(
                            "settings.location.reset_all_desc",
                            "Restore default location access permission for all installed applications",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.admin.reset_btn", "Reset"),
                        ButtonVariant::Standard,
                        PageAction::ResetAppLocations,
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        None,
                    );
                    let hw_badge = if loc_on {
                        self.loc.tr("settings.common.on", "On")
                    } else {
                        self.loc.tr("settings.common.off", "Off")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_LOC_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.location.hw_desc",
                            "GNSS receiver driver, NMEA-0183 protocol and satellite telemetry",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::LocationHardware,
                    });
                }
            }
            PAGE_DISPLAY => {
                if self.sub_screen == SubScreen::DisplayHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.display.hw_sub",
                            "Active display output, GPU controller and supported resolutions",
                        )),
                    );
                    let lines = self.display_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.display.current", "Current Display Output"),
                        icon: IconId::Display,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    let mut gpu_lines = self.hw_tabs.get(2).cloned().unwrap_or_default();
                    if gpu_lines.is_empty() {
                        gpu_lines.push(self.display_info.clone());
                    }
                    let gh = 38 + gpu_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, gh),
                        title: self.loc.tr("settings.about.hw_gpu_card", "Display, GPU & Input"),
                        icon: IconId::Gpu,
                        lines: gpu_lines,
                    });
                    y += gh + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.about.refresh_hw_desc",
                            "Re-query processor, display, storage, and PCI telemetry",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.display.section", "Display & Modesetting"),
                        Some(self.loc.tr(
                            "settings.display.subtitle",
                            "Monitor-aware resolution, multi-monitor layout and visual comfort",
                        )),
                    );

                    // 1.1 & 1.2: Monitor-aware Resolution SelectBox + Auto-Detect button
                    let res_h = 72;
                    let res_rect = Rect::new(x, y, w, res_h);
                    let detect_w = 132;
                    let sel_w = 196;
                    let detect_rect = Rect::new(
                        res_rect.right() - 14 - detect_w,
                        res_rect.y + (res_h - 36) / 2,
                        detect_w,
                        36,
                    );
                    let select_rect = Rect::new(
                        detect_rect.x - 10 - sel_w,
                        res_rect.y + (res_h - 38) / 2,
                        sel_w,
                        38,
                    );
                    blocks.push(Block::ResSelect {
                        rect: res_rect,
                        select_rect,
                        detect_rect,
                        title: self.loc.tr("settings.display.resolution", "Display Resolution"),
                        desc: format!(
                            "{}: {}",
                            self.loc.tr("settings.display.native_lbl", "Monitor native"),
                            self.disp_native
                        ),
                        icon: IconId::Display,
                    });
                    y += res_h + BLOCK_GAP;

                    let cur_scale = self
                        .get("display_scale")
                        .trim()
                        .parse::<u16>()
                        .unwrap_or(100);
                    let scale_idx = match cur_scale {
                        125 => 1,
                        150 => 2,
                        175 => 3,
                        200 => 4,
                        _ => 0,
                    };
                    let dpi = (96u32 * (cur_scale as u32)) / 100;
                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_DISP_SCALE,
                        self.loc.tr("settings.display.scale", "Display Scaling"),
                        format!(
                            "{} ({}% · {} DPI)",
                            self.loc.tr(
                                "settings.display.scale_desc",
                                "Scale interface, text, and icons for your screen DPI"
                            ),
                            cur_scale,
                            dpi
                        ),
                        IconId::IconSize,
                        vec![
                            String::from("100%"),
                            String::from("125%"),
                            String::from("150%"),
                            String::from("175%"),
                            String::from("200%"),
                        ],
                        Some(scale_idx),
                        vec![
                            PageAction::Command(String::from("display scale 100")),
                            PageAction::Command(String::from("display scale 125")),
                            PageAction::Command(String::from("display scale 150")),
                            PageAction::Command(String::from("display scale 175")),
                            PageAction::Command(String::from("display scale 200")),
                        ],
                    );

                    // 1.3: Multi-Monitor Arrangement, Extend & Mirror
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.display.multi_section", "Multiple Displays & Arrangement"),
                        Some(self.loc.tr(
                            "settings.display.multi_subtitle",
                            "Drag monitors left or right to arrange, or switch between Extend and Mirror",
                        )),
                    );

                    blocks.push(Block::MonitorArrange {
                        rect: Rect::new(x, y, w, 152),
                    });
                    y += 152 + BLOCK_GAP;

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_DISP_SECOND_TOG,
                        self.loc.tr("settings.display.second_mon", "Second Display (External / Virtual)"),
                        self.loc.tr(
                            "settings.display.second_mon_desc",
                            "Enable a secondary display output for Extend or Mirror mode",
                        ),
                        IconId::Display,
                        self.disp_second,
                        PageAction::Command(String::from("display second toggle")),
                    );

                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_DISP_LAYOUT,
                        self.loc.tr("settings.display.layout_mode", "Display Projection Mode"),
                        self.loc.tr(
                            "settings.display.layout_mode_desc",
                            "Choose Single Display, Extend across monitors, or Mirror (Duplicate)",
                        ),
                        IconId::Display,
                        vec![
                            self.loc.tr("settings.display.mode_single", "Single"),
                            self.loc.tr("settings.display.mode_extend", "Extend"),
                            self.loc.tr("settings.display.mode_mirror", "Mirror"),
                        ],
                        Some(self.disp_layout as usize),
                        vec![
                            PageAction::Command(String::from("display layout single")),
                            PageAction::Command(String::from("display layout extend")),
                            PageAction::Command(String::from("display layout mirror")),
                        ],
                    );

                    let night = self.night_light_on();
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_NIGHT_TOG,
                        self.loc.tr(
                            "settings.display.night_light",
                            "Night Light (Warm Eye Comfort)",
                        ),
                        self.loc.tr(
                            "settings.display.night_light_desc",
                            "Warm the display color temperature for comfortable viewing",
                        ),
                        IconId::Sun,
                        night,
                        PageAction::Command(String::from("display night toggle")),
                    );

                    let bright_cur = self
                        .hw_tabs
                        .get(2)
                        .and_then(|lines| {
                            lines.iter().find_map(|l| {
                                let p = l.find("Brightness:")?;
                                l[p + 11..]
                                    .trim()
                                    .trim_end_matches('%')
                                    .split_whitespace()
                                    .next()
                                    .and_then(|n| n.parse::<i32>().ok())
                            })
                        })
                        .unwrap_or(self.get_i32("brightness", 100))
                        .clamp(40, 100);
                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SLIDER_BRIGHT,
                        self.loc.tr("settings.display.brightness", "Brightness"),
                        self.loc.tr(
                            "settings.display.brightness_desc",
                            "Drag to adjust display backlight brightness",
                        ),
                        IconId::Sun,
                        bright_cur,
                        40,
                        100,
                        "%",
                        "display bright",
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_DISP_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.display.hw_desc",
                            "Monitor resolution, GPU adapter and modesetting details",
                        ),
                        badge: self.disp_mon1_res.clone(),
                        icon: IconId::Cpu,
                        sub: SubScreen::DisplayHardware,
                    });
                }
            }
            PAGE_SOUND => {
                if self.sub_screen == SubScreen::SoundHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.sound.hw_sub",
                            "Audio output controller, codec and DMA driver telemetry",
                        )),
                    );
                    let mut aud_lines = vec![self.audio_info.clone()];
                    if let Some(tab) = self.hw_tabs.get(1) {
                        for line in tab {
                            let low = line.to_ascii_lowercase();
                            if low.contains("audio")
                                || low.contains("hda")
                                || low.contains("ac97")
                                || low.contains("codec")
                                || low.contains("microphone")
                                || low.contains("headphone")
                                || low.contains("mic")
                            {
                                aud_lines.push(line.clone());
                            }
                        }
                    }
                    let ah = 38 + aud_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, ah),
                        title: self.loc.tr("settings.audio.section", "Audio Output"),
                        icon: IconId::Audio,
                        lines: compact_str(&aud_lines, 10),
                    });
                    y += ah + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.about.refresh_hw_desc",
                            "Re-query processor, display, storage, and PCI telemetry",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.audio.section", "Audio Output"),
                        Some(self.loc.tr(
                            "settings.audio.subtitle",
                            "Hardware DMA audio output, volume and test tone",
                        )),
                    );
                    blocks.push(Block::Meter {
                        rect: Rect::new(x, y, w, 78),
                        title: self.loc.tr("settings.audio.volume", "Output Volume"),
                        desc: self.audio_info.clone(),
                        icon: if self.audio_muted {
                            IconId::AudioMuted
                        } else {
                            IconId::Audio
                        },
                        value: if self.audio_muted { 0 } else { self.audio_vol },
                        danger: self.audio_muted,
                    });
                    y += 78 + BLOCK_GAP;

                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SLIDER_VOLUME,
                        self.loc.tr("settings.audio.volume_slider", "Master Volume"),
                        self.loc.tr("settings.audio.controls_desc", "Drag to set output volume level"),
                        IconId::Audio,
                        if self.audio_muted { 0 } else { self.audio_vol as i32 },
                        0,
                        100,
                        "%",
                        "audio volume",
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_AUD_MUTE_TOG,
                        self.loc.tr("settings.audio.mute_toggle", "Mute Audio Output"),
                        self.loc.tr(
                            "settings.audio.mute_toggle_desc",
                            "Silence hardware DMA PCM output without changing master volume",
                        ),
                        IconId::AudioMuted,
                        self.audio_muted,
                        PageAction::Command(String::from(if self.audio_muted {
                            "audio mute off"
                        } else {
                            "audio mute on"
                        })),
                    );

                    let cur_out = self.get("audio_output");
                    let hp_plugged = self.get("audio_hp_plugged") == "true";
                    let mic_present = self.get("mic_present") == "true";
                    let mic_muted = self.get("mic_muted") == "true";
                    let mic_vol = self.get_i32("mic_vol", 85).clamp(0, 100);

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.audio.output_device", "Output Device"),
                        Some(self.loc.tr(
                            "settings.audio.output_device_desc",
                            "Automatic jack sensing or manual Speakers / Headphones selection",
                        )),
                    );
                    let hp_badge = if hp_plugged {
                        self.loc.tr("settings.audio.plugged", "Plugged")
                    } else {
                        String::new()
                    };
                    push_option_list(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        vec![
                            ListEntry {
                                id: ID_LIST_AUD_OUT,
                                title: self.loc.tr("settings.audio.out_auto", "Automatic (Jack Sense)"),
                                subtitle: self.loc.tr(
                                    "settings.audio.out_auto_desc",
                                    "Switches automatically when headphones are connected",
                                ),
                                badge: String::new(),
                                icon: Some(IconId::Audio),
                                selected: cur_out != "speakers" && cur_out != "headphones",
                                action: PageAction::Command(String::from("audio output auto")),
                            },
                            ListEntry {
                                id: ID_LIST_AUD_OUT + 1,
                                title: self.loc.tr("settings.audio.out_spk", "Built-in Speakers"),
                                subtitle: self.loc.tr(
                                    "settings.audio.out_spk_desc",
                                    "Route stereo PCM output to system speakers",
                                ),
                                badge: String::new(),
                                icon: Some(IconId::Speaker),
                                selected: cur_out == "speakers",
                                action: PageAction::Command(String::from("audio output speakers")),
                            },
                            ListEntry {
                                id: ID_LIST_AUD_OUT + 2,
                                title: self.loc.tr("settings.audio.out_hp", "Headphones"),
                                subtitle: self.loc.tr(
                                    "settings.audio.out_hp_desc",
                                    "Route stereo PCM output to headphone jack",
                                ),
                                badge: hp_badge,
                                icon: Some(IconId::Headphones),
                                selected: cur_out == "headphones",
                                action: PageAction::Command(String::from("audio output headphones")),
                            },
                        ],
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.audio.mic_section", "Microphone Input"),
                        Some(if mic_present {
                            self.loc.tr("settings.audio.mic_ready", "Intel HDA Microphone detected")
                        } else {
                            self.loc.tr("settings.audio.mic_soft", "Audio input capture ready")
                        }),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_MIC_MUTE_TOG,
                        self.loc.tr("settings.audio.mic_enable", "Enable Microphone"),
                        self.loc.tr(
                            "settings.audio.mic_enable_desc",
                            "Allow applications and voice recorder to capture microphone audio",
                        ),
                        if mic_muted { IconId::MicOff } else { IconId::Mic },
                        !mic_muted,
                        PageAction::Command(String::from(if mic_muted {
                            "audio mic on"
                        } else {
                            "audio mic off"
                        })),
                    );
                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SLIDER_MIC,
                        self.loc.tr("settings.audio.mic_gain", "Microphone Input Level"),
                        self.loc.tr("settings.audio.mic_gain_desc", "Adjust microphone capture gain"),
                        IconId::Mic,
                        if mic_muted { 0 } else { mic_vol },
                        0,
                        100,
                        "%",
                        "audio mic vol",
                    );

                    if !self.mixer_channels.is_empty() {
                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc.tr("settings.audio.mixer_section", "Application Volume Mixer"),
                            Some(self.loc.tr(
                                "settings.audio.mixer_desc",
                                "Per-application software PCM mixer volume levels",
                            )),
                        );
                        for (idx, (cid, cname, cvol, cmuted, cact)) in
                            self.mixer_channels.iter().take(6).enumerate()
                        {
                            let cdesc = if *cact {
                                self.loc.tr("settings.audio.stream_active", "Playing audio stream")
                            } else {
                                self.loc.tr("settings.audio.stream_idle", "Ready")
                            };
                            let prefix = format!("audio appvol {}", cid);
                            push_slider(
                                &mut blocks,
                                x,
                                w,
                                &mut y,
                                ID_MIXER_SLIDER_BASE + idx as WidgetId,
                                cname.clone(),
                                cdesc,
                                if *cmuted { IconId::AudioMuted } else { IconId::Audio },
                                if *cmuted { 0 } else { *cvol as i32 },
                                0,
                                100,
                                "%",
                                &prefix,
                            );
                        }
                    }

                    let dnd = self.get("dnd") == "true";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_AUD_DND_TOG,
                        self.loc.tr("settings.quick.dnd", "Do Not Disturb"),
                        self.loc.tr(
                            "settings.quick.dnd_desc",
                            "Silence incoming desktop notifications and chime alerts",
                        ),
                        IconId::Moon,
                        dnd,
                        PageAction::Command(String::from(if dnd {
                            "notify dnd off"
                        } else {
                            "notify dnd on"
                        })),
                    );

                    let rect = Rect::new(x, y, w, CHOICE_H);
                    let labels = vec![
                        self.loc.tr("settings.audio.chime", "Artan Chime"),
                        self.loc.tr("settings.audio.bell", "Bell 660 Hz"),
                        self.loc.tr("settings.audio.bass", "Bass 220 Hz"),
                    ];
                    let selected = vec![false; 3];
                    let variants = vec![
                        ButtonVariant::Primary,
                        ButtonVariant::Standard,
                        ButtonVariant::Standard,
                    ];
                    let ids = [ID_AUD_CHIME, ID_AUD_BELL, ID_AUD_BASS];
                    let actions = vec![
                        PageAction::AudioChime,
                        PageAction::AudioTone(660, 160),
                        PageAction::AudioTone(220, 220),
                    ];
                    let opts = choice_option_rects(
                        rect,
                        labels.len(),
                        &labels,
                        &selected,
                        &variants,
                        actions,
                        &ids,
                    );
                    push_choice(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.audio.test_suite", "Hardware Audio Test Suite"),
                        self.loc.tr(
                            "settings.audio.test_suite_desc",
                            "Verify Intel HDA / AC'97 DMA output using synthesized test tones",
                        ),
                        IconId::Audio,
                        opts,
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        None,
                    );
                    let aud_badge = if self.audio_muted {
                        self.loc.tr("osd.muted", "Muted")
                    } else {
                        format!("{}%", self.audio_vol)
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_SOUND_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.sound.hw_desc",
                            "Intel HDA / AC'97 DMA audio controller and driver details",
                        ),
                        badge: aud_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::SoundHardware,
                    });
                }
            }
            PAGE_MOUSE => {
                let mspeed = self.get_i32("mouse_speed", 100).clamp(50, 200);
                if self.sub_screen == SubScreen::MouseHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.mouse.hw_sub",
                            "Connected mouse, touchpad and USB HID input information",
                        )),
                    );
                    let lines = self.input_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.mouse.devices", "Detected Input Devices"),
                        icon: IconId::Mouse,
                        lines,
                    });
                    y += h + BLOCK_GAP;
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.mouse.refresh_desc",
                            "Re-scan PS/2 and USB HID pointer devices",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.mouse.section", "Pointer & Touchpad"),
                        Some(self.loc.tr(
                            "settings.mouse.subtitle",
                            "Adjust pointer sensitivity, button layout, and scroll direction",
                        )),
                    );

                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SLIDER_MOUSE,
                        self.loc.tr("settings.mouse.speed", "Pointer Speed"),
                        self.loc.tr(
                            "settings.mouse.speed_desc",
                            "Adjust PS/2 and USB HID cursor sensitivity (50% - 200%)",
                        ),
                        IconId::Mouse,
                        mspeed,
                        50,
                        200,
                        "%",
                        "mouse speed",
                    );

                    let left_hand = self.get("mouse_left") == "true";
                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_MOUSE_BTN,
                        self.loc.tr("settings.mouse.primary_btn", "Primary Mouse Button"),
                        self.loc.tr(
                            "settings.mouse.primary_btn_desc",
                            "Swap primary and secondary click buttons for left-handed comfort",
                        ),
                        IconId::Mouse,
                        vec![
                            self.loc.tr("settings.mouse.btn_left", "Left (Standard)"),
                            self.loc.tr("settings.mouse.btn_right", "Right (Left-Handed)"),
                        ],
                        Some(if left_hand { 1 } else { 0 }),
                        vec![
                            PageAction::Command(String::from("mouse button left")),
                            PageAction::Command(String::from("mouse button right")),
                        ],
                    );

                    let nat = self.get("mouse_natural") == "true";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_MOUSE_NAT_TOG,
                        self.loc.tr("settings.mouse.natural_scroll", "Natural Scrolling"),
                        self.loc.tr(
                            "settings.mouse.natural_scroll_desc",
                            "Reverse vertical scroll wheel direction to follow content movement",
                        ),
                        IconId::Mouse,
                        nat,
                        PageAction::Command(String::from(if nat {
                            "mouse natural off"
                        } else {
                            "mouse natural on"
                        })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_MOUSE_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.mouse.hw_desc",
                            "Detected PS/2 and USB HID pointer device details",
                        ),
                        badge: format!("{}%", mspeed),
                        icon: IconId::Cpu,
                        sub: SubScreen::MouseHardware,
                    });
                }
            }
            PAGE_POWER => {
                let bat_pct = self.get_i32("battery_pct", 100).clamp(0, 100) as u8;
                if self.sub_screen == SubScreen::PowerHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.power.hw_sub",
                            "Battery charge state, AC adapter and kernel power telemetry",
                        )),
                    );
                    let lines = self.power_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.power.telemetry", "Battery & Power Telemetry"),
                        icon: IconId::Battery,
                        lines,
                    });
                    y += h + BLOCK_GAP;
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.power.refresh_desc",
                            "Re-read battery percentage and power profile telemetry",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.power.section", "Power & Battery"),
                        Some(self.loc.tr(
                            "settings.power.subtitle",
                            "Battery telemetry, power profiles and saver mode",
                        )),
                    );

                    let bat_ac = self.get("battery_ac") != "false";
                    let bat_desc = if bat_ac {
                        self.loc.tr("settings.power.ac_plugged", "Plugged in (AC Power Adapter)")
                    } else {
                        self.loc.tr("settings.power.on_battery", "Running on Battery Power")
                    };
                    blocks.push(Block::Meter {
                        rect: Rect::new(x, y, w, 78),
                        title: self.loc.tr("settings.power.charge", "Battery Charge"),
                        desc: bat_desc,
                        icon: IconId::Battery,
                        value: bat_pct,
                        danger: !bat_ac && bat_pct <= 20,
                    });
                    y += 78 + BLOCK_GAP;

                    let saver = self.get("power_saver") == "true";
                    let cur_profile = self.get("power_profile");
                    let p_sel = if cur_profile == "performance" {
                        0
                    } else if cur_profile == "powersaver" || cur_profile == "power_saver" || saver {
                        2
                    } else {
                        1
                    };
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.power.profile", "Power Profile"),
                        Some(self.loc.tr(
                            "settings.power.profile_desc",
                            "Choose how the kernel balances performance and efficiency",
                        )),
                    );
                    let act_badge = self.loc.tr("settings.common.active", "Active");
                    let pwr_entries = vec![
                        ListEntry {
                            id: ID_LIST_PWR_PROF,
                            title: self.loc.tr("settings.power.profile_performance", "Performance"),
                            subtitle: self.loc.tr(
                                "settings.power.profile_perf_desc",
                                "Maximum processor responsiveness and full visual effects",
                            ),
                            badge: if p_sel == 0 { act_badge.clone() } else { String::new() },
                            icon: Some(IconId::Rocket),
                            selected: p_sel == 0,
                            action: PageAction::Command(String::from("power performance")),
                        },
                        ListEntry {
                            id: ID_LIST_PWR_PROF + 1,
                            title: self.loc.tr("settings.power.profile_balanced", "Balanced"),
                            subtitle: self.loc.tr(
                                "settings.power.profile_bal_desc",
                                "Balanced speed and battery efficiency for daily use",
                            ),
                            badge: if p_sel == 1 { act_badge.clone() } else { String::new() },
                            icon: Some(IconId::Cpu),
                            selected: p_sel == 1,
                            action: PageAction::Command(String::from("power balanced")),
                        },
                        ListEntry {
                            id: ID_LIST_PWR_PROF + 2,
                            title: self.loc.tr("settings.power.profile_saver", "Power Saver"),
                            subtitle: self.loc.tr(
                                "settings.power.profile_saver_desc",
                                "Saves power by pausing blur, transparency and shadows",
                            ),
                            badge: if p_sel == 2 { act_badge } else { String::new() },
                            icon: Some(IconId::Battery),
                            selected: p_sel == 2,
                            action: PageAction::Command(String::from("power powersaver")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, pwr_entries);

                    let toggle_cmd = if saver {
                        String::from("power balanced")
                    } else {
                        String::from("power powersaver")
                    };
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_POWER_SAVER_TOG,
                        self.loc.tr(
                            "settings.fx.power_saver",
                            "Power Saver (Disable Blur, Transparency & Shadows)",
                        ),
                        self.loc.tr(
                            "settings.power.saver_desc",
                            "Pause blur, transparency and shadows to reduce power usage",
                        ),
                        IconId::Battery,
                        saver,
                        PageAction::Command(toggle_cmd),
                    );

                    let show_bat_pct = self.get("panel_show_battery_pct") != "false";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_POWER_BAT_PCT_TOG,
                        self.loc.tr("settings.panel.show_bat_pct", "Show Battery Percentage"),
                        self.loc.tr(
                            "settings.panel.show_bat_pct_desc",
                            "Display the battery charge percentage in the panel status capsule",
                        ),
                        IconId::Battery,
                        show_bat_pct,
                        PageAction::Command(String::from(if show_bat_pct {
                            "panel battery off"
                        } else {
                            "panel battery on"
                        })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_POWER_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.power.hw_desc",
                            "Battery health, ACPI power source and processor telemetry",
                        ),
                        badge: format!("{}%", bat_pct),
                        icon: IconId::Cpu,
                        sub: SubScreen::PowerHardware,
                    });
                }
            }
            PAGE_STORAGE => {
                if self.sub_screen == SubScreen::StorageHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.storage.hw_sub",
                            "Block devices, AFS/FAT32 mount points and storage controllers",
                        )),
                    );
                    let mut lines = self.storage_info_lines();
                    if !self.mount_lines.is_empty() {
                        for ml in self.mount_lines.iter().take(6) {
                            lines.push(ml.clone());
                        }
                    }
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.storage.devices", "Disks & Mounted Volumes"),
                        icon: IconId::Disk,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.storage.refresh_desc",
                            "Re-enumerate AHCI, NVMe, storage volumes and USB controllers",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else if self.sub_screen == SubScreen::StorageMaintenance {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.maint", "Storage Maintenance"),
                        Some(self.loc.tr(
                            "settings.storage.maint_sub",
                            "Cleanup, cache synchronization, filesystem checks and file browsing",
                        )),
                    );

                    // Category 1: Cleanup & Trash
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.maint_cat_clean", "Cleanup & Trash"),
                        None,
                    );
                    let trash_desc = format!(
                        "{} {} ({})",
                        self.trash_items,
                        self.loc.tr("settings.storage.trash_items", "item(s) in Trash"),
                        format_bytes_human(self.trash_bytes)
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_TRASH,
                        self.loc.tr("settings.storage.trash_title", "User Trash Cleanup"),
                        trash_desc,
                        IconId::Trash,
                        self.loc.tr("settings.storage.empty_trash", "Empty Trash"),
                        if self.trash_items > 0 {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Subtle
                        },
                        PageAction::EmptyTrash,
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_CLEAR_TEMP,
                        self.loc.tr("settings.storage.clear_temp_title", "Temporary Files Cleanup"),
                        self.loc.tr(
                            "settings.storage.clear_temp_desc",
                            "Remove scratch and temporary files stored in /Data/Temp",
                        ),
                        IconId::Trash,
                        self.loc.tr("settings.storage.clear_temp_btn", "Clear Temp"),
                        ButtonVariant::Standard,
                        PageAction::ClearTempFiles,
                    );

                    // Category 2: Disk Integrity & Cache
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.maint_cat_health", "Disk Integrity & Cache"),
                        None,
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_SYNC,
                        self.loc.tr("settings.storage.sync_title", "Flush Disk Buffers"),
                        self.loc.tr(
                            "settings.storage.sync_desc",
                            "Commit pending AFS journal transactions and dirty disk blocks",
                        ),
                        IconId::Disk,
                        self.loc.tr("settings.storage.sync_btn", "Flush Cache"),
                        ButtonVariant::Standard,
                        PageAction::Command(String::from("sync")),
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_FSCK,
                        self.loc.tr("settings.storage.fsck_title", "Filesystem Health Check"),
                        self.loc.tr(
                            "settings.storage.fsck_desc",
                            "Audit AFS superblocks, bitmaps and directory metadata consistency",
                        ),
                        IconId::CheckCircle,
                        self.loc.tr("settings.storage.fsck_btn", "Verify FS (fsck)"),
                        ButtonVariant::Standard,
                        PageAction::Command(String::from("fsck")),
                    );

                    // Category 3: File Exploration & Analysis
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.maint_cat_files", "File Exploration"),
                        None,
                    );
                    let sel_mp = self
                        .selected_storage_volume()
                        .map(|v| v.mount_point.clone())
                        .unwrap_or_else(|| String::from("/"));
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_OPEN_FM,
                        self.loc.tr("settings.storage.open_fm_title", "Browse Selected Drive"),
                        format!(
                            "{} ({})",
                            self.loc.tr("settings.storage.open_fm_desc", "Open drive in File Manager"),
                            sel_mp
                        ),
                        IconId::FileManager,
                        self.loc.tr("settings.storage.open_fm", "File Manager"),
                        ButtonVariant::Primary,
                        PageAction::Command(String::from("open files")),
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_STOR_RESCAN,
                        self.loc.tr("settings.storage.rescan_title", "Rescan Storage Breakdown"),
                        self.loc.tr(
                            "settings.storage.rescan_desc",
                            "Recalculate per-category disk usage for the active volume",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.storage.rescan_btn", "Rescan"),
                        ButtonVariant::Standard,
                        PageAction::RescanStorage,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.section", "Storage & Volumes"),
                        Some(self.loc.tr(
                            "settings.storage.subtitle",
                            "Inspect mounted drives, visual usage breakdown and disk maintenance",
                        )),
                    );

                    // 1. Mounted Storage Drive SelectBox + Rescan button
                    let drive_row_h = 68;
                    let drive_rect = Rect::new(x, y, w, drive_row_h);
                    let rescan_w = 104;
                    let sel_w = (w * 40 / 100).clamp(180, 290);
                    let rescan_rect = Rect::new(
                        drive_rect.right() - 12 - rescan_w,
                        drive_rect.y + (drive_row_h - 32) / 2,
                        rescan_w,
                        32,
                    );
                    let select_rect = Rect::new(
                        rescan_rect.x - 8 - sel_w,
                        drive_rect.y + (drive_row_h - 32) / 2,
                        sel_w,
                        32,
                    );
                    let vol_desc = if let Some(v) = self.selected_storage_volume() {
                        format!(
                            "{} · {} · {}",
                            v.mount_point,
                            v.source,
                            if v.writable { "R/W" } else { "R/O" }
                        )
                    } else {
                        self.loc.tr("settings.storage.drive_desc", "Select a mounted storage volume")
                    };
                    blocks.push(Block::StorageDriveSelect {
                        rect: drive_rect,
                        select_rect,
                        rescan_rect,
                        title: self.loc.tr("settings.storage.drive_title", "Storage Drive"),
                        desc: vol_desc,
                        icon: IconId::Disk,
                    });
                    y += drive_row_h + BLOCK_GAP;

                    // 2. Color-coded Stacked Capacity Bar Chart Card (+ live Spinner while scanning)
                    let chart_h = 128;
                    blocks.push(Block::StorageChart {
                        rect: Rect::new(x, y, w, chart_h),
                    });
                    y += chart_h + BLOCK_GAP;

                    // 3. Per-Category Breakdown Rows (sorted by size desc, keeping all categories visible)
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.cat_section", "Usage by File Type"),
                        Some(self.loc.tr(
                            "settings.storage.cat_sub",
                            "Live breakdown across applications, system, media, documents and temporary files",
                        )),
                    );

                    let cap_bytes = self
                        .selected_storage_volume()
                        .map(|v| v.total_bytes)
                        .unwrap_or(0)
                        .max(self.storage_scan.total_scanned_bytes)
                        .max(1);
                    let files_word = self.loc.tr("settings.storage.files_word", "files");
                    let cat_defs: [(usize, &str, &str, Color, IconId, PageAction); STOR_CAT_COUNT] = [
                        (
                            STOR_CAT_APPS,
                            "settings.storage.cat.apps",
                            "Applications",
                            Color::rgb(56, 189, 248),
                            IconId::Package,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_SYSTEM,
                            "settings.storage.cat.system",
                            "System & Drivers",
                            Color::rgb(129, 140, 248),
                            IconId::Cpu,
                            PageAction::OpenSubScreen(SubScreen::StorageHardware),
                        ),
                        (
                            STOR_CAT_IMAGES,
                            "settings.storage.cat.images",
                            "Images",
                            Color::rgb(52, 211, 153),
                            IconId::FileImage,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_VIDEOS,
                            "settings.storage.cat.videos",
                            "Videos",
                            Color::rgb(192, 132, 252),
                            IconId::FileVideo,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_AUDIO,
                            "settings.storage.cat.audio",
                            "Audio",
                            Color::rgb(244, 114, 182),
                            IconId::Audio,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_DOCS,
                            "settings.storage.cat.docs",
                            "Documents",
                            Color::rgb(251, 191, 36),
                            IconId::FileDoc,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_ARCHIVES,
                            "settings.storage.cat.archives",
                            "Archives",
                            Color::rgb(251, 146, 60),
                            IconId::Folder,
                            PageAction::Command(String::from("open files")),
                        ),
                        (
                            STOR_CAT_TEMP,
                            "settings.storage.cat.temp",
                            "Temporary & Trash",
                            Color::rgb(248, 113, 113),
                            IconId::Trash,
                            PageAction::OpenSubScreen(SubScreen::StorageMaintenance),
                        ),
                        (
                            STOR_CAT_OTHER,
                            "settings.storage.cat.other",
                            "Other Files",
                            Color::rgb(148, 163, 184),
                            IconId::FileBinary,
                            PageAction::Command(String::from("open files")),
                        ),
                    ];
                    let mut order: Vec<usize> = (0..STOR_CAT_COUNT).collect();
                    order.sort_by(|&a, &b| {
                        self.storage_scan.cat_bytes[b].cmp(&self.storage_scan.cat_bytes[a])
                    });
                    let cat_row_h = 56;
                    for idx in order {
                        let (cid, tkey, tdef, color, icon, action) = &cat_defs[idx];
                        let sz = self.storage_scan.cat_bytes[*cid];
                        let fcnt = self.storage_scan.cat_files[*cid];
                        let pct = (((sz as u128) * 100) / (cap_bytes as u128)).min(100) as u8;
                        blocks.push(Block::StorageCategoryRow {
                            rect: Rect::new(x, y, w, cat_row_h),
                            id: ID_STOR_CAT_BASE + (*cid as WidgetId),
                            title: self.loc.tr(tkey, tdef),
                            subtitle: format!("{} {}", fcnt, files_word),
                            size_label: format_bytes_human(sz),
                            pct,
                            color: *color,
                            icon: *icon,
                            action: action.clone(),
                        });
                        y += cat_row_h + 6;
                    }
                    y += 4;

                    // 4. Separate Storage Maintenance & Hardware Information SubPages
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.storage.maint_hw_section", "Maintenance & Hardware"),
                        None,
                    );
                    let maint_badge = if self.trash_items > 0 {
                        format!("{} {}", self.trash_items, self.loc.tr("settings.storage.trash_short", "Trash"))
                    } else {
                        self.selected_storage_volume()
                            .map(|v| v.fs_kind.clone())
                            .unwrap_or_else(|| String::from("AFS"))
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_STOR_MAINT_SUB,
                        title: self.loc.tr("settings.storage.maint", "Storage Maintenance"),
                        desc: self.loc.tr(
                            "settings.storage.maint_desc",
                            "Trash cleanup, temp files, disk cache sync and filesystem verification",
                        ),
                        badge: maint_badge,
                        icon: IconId::Sliders,
                        sub: SubScreen::StorageMaintenance,
                    });
                    y += ROW_H + BLOCK_GAP;

                    let fs_badge = self
                        .selected_storage_volume()
                        .map(|v| v.fs_kind.clone())
                        .unwrap_or_else(|| String::from("AFS"));
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_STOR_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.storage.hw_desc",
                            "AHCI/NVMe disks, mounted filesystems and volume details",
                        ),
                        badge: fs_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::StorageHardware,
                    });
                }
            }
            PAGE_APPEARANCE => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.theme.section", "System Color Theme:"),
                    Some(self.loc.tr(
                        "settings.appearance.theme_desc",
                        "Switch the complete Artan UI theme live across all surfaces",
                    )),
                );
                let is_light = self.get("theme") == "light";
                let labels = vec![
                    self.loc.tr("settings.theme.dark", "Artan Dark"),
                    self.loc.tr("settings.theme.light", "Artan Light"),
                ];
                let actions = vec![
                    PageAction::Command(String::from("theme dark")),
                    PageAction::Command(String::from("theme light")),
                ];
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_THEME,
                    self.loc.tr("settings.appearance.theme_choice", "Color Theme"),
                    self.loc.tr(
                        "settings.appearance.theme_choice_desc",
                        "Artan Dark and Artan Light palettes",
                    ),
                    IconId::Palette,
                    labels,
                    Some(if is_light { 1 } else { 0 }),
                    actions,
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.appearance.wallpapers", "Wallpapers"),
                    Some(self.loc.tr(
                        "settings.appearance.wallpapers_desc",
                        "Select a desktop background from Artan OS wallpaper gallery",
                    )),
                );
                let inner_wp = (w - 30).max(132);
                let wp_cols = ((inner_wp + 10) / 142).max(1) as usize;
                let wp_rows = ((self.wallpaper_grid.items.len() + wp_cols - 1) / wp_cols).clamp(1, 3) as i32;
                let wp_h = (wp_rows * 102 + 16).max(118);
                blocks.push(Block::WallpaperGrid {
                    rect: Rect::new(x, y, w, wp_h),
                });
                y += wp_h + BLOCK_GAP;

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_WP_BROWSE,
                    self.loc.tr("settings.appearance.wp_custom", "Custom Wallpaper Image"),
                    self.loc.tr(
                        "settings.appearance.wp_custom_desc",
                        "Choose any PNG, JPEG, WebP, GIF, or BMP image from your files",
                    ),
                    IconId::FileImage,
                    self.loc.tr("settings.appearance.wp_browse", "Browse..."),
                    ButtonVariant::Primary,
                    PageAction::BrowseWallpaper,
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.appearance.accent", "Accent Color"),
                    Some(self.loc.tr(
                        "settings.appearance.accent_desc",
                        "Pick a custom highlight color or click any Artan swatch",
                    )),
                );
                let cp_h = 266;
                let reset_rect = Rect::new(x + w - 124, y + 12, 110, 32);
                blocks.push(Block::ColorPickerBox {
                    rect: Rect::new(x, y, w, cp_h),
                    reset_rect,
                });
                y += cp_h + BLOCK_GAP;

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.fx.section", "Artan UI Frosted Glass Engine:"),
                    Some(self.loc.tr(
                        "settings.fx.section_desc",
                        "Tune glass blur radius, opacity and power-saving overrides",
                    )),
                );
                let saver = self.get("power_saver") == "true";
                let save_cmd = if saver {
                    String::from("power balanced")
                } else {
                    String::from("power powersaver")
                };
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_POWER_SAVER_TOG,
                    self.loc.tr(
                        "settings.fx.power_saver",
                        "Power Saver (Disable Blur, Transparency & Shadows)",
                    ),
                    self.loc.tr(
                        "settings.fx.power_saver_desc",
                        "Pause backdrop blur, glass transparency and shadows",
                    ),
                    IconId::Battery,
                    saver,
                    PageAction::Command(save_cmd),
                );
                if saver {
                    blocks.push(Block::Note {
                        rect: Rect::new(x, y, w, 24),
                        text: self.loc.tr(
                            "settings.fx.power_saver_active",
                            "Power Saver active - blur, transparency & shadows paused",
                        ),
                    });
                    y += 24 + BLOCK_GAP;
                }

                let surf_groups: [(
                    &str,
                    &str,
                    &str,
                    &str,
                    &str,
                    i32,
                    i32,
                    WidgetId,
                    WidgetId,
                    WidgetId,
                    WidgetId,
                ); 3] = [
                    (
                        "panel",
                        "settings.fx.panels",
                        "Panels",
                        "panel_blur",
                        "panel_alpha",
                        8,
                        198,
                        ID_PANEL_BLUR_DEC,
                        ID_PANEL_BLUR_INC,
                        ID_PANEL_ALPHA_DEC,
                        ID_PANEL_ALPHA_INC,
                    ),
                    (
                        "window",
                        "settings.fx.windows",
                        "Application Windows",
                        "window_blur",
                        "window_alpha",
                        10,
                        196,
                        ID_WIN_BLUR_DEC,
                        ID_WIN_BLUR_INC,
                        ID_WIN_ALPHA_DEC,
                        ID_WIN_ALPHA_INC,
                    ),
                    (
                        "launcher",
                        "settings.fx.launcher",
                        "Launcher & Start Menu",
                        "launcher_blur",
                        "launcher_alpha",
                        8,
                        214,
                        ID_LNCH_BLUR_DEC,
                        ID_LNCH_BLUR_INC,
                        ID_LNCH_ALPHA_DEC,
                        ID_LNCH_ALPHA_INC,
                    ),
                ];
                for (surf, title_key, title_def, bkey, akey, bdef, adef, b_id, _, a_id, _) in
                    surf_groups
                {
                    let group_title = self.loc.tr(title_key, title_def);
                    push_section(&mut blocks, x, w, &mut y, group_title, None);
                    let bv = self.get_i32(bkey, bdef).clamp(0, 16);
                    let av = self.get_i32(akey, adef).clamp(96, 255);
                    let cmd_b = format!("fx {} blur", surf);
                    let cmd_a = format!("fx {} alpha", surf);
                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        b_id,
                        self.loc.tr("settings.fx.blur_label", "Blur Radius"),
                        self.loc.tr("settings.fx.blur_desc", "Gaussian frosted glass radius (0 - 16 px)"),
                        IconId::Sliders,
                        bv,
                        0,
                        16,
                        "px",
                        &cmd_b,
                    );
                    push_slider(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        a_id,
                        self.loc.tr("settings.fx.alpha_label", "Surface Opacity"),
                        self.loc.tr("settings.fx.alpha_desc", "Glass translucency alpha (96 - 255)"),
                        IconId::Sliders,
                        av,
                        96,
                        255,
                        "",
                        &cmd_a,
                    );
                }
                let anim_on = self.get("anim") != "false";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_ANIM_TOG,
                    self.loc.tr("settings.fx.animations", "Smooth UI Animations"),
                    self.loc.tr(
                        "settings.fx.animations_desc",
                        "Enable spring and cubic easing for menus, windows, and popups",
                    ),
                    IconId::Sliders,
                    anim_on,
                    PageAction::Command(String::from(if anim_on { "anim off" } else { "anim on" })),
                );

                let rad_v = self.get_i32("radius", 14).clamp(0, 20);
                push_slider(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SLIDER_RADIUS,
                    self.loc.tr("settings.fx.radius", "Window Corner Radius"),
                    self.loc.tr("settings.fx.radius_desc", "Rounded corner softness for Artan windows (0 - 20 px)"),
                    IconId::Sliders,
                    rad_v,
                    0,
                    20,
                    "px",
                    "fx radius",
                );

                let sh_v = self.get_i32("shadow", 14).clamp(0, 24);
                push_slider(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SLIDER_SHADOW,
                    self.loc.tr("settings.fx.shadow", "Window Drop Shadow"),
                    self.loc.tr("settings.fx.shadow_desc", "Elevation shadow softness around windows (0 - 24 px)"),
                    IconId::Sliders,
                    sh_v,
                    0,
                    24,
                    "px",
                    "fx shadow",
                );

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_FX_RESET,
                    self.loc.tr("settings.fx.reset", "Reset Defaults"),
                    self.loc.tr(
                        "settings.fx.reset_desc",
                        "Restore default blur and opacity values for every surface",
                    ),
                    IconId::Sliders,
                    self.loc.tr("settings.fx.reset", "Reset Defaults"),
                    ButtonVariant::Standard,
                    PageAction::Command(String::from("fx reset")),
                );
            }
            PAGE_DESKTOP => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.panel.section", "Panel Layout:"),
                    Some(self.loc.tr(
                        "settings.desktop.panel_desc",
                        "Choose where the Artan panels appear on screen",
                    )),
                );
                let pmode = self.get("panel");
                let labels = vec![
                    self.loc.tr("settings.panel.top", "Top Only"),
                    self.loc.tr("settings.panel.bottom", "Bottom Only"),
                    self.loc.tr("settings.panel.both", "Top + Bottom"),
                ];
                let sel = if pmode == "top" {
                    0
                } else if pmode == "bottom" {
                    1
                } else {
                    2
                };
                let actions = vec![
                    PageAction::Command(String::from("panel top")),
                    PageAction::Command(String::from("panel bottom")),
                    PageAction::Command(String::from("panel both")),
                ];
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_PANEL,
                    self.loc.tr("settings.desktop.layout", "Panel Placement"),
                    self.loc.tr(
                        "settings.desktop.layout_desc",
                        "Place panels on the top edge, bottom edge or both",
                    ),
                    IconId::Sliders,
                    labels,
                    Some(sel),
                    actions,
                );

                let floating = self.get("floating") == "true";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_FLOAT_TOG,
                    self.loc.tr("settings.panel.floating", "Floating Inset Panels"),
                    self.loc.tr(
                        "settings.panel.floating_desc",
                        "Inset panels from the screen edges for a floating look",
                    ),
                    IconId::Sliders,
                    floating,
                    PageAction::Command(String::from(if floating {
                        "panel float off"
                    } else {
                        "panel float on"
                    })),
                );

                let icon_dock = self.get("dock") == "icon_only";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_DOCK_TOG,
                    self.loc.tr("settings.panel.compact_dock", "Compact Icon-Only Dockbar"),
                    self.loc.tr(
                        "settings.panel.compact_dock_desc",
                        "Show only application icons in the dockbar without text labels",
                    ),
                    IconId::Sliders,
                    icon_dock,
                    PageAction::Command(String::from(if icon_dock {
                        "panel dock title"
                    } else {
                        "panel dock icon"
                    })),
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.dock.section", "Dockbar Geometry"),
                    Some(self.loc.tr(
                        "settings.dock.section_desc",
                        "Control dockbar width and icon alignment",
                    )),
                );
                let is_content = self.get("dock_width") == "content";
                let labels = vec![
                    self.loc.tr("settings.dock.full", "Full Width"),
                    self.loc.tr("settings.dock.content", "Fit Content"),
                ];
                let actions = vec![
                    PageAction::Command(String::from("panel dockwidth full")),
                    PageAction::Command(String::from("panel dockwidth content")),
                ];
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_DOCK_W,
                    self.loc.tr("settings.dock.width", "Dockbar Width:"),
                    self.loc.tr(
                        "settings.dock.width_desc",
                        "Stretch across the whole edge or fit dock icon content",
                    ),
                    IconId::Sliders,
                    labels,
                    Some(if is_content { 1 } else { 0 }),
                    actions,
                );

                let align_title = if is_content {
                    self.loc
                        .tr("settings.dock.position", "Dockbar Position:")
                } else {
                    self.loc
                        .tr("settings.dock.alignment", "Dockbar Icon Alignment:")
                };
                let dalign = self.get("dock_align");
                let labels = vec![
                    self.loc.tr("settings.align.left", "Left"),
                    self.loc.tr("settings.align.center", "Center"),
                    self.loc.tr("settings.align.right", "Right"),
                ];
                let sel = if dalign == "left" {
                    0
                } else if dalign == "right" {
                    2
                } else {
                    1
                };
                let actions = vec![
                    PageAction::Command(String::from("panel dockalign left")),
                    PageAction::Command(String::from("panel dockalign center")),
                    PageAction::Command(String::from("panel dockalign right")),
                ];
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_DOCK_A,
                    align_title,
                    self.loc.tr(
                        "settings.dock.align_desc",
                        "Position the dockbar along its edge",
                    ),
                    IconId::Sliders,
                    labels,
                    Some(sel),
                    actions,
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.desktop.icons_section", "Desktop Icons & Launcher"),
                    Some(self.loc.tr(
                        "settings.desktop.icons_section_desc",
                        "Adjust desktop icon scale and default Start Launcher presentation",
                    )),
                );

                let dsz = self.get("desktop_icon_size");
                let dsz_sel = if dsz == "small" {
                    0
                } else if dsz == "large" {
                    2
                } else {
                    1
                };
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_DESK_ICON,
                    self.loc.tr("desktop.ctx.icon_size", "Desktop Icon Size"),
                    self.loc.tr(
                        "settings.desktop.icon_size_desc",
                        "Choose Small, Medium, or Large shortcut icons on the Desktop",
                    ),
                    IconId::UiKit,
                    vec![
                        self.loc.tr("desktop.ctx.size_small", "Small"),
                        self.loc.tr("desktop.ctx.size_medium", "Medium"),
                        self.loc.tr("desktop.ctx.size_large", "Large"),
                    ],
                    Some(dsz_sel),
                    vec![
                        PageAction::Command(String::from("desktop iconsize small")),
                        PageAction::Command(String::from("desktop iconsize medium")),
                        PageAction::Command(String::from("desktop iconsize large")),
                    ],
                );

                let lmode_sel = if self.get("launcher_mode") == "fullscreen" {
                    1
                } else {
                    0
                };
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_LNCH_MODE,
                    self.loc.tr("settings.desktop.launcher_mode", "Launcher Mode"),
                    self.loc.tr(
                        "settings.desktop.launcher_mode_desc",
                        "Open Start Launcher as a floating panel or full-screen overlay",
                    ),
                    IconId::ArtanLogo,
                    vec![
                        self.loc.tr("startmenu.mode.panel", "Panel Mode"),
                        self.loc.tr("startmenu.mode.fullscreen", "Full Screen"),
                    ],
                    Some(lmode_sel),
                    vec![
                        PageAction::Command(String::from("start panel")),
                        PageAction::Command(String::from("start fullscreen")),
                    ],
                );

                let lview_sel = if self.get("launcher_view") == "grid" {
                    1
                } else {
                    0
                };
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_LNCH_VIEW,
                    self.loc.tr("settings.desktop.launcher_view", "Launcher Layout"),
                    self.loc.tr(
                        "settings.desktop.launcher_view_desc",
                        "Switch default Start Launcher catalog between List and Grid",
                    ),
                    IconId::ArtanLogo,
                    vec![
                        self.loc.tr("startmenu.view.list", "List"),
                        self.loc.tr("startmenu.view.grid", "Grid"),
                    ],
                    Some(lview_sel),
                    vec![
                        PageAction::Command(String::from("start list")),
                        PageAction::Command(String::from("start grid")),
                    ],
                );
            }
            PAGE_QUICK => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.quick.panel_section", "Quick Settings Panel"),
                    None,
                );
                let qs_fs = self.get("qs_fullscreen") == "true";
                let qs_cols = (self.get_i32("qs_columns", 2).clamp(1, 3)) as u8;
                let cfg_h = 138;
                let cfg_rect = Rect::new(x, y, w, cfg_h);
                let row1_rect = Rect::new(x, y, w, 68);
                let tog_rect = Rect::new(cfg_rect.right() - 16 - 48, y + (68 - 26) / 2, 48, 26);
                let seg_w = 136;
                let seg_rect = Rect::new(cfg_rect.right() - 16 - seg_w, y + 69 + (68 - 34) / 2, seg_w, 34);
                blocks.push(Block::QuickSettingsConfig {
                    rect: cfg_rect,
                    row1_rect,
                    tog_rect,
                    seg_rect,
                    fullscreen: qs_fs,
                    cols: qs_cols,
                });
                y += cfg_h + BLOCK_GAP + 4;

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.quick.capsule_section", "Status Capsule Indicators"),
                    Some(self.loc.tr(
                        "settings.quick.capsule_desc",
                        "Choose which indicators are visible inside the panel quick settings capsule",
                    )),
                );
                let show_bat_pct = self.get("panel_show_battery_pct") != "false";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_PANEL_BAT_PCT_TOG,
                    self.loc.tr("settings.panel.show_bat_pct", "Show Battery Percentage"),
                    self.loc.tr(
                        "settings.panel.show_bat_pct_desc",
                        "Display the battery charge percentage in the panel status capsule",
                    ),
                    IconId::Battery,
                    show_bat_pct,
                    PageAction::Command(String::from(if show_bat_pct {
                        "panel battery off"
                    } else {
                        "panel battery on"
                    })),
                );
                let show_kbd = self.get("panel_show_kbd") == "true";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_PANEL_KBD_TOG,
                    self.loc.tr("settings.panel.show_kbd", "Show Keyboard Layout Indicator"),
                    self.loc.tr(
                        "settings.panel.show_kbd_desc",
                        "Display the active keyboard layout badge in the panel status capsule",
                    ),
                    IconId::Keyboard,
                    show_kbd,
                    PageAction::Command(String::from(if show_kbd {
                        "panel kbd off"
                    } else {
                        "panel kbd on"
                    })),
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.quick.section", "Shell Overlays"),
                    Some(self.loc.tr(
                        "settings.quick.subtitle",
                        "Control the Artan Shell Quick Settings and Notification Center",
                    )),
                );
                blocks.push(Block::Note {
                    rect: Rect::new(x, y, w, 24),
                    text: self.loc.tr(
                        "settings.quick.hint",
                        "Quick Settings and notifications are managed by the Artan Shell overlay.",
                    ),
                });
                y += 24 + BLOCK_GAP;
                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_QUICK_TOGGLE,
                    self.loc.tr("settings.quick.open_quick", "Quick Settings Panel"),
                    self.loc.tr(
                        "settings.quick.quick_desc",
                        "Open or close the Quick Settings overlay",
                    ),
                    IconId::Sliders,
                    self.loc.tr("settings.action.toggle", "Toggle"),
                    ButtonVariant::Primary,
                    PageAction::OpenQuick,
                );
            }
            PAGE_NOTIFICATIONS => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.notif.prefs_section", "Notification Preferences"),
                    Some(self.loc.tr(
                        "settings.notif.prefs_sub",
                        "Manage Do Not Disturb, Notification Center and per-application alerts",
                    )),
                );
                let dnd = self.get("dnd") == "true";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_NOTIF_DND_TOG,
                    self.loc.tr("settings.quick.dnd", "Do Not Disturb"),
                    self.loc.tr(
                        "settings.quick.dnd_desc",
                        "Silence incoming toast popups while keeping Notification Center history",
                    ),
                    IconId::Moon,
                    dnd,
                    PageAction::DndToggle,
                );
                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_QUICK_NOTIF,
                    self.loc.tr("settings.quick.center", "Notification Center"),
                    self.loc.tr(
                        "settings.quick.notif_desc",
                        "Open or close the Notification Center overlay",
                    ),
                    IconId::Bell,
                    self.loc.tr("settings.action.toggle", "Toggle"),
                    ButtonVariant::Standard,
                    PageAction::OpenNotifications,
                );
                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_QUICK_CLEAR,
                    self.loc.tr("settings.quick.clear", "Clear Notifications"),
                    self.loc.tr(
                        "settings.quick.clear_desc",
                        "Dismiss all notifications in the Notification Center",
                    ),
                    IconId::Trash,
                    self.loc.tr("settings.action.clear", "Clear"),
                    ButtonVariant::Danger,
                    PageAction::NotificationsClear,
                );

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.notif.apps_section", "Application Notifications"),
                    Some(self.loc.tr(
                        "settings.notif.apps_sub",
                        "Applications with disabled permission will not display any notifications",
                    )),
                );

                for (i, app) in self.apps.iter().enumerate() {
                    let allowed = self.is_app_notif_allowed(&app.id);
                    let desc = if allowed {
                        self.loc.tr("settings.notif.app_allowed", "Notifications allowed")
                    } else {
                        self.loc.tr(
                            "settings.notif.app_blocked",
                            "Notifications blocked — suppressed by system",
                        )
                    };
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_NOTIF_APP_TOG_BASE + i as WidgetId,
                        app.name.clone(),
                        desc,
                        icon_for_app_id(&app.id),
                        allowed,
                        PageAction::ToggleAppNotif(app.id.clone(), !allowed),
                    );
                }

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_NOTIF_RESET_ALL,
                    self.loc.tr("settings.notif.reset_all", "Allow All Applications"),
                    self.loc.tr(
                        "settings.notif.reset_all_desc",
                        "Restore default notification permission for every installed application",
                    ),
                    IconId::Refresh,
                    self.loc.tr("settings.admin.reset_btn", "Reset"),
                    ButtonVariant::Standard,
                    PageAction::ResetAppNotifs,
                );
            }
            PAGE_LANGUAGE => {
                let cur_lang = self.get("lang");
                let subtitle = self.loc.tr_fmt(
                    "settings.system.language",
                    "System Language: {lang}",
                    &[("lang", cur_lang)],
                );
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.language.select", "Available Languages"),
                    Some(subtitle),
                );
                let act_badge = self.loc.tr("settings.common.active", "Active");
                let mut lang_entries: Vec<ListEntry> = Vec::new();
                for (i, info) in self.locales.iter().take(10).enumerate() {
                    let is_sel = locale_eq(cur_lang, &info.code);
                    lang_entries.push(ListEntry {
                        id: ID_LANG_BASE + i as WidgetId,
                        title: info.name.clone(),
                        subtitle: info.code.clone(),
                        badge: if is_sel { act_badge.clone() } else { info.code.clone() },
                        icon: Some(IconId::Globe),
                        selected: is_sel,
                        action: PageAction::SetLang(i),
                    });
                }
                if lang_entries.is_empty() {
                    lang_entries.push(ListEntry {
                        id: ID_LANG_BASE,
                        title: String::from("English (US)"),
                        subtitle: String::from("en-US"),
                        badge: act_badge,
                        icon: Some(IconId::Globe),
                        selected: true,
                        action: PageAction::SetLang(0),
                    });
                }
                push_option_list(&mut blocks, x, w, &mut y, lang_entries);

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.region.section", "Date, Time & Time Zone"),
                    Some(self.loc.tr(
                        "settings.region.subtitle",
                        "Configure local UTC offset and panel clock display formats",
                    )),
                );

                let tz_h = 70;
                let tz_rect = Rect::new(x, y, w, tz_h);
                let tz_sel_w = 232;
                let tz_sel_rect = Rect::new(
                    tz_rect.right() - 14 - tz_sel_w,
                    tz_rect.y + (tz_h - 38) / 2,
                    tz_sel_w,
                    38,
                );
                blocks.push(Block::SelectRow {
                    rect: tz_rect,
                    select_rect: tz_sel_rect,
                    title: self.loc.tr("settings.region.timezone", "Time Zone"),
                    desc: self.loc.tr(
                        "settings.region.timezone_desc",
                        "Choose the regional UTC offset persisted to RTC config",
                    ),
                    icon: IconId::Clock,
                });
                y += tz_h + BLOCK_GAP;

                let tfmt = self.get("time_fmt");
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_TIMEFMT,
                    self.loc.tr("settings.region.time_fmt", "Clock Format"),
                    self.loc.tr(
                        "settings.region.time_fmt_desc",
                        "Display system time in 24-hour or 12-hour AM/PM format",
                    ),
                    IconId::Clock,
                    vec![
                        self.loc.tr("settings.region.fmt_24h", "24-Hour"),
                        self.loc.tr("settings.region.fmt_12h", "12-Hour (AM/PM)"),
                    ],
                    Some(if tfmt == "12h" { 1 } else { 0 }),
                    vec![
                        PageAction::Command(String::from("datefmt 24h")),
                        PageAction::Command(String::from("datefmt 12h")),
                    ],
                );

                let dfmt = self.get("date_fmt");
                let df_sel = if dfmt == "ymd" {
                    1
                } else if dfmt == "mdy" {
                    2
                } else {
                    0
                };
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_DATEFMT,
                    self.loc.tr("settings.region.date_fmt", "Date Format"),
                    self.loc.tr(
                        "settings.region.date_fmt_desc",
                        "Choose the date order used across panels and applications",
                    ),
                    IconId::Clock,
                    vec![
                        String::from("DD.MM.YYYY"),
                        String::from("YYYY-MM-DD"),
                        String::from("MM/DD/YYYY"),
                    ],
                    Some(df_sel),
                    vec![
                        PageAction::Command(String::from("datefmt dmy")),
                        PageAction::Command(String::from("datefmt ymd")),
                        PageAction::Command(String::from("datefmt mdy")),
                    ],
                );

                let show_sec = self.get("clock_show_seconds") != "false";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_CLOCK_SECONDS_TOG,
                    self.loc.tr("settings.region.show_seconds", "Show Seconds in Panel Clock"),
                    self.loc.tr(
                        "settings.region.show_seconds_desc",
                        "Include live seconds in the system panel clock display",
                    ),
                    IconId::Clock,
                    show_sec,
                    PageAction::Command(String::from(if show_sec {
                        "datefmt seconds off"
                    } else {
                        "datefmt seconds on"
                    })),
                );
            }
            PAGE_KEYBOARD => {
                let cur_kbd = self.get("kbd");
                let subtitle = self.loc.tr_fmt(
                    "settings.system.keyboard",
                    "Keyboard Layout: {kbd}",
                    &[("kbd", cur_kbd)],
                );
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.keyboard.section", "Keyboard Layout"),
                    Some(subtitle),
                );
                let cur_kbd_l = cur_kbd.to_ascii_lowercase();
                let sel = if cur_kbd_l == "trf" || cur_kbd_l.contains("turkish f") {
                    1
                } else if cur_kbd_l == "us" || cur_kbd_l.contains("us qwerty") {
                    2
                } else {
                    0
                };
                let kbd_entries = vec![
                    ListEntry {
                        id: ID_LIST_KBD,
                        title: self.loc.tr("settings.system.kbd_trq", "Turkish Q"),
                        subtitle: self.loc.tr(
                            "settings.keyboard.kbd_trq_desc",
                            "Standard Turkish Q keyboard layout with AltGr support",
                        ),
                        badge: String::from("TR-Q"),
                        icon: Some(IconId::Keyboard),
                        selected: sel == 0,
                        action: PageAction::Command(String::from("kbd trq")),
                    },
                    ListEntry {
                        id: ID_LIST_KBD + 1,
                        title: self.loc.tr("settings.system.kbd_trf", "Turkish F"),
                        subtitle: self.loc.tr(
                            "settings.keyboard.kbd_trf_desc",
                            "TS 2117 ergonomic Turkish F keyboard layout",
                        ),
                        badge: String::from("TR-F"),
                        icon: Some(IconId::Keyboard),
                        selected: sel == 1,
                        action: PageAction::Command(String::from("kbd trf")),
                    },
                    ListEntry {
                        id: ID_LIST_KBD + 2,
                        title: self.loc.tr("settings.system.kbd_us", "US QWERTY"),
                        subtitle: self.loc.tr(
                            "settings.keyboard.kbd_us_desc",
                            "Standard US English QWERTY keyboard layout",
                        ),
                        badge: String::from("US"),
                        icon: Some(IconId::Keyboard),
                        selected: sel == 2,
                        action: PageAction::Command(String::from("kbd us")),
                    },
                ];
                push_option_list(&mut blocks, x, w, &mut y, kbd_entries);

                let show_kbd = self.get("panel_show_kbd") == "true";
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_KBD_PANEL_TOG,
                    self.loc.tr("settings.panel.show_kbd", "Show Keyboard Layout Indicator"),
                    self.loc.tr(
                        "settings.panel.show_kbd_desc",
                        "Display the active keyboard layout badge in the panel status capsule",
                    ),
                    IconId::Keyboard,
                    show_kbd,
                    PageAction::Command(String::from(if show_kbd {
                        "panel kbd off"
                    } else {
                        "panel kbd on"
                    })),
                );

                blocks.push(Block::Note {
                    rect: Rect::new(x, y, w, 24),
                    text: self.loc.tr(
                        "settings.keyboard.note",
                        "Switch keyboard layouts quickly with Alt+Shift at any time.",
                    ),
                });
            }
            PAGE_FONTS => {
                let cur_font = self.get("font");
                let cur_fid = self.get("font_id").trim();
                let subtitle = self.loc.tr_fmt(
                    "settings.system.font",
                    "Active Font: {font}",
                    &[("font", cur_font)],
                );
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.fonts.family", "Font Family & Weight"),
                    Some(subtitle),
                );
                let act_badge = self.loc.tr("settings.common.active", "Active");
                let weight_descs = [
                    self.loc.tr("settings.fonts.weight_regular", "Default balanced system typeface"),
                    self.loc.tr("settings.fonts.weight_light", "Crisp light weight for airy readability"),
                    self.loc.tr("settings.fonts.weight_medium", "Slightly firmer everyday legibility"),
                    self.loc.tr("settings.fonts.weight_semibold", "Strong emphasis across headings and UI"),
                    self.loc.tr("settings.fonts.weight_bold", "High-contrast bold typography"),
                ];
                let sel_font = match cur_fid {
                    "artan-light" => 1,
                    "artan-medium" => 2,
                    "artan-semibold" => 3,
                    "artan-bold" => 4,
                    _ => 0,
                };
                let mut font_entries = Vec::with_capacity(FONT_FAMILIES.len());
                for (i, &(fid, fname)) in FONT_FAMILIES.iter().enumerate() {
                    let is_sel = i == sel_font;
                    font_entries.push(ListEntry {
                        id: ID_LIST_FONT + i as WidgetId,
                        title: String::from(fname),
                        subtitle: weight_descs[i].clone(),
                        badge: if is_sel { act_badge.clone() } else { String::new() },
                        icon: Some(IconId::Font),
                        selected: is_sel,
                        action: PageAction::Command(format!("font set {}", fid)),
                    });
                }
                push_option_list(&mut blocks, x, w, &mut y, font_entries);

                let cur_fsize = self.get("font_size");
                let labels = vec![
                    self.loc.tr("settings.system.font_size.small", "Small"),
                    self.loc.tr("settings.system.font_size.medium", "Medium"),
                    self.loc.tr("settings.system.font_size.large", "Large"),
                    self.loc.tr("settings.system.font_size.xlarge", "Extra Large"),
                ];
                let sel = if cur_fsize == "small" {
                    0
                } else if cur_fsize == "large" {
                    2
                } else if cur_fsize == "xlarge" {
                    3
                } else {
                    1
                };
                let actions = vec![
                    PageAction::Command(String::from("font size small")),
                    PageAction::Command(String::from("font size medium")),
                    PageAction::Command(String::from("font size large")),
                    PageAction::Command(String::from("font size xlarge")),
                ];
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_FSIZE,
                    self.loc.tr("settings.system.font_size", "Font Size:"),
                    self.loc.tr(
                        "settings.system.font_size_desc",
                        "Scale interface text from small to extra large",
                    ),
                    IconId::Font,
                    labels,
                    Some(sel),
                    actions,
                );

                let prev_lines = vec![
                    String::from("Artan Sans TrueType — The quick brown fox jumps over the lazy dog."),
                    String::from("Türkçe Karakterler: Çç Ğğ İı Öö Şş Üü  |  0123456789  ₺ € ° ✓"),
                    format!(
                        "{}: {} ({})",
                        self.loc.tr("settings.fonts.active_preview", "Active Style"),
                        cur_font,
                        cur_fsize
                    ),
                ];
                let prev_h = 38 + prev_lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, prev_h),
                    title: self.loc.tr("settings.fonts.preview", "Live Typography Preview"),
                    icon: IconId::Font,
                    lines: prev_lines,
                });
            }
            PAGE_USERS => {
                if self.sub_screen == SubScreen::UserDetail {
                    let user_opt = self.selected_user_record().cloned();
                    let admin_count = self
                        .users
                        .iter()
                        .filter(|u| u.role.eq_ignore_ascii_case("admin"))
                        .count();
                    if let Some(u) = user_opt {
                        let is_adm = u.role.eq_ignore_ascii_case("admin");
                        let role_lbl = if is_adm {
                            self.loc.tr("user.role.admin", "Administrator")
                        } else {
                            self.loc.tr("user.role.standard", "Standard User")
                        };
                        let pw_lbl = if u.has_password {
                            self.loc.tr("settings.users.pw_set", "Password protected")
                        } else {
                            self.loc.tr("settings.users.pw_none", "No password set")
                        };
                        let det_lines = vec![
                            format!(
                                "{}: {} (@{})",
                                self.loc.tr("settings.users.account", "Account"),
                                u.display_name,
                                u.username
                            ),
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.users.role_label", "Account Role"),
                                role_lbl
                            ),
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.users.home_dir", "Home Directory"),
                                u.home_dir
                            ),
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.users.password_state", "Password"),
                                pw_lbl
                            ),
                        ];
                        let det_h = 38 + det_lines.len() as i32 * 18 + 12;
                        blocks.push(Block::Info {
                            rect: Rect::new(x, y, w, det_h),
                            title: u.display_name.clone(),
                            icon: if is_adm { IconId::ShieldAdmin } else { IconId::User },
                            lines: det_lines,
                        });
                        y += det_h + BLOCK_GAP;

                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc.tr("settings.users.manage_sec", "Account Management"),
                            None,
                        );

                        push_button(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_USER_PASSWD,
                            self.loc.tr("settings.users.change_pw", "Change Password"),
                            self.loc.tr(
                                "settings.users.change_pw_desc",
                                "Set or update the login password for this account",
                            ),
                            IconId::Lock,
                            self.loc.tr("settings.users.change_pw_btn", "Change"),
                            ButtonVariant::Primary,
                            PageAction::UserChangePasswordPrompt(u.username.clone()),
                        );

                        push_segmented(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_USER_ROLE_SEG,
                            self.loc.tr("settings.users.role_label", "Account Role"),
                            self.loc.tr(
                                "settings.users.role_desc",
                                "Administrators can modify system settings, users and protected files",
                            ),
                            IconId::ShieldAdmin,
                            vec![
                                self.loc.tr("user.role.standard", "Standard User"),
                                self.loc.tr("user.role.admin", "Administrator"),
                            ],
                            Some(if is_adm { 1 } else { 0 }),
                            vec![
                                PageAction::UserSetRole(u.username.clone(), String::from("standard")),
                                PageAction::UserSetRole(u.username.clone(), String::from("admin")),
                            ],
                        );

                        if !u.is_active {
                            push_button(
                                &mut blocks,
                                x,
                                w,
                                &mut y,
                                ID_USER_SWITCH,
                                self.loc.tr("settings.system.switch_user", "Switch User"),
                                self.loc.tr(
                                    "settings.users.switch_to_desc",
                                    "Open the sign-in screen to switch to this account",
                                ),
                                IconId::UserSwitch,
                                self.loc.tr("settings.system.switch_user", "Switch User"),
                                ButtonVariant::Standard,
                                PageAction::Command(String::from("switchuser")),
                            );
                        }

                        let can_delete = !u.is_active && (!is_adm || admin_count > 1);
                        if can_delete {
                            push_button(
                                &mut blocks,
                                x,
                                w,
                                &mut y,
                                ID_USER_DELETE,
                                self.loc.tr("settings.users.delete_title", "Delete Account"),
                                self.loc.tr(
                                    "settings.users.delete_desc",
                                    "Remove this local user account from Artan OS",
                                ),
                                IconId::Trash,
                                self.loc.tr("settings.users.delete_btn", "Delete"),
                                ButtonVariant::Danger,
                                PageAction::UserDeleteConfirm(
                                    u.username.clone(),
                                    u.display_name.clone(),
                                ),
                            );
                        }
                    } else {
                        blocks.push(Block::Note {
                            rect: Rect::new(x, y, w, 40),
                            text: self
                                .loc
                                .tr("settings.users.not_found", "Selected user account not found."),
                        });
                    }
                } else {
                    let uname = self.get("user");
                    let dname = self.get("display_name");
                    let disp = if dname.is_empty() { uname } else { dname };
                    let urole = self.get("role");
                    let u_lbl = self.loc.tr_fmt(
                        "settings.system.user",
                        "Active User: {user} ({role})",
                        &[("user", uname), ("role", urole)],
                    );
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.users.section", "Active Session"),
                        Some(u_lbl),
                    );

                    let acct_lines = vec![
                        format!(
                            "{}: {} (@{})",
                            self.loc.tr("settings.users.account", "Account"),
                            disp,
                            uname
                        ),
                        format!(
                            "{}: {}",
                            self.loc.tr("settings.users.role_label", "Account Role"),
                            urole
                        ),
                        format!(
                            "{}: {}",
                            self.loc.tr("settings.users.home_dir", "Home Directory"),
                            self.active_user_home_dir()
                        ),
                        format!(
                            "{}: {}",
                            self.loc.tr("settings.users.session_state", "Session State"),
                            self.get("session")
                        ),
                    ];
                    let acct_h = 38 + acct_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, acct_h),
                        title: self.loc.tr("settings.users.profile", "User Profile"),
                        icon: IconId::User,
                        lines: acct_lines,
                    });
                    y += acct_h + BLOCK_GAP;

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.users.accounts_sec", "Local User Accounts"),
                        Some(self.loc.tr(
                            "settings.users.accounts_sub",
                            "Select an account to change password, role, or remove it",
                        )),
                    );

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_USER_ADD,
                        self.loc.tr("settings.users.add_title", "Add New User"),
                        self.loc.tr(
                            "settings.users.add_desc",
                            "Create a new local user account with its own home directory",
                        ),
                        IconId::User,
                        self.loc.tr("settings.users.add_btn", "Add User"),
                        ButtonVariant::Primary,
                        PageAction::UserAddPrompt,
                    );

                    let user_items: Vec<ListEntry> = self
                        .users
                        .iter()
                        .enumerate()
                        .map(|(i, u)| {
                            let is_adm = u.role.eq_ignore_ascii_case("admin");
                            let role_short = if is_adm {
                                self.loc.tr("user.role.admin", "Administrator")
                            } else {
                                self.loc.tr("user.role.standard", "Standard User")
                            };
                            let badge = if u.is_active {
                                format!(
                                    "{} · {}",
                                    role_short,
                                    self.loc.tr("settings.users.active_badge", "Active")
                                )
                            } else {
                                role_short
                            };
                            ListEntry {
                                id: ID_USER_ROW_BASE + i as WidgetId,
                                title: u.display_name.clone(),
                                subtitle: format!("@{} · {}", u.username, u.home_dir),
                                badge,
                                icon: Some(if is_adm {
                                    IconId::ShieldAdmin
                                } else {
                                    IconId::User
                                }),
                                selected: u.is_active,
                                action: PageAction::OpenUserDetail(u.username.clone()),
                            }
                        })
                        .collect();
                    if !user_items.is_empty() {
                        push_option_list(&mut blocks, x, w, &mut y, user_items);
                    }

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.users.signin_sec", "Sign-In & Session"),
                        None,
                    );

                    let boot = self.get("boot_login") == "true";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BOOT_LOGIN_TOG,
                        self.loc.tr(
                            "settings.system.boot_login",
                            "Require Sign-In Screen on Boot",
                        ),
                        self.loc.tr(
                            "settings.system.boot_login_desc",
                            "Ask for a user account and password when Artan OS starts",
                        ),
                        IconId::UserSwitch,
                        boot,
                        PageAction::Command(String::from(if boot {
                            "session bootlogin off"
                        } else {
                            "session bootlogin on"
                        })),
                    );
                    let rect = Rect::new(x, y, w, CHOICE_H);
                    let labels = vec![
                        self.loc.tr("settings.system.lock", "Lock"),
                        self.loc.tr("settings.system.switch_user", "Switch User"),
                        self.loc.tr("settings.system.sign_out", "Sign Out"),
                    ];
                    let selected = vec![false; 3];
                    let variants = vec![
                        ButtonVariant::Standard,
                        ButtonVariant::Operator,
                        ButtonVariant::Danger,
                    ];
                    let ids = [ID_LOCK_NOW, ID_SWITCH_USER, ID_SIGN_OUT];
                    let actions = vec![
                        PageAction::Command(String::from("lock")),
                        PageAction::Command(String::from("switchuser")),
                        PageAction::Command(String::from("logout")),
                    ];
                    let opts = choice_option_rects(
                        rect,
                        labels.len(),
                        &labels,
                        &selected,
                        &variants,
                        actions,
                        &ids,
                    );
                    push_choice(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.users.actions", "Session Actions"),
                        self.loc.tr(
                            "settings.system.session_desc",
                            "Lock the workstation, switch accounts or end the session",
                        ),
                        IconId::UserSwitch,
                        opts,
                    );
                }
            }
            PAGE_ADMIN => {
                let uac_confirm = self.get("uac_mode").eq_ignore_ascii_case("confirm");
                let admin_active = self.get("admin_active") == "true";
                let perm_cnt = self.get("perm_count");
                let perm_cnt_s = if perm_cnt.is_empty() { "0" } else { perm_cnt };

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr(
                        "settings.admin.uac_section",
                        "Administrator Permission Verification",
                    ),
                    Some(self.loc.tr(
                        "settings.admin.uac_sub",
                        "Applies to all administrator, Run as Admin, sudo and app permission dialogs",
                    )),
                );

                let uac_items = vec![
                    ListEntry {
                        id: ID_UAC_MODE_LIST,
                        title: self
                            .loc
                            .tr("settings.admin.mode_password", "Password Required"),
                        subtitle: self.loc.tr(
                            "settings.admin.mode_password_desc",
                            "Ask for the Administrator password before granting elevated permissions",
                        ),
                        badge: if !uac_confirm {
                            self.loc.tr("settings.admin.active_mode", "Active")
                        } else {
                            String::new()
                        },
                        icon: Some(IconId::Lock),
                        selected: !uac_confirm,
                        action: PageAction::Command(String::from("session uac password")),
                    },
                    ListEntry {
                        id: ID_UAC_MODE_LIST + 1,
                        title: self
                            .loc
                            .tr("settings.admin.mode_confirm", "Confirm Only"),
                        subtitle: self.loc.tr(
                            "settings.admin.mode_confirm_desc",
                            "Show a Security confirmation dialog (Cancel / Allow) without typing a password",
                        ),
                        badge: if uac_confirm {
                            self.loc.tr("settings.admin.active_mode", "Active")
                        } else {
                            String::new()
                        },
                        icon: Some(IconId::ShieldAdmin),
                        selected: uac_confirm,
                        action: PageAction::Command(String::from("session uac confirm")),
                    },
                ];
                push_option_list(&mut blocks, x, w, &mut y, uac_items);

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.admin.session_sec", "Session Privilege Status"),
                    None,
                );

                let mode_str = if uac_confirm {
                    self.loc.tr("settings.admin.mode_confirm", "Confirm Only")
                } else {
                    self.loc.tr("settings.admin.mode_password", "Password Required")
                };
                let priv_str = if admin_active {
                    self.loc
                        .tr("settings.admin.clearance_yes", "Administrator Clearance Active")
                } else {
                    self.loc
                        .tr("settings.admin.clearance_no", "Standard User (Elevation Required)")
                };
                let info_lines = vec![
                    format!(
                        "{}: {} ({})",
                        self.loc.tr("settings.users.account", "Account"),
                        self.get("user"),
                        self.get("role")
                    ),
                    format!(
                        "{}: {}",
                        self.loc.tr("settings.admin.clearance_lbl", "Privileges"),
                        priv_str
                    ),
                    format!(
                        "{}: {}",
                        self.loc.tr("settings.admin.mode_lbl", "Verification Mode"),
                        mode_str
                    ),
                    format!(
                        "{}: {}",
                        self.loc
                            .tr("settings.admin.perm_rules_lbl", "Saved App Permission Rules"),
                        perm_cnt_s
                    ),
                ];
                let info_h = 38 + info_lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, info_h),
                    title: self
                        .loc
                        .tr("settings.admin.status_card", "Privilege Summary"),
                    icon: IconId::ShieldAdmin,
                    lines: info_lines,
                });
                y += info_h + BLOCK_GAP;

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_ADMIN_TEST,
                    self.loc
                        .tr("settings.admin.test_title", "Test Administrator Dialog"),
                    self.loc.tr(
                        "settings.admin.test_desc",
                        "Preview the active administrator permission dialog right now",
                    ),
                    IconId::ShieldAdmin,
                    self.loc.tr("settings.admin.test_btn", "Test Prompt"),
                    ButtonVariant::Primary,
                    PageAction::AdminTestPrompt,
                );

                if admin_active {
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ADMIN_DROP,
                        self.loc
                            .tr("settings.admin.drop_title", "Drop Temporary Elevation"),
                        self.loc.tr(
                            "settings.admin.drop_desc",
                            "Return an elevated Standard session back to normal privileges",
                        ),
                        IconId::LogOut,
                        self.loc.tr("settings.admin.drop_btn", "Drop"),
                        ButtonVariant::Standard,
                        PageAction::Command(String::from("sudo drop")),
                    );
                } else {
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ADMIN_ELEVATE,
                        self.loc
                            .tr("settings.admin.elevate_title", "Elevate Current Session"),
                        self.loc.tr(
                            "settings.admin.elevate_desc",
                            "Request temporary Administrator privileges for this session",
                        ),
                        IconId::ShieldAdmin,
                        self.loc.tr("settings.admin.elevate_btn", "Elevate"),
                        ButtonVariant::Operator,
                        PageAction::Command(String::from("sudo")),
                    );
                }

                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc
                        .tr("settings.admin.perms_sec", "Application Permission Overrides"),
                    None,
                );

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_ADMIN_RESET_PERM,
                    self.loc
                        .tr("settings.admin.reset_perms", "Reset Saved App Permissions"),
                    self.loc.tr(
                        "settings.admin.reset_perms_desc",
                        "Clear all remembered Allow/Deny runtime permission decisions",
                    ),
                    IconId::Refresh,
                    self.loc.tr("settings.admin.reset_btn", "Reset"),
                    ButtonVariant::Danger,
                    PageAction::AdminResetPermsConfirm,
                );
            }
            PAGE_RECOVERY => {
                if self.sub_screen == SubScreen::TlsCertificates {
                    self.push_tls_certs_subpage(&mut blocks, x, w, &mut y);
                } else {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.recovery.section", "Kernel Recovery & Security"),
                    Some(self.loc.tr(
                        "settings.recovery.subtitle",
                        "Hardware isolation, TLS Root CAs, package verification, and recovery controls",
                    )),
                );
                let ca_count = {
                    let s = self.get("root_ca_count");
                    if s.is_empty() { "0" } else { s }
                };
                blocks.push(Block::SubNavRow {
                    rect: Rect::new(x, y, w, ROW_H),
                    id: ID_REC_TLS_SUB,
                    title: self.loc.tr("settings.tls.title", "TLS Certificates & Root CAs"),
                    desc: self.loc.tr(
                        "settings.tls.nav_desc",
                        "Manage TLS 1.3 X.509 verification and /System/Security/roots.ca",
                    ),
                    badge: format!("{} CAs", ca_count),
                    icon: IconId::Lock,
                    sub: SubScreen::TlsCertificates,
                });
                y += ROW_H + BLOCK_GAP;

                let sec_lines = if self.sec_lines.is_empty() {
                    vec![String::from("Ring 3 ASLR + W^X + 4 KiB Guard Pages + Ed25519 Package Verification")]
                } else {
                    compact_str(&self.sec_lines, 8)
                };
                let sec_h = 38 + sec_lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, sec_h),
                    title: self.loc.tr("settings.recovery.security_card", "Kernel Security & Sandbox"),
                    icon: IconId::ShieldAdmin,
                    lines: sec_lines,
                });
                y += sec_h + BLOCK_GAP;

                let rrect = Rect::new(x, y, w, CHOICE_H);
                let rlabels = vec![
                    self.loc.tr("settings.recovery.verify", "Verify Packages"),
                    self.loc.tr("settings.recovery.safe_once", "Next Boot: Safe"),
                    self.loc.tr("settings.recovery.normal", "Normal Boot"),
                    self.loc.tr("settings.recovery.reset_ui", "Reset UI"),
                ];
                let rsel = vec![false; 4];
                let rvars = vec![
                    ButtonVariant::Primary,
                    ButtonVariant::Operator,
                    ButtonVariant::Standard,
                    ButtonVariant::Subtle,
                ];
                let rids = [ID_REC_VERIFY, ID_REC_SAFE, ID_REC_NORMAL, ID_REC_RESET_UI];
                let racts = vec![
                    PageAction::Command(String::from("recovery verify")),
                    PageAction::Command(String::from("recovery safe-once")),
                    PageAction::Command(String::from("recovery normal")),
                    PageAction::Command(String::from("recovery reset-ui")),
                ];
                let ropts = choice_option_rects(rrect, 4, &rlabels, &rsel, &rvars, racts, &rids);
                push_choice(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.recovery.tools", "Maintenance & Boot Options"),
                    self.loc.tr(
                        "settings.recovery.tools_desc",
                        "Verify system packages, schedule Safe Mode, or reset UI defaults",
                    ),
                    IconId::ShieldAdmin,
                    ropts,
                );

                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_RECOVERY_OPEN,
                    self.loc.tr("settings.system.recovery", "Kernel Recovery Tools"),
                    self.loc.tr(
                        "settings.system.recovery_desc",
                        "Enter the kernel recovery environment for diagnostics and repair",
                    ),
                    IconId::ShieldAdmin,
                    self.loc.tr("settings.recovery.enter", "Enter Recovery"),
                    ButtonVariant::Danger,
                    PageAction::Command(String::from("recovery enter")),
                );
                }
            }
            PAGE_ABOUT => {
                if self.sub_screen == SubScreen::HardwareSpecs {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.hw_cpu_mem", "Processor & Memory"),
                        Some(self.loc.tr(
                            "settings.about.hw_sub_desc",
                            "Live hardware inventory reported by Artan Kernel & .artdrv drivers",
                        )),
                    );
                    let mut cpu_lines = self.hw_tabs.first().cloned().unwrap_or_default();
                    if let Some(ref snap) = self.sys_snap {
                        let total_mib = snap.total_ram_kib / 1024;
                        let used_mib = snap.used_ram_kib / 1024;
                        let free_mib = snap.total_ram_kib.saturating_sub(snap.used_ram_kib) / 1024;
                        cpu_lines.push(format!(
                            "{}: {} MiB / {} MiB ({} MiB free)  |  Heap: {} KiB",
                            self.loc.tr("settings.about.memory", "Memory (RAM)"),
                            used_mib,
                            total_mib,
                            free_mib,
                            snap.heap_used_kib
                        ));
                        cpu_lines.push(format!(
                            "{}: {} CPU cores  |  {} tasks  |  {} syscalls",
                            self.loc.tr("settings.about.runtime", "Runtime"),
                            snap.cpu_cores,
                            snap.active_tasks,
                            snap.syscall_count
                        ));
                    }
                    if cpu_lines.is_empty() {
                        cpu_lines.push(String::from("x86_64 SMP Processor"));
                    }
                    let cpu_h = 38 + cpu_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, cpu_h),
                        title: self.loc.tr("settings.about.hw_cpu_card", "CPU, SMP & Physical Memory"),
                        icon: IconId::Cpu,
                        lines: cpu_lines,
                    });
                    y += cpu_h + BLOCK_GAP;

                    let mut disp_lines = vec![format!(
                        "{}: {} ({} native)",
                        self.loc.tr("settings.about.display", "Display"),
                        self.disp_mon1_res,
                        self.disp_native
                    )];
                    if let Some(t) = self.hw_tabs.get(2) {
                        for l in t {
                            disp_lines.push(l.clone());
                        }
                    }
                    let disp_h = 38 + disp_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, disp_h),
                        title: self.loc.tr("settings.about.hw_gpu_card", "Display, GPU & Input"),
                        icon: IconId::Gpu,
                        lines: disp_lines,
                    });
                    y += disp_h + BLOCK_GAP;

                    let mut net_aud_lines = self.hw_tabs.get(1).cloned().unwrap_or_default();
                    if net_aud_lines.is_empty() {
                        net_aud_lines.push(self.audio_info.clone());
                    }
                    let na_h = 38 + net_aud_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, na_h),
                        title: self.loc.tr("settings.about.hw_io_card", "Network, Bluetooth & Audio"),
                        icon: IconId::Network,
                        lines: net_aud_lines,
                    });
                    y += na_h + BLOCK_GAP;

                    let mut bus_lines = self.hw_tabs.get(3).cloned().unwrap_or_default();
                    for m in self.mount_lines.iter().take(6) {
                        bus_lines.push(m.clone());
                    }
                    if bus_lines.is_empty() {
                        bus_lines.push(String::from("No PCI/storage inventory reported"));
                    }
                    let bus_h = 38 + bus_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, bus_h),
                        title: self.loc.tr("settings.about.hw_bus_card", "Storage, Mounts, USB & PCI Bus"),
                        icon: IconId::Disk,
                        lines: bus_lines,
                    });
                    y += bus_h + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.about.refresh_hw", "Refresh Hardware Specifications"),
                        self.loc.tr(
                            "settings.about.refresh_hw_desc",
                            "Re-query processor, display, storage, and PCI telemetry",
                        ),
                        IconId::Reboot,
                        self.loc.tr("common.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    blocks.push(Block::AboutHero {
                        rect: Rect::new(x, y, w, 92),
                    });
                    y += 92 + BLOCK_GAP;

                    let mut os_lines = Vec::new();
                    os_lines.push(format!(
                        "{}: Artan OS {}",
                        self.loc.tr("settings.about.os_name", "Operating System"),
                        libartan::ARTAN_OS_VERSION
                    ));
                    os_lines.push(format!(
                        "{}: Artan Kernel {} (x86_64 UEFI #![no_std])",
                        self.loc.tr("settings.about.kernel", "Kernel"),
                        libartan::ARTAN_KERNEL_VERSION
                    ));
                    let user = {
                        let u = self.get("user");
                        if u.is_empty() { "artan" } else { u }
                    };
                    let loc_code = {
                        let l = self.get("lang");
                        if l.is_empty() { "en-US" } else { l }
                    };
                    let up_sec = self.sys_snap.as_ref().map(|s| s.uptime_ms / 1000).unwrap_or(0);
                    os_lines.push(format!(
                        "{}: {}   |   {}: {}   |   {}: {}m {}s",
                        self.loc.tr("settings.about.user", "User"),
                        user,
                        self.loc.tr("settings.about.locale", "Locale"),
                        loc_code,
                        self.loc.tr("settings.about.uptime", "Uptime"),
                        up_sec / 60,
                        up_sec % 60
                    ));
                    let os_h = 38 + os_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, os_h),
                        title: self.loc.tr("settings.about.os_section", "Operating System"),
                        icon: IconId::ArtanLogo,
                        lines: os_lines,
                    });
                    y += os_h + BLOCK_GAP;

                    // Sub-screen navigation row to dedicated Hardware Specifications screen
                    let hw_badge = if let Some(ref snap) = self.sys_snap {
                        format!("{} Cores · {} MiB", snap.cpu_cores, snap.total_ram_kib / 1024)
                    } else {
                        self.loc.tr("settings.about.view_details", "Details")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_ABOUT_HW_SUB,
                        title: self.loc.tr("settings.about.hw_section", "Hardware Specifications"),
                        desc: self.loc.tr(
                            "settings.about.hw_nav_desc",
                            "View processor, memory, graphics, storage, and PCI bus details",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::HardwareSpecs,
                    });
                    y += ROW_H + BLOCK_GAP + 4;

                    // Developer and Legal Credits section (Country: Türkiye + Generate System Report)
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.dev_section", "Developer and Legal Credits"),
                        None,
                    );
                    let dev_h = 112;
                    let dev_rect = Rect::new(x, y, w, dev_h);
                    let rep_w = 186;
                    let btn_rect = Rect::new(
                        dev_rect.right() - 16 - rep_w,
                        dev_rect.y + (dev_h - 36) / 2,
                        rep_w,
                        36,
                    );
                    blocks.push(Block::DeveloperCredits {
                        rect: dev_rect,
                        btn_rect,
                    });
                    y += dev_h + BLOCK_GAP + 4;

                    // Artificial Intelligence development notice section
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.about.ai_section", "Artificial Intelligence"),
                        None,
                    );
                    let ai_h = 74;
                    blocks.push(Block::AiNotice {
                        rect: Rect::new(x, y, w, ai_h),
                    });
                }
            }
            PAGE_APPS => {
                if self.sub_screen == SubScreen::AppDetail {
                    if let Some(app) = self.selected_app().cloned() {
                        let hero_h = 96;
                        blocks.push(Block::AppHero {
                            rect: Rect::new(x, y, w, hero_h),
                            icon: icon_for_app_id(&app.id),
                            name: app.name.clone(),
                            app_id: app.id.clone(),
                            version: app.version.clone(),
                            running_pid: app.running_pid,
                            is_critical: app.is_critical,
                            signature: app.signature.clone(),
                        });
                        y += hero_h + BLOCK_GAP + 4;

                        push_section(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            self.loc.tr("settings.apps.actions_section", "Application Controls"),
                            Some(self.loc.tr(
                                "settings.apps.actions_sub",
                                "Launch, stop active process, or manage local data and cache",
                            )),
                        );

                        // 1. Open Application
                        blocks.push(Block::Button {
                            rect: Rect::new(x, y, w, ROW_H),
                            action_rect: Rect::new(x + w - BUTTON_W - 14, y + (ROW_H - 36) / 2, BUTTON_W, 36),
                            id: ID_APP_OPEN,
                            title: self.loc.tr("settings.apps.open", "Open Application"),
                            desc: app.path.clone(),
                            icon: IconId::ExternalOpen,
                            label: self.loc.tr("launcher.ctx.open", "Open"),
                            variant: ButtonVariant::Primary,
                            action: PageAction::AppOpen(app.path.clone()),
                        });
                        y += ROW_H + BLOCK_GAP;

                        // 2. Force Stop (process stop)
                        let stop_desc = if app.running_pid > 0 {
                            self.loc.tr_fmt(
                                "settings.apps.running_pid",
                                "Currently running (PID {pid})",
                                &[("pid", &format!("{}", app.running_pid))],
                            )
                        } else {
                            self.loc.tr("settings.apps.stopped", "Not currently running")
                        };
                        blocks.push(Block::Button {
                            rect: Rect::new(x, y, w, ROW_H),
                            action_rect: Rect::new(x + w - BUTTON_W - 14, y + (ROW_H - 36) / 2, BUTTON_W, 36),
                            id: ID_APP_STOP,
                            title: self.loc.tr("settings.apps.force_stop", "Force Stop"),
                            desc: stop_desc,
                            icon: IconId::Close,
                            label: self.loc.tr("settings.apps.stop_btn", "Stop"),
                            variant: if app.running_pid > 0 {
                                ButtonVariant::Danger
                            } else {
                                ButtonVariant::Standard
                            },
                            action: PageAction::AppForceStop(app.id.clone()),
                        });
                        y += ROW_H + BLOCK_GAP;

                        // 3. Clear Data
                        let data_str = format_bytes_human(self.selected_app_data_bytes);
                        blocks.push(Block::Button {
                            rect: Rect::new(x, y, w, ROW_H),
                            action_rect: Rect::new(x + w - BUTTON_W - 14, y + (ROW_H - 36) / 2, BUTTON_W, 36),
                            id: ID_APP_CLEAR_DATA,
                            title: self.loc.tr("settings.apps.clear_data", "Clear Data"),
                            desc: self.loc.tr_fmt(
                                "settings.apps.clear_data_desc",
                                "Erase saved settings & app data (/Data/Apps/{id} · {size})",
                                &[("id", &app.id), ("size", &data_str)],
                            ),
                            icon: IconId::Trash,
                            label: self.loc.tr("settings.apps.clear_btn", "Clear"),
                            variant: ButtonVariant::Standard,
                            action: PageAction::AppClearDataConfirm(app.id.clone(), app.name.clone()),
                        });
                        y += ROW_H + BLOCK_GAP;

                        // 4. Clear Cache
                        let cache_str = format_bytes_human(self.selected_app_cache_bytes);
                        blocks.push(Block::Button {
                            rect: Rect::new(x, y, w, ROW_H),
                            action_rect: Rect::new(x + w - BUTTON_W - 14, y + (ROW_H - 36) / 2, BUTTON_W, 36),
                            id: ID_APP_CLEAR_CACHE,
                            title: self.loc.tr("settings.apps.clear_cache", "Clear Cache"),
                            desc: self.loc.tr_fmt(
                                "settings.apps.clear_cache_desc",
                                "Remove temporary cache & diagnostic logs ({size})",
                                &[("size", &cache_str)],
                            ),
                            icon: IconId::Refresh,
                            label: self.loc.tr("settings.apps.clear_btn", "Clear"),
                            variant: ButtonVariant::Standard,
                            action: PageAction::AppClearCache(app.id.clone()),
                        });
                        y += ROW_H + BLOCK_GAP;

                        // 4b. Per-App Notification Permission Toggle
                        let notif_allowed = self.is_app_notif_allowed(&app.id);
                        push_toggle(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_APP_NOTIF_TOG,
                            self.loc.tr("settings.apps.allow_notif", "Allow Notifications"),
                            if notif_allowed {
                                self.loc.tr(
                                    "settings.apps.allow_notif_desc",
                                    "Allow this application to display banners and Notification Center alerts",
                                )
                            } else {
                                self.loc.tr(
                                    "settings.notif.app_blocked",
                                    "Notifications blocked — suppressed by system",
                                )
                            },
                            IconId::Bell,
                            notif_allowed,
                            PageAction::ToggleAppNotif(app.id.clone(), !notif_allowed),
                        );

                        // 5. Uninstall (non-critical apps only)
                        if !app.is_critical {
                            blocks.push(Block::Button {
                                rect: Rect::new(x, y, w, ROW_H),
                                action_rect: Rect::new(x + w - BUTTON_W - 14, y + (ROW_H - 36) / 2, BUTTON_W, 36),
                                id: ID_APP_UNINSTALL,
                                title: self.loc.tr("launcher.ctx.uninstall", "Uninstall Application"),
                                desc: self.loc.tr(
                                    "settings.apps.uninstall_desc",
                                    "Remove this application package and its desktop shortcut",
                                ),
                                icon: IconId::Trash,
                                label: self.loc.tr("settings.apps.uninstall_btn", "Uninstall"),
                                variant: ButtonVariant::Danger,
                                action: PageAction::AppUninstallConfirm(
                                    app.id.clone(),
                                    app.name.clone(),
                                ),
                            });
                            y += ROW_H + BLOCK_GAP;
                        } else {
                            blocks.push(Block::Note {
                                rect: Rect::new(x, y, w, 38),
                                text: self.loc.tr(
                                    "settings.apps.protected_note",
                                    "Core system application — protected from uninstallation.",
                                ),
                            });
                            y += 38 + BLOCK_GAP;
                        }

                        // 6. Metadata & Storage Breakdown Card
                        let perm_disp = if app.permissions.is_empty() {
                            String::from("sandbox")
                        } else {
                            app.permissions.clone()
                        };
                        let info_lines = vec![
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.apps.info_path", "Package Path"),
                                app.path
                            ),
                            format!(
                                "{}: {}  ·  {}: {}  ·  {}: {}",
                                self.loc.tr("settings.apps.info_pkg_size", "Package Size"),
                                format_bytes_human(app.file_size),
                                self.loc.tr("settings.apps.info_data_size", "Data"),
                                data_str,
                                self.loc.tr("settings.apps.info_cache_size", "Cache"),
                                cache_str
                            ),
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.apps.info_perms", "Permissions"),
                                perm_disp
                            ),
                            format!(
                                "{}: {}",
                                self.loc.tr("settings.apps.info_desc", "Description"),
                                app.description
                            ),
                        ];
                        let info_h = 46 + (info_lines.len() as i32) * 20;
                        blocks.push(Block::Info {
                            rect: Rect::new(x, y, w, info_h),
                            title: self.loc.tr("settings.apps.details_card", "Package & Storage Info"),
                            icon: IconId::Info,
                            lines: info_lines,
                        });
                    } else {
                        blocks.push(Block::Note {
                            rect: Rect::new(x, y, w, 40),
                            text: self.loc.tr("settings.apps.not_found", "Application not found."),
                        });
                    }
                } else {
                    // Main Applications List page
                    let bar_h = 42;
                    let ref_w = 112;
                    blocks.push(Block::AppSearchBar {
                        rect: Rect::new(x, y, w, bar_h),
                        input_rect: Rect::new(x, y + 3, (w - ref_w - 10).max(160), 36),
                        refresh_rect: Rect::new(x + w - ref_w, y + 3, ref_w, 36),
                    });
                    y += bar_h + BLOCK_GAP + 2;

                    let q = self.app_search.text.trim().to_ascii_lowercase();
                    let filtered: Vec<AppRecord> = self
                        .apps
                        .iter()
                        .filter(|a| {
                            q.is_empty()
                                || a.name.to_ascii_lowercase().contains(&q)
                                || a.id.to_ascii_lowercase().contains(&q)
                                || a.category.to_ascii_lowercase().contains(&q)
                                || a.description.to_ascii_lowercase().contains(&q)
                        })
                        .cloned()
                        .collect();

                    let count_lbl = self.loc.tr_fmt(
                        "settings.apps.count",
                        "{count} installed application(s)",
                        &[("count", &format!("{}", filtered.len()))],
                    );
                    push_section(&mut blocks, x, w, &mut y, count_lbl, None);

                    if filtered.is_empty() {
                        blocks.push(Block::Note {
                            rect: Rect::new(x, y, w, 42),
                            text: self.loc.tr(
                                "settings.apps.no_match",
                                "No installed applications match your search.",
                            ),
                        });
                    } else {
                        for (idx, app) in filtered.iter().enumerate() {
                            let badge = if app.running_pid > 0 {
                                format!("PID {}", app.running_pid)
                            } else {
                                format_bytes_human(app.file_size)
                            };
                            let sub = format!("v{} · {} · {}", app.version, app.category, app.id);
                            blocks.push(Block::AppRow {
                                rect: Rect::new(x, y, w, ROW_H),
                                id: ID_APP_ROW_BASE + (idx as WidgetId),
                                icon: icon_for_app_id(&app.id),
                                name: app.name.clone(),
                                subtitle: sub,
                                badge,
                                running: app.running_pid > 0,
                                is_critical: app.is_critical,
                                app_id: app.id.clone(),
                            });
                            y += ROW_H + BLOCK_GAP;
                        }
                    }
                }
            }
            _ => {}
        }

        let query = self.query_lower();
        if !query.is_empty() {
            blocks.retain(|b| block_matches(b, &query));
            if blocks.is_empty() {
                blocks.push(Block::Note {
                    rect: Rect::new(x, viewport.y, w, 40),
                    text: self.loc.tr(
                        "settings.home.no_results",
                        "No settings match your search",
                    ),
                });
            }
        }

        let mut max_bottom = viewport.y;
        for b in &blocks {
            let r = block_rect(b);
            if b_is_in_layout(&r) {
                max_bottom = max_bottom.max(r.bottom());
            }
        }
        let total_h = (max_bottom - viewport.y + offset + 12).max(1);
        (blocks, total_h)
    }

    pub(crate) fn interact_page(&mut self, win: &ArtanWindow, ev: PointerEvent) -> bool {
        if self.sub_screen != SubScreen::None {
            let content = self.page_content_rect();
            let toggle_lbl = if self.sub_hide_sidebar {
                self.loc.tr("settings.subpage.show_sidebar", "Show Sidebar")
            } else {
                self.loc.tr("settings.subpage.hide_sidebar", "Hide Sidebar")
            };
            let sp = SubPage::new(ID_SUB_BACK, "")
                .hide_sidebar(self.sub_hide_sidebar)
                .sidebar_toggle(ID_SUB_TOGGLE_SIDEBAR, &toggle_lbl);
            match sp.interact(&mut self.ui, content, ev) {
                SubPageAction::Back => {
                    self.leave_sub_screen();
                    return true;
                }
                SubPageAction::ToggleSidebar => {
                    self.sub_hide_sidebar = !self.sub_hide_sidebar;
                    return true;
                }
                SubPageAction::None => {}
            }
        }
        let page = self.page;
        let vp = self.page_viewport_rect();
        let (_, total_h) = self.build_page_blocks(page, vp, 0);
        self.page_scroll.set_bounds(total_h, vp.h);
        let (blocks, _) = self.build_page_blocks(page, vp, self.page_scroll.offset);

        let mut clicked: Option<PageAction> = None;
        let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H - 26);

        // Handle any open SelectBox dropdown popup FIRST so it captures pointer input above all blocks.
        if self.res_select.open {
            for block in &blocks {
                if let Block::ResSelect { select_rect, .. } = block {
                    let (consumed, picked) =
                        self.res_select
                            .interact(*select_rect, self.disp_modes.len(), bounds, ev);
                    if let Some(idx) = picked {
                        if let Some(mode) = self.disp_modes.get(idx).cloned() {
                            self.execute_action(win, PageAction::Command(format!("display mode {}", mode)));
                            return true;
                        }
                    }
                    if consumed {
                        return true;
                    }
                }
            }
        }
        if self.tz_select.open {
            for block in &blocks {
                if let Block::SelectRow { select_rect, .. } = block {
                    let (consumed, picked) =
                        self.tz_select
                            .interact(*select_rect, TZ_CHOICES.len(), bounds, ev);
                    if let Some(idx) = picked {
                        if let Some(&(off, _)) = TZ_CHOICES.get(idx) {
                            self.execute_action(win, PageAction::Command(format!("tz {}", off)));
                            return true;
                        }
                    }
                    if consumed {
                        return true;
                    }
                }
            }
        }
        if self.drive_select.open {
            let vcount = self.storage_volumes.len().max(1);
            for block in &blocks {
                if let Block::StorageDriveSelect { select_rect, .. } = block {
                    let (consumed, picked) =
                        self.drive_select
                            .interact(*select_rect, vcount, bounds, ev);
                    if let Some(idx) = picked {
                        self.drive_select.selected = idx.min(vcount.saturating_sub(1));
                        self.start_storage_scan();
                        return true;
                    }
                    if consumed {
                        return true;
                    }
                }
            }
        }

        for block in &blocks {
            match block {
                Block::ResSelect {
                    select_rect,
                    detect_rect,
                    ..
                } => {
                    let d_vis = intersect_rect(*detect_rect, vp);
                    if d_vis.w > 0 && d_vis.h > 12 && self.ui.interact(ID_RES_DETECT, d_vis, ev) {
                        clicked = Some(PageAction::Command(String::from("display auto")));
                    }
                    let s_vis = intersect_rect(*select_rect, vp);
                    if s_vis.w > 0 && s_vis.h > 12 {
                        let (dirty, picked) =
                            self.res_select
                                .interact(*select_rect, self.disp_modes.len(), bounds, ev);
                        if let Some(idx) = picked {
                            if let Some(mode) = self.disp_modes.get(idx).cloned() {
                                clicked = Some(PageAction::Command(format!("display mode {}", mode)));
                            }
                        } else if dirty {
                            return true;
                        }
                    }
                }
                Block::SelectRow { select_rect, .. } => {
                    let s_vis = intersect_rect(*select_rect, vp);
                    if s_vis.w > 0 && s_vis.h > 12 {
                        let (dirty, picked) = self.tz_select.interact(
                            *select_rect,
                            TZ_CHOICES.len(),
                            bounds,
                            ev,
                        );
                        if let Some(idx) = picked {
                            if let Some(&(off, _)) = TZ_CHOICES.get(idx) {
                                clicked = Some(PageAction::Command(format!("tz {}", off)));
                            }
                        } else if dirty {
                            return true;
                        }
                    }
                }
                Block::StorageDriveSelect {
                    select_rect,
                    rescan_rect,
                    ..
                } => {
                    let r_vis = intersect_rect(*rescan_rect, vp);
                    if r_vis.w > 0 && r_vis.h > 12 && self.ui.interact(ID_STOR_RESCAN, r_vis, ev) {
                        clicked = Some(PageAction::RescanStorage);
                    }
                    let s_vis = intersect_rect(*select_rect, vp);
                    if s_vis.w > 0 && s_vis.h > 12 {
                        let vcount = self.storage_volumes.len().max(1);
                        let (dirty, picked) =
                            self.drive_select
                                .interact(*select_rect, vcount, bounds, ev);
                        if let Some(idx) = picked {
                            self.drive_select.selected = idx.min(vcount.saturating_sub(1));
                            self.start_storage_scan();
                            return true;
                        } else if dirty {
                            return true;
                        }
                    }
                }
                Block::StorageCategoryRow {
                    rect, id, action, ..
                } => {
                    let vis = intersect_rect(*rect, vp);
                    if vis.w > 0 && vis.h > 12 && self.ui.interact(*id, vis, ev) {
                        clicked = Some(action.clone());
                    }
                }
                Block::OptionList { rect, items } => {
                    let ids: Vec<WidgetId> = items.iter().map(|it| it.id).collect();
                    if let Some(idx) = interact_option_list(&mut self.ui, *rect, vp, &ids, ev) {
                        if let Some(ent) = items.get(idx) {
                            clicked = Some(ent.action.clone());
                        }
                    }
                }
                Block::MonitorArrange { rect } => {
                    let (mx, my) = ev.coords();
                    let (r1, r2) = self.monitor_tile_rects(*rect);
                    match ev {
                        PointerEvent::Down { button: 1, .. } => {
                            if self.disp_second && self.disp_layout == 1 {
                                if r2.contains(mx, my) {
                                    self.mon_drag_idx = Some(2);
                                    self.mon_drag_start_x = mx;
                                    self.mon_drag_dx = 0;
                                    return true;
                                } else if r1.contains(mx, my) {
                                    self.mon_drag_idx = Some(1);
                                    self.mon_drag_start_x = mx;
                                    self.mon_drag_dx = 0;
                                    return true;
                                }
                            }
                        }
                        PointerEvent::Move { .. } => {
                            if self.mon_drag_idx.is_some() {
                                self.mon_drag_dx = (mx - self.mon_drag_start_x).clamp(-180, 180);
                                return true;
                            }
                        }
                        PointerEvent::Up { .. } => {
                            if let Some(dragged) = self.mon_drag_idx.take() {
                                let dx = self.mon_drag_dx;
                                self.mon_drag_dx = 0;
                                let swapped = if dragged == 2 {
                                    if self.disp_second_left {
                                        dx > 40
                                    } else {
                                        dx < -40
                                    }
                                } else if self.disp_second_left {
                                    dx < -40
                                } else {
                                    dx > 40
                                };
                                if swapped {
                                    let next_left = !self.disp_second_left;
                                    self.disp_second_left = next_left;
                                    clicked = Some(PageAction::Command(format!(
                                        "display arrange {}",
                                        if next_left { "left" } else { "right" }
                                    )));
                                } else {
                                    return true;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Block::SubNavRow { rect, id, sub, .. } => {
                    let vis = intersect_rect(*rect, vp);
                    if vis.w > 0 && vis.h > 20 && self.ui.interact(*id, vis, ev) {
                        clicked = Some(PageAction::OpenSubScreen(*sub));
                    }
                }
                Block::DeveloperCredits { btn_rect, .. } => {
                    let vis = intersect_rect(*btn_rect, vp);
                    if vis.w > 0 && vis.h > 12 && self.ui.interact(ID_ABOUT_GEN_REPORT, vis, ev) {
                        clicked = Some(PageAction::GenerateSystemReport);
                    }
                }
                Block::QuickSettingsConfig {
                    row1_rect,
                    seg_rect,
                    fullscreen,
                    ..
                } => {
                    let r1_vis = intersect_rect(*row1_rect, vp);
                    if r1_vis.w > 0 && r1_vis.h > 20 && self.ui.interact(ID_QS_FULLSCREEN_TOG, r1_vis, ev) {
                        clicked = Some(PageAction::Command(String::from(if *fullscreen {
                            "quick fullscreen off"
                        } else {
                            "quick fullscreen on"
                        })));
                    }
                    let seg_vis = intersect_rect(*seg_rect, vp);
                    if seg_vis.w > 0 && seg_vis.h > 12 {
                        let seg = SegmentedControl::new(ID_SEG_QS_COLS, 3);
                        if let Some(idx) = seg.interact(&mut self.ui, *seg_rect, ev) {
                            clicked = Some(PageAction::Command(format!("quick cols {}", idx + 1)));
                        }
                    }
                }
                Block::Toggle {
                    rect, id, action, ..
                } => {
                    let vis = intersect_rect(*rect, vp);
                    if vis.w > 0 && vis.h > 20 && self.ui.interact(*id, vis, ev) {
                        clicked = Some(action.clone());
                    }
                }
                Block::Button {
                    action_rect,
                    id,
                    action,
                    ..
                } => {
                    let vis = intersect_rect(*action_rect, vp);
                    if vis.w > 0 && vis.h > 12 && self.ui.interact(*id, vis, ev) {
                        clicked = Some(action.clone());
                    }
                }
                Block::Choice { options, .. } => {
                    for opt in options {
                        let vis = intersect_rect(opt.rect, vp);
                        if vis.w > 0 && vis.h > 12 && self.ui.interact(opt.id, vis, ev) {
                            clicked = Some(opt.action.clone());
                        }
                    }
                }
                Block::Segmented {
                    seg_rect,
                    id_base,
                    labels,
                    actions,
                    ..
                } => {
                    let vis = intersect_rect(*seg_rect, vp);
                    if vis.w > 0 && vis.h > 12 {
                        let seg = SegmentedControl::new(*id_base, labels.len());
                        if let Some(i) = seg.interact(&mut self.ui, *seg_rect, ev) {
                            if let Some(act) = actions.get(i) {
                                clicked = Some(act.clone());
                            }
                        }
                    }
                }
                Block::Slider {
                    slider_rect,
                    id,
                    value,
                    min,
                    max,
                    suffix,
                    cmd_prefix,
                    ..
                } => {
                    let vis = intersect_rect(*slider_rect, vp);
                    let cur_v = if self.active_slider_id == Some(*id) {
                        self.active_slider_val
                    } else {
                        *value
                    };
                    if vis.w > 0 && vis.h > 12 {
                        let sl = Slider::new(*id, *slider_rect, cur_v, *min, *max).suffix(suffix);
                        if let Some(next) = sl.interact(&mut self.ui, ev) {
                            let is_up = matches!(ev, PointerEvent::Up { .. });
                            let now = uptime_ms();
                            self.active_slider_id = if is_up { None } else { Some(*id) };
                            self.active_slider_val = next;
                            if is_up || now.saturating_sub(self.slider_last_apply_ms) >= 75 {
                                self.slider_last_apply_ms = now;
                                clicked = Some(PageAction::Command(format!("{} {}", cmd_prefix, next)));
                            }
                            if clicked.is_none() {
                                return true;
                            }
                        }
                    }
                }
                Block::WallpaperGrid { rect } => {
                    let inner = rect.inset(8, 8);
                    let (dirty, action) = self.wallpaper_grid.interact(inner, ev);
                    match action {
                        GridAction::Selected(idx) | GridAction::Activated(idx) => {
                            if let Some(p) = self.wallpaper_paths.get(idx).cloned() {
                                let cmd = if p.is_empty() {
                                    String::from("wallpaper default")
                                } else {
                                    format!("wallpaper {}", p)
                                };
                                self.wallpaper_grid.selected = Some(idx);
                                clicked = Some(PageAction::Command(cmd));
                            }
                        }
                        _ => {
                            if dirty {
                                return true;
                            }
                        }
                    }
                }
                Block::ColorPickerBox { rect, reset_rect } => {
                    let r_vis = intersect_rect(*reset_rect, vp);
                    if r_vis.w > 0 && r_vis.h > 12 && self.ui.interact(ID_ACCENT_RESET, r_vis, ev) {
                        clicked = Some(PageAction::Command(String::from("theme accent default")));
                    } else if vp.contains(ev.coords().0, ev.coords().1) || matches!(ev, PointerEvent::Up { .. }) {
                        if let Some(rgb) = self.accent_picker.interact(*rect, ID_ACCENT_PICKER, ev) {
                            let is_up = matches!(ev, PointerEvent::Up { .. });
                            let now = uptime_ms();
                            if is_up || now.saturating_sub(self.accent_last_apply_ms) >= 85 {
                                self.accent_last_apply_ms = now;
                                clicked = Some(PageAction::Command(format!("theme accent #{:06X}", rgb)));
                            } else {
                                return true;
                            }
                        }
                    }
                }
                Block::AppSearchBar {
                    input_rect,
                    refresh_rect,
                    ..
                } => {
                    let r_vis = intersect_rect(*refresh_rect, vp);
                    if r_vis.w > 0 && r_vis.h > 12 && self.ui.interact(ID_APPS_REFRESH, r_vis, ev) {
                        clicked = Some(PageAction::RefreshApps);
                    }
                    let i_vis = intersect_rect(*input_rect, vp);
                    if i_vis.w > 0 && i_vis.h > 12 {
                        let prev_len = self.app_search.text.len();
                        let (dirty, _inside) = self.app_search.interact(*input_rect, ev);
                        if dirty {
                            if self.app_search.text.len() != prev_len {
                                self.page_scroll.offset = 0;
                            }
                            if self.app_search.focused {
                                self.search.focused = false;
                            }
                            return true;
                        }
                    }
                }
                Block::AppRow { rect, id, app_id, .. } => {
                    let vis = intersect_rect(*rect, vp);
                    if vis.w > 0 && vis.h > 16 && self.ui.interact(*id, vis, ev) {
                        clicked = Some(PageAction::OpenAppDetail(app_id.clone()));
                    }
                }
                _ => {}
            }
        }

        if let Some(action) = clicked {
            self.execute_action(win, action);
            return true;
        }

        let track = Rect::new(vp.right() - 6, vp.y, 6, vp.h);
        self.page_scroll.interact_scrollbar(track, ev)
    }

    pub(crate) fn execute_action(&mut self, win: &ArtanWindow, action: PageAction) {
        match action {
            PageAction::Command(cmd) => {
                self.apply(&cmd);
                self.handle_action_done();
            }
            PageAction::AudioChime => {
                let _ = audio_play_tone(587, 140);
                let _ = audio_play_tone(880, 180);
                self.status = self.loc.tr(
                    "settings.audio.chime_status",
                    "Played hardware DMA audio test chime",
                );
            }
            PageAction::AudioTone(hz, ms) => {
                let _ = audio_play_tone(hz, ms);
                self.status = format!("Played {} Hz hardware audio test tone ({} ms)", hz, ms);
            }
            PageAction::BrowseWallpaper => {
                let title = self
                    .loc
                    .tr("settings.appearance.wp_dialog_title", "Choose Custom Wallpaper");
                let start_dir = "/System/ui/Wallpapers";
                if !win.openFileDialog(TAG_WP_OPEN, &title, start_dir) {
                    self.status = self.loc.tr(
                        "settings.appearance.wp_dialog_err",
                        "Unable to open system file dialog",
                    );
                }
            }
            PageAction::EmptyTrash => {
                let trash_dir = format!("{}/.Trash", self.active_user_home_dir());
                let mut removed = 0usize;
                for ent in list_dir_entries(&trash_dir) {
                    let full = format!("{}/{}", trash_dir, ent.name);
                    if remove(&full) && !ent.name.ends_with(".trashinfo") {
                        removed += 1;
                    }
                }
                let _ = sync();
                self.refresh_hw_status();
                if self.page == PAGE_STORAGE {
                    self.start_storage_scan();
                }
                self.status = format!(
                    "{} ({})",
                    self.loc.tr("settings.storage.trash_emptied", "Trash emptied"),
                    removed
                );
            }
            PageAction::ClearTempFiles => {
                let mut removed = 0usize;
                for ent in list_dir_entries("/Data/Temp") {
                    if !ent.is_dir && ent.name != "welcome.txt" {
                        let full = format!("/Data/Temp/{}", ent.name);
                        if remove(&full) {
                            removed += 1;
                        }
                    }
                }
                let _ = sync();
                self.refresh_hw_status();
                self.start_storage_scan();
                self.status = format!(
                    "{} ({})",
                    self.loc.tr("settings.storage.temp_cleared", "Temporary files cleared"),
                    removed
                );
            }
            PageAction::RescanStorage => {
                self.refresh_hw_status();
                if self.sub_screen == SubScreen::StorageMaintenance {
                    self.sub_screen = SubScreen::None;
                    self.page_scroll.offset = 0;
                }
                self.start_storage_scan();
                self.status = self
                    .loc
                    .tr("settings.storage.scanning_status", "Scanning storage usage...");
            }
            PageAction::RefreshHw => {
                self.refresh_hw_status();
                self.reload();
                self.status = self
                    .loc
                    .tr("settings.status.refreshed", "Hardware status refreshed");
            }
            PageAction::SetLang(index) => {
                if let Some(info) = self.locales.get(index) {
                    let code = info.code.clone();
                    let cmd = format!("lang set {}", code);
                    self.apply(&cmd);
                    self.loc.reload();
                    self.update_search_placeholder();
                    self.handle_action_done();
                }
            }
            PageAction::OpenQuick => {
                self.apply("quick");
                self.handle_action_done();
            }
            PageAction::OpenNotifications => {
                self.apply("notify");
                self.handle_action_done();
            }
            PageAction::DndToggle => {
                self.apply("notify dnd");
                self.handle_action_done();
            }
            PageAction::NotificationsClear => {
                self.apply("notify clear");
                self.handle_action_done();
            }
            PageAction::OpenSubScreen(sub) => {
                self.open_sub_screen(sub);
            }
            PageAction::GenerateSystemReport => {
                self.refresh_hw_status();
                let docs_dir = format!("{}/Documents", self.active_user_home_dir());
                let _ = create_dir(&docs_dir);
                let out_path = format!("{}/system-report.txt", docs_dir);
                let mut report = String::new();
                report.push_str("=== Artan OS System Report ===\n");
                report.push_str(&format!("Operating System : Artan OS {}\n", libartan::ARTAN_OS_VERSION));
                report.push_str(&format!("Kernel           : Artan Kernel {} (x86_64 UEFI)\n", libartan::ARTAN_KERNEL_VERSION));
                report.push_str("Developer        : Onur Kol (Artan OS Project)\n");
                report.push_str("Country          : Türkiye\n");
                report.push_str("License          : MIT License — Copyright (c) 2026 Onur\n");
                report.push_str("AI Disclosure    : Artificial intelligence models were utilized during development.\n\n");
                if let Some(ref snap) = self.sys_snap {
                    report.push_str(&format!(
                        "Memory           : {} MiB used / {} MiB total (Heap: {} KiB)\n",
                        snap.used_ram_kib / 1024,
                        snap.total_ram_kib / 1024,
                        snap.heap_used_kib
                    ));
                    report.push_str(&format!(
                        "Runtime          : {} CPU cores | {} tasks | {} syscalls\n",
                        snap.cpu_cores, snap.active_tasks, snap.syscall_count
                    ));
                }
                report.push_str(&format!(
                    "Display          : {} (Native: {})\n\n",
                    self.disp_mon1_res, self.disp_native
                ));
                for (i, sec) in self.hw_tabs.iter().enumerate() {
                    report.push_str(&format!("--- Hardware Section {} ---\n", i + 1));
                    for line in sec {
                        report.push_str(line);
                        report.push('\n');
                    }
                    report.push('\n');
                }
                if !self.mount_lines.is_empty() {
                    report.push_str("--- Mounted Filesystems ---\n");
                    for line in &self.mount_lines {
                        report.push_str(line);
                        report.push('\n');
                    }
                }
                if write_file(&out_path, report.as_bytes()).is_some() {
                    let _ = sync();
                    let msg = self.loc.tr_fmt(
                        "settings.about.report_saved",
                        "System report saved to {path}",
                        &[("path", &out_path)],
                    );
                    self.status = msg.clone();
                    let _ = notify(
                        &self.loc.tr("settings.about.report_title", "System Report Generated"),
                        &msg,
                        1,
                    );
                } else {
                    self.status = self.loc.tr(
                        "settings.about.report_err",
                        "Failed to write system report",
                    );
                }
            }
            PageAction::RefreshApps => {
                self.refresh_apps();
                self.status = self
                    .loc
                    .tr("settings.apps.refreshed", "Installed applications refreshed");
            }
            PageAction::OpenAppDetail(app_id) => {
                self.open_app_detail_by_id(&app_id);
            }
            PageAction::AppOpen(path) => {
                if spawn_app(&path, "").is_some() {
                    self.refresh_apps();
                    self.status = self
                        .loc
                        .tr("settings.apps.launched", "Application launched");
                }
            }
            PageAction::AppForceStop(app_id) => {
                let out = exec_shell(&format!("artapp stop {}", app_id));
                self.refresh_apps();
                let msg = out.trim();
                self.status = if msg.is_empty() {
                    self.loc.tr("settings.apps.stopped_status", "Process stopped")
                } else {
                    String::from(msg)
                };
            }
            PageAction::AppClearDataConfirm(app_id, app_name) => {
                let title = self.loc.tr("settings.apps.clear_data", "Clear Data");
                let body = self.loc.tr_fmt(
                    "settings.apps.clear_data_confirm",
                    "Delete all saved settings and data for '{name}' ({id})?",
                    &[("name", &app_name), ("id", &app_id)],
                );
                let ok_lbl = self.loc.tr("settings.apps.clear_btn", "Clear");
                if !win.confirmDialog(TAG_APP_CLEAR_DATA, 1, &title, &body, &ok_lbl) {
                    let _ = exec_shell(&format!("artapp clear_data {}", app_id));
                    self.refresh_apps();
                    self.status = self
                        .loc
                        .tr("settings.apps.data_cleared", "Application data cleared");
                }
            }
            PageAction::AppClearCache(app_id) => {
                let _ = exec_shell(&format!("artapp clear_cache {}", app_id));
                self.refresh_apps();
                self.status = self
                    .loc
                    .tr("settings.apps.cache_cleared", "Application cache cleared");
            }
            PageAction::AppUninstallConfirm(app_id, app_name) => {
                let title = self
                    .loc
                    .tr("launcher.ctx.uninstall_title", "Uninstall Application");
                let body = self.loc.tr_fmt(
                    "launcher.ctx.uninstall_body",
                    "Remove '{name}' ({id}) from Artan OS?\nUser files outside the app package will not be affected.",
                    &[("name", &app_name), ("id", &app_id)],
                );
                let ok_lbl = self.loc.tr("settings.apps.uninstall_btn", "Uninstall");
                if !win.confirmDialog(TAG_APP_UNINSTALL, 1, &title, &body, &ok_lbl) {
                    let _ = exec_shell(&format!("artapp uninstall {}", app_id));
                    self.selected_app_id.clear();
                    self.refresh_apps();
                    self.navigate(PAGE_APPS);
                    self.status = self
                        .loc
                        .tr("settings.apps.uninstalled", "Application uninstalled");
                }
            }
            PageAction::OpenUserDetail(username) => {
                self.open_user_detail(&username);
            }
            PageAction::UserAddPrompt => {
                let title = self.loc.tr("settings.users.add_title", "Add New User");
                let prompt = self.loc.tr(
                    "settings.users.add_name_prompt",
                    "Enter username for the new account:",
                );
                if !win.inputDialog(TAG_USER_ADD_NAME, 4, &title, &prompt, "") {
                    self.status = self.loc.tr(
                        "settings.appearance.wp_dialog_err",
                        "Unable to open system dialog",
                    );
                }
            }
            PageAction::UserChangePasswordPrompt(username) => {
                self.selected_user = username.clone();
                let title = self.loc.tr("settings.users.change_pw", "Change Password");
                let prompt = self.loc.tr_fmt(
                    "settings.users.change_pw_prompt",
                    "Enter new password for '{user}' (leave blank to remove password):",
                    &[("user", &username)],
                );
                let _ = win.passwordDialog(TAG_USER_PASSWD, 4, &title, &prompt);
            }
            PageAction::UserSetRole(username, role) => {
                let out = exec_shell(&format!("userrole {} {}", username, role));
                self.refresh_users();
                self.reload();
                let msg = out.trim();
                self.status = if msg.is_empty() {
                    self.loc.tr("settings.users.role_updated", "Account role updated")
                } else {
                    String::from(msg)
                };
            }
            PageAction::UserDeleteConfirm(username, display_name) => {
                self.selected_user = username.clone();
                let title = self.loc.tr("settings.users.delete_title", "Delete Account");
                let body = self.loc.tr_fmt(
                    "settings.users.delete_confirm",
                    "Remove local account '{name}' (@{user}) from Artan OS?",
                    &[("name", &display_name), ("user", &username)],
                );
                let ok_lbl = self.loc.tr("settings.users.delete_btn", "Delete");
                let _ = win.confirmDialog(TAG_USER_DELETE, 1, &title, &body, &ok_lbl);
            }
            PageAction::AdminTestPrompt => {
                let title = self
                    .loc
                    .tr("uac.title", "Administrator Authentication");
                let prompt = if self.get("uac_mode").eq_ignore_ascii_case("confirm") {
                    self.loc.tr(
                        "uac.confirm_prompt",
                        "Allow this operation to proceed with administrator privileges?",
                    )
                } else {
                    self.loc.tr(
                        "uac.prompt",
                        "Enter Administrator password to continue:",
                    )
                };
                let app_lbl = self.loc.tr("settings.title", "System Settings");
                let _ = win.adminAuthDialog(TAG_ADMIN_TEST, &title, &prompt, &app_lbl);
            }
            PageAction::AdminResetPermsConfirm => {
                let title = self
                    .loc
                    .tr("settings.admin.reset_perms", "Reset Saved App Permissions");
                let body = self.loc.tr(
                    "settings.admin.reset_perms_confirm",
                    "Clear all saved application Allow/Deny runtime permission decisions?",
                );
                let ok_lbl = self.loc.tr("settings.admin.reset_btn", "Reset");
                let _ = win.confirmDialog(TAG_ADMIN_RESET_PERM, 1, &title, &body, &ok_lbl);
            }
            PageAction::ToggleAppNotif(app_id, allow) => {
                let cmd = if allow {
                    format!("notify allow {}", app_id)
                } else {
                    format!("notify block {}", app_id)
                };
                let _ = exec_shell(&cmd);
                self.refresh_notif_policy();
                self.status = if allow {
                    self.loc.tr(
                        "settings.notif.status_allowed",
                        "Application notifications enabled",
                    )
                } else {
                    self.loc.tr(
                        "settings.notif.status_blocked",
                        "Application notifications blocked",
                    )
                };
            }
            PageAction::ResetAppNotifs => {
                let _ = exec_shell("notify reset");
                self.refresh_notif_policy();
                self.status = self.loc.tr(
                    "settings.notif.status_reset",
                    "All application notifications enabled",
                );
            }
            PageAction::ToggleAppLocation(app_id, allow) => {
                let cmd = if allow {
                    format!("location allow {}", app_id)
                } else {
                    format!("location block {}", app_id)
                };
                let _ = exec_shell(&cmd);
                self.refresh_loc_policy();
                self.status = if allow {
                    self.loc.tr(
                        "settings.location.status_app_allowed",
                        "Application location access enabled",
                    )
                } else {
                    self.loc.tr(
                        "settings.location.status_app_blocked",
                        "Application location access blocked",
                    )
                };
            }
            PageAction::ResetAppLocations => {
                let _ = exec_shell("location reset");
                self.refresh_loc_policy();
                self.status = self.loc.tr(
                    "settings.location.status_apps_reset",
                    "All application location permissions reset",
                );
            }
        }
    }

    pub(crate) fn draw_page(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        if self.page == PAGE_APPEARANCE && !self.wallpapers_loaded {
            self.ensure_wallpapers_loaded();
        }
        let content = self.page_content_rect();
        draw_card(canvas, theme, content, 14);
        cursor_stroke(canvas, theme, content, 14);

        let accent = category_accent(theme, self.page);
        if self.sub_screen != SubScreen::None {
            let sub_title = self.sub_screen_title(self.sub_screen);
            let sub_icon = match self.sub_screen {
                SubScreen::WifiAdvanced
                | SubScreen::EthernetAdvanced
                | SubScreen::VpnAdvanced
                | SubScreen::BluetoothAdvanced => IconId::Sliders,
                SubScreen::AppDetail => IconId::GridView,
                _ => IconId::Cpu,
            };
            let crumb = format!("{}  /  {}", category_title(&self.loc, self.page), sub_title);
            let toggle_lbl = if self.sub_hide_sidebar {
                self.loc.tr("settings.subpage.show_sidebar", "Show Sidebar")
            } else {
                self.loc.tr("settings.subpage.hide_sidebar", "Hide Sidebar")
            };
            let sp = SubPage::new(ID_SUB_BACK, &sub_title)
                .breadcrumb(&crumb)
                .icon(sub_icon)
                .accent(accent)
                .hide_sidebar(self.sub_hide_sidebar)
                .sidebar_toggle(ID_SUB_TOGGLE_SIDEBAR, &toggle_lbl);
            sp.draw_header(canvas, theme, &self.ui, content);
        } else {
            let title = category_title(&self.loc, self.page);
            let desc = category_desc(&self.loc, self.page);
            let icon = CATEGORIES[self.page % PAGE_COUNT].icon;
            let tile = Rect::new(content.x + 16, content.y + 16, 44, 44);
            canvas.fill_rounded_rect(tile, 12, accent.with_alpha(44));
            canvas.stroke_rounded_rect(tile, 12, accent.with_alpha(92));
            draw_outline_icon(
                canvas,
                icon,
                tile.x + 12,
                tile.y + 12,
                20,
                std_icon_color(theme),
                255,
            );

            let text_x = tile.right() + 14;
            let max_w = (content.right() - 18 - text_x).max(80);
            canvas.draw_text_scaled(text_x, content.y + 13, &title, theme.text_primary, 2, max_w);
            canvas.draw_text(text_x, content.y + 48, &desc, theme.text_muted, max_w);
        }

        let vp = self.page_viewport_rect();
        let (_, total_h) = self.build_page_blocks(self.page, vp, 0);
        self.page_scroll.set_bounds(total_h, vp.h);
        let (blocks, _) = self.build_page_blocks(self.page, vp, self.page_scroll.offset);

        canvas.set_clip(Some(vp));
        let mut open_res_anchor: Option<Rect> = None;
        let mut open_tz_anchor: Option<Rect> = None;
        let mut open_drive_anchor: Option<Rect> = None;
        for block in &blocks {
            match block {
                Block::ResSelect { select_rect, .. } if self.res_select.open => {
                    open_res_anchor = Some(*select_rect);
                }
                Block::SelectRow { select_rect, .. } if self.tz_select.open => {
                    open_tz_anchor = Some(*select_rect);
                }
                Block::StorageDriveSelect { select_rect, .. } if self.drive_select.open => {
                    open_drive_anchor = Some(*select_rect);
                }
                _ => {}
            }
            let r = block_rect(block);
            if r.bottom() <= vp.y || r.y >= vp.bottom() {
                continue;
            }
            self.draw_block(canvas, theme, block, vp);
        }
        canvas.set_clip(None);

        // Render any open SelectBox dropdown popup ABOVE all clipped page cards.
        let popup_bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H - 26);
        if let Some(anchor) = open_res_anchor {
            let labels = self.display_mode_labels();
            self.res_select
                .draw_popup(canvas, theme, anchor, &labels, popup_bounds);
        }
        if let Some(anchor) = open_tz_anchor {
            let labels: Vec<String> = TZ_CHOICES.iter().map(|(_, n)| String::from(*n)).collect();
            self.tz_select
                .draw_popup(canvas, theme, anchor, &labels, popup_bounds);
        }
        if let Some(anchor) = open_drive_anchor {
            let labels = self.storage_drive_labels();
            self.drive_select
                .draw_popup(canvas, theme, anchor, &labels, popup_bounds);
        }

        let track = Rect::new(vp.right() - 6, vp.y, 6, vp.h);
        self.page_scroll.draw_scrollbar(canvas, theme, track);
    }

    fn draw_block(&mut self, canvas: &mut Canvas<'_>, theme: &Theme, block: &Block, vp: Rect) {
        match block {
            Block::Section {
                rect,
                title,
                subtitle,
            } => {
                if !title.is_empty() {
                    draw_section_header(canvas, theme, *rect, title, subtitle.as_deref());
                }
            }
            Block::Toggle {
                rect,
                id,
                title,
                desc,
                icon,
                checked,
                ..
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    *id,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    54,
                    true,
                );
                let sw = Rect::new(
                    rect.right() - 14 - 48,
                    rect.y + (rect.h - 26) / 2,
                    48,
                    26,
                );
                draw_compact_switch(
                    canvas,
                    theme,
                    sw,
                    *checked,
                    self.ui.is_hovered(*id),
                    self.ui.is_active(*id),
                );
            }
            Block::Button {
                rect,
                action_rect,
                id,
                title,
                desc,
                icon,
                label,
                variant,
                ..
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    *id,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    BUTTON_W,
                    false,
                );
                draw_button(canvas, theme, &self.ui, *id, *action_rect, label, *variant, 1);
            }
            Block::Choice {
                rect,
                title,
                desc,
                icon,
                options,
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255)
                        .mix(theme.surface, 38)
                        .with_alpha(142)
                } else {
                    theme
                        .surface_alt
                        .mix(theme.surface, 108)
                        .with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                let tile = Rect::new(rect.x + 12, rect.y + 9, 30, 30);
                canvas.fill_rounded_rect(tile, 9, theme.accent.with_alpha(34));
                canvas.stroke_rounded_rect(tile, 9, theme.accent.with_alpha(66));
                draw_outline_icon(
                    canvas,
                    *icon,
                    tile.x + (30 - 18) / 2,
                    tile.y + (30 - 18) / 2,
                    18,
                    std_icon_color(theme),
                    255,
                );
                let text_x = tile.right() + 10;
                let max_w = (rect.right() - 14 - text_x).max(40);
                canvas.draw_text(text_x, rect.y + 10, title, theme.text_primary, max_w);
                canvas.draw_text(text_x, rect.y + 28, desc, theme.text_muted, max_w);
                for opt in options {
                    draw_button(
                        canvas,
                        theme,
                        &self.ui,
                        opt.id,
                        opt.rect,
                        &opt.label,
                        opt.variant,
                        1,
                    );
                }
            }
            Block::OptionList { rect, items } => {
                let ui_items: Vec<OptionListItem<'_>> = items
                    .iter()
                    .map(|it| OptionListItem {
                        id: it.id,
                        title: it.title.as_str(),
                        subtitle: it.subtitle.as_str(),
                        badge: it.badge.as_str(),
                        icon: it.icon,
                        selected: it.selected,
                    })
                    .collect();
                draw_option_list(canvas, theme, &self.ui, *rect, &ui_items);
            }
            Block::Segmented {
                rect,
                seg_rect,
                id_base,
                title,
                desc,
                icon,
                labels,
                selected,
                ..
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 38).with_alpha(142)
                } else {
                    theme.surface_alt.mix(theme.surface, 108).with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                let tile = Rect::new(rect.x + 12, rect.y + 9, 30, 30);
                canvas.fill_rounded_rect(tile, 9, theme.accent.with_alpha(34));
                draw_outline_icon(
                    canvas,
                    *icon,
                    tile.x + 6,
                    tile.y + 6,
                    18,
                    std_icon_color(theme),
                    255,
                );
                let tx = tile.right() + 10;
                let max_w = (rect.right() - 14 - tx).max(40);
                canvas.draw_text(tx, rect.y + 10, title, theme.text_primary, max_w);
                canvas.draw_text_px(tx, rect.y + 28, desc, theme.text_muted, 13, max_w);
                let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                draw_segmented_control(canvas, theme, &self.ui, *id_base, *seg_rect, &refs, *selected);
            }
            Block::Slider {
                rect,
                slider_rect,
                id,
                title,
                desc,
                icon,
                value,
                min,
                max,
                suffix,
                ..
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    0,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    slider_rect.w,
                    false,
                );
                let cur_v = if self.active_slider_id == Some(*id) {
                    self.active_slider_val
                } else {
                    *value
                };
                draw_slider(canvas, theme, &self.ui, *id, *slider_rect, cur_v, *min, *max, suffix);
            }
            Block::WallpaperGrid { rect } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 38).with_alpha(128)
                } else {
                    theme.surface_alt.mix(theme.surface, 108).with_alpha(58)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                self.wallpaper_grid.draw_clipped(canvas, theme, rect.inset(8, 8), vp);
                canvas.set_clip(Some(vp));
            }
            Block::ColorPickerBox { rect, reset_rect } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 38).with_alpha(142)
                } else {
                    theme.surface_alt.mix(theme.surface, 108).with_alpha(72)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                self.accent_picker.draw(canvas, theme, *rect);
                let reset_lbl = self.loc.tr("settings.appearance.reset_accent", "Reset");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_ACCENT_RESET,
                    *reset_rect,
                    &reset_lbl,
                    ButtonVariant::Standard,
                    1,
                );
            }
            Block::ResSelect {
                rect,
                select_rect,
                detect_rect,
                title,
                desc,
                icon,
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    0,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    select_rect.w + detect_rect.w + 18,
                    false,
                );
                let labels = self.display_mode_labels();
                let cur_lbl = labels
                    .get(self.res_select.selected)
                    .map(|s| s.as_str())
                    .unwrap_or(self.disp_mon1_res.as_str());
                let sel_hov = select_rect.contains(self.ui.mouse_x, self.ui.mouse_y);
                self.res_select
                    .draw_header(canvas, theme, *select_rect, cur_lbl, sel_hov);
                let det_lbl = self.loc.tr("settings.display.detect_btn", "Auto Detect");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_RES_DETECT,
                    *detect_rect,
                    &det_lbl,
                    ButtonVariant::Subtle,
                    1,
                );
            }
            Block::SelectRow {
                rect,
                select_rect,
                title,
                desc,
                icon,
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    0,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    select_rect.w + 8,
                    false,
                );
                let sel_hov = select_rect.contains(self.ui.mouse_x, self.ui.mouse_y);
                let cur = TZ_CHOICES
                    .get(self.tz_select.selected)
                    .map(|(_, n)| *n)
                    .unwrap_or("UTC+03:00 (Istanbul)");
                self.tz_select
                    .draw_header(canvas, theme, *select_rect, cur, sel_hov);
            }
            Block::StorageDriveSelect {
                rect,
                select_rect,
                rescan_rect,
                title,
                desc,
                icon,
            } => {
                draw_option_row(
                    canvas,
                    theme,
                    &self.ui,
                    0,
                    *rect,
                    title,
                    desc,
                    Some(*icon),
                    select_rect.w + rescan_rect.w + 18,
                    false,
                );
                let labels = self.storage_drive_labels();
                let cur_lbl = labels
                    .get(self.drive_select.selected)
                    .map(|s| s.as_str())
                    .unwrap_or("ARTAN_OS (/) · AFS");
                let sel_hov = select_rect.contains(self.ui.mouse_x, self.ui.mouse_y);
                self.drive_select
                    .draw_header(canvas, theme, *select_rect, cur_lbl, sel_hov);
                let rescan_lbl = self.loc.tr("settings.storage.rescan_btn", "Rescan");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_STOR_RESCAN,
                    *rescan_rect,
                    &rescan_lbl,
                    ButtonVariant::Subtle,
                    1,
                );
            }
            Block::StorageChart { rect } => {
                draw_card(canvas, theme, *rect, 12);
                let vol = self.selected_storage_volume();
                let v_label = vol.map(|v| v.label.as_str()).unwrap_or("ARTAN_OS");
                let v_fs = vol.map(|v| v.fs_kind.as_str()).unwrap_or("AFS");
                let total_b = vol
                    .map(|v| v.total_bytes)
                    .unwrap_or(0)
                    .max(self.storage_scan.total_scanned_bytes)
                    .max(1);
                let free_b = vol
                    .map(|v| v.free_bytes)
                    .unwrap_or_else(|| total_b.saturating_sub(self.storage_scan.total_scanned_bytes));
                let used_b = total_b.saturating_sub(free_b).max(self.storage_scan.total_scanned_bytes);
                let used_pct = (((used_b as u128) * 100) / (total_b as u128)).min(100) as u32;

                let header = format!("{} ({})", v_label, v_fs);
                canvas.draw_text(rect.x + 16, rect.y + 14, &header, theme.text_primary, rect.w / 2);

                if self.storage_scan.scanning {
                    let sp_x = rect.right() - 22;
                    let sp_y = rect.y + 22;
                    draw_spinner(canvas, sp_x, sp_y, 7, theme.accent, self.anim_tick_ms);
                    let scan_txt = format!(
                        "{} · {} {} ({})",
                        self.loc.tr("settings.storage.scanning", "Scanning"),
                        self.storage_scan.files_scanned,
                        self.loc.tr("settings.storage.files_word", "files"),
                        format_bytes_human(self.storage_scan.total_scanned_bytes)
                    );
                    canvas.draw_text_right(
                        Rect::new(rect.x + rect.w / 3, rect.y + 14, rect.w * 2 / 3 - 26, 20),
                        &scan_txt,
                        theme.accent,
                        1,
                        10,
                    );
                } else {
                    let stats = format!(
                        "{} / {} ({}% {})",
                        format_bytes_human(used_b),
                        format_bytes_human(total_b),
                        used_pct,
                        self.loc.tr("settings.storage.used_word", "used")
                    );
                    canvas.draw_text_right(
                        Rect::new(rect.x + rect.w / 3, rect.y + 14, rect.w * 2 / 3 - 14, 20),
                        &stats,
                        theme.text_muted,
                        1,
                        2,
                    );
                }

                // Multi-segment color-coded capacity bar
                let segments: [BarSegment; STOR_CAT_COUNT] = [
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_APPS], color: Color::rgb(56, 189, 248) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_SYSTEM], color: Color::rgb(129, 140, 248) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_IMAGES], color: Color::rgb(52, 211, 153) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_VIDEOS], color: Color::rgb(192, 132, 252) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_AUDIO], color: Color::rgb(244, 114, 182) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_DOCS], color: Color::rgb(251, 191, 36) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_ARCHIVES], color: Color::rgb(251, 146, 60) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_TEMP], color: Color::rgb(248, 113, 113) },
                    BarSegment { value: self.storage_scan.cat_bytes[STOR_CAT_OTHER], color: Color::rgb(148, 163, 184) },
                ];
                let bar_r = Rect::new(rect.x + 16, rect.y + 44, (rect.w - 32).max(80), 24);
                draw_stacked_bar(canvas, theme, bar_r, total_b, &segments, 8);

                // Compact color legend + Free space summary on bottom row
                let legend_y = rect.y + 82;
                let legend_items: [(Color, &str, &str); 5] = [
                    (Color::rgb(56, 189, 248), "settings.storage.cat.apps", "Apps"),
                    (Color::rgb(129, 140, 248), "settings.storage.cat.system", "System"),
                    (Color::rgb(52, 211, 153), "settings.storage.cat.images", "Images"),
                    (Color::rgb(192, 132, 252), "settings.storage.cat.videos", "Videos"),
                    (Color::rgb(251, 191, 36), "settings.storage.cat.docs", "Docs"),
                ];
                let mut lx = rect.x + 18;
                let max_lx = rect.right() - 180;
                for (col, k, d) in &legend_items {
                    if lx + 82 > max_lx {
                        break;
                    }
                    canvas.fill_circle(lx + 4, legend_y + 7, 4, *col);
                    let lbl = self.loc.tr(k, d);
                    let short: String = lbl.chars().take(12).collect();
                    canvas.draw_text(lx + 13, legend_y, &short, theme.text_muted, 84);
                    lx += (short.chars().count() as i32) * 7 + 26;
                }
                let free_lbl = format!(
                    "{}: {}",
                    self.loc.tr("settings.storage.free_space", "Free"),
                    format_bytes_human(free_b)
                );
                canvas.draw_text_right(
                    Rect::new(rect.right() - 180, legend_y, 164, 18),
                    &free_lbl,
                    theme.ok_green,
                    1,
                    0,
                );
            }
            Block::StorageCategoryRow {
                rect,
                id,
                title,
                subtitle,
                size_label,
                pct,
                color,
                icon,
                ..
            } => {
                let hovered = self.ui.is_hovered(*id);
                let bg = if hovered {
                    theme.surface_alt.mix(*color, 18).with_alpha(if theme.is_light { 190 } else { 118 })
                } else if theme.is_light {
                    Color::rgba(255, 255, 255, 165)
                } else {
                    theme.surface.with_alpha(92)
                };
                canvas.fill_rounded_rect(*rect, 10, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    10,
                    if hovered { color.with_alpha(150) } else { theme.border.with_alpha(95) },
                );

                // Color-tinted icon badge
                let badge = Rect::new(rect.x + 12, rect.y + (rect.h - 32) / 2, 32, 32);
                canvas.fill_rounded_rect(badge, 8, color.with_alpha(40));
                draw_outline_icon(canvas, *icon, badge.x + 7, badge.y + 7, 18, *color, 255);

                let text_x = badge.right() + 12;
                let right_w = 132;
                let text_w = (rect.right() - right_w - text_x - 8).max(80);
                canvas.draw_text(text_x, rect.y + 9, title, theme.text_primary, text_w);
                canvas.draw_text(text_x, rect.y + 29, subtitle, theme.text_muted, text_w);

                // Right-aligned size + percentage + thin category color bar
                let rx = rect.right() - right_w - 10;
                let pct_str = format!("{} ({}%)", size_label, pct);
                canvas.draw_text_right(
                    Rect::new(rx, rect.y + 10, right_w, 18),
                    &pct_str,
                    theme.text_primary,
                    1,
                    0,
                );
                let bar_w = right_w - 8;
                let mini_track = Rect::new(rx + 8, rect.y + 34, bar_w, 6);
                let track_c = if theme.is_light {
                    Color::rgba(15, 23, 42, 24)
                } else {
                    Color::rgba(255, 255, 255, 24)
                };
                canvas.fill_rounded_rect(mini_track, 3, track_c);
                let fill_w = ((bar_w * (*pct as i32)) / 100).max(if *pct > 0 { 4 } else { 0 });
                if fill_w > 0 {
                    canvas.fill_rounded_rect(
                        Rect::new(mini_track.x, mini_track.y, fill_w.min(bar_w), 6),
                        3,
                        *color,
                    );
                }
            }
            Block::MonitorArrange { rect } => {
                self.draw_monitor_arrange(canvas, theme, *rect);
            }
            Block::AboutHero { rect } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.accent, 14).with_alpha(170)
                } else {
                    theme.surface_alt.mix(theme.accent, 22).with_alpha(112)
                };
                canvas.fill_rounded_rect(*rect, 14, bg);
                canvas.stroke_rounded_rect(*rect, 14, theme.accent.with_alpha(90));
                let badge = Rect::new(rect.x + 18, rect.y + 18, 56, 56);
                canvas.fill_rounded_rect(badge, 14, theme.accent.with_alpha(40));
                draw_outline_icon(
                    canvas,
                    IconId::ArtanLogo,
                    badge.x + 12,
                    badge.y + 12,
                    32,
                    std_icon_color(theme),
                    255,
                );
                let tx = badge.right() + 16;
                let max_w = (rect.right() - 18 - tx).max(80);
                let heading = format!("Artan OS {}", libartan::ARTAN_OS_VERSION);
                canvas.draw_text_scaled(tx, rect.y + 18, &heading, theme.text_primary, 2, max_w);
                let sub = self.loc.tr(
                    "settings.about.tagline",
                    "64-bit Bare-Metal Rust Operating System · UEFI x86_64 · Zero External Crates",
                );
                canvas.draw_text_px(tx, rect.y + 56, &sub, theme.text_muted, 13, max_w);
            }
            Block::AppSearchBar {
                input_rect,
                refresh_rect,
                ..
            } => {
                self.app_search.draw(canvas, theme, *input_rect);
                let ref_lbl = self.loc.tr("common.refresh", "Refresh");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_APPS_REFRESH,
                    *refresh_rect,
                    &ref_lbl,
                    ButtonVariant::Standard,
                    1,
                );
            }
            Block::AppRow {
                rect,
                id,
                icon,
                name,
                subtitle,
                badge,
                running,
                is_critical,
                ..
            } => {
                let hovered = self.ui.is_hovered(*id);
                let pressed = self.ui.is_active(*id);
                let bg = if pressed {
                    theme.accent.with_alpha(46)
                } else if hovered {
                    if theme.is_light {
                        Color::rgb(255, 255, 255).mix(theme.accent, 14).with_alpha(190)
                    } else {
                        theme.surface_alt.lighten(10).with_alpha(138)
                    }
                } else if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 30).with_alpha(150)
                } else {
                    theme.surface_alt.mix(theme.surface, 95).with_alpha(86)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                cursor_stroke(canvas, theme, *rect, 12);

                draw_icon(
                    canvas,
                    theme,
                    *icon,
                    rect.x + 14,
                    rect.y + (rect.h - 34) / 2,
                    34,
                    255,
                );

                let badge_w = (Canvas::measure_text(badge, 1) + 20).clamp(64, 124);
                let badge_r = Rect::new(
                    rect.right() - 32 - badge_w,
                    rect.y + (rect.h - 24) / 2,
                    badge_w,
                    24,
                );
                let badge_bg = if *running {
                    Color::rgb(34, 197, 94).with_alpha(46)
                } else if theme.is_light {
                    Color::rgba(0, 0, 0, 14)
                } else {
                    Color::rgba(255, 255, 255, 20)
                };
                let badge_fg = if *running {
                    if theme.is_light {
                        Color::rgb(21, 128, 61)
                    } else {
                        Color::rgb(134, 239, 172)
                    }
                } else {
                    theme.text_muted
                };
                canvas.fill_rounded_rect(badge_r, 8, badge_bg);
                canvas.draw_text_centered(badge_r, badge, badge_fg, 1);

                // Chevron `>`
                canvas.draw_text(
                    rect.right() - 22,
                    rect.y + (rect.h - 16) / 2,
                    ">",
                    theme.text_muted,
                    16,
                );

                let tx = rect.x + 60;
                let max_tw = (badge_r.x - 12 - tx).max(60);
                let title_disp = if *is_critical {
                    format!(
                        "{}  [{}]",
                        name,
                        self.loc.tr("settings.apps.system_tag", "System")
                    )
                } else {
                    name.clone()
                };
                canvas.draw_text(tx, rect.y + 12, &title_disp, theme.text_primary, max_tw);
                canvas.draw_text_px(tx, rect.y + 36, subtitle, theme.text_muted, 13, max_tw);
            }
            Block::AppHero {
                rect,
                icon,
                name,
                app_id,
                version,
                running_pid,
                is_critical,
                signature,
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.accent, 14).with_alpha(170)
                } else {
                    theme.surface_alt.mix(theme.accent, 22).with_alpha(112)
                };
                canvas.fill_rounded_rect(*rect, 14, bg);
                canvas.stroke_rounded_rect(*rect, 14, theme.accent.with_alpha(90));
                let badge = Rect::new(rect.x + 18, rect.y + 18, 58, 58);
                canvas.fill_rounded_rect(badge, 14, theme.accent.with_alpha(32));
                draw_icon(canvas, theme, *icon, badge.x + 7, badge.y + 7, 44, 255);

                let tx = badge.right() + 16;
                let max_w = (rect.right() - 18 - tx).max(80);
                canvas.draw_text_scaled(tx, rect.y + 14, name, theme.text_primary, 2, max_w);
                let meta = format!(
                    "{}  ·  v{}  ·  {}{}",
                    app_id,
                    version,
                    signature,
                    if *is_critical { "  ·  System" } else { "" }
                );
                canvas.draw_text_px(tx, rect.y + 50, &meta, theme.text_muted, 13, max_w);
                let run_line = if *running_pid > 0 {
                    self.loc.tr_fmt(
                        "settings.apps.running_pid",
                        "Currently running (PID {pid})",
                        &[("pid", &format!("{}", running_pid))],
                    )
                } else {
                    self.loc.tr("settings.apps.stopped", "Not currently running")
                };
                let run_col = if *running_pid > 0 {
                    if theme.is_light {
                        Color::rgb(21, 128, 61)
                    } else {
                        Color::rgb(134, 239, 172)
                    }
                } else {
                    theme.text_muted
                };
                canvas.draw_text_px(tx, rect.y + 70, &run_line, run_col, 13, max_w);
            }
            Block::SubNavRow {
                rect,
                id,
                title,
                desc,
                badge,
                icon,
                ..
            } => {
                draw_subpage_nav_row(canvas, theme, &self.ui, *id, *rect, title, desc, badge, *icon);
            }
            Block::DeveloperCredits { rect, btn_rect } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(148)
                } else {
                    theme.surface_alt.mix(theme.surface, 104).with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                let tx = rect.x + 16;
                let max_w = (btn_rect.x - 16 - tx).max(120);
                let dev_line = self.loc.tr(
                    "settings.about.dev_line",
                    "Developer: Onur Kol (Artan OS Project)",
                );
                let country_line = self.loc.tr(
                    "settings.about.country_line",
                    "Developed in: Türkiye  •  Pure Rust #![no_std] & x86_64 Assembly",
                );
                let lic1 = self.loc.tr(
                    "settings.about.lic_line3",
                    "License: MIT License — Copyright (c) 2026 Onur (Artan OS Project)",
                );
                let lic2 = self.loc.tr(
                    "settings.about.lic_line2",
                    "UI Framework: Unified Artan UI Toolkit + Hybrid Ring 3 Desktop Shell",
                );
                canvas.draw_text(tx, rect.y + 14, &dev_line, theme.text_primary, max_w);
                canvas.draw_text_px(tx, rect.y + 38, &country_line, theme.accent, 13, max_w);
                canvas.draw_text_px(tx, rect.y + 62, &lic1, theme.text_muted, 13, max_w);
                canvas.draw_text_px(tx, rect.y + 82, &lic2, theme.text_muted, 13, max_w);

                let btn_lbl = self.loc.tr("settings.about.gen_report", "Generate System Report");
                draw_button(
                    canvas,
                    theme,
                    &self.ui,
                    ID_ABOUT_GEN_REPORT,
                    *btn_rect,
                    &btn_lbl,
                    ButtonVariant::Standard,
                    1,
                );
            }
            Block::AiNotice { rect } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(148)
                } else {
                    theme.surface_alt.mix(theme.surface, 104).with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                let badge = Rect::new(rect.x + 16, rect.y + (rect.h - 40) / 2, 40, 40);
                canvas.fill_rounded_rect(badge, 11, theme.accent.with_alpha(44));
                canvas.stroke_rounded_rect(badge, 11, theme.accent.with_alpha(96));
                draw_outline_icon(
                    canvas,
                    IconId::Sparkles,
                    badge.x + 10,
                    badge.y + 10,
                    20,
                    std_icon_color(theme),
                    255,
                );

                let tx = badge.right() + 14;
                let max_w = (rect.right() - 16 - tx).max(100);
                let title = self.loc.tr("settings.about.ai_title", "Artificial Intelligence Models");
                let desc = self.loc.tr(
                    "settings.about.ai_desc",
                    "Artificial intelligence models were utilized during the development stages of this project.",
                );
                canvas.draw_text(tx, rect.y + 16, &title, theme.text_primary, max_w);
                canvas.draw_text_px(tx, rect.y + 40, &desc, theme.text_muted, 13, max_w);
            }
            Block::QuickSettingsConfig {
                rect,
                row1_rect,
                tog_rect,
                seg_rect,
                fullscreen,
                cols,
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(148)
                } else {
                    theme.surface_alt.mix(theme.surface, 104).with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );

                // Row 1: Fullscreen Panel toggle
                if self.ui.is_hovered(ID_QS_FULLSCREEN_TOG) {
                    canvas.fill_rounded_rect(
                        row1_rect.inset(2, 2),
                        10,
                        if theme.is_light {
                            Color::rgba(0, 0, 0, 10)
                        } else {
                            Color::rgba(255, 255, 255, 14)
                        },
                    );
                }
                let tx = rect.x + 16;
                let r1_max = (tog_rect.x - 16 - tx).max(80);
                let fs_title = self.loc.tr("settings.quick.fullscreen_panel", "Fullscreen Panel");
                let fs_desc = self.loc.tr(
                    "settings.quick.fullscreen_desc",
                    "Makes quick settings panel height fullscreen, fits content when off",
                );
                canvas.draw_text(tx, row1_rect.y + 14, &fs_title, theme.text_primary, r1_max);
                canvas.draw_text_px(tx, row1_rect.y + 38, &fs_desc, theme.text_muted, 13, r1_max);
                draw_compact_switch(
                    canvas,
                    theme,
                    *tog_rect,
                    *fullscreen,
                    self.ui.is_hovered(ID_QS_FULLSCREEN_TOG),
                    self.ui.is_active(ID_QS_FULLSCREEN_TOG),
                );

                // Internal horizontal hairline divider
                canvas.fill_rect(
                    Rect::new(rect.x + 16, row1_rect.bottom(), (rect.w - 32).max(20), 1),
                    if theme.is_light {
                        theme.border.with_alpha(68)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );

                // Row 2: Button Column Count [1 | 2 | 3]
                let r2_y = row1_rect.bottom() + 1;
                let r2_max = (seg_rect.x - 16 - tx).max(80);
                let col_title = self.loc.tr("settings.quick.col_count", "Button Column Count");
                let col_desc = self.loc.tr(
                    "settings.quick.col_count_desc",
                    "Number of buttons displayed per row in quick settings grid",
                );
                canvas.draw_text(tx, r2_y + 14, &col_title, theme.text_primary, r2_max);
                canvas.draw_text_px(tx, r2_y + 38, &col_desc, theme.text_muted, 13, r2_max);
                let col_labels = ["1", "2", "3"];
                draw_segmented_control(
                    canvas,
                    theme,
                    &self.ui,
                    ID_SEG_QS_COLS,
                    *seg_rect,
                    &col_labels,
                    Some(((*cols).clamp(1, 3) - 1) as usize),
                );
            }
            Block::Meter {
                rect,
                title,
                desc,
                icon,
                value,
                danger,
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255)
                        .mix(theme.surface, 38)
                        .with_alpha(142)
                } else {
                    theme
                        .surface_alt
                        .mix(theme.surface, 108)
                        .with_alpha(76)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                let tile = Rect::new(rect.x + 12, rect.y + 10, 32, 32);
                let meter_col = if *danger {
                    theme.danger_red
                } else {
                    std_icon_color(theme)
                };
                canvas.fill_rounded_rect(tile, 10, meter_col.with_alpha(34));
                canvas.stroke_rounded_rect(tile, 10, meter_col.with_alpha(66));
                draw_outline_icon(
                    canvas,
                    *icon,
                    tile.x + (32 - 18) / 2,
                    tile.y + (32 - 18) / 2,
                    18,
                    meter_col,
                    255,
                );
                let text_x = tile.right() + 10;
                let value_label = format!("{}%", value);
                let max_w = (rect.right() - 84 - text_x).max(60);
                canvas.draw_text(text_x, rect.y + 10, title, theme.text_primary, max_w);
                canvas.draw_text(text_x, rect.y + 28, desc, theme.text_muted, max_w);
                let value_color = if *danger { theme.danger_red } else { theme.accent };
                let value_rect = Rect::new(rect.right() - 78, rect.y + 8, 64, 20);
                canvas.draw_text_right(value_rect, &value_label, value_color, 1, 0);
                let bar = Rect::new(rect.x + 14, rect.bottom() - 22, (rect.w - 28).max(40), 10);
                draw_progress_bar(canvas, theme, bar, *value, value_color);
            }
            Block::Info {
                rect, title, icon, lines, ..
            } => {
                let bg = if theme.is_light {
                    Color::rgb(255, 255, 255)
                        .mix(theme.surface, 36)
                        .with_alpha(142)
                } else {
                    theme
                        .surface_alt
                        .mix(theme.surface, 108)
                        .with_alpha(74)
                };
                canvas.fill_rounded_rect(*rect, 12, bg);
                canvas.stroke_rounded_rect(
                    *rect,
                    12,
                    if theme.is_light {
                        theme.border.with_alpha(64)
                    } else {
                        Color::rgba(255, 255, 255, 22)
                    },
                );
                draw_outline_icon(
                    canvas,
                    *icon,
                    rect.x + 14,
                    rect.y + 11,
                    18,
                    std_icon_color(theme),
                    245,
                );
                canvas.draw_text(
                    rect.x + 40,
                    rect.y + 12,
                    title,
                    theme.accent,
                    (rect.w - 54).max(40),
                );
                let mut ly = rect.y + 36;
                for line in lines {
                    canvas.draw_text(
                        rect.x + 14,
                        ly,
                        line,
                        theme.text_primary.mix(theme.text_muted, 26),
                        (rect.w - 28).max(40),
                    );
                    ly += 18;
                }
            }
            Block::Note { rect, text } => {
                canvas.draw_text(
                    rect.x + 4,
                    rect.y + 5,
                    text,
                    theme.text_muted,
                    (rect.w - 8).max(40),
                );
            }
        }
    }

    fn display_mode_labels(&self) -> Vec<String> {
        let nat_tag = self.loc.tr("settings.display.native_tag", "Recommended");
        self.disp_modes
            .iter()
            .map(|m| {
                if *m == self.disp_native {
                    format!("{} ({})", m, nat_tag)
                } else {
                    m.clone()
                }
            })
            .collect()
    }

    fn monitor_tile_rects(&self, area: Rect) -> (Rect, Rect) {
        let cx = area.x + area.w / 2;
        let cy = area.y + (area.h - 24) / 2;
        let w1 = 152;
        let h1 = 84;
        let w2 = 136;
        let h2 = 76;
        if !self.disp_second || self.disp_layout == 0 {
            let r1 = Rect::new(cx - w1 / 2, cy - h1 / 2, w1, h1);
            return (r1, Rect::new(0, 0, 0, 0));
        }
        if self.disp_layout == 2 {
            // Mirror mode: overlapping centered dual screen badge
            let r1 = Rect::new(cx - w1 / 2, cy - h1 / 2, w1, h1);
            return (r1, r1);
        }
        let gap = 10;
        let total = w1 + gap + w2;
        let left_x = cx - total / 2;
        if self.disp_second_left {
            let r2 = Rect::new(left_x, cy - h2 / 2, w2, h2);
            let r1 = Rect::new(left_x + w2 + gap, cy - h1 / 2, w1, h1);
            (r1, r2)
        } else {
            let r1 = Rect::new(left_x, cy - h1 / 2, w1, h1);
            let r2 = Rect::new(left_x + w1 + gap, cy - h2 / 2, w2, h2);
            (r1, r2)
        }
    }

    fn draw_monitor_arrange(&self, canvas: &mut Canvas<'_>, theme: &Theme, rect: Rect) {
        let bg = if theme.is_light {
            Color::rgb(255, 255, 255).mix(theme.surface, 36).with_alpha(132)
        } else {
            theme.surface_alt.mix(theme.bg, 90).with_alpha(72)
        };
        canvas.fill_rounded_rect(rect, 12, bg);
        canvas.stroke_rounded_rect(
            rect,
            12,
            if theme.is_light {
                theme.border.with_alpha(64)
            } else {
                Color::rgba(255, 255, 255, 22)
            },
        );

        let (mut r1, mut r2) = self.monitor_tile_rects(rect);
        if self.mon_drag_idx == Some(1) {
            r1.x += self.mon_drag_dx;
        } else if self.mon_drag_idx == Some(2) {
            r2.x += self.mon_drag_dx;
        }

        let draw_mon = |canvas: &mut Canvas<'_>, r: Rect, num: &str, res: &str, primary: bool, dragged: bool| {
            let fill = if dragged {
                theme.accent.with_alpha(if theme.is_light { 92 } else { 112 })
            } else if primary {
                theme.accent.with_alpha(if theme.is_light { 58 } else { 76 })
            } else {
                theme.surface_alt.with_alpha(if theme.is_light { 210 } else { 165 })
            };
            let rim = if primary || dragged {
                theme.accent.with_alpha(220)
            } else {
                theme.border.with_alpha(150)
            };
            canvas.fill_rounded_rect(r, 10, fill);
            canvas.stroke_rounded_rect(r, 10, rim);
            // Stand base
            let stand_w = 34;
            canvas.fill_rounded_rect(
                Rect::new(r.x + (r.w - stand_w) / 2, r.bottom() + 2, stand_w, 4),
                2,
                rim.with_alpha(140),
            );
            let nw = Canvas::measure_text(num, 2);
            canvas.draw_text_scaled(
                r.x + (r.w - nw) / 2,
                r.y + 12,
                num,
                theme.text_primary,
                2,
                r.w - 12,
            );
            let rw = Canvas::measure_text(res, 1);
            canvas.draw_text_px(
                r.x + (r.w - rw) / 2,
                r.bottom() - 24,
                res,
                theme.text_muted,
                13,
                r.w - 12,
            );
        };

        if !self.disp_second || self.disp_layout == 0 {
            draw_mon(canvas, r1, "1", &self.disp_mon1_res, true, false);
        } else if self.disp_layout == 2 {
            let tag = "1 | 2";
            draw_mon(canvas, r1, tag, &self.disp_mon1_res, true, false);
        } else {
            // Draw non-dragged first, dragged on top
            if self.mon_drag_idx == Some(1) {
                draw_mon(canvas, r2, "2", &self.disp_mon2_res, self.disp_primary == 2, false);
                draw_mon(canvas, r1, "1", &self.disp_mon1_res, self.disp_primary == 1, true);
            } else {
                draw_mon(canvas, r1, "1", &self.disp_mon1_res, self.disp_primary == 1, false);
                draw_mon(canvas, r2, "2", &self.disp_mon2_res, self.disp_primary == 2, self.mon_drag_idx == Some(2));
            }
        }

        let hint = if !self.disp_second || self.disp_layout == 0 {
            self.loc.tr(
                "settings.display.hint_single",
                "Single display active — enable Second Display below to arrange or mirror",
            )
        } else if self.disp_layout == 2 {
            self.loc.tr(
                "settings.display.hint_mirror",
                "Mirror mode: Display 1 and Display 2 show the same desktop",
            )
        } else {
            self.loc.tr(
                "settings.display.hint_drag",
                "Extend mode: drag Display 1 or Display 2 left/right to reorder screens",
            )
        };
        let hw = Canvas::measure_text(&hint, 1);
        let hx = rect.x + ((rect.w - hw) / 2).max(12);
        canvas.draw_text_px(hx, rect.bottom() - 20, &hint, theme.text_muted, 13, rect.w - 24);
    }
}

fn cursor_stroke(canvas: &mut Canvas<'_>, theme: &Theme, rect: Rect, radius: i32) {
    canvas.stroke_rounded_rect(
        rect,
        radius,
        if theme.is_light {
            theme.border.with_alpha(74)
        } else {
            Color::rgba(255, 255, 255, 26)
        },
    );
}

fn draw_compact_switch(
    canvas: &mut Canvas<'_>,
    theme: &Theme,
    rect: Rect,
    checked: bool,
    hovered: bool,
    pressed: bool,
) {
    let track = if checked {
        if pressed {
            theme.accent.darken(18)
        } else if hovered {
            theme.accent.lighten(14)
        } else {
            theme.accent
        }
    } else if pressed {
        theme.surface_alt.lighten(18)
    } else if hovered {
        theme.surface_alt.lighten(if theme.is_light { 0 } else { 22 })
    } else if theme.is_light {
        theme.border.with_alpha(210)
    } else {
        theme.text_muted.with_alpha(76)
    };
    canvas.fill_rounded_rect(rect, rect.h / 2, track);
    let knob_d = (rect.h - 6).max(8);
    let knob_x = if checked {
        rect.right() - 3 - knob_d
    } else {
        rect.x + 3
    };
    let knob = Rect::new(knob_x, rect.y + 3, knob_d, knob_d);
    canvas.fill_rounded_rect(knob, knob_d / 2, Color::rgb(248, 250, 252));
}

fn std_icon_color(theme: &Theme) -> Color {
    if theme.is_light {
        theme.accent.darken(16)
    } else {
        theme.accent.lighten(24)
    }
}

fn b_is_in_layout(rect: &Rect) -> bool {
    rect.w > 0 && rect.h > 0
}
