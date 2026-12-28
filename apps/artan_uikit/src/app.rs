use alloc::format;
use alloc::string::String;
use alloc::vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    AppHandler, AppRouter, ArtanApp, ArtanWindow, Breadcrumb, BreadcrumbAction, BreadcrumbItem,
    Canvas, Color, ColorPicker, CsdState, DragRegionState, GridItem, GridView, IconId, ListItem,
    ListView, PointerEvent, Rect, SelectBox, SplitOrientation, SplitPane, TextInput, TextTone,
    TextView, Theme, Tooltip, UiState, ViewTree, WindowConfig, CSD_HEADER_H,
};

use crate::data::showcase_data::SELECT_OPTS;
use crate::layouts::uikit_layout::UiKitLayout;
use crate::models::uikit_model::*;

pub(crate) struct UiKitWindow {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) loc: LocaleCatalog,
    pub(crate) tab: usize,
    pub(crate) clicks: u32,
    pub(crate) slider_val: i32,
    pub(crate) seg_idx: usize,
    pub(crate) glass_preview: bool,
    pub(crate) chk_demo: bool,
    pub(crate) radio_idx: usize,
    pub(crate) select_box: SelectBox,
    pub(crate) text_input: TextInput,
    pub(crate) demo_breadcrumb: Breadcrumb,
    pub(crate) tooltip: Tooltip,
    pub(crate) demo_list: ListView,
    pub(crate) demo_grid: GridView,
    pub(crate) demo_text: TextView,
    pub(crate) split_pane: SplitPane,
    pub(crate) picker: ColorPicker,
    pub(crate) dialog_status: String,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) router: AppRouter<ShowcaseTab>,
    pub(crate) tree: ViewTree,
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

        let loc = LocaleCatalog::for_current_app("artan.uikit");
        let dlg_hint = loc.tr(
            "uikit.dialog_hint",
            "Click any dialog button to test native Layer 5 system dialogs",
        );
        Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            loc,
            tab: 0,
            clicks: 0,
            slider_val: 68,
            seg_idx: 0,
            glass_preview: true,
            chk_demo: true,
            radio_idx: 0,
            select_box: SelectBox::new(0),
            text_input,
            demo_breadcrumb,
            tooltip: Tooltip::new(),
            demo_list,
            demo_grid,
            demo_text,
            split_pane: SplitPane::new(SplitOrientation::Horizontal, 540).with_min_sizes(180, 180),
            picker: ColorPicker::from_rgb24(0x38BDF8),
            dialog_status: dlg_hint,
            width: 680,
            height: 560,
            router: AppRouter::new(ShowcaseTab::Controls),
            tree: ViewTree::new(),
        }
    }


    pub(crate) fn rebuild_layout(&mut self) {
        UiKitLayout::build(&mut self.tree, self.width, self.height);
    }
}

impl AppHandler for UiKitWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        self.rebuild_layout();
        win.setTitle(&self.loc.tr("uikit.title", "Artan UI Kit"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("uikit.title", "Artan UI Kit"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
        self.rebuild_layout();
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
        if self.tab == 0 && self.select_box.open {
            let (_, _, _, _, _, _, _, sel_r, _) = self.controls_rects();
            let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H);
            return self.select_box.on_scroll(sel_r, SELECT_OPTS.len(), bounds, x, y, delta_y);
        }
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
            if self.select_box.open {
                let (dirty, _) = self.select_box.on_key(SELECT_OPTS.len(), ch);
                return dirty;
            }
            let (bc_r, _, _, _, _, _, _, _, inp_r) = self.controls_rects();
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
        self.render_main(canvas, theme);
    }
}

pub fn run(_args: &str) -> i32 {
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
