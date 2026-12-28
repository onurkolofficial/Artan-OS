//! # Calculator Action Controller (`src/controllers/calc_controller.rs`)
//!
//! Mediates user [`CalcAction`] intents from [`crate::views`] and keyboard
//! shortcuts into [`CalcModel`] mutations and [`HistoryStore`]/[`PrefsStore`] persistence.

use alloc::string::String;

use libartan_ui::keys;

use crate::data::history_store::{HistoryStore, PrefsStore};
use crate::models::calc_model::{BinaryOp, CalcModel};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalcAction {
    Digit(char),
    Decimal,
    Op(BinaryOp),
    Equals,
    ClearAll,
    ClearEntry,
    Backspace,
    ToggleSign,
    Percent,
    Square,
    Sqrt,
    Reciprocal,
    MemClear,
    MemRecall,
    MemAdd,
    MemSub,
    ToggleHistory,
    ClearHistory,
    SelectHistory { index: usize, close_overlay: bool },
    CopyDisplay,
    PasteText(String),
}

pub struct CalcController {
    pub model: CalcModel,
    prefs: PrefsStore,
}

impl CalcController {
    pub fn new() -> Self {
        let prefs = PrefsStore::load();
        let show_history = prefs.show_history();
        let history = HistoryStore::load();
        Self {
            model: CalcModel::new(show_history, history),
            prefs,
        }
    }

    pub fn save_prefs(&mut self) {
        self.prefs.save_show_history(self.model.show_history);
    }

    pub fn dispatch(&mut self, action: CalcAction) -> bool {
        match action {
            CalcAction::Digit(d) => self.model.push_digit(d),
            CalcAction::Decimal => self.model.push_decimal(),
            CalcAction::Op(op) => self.model.set_operator(op),
            CalcAction::Equals => {
                if let Some(rec) = self.model.evaluate() {
                    self.model.push_history(rec);
                    HistoryStore::save(&self.model.history);
                }
            }
            CalcAction::ClearAll => self.model.clear_all(),
            CalcAction::ClearEntry => self.model.clear_entry(),
            CalcAction::Backspace => self.model.backspace(),
            CalcAction::ToggleSign => self.model.toggle_sign(),
            CalcAction::Percent => self.model.apply_percent(),
            CalcAction::Square => {
                if let Some(rec) = self.model.apply_square() {
                    self.model.push_history(rec);
                    HistoryStore::save(&self.model.history);
                }
            }
            CalcAction::Sqrt => {
                if let Some(rec) = self.model.apply_sqrt() {
                    self.model.push_history(rec);
                    HistoryStore::save(&self.model.history);
                }
            }
            CalcAction::Reciprocal => {
                if let Some(rec) = self.model.apply_reciprocal() {
                    self.model.push_history(rec);
                    HistoryStore::save(&self.model.history);
                }
            }
            CalcAction::MemClear => self.model.memory_clear(),
            CalcAction::MemRecall => self.model.memory_recall(),
            CalcAction::MemAdd => self.model.memory_add(),
            CalcAction::MemSub => self.model.memory_sub(),
            CalcAction::ToggleHistory => {
                self.model.show_history = !self.model.show_history;
                self.save_prefs();
            }
            CalcAction::ClearHistory => {
                self.model.history.clear();
                HistoryStore::save(&self.model.history);
            }
            CalcAction::SelectHistory {
                index,
                close_overlay,
            } => {
                if let Some(val) = self.model.history.get(index).map(|r| r.result.clone()) {
                    self.model.load_value(&val);
                    if close_overlay {
                        self.model.show_history = false;
                        self.save_prefs();
                    }
                }
            }
            CalcAction::CopyDisplay => {
                let _ = libartan::clipboard_set(self.model.display_value());
                return false;
            }
            CalcAction::PasteText(clip) => {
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
                        self.dispatch(a);
                        changed = true;
                    }
                }
                return changed;
            }
        }
        true
    }

    pub fn handle_key(&mut self, ch: char) -> bool {
        if ch == keys::CTRL_C {
            return self.dispatch(CalcAction::CopyDisplay);
        }
        if ch == keys::CTRL_V {
            let clip = libartan::clipboard_get();
            return self.dispatch(CalcAction::PasteText(clip));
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
            self.dispatch(act)
        } else {
            false
        }
    }
}
