//! # Declarative Settings Page Block Models & Layout Helpers (`src/models/blocks.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan_ui::{
    option_list_height, ButtonVariant, Canvas, Color, IconId, Rect, WidgetId,
};

use crate::models::settings_model::*;

pub(crate) const BLOCK_GAP: i32 = 8;
pub(crate) const ROW_H: i32 = 66;
pub(crate) const BUTTON_W: i32 = 132;
pub(crate) const CHOICE_H: i32 = 92;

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
    NavigatePage(usize),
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
    OpenAppPermissions(String),
    ToggleAppCap(String, String, bool),
    ResetSingleAppPerms(String),
    OpenWifiNetworkDetail(String),
    WifiAddPrompt,
    WifiForgetConfirm(String),
    HotspotEditSsidPrompt,
    HotspotEditPassPrompt,
    BackupRefresh,
    BackupSetScope(bool),
    BackupCreatePrompt,
    BackupOpenSnapshot(String),
    BackupRestorePrompt(String),
    BackupDeletePrompt(String),
    BackupRepairPrompt,
    BackupResetSoftPrompt,
    BackupResetFullPrompt,
    BackupCancelPending,
    UpdateRefresh,
    UpdateCheck,
    UpdateDownload,
    UpdateInstallRebootPrompt,
    UpdateCancelPrompt,
    UpdateStageLocalPrompt,
    UpdateSetChannel(String),
    UpdateEditUrlPrompt,
    UpdateToggleAutoCheck(bool),
    UpdateToggleAutoBackup(bool),
}

pub(crate) const FONT_FAMILIES: [(&str, &str); 5] = [
    ("artan", "Artan Sans Regular"),
    ("artan-light", "Artan Sans Light"),
    ("artan-medium", "Artan Sans Medium"),
    ("artan-semibold", "Artan Sans SemiBold"),
    ("artan-bold", "Artan Sans Bold"),
];

pub(crate) const TZ_CHOICES: [(&str, &str); 7] = [
    ("-8", "UTC-08:00 (Pacific)"),
    ("-5", "UTC-05:00 (New York)"),
    ("0", "UTC+00:00 (London / UTC)"),
    ("+1", "UTC+01:00 (Berlin / CET)"),
    ("+3", "UTC+03:00 (Istanbul)"),
    ("+5:30", "UTC+05:30 (New Delhi)"),
    ("+9", "UTC+09:00 (Tokyo)"),
];

pub(crate) struct ChoiceOption {
    pub(crate) id: WidgetId,
    pub(crate) rect: Rect,
    pub(crate) label: String,
    pub(crate) variant: ButtonVariant,
    pub(crate) action: PageAction,
}

pub(crate) struct ListEntry {
    pub(crate) id: WidgetId,
    pub(crate) title: String,
    pub(crate) subtitle: String,
    pub(crate) badge: String,
    pub(crate) icon: Option<IconId>,
    pub(crate) selected: bool,
    pub(crate) action: PageAction,
}

pub(crate) struct HeroAction {
    pub(crate) id: WidgetId,
    pub(crate) rect: Rect,
    pub(crate) icon: IconId,
    pub(crate) label: String,
    pub(crate) variant: ButtonVariant,
    pub(crate) disabled: bool,
    pub(crate) action: PageAction,
}

pub(crate) struct DetailRow {
    pub(crate) label: String,
    pub(crate) value: String,
    pub(crate) value_accent: Option<Color>,
}

pub(crate) struct CardInlineBtn {
    pub(crate) id: WidgetId,
    pub(crate) rect: Rect,
    pub(crate) label: String,
    pub(crate) variant: ButtonVariant,
    pub(crate) action: PageAction,
}

pub(crate) struct ActionGroupRow {
    pub(crate) id: WidgetId,
    pub(crate) row_rect: Rect,
    pub(crate) title: String,
    pub(crate) desc: String,
    pub(crate) stat_label: String,
    pub(crate) stat_color: Option<Color>,
    pub(crate) action: PageAction,
}

pub(crate) enum Block {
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
        app_icon: bool,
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
        action: PageAction,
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
        actions: Vec<HeroAction>,
    },
    DetailCard {
        rect: Rect,
        rows: Vec<DetailRow>,
        buttons: Vec<CardInlineBtn>,
    },
    ActionGroupCard {
        rect: Rect,
        rows: Vec<ActionGroupRow>,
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

pub(crate) fn block_rect(block: &Block) -> Rect {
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
        | Block::DetailCard { rect, .. }
        | Block::ActionGroupCard { rect, .. }
        | Block::SubNavRow { rect, .. }
        | Block::DeveloperCredits { rect, .. }
        | Block::AiNotice { rect }
        | Block::QuickSettingsConfig { rect, .. }
        | Block::Meter { rect, .. }
        | Block::Info { rect, .. }
        | Block::Note { rect, .. } => *rect,
    }
}

pub(crate) fn block_matches(block: &Block, query: &str) -> bool {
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
        Block::AppHero {
            name,
            app_id,
            actions,
            ..
        } => hit(name) || hit(app_id) || actions.iter().any(|a| hit(&a.label)),
        Block::DetailCard { rows, buttons, .. } => {
            rows.iter().any(|r| hit(&r.label) || hit(&r.value))
                || buttons.iter().any(|b| hit(&b.label))
        }
        Block::ActionGroupCard { rows, .. } => rows
            .iter()
            .any(|r| hit(&r.title) || hit(&r.desc) || hit(&r.stat_label)),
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

pub(crate) const INFO_LBL_MAX_W: i32 = 142;
pub(crate) const INFO_VAL_OFFSET: i32 = 148;

pub(crate) enum InfoGridRow {
    Pair {
        l_key: String,
        l_val: String,
        r_key: String,
        r_val: String,
    },
    SingleKv {
        key: String,
        val: String,
    },
    Plain(String),
}

fn split_kv_segment(seg: &str) -> Option<(String, String)> {
    let s = seg.trim();
    if s.is_empty() || s.starts_with('[') || s.starts_with('/') || s.starts_with('-') || s.starts_with('•') {
        return None;
    }
    if let Some(idx) = s.find(':') {
        let k = s[..idx].trim();
        let v = s[idx + 1..].trim();
        let valid_key = !k.is_empty()
            && k.len() <= 26
            && !v.is_empty()
            && !k.contains('[')
            && !k.contains(']')
            && !k.contains('(')
            && !k.contains(')')
            && !k.contains('/')
            && !(k.len() == 2 && k.chars().all(|c| c.is_ascii_hexdigit()));
        if valid_key {
            return Some((String::from(k), String::from(v)));
        }
    }
    if let Some(eq) = s.find('=') {
        let k = s[..eq].trim();
        let v = s[eq + 1..].trim();
        let valid_key = !k.is_empty()
            && k.len() <= 22
            && !v.is_empty()
            && !k.contains(' ')
            && !k.contains('[')
            && !k.contains(']')
            && !k.contains('(')
            && !k.contains(')')
            && !k.contains('/')
            && !v.contains('=');
        if valid_key {
            return Some((String::from(k), String::from(v)));
        }
    }
    None
}

/// Parses raw/pipe-delimited telemetry lines into structured 2-column KV pairs and full-width rows.
pub(crate) fn parse_info_rows(lines: &[String], card_w: i32) -> Vec<InfoGridRow> {
    enum RawItem {
        Kv(String, String),
        Plain(String),
    }
    let mut items: Vec<RawItem> = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.contains('|')
            && !trimmed.starts_with('[')
            && !trimmed.starts_with('/')
            && !trimmed.starts_with('-')
        {
            let parts: Vec<&str> = trimmed.split('|').collect();
            let any_kv = parts.iter().any(|p| split_kv_segment(p).is_some());
            if any_kv {
                let mut emitted_from_line = false;
                for p in parts {
                    if let Some((k, v)) = split_kv_segment(p) {
                        if k == "IPv4" {
                            if let Some((ip_p, mask_p)) = v.split_once(" / ") {
                                items.push(RawItem::Kv(
                                    String::from("IPv4 Address"),
                                    String::from(ip_p.trim()),
                                ));
                                items.push(RawItem::Kv(
                                    String::from("Subnet Mask"),
                                    String::from(mask_p.trim()),
                                ));
                                emitted_from_line = true;
                                continue;
                            }
                        }
                        items.push(RawItem::Kv(k, v));
                        emitted_from_line = true;
                    } else if !p.trim().is_empty() {
                        let frag = p.trim();
                        if emitted_from_line {
                            if let Some(RawItem::Kv(_, prev_v)) = items.last_mut() {
                                prev_v.push_str(" · ");
                                prev_v.push_str(frag);
                                continue;
                            }
                        }
                        items.push(RawItem::Plain(String::from(frag)));
                        emitted_from_line = true;
                    }
                }
                continue;
            }
        }
        if let Some((k, v)) = split_kv_segment(trimmed) {
            items.push(RawItem::Kv(k, v));
        } else {
            items.push(RawItem::Plain(String::from(trimmed)));
        }
    }

    let two_col = card_w >= 460;
    let col_w = ((card_w - 60) / 2).max(160);
    let max_lbl_w = INFO_LBL_MAX_W;
    let max_val_w = (col_w - INFO_VAL_OFFSET).max(100);

    let mut rows: Vec<InfoGridRow> = Vec::new();
    let mut pending: Option<(String, String)> = None;

    for item in items {
        match item {
            RawItem::Kv(k, v) => {
                let k_px = Canvas::measure_text(&format!("{}:", k), 1);
                let v_px = Canvas::measure_text(&v, 1);
                let compact = two_col && k_px <= max_lbl_w && v_px <= max_val_w;
                if compact {
                    if let Some((lk, lv)) = pending.take() {
                        rows.push(InfoGridRow::Pair {
                            l_key: lk,
                            l_val: lv,
                            r_key: k,
                            r_val: v,
                        });
                    } else {
                        pending = Some((k, v));
                    }
                } else {
                    if let Some((lk, lv)) = pending.take() {
                        rows.push(InfoGridRow::SingleKv { key: lk, val: lv });
                    }
                    rows.push(InfoGridRow::SingleKv { key: k, val: v });
                }
            }
            RawItem::Plain(text) => {
                if let Some((lk, lv)) = pending.take() {
                    rows.push(InfoGridRow::SingleKv { key: lk, val: lv });
                }
                rows.push(InfoGridRow::Plain(text));
            }
        }
    }
    if let Some((lk, lv)) = pending.take() {
        rows.push(InfoGridRow::SingleKv { key: lk, val: lv });
    }
    rows
}

/// Computes the exact pixel height for a spacious 2-column `Block::Info` card.
pub(crate) fn info_card_height(title: &str, lines: &[String], card_w: i32) -> i32 {
    let header_h = if title.is_empty() { 14 } else { 48 };
    let row_count = parse_info_rows(lines, card_w).len().max(1) as i32;
    header_h + row_count * 28 + 12
}

/// Pushes a structured 2-column `Block::Info` card with exact computed height.
pub(crate) fn push_info_card(
    blocks: &mut Vec<Block>,
    x: i32,
    w: i32,
    y: &mut i32,
    title: String,
    icon: IconId,
    lines: Vec<String>,
) {
    let h = info_card_height(&title, &lines, w);
    blocks.push(Block::Info {
        rect: Rect::new(x, *y, w, h),
        title,
        icon,
        lines,
    });
    *y += h + BLOCK_GAP;
}

pub(crate) fn push_section(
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
pub(crate) fn push_toggle(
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
        app_icon: false,
        checked,
        action,
    });
    *y += ROW_H + BLOCK_GAP;
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_app_toggle(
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
        app_icon: true,
        checked,
        action,
    });
    *y += ROW_H + BLOCK_GAP;
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_button(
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
pub(crate) fn push_segmented(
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
pub(crate) fn push_slider(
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

pub(crate) fn push_choice(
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

pub(crate) fn push_option_list(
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
pub(crate) fn choice_option_rects(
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

pub(crate) fn fallback_lines(loc: &libartan::locale::LocaleCatalog, key: &str, def: &str) -> Vec<String> {
    vec![loc.tr(key, def)]
}

pub(crate) fn compact_str(lines: &[String], limit: usize) -> Vec<String> {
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


pub(crate) fn b_is_in_layout(rect: &Rect) -> bool {
    rect.w > 0 && rect.h > 0
}
