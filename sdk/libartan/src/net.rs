//! # Artan OS Ring 3 Networking, Sockets & HTTPS Client SDK (`sdk/libartan/src/net.rs`)
//!
//! Wraps `SYS_NET_OP (50)` with clean idiomatic `#![no_std]` + `alloc` types:
//! - [`status`], [`dhcp`], [`ping`], [`resolve`] (DNS),
//! - [`TcpStream`] with automatic RAII `Drop` cleanup,
//! - [`udp_exchange`], [`http_get`] (HTTP/1.1 & RFC 8446 TLS 1.3 HTTPS),
//! - [`ntp_sync`] and [`verify_package_signature`] (Ed25519 trust check).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::{datetime, net_op, syscall2, NetOpDesc, RtcDateTime, SYSCALL_ERR, SYS_NET_OP};

/// Live network adapter & IPv4 configuration snapshot.
#[derive(Debug, Clone)]
pub struct NetStatus {
    pub adapter_name: String,
    pub hardware_present: bool,
    pub link_up: bool,
    pub dhcp_leased: bool,
    pub speed_mbps: u32,
    pub active_tcp_sockets: u32,
    pub mac: [u8; 6],
    pub ip: [u8; 4],
    pub gateway: [u8; 4],
    pub dns: [u8; 4],
}

/// Response returned by [`http_get`] (`http://` or `https://`).
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub resolved_ip: [u8; 4],
    pub tls_used: bool,
    pub protocol_info: String,
}

fn info_str(desc: &NetOpDesc) -> String {
    let n = (desc.info_len as usize).min(desc.info.len());
    String::from(core::str::from_utf8(&desc.info[..n]).unwrap_or(""))
}

/// Queries live network adapter state, IPv4 address, MAC, link status, and open TCP count.
pub fn status() -> Option<NetStatus> {
    let mut desc = NetOpDesc::default();
    if syscall2(SYS_NET_OP, net_op::STATUS, (&mut desc as *mut NetOpDesc) as u64) == SYSCALL_ERR {
        return None;
    }
    Some(NetStatus {
        adapter_name: info_str(&desc),
        hardware_present: (desc.flags & 1) != 0,
        link_up: (desc.flags & 2) != 0,
        dhcp_leased: (desc.flags & 4) != 0,
        speed_mbps: desc.aux_i64.max(0) as u32,
        active_tcp_sockets: desc.port_or_status,
        mac: desc.mac,
        ip: desc.ip,
        gateway: desc.gateway,
        dns: desc.dns,
    })
}

/// Triggers DHCP IPv4 lease acquisition, returning the assigned IPv4 on success.
pub fn dhcp() -> Option<[u8; 4]> {
    let mut desc = NetOpDesc::default();
    if syscall2(SYS_NET_OP, net_op::DHCP, (&mut desc as *mut NetOpDesc) as u64) == SYSCALL_ERR {
        return None;
    }
    Some(desc.ip)
}

/// Sends an ICMP Echo Request to `ip`, returning round-trip latency in milliseconds.
pub fn ping(ip: [u8; 4]) -> Option<u32> {
    let mut desc = NetOpDesc {
        ip,
        ..NetOpDesc::default()
    };
    if syscall2(SYS_NET_OP, net_op::PING, (&mut desc as *mut NetOpDesc) as u64) == SYSCALL_ERR {
        return None;
    }
    Some(desc.timeout_or_rtt)
}

/// Resolves a DNS hostname (or IPv4 literal) into an IPv4 address via RFC 1035 DNS.
pub fn resolve(host: &str) -> Option<[u8; 4]> {
    let b = host.as_bytes();
    let mut desc = NetOpDesc {
        in_ptr: b.as_ptr() as u64,
        in_len: b.len() as u64,
        ..NetOpDesc::default()
    };
    if syscall2(
        SYS_NET_OP,
        net_op::DNS_RESOLVE,
        (&mut desc as *mut NetOpDesc) as u64,
    ) == SYSCALL_ERR
    {
        return None;
    }
    Some(desc.ip)
}

/// Stateful Ring 3 TCP stream backed by `kernel/src/drivers/net/tcp.rs`.
pub struct TcpStream {
    handle: u32,
}

impl TcpStream {
    /// Connects to `ip:port` with `timeout_ms` handshake budget.
    pub fn connect_ip(ip: [u8; 4], port: u16, timeout_ms: u32) -> Result<Self, &'static str> {
        let mut desc = NetOpDesc {
            ip,
            port_or_status: port as u32,
            timeout_or_rtt: timeout_ms,
            ..NetOpDesc::default()
        };
        if syscall2(
            SYS_NET_OP,
            net_op::TCP_CONNECT,
            (&mut desc as *mut NetOpDesc) as u64,
        ) == SYSCALL_ERR
        {
            return Err("TCP connect failed");
        }
        Ok(Self {
            handle: desc.handle,
        })
    }

    /// Resolves `host` via DNS and opens a stateful TCP connection to `host:port`.
    pub fn connect(host: &str, port: u16, timeout_ms: u32) -> Result<Self, &'static str> {
        let ip = resolve(host).ok_or("DNS resolve failed")?;
        Self::connect_ip(ip, port, timeout_ms)
    }

    /// Sends all bytes in `data` reliably over the TCP connection.
    pub fn write_all(&mut self, data: &[u8]) -> Result<usize, &'static str> {
        let mut desc = NetOpDesc {
            handle: self.handle,
            in_ptr: data.as_ptr() as u64,
            in_len: data.len() as u64,
            ..NetOpDesc::default()
        };
        if syscall2(
            SYS_NET_OP,
            net_op::TCP_SEND,
            (&mut desc as *mut NetOpDesc) as u64,
        ) == SYSCALL_ERR
        {
            return Err("TCP send failed");
        }
        Ok(desc.out_len as usize)
    }

    /// Reads up to `buf.len()` bytes (`Ok(0)` indicates clean peer EOF).
    pub fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, &'static str> {
        let mut desc = NetOpDesc {
            handle: self.handle,
            out_ptr: buf.as_mut_ptr() as u64,
            out_cap: buf.len() as u64,
            timeout_or_rtt: timeout_ms,
            ..NetOpDesc::default()
        };
        if syscall2(
            SYS_NET_OP,
            net_op::TCP_RECV,
            (&mut desc as *mut NetOpDesc) as u64,
        ) == SYSCALL_ERR
        {
            return Err("TCP recv failed");
        }
        Ok(desc.out_len as usize)
    }

    /// Gracefully closes the TCP connection.
    pub fn close(self) {
        drop(self);
    }
}

impl Drop for TcpStream {
    fn drop(&mut self) {
        if self.handle != 0 {
            let mut desc = NetOpDesc {
                handle: self.handle,
                ..NetOpDesc::default()
            };
            let _ = syscall2(
                SYS_NET_OP,
                net_op::TCP_CLOSE,
                (&mut desc as *mut NetOpDesc) as u64,
            );
            self.handle = 0;
        }
    }
}

/// Sends one UDP datagram to `ip:port` and returns the reply payload.
pub fn udp_exchange(
    ip: [u8; 4],
    port: u16,
    payload: &[u8],
    timeout_ms: u32,
) -> Result<Vec<u8>, &'static str> {
    let mut out = vec![0u8; 2048];
    let mut desc = NetOpDesc {
        ip,
        port_or_status: port as u32,
        timeout_or_rtt: timeout_ms,
        in_ptr: payload.as_ptr() as u64,
        in_len: payload.len() as u64,
        out_ptr: out.as_mut_ptr() as u64,
        out_cap: out.len() as u64,
        ..NetOpDesc::default()
    };
    if syscall2(
        SYS_NET_OP,
        net_op::UDP_EXCHANGE,
        (&mut desc as *mut NetOpDesc) as u64,
    ) == SYSCALL_ERR
    {
        return Err("UDP exchange failed");
    }
    out.truncate(desc.out_len as usize);
    Ok(out)
}

/// Performs an HTTP/1.1 or RFC 8446 TLS 1.3 HTTPS `GET` request (up to `max_bytes`, capped at `512 KiB`).
pub fn http_get(url: &str, max_bytes: usize) -> Result<HttpResponse, &'static str> {
    let cap = max_bytes.clamp(1024, 512 * 1024);
    let mut buf = vec![0u8; cap];
    let ub = url.as_bytes();
    let mut desc = NetOpDesc {
        in_ptr: ub.as_ptr() as u64,
        in_len: ub.len() as u64,
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: cap as u64,
        ..NetOpDesc::default()
    };
    if syscall2(
        SYS_NET_OP,
        net_op::HTTP_GET,
        (&mut desc as *mut NetOpDesc) as u64,
    ) == SYSCALL_ERR
    {
        return Err("HTTP/HTTPS GET failed");
    }
    buf.truncate(desc.out_len as usize);
    Ok(HttpResponse {
        status: desc.port_or_status as u16,
        body: buf,
        resolved_ip: desc.ip,
        tls_used: (desc.flags & (1 << 3)) != 0,
        protocol_info: info_str(&desc),
    })
}

/// Synchronizes system time via SNTP (`UDP/123`), returning `(updated_local_time, delta_secs)`.
pub fn ntp_sync(server: &str) -> Result<(RtcDateTime, i64), &'static str> {
    let sb = server.as_bytes();
    let mut desc = NetOpDesc {
        in_ptr: sb.as_ptr() as u64,
        in_len: sb.len() as u64,
        ..NetOpDesc::default()
    };
    if syscall2(
        SYS_NET_OP,
        net_op::NTP_SYNC,
        (&mut desc as *mut NetOpDesc) as u64,
    ) == SYSCALL_ERR
    {
        return Err("NTP sync failed");
    }
    let dt = datetime().ok_or("Clock read failed")?;
    Ok((dt, desc.aux_i64))
}

/// Verifies an `.artapp` package's CRC32 & Ed25519 signature (`0=Unsigned, 1=Official, 2=Custom, 3=Untrusted, 4=Invalid`).
pub fn verify_package_signature(vfs_path: &str) -> Option<(u32, String)> {
    let pb = vfs_path.as_bytes();
    let mut desc = NetOpDesc {
        in_ptr: pb.as_ptr() as u64,
        in_len: pb.len() as u64,
        ..NetOpDesc::default()
    };
    if syscall2(
        SYS_NET_OP,
        net_op::CRYPTO_VERIFY_PKG,
        (&mut desc as *mut NetOpDesc) as u64,
    ) == SYSCALL_ERR
    {
        return None;
    }
    Some((desc.aux_i64 as u32, info_str(&desc)))
}
