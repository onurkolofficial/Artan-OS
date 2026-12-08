//! # Gorunum ve Duvar Kagidi / Wallpaper & Appearance App (`kernel/src/ui/apps/settings.rs`)
//!
//! Refactored onto the **Artan UI System Component Toolkit** (`crate::ui::kit`, Phase 7E),
//! organized into three interactive frosted-glass tabs:
//! 1. **Genel:** Live **Dark / Light** theme cards, 3-mode **Panel Layout** buttons,
//!    **Animation Engine** `ToggleSwitch`, and animation speed `Slider`.
//! 2. **Efektler:** Live `Slider` controls tuning frosted backdrop blur, window alpha,
//!    ambient shadow spread, and corner radius alongside a live `ProgressBar` meter.
//! 3. **Duvar Kagidi:** Scrollable `ListView` over `/System/ui/Wallpapers/*` paired with
//!    a live frosted-glass thumbnail preview card.

#![allow(non_snake_case)]

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::framebuffer::RgbColor;
use crate::fs::{self, VfsNodeKind};
use crate::ui::animation;
use crate::ui::compositor::Compositor;
use crate::ui::effects::{self, GlassStyle};
use crate::ui::image::ImageBuffer;
use crate::ui::kit::{
    Button, ButtonVariant, Card, Divider, Label, Layout, LayoutDirection, ListItem, ListView,
    ProgressBar, ProgressTone, Slider, TabBar, TextTone, ToggleSwitch, UiContext, WidgetEvent,
    WidgetId,
};
use crate::ui::lifecycle::{AppContext, AppMouseEvent, DesktopAction, DesktopApp};
use crate::ui::panel::{self, PanelMode};
use crate::ui::theme::{ArtanTheme, DesktopConfig, Rect, ThemeMode};

const WALLPAPERS_DIR: &str = "/System/ui/Wallpapers";

const ID_TABS: WidgetId = 10;
const ID_THEME_DARK: WidgetId = 20;
const ID_THEME_LIGHT: WidgetId = 21;
const ID_PANEL_TOP: WidgetId = 30;
const ID_PANEL_BOTTOM: WidgetId = 31;
const ID_PANEL_BOTH: WidgetId = 32;
const ID_PANEL_FLOAT: WidgetId = 33;
const ID_ANIM_TOGGLE: WidgetId = 40;
const ID_ANIM_SPEED: WidgetId = 41;
const ID_FX_BLUR: WidgetId = 50;
const ID_FX_ALPHA: WidgetId = 51;
const ID_FX_SHADOW: WidgetId = 52;
const ID_FX_RADIUS: WidgetId = 53;
const ID_FX_RESET: WidgetId = 54;
const ID_WP_LIST: WidgetId = 60;

const SETTINGS_TABS: [&str; 3] = ["Genel", "Efektler", "Duvar Kagidi"];

struct WallpaperEntry {
    label: String,
    path: Option<String>,
}

/// Interactive `Gorunum ve Duvar Kagidi` desktop application built with Artan UI widgets.
pub struct SettingsApp {
    instance_index: u32,
    ui: UiContext,
    active_tab: usize,
    entries: Vec<WallpaperEntry>,
    wp_list: ListView,
    selected_idx: usize,
    preview_thumb: Option<ImageBuffer>,
    preview_info: String,
    client_w: i32,
    client_h: i32,
}

impl SettingsApp {
    /// Creates a new `SettingsApp` instance.
    pub fn new(instance_index: u32) -> Self {
        Self {
            instance_index,
            ui: UiContext::new(),
            active_tab: 0,
            entries: Vec::new(),
            wp_list: ListView::new(ID_WP_LIST),
            selected_idx: 0,
            preview_thumb: None,
            preview_info: String::from("Artan UI Isik & Izgara"),
            client_w: 520,
            client_h: 360,
        }
    }

    fn scan_wallpapers(&mut self) {
        self.entries.clear();
        self.entries.push(WallpaperEntry {
            label: String::from("Artan Varsayilan"),
            path: None,
        });

        if let Ok(mut list) = fs::list_dir(WALLPAPERS_DIR) {
            list.sort_by(|a, b| a.name.cmp(&b.name));
            for item in list {
                if item.kind != VfsNodeKind::File {
                    continue;
                }
                let lower_jpg = item.name.len() > 4
                    && (item.name[item.name.len() - 4..].eq_ignore_ascii_case(".jpg")
                        || item.name[item.name.len() - 4..].eq_ignore_ascii_case(".png"));
                let lower_jpeg = item.name.len() > 5
                    && item.name[item.name.len() - 5..].eq_ignore_ascii_case(".jpeg");
                if !lower_jpg && !lower_jpeg {
                    continue;
                }

                let short_label = if let Some(rest) = item.name.strip_prefix("wallpaper_") {
                    let num = rest.split('.').next().unwrap_or(rest);
                    format!("Duvar Kagidi {}", num)
                } else {
                    item.name.clone()
                };
                self.entries.push(WallpaperEntry {
                    label: short_label,
                    path: Some(format!("{}/{}", WALLPAPERS_DIR, item.name)),
                });
            }
        }

        let mut list_items = Vec::with_capacity(self.entries.len());
        for ent in &self.entries {
            let badge = if ent.path.is_some() { "JPG" } else { "Varsayilan" };
            let mut item = ListItem::new(ent.label.clone(), badge);
            if ent.path.is_none() {
                item = item.accented();
            }
            list_items.push(item);
        }
        self.wp_list.set_items(list_items);
    }

    fn load_preview_for_selected(&mut self) {
        let Some(ent) = self.entries.get(self.selected_idx) else {
            return;
        };
        match &ent.path {
            None => {
                self.preview_thumb = None;
                self.preview_info = String::from("Prosedurel Artan UI");
            }
            Some(path) => match ImageBuffer::load_from_vfs_fit(path, 152, 92) {
                Ok(img) => {
                    self.preview_info = format!(
                        "{}x{} {}",
                        img.orig_width,
                        img.orig_height,
                        img.format.as_str()
                    );
                    self.preview_thumb = Some(img);
                }
                Err(_) => {
                    self.preview_thumb = None;
                    self.preview_info = String::from("Onizleme yuklenemedi");
                }
            },
        }
    }

    fn tab_bar_rect(w: i32) -> Rect {
        Rect::new(8, 8, (w - 16).max(160), 30)
    }

    fn content_rect(w: i32, h: i32) -> Rect {
        Rect::new(8, 46, (w - 16).max(160), (h - 54).max(120))
    }

    fn wp_list_rect(w: i32, h: i32) -> Rect {
        let body = Self::content_rect(w, h);
        let preview_w = if body.w >= 410 { 176 } else { 0 };
        Rect::new(
            body.x,
            body.y + 22,
            (body.w - preview_w - if preview_w > 0 { 10 } else { 0 }).max(140),
            (body.h - 24).max(100),
        )
    }

    fn apply_selected_wallpaper(&mut self, idx: usize, ctx: &mut AppContext) {
        if idx < self.entries.len() {
            self.selected_idx = idx;
            self.load_preview_for_selected();
            let target = self.entries[idx].path.clone();
            ctx.emit(DesktopAction::SetWallpaper(target));
        }
    }
}

impl DesktopApp for SettingsApp {
    fn app_id(&self) -> &'static str {
        "artan.settings"
    }

    fn default_title(&self) -> &str {
        "Gorunum ve Duvar Kagidi"
    }

    fn min_size(&self) -> (i32, i32) {
        (468, 368)
    }

    fn onCreate(&mut self, ctx: &mut AppContext) {
        if self.instance_index > 1 {
            ctx.set_title(format!("Gorunum ve Duvar Kagidi #{}", self.instance_index));
        }
        self.scan_wallpapers();

        let saved = DesktopConfig::load();
        if let Some(saved_wp) = &saved.wallpaper_path {
            if let Some(pos) = self
                .entries
                .iter()
                .position(|e| e.path.as_deref() == Some(saved_wp.as_str()))
            {
                self.selected_idx = pos;
            }
        }
        self.wp_list.selected = Some(self.selected_idx);
        self.load_preview_for_selected();
    }

    fn onPause(&mut self, _ctx: &mut AppContext) {
        self.ui.clear_transient();
    }

    fn onResize(&mut self, _ctx: &mut AppContext, width: i32, height: i32) {
        self.client_w = width;
        self.client_h = height;
    }

    fn onKey(&mut self, ctx: &mut AppContext, ch: char) -> bool {
        if self.active_tab == 2 {
            let lr = Self::wp_list_rect(self.client_w, self.client_h);
            match self.wp_list.handle_key(&self.ui, lr, ch) {
                WidgetEvent::Selected(idx) => {
                    self.apply_selected_wallpaper(idx, ctx);
                    return true;
                }
                ev if ev.is_dirty() => return true,
                _ => {}
            }
        }
        false
    }

    fn onMouse(&mut self, ctx: &mut AppContext, ev: AppMouseEvent) -> bool {
        self.client_w = ev.client_w;
        self.client_h = ev.client_h;
        self.ui.begin_mouse();

        // 1. Top TabBar
        let tabs = TabBar::new(
            ID_TABS,
            Self::tab_bar_rect(ev.client_w),
            &SETTINGS_TABS,
            self.active_tab,
        );
        if let WidgetEvent::Selected(next_tab) = tabs.handle_mouse(&mut self.ui, ev) {
            self.active_tab = next_tab;
            return self.ui.end_mouse(ev.left_released);
        }

        let body = Self::content_rect(ev.client_w, ev.client_h);
        match self.active_tab {
            0 => {
                // Tab 0: Theme + Panel Layout + Animation Settings
                let mut vs = Layout::new(LayoutDirection::Vertical, body, 6);
                let _ = vs.next(18); // Section 1 label
                let theme_row = vs.next(30);
                let dark_btn = Button::new(
                    ID_THEME_DARK,
                    Layout::split_equal(LayoutDirection::Horizontal, theme_row, 2, 0, 8),
                    "Koyu Tema (Dark)",
                    ButtonVariant::Toggle { active: false },
                );
                let light_btn = Button::new(
                    ID_THEME_LIGHT,
                    Layout::split_equal(LayoutDirection::Horizontal, theme_row, 2, 1, 8),
                    "Aydinlik Tema (Light)",
                    ButtonVariant::Toggle { active: false },
                );
                if dark_btn.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    ctx.emit(DesktopAction::SetThemeMode(ThemeMode::Dark));
                }
                if light_btn.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    ctx.emit(DesktopAction::SetThemeMode(ThemeMode::Light));
                }

                vs.space(4);
                let _ = vs.next(18); // Section 2 label
                let panel_row = vs.next(28);
                let p_top = Button::new(
                    ID_PANEL_TOP,
                    Layout::split_equal(LayoutDirection::Horizontal, panel_row, 3, 0, 6),
                    "Sadece Ust",
                    ButtonVariant::Toggle { active: false },
                );
                let p_bot = Button::new(
                    ID_PANEL_BOTTOM,
                    Layout::split_equal(LayoutDirection::Horizontal, panel_row, 3, 1, 6),
                    "Sadece Alt",
                    ButtonVariant::Toggle { active: false },
                );
                let p_both = Button::new(
                    ID_PANEL_BOTH,
                    Layout::split_equal(LayoutDirection::Horizontal, panel_row, 3, 2, 6),
                    "Ust ve Alt",
                    ButtonVariant::Toggle { active: false },
                );
                if p_top.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    ctx.emit(DesktopAction::SetPanelMode(PanelMode::TopOnly));
                }
                if p_bot.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    ctx.emit(DesktopAction::SetPanelMode(PanelMode::BottomOnly));
                }
                if p_both.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    ctx.emit(DesktopAction::SetPanelMode(PanelMode::TopAndBottom));
                }

                let float_sw = ToggleSwitch::new(
                    ID_PANEL_FLOAT,
                    vs.next(24),
                    "Yuzen Panel (Kenar Bosluklu)",
                    panel::is_floating(),
                );
                if let WidgetEvent::Toggled(fl) = float_sw.handle_mouse(&mut self.ui, ev) {
                    ctx.emit(DesktopAction::SetPanelFloating(fl));
                }

                vs.space(4);
                let anim_card = vs.remaining();
                let mut av = Layout::vertical(anim_card.inset(10, 8), 8);
                let sw_rect = av.next(24);
                let sw = ToggleSwitch::new(
                    ID_ANIM_TOGGLE,
                    sw_rect,
                    "Sistem Animasyonlari (Faz 7D)",
                    animation::is_enabled(),
                );
                if let WidgetEvent::Toggled(on) = sw.handle_mouse(&mut self.ui, ev) {
                    animation::set_enabled(on);
                }

                let spd_rect = av.next(42);
                let spd = Slider::new(
                    ID_ANIM_SPEED,
                    spd_rect,
                    "Animasyon Hizi",
                    50,
                    200,
                    animation::speed_percent() as i32,
                )
                .with_step(5)
                .with_unit("%");
                if let WidgetEvent::ValueChanged(v) = spd.handle_mouse(&mut self.ui, ev) {
                    animation::set_speed_percent(v as u16);
                }
            }
            1 => {
                // Tab 1: Live Artan UI Effects Engine Sliders
                let fx = effects::config();
                let mut vs = Layout::vertical(body, 6);
                let _ = vs.next(18);

                let s_blur = Slider::new(
                    ID_FX_BLUR,
                    vs.next(40),
                    "Buzlu Cam Bulanikligi",
                    0,
                    16,
                    fx.blur_radius as i32,
                )
                .with_unit("px");
                if let WidgetEvent::ValueChanged(v) = s_blur.handle_mouse(&mut self.ui, ev) {
                    effects::set_blur_radius(v as u8);
                }

                let s_alpha = Slider::new(
                    ID_FX_ALPHA,
                    vs.next(40),
                    "Pencere Saydamligi (Alpha)",
                    96,
                    255,
                    fx.window_alpha as i32,
                )
                .with_step(4);
                if let WidgetEvent::ValueChanged(v) = s_alpha.handle_mouse(&mut self.ui, ev) {
                    effects::set_window_alpha(v as u8);
                }

                let s_shadow = Slider::new(
                    ID_FX_SHADOW,
                    vs.next(40),
                    "Ortam Golge Yayilimi",
                    0,
                    16,
                    fx.shadow_spread as i32,
                )
                .with_unit("px");
                if let WidgetEvent::ValueChanged(v) = s_shadow.handle_mouse(&mut self.ui, ev) {
                    effects::set_shadow_spread(v as u8);
                }

                let s_radius = Slider::new(
                    ID_FX_RADIUS,
                    vs.next(40),
                    "Pencere Kose Yaricapi",
                    0,
                    16,
                    fx.corner_radius as i32,
                )
                .with_unit("px");
                if let WidgetEvent::ValueChanged(v) = s_radius.handle_mouse(&mut self.ui, ev) {
                    effects::set_corner_radius(v as u8);
                }

                let _ = vs.next(32); // ProgressBar display
                let btn_row = vs.next(28);
                let reset_btn = Button::new(
                    ID_FX_RESET,
                    Rect::new(btn_row.right() - 186, btn_row.y, 186, btn_row.h),
                    "Varsayilana Sifirla",
                    ButtonVariant::Secondary,
                );
                if reset_btn.handle_mouse(&mut self.ui, ev) == WidgetEvent::Clicked {
                    effects::set_blur_radius(6);
                    effects::set_window_alpha(204);
                    effects::set_shadow_spread(8);
                    effects::set_corner_radius(8);
                }
            }
            _ => {
                // Tab 2: Scrollable Wallpaper ListView
                let lr = Self::wp_list_rect(ev.client_w, ev.client_h);
                if let WidgetEvent::Selected(idx) = self.wp_list.handle_mouse(&mut self.ui, lr, ev) {
                    self.apply_selected_wallpaper(idx, ctx);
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
        _is_focused: bool,
        tick: u64,
    ) {
        let ox = rect.x;
        let oy = rect.y;
        let w = rect.w;
        let h = rect.h;

        comp.fill_rounded_rect_alpha(ox, oy, w, h, 5, theme.canvas, 208);
        comp.stroke_rect(ox, oy, w, h, theme.border_inactive);

        // Top Segmented TabBar
        let tabs = TabBar::new(ID_TABS, Self::tab_bar_rect(w), &SETTINGS_TABS, self.active_tab);
        tabs.render(comp, theme, &self.ui, ox, oy);

        let body = Self::content_rect(w, h);
        match self.active_tab {
            0 => {
                let mut vs = Layout::new(LayoutDirection::Vertical, body, 6);
                Label::new(vs.next(18), "1. Sistem Temasi (Anlik ve Kalici):")
                    .tone(TextTone::Accent)
                    .render(comp, theme, ox, oy);

                let theme_row = vs.next(30);
                Button::new(
                    ID_THEME_DARK,
                    Layout::split_equal(LayoutDirection::Horizontal, theme_row, 2, 0, 8),
                    "Koyu Tema (Dark)",
                    ButtonVariant::Toggle {
                        active: theme.mode == ThemeMode::Dark,
                    },
                )
                .render(comp, theme, &self.ui, ox, oy);
                Button::new(
                    ID_THEME_LIGHT,
                    Layout::split_equal(LayoutDirection::Horizontal, theme_row, 2, 1, 8),
                    "Aydinlik Tema (Light)",
                    ButtonVariant::Toggle {
                        active: theme.mode == ThemeMode::Light,
                    },
                )
                .render(comp, theme, &self.ui, ox, oy);

                vs.space(4);
                Label::new(vs.next(18), "2. Masaustu Panel Duzeni:")
                    .tone(TextTone::Accent)
                    .render(comp, theme, ox, oy);

                let cur_panel = panel::current_mode();
                let panel_row = vs.next(28);
                Button::new(
                    ID_PANEL_TOP,
                    Layout::split_equal(LayoutDirection::Horizontal, panel_row, 3, 0, 6),
                    "Sadece Ust",
                    ButtonVariant::Toggle {
                        active: cur_panel == PanelMode::TopOnly,
                    },
                )
                .render(comp, theme, &self.ui, ox, oy);
                Button::new(
                    ID_PANEL_BOTTOM,
                    Layout::split_equal(LayoutDirection::Horizontal, panel_row, 3, 1, 6),
                    "Sadece Alt",
                    ButtonVariant::Toggle {
                        active: cur_panel == PanelMode::BottomOnly,
                    },
                )
                .render(comp, theme, &self.ui, ox, oy);
                Button::new(
                    ID_PANEL_BOTH,
                    Layout::split_equal(LayoutDirection::Horizontal, panel_row, 3, 2, 6),
                    "Ust ve Alt",
                    ButtonVariant::Toggle {
                        active: cur_panel == PanelMode::TopAndBottom,
                    },
                )
                .render(comp, theme, &self.ui, ox, oy);

                ToggleSwitch::new(
                    ID_PANEL_FLOAT,
                    vs.next(24),
                    "Yuzen Panel (Kenar Bosluklu)",
                    panel::is_floating(),
                )
                .render(comp, theme, &self.ui, ox, oy);

                vs.space(4);
                let anim_card = vs.remaining();
                Card::new(anim_card).render(comp, theme, ox, oy);
                let mut av = Layout::vertical(anim_card.inset(10, 8), 8);
                ToggleSwitch::new(
                    ID_ANIM_TOGGLE,
                    av.next(24),
                    "Sistem Animasyonlari (Faz 7D)",
                    animation::is_enabled(),
                )
                .render(comp, theme, &self.ui, ox, oy);

                Slider::new(
                    ID_ANIM_SPEED,
                    av.next(42),
                    "Animasyon Hizi",
                    50,
                    200,
                    animation::speed_percent() as i32,
                )
                .with_step(5)
                .with_unit("%")
                .render(comp, theme, &self.ui, ox, oy);
            }
            1 => {
                let fx = effects::config();
                let mut vs = Layout::vertical(body, 6);
                Label::new(vs.next(18), "Artan UI Efekt Motoru (Anlik Onizleme):")
                    .tone(TextTone::Accent)
                    .render(comp, theme, ox, oy);

                Slider::new(
                    ID_FX_BLUR,
                    vs.next(40),
                    "Buzlu Cam Bulanikligi",
                    0,
                    16,
                    fx.blur_radius as i32,
                )
                .with_unit("px")
                .render(comp, theme, &self.ui, ox, oy);

                Slider::new(
                    ID_FX_ALPHA,
                    vs.next(40),
                    "Pencere Saydamligi (Alpha)",
                    96,
                    255,
                    fx.window_alpha as i32,
                )
                .with_step(4)
                .render(comp, theme, &self.ui, ox, oy);

                Slider::new(
                    ID_FX_SHADOW,
                    vs.next(40),
                    "Ortam Golge Yayilimi",
                    0,
                    16,
                    fx.shadow_spread as i32,
                )
                .with_unit("px")
                .render(comp, theme, &self.ui, ox, oy);

                Slider::new(
                    ID_FX_RADIUS,
                    vs.next(40),
                    "Pencere Kose Yaricapi",
                    0,
                    16,
                    fx.corner_radius as i32,
                )
                .with_unit("px")
                .render(comp, theme, &self.ui, ox, oy);

                let intensity = (((fx.blur_radius as u32) * 50) / 16
                    + (((255 - fx.window_alpha as u32) * 50) / 159))
                    .min(100) as u8;
                ProgressBar::new(vs.next(32), intensity, ProgressTone::Accent)
                    .with_label("Buzlu Cam Yogunlugu")
                    .render(comp, theme, ox, oy, tick);

                let btn_row = vs.next(28);
                Divider::horizontal(btn_row.x, btn_row.y - 3, btn_row.w)
                    .render(comp, theme, ox, oy);
                Button::new(
                    ID_FX_RESET,
                    Rect::new(btn_row.right() - 186, btn_row.y, 186, btn_row.h),
                    "Varsayilana Sifirla",
                    ButtonVariant::Secondary,
                )
                .render(comp, theme, &self.ui, ox, oy);
            }
            _ => {
                Label::new(
                    Rect::new(body.x, body.y, body.w, 18),
                    "Duvar Kagidi Secimi (/System/ui/Wallpapers):",
                )
                .tone(TextTone::Accent)
                .render(comp, theme, ox, oy);

                let lr = Self::wp_list_rect(w, h);
                self.wp_list.render(comp, theme, &self.ui, lr, ox, oy);

                if body.w >= 410 {
                    let card_x = ox + lr.right() + 10;
                    let card_y = oy + lr.y;
                    let card_w = (ox + body.right() - card_x).max(150);
                    let card_h = lr.h.clamp(144, 186);

                    comp.draw_glass_surface(
                        card_x,
                        card_y,
                        card_w,
                        card_h,
                        GlassStyle::frosted_card(
                            theme.surface_alt,
                            theme.border_active,
                            theme.is_light(),
                        ),
                    );

                    let box_x = card_x + 6;
                    let box_y = card_y + 6;
                    let box_w = card_w - 12;
                    let box_h = 92;

                    if let Some(thumb) = &self.preview_thumb {
                        comp.fill_rect(box_x, box_y, box_w, box_h, RgbColor::new(14, 20, 30));
                        let tx = box_x + (box_w - thumb.width as i32).max(0) / 2;
                        let ty = box_y + (box_h - thumb.height as i32).max(0) / 2;
                        comp.blit_image(thumb, tx, ty, 255);
                    } else {
                        let sw_col = if theme.is_light() {
                            RgbColor::new(186, 212, 242)
                        } else {
                            RgbColor::new(18, 34, 62)
                        };
                        comp.fill_rect(box_x, box_y, box_w, box_h, sw_col);
                        comp.draw_text_clipped(
                            box_x + 22,
                            box_y + 38,
                            "ARTAN AURORA",
                            if theme.is_light() {
                                RgbColor::new(20, 42, 74)
                            } else {
                                RgbColor::new(180, 220, 255)
                            },
                            box_w - 24,
                        );
                    }
                    comp.stroke_rect(box_x, box_y, box_w, box_h, theme.border_inactive);

                    if let Some(ent) = self.entries.get(self.selected_idx) {
                        comp.draw_text_clipped(
                            card_x + 8,
                            box_y + box_h + 8,
                            &ent.label,
                            theme.text_primary,
                            card_w - 16,
                        );
                    }
                    comp.draw_text_clipped(
                        card_x + 8,
                        box_y + box_h + 28,
                        &self.preview_info,
                        theme.ok_green,
                        card_w - 16,
                    );
                }
            }
        }
    }
}
