//! # Artan Store Shell Data Service (`src/data/store_service.rs`)

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use libartan::{exec_shell, notify};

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

/// Extracts the detail message after a case-insensitive failure prefix (e.g. `"store list failed:"`).
pub(crate) fn extract_failure_detail<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let trimmed = line.trim();
    if trimmed.len() >= prefix.len() && trimmed[..prefix.len()].eq_ignore_ascii_case(prefix) {
        return Some(trimmed[prefix.len()..].trim());
    }
    None
}

/// Returns `true` when an error message indicates network / server-connectivity failure
/// (as opposed to an application-level 4xx/validation response from a reachable server).
pub(crate) fn is_connection_error(err: &str) -> bool {
    let low = err.trim().to_ascii_lowercase();
    if low.is_empty() {
        return true;
    }
    const APP_LEVEL: [&str; 12] = [
        "not found",
        "unauthorized",
        "invalid password",
        "invalid credentials",
        "already exists",
        "already taken",
        "not signed in",
        "session invalid",
        "expired",
        "forbidden",
        "invalid handle",
        "invalid email",
    ];
    if APP_LEVEL.iter().any(|k| low.contains(k)) {
        return false;
    }
    const NET_LEVEL: [&str; 22] = [
        "dns",
        "tcp",
        "tls",
        "ssl",
        "http",
        "network",
        "socket",
        "timeout",
        "timed out",
        "refused",
        "reset",
        "unreachable",
        "no route",
        "arp",
        "dhcp",
        "offline",
        "connect",
        "handshake",
        "eof",
        "malformed",
        "empty host",
        "invalid port",
    ];
    NET_LEVEL.iter().any(|k| low.contains(k)) || low.contains("request failed")
}

/// Returns `true` when `url` points to a static GitHub Pages / Raw GitHub repository host.
pub(crate) fn is_static_url(url: &str) -> bool {
    let trimmed = url.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    let authority = rest.split('/').next().unwrap_or(rest);
    let host = authority.split(':').next().unwrap_or(authority);
    let low = host.to_ascii_lowercase();
    low.ends_with(".github.io")
        || low == "github.io"
        || low == "raw.githubusercontent.com"
        || low == "github.com"
}

impl StoreWindow {
    pub(crate) fn start_bg_job(&mut self, cmd: &str, kind: PendingJobKind) {
        if let Some((old_id, _)) = self.pending_job.take() {
            let _ = exec_shell(&format!("jobcancel {}", old_id));
        }
        let resp = exec_shell(&format!("bg --raw {}", cmd));
        for line in resp.lines() {
            if let Some(id_s) = line.trim().strip_prefix("JOB_ID=") {
                if let Ok(jid) = id_s.trim().parse::<u32>() {
                    self.pending_job = Some((jid, kind));
                    self.status = self
                        .loc
                        .tr("store.status.connecting", "Connecting to Artan Store server...");
                    return;
                }
            }
        }
        // Fallback if kernel doesn't support `bg --raw`: execute synchronously
        let raw = exec_shell(cmd);
        self.apply_job_result(kind, &raw);
    }

    pub(crate) fn poll_pending_job(&mut self, now_ms: u64) -> bool {
        let Some((jid, _)) = self.pending_job else {
            return false;
        };
        self.anim_ms = now_ms;
        let out = exec_shell(&format!("jobpoll {}", jid));
        let first = out.lines().next().unwrap_or("").trim();
        if first == "STATE=RUNNING" {
            return true;
        }
        let Some((_, kind)) = self.pending_job.take() else {
            return true;
        };
        if first == "STATE=DONE" {
            let payload = out
                .split_once('\n')
                .and_then(|(_, rest)| rest.split_once('\n'))
                .map(|(_, body)| body)
                .unwrap_or("");
            self.apply_job_result(kind, payload);
        }
        true
    }

    fn apply_job_result(&mut self, kind: PendingJobKind, raw: &str) {
        match kind {
            PendingJobKind::Catalog => self.apply_catalog_raw(raw),
            PendingJobKind::Developers => self.apply_developers_raw(raw),
            PendingJobKind::AppDetail(_) => {
                let _ = self.apply_app_detail_raw(raw);
            }
            PendingJobKind::DevPage(_) => {
                let _ = self.apply_developer_page_raw(raw);
            }
            PendingJobKind::DevMe => self.apply_dev_me_raw(raw),
            PendingJobKind::DevApps => self.apply_dev_apps_raw(raw),
            PendingJobKind::InstallApp(_) => self.apply_install_raw(raw),
            PendingJobKind::DevRegister => self.apply_dev_register_raw(raw),
            PendingJobKind::DevLogin => self.apply_dev_login_raw(raw),
            PendingJobKind::DevPublish => self.apply_dev_publish_raw(raw),
        }
    }

    pub(crate) fn set_offline(&mut self, offline: bool, reason: &str) {
        let changed = self.server_offline != offline;
        self.server_offline = offline;
        if offline {
            let clean = reason.trim();
            self.offline_reason = String::from(clean);
            self.last_error = if clean.is_empty() {
                self.loc
                    .tr("store.offline.title", "No Internet Connection")
            } else {
                String::from(clean)
            };
            self.status = self.loc.tr(
                "store.offline.status",
                "No internet connection — cannot reach Artan Store server",
            );
            self.search.focused = false;
        } else {
            self.offline_reason.clear();
            self.last_error.clear();
        }
        if changed {
            self.rebuild_layout();
        }
    }

    pub(crate) fn retry_connection(&mut self) {
        self.refresh_status();
        self.refresh_installed();
        match self.route.clone() {
            StoreRoute::Tab(TAB_DISCOVER) | StoreRoute::Tab(TAB_INSTALLED) => {
                self.refresh_catalog();
                self.refresh_installed();
            }
            StoreRoute::Tab(TAB_DEVELOPERS) => {
                self.refresh_developers();
            }
            StoreRoute::Tab(TAB_DEV_STUDIO) => {
                self.refresh_dev_studio();
                if !self.dev_session.logged_in {
                    self.refresh_catalog();
                }
            }
            StoreRoute::Tab(TAB_SETTINGS) => {
                self.refresh_catalog();
            }
            StoreRoute::AppDetail(app_id) => {
                let _ = self.load_app_detail(&app_id);
                self.refresh_installed();
            }
            StoreRoute::DeveloperPage(handle) => {
                let _ = self.load_developer_page(&handle);
            }
            _ => {
                self.refresh_catalog();
            }
        }
    }

    pub(crate) fn refresh_status(&mut self) {
        let raw = exec_shell("store status --raw");
        let mut sess = DevSessionState::default();
        let mut explicit_mode: Option<bool> = None;
        for line in raw.lines() {
            if let Some((k, v)) = line.trim().split_once('=') {
                let val = v.trim();
                match k.trim() {
                    "server_url" if !val.is_empty() => self.server_url = String::from(val),
                    "server_mode" => {
                        if val.eq_ignore_ascii_case("github") || val.eq_ignore_ascii_case("static") {
                            explicit_mode = Some(true);
                        } else if val.eq_ignore_ascii_case("server") {
                            explicit_mode = Some(false);
                        }
                    }
                    "dev_logged_in" => sess.logged_in = val.eq_ignore_ascii_case("true"),
                    "dev_handle" => sess.handle = String::from(val),
                    "dev_name" => sess.display_name = String::from(val),
                    "dev_email" => sess.email = String::from(val),
                    "dev_verified" => sess.verified = val.eq_ignore_ascii_case("true"),
                    _ => {}
                }
            }
        }
        self.server_is_static = explicit_mode.unwrap_or_else(|| is_static_url(&self.server_url));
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
        self.start_bg_job(&cmd, PendingJobKind::Catalog);
    }

    pub(crate) fn apply_catalog_raw(&mut self, raw: &str) {
        let first = raw.lines().next().unwrap_or("").trim();
        if let Some(detail) = extract_failure_detail(first, "store list failed:") {
            self.catalog.clear();
            self.set_offline(true, detail);
            return;
        }
        if first.to_ascii_lowercase().contains("failed:") {
            self.catalog.clear();
            self.set_offline(true, first);
            return;
        }
        self.set_offline(false, "");
        let mut items = Vec::new();
        for line in raw.lines() {
            if let Some(a) = parse_catalog_app_row(line, false) {
                items.push(a);
            }
        }
        self.catalog = items;
        self.refresh_installed();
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
        self.start_bg_job("store devs --raw", PendingJobKind::Developers);
    }

    pub(crate) fn apply_developers_raw(&mut self, raw: &str) {
        let first = raw.lines().next().unwrap_or("").trim();
        if let Some(detail) = extract_failure_detail(first, "store devs failed:") {
            self.developers.clear();
            self.set_offline(true, detail);
            return;
        }
        if first.to_ascii_lowercase().contains("failed:") {
            self.developers.clear();
            self.set_offline(true, first);
            return;
        }
        self.set_offline(false, "");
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
        let clean = app_id.trim();
        self.start_bg_job(
            &format!("store info --raw {}", clean),
            PendingJobKind::AppDetail(String::from(clean)),
        );
        true
    }

    pub(crate) fn apply_app_detail_raw(&mut self, raw: &str) -> bool {
        let first = raw.lines().next().unwrap_or("").trim();
        if let Some(detail) = extract_failure_detail(first, "store info failed:") {
            if is_connection_error(detail) {
                self.set_offline(true, detail);
            } else {
                self.last_error = String::from(first);
                self.status = String::from(first);
            }
            return false;
        }
        self.set_offline(false, "");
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
        self.refresh_installed();
        true
    }

    pub(crate) fn load_developer_page(&mut self, handle: &str) -> bool {
        let clean = handle.trim();
        self.start_bg_job(
            &format!("store dev-page --raw {}", clean),
            PendingJobKind::DevPage(String::from(clean)),
        );
        true
    }

    pub(crate) fn apply_developer_page_raw(&mut self, raw: &str) -> bool {
        let first = raw.lines().next().unwrap_or("").trim();
        if let Some(detail) = extract_failure_detail(first, "store dev-page failed:") {
            if is_connection_error(detail) {
                self.set_offline(true, detail);
            } else {
                self.last_error = String::from(first);
                self.status = String::from(first);
            }
            return false;
        }
        self.set_offline(false, "");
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
        if !self.dev_session.logged_in || self.server_is_static {
            self.dev_me = None;
            self.dev_my_apps.clear();
            return;
        }
        self.start_bg_job("store dev me --raw", PendingJobKind::DevMe);
    }

    pub(crate) fn apply_dev_me_raw(&mut self, raw_me: &str) {
        let first = raw_me.lines().next().unwrap_or("").trim();
        if let Some(detail) = extract_failure_detail(first, "store dev me failed:") {
            if is_connection_error(detail) {
                self.set_offline(true, detail);
            } else {
                self.last_error = String::from(first);
                self.status = String::from(first);
            }
            self.dev_me = None;
            self.dev_my_apps.clear();
            return;
        }
        self.set_offline(false, "");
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
        self.start_bg_job("store dev apps --raw", PendingJobKind::DevApps);
    }

    pub(crate) fn apply_dev_apps_raw(&mut self, raw_apps: &str) {
        let mut mine = Vec::new();
        for line in raw_apps.lines() {
            if let Some(a) = parse_catalog_app_row(line, true) {
                mine.push(a);
            }
        }
        self.dev_my_apps = mine;
    }

    pub(crate) fn apply_install_raw(&mut self, out: &str) {
        let first = out.lines().next().unwrap_or("").trim();
        let ntitle = self.loc.tr("store.title", "Store");
        if let Some(detail) = extract_failure_detail(first, "store install failed:") {
            if is_connection_error(detail) {
                self.set_offline(true, detail);
            } else {
                self.last_error = String::from(first);
                self.status = String::from(first);
            }
        } else {
            self.set_offline(false, "");
            self.status = if first.is_empty() {
                self.loc
                    .tr("store.status.installed", "Application installed successfully")
            } else {
                String::from(first)
            };
            let _ = notify(&ntitle, &self.status, 1);
            self.refresh_installed();
            if let StoreRoute::AppDetail(ref cur_id) = self.route.clone() {
                let _ = self.load_app_detail(cur_id);
            } else {
                self.refresh_catalog();
            }
        }
    }

    pub(crate) fn apply_dev_register_raw(&mut self, out: &str) {
        let first = out.lines().next().unwrap_or("").trim();
        if let Some(detail) = extract_failure_detail(first, "store dev register failed:") {
            if is_connection_error(detail) {
                self.set_offline(true, detail);
            } else {
                self.last_error = String::from(first);
                self.status = String::from(first);
            }
        } else if first.to_ascii_lowercase().contains("failed:") {
            self.last_error = String::from(first);
            self.status = String::from(first);
        } else {
            self.set_offline(false, "");
            self.refresh_dev_studio();
            self.status = String::from(first);
            let _ = notify(
                &self
                    .loc
                    .tr("store.studio.heading", "Artan Developer Studio"),
                &self.status,
                1,
            );
        }
    }

    pub(crate) fn apply_dev_login_raw(&mut self, out: &str) {
        let first = out.lines().next().unwrap_or("").trim();
        if let Some(detail) = extract_failure_detail(first, "store dev login failed:") {
            if is_connection_error(detail) {
                self.set_offline(true, detail);
            } else {
                self.last_error = String::from(first);
                self.status = String::from(first);
            }
        } else if first.to_ascii_lowercase().contains("failed:") {
            self.last_error = String::from(first);
            self.status = String::from(first);
        } else {
            self.set_offline(false, "");
            self.refresh_dev_studio();
            self.status = String::from(first);
        }
    }

    pub(crate) fn apply_dev_publish_raw(&mut self, out: &str) {
        let first = out.lines().next().unwrap_or("").trim();
        if let Some(detail) = extract_failure_detail(first, "store dev publish failed:") {
            if is_connection_error(detail) {
                self.set_offline(true, detail);
            } else {
                self.last_error = String::from(first);
                self.status = String::from(first);
            }
        } else if first.to_ascii_lowercase().contains("failed:") {
            self.last_error = String::from(first);
            self.status = String::from(first);
        } else {
            self.set_offline(false, "");
            self.refresh_dev_studio();
            self.status = String::from(first);
            let _ = notify(
                &self
                    .loc
                    .tr("store.studio.heading", "Artan Developer Studio"),
                &self.status,
                1,
            );
        }
    }

    pub(crate) fn find_local_app_path(&self, app_id: &str) -> Option<String> {
        self.installed
            .iter()
            .find(|a| a.app_id.eq_ignore_ascii_case(app_id))
            .map(|a| a.path.clone())
    }
}
