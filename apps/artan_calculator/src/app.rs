//! # Calculator Application Window Bridge (`src/app.rs`)

use libartan::locale::LocaleCatalog;
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, PointerEvent, Theme, UiState, ViewTree,
    WindowConfig,
};

use crate::controllers::calc_controller::CalcController;
use crate::layouts::calc_layout::CalcLayout;
use crate::views::main_view;

struct CalculatorWindow {
    ctrl: CalcController,
    loc: LocaleCatalog,
    ui: UiState,
    tree: ViewTree,
    layout: CalcLayout,
    width: i32,
    height: i32,
}

impl CalculatorWindow {
    fn new() -> Self {
        let ctrl = CalcController::new();
        let mut tree = ViewTree::new();
        let layout = CalcLayout::build(&mut tree, 344, 446, ctrl.model.show_history, ctrl.model.history.len());
        Self {
            ctrl,
            loc: LocaleCatalog::for_current_app("artan.calculator"),
            ui: UiState::new(),
            tree,
            layout,
            width: 344,
            height: 446,
        }
    }

    fn rebuild_layout(&mut self) {
        self.layout = CalcLayout::build(
            &mut self.tree,
            self.width,
            self.height,
            self.ctrl.model.show_history,
            self.ctrl.model.history.len(),
        );
    }

    fn dispatch_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let acted = if let Some(action) = main_view::handle_pointer(&self.tree, &self.layout, &mut self.ui, ev) {
            let changed = self.ctrl.dispatch(action);
            if changed {
                self.rebuild_layout();
            }
            changed
        } else {
            false
        };
        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for CalculatorWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.width = win.width();
        self.height = win.height();
        self.rebuild_layout();
        win.setTitle(&self.loc.tr("calc.title", "Calculator"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("calc.title", "Calculator"));
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.width = width;
        self.height = height;
        self.rebuild_layout();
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

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        let changed = self.ctrl.handle_key(ch);
        if changed {
            self.rebuild_layout();
        }
        changed
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        main_view::render(
            canvas,
            theme,
            &self.ui,
            &self.tree,
            &self.layout,
            &self.loc,
            &self.ctrl.model,
        );
    }

    fn onSaveState(&mut self) {
        self.ctrl.save_prefs();
    }
}

pub fn run(_args: &str) -> i32 {
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.calculator",
            title: "Calculator",
            width: 344,
            height: 446,
            min_width: 280,
            min_height: 360,
        },
        CalculatorWindow::new(),
    )
}
