use alloc::string::String;

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, PointerEvent, Theme, UiState, ViewTree, WindowConfig,
};

use crate::layouts::installer_layout::InstallerLayout;
use crate::models::installer_model::*;

pub(crate) struct InstallerWindow {
    pub(crate) ui: UiState,
    pub(crate) loc: LocaleCatalog,
    pub(crate) pkg_loc_bundle: Option<String>,
    pub(crate) pkg_path: String,
    pub(crate) app_name: String,
    pub(crate) app_name_key: String,
    pub(crate) app_version: String,
    pub(crate) app_author: String,
    pub(crate) app_category: String,
    pub(crate) app_desc: String,
    pub(crate) app_desc_key: String,
    pub(crate) app_entry: String,
    pub(crate) app_perms: String,
    pub(crate) pkg_size: usize,
    pub(crate) create_shortcut: bool,
    pub(crate) stage: WizardStage,
    pub(crate) status_msg: String,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) tree: ViewTree,
}

impl InstallerWindow {
    fn new(pkg_path: &str) -> Self {
        let loc = LocaleCatalog::for_current_app("artan.installer");
        let ready_msg = loc.tr("installer.status.ready", "Ready to install verified package");
        let mut w = Self {
            ui: UiState::new(),
            loc,
            pkg_loc_bundle: None,
            pkg_path: String::from(pkg_path.trim()),
            app_name: String::from("Artan Application"),
            app_name_key: String::new(),
            app_version: String::from(libartan::ARTAN_OS_VERSION),
            app_author: String::from("Unknown"),
            app_category: String::from("Apps"),
            app_desc: String::from("Select a .artapp installer package to install."),
            app_desc_key: String::new(),
            app_entry: String::from("app"),
            app_perms: String::from("standard"),
            pkg_size: 0,
            create_shortcut: true,
            stage: WizardStage::PickFile,
            status_msg: ready_msg,
            width: 470,
            height: 360,
            tree: ViewTree::new(),
        };
        w.load_metadata();
        w
    }


    pub(crate) fn rebuild_layout(&mut self) {
        InstallerLayout::build(&mut self.tree, self.width, self.height);
    }
}

impl AppHandler for InstallerWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        win.setTitle(&self.window_title());
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        if let Some(bundle) = self.pkg_loc_bundle.clone() {
            self.loc.load_artloc_str(&bundle);
        }
        win.setTitle(&self.window_title());
    }

    fn onDrop(&mut self, win: &mut ArtanWindow, _x: i32, _y: i32, _mime: u32, payload: &str) -> bool {
        let first = payload.lines().next().unwrap_or("").trim();
        if first.to_ascii_lowercase().ends_with(".artapp") {
            self.pkg_path = String::from(first);
            self.loc.reload();
            self.load_metadata();
            win.setTitle(&self.window_title());
            return true;
        }
        false
    }

    fn onDialogResult(
        &mut self,
        win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        if tag == TAG_BROWSE_PKG && accepted && !value.trim().is_empty() {
            self.pkg_path = String::from(value.trim());
            self.loc.reload();
            self.load_metadata();
            win.setTitle(&self.window_title());
            return true;
        }
        false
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

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        self.render_main(canvas, theme);
    }
}

pub fn run(args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.installer",
            title: "App Installer",
            width: 470,
            height: 360,
            min_width: 410,
            min_height: 320,
        },
        InstallerWindow::new(args),
    )
}
