//! # Persistent Calculation History Store (`data/history_store.rs`)
//!
//! Persists the most recent calculations to `/Data/Artan/apps/calculator.history`
//! so history survives application restarts and system reboots.

use alloc::string::String;
use alloc::vec::Vec;

use libartan::{create_dir, read_file_vec, sync, write_file};

use crate::core::engine::CalcRecord;

const HISTORY_PATH: &str = "/Data/Artan/apps/calculator.history";
const MAX_HISTORY_ITEMS: usize = 24;

pub struct HistoryStore {
    items: Vec<CalcRecord>,
}

impl HistoryStore {
    pub fn load() -> Self {
        let mut items = Vec::new();
        if let Some(bytes) = read_file_vec(HISTORY_PATH) {
            if let Ok(text) = core::str::from_utf8(&bytes) {
                for line in text.lines() {
                    if let Some((expr, res)) = line.split_once('|') {
                        items.push(CalcRecord {
                            expression: String::from(expr.trim()),
                            result: String::from(res.trim()),
                        });
                    }
                }
            }
        }
        Self { items }
    }

    pub fn items(&self) -> &[CalcRecord] {
        &self.items
    }

    pub fn push(&mut self, record: CalcRecord) {
        self.items.insert(0, record);
        if self.items.len() > MAX_HISTORY_ITEMS {
            self.items.truncate(MAX_HISTORY_ITEMS);
        }
        self.save();
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.save();
    }

    fn save(&self) {
        let _ = create_dir("/Data");
        let _ = create_dir("/Data/Artan");
        let _ = create_dir("/Data/Artan/apps");

        let mut buf = String::new();
        for item in &self.items {
            buf.push_str(&item.expression);
            buf.push('|');
            buf.push_str(&item.result);
            buf.push('\n');
        }
        if write_file(HISTORY_PATH, buf.as_bytes()).is_some() {
            let _ = sync();
        }
    }
}
