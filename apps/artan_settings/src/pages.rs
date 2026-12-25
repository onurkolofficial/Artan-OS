//! Declarative category-page content: settings blocks, rendering, search filtering, and actions.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::locale_eq;
use libartan::{audio_play_tone, create_dir, list_dir_entries, notify, remove, sync, uptime_ms, write_file};
use libartan_ui::{
    draw_button, draw_card, draw_icon, draw_option_row, draw_progress_bar, draw_section_header,
    draw_segmented_control, draw_slider, draw_subpage_nav_row, ArtanWindow, ButtonVariant, Canvas,
    Color, GridAction, IconId, PointerEvent, Rect, SegmentedControl, Slider, SubPage,
    SubPageAction, Theme, WidgetId,
};
use libartan_ui::CSD_HEADER_H;

use crate::app::SettingsWindow;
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
    RefreshHw,
    SetLang(usize),
    OpenQuick,
    OpenNotifications,
    DndToggle,
    NotificationsClear,
    OpenSubScreen(SubScreen),
    GenerateSystemReport,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SelectKind {
    Font,
    Timezone,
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
        kind: SelectKind,
        title: String,
        desc: String,
        icon: IconId,
    },
    MonitorArrange {
        rect: Rect,
    },
    AboutHero {
        rect: Rect,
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
        | Block::Segmented { rect, .. }
        | Block::Slider { rect, .. }
        | Block::WallpaperGrid { rect }
        | Block::ColorPickerBox { rect, .. }
        | Block::ResSelect { rect, .. }
        | Block::SelectRow { rect, .. }
        | Block::MonitorArrange { rect }
        | Block::AboutHero { rect }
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
            PAGE_NETWORK => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.network.section", "Connection Status"),
                    Some(self.loc.tr(
                        "settings.network.subtitle",
                        "Live connection status from the Artan network stack",
                    )),
                );
                let lines = self.net_info_lines();
                let h = 38 + lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, h),
                    title: self.loc.tr("settings.network.adapter", "Network Adapter"),
                    icon: IconId::Network,
                    lines,
                });
                y += h + BLOCK_GAP;

                let wifi_on = self.get("wifi") == "true";
                let cur_ssid = self.get("wifi_ssid");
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
                    self.loc.tr("settings.network.wifi_adapter", "Wi-Fi Wireless Adapter"),
                    wifi_desc,
                    IconId::Wifi,
                    wifi_on,
                    PageAction::Command(String::from(if wifi_on { "wifi off" } else { "wifi on" })),
                );

                let wrect = Rect::new(x, y, w, CHOICE_H);
                let wlabels = vec![
                    String::from("Artan-5G"),
                    String::from("Artan-Office"),
                    String::from("Artan-Guest"),
                ];
                let wsel = vec![
                    wifi_on && cur_ssid == "Artan-5G",
                    wifi_on && cur_ssid == "Artan-Office",
                    wifi_on && cur_ssid == "Artan-Guest",
                ];
                let wvars = vec![ButtonVariant::Standard; 3];
                let wids = [ID_WIFI_P1, ID_WIFI_P2, ID_WIFI_P3];
                let wacts = vec![
                    PageAction::Command(String::from("wifi connect Artan-5G")),
                    PageAction::Command(String::from("wifi connect Artan-Office")),
                    PageAction::Command(String::from("wifi connect Artan-Guest")),
                ];
                let wopts = choice_option_rects(wrect, 3, &wlabels, &wsel, &wvars, wacts, &wids);
                push_choice(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.network.profiles", "Saved Wireless Networks"),
                    self.loc.tr(
                        "settings.network.profiles_desc",
                        "Switch wireless profile or reconnect instantly",
                    ),
                    IconId::Wifi,
                    wopts,
                );

                let drect = Rect::new(x, y, w, CHOICE_H);
                let dlabels = vec![
                    self.loc.tr("settings.network.dhcp", "Renew DHCP"),
                    self.loc.tr("settings.network.ping", "Ping Gateway"),
                    self.loc.tr("settings.network.ntp", "Sync NTP Clock"),
                ];
                let dsel = vec![false; 3];
                let dvars = vec![
                    ButtonVariant::Primary,
                    ButtonVariant::Standard,
                    ButtonVariant::Standard,
                ];
                let dids = [ID_NET_DHCP, ID_NET_PING, ID_NET_NTP];
                let dacts = vec![
                    PageAction::Command(String::from("dhcp")),
                    PageAction::Command(String::from("ping 10.0.2.2")),
                    PageAction::Command(String::from("ntp")),
                ];
                let dopts = choice_option_rects(drect, 3, &dlabels, &dsel, &dvars, dacts, &dids);
                push_choice(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.network.diag", "Network Diagnostics & Tools"),
                    self.loc.tr(
                        "settings.network.diag_desc",
                        "Lease IPv4 via DHCP, test ICMP gateway reachability, or sync SNTP",
                    ),
                    IconId::Network,
                    dopts,
                );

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
                    IconId::Network,
                    self.loc.tr("settings.action.refresh", "Refresh"),
                    ButtonVariant::Standard,
                    PageAction::RefreshHw,
                );
            }
            PAGE_BLUETOOTH => {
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
                let is_on = self.bluetooth_on();
                push_toggle(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_BT_ON,
                    self.loc.tr("settings.bluetooth.power", "Adapter Power"),
                    self.loc.tr(
                        "settings.bluetooth.power_desc",
                        "Enable or disable the Bluetooth controller",
                    ),
                    IconId::Bluetooth,
                    is_on,
                    PageAction::Command(String::from(if is_on { "bt off" } else { "bt on" })),
                );

                let disc = self.get("bt_disc") == "true";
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

                let prect = Rect::new(x, y, w, CHOICE_H);
                let plabels = vec![
                    String::from("Artan-Headset"),
                    String::from("Artan-Mouse"),
                    String::from("Artan-Speaker"),
                ];
                let psel = vec![false; 3];
                let pvars = vec![ButtonVariant::Standard; 3];
                let pids = [ID_BT_PAIR1, ID_BT_PAIR2, ID_BT_PAIR3];
                let pacts = vec![
                    PageAction::Command(String::from("bt pair Artan-Headset")),
                    PageAction::Command(String::from("bt pair Artan-Mouse")),
                    PageAction::Command(String::from("bt pair Artan-Speaker")),
                ];
                let popts = choice_option_rects(prect, 3, &plabels, &psel, &pvars, pacts, &pids);
                push_choice(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.bluetooth.quick_pair", "Quick Pair Peripheral"),
                    self.loc.tr(
                        "settings.bluetooth.quick_pair_desc",
                        "Pair and connect a Bluetooth audio or HID device",
                    ),
                    IconId::Bluetooth,
                    popts,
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
                    IconId::Bluetooth,
                    self.loc.tr("settings.action.refresh", "Refresh"),
                    ButtonVariant::Standard,
                    PageAction::RefreshHw,
                );
            }
            PAGE_DISPLAY => {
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
                let lines = self.display_info_lines();
                let h = 38 + lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, h),
                    title: self.loc.tr("settings.display.current", "Current Display Output"),
                    icon: IconId::Display,
                    lines,
                });
                y += h + BLOCK_GAP;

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
            }
            PAGE_SOUND => {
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
                    self.loc.tr("settings.action.refresh", "Refresh"),
                ];
                let selected = vec![false; 4];
                let variants = vec![
                    ButtonVariant::Primary,
                    ButtonVariant::Standard,
                    ButtonVariant::Standard,
                    ButtonVariant::Subtle,
                ];
                let ids = [ID_AUD_CHIME, ID_AUD_BELL, ID_AUD_BASS, ID_REFRESH_HW];
                let actions = vec![
                    PageAction::AudioChime,
                    PageAction::AudioTone(660, 160),
                    PageAction::AudioTone(220, 220),
                    PageAction::RefreshHw,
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
            }
            PAGE_MOUSE => {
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

                let mspeed = self.get_i32("mouse_speed", 100).clamp(50, 200);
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
                    IconId::Mouse,
                    self.loc.tr("settings.action.refresh", "Refresh"),
                    ButtonVariant::Standard,
                    PageAction::RefreshHw,
                );
            }
            PAGE_POWER => {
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

                let bat_pct = self.get_i32("battery_pct", 100).clamp(0, 100) as u8;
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
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_PWR_PROF,
                    self.loc.tr("settings.power.profile", "Power Profile"),
                    self.loc.tr(
                        "settings.power.profile_desc",
                        "Choose how the kernel balances performance and efficiency",
                    ),
                    IconId::Cpu,
                    vec![
                        self.loc.tr("settings.power.profile_performance", "Performance"),
                        self.loc.tr("settings.power.profile_balanced", "Balanced"),
                        self.loc.tr("settings.power.profile_saver", "Power Saver"),
                    ],
                    Some(p_sel),
                    vec![
                        PageAction::Command(String::from("power performance")),
                        PageAction::Command(String::from("power balanced")),
                        PageAction::Command(String::from("power powersaver")),
                    ],
                );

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

                let lines = self.power_info_lines();
                let h = 38 + lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, h),
                    title: self.loc.tr("settings.power.telemetry", "Battery & Power Telemetry"),
                    icon: IconId::Battery,
                    lines,
                });
                y += h + BLOCK_GAP;

                let prect = Rect::new(x, y, w, CHOICE_H);
                let plabels = vec![
                    self.loc.tr("settings.system.lock", "Lock Screen"),
                    self.loc.tr("settings.power.reboot", "Restart"),
                    self.loc.tr("settings.power.shutdown", "Shut Down"),
                ];
                let psel = vec![false; 3];
                let pvars = vec![
                    ButtonVariant::Standard,
                    ButtonVariant::Operator,
                    ButtonVariant::Danger,
                ];
                let pids = [ID_PWR_LOCK, ID_PWR_REBOOT, ID_PWR_SHUTDOWN];
                let pacts = vec![
                    PageAction::Command(String::from("lock")),
                    PageAction::Command(String::from("reboot")),
                    PageAction::Command(String::from("shutdown")),
                ];
                let popts = choice_option_rects(prect, 3, &plabels, &psel, &pvars, pacts, &pids);
                push_choice(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.power.actions", "System Power Actions"),
                    self.loc.tr(
                        "settings.power.actions_desc",
                        "Lock, restart, or safely flush buffers and power off Artan OS",
                    ),
                    IconId::PowerOff,
                    popts,
                );
            }
            PAGE_STORAGE => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.storage.section", "Storage & Volumes"),
                    Some(self.loc.tr(
                        "settings.storage.subtitle",
                        "Block devices, mounted filesystems, and Trash cleanup",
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

                let trash_desc = format!(
                    "{} {} ({} KiB)",
                    self.trash_items,
                    self.loc.tr("settings.storage.trash_items", "item(s) in Trash"),
                    (self.trash_bytes + 1023) / 1024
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

                let srect = Rect::new(x, y, w, CHOICE_H);
                let slabels = vec![
                    self.loc.tr("settings.storage.sync_btn", "Flush Cache"),
                    self.loc.tr("settings.storage.fsck_btn", "Verify FS (fsck)"),
                    self.loc.tr("settings.storage.open_fm", "File Manager"),
                ];
                let ssel = vec![false; 3];
                let svars = vec![
                    ButtonVariant::Standard,
                    ButtonVariant::Standard,
                    ButtonVariant::Primary,
                ];
                let sids = [ID_STOR_SYNC, ID_STOR_FSCK, ID_STOR_OPEN_FM];
                let sacts = vec![
                    PageAction::Command(String::from("sync")),
                    PageAction::Command(String::from("fsck")),
                    PageAction::Command(String::from("open files")),
                ];
                let sopts = choice_option_rects(srect, 3, &slabels, &ssel, &svars, sacts, &sids);
                push_choice(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.storage.maint", "Storage Maintenance"),
                    self.loc.tr(
                        "settings.storage.maint_desc",
                        "Sync dirty blocks, audit FAT32/AFS volumes, or browse files",
                    ),
                    IconId::Disk,
                    sopts,
                );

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
                    IconId::Disk,
                    self.loc.tr("settings.action.refresh", "Refresh"),
                    ButtonVariant::Standard,
                    PageAction::RefreshHw,
                );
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
                    None,
                    vec![
                        PageAction::Command(String::from("start panel")),
                        PageAction::Command(String::from("start fullscreen")),
                    ],
                );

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
                    None,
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
                    ID_QUICK_DND,
                    self.loc.tr("settings.quick.dnd", "Do Not Disturb"),
                    self.loc.tr(
                        "settings.quick.dnd_desc",
                        "Toggle Do Not Disturb to silence incoming notifications",
                    ),
                    IconId::Moon,
                    self.loc.tr("settings.action.toggle", "Toggle"),
                    ButtonVariant::Standard,
                    PageAction::DndToggle,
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
                let lines = vec![self.status.clone()];
                let h = 38 + 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, h),
                    title: self.loc.tr("settings.quick.last_response", "Last Shell Response"),
                    icon: IconId::Info,
                    lines,
                });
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
                    self.loc.tr("settings.language.section", "Language & Region"),
                    Some(subtitle),
                );
                let count = self.locales.len().clamp(1, 4);
                let labels: Vec<String> = self
                    .locales
                    .iter()
                    .take(count)
                    .map(|l| l.name.clone())
                    .collect();
                let mut selected = Vec::with_capacity(count);
                let mut ids = Vec::with_capacity(count);
                let mut actions = Vec::with_capacity(count);
                for i in 0..count {
                    if let Some(info) = self.locales.get(i) {
                        selected.push(locale_eq(cur_lang, &info.code));
                    } else {
                        selected.push(false);
                    }
                    ids.push(ID_LANG_BASE + i as WidgetId);
                    actions.push(PageAction::SetLang(i));
                }
                let labels_use = if labels.is_empty() {
                    vec![String::from("English")]
                } else {
                    labels
                };
                let variants = vec![ButtonVariant::Standard; labels_use.len()];
                let rect = Rect::new(x, y, w, CHOICE_H);
                let opts = choice_option_rects(
                    rect,
                    labels_use.len(),
                    &labels_use,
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
                    self.loc.tr("settings.language.select", "Available Languages"),
                    self.loc.tr(
                        "settings.system.language_desc",
                        "Select the active system language for Artan OS and applications",
                    ),
                    IconId::Globe,
                    opts,
                );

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
                    kind: SelectKind::Timezone,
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
                let labels = vec![
                    self.loc.tr("settings.system.kbd_trq", "Turkish Q"),
                    self.loc.tr("settings.system.kbd_trf", "Turkish F"),
                    self.loc.tr("settings.system.kbd_us", "US QWERTY"),
                ];
                let cur_kbd_l = cur_kbd.to_ascii_lowercase();
                let sel = if cur_kbd_l == "trf" || cur_kbd_l.contains("turkish f") {
                    1
                } else if cur_kbd_l == "us" || cur_kbd_l.contains("us qwerty") {
                    2
                } else {
                    0
                };
                let actions = vec![
                    PageAction::Command(String::from("kbd trq")),
                    PageAction::Command(String::from("kbd trf")),
                    PageAction::Command(String::from("kbd us")),
                ];
                push_segmented(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_SEG_KBD,
                    self.loc.tr("settings.keyboard.select", "Active Layout"),
                    self.loc.tr(
                        "settings.system.keyboard_desc",
                        "Choose the keyboard layout for the active session",
                    ),
                    IconId::Keyboard,
                    labels,
                    Some(sel),
                    actions,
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
                    self.loc.tr("settings.fonts.section", "System Typography"),
                    Some(subtitle),
                );

                let f_h = 70;
                let f_rect = Rect::new(x, y, w, f_h);
                let f_sel_w = 232;
                let f_sel_rect = Rect::new(
                    f_rect.right() - 14 - f_sel_w,
                    f_rect.y + (f_h - 38) / 2,
                    f_sel_w,
                    38,
                );
                blocks.push(Block::SelectRow {
                    rect: f_rect,
                    select_rect: f_sel_rect,
                    kind: SelectKind::Font,
                    title: self.loc.tr("settings.fonts.family", "Font Family & Weight"),
                    desc: self.loc.tr(
                        "settings.fonts.family_desc",
                        "Select the active Artan Sans TrueType weight across the desktop",
                    ),
                    icon: IconId::Font,
                });
                y += f_h + BLOCK_GAP;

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
                let uname = self.get("user");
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
                        "{}: {}  ({})",
                        self.loc.tr("settings.users.account", "Account"),
                        uname,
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
            PAGE_RECOVERY => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.recovery.section", "Kernel Recovery & Security"),
                    Some(self.loc.tr(
                        "settings.recovery.subtitle",
                        "Hardware isolation, package verification, and recovery boot controls",
                    )),
                );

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
        if self.font_select.open {
            for block in &blocks {
                if let Block::SelectRow { select_rect, kind: SelectKind::Font, .. } = block {
                    let (consumed, picked) =
                        self.font_select
                            .interact(*select_rect, FONT_FAMILIES.len(), bounds, ev);
                    if let Some(idx) = picked {
                        if let Some(&(fid, _)) = FONT_FAMILIES.get(idx) {
                            self.execute_action(win, PageAction::Command(format!("font set {}", fid)));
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
                if let Block::SelectRow { select_rect, kind: SelectKind::Timezone, .. } = block {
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
                Block::SelectRow {
                    select_rect,
                    kind,
                    ..
                } => {
                    let s_vis = intersect_rect(*select_rect, vp);
                    if s_vis.w > 0 && s_vis.h > 12 {
                        match *kind {
                            SelectKind::Font => {
                                let (dirty, picked) = self.font_select.interact(
                                    *select_rect,
                                    FONT_FAMILIES.len(),
                                    bounds,
                                    ev,
                                );
                                if let Some(idx) = picked {
                                    if let Some(&(fid, _)) = FONT_FAMILIES.get(idx) {
                                        clicked = Some(PageAction::Command(format!("font set {}", fid)));
                                    }
                                } else if dirty {
                                    return true;
                                }
                            }
                            SelectKind::Timezone => {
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
                self.status = format!(
                    "{} ({})",
                    self.loc.tr("settings.storage.trash_emptied", "Trash emptied"),
                    removed
                );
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
            let sub_title = match self.sub_screen {
                SubScreen::HardwareSpecs => self.loc.tr("settings.about.hw_section", "Hardware Specifications"),
                SubScreen::None => category_title(&self.loc, self.page),
            };
            let crumb = format!("{}  /  {}", category_title(&self.loc, self.page), sub_title);
            let toggle_lbl = if self.sub_hide_sidebar {
                self.loc.tr("settings.subpage.show_sidebar", "Show Sidebar")
            } else {
                self.loc.tr("settings.subpage.hide_sidebar", "Hide Sidebar")
            };
            let sp = SubPage::new(ID_SUB_BACK, &sub_title)
                .breadcrumb(&crumb)
                .icon(IconId::Cpu)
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
            let mut accent_theme = *theme;
            accent_theme.accent = accent;
            draw_icon(canvas, &accent_theme, icon, tile.x + 12, tile.y + 12, 20, 255);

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
        let mut open_font_anchor: Option<Rect> = None;
        let mut open_tz_anchor: Option<Rect> = None;
        for block in &blocks {
            match block {
                Block::ResSelect { select_rect, .. } if self.res_select.open => {
                    open_res_anchor = Some(*select_rect);
                }
                Block::SelectRow {
                    select_rect,
                    kind: SelectKind::Font,
                    ..
                } if self.font_select.open => {
                    open_font_anchor = Some(*select_rect);
                }
                Block::SelectRow {
                    select_rect,
                    kind: SelectKind::Timezone,
                    ..
                } if self.tz_select.open => {
                    open_tz_anchor = Some(*select_rect);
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
        if let Some(anchor) = open_font_anchor {
            let labels: Vec<String> = FONT_FAMILIES.iter().map(|(_, n)| String::from(*n)).collect();
            self.font_select
                .draw_popup(canvas, theme, anchor, &labels, popup_bounds);
        }
        if let Some(anchor) = open_tz_anchor {
            let labels: Vec<String> = TZ_CHOICES.iter().map(|(_, n)| String::from(*n)).collect();
            self.tz_select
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
                draw_icon(
                    canvas,
                    theme,
                    *icon,
                    tile.x + (30 - 18) / 2,
                    tile.y + (30 - 18) / 2,
                    18,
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
                draw_icon(canvas, theme, *icon, tile.x + 6, tile.y + 6, 18, 255);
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
                kind,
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
                match *kind {
                    SelectKind::Font => {
                        let cur = FONT_FAMILIES
                            .get(self.font_select.selected)
                            .map(|(_, n)| *n)
                            .unwrap_or("Artan Sans Regular");
                        self.font_select
                            .draw_header(canvas, theme, *select_rect, cur, sel_hov);
                    }
                    SelectKind::Timezone => {
                        let cur = TZ_CHOICES
                            .get(self.tz_select.selected)
                            .map(|(_, n)| *n)
                            .unwrap_or("UTC+03:00 (Istanbul)");
                        self.tz_select
                            .draw_header(canvas, theme, *select_rect, cur, sel_hov);
                    }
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
                draw_icon(canvas, theme, IconId::ArtanLogo, badge.x + 12, badge.y + 12, 32, 255);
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
                draw_icon(canvas, theme, IconId::Sparkles, badge.x + 10, badge.y + 10, 20, 255);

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
                canvas.fill_rounded_rect(tile, 10, theme.accent.with_alpha(34));
                canvas.stroke_rounded_rect(tile, 10, theme.accent.with_alpha(66));
                draw_icon(
                    canvas,
                    theme,
                    *icon,
                    tile.x + (32 - 18) / 2,
                    tile.y + (32 - 18) / 2,
                    18,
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
                draw_icon(canvas, theme, *icon, rect.x + 14, rect.y + 11, 18, 245);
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

fn b_is_in_layout(rect: &Rect) -> bool {
    rect.w > 0 && rect.h > 0
}
