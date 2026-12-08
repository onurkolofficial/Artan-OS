//! # Artan UI Component Studio (`kernel/src/ui/apps/uikit_demo.rs`)
//!
//! Interactive desktop showcase exercising every Phase 7E **Artan UI** widget:
//! - [`TabBar`] (`Form & Girdi` | `Liste & Secim` | `Durum & Efekt`)
//! - [`TextBox`] (editable input, blinking caret, password mask, clear button)
//! - [`CheckBox`] & [`ToggleSwitch`]
//! - [`SelectBox`] (frosted-glass floating dropdown menu with z-order overlay)
//! - [`Button`] (`Primary`, `Secondary`, `Ghost`, `Danger`)
//! - [`ListView`] (scrollable dynamic item list + scrollbar drag + add/remove)
//! - [`Slider`] & [`ProgressBar`] (determinate tones + live animated indeterminate shimmer)

#![allow(non_snake_case)]

use alloc::format;
use alloc::string::String;
use alloc::vec;

use crate::serial_println;
use crate::ui::compositor::Compositor;
use crate::ui::kit::{
    Button, ButtonVariant, Card, CheckBox, Label, Layout, LayoutDirection, ListItem, ListView,
    ProgressBar, ProgressTone, SelectBox, Slider, TabBar, TextBox, TextTone, ToggleSwitch,
    UiContext, WidgetEvent, WidgetId,
};
use crate::ui::lifecycle::{AppContext, AppMouseEvent, DesktopApp};
use crate::ui::theme::{ArtanTheme, Rect};

const ID_TABS: WidgetId = 100;
const ID_TEXTBOX: WidgetId = 110;
const ID_CHK_PASS: WidgetId = 111;
const ID_CHK_SAVE: WidgetId = 112;
const ID_SW_LIVE: WidgetId = 113;
const ID_SELECT: WidgetId = 114;
const ID_BTN_PRIMARY: WidgetId = 120;
const ID_BTN_SECONDARY: WidgetId = 121;
const ID_BTN_GHOST: WidgetId = 122;
const ID_BTN_DANGER: WidgetId = 123;
const ID_LIST_INPUT: WidgetId = 130;
const ID_LIST_ADD: WidgetId = 131;
const ID_LIST_DEL: WidgetId = 132;
const ID_LIST_VIEW: WidgetId = 133;
const ID_SLIDER_MAIN: WidgetId = 140;
const ID_SLIDER_SUB: WidgetId = 141;

const DEMO_TABS: [&str; 3] = ["Form & Girdi", "Liste & Secim", "Durum & Efekt"];
const PROFILE_OPTIONS: [&str; 4] = [
    "Artan UI Standart",
    "Yuksek Kontrast",
    "Kompakt Duzen",
    "Sunum Modu",
];

/// Interactive Phase 7E Artan UI Component Toolkit showcase application.
pub struct UiKitDemoApp {
    instance_index: u32,
    ui: UiContext,
    active_tab: usize,
    name_input: TextBox,
    auto_save: bool,
    live_preview: bool,
    profile_idx: usize,
    click_count: u32,
    status_line: String,
    list_input: TextBox,
    list_view: ListView,
    progress_val: i32,
    secondary_val: i32,
    last_mouse_client: Option<(i32, i32)>,
    client_w: i32,
    client_h: i32,
}

impl UiKitDemoApp {
    /// Creates a new `UiKitDemoApp` preloaded with sample Artan OS components.
    pub fn new(instance_index: u32) -> Self {
        let mut lv = ListView::new(ID_LIST_VIEW);
        lv.set_items(vec![
            ListItem::new("Button (5 Varyant)", "Aktif").accented(),
            ListItem::new("TextBox (Imlec + Kaydirma)", "Klavye"),
            ListItem::new("CheckBox & ToggleSwitch", "Boolean"),
            ListItem::new("SelectBox (Acilir Menu)", "Katman"),
            ListItem::new("Slider (Surekli Surukle)", "Aralik"),
            ListItem::new("ProgressBar (Canli)", "Durum"),
            ListItem::new("TabBar (Sekme Cubugu)", "Gezinme"),
            ListItem::new("ListView (Kaydirma Cubugu)", "Liste"),
            ListItem::new("ArtanTheme (Koyu / Aydinlik)", "Tema"),
            ListItem::new("Animation Engine (Q16)", "50 FPS"),
        ]);
        lv.selected = Some(0);

        Self {
            instance_index,
            ui: UiContext::new(),
            active_tab: 0,
            name_input: TextBox::new(ID_TEXTBOX, "Metin girin (or. Artan OS)...", 48)
                .with_value("Artan UI 7E"),
            auto_save: true,
            live_preview: true,
            profile_idx: 0,
            click_count: 0,
            status_line: String::from("Hazir: Tum Artan UI bilesenleri etkilesimli."),
            list_input: TextBox::new(ID_LIST_INPUT, "Yeni oge adi...", 32),
            list_view: lv,
            progress_val: 68,
            secondary_val: 42,
            last_mouse_client: None,
            client_w: 520,
            client_h: 380,
        }
    }

    fn tab_bar_rect(w: i32) -> Rect {
        Rect::new(8, 8, (w - 16).max(180), 30)
    }

    fn body_rect(w: i32, h: i32) -> Rect {
        Rect::new(8, 46, (w - 16).max(180), (h - 54).max(140))
    }

    fn form_rects(w: i32, h: i32) -> (Rect, Rect, Rect, Rect, Rect, Rect, Rect, Rect) {
        let mut vs = Layout::new(LayoutDirection::Vertical, Self::body_rect(w, h), 8);
        let _ = vs.next(18); // label
        let input_r = vs.next(28);
        let chk_row = vs.next(24);
        let sw_r = vs.next(24);
        let _ = vs.next(18); // select label
        let sel_r = vs.next(28);
        let btn_row = vs.next(30);
        let status_r = vs.remaining();
        (
            input_r,
            Layout::split_equal(LayoutDirection::Horizontal, chk_row, 2, 0, 8),
            Layout::split_equal(LayoutDirection::Horizontal, chk_row, 2, 1, 8),
            sw_r,
            sel_r,
            btn_row,
            status_r,
            Self::body_rect(w, h),
        )
    }

    fn list_rects(w: i32, h: i32) -> (Rect, Rect, Rect, Rect, Rect) {
        let mut vs = Layout::vertical(Self::body_rect(w, h), 8);
        let top_row = vs.next(28);
        let mut hs = Layout::horizontal(top_row, 6);
        let input_w = (top_row.w - 150).max(90);
        let in_r = hs.next(input_w);
        let add_r = hs.next(72);
        let del_r = hs.remaining();
        let footer_h = 26;
        let rem = vs.remaining();
        let list_r = Rect::new(rem.x, rem.y, rem.w, (rem.h - footer_h - 6).max(72));
        let foot_r = Rect::new(rem.x, list_r.bottom() + 6, rem.w, footer_h);
        (in_r, add_r, del_r, list_r, foot_r)
    }

    fn add_list_item(&mut self) {
        let txt = self.list_input.value.trim();
        if txt.is_empty() {
            return;
        }
        let item = ListItem::new(String::from(txt), "Yeni").accented();
        self.list_view.items.push(item);
        let last = self.list_view.items.len() - 1;
        let (_, _, _, lr, _) = Self::list_rects(self.client_w, self.client_h);
        self.list_view.select(last, lr);
        self.list_input.clear();
        serial_println!("[UIKIT] Added ListView item #{} ('{}')", last, self.list_view.items[last].title);
    }
}

impl DesktopApp for UiKitDemoApp {
    fn app_id(&self) -> &'static str {
        "artan.uikit"
    }

    fn default_title(&self) -> &str {
        "Artan UI Bilesen Vitrini"
    }

    fn min_size(&self) -> (i32, i32) {
        (468, 368)
    }

    fn onCreate(&mut self, ctx: &mut AppContext) {
        if self.instance_index > 1 {
            ctx.set_title(format!("Artan UI Bilesen Vitrini #{}", self.instance_index));
        }
        self.ui.set_focus(Some(ID_TEXTBOX));
    }

    fn onPause(&mut self, _ctx: &mut AppContext) {
        self.ui.clear_transient();
    }

    fn onResize(&mut self, _ctx: &mut AppContext, width: i32, height: i32) {
        self.client_w = width;
        self.client_h = height;
    }

    fn onTick(&mut self, _ctx: &mut AppContext, _tick: u64) -> bool {
        // Keep Tab 2 indeterminate shimmer and Tab 0/1 blinking caret smooth
        self.active_tab == 2 || self.ui.is_focused(ID_TEXTBOX) || self.ui.is_focused(ID_LIST_INPUT)
    }

    fn onKey(&mut self, _ctx: &mut AppContext, ch: char) -> bool {
        match self.active_tab {
            0 => {
                let (in_r, _, _, _, sel_r, _, _, _) = Self::form_rects(self.client_w, self.client_h);
                match self.name_input.handle_key(&mut self.ui, in_r, ch) {
                    WidgetEvent::TextChanged => {
                        if self.live_preview {
                            self.status_line = format!("Canli Metin: '{}'", self.name_input.value);
                        }
                        return true;
                    }
                    WidgetEvent::Submitted => {
                        self.status_line = format!("Onaylandi (Enter): '{}'", self.name_input.value);
                        serial_println!("[UIKIT] TextBox submitted: '{}'", self.name_input.value);
                        return true;
                    }
                    ev if ev.is_dirty() => return true,
                    _ => {}
                }
                let sel = SelectBox::new(ID_SELECT, sel_r, &PROFILE_OPTIONS, self.profile_idx);
                match sel.handle_key(&mut self.ui, ch) {
                    WidgetEvent::Selected(idx) => {
                        self.profile_idx = idx;
                        self.status_line = format!("Profil: {}", PROFILE_OPTIONS[idx]);
                        return true;
                    }
                    ev if ev.is_dirty() => return true,
                    _ => {}
                }
            }
            1 => {
                let (in_r, _, _, lr, _) = Self::list_rects(self.client_w, self.client_h);
                match self.list_input.handle_key(&mut self.ui, in_r, ch) {
                    WidgetEvent::Submitted => {
                        self.add_list_item();
                        return true;
                    }
                    ev if ev.is_dirty() => return true,
                    _ => {}
                }
                if self.list_view.handle_key(&self.ui, lr, ch).is_dirty() {
                    return true;
                }
            }
            _ => {
                let mut vs = Layout::vertical(Self::body_rect(self.client_w, self.client_h), 10);
                let s1 = Slider::new(
                    ID_SLIDER_MAIN,
                    vs.next(42),
                    "Ana Ilerleme",
                    0,
                    100,
                    self.progress_val,
                )
                .with_step(5)
                .with_unit("%");
                if let WidgetEvent::ValueChanged(v) = s1.handle_key(&self.ui, ch) {
                    self.progress_val = v;
                    return true;
                }
                let s2 = Slider::new(
                    ID_SLIDER_SUB,
                    vs.next(42),
                    "Ikincil Esik",
                    0,
                    100,
                    self.secondary_val,
                )
                .with_step(5)
                .with_unit("%");
                if let WidgetEvent::ValueChanged(v) = s2.handle_key(&self.ui, ch) {
                    self.secondary_val = v;
                    return true;
                }
            }
        }
        false
    }

    fn onMouse(&mut self, _ctx: &mut AppContext, ev: AppMouseEvent) -> bool {
        self.client_w = ev.client_w;
        self.client_h = ev.client_h;
        self.last_mouse_client = if ev.x >= 0 && ev.y >= 0 {
            Some((ev.x, ev.y))
        } else {
            None
        };
        self.ui.begin_mouse();

        // Phase 1: Floating SelectBox dropdown overlay gets priority hit-testing!
        if self.active_tab == 0 {
            let (_, _, _, _, sel_r, _, _, _) = Self::form_rects(ev.client_w, ev.client_h);
            let sel = SelectBox::new(ID_SELECT, sel_r, &PROFILE_OPTIONS, self.profile_idx);
            let (consumed, sev) = sel.handle_overlay_mouse(&mut self.ui, ev);
            if let WidgetEvent::Selected(idx) = sev {
                self.profile_idx = idx;
                self.status_line = format!("Secim kutusu -> {}", PROFILE_OPTIONS[idx]);
                serial_println!("[UIKIT] SelectBox -> '{}' (#{})", PROFILE_OPTIONS[idx], idx);
            }
            if consumed {
                return self.ui.end_mouse(ev.left_released);
            }
        }

        // Phase 2: Top TabBar
        let tabs = TabBar::new(
            ID_TABS,
            Self::tab_bar_rect(ev.client_w),
            &DEMO_TABS,
            self.active_tab,
        );
        if let WidgetEvent::Selected(idx) = tabs.handle_mouse(&mut self.ui, ev) {
            self.active_tab = idx;
            return self.ui.end_mouse(ev.left_released);
        }

        // Phase 3: Active Tab Widgets
        match self.active_tab {
            0 => {
                let (in_r, c1_r, c2_r, sw_r, sel_r, btn_row, _, _) =
                    Self::form_rects(ev.client_w, ev.client_h);

                if let WidgetEvent::TextChanged = self.name_input.handle_mouse(&mut self.ui, in_r, ev)
                {
                    self.status_line = format!("Metin: '{}'", self.name_input.value);
                }

                let c1 = CheckBox::new(ID_CHK_PASS, c1_r, "Gizli Mod (*)", self.name_input.password_mode);
                if let WidgetEvent::Toggled(v) = c1.handle_mouse(&mut self.ui, ev) {
                    self.name_input.password_mode = v;
                    self.status_line = format!("Gizli Mod = {}", if v { "Acik" } else { "Kapali" });
                }

                let c2 = CheckBox::new(ID_CHK_SAVE, c2_r, "Otomatik Kaydet", self.auto_save);
                if let WidgetEvent::Toggled(v) = c2.handle_mouse(&mut self.ui, ev) {
                    self.auto_save = v;
                    self.status_line = format!("Otomatik Kaydet = {}", if v { "Acik" } else { "Kapali" });
                }

                let sw = ToggleSwitch::new(ID_SW_LIVE, sw_r, "Canli Onizleme", self.live_preview);
                if let WidgetEvent::Toggled(v) = sw.handle_mouse(&mut self.ui, ev) {
                    self.live_preview = v;
                    self.status_line = format!("Canli Onizleme = {}", if v { "Acik" } else { "Kapali" });
                }

                let sel = SelectBox::new(ID_SELECT, sel_r, &PROFILE_OPTIONS, self.profile_idx);
                let _ = sel.handle_mouse(&mut self.ui, ev);

                let b_ok = Button::new(
                    ID_BTN_PRIMARY,
                    Layout::split_equal(LayoutDirection::Horizontal, btn_row, 4, 0, 6),
                    "Onayla",
                    ButtonVariant::Primary,
                );
                let b_clr = Button::new(
                    ID_BTN_SECONDARY,
                    Layout::split_equal(LayoutDirection::Horizontal, btn_row, 4, 1, 6),
                    "Temizle",
                    ButtonVariant::Secondary,
                );
                let b_cnt = Button::new(
                    ID_BTN_GHOST,
                    Layout::split_equal(LayoutDirection::Horizontal, btn_row, 4, 2, 6),
                    "Sayac +1",
                    ButtonVariant::Ghost,
                );
                let b_rst = Button::new(
                    ID_BTN_DANGER,
                    Layout::split_equal(LayoutDirection::Horizontal, btn_row, 4, 3, 6),
                    "Sifirla",
                    ButtonVariant::Danger,
                );

                if b_ok.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    self.status_line = format!(
                        "Kaydedildi: '{}' [{}]",
                        self.name_input.value, PROFILE_OPTIONS[self.profile_idx]
                    );
                    serial_println!("[UIKIT] Primary Clicked: {}", self.status_line);
                }
                if b_clr.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    self.name_input.clear();
                    self.status_line = String::from("Metin alani temizlendi.");
                }
                if b_cnt.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    self.click_count += 1;
                    self.status_line = format!("Buton tiklama sayaci: {}", self.click_count);
                }
                if b_rst.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    self.name_input.set_value("Artan UI 7E");
                    self.name_input.password_mode = false;
                    self.auto_save = true;
                    self.live_preview = true;
                    self.profile_idx = 0;
                    self.click_count = 0;
                    self.status_line = String::from("Tum form alanlari sifirlandi.");
                }
            }
            1 => {
                let (in_r, add_r, del_r, lr, _) = Self::list_rects(ev.client_w, ev.client_h);
                let _ = self.list_input.handle_mouse(&mut self.ui, in_r, ev);

                let b_add = Button::new(ID_LIST_ADD, add_r, "+ Ekle", ButtonVariant::Primary);
                let b_del = Button::new(ID_LIST_DEL, del_r, "Sil", ButtonVariant::Danger)
                    .disabled(self.list_view.selected.is_none());
                if b_add.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    self.add_list_item();
                }
                if b_del.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    if let Some(idx) = self.list_view.selected {
                        if idx < self.list_view.items.len() {
                            self.list_view.items.remove(idx);
                            if self.list_view.items.is_empty() {
                                self.list_view.selected = None;
                            } else {
                                self.list_view.selected =
                                    Some(idx.min(self.list_view.items.len() - 1));
                            }
                        }
                    }
                }
                let _ = self.list_view.handle_mouse(&mut self.ui, lr, ev);
            }
            _ => {
                let mut vs = Layout::vertical(Self::body_rect(ev.client_w, ev.client_h), 10);
                let s1 = Slider::new(
                    ID_SLIDER_MAIN,
                    vs.next(42),
                    "Ana Ilerleme",
                    0,
                    100,
                    self.progress_val,
                )
                .with_unit("%");
                if let WidgetEvent::ValueChanged(v) = s1.handle_mouse(&mut self.ui, ev) {
                    self.progress_val = v;
                }

                let s2 = Slider::new(
                    ID_SLIDER_SUB,
                    vs.next(42),
                    "Ikincil Esik",
                    0,
                    100,
                    self.secondary_val,
                )
                .with_unit("%");
                if let WidgetEvent::ValueChanged(v) = s2.handle_mouse(&mut self.ui, ev) {
                    self.secondary_val = v;
                }
            }
        }

        self.ui.end_mouse(ev.left_released)
    }

    fn onRender(
        &self,
        comp: &mut Compositor,
        theme: &ArtanTheme,
        rect: Rect,
        is_focused: bool,
        tick: u64,
    ) {
        let ox = rect.x;
        let oy = rect.y;
        let w = rect.w;
        let h = rect.h;

        comp.fill_rounded_rect_alpha(ox, oy, w, h, 5, theme.canvas, 212);
        comp.stroke_rect(ox, oy, w, h, theme.border_inactive);

        TabBar::new(ID_TABS, Self::tab_bar_rect(w), &DEMO_TABS, self.active_tab)
            .render(comp, theme, &self.ui, ox, oy);

        match self.active_tab {
            0 => {
                let (in_r, c1_r, c2_r, sw_r, sel_r, btn_row, status_r, body) =
                    Self::form_rects(w, h);
                Label::new(
                    Rect::new(body.x, body.y, body.w, 18),
                    "Metin Alani (TextBox) & Secim Kontrolleri:",
                )
                .tone(TextTone::Accent)
                .render(comp, theme, ox, oy);

                self.name_input
                    .render(comp, theme, &self.ui, in_r, ox, oy, is_focused, tick);
                CheckBox::new(ID_CHK_PASS, c1_r, "Gizli Mod (*)", self.name_input.password_mode)
                    .render(comp, theme, &self.ui, ox, oy);
                CheckBox::new(ID_CHK_SAVE, c2_r, "Otomatik Kaydet", self.auto_save)
                    .render(comp, theme, &self.ui, ox, oy);
                ToggleSwitch::new(ID_SW_LIVE, sw_r, "Canli Onizleme", self.live_preview)
                    .render(comp, theme, &self.ui, ox, oy);

                Label::new(
                    Rect::new(sel_r.x, sel_r.y - 22, sel_r.w, 18),
                    "Profil Secim Kutusu (SelectBox):",
                )
                .tone(TextTone::Muted)
                .render(comp, theme, ox, oy);
                let sel = SelectBox::new(ID_SELECT, sel_r, &PROFILE_OPTIONS, self.profile_idx);
                sel.render(comp, theme, &self.ui, ox, oy);

                Button::new(
                    ID_BTN_PRIMARY,
                    Layout::split_equal(LayoutDirection::Horizontal, btn_row, 4, 0, 6),
                    "Onayla",
                    ButtonVariant::Primary,
                )
                .render(comp, theme, &self.ui, ox, oy);
                Button::new(
                    ID_BTN_SECONDARY,
                    Layout::split_equal(LayoutDirection::Horizontal, btn_row, 4, 1, 6),
                    "Temizle",
                    ButtonVariant::Secondary,
                )
                .render(comp, theme, &self.ui, ox, oy);
                Button::new(
                    ID_BTN_GHOST,
                    Layout::split_equal(LayoutDirection::Horizontal, btn_row, 4, 2, 6),
                    "Sayac +1",
                    ButtonVariant::Ghost,
                )
                .render(comp, theme, &self.ui, ox, oy);
                Button::new(
                    ID_BTN_DANGER,
                    Layout::split_equal(LayoutDirection::Horizontal, btn_row, 4, 3, 6),
                    "Sifirla",
                    ButtonVariant::Danger,
                )
                .render(comp, theme, &self.ui, ox, oy);

                if status_r.h >= 34 {
                    Card::new(status_r).render(comp, theme, ox, oy);
                    Label::new(status_r.inset(10, 4), &self.status_line)
                        .tone(TextTone::Success)
                        .render(comp, theme, ox, oy);
                }

                // Render SelectBox dropdown overlay LAST so it floats above buttons and status card!
                sel.render_overlay(comp, theme, &self.ui, ox, oy, h, self.last_mouse_client);
            }
            1 => {
                let (in_r, add_r, del_r, lr, foot_r) = Self::list_rects(w, h);
                self.list_input
                    .render(comp, theme, &self.ui, in_r, ox, oy, is_focused, tick);
                Button::new(ID_LIST_ADD, add_r, "+ Ekle", ButtonVariant::Primary)
                    .render(comp, theme, &self.ui, ox, oy);
                Button::new(ID_LIST_DEL, del_r, "Sil", ButtonVariant::Danger)
                    .disabled(self.list_view.selected.is_none())
                    .render(comp, theme, &self.ui, ox, oy);

                self.list_view.render(comp, theme, &self.ui, lr, ox, oy);

                Card::new(foot_r).render(comp, theme, ox, oy);
                let sel_msg = match self
                    .list_view
                    .selected
                    .and_then(|i| self.list_view.items.get(i))
                {
                    Some(item) => format!(
                        "Secili: {} ({}) | Toplam {} oge",
                        item.title,
                        item.badge,
                        self.list_view.items.len()
                    ),
                    None => format!("Secim yok | Toplam {} oge", self.list_view.items.len()),
                };
                Label::new(foot_r.inset(8, 2), &sel_msg)
                    .tone(TextTone::Accent)
                    .render(comp, theme, ox, oy);
            }
            _ => {
                let mut vs = Layout::vertical(Self::body_rect(w, h), 10);
                Slider::new(
                    ID_SLIDER_MAIN,
                    vs.next(42),
                    "Ana Ilerleme",
                    0,
                    100,
                    self.progress_val,
                )
                .with_unit("%")
                .render(comp, theme, &self.ui, ox, oy);

                Slider::new(
                    ID_SLIDER_SUB,
                    vs.next(42),
                    "Ikincil Esik",
                    0,
                    100,
                    self.secondary_val,
                )
                .with_unit("%")
                .render(comp, theme, &self.ui, ox, oy);

                ProgressBar::new(
                    vs.next(32),
                    self.progress_val.clamp(0, 100) as u8,
                    ProgressTone::Accent,
                )
                .with_label("Artan UI Vurgu Cubugu")
                .render(comp, theme, ox, oy, tick);

                ProgressBar::new(
                    vs.next(32),
                    self.secondary_val.clamp(0, 100) as u8,
                    if self.secondary_val >= 80 {
                        ProgressTone::Danger
                    } else if self.secondary_val >= 55 {
                        ProgressTone::Warning
                    } else {
                        ProgressTone::Success
                    },
                )
                .with_label("Dinamik Durum Cubugu")
                .render(comp, theme, ox, oy, tick);

                ProgressBar::indeterminate(vs.next(32), ProgressTone::Accent)
                    .with_label("Belirsiz Tarama Animasyonu (50 FPS)")
                    .render(comp, theme, ox, oy, tick);
            }
        }
    }
}
