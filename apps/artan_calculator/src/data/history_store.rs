//! # Persistent Calculation History Store (`data/history_store.rs`)
//!
//! Persists the most recent calculations to `/Data/Apps/artan.calculator/history.dat`
//! so history survives application restarts and system reboots.

use alloc::string::String;
use alloc::vec::Vec;

use libartan::settings::ensure_app_data_dir;
use libartan::{read_file_vec, sync, write_file};

use crate::core::engine::CalcRecord;

const APP_ID: &str = "artan.calculator";
const HISTORY_PATH: &str = "/Data/Apps/artan.calculator/history.dat";
const LEGACY_HISTORY_PATH: &str = "/Data/Artan/apps/calculator.history";
const MAX_HISTORY_ITEMS: usize = 24;

pub struct HistoryStore {
    items: Vec<CalcRecord>,
}

impl HistoryStore {
    pub fn load() -> Self {
        let mut items = Vec::new();
        let bytes_opt = read_file_vec(HISTORY_PATH).or_else(|| read_file_vec(LEGACY_HISTORY_PATH));
        if let Some(bytes) = bytes_opt {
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
        let _ = ensure_app_data_dir(APP_ID);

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
