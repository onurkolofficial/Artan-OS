//! # Pure `#![no_std]` TCP/IP Network Stack & Multi-NIC Subsystem (`kernel/src/drivers/net/mod.rs`)
//!
//! Phase 13A + Phase 18A + Phase 18B networking stack implementing:
//! - Multi-NIC PCI discovery & unified `NicBackend`:
//!   - **Intel `e1000`** (`e1000.rs`, Gigabit DMA)
//!   - **VirtIO-Net** (`virtio_net.rs`, Paravirtualized Split Virtqueues)
//!   - **Realtek `RTL8139` / `RTL8169` / `RTL8168`** (`rtl81xx.rs`, DMA)
//! - Ethernet II, ARP request/reply + cache, IPv4, ICMP Echo (`ping`),
//! - UDP sockets + DHCP client + **RFC 1035 DNS resolver (`dns.rs`)** + **SNTP (`ntp.rs`)**,
//! - **Stateful RFC 793 TCP engine (`tcp.rs`)**,
//! - **TLS 1.3 (`tls.rs`)** & **HTTP/1.1 + HTTPS client (`http.rs`)**,
//! - Persistent IPv4 & Wi-Fi profile config (`/Data/System/network.cfg`).

pub mod dns;
pub mod e1000;
pub mod http;
pub mod ntp;
pub mod rtl81xx;
pub mod tcp;
pub mod tls;
pub mod virtio_net;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::net::e1000::E1000Driver;
use crate::drivers::net::rtl81xx::Rtl81xxDriver;
use crate::drivers::net::virtio_net::VirtioNetDriver;
use crate::drivers::pci::{self, PCI_CLASS_NETWORK};
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const NET_CFG_PATH: &str = crate::constants::PATH.CFG.NETWORK;

const ETH_TYPE_IPV4: u16 = 0x0800;
const ETH_TYPE_ARP: u16 = 0x0806;
const IP_PROTO_ICMP: u8 = 1;
const IP_PROTO_TCP: u8 = 6;
const IP_PROTO_UDP: u8 = 17;

/// Unified bare-metal NIC hardware backend.
enum NicBackend {
    E1000(E1000Driver),
    Virtio(VirtioNetDriver),
    Rtl81xx(Rtl81xxDriver),
}

impl NicBackend {
    fn mac(&self) -> [u8; 6] {
        match self {
            Self::E1000(d) => d.mac,
            Self::Virtio(d) => d.mac,
            Self::Rtl81xx(d) => d.mac,
        }
    }

    fn link_up(&self) -> bool {
        match self {
            Self::E1000(d) => d.link_up(),
            Self::Virtio(d) => d.link_up(),
            Self::Rtl81xx(d) => d.link_up(),
        }
    }

    fn speed_mbps(&self) -> u32 {
        match self {
            Self::E1000(d) => d.speed_mbps(),
            Self::Virtio(d) => d.speed_mbps(),
            Self::Rtl81xx(d) => d.speed_mbps(),
        }
    }

    fn counters(&self) -> (u64, u64, u64, u64) {
        match self {
            Self::E1000(d) => (d.tx_packets, d.rx_packets, d.tx_bytes, d.rx_bytes),
            Self::Virtio(d) => (d.tx_packets, d.rx_packets, d.tx_bytes, d.rx_bytes),
            Self::Rtl81xx(d) => (d.tx_packets, d.rx_packets, d.tx_bytes, d.rx_bytes),
        }
    }

    fn send_frame(&mut self, frame: &[u8]) -> Result<(), &'static str> {
        match self {
            Self::E1000(d) => d.send_frame(frame),
            Self::Virtio(d) => d.send_frame(frame),
            Self::Rtl81xx(d) => d.send_frame(frame),
        }
    }

    fn poll_rx(&mut self) -> Option<Vec<u8>> {
        match self {
            Self::E1000(d) => d.poll_rx(),
            Self::Virtio(d) => d.poll_rx(),
            Self::Rtl81xx(d) => d.poll_rx(),
        }
    }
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
    nic: Option<NicBackend>,
    adapter_name: String,
    ip: [u8; 4],
    netmask: [u8; 4],
    gateway: [u8; 4],
    dns: [u8; 4],
    dhcp_leased: bool,
    wifi_enabled: bool,
    wifi_ssid: String,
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
            .map(|d| d.mac())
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

/// Probes PCI network controllers (`Intel e1000`, `VirtIO-Net`, `Realtek RTL8139/8169`) and initializes the stack.
pub fn init() {
    let devs = pci::enumerate_all();
    let mut st = NET.lock();
    st.wifi_ssid = String::from("Artan-WiFi-5G");

    for dev in devs {
        if dev.class_code != PCI_CLASS_NETWORK {
            continue;
        }
        if st.nic.is_none() {
            if E1000Driver::matches(&dev) {
                match E1000Driver::init(dev) {
                    Ok(drv) => {
                        serial_println!(
                            "[NET] Intel e1000 {:02x}:{:02x}.{} MAC={} link={} speed={}Mbps",
                            dev.bus,
                            dev.device,
                            dev.function,
                            fmt_mac(drv.mac),
                            drv.link_up(),
                            drv.speed_mbps()
                        );
                        st.adapter_name = format!(
                            "Intel e1000 ({:04x}:{:04x})",
                            dev.vendor_id, dev.device_id
                        );
                        st.nic = Some(NicBackend::E1000(drv));
                        continue;
                    }
                    Err(e) => serial_println!("[NET] e1000 init failed: {}", e),
                }
            } else if VirtioNetDriver::matches(&dev) {
                match VirtioNetDriver::init(dev) {
                    Ok(drv) => {
                        serial_println!(
                            "[NET] VirtIO-Net {:02x}:{:02x}.{} MAC={} link={} speed={}Mbps",
                            dev.bus,
                            dev.device,
                            dev.function,
                            fmt_mac(drv.mac),
                            drv.link_up(),
                            drv.speed_mbps()
                        );
                        st.adapter_name = format!(
                            "VirtIO-Net ({:04x}:{:04x})",
                            dev.vendor_id, dev.device_id
                        );
                        st.nic = Some(NicBackend::Virtio(drv));
                        continue;
                    }
                    Err(e) => serial_println!("[NET] VirtIO-Net init failed: {}", e),
                }
            } else if Rtl81xxDriver::matches(&dev) {
                match Rtl81xxDriver::init(dev) {
                    Ok(drv) => {
                        serial_println!(
                            "[NET] {} {:02x}:{:02x}.{} MAC={} link={} speed={}Mbps",
                            drv.variant_name(),
                            dev.bus,
                            dev.device,
                            dev.function,
                            fmt_mac(drv.mac),
                            drv.link_up(),
                            drv.speed_mbps()
                        );
                        st.adapter_name = format!(
                            "{} ({:04x}:{:04x})",
                            drv.variant_name(),
                            dev.vendor_id,
                            dev.device_id
                        );
                        st.nic = Some(NicBackend::Rtl81xx(drv));
                        continue;
                    }
                    Err(e) => serial_println!("[NET] Realtek NIC init failed: {}", e),
                }
            }
        }
        if st.adapter_name.is_empty() {
            st.adapter_name = format!(
                "{} {} ({:04x}:{:04x})",
                dev.vendor_name(),
                dev.class_name(),
                dev.vendor_id,
                dev.device_id
            );
        }
    }

    let mac_seed = st.mac();
    if st.adapter_name.is_empty() {
        st.adapter_name = String::from(crate::constants::DRIVER.NET.FALLBACK_LOOPBACK);
        serial_println!("[NET] No PCI NIC detected; virtual loopback profile ready.");
    }
    drop(st);
    crate::crypto::rng::mix_entropy(&mac_seed);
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
                    }
                }
            }
        }
    }
}

fn save_config_locked(st: &NetState) {
    let nk = &crate::constants::DRIVER.NET.KEY;
    let body = format!(
        "# Artan OS Network Configuration (Phase 18A)\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n",
        nk.IP,
        fmt_ip(st.ip),
        nk.GATEWAY,
        fmt_ip(st.gateway),
        nk.DNS,
        fmt_ip(st.dns),
        nk.WIFI_ENABLED,
        st.wifi_enabled,
        nk.WIFI_SSID,
        st.wifi_ssid
    );
    let _ = fs::write_file(NET_CFG_PATH, body.as_bytes());
}

/// Toggles Wi-Fi adapter profile state and persists `/Data/System/network.cfg`.
pub fn set_wifi_enabled(enabled: bool) {
    let mut st = NET.lock();
    st.wifi_enabled = enabled;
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
        Some(d) => {
            let (tp, rp, tb, rb) = d.counters();
            (true, d.link_up(), d.speed_mbps(), tp, rp, tb, rb)
        }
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
        nic.send_frame(&pkt)
    } else {
        Err("No active NIC hardware")
    }
}

/// Resolves the next-hop Ethernet MAC address for `target_ip` via ARP cache or live ARP request.
pub fn resolve_next_hop_mac(target_ip: [u8; 4]) -> Result<[u8; 6], &'static str> {
    let next_hop = {
        let st = NET.lock();
        if st.nic.is_none() {
            return Err("No active network adapter found");
        }
        let same_subnet =
            (0..4).all(|i| (target_ip[i] & st.netmask[i]) == (st.ip[i] & st.netmask[i]));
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
        let deadline = now_ms() + 600;
        while now_ms() < deadline {
            poll_rx_all();
            if let Some(m) = NET.lock().lookup_arp(next_hop) {
                return Ok(m);
            }
            core::hint::spin_loop();
        }
    }
    Err("ARP timeout (gateway unreachable)")
}

/// Encapsulates and transmits an IPv4 packet (`proto` = ICMP/TCP/UDP) over the active NIC.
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
    ip[6..8].copy_from_slice(&0x4000u16.to_be_bytes()); // DF bit
    ip[8] = 64;
    ip[9] = proto;
    ip[12..16].copy_from_slice(&src_ip);
    ip[16..20].copy_from_slice(&dst_ip);
    let csum = internet_checksum(ip);
    ip[10..12].copy_from_slice(&csum.to_be_bytes());
    frame[34..].copy_from_slice(payload);

    if let Some(nic) = &mut st.nic {
        nic.send_frame(&frame)
    } else {
        Err("No active NIC hardware")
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

    let deadline = now_ms() + timeout_ms.max(200);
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
        core::hint::spin_loop();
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
                    let _ = nic.send_frame(&reply);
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

                // BOOTP / DHCP client port 68 response parsing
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
        _ => {}
    }
}

/// Drains incoming frames from the active NIC and dispatches ARP, ICMP, DHCP, UDP, and TCP packets.
pub fn poll_rx_all() {
    let mut udp_inbox: Vec<(u16, Vec<u8>)> = Vec::new();
    let mut tcp_inbox: Vec<([u8; 4], Vec<u8>)> = Vec::new();
    {
        let mut st = NET.lock();
        for _ in 0..32 {
            let frame = match &mut st.nic {
                Some(nic) => nic.poll_rx(),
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

/// Sends a real UDP DHCP DISCOVER broadcast and waits up to `1200 ms` for a lease offer.
pub fn run_dhcp() -> Result<String, &'static str> {
    {
        let mut st = NET.lock();
        if st.nic.is_none() {
            return Err("No active network adapter found");
        }
        let mac = st.mac();
        let mut dhcp = vec![0u8; 260];
        dhcp[0] = 1; // BOOTREQUEST
        dhcp[1] = 1; // Ethernet
        dhcp[2] = 6; // HLEN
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
            nic.send_frame(&frame)?;
        }
    }

    let deadline = now_ms() + 1200;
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
        core::hint::spin_loop();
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
            nic.send_frame(&frame)?;
        }
        seq
    };

    let deadline = start_ms + 1200;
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
        core::hint::spin_loop();
    }
    Err("ICMP echo timeout")
}
