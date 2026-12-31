//! # Pure `#![no_std]` TCP/IP Network Stack & `.artdrv` NIC Class Bridge (`kernel/src/drivers/net/mod.rs`)
//!
//! Kernel network protocol stack (Ethernet II, ARP, IPv4, ICMP Echo, UDP, DHCP,
//! RFC 1035 DNS, SNTP, stateful RFC 793 TCP, TLS 1.3, HTTP/1.1 + HTTPS) backed by
//! crash-isolated Ring 3 `.artdrv` NIC drivers (`/System/Drivers/net_e1000.artdrv`,
//! `/System/Drivers/net_virtio.artdrv`, `/System/Drivers/net_rtl81xx.artdrv`).

pub mod dns;
pub mod http;
pub mod ipv6;
pub mod ntp;
pub mod tcp;
pub mod tls;

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use core::sync::atomic::{AtomicBool, Ordering};

use crate::sync::IrqSpinLock;
use crate::{arch, fs, serial_println, task};

pub const NET_CFG_PATH: &str = crate::constants::PATH.CFG.NETWORK;
pub const WIFI_PROFILES_PATH: &str = "/Data/System/wifi_profiles.cfg";

const ETH_TYPE_IPV4: u16 = 0x0800;
const ETH_TYPE_ARP: u16 = 0x0806;
const ETH_TYPE_IPV6: u16 = ipv6::ETH_TYPE_IPV6;
const IP_PROTO_ICMP: u8 = 1;
const IP_PROTO_TCP: u8 = 6;
const IP_PROTO_UDP: u8 = 17;

/// Maximum queued Ethernet frames in each direction between the kernel stack and Ring 3 `.artdrv` NIC.
const MAX_ETH_QUEUE: usize = 64;

/// Active Ring 3 `.artdrv` NIC Class Bridge state.
struct ArtDrvNicBridge {
    owner_pid: u64,
    mac: [u8; 6],
    link_up: bool,
    speed_mbps: u32,
    tx_queue: VecDeque<Vec<u8>>,
    rx_queue: VecDeque<Vec<u8>>,
    tx_packets: u64,
    rx_packets: u64,
    tx_bytes: u64,
    rx_bytes: u64,
}

impl ArtDrvNicBridge {
    fn enqueue_tx(&mut self, frame: &[u8]) -> Result<(), &'static str> {
        if frame.is_empty() || frame.len() > 2048 {
            return Err("invalid ethernet frame length");
        }
        if self.tx_queue.len() >= MAX_ETH_QUEUE {
            let _ = self.tx_queue.pop_front();
        }
        self.tx_queue.push_back(frame.to_vec());
        self.tx_packets = self.tx_packets.saturating_add(1);
        self.tx_bytes = self.tx_bytes.saturating_add(frame.len() as u64);
        Ok(())
    }
}

/// Saved wireless network profile persisted in `/Data/System/wifi_profiles.cfg`.
#[derive(Debug, Clone)]
pub struct SavedWifiProfile {
    pub ssid: String,
    pub security: String,
    pub band: String,
    pub signal_pct: u8,
    pub autoconnect: bool,
}

/// Live network adapter and IPv4 stack snapshot for UI & CLI.
#[derive(Debug, Clone)]
pub struct NetSnapshot {
    pub adapter_name: String,
    pub hardware_present: bool,
    pub link_up: bool,
    pub speed_mbps: u32,
    pub mac: [u8; 6],
    pub ip: [u8; 4],
    pub netmask: [u8; 4],
    pub gateway: [u8; 4],
    pub dns: [u8; 4],
    pub dhcp_leased: bool,
    pub wifi_enabled: bool,
    pub wifi_ssid: String,
    pub wifi_autoconnect: bool,
    pub wifi_rand_mac: bool,
    pub wifi_band: String,
    pub hotspot_ssid: String,
    pub hotspot_password: String,
    pub hotspot_band: String,
    pub hotspot_security: String,
    pub hotspot_share_from: String,
    pub hotspot_max_clients: u8,
    pub eth_metered: bool,
    pub eth_auto_dhcp: bool,
    pub vpn_enabled: bool,
    pub vpn_profile: String,
    pub vpn_protocol: String,
    pub vpn_killswitch: bool,
    pub vpn_autoconnect: bool,
    pub vpn_dns_protect: bool,
    pub tls_strict_verify: bool,
    pub root_ca_count: usize,
    pub ipv6: ipv6::Ipv6Snapshot,
    pub tx_packets: u64,
    pub rx_packets: u64,
    pub tx_bytes: u64,
    pub rx_bytes: u64,
    pub active_tcp_sockets: usize,
}

#[derive(Clone, Copy)]
struct ArpEntry {
    ip: [u8; 4],
    mac: [u8; 6],
}

struct UdpWaiter {
    local_port: u16,
    reply: Option<Vec<u8>>,
}

struct NetState {
    nic: Option<ArtDrvNicBridge>,
    adapter_name: String,
    ip: [u8; 4],
    netmask: [u8; 4],
    gateway: [u8; 4],
    dns: [u8; 4],
    dhcp_leased: bool,
    wifi_enabled: bool,
    wifi_ssid: String,
    wifi_autoconnect: bool,
    wifi_rand_mac: bool,
    wifi_band: String,
    saved_wifi: Vec<SavedWifiProfile>,
    hotspot_ssid: String,
    hotspot_password: String,
    hotspot_band: String,
    hotspot_security: String,
    hotspot_share_from: String,
    hotspot_max_clients: u8,
    eth_metered: bool,
    eth_auto_dhcp: bool,
    vpn_enabled: bool,
    vpn_profile: String,
    vpn_protocol: String,
    vpn_killswitch: bool,
    vpn_autoconnect: bool,
    vpn_dns_protect: bool,
    tls_strict_verify: bool,
    arp_cache: Vec<ArpEntry>,
    ping_seq: u16,
    ip_id: u16,
    udp_ephemeral: u16,
    last_pong: Option<(u16, [u8; 4], u64)>,
}

impl NetState {
    const fn new() -> Self {
        Self {
            nic: None,
            adapter_name: String::new(),
            ip: [10, 0, 2, 15],
            netmask: [255, 255, 255, 0],
            gateway: [10, 0, 2, 2],
            dns: [10, 0, 2, 3],
            dhcp_leased: false,
            wifi_enabled: false,
            wifi_ssid: String::new(),
            wifi_autoconnect: true,
            wifi_rand_mac: false,
            wifi_band: String::new(),
            saved_wifi: Vec::new(),
            hotspot_ssid: String::new(),
            hotspot_password: String::new(),
            hotspot_band: String::new(),
            hotspot_security: String::new(),
            hotspot_share_from: String::new(),
            hotspot_max_clients: 8,
            eth_metered: false,
            eth_auto_dhcp: true,
            vpn_enabled: false,
            vpn_profile: String::new(),
            vpn_protocol: String::new(),
            vpn_killswitch: false,
            vpn_autoconnect: false,
            vpn_dns_protect: true,
            tls_strict_verify: true,
            arp_cache: Vec::new(),
            ping_seq: 1,
            ip_id: 1,
            udp_ephemeral: 50_000,
            last_pong: None,
        }
    }

    fn mac(&self) -> [u8; 6] {
        self.nic
            .as_ref()
            .map(|d| d.mac)
            .unwrap_or([0x52, 0x54, 0x00, 0xA4, 0x7A, 0x01])
    }

    fn lookup_arp(&self, ip: [u8; 4]) -> Option<[u8; 6]> {
        self.arp_cache.iter().find(|e| e.ip == ip).map(|e| e.mac)
    }

    fn insert_arp(&mut self, ip: [u8; 4], mac: [u8; 6]) {
        if let Some(ent) = self.arp_cache.iter_mut().find(|e| e.ip == ip) {
            ent.mac = mac;
        } else {
            if self.arp_cache.len() >= 32 {
                self.arp_cache.remove(0);
            }
            self.arp_cache.push(ArpEntry { ip, mac });
        }
    }
}

static NET: IrqSpinLock<NetState> = IrqSpinLock::new(NetState::new());
static UDP_WAITERS: IrqSpinLock<Vec<UdpWaiter>> = IrqSpinLock::new(Vec::new());
static AIRPLANE_MODE: AtomicBool = AtomicBool::new(false);
static AIRPLANE_PREV_WIFI: AtomicBool = AtomicBool::new(false);
static AIRPLANE_PREV_BT: AtomicBool = AtomicBool::new(false);
static HOTSPOT_ENABLED: AtomicBool = AtomicBool::new(false);

/// Returns `true` when Airplane Mode is active.
#[inline]
pub fn airplane_mode() -> bool {
    AIRPLANE_MODE.load(Ordering::Relaxed)
}

/// Toggles Airplane Mode (disabling Wi-Fi, Bluetooth, and Hotspot when enabled, restoring Wi-Fi/BT when disabled).
pub fn set_airplane_mode(enabled: bool) {
    let was = AIRPLANE_MODE.swap(enabled, Ordering::AcqRel);
    if enabled && !was {
        let prev_wifi = NET.lock().wifi_enabled;
        let prev_bt = crate::drivers::bluetooth::snapshot().powered;
        AIRPLANE_PREV_WIFI.store(prev_wifi, Ordering::Relaxed);
        AIRPLANE_PREV_BT.store(prev_bt, Ordering::Relaxed);
        HOTSPOT_ENABLED.store(false, Ordering::Relaxed);
        if prev_wifi {
            let mut st = NET.lock();
            st.wifi_enabled = false;
            save_config_locked(&st);
        }
        if prev_bt {
            crate::drivers::bluetooth::set_powered(false);
        }
    } else if !enabled && was {
        if AIRPLANE_PREV_WIFI.load(Ordering::Relaxed) {
            let mut st = NET.lock();
            st.wifi_enabled = true;
            save_config_locked(&st);
        }
        if AIRPLANE_PREV_BT.load(Ordering::Relaxed) {
            crate::drivers::bluetooth::set_powered(true);
        }
    }
}

/// Returns `true` when Mobile Hotspot sharing is active.
#[inline]
pub fn hotspot_enabled() -> bool {
    HOTSPOT_ENABLED.load(Ordering::Relaxed)
}

/// Toggles Mobile Hotspot sharing (automatically leaves Airplane Mode when turned on).
pub fn set_hotspot_enabled(enabled: bool) {
    if enabled {
        AIRPLANE_MODE.store(false, Ordering::Relaxed);
    }
    HOTSPOT_ENABLED.store(enabled, Ordering::Relaxed);
}

fn default_saved_wifi() -> Vec<SavedWifiProfile> {
    vec![
        SavedWifiProfile {
            ssid: String::from("Artan-5G"),
            security: String::from("WPA3-SAE"),
            band: String::from("5 GHz"),
            signal_pct: 94,
            autoconnect: true,
        },
        SavedWifiProfile {
            ssid: String::from("Artan-Office"),
            security: String::from("WPA2/WPA3"),
            band: String::from("5 GHz"),
            signal_pct: 85,
            autoconnect: true,
        },
        SavedWifiProfile {
            ssid: String::from("Artan-Guest"),
            security: String::from("WPA2-PSK"),
            band: String::from("2.4 GHz"),
            signal_pct: 74,
            autoconnect: false,
        },
    ]
}

/// Initializes the kernel TCP/IP class subsystem (PCI NIC hardware runs in `/System/Drivers/net_*.artdrv`).
pub fn init() {
    let mut st = NET.lock();
    st.wifi_ssid = String::from("Artan-5G");
    st.wifi_band = String::from("auto");
    st.saved_wifi = default_saved_wifi();
    st.hotspot_ssid = String::from("Artan-Hotspot");
    st.hotspot_password = String::from("ArtanOS2026");
    st.hotspot_band = String::from("5ghz");
    st.hotspot_security = String::from("wpa3");
    st.hotspot_share_from = String::from("ethernet");
    st.hotspot_max_clients = 8;
    st.vpn_profile = String::from("Artan WireGuard");
    st.vpn_protocol = String::from("wireguard");
    st.adapter_name = String::from(crate::constants::DRIVER.NET.FALLBACK_LOOPBACK);
    serial_println!(
        "[NET] TCP/IP stack ready (awaiting /System/Drivers/net_e1000|net_virtio|net_rtl81xx.artdrv)."
    );
}

/// Registers or refreshes link telemetry for an active Ring 3 `.artdrv` NIC driver.
pub fn register_artdrv_nic(
    pid: u64,
    adapter_name: &str,
    mac: [u8; 6],
    link_up: bool,
    speed_mbps: u32,
) {
    let first_bind = {
        let mut st = NET.lock();
        if let Some(nic) = st.nic.as_mut() {
            if nic.owner_pid == pid {
                nic.mac = mac;
                nic.link_up = link_up;
                nic.speed_mbps = speed_mbps;
                if !adapter_name.is_empty() {
                    st.adapter_name = String::from(adapter_name);
                }
                false
            } else {
                // Keep first bound primary NIC active; ignore secondary overwrites while primary lives.
                return;
            }
        } else {
            st.adapter_name = String::from(adapter_name);
            st.nic = Some(ArtDrvNicBridge {
                owner_pid: pid,
                mac,
                link_up,
                speed_mbps,
                tx_queue: VecDeque::new(),
                rx_queue: VecDeque::new(),
                tx_packets: 0,
                rx_packets: 0,
                tx_bytes: 0,
                rx_bytes: 0,
            });
            true
        }
    };
    if first_bind {
        crate::crypto::rng::mix_entropy(&mac);
        serial_println!(
            "[NET] .artdrv NIC bound (PID={}): '{}' MAC={} link={} speed={}Mbps",
            pid,
            adapter_name,
            fmt_mac(mac),
            link_up,
            speed_mbps
        );
        if let Some(rs_frame) = ipv6::on_nic_bound(mac) {
            let _ = send_raw_eth_frame(&rs_frame);
        }
    }
}

/// Enqueues a raw pre-built Ethernet II frame onto the bound `.artdrv` NIC TX queue.
pub fn send_raw_eth_frame(frame: &[u8]) -> Result<(), &'static str> {
    let mut st = NET.lock();
    if let Some(nic) = &mut st.nic {
        nic.enqueue_tx(frame)
    } else {
        Err("No active .artdrv NIC driver bound")
    }
}

/// Allocates the next ephemeral UDP port shared by IPv4 and IPv6 clients.
pub fn alloc_udp_ephemeral_port() -> u16 {
    let mut st = NET.lock();
    let p = st.udp_ephemeral;
    st.udp_ephemeral = if st.udp_ephemeral >= 62_000 {
        50_000
    } else {
        st.udp_ephemeral + 1
    };
    p
}

pub fn register_udp_waiter(local_port: u16) {
    let mut waiters = UDP_WAITERS.lock();
    waiters.retain(|w| w.local_port != local_port);
    waiters.push(UdpWaiter {
        local_port,
        reply: None,
    });
}

pub fn take_udp_waiter_reply(local_port: u16) -> Option<Vec<u8>> {
    let mut waiters = UDP_WAITERS.lock();
    if let Some(pos) = waiters
        .iter()
        .position(|w| w.local_port == local_port && w.reply.is_some())
    {
        waiters.remove(pos).reply
    } else {
        None
    }
}

pub fn cancel_udp_waiter(local_port: u16) {
    UDP_WAITERS.lock().retain(|w| w.local_port != local_port);
}

/// Drains one queued outgoing Ethernet frame into `out` for the bound `.artdrv` NIC driver (`POLL_WORK`).
pub fn poll_artdrv_tx(pid: u64, out: &mut [u8]) -> usize {
    let mut st = NET.lock();
    let Some(nic) = st.nic.as_mut() else {
        return 0;
    };
    if nic.owner_pid != pid {
        return 0;
    }
    let Some(frame) = nic.tx_queue.pop_front() else {
        return 0;
    };
    let n = frame.len().min(out.len());
    out[..n].copy_from_slice(&frame[..n]);
    n
}

/// Accepts one received raw Ethernet frame from the bound `.artdrv` NIC driver (`COMPLETE_WORK`)
/// and immediately dispatches ARP/IPv4/ICMP/DHCP/UDP/TCP protocol handling.
pub fn inject_artdrv_rx(pid: u64, frame: &[u8]) -> bool {
    if frame.is_empty() || frame.len() > 2048 {
        return false;
    }
    {
        let mut st = NET.lock();
        let Some(nic) = st.nic.as_mut() else {
            return false;
        };
        if nic.owner_pid != pid {
            return false;
        }
        if nic.rx_queue.len() >= MAX_ETH_QUEUE {
            let _ = nic.rx_queue.pop_front();
        }
        nic.rx_queue.push_back(frame.to_vec());
        nic.rx_packets = nic.rx_packets.saturating_add(1);
        nic.rx_bytes = nic.rx_bytes.saturating_add(frame.len() as u64);
    }
    poll_rx_all();
    true
}

/// Unbinds the `.artdrv` NIC cleanly when its driver service is stopped, restarted, or crashes.
pub fn on_driver_exit(pid: u64) {
    let mut st = NET.lock();
    if st.nic.as_ref().map(|n| n.owner_pid) == Some(pid) {
        st.nic = None;
        st.adapter_name = String::from(crate::constants::DRIVER.NET.FALLBACK_LOOPBACK);
        st.dhcp_leased = false;
        serial_println!("[NET] .artdrv NIC unbound (PID={}) -> offline.", pid);
    }
}

/// Yields cleanly for one interrupt tick so Ring 3 `.artdrv` NIC drivers can execute DMA TX/RX
/// even when the caller is waiting inside a Ring 0 syscall (`SYS_EXEC_SHELL` / `SYS_NET_OP`).
#[inline]
pub fn wait_io_step() {
    task::set_net_io_waiting(true);
    arch::yield_for_driver_io();
    task::set_net_io_waiting(false);
}

/// Loads persisted network & Wi-Fi preferences from `/Data/System/network.cfg`.
pub fn load_config() {
    let nk = &crate::constants::DRIVER.NET.KEY;
    if let Ok(bytes) = fs::read_file(NET_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            let mut st = NET.lock();
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim();
                    if key == nk.IP {
                        if let Some(ip) = parse_ipv4(v) {
                            st.ip = ip;
                        }
                    } else if key == nk.GATEWAY {
                        if let Some(gw) = parse_ipv4(v) {
                            st.gateway = gw;
                        }
                    } else if key == nk.DNS {
                        if let Some(d) = parse_ipv4(v) {
                            st.dns = d;
                        }
                    } else if key == nk.WIFI_ENABLED {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            st.wifi_enabled = on;
                        }
                    } else if key == nk.WIFI_SSID {
                        st.wifi_ssid = String::from(v.trim());
                    } else if key == nk.WIFI_AUTOCONNECT {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            st.wifi_autoconnect = on;
                        }
                    } else if key == nk.WIFI_RAND_MAC {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            st.wifi_rand_mac = on;
                        }
                    } else if key == nk.WIFI_BAND {
                        let b = v.trim();
                        if !b.is_empty() {
                            st.wifi_band = String::from(b);
                        }
                    } else if key == nk.ETH_METERED {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            st.eth_metered = on;
                        }
                    } else if key == nk.ETH_AUTO_DHCP {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            st.eth_auto_dhcp = on;
                        }
                    } else if key == nk.VPN_ENABLED {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            st.vpn_enabled = on;
                        }
                    } else if key == nk.VPN_PROFILE {
                        let p = v.trim();
                        if !p.is_empty() {
                            st.vpn_profile = String::from(p);
                        }
                    } else if key == nk.VPN_PROTOCOL {
                        let p = v.trim();
                        if !p.is_empty() {
                            st.vpn_protocol = String::from(p);
                        }
                    } else if key == nk.VPN_KILLSWITCH {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            st.vpn_killswitch = on;
                        }
                    } else if key == nk.VPN_AUTOCONNECT {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            st.vpn_autoconnect = on;
                        }
                    } else if key == nk.VPN_DNS_PROTECT {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            st.vpn_dns_protect = on;
                        }
                    } else if key == nk.IPV6_ENABLED {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            ipv6::set_enabled(on);
                        }
                    } else if key == nk.IPV6_SLAAC {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            ipv6::set_slaac_enabled(on);
                        }
                    } else if key == nk.TLS_STRICT_VERIFY {
                        if let Some(on) = crate::constants::parse_bool_flag(v) {
                            st.tls_strict_verify = on;
                        }
                    } else if key == nk.HOTSPOT_SSID {
                        let s = v.trim();
                        if !s.is_empty() {
                            st.hotspot_ssid = String::from(s);
                        }
                    } else if key == nk.HOTSPOT_PASSWORD {
                        st.hotspot_password = String::from(v.trim());
                    } else if key == nk.HOTSPOT_BAND {
                        let b = v.trim();
                        if !b.is_empty() {
                            st.hotspot_band = String::from(b);
                        }
                    } else if key == nk.HOTSPOT_SECURITY {
                        let sec = v.trim();
                        if !sec.is_empty() {
                            st.hotspot_security = String::from(sec);
                        }
                    } else if key == nk.HOTSPOT_SHARE_FROM {
                        let src = v.trim();
                        if !src.is_empty() {
                            st.hotspot_share_from = String::from(src);
                        }
                    } else if key == nk.HOTSPOT_MAX_CLIENTS {
                        if let Ok(n) = v.trim().parse::<u8>() {
                            st.hotspot_max_clients = n.clamp(1, 16);
                        }
                    }
                }
            }
        }
    }

    if let Ok(bytes) = fs::read_file(WIFI_PROFILES_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            let mut loaded: Vec<SavedWifiProfile> = Vec::new();
            for line in text.lines() {
                let s = line.trim();
                if s.is_empty() || s.starts_with('#') {
                    continue;
                }
                let cols: Vec<&str> = s.split('|').collect();
                if cols.len() >= 5 {
                    let ssid = cols[0].trim();
                    if ssid.is_empty() {
                        continue;
                    }
                    loaded.push(SavedWifiProfile {
                        ssid: String::from(ssid),
                        security: String::from(cols[1].trim()),
                        band: String::from(cols[2].trim()),
                        signal_pct: cols[3].trim().parse::<u8>().unwrap_or(85).min(100),
                        autoconnect: cols[4].trim() != "0" && cols[4].trim() != "false",
                    });
                }
            }
            let mut st = NET.lock();
            st.saved_wifi = loaded;
        }
    } else {
        let mut st = NET.lock();
        if st.saved_wifi.is_empty() {
            st.saved_wifi = default_saved_wifi();
        }
        save_wifi_profiles_locked(&st);
    }
}

fn save_wifi_profiles_locked(st: &NetState) {
    let mut body = String::from("# Artan OS Saved Wi-Fi Profiles\n");
    for p in &st.saved_wifi {
        body.push_str(&format!(
            "{}|{}|{}|{}|{}\n",
            p.ssid,
            p.security,
            p.band,
            p.signal_pct,
            if p.autoconnect { 1 } else { 0 }
        ));
    }
    let _ = fs::write_file(WIFI_PROFILES_PATH, body.as_bytes());
}

fn save_config_locked(st: &NetState) {
    let nk = &crate::constants::DRIVER.NET.KEY;
    let band = if st.wifi_band.is_empty() { "auto" } else { st.wifi_band.as_str() };
    let vprof = if st.vpn_profile.is_empty() { "Artan WireGuard" } else { st.vpn_profile.as_str() };
    let vproto = if st.vpn_protocol.is_empty() { "wireguard" } else { st.vpn_protocol.as_str() };
    let hs_ssid = if st.hotspot_ssid.is_empty() { "Artan-Hotspot" } else { st.hotspot_ssid.as_str() };
    let hs_band = if st.hotspot_band.is_empty() { "5ghz" } else { st.hotspot_band.as_str() };
    let hs_sec = if st.hotspot_security.is_empty() { "wpa3" } else { st.hotspot_security.as_str() };
    let hs_src = if st.hotspot_share_from.is_empty() { "ethernet" } else { st.hotspot_share_from.as_str() };
    let body = format!(
        "# Artan OS Network Configuration\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n",
        nk.IP,
        fmt_ip(st.ip),
        nk.GATEWAY,
        fmt_ip(st.gateway),
        nk.DNS,
        fmt_ip(st.dns),
        nk.WIFI_ENABLED,
        st.wifi_enabled,
        nk.WIFI_SSID,
        st.wifi_ssid,
        nk.WIFI_AUTOCONNECT,
        st.wifi_autoconnect,
        nk.WIFI_RAND_MAC,
        st.wifi_rand_mac,
        nk.WIFI_BAND,
        band,
        nk.ETH_METERED,
        st.eth_metered,
        nk.ETH_AUTO_DHCP,
        st.eth_auto_dhcp,
        nk.VPN_ENABLED,
        st.vpn_enabled,
        nk.VPN_PROFILE,
        vprof,
        nk.VPN_PROTOCOL,
        vproto,
        nk.VPN_KILLSWITCH,
        st.vpn_killswitch,
        nk.VPN_AUTOCONNECT,
        st.vpn_autoconnect,
        nk.VPN_DNS_PROTECT,
        st.vpn_dns_protect,
        nk.IPV6_ENABLED,
        ipv6::is_enabled(),
        nk.IPV6_SLAAC,
        ipv6::slaac_enabled(),
        nk.TLS_STRICT_VERIFY,
        st.tls_strict_verify,
        nk.HOTSPOT_SSID,
        hs_ssid,
        nk.HOTSPOT_PASSWORD,
        st.hotspot_password,
        nk.HOTSPOT_BAND,
        hs_band,
        nk.HOTSPOT_SECURITY,
        hs_sec,
        nk.HOTSPOT_SHARE_FROM,
        hs_src,
        nk.HOTSPOT_MAX_CLIENTS,
        st.hotspot_max_clients.clamp(1, 16),
    );
    let _ = fs::write_file(NET_CFG_PATH, body.as_bytes());
}

/// Returns whether strict TLS 1.3 X.509 Root CA chain verification is enabled (default `true`).
#[inline]
pub fn tls_strict_verify() -> bool {
    NET.lock().tls_strict_verify
}

/// Sets strict TLS 1.3 X.509 Root CA chain verification and persists `/Data/System/network.cfg`.
pub fn set_tls_strict_verify(strict: bool) {
    let mut st = NET.lock();
    st.tls_strict_verify = strict;
    save_config_locked(&st);
}

/// Enables or disables the IPv6 protocol stack and persists `/Data/System/network.cfg`.
pub fn set_ipv6_enabled(enabled: bool) {
    ipv6::set_enabled(enabled);
    let st = NET.lock();
    save_config_locked(&st);
}

/// Enables or disables IPv6 SLAAC autoconfiguration and persists `/Data/System/network.cfg`.
pub fn set_ipv6_slaac(enabled: bool) {
    ipv6::set_slaac_enabled(enabled);
    let st = NET.lock();
    save_config_locked(&st);
}

/// Updates the active DNS resolver IPv4 address and persists `/Data/System/network.cfg`.
pub fn set_dns_server(dns: [u8; 4]) {
    let mut st = NET.lock();
    st.dns = dns;
    save_config_locked(&st);
}

/// Toggles Wi-Fi auto-connect preference and persists `/Data/System/network.cfg`.
pub fn set_wifi_autoconnect(enabled: bool) {
    let mut st = NET.lock();
    st.wifi_autoconnect = enabled;
    save_config_locked(&st);
}

/// Toggles Wi-Fi randomized MAC privacy preference and persists `/Data/System/network.cfg`.
pub fn set_wifi_rand_mac(enabled: bool) {
    let mut st = NET.lock();
    st.wifi_rand_mac = enabled;
    save_config_locked(&st);
}

/// Sets preferred Wi-Fi frequency band (`"auto"`, `"5ghz"`, `"2.4ghz"`) and persists config.
pub fn set_wifi_band(band: &str) {
    let norm = match band.trim().to_ascii_lowercase().as_str() {
        "5ghz" | "5g" | "5" => "5ghz",
        "2.4ghz" | "2.4g" | "2.4" | "24ghz" => "2.4ghz",
        _ => "auto",
    };
    let mut st = NET.lock();
    st.wifi_band = String::from(norm);
    save_config_locked(&st);
}

/// Toggles Ethernet metered-connection hint and persists `/Data/System/network.cfg`.
pub fn set_eth_metered(enabled: bool) {
    let mut st = NET.lock();
    st.eth_metered = enabled;
    save_config_locked(&st);
}

/// Toggles Ethernet automatic IPv4 (DHCP) mode and persists `/Data/System/network.cfg`.
pub fn set_eth_auto_dhcp(enabled: bool) {
    let mut st = NET.lock();
    st.eth_auto_dhcp = enabled;
    save_config_locked(&st);
}

/// Enables or disables the active VPN tunnel profile and persists `/Data/System/network.cfg`.
pub fn set_vpn_enabled(enabled: bool) {
    let mut st = NET.lock();
    st.vpn_enabled = enabled;
    save_config_locked(&st);
}

/// Selects and activates a VPN profile and persists `/Data/System/network.cfg`.
pub fn set_vpn_profile(name: &str) {
    let mut st = NET.lock();
    let trimmed = name.trim();
    if !trimmed.is_empty() {
        st.vpn_profile = String::from(trimmed);
    }
    st.vpn_enabled = true;
    save_config_locked(&st);
}

/// Selects the preferred VPN tunnel protocol (`"wireguard"`, `"ikev2"`, `"openvpn"`).
pub fn set_vpn_protocol(proto: &str) {
    let norm = match proto.trim().to_ascii_lowercase().as_str() {
        "ikev2" | "ipsec" => "ikev2",
        "openvpn" | "ovpn" => "openvpn",
        _ => "wireguard",
    };
    let mut st = NET.lock();
    st.vpn_protocol = String::from(norm);
    save_config_locked(&st);
}

/// Toggles VPN Kill Switch protection and persists `/Data/System/network.cfg`.
pub fn set_vpn_killswitch(enabled: bool) {
    let mut st = NET.lock();
    st.vpn_killswitch = enabled;
    save_config_locked(&st);
}

/// Toggles VPN Auto-Connect on startup and persists `/Data/System/network.cfg`.
pub fn set_vpn_autoconnect(enabled: bool) {
    let mut st = NET.lock();
    st.vpn_autoconnect = enabled;
    save_config_locked(&st);
}

/// Toggles VPN DNS Leak Protection and persists `/Data/System/network.cfg`.
pub fn set_vpn_dns_protect(enabled: bool) {
    let mut st = NET.lock();
    st.vpn_dns_protect = enabled;
    save_config_locked(&st);
}

/// Toggles Wi-Fi adapter profile state and persists `/Data/System/network.cfg`.
pub fn set_wifi_enabled(enabled: bool) {
    if enabled {
        AIRPLANE_MODE.store(false, Ordering::Relaxed);
    }
    let mut st = NET.lock();
    st.wifi_enabled = enabled;
    save_config_locked(&st);
}

/// Connects to a Wi-Fi profile SSID, ensures it is saved, enables Wi-Fi, and persists configs.
pub fn connect_wifi_profile(ssid: &str) {
    let clean: String = ssid
        .trim()
        .chars()
        .filter(|&c| c != '|' && c != '\n' && c != '\r')
        .collect();
    if clean.is_empty() {
        return;
    }
    AIRPLANE_MODE.store(false, Ordering::Relaxed);
    let mut st = NET.lock();
    if !st
        .saved_wifi
        .iter()
        .any(|p| p.ssid.eq_ignore_ascii_case(&clean))
    {
        st.saved_wifi.push(SavedWifiProfile {
            ssid: clean.clone(),
            security: String::from("WPA3-SAE"),
            band: String::from("5 GHz"),
            signal_pct: 88,
            autoconnect: true,
        });
        save_wifi_profiles_locked(&st);
    }
    st.wifi_ssid = clean;
    st.wifi_enabled = true;
    save_config_locked(&st);
}

/// Disconnects the current Wi-Fi network without disabling the Wi-Fi radio.
pub fn disconnect_wifi() {
    let mut st = NET.lock();
    st.wifi_ssid.clear();
    save_config_locked(&st);
}

/// Returns all saved Wi-Fi profiles.
pub fn saved_wifi_profiles() -> Vec<SavedWifiProfile> {
    NET.lock().saved_wifi.clone()
}

/// Removes a saved Wi-Fi profile by SSID; disconnects if currently connected to it.
pub fn forget_wifi_profile(ssid: &str) -> bool {
    let clean = ssid.trim();
    if clean.is_empty() {
        return false;
    }
    let mut st = NET.lock();
    let before = st.saved_wifi.len();
    st.saved_wifi.retain(|p| !p.ssid.eq_ignore_ascii_case(clean));
    if st.saved_wifi.len() == before {
        return false;
    }
    if st.wifi_ssid.eq_ignore_ascii_case(clean) {
        st.wifi_ssid.clear();
        save_config_locked(&st);
    }
    save_wifi_profiles_locked(&st);
    true
}

/// Updates the per-profile auto-connect preference and persists `/Data/System/wifi_profiles.cfg`.
pub fn set_wifi_profile_autoconnect(ssid: &str, enabled: bool) -> bool {
    let clean = ssid.trim();
    let mut st = NET.lock();
    if let Some(prof) = st
        .saved_wifi
        .iter_mut()
        .find(|p| p.ssid.eq_ignore_ascii_case(clean))
    {
        prof.autoconnect = enabled;
        save_wifi_profiles_locked(&st);
        return true;
    }
    false
}

/// Saves a new Wi-Fi profile (if absent) and connects to it.
pub fn add_wifi_profile(ssid: &str, security: &str, band: &str) -> bool {
    let clean: String = ssid
        .trim()
        .chars()
        .filter(|&c| c != '|' && c != '\n' && c != '\r')
        .collect();
    if clean.is_empty() {
        return false;
    }
    AIRPLANE_MODE.store(false, Ordering::Relaxed);
    let mut st = NET.lock();
    if !st
        .saved_wifi
        .iter()
        .any(|p| p.ssid.eq_ignore_ascii_case(&clean))
    {
        st.saved_wifi.push(SavedWifiProfile {
            ssid: clean.clone(),
            security: String::from(if security.is_empty() { "WPA3-SAE" } else { security }),
            band: String::from(if band.is_empty() { "5 GHz" } else { band }),
            signal_pct: 90,
            autoconnect: true,
        });
        save_wifi_profiles_locked(&st);
    }
    st.wifi_ssid = clean;
    st.wifi_enabled = true;
    save_config_locked(&st);
    true
}

/// Updates the Mobile Hotspot SSID and persists `/Data/System/network.cfg`.
pub fn set_hotspot_ssid(ssid: &str) {
    let clean: String = ssid
        .trim()
        .chars()
        .filter(|&c| c != '|' && c != '\n' && c != '\r')
        .collect();
    if clean.is_empty() {
        return;
    }
    let mut st = NET.lock();
    st.hotspot_ssid = clean;
    save_config_locked(&st);
}

/// Updates the Mobile Hotspot password and persists `/Data/System/network.cfg`.
pub fn set_hotspot_password(pass: &str) {
    let clean: String = pass
        .trim()
        .chars()
        .filter(|&c| c != '\n' && c != '\r')
        .collect();
    let mut st = NET.lock();
    st.hotspot_password = clean;
    save_config_locked(&st);
}

/// Updates the Mobile Hotspot frequency band (`"2.4ghz"` or `"5ghz"`).
pub fn set_hotspot_band(band: &str) {
    let norm = match band.trim().to_ascii_lowercase().as_str() {
        "2.4" | "2.4ghz" | "24" => "2.4ghz",
        _ => "5ghz",
    };
    let mut st = NET.lock();
    st.hotspot_band = String::from(norm);
    save_config_locked(&st);
}

/// Updates the Mobile Hotspot security mode (`"wpa3"`, `"wpa2"`, or `"open"`).
pub fn set_hotspot_security(sec: &str) {
    let norm = match sec.trim().to_ascii_lowercase().as_str() {
        "wpa2" | "wpa2-psk" => "wpa2",
        "open" | "none" => "open",
        _ => "wpa3",
    };
    let mut st = NET.lock();
    st.hotspot_security = String::from(norm);
    save_config_locked(&st);
}

/// Updates the Mobile Hotspot upstream internet source (`"ethernet"` or `"wifi"`).
pub fn set_hotspot_share_from(src: &str) {
    let norm = match src.trim().to_ascii_lowercase().as_str() {
        "wifi" | "wi-fi" | "wireless" => "wifi",
        _ => "ethernet",
    };
    let mut st = NET.lock();
    st.hotspot_share_from = String::from(norm);
    save_config_locked(&st);
}

/// Updates the maximum connected Hotspot clients (`1..=16`).
pub fn set_hotspot_max_clients(max: u8) {
    let mut st = NET.lock();
    st.hotspot_max_clients = max.clamp(1, 16);
    save_config_locked(&st);
}

#[inline]
pub fn now_ms() -> u64 {
    crate::drivers::apic::hpet_ns() / 1_000_000
}

#[inline]
pub fn local_ip() -> [u8; 4] {
    NET.lock().ip
}

#[inline]
pub fn dns_server() -> [u8; 4] {
    NET.lock().dns
}

/// Returns a thread-safe snapshot of network adapter state and IPv4 configuration.
pub fn snapshot() -> NetSnapshot {
    let st = NET.lock();
    let (hw, link, speed, tx_p, rx_p, tx_b, rx_b) = match &st.nic {
        Some(d) => (
            true,
            d.link_up,
            d.speed_mbps,
            d.tx_packets,
            d.rx_packets,
            d.tx_bytes,
            d.rx_bytes,
        ),
        None => (false, false, 0, 0, 0, 0, 0),
    };
    let snap = NetSnapshot {
        adapter_name: st.adapter_name.clone(),
        hardware_present: hw,
        link_up: link,
        speed_mbps: speed,
        mac: st.mac(),
        ip: st.ip,
        netmask: st.netmask,
        gateway: st.gateway,
        dns: st.dns,
        dhcp_leased: st.dhcp_leased,
        wifi_enabled: st.wifi_enabled,
        wifi_ssid: st.wifi_ssid.clone(),
        wifi_autoconnect: st.wifi_autoconnect,
        wifi_rand_mac: st.wifi_rand_mac,
        wifi_band: if st.wifi_band.is_empty() {
            String::from("auto")
        } else {
            st.wifi_band.clone()
        },
        hotspot_ssid: if st.hotspot_ssid.is_empty() {
            String::from("Artan-Hotspot")
        } else {
            st.hotspot_ssid.clone()
        },
        hotspot_password: st.hotspot_password.clone(),
        hotspot_band: if st.hotspot_band.is_empty() {
            String::from("5ghz")
        } else {
            st.hotspot_band.clone()
        },
        hotspot_security: if st.hotspot_security.is_empty() {
            String::from("wpa3")
        } else {
            st.hotspot_security.clone()
        },
        hotspot_share_from: if st.hotspot_share_from.is_empty() {
            String::from("ethernet")
        } else {
            st.hotspot_share_from.clone()
        },
        hotspot_max_clients: st.hotspot_max_clients.clamp(1, 16),
        eth_metered: st.eth_metered,
        eth_auto_dhcp: st.eth_auto_dhcp,
        vpn_enabled: st.vpn_enabled,
        vpn_profile: if st.vpn_profile.is_empty() {
            String::from("Artan WireGuard")
        } else {
            st.vpn_profile.clone()
        },
        vpn_protocol: if st.vpn_protocol.is_empty() {
            String::from("wireguard")
        } else {
            st.vpn_protocol.clone()
        },
        vpn_killswitch: st.vpn_killswitch,
        vpn_autoconnect: st.vpn_autoconnect,
        vpn_dns_protect: st.vpn_dns_protect,
        tls_strict_verify: st.tls_strict_verify,
        root_ca_count: crate::crypto::x509::root_ca_count(),
        ipv6: ipv6::snapshot(),
        tx_packets: tx_p,
        rx_packets: rx_p,
        tx_bytes: tx_b,
        rx_bytes: rx_b,
        active_tcp_sockets: 0,
    };
    drop(st);
    NetSnapshot {
        active_tcp_sockets: tcp::active_count(),
        ..snap
    }
}

/// Formats an IPv4 address `[a, b, c, d]` as `"a.b.c.d"`.
pub fn fmt_ip(ip: [u8; 4]) -> String {
    format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
}

/// Formats a 6-byte MAC address as `"aa:bb:cc:dd:ee:ff"`.
pub fn fmt_mac(m: [u8; 6]) -> String {
    format!(
        "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
        m[0], m[1], m[2], m[3], m[4], m[5]
    )
}

/// Parses `"a.b.c.d"` into `[u8; 4]`.
pub fn parse_ipv4(s: &str) -> Option<[u8; 4]> {
    let mut out = [0u8; 4];
    let mut parts = s.trim().split('.');
    for slot in &mut out {
        *slot = parts.next()?.parse::<u8>().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(out)
}

/// Computes standard RFC 1071 16-bit one's-complement Internet checksum.
pub fn internet_checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut i = 0;
    while i + 1 < data.len() {
        let w = u16::from_be_bytes([data[i], data[i + 1]]) as u32;
        sum += w;
        i += 2;
    }
    if i < data.len() {
        sum += (data[i] as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// Computes RFC 793 / RFC 768 TCP/UDP checksum including the IPv4 pseudo-header.
pub fn transport_checksum(src_ip: [u8; 4], dst_ip: [u8; 4], proto: u8, payload: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    sum += u16::from_be_bytes([src_ip[0], src_ip[1]]) as u32;
    sum += u16::from_be_bytes([src_ip[2], src_ip[3]]) as u32;
    sum += u16::from_be_bytes([dst_ip[0], dst_ip[1]]) as u32;
    sum += u16::from_be_bytes([dst_ip[2], dst_ip[3]]) as u32;
    sum += proto as u32;
    sum += payload.len() as u32;

    let mut i = 0;
    while i + 1 < payload.len() {
        sum += u16::from_be_bytes([payload[i], payload[i + 1]]) as u32;
        i += 2;
    }
    if i < payload.len() {
        sum += (payload[i] as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

fn build_eth_header(dst: [u8; 6], src: [u8; 6], ethertype: u16) -> [u8; 14] {
    let mut h = [0u8; 14];
    h[0..6].copy_from_slice(&dst);
    h[6..12].copy_from_slice(&src);
    h[12..14].copy_from_slice(&ethertype.to_be_bytes());
    h
}

fn send_arp_request_locked(st: &mut NetState, target_ip: [u8; 4]) -> Result<(), &'static str> {
    let src_mac = st.mac();
    let src_ip = st.ip;
    let mut pkt = vec![0u8; 42];
    pkt[0..14].copy_from_slice(&build_eth_header([0xFF; 6], src_mac, ETH_TYPE_ARP));
    pkt[14..16].copy_from_slice(&1u16.to_be_bytes());
    pkt[16..18].copy_from_slice(&0x0800u16.to_be_bytes());
    pkt[18] = 6;
    pkt[19] = 4;
    pkt[20..22].copy_from_slice(&1u16.to_be_bytes());
    pkt[22..28].copy_from_slice(&src_mac);
    pkt[28..32].copy_from_slice(&src_ip);
    pkt[32..38].copy_from_slice(&[0u8; 6]);
    pkt[38..42].copy_from_slice(&target_ip);
    if let Some(nic) = &mut st.nic {
        nic.enqueue_tx(&pkt)
    } else {
        Err("No active .artdrv NIC driver bound")
    }
}

/// Resolves the next-hop Ethernet MAC address for `target_ip` via ARP cache or live ARP request.
pub fn resolve_next_hop_mac(target_ip: [u8; 4]) -> Result<[u8; 6], &'static str> {
    let next_hop = {
        let st = NET.lock();
        let Some(ref nic) = st.nic else {
            return Err("No active network adapter found (start net_e1000/net_virtio/net_rtl81xx)");
        };
        let same_subnet =
            (0..4).all(|i| (target_ip[i] & st.netmask[i]) == (st.ip[i] & st.netmask[i]));
        if target_ip != [127, 0, 0, 1] {
            if !nic.link_up {
                return Err("Network link is down (offline)");
            }
            if st.ip == [0, 0, 0, 0] {
                return Err("No IPv4 address assigned (offline)");
            }
            if !same_subnet && st.gateway == [0, 0, 0, 0] {
                return Err("No default gateway configured (offline)");
            }
        }
        if same_subnet { target_ip } else { st.gateway }
    };

    if let Some(m) = NET.lock().lookup_arp(next_hop) {
        return Ok(m);
    }

    for _attempt in 0..2 {
        {
            let mut st = NET.lock();
            send_arp_request_locked(&mut st, next_hop)?;
        }
        let deadline = now_ms() + 800;
        while now_ms() < deadline {
            poll_rx_all();
            if let Some(m) = NET.lock().lookup_arp(next_hop) {
                return Ok(m);
            }
            wait_io_step();
        }
    }
    Err("ARP timeout (gateway unreachable)")
}

/// Encapsulates and transmits an IPv4 packet (`proto` = ICMP/TCP/UDP) over the active `.artdrv` NIC.
pub fn send_ipv4_packet(
    dst_ip: [u8; 4],
    dst_mac: [u8; 6],
    proto: u8,
    payload: &[u8],
) -> Result<(), &'static str> {
    let mut st = NET.lock();
    let ip_len = 20 + payload.len();
    if ip_len > 1500 {
        return Err("IPv4 packet exceeds 1500-byte MTU");
    }
    let id = st.ip_id;
    st.ip_id = st.ip_id.wrapping_add(1);
    let src_mac = st.mac();
    let src_ip = st.ip;

    let mut frame = vec![0u8; 14 + ip_len];
    frame[0..14].copy_from_slice(&build_eth_header(dst_mac, src_mac, ETH_TYPE_IPV4));
    let ip = &mut frame[14..34];
    ip[0] = 0x45;
    ip[2..4].copy_from_slice(&(ip_len as u16).to_be_bytes());
    ip[4..6].copy_from_slice(&id.to_be_bytes());
    ip[6..8].copy_from_slice(&0x4000u16.to_be_bytes());
    ip[8] = 64;
    ip[9] = proto;
    ip[12..16].copy_from_slice(&src_ip);
    ip[16..20].copy_from_slice(&dst_ip);
    let csum = internet_checksum(ip);
    ip[10..12].copy_from_slice(&csum.to_be_bytes());
    frame[34..].copy_from_slice(payload);

    if let Some(nic) = &mut st.nic {
        nic.enqueue_tx(&frame)
    } else {
        Err("No active .artdrv NIC driver bound")
    }
}

/// Sends a single UDP datagram to `dst_ip:dst_port` and waits up to `timeout_ms` for one UDP reply.
pub fn udp_exchange(
    dst_ip: [u8; 4],
    dst_port: u16,
    payload: &[u8],
    timeout_ms: u64,
) -> Result<Vec<u8>, &'static str> {
    let dst_mac = resolve_next_hop_mac(dst_ip)?;

    let (local_port, src_ip) = {
        let mut st = NET.lock();
        let p = st.udp_ephemeral;
        st.udp_ephemeral = if st.udp_ephemeral >= 62_000 {
            50_000
        } else {
            st.udp_ephemeral + 1
        };
        (p, st.ip)
    };

    {
        let mut waiters = UDP_WAITERS.lock();
        waiters.retain(|w| w.local_port != local_port);
        waiters.push(UdpWaiter {
            local_port,
            reply: None,
        });
    }

    let udp_len = (8 + payload.len()) as u16;
    let mut udp = vec![0u8; udp_len as usize];
    udp[0..2].copy_from_slice(&local_port.to_be_bytes());
    udp[2..4].copy_from_slice(&dst_port.to_be_bytes());
    udp[4..6].copy_from_slice(&udp_len.to_be_bytes());
    udp[8..].copy_from_slice(payload);
    let csum = transport_checksum(src_ip, dst_ip, IP_PROTO_UDP, &udp);
    udp[6..8].copy_from_slice(&(if csum == 0 { 0xFFFF } else { csum }).to_be_bytes());

    if let Err(e) = send_ipv4_packet(dst_ip, dst_mac, IP_PROTO_UDP, &udp) {
        UDP_WAITERS.lock().retain(|w| w.local_port != local_port);
        return Err(e);
    }

    let deadline = now_ms() + timeout_ms.max(400);
    while now_ms() < deadline {
        poll_rx_all();
        let got = {
            let mut waiters = UDP_WAITERS.lock();
            if let Some(pos) = waiters
                .iter()
                .position(|w| w.local_port == local_port && w.reply.is_some())
            {
                waiters.remove(pos).reply
            } else {
                None
            }
        };
        if let Some(data) = got {
            return Ok(data);
        }
        wait_io_step();
    }

    UDP_WAITERS.lock().retain(|w| w.local_port != local_port);
    Err("UDP reply timeout")
}

fn process_rx_frame_locked(
    st: &mut NetState,
    frame: &[u8],
    udp_inbox: &mut Vec<(u16, Vec<u8>)>,
    tcp_inbox: &mut Vec<([u8; 4], Vec<u8>)>,
) {
    if frame.len() < 14 {
        return;
    }
    let ethertype = u16::from_be_bytes([frame[12], frame[13]]);
    match ethertype {
        ETH_TYPE_ARP if frame.len() >= 42 => {
            let oper = u16::from_be_bytes([frame[20], frame[21]]);
            let mut sha = [0u8; 6];
            sha.copy_from_slice(&frame[22..28]);
            let mut spa = [0u8; 4];
            spa.copy_from_slice(&frame[28..32]);
            let mut tpa = [0u8; 4];
            tpa.copy_from_slice(&frame[38..42]);
            st.insert_arp(spa, sha);

            if oper == 1 && tpa == st.ip {
                let my_mac = st.mac();
                let mut reply = vec![0u8; 42];
                reply[0..14].copy_from_slice(&build_eth_header(sha, my_mac, ETH_TYPE_ARP));
                reply[14..16].copy_from_slice(&1u16.to_be_bytes());
                reply[16..18].copy_from_slice(&0x0800u16.to_be_bytes());
                reply[18] = 6;
                reply[19] = 4;
                reply[20..22].copy_from_slice(&2u16.to_be_bytes());
                reply[22..28].copy_from_slice(&my_mac);
                reply[28..32].copy_from_slice(&st.ip);
                reply[32..38].copy_from_slice(&sha);
                reply[38..42].copy_from_slice(&spa);
                if let Some(nic) = &mut st.nic {
                    let _ = nic.enqueue_tx(&reply);
                }
            }
        }
        ETH_TYPE_IPV4 if frame.len() >= 34 => {
            let ihl = ((frame[14] & 0x0F) as usize) * 4;
            let ip_total = u16::from_be_bytes([frame[14 + 2], frame[14 + 3]]) as usize;
            if ihl < 20 || ip_total < ihl || frame.len() < 14 + ihl {
                return;
            }
            let ip_end = (14 + ip_total).min(frame.len());
            let proto = frame[14 + 9];
            let mut src_ip = [0u8; 4];
            src_ip.copy_from_slice(&frame[14 + 12..14 + 16]);
            let payload = &frame[14 + ihl..ip_end];

            if proto == IP_PROTO_ICMP && payload.len() >= 8 {
                if payload[0] == 0 {
                    let seq = u16::from_be_bytes([payload[6], payload[7]]);
                    st.last_pong = Some((seq, src_ip, now_ms()));
                }
            } else if proto == IP_PROTO_UDP && payload.len() >= 8 {
                let dst_port = u16::from_be_bytes([payload[2], payload[3]]);
                let udp_len = u16::from_be_bytes([payload[4], payload[5]]) as usize;
                let data_end = udp_len.min(payload.len());
                if data_end < 8 {
                    return;
                }
                let udp_data = &payload[8..data_end];

                if dst_port == 68 && udp_data.len() >= 244 && udp_data[0] == 2 {
                    let yiaddr = [udp_data[16], udp_data[17], udp_data[18], udp_data[19]];
                    if yiaddr != [0, 0, 0, 0] {
                        st.ip = yiaddr;
                        st.dhcp_leased = true;
                        if udp_data[236..240] == [99, 130, 83, 99] {
                            let mut idx = 240;
                            while idx + 2 <= udp_data.len() {
                                let opt = udp_data[idx];
                                if opt == 255 {
                                    break;
                                }
                                if opt == 0 {
                                    idx += 1;
                                    continue;
                                }
                                let olen = udp_data[idx + 1] as usize;
                                if idx + 2 + olen > udp_data.len() {
                                    break;
                                }
                                let oval = &udp_data[idx + 2..idx + 2 + olen];
                                match opt {
                                    1 if olen == 4 => st.netmask.copy_from_slice(oval),
                                    3 if olen >= 4 => st.gateway.copy_from_slice(&oval[0..4]),
                                    6 if olen >= 4 => st.dns.copy_from_slice(&oval[0..4]),
                                    _ => {}
                                }
                                idx += 2 + olen;
                            }
                        }
                        save_config_locked(st);
                    }
                } else {
                    udp_inbox.push((dst_port, udp_data.to_vec()));
                }
            } else if proto == IP_PROTO_TCP && payload.len() >= 20 {
                tcp_inbox.push((src_ip, payload.to_vec()));
            }
        }
        ETH_TYPE_IPV6 => {
            let my_mac = st.mac();
            let (reply_opt, udp_opt) = ipv6::on_rx_ipv6_frame(frame, my_mac);
            if let Some(reply) = reply_opt {
                if let Some(nic) = &mut st.nic {
                    let _ = nic.enqueue_tx(&reply);
                }
            }
            if let Some(udp_pkt) = udp_opt {
                udp_inbox.push(udp_pkt);
            }
        }
        _ => {}
    }
}

/// Drains incoming RX frames queued by the active `.artdrv` NIC and dispatches ARP/ICMP/DHCP/UDP/TCP.
pub fn poll_rx_all() {
    let mut udp_inbox: Vec<(u16, Vec<u8>)> = Vec::new();
    let mut tcp_inbox: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    {
        let mut st = NET.lock();
        for _ in 0..32 {
            let frame = match &mut st.nic {
                Some(nic) => nic.rx_queue.pop_front(),
                None => None,
            };
            let Some(pkt) = frame else {
                break;
            };
            process_rx_frame_locked(&mut st, &pkt, &mut udp_inbox, &mut tcp_inbox);
        }
    }

    if !udp_inbox.is_empty() {
        let mut waiters = UDP_WAITERS.lock();
        for (dst_port, data) in udp_inbox {
            if let Some(w) = waiters
                .iter_mut()
                .find(|w| w.local_port == dst_port && w.reply.is_none())
            {
                w.reply = Some(data);
            }
        }
    }

    for (src_ip, seg) in tcp_inbox {
        tcp::on_rx_segment(src_ip, &seg);
    }
}

/// Sends a real UDP DHCP DISCOVER broadcast and waits up to `1500 ms` for a lease offer.
pub fn run_dhcp() -> Result<String, &'static str> {
    {
        let mut st = NET.lock();
        if st.nic.is_none() {
            return Err("No active network adapter found");
        }
        let mac = st.mac();
        let mut dhcp = vec![0u8; 260];
        dhcp[0] = 1;
        dhcp[1] = 1;
        dhcp[2] = 6;
        dhcp[4..8].copy_from_slice(&0xA47A_1801u32.to_be_bytes());
        dhcp[10..12].copy_from_slice(&0x8000u16.to_be_bytes());
        dhcp[28..34].copy_from_slice(&mac);
        dhcp[236..240].copy_from_slice(&[99, 130, 83, 99]);
        dhcp[240..243].copy_from_slice(&[53, 1, 1]);
        dhcp[243..249].copy_from_slice(&[55, 4, 1, 3, 6, 15]);
        dhcp[249] = 255;

        let frame = build_ipv4_udp_frame(
            mac,
            [0xFF; 6],
            [0, 0, 0, 0],
            [255, 255, 255, 255],
            68,
            67,
            &dhcp,
        );
        if let Some(nic) = &mut st.nic {
            nic.enqueue_tx(&frame)?;
        }
    }

    let deadline = now_ms() + 1500;
    while now_ms() < deadline {
        poll_rx_all();
        let snap = snapshot();
        if snap.dhcp_leased {
            serial_println!(
                "[NET] DHCP lease acquired: ip={} gw={} dns={}",
                fmt_ip(snap.ip),
                fmt_ip(snap.gateway),
                fmt_ip(snap.dns)
            );
            return Ok(format!(
                "DHCP OK: IP={} GW={} DNS={}",
                fmt_ip(snap.ip),
                fmt_ip(snap.gateway),
                fmt_ip(snap.dns)
            ));
        }
        wait_io_step();
    }
    let snap = snapshot();
    Ok(format!(
        "Static profile active: IP={} GW={}",
        fmt_ip(snap.ip),
        fmt_ip(snap.gateway)
    ))
}

fn build_ipv4_udp_frame(
    src_mac: [u8; 6],
    dst_mac: [u8; 6],
    src_ip: [u8; 4],
    dst_ip: [u8; 4],
    src_port: u16,
    dst_port: u16,
    payload: &[u8],
) -> Vec<u8> {
    let udp_len = (8 + payload.len()) as u16;
    let ip_len = 20 + udp_len;
    let mut frame = vec![0u8; 14 + ip_len as usize];
    frame[0..14].copy_from_slice(&build_eth_header(dst_mac, src_mac, ETH_TYPE_IPV4));

    let ip = &mut frame[14..34];
    ip[0] = 0x45;
    ip[2..4].copy_from_slice(&ip_len.to_be_bytes());
    ip[4..6].copy_from_slice(&0x1234u16.to_be_bytes());
    ip[8] = 64;
    ip[9] = IP_PROTO_UDP;
    ip[12..16].copy_from_slice(&src_ip);
    ip[16..20].copy_from_slice(&dst_ip);
    let csum = internet_checksum(ip);
    ip[10..12].copy_from_slice(&csum.to_be_bytes());

    let udp = &mut frame[34..42];
    udp[0..2].copy_from_slice(&src_port.to_be_bytes());
    udp[2..4].copy_from_slice(&dst_port.to_be_bytes());
    udp[4..6].copy_from_slice(&udp_len.to_be_bytes());
    udp[6..8].copy_from_slice(&0u16.to_be_bytes());
    frame[42..].copy_from_slice(payload);
    frame
}

/// Sends an ICMP Echo Request (`ping`) to `target_ip`, resolving next-hop MAC via ARP first.
pub fn ping(target_ip: [u8; 4]) -> Result<u64, &'static str> {
    let dst_mac = resolve_next_hop_mac(target_ip)?;
    let start_ms = now_ms();
    let seq = {
        let mut st = NET.lock();
        let seq = st.ping_seq;
        st.ping_seq = st.ping_seq.wrapping_add(1);
        st.last_pong = None;

        let mut icmp = [0u8; 16];
        icmp[0] = 8;
        icmp[4..6].copy_from_slice(&0xA47Au16.to_be_bytes());
        icmp[6..8].copy_from_slice(&seq.to_be_bytes());
        icmp[8..16].copy_from_slice(b"ARTAN-OS");
        let icsum = internet_checksum(&icmp);
        icmp[2..4].copy_from_slice(&icsum.to_be_bytes());

        let ip_len: u16 = 20 + icmp.len() as u16;
        let mut frame = vec![0u8; 14 + ip_len as usize];
        frame[0..14].copy_from_slice(&build_eth_header(dst_mac, st.mac(), ETH_TYPE_IPV4));
        let ip = &mut frame[14..34];
        ip[0] = 0x45;
        ip[2..4].copy_from_slice(&ip_len.to_be_bytes());
        ip[4..6].copy_from_slice(&seq.to_be_bytes());
        ip[8] = 64;
        ip[9] = IP_PROTO_ICMP;
        ip[12..16].copy_from_slice(&st.ip);
        ip[16..20].copy_from_slice(&target_ip);
        let csum = internet_checksum(ip);
        ip[10..12].copy_from_slice(&csum.to_be_bytes());
        frame[34..].copy_from_slice(&icmp);

        if let Some(nic) = &mut st.nic {
            nic.enqueue_tx(&frame)?;
        }
        seq
    };

    let deadline = start_ms + 1500;
    while now_ms() < deadline {
        poll_rx_all();
        if let Some((rseq, rip, r_ms)) = NET.lock().last_pong {
            if rseq == seq && rip == target_ip {
                let ms = r_ms.saturating_sub(start_ms);
                serial_println!(
                    "[NET] ICMP Echo Reply from {} seq={} rtt={}ms",
                    fmt_ip(target_ip),
                    seq,
                    ms
                );
                return Ok(ms);
            }
        }
        wait_io_step();
    }
    Err("ICMP echo timeout")
}
