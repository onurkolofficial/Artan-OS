//! # Declarative Settings Page Block Models & Layout Helpers (`src/models/blocks.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan_ui::{
    option_list_height, ButtonVariant, Color, IconId, Rect, WidgetId,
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
