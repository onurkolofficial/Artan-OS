//! Declarative category-page content: settings blocks, rendering, search filtering, and actions.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::locale_eq;
use libartan::{audio_play_tone, uptime_ms};
use libartan_ui::{
    draw_button, draw_card, draw_icon, draw_option_row, draw_progress_bar, draw_section_header,
    draw_segmented_control, draw_slider, ButtonVariant, Canvas, Color, GridAction, IconId,
    PointerEvent, Rect, SegmentedControl, Slider, Theme, WidgetId,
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
    AudioVol(i32),
    AudioMute,
    AudioChime,
    RefreshHw,
    SetLang(usize),
    OpenQuick,
    OpenNotifications,
    DndToggle,
    NotificationsClear,
}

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
    MonitorArrange {
        rect: Rect,
    },
    AboutHero {
        rect: Rect,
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
        | Block::MonitorArrange { rect }
        | Block::AboutHero { rect }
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
        Block::MonitorArrange { .. } => {
            hit("monitor") || hit("ekran") || hit("mirror") || hit("extend") || hit("yansit") || hit("genislet")
        }
        Block::AboutHero { .. } => hit("artan") || hit("about") || hit("hakkinda") || hit("version") || hit("surum"),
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
        let sb = self.sidebar_rect();
        let x = sb.right() + 14;
        let y = CSD_HEADER_H + 8;
        let w = (self.width - x - 14).max(180);
        let h = (self.height - y - 34).max(120);
        Rect::new(x, y, w, h)
    }

    pub(crate) fn page_viewport_rect(&self) -> Rect {
        let content = self.page_content_rect();
        Rect::new(
            content.x + 14,
            content.y + 78,
            (content.w - 28).max(120),
            (content.h - 92).max(60),
        )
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
        self.display_contains("NightLight=ON")
            || self.display_contains("Night Light: ON")
            || self.display_contains("Night Light: true")
    }

    fn bluetooth_on(&self) -> bool {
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
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    String::new(),
                    None,
                );
                let note = self.loc.tr(
                    "settings.network.hint",
                    "Ethernet, Wi-Fi and IP configuration are reported live by the kernel network driver.",
                );
                blocks.push(Block::Note {
                    rect: Rect::new(x, y, w, 24),
                    text: note,
                });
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
                let lines = self.bt_info_lines();
                let h = 38 + lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, h),
                    title: self.loc.tr("settings.bluetooth.adapter", "Bluetooth HCI"),
                    icon: IconId::Bluetooth,
                    lines,
                });
                y += h + BLOCK_GAP;
                let is_on = self.bluetooth_on();
                let labels = vec![
                    self.loc.tr("settings.bluetooth.on", "Turn Bluetooth On"),
                    self.loc.tr("settings.bluetooth.off", "Turn Bluetooth Off"),
                ];
                let selected = vec![is_on, !is_on];
                let variants = vec![ButtonVariant::Standard, ButtonVariant::Standard];
                let rect = Rect::new(x, y, w, CHOICE_H);
                let ids = [ID_BT_ON, ID_BT_OFF];
                let actions = vec![
                    PageAction::Command(String::from("bt on")),
                    PageAction::Command(String::from("bt off")),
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
                    self.loc.tr("settings.bluetooth.power", "Adapter Power"),
                    self.loc.tr(
                        "settings.bluetooth.power_desc",
                        "Enable or disable the Bluetooth controller",
                    ),
                    IconId::Bluetooth,
                    opts,
                );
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

                let rect = Rect::new(x, y, w, CHOICE_H);
                let labels = vec![
                    self.loc.tr("settings.audio.vol_down", "Vol -10%"),
                    self.loc.tr("settings.audio.vol_up", "Vol +10%"),
                    if self.audio_muted {
                        self.loc.tr("settings.audio.unmute", "Unmute")
                    } else {
                        self.loc.tr("settings.audio.mute", "Mute")
                    },
                    self.loc.tr("settings.audio.chime", "Test Chime"),
                ];
                let selected = vec![false; 4];
                let mut variants = vec![ButtonVariant::Standard; 4];
                if self.audio_muted {
                    variants[2] = ButtonVariant::Danger;
                }
                variants[3] = ButtonVariant::Primary;
                let ids = [ID_AUD_VOLDN, ID_AUD_VOLUP, ID_AUD_MUTE, ID_AUD_CHIME];
                let actions = vec![
                    PageAction::AudioVol(-10),
                    PageAction::AudioVol(10),
                    PageAction::AudioMute,
                    PageAction::AudioChime,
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
                    self.loc.tr("settings.audio.controls", "Volume & Output Controls"),
                    self.loc.tr(
                        "settings.audio.controls_desc",
                        "Adjust output volume, mute state or play a test chime",
                    ),
                    IconId::Audio,
                    opts,
                );
                blocks.push(Block::Note {
                    rect: Rect::new(x, y, w, 24),
                    text: self.loc.tr(
                        "settings.audio.hint",
                        "Audio is routed through the kernel Intel HDA / AC'97 DMA driver.",
                    ),
                });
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
                        "HID input devices detected by the Artan kernel",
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
                    IconId::Mouse,
                    self.loc.tr("settings.action.refresh", "Refresh"),
                    ButtonVariant::Standard,
                    PageAction::RefreshHw,
                );
                blocks.push(Block::Note {
                    rect: Rect::new(x, y, w, 24),
                    text: self.loc.tr(
                        "settings.mouse.hint",
                        "Pointer speed and touchpad gestures use the system defaults.",
                    ),
                });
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
                let lines = self.power_info_lines();
                let h = 38 + lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, h),
                    title: self.loc.tr("settings.power.telemetry", "Battery & Power Telemetry"),
                    icon: IconId::Battery,
                    lines,
                });
                y += h + BLOCK_GAP;

                let saver = self.get("power_saver") == "true";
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

                let rect = Rect::new(x, y, w, CHOICE_H);
                let labels = vec![
                    self.loc.tr("settings.power.profile_performance", "Performance"),
                    self.loc.tr("settings.power.profile_balanced", "Balanced"),
                    self.loc.tr("settings.power.profile_saver", "Power Saver"),
                ];
                let cur_profile = self.get("power_profile");
                let selected = vec![
                    cur_profile == "performance",
                    cur_profile == "balanced",
                    cur_profile == "powersaver" || cur_profile == "power_saver" || saver,
                ];
                let variants = vec![ButtonVariant::Standard; 3];
                let ids = [ID_POWER_PERF, ID_POWER_BAL, ID_POWER_SAVE];
                let actions = vec![
                    PageAction::Command(String::from("power performance")),
                    PageAction::Command(String::from("power balanced")),
                    PageAction::Command(String::from("power powersaver")),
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
                    self.loc.tr("settings.power.profile", "Power Profile"),
                    self.loc.tr(
                        "settings.power.profile_desc",
                        "Choose how the kernel balances performance and efficiency",
                    ),
                    IconId::Cpu,
                    opts,
                );
                push_button(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    ID_POWER_REFRESH,
                    self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                    self.loc.tr(
                        "settings.power.refresh_desc",
                        "Re-read battery percentage and power profile telemetry",
                    ),
                    IconId::Battery,
                    self.loc.tr("settings.action.refresh", "Refresh"),
                    ButtonVariant::Standard,
                    PageAction::RefreshHw,
                );
            }
            PAGE_STORAGE => {
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.storage.section", "Storage Devices"),
                    Some(self.loc.tr(
                        "settings.storage.subtitle",
                        "Storage devices and controllers reported by the kernel",
                    )),
                );
                let lines = self.storage_info_lines();
                let h = 38 + lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, h),
                    title: self.loc.tr("settings.storage.devices", "Disks & Volumes"),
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
                        "Re-enumerate AHCI, storage devices and USB controllers",
                    ),
                    IconId::Disk,
                    self.loc.tr("settings.action.refresh", "Refresh"),
                    ButtonVariant::Standard,
                    PageAction::RefreshHw,
                );
                blocks.push(Block::Note {
                    rect: Rect::new(x, y, w, 24),
                    text: self.loc.tr(
                        "settings.storage.hint",
                        "Disk health, partitions and capacity come from the kernel storage stack.",
                    ),
                });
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
            }
            PAGE_QUICK => {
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
                blocks.push(Block::Note {
                    rect: Rect::new(x, y, w, 24),
                    text: self.loc.tr(
                        "settings.language.note",
                        "Language packs are loaded from /System/Languages as .artloc catalogs.",
                    ),
                });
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
                let rect = Rect::new(x, y, w, CHOICE_H);
                let labels = vec![
                    self.loc.tr("settings.system.font_prev", "Previous Font"),
                    self.loc.tr("settings.system.font_next", "Next Font"),
                ];
                let selected = vec![false, false];
                let variants = vec![ButtonVariant::Standard; 2];
                let ids = [ID_FONT_PREV, ID_FONT_NEXT];
                let actions = vec![
                    PageAction::Command(String::from("font prev")),
                    PageAction::Command(String::from("font next")),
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
                    self.loc.tr("settings.fonts.family", "Font Family"),
                    self.loc.tr(
                        "settings.fonts.family_desc",
                        "Cycle the active system font family",
                    ),
                    IconId::Font,
                    opts,
                );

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
            }
            PAGE_USERS => {
                let u_lbl = self.loc.tr_fmt(
                    "settings.system.user",
                    "Active User: {user} ({role})",
                    &[("user", self.get("user")), ("role", self.get("role"))],
                );
                push_section(
                    &mut blocks,
                    x,
                    w,
                    &mut y,
                    self.loc.tr("settings.users.section", "Active Session"),
                    Some(u_lbl),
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
                blocks.push(Block::Note {
                    rect: Rect::new(x, y, w, 24),
                    text: self.loc.tr(
                        "settings.users.note",
                        "Switching users or signing out ends the active session cleanly.",
                    ),
                });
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
                        "Advanced recovery tools for the Artan OS kernel",
                    )),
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
                    ButtonVariant::Subtle,
                    PageAction::Command(String::from("recovery enter")),
                );
                blocks.push(Block::Note {
                    rect: Rect::new(x, y, w, 24),
                    text: self.loc.tr(
                        "settings.recovery.note",
                        "Recovery mode runs before the desktop shell and exposes kernel diagnostics.",
                    ),
                });
            }
            PAGE_ABOUT => {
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
                    let l = self.get("locale");
                    if l.is_empty() { "en-US" } else { l }
                };
                let up_sec = uptime_ms() / 1000;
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

                let mut hw_lines = Vec::new();
                if let Some(cpu_line) = self.hw_tabs.first().and_then(|t| t.first()) {
                    hw_lines.push(cpu_line.clone());
                }
                if let Some(ref snap) = self.sys_snap {
                    let total_mib = snap.total_ram_kib / 1024;
                    let used_mib = snap.used_ram_kib / 1024;
                    let free_mib = snap.total_ram_kib.saturating_sub(snap.used_ram_kib) / 1024;
                    hw_lines.push(format!(
                        "{}: {} MiB / {} MiB ({} MiB free)  |  Heap: {} KiB",
                        self.loc.tr("settings.about.memory", "Memory (RAM)"),
                        used_mib,
                        total_mib,
                        free_mib,
                        snap.heap_used_kib
                    ));
                    hw_lines.push(format!(
                        "{}: {} CPU cores  |  {} tasks  |  {} syscalls",
                        self.loc.tr("settings.about.runtime", "Runtime"),
                        snap.cpu_cores,
                        snap.active_tasks,
                        snap.syscall_count
                    ));
                }
                hw_lines.push(format!(
                    "{}: {} ({} native)",
                    self.loc.tr("settings.about.display", "Display"),
                    self.disp_mon1_res,
                    self.disp_native
                ));
                if let Some(stor) = self.hw_tabs.get(1).and_then(|t| t.first()) {
                    hw_lines.push(stor.clone());
                }
                let hw_h = 38 + hw_lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, hw_h),
                    title: self.loc.tr("settings.about.hw_section", "Hardware Specifications"),
                    icon: IconId::Cpu,
                    lines: hw_lines,
                });
                y += hw_h + BLOCK_GAP;

                let lic_lines = vec![
                    self.loc.tr(
                        "settings.about.lic_line1",
                        "Architecture: Pure Rust #![no_std] + x86_64 Assembly (Zero External Crates)",
                    ),
                    self.loc.tr(
                        "settings.about.lic_line2",
                        "UI Framework: Unified Artan UI Toolkit + Hybrid Ring 3 Desktop Shell",
                    ),
                    self.loc.tr(
                        "settings.about.lic_line3",
                        "License: MIT License — Copyright (c) 2026 Onur (Artan OS Project)",
                    ),
                ];
                let lic_h = 38 + lic_lines.len() as i32 * 18 + 12;
                blocks.push(Block::Info {
                    rect: Rect::new(x, y, w, lic_h),
                    title: self.loc.tr("settings.about.legal_section", "Build & License"),
                    icon: IconId::Info,
                    lines: lic_lines,
                });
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

    pub(crate) fn interact_page(&mut self, ev: PointerEvent) -> bool {
        let page = self.page;
        let vp = self.page_viewport_rect();
        let (_, total_h) = self.build_page_blocks(page, vp, 0);
        self.page_scroll.set_bounds(total_h, vp.h);
        let (blocks, _) = self.build_page_blocks(page, vp, self.page_scroll.offset);

        let mut clicked: Option<PageAction> = None;

        // Handle open Resolution SelectBox popup FIRST so it captures pointer input above all blocks.
        if self.res_select.open {
            for block in &blocks {
                if let Block::ResSelect { select_rect, .. } = block {
                    let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H - 26);
                    let (consumed, picked) =
                        self.res_select
                            .interact(*select_rect, self.disp_modes.len(), bounds, ev);
                    if let Some(idx) = picked {
                        if let Some(mode) = self.disp_modes.get(idx).cloned() {
                            self.execute_action(PageAction::Command(format!("display mode {}", mode)));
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
                        let bounds =
                            Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H - 26);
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
            self.execute_action(action);
            return true;
        }

        let track = Rect::new(vp.right() - 6, vp.y, 6, vp.h);
        self.page_scroll.interact_scrollbar(track, ev)
    }

    pub(crate) fn execute_action(&mut self, action: PageAction) {
        match action {
            PageAction::Command(cmd) => {
                self.apply(&cmd);
                self.handle_action_done();
            }
            PageAction::AudioVol(delta) => {
                self.audio_vol = ((self.audio_vol as i32) + delta).clamp(0, 100) as u8;
                let cmd = format!("audio volume {}", self.audio_vol);
                self.apply(&cmd);
                self.handle_action_done();
            }
            PageAction::AudioMute => {
                self.audio_muted = !self.audio_muted;
                let cmd = if self.audio_muted {
                    "audio mute on"
                } else {
                    "audio mute off"
                };
                self.apply(cmd);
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
        }
    }

    pub(crate) fn draw_page(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        if self.page == PAGE_APPEARANCE && !self.wallpapers_loaded {
            self.ensure_wallpapers_loaded();
        }
        let content = self.page_content_rect();
        draw_card(canvas, theme, content, 14);
        cursor_stroke(canvas, theme, content, 14);

        let title = category_title(&self.loc, self.page);
        let desc = category_desc(&self.loc, self.page);
        let accent = category_accent(theme, self.page);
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

        let vp = self.page_viewport_rect();
        let (_, total_h) = self.build_page_blocks(self.page, vp, 0);
        self.page_scroll.set_bounds(total_h, vp.h);
        let (blocks, _) = self.build_page_blocks(self.page, vp, self.page_scroll.offset);

        canvas.set_clip(Some(vp));
        let mut open_res_anchor: Option<Rect> = None;
        for block in &blocks {
            if let Block::ResSelect { select_rect, .. } = block {
                if self.res_select.open {
                    open_res_anchor = Some(*select_rect);
                }
            }
            let r = block_rect(block);
            if r.bottom() <= vp.y || r.y >= vp.bottom() {
                continue;
            }
            self.draw_block(canvas, theme, block, vp);
        }
        canvas.set_clip(None);

        // Render open SelectBox dropdown popup ABOVE all clipped page cards.
        if let Some(anchor) = open_res_anchor {
            let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H - 26);
            let labels = self.display_mode_labels();
            self.res_select.draw_popup(canvas, theme, anchor, &labels, bounds);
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
