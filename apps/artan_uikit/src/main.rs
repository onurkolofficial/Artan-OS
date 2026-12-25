//! # Artan UI Interactive Component Studio (`uikit.artapp` — Artan UI CSD)
//!
//! Live showcase demonstrating every cross-ring component in the unified `artan-ui` toolkit:
//! - Tab 1 (`Controls`): `ButtonVariant`s, `SegmentedControl`, `Slider`, `ToggleSwitch`, `SelectBox`, `TextInput`
//! - Tab 2 (`Views`): `44px ListView`, `GridView` swatches, and word-wrapped scrollable `TextView`
//! - Tab 3 (`Color & Dialogs`): Live `ColorPicker` + native `Layer 5` `openFileDialog` / `confirmDialog` / `messageDialog`
//! - Tab 4 (`Theme & Metrics`): Semantic theme swatches and isolated Ring 3 SHM telemetry.

#![no_std]
#![no_main]
#![allow(non_snake_case)]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan::{cursor_kind, uptime_ms};
use libartan_ui::{
    draw_button, draw_card, draw_divider, draw_label, draw_progress_bar, draw_segmented_control,
    draw_slider, draw_toggle, AppHandler, ArtanApp, ArtanWindow, Breadcrumb, BreadcrumbAction,
    BreadcrumbItem, ButtonVariant, Canvas, Color, ColorPicker, CsdAction, CsdState,
    DragRegionState, GridAction, GridItem, GridView, IconId, ListAction, ListItem, ListView,
    PointerEvent, Rect, SegmentedControl, SelectBox, Slider, TextAlign, TextInput, TextTone,
    TextView, Theme, Tooltip, UiState, WidgetId, WindowConfig, BREADCRUMB_HEIGHT, BUTTON_HEIGHT,
    CSD_HEADER_H, TOGGLE_HEIGHT,
};

libartan::entry_point!(run);

const ID_BTN_PRIMARY: WidgetId = 20;
const ID_BTN_OPER: WidgetId = 21;
const ID_BTN_STD: WidgetId = 22;
const ID_BTN_DANGER: WidgetId = 23;
const ID_BREADCRUMB: WidgetId = 24;
const ID_TOG_GLASS: WidgetId = 30;
const ID_SLIDER_DEMO: WidgetId = 35;
const ID_SEG_DEMO: WidgetId = 40;
const ID_COLOR_PICKER: WidgetId = 50;
const ID_DLG_FILE: WidgetId = 51;
const ID_DLG_CONFIRM: WidgetId = 52;
const ID_DLG_MSG: WidgetId = 53;

const TAG_DLG_FILE: u32 = 1;
const TAG_DLG_CONFIRM: u32 = 2;
const TAG_DLG_MSG: u32 = 3;

const TABS: [&str; 4] = ["Controls", "Views", "Color & Dialogs", "Theme & Metrics"];
const SELECT_OPTS: [&str; 4] = [
    "Artan Frosted Glass",
    "Artan High Contrast",
    "Artan Compact Mode",
    "Artan Pure Integer",
];

struct UiKitWindow {
    ui: UiState,
    csd: CsdState,
    drag: DragRegionState,
    loc: LocaleCatalog,
    tab: usize,
    clicks: u32,
    slider_val: i32,
    seg_idx: usize,
    glass_preview: bool,
    select_box: SelectBox,
    text_input: TextInput,
    demo_breadcrumb: Breadcrumb,
    tooltip: Tooltip,
    demo_list: ListView,
    demo_grid: GridView,
    demo_text: TextView,
    picker: ColorPicker,
    dialog_status: String,
    width: i32,
    height: i32,
}

impl UiKitWindow {
    fn new() -> Self {
        let mut demo_list = ListView::new();
        demo_list.set_items(vec![
            ListItem::new("Artan Desktop Shell", "Layer 1/3")
                .with_subtitle("Frosted glass compositor, panels & workspaces")
                .with_icon(IconId::Display)
                .accented(),
            ListItem::new("Artan File Manager", "44px ListView")
                .with_subtitle("VFS explorer, Trash, MIME launcher & drag-and-drop")
                .with_icon(IconId::FileManager),
            ListItem::new("Artan System Monitor", "Live Charts")
                .with_subtitle("RAM, Kernel Heap, SMP graphs & .artdrv services")
                .with_icon(IconId::SystemMonitor),
            ListItem::new("Artan Settings", "CSD & SelectBox")
                .with_subtitle("Multi-monitor, wallpapers, accents & hardware")
                .with_icon(IconId::Settings),
        ]);
        demo_list.selected = Some(0);

        let mut demo_grid = GridView::new().with_cell_size(116, 74, 8);
        demo_grid.set_items(vec![
            GridItem::swatch(0, "Artan Cyan", Color::rgb(56, 189, 248)),
            GridItem::swatch(1, "Emerald", Color::rgb(52, 211, 153)),
            GridItem::swatch(2, "Violet", Color::rgb(167, 139, 250)),
            GridItem::swatch(3, "Amber", Color::rgb(251, 191, 36)),
        ]);
        demo_grid.selected = Some(0);

        let demo_text = TextView::new(
            "Artan UI is a unified pure-integer #![no_std] toolkit shared by both Ring 0 \
compositor overlays and Ring 3 .artapp applications. Every widget renders with zero external crates \
and zero floating-point math, propagating frosted glass blur and live theme accents across rings.",
        )
        .with_tone(TextTone::Primary)
        .with_card(true)
        .with_padding(12);

        let mut text_input = TextInput::new("Type here to test TextInput...").with_max_len(48);
        text_input.leading_icon = Some("search");
        text_input.show_clear_btn = true;

        let mut demo_breadcrumb = Breadcrumb::new().with_editable(true);
        demo_breadcrumb.set_items(vec![
            BreadcrumbItem::new("Artan OS", "/").with_icon(IconId::Home),
            BreadcrumbItem::new("System", "/System"),
            BreadcrumbItem::new("Artan UI", "/System/ArtanUI"),
            BreadcrumbItem::new("Controls", "/System/ArtanUI/Controls"),
        ]);

        Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            loc: LocaleCatalog::for_current_app("artan.uikit"),
            tab: 0,
            clicks: 0,
            slider_val: 68,
            seg_idx: 0,
            glass_preview: true,
            select_box: SelectBox::new(0),
            text_input,
            demo_breadcrumb,
            tooltip: Tooltip::new(),
            demo_list,
            demo_grid,
            demo_text,
            picker: ColorPicker::from_rgb24(0x38BDF8),
            dialog_status: String::from("Click any dialog button to test native Layer 5 system dialogs"),
            width: 660,
            height: 520,
        }
    }

    fn body_rect(&self) -> Rect {
        Rect::new(
            14,
            CSD_HEADER_H + 10,
            (self.width - 28).max(200),
            (self.height - CSD_HEADER_H - 22).max(160),
        )
    }

    fn controls_rects(&self) -> (Rect, [Rect; 4], Rect, Rect, Rect, Rect, Rect) {
        let b = self.body_rect();
        let bc_r = Rect::new(b.x + 12, b.y + 34, b.w - 24, BREADCRUMB_HEIGHT);
        let bw = ((b.w - 42) / 4).max(60);
        let y1 = bc_r.bottom() + 10;
        let btns = [
            Rect::new(b.x + 12, y1, bw, BUTTON_HEIGHT),
            Rect::new(b.x + 18 + bw, y1, bw, BUTTON_HEIGHT),
            Rect::new(b.x + 24 + bw * 2, y1, bw, BUTTON_HEIGHT),
            Rect::new(b.x + 30 + bw * 3, y1, bw, BUTTON_HEIGHT),
        ];
        let seg_r = Rect::new(b.x + 12, y1 + BUTTON_HEIGHT + 10, b.w - 24, 34);
        let sl_r = Rect::new(b.x + 12, seg_r.bottom() + 10, b.w - 24, 34);
        let tog_r = Rect::new(b.x + 12, sl_r.bottom() + 8, b.w - 24, TOGGLE_HEIGHT);
        let sel_r = Rect::new(b.x + 12, tog_r.bottom() + 10, 240, 38);
        let inp_r = Rect::new(sel_r.right() + 12, tog_r.bottom() + 12, (b.right() - 12 - sel_r.right() - 12).max(120), 34);
        (bc_r, btns, seg_r, sl_r, tog_r, sel_r, inp_r)
    }

    fn breadcrumb_seed(&self) -> String {
        self.demo_breadcrumb
            .items
            .last()
            .map(|it| it.value.clone())
            .unwrap_or_else(|| String::from("/"))
    }

    fn apply_breadcrumb_path(&mut self, raw: &str) {
        let clean = raw.trim().trim_end_matches('/');
        let mut items = vec![BreadcrumbItem::new("Artan OS", "/").with_icon(IconId::Home)];
        let mut acc = String::new();
        for part in clean.split('/').filter(|p| !p.is_empty()) {
            acc = format!("{}/{}", acc, part);
            items.push(BreadcrumbItem::new(part, acc.clone()));
        }
        self.demo_breadcrumb.set_items(items);
    }

    fn views_rects(&self) -> (Rect, Rect, Rect) {
        let b = self.body_rect();
        let list_r = Rect::new(b.x + 12, b.y + 34, b.w - 24, 154);
        let grid_r = Rect::new(b.x + 12, list_r.bottom() + 10, b.w - 24, 92);
        let tv_y = grid_r.bottom() + 10;
        let tv_r = Rect::new(b.x + 12, tv_y, b.w - 24, (b.bottom() - tv_y - 12).max(64));
        (list_r, grid_r, tv_r)
    }

    fn dialog_rects(&self) -> (Rect, [Rect; 3]) {
        let b = self.body_rect();
        let cp_r = Rect::new(b.x + 12, b.y + 12, b.w - 24, 266);
        let by = cp_r.bottom() + 16;
        let bw = ((b.w - 40) / 3).max(90);
        let btns = [
            Rect::new(b.x + 12, by, bw, BUTTON_HEIGHT),
            Rect::new(b.x + 20 + bw, by, bw, BUTTON_HEIGHT),
            Rect::new(b.x + 28 + bw * 2, by, bw, BUTTON_HEIGHT),
        ];
        (cp_r, btns)
    }

    fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);

        if let CsdAction::TabSelected(t) =
            self.csd.interact_tabs(win, &mut self.ui, ev, TABS.len(), false, false)
        {
            self.tab = t;
            self.select_box.open = false;
            self.demo_breadcrumb.cancel_edit();
            let _ = self.tooltip.clear();
            let _ = self.ui.finish(ev);
            return true;
        }

        let mut acted = false;
        let mut over_ibeam = false;
        let mut over_hand = false;
        let (mx, my) = ev.coords();
        let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H);

        if matches!(ev, PointerEvent::Down { .. }) {
            if self.tooltip.clear() {
                acted = true;
            }
        }

        if self.tab == 0 {
            let (bc_r, btns, seg_r, sl_r, tog_r, sel_r, inp_r) = self.controls_rects();
            let seed = self.breadcrumb_seed();
            match self.demo_breadcrumb.interact(bc_r, &seed, ev) {
                BreadcrumbAction::Clicked(idx, _) => {
                    self.demo_breadcrumb.items.truncate(idx + 1);
                    self.demo_breadcrumb.hovered = None;
                    acted = true;
                }
                BreadcrumbAction::EnteredEdit | BreadcrumbAction::CancelledEdit | BreadcrumbAction::Redraw => {
                    acted = true;
                }
                _ => {}
            }
            if self.demo_breadcrumb.is_over_edit_area(bc_r, mx, my) {
                over_ibeam = true;
            } else if self.demo_breadcrumb.is_over_segment() {
                over_hand = true;
            }
            if inp_r.contains(mx, my) {
                over_ibeam = true;
            }
            if let PointerEvent::Move { x, y } = ev {
                let now = uptime_ms();
                if self.select_box.open || self.demo_breadcrumb.editing {
                    if self.tooltip.clear() {
                        acted = true;
                    }
                } else {
                    let tips: [(WidgetId, Rect, &str, Option<&str>); 5] = [
                        (ID_BREADCRUMB, bc_r, "Breadcrumb: click segment or empty area to edit", None),
                        (ID_BTN_PRIMARY, btns[0], "Primary accent action button", Some("+1")),
                        (ID_BTN_OPER, btns[1], "Operator secondary action button", Some("+1")),
                        (ID_BTN_STD, btns[2], "Standard neutral surface button", Some("+1")),
                        (ID_BTN_DANGER, btns[3], "Reset click counter to zero", Some("0")),
                    ];
                    let mut hit_tip = false;
                    for (tid, tr, tmsg, tsc) in tips {
                        if tr.contains(x, y) {
                            if self.tooltip.set_hover(tid, tr, tmsg, tsc, now) {
                                acted = true;
                            }
                            hit_tip = true;
                            break;
                        }
                    }
                    if !hit_tip && self.tooltip.clear() {
                        acted = true;
                    }
                }
            }
            if self.select_box.open {
                let (consumed, picked) =
                    self.select_box.interact(sel_r, SELECT_OPTS.len(), bounds, ev);
                if let Some(i) = picked {
                    self.select_box.selected = i;
                    acted = true;
                }
                if consumed {
                    let _ = self.ui.finish(ev);
                    return true;
                }
            }
            let (sel_dirty, picked) =
                self.select_box.interact(sel_r, SELECT_OPTS.len(), bounds, ev);
            if let Some(i) = picked {
                self.select_box.selected = i;
                acted = true;
            } else if sel_dirty {
                acted = true;
            }
            let (in_dirty, _) = self.text_input.interact(inp_r, ev);
            if in_dirty {
                acted = true;
            }
            for (i, id) in [ID_BTN_PRIMARY, ID_BTN_OPER, ID_BTN_STD, ID_BTN_DANGER]
                .iter()
                .enumerate()
            {
                if self.ui.interact(*id, btns[i], ev) {
                    if *id == ID_BTN_DANGER {
                        self.clicks = 0;
                    } else {
                        self.clicks = self.clicks.saturating_add(1);
                    }
                    acted = true;
                }
            }
            let seg = SegmentedControl::new(ID_SEG_DEMO, 3);
            if let Some(i) = seg.interact(&mut self.ui, seg_r, ev) {
                self.seg_idx = i;
                acted = true;
            }
            let sl = Slider::new(ID_SLIDER_DEMO, sl_r, self.slider_val, 0, 100).suffix("%");
            if let Some(next) = sl.interact(&mut self.ui, ev) {
                self.slider_val = next;
                acted = true;
            }
            if self.ui.interact(ID_TOG_GLASS, tog_r, ev) {
                self.glass_preview = !self.glass_preview;
                acted = true;
            }
        } else if self.tab == 1 {
            let (list_r, grid_r, tv_r) = self.views_rects();
            if self.demo_list.interact(list_r, ev) != ListAction::None {
                acted = true;
            }
            let (g_dirty, g_act) = self.demo_grid.interact(grid_r, ev);
            if g_dirty || !matches!(g_act, GridAction::None) {
                acted = true;
            }
            if self.demo_text.interact(tv_r, ev) {
                acted = true;
            }
        } else if self.tab == 2 {
            let (cp_r, btns) = self.dialog_rects();
            if self.picker.interact(cp_r, ID_COLOR_PICKER, ev).is_some() {
                acted = true;
            }
            if self.ui.interact(ID_DLG_FILE, btns[0], ev) {
                let _ = win.openFileDialog(TAG_DLG_FILE, "Artan UI File Picker Demo", "/System/ui/Wallpapers");
                acted = true;
            }
            if self.ui.interact(ID_DLG_CONFIRM, btns[1], ev) {
                let _ = win.confirmDialog(
                    TAG_DLG_CONFIRM,
                    3,
                    "Confirm Action",
                    "This native Layer 5 confirmation dialog is triggered via SYS_DIALOG.",
                    "Confirm",
                );
                acted = true;
            }
            if self.ui.interact(ID_DLG_MSG, btns[2], ev) {
                let _ = win.messageDialog(
                    TAG_DLG_MSG,
                    0,
                    "Artan UI",
                    "All Ring 3 apps share the same frosted-glass Artan UI component library.",
                );
                acted = true;
            }
        } else if self.drag.interact(win, self.body_rect(), ev, &[], false) {
            let _ = self.ui.finish(ev);
            return true;
        }

        win.setCursor(if over_ibeam {
            cursor_kind::IBEAM
        } else if over_hand || self.ui.hovered.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });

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

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.dispatch_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.dispatch_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, x: i32, y: i32, delta_y: i32) -> bool {
        if self.tab == 1 {
            let (list_r, _, tv_r) = self.views_rects();
            if list_r.contains(x, y) {
                return self.demo_list.on_scroll(list_r, delta_y);
            }
            if tv_r.contains(x, y) {
                return self.demo_text.on_scroll(tv_r, delta_y);
            }
        }
        false
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        self.tooltip.update(now_ms)
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        let _ = self.tooltip.clear();
        if self.tab == 0 {
            let (bc_r, _, _, _, _, _, inp_r) = self.controls_rects();
            if self.demo_breadcrumb.editing {
                match self.demo_breadcrumb.handle_key(bc_r, ch) {
                    BreadcrumbAction::CommittedEdit(val) => {
                        self.apply_breadcrumb_path(&val);
                        return true;
                    }
                    BreadcrumbAction::CancelledEdit | BreadcrumbAction::Redraw => return true,
                    _ => return false,
                }
            }
            if self.text_input.focused {
                return self.text_input.handle_key_ex(Some(inp_r), ch).is_dirty();
            }
        }
        false
    }

    fn onDialogResult(
        &mut self,
        _win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        self.dialog_status = match (tag, accepted) {
            (TAG_DLG_FILE, true) => format!("File selected: {}", value),
            (TAG_DLG_FILE, false) => String::from("File Open dialog cancelled"),
            (TAG_DLG_CONFIRM, true) => String::from("Confirm dialog accepted!"),
            (TAG_DLG_CONFIRM, false) => String::from("Confirm dialog cancelled"),
            (TAG_DLG_MSG, _) => String::from("Message dialog closed"),
            _ => String::from("Dialog callback received"),
        };
        true
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        let w = canvas.width();
        let h = canvas.height();
        self.width = w;
        self.height = h;

        CsdState::draw_tabs(canvas, theme, &self.ui, &TABS, self.tab, false, false);

        let b = self.body_rect();
        draw_card(canvas, theme, b, 12);

        if self.tab == 0 {
            let hdr = format!("Artan UI Interactive Controls  (Clicks: {})", self.clicks);
            draw_label(
                canvas,
                theme,
                Rect::new(b.x + 12, b.y + 12, b.w - 24, 20),
                &hdr,
                TextTone::Accent,
                TextAlign::Left,
            );
            let (bc_r, btns, seg_r, sl_r, tog_r, sel_r, inp_r) = self.controls_rects();
            self.demo_breadcrumb
                .draw(canvas, theme, bc_r, self.ui.mouse_x, self.ui.mouse_y);
            let specs = [
                (ID_BTN_PRIMARY, "Primary", ButtonVariant::Primary),
                (ID_BTN_OPER, "Operator", ButtonVariant::Operator),
                (ID_BTN_STD, "Standard", ButtonVariant::Standard),
                (ID_BTN_DANGER, "Reset", ButtonVariant::Danger),
            ];
            for (i, (id, lbl, var)) in specs.iter().enumerate() {
                draw_button(canvas, theme, &self.ui, *id, btns[i], lbl, *var, 1);
            }
            draw_segmented_control(
                canvas,
                theme,
                &self.ui,
                ID_SEG_DEMO,
                seg_r,
                &["Compact", "Balanced", "Comfortable"],
                Some(self.seg_idx),
            );
            draw_slider(
                canvas,
                theme,
                &self.ui,
                ID_SLIDER_DEMO,
                sl_r,
                self.slider_val,
                0,
                100,
                "%",
            );
            draw_toggle(
                canvas,
                theme,
                &self.ui,
                ID_TOG_GLASS,
                tog_r,
                "Frosted Glass Surface Pass-Through",
                self.glass_preview,
            );

            let cur_opt = SELECT_OPTS.get(self.select_box.selected).copied().unwrap_or(SELECT_OPTS[0]);
            let sel_hov = sel_r.contains(self.ui.mouse_x, self.ui.mouse_y);
            self.select_box.draw_header(canvas, theme, sel_r, cur_opt, sel_hov);

            let inp_hov = inp_r.contains(self.ui.mouse_x, self.ui.mouse_y);
            self.text_input
                .draw_styled(canvas, theme, inp_r, self.text_input.focused, inp_hov, true);

            let bar_y = sel_r.bottom() + 18;
            draw_divider(canvas, theme, b.x + 12, bar_y - 8, b.w - 24);
            let plbl = format!("Linked Progress Bar: {}%", self.slider_val);
            draw_label(canvas, theme, Rect::new(b.x + 12, bar_y, b.w - 24, 18), &plbl, TextTone::Muted, TextAlign::Left);
            draw_progress_bar(
                canvas,
                theme,
                Rect::new(b.x + 12, bar_y + 22, b.w - 24, 12),
                self.slider_val.clamp(0, 100) as u8,
                theme.accent,
            );

            if self.select_box.open {
                let opts: Vec<String> = SELECT_OPTS.iter().map(|s| String::from(*s)).collect();
                let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H);
                self.select_box.draw_popup(canvas, theme, sel_r, &opts, bounds);
            } else {
                self.tooltip
                    .draw(canvas, theme, Rect::new(0, 0, self.width, self.height));
            }
        } else if self.tab == 1 {
            draw_label(
                canvas,
                theme,
                Rect::new(b.x + 12, b.y + 10, b.w - 24, 20),
                "44px ListView, Thumbnail GridView & Scrollable TextView:",
                TextTone::Accent,
                TextAlign::Left,
            );
            let (list_r, grid_r, tv_r) = self.views_rects();
            self.demo_list.draw(canvas, theme, list_r, true);
            self.demo_grid.draw(canvas, theme, grid_r);
            self.demo_text.draw(canvas, theme, tv_r);
        } else if self.tab == 2 {
            let (cp_r, btns) = self.dialog_rects();
            self.picker.draw(canvas, theme, cp_r);
            draw_button(canvas, theme, &self.ui, ID_DLG_FILE, btns[0], "Open File...", ButtonVariant::Primary, 1);
            draw_button(canvas, theme, &self.ui, ID_DLG_CONFIRM, btns[1], "Confirm Dialog", ButtonVariant::Operator, 1);
            draw_button(canvas, theme, &self.ui, ID_DLG_MSG, btns[2], "Info Dialog", ButtonVariant::Standard, 1);
            let st_r = Rect::new(b.x + 14, btns[0].bottom() + 16, b.w - 28, 36);
            let hex = format!("Selected Color: #{:06X}   |   {}", self.picker.rgb24(), self.dialog_status);
            draw_label(canvas, theme, st_r, &hex, TextTone::Muted, TextAlign::Left);
        } else {
            let pid = libartan::getpid();
            let mode = if theme.is_light { "Artan Light" } else { "Artan Dark" };
            draw_label(
                canvas,
                theme,
                Rect::new(b.x + 16, b.y + 14, b.w - 32, 22),
                "Isolated Ring 3 Application Telemetry",
                TextTone::Accent,
                TextAlign::Left,
            );
            let lines = [
                format!("Process PID    : {} (CPL = 3, Private CR3)", pid),
                format!("Active Theme   : {}", mode),
                format!("Client Surface : {} x {} px (SHM ARGB32)", w, h),
                String::from("Package Format : /System/Apps/uikit.artapp"),
                format!("OS Version     : Artan OS {}", libartan::ARTAN_OS_VERSION),
            ];
            for (idx, line) in lines.iter().enumerate() {
                draw_label(
                    canvas,
                    theme,
                    Rect::new(b.x + 16, b.y + 46 + (idx as i32) * 22, b.w - 32, 20),
                    line,
                    if idx < 3 { TextTone::Primary } else { TextTone::Muted },
                    TextAlign::Left,
                );
            }

            let swatches = [
                ("Accent", theme.accent),
                ("Success", theme.ok_green),
                ("Warning", theme.warn_amber),
                ("Danger", theme.danger_red),
            ];
            let sw = ((b.w - 50) / 4).max(60);
            for (i, (name, col)) in swatches.iter().enumerate() {
                let r = Rect::new(b.x + 16 + (i as i32) * (sw + 6), b.y + 172, sw, 52);
                canvas.fill_rounded_rect(r, 10, *col);
                canvas.draw_text_centered(r, name, Color::rgb(255, 255, 255), 1);
            }
        }
    }
}

fn run(_args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.uikit",
            title: "Artan UI Kit",
            width: 660,
            height: 520,
            min_width: 520,
            min_height: 440,
        },
        UiKitWindow::new(),
    )
}
