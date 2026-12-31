//! # Calculator Application Window Bridge (`src/app.rs`)

use libartan::cursor_kind;
use libartan::locale::LocaleCatalog;
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, PointerEvent, ScrollState, Theme, UiState, ViewTree,
    WindowConfig,
};

use crate::controllers::calc_controller::CalcController;
use crate::layouts::calc_layout::CalcLayout;
use crate::views::{history_view, main_view};

struct CalculatorWindow {
    ctrl: CalcController,
    loc: LocaleCatalog,
    ui: UiState,
    tree: ViewTree,
    layout: CalcLayout,
    history_scroll: ScrollState,
    width: i32,
    height: i32,
}

impl CalculatorWindow {
    fn new() -> Self {
        let ctrl = CalcController::new();
        let mut tree = ViewTree::new();
        let layout = CalcLayout::build(
            &mut tree,
            368,
            486,
            ctrl.model.show_history,
            ctrl.model.scientific_mode,
        );
        Self {
            ctrl,
            loc: LocaleCatalog::for_current_app("artan.calculator"),
            ui: UiState::new(),
            tree,
            layout,
            history_scroll: ScrollState::new(),
            width: 368,
            height: 486,
        }
    }

    fn rebuild_layout(&mut self) {
        self.layout = CalcLayout::build(
            &mut self.tree,
            self.width,
            self.height,
            self.ctrl.model.show_history,
            self.ctrl.model.scientific_mode,
        );
    }

    fn dispatch_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let (dirty, act_opt) = main_view::handle_pointer(
            &self.tree,
            &self.layout,
            &mut self.ui,
            &mut self.history_scroll,
            self.ctrl.model.history.len(),
            ev,
        );
        let mut acted = dirty;
        if let Some(action) = act_opt {
            let was_hist = self.ctrl.model.show_history;
            let changed = self.ctrl.dispatch(action);
            if changed {
                if !was_hist && self.ctrl.model.show_history {
                    self.history_scroll.offset = 0;
                }
                self.rebuild_layout();
                acted = true;
            }
        }
        win.setCursor(if self.ui.hovered.is_some() {
            cursor_kind::HAND
        } else {
            cursor_kind::ARROW
        });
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
        history_view::on_scroll(
            &self.tree,
            &self.layout,
            &mut self.history_scroll,
            self.ctrl.model.history.len(),
            delta_y,
        )
    }

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        let was_hist = self.ctrl.model.show_history;
        let changed = self.ctrl.handle_key(ch);
        if changed {
            if !was_hist && self.ctrl.model.show_history {
                self.history_scroll.offset = 0;
            }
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
            &mut self.history_scroll,
            &self.loc,
            &self.ctrl.model,
        );
    }

    fn onSaveState(&mut self) {
        self.ctrl.save_prefs();
    }
}

pub fn run(_args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.calculator");
    let title = loc.tr("calc.title", "Calculator");
    ArtanApp::run(
        WindowConfig {
            app_id: "artan.calculator",
            title: &title,
            width: 368,
            height: 486,
            min_width: 310,
            min_height: 410,
        },
        CalculatorWindow::new(),
    )
}
