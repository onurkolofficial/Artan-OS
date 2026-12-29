//! # Artan Store Shell Data Service (`src/data/store_service.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::exec_shell;

use crate::app::StoreWindow;
use crate::models::store_model::*;

/// Formats a byte count cleanly using pure integer arithmetic.
pub(crate) fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        let mib = bytes / (1024 * 1024);
        let tenths = ((bytes % (1024 * 1024)) * 10) / (1024 * 1024);
        format!("{}.{} MiB", mib, tenths)
    } else if bytes >= 1024 {
        let kib = bytes / 1024;
        format!("{} KiB", kib)
    } else {
        format!("{} B", bytes)
    }
}

fn parse_catalog_app_row(line: &str, dev_console_layout: bool) -> Option<StoreAppItem> {
    let rest = line.trim().strip_prefix("APP|")?;
    let cols: Vec<&str> = rest.split('|').collect();
    if dev_console_layout {
        // store dev apps --raw:
        // APP|id|name|ver|cat|dev_h|dev_n|verif|dls|size|sig|published|summary
        if cols.len() < 12 {
            return None;
        }
        return Some(StoreAppItem {
            app_id: String::from(cols[0]),
            name: String::from(cols[1]),
            version: String::from(cols[2]),
            category: String::from(cols[3]),
            dev_handle: String::from(cols[4]),
            dev_name: String::from(cols[5]),
            dev_verified: cols[6] == "1",
            downloads: cols[7].parse::<u64>().unwrap_or(0),
            size: cols[8].parse::<u64>().unwrap_or(0),
            sig_status: String::from(cols[9]),
            published: cols[10] != "0",
            summary: String::from(cols[11]),
            installed_version: String::new(),
            update_available: false,
        });
    }
    // store list --raw / store dev-page --raw:
    // APP|id|name|ver|cat|dev_h|dev_n|verif|dls|size|sig|inst_ver|upd_avail|summary
    if cols.len() < 13 {
        return None;
    }
    Some(StoreAppItem {
        app_id: String::from(cols[0]),
        name: String::from(cols[1]),
        version: String::from(cols[2]),
        category: String::from(cols[3]),
        dev_handle: String::from(cols[4]),
        dev_name: String::from(cols[5]),
        dev_verified: cols[6] == "1",
        downloads: cols[7].parse::<u64>().unwrap_or(0),
        size: cols[8].parse::<u64>().unwrap_or(0),
        sig_status: String::from(cols[9]),
        installed_version: String::from(cols[10]),
        update_available: cols[11] == "1",
        summary: String::from(cols[12]),
        published: true,
    })
}

impl StoreWindow {
    pub(crate) fn refresh_status(&mut self) {
        let raw = exec_shell("store status --raw");
        let mut sess = DevSessionState::default();
        for line in raw.lines() {
            if let Some((k, v)) = line.trim().split_once('=') {
                let val = v.trim();
                match k.trim() {
                    "server_url" if !val.is_empty() => self.server_url = String::from(val),
                    "dev_logged_in" => sess.logged_in = val.eq_ignore_ascii_case("true"),
                    "dev_handle" => sess.handle = String::from(val),
                    "dev_name" => sess.display_name = String::from(val),
                    "dev_email" => sess.email = String::from(val),
                    "dev_verified" => sess.verified = val.eq_ignore_ascii_case("true"),
                    _ => {}
                }
            }
        }
        self.dev_session = sess;
    }

    pub(crate) fn refresh_catalog(&mut self) {
        let cat = CATEGORIES[self.selected_cat % CATEGORIES.len()];
        let q = self.search.text.trim();
        let mut cmd = String::from("store list --raw");
        if cat != "All" {
            cmd.push_str(&format!(" cat={}", cat));
        }
        if !q.is_empty() {
            cmd.push_str(&format!(" q={}", q));
        }
        let raw = exec_shell(&cmd);
        let first = raw.lines().next().unwrap_or("").trim();
        if first.to_ascii_lowercase().contains("store list failed:") {
            self.last_error = String::from(first);
            self.catalog.clear();
            self.status = String::from(first);
            return;
        }
        self.last_error.clear();
        let mut items = Vec::new();
        for line in raw.lines() {
            if let Some(a) = parse_catalog_app_row(line, false) {
                items.push(a);
            }
        }
        self.catalog = items;
        self.status = self.loc.tr_fmt(
            "store.status.catalog_count",
            "{count} application(s) available",
            &[("count", &format!("{}", self.catalog.len()))],
        );
    }

    pub(crate) fn refresh_installed(&mut self) {
        let raw = exec_shell("artapp list_raw");
        let mut list = Vec::new();
        for line in raw.lines() {
            let Some(rest) = line.trim().strip_prefix("APP|") else {
                continue;
            };
            let cols: Vec<&str> = rest.split('|').collect();
            if cols.len() >= 7 {
                let id = String::from(cols[0]);
                let store_match = self
                    .catalog
                    .iter()
                    .find(|c| c.app_id.eq_ignore_ascii_case(&id));
                let (store_ver, upd) = match store_match {
                    Some(c) => (c.version.clone(), c.update_available),
                    None => (String::new(), false),
                };
                list.push(InstalledAppItem {
                    app_id: id,
                    name: String::from(cols[1]),
                    version: String::from(cols[2]),
                    category: String::from(cols[3]),
                    path: String::from(cols[4]),
                    size: cols[5].parse::<u64>().unwrap_or(0),
                    is_critical: cols[6] == "1",
                    store_version: store_ver,
                    update_available: upd,
                });
            }
        }
        list.sort_by(|a, b| {
            b.update_available
                .cmp(&a.update_available)
                .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
        });
        self.installed = list;
    }

    pub(crate) fn refresh_developers(&mut self) {
        let raw = exec_shell("store devs --raw");
        let first = raw.lines().next().unwrap_or("").trim();
        if first.to_ascii_lowercase().contains("store devs failed:") {
            self.last_error = String::from(first);
            self.developers.clear();
            self.status = String::from(first);
            return;
        }
        self.last_error.clear();
        let mut list = Vec::new();
        for line in raw.lines() {
            let Some(rest) = line.trim().strip_prefix("DEV|") else {
                continue;
            };
            let cols: Vec<&str> = rest.split('|').collect();
            if cols.len() >= 8 {
                list.push(DeveloperItem {
                    handle: String::from(cols[0]),
                    display_name: String::from(cols[1]),
                    verified: cols[2] == "1",
                    country: String::from(cols[3]),
                    app_count: cols[4].parse::<u32>().unwrap_or(0),
                    total_downloads: cols[5].parse::<u64>().unwrap_or(0),
                    bio: String::from(cols[6]),
                    website: String::from(cols[7]),
                });
            }
        }
        self.developers = list;
        self.status = self.loc.tr_fmt(
            "store.status.devs_count",
            "{count} developer(s) registered",
            &[("count", &format!("{}", self.developers.len()))],
        );
    }

    pub(crate) fn load_app_detail(&mut self, app_id: &str) -> bool {
        let raw = exec_shell(&format!("store info --raw {}", app_id.trim()));
        let first = raw.lines().next().unwrap_or("").trim();
        if first.to_ascii_lowercase().contains("store info failed:") {
            self.last_error = String::from(first);
            self.status = String::from(first);
            return false;
        }
        self.last_error.clear();
        let mut d = StoreAppDetail::default();
        for line in raw.lines() {
            let t = line.trim();
            if let Some(rest) = t.strip_prefix("RELEASE|") {
                let cols: Vec<&str> = rest.split('|').collect();
                if cols.len() >= 4 {
                    d.releases.push(StoreRelease {
                        version: String::from(cols[0]),
                        size: cols[1].parse::<u64>().unwrap_or(0),
                        released_at: String::from(cols[2]),
                        changelog: String::from(cols[3]),
                    });
                }
                continue;
            }
            if let Some((k, v)) = t.split_once('=') {
                let val = v.trim();
                match k.trim() {
                    "app_id" => d.app_id = String::from(val),
                    "name" => d.name = String::from(val),
                    "version" => d.version = String::from(val),
                    "category" => d.category = String::from(val),
                    "summary" => d.summary = String::from(val),
                    "description" => d.description = String::from(val),
                    "changelog" => d.changelog = String::from(val),
                    "min_os_version" => d.min_os_version = String::from(val),
                    "permissions" => d.permissions = String::from(val),
                    "website" => d.website = String::from(val),
                    "developer_handle" => d.dev_handle = String::from(val),
                    "developer_name" => d.dev_name = String::from(val),
                    "developer_verified" => d.dev_verified = val == "1",
                    "package_size" => d.package_size = val.parse::<u64>().unwrap_or(0),
                    "signature_status" => d.signature_status = String::from(val),
                    "downloads" => d.downloads = val.parse::<u64>().unwrap_or(0),
                    "updated_at" => d.updated_at = String::from(val),
                    "installed_version" => d.installed_version = String::from(val),
                    "update_available" => d.update_available = val == "1",
                    _ => {}
                }
            }
        }
        if d.app_id.is_empty() {
            return false;
        }
        self.app_detail = Some(d);
        true
    }

    pub(crate) fn load_developer_page(&mut self, handle: &str) -> bool {
        let raw = exec_shell(&format!("store dev-page --raw {}", handle.trim()));
        let first = raw.lines().next().unwrap_or("").trim();
        if first.to_ascii_lowercase().contains("store dev-page failed:") {
            self.last_error = String::from(first);
            self.status = String::from(first);
            return false;
        }
        self.last_error.clear();
        let mut p = DeveloperPageData::default();
        for line in raw.lines() {
            let t = line.trim();
            if let Some(a) = parse_catalog_app_row(t, false) {
                p.apps.push(a);
                continue;
            }
            if let Some((k, v)) = t.split_once('=') {
                let val = v.trim();
                match k.trim() {
                    "handle" => p.handle = String::from(val),
                    "display_name" => p.display_name = String::from(val),
                    "verified" => p.verified = val == "1",
                    "bio" => p.bio = String::from(val),
                    "website" => p.website = String::from(val),
                    "country" => p.country = String::from(val),
                    "ed25519_pubkey" => p.ed25519_pubkey = String::from(val),
                    "created_at" => p.created_at = String::from(val),
                    "app_count" => p.app_count = val.parse::<u32>().unwrap_or(0),
                    "total_downloads" => p.total_downloads = val.parse::<u64>().unwrap_or(0),
                    _ => {}
                }
            }
        }
        if p.handle.is_empty() {
            return false;
        }
        self.dev_page = Some(p);
        true
    }

    pub(crate) fn refresh_dev_studio(&mut self) {
        self.refresh_status();
        if !self.dev_session.logged_in {
            self.dev_me = None;
            self.dev_my_apps.clear();
            return;
        }
        let raw_me = exec_shell("store dev me --raw");
        let first = raw_me.lines().next().unwrap_or("").trim();
        if first.to_ascii_lowercase().contains("store dev me failed:") {
            self.last_error = String::from(first);
            self.dev_me = None;
            self.dev_my_apps.clear();
            return;
        }
        self.last_error.clear();
        let mut p = DeveloperPageData::default();
        for line in raw_me.lines() {
            if let Some((k, v)) = line.trim().split_once('=') {
                let val = v.trim();
                match k.trim() {
                    "handle" => p.handle = String::from(val),
                    "display_name" => p.display_name = String::from(val),
                    "email" => p.email = String::from(val),
                    "verified" => p.verified = val == "1",
                    "bio" => p.bio = String::from(val),
                    "website" => p.website = String::from(val),
                    "country" => p.country = String::from(val),
                    "ed25519_pubkey" => p.ed25519_pubkey = String::from(val),
                    "app_count" => p.app_count = val.parse::<u32>().unwrap_or(0),
                    "total_downloads" => p.total_downloads = val.parse::<u64>().unwrap_or(0),
                    _ => {}
                }
            }
        }
        self.dev_me = Some(p);

        let raw_apps = exec_shell("store dev apps --raw");
        let mut mine = Vec::new();
        for line in raw_apps.lines() {
            if let Some(a) = parse_catalog_app_row(line, true) {
                mine.push(a);
            }
        }
        self.dev_my_apps = mine;
    }

    pub(crate) fn find_local_app_path(&self, app_id: &str) -> Option<String> {
        self.installed
            .iter()
            .find(|a| a.app_id.eq_ignore_ascii_case(app_id))
            .map(|a| a.path.clone())
    }
}
