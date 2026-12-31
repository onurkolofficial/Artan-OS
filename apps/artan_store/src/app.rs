//! # Artan Store Application Window (`src/app.rs`)

use alloc::string::String;
use alloc::vec::Vec;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, Color, CsdState, DragRegionState, PointerEvent,
    ScrollState, TextInput, Theme, UiState, ViewTree, WindowConfig,
};

use crate::layouts::store_layout::StoreLayout;
use crate::models::store_model::*;

pub(crate) struct StoreWindow {
    pub(crate) ui: UiState,
    pub(crate) csd: CsdState,
    pub(crate) drag: DragRegionState,
    pub(crate) loc: LocaleCatalog,
    pub(crate) tree: ViewTree,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) route: StoreRoute,
    pub(crate) back_stack: Vec<StoreRoute>,
    pub(crate) server_url: String,
    pub(crate) server_is_static: bool,
    pub(crate) server_offline: bool,
    pub(crate) offline_reason: String,
    pub(crate) status: String,
    pub(crate) last_error: String,
    pub(crate) search: TextInput,
    pub(crate) selected_cat: usize,
    pub(crate) content_scroll: ScrollState,
    pub(crate) catalog: Vec<StoreAppItem>,
    pub(crate) installed: Vec<InstalledAppItem>,
    pub(crate) developers: Vec<DeveloperItem>,
    pub(crate) app_detail: Option<StoreAppDetail>,
    pub(crate) dev_page: Option<DeveloperPageData>,
    pub(crate) dev_session: DevSessionState,
    pub(crate) dev_me: Option<DeveloperPageData>,
    pub(crate) dev_my_apps: Vec<StoreAppItem>,
    pub(crate) hits: Vec<HitRect>,
    pub(crate) pending_job: Option<(u32, PendingJobKind)>,
    pub(crate) anim_ms: u64,
    pub(crate) init_args: String,

    // Multi-step dialog wizard buffers
    pub(crate) wiz_handle: String,
    pub(crate) wiz_email: String,
    pub(crate) wiz_pass: String,
    pub(crate) wiz_login_id: String,
    pub(crate) wiz_pub_path: String,
    pub(crate) pending_action_id: String,
}

impl StoreWindow {
    fn new(initial_args: &str) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.store");
        let status = loc.tr("store.status.ready", "Connected to Artan Store");
        let mut search = TextInput::new(&loc.tr(
            "store.search.placeholder",
            "Search applications or developers...",
        ))
        .with_max_len(64);
        search.leading_icon = Some("search");
        search.show_clear_btn = true;

        let mut s = Self {
            ui: UiState::new(),
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            loc,
            tree: ViewTree::new(),
            width: 1060,
            height: 660,
            route: StoreRoute::Tab(TAB_DISCOVER),
            back_stack: Vec::new(),
            server_url: String::from("https://onurkolofficial.github.io/Artan-OS"),
            server_is_static: true,
            server_offline: false,
            offline_reason: String::new(),
            status,
            last_error: String::new(),
            search,
            selected_cat: 0,
            content_scroll: ScrollState::new(),
            catalog: Vec::new(),
            installed: Vec::new(),
            developers: Vec::new(),
            app_detail: None,
            dev_page: None,
            dev_session: DevSessionState::default(),
            dev_me: None,
            dev_my_apps: Vec::new(),
            hits: Vec::new(),
            pending_job: None,
            anim_ms: 0,
            init_args: String::from(initial_args.trim()),
            wiz_handle: String::new(),
            wiz_email: String::new(),
            wiz_pass: String::new(),
            wiz_login_id: String::new(),
            wiz_pub_path: String::new(),
            pending_action_id: String::new(),
        };
        s.rebuild_layout();
        s.refresh_status();
        s.refresh_installed();
        s
    }

    pub(crate) fn rebuild_layout(&mut self) {
        StoreLayout::build(
            &mut self.tree,
            self.width,
            self.height,
            &self.route,
            self.server_offline,
        );
    }

    pub(crate) fn active_sidebar_tab(&self) -> usize {
        match &self.route {
            StoreRoute::Tab(t) => *t,
            StoreRoute::AppDetail(_) => TAB_DISCOVER,
            StoreRoute::DeveloperPage(_) => TAB_DEVELOPERS,
        }
    }
}

impl AppHandler for StoreWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        self.rebuild_layout();
        win.setTitle(&self.loc.tr("store.title", "Store"));
        let args = core::mem::take(&mut self.init_args);
        if !self.handle_launch_args(&args) {
            self.refresh_catalog();
        }
    }

    fn onTick(&mut self, _win: &mut ArtanWindow, uptime_ms: u64) -> bool {
        self.poll_pending_job(uptime_ms)
    }

    fn onPause(&mut self, _win: &mut ArtanWindow) {
        self.ui.hovered = None;
        self.ui.active = None;
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
        self.rebuild_layout();
        self.content_scroll.clamp();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        self.search.placeholder = self.loc.tr(
            "store.search.placeholder",
            "Search applications or developers...",
        );
        if self.server_offline {
            self.status = self.loc.tr(
                "store.offline.status",
                "No internet connection — cannot reach Artan Store server",
            );
        }
        win.setTitle(&self.loc.tr("store.title", "Store"));
    }

    fn onOpenArgs(&mut self, _win: &mut ArtanWindow, args: &str) -> bool {
        self.handle_launch_args(args)
    }

    fn onDialogResult(
        &mut self,
        win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        self.handle_dialog_result(win, tag, accepted, value)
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
        let vp = self.tree.rectOf(crate::id::VIEWPORT);
        if vp.contains(x, y) {
            return self.content_scroll.scroll_wheel(delta_y, 48);
        }
        false
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        self.handle_key(ch)
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);
        self.draw_topbar(canvas, theme);
        self.draw_sidebar(canvas, theme);
        self.draw_content(canvas, theme);
        self.draw_footer(canvas, theme);
    }
}

pub fn run(args: &str) -> i32 {
    ArtanApp::run_csd(
        WindowConfig {
            app_id: "artan.store",
            title: "Store",
            width: 1060,
            height: 660,
            min_width: 780,
            min_height: 500,
        },
        StoreWindow::new(args),
    )
}
