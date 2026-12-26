//! # RFC 1035 DNS Client & TTL Resolver Cache (`kernel/src/drivers/net/dns.rs`)
//!
//! Pure `#![no_std]` UDP DNS stub resolver supporting:
//! - IPv4 literal passthrough & `localhost`,
//! - TTL-aware 32-entry in-memory DNS cache,
//! - Standard Type `A` (`1`) / Class `IN` (`1`) queries with RFC 1035 label compression decoding,
//! - Automatic fallback from configured DHCP DNS server (e.g. QEMU SLIRP `10.0.2.3`) to `1.1.1.1`.

use alloc::string::String;
use alloc::vec::Vec;

use crate::crypto::rng;
use crate::drivers::net;
use crate::serial_println;
use crate::sync::IrqSpinLock;

const DNS_PORT: u16 = 53;
const DNS_CACHE_CAP: usize = 32;

struct DnsCacheEntry {
    host_lower: String,
    ip: [u8; 4],
    expires_ms: u64,
}

struct Dns6CacheEntry {
    host_lower: String,
    ip6: [u8; 16],
    expires_ms: u64,
}

static DNS_CACHE: IrqSpinLock<Vec<DnsCacheEntry>> = IrqSpinLock::new(Vec::new());
static DNS6_CACHE: IrqSpinLock<Vec<Dns6CacheEntry>> = IrqSpinLock::new(Vec::new());

fn cache_lookup(host_lower: &str) -> Option<[u8; 4]> {
    let now = net::now_ms();
    let cache = DNS_CACHE.lock();
    cache
        .iter()
        .find(|e| e.host_lower == host_lower && now < e.expires_ms)
        .map(|e| e.ip)
}

fn cache_insert(host_lower: String, ip: [u8; 4], ttl_secs: u32) {
    let ttl_ms = (ttl_secs.clamp(30, 3600) as u64) * 1_000;
    let expires = net::now_ms().saturating_add(ttl_ms);
    let mut cache = DNS_CACHE.lock();
    if let Some(ent) = cache.iter_mut().find(|e| e.host_lower == host_lower) {
        ent.ip = ip;
        ent.expires_ms = expires;
        return;
    }
    if cache.len() >= DNS_CACHE_CAP {
        cache.remove(0);
    }
    cache.push(DnsCacheEntry {
        host_lower,
        ip,
        expires_ms: expires,
    });
}

/// Clears all cached DNS entries.
#[allow(dead_code)]
pub fn flush_cache() {
    DNS_CACHE.lock().clear();
    DNS6_CACHE.lock().clear();
}

fn cache6_lookup(host_lower: &str) -> Option<[u8; 16]> {
    let now = net::now_ms();
    let cache = DNS6_CACHE.lock();
    cache
        .iter()
        .find(|e| e.host_lower == host_lower && now < e.expires_ms)
        .map(|e| e.ip6)
}

fn cache6_insert(host_lower: String, ip6: [u8; 16], ttl_secs: u32) {
    let ttl_ms = (ttl_secs.clamp(30, 3600) as u64) * 1_000;
    let expires = net::now_ms().saturating_add(ttl_ms);
    let mut cache = DNS6_CACHE.lock();
    if let Some(ent) = cache.iter_mut().find(|e| e.host_lower == host_lower) {
        ent.ip6 = ip6;
        ent.expires_ms = expires;
        return;
    }
    if cache.len() >= DNS_CACHE_CAP {
        cache.remove(0);
    }
    cache.push(Dns6CacheEntry {
        host_lower,
        ip6,
        expires_ms: expires,
    });
}

fn build_dns_query_qtype(tx_id: u16, host: &str, qtype: u16) -> Result<Vec<u8>, &'static str> {
    let mut pkt = Vec::with_capacity(64);
    pkt.extend_from_slice(&tx_id.to_be_bytes());
    pkt.extend_from_slice(&0x0100u16.to_be_bytes()); // Standard query, RD=1
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT = 0
    pkt.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT = 0
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT = 0

    let trimmed = host.trim().trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 {
        return Err("DNS invalid hostname");
    }
    for label in trimmed.split('.') {
        let b = label.as_bytes();
        if b.is_empty() || b.len() > 63 {
            return Err("DNS invalid label length");
        }
        pkt.push(b.len() as u8);
        pkt.extend_from_slice(b);
    }
    pkt.push(0); // Root terminator
    pkt.extend_from_slice(&qtype.to_be_bytes());
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QCLASS = IN
    Ok(pkt)
}

fn build_dns_query(tx_id: u16, host: &str) -> Result<Vec<u8>, &'static str> {
    build_dns_query_qtype(tx_id, host, 1)
}

/// Skips an RFC 1035 DNS domain name (handling `0xC0` compression pointers with loop guard).
fn skip_dns_name(pkt: &[u8], mut off: usize) -> Option<usize> {
    let mut steps = 0;
    while off < pkt.len() && steps < 64 {
        steps += 1;
        let b = pkt[off];
        if b == 0 {
            return Some(off + 1);
        }
        if (b & 0xC0) == 0xC0 {
            if off + 2 > pkt.len() {
                return None;
            }
            return Some(off + 2);
        }
        let len = (b & 0x3F) as usize;
        off += 1 + len;
    }
    None
}

fn parse_dns_response(pkt: &[u8], expected_id: u16) -> Result<([u8; 4], u32), &'static str> {
    if pkt.len() < 12 {
        return Err("DNS truncated header");
    }
    let id = u16::from_be_bytes([pkt[0], pkt[1]]);
    if id != expected_id {
        return Err("DNS transaction ID mismatch");
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    if (flags & 0x8000) == 0 {
        return Err("DNS packet is not a response");
    }
    let rcode = flags & 0x000F;
    if rcode != 0 {
        return Err(match rcode {
            3 => "DNS NXDOMAIN (host not found)",
            2 => "DNS SERVFAIL",
            5 => "DNS REFUSED",
            _ => "DNS server error",
        });
    }

    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;

    let mut off = 12usize;
    for _ in 0..qdcount {
        off = skip_dns_name(pkt, off).ok_or("DNS corrupt question")?;
        if off + 4 > pkt.len() {
            return Err("DNS truncated question");
        }
        off += 4;
    }

    for _ in 0..ancount {
        off = skip_dns_name(pkt, off).ok_or("DNS corrupt answer name")?;
        if off + 10 > pkt.len() {
            return Err("DNS truncated answer RR");
        }
        let rtype = u16::from_be_bytes([pkt[off], pkt[off + 1]]);
        let rclass = u16::from_be_bytes([pkt[off + 2], pkt[off + 3]]);
        let ttl = u32::from_be_bytes([pkt[off + 4], pkt[off + 5], pkt[off + 6], pkt[off + 7]]);
        let rdlen = u16::from_be_bytes([pkt[off + 8], pkt[off + 9]]) as usize;
        off += 10;
        if off + rdlen > pkt.len() {
            return Err("DNS truncated answer rdata");
        }
        if rtype == 1 && rclass == 1 && rdlen == 4 {
            let ip = [pkt[off], pkt[off + 1], pkt[off + 2], pkt[off + 3]];
            return Ok((ip, ttl));
        }
        off += rdlen;
    }

    Err("DNS no IPv4 A record in response")
}

/// Resolves `host` into `(ipv4, from_cache, rtt_ms)` via cache or live RFC 1035 UDP DNS query.
pub fn resolve(host: &str) -> Result<([u8; 4], bool, u64), &'static str> {
    let trimmed = host.trim();
    if let Some(ip) = net::parse_ipv4(trimmed) {
        return Ok((ip, true, 0));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "localhost" {
        return Ok(([127, 0, 0, 1], true, 0));
    }
    if let Some(cached) = cache_lookup(&lower) {
        return Ok((cached, true, 0));
    }

    let primary = net::dns_server();
    let servers: [[u8; 4]; 2] = if primary != [1, 1, 1, 1] {
        [primary, [1, 1, 1, 1]]
    } else {
        [primary, [8, 8, 8, 8]]
    };

    let start_ms = net::now_ms();
    let mut last_err = "DNS timeout";

    for &srv in &servers {
        let mut id_b = [0u8; 2];
        rng::fill_bytes(&mut id_b);
        let tx_id = u16::from_be_bytes(id_b);
        let query = build_dns_query(tx_id, &lower)?;

        match net::udp_exchange(srv, DNS_PORT, &query, 1500) {
            Ok(resp) => match parse_dns_response(&resp, tx_id) {
                Ok((ip, ttl)) => {
                    let rtt_ms = net::now_ms().saturating_sub(start_ms);
                    cache_insert(lower.clone(), ip, ttl);
                    serial_println!(
                        "[DNS] Resolved '{}' -> {} via {} (ttl={}s, rtt={}ms)",
                        lower,
                        net::fmt_ip(ip),
                        net::fmt_ip(srv),
                        ttl,
                        rtt_ms
                    );
                    return Ok((ip, false, rtt_ms));
                }
                Err(e) => {
                    last_err = e;
                    // NXDOMAIN is authoritative; don't retry secondary server
                    if e.contains("NXDOMAIN") {
                        return Err(e);
                    }
                }
            },
            Err(e) => last_err = e,
        }
    }

    Err(last_err)
}

fn parse_dns_aaaa_response(pkt: &[u8], expected_id: u16) -> Result<([u8; 16], u32), &'static str> {
    if pkt.len() < 12 {
        return Err("DNS truncated header");
    }
    if u16::from_be_bytes([pkt[0], pkt[1]]) != expected_id {
        return Err("DNS transaction ID mismatch");
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    if (flags & 0x8000) == 0 {
        return Err("DNS packet is not a response");
    }
    let rcode = flags & 0x000F;
    if rcode != 0 {
        return Err(match rcode {
            3 => "DNS NXDOMAIN (host not found)",
            2 => "DNS SERVFAIL",
            5 => "DNS REFUSED",
            _ => "DNS server error",
        });
    }

    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;

    let mut off = 12usize;
    for _ in 0..qdcount {
        off = skip_dns_name(pkt, off).ok_or("DNS corrupt question")?;
        if off + 4 > pkt.len() {
            return Err("DNS truncated question");
        }
        off += 4;
    }

    for _ in 0..ancount {
        off = skip_dns_name(pkt, off).ok_or("DNS corrupt answer name")?;
        if off + 10 > pkt.len() {
            return Err("DNS truncated answer RR");
        }
        let rtype = u16::from_be_bytes([pkt[off], pkt[off + 1]]);
        let rclass = u16::from_be_bytes([pkt[off + 2], pkt[off + 3]]);
        let ttl = u32::from_be_bytes([pkt[off + 4], pkt[off + 5], pkt[off + 6], pkt[off + 7]]);
        let rdlen = u16::from_be_bytes([pkt[off + 8], pkt[off + 9]]) as usize;
        off += 10;
        if off + rdlen > pkt.len() {
            return Err("DNS truncated answer rdata");
        }
        if rtype == 28 && rclass == 1 && rdlen == 16 {
            let mut ip6 = [0u8; 16];
            ip6.copy_from_slice(&pkt[off..off + 16]);
            return Ok((ip6, ttl));
        }
        off += rdlen;
    }

    Err("DNS no IPv6 AAAA record in response")
}

/// Resolves `host` into an IPv6 `AAAA` address `(ip6, from_cache, rtt_ms)` via RDNSS or IPv4 DNS.
pub fn resolve_aaaa(host: &str) -> Result<([u8; 16], bool, u64), &'static str> {
    let trimmed = host.trim();
    if let Some(ip6) = net::ipv6::parse_ipv6(trimmed) {
        return Ok((ip6, true, 0));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "localhost" {
        return Ok(([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1], true, 0));
    }
    if let Some(cached) = cache6_lookup(&lower) {
        return Ok((cached, true, 0));
    }

    let start_ms = net::now_ms();
    let mut last_err = "DNS AAAA timeout";

    // Prefer RDNSS IPv6 DNS server when IPv6 SLAAC learned one
    if let Some(dns6) = net::ipv6::snapshot().dns {
        let mut id_b = [0u8; 2];
        rng::fill_bytes(&mut id_b);
        let tx_id = u16::from_be_bytes(id_b);
        let query = build_dns_query_qtype(tx_id, &lower, 28)?;
        if let Ok(resp) = net::ipv6::udp6_exchange(dns6, DNS_PORT, &query, 1500) {
            if let Ok((ip6, ttl)) = parse_dns_aaaa_response(&resp, tx_id) {
                let rtt = net::now_ms().saturating_sub(start_ms);
                cache6_insert(lower, ip6, ttl);
                return Ok((ip6, false, rtt));
            }
        }
    }

    // Fallback to IPv4 DNS server (also returns AAAA records cleanly)
    let primary = net::dns_server();
    let servers: [[u8; 4]; 2] = if primary != [1, 1, 1, 1] {
        [primary, [1, 1, 1, 1]]
    } else {
        [primary, [8, 8, 8, 8]]
    };

    for &srv in &servers {
        let mut id_b = [0u8; 2];
        rng::fill_bytes(&mut id_b);
        let tx_id = u16::from_be_bytes(id_b);
        let query = build_dns_query_qtype(tx_id, &lower, 28)?;
        match net::udp_exchange(srv, DNS_PORT, &query, 1500) {
            Ok(resp) => match parse_dns_aaaa_response(&resp, tx_id) {
                Ok((ip6, ttl)) => {
                    let rtt = net::now_ms().saturating_sub(start_ms);
                    cache6_insert(lower, ip6, ttl);
                    return Ok((ip6, false, rtt));
                }
                Err(e) => {
                    last_err = e;
                    if e.contains("NXDOMAIN") {
                        return Err(e);
                    }
                }
            },
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}
