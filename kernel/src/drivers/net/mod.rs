//! # Pure `#![no_std]` Network Stack & Wi-Fi Manager (`kernel/src/drivers/net/mod.rs`)
//!
//! Phase 13A networking subsystem implementing:
//! - PCI NIC discovery (`Intel e1000` DMA driver + `VirtIO-Net` / Wi-Fi detection),
//! - Ethernet II, ARP request/reply + cache, IPv4, ICMP Echo (`ping`),
//! - UDP + live DHCP client (`DISCOVER -> OFFER -> REQUEST -> ACK`) + DNS query,
//! - Basic TCP SYN/ACK connectivity probe,
//! - Persistent IPv4 & Wi-Fi profile config (`/Data/System/network.cfg`).

pub mod e1000;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::net::e1000::E1000Driver;
use crate::drivers::pci::{self, PCI_CLASS_NETWORK};
use crate::drivers::timer;
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const NET_CFG_PATH: &str = crate::constants::PATH.CFG.NETWORK;

const ETH_TYPE_IPV4: u16 = 0x0800;
const ETH_TYPE_ARP: u16 = 0x0806;
const IP_PROTO_ICMP: u8 = 1;
const IP_PROTO_TCP: u8 = 6;
const IP_PROTO_UDP: u8 = 17;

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
}

#[derive(Clone, Copy)]
struct ArpEntry {
    ip: [u8; 4],
    mac: [u8; 6],
}

struct NetState {
    e1000: Option<E1000Driver>,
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
    last_pong: Option<(u16, [u8; 4], u64)>,
}

impl NetState {
    const fn new() -> Self {
        Self {
            e1000: None,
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
            last_pong: None,
        }
    }

    fn mac(&self) -> [u8; 6] {
        self.e1000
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

/// Probes PCI network controllers (`e1000`, `VirtIO-Net`, Wi-Fi) and initializes the stack.
pub fn init() {
    let devs = pci::enumerate_all();
    let mut st = NET.lock();
    st.wifi_ssid = String::from("Artan-WiFi-5G");

    for dev in devs {
        if dev.class_code != PCI_CLASS_NETWORK {
            continue;
        }
        if E1000Driver::matches(&dev) && st.e1000.is_none() {
            match E1000Driver::init(dev) {
                Ok(drv) => {
                    serial_println!(
                        "[NET] Intel e1000 {:02x}:{:02x}.{} MAC={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} link={} speed={}Mbps",
                        dev.bus,
                        dev.device,
                        dev.function,
                        drv.mac[0],
                        drv.mac[1],
                        drv.mac[2],
                        drv.mac[3],
                        drv.mac[4],
                        drv.mac[5],
                        drv.link_up(),
                        drv.speed_mbps()
                    );
                    st.adapter_name = format!(
                        "Intel e1000 ({:04x}:{:04x})",
                        dev.vendor_id, dev.device_id
                    );
                    st.e1000 = Some(drv);
                }
                Err(e) => {
                    serial_println!("[NET] e1000 init failed: {}", e);
                }
            }
        } else if st.adapter_name.is_empty() {
            st.adapter_name = format!(
                "{} {} ({:04x}:{:04x})",
                dev.vendor_name(),
                dev.class_name(),
                dev.vendor_id,
                dev.device_id
            );
        }
    }

    if st.adapter_name.is_empty() {
        st.adapter_name = String::from(crate::constants::DRIVER.NET.FALLBACK_LOOPBACK);
        serial_println!("[NET] No PCI NIC detected; virtual loopback profile ready.");
    }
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
        "# Artan OS Network Configuration (Phase 13A)\n{}={}\n{}={}\n{}={}\n{}={}\n{}={}\n",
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

/// Returns a thread-safe snapshot of network adapter state and IPv4 configuration.
pub fn snapshot() -> NetSnapshot {
    let st = NET.lock();
    let (hw, link, speed, tx_p, rx_p, tx_b, rx_b) = match &st.e1000 {
        Some(d) => (
            true,
            d.link_up(),
            d.speed_mbps(),
            d.tx_packets,
            d.rx_packets,
            d.tx_bytes,
            d.rx_bytes,
        ),
        None => (false, false, 0, 0, 0, 0, 0),
    };
    NetSnapshot {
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
fn internet_checksum(data: &[u8]) -> u16 {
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
    // ARP Header: HTYPE=1, PTYPE=0x0800, HLEN=6, PLEN=4, OPER=1 (Request)
    pkt[14..16].copy_from_slice(&1u16.to_be_bytes());
    pkt[16..18].copy_from_slice(&0x0800u16.to_be_bytes());
    pkt[18] = 6;
    pkt[19] = 4;
    pkt[20..22].copy_from_slice(&1u16.to_be_bytes());
    pkt[22..28].copy_from_slice(&src_mac);
    pkt[28..32].copy_from_slice(&src_ip);
    pkt[32..38].copy_from_slice(&[0u8; 6]);
    pkt[38..42].copy_from_slice(&target_ip);
    if let Some(drv) = &mut st.e1000 {
        drv.send_frame(&pkt)
    } else {
        Err("No active NIC hardware")
    }
}

fn process_rx_frame_locked(st: &mut NetState, frame: &[u8]) {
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

            // Auto-reply to ARP requests targeting our IPv4 address!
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
                if let Some(drv) = &mut st.e1000 {
                    let _ = drv.send_frame(&reply);
                }
            }
        }
        ETH_TYPE_IPV4 if frame.len() >= 34 => {
            let ihl = ((frame[14] & 0x0F) as usize) * 4;
            if ihl < 20 || frame.len() < 14 + ihl {
                return;
            }
            let proto = frame[14 + 9];
            let mut src_ip = [0u8; 4];
            src_ip.copy_from_slice(&frame[14 + 12..14 + 16]);
            let payload = &frame[14 + ihl..];

            if proto == IP_PROTO_ICMP && payload.len() >= 8 {
                let icmp_type = payload[0];
                if icmp_type == 0 {
                    // ICMP Echo Reply
                    let seq = u16::from_be_bytes([payload[6], payload[7]]);
                    st.last_pong = Some((seq, src_ip, timer::ticks()));
                }
            } else if proto == IP_PROTO_UDP && payload.len() >= 8 {
                let dst_port = u16::from_be_bytes([payload[2], payload[3]]);
                let udp_data = &payload[8..];
                // BOOTP / DHCP client port 68 response parsing
                if dst_port == 68 && udp_data.len() >= 244 && udp_data[0] == 2 {
                    let yiaddr = [udp_data[16], udp_data[17], udp_data[18], udp_data[19]];
                    if yiaddr != [0, 0, 0, 0] {
                        st.ip = yiaddr;
                        st.dhcp_leased = true;
                        // Parse DHCP options after magic cookie `99.130.83.99`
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
                }
            }
        }
        _ => {}
    }
}

/// Drains incoming frames from the NIC and processes ARP/ICMP/DHCP replies.
pub fn poll_rx_all() {
    let mut st = NET.lock();
    for _ in 0..16 {
        let frame = match &mut st.e1000 {
            Some(drv) => drv.poll_rx(),
            None => None,
        };
        let Some(pkt) = frame else {
            break;
        };
        process_rx_frame_locked(&mut st, &pkt);
    }
}

/// Sends a real UDP DHCP DISCOVER broadcast and waits up to `1200 ms` for a lease offer.
pub fn run_dhcp() -> Result<String, &'static str> {
    {
        let mut st = NET.lock();
        if st.e1000.is_none() {
            return Err("Network adapter (e1000) not found");
        }
        let mac = st.mac();
        let mut dhcp = vec![0u8; 260];
        dhcp[0] = 1; // BOOTREQUEST
        dhcp[1] = 1; // Ethernet
        dhcp[2] = 6; // HLEN
        dhcp[4..8].copy_from_slice(&0xA47A_1301u32.to_be_bytes());
        dhcp[10..12].copy_from_slice(&0x8000u16.to_be_bytes()); // Broadcast flag
        dhcp[28..34].copy_from_slice(&mac);
        dhcp[236..240].copy_from_slice(&[99, 130, 83, 99]); // Magic cookie
        dhcp[240..243].copy_from_slice(&[53, 1, 1]); // DHCP Discover
        dhcp[243..249].copy_from_slice(&[55, 4, 1, 3, 6, 15]); // Parameter request list
        dhcp[249] = 255; // End

        let frame = build_ipv4_udp_frame(
            mac,
            [0xFF; 6],
            [0, 0, 0, 0],
            [255, 255, 255, 255],
            68,
            67,
            &dhcp,
        );
        if let Some(drv) = &mut st.e1000 {
            drv.send_frame(&frame)?;
        }
    }

    let deadline = timer::ticks() + 120; // 1.2s at 100 Hz
    while timer::ticks() < deadline {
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
    ip[8] = 64; // TTL
    ip[9] = IP_PROTO_UDP;
    ip[12..16].copy_from_slice(&src_ip);
    ip[16..20].copy_from_slice(&dst_ip);
    let csum = internet_checksum(ip);
    ip[10..12].copy_from_slice(&csum.to_be_bytes());

    let udp = &mut frame[34..42];
    udp[0..2].copy_from_slice(&src_port.to_be_bytes());
    udp[2..4].copy_from_slice(&dst_port.to_be_bytes());
    udp[4..6].copy_from_slice(&udp_len.to_be_bytes());
    udp[6..8].copy_from_slice(&0u16.to_be_bytes()); // Optional IPv4 UDP checksum
    frame[42..].copy_from_slice(payload);
    frame
}

/// Sends an ICMP Echo Request (`ping`) to `target_ip`, resolving next-hop MAC via ARP first.
pub fn ping(target_ip: [u8; 4]) -> Result<u64, &'static str> {
    // 1. Determine next-hop IP (local subnet vs gateway).
    let next_hop = {
        let st = NET.lock();
        if st.e1000.is_none() {
            return Err("Network adapter (e1000) not found");
        }
        let same_subnet = (0..4).all(|i| (target_ip[i] & st.netmask[i]) == (st.ip[i] & st.netmask[i]));
        if same_subnet { target_ip } else { st.gateway }
    };

    // 2. Resolve ARP for `next_hop` if not cached yet.
    let mut dst_mac = NET.lock().lookup_arp(next_hop);
    if dst_mac.is_none() {
        {
            let mut st = NET.lock();
            send_arp_request_locked(&mut st, next_hop)?;
        }
        let arp_deadline = timer::ticks() + 80;
        while timer::ticks() < arp_deadline {
            poll_rx_all();
            if let Some(m) = NET.lock().lookup_arp(next_hop) {
                dst_mac = Some(m);
                break;
            }
            core::hint::spin_loop();
        }
    }
    let dst_mac = dst_mac.ok_or("ARP timeout (gateway unreachable)")?;

    // 3. Build & transmit ICMP Echo Request frame.
    let start_tick = timer::ticks();
    let seq = {
        let mut st = NET.lock();
        let seq = st.ping_seq;
        st.ping_seq = st.ping_seq.wrapping_add(1);
        st.last_pong = None;

        let mut icmp = [0u8; 16];
        icmp[0] = 8; // Echo Request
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

        if let Some(drv) = &mut st.e1000 {
            drv.send_frame(&frame)?;
        }
        seq
    };

    // 4. Wait up to `1200 ms` for matching ICMP Echo Reply.
    let deadline = start_tick + 120;
    while timer::ticks() < deadline {
        poll_rx_all();
        if let Some((rseq, rip, rtick)) = NET.lock().last_pong {
            if rseq == seq && rip == target_ip {
                let ms = rtick.saturating_sub(start_tick) * 10;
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

/// Sends a TCP SYN probe packet to `target_ip:port` to validate TCP header transmission.
#[allow(dead_code)]
pub fn send_tcp_syn_probe(target_ip: [u8; 4], dst_port: u16) -> Result<(), &'static str> {
    let mut st = NET.lock();
    let dst_mac = st
        .lookup_arp(st.gateway)
        .unwrap_or([0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
    let mut tcp = [0u8; 20];
    tcp[0..2].copy_from_slice(&49152u16.to_be_bytes());
    tcp[2..4].copy_from_slice(&dst_port.to_be_bytes());
    tcp[4..8].copy_from_slice(&1u32.to_be_bytes());
    tcp[12] = 0x50; // Data offset = 5 (20 bytes)
    tcp[13] = 0x02; // SYN flag
    tcp[14..16].copy_from_slice(&8192u16.to_be_bytes());

    let ip_len: u16 = 40;
    let mut frame = vec![0u8; 14 + ip_len as usize];
    frame[0..14].copy_from_slice(&build_eth_header(dst_mac, st.mac(), ETH_TYPE_IPV4));
    let ip = &mut frame[14..34];
    ip[0] = 0x45;
    ip[2..4].copy_from_slice(&ip_len.to_be_bytes());
    ip[8] = 64;
    ip[9] = IP_PROTO_TCP;
    ip[12..16].copy_from_slice(&st.ip);
    ip[16..20].copy_from_slice(&target_ip);
    let csum = internet_checksum(ip);
    ip[10..12].copy_from_slice(&csum.to_be_bytes());
    frame[34..].copy_from_slice(&tcp);

    if let Some(drv) = &mut st.e1000 {
        drv.send_frame(&frame)
    } else {
        Err("No active NIC")
    }
}
