//! # Notepad Application Window Bridge (`src/app.rs`)

use alloc::string::String;

use libartan::cursor_kind;
use libartan::locale::LocaleCatalog;
use libartan_ui::{
    AppHandler, ArtanApp, ArtanWindow, Canvas, CsdAction, CsdState, DragRegionState, PointerEvent,
    Theme, UiState, ViewTree, WindowConfig,
};

use crate::controllers::notepad_controller::{NotepadAction, NotepadController};
use crate::id;
use crate::layouts::editor_layout::EditorLayout;
use crate::views::{editor_view, find_bar_view, toolbar_view};

struct NotepadWindow {
    ctrl: NotepadController,
    ui: UiState,
    tree: ViewTree,
    csd: CsdState,
    drag: DragRegionState,
    win_w: i32,
    win_h: i32,
    init_arg: String,
}

impl NotepadWindow {
    fn new(arg: &str) -> Self {
        let ctrl = NotepadController::new();
        let mut tree = ViewTree::new();
        EditorLayout::build(&mut tree, 800, 540, ctrl.model.show_find);
        Self {
            ctrl,
            ui: UiState::new(),
            tree,
            csd: CsdState::new(),
            drag: DragRegionState::new(),
            win_w: 800,
            win_h: 540,
            init_arg: String::from(arg.trim()),
        }
    }

    fn rebuild_layout(&mut self) {
        EditorLayout::build(&mut self.tree, self.win_w, self.win_h, self.ctrl.model.show_find);
    }

    fn handle_pointer(&mut self, win: &mut ArtanWindow, ev: PointerEvent) -> bool {
        if self.ctrl.ctx_menu.open {
            let (consumed, picked) = self.ctrl.ctx_menu.interact(ev);
            if let Some(pid) = picked {
                let changed = self.ctrl.dispatch_context_pick(win, pid);
                if changed {
                    self.rebuild_layout();
                }
                return true;
            }
            if consumed {
                return true;
            }
        }

        self.ui.begin(ev);

        if self.ctrl.modal.open {
            let res = self.ctrl.modal.interact(self.win_w, self.win_h, &mut self.ui, ev);
            let vis = self.ui.finish(ev);
            if self.ctrl.handle_modal_result(win, res) {
                self.rebuild_layout();
                return true;
            }
            return vis;
        }

        // 1. Chrome-style CSD Tab Bar
        match self
            .csd
            .interact_tabs(win, &mut self.ui, ev, self.ctrl.model.tabs.len(), true, true)
        {
            CsdAction::TabSelected(i) => {
                self.ctrl.dispatch(win, NotepadAction::SelectTab(i));
                let _ = self.ui.finish(ev);
                return true;
            }
            CsdAction::TabClosed(i) => {
                self.ctrl.dispatch(win, NotepadAction::RequestCloseTab(i));
                let _ = self.ui.finish(ev);
                return true;
            }
            CsdAction::NewTab => {
                self.ctrl.dispatch(win, NotepadAction::NewTab);
                let _ = self.ui.finish(ev);
                return true;
            }
            CsdAction::None => {}
        }

        // 2. Toolbar buttons + Free-Area Drag on empty toolbar space
        let mut dirty = false;
        if let Some(act) = toolbar_view::handle_pointer(&self.tree, &mut self.ui, ev) {
            dirty |= self.ctrl.dispatch(win, act);
            self.rebuild_layout();
        }
        let tbar = self.tree.rectOf(id::TOOLBAR);
        let btns = EditorLayout::toolbar_button_rects(&self.tree);
        if self.drag.interact(win, tbar, ev, &btns, true) {
            let _ = self.ui.finish(ev);
            return true;
        }

        // 3. Collapsible Find/Replace bar
        let fb = find_bar_view::handle_pointer(&self.tree, &mut self.ui, &mut self.ctrl.model, ev);
        dirty |= fb.dirty;
        if let Some(act) = fb.action {
            dirty |= self.ctrl.dispatch(win, act);
            self.rebuild_layout();
        }

        // 4. Multi-line Editor + Right-Click Context Menu
        let er = self.tree.rectOf(id::EDITOR_AREA);
        if let PointerEvent::Down { x, y, button: 2 } = ev {
            if er.contains(x, y) {
                self.ctrl.dispatch(
                    win,
                    NotepadAction::OpenContextMenu {
                        x,
                        y,
                        win_w: self.win_w,
                        win_h: self.win_h,
                    },
                );
                let _ = self.ui.finish(ev);
                return true;
            }
        }
        if self.ctrl.model.cur_mut().editor.interact(win, er, ev) {
            self.ctrl.model.find_input.focused = false;
            self.ctrl.model.replace_input.focused = false;
            dirty = true;
        } else if fb.over_text_input {
            win.setCursor(cursor_kind::IBEAM);
        } else if self.ui.hovered.is_some() {
            win.setCursor(cursor_kind::HAND);
        }

        let vis = self.ui.finish(ev);
        dirty || vis
    }
}

impl AppHandler for NotepadWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        self.win_w = win.width();
        self.win_h = win.height();
        self.rebuild_layout();
        if !self.init_arg.is_empty() {
            let p = self.init_arg.clone();
            self.ctrl.open_path(&p);
        }
    }

    fn onResize(&mut self, _win: &mut ArtanWindow, width: i32, height: i32) {
        self.win_w = width;
        self.win_h = height;
        self.rebuild_layout();
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.ctrl.reload_locale(win);
    }

    fn onMouseMove(&mut self, win: &mut ArtanWindow, x: i32, y: i32, _left_held: bool) -> bool {
        self.handle_pointer(win, PointerEvent::Move { x, y })
    }

    fn onMouseDown(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Down { x, y, button })
    }

    fn onMouseUp(&mut self, win: &mut ArtanWindow, x: i32, y: i32, button: u8) -> bool {
        self.handle_pointer(win, PointerEvent::Up { x, y, button })
    }

    fn onMouseScroll(&mut self, _win: &mut ArtanWindow, _x: i32, _y: i32, delta_y: i32) -> bool {
        if self.ctrl.modal.open {
            return false;
        }
        self.ctrl.model.cur_mut().editor.scroll_wheel(delta_y)
    }

    fn onDrop(&mut self, win: &mut ArtanWindow, _x: i32, _y: i32, _mime: u32, payload: &str) -> bool {
        self.ctrl.on_drop(win, payload)
    }

    fn onDialogResult(
        &mut self,
        win: &mut ArtanWindow,
        tag: u32,
        accepted: bool,
        _color_rgb: u32,
        value: &str,
    ) -> bool {
        self.ctrl.on_dialog_result(win, tag, accepted, value)
    }

    fn onCloseRequest(&mut self, win: &mut ArtanWindow) -> bool {
        self.ctrl.on_close_request(win)
    }

    fn onKey(&mut self, win: &mut ArtanWindow, ch: char) -> bool {
        let prev_find = self.ctrl.model.show_find;
        let changed = self.ctrl.handle_key(win, ch);
        if self.ctrl.model.show_find != prev_find {
            self.rebuild_layout();
        }
        changed
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        editor_view::render(canvas, theme, &self.ui, &self.tree, &mut self.ctrl);
    }
}

pub fn run(args: &str) -> i32 {
    let loc = LocaleCatalog::for_current_app("artan.notepad");
    let title = loc.tr("notepad.title", "Notepad");
    ArtanApp::run_csd_confirm_close(
        WindowConfig {
            app_id: "artan.notepad",
            title: &title,
            width: 800,
            height: 540,
            min_width: 520,
            min_height: 360,
        },
        NotepadWindow::new(args),
    )
}
