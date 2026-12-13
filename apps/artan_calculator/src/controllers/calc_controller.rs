//! # Calculator Controller (`controllers/calc_controller.rs`)
//!
//! Mediates user commands from [`crate::views`] and keyboard shortcuts into
//! [`CalculatorEngine`] mutations and [`HistoryStore`] persistence.

use crate::core::engine::{BinaryOp, CalculatorEngine};
use crate::data::history_store::HistoryStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}

pub struct CalcController {
    pub engine: CalculatorEngine,
    pub history: HistoryStore,
    pub show_history: bool,
}

impl CalcController {
    pub fn new(show_history: bool) -> Self {
        Self {
            engine: CalculatorEngine::new(),
            history: HistoryStore::load(),
            show_history,
        }
    }

    pub fn dispatch(&mut self, action: CalcAction) {
        match action {
            CalcAction::Digit(d) => self.engine.push_digit(d),
            CalcAction::Decimal => self.engine.push_decimal(),
            CalcAction::Op(op) => self.engine.set_operator(op),
            CalcAction::Equals => {
                if let Some(rec) = self.engine.evaluate() {
                    self.history.push(rec);
                }
            }
            CalcAction::ClearAll => self.engine.clear_all(),
            CalcAction::ClearEntry => self.engine.clear_entry(),
            CalcAction::Backspace => self.engine.backspace(),
            CalcAction::ToggleSign => self.engine.toggle_sign(),
            CalcAction::Percent => self.engine.apply_percent(),
            CalcAction::Square => {
                if let Some(rec) = self.engine.apply_square() {
                    self.history.push(rec);
                }
            }
            CalcAction::Sqrt => {
                if let Some(rec) = self.engine.apply_sqrt() {
                    self.history.push(rec);
                }
            }
            CalcAction::Reciprocal => {
                if let Some(rec) = self.engine.apply_reciprocal() {
                    self.history.push(rec);
                }
            }
            CalcAction::MemClear => self.engine.memory_clear(),
            CalcAction::MemRecall => self.engine.memory_recall(),
            CalcAction::MemAdd => self.engine.memory_add(),
            CalcAction::MemSub => self.engine.memory_sub(),
            CalcAction::ToggleHistory => {
                self.show_history = !self.show_history;
            }
            CalcAction::ClearHistory => {
                self.history.clear();
            }
        }
    }

    pub fn select_history_item(&mut self, idx: usize) {
        if let Some(item) = self.history.items().get(idx) {
            let val = item.result.clone();
            self.engine.load_value(&val);
        }
    }
}
