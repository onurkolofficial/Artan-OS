//! # Pure `#![no_std]` IPv6 Stack — NDP, SLAAC & ICMPv6 (`kernel/src/drivers/net/ipv6.rs`)
//!
//! Zero-dependency RFC 8200 / RFC 4443 / RFC 4861 / RFC 4862 / RFC 8106 IPv6 protocol stack:
//! - Deterministic EUI-64 link-local addressing (`fe80::/64`) derived from the bound `.artdrv` NIC MAC,
//! - Canonical RFC 5952 IPv6 address formatter & parser (supporting `::` zero compression),
//! - ICMPv6 Neighbor Discovery Protocol (`RS 133`, `RA 134`, `NS 135`, `NA 136`, Hop Limit `255`),
//! - Stateless Address Autoconfiguration (**SLAAC**) from Router Advertisements (Prefix Info + RDNSS + MTU),
//! - ICMPv6 Echo Request/Reply (`ping6`) and IPv6 UDP datagram exchange (RDNSS `AAAA` queries).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::net;
use crate::serial_println;
use crate::sync::IrqSpinLock;

pub const ETH_TYPE_IPV6: u16 = 0x86DD;
pub const IP_PROTO_UDP: u8 = 17;
pub const IP_PROTO_ICMPV6: u8 = 58;

const ICMPV6_ECHO_REQ: u8 = 128;
const ICMPV6_ECHO_REP: u8 = 129;
const ICMPV6_RS: u8 = 133;
const ICMPV6_RA: u8 = 134;
const ICMPV6_NS: u8 = 135;
const ICMPV6_NA: u8 = 136;

/// All-Nodes link-local multicast (`ff02::1`).
pub const ALL_NODES_MCAST: [u8; 16] = [0xff, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
/// All-Routers link-local multicast (`ff02::2`).
pub const ALL_ROUTERS_MCAST: [u8; 16] = [0xff, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2];

#[derive(Clone, Copy)]
struct NdpEntry {
    ip: [u8; 16],
    mac: [u8; 6],
    updated_ms: u64,
}

#[derive(Debug, Clone)]
pub struct Ipv6Snapshot {
    pub enabled: bool,
    pub slaac_enabled: bool,
    pub slaac_configured: bool,
    pub link_local: [u8; 16],
    pub global_ip: Option<[u8; 16]>,
    pub prefix_len: u8,
    pub gateway: Option<[u8; 16]>,
    pub dns: Option<[u8; 16]>,
    pub mtu: u32,
    pub ndp_count: usize,
    pub tx_packets: u64,
    pub rx_packets: u64,
}

struct Ipv6State {
    enabled: bool,
    slaac_enabled: bool,
    slaac_configured: bool,
    link_local: [u8; 16],
    global_ip: Option<[u8; 16]>,
    prefix_len: u8,
    gateway: Option<[u8; 16]>,
    dns: Option<[u8; 16]>,
    mtu: u32,
    ndp_cache: Vec<NdpEntry>,
    ping6_seq: u16,
    last_pong6: Option<(u16, [u8; 16], u64)>,
    tx_packets: u64,
    rx_packets: u64,
}

impl Ipv6State {
    const fn new() -> Self {
        Self {
            enabled: true,
            slaac_enabled: true,
            slaac_configured: false,
            link_local: [0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0x50, 0x54, 0x00, 0xff, 0xfe, 0xa4, 0x7a, 0x01],
            global_ip: None,
            prefix_len: 64,
            gateway: None,
            dns: None,
            mtu: 1500,
            ndp_cache: Vec::new(),
            ping6_seq: 1,
            last_pong6: None,
            tx_packets: 0,
            rx_packets: 0,
        }
    }

    fn insert_ndp(&mut self, ip: [u8; 16], mac: [u8; 6]) {
        if mac == [0; 6] || (mac[0] & 1) != 0 {
            return;
        }
        let now = net::now_ms();
        if let Some(ent) = self.ndp_cache.iter_mut().find(|e| e.ip == ip) {
            ent.mac = mac;
            ent.updated_ms = now;
        } else {
            if self.ndp_cache.len() >= 32 {
                self.ndp_cache.remove(0);
            }
            self.ndp_cache.push(NdpEntry {
                ip,
                mac,
                updated_ms: now,
            });
        }
    }

    fn lookup_ndp(&self, ip: [u8; 16]) -> Option<[u8; 6]> {
        self.ndp_cache.iter().find(|e| e.ip == ip).map(|e| e.mac)
    }

    fn matches_local(&self, ip: [u8; 16]) -> bool {
        ip == self.link_local || self.global_ip == Some(ip)
    }

    fn src_ip_for(&self, dst: [u8; 16]) -> [u8; 16] {
        // Use link-local for fe80::/10 or link-local multicast ff02::/16; otherwise prefer global SLAAC IP.
        if (dst[0] == 0xfe && (dst[1] & 0xc0) == 0x80) || (dst[0] == 0xff && (dst[1] & 0x0f) == 0x02)
        {
            self.link_local
        } else {
            self.global_ip.unwrap_or(self.link_local)
        }
    }
}

static IPV6: IrqSpinLock<Ipv6State> = IrqSpinLock::new(Ipv6State::new());

// ============================================================================
// Addressing, RFC 5952 Formatting/Parsing & Checksums
// ============================================================================

/// Generates an RFC 4291 EUI-64 link-local IPv6 address (`fe80::/64`) from a 48-bit MAC.
pub fn eui64_link_local(mac: [u8; 6]) -> [u8; 16] {
    [
        0xfe,
        0x80,
        0,
        0,
        0,
        0,
        0,
        0,
        mac[0] ^ 0x02,
        mac[1],
        mac[2],
        0xff,
        0xfe,
        mac[3],
        mac[4],
        mac[5],
    ]
}

/// Combines a 64-bit RA prefix with an EUI-64 interface identifier.
pub fn make_slaac_global(prefix8: [u8; 8], mac: [u8; 6]) -> [u8; 16] {
    [
        prefix8[0],
        prefix8[1],
        prefix8[2],
        prefix8[3],
        prefix8[4],
        prefix8[5],
        prefix8[6],
        prefix8[7],
        mac[0] ^ 0x02,
        mac[1],
        mac[2],
        0xff,
        0xfe,
        mac[3],
        mac[4],
        mac[5],
    ]
}

/// Computes the solicited-node multicast address `ff02::1:ffXX:XXXX` (RFC 4291 §2.7.1).
pub fn solicited_node_multicast(ip: [u8; 16]) -> [u8; 16] {
    [
        0xff, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0xff, ip[13], ip[14], ip[15],
    ]
}

/// Maps an IPv6 multicast address to its RFC 2464 Ethernet multicast MAC (`33:33:xx:xx:xx:xx`).
pub fn multicast_mac(ip: [u8; 16]) -> [u8; 6] {
    [0x33, 0x33, ip[12], ip[13], ip[14], ip[15]]
}

/// Formats an IPv6 address in canonical RFC 5952 compressed lowercase hexadecimal notation.
pub fn fmt_ipv6(ip: [u8; 16]) -> String {
    let mut segs = [0u16; 8];
    for i in 0..8 {
        segs[i] = u16::from_be_bytes([ip[i * 2], ip[i * 2 + 1]]);
    }

    // Locate longest consecutive run of zeros (length >= 2)
    let mut best_start = 8usize;
    let mut best_len = 0usize;
    let mut cur_start = 0usize;
    let mut cur_len = 0usize;
    for i in 0..8 {
        if segs[i] == 0 {
            if cur_len == 0 {
                cur_start = i;
            }
            cur_len += 1;
            if cur_len > best_len && cur_len >= 2 {
                best_start = cur_start;
                best_len = cur_len;
            }
        } else {
            cur_len = 0;
        }
    }

    let mut out = String::new();
    let mut i = 0usize;
    while i < 8 {
        if i == best_start {
            out.push_str("::");
            i += best_len;
            continue;
        }
        if i > 0 && !(best_len > 0 && i == best_start + best_len) {
            out.push(':');
        }
        out.push_str(&format!("{:x}", segs[i]));
        i += 1;
    }
    out
}

/// Parses an IPv6 literal string (supporting `::` zero compression and optional `[...]`).
pub fn parse_ipv6(raw: &str) -> Option<[u8; 16]> {
    let s = raw.trim().trim_matches(|c| c == '[' || c == ']');
    if s.is_empty() || !s.contains(':') {
        return None;
    }
    // Strip optional zone ID (e.g. `fe80::2%eth0`)
    let s = s.split('%').next().unwrap_or(s);

    let parse_group = |g: &str| -> Option<u16> {
        if g.is_empty() || g.len() > 4 {
            return None;
        }
        u16::from_str_radix(g, 16).ok()
    };

    let mut segs = [0u16; 8];
    if let Some((left, right)) = s.split_once("::") {
        if right.contains("::") {
            return None;
        }
        let mut lvals = Vec::new();
        if !left.is_empty() {
            for part in left.split(':') {
                lvals.push(parse_group(part)?);
            }
        }
        let mut rvals = Vec::new();
        if !right.is_empty() {
            for part in right.split(':') {
                rvals.push(parse_group(part)?);
            }
        }
        if lvals.len() + rvals.len() > 7 {
            return None;
        }
        for (i, &v) in lvals.iter().enumerate() {
            segs[i] = v;
        }
        let rstart = 8 - rvals.len();
        for (i, &v) in rvals.iter().enumerate() {
            segs[rstart + i] = v;
        }
    } else {
        let mut idx = 0usize;
        for part in s.split(':') {
            if idx >= 8 {
                return None;
            }
            segs[idx] = parse_group(part)?;
            idx += 1;
        }
        if idx != 8 {
            return None;
        }
    }

    let mut out = [0u8; 16];
    for i in 0..8 {
        let b = segs[i].to_be_bytes();
        out[i * 2] = b[0];
        out[i * 2 + 1] = b[1];
    }
    Some(out)
}

/// Computes the RFC 8200 §8.1 upper-layer checksum (IPv6 pseudo-header + payload).
pub fn ipv6_checksum(src: [u8; 16], dst: [u8; 16], next_hdr: u8, payload: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for i in 0..8 {
        sum += u16::from_be_bytes([src[i * 2], src[i * 2 + 1]]) as u32;
        sum += u16::from_be_bytes([dst[i * 2], dst[i * 2 + 1]]) as u32;
    }
    let plen = payload.len() as u32;
    sum += (plen >> 16) & 0xFFFF;
    sum += plen & 0xFFFF;
    sum += next_hdr as u32;

    let mut i = 0usize;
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

fn build_ipv6_frame(
    src_mac: [u8; 6],
    dst_mac: [u8; 6],
    src_ip: [u8; 16],
    dst_ip: [u8; 16],
    next_hdr: u8,
    hop_limit: u8,
    payload: &[u8],
) -> Vec<u8> {
    let mut frame = vec![0u8; 14 + 40 + payload.len()];
    frame[0..6].copy_from_slice(&dst_mac);
    frame[6..12].copy_from_slice(&src_mac);
    frame[12..14].copy_from_slice(&ETH_TYPE_IPV6.to_be_bytes());

    let ip = &mut frame[14..54];
    ip[0] = 0x60; // Version 6
    ip[4..6].copy_from_slice(&(payload.len() as u16).to_be_bytes());
    ip[6] = next_hdr;
    ip[7] = hop_limit;
    ip[8..24].copy_from_slice(&src_ip);
    ip[24..40].copy_from_slice(&dst_ip);
    frame[54..].copy_from_slice(payload);
    frame
}

fn build_rs_frame(src_mac: [u8; 6], link_local: [u8; 16]) -> Vec<u8> {
    // ICMPv6 Router Solicitation (Type 133, Code 0) + Option 1 (Source Link-Layer Address)
    let mut icmp = [0u8; 16];
    icmp[0] = ICMPV6_RS;
    icmp[8] = 1; // Option Type = Source Link-Layer Address
    icmp[9] = 1; // Length = 1 (8 bytes)
    icmp[10..16].copy_from_slice(&src_mac);
    let csum = ipv6_checksum(link_local, ALL_ROUTERS_MCAST, IP_PROTO_ICMPV6, &icmp);
    icmp[2..4].copy_from_slice(&csum.to_be_bytes());

    build_ipv6_frame(
        src_mac,
        multicast_mac(ALL_ROUTERS_MCAST),
        link_local,
        ALL_ROUTERS_MCAST,
        IP_PROTO_ICMPV6,
        255, // RFC 4861 requires Hop Limit 255
        &icmp,
    )
}

fn build_ns_frame(src_mac: [u8; 6], src_ip: [u8; 16], target_ip: [u8; 16]) -> Vec<u8> {
    let dst_ip = solicited_node_multicast(target_ip);
    let mut icmp = [0u8; 32];
    icmp[0] = ICMPV6_NS;
    icmp[8..24].copy_from_slice(&target_ip);
    icmp[24] = 1; // Source Link-Layer Address
    icmp[25] = 1; // 8 bytes
    icmp[26..32].copy_from_slice(&src_mac);
    let csum = ipv6_checksum(src_ip, dst_ip, IP_PROTO_ICMPV6, &icmp);
    icmp[2..4].copy_from_slice(&csum.to_be_bytes());

    build_ipv6_frame(
        src_mac,
        multicast_mac(dst_ip),
        src_ip,
        dst_ip,
        IP_PROTO_ICMPV6,
        255,
        &icmp,
    )
}

// ============================================================================
// Public Config, Telemetry & Lifecycle
// ============================================================================

pub fn is_enabled() -> bool {
    IPV6.lock().enabled
}

pub fn set_enabled(enabled: bool) {
    IPV6.lock().enabled = enabled;
}

pub fn slaac_enabled() -> bool {
    IPV6.lock().slaac_enabled
}

pub fn set_slaac_enabled(enabled: bool) {
    IPV6.lock().slaac_enabled = enabled;
}

pub fn snapshot() -> Ipv6Snapshot {
    let st = IPV6.lock();
    Ipv6Snapshot {
        enabled: st.enabled,
        slaac_enabled: st.slaac_enabled,
        slaac_configured: st.slaac_configured,
        link_local: st.link_local,
        global_ip: st.global_ip,
        prefix_len: st.prefix_len,
        gateway: st.gateway,
        dns: st.dns,
        mtu: st.mtu,
        ndp_count: st.ndp_cache.len(),
        tx_packets: st.tx_packets,
        rx_packets: st.rx_packets,
    }
}

pub fn ndp_table() -> Vec<([u8; 16], [u8; 6])> {
    IPV6.lock().ndp_cache.iter().map(|e| (e.ip, e.mac)).collect()
}

/// Called when a Ring 3 `.artdrv` NIC binds: derives EUI-64 link-local and returns an initial RS frame.
pub fn on_nic_bound(mac: [u8; 6]) -> Option<Vec<u8>> {
    let ll = eui64_link_local(mac);
    let (enabled, slaac) = {
        let mut st = IPV6.lock();
        st.link_local = ll;
        st.global_ip = None;
        st.gateway = None;
        st.dns = None;
        st.slaac_configured = false;
        st.ndp_cache.clear();
        if st.enabled && st.slaac_enabled {
            st.tx_packets = st.tx_packets.saturating_add(1);
        }
        (st.enabled, st.slaac_enabled)
    };
    serial_println!("[NET6] IPv6 stack ready (link-local={})", fmt_ipv6(ll));
    if enabled && slaac {
        Some(build_rs_frame(mac, ll))
    } else {
        None
    }
}

/// Processes a single incoming IPv6 Ethernet frame (`EtherType 0x86DD`).
/// Returns `(optional_tx_reply_frame, optional_udp_payload)` to keep lock ordering clean.
pub fn on_rx_ipv6_frame(frame: &[u8], my_mac: [u8; 6]) -> (Option<Vec<u8>>, Option<(u16, Vec<u8>)>) {
    if frame.len() < 14 + 40 {
        return (None, None);
    }
    let ip = &frame[14..54];
    if (ip[0] >> 4) != 6 {
        return (None, None);
    }
    let payload_len = u16::from_be_bytes([ip[4], ip[5]]) as usize;
    let next_hdr = ip[6];
    let hop_limit = ip[7];
    if 54 + payload_len > frame.len() {
        return (None, None);
    }
    let mut src_ip = [0u8; 16];
    let mut dst_ip = [0u8; 16];
    src_ip.copy_from_slice(&ip[8..24]);
    dst_ip.copy_from_slice(&ip[24..40]);
    let mut src_mac = [0u8; 6];
    src_mac.copy_from_slice(&frame[6..12]);
    let payload = &frame[54..54 + payload_len];

    let mut st = IPV6.lock();
    if !st.enabled {
        return (None, None);
    }
    st.rx_packets = st.rx_packets.saturating_add(1);

    if next_hdr == IP_PROTO_UDP && payload.len() >= 8 {
        let dst_port = u16::from_be_bytes([payload[2], payload[3]]);
        let ulen = u16::from_be_bytes([payload[4], payload[5]]) as usize;
        if ulen >= 8 && ulen <= payload.len() {
            return (None, Some((dst_port, payload[8..ulen].to_vec())));
        }
        return (None, None);
    }

    if next_hdr != IP_PROTO_ICMPV6 || payload.len() < 8 {
        return (None, None);
    }

    let icmp_type = payload[0];
    match icmp_type {
        ICMPV6_ECHO_REQ => {
            if !st.matches_local(dst_ip) && dst_ip != ALL_NODES_MCAST {
                return (None, None);
            }
            let reply_src = if st.matches_local(dst_ip) {
                dst_ip
            } else {
                st.link_local
            };
            let mut rep = payload.to_vec();
            rep[0] = ICMPV6_ECHO_REP;
            rep[2] = 0;
            rep[3] = 0;
            let csum = ipv6_checksum(reply_src, src_ip, IP_PROTO_ICMPV6, &rep);
            rep[2..4].copy_from_slice(&csum.to_be_bytes());
            st.insert_ndp(src_ip, src_mac);
            st.tx_packets = st.tx_packets.saturating_add(1);
            let out = build_ipv6_frame(
                my_mac,
                src_mac,
                reply_src,
                src_ip,
                IP_PROTO_ICMPV6,
                64,
                &rep,
            );
            (Some(out), None)
        }
        ICMPV6_ECHO_REP => {
            let seq = u16::from_be_bytes([payload[6], payload[7]]);
            st.last_pong6 = Some((seq, src_ip, net::now_ms()));
            (None, None)
        }
        ICMPV6_RA if hop_limit == 255 && payload.len() >= 16 => {
            let was_configured = st.slaac_configured;
            st.gateway = Some(src_ip);
            st.insert_ndp(src_ip, src_mac);

            // Parse NDP options starting at offset 16
            let mut off = 16usize;
            while off + 2 <= payload.len() {
                let opt_type = payload[off];
                let opt_units = payload[off + 1] as usize;
                let opt_len = opt_units * 8;
                if opt_len == 0 || off + opt_len > payload.len() {
                    break;
                }
                let opt = &payload[off..off + opt_len];
                match opt_type {
                    1 if opt_len >= 8 => {
                        // Source Link-Layer Address
                        let mut rmac = [0u8; 6];
                        rmac.copy_from_slice(&opt[2..8]);
                        st.insert_ndp(src_ip, rmac);
                    }
                    3 if opt_len >= 32 => {
                        // Prefix Information (RFC 4861 §4.6.2)
                        let plen = opt[2];
                        let flags = opt[3];
                        let autonomous = (flags & 0x40) != 0;
                        if st.slaac_enabled && autonomous && plen == 64 {
                            let mut prefix8 = [0u8; 8];
                            prefix8.copy_from_slice(&opt[16..24]);
                            let gip = make_slaac_global(prefix8, my_mac);
                            st.global_ip = Some(gip);
                            st.prefix_len = plen;
                            st.slaac_configured = true;
                        }
                    }
                    5 if opt_len >= 8 => {
                        // MTU Option
                        let mtu = u32::from_be_bytes([opt[4], opt[5], opt[6], opt[7]]);
                        if (1280..=9000).contains(&mtu) {
                            st.mtu = mtu;
                        }
                    }
                    25 if opt_len >= 24 => {
                        // RDNSS (RFC 8106): 8B header + 16B IPv6 DNS address(es)
                        let mut dns6 = [0u8; 16];
                        dns6.copy_from_slice(&opt[8..24]);
                        st.dns = Some(dns6);
                    }
                    _ => {}
                }
                off += opt_len;
            }
            if st.slaac_configured && !was_configured {
                let gstr = st
                    .global_ip
                    .map(fmt_ipv6)
                    .unwrap_or_else(|| String::from("-"));
                let gwstr = st
                    .gateway
                    .map(fmt_ipv6)
                    .unwrap_or_else(|| String::from("-"));
                let dstr = st.dns.map(fmt_ipv6).unwrap_or_else(|| String::from("-"));
                serial_println!(
                    "[NET6] SLAAC configured: global={}/{} gw={} dns={} mtu={}",
                    gstr,
                    st.prefix_len,
                    gwstr,
                    dstr,
                    st.mtu
                );
            }
            (None, None)
        }
        ICMPV6_NS if hop_limit == 255 && payload.len() >= 24 => {
            let mut target = [0u8; 16];
            target.copy_from_slice(&payload[8..24]);
            // Learn sender MAC from Option 1 if present
            if payload.len() >= 32 && payload[24] == 1 && payload[25] == 1 {
                let mut smac = [0u8; 6];
                smac.copy_from_slice(&payload[26..32]);
                if src_ip != [0u8; 16] {
                    st.insert_ndp(src_ip, smac);
                }
            }
            if st.matches_local(target) {
                let reply_dst = if src_ip == [0u8; 16] {
                    ALL_NODES_MCAST
                } else {
                    src_ip
                };
                let reply_mac = if src_ip == [0u8; 16] {
                    multicast_mac(ALL_NODES_MCAST)
                } else {
                    src_mac
                };
                let mut na = [0u8; 32];
                na[0] = ICMPV6_NA;
                na[4] = if src_ip == [0u8; 16] { 0x20 } else { 0x60 }; // Solicited | Override
                na[8..24].copy_from_slice(&target);
                na[24] = 2; // Option Type = Target Link-Layer Address
                na[25] = 1; // Length = 8 bytes
                na[26..32].copy_from_slice(&my_mac);
                let csum = ipv6_checksum(target, reply_dst, IP_PROTO_ICMPV6, &na);
                na[2..4].copy_from_slice(&csum.to_be_bytes());
                st.tx_packets = st.tx_packets.saturating_add(1);
                let out = build_ipv6_frame(
                    my_mac,
                    reply_mac,
                    target,
                    reply_dst,
                    IP_PROTO_ICMPV6,
                    255,
                    &na,
                );
                return (Some(out), None);
            }
            (None, None)
        }
        ICMPV6_NA if hop_limit == 255 && payload.len() >= 24 => {
            let mut target = [0u8; 16];
            target.copy_from_slice(&payload[8..24]);
            let mut tmac = src_mac;
            let mut off = 24usize;
            while off + 2 <= payload.len() {
                let ot = payload[off];
                let ol = (payload[off + 1] as usize) * 8;
                if ol == 0 || off + ol > payload.len() {
                    break;
                }
                if ot == 2 && ol >= 8 {
                    tmac.copy_from_slice(&payload[off + 2..off + 8]);
                }
                off += ol;
            }
            st.insert_ndp(target, tmac);
            (None, None)
        }
        _ => (None, None),
    }
}

/// Sends an active ICMPv6 Router Solicitation (`RS`) and waits up to `1200 ms` for a Router Advertisement.
pub fn run_slaac() -> Result<String, &'static str> {
    let snap_net = net::snapshot();
    if !snap_net.hardware_present {
        return Err("No active network adapter found");
    }
    let (ll, enabled) = {
        let mut st = IPV6.lock();
        if !st.enabled {
            return Err("IPv6 is disabled (run 'net ipv6 on')");
        }
        st.link_local = eui64_link_local(snap_net.mac);
        st.tx_packets = st.tx_packets.saturating_add(1);
        (st.link_local, st.enabled)
    };
    if !enabled {
        return Err("IPv6 is disabled");
    }

    let rs = build_rs_frame(snap_net.mac, ll);
    net::send_raw_eth_frame(&rs)?;

    let deadline = net::now_ms() + 1200;
    while net::now_ms() < deadline {
        net::poll_rx_all();
        let s = snapshot();
        if s.slaac_configured {
            let gstr = s
                .global_ip
                .map(fmt_ipv6)
                .unwrap_or_else(|| String::from("-"));
            let gwstr = s
                .gateway
                .map(fmt_ipv6)
                .unwrap_or_else(|| String::from("-"));
            let dstr = s.dns.map(fmt_ipv6).unwrap_or_else(|| String::from("-"));
            return Ok(format!(
                "IPv6 SLAAC OK: {}/{} | GW: {} | DNS: {}",
                gstr, s.prefix_len, gwstr, dstr
            ));
        }
        net::wait_io_step();
    }

    let s = snapshot();
    Ok(format!(
        "IPv6 Link-Local active: {} (no Router Advertisement received)",
        fmt_ipv6(s.link_local)
    ))
}

/// Resolves the next-hop Ethernet MAC for `dst_ip` via multicast mapping, NDP cache, or live Neighbor Solicitation.
pub fn resolve_next_hop_mac(dst_ip: [u8; 16]) -> Result<[u8; 6], &'static str> {
    if dst_ip[0] == 0xFF {
        return Ok(multicast_mac(dst_ip));
    }
    let snap_net = net::snapshot();
    if !snap_net.hardware_present {
        return Err("No active network adapter found");
    }

    let (next_hop, src_ip) = {
        let st = IPV6.lock();
        if !st.enabled {
            return Err("IPv6 is disabled");
        }
        let is_link_local = dst_ip[0] == 0xfe && (dst_ip[1] & 0xc0) == 0x80;
        let same_prefix = st
            .global_ip
            .map_or(false, |g| g[0..8] == dst_ip[0..8]);
        let nh = if is_link_local || same_prefix {
            dst_ip
        } else {
            st.gateway.ok_or("IPv6 no default router (run 'net slaac')")?
        };
        if let Some(m) = st.lookup_ndp(nh) {
            return Ok(m);
        }
        (nh, st.src_ip_for(nh))
    };

    for _attempt in 0..2 {
        let ns = build_ns_frame(snap_net.mac, src_ip, next_hop);
        {
            let mut st = IPV6.lock();
            st.tx_packets = st.tx_packets.saturating_add(1);
        }
        net::send_raw_eth_frame(&ns)?;

        let deadline = net::now_ms() + 600;
        while net::now_ms() < deadline {
            net::poll_rx_all();
            if let Some(m) = IPV6.lock().lookup_ndp(next_hop) {
                return Ok(m);
            }
            net::wait_io_step();
        }
    }
    Err("NDP neighbor resolution timeout")
}

/// Sends an ICMPv6 Echo Request (`ping6`) to `target_ip` and waits up to `1500 ms` for a reply.
pub fn ping6(target_ip: [u8; 16]) -> Result<u64, &'static str> {
    if target_ip == [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1] {
        return Ok(0);
    }
    let dst_mac = resolve_next_hop_mac(target_ip)?;
    let my_mac = net::snapshot().mac;
    let start_ms = net::now_ms();

    let (seq, frame) = {
        let mut st = IPV6.lock();
        let seq = st.ping6_seq;
        st.ping6_seq = st.ping6_seq.wrapping_add(1);
        st.last_pong6 = None;
        let src_ip = st.src_ip_for(target_ip);

        let mut icmp = [0u8; 16];
        icmp[0] = ICMPV6_ECHO_REQ;
        icmp[4..6].copy_from_slice(&0xA476u16.to_be_bytes());
        icmp[6..8].copy_from_slice(&seq.to_be_bytes());
        icmp[8..16].copy_from_slice(b"ARTAN-V6");
        let csum = ipv6_checksum(src_ip, target_ip, IP_PROTO_ICMPV6, &icmp);
        icmp[2..4].copy_from_slice(&csum.to_be_bytes());

        st.tx_packets = st.tx_packets.saturating_add(1);
        (
            seq,
            build_ipv6_frame(my_mac, dst_mac, src_ip, target_ip, IP_PROTO_ICMPV6, 64, &icmp),
        )
    };

    net::send_raw_eth_frame(&frame)?;

    let deadline = start_ms + 1500;
    while net::now_ms() < deadline {
        net::poll_rx_all();
        if let Some((rseq, rip, r_ms)) = IPV6.lock().last_pong6 {
            if rseq == seq && rip == target_ip {
                let rtt = r_ms.saturating_sub(start_ms);
                serial_println!(
                    "[NET6] ICMPv6 Echo Reply from {} seq={} rtt={}ms",
                    fmt_ipv6(target_ip),
                    seq,
                    rtt
                );
                return Ok(rtt);
            }
        }
        net::wait_io_step();
    }
    Err("ICMPv6 echo timeout")
}

/// Sends a single UDP datagram over IPv6 and waits up to `timeout_ms` for a reply.
pub fn udp6_exchange(
    dst_ip: [u8; 16],
    dst_port: u16,
    payload: &[u8],
    timeout_ms: u64,
) -> Result<Vec<u8>, &'static str> {
    let dst_mac = resolve_next_hop_mac(dst_ip)?;
    let my_mac = net::snapshot().mac;
    let local_port = net::alloc_udp_ephemeral_port();
    let src_ip = IPV6.lock().src_ip_for(dst_ip);

    net::register_udp_waiter(local_port);

    let udp_len = (8 + payload.len()) as u16;
    let mut udp = vec![0u8; udp_len as usize];
    udp[0..2].copy_from_slice(&local_port.to_be_bytes());
    udp[2..4].copy_from_slice(&dst_port.to_be_bytes());
    udp[4..6].copy_from_slice(&udp_len.to_be_bytes());
    udp[8..].copy_from_slice(payload);
    let csum = ipv6_checksum(src_ip, dst_ip, IP_PROTO_UDP, &udp);
    udp[6..8].copy_from_slice(&(if csum == 0 { 0xFFFF } else { csum }).to_be_bytes());

    let frame = build_ipv6_frame(my_mac, dst_mac, src_ip, dst_ip, IP_PROTO_UDP, 64, &udp);
    {
        let mut st = IPV6.lock();
        st.tx_packets = st.tx_packets.saturating_add(1);
    }
    if let Err(e) = net::send_raw_eth_frame(&frame) {
        net::cancel_udp_waiter(local_port);
        return Err(e);
    }

    let deadline = net::now_ms() + timeout_ms.max(400);
    while net::now_ms() < deadline {
        net::poll_rx_all();
        if let Some(reply) = net::take_udp_waiter_reply(local_port) {
            return Ok(reply);
        }
        net::wait_io_step();
    }

    net::cancel_udp_waiter(local_port);
    Err("IPv6 UDP reply timeout")
}
