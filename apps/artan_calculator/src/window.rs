//! # Calculator Window Orchestrator (`window.rs`)

#![allow(non_snake_case)]

use libartan::locale::LocaleCatalog;
use libartan::settings::AppSettings;
use libartan_ui::{AppHandler, ArtanWindow, Canvas, Color, PointerEvent, Rect, Theme, UiState};

use crate::controllers::calc_controller::{CalcAction, CalcController};
use crate::core::engine::BinaryOp;
use crate::layouts::responsive::CalcLayout;
use crate::views::{display_view, history_view, keypad_view};

pub struct CalculatorWindow {
    ctrl: CalcController,
    settings: AppSettings,
    loc: LocaleCatalog,
    ui: UiState,
    width: i32,
    height: i32,
}

impl CalculatorWindow {
    pub fn new(settings: AppSettings) -> Self {
        let show_history = settings.get_bool("show_history", false);
        Self {
            ctrl: CalcController::new(show_history),
            settings,
            loc: LocaleCatalog::for_current_app("artan.calculator"),
            ui: UiState::new(),
            width: 344,
            height: 446,
        }
    }

    fn persist_prefs(&mut self) {
        self.settings
            .set("show_history", if self.ctrl.show_history { "true" } else { "false" });
        let _ = self.settings.save();
    }

    fn dispatch_pointer(&mut self, ev: PointerEvent) -> bool {
        self.ui.begin(ev);
        let layout = CalcLayout::compute(self.width, self.height, self.ctrl.show_history);
        let mut acted = false;

        if let Some(act) = display_view::handle_pointer(layout.header_rect, &mut self.ui, ev) {
            self.ctrl.dispatch(act);
            if act == CalcAction::ToggleHistory {
                self.persist_prefs();
            }
            acted = true;
        } else if let Some(h_rect) = layout.history_rect {
            let (h_act, h_sel) = history_view::handle_pointer(h_rect, &self.ctrl, &mut self.ui, ev);
            if let Some(act) = h_act {
                self.ctrl.dispatch(act);
                acted = true;
            } else if let Some(idx) = h_sel {
                self.ctrl.select_history_item(idx);
                if !layout.side_by_side_history {
                    self.ctrl.show_history = false;
                }
                acted = true;
            } else if layout.side_by_side_history {
                if let Some(act) =
                    keypad_view::handle_pointer(layout.memory_rect, layout.keypad_rect, &mut self.ui, ev)
                {
                    self.ctrl.dispatch(act);
                    acted = true;
                }
            } else {
                // Compact overlay mode: still allow memory strip above history drawer.
                if let Some(act) = keypad_view::handle_pointer(
                    layout.memory_rect,
                    Rect::new(0, 0, 0, 0),
                    &mut self.ui,
                    ev,
                ) {
                    self.ctrl.dispatch(act);
                    acted = true;
                }
            }
        } else if let Some(act) =
            keypad_view::handle_pointer(layout.memory_rect, layout.keypad_rect, &mut self.ui, ev)
        {
            self.ctrl.dispatch(act);
            acted = true;
        }

        let visual_dirty = self.ui.finish(ev);
        acted || visual_dirty
    }
}

impl AppHandler for CalculatorWindow {
    fn onCreate(&mut self, win: &mut ArtanWindow) {
        win.setTitle(&self.loc.tr("calc.title", "Calculator"));
    }

    fn onLanguageChanged(&mut self, win: &mut ArtanWindow) {
        self.loc.reload();
        win.setTitle(&self.loc.tr("calc.title", "Calculator"));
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

    fn onKey(&mut self, _win: &mut ArtanWindow, ch: char) -> bool {
        if ch == '\x03' {
            let _ = libartan::clipboard_set(self.ctrl.engine.display_value());
            return false;
        }
        if ch == '\x05' {
            let clip = libartan::clipboard_get();
            let mut changed = false;
            for c in clip.chars().take(32) {
                let act = match c {
                    '0'..='9' => Some(CalcAction::Digit(c)),
                    '.' | ',' => Some(CalcAction::Decimal),
                    '+' => Some(CalcAction::Op(BinaryOp::Add)),
                    '-' => Some(CalcAction::Op(BinaryOp::Sub)),
                    '*' => Some(CalcAction::Op(BinaryOp::Mul)),
                    '/' => Some(CalcAction::Op(BinaryOp::Div)),
                    _ => None,
                };
                if let Some(a) = act {
                    self.ctrl.dispatch(a);
                    changed = true;
                }
            }
            return changed;
        }
        let action = match ch {
            '0'..='9' => Some(CalcAction::Digit(ch)),
            '.' | ',' => Some(CalcAction::Decimal),
            '+' => Some(CalcAction::Op(BinaryOp::Add)),
            '-' => Some(CalcAction::Op(BinaryOp::Sub)),
            '*' | 'x' | 'X' => Some(CalcAction::Op(BinaryOp::Mul)),
            '/' => Some(CalcAction::Op(BinaryOp::Div)),
            '=' | '\n' | '\r' => Some(CalcAction::Equals),
            '\x08' => Some(CalcAction::Backspace),
            '\x1b' | 'c' | 'C' => Some(CalcAction::ClearAll),
            '%' => Some(CalcAction::Percent),
            'h' | 'H' => Some(CalcAction::ToggleHistory),
            _ => None,
        };
        if let Some(act) = action {
            self.ctrl.dispatch(act);
            if act == CalcAction::ToggleHistory {
                self.persist_prefs();
            }
            true
        } else {
            false
        }
    }

    fn onRender(&mut self, canvas: &mut Canvas<'_>, theme: &Theme) {
        canvas.clear(Color::TRANSPARENT);

        let layout = CalcLayout::compute(canvas.width(), canvas.height(), self.ctrl.show_history);
        display_view::render(
            canvas,
            theme,
            &self.ui,
            &self.loc,
            layout.header_rect,
            layout.display_rect,
            &self.ctrl,
        );

        if let Some(h_rect) = layout.history_rect {
            if layout.side_by_side_history {
                keypad_view::render(canvas, theme, &self.ui, layout.memory_rect, layout.keypad_rect);
                history_view::render(canvas, theme, &self.ui, &self.loc, h_rect, &self.ctrl);
            } else {
                keypad_view::render(
                    canvas,
                    theme,
                    &self.ui,
                    layout.memory_rect,
                    Rect::new(0, 0, 0, 0),
                );
                history_view::render(canvas, theme, &self.ui, &self.loc, h_rect, &self.ctrl);
            }
        } else {
            keypad_view::render(canvas, theme, &self.ui, layout.memory_rect, layout.keypad_rect);
        }
    }

    fn onSaveState(&mut self) {
        self.persist_prefs();
    }
}
