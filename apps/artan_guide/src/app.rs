//! # Artan Guide & UI Studio Window Bridge (`src/app.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    alt_held, ctrl_held, keys, AppHandler, AppRouter, ArtanApp, ArtanWindow, Breadcrumb,
    BreadcrumbAction, BreadcrumbItem, Canvas, Color, ColorPicker, CsdState,
    GridItem, GridView, IconId, ListItem, ListView, NumberInput, PointerEvent, Rect, ScrollState,
    SelectBox, SplitOrientation, SplitPane, TextInput, TextTone, TextView, Theme, Tooltip,
    UiState, ViewTree, WindowConfig, CSD_HEADER_H,
};

use crate::data::showcase_data::SELECT_OPTS;
use crate::id;
use crate::layouts::uikit_layout::UiKitLayout;
use crate::models::uikit_model::*;

pub(crate) struct UiKitWindow {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) loc: LocaleCatalog,
    pub(crate) router: AppRouter<usize>,
    pub(crate) page: usize,
    pub(crate) search: TextInput,
    pub(crate) home_scroll: ScrollState,
    pub(crate) sidebar_scroll: ScrollState,
    pub(crate) page_scroll: ScrollState,
    pub(crate) status: String,
    // Interactive UI Studio state
    pub(crate) clicks: u32,
    pub(crate) slider_val: i32,
    pub(crate) seg_idx: usize,
    pub(crate) num_demo: NumberInput,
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
    pub(crate) tree: ViewTree,
}

impl UiKitWindow {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.uikit");
        let search_ph = loc.tr("uikit.search_placeholder", "Search guide & UI...");
        let mut search = TextInput::new(&search_ph).with_max_len(48);
        search.leading_icon = Some("search");
        search.show_clear_btn = true;

        let mut demo_list = ListView::new();
        demo_list.set_items(vec![
            ListItem::new("Artan Desktop Shell", "Layer 1/3")
                .with_subtitle("Frosted glass compositor, panels & 4 workspaces")
                .with_icon(IconId::Display)
                .accented(),
            ListItem::new("Artan File Manager", "Multi-Tab")
                .with_subtitle("VFS explorer, Trash, async FileOps & SDK submenus")
                .with_icon(IconId::FileManager),
            ListItem::new("Artan Archive Manager", "ZIP / AES")
                .with_subtitle("ZIP, TAR, ISO 9660, RAR4/5 & encrypted password archives")
                .with_icon(IconId::ArchiveApp),
            ListItem::new("Artan Control Center", "Settings")
                .with_subtitle("Themes, blur, wallpapers, audio, recovery & OTA updates")
                .with_icon(IconId::Settings),
        ]);
        demo_list.selected = Some(0);

        let mut demo_grid = GridView::new().with_cell_size(116, 72, 8);
        demo_grid.set_items(vec![
            GridItem::swatch(0, "Artan Cyan", Color::rgb(56, 189, 248)),
            GridItem::swatch(1, "Emerald", Color::rgb(52, 211, 153)),
            GridItem::swatch(2, "Violet", Color::rgb(167, 139, 250)),
            GridItem::swatch(3, "Amber", Color::rgb(251, 191, 36)),
            GridItem::swatch(4, "Rose", Color::rgb(244, 63, 94)),
            GridItem::swatch(5, "Indigo", Color::rgb(99, 102, 241)),
            GridItem::swatch(6, "Teal", Color::rgb(45, 212, 191)),
            GridItem::swatch(7, "Coral", Color::rgb(251, 146, 60)),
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

        let dlg_hint = loc.tr(
            "uikit.dialog_hint",
            "Click any button to test native Layer 5 system dialogs",
        );
        let ready = loc.tr("uikit.ready", "Explore system features or try live Artan UI widgets");

        Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            loc,
            router: AppRouter::new(PAGE_HOME),
            page: PAGE_HOME,
            search,
            home_scroll: ScrollState::new(),
            sidebar_scroll: ScrollState::new(),
            page_scroll: ScrollState::new(),
            status: ready,
            clicks: 0,
            slider_val: 68,
            seg_idx: 1,
            num_demo: NumberInput::new(24, 12, 48).with_step(2).with_suffix("px"),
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
            split_pane: SplitPane::new(SplitOrientation::Horizontal, 500).with_min_sizes(160, 160),
            picker: ColorPicker::from_rgb24(0x38BDF8),
            dialog_status: dlg_hint,
            width: 880,
            height: 580,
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
        win.setTitle(&self.loc.tr("uikit.title", "Artan Guide & UI Studio"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.search.placeholder = self
            .loc
            .tr("uikit.search_placeholder", "Search guide & UI...");
        win.setTitle(&self.loc.tr("uikit.title", "Artan Guide & UI Studio"));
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
        if self.page == PAGE_HOME {
            return self.home_scroll.scroll_wheel(delta_y, 44);
        }
        let sb = self.tree.rectOf(id::SIDEBAR);
        if sb.contains(x, y) {
            return self.sidebar_scroll.scroll_wheel(delta_y, 38);
        }
        if self.page == PAGE_UI_CONTROLS {
            let cr = self.studio_controls_rects();
            if self.select_box.open {
                let bounds = Rect::new(0, CSD_HEADER_H, self.width, self.height - CSD_HEADER_H);
                return self
                    .select_box
                    .on_scroll(cr.sel_r, SELECT_OPTS.len(), bounds, x, y, delta_y);
            }
            if let Some(v) = self.num_demo.scroll_wheel(cr.num_r, x, y, delta_y) {
                self.status = format!("NumberInput = {}px", v);
                return true;
            }
            return self.page_scroll.scroll_wheel(delta_y, 38);
        }
        if self.page == PAGE_UI_VIEWS {
            let (list_r, grid_r, tv_r) = self.studio_views_rects();
            if list_r.contains(x, y) {
                return self.demo_list.on_scroll(list_r, delta_y);
            }
            if grid_r.contains(x, y) {
                return self.demo_grid.scroll_wheel(grid_r, delta_y);
            }
            if tv_r.contains(x, y) {
                return self.demo_text.on_scroll(tv_r, delta_y);
            }
            return false;
        }
        self.page_scroll.scroll_wheel(delta_y, 42)
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, now_ms: u64) -> bool {
        self.tooltip.update(now_ms)
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        let _ = self.tooltip.clear();

        if self.search.focused {
            if ch == keys::ESC {
                self.search.focused = false;
                return true;
            }
            let sr = self.tree.rectOf(id::TOP_SEARCH);
            let ev = self.search.handle_key_ex(Some(sr), ch);
            if !self.search.text.trim().is_empty() && self.page != PAGE_HOME {
                self.page = PAGE_HOME;
                self.home_scroll.offset = 0;
            }
            return ev.is_dirty();
        }

        if self.page == PAGE_UI_CONTROLS {
            if self.select_box.open {
                let (dirty, _) = self.select_box.on_key(SELECT_OPTS.len(), ch);
                return dirty;
            }
            let cr = self.studio_controls_rects();
            if self.demo_breadcrumb.editing {
                match self.demo_breadcrumb.handle_key(cr.bc_r, ch) {
                    BreadcrumbAction::CommittedEdit(val) => {
                        self.apply_breadcrumb_path(&val);
                        return true;
                    }
                    BreadcrumbAction::CancelledEdit | BreadcrumbAction::Redraw => return true,
                    _ => return false,
                }
            }
            let (nc, nv) = self.num_demo.handle_key(ch);
            if nc {
                if let Some(v) = nv {
                    self.status = format!("NumberInput = {}px", v);
                }
                return true;
            }
            if self.text_input.focused {
                return self.text_input.handle_key_ex(Some(cr.inp_r), ch).is_dirty();
            }
        }

        if ctrl_held() && ch.to_ascii_lowercase() == 'f' {
            self.search.focused = true;
            self.search.select_all_text();
            return true;
        }
        if alt_held() && ch == keys::LEFT {
            return self.go_back();
        }
        if alt_held() && ch == keys::RIGHT {
            return self.go_forward();
        }
        if ch == keys::ESC && self.page != PAGE_HOME {
            self.go_home();
            return true;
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
            (TAG_DLG_FILE, true) => format!("Selected file: {}", value),
            (TAG_DLG_FILE, false) => String::from("File Open dialog cancelled"),
            (TAG_DLG_CONFIRM, true) => String::from("Confirm dialog accepted!"),
            (TAG_DLG_CONFIRM, false) => String::from("Confirm dialog cancelled"),
            (TAG_DLG_MSG, _) => String::from("Info dialog closed"),
            (TAG_DLG_PW, true) => format!("Masked password received ({} chars)", value.chars().count()),
            (TAG_DLG_PW, false) => String::from("Password dialog cancelled"),
            _ => String::from("Dialog callback received"),
        };
        true
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        self.width = canvas.width();
        self.height = canvas.height();

        self.draw_topbar(canvas, theme);

        if self.page == PAGE_HOME {
            self.draw_home(canvas, theme);
        } else {
            self.draw_sidebar(canvas, theme);
            if matches!(
                self.page,
                PAGE_UI_CONTROLS | PAGE_UI_VIEWS | PAGE_UI_DIALOGS
            ) {
                self.draw_studio_page(canvas, theme);
            } else {
                self.draw_guide_page(canvas, theme);
            }
        }

        self.draw_status_footer(canvas, theme);
    }
}

pub fn run(_args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.uikit");
    let title = loc.tr("uikit.title", "Artan Guide & UI Studio");
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.uikit",
            title: &title,
            width: 880,
            height: 580,
            min_width: 640,
            min_height: 460,
        },
        UiKitWindow::new(),
    )
}
