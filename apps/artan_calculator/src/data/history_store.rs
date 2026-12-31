//! # Persistent History & Preferences Stores (`src/data/history_store.rs`)

use alloc::string::String;
use alloc::vec::Vec;

use libartan::settings::{ensure_app_data_dir, AppSettings};
use libartan::{read_file_vec, sync, write_file};

use crate::models::calc_model::CalcRecord;

const APP_ID: &str = "artan.calculator";
const HISTORY_PATH: &str = "/Data/Apps/artan.calculator/history.dat";
pub const MAX_HISTORY_ITEMS: usize = 48;

pub struct HistoryStore;

impl HistoryStore {
    pub fn load() -> Vec<CalcRecord> {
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
        items.truncate(MAX_HISTORY_ITEMS);
        items
    }

    pub fn save(items: &[CalcRecord]) {
        let _ = ensure_app_data_dir(APP_ID);
        let mut buf = String::new();
        for item in items.iter().take(MAX_HISTORY_ITEMS) {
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

pub struct PrefsStore {
    settings: AppSettings,
}

impl PrefsStore {
    pub fn load() -> Self {
        Self {
            settings: AppSettings::load(APP_ID),
        }
    }

    pub fn scientific_mode(&self) -> bool {
        self.settings.get_bool("scientific_mode", false)
    }

    pub fn deg_mode(&self) -> bool {
        self.settings.get_bool("deg_mode", true)
    }

    pub fn save_prefs(&mut self, scientific: bool, deg_mode: bool) {
        self.settings
            .set("scientific_mode", if scientific { "true" } else { "false" });
        self.settings
            .set("deg_mode", if deg_mode { "true" } else { "false" });
        let _ = self.settings.save();
    }
}
