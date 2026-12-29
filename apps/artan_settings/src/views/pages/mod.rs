//! # Declarative Category Page Builders (`src/views/pages/`)

mod devices;
mod locale_input;
mod network;
mod personalize;
mod system;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use libartan::locale::locale_eq;
use libartan_ui::{ButtonVariant, Color, IconId, Rect, WidgetId};

use crate::app::SettingsWindow;
use crate::data::storage_scanner::{
    format_bytes_human, STOR_CAT_APPS, STOR_CAT_ARCHIVES, STOR_CAT_AUDIO, STOR_CAT_COUNT,
    STOR_CAT_DOCS, STOR_CAT_IMAGES, STOR_CAT_OTHER, STOR_CAT_SYSTEM, STOR_CAT_TEMP,
    STOR_CAT_VIDEOS,
};
use crate::id;
use crate::models::blocks::*;
use crate::models::settings_model::*;

impl SettingsWindow {
    pub(crate) fn page_content_rect(&self) -> Rect {
        self.tree.rawRectOf(id::CONTENT_AREA)
    }

    pub(crate) fn page_viewport_rect(&self) -> Rect {
        self.tree.rawRectOf(id::VIEWPORT)
    }

    fn display_contains(&self, needle: &str) -> bool {
        if self.display_info.contains(needle) {
            return true;
        }
        self.hw_tabs
            .get(2)
            .and_then(|lines| lines.first())
            .map_or(false, |l| l.contains(needle))
    }

    fn night_light_on(&self) -> bool {
        if self.get("night_light") == "true" {
            return true;
        }
        if self.get("night_light") == "false" {
            return false;
        }
        self.display_contains("NightLight=ON")
            || self.display_contains("Night Light: ON")
            || self.display_contains("Night Light: true")
    }

    fn bluetooth_on(&self) -> bool {
        let bt = self.get("bt");
        if bt == "true" || bt == "false" {
            return bt == "true";
        }
        self.bt_lines.first().map_or(false, |line| {
            line.contains("Guc=true")
                || line.contains("Powered=true")
                || line.contains("powered=true")
                || line.contains("Power=true")
        })
    }

    fn net_info_lines(&self) -> Vec<String> {
        if self.net_lines.is_empty() {
            fallback_lines(
                &self.loc,
                "settings.network.unavailable",
                "No network adapter telemetry available",
            )
        } else {
            compact_str(&self.net_lines, 8)
        }
    }

    fn structured_net_kv_lines(&self, conn_type: &str) -> Vec<String> {
        let mut ipv4 = String::from("-");
        let mut subnet = String::from("255.255.255.0");
        let mut gateway = String::from("-");
        let mut dns = {
            let d = self.get("net_dns");
            if d.is_empty() { String::from("-") } else { String::from(d) }
        };
        let mut mac = String::from("-");
        let mut adapter = String::from("-");
        let mut speed = String::from("-");

        for line in &self.net_lines {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("Adapter") {
                if let Some((_, v)) = rest.split_once(':') {
                    let clean = v.split(" (hw=").next().unwrap_or(v).trim();
                    if !clean.is_empty() {
                        adapter = String::from(clean);
                    }
                }
            } else if trimmed.starts_with("MAC") {
                for seg in trimmed.split('|') {
                    if let Some((k, v)) = seg.split_once(':') {
                        let kt = k.trim();
                        let vt = v.trim();
                        if kt == "MAC" && !vt.is_empty() {
                            mac = String::from(vt);
                        } else if kt == "Speed" && !vt.is_empty() {
                            speed = String::from(vt);
                        }
                    }
                }
            } else if trimmed.starts_with("IPv4") {
                for seg in trimmed.split('|') {
                    if let Some((k, v)) = seg.split_once(':') {
                        let kt = k.trim();
                        let vt = v.trim();
                        if kt == "IPv4" {
                            if let Some((ip_p, m_p)) = vt.split_once(" / ") {
                                ipv4 = String::from(ip_p.trim());
                                subnet = String::from(m_p.trim());
                            } else if !vt.is_empty() {
                                ipv4 = String::from(vt);
                            }
                        } else if kt == "GW" && !vt.is_empty() {
                            gateway = String::from(vt);
                        } else if kt == "DNS" && !vt.is_empty() {
                            let clean = vt.split(" (").next().unwrap_or(vt).trim();
                            if !clean.is_empty() {
                                dns = String::from(clean);
                            }
                        }
                    }
                }
            }
        }

        let ipv6_on = self.get("ipv6_enabled") != "false";
        let tls_strict = self.get("tls_strict_verify") != "false";
        vec![
            format!("{}: {}", self.loc.tr("settings.net.ipv4_lbl", "IPv4 Address"), ipv4),
            format!("{}: {}", self.loc.tr("settings.net.subnet_lbl", "Subnet Mask"), subnet),
            format!("{}: {}", self.loc.tr("settings.net.gateway_lbl", "Gateway"), gateway),
            format!("{}: {}", self.loc.tr("settings.net.dns_lbl", "DNS Servers"), dns),
            format!("{}: {}", self.loc.tr("settings.net.mac_lbl", "Physical MAC"), mac),
            format!("{}: {}", self.loc.tr("settings.net.adapter_lbl", "Hardware Adapter"), adapter),
            format!("{}: {}", self.loc.tr("settings.net.speed_lbl", "Link Speed"), speed),
            format!("{}: {}", self.loc.tr("settings.net.conn_type_lbl", "Connection Type"), conn_type),
            format!(
                "{}: {}",
                self.loc.tr("settings.net.ipv6_lbl", "IPv6 Status"),
                if ipv6_on {
                    self.loc.tr("settings.common.on", "On")
                } else {
                    self.loc.tr("settings.common.off", "Off")
                }
            ),
            format!(
                "{}: {}",
                self.loc.tr("settings.net.tls_lbl", "TLS Trust"),
                if tls_strict { "TLS 1.3 Strict X.509" } else { "Relaxed" }
            ),
        ]
    }

    fn bt_info_lines(&self) -> Vec<String> {
        if self.bt_lines.is_empty() {
            fallback_lines(
                &self.loc,
                "settings.bluetooth.unavailable",
                "No Bluetooth adapter telemetry available",
            )
        } else {
            compact_str(&self.bt_lines, 8)
        }
    }

    fn net_hw_lines(&self) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        if let Some(tab) = self.hw_tabs.get(1) {
            for line in tab {
                let low = line.to_ascii_lowercase();
                if low.contains("net")
                    || low.contains("eth")
                    || low.contains("e1000")
                    || low.contains("virtio")
                    || low.contains("rtl")
                    || low.contains("nic")
                    || low.contains("mac")
                    || low.contains("wi-fi")
                    || low.contains("wifi")
                {
                    hits.push(line.clone());
                }
            }
        }
        if hits.is_empty() {
            hits = self.net_info_lines();
        }
        compact_str(&hits, 10)
    }

    fn bt_hw_lines(&self) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        if let Some(tab) = self.hw_tabs.get(1) {
            for line in tab {
                let low = line.to_ascii_lowercase();
                if low.contains("bluetooth") || low.contains("hci") || low.contains("bt") {
                    hits.push(line.clone());
                }
            }
        }
        let prof = self.get("bt_profile");
        let prof_disp = if prof == "hfp" { "HFP (Hands-Free)" } else { "A2DP (High Quality)" };
        let auto_rec = self.get("bt_autoconnect") != "false";
        hits.push(format!(
            "{}: {} | {}: {}",
            self.loc.tr("settings.bluetooth.audio_profile", "Audio Profile"),
            prof_disp,
            self.loc.tr("settings.bluetooth.autoconnect", "Auto-Reconnect"),
            if auto_rec {
                self.loc.tr("settings.common.on", "On")
            } else {
                self.loc.tr("settings.common.off", "Off")
            }
        ));
        compact_str(&hits, 10)
    }

    fn push_net_diag_choice(&self, blocks: &mut Vec<Block>, x: i32, w: i32, y: &mut i32) {
        push_section(
            blocks,
            x,
            w,
            y,
            self.loc.tr("settings.network.diag", "Network Diagnostics & Tools"),
            Some(self.loc.tr(
                "settings.network.diag_desc",
                "Lease IPv4 DHCP, solicit IPv6 SLAAC, test ICMP/ICMPv6 reachability, or sync SNTP",
            )),
        );
        let run_lbl = self.loc.tr("settings.network.run_btn", "Run");
        push_button(
            blocks,
            x,
            w,
            y,
            ID_NET_DHCP,
            self.loc.tr("settings.network.dhcp", "Renew DHCP"),
            self.loc.tr(
                "settings.network.dhcp_desc",
                "Request a fresh IPv4 address, gateway and DNS lease via DHCP",
            ),
            IconId::Network,
            run_lbl.clone(),
            ButtonVariant::Primary,
            PageAction::Command(String::from("dhcp")),
        );
        push_button(
            blocks,
            x,
            w,
            y,
            ID_ETH_SLAAC_BTN,
            self.loc.tr("settings.network.slaac", "IPv6 SLAAC"),
            self.loc.tr(
                "settings.network.slaac_desc",
                "Solicit IPv6 Router Advertisement and autoconfigure global address",
            ),
            IconId::Globe,
            run_lbl.clone(),
            ButtonVariant::Standard,
            PageAction::Command(String::from("net slaac")),
        );
        push_button(
            blocks,
            x,
            w,
            y,
            ID_NET_PING,
            self.loc.tr("settings.network.ping", "Ping Gateway"),
            self.loc.tr(
                "settings.network.ping_desc",
                "Test IPv4 ICMP echo reachability to the default gateway (10.0.2.2)",
            ),
            IconId::Refresh,
            run_lbl.clone(),
            ButtonVariant::Standard,
            PageAction::Command(String::from("ping 10.0.2.2")),
        );
        push_button(
            blocks,
            x,
            w,
            y,
            ID_NET_PING6,
            self.loc.tr("settings.network.ping6", "Ping6 Router"),
            self.loc.tr(
                "settings.network.ping6_desc",
                "Test IPv6 ICMPv6 reachability to the local router",
            ),
            IconId::Globe,
            run_lbl,
            ButtonVariant::Standard,
            PageAction::Command(String::from("ping6")),
        );
        push_button(
            blocks,
            x,
            w,
            y,
            ID_NET_NTP,
            self.loc.tr("settings.network.ntp", "Sync NTP Clock"),
            self.loc.tr(
                "settings.network.ntp_desc",
                "Synchronize system clock over SNTP with network time servers",
            ),
            IconId::Clock,
            self.loc.tr("settings.network.sync_btn", "Sync"),
            ButtonVariant::Standard,
            PageAction::Command(String::from("ntp")),
        );
    }

    fn push_tls_certs_subpage(&self, blocks: &mut Vec<Block>, x: i32, w: i32, y: &mut i32) {
        let tls_strict = self.get("tls_strict_verify") != "false";
        let ca_count = {
            let c = self.get("root_ca_count");
            if c.is_empty() { "0" } else { c }
        };
        push_section(
            blocks,
            x,
            w,
            y,
            self.loc.tr("settings.tls.title", "TLS Certificates & Root CAs"),
            Some(self.loc.tr(
                "settings.tls.subtitle",
                "RFC 8446 TLS 1.3 X.509 chain verification (RSA-PSS, ECDSA P-256) and /System/Security/roots.ca",
            )),
        );
        push_toggle(
            blocks,
            x,
            w,
            y,
            ID_TLS_STRICT_TOG,
            self.loc.tr("settings.tls.strict", "Strict TLS 1.3 X.509 Verification"),
            self.loc.tr(
                "settings.tls.strict_desc",
                "Enforce Root CA chain trust, SAN hostname matching and UTC validity on all HTTPS connections",
            ),
            IconId::ShieldAdmin,
            tls_strict,
            PageAction::Command(String::from(if tls_strict {
                "net tls relaxed"
            } else {
                "net tls strict"
            })),
        );
        push_button(
            blocks,
            x,
            w,
            y,
            ID_TLS_SELF_TEST,
            self.loc.tr("settings.tls.selftest", "Crypto & X.509 Self-Test"),
            self.loc.tr(
                "settings.tls.selftest_desc",
                "Verify SHA-384, RSA-PSS, PKCS#1 v1.5, ECDSA P-256 and X.509 chain test vectors",
            ),
            IconId::CheckCircle,
            self.loc.tr("settings.tls.run_test", "Run Tests"),
            ButtonVariant::Primary,
            PageAction::Command(String::from("crypto test")),
        );
        push_button(
            blocks,
            x,
            w,
            y,
            ID_TLS_RELOAD_CA,
            self.loc.tr("settings.tls.reload", "Reload Root CA Trust Store"),
            format!(
                "{} ({} Root CAs)",
                self.loc.tr("settings.tls.reload_desc", "Re-read /System/Security/roots.ca and custom anchors"),
                ca_count
            ),
            IconId::Refresh,
            self.loc.tr("settings.action.refresh", "Reload"),
            ButtonVariant::Standard,
            PageAction::Command(String::from("crypto ca reload")),
        );
        let ca_lines = if self.ca_lines.is_empty() {
            vec![String::from("/System/Security/roots.ca (click Reload to inspect)")]
        } else {
            compact_str(&self.ca_lines, 18)
        };
        push_info_card(
            blocks,
            x,
            w,
            y,
            self.loc.tr("settings.tls.store_card", "Trusted Root CA Store (/System/Security/roots.ca)"),
            IconId::Lock,
            ca_lines,
        );
    }

    fn display_info_lines(&self) -> Vec<String> {
        let mut lines = vec![self.display_info.clone()];
        if let Some(first) = self.hw_tabs.get(2).and_then(|l| l.first()) {
            if first.trim() != self.display_info.trim() {
                lines.push(first.clone());
            }
        }
        compact_str(&lines, 3)
    }

    fn input_info_lines(&self) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        if let Some(tab) = self.hw_tabs.get(2) {
            for line in tab {
                if line.contains("Input:")
                    || line.contains("USB-HID")
                    || line.contains("HID")
                    || line.contains("Mouse")
                    || line.contains("Touchpad")
                {
                    hits.push(line.clone());
                }
            }
        }
        if hits.is_empty() {
            if let Some(tab) = self.hw_tabs.get(2) {
                hits.extend(tab.iter().take(4).cloned());
            }
        }
        if hits.is_empty() {
            fallback_lines(
                &self.loc,
                "settings.mouse.unavailable",
                "No HID input telemetry available",
            )
        } else {
            compact_str(&hits, 10)
        }
    }

    fn power_info_lines(&self) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        if let Some(tab) = self.hw_tabs.get(0) {
            for line in tab {
                if line.starts_with("Battery:") || line.starts_with("CPU Brand:") {
                    hits.push(line.clone());
                }
            }
        }
        if hits.is_empty() {
            if let Some(tab) = self.hw_tabs.get(0) {
                hits.extend(tab.iter().take(4).cloned());
            }
        }
        if hits.is_empty() {
            fallback_lines(
                &self.loc,
                "settings.power.unavailable",
                "No battery or power telemetry available",
            )
        } else {
            compact_str(&hits, 8)
        }
    }

    fn storage_info_lines(&self) -> Vec<String> {
        let mut hits: Vec<String> = Vec::new();
        if let Some(tab) = self.hw_tabs.get(3) {
            for line in tab {
                if line.starts_with('[') || line.contains("HID") || line.contains("Storage") {
                    hits.push(line.clone());
                }
            }
        }
        if hits.is_empty() {
            if let Some(tab) = self.hw_tabs.get(3) {
                hits.extend(tab.iter().take(12).cloned());
            }
        }
        if hits.is_empty() {
            fallback_lines(
                &self.loc,
                "settings.storage.unavailable",
                "No storage devices reported",
            )
        } else {
            compact_str(&hits, 16)
        }
    }

    pub(crate) fn build_page_blocks(&self, page: usize, viewport: Rect, offset: i32) -> (Vec<Block>, i32) {
        let x = viewport.x;
        let w = (viewport.w - 12).max(120);
        let mut blocks: Vec<Block> = Vec::new();
        let mut y = viewport.y - offset;

        match page {
            PAGE_WIFI | PAGE_ETHERNET | PAGE_VPN | PAGE_HOTSPOT | PAGE_BLUETOOTH
            | PAGE_LOCATION => {
                self.build_network_page(page, &mut blocks, x, w, &mut y);
            }
            PAGE_DISPLAY | PAGE_SOUND | PAGE_MOUSE | PAGE_POWER | PAGE_STORAGE => {
                self.build_devices_page(page, &mut blocks, x, w, &mut y);
            }
            PAGE_APPEARANCE | PAGE_DESKTOP | PAGE_QUICK => {
                self.build_personalize_page(page, &mut blocks, x, w, &mut y);
            }
            PAGE_LANGUAGE | PAGE_KEYBOARD | PAGE_FONTS => {
                self.build_locale_input_page(page, &mut blocks, x, w, &mut y);
            }
            PAGE_NOTIFICATIONS | PAGE_PERMISSIONS | PAGE_USERS | PAGE_ADMIN | PAGE_UPDATE
            | PAGE_BACKUP | PAGE_RECOVERY | PAGE_ABOUT | PAGE_APPS => {
                self.build_system_page(page, &mut blocks, x, w, &mut y);
            }
            _ => {}
        }

        let query = self.query_lower();
        if !query.is_empty() {
            blocks.retain(|b| block_matches(b, &query));
            if blocks.is_empty() {
                blocks.push(Block::Note {
                    rect: Rect::new(x, viewport.y, w, 40),
                    text: self.loc.tr(
                        "settings.home.no_results",
                        "No settings match your search",
                    ),
                });
            }
        }

        let mut max_bottom = viewport.y;
        for b in &blocks {
            let r = block_rect(b);
            if b_is_in_layout(&r) {
                max_bottom = max_bottom.max(r.bottom());
            }
        }
        let total_h = (max_bottom - viewport.y + offset + 12).max(1);
        (blocks, total_h)
    }

}

