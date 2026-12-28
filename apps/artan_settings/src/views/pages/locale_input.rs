//! Language, Keyboard & Fonts settings page builders.

use super::*;

impl SettingsWindow {
    pub(super) fn build_locale_input_page(&self, page: usize, blocks_out: &mut Vec<Block>, x: i32, w: i32, y_out: &mut i32) {
        let mut blocks = core::mem::take(blocks_out);
        let mut y = *y_out;
        match page {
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
            _ => {}
        }
        *blocks_out = blocks;
        *y_out = y;
    }
}
