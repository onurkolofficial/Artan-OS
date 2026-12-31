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
    Sin,
    Cos,
    Tan,
    Log10,
    Ln,
    Factorial,
    Abs,
    Pow10,
    InsertPi,
    InsertE,
    MemClear,
    MemRecall,
    MemAdd,
    MemSub,
    SetMode(bool),
    ToggleAngleMode,
    ToggleHistory,
    CloseHistory,
    ClearHistory,
    SelectHistory(usize),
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
        let sci = prefs.scientific_mode();
        let deg = prefs.deg_mode();
        let history = HistoryStore::load();
        Self {
            model: CalcModel::new(sci, deg, history),
            prefs,
        }
    }

    pub fn save_prefs(&mut self) {
        self.prefs
            .save_prefs(self.model.scientific_mode, self.model.deg_mode);
    }

    fn record_result(&mut self, rec_opt: Option<crate::models::calc_model::CalcRecord>) {
        if let Some(rec) = rec_opt {
            self.model.push_history(rec);
            HistoryStore::save(&self.model.history);
        }
    }

    pub fn dispatch(&mut self, action: CalcAction) -> bool {
        match action {
            CalcAction::Digit(d) => self.model.push_digit(d),
            CalcAction::Decimal => self.model.push_decimal(),
            CalcAction::Op(op) => self.model.set_operator(op),
            CalcAction::Equals => {
                let rec = self.model.evaluate();
                self.record_result(rec);
            }
            CalcAction::ClearAll => self.model.clear_all(),
            CalcAction::ClearEntry => self.model.clear_entry(),
            CalcAction::Backspace => self.model.backspace(),
            CalcAction::ToggleSign => self.model.toggle_sign(),
            CalcAction::Percent => self.model.apply_percent(),
            CalcAction::Square => {
                let rec = self.model.apply_square();
                self.record_result(rec);
            }
            CalcAction::Sqrt => {
                let rec = self.model.apply_sqrt();
                self.record_result(rec);
            }
            CalcAction::Reciprocal => {
                let rec = self.model.apply_reciprocal();
                self.record_result(rec);
            }
            CalcAction::Sin => {
                let rec = self.model.apply_sin();
                self.record_result(rec);
            }
            CalcAction::Cos => {
                let rec = self.model.apply_cos();
                self.record_result(rec);
            }
            CalcAction::Tan => {
                let rec = self.model.apply_tan();
                self.record_result(rec);
            }
            CalcAction::Log10 => {
                let rec = self.model.apply_log10();
                self.record_result(rec);
            }
            CalcAction::Ln => {
                let rec = self.model.apply_ln();
                self.record_result(rec);
            }
            CalcAction::Factorial => {
                let rec = self.model.apply_factorial();
                self.record_result(rec);
            }
            CalcAction::Abs => {
                let rec = self.model.apply_abs();
                self.record_result(rec);
            }
            CalcAction::Pow10 => {
                let rec = self.model.apply_pow10();
                self.record_result(rec);
            }
            CalcAction::InsertPi => self.model.insert_pi(),
            CalcAction::InsertE => self.model.insert_e(),
            CalcAction::MemClear => self.model.memory_clear(),
            CalcAction::MemRecall => self.model.memory_recall(),
            CalcAction::MemAdd => self.model.memory_add(),
            CalcAction::MemSub => self.model.memory_sub(),
            CalcAction::SetMode(sci) => {
                if self.model.scientific_mode != sci || self.model.show_history {
                    self.model.scientific_mode = sci;
                    self.model.show_history = false;
                    self.save_prefs();
                } else {
                    return false;
                }
            }
            CalcAction::ToggleAngleMode => {
                self.model.deg_mode = !self.model.deg_mode;
                self.save_prefs();
            }
            CalcAction::ToggleHistory => {
                self.model.show_history = !self.model.show_history;
            }
            CalcAction::CloseHistory => {
                self.model.show_history = false;
            }
            CalcAction::ClearHistory => {
                self.model.history.clear();
                HistoryStore::save(&self.model.history);
            }
            CalcAction::SelectHistory(index) => {
                if let Some(rec) = self.model.history.get(index).cloned() {
                    self.model.load_record(&rec);
                    self.model.show_history = false;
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
                        '^' => Some(CalcAction::Op(BinaryOp::Pow)),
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
        if self.model.show_history && ch == '\x1b' {
            return self.dispatch(CalcAction::CloseHistory);
        }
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
            '^' => Some(CalcAction::Op(BinaryOp::Pow)),
            '=' | '\n' | '\r' => Some(CalcAction::Equals),
            '\x08' => Some(CalcAction::Backspace),
            '\x1b' | 'c' | 'C' => Some(CalcAction::ClearAll),
            '%' => Some(CalcAction::Percent),
            '!' => Some(CalcAction::Factorial),
            'h' | 'H' => Some(CalcAction::ToggleHistory),
            'm' | 'M' => Some(CalcAction::SetMode(!self.model.scientific_mode)),
            _ => None,
        };
        if let Some(act) = action {
            self.dispatch(act)
        } else {
            false
        }
    }
}
