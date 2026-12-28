use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    AppHandler, AppRouter, ArtanApp, ArtanWindow, Canvas, ContextMenuState, CsdState,
    DragRegionState, ListView, PointerEvent, TextInput, Theme, UiState, ViewTree, WidgetEvent,
    WindowConfig,
};

use crate::id;
use crate::layouts::device_layout::DeviceLayout;
use crate::models::device_model::*;

pub(crate) struct DevicesWindow {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) ctx_menu: ContextMenuState,
    pub(crate) filter: TextInput,
    pub(crate) list: ListView,
    pub(crate) loc: LocaleCatalog,
    pub(crate) tab: usize,
    pub(crate) raw_lines: Vec<String>,
    pub(crate) entries: Vec<DeviceEntry>,
    pub(crate) visible_indices: Vec<usize>,
    pub(crate) selected: Option<usize>,
    pub(crate) status: String,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) router: AppRouter<DeviceTab>,
    pub(crate) tree: ViewTree,
}

impl DevicesWindow {
    fn new() -> Self {
        let loc = LocaleCatalog::for_current_app("artan.devices");
        let mut filter = TextInput::new(&loc.tr("devices.filter", "Filter devices, PCI IDs, drivers..."))
            .with_max_len(48);
        filter.leading_icon = Some("search");
        filter.show_clear_btn = true;
        let empty_txt = loc.tr("devices.empty", "No matching hardware entries");
        let sync_txt = loc.tr("devices.synced", "Hardware inventory synchronized");
        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            ctx_menu: ContextMenuState::new(),
            filter,
            list: ListView::new().with_empty_text(&empty_txt),
            loc,
            tab: 0,
            raw_lines: Vec::new(),
            entries: Vec::new(),
            visible_indices: Vec::new(),
            selected: None,
            status: sync_txt,
            width: 760,
            height: 520,
            router: AppRouter::new(DeviceTab::CpuPower),
            tree: ViewTree::new(),
        };
        s.reload();
        s
    }


    pub(crate) fn rebuild_layout(&mut self) {
        DeviceLayout::build(&mut self.tree, self.width, self.height);
    }
}

impl AppHandler for DevicesWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        self.rebuild_layout();
        win.setTitle(&self.loc.tr("devices.title", "Device Manager"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.filter.placeholder = self.loc.tr("devices.filter", "Filter devices, PCI IDs, drivers...");
        win.setTitle(&self.loc.tr("devices.title", "Device Manager"));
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

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        let lr = self.tree.rectOf(id::DEVICE_LIST);
        self.list.on_scroll(lr, delta_y)
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if self.filter.focused {
            let (_, r_filter, _, _) = self.toolbar_rects();
            match self.filter.handle_key_ex(Some(r_filter), ch) {
                WidgetEvent::TextChanged => {
                    self.sync_list();
                    return true;
                }
                ev => return ev.is_dirty(),
            }
        }
        let lr = self.tree.rectOf(id::DEVICE_LIST);
        if let WidgetEvent::Selected(vis_idx) = self.list.handle_key(lr, ch) {
            if let Some(&orig) = self.visible_indices.get(vis_idx) {
                self.selected = Some(orig);
            }
            return true;
        }
        false
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.render_main(canvas, theme);
    }
}

pub fn run(_args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.devices",
            title: "Device Manager",
            width: 760,
            height: 520,
            min_width: 560,
            min_height: 400,
        },
        DevicesWindow::new(),
    )
}
