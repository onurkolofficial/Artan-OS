//! Network, Bluetooth & Location settings page builders.

use super::*;

impl SettingsWindow {
    pub(super) fn build_network_page(&self, page: usize, blocks_out: &mut Vec<Block>, x: i32, w: i32, y_out: &mut i32) {
        let mut blocks = core::mem::take(blocks_out);
        let mut y = *y_out;
        match page {
            PAGE_WIFI => {
                let wifi_on = self.get("wifi") == "true";
                let cur_ssid = self.get("wifi_ssid");
                let wifi_auto = self.get("wifi_autoconnect") != "false";
                let wifi_rand_mac = self.get("wifi_rand_mac") == "true";
                let wifi_band = self.get("wifi_band");
                let band_idx = match wifi_band {
                    "5ghz" => 1,
                    "2.4ghz" => 2,
                    _ => 0,
                };
                let band_badge = match band_idx {
                    1 => String::from("5 GHz"),
                    2 => String::from("2.4 GHz"),
                    _ => self.loc.tr("settings.wifi.band_auto", "Auto"),
                };

                if self.sub_screen == SubScreen::WifiAdvanced {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.wifi.advanced", "Advanced Wi-Fi Settings"),
                        Some(self.loc.tr(
                            "settings.wifi.advanced_sub",
                            "Auto-connect policy, hardware MAC privacy, frequency band and diagnostics",
                        )),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_WIFI_AUTOCONN_TOG,
                        self.loc.tr("settings.wifi.autoconnect", "Auto-Connect to Known Networks"),
                        self.loc.tr(
                            "settings.wifi.autoconnect_desc",
                            "Automatically reconnect to saved wireless profiles on startup",
                        ),
                        IconId::Wifi,
                        wifi_auto,
                        PageAction::Command(String::from(if wifi_auto {
                            "wifi autoconnect off"
                        } else {
                            "wifi autoconnect on"
                        })),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_WIFI_RANDMAC_TOG,
                        self.loc.tr("settings.wifi.rand_mac", "Randomized Hardware Address (MAC)"),
                        self.loc.tr(
                            "settings.wifi.rand_mac_desc",
                            "Use a randomized MAC address when scanning and joining wireless networks",
                        ),
                        IconId::ShieldAdmin,
                        wifi_rand_mac,
                        PageAction::Command(String::from(if wifi_rand_mac {
                            "wifi randmac off"
                        } else {
                            "wifi randmac on"
                        })),
                    );
                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_WIFI_BAND,
                        self.loc.tr("settings.wifi.band", "Preferred Frequency Band"),
                        self.loc.tr(
                            "settings.wifi.band_desc",
                            "Select preferred wireless radio spectrum for dual-band access points",
                        ),
                        IconId::Sliders,
                        vec![
                            self.loc.tr("settings.wifi.band_auto", "Auto"),
                            String::from("5 GHz"),
                            String::from("2.4 GHz"),
                        ],
                        Some(band_idx),
                        vec![
                            PageAction::Command(String::from("wifi band auto")),
                            PageAction::Command(String::from("wifi band 5ghz")),
                            PageAction::Command(String::from("wifi band 2.4ghz")),
                        ],
                    );
                    self.push_net_diag_choice(&mut blocks, x, w, &mut y);
                } else if self.sub_screen == SubScreen::WifiHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.wifi.hw_sub",
                            "Wireless interface configuration, IPv4 lease and kernel driver telemetry",
                        )),
                    );
                    let mut lines = self.net_info_lines();
                    lines.push(format!(
                        "{}: {} | {}: {} | {}: {}",
                        self.loc.tr("settings.wifi.band", "Preferred Frequency Band"),
                        band_badge,
                        self.loc.tr("settings.wifi.autoconnect", "Auto-Connect"),
                        if wifi_auto {
                            self.loc.tr("settings.common.on", "On")
                        } else {
                            self.loc.tr("settings.common.off", "Off")
                        },
                        self.loc.tr("settings.wifi.rand_mac_short", "Random MAC"),
                        if wifi_rand_mac {
                            self.loc.tr("settings.common.on", "On")
                        } else {
                            self.loc.tr("settings.common.off", "Off")
                        }
                    ));
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.wifi.hw_card", "Wireless & Network Stack"),
                        icon: IconId::Wifi,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    let hw_lines = self.net_hw_lines();
                    let hh = 38 + hw_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, hh),
                        title: self.loc.tr("settings.common.hw_driver_card", "PCI Adapter & .artdrv Driver"),
                        icon: IconId::Cpu,
                        lines: hw_lines,
                    });
                    y += hh + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.network.refresh_desc",
                            "Query the kernel network stack and adapter link state",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.wifi.section", "Wi-Fi"),
                        Some(self.loc.tr(
                            "settings.wifi.subtitle",
                            "Manage wireless networks, mobile hotspot and airplane mode",
                        )),
                    );

                    let wifi_desc = if wifi_on && !cur_ssid.is_empty() {
                        format!(
                            "{}: {}",
                            self.loc.tr("settings.network.connected_ssid", "Connected SSID"),
                            cur_ssid
                        )
                    } else {
                        self.loc.tr(
                            "settings.network.wifi_desc",
                            "Enable or disable the wireless adapter profile",
                        )
                    };
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_WIFI_TOG,
                        self.loc.tr("settings.network.wifi_adapter", "Turn on Wi-Fi"),
                        wifi_desc,
                        IconId::Wifi,
                        wifi_on,
                        PageAction::Command(String::from(if wifi_on { "wifi off" } else { "wifi on" })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.network.profiles", "Saved Wireless Networks"),
                        Some(self.loc.tr(
                            "settings.network.profiles_desc",
                            "Select a wireless network to connect or switch instantly",
                        )),
                    );
                    let conn_badge = self.loc.tr("settings.common.connected", "Connected");
                    let wifi_entries = vec![
                        ListEntry {
                            id: ID_WIFI_P1,
                            title: String::from("Artan-5G"),
                            subtitle: self.loc.tr("settings.wifi.prof_5g", "WPA3 · 5 GHz · High Speed"),
                            badge: if wifi_on && cur_ssid == "Artan-5G" {
                                conn_badge.clone()
                            } else {
                                String::from("5 GHz")
                            },
                            icon: Some(IconId::Wifi),
                            selected: wifi_on && cur_ssid == "Artan-5G",
                            action: PageAction::Command(String::from("wifi connect Artan-5G")),
                        },
                        ListEntry {
                            id: ID_WIFI_P2,
                            title: String::from("Artan-Office"),
                            subtitle: self.loc.tr("settings.wifi.prof_office", "WPA2/WPA3 · 5 GHz · Enterprise"),
                            badge: if wifi_on && cur_ssid == "Artan-Office" {
                                conn_badge.clone()
                            } else {
                                String::from("5 GHz")
                            },
                            icon: Some(IconId::Wifi),
                            selected: wifi_on && cur_ssid == "Artan-Office",
                            action: PageAction::Command(String::from("wifi connect Artan-Office")),
                        },
                        ListEntry {
                            id: ID_WIFI_P3,
                            title: String::from("Artan-Guest"),
                            subtitle: self.loc.tr("settings.wifi.prof_guest", "WPA2 · 2.4 GHz · Guest Network"),
                            badge: if wifi_on && cur_ssid == "Artan-Guest" {
                                conn_badge
                            } else {
                                String::from("2.4 GHz")
                            },
                            icon: Some(IconId::Wifi),
                            selected: wifi_on && cur_ssid == "Artan-Guest",
                            action: PageAction::Command(String::from("wifi connect Artan-Guest")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, wifi_entries);

                    let airplane = self.get("airplane") == "true";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_WIFI_AIRPLANE_TOG,
                        self.loc.tr("settings.wifi.airplane", "Airplane Mode"),
                        self.loc.tr(
                            "settings.wifi.airplane_desc",
                            "Temporarily disable all wireless radios (Wi-Fi, Bluetooth and Hotspot)",
                        ),
                        IconId::Airplane,
                        airplane,
                        PageAction::Command(String::from(if airplane {
                            "wifi airplane off"
                        } else {
                            "wifi airplane on"
                        })),
                    );

                    let hotspot = self.get("hotspot") == "true";
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_WIFI_HOTSPOT_TOG,
                        self.loc.tr("settings.wifi.hotspot", "Mobile Hotspot"),
                        self.loc.tr(
                            "settings.wifi.hotspot_desc",
                            "Share your Artan OS internet connection with nearby devices",
                        ),
                        IconId::Hotspot,
                        hotspot,
                        PageAction::Command(String::from(if hotspot {
                            "wifi hotspot off"
                        } else {
                            "wifi hotspot on"
                        })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.adv_hw_section", "Advanced & Hardware"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_WIFI_ADV_SUB,
                        title: self.loc.tr("settings.wifi.advanced", "Advanced Wi-Fi Settings"),
                        desc: self.loc.tr(
                            "settings.wifi.advanced_desc",
                            "Auto-connect, randomized MAC address, frequency band and tools",
                        ),
                        badge: band_badge,
                        icon: IconId::Sliders,
                        sub: SubScreen::WifiAdvanced,
                    });
                    y += ROW_H + BLOCK_GAP;

                    let hw_badge = if wifi_on && !cur_ssid.is_empty() {
                        String::from(cur_ssid)
                    } else if wifi_on {
                        self.loc.tr("settings.common.on", "On")
                    } else {
                        self.loc.tr("settings.common.off", "Off")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_WIFI_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.wifi.hw_desc",
                            "View wireless adapter telemetry, MAC address, IPv4 and driver details",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::WifiHardware,
                    });
                }
            }
            PAGE_ETHERNET => {
                let eth_auto_dhcp = self.get("eth_auto_dhcp") != "false";
                let eth_metered = self.get("eth_metered") == "true";
                let ipv6_on = self.get("ipv6_enabled") != "false";
                let ipv6_ll = {
                    let s = self.get("ipv6_link_local");
                    if s.is_empty() { "-" } else { s }
                };
                let ipv6_glob = {
                    let s = self.get("ipv6_global");
                    if s.is_empty() { "(unassigned)" } else { s }
                };
                let ipv6_gw = {
                    let s = self.get("ipv6_gateway");
                    if s.is_empty() { "-" } else { s }
                };
                let ipv6_dns = {
                    let s = self.get("ipv6_dns");
                    if s.is_empty() { "-" } else { s }
                };
                let ipv6_ndp = {
                    let s = self.get("ipv6_ndp_count");
                    if s.is_empty() { "0" } else { s }
                };
                let ca_count = {
                    let s = self.get("root_ca_count");
                    if s.is_empty() { "0" } else { s }
                };
                let cur_dns = {
                    let d = self.get("net_dns");
                    if d.is_empty() { "10.0.2.3" } else { d }
                };
                let dns_idx = match cur_dns {
                    "1.1.1.1" => 1,
                    "8.8.8.8" => 2,
                    _ => 0,
                };

                if self.sub_screen == SubScreen::TlsCertificates {
                    self.push_tls_certs_subpage(&mut blocks, x, w, &mut y);
                } else if self.sub_screen == SubScreen::EthernetAdvanced {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.ethernet.advanced", "Advanced Ethernet & IPv6 Settings"),
                        Some(self.loc.tr(
                            "settings.ethernet.advanced_sub",
                            "Configure IPv4 DHCP, IPv6 NDP/SLAAC, metered limits, DNS resolver and diagnostics",
                        )),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_AUTODHCP_TOG,
                        self.loc.tr("settings.ethernet.autodhcp", "Automatic IPv4 (DHCP)"),
                        self.loc.tr(
                            "settings.ethernet.autodhcp_desc",
                            "Obtain IPv4 address, gateway and subnet automatically from DHCP",
                        ),
                        IconId::Network,
                        eth_auto_dhcp,
                        PageAction::Command(String::from(if eth_auto_dhcp {
                            "net autodhcp off"
                        } else {
                            "net autodhcp on"
                        })),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_IPV6_TOG,
                        self.loc.tr("settings.ethernet.ipv6", "IPv6 Networking (NDP / SLAAC)"),
                        self.loc.tr(
                            "settings.ethernet.ipv6_desc",
                            "Enable dual-stack IPv6 link-local addressing, SLAAC router discovery and ICMPv6",
                        ),
                        IconId::Globe,
                        ipv6_on,
                        PageAction::Command(String::from(if ipv6_on {
                            "net ipv6 off"
                        } else {
                            "net ipv6 on"
                        })),
                    );
                    let v6_lines = vec![
                        format!("Link-Local : {}", ipv6_ll),
                        format!("Global IPv6: {} (SLAAC)", ipv6_glob),
                        format!("Router GW  : {} | RDNSS: {} | NDP: {}", ipv6_gw, ipv6_dns, ipv6_ndp),
                    ];
                    let v6h = 38 + v6_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, v6h),
                        title: self.loc.tr("settings.ethernet.ipv6_card", "IPv6 SLAAC & NDP State"),
                        icon: IconId::Globe,
                        lines: v6_lines,
                    });
                    y += v6h + BLOCK_GAP;

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_METERED_TOG,
                        self.loc.tr("settings.ethernet.metered", "Metered Connection"),
                        self.loc.tr(
                            "settings.ethernet.metered_desc",
                            "Reduce background traffic and updates on capped wired links",
                        ),
                        IconId::Sliders,
                        eth_metered,
                        PageAction::Command(String::from(if eth_metered {
                            "net metered off"
                        } else {
                            "net metered on"
                        })),
                    );
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.ethernet.dns", "DNS Resolver"),
                        Some(self.loc.tr(
                            "settings.ethernet.dns_desc",
                            "Choose the primary DNS server used by the kernel resolver",
                        )),
                    );
                    let act_badge = self.loc.tr("settings.common.active", "Active");
                    let dns_entries = vec![
                        ListEntry {
                            id: ID_LIST_ETH_DNS,
                            title: self.loc.tr("settings.ethernet.dns_auto", "Automatic (DHCP)"),
                            subtitle: String::from("10.0.2.3 · Gateway DNS"),
                            badge: if dns_idx == 0 { act_badge.clone() } else { String::from("DHCP") },
                            icon: Some(IconId::Globe),
                            selected: dns_idx == 0,
                            action: PageAction::Command(String::from("net dns 10.0.2.3")),
                        },
                        ListEntry {
                            id: ID_LIST_ETH_DNS + 1,
                            title: String::from("Cloudflare DNS"),
                            subtitle: String::from("1.1.1.1 · Fast & Privacy-First"),
                            badge: if dns_idx == 1 { act_badge.clone() } else { String::from("1.1.1.1") },
                            icon: Some(IconId::Globe),
                            selected: dns_idx == 1,
                            action: PageAction::Command(String::from("net dns 1.1.1.1")),
                        },
                        ListEntry {
                            id: ID_LIST_ETH_DNS + 2,
                            title: String::from("Google Public DNS"),
                            subtitle: String::from("8.8.8.8 · Global Anycast"),
                            badge: if dns_idx == 2 { act_badge } else { String::from("8.8.8.8") },
                            icon: Some(IconId::Globe),
                            selected: dns_idx == 2,
                            action: PageAction::Command(String::from("net dns 8.8.8.8")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, dns_entries);
                    self.push_net_diag_choice(&mut blocks, x, w, &mut y);
                } else if self.sub_screen == SubScreen::EthernetHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.ethernet.hw_sub",
                            "Wired NIC hardware state, MAC address, IPv4/IPv6 routes and NDP neighbors",
                        )),
                    );
                    let lines = self.net_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.network.adapter", "Network Adapter & Dual-Stack State"),
                        icon: IconId::Network,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    let ndp_lines = if self.ndp_lines.is_empty() {
                        vec![String::from("No IPv6 NDP neighbors cached")]
                    } else {
                        compact_str(&self.ndp_lines, 8)
                    };
                    let nh = 38 + ndp_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, nh),
                        title: self.loc.tr("settings.ethernet.ndp_card", "IPv6 NDP Neighbor Table"),
                        icon: IconId::Globe,
                        lines: ndp_lines,
                    });
                    y += nh + BLOCK_GAP;

                    let hw_lines = self.net_hw_lines();
                    let hh = 38 + hw_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, hh),
                        title: self.loc.tr("settings.common.hw_driver_card", "PCI Adapter & .artdrv Driver"),
                        icon: IconId::Cpu,
                        lines: hw_lines,
                    });
                    y += hh + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.network.refresh_desc",
                            "Query the kernel network stack and adapter link state",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.ethernet.section", "Ethernet & Network Manager"),
                        Some(self.loc.tr(
                            "settings.ethernet.subtitle",
                            "Wired adapter, IPv4/IPv6 SLAAC configuration, DNS and TLS trust",
                        )),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_AUTODHCP_TOG,
                        self.loc.tr("settings.ethernet.autodhcp", "Automatic IPv4 (DHCP)"),
                        self.loc.tr(
                            "settings.ethernet.autodhcp_desc",
                            "Obtain IPv4 address, gateway and subnet automatically from DHCP",
                        ),
                        IconId::Network,
                        eth_auto_dhcp,
                        PageAction::Command(String::from(if eth_auto_dhcp {
                            "net autodhcp off"
                        } else {
                            "net autodhcp on"
                        })),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_IPV6_TOG,
                        self.loc.tr("settings.ethernet.ipv6", "IPv6 Networking (NDP / SLAAC)"),
                        format!("{} · {}", ipv6_ll, ipv6_glob),
                        IconId::Globe,
                        ipv6_on,
                        PageAction::Command(String::from(if ipv6_on {
                            "net ipv6 off"
                        } else {
                            "net ipv6 on"
                        })),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_ETH_METERED_TOG,
                        self.loc.tr("settings.ethernet.metered", "Metered Connection"),
                        self.loc.tr(
                            "settings.ethernet.metered_desc",
                            "Reduce background traffic and updates on capped wired links",
                        ),
                        IconId::Sliders,
                        eth_metered,
                        PageAction::Command(String::from(if eth_metered {
                            "net metered off"
                        } else {
                            "net metered on"
                        })),
                    );

                    self.push_net_diag_choice(&mut blocks, x, w, &mut y);

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.adv_hw_section", "Advanced & Hardware"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_ETH_ADV_SUB,
                        title: self.loc.tr("settings.ethernet.advanced", "Advanced Ethernet & IPv6 Settings"),
                        desc: self.loc.tr(
                            "settings.ethernet.advanced_desc",
                            "IPv6 SLAAC state, DHCP automation, metered connection and DNS resolver",
                        ),
                        badge: String::from(cur_dns),
                        icon: IconId::Sliders,
                        sub: SubScreen::EthernetAdvanced,
                    });
                    y += ROW_H + BLOCK_GAP;

                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_NET_TLS_SUB,
                        title: self.loc.tr("settings.tls.title", "TLS Certificates & Root CAs"),
                        desc: self.loc.tr(
                            "settings.tls.nav_desc",
                            "Manage TLS 1.3 X.509 verification and /System/Security/roots.ca",
                        ),
                        badge: format!("{} CAs", ca_count),
                        icon: IconId::Lock,
                        sub: SubScreen::TlsCertificates,
                    });
                    y += ROW_H + BLOCK_GAP;

                    let eth_link_up = self
                        .net_lines
                        .first()
                        .map_or(false, |l| l.contains("link=true"));
                    let hw_badge = if eth_link_up {
                        self.loc.tr("settings.ethernet.link_up", "Connected")
                    } else {
                        self.loc.tr("settings.ethernet.link_down", "Offline")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_ETH_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.ethernet.hw_desc",
                            "View NIC model, MAC address, IPv6 NDP neighbors and packet statistics",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::EthernetHardware,
                    });
                }
            }
            PAGE_VPN => {
                let vpn_on = self.get("vpn") == "true";
                let vpn_prof = {
                    let p = self.get("vpn_profile");
                    if p.is_empty() { "Artan WireGuard" } else { p }
                };
                let vpn_proto = {
                    let p = self.get("vpn_protocol");
                    if p.is_empty() { "wireguard" } else { p }
                };
                let proto_idx = match vpn_proto {
                    "ikev2" => 1,
                    "openvpn" => 2,
                    _ => 0,
                };
                let proto_label = match proto_idx {
                    1 => "IKEv2",
                    2 => "OpenVPN",
                    _ => "WireGuard",
                };
                let vpn_ks = self.get("vpn_killswitch") == "true";
                let vpn_auto = self.get("vpn_autoconnect") == "true";
                let vpn_dns_prot = self.get("vpn_dns_protect") != "false";

                if self.sub_screen == SubScreen::VpnAdvanced {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.vpn.advanced", "Advanced VPN Settings"),
                        Some(self.loc.tr(
                            "settings.vpn.advanced_sub",
                            "Tunnel encryption protocol, kill switch, DNS leak protection and startup behavior",
                        )),
                    );
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.vpn.protocol", "Tunnel Protocol"),
                        Some(self.loc.tr(
                            "settings.vpn.protocol_desc",
                            "Select the cryptographic transport protocol used for VPN tunnels",
                        )),
                    );
                    let act_badge = self.loc.tr("settings.common.active", "Active");
                    let proto_entries = vec![
                        ListEntry {
                            id: ID_LIST_VPN_PROTO,
                            title: String::from("WireGuard"),
                            subtitle: self.loc.tr("settings.vpn.proto_wg_desc", "Modern ChaCha20-Poly1305 · Ultra-low latency"),
                            badge: if proto_idx == 0 { act_badge.clone() } else { String::from("UDP") },
                            icon: Some(IconId::Vpn),
                            selected: proto_idx == 0,
                            action: PageAction::Command(String::from("vpn protocol wireguard")),
                        },
                        ListEntry {
                            id: ID_LIST_VPN_PROTO + 1,
                            title: String::from("IKEv2 / IPsec"),
                            subtitle: self.loc.tr("settings.vpn.proto_ikev2_desc", "Fast mobility & corporate gateway compatibility"),
                            badge: if proto_idx == 1 { act_badge.clone() } else { String::from("IPsec") },
                            icon: Some(IconId::Vpn),
                            selected: proto_idx == 1,
                            action: PageAction::Command(String::from("vpn protocol ikev2")),
                        },
                        ListEntry {
                            id: ID_LIST_VPN_PROTO + 2,
                            title: String::from("OpenVPN"),
                            subtitle: self.loc.tr("settings.vpn.proto_ovpn_desc", "TLS-based tunnel with broad firewall traversal"),
                            badge: if proto_idx == 2 { act_badge } else { String::from("TLS") },
                            icon: Some(IconId::Vpn),
                            selected: proto_idx == 2,
                            action: PageAction::Command(String::from("vpn protocol openvpn")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, proto_entries);
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_VPN_KILLSWITCH_TOG,
                        self.loc.tr("settings.vpn.killswitch", "Kill Switch"),
                        self.loc.tr(
                            "settings.vpn.killswitch_desc",
                            "Block non-VPN internet traffic if the encrypted tunnel drops",
                        ),
                        IconId::ShieldAdmin,
                        vpn_ks,
                        PageAction::Command(String::from(if vpn_ks {
                            "vpn killswitch off"
                        } else {
                            "vpn killswitch on"
                        })),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_VPN_DNSPROT_TOG,
                        self.loc.tr("settings.vpn.dns_protect", "DNS Leak Protection"),
                        self.loc.tr(
                            "settings.vpn.dns_protect_desc",
                            "Route all DNS queries strictly through the encrypted VPN tunnel",
                        ),
                        IconId::Globe,
                        vpn_dns_prot,
                        PageAction::Command(String::from(if vpn_dns_prot {
                            "vpn dnsprotect off"
                        } else {
                            "vpn dnsprotect on"
                        })),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_VPN_AUTOCONN_TOG,
                        self.loc.tr("settings.vpn.autoconnect", "Auto-Connect on Startup"),
                        self.loc.tr(
                            "settings.vpn.autoconnect_desc",
                            "Establish the active VPN profile automatically after network initialization",
                        ),
                        IconId::Lock,
                        vpn_auto,
                        PageAction::Command(String::from(if vpn_auto {
                            "vpn autoconnect off"
                        } else {
                            "vpn autoconnect on"
                        })),
                    );
                } else if self.sub_screen == SubScreen::VpnHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.vpn.hw_sub",
                            "Encrypted virtual tunnel status and underlying network interface",
                        )),
                    );
                    let on_str = self.loc.tr("settings.common.on", "On");
                    let off_str = self.loc.tr("settings.common.off", "Off");
                    let vpn_lines = vec![
                        format!(
                            "{}: {} ({})",
                            self.loc.tr("settings.vpn.tunnel_state", "Tunnel State"),
                            if vpn_on {
                                self.loc.tr("settings.vpn.connected", "Connected")
                            } else {
                                self.loc.tr("settings.vpn.disconnected", "Disconnected")
                            },
                            proto_label
                        ),
                        format!(
                            "{}: {}",
                            self.loc.tr("settings.vpn.active_profile", "Active Profile"),
                            vpn_prof
                        ),
                        format!(
                            "{}: {} | {}: {} | {}: {}",
                            self.loc.tr("settings.vpn.killswitch", "Kill Switch"),
                            if vpn_ks { &on_str } else { &off_str },
                            self.loc.tr("settings.vpn.dns_protect", "DNS Leak Protection"),
                            if vpn_dns_prot { &on_str } else { &off_str },
                            self.loc.tr("settings.vpn.autoconnect", "Auto-Connect"),
                            if vpn_auto { &on_str } else { &off_str }
                        ),
                    ];
                    let vh = 38 + vpn_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, vh),
                        title: self.loc.tr("settings.vpn.hw_card", "Virtual VPN Tunnel Interface"),
                        icon: IconId::Vpn,
                        lines: vpn_lines,
                    });
                    y += vh + BLOCK_GAP;

                    let lines = self.net_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.vpn.underlying_nic", "Underlying Network Interface"),
                        icon: IconId::Network,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.network.refresh_desc",
                            "Query the kernel network stack and adapter link state",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.vpn.section", "VPN Connections"),
                        Some(self.loc.tr(
                            "settings.vpn.subtitle",
                            "Secure your network traffic through encrypted VPN tunnels",
                        )),
                    );

                    let vpn_desc = if vpn_on {
                        format!(
                            "{}: {} ({})",
                            self.loc.tr("settings.vpn.connected", "Connected"),
                            vpn_prof,
                            proto_label
                        )
                    } else {
                        self.loc.tr(
                            "settings.vpn.toggle_desc",
                            "Connect or disconnect the active encrypted VPN tunnel",
                        )
                    };
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_VPN_TOG,
                        self.loc.tr("settings.vpn.toggle", "Turn on VPN"),
                        vpn_desc,
                        IconId::Vpn,
                        vpn_on,
                        PageAction::Command(String::from(if vpn_on { "vpn off" } else { "vpn on" })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.vpn.profiles", "Saved VPN Profiles"),
                        Some(self.loc.tr(
                            "settings.vpn.profiles_desc",
                            "Select a saved tunnel profile to connect immediately",
                        )),
                    );
                    let conn_badge = self.loc.tr("settings.common.connected", "Connected");
                    let vpn_entries = vec![
                        ListEntry {
                            id: ID_VPN_P1,
                            title: String::from("Artan WireGuard"),
                            subtitle: self.loc.tr("settings.vpn.prof_wg", "WireGuard · Low-latency encrypted tunnel"),
                            badge: if vpn_on && vpn_prof == "Artan WireGuard" {
                                conn_badge.clone()
                            } else {
                                String::from("WireGuard")
                            },
                            icon: Some(IconId::Vpn),
                            selected: vpn_on && vpn_prof == "Artan WireGuard",
                            action: PageAction::Command(String::from("vpn profile Artan WireGuard")),
                        },
                        ListEntry {
                            id: ID_VPN_P2,
                            title: String::from("Artan Office"),
                            subtitle: self.loc.tr("settings.vpn.prof_office", "IKEv2 · Corporate private gateway"),
                            badge: if vpn_on && vpn_prof == "Artan Office" {
                                conn_badge.clone()
                            } else {
                                String::from("IKEv2")
                            },
                            icon: Some(IconId::Lock),
                            selected: vpn_on && vpn_prof == "Artan Office",
                            action: PageAction::Command(String::from("vpn profile Artan Office")),
                        },
                        ListEntry {
                            id: ID_VPN_P3,
                            title: String::from("Artan Privacy"),
                            subtitle: self.loc.tr("settings.vpn.prof_privacy", "OpenVPN · Multi-hop privacy exit"),
                            badge: if vpn_on && vpn_prof == "Artan Privacy" {
                                conn_badge
                            } else {
                                String::from("OpenVPN")
                            },
                            icon: Some(IconId::ShieldAdmin),
                            selected: vpn_on && vpn_prof == "Artan Privacy",
                            action: PageAction::Command(String::from("vpn profile Artan Privacy")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, vpn_entries);

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_VPN_KILLSWITCH_TOG,
                        self.loc.tr("settings.vpn.killswitch", "Kill Switch"),
                        self.loc.tr(
                            "settings.vpn.killswitch_desc",
                            "Block non-VPN internet traffic if the encrypted tunnel drops",
                        ),
                        IconId::ShieldAdmin,
                        vpn_ks,
                        PageAction::Command(String::from(if vpn_ks {
                            "vpn killswitch off"
                        } else {
                            "vpn killswitch on"
                        })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.adv_hw_section", "Advanced & Hardware"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_VPN_ADV_SUB,
                        title: self.loc.tr("settings.vpn.advanced", "Advanced VPN Settings"),
                        desc: self.loc.tr(
                            "settings.vpn.advanced_desc",
                            "Tunnel protocol, DNS leak protection, kill switch and startup options",
                        ),
                        badge: String::from(proto_label),
                        icon: IconId::Sliders,
                        sub: SubScreen::VpnAdvanced,
                    });
                    y += ROW_H + BLOCK_GAP;

                    let hw_badge = if vpn_on {
                        self.loc.tr("settings.vpn.connected", "Connected")
                    } else {
                        self.loc.tr("settings.common.off", "Off")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_VPN_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.vpn.hw_desc",
                            "View virtual tunnel details and underlying network adapter state",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::VpnHardware,
                    });
                }
            }
            PAGE_BLUETOOTH => {
                let is_on = self.bluetooth_on();
                let disc = self.get("bt_disc") == "true";
                let bt_auto = self.get("bt_autoconnect") != "false";
                let bt_prof = self.get("bt_profile");
                let bt_prof_idx = if bt_prof == "hfp" { 1 } else { 0 };
                let bt_prof_badge = if bt_prof_idx == 1 { "HFP" } else { "A2DP" };

                if self.sub_screen == SubScreen::BluetoothAdvanced {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.bluetooth.advanced", "Advanced Bluetooth Settings"),
                        Some(self.loc.tr(
                            "settings.bluetooth.advanced_sub",
                            "Visibility, automatic reconnection, audio profile and paired device cache",
                        )),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BT_DISC_TOG,
                        self.loc.tr("settings.bluetooth.discoverable", "Discoverable Mode"),
                        self.loc.tr(
                            "settings.bluetooth.discoverable_desc",
                            "Allow nearby Bluetooth peripherals to discover this Artan OS device",
                        ),
                        IconId::Bluetooth,
                        disc,
                        PageAction::Command(String::from(if disc {
                            "bt discoverable off"
                        } else {
                            "bt discoverable on"
                        })),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BT_AUTOCONN_TOG,
                        self.loc.tr("settings.bluetooth.autoconnect", "Auto-Reconnect Paired Devices"),
                        self.loc.tr(
                            "settings.bluetooth.autoconnect_desc",
                            "Reconnect trusted Bluetooth peripherals automatically when in range",
                        ),
                        IconId::Refresh,
                        bt_auto,
                        PageAction::Command(String::from(if bt_auto {
                            "bt autoconnect off"
                        } else {
                            "bt autoconnect on"
                        })),
                    );
                    push_segmented(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_SEG_BT_PROFILE,
                        self.loc.tr("settings.bluetooth.audio_profile", "Bluetooth Audio Profile"),
                        self.loc.tr(
                            "settings.bluetooth.audio_profile_desc",
                            "Choose stereo high-fidelity playback (A2DP) or voice call mode (HFP)",
                        ),
                        IconId::Audio,
                        vec![
                            self.loc.tr("settings.bluetooth.profile_a2dp", "A2DP High Quality"),
                            self.loc.tr("settings.bluetooth.profile_hfp", "HFP Hands-Free"),
                        ],
                        Some(bt_prof_idx),
                        vec![
                            PageAction::Command(String::from("bt profile a2dp")),
                            PageAction::Command(String::from("bt profile hfp")),
                        ],
                    );
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BT_CLEAR,
                        self.loc.tr("settings.bluetooth.clear_cache", "Clear Paired Devices"),
                        self.loc.tr(
                            "settings.bluetooth.clear_cache_desc",
                            "Remove all saved peripherals from the Bluetooth HCI registry",
                        ),
                        IconId::Trash,
                        self.loc.tr("settings.bluetooth.clear_btn", "Clear All"),
                        ButtonVariant::Danger,
                        PageAction::Command(String::from("bt clear")),
                    );
                } else if self.sub_screen == SubScreen::BluetoothHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.bluetooth.hw_sub",
                            "Bluetooth HCI controller state, driver binding and paired peripheral addresses",
                        )),
                    );
                    let lines = self.bt_info_lines();
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.bluetooth.adapter", "Bluetooth HCI"),
                        icon: IconId::Bluetooth,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    let hw_lines = self.bt_hw_lines();
                    let hh = 38 + hw_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, hh),
                        title: self.loc.tr("settings.common.hw_driver_card", "PCI Adapter & .artdrv Driver"),
                        icon: IconId::Cpu,
                        lines: hw_lines,
                    });
                    y += hh + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_REFRESH_HW,
                        self.loc.tr("settings.status.refresh_title", "Refresh System Status"),
                        self.loc.tr(
                            "settings.bluetooth.refresh_desc",
                            "Re-query the Bluetooth adapter and device list",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::RefreshHw,
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.bluetooth.section", "Bluetooth Adapter"),
                        Some(self.loc.tr(
                            "settings.bluetooth.subtitle",
                            "Controller state and paired devices reported by the kernel",
                        )),
                    );
                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BT_ON,
                        self.loc.tr("settings.bluetooth.power", "Turn on Bluetooth"),
                        self.loc.tr(
                            "settings.bluetooth.power_desc",
                            "Enable or disable the Bluetooth controller",
                        ),
                        IconId::Bluetooth,
                        is_on,
                        PageAction::Command(String::from(if is_on { "bt off" } else { "bt on" })),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_BT_DISC_TOG,
                        self.loc.tr("settings.bluetooth.discoverable", "Discoverable Mode"),
                        self.loc.tr(
                            "settings.bluetooth.discoverable_desc",
                            "Allow nearby Bluetooth peripherals to discover this Artan OS device",
                        ),
                        IconId::Bluetooth,
                        disc,
                        PageAction::Command(String::from(if disc {
                            "bt discoverable off"
                        } else {
                            "bt discoverable on"
                        })),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.bluetooth.quick_pair", "Nearby & Paired Devices"),
                        Some(self.loc.tr(
                            "settings.bluetooth.quick_pair_desc",
                            "Pair and connect a Bluetooth audio or HID device",
                        )),
                    );
                    let bt_paired = |name: &str| -> bool {
                        is_on
                            && self
                                .bt_lines
                                .iter()
                                .any(|l| l.contains(name) && (l.contains("bagli=true") || l.contains("connected=true")))
                    };
                    let conn_badge = self.loc.tr("settings.common.connected", "Connected");
                    let pair_badge = self.loc.tr("settings.bluetooth.pair_badge", "Pair");
                    let bt_entries = vec![
                        ListEntry {
                            id: ID_BT_PAIR1,
                            title: String::from("Artan-Headset"),
                            subtitle: self.loc.tr("settings.bluetooth.dev_headset", "Audio · A2DP Stereo Headset"),
                            badge: if bt_paired("Artan-Headset") { conn_badge.clone() } else { pair_badge.clone() },
                            icon: Some(IconId::Audio),
                            selected: bt_paired("Artan-Headset"),
                            action: PageAction::Command(String::from("bt pair Artan-Headset")),
                        },
                        ListEntry {
                            id: ID_BT_PAIR2,
                            title: String::from("Artan-Mouse"),
                            subtitle: self.loc.tr("settings.bluetooth.dev_mouse", "Input · Wireless HID Mouse"),
                            badge: if bt_paired("Artan-Mouse") { conn_badge.clone() } else { pair_badge.clone() },
                            icon: Some(IconId::Mouse),
                            selected: bt_paired("Artan-Mouse"),
                            action: PageAction::Command(String::from("bt pair Artan-Mouse")),
                        },
                        ListEntry {
                            id: ID_BT_PAIR3,
                            title: String::from("Artan-Speaker"),
                            subtitle: self.loc.tr("settings.bluetooth.dev_speaker", "Audio · Wireless Stereo Speaker"),
                            badge: if bt_paired("Artan-Speaker") { conn_badge } else { pair_badge },
                            icon: Some(IconId::Audio),
                            selected: bt_paired("Artan-Speaker"),
                            action: PageAction::Command(String::from("bt pair Artan-Speaker")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, bt_entries);

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.adv_hw_section", "Advanced & Hardware"),
                        None,
                    );
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_BT_ADV_SUB,
                        title: self.loc.tr("settings.bluetooth.advanced", "Advanced Bluetooth Settings"),
                        desc: self.loc.tr(
                            "settings.bluetooth.advanced_desc",
                            "Auto-reconnect, A2DP/HFP audio profile and paired device management",
                        ),
                        badge: String::from(bt_prof_badge),
                        icon: IconId::Sliders,
                        sub: SubScreen::BluetoothAdvanced,
                    });
                    y += ROW_H + BLOCK_GAP;

                    let hw_badge = if is_on {
                        self.loc.tr("settings.common.on", "On")
                    } else {
                        self.loc.tr("settings.common.off", "Off")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_BT_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.bluetooth.hw_desc",
                            "View Bluetooth HCI controller, driver and paired device details",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::BluetoothHardware,
                    });
                }
            }
            PAGE_LOCATION => {
                let loc_on = self.get("location_enabled") == "true";
                let loc_fix = self.get("location_fix") == "true";
                let loc_mode = self.get("location_mode");
                let loc_preset = self.get("location_preset");
                let lat = self.get("location_lat");
                let lon = self.get("location_lon");
                let alt = self.get("location_alt");
                let acc = self.get("location_acc");
                let sats = self.get("location_sats");
                let provider = self.get("location_provider");
                let last_app = self.get("location_last_app");

                let lbl_lat = self.loc.tr("settings.location.latitude", "Latitude");
                let lbl_lon = self.loc.tr("settings.location.longitude", "Longitude");
                let lbl_alt = self.loc.tr("settings.location.altitude", "Altitude");
                let lbl_acc = self.loc.tr("settings.location.accuracy", "Accuracy");
                let lbl_sats = self.loc.tr("settings.location.satellites", "Satellites");
                let lbl_prov = self.loc.tr("settings.location.provider", "Provider");
                let lbl_last = self.loc.tr("settings.location.last_access", "Last Accessing App");
                let last_val = if last_app.is_empty() {
                    self.loc.tr("settings.location.none", "None yet")
                } else {
                    String::from(last_app)
                };

                if self.sub_screen == SubScreen::LocationHardware {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        Some(self.loc.tr(
                            "settings.location.hw_sub",
                            "GNSS/GPS receiver hardware, NMEA-0183 feed and coordinate telemetry",
                        )),
                    );
                    let status_str = if loc_on && loc_fix {
                        self.loc.tr("settings.location.status_locked", "Locked (GPS/GNSS Active)")
                    } else {
                        self.loc.tr("settings.location.status_off", "Off")
                    };
                    let lines = vec![
                        format!("{}: {}", lbl_prov, if provider.is_empty() { "Artan GNSS / NMEA-0183" } else { provider }),
                        format!("Protocol: NMEA-0183 ($GPGGA / $GNGGA / $GPRMC)"),
                        format!("Fix: {}  |  {}: {}", status_str, lbl_sats, sats),
                        format!("{}: {}  |  {}: {}", lbl_lat, lat, lbl_lon, lon),
                        format!("{}: {}  |  {}: +-{} m", lbl_alt, alt, lbl_acc, acc),
                        format!("{}: {}", lbl_last, last_val),
                    ];
                    let h = 38 + lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, h),
                        title: self.loc.tr("settings.location.hw_card", "GNSS / GPS Receiver Hardware"),
                        icon: IconId::Location,
                        lines,
                    });
                    y += h + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_LOC_REFRESH_BTN,
                        self.loc.tr("settings.location.refresh", "Refresh GPS Fix"),
                        self.loc.tr(
                            "settings.location.refresh_desc",
                            "Request a fresh coordinate and satellite telemetry reading",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Primary,
                        PageAction::Command(String::from("location refresh")),
                    );
                } else {
                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.location.section", "Location Services"),
                        Some(self.loc.tr(
                            "settings.location.subtitle",
                            "Manage the GPS / GNSS receiver, location accuracy and application access permissions",
                        )),
                    );

                    push_toggle(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_LOC_MASTER_TOG,
                        self.loc.tr("settings.location.enable", "Location Access"),
                        self.loc.tr(
                            "settings.location.enable_desc",
                            "Allow the system and permitted apps to access GPS location; displays the location icon in the Quick Settings capsule",
                        ),
                        IconId::Location,
                        loc_on,
                        PageAction::Command(String::from(if loc_on {
                            "location off"
                        } else {
                            "location on"
                        })),
                    );

                    let pos_lines = if loc_on && loc_fix {
                        vec![
                            format!(
                                "{}: {}  |  {}: {}",
                                lbl_lat, lat, lbl_lon, lon
                            ),
                            format!(
                                "{}: {}  |  {}: +-{} m  |  {}: {}",
                                lbl_alt, alt, lbl_acc, acc, lbl_sats, sats
                            ),
                            format!("{}: {}", lbl_last, last_val),
                        ]
                    } else {
                        vec![
                            self.loc.tr("settings.location.status_off", "Off"),
                            format!("{}: {}", lbl_last, last_val),
                        ]
                    };
                    let info_h = 38 + pos_lines.len() as i32 * 18 + 12;
                    blocks.push(Block::Info {
                        rect: Rect::new(x, y, w, info_h),
                        title: self.loc.tr("settings.location.current_pos", "Current GPS Position"),
                        icon: IconId::Location,
                        lines: pos_lines,
                    });
                    y += info_h + BLOCK_GAP;

                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_LOC_REFRESH_BTN,
                        self.loc.tr("settings.location.refresh", "Refresh GPS Fix"),
                        self.loc.tr(
                            "settings.location.refresh_desc",
                            "Request a fresh coordinate and satellite telemetry reading",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.action.refresh", "Refresh"),
                        ButtonVariant::Standard,
                        PageAction::Command(String::from("location refresh")),
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.location.mode_section", "Location Accuracy"),
                        Some(self.loc.tr(
                            "settings.location.mode_sub",
                            "Choose positioning providers and battery efficiency balance",
                        )),
                    );
                    let act_badge = self.loc.tr("settings.common.active", "Active");
                    let m_sel = if loc_mode == "battery" {
                        1
                    } else if loc_mode == "gps" {
                        2
                    } else {
                        0
                    };
                    let mode_entries = vec![
                        ListEntry {
                            id: ID_LOC_MODE_LIST,
                            title: self.loc.tr("settings.location.mode_high", "High Accuracy"),
                            subtitle: self.loc.tr(
                                "settings.location.mode_high_desc",
                                "GPS / GNSS satellites + Network assisted positioning (±5 m)",
                            ),
                            badge: if m_sel == 0 { act_badge.clone() } else { String::from("±5 m") },
                            icon: Some(IconId::Location),
                            selected: m_sel == 0,
                            action: PageAction::Command(String::from("location mode high")),
                        },
                        ListEntry {
                            id: ID_LOC_MODE_LIST + 1,
                            title: self.loc.tr("settings.location.mode_battery", "Battery Saving"),
                            subtitle: self.loc.tr(
                                "settings.location.mode_battery_desc",
                                "Wi-Fi and network-assisted positioning only (±80 m)",
                            ),
                            badge: if m_sel == 1 { act_badge.clone() } else { String::from("±80 m") },
                            icon: Some(IconId::Battery),
                            selected: m_sel == 1,
                            action: PageAction::Command(String::from("location mode battery")),
                        },
                        ListEntry {
                            id: ID_LOC_MODE_LIST + 2,
                            title: self.loc.tr("settings.location.mode_gps", "Device GPS Only"),
                            subtitle: self.loc.tr(
                                "settings.location.mode_gps_desc",
                                "Use local GNSS receiver only without network assistance (±12 m)",
                            ),
                            badge: if m_sel == 2 { act_badge.clone() } else { String::from("±12 m") },
                            icon: Some(IconId::Globe),
                            selected: m_sel == 2,
                            action: PageAction::Command(String::from("location mode gps")),
                        },
                    ];
                    push_option_list(&mut blocks, x, w, &mut y, mode_entries);

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.location.preset_section", "Test Region (Virtual GNSS)"),
                        Some(self.loc.tr(
                            "settings.location.preset_sub",
                            "Select a simulated GPS coordinate region when running without physical GPS hardware",
                        )),
                    );
                    let presets: [(&str, &str, &str); 6] = [
                        ("istanbul", "Istanbul, Türkiye", "41.0082° N, 28.9784° E"),
                        ("ankara", "Ankara, Türkiye", "39.9334° N, 32.8597° E"),
                        ("izmir", "İzmir, Türkiye", "38.4237° N, 27.1428° E"),
                        ("london", "London, UK", "51.5074° N, 0.1278° W"),
                        ("newyork", "New York, USA", "40.7128° N, 74.0060° W"),
                        ("tokyo", "Tokyo, Japan", "35.6762° N, 139.6503° E"),
                    ];
                    let mut p_entries = Vec::with_capacity(presets.len());
                    for (i, &(slug, name, coord)) in presets.iter().enumerate() {
                        let is_sel = loc_preset.eq_ignore_ascii_case(slug);
                        p_entries.push(ListEntry {
                            id: ID_LOC_PRESET_LIST + i as WidgetId,
                            title: String::from(name),
                            subtitle: String::from(coord),
                            badge: if is_sel { act_badge.clone() } else { String::new() },
                            icon: Some(IconId::Location),
                            selected: is_sel,
                            action: PageAction::Command(format!("location preset {}", slug)),
                        });
                    }
                    push_option_list(&mut blocks, x, w, &mut y, p_entries);

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.location.apps_section", "Application Location Access"),
                        Some(self.loc.tr(
                            "settings.location.apps_sub",
                            "Applications with disabled permission are denied GPS coordinates by the kernel",
                        )),
                    );
                    for (i, app) in self.apps.iter().enumerate() {
                        let allowed = self.is_app_loc_allowed(&app.id);
                        let desc = if allowed {
                            self.loc.tr("settings.location.app_allowed", "Location access allowed")
                        } else {
                            self.loc.tr("settings.location.app_blocked", "Location access blocked")
                        };
                        push_toggle(
                            &mut blocks,
                            x,
                            w,
                            &mut y,
                            ID_LOC_APP_TOG_BASE + i as WidgetId,
                            app.name.clone(),
                            desc,
                            icon_for_app_id(&app.id),
                            allowed,
                            PageAction::ToggleAppLocation(app.id.clone(), !allowed),
                        );
                    }
                    push_button(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        ID_LOC_RESET_APPS,
                        self.loc.tr("settings.location.reset_all", "Allow All Applications"),
                        self.loc.tr(
                            "settings.location.reset_all_desc",
                            "Restore default location access permission for all installed applications",
                        ),
                        IconId::Refresh,
                        self.loc.tr("settings.admin.reset_btn", "Reset"),
                        ButtonVariant::Standard,
                        PageAction::ResetAppLocations,
                    );

                    push_section(
                        &mut blocks,
                        x,
                        w,
                        &mut y,
                        self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        None,
                    );
                    let hw_badge = if loc_on {
                        self.loc.tr("settings.common.on", "On")
                    } else {
                        self.loc.tr("settings.common.off", "Off")
                    };
                    blocks.push(Block::SubNavRow {
                        rect: Rect::new(x, y, w, ROW_H),
                        id: ID_LOC_HW_SUB,
                        title: self.loc.tr("settings.common.hw_info", "Hardware Information"),
                        desc: self.loc.tr(
                            "settings.location.hw_desc",
                            "GNSS receiver driver, NMEA-0183 protocol and satellite telemetry",
                        ),
                        badge: hw_badge,
                        icon: IconId::Cpu,
                        sub: SubScreen::LocationHardware,
                    });
                }
            }
            _ => {}
        }
        *blocks_out = blocks;
        *y_out = y;
    }
}
