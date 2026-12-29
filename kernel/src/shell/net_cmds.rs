//! # Networking, Wireless, Location & Crypto Shell Commands (`kernel/src/shell/net_cmds.rs`)

use alloc::format;
use alloc::string::String;
use core::fmt::Write;

use crate::framebuffer::RgbColor;
use crate::fs;

use super::{locate_elf_binary, resolve_path, ShellSink, SinkWriter};

pub(super) fn try_exec(
    cmd: &str,
    rest: &str,
    sink: &mut dyn ShellSink,
    blocking_fg: bool,
) -> Option<Option<u64>> {
    let _ = blocking_fg;
    let text_primary = RgbColor::new(230, 237, 243);
    let ok_green = RgbColor::new(63, 185, 80);
    let dir_cyan = RgbColor::new(88, 166, 255);
    let warn_amber = RgbColor::new(210, 153, 34);
    let _ = (text_primary, ok_green, dir_cyan, warn_amber);

    match cmd {
        "wifi" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wi-Fi: {} (SSID: {}) | Usage: wifi <on|off|toggle|connect <ssid>>",
                        if s.wifi_enabled { "On" } else { "Off" },
                        s.wifi_ssid
                    );
                }
                Some("on") | Some("enable") => {
                    crate::drivers::net::set_wifi_enabled(true);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Wi-Fi adapter enabled.");
                }
                Some("off") | Some("disable") => {
                    crate::drivers::net::set_wifi_enabled(false);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Wi-Fi adapter disabled.");
                }
                Some("toggle") => {
                    let next = !crate::drivers::net::snapshot().wifi_enabled;
                    crate::drivers::net::set_wifi_enabled(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wi-Fi adapter: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("connect") => {
                    let ssid = rest.trim().strip_prefix("connect").unwrap_or("").trim();
                    let ssid = if ssid.is_empty() { "Artan-5G" } else { ssid };
                    crate::drivers::net::connect_wifi_profile(ssid);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Connected to Wi-Fi network '{}'.", ssid);
                }
                Some("autoconnect") => {
                    let cur = crate::drivers::net::snapshot().wifi_autoconnect;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_wifi_autoconnect(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wi-Fi auto-connect: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("randmac") => {
                    let cur = crate::drivers::net::snapshot().wifi_rand_mac;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_wifi_rand_mac(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Wi-Fi randomized MAC: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("band") => {
                    let band = it.next().unwrap_or("auto");
                    crate::drivers::net::set_wifi_band(band);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Wi-Fi preferred band: {}", s.wifi_band);
                }
                Some("airplane") => {
                    let cur = crate::drivers::net::airplane_mode();
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_airplane_mode(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Airplane mode: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("hotspot") => {
                    let cur = crate::drivers::net::hotspot_enabled();
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_hotspot_enabled(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Mobile hotspot: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("saved") => {
                    let profiles = crate::drivers::net::saved_wifi_profiles();
                    for p in profiles {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "WIFI|{}|{}|{}|{}|{}",
                            p.ssid,
                            p.security,
                            p.band,
                            p.signal_pct,
                            if p.autoconnect { 1 } else { 0 }
                        );
                    }
                }
                Some("disconnect") => {
                    crate::drivers::net::disconnect_wifi();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Disconnected from Wi-Fi network.");
                }
                Some("forget") => {
                    let ssid = rest.trim().strip_prefix("forget").unwrap_or("").trim();
                    if ssid.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: wifi forget <ssid>");
                    } else if crate::drivers::net::forget_wifi_profile(ssid) {
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Forgot Wi-Fi network '{}'.", ssid);
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Saved Wi-Fi network '{}' not found.", ssid);
                    }
                }
                Some("profile_auto") => {
                    let after = rest.trim().strip_prefix("profile_auto").unwrap_or("").trim();
                    let mut sp = after.splitn(2, char::is_whitespace);
                    let flag_s = sp.next().unwrap_or("");
                    let ssid = sp.next().unwrap_or("").trim();
                    if let (Some(on), false) = (crate::constants::parse_bool_flag(flag_s), ssid.is_empty()) {
                        if crate::drivers::net::set_wifi_profile_autoconnect(ssid, on) {
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Auto-connect for '{}': {}",
                                ssid,
                                if on { "On" } else { "Off" }
                            );
                        } else {
                            sink.set_color(warn_amber);
                            let _ = writeln!(SinkWriter(sink), "Saved Wi-Fi network '{}' not found.", ssid);
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: wifi profile_auto <on|off> <ssid>");
                    }
                }
                Some("add") => {
                    let ssid = rest.trim().strip_prefix("add").unwrap_or("").trim();
                    if ssid.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: wifi add <ssid>");
                    } else {
                        let _ = crate::drivers::net::add_wifi_profile(ssid, "WPA3-SAE", "5 GHz");
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Saved and connected to Wi-Fi '{}'.", ssid);
                    }
                }
                Some(other) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown wifi option '{}'. Usage: wifi <on|off|toggle|connect <ssid>|disconnect|saved|add <ssid>|forget <ssid>|profile_auto <on|off> <ssid>|autoconnect|randmac|band|airplane|hotspot>",
                        other
                    );
                }
            }
        }
        "hotspot" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    let on = crate::drivers::net::hotspot_enabled();
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Hotspot: {} | SSID: {} | Security: {} | Band: {} | Gateway: 192.168.137.1/24 | Source: {} | Max Clients: {}",
                        if on { "On" } else { "Off" },
                        s.hotspot_ssid,
                        s.hotspot_security,
                        s.hotspot_band,
                        s.hotspot_share_from,
                        s.hotspot_max_clients
                    );
                }
                Some("on") | Some("enable") => {
                    crate::drivers::net::set_hotspot_enabled(true);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Mobile hotspot enabled.");
                }
                Some("off") | Some("disable") => {
                    crate::drivers::net::set_hotspot_enabled(false);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Mobile hotspot disabled.");
                }
                Some("toggle") => {
                    let next = !crate::drivers::net::hotspot_enabled();
                    crate::drivers::net::set_hotspot_enabled(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Mobile hotspot: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("ssid") => {
                    let name = rest.trim().strip_prefix("ssid").unwrap_or("").trim();
                    if name.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: hotspot ssid <name>");
                    } else {
                        crate::drivers::net::set_hotspot_ssid(name);
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "Hotspot SSID set to '{}'.", name);
                    }
                }
                Some("password") | Some("pass") => {
                    let after = rest
                        .trim()
                        .strip_prefix("password")
                        .or_else(|| rest.trim().strip_prefix("pass"))
                        .unwrap_or("")
                        .trim();
                    crate::drivers::net::set_hotspot_password(after);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Hotspot password updated.");
                }
                Some("band") => {
                    let b = it.next().unwrap_or("5ghz");
                    crate::drivers::net::set_hotspot_band(b);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Hotspot frequency band: {}", s.hotspot_band);
                }
                Some("security") | Some("sec") => {
                    let sec = it.next().unwrap_or("wpa3");
                    crate::drivers::net::set_hotspot_security(sec);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Hotspot security: {}", s.hotspot_security);
                }
                Some("share") | Some("source") => {
                    let src = it.next().unwrap_or("ethernet");
                    crate::drivers::net::set_hotspot_share_from(src);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Hotspot internet source: {}", s.hotspot_share_from);
                }
                Some("maxclients") | Some("max") => {
                    let n = it.next().and_then(|v| v.parse::<u8>().ok()).unwrap_or(8);
                    crate::drivers::net::set_hotspot_max_clients(n);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "Hotspot max clients: {}", s.hotspot_max_clients);
                }
                Some(other) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown hotspot option '{}'. Usage: hotspot <on|off|toggle|ssid <name>|password <pass>|band <2.4ghz|5ghz>|security <wpa3|wpa2|open>|share <ethernet|wifi>|maxclients <1-16>>",
                        other
                    );
                }
            }
        }
        "vpn" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                None => {
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN: {} | Profile: {} | Protocol: {} | KillSwitch={} | AutoConnect={} | DNSProtect={}",
                        if s.vpn_enabled { "Connected" } else { "Disconnected" },
                        s.vpn_profile,
                        s.vpn_protocol,
                        s.vpn_killswitch,
                        s.vpn_autoconnect,
                        s.vpn_dns_protect
                    );
                }
                Some("on") | Some("enable") => {
                    crate::drivers::net::set_vpn_enabled(true);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN connected ({}, {}).",
                        s.vpn_profile,
                        s.vpn_protocol
                    );
                }
                Some("off") | Some("disable") => {
                    crate::drivers::net::set_vpn_enabled(false);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "VPN disconnected.");
                }
                Some("toggle") => {
                    let next = !crate::drivers::net::snapshot().vpn_enabled;
                    crate::drivers::net::set_vpn_enabled(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN: {}",
                        if next { "Connected" } else { "Disconnected" }
                    );
                }
                Some("profile") => {
                    let name = rest.trim().strip_prefix("profile").unwrap_or("").trim();
                    let name = if name.is_empty() {
                        "Artan WireGuard"
                    } else {
                        name
                    };
                    crate::drivers::net::set_vpn_profile(name);
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "VPN profile active: {}", name);
                }
                Some("protocol") | Some("proto") => {
                    let p = it.next().unwrap_or("wireguard");
                    crate::drivers::net::set_vpn_protocol(p);
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "VPN protocol: {}", s.vpn_protocol);
                }
                Some("killswitch") => {
                    let cur = crate::drivers::net::snapshot().vpn_killswitch;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_vpn_killswitch(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN kill switch: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("autoconnect") => {
                    let cur = crate::drivers::net::snapshot().vpn_autoconnect;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_vpn_autoconnect(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN auto-connect: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("dnsprotect") => {
                    let cur = crate::drivers::net::snapshot().vpn_dns_protect;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_vpn_dns_protect(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "VPN DNS leak protection: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some(other) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Unknown vpn option '{}'. Usage: vpn <on|off|toggle|profile <name>|protocol <wireguard|ikev2|openvpn>|killswitch|autoconnect|dnsprotect>",
                        other
                    );
                }
            }
        }
        "location" | "gps" | "konum" => {
            use crate::drivers::location::{self, LocationMode};
            let trimmed = rest.trim();
            if trimmed.is_empty() {
                let s = location::snapshot();
                sink.set_color(ok_green);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Location: {} | mode={} | fix={} | lat={} | lon={} | alt={} | acc=+-{}m | sats={}",
                    if s.enabled { "ON" } else { "OFF" },
                    s.mode.slug(),
                    s.has_fix,
                    location::format_coord(s.lat_e6, 'N', 'S'),
                    location::format_coord(s.lon_e6, 'E', 'W'),
                    location::format_altitude(s.alt_dm),
                    s.accuracy_m,
                    s.satellites
                );
            } else if trimmed.eq_ignore_ascii_case("policy_raw") {
                for id in location::blocked_apps_snapshot() {
                    let _ = writeln!(SinkWriter(sink), "BLOCKED|{}", id);
                }
            } else if trimmed.eq_ignore_ascii_case("on") || trimmed.eq_ignore_ascii_case("enable") {
                location::set_enabled(true);
                let val = crate::i18n::tr("common.on", "On");
                let msg = crate::i18n::tr_fmt(
                    "settings.location.status_enabled",
                    "Location services: {val}",
                    &[("val", &val)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else if trimmed.eq_ignore_ascii_case("off") || trimmed.eq_ignore_ascii_case("disable") {
                location::set_enabled(false);
                let val = crate::i18n::tr("common.off", "Off");
                let msg = crate::i18n::tr_fmt(
                    "settings.location.status_enabled",
                    "Location services: {val}",
                    &[("val", &val)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else if trimmed.eq_ignore_ascii_case("toggle") {
                let next = !location::is_enabled();
                location::set_enabled(next);
                let val = if next {
                    crate::i18n::tr("common.on", "On")
                } else {
                    crate::i18n::tr("common.off", "Off")
                };
                let msg = crate::i18n::tr_fmt(
                    "settings.location.status_enabled",
                    "Location services: {val}",
                    &[("val", &val)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else if trimmed.eq_ignore_ascii_case("refresh") {
                let s = location::refresh_fix();
                let coords = format!(
                    "{}, {}",
                    location::format_coord(s.lat_e6, 'N', 'S'),
                    location::format_coord(s.lon_e6, 'E', 'W')
                );
                let msg = crate::i18n::tr_fmt(
                    "settings.location.status_refreshed",
                    "GPS fix updated: {val}",
                    &[("val", &coords)],
                );
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "{}", msg);
            } else if let Some(arg) = trimmed.strip_prefix("mode ").map(str::trim) {
                if let Some(m) = LocationMode::from_str(arg) {
                    location::set_mode(m);
                    let m_lbl = match m {
                        LocationMode::HighAccuracy => {
                            crate::i18n::tr("settings.location.mode_high", "High Accuracy")
                        }
                        LocationMode::BatterySaving => {
                            crate::i18n::tr("settings.location.mode_battery", "Battery Saving")
                        }
                        LocationMode::DeviceOnly => {
                            crate::i18n::tr("settings.location.mode_gps", "Device GPS Only")
                        }
                    };
                    let msg = crate::i18n::tr_fmt(
                        "settings.location.status_mode",
                        "Location accuracy: {val}",
                        &[("val", &m_lbl)],
                    );
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "Usage: location mode <high|battery|gps>");
                }
            } else if let Some(arg) = trimmed.strip_prefix("preset ").map(str::trim) {
                if location::apply_preset(arg) {
                    let s = location::snapshot();
                    let coords = format!(
                        "{}, {}",
                        location::format_coord(s.lat_e6, 'N', 'S'),
                        location::format_coord(s.lon_e6, 'E', 'W')
                    );
                    let msg = crate::i18n::tr_fmt(
                        "settings.location.status_refreshed",
                        "GPS fix updated: {val}",
                        &[("val", &coords)],
                    );
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                } else {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: location preset <istanbul|ankara|izmir|london|newyork|tokyo>"
                    );
                }
            } else if let Some(nmea) = trimmed.strip_prefix("nmea ").map(str::trim) {
                match location::ingest_nmea(nmea) {
                    Ok(fix) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "NMEA parsed: {}, {} (sats={}, alt={})",
                            location::format_coord(fix.lat_e6, 'N', 'S'),
                            location::format_coord(fix.lon_e6, 'E', 'W'),
                            fix.satellites,
                            location::format_altitude(fix.alt_dm)
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "NMEA error: {}", e);
                    }
                }
            } else if let Some(app_id) = trimmed.strip_prefix("allow ").map(str::trim) {
                let _ = location::set_app_allowed(app_id, true);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Location allowed for {}", app_id);
            } else if let Some(app_id) = trimmed.strip_prefix("block ").map(str::trim) {
                let _ = location::set_app_allowed(app_id, false);
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "Location blocked for {}", app_id);
            } else if trimmed.eq_ignore_ascii_case("reset") {
                location::reset_app_policies();
                sink.set_color(ok_green);
                let _ = writeln!(SinkWriter(sink), "All application location permissions reset.");
            } else {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: location <on|off|toggle|refresh|mode <high|battery|gps>|preset <city>|nmea <$GP...>|allow <id>|block <id>|reset>"
                );
            }
        }
        "net" | "ifconfig" => {
            let mut it = rest.split_whitespace();
            match it.next() {
                Some("dns") => {
                    if let Some(ip) = it.next().and_then(crate::drivers::net::parse_ipv4) {
                        crate::drivers::net::set_dns_server(ip);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "DNS server updated to {}.",
                            crate::drivers::net::fmt_ip(ip)
                        );
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: net dns <a.b.c.d>");
                    }
                }
                Some("metered") => {
                    let cur = crate::drivers::net::snapshot().eth_metered;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_eth_metered(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Ethernet metered connection: {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("autodhcp") => {
                    let cur = crate::drivers::net::snapshot().eth_auto_dhcp;
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_eth_auto_dhcp(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Ethernet automatic IPv4 (DHCP): {}",
                        if next { "On" } else { "Off" }
                    );
                }
                Some("ipv6") => {
                    let cur = crate::drivers::net::ipv6::is_enabled();
                    let next = it
                        .next()
                        .and_then(crate::constants::parse_bool_flag)
                        .unwrap_or(!cur);
                    crate::drivers::net::set_ipv6_enabled(next);
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "IPv6 stack: {}",
                        if next { "Enabled" } else { "Disabled" }
                    );
                }
                Some("slaac") => {
                    if let Some(on) = it.next().and_then(crate::constants::parse_bool_flag) {
                        crate::drivers::net::set_ipv6_slaac(on);
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "IPv6 SLAAC autoconfiguration: {}",
                            if on { "Enabled" } else { "Disabled" }
                        );
                    } else {
                        match crate::drivers::net::ipv6::run_slaac() {
                            Ok(msg) => {
                                sink.set_color(ok_green);
                                let _ = writeln!(SinkWriter(sink), "{}", msg);
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "IPv6 SLAAC error: {}", e);
                            }
                        }
                    }
                }
                Some("ndp") => {
                    crate::drivers::net::poll_rx_all();
                    let entries = crate::drivers::net::ipv6::ndp_table();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "IPv6 NDP Neighbor Table ({} entries):",
                        entries.len()
                    );
                    sink.set_color(text_primary);
                    if entries.is_empty() {
                        let _ = writeln!(SinkWriter(sink), "  (no IPv6 neighbors cached yet — run 'net slaac' or 'ping6')");
                    } else {
                        for (ip6, mac) in entries {
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  {:<32} -> {}",
                                crate::drivers::net::ipv6::fmt_ipv6(ip6),
                                crate::drivers::net::fmt_mac(mac)
                            );
                        }
                    }
                }
                Some("tls") => {
                    let mode = it.next().unwrap_or("");
                    let cur = crate::drivers::net::tls_strict_verify();
                    let next = match mode {
                        "strict" | "on" | "true" | "1" => true,
                        "relaxed" | "off" | "false" | "0" => false,
                        _ => !cur,
                    };
                    crate::drivers::net::set_tls_strict_verify(next);
                    sink.set_color(if next { ok_green } else { warn_amber });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "TLS 1.3 X.509 Root CA verification: {} ({} Root CAs loaded)",
                        if next { "STRICT" } else { "RELAXED (diagnostics only)" },
                        crate::crypto::x509::root_ca_count()
                    );
                }
                Some("certs") => {
                    let cas = crate::crypto::x509::list_root_cas();
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Trusted Root CAs ({}, /System/Security/roots.ca):",
                        cas.len()
                    );
                    sink.set_color(text_primary);
                    for ca in cas {
                        let _ = writeln!(
                            SinkWriter(sink),
                            "  [{}] {} (valid until {})",
                            ca.key_kind,
                            ca.subject,
                            ca.not_after_year
                        );
                    }
                }
                _ => {
                    crate::drivers::net::poll_rx_all();
                    let s = crate::drivers::net::snapshot();
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Adapter  : {} (hw={}, link={})",
                        s.adapter_name,
                        s.hardware_present,
                        s.link_up
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "MAC      : {} | Speed: {} Mbps | TCP Sockets: {}",
                        crate::drivers::net::fmt_mac(s.mac),
                        s.speed_mbps,
                        s.active_tcp_sockets
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "IPv4     : {} / {} | GW: {} | DNS: {} (DHCP={})",
                        crate::drivers::net::fmt_ip(s.ip),
                        crate::drivers::net::fmt_ip(s.netmask),
                        crate::drivers::net::fmt_ip(s.gateway),
                        crate::drivers::net::fmt_ip(s.dns),
                        s.dhcp_leased
                    );
                    let g6 = s
                        .ipv6
                        .global_ip
                        .map(|ip| format!("{}/{}", crate::drivers::net::ipv6::fmt_ipv6(ip), s.ipv6.prefix_len))
                        .unwrap_or_else(|| String::from("(unassigned)"));
                    let gw6 = s
                        .ipv6
                        .gateway
                        .map(crate::drivers::net::ipv6::fmt_ipv6)
                        .unwrap_or_else(|| String::from("-"));
                    let d6 = s
                        .ipv6
                        .dns
                        .map(crate::drivers::net::ipv6::fmt_ipv6)
                        .unwrap_or_else(|| String::from("-"));
                    let _ = writeln!(
                        SinkWriter(sink),
                        "IPv6     : {} | Link: {} | Global: {}",
                        if s.ipv6.enabled { "On" } else { "Off" },
                        crate::drivers::net::ipv6::fmt_ipv6(s.ipv6.link_local),
                        g6
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "IPv6 Net : GW: {} | DNS: {} | MTU: {} | NDP: {} | TX6={} RX6={}",
                        gw6,
                        d6,
                        s.ipv6.mtu,
                        s.ipv6.ndp_count,
                        s.ipv6.tx_packets,
                        s.ipv6.rx_packets
                    );
                    let _ = writeln!(
                        SinkWriter(sink),
                        "TLS Trust: {} ({} Root CAs) | Wi-Fi: {} ({}) | TX={} ({} B) RX={} ({} B)",
                        if s.tls_strict_verify { "Strict X.509" } else { "Relaxed" },
                        s.root_ca_count,
                        if s.wifi_enabled { "On" } else { "Off" },
                        s.wifi_ssid,
                        s.tx_packets,
                        s.tx_bytes,
                        s.rx_packets,
                        s.rx_bytes
                    );
                }
            }
        }
        "dhcp" => {
            match crate::drivers::net::run_dhcp() {
                Ok(msg) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(SinkWriter(sink), "{}", msg);
                }
                Err(e) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "DHCP error: {}", e);
                }
            }
        }
        "ping" => {
            let target = if rest.is_empty() { "10.0.2.2" } else { rest.trim() };
            let resolved = match crate::drivers::net::parse_ipv4(target) {
                Some(ip) => Ok(ip),
                None => crate::drivers::net::dns::resolve(target).map(|(ip, _, _)| ip),
            };
            match resolved {
                Ok(ip) => match crate::drivers::net::ping(ip) {
                    Ok(ms) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "ICMP reply from {} ({}): time={} ms",
                            target,
                            crate::drivers::net::fmt_ip(ip),
                            ms
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Ping failed ({}): {}", target, e);
                    }
                },
                Err(e) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "ping '{}': {}", target, e);
                }
            }
        }
        "ping6" => {
            let target = if rest.trim().is_empty() {
                crate::drivers::net::ipv6::snapshot()
                    .gateway
                    .map(crate::drivers::net::ipv6::fmt_ipv6)
                    .unwrap_or_else(|| String::from("fec0::2"))
            } else {
                String::from(rest.trim())
            };
            let resolved = match crate::drivers::net::ipv6::parse_ipv6(&target) {
                Some(ip6) => Ok(ip6),
                None => crate::drivers::net::dns::resolve_aaaa(&target).map(|(ip6, _, _)| ip6),
            };
            match resolved {
                Ok(ip6) => match crate::drivers::net::ipv6::ping6(ip6) {
                    Ok(ms) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "ICMPv6 reply from {} ({}): time={} ms",
                            target,
                            crate::drivers::net::ipv6::fmt_ipv6(ip6),
                            ms
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "ping6 failed ({}): {}", target, e);
                    }
                },
                Err(e) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "ping6 '{}': {}", target, e);
                }
            }
        }
        "dns" | "nslookup" | "dns6" => {
            let raw_arg = rest.trim();
            let (want_v6, host) = if cmd == "dns6" {
                (true, raw_arg)
            } else if let Some(h) = raw_arg.strip_prefix("-6").map(|s| s.trim()) {
                (true, h)
            } else {
                (false, raw_arg)
            };
            if host.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: dns [-6] <hostname> (e.g. dns example.com | dns -6 example.com)"
                );
            } else if want_v6 {
                match crate::drivers::net::dns::resolve_aaaa(host) {
                    Ok((ip6, cached, rtt)) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "DNS AAAA {} -> {} ({}, {} ms)",
                            host,
                            crate::drivers::net::ipv6::fmt_ipv6(ip6),
                            if cached { "cached" } else { "live" },
                            rtt
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "DNS AAAA error for '{}': {}", host, e);
                    }
                }
            } else {
                match crate::drivers::net::dns::resolve(host) {
                    Ok((ip, cached, rtt)) => {
                        sink.set_color(ok_green);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "DNS {} -> {} ({}, {} ms)",
                            host,
                            crate::drivers::net::fmt_ip(ip),
                            if cached { "cached" } else { "live" },
                            rtt
                        );
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "DNS error for '{}': {}", host, e);
                    }
                }
            }
        }
        "ntp" => {
            let srv = rest.trim();
            let srv_opt = if srv.is_empty() { None } else { Some(srv) };
            match crate::drivers::net::ntp::sync_clock(srv_opt) {
                Ok(res) => {
                    sink.set_color(ok_green);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "NTP synced via {} -> {:04}-{:02}-{:02} {:02}:{:02}:{:02} (delta={:+}s)",
                        crate::drivers::net::fmt_ip(res.server_ip),
                        res.local_time.year,
                        res.local_time.month,
                        res.local_time.day,
                        res.local_time.hour,
                        res.local_time.minute,
                        res.local_time.second,
                        res.delta_secs
                    );
                }
                Err(e) => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(SinkWriter(sink), "NTP sync failed: {}", e);
                }
            }
        }
        "curl" | "http" | "https" => {
            let url = rest.trim();
            if url.is_empty() {
                sink.set_color(warn_amber);
                let _ = writeln!(
                    SinkWriter(sink),
                    "Usage: curl <http://...|https://...> (e.g. curl https://example.com)"
                );
            } else {
                match crate::drivers::net::http::get(url) {
                    Ok(resp) => {
                        sink.set_color(ok_green);
                        let tls_lbl = resp.tls_cipher.unwrap_or("Plain HTTP/1.1");
                        let _ = writeln!(
                            SinkWriter(sink),
                            "HTTP {} | {} | IP={} | {} B",
                            resp.status,
                            tls_lbl,
                            crate::drivers::net::fmt_ip(resp.resolved_ip),
                            resp.body.len()
                        );
                        if !resp.peer_cert_cn.is_empty() || resp.tls_cipher.is_some() {
                            sink.set_color(if resp.cert_verified { ok_green } else { dir_cyan });
                            let _ = writeln!(
                                SinkWriter(sink),
                                "TLS Cert : CN='{}' | Verified={} | Root CA='{}'",
                                if resp.peer_cert_cn.is_empty() { "-" } else { &resp.peer_cert_cn },
                                if resp.cert_verified { "YES" } else { "NO" },
                                if resp.verified_root_ca.is_empty() { "-" } else { &resp.verified_root_ca }
                            );
                        }
                        if !resp.content_type.is_empty() {
                            sink.set_color(text_primary);
                            let _ = writeln!(SinkWriter(sink), "Content-Type: {}", resp.content_type);
                        }
                        sink.set_color(text_primary);
                        let preview_len = resp.body.len().min(600);
                        match core::str::from_utf8(&resp.body[..preview_len]) {
                            Ok(txt) => {
                                for ln in txt.lines().take(12) {
                                    let _ = writeln!(SinkWriter(sink), "  {}", ln.trim_end());
                                }
                                if resp.body.len() > preview_len {
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "  ... ({} total bytes)",
                                        resp.body.len()
                                    );
                                }
                            }
                            Err(_) => {
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  [Binary body: {} bytes]",
                                    resp.body.len()
                                );
                            }
                        }
                    }
                    Err(e) => {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "curl failed: {}", e);
                    }
                }
            }
        }
        "crypto" => {
            let mut parts = rest.split_whitespace();
            let sub = parts.next().unwrap_or("test");
            match sub {
                "test" => {
                    let rep = crate::crypto::run_self_tests();
                    sink.set_color(if rep.all_ok() { ok_green } else { warn_amber });
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Artan OS Crypto Self-Tests (RFC/NIST): {}",
                        if rep.all_ok() { "ALL PASS" } else { "FAILED" }
                    );
                    sink.set_color(text_primary);
                    let _ = writeln!(SinkWriter(sink), "  SHA-256 / SHA-384 / 512  : {}", rep.sha_hkdf);
                    let _ = writeln!(SinkWriter(sink), "  ChaCha20-Poly1305 AEAD   : {}", rep.chacha20_poly1305);
                    let _ = writeln!(SinkWriter(sink), "  AES-128-GCM AEAD         : {}", rep.aes128_gcm);
                    let _ = writeln!(SinkWriter(sink), "  X25519 ECDHE             : {}", rep.x25519);
                    let _ = writeln!(SinkWriter(sink), "  Ed25519 Sign & Verify    : {}", rep.ed25519);
                    let _ = writeln!(SinkWriter(sink), "  RSA-PSS & PKCS#1 v1.5    : {}", rep.rsa_pss);
                    let _ = writeln!(SinkWriter(sink), "  ECDSA P-256 (secp256r1)  : {}", rep.ecdsa_p256);
                    let _ = writeln!(SinkWriter(sink), "  X.509 Chain / SAN / Time : {}", rep.x509);
                }
                "ca" => {
                    let ca_sub = parts.next().unwrap_or("list");
                    match ca_sub {
                        "reload" => {
                            let n = crate::crypto::x509::reload_root_store();
                            sink.set_color(ok_green);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Reloaded {} trusted Root CA certificate(s) from /System/Security/roots.ca.",
                                n
                            );
                        }
                        _ => {
                            let cas = crate::crypto::x509::list_root_cas();
                            sink.set_color(dir_cyan);
                            let _ = writeln!(
                                SinkWriter(sink),
                                "Artan OS Trusted Root CA Store ({} certificates):",
                                cas.len()
                            );
                            sink.set_color(text_primary);
                            for ca in cas {
                                let tag = if ca.is_custom { "Custom" } else { ca.key_kind };
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "  [{}] {} (until {})",
                                    tag,
                                    ca.subject,
                                    ca.not_after_year
                                );
                            }
                        }
                    }
                }
                "sha256" => {
                    let arg = rest.strip_prefix("sha256").unwrap_or("").trim();
                    if arg.is_empty() {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: crypto sha256 <text | /vfs/path>");
                    } else if arg.starts_with('/') {
                        match fs::read_file(arg) {
                            Ok(bytes) => {
                                let d = crate::crypto::sha256::sha256(&bytes);
                                sink.set_color(ok_green);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "{}  {} ({} B)",
                                    crate::crypto::hex_encode(&d),
                                    arg,
                                    bytes.len()
                                );
                            }
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "crypto sha256 '{}': {}", arg, e);
                            }
                        }
                    } else {
                        let d = crate::crypto::sha256::sha256(arg.as_bytes());
                        sink.set_color(ok_green);
                        let _ = writeln!(SinkWriter(sink), "{}", crate::crypto::hex_encode(&d));
                    }
                }
                "verify" => {
                    if let Some(target) = parts.next() {
                        let resolved = locate_elf_binary(target).unwrap_or_else(|| resolve_path(target));
                        match fs::read_file(&resolved) {
                            Ok(bytes) => match crate::crypto::pkg_sign::verify_artapp_bytes(&bytes) {
                                Ok(st) => {
                                    sink.set_color(if st.is_trusted() { ok_green } else { warn_amber });
                                    let _ = writeln!(
                                        SinkWriter(sink),
                                        "Verify '{}' -> {}",
                                        resolved,
                                        st.short_label()
                                    );
                                }
                                Err(e) => {
                                    sink.set_color(warn_amber);
                                    let _ = writeln!(SinkWriter(sink), "Verify failed '{}': {}", resolved, e);
                                }
                            },
                            Err(e) => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Cannot read '{}': {}", resolved, e);
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: crypto verify <path.artapp>");
                    }
                }
                "sign" => {
                    if let (Some(target), Some(seed_hex)) = (parts.next(), parts.next()) {
                        match crate::crypto::hex_decode_32(seed_hex) {
                            Some(seed) => {
                                let resolved = resolve_path(target);
                                match fs::read_file(&resolved).and_then(|b| {
                                    crate::crypto::pkg_sign::sign_artapp_bytes(&b, &seed)
                                }) {
                                    Ok(signed) => match fs::write_file(&resolved, &signed) {
                                        Ok(()) => {
                                            let pubkey = crate::crypto::ed25519::public_key(&seed);
                                            sink.set_color(ok_green);
                                            let _ = writeln!(
                                                SinkWriter(sink),
                                                "Signed '{}' ({} B) with pubkey {}",
                                                resolved,
                                                signed.len(),
                                                crate::crypto::hex_encode(&pubkey)
                                            );
                                        }
                                        Err(e) => {
                                            sink.set_color(warn_amber);
                                            let _ = writeln!(SinkWriter(sink), "Write failed: {}", e);
                                        }
                                    },
                                    Err(e) => {
                                        sink.set_color(warn_amber);
                                        let _ = writeln!(SinkWriter(sink), "Sign failed '{}': {}", resolved, e);
                                    }
                                }
                            }
                            None => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(
                                    SinkWriter(sink),
                                    "Invalid Ed25519 seed (expected 64 hex chars)."
                                );
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(
                            SinkWriter(sink),
                            "Usage: crypto sign <path.artapp> <64-hex-seed>"
                        );
                    }
                }
                "keys" => {
                    sink.set_color(dir_cyan);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Artan Official Ed25519: {}",
                        crate::crypto::hex_encode(&crate::crypto::pkg_sign::ARTAN_OFFICIAL_PUBKEY)
                    );
                    let custom = crate::crypto::pkg_sign::list_trusted_keys();
                    sink.set_color(text_primary);
                    if custom.is_empty() {
                        let _ = writeln!(SinkWriter(sink), "Custom trusted keys: (none)");
                    } else {
                        for (lbl, pk) in custom {
                            let _ = writeln!(
                                SinkWriter(sink),
                                "  {:<16} {}",
                                lbl,
                                crate::crypto::hex_encode(&pk)
                            );
                        }
                    }
                }
                "trust" => {
                    if let (Some(lbl), Some(hex)) = (parts.next(), parts.next()) {
                        match crate::crypto::hex_decode_32(hex) {
                            Some(pk) => match crate::crypto::pkg_sign::add_trusted_key(lbl, pk) {
                                Ok(()) => {
                                    sink.set_color(ok_green);
                                    let _ = writeln!(SinkWriter(sink), "Added trusted key '{}'.", lbl);
                                }
                                Err(e) => {
                                    sink.set_color(warn_amber);
                                    let _ = writeln!(SinkWriter(sink), "trust failed: {}", e);
                                }
                            },
                            None => {
                                sink.set_color(warn_amber);
                                let _ = writeln!(SinkWriter(sink), "Invalid 64-hex Ed25519 public key.");
                            }
                        }
                    } else {
                        sink.set_color(warn_amber);
                        let _ = writeln!(SinkWriter(sink), "Usage: crypto trust <label> <64-hex-pubkey>");
                    }
                }
                _ => {
                    sink.set_color(warn_amber);
                    let _ = writeln!(
                        SinkWriter(sink),
                        "Usage: crypto <test | sha256 <text|path> | verify <pkg> | sign <pkg> | keys | trust <name> <hex>>"
                    );
                }
            }
        }
        _ => return None,
    }
    Some(None)
}
