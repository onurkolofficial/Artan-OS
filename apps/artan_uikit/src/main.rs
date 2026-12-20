//! # Artan UI Showcase — Standalone Ring 3 `.artapp` Application
//!
//! Live interactive gallery demonstrating Artan UI's unified cross-ring components:
//! - `44px` Segmented [`TabBar`]
//! - `32px` Semantic [`Button`] variants
//! - `44px` Labeled [`ToggleSwitch`] rows
//! - `44px` Scrollable [`ListView`] with semantic [`IconId`]s, subtitles, and badges
//! - Dedicated [`Label`] & word-wrapping scrollable [`TextView`] components

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_label, draw_progress_bar, draw_toggle, AppHandler,
    ArtanApp, ArtanWindow, ButtonVariant, Canvas, Color, IconId, ListAction, ListItem, ListView,
    PointerEvent, Rect, TabBar, TextAlign, TextTone, TextView, Theme, UiState, WidgetId,
    WindowConfig, BUTTON_HEIGHT, TAB_BAR_HEIGHT, TOGGLE_HEIGHT,
};

libartan::entry_point!(run);

const ID_TABS: WidgetId = 10;
const ID_BTN_PRIMARY: WidgetId = 20;
const ID_BTN_OPER: WidgetId = 21;
const ID_BTN_STD: WidgetId = 22;
const ID_BTN_DANGER: WidgetId = 23;
const ID_TOG_GLASS: WidgetId = 30;
const ID_TOG_ANIM: WidgetId = 31;
const ID_PROG_DEC: WidgetId = 40;
const ID_PROG_INC: WidgetId = 41;

const TABS: [&str; 3] = ["Controls & States", "List & TextView", "Theme & Metrics"];

struct UiKitWindow {
    ui: UiState,
    loc: LocaleCatalog,
    tab: usize,
    clicks: u32,
    progress: u8,
    glass_preview: bool,
    anim_enabled: bool,
    demo_list: ListView,
    demo_text: TextView,
    width: i32,
    height: i32,
}

impl UiKitWindow {
    fn new() -> Self {
        let mut demo_list = ListView::new();
        demo_list.set_items(vec![
            ListItem::new("Artan Desktop Shell", "Ring 0")
                .with_subtitle("Frosted glass compositor, panels & workspaces")
                .with_icon(IconId::Display)
                .accented(),
            ListItem::new("Artan File Manager", "44px ListView")
                .with_subtitle("VFS explorer, MIME launcher & drag-and-drop")
                .with_icon(IconId::FileManager),
            ListItem::new("Artan System Monitor", "Live Telemetry")
                .with_subtitle("RAM, Kernel Heap & SMP task inspector")
                .with_icon(IconId::SystemMonitor),
            ListItem::new("Artan Settings", "CSD Tabs")
                .with_subtitle("Theme, Effects FX, Display & HDA Audio")
                .with_icon(IconId::Settings),
            ListItem::new("Artan UI Framework", "Cross-Ring")
                .with_subtitle("Single #![no_std] toolkit for Ring 0 and Ring 3")
                .with_icon(IconId::UiKit),
        ]);
        demo_list.selected = Some(0);

        let demo_text = TextView::new(
            "Artan UI is a unified pure-integer #![no_std] component framework shared by both \
Ring 0 kernel shell overlays and Ring 3 .artapp applications.\n\n\
This TextView automatically word-wraps paragraphs at pixel boundaries using the active system \
TrueType font metrics and supports smooth mouse-wheel and scrollbar scrolling when text exceeds \
its card height.",
        )
        .with_tone(TextTone::Primary)
        .with_card(true)
        .with_padding(12);

        Self {
            ui: UiState::new(),
            loc: LocaleCatalog::for_current_app("artan.uikit"),
            tab: 0,
            clicks: 0,
            progress: 65,
            glass_preview: true,
            anim_enabled: true,
            demo_list,
            demo_text,
            width: 540,
            height: 472,
        }
    }

    fn tab_rect(&self) -> Rect {
        Rect::new(12, 10, (self.width - 24).max(180), TAB_BAR_HEIGHT)
    }

    fn body_rect(&self) -> Rect {
        let y = 10 + TAB_BAR_HEIGHT + 10;
        Rect::new(12, y, (self.width - 24).max(180), (self.height - y - 12).max(140))
    }

    fn list_and_text_rects(&self) -> (Rect, Rect) {
        let b = self.body_rect();
        let list_h = ((b.h - 32) * 58) / 100;
        let list_r = Rect::new(b.x + 12, b.y + 34, b.w - 24, list_h.max(88));
        let tv_y = list_r.bottom() + 10;
        let tv_r = Rect::new(b.x + 12, tv_y, b.w - 24, (b.bottom() - tv_y - 12).max(60));
        (list_r, tv_r)
    }

    fn dispatch_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let mut acted = false;

        let tab_bar = TabBar::new(ID_TABS, self.tab_rect(), &TABS, self.tab);
        if let Some(t) = tab_bar.interact(&mut self.ui, ev) {
            self.tab = t;
            acted = true;
        } else if self.tab == 0 {
            let b = self.body_rect();
            let bw = ((b.w - 42) / 4).max(60);
            let y1 = b.y + 40;
            for (i, id) in [ID_BTN_PRIMARY, ID_BTN_OPER, ID_BTN_STD, ID_BTN_DANGER]
                .iter()
                .enumerate()
            {
                let r = Rect::new(b.x + 12 + (i as i32) * (bw + 6), y1, bw, BUTTON_HEIGHT);
                if self.ui.interact(*id, r, ev) {
                    if *id == ID_BTN_DANGER {
                        self.clicks = 0;
                    } else {
                        self.clicks = self.clicks.saturating_add(1);
                    }
                    acted = true;
                }
            }
            let ty1 = y1 + BUTTON_HEIGHT + 24;
            let ty2 = ty1 + TOGGLE_HEIGHT + 8;
            if self.ui.interact(ID_TOG_GLASS, Rect::new(b.x + 12, ty1, b.w - 24, TOGGLE_HEIGHT), ev) {
                self.glass_preview = !self.glass_preview;
                acted = true;
            }
            if self.ui.interact(ID_TOG_ANIM, Rect::new(b.x + 12, ty2, b.w - 24, TOGGLE_HEIGHT), ev) {
                self.anim_enabled = !self.anim_enabled;
                acted = true;
            }
            let py = ty2 + TOGGLE_HEIGHT + 64;
            if self.ui.interact(ID_PROG_DEC, Rect::new(b.x + 12, py, 96, BUTTON_HEIGHT), ev) {
                self.progress = self.progress.saturating_sub(10);
                acted = true;
            }
            if self.ui.interact(ID_PROG_INC, Rect::new(b.x + 116, py, 96, BUTTON_HEIGHT), ev) {
                self.progress = (self.progress + 10).min(100);
                acted = true;
            }
        } else if self.tab == 1 {
            let (list_r, tv_r) = self.list_and_text_rects();
            if self.demo_list.interact(list_r, ev) != ListAction::None {
                acted = true;
            }
            if self.demo_text.interact(tv_r, ev) {
                acted = true;
            }
        }

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for UiKitWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        win.setTitle(&self.loc.tr("uikit.title", "Artan UI Kit"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("uikit.title", "Artan UI Kit"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
    }

    fn onMouseMove(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.dispatch_pointer(PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        if self.tab == 1 {
            let (list_r, tv_r) = self.list_and_text_rects();
            if list_r.contains(x, y) {
                return self.demo_list.on_scroll(list_r, delta_y);
            }
            if tv_r.contains(x, y) {
                return self.demo_text.on_scroll(tv_r, delta_y);
            }
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();
        self.width = w;
        self.height = h;

        let tab_bar = TabBar::new(ID_TABS, self.tab_rect(), &TABS, self.tab);
        tab_bar.draw(canvas, theme, &self.ui);

        let b = self.body_rect();
        draw_card(canvas, theme, b, 12);

        if self.tab == 0 {
            let hdr = format!("Artan 1.0 Unified UI Toolkit  (Clicks: {})", self.clicks);
            draw_label(canvas, theme, Rect::new(b.x + 12, b.y + 12, b.w - 24, 20), &hdr, TextTone::Accent, TextAlign::Left);

            let bw = ((b.w - 42) / 4).max(60);
            let y1 = b.y + 40;
            let specs = [
                (ID_BTN_PRIMARY, "Primary", ButtonVariant::Primary),
                (ID_BTN_OPER, "Accent", ButtonVariant::Operator),
                (ID_BTN_STD, "Standard", ButtonVariant::Standard),
                (ID_BTN_DANGER, "Reset", ButtonVariant::Danger),
            ];
            for (i, (id, lbl, var)) in specs.iter().enumerate() {
                let r = Rect::new(b.x + 12 + (i as i32) * (bw + 6), y1, bw, BUTTON_HEIGHT);
                draw_button(canvas, theme, &self.ui, *id, r, lbl, *var, 1);
            }

            let div1_y = y1 + BUTTON_HEIGHT + 12;
            draw_divider(canvas, theme, b.x + 12, div1_y, b.w - 24);

            let ty1 = div1_y + 12;
            let ty2 = ty1 + TOGGLE_HEIGHT + 8;
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_TOG_GLASS,
                Rect::new(b.x + 12, ty1, b.w - 24, TOGGLE_HEIGHT),
                "Frosted Glass Surface Pass-Through",
                self.glass_preview,
            );
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_TOG_ANIM,
                Rect::new(b.x + 12, ty2, b.w - 24, TOGGLE_HEIGHT),
                "Smooth Hover & Press Feedback",
                self.anim_enabled,
            );

            let div2_y = ty2 + TOGGLE_HEIGHT + 12;
            draw_divider(canvas, theme, b.x + 12, div2_y, b.w - 24);
            let plbl = format!("Progress Meter: {}%", self.progress);
            draw_label(canvas, theme, Rect::new(b.x + 12, div2_y + 8, b.w - 24, 18), &plbl, TextTone::Muted, TextAlign::Left);
            draw_progress_bar(
                canvas,
                theme,
                Rect::new(b.x + 12, div2_y + 30, b.w - 24, 12),
                self.progress,
                theme.accent,
            );
            let py = div2_y + 52;
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_PROG_DEC,
                Rect::new(b.x + 12, py, 96, BUTTON_HEIGHT),
                "-10%",
                ButtonVariant::Standard,
                1,
            );
            draw_button(
                canvas,
                theme,
                &self.ui,
                ID_PROG_INC,
                Rect::new(b.x + 116, py, 96, BUTTON_HEIGHT),
                "+10%",
                ButtonVariant::Operator,
                1,
            );
        } else if self.tab == 1 {
            draw_label(
                canvas,
                theme,
                Rect::new(b.x + 12, b.y + 10, b.w - 24, 20),
                "Unified 44px ListView & Scrollable TextView:",
                TextTone::Accent,
                TextAlign::Left,
            );
            let (list_r, tv_r) = self.list_and_text_rects();
            self.demo_list.draw(canvas, theme, list_r, true);
            self.demo_text.draw(canvas, theme, tv_r);
        } else {
            let pid = libartan::getpid();
            let mode = if theme.is_light { "Light Theme" } else { "Dark Theme" };
            draw_label(
                canvas,
                theme,
                Rect::new(b.x + 16, b.y + 14, b.w - 32, 22),
                "Isolated Ring 3 Application Telemetry",
                TextTone::Accent,
                TextAlign::Left,
            );
            let l1 = format!("Process PID    : {} (CPL = 3, Private CR3)", pid);
            let l2 = format!("Active Theme   : {}", mode);
            let l3 = format!("Client Surface : {} x {} px (SHM ARGB32)", w, h);
            let l4 = "Package Format : /System/Apps/uikit.artapp";
            draw_label(canvas, theme, Rect::new(b.x + 16, b.y + 46, b.w - 32, 20), &l1, TextTone::Primary, TextAlign::Left);
            draw_label(canvas, theme, Rect::new(b.x + 16, b.y + 68, b.w - 32, 20), &l2, TextTone::Primary, TextAlign::Left);
            draw_label(canvas, theme, Rect::new(b.x + 16, b.y + 90, b.w - 32, 20), &l3, TextTone::Primary, TextAlign::Left);
            draw_label(canvas, theme, Rect::new(b.x + 16, b.y + 112, b.w - 32, 20), &l4, TextTone::Muted, TextAlign::Left);

            let swatches = [
                ("Accent", theme.accent),
                ("Success", theme.ok_green),
                ("Warning", theme.warn_amber),
                ("Danger", theme.danger_red),
            ];
            let sw = ((b.w - 50) / 4).max(60);
            for (i, (name, col)) in swatches.iter().enumerate() {
                let r = Rect::new(b.x + 16 + (i as i32) * (sw + 6), b.y + 152, sw, 48);
                canvas.fill_rounded_rect(r, 10, *col);
                canvas.draw_text_centered(r, name, Color::rgb(12, 16, 24), 1);
            }
        }
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.uikit",
            title: "Artan UI Kit",
            width: 540,
            height: 472,
            min_width: 440,
            min_height: 400,
        },
        UiKitWindow::new(),
    )
}
