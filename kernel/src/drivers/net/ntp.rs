//! # RFC 4330 / 5905 SNTP Network Time Protocol Client (`kernel/src/drivers/net/ntp.rs`)
//!
//! Queries an NTPv4 server over UDP port `123`, converts the 64-bit NTP Transmit
//! Timestamp (epoch `1900-01-01`) into Unix UTC seconds (`1970-01-01`), and
//! updates the kernel's monotonic wall-clock anchor (`drivers/rtc.rs`).

use crate::drivers::net;
use crate::drivers::rtc::{self, RtcDateTime};
use crate::serial_println;

const NTP_PORT: u16 = 123;
/// Seconds between `1900-01-01 00:00:00 UTC` and `1970-01-01 00:00:00 UTC`.
const NTP_TO_UNIX_EPOCH: u64 = 2_208_988_800;

/// Outcome of an SNTP wall-clock synchronization operation.
#[derive(Debug, Clone, Copy)]
pub struct NtpSyncResult {
    pub local_time: RtcDateTime,
    pub server_ip: [u8; 4],
    pub delta_secs: i64,
}

/// Synchronizes Artan OS's UTC clock via SNTP (`UDP/123`) using `server` (or default pool/Cloudflare/Google).
pub fn sync_clock(server: Option<&str>) -> Result<NtpSyncResult, &'static str> {
    let mut candidates: alloc::vec::Vec<[u8; 4]> = alloc::vec::Vec::new();
    if let Some(host) = server.map(str::trim).filter(|h| !h.is_empty()) {
        let (ip, _, _) = net::dns::resolve(host)?;
        candidates.push(ip);
    } else {
        for host in ["time.cloudflare.com", "time.google.com", "pool.ntp.org"] {
            if let Ok((ip, _, _)) = net::dns::resolve(host) {
                if !candidates.contains(&ip) {
                    candidates.push(ip);
                }
            }
        }
        if candidates.is_empty() {
            candidates.push([162, 159, 200, 1]);
            candidates.push([216, 239, 35, 0]);
        }
    }

    let mut req = [0u8; 48];
    req[0] = 0x23; // LI = 0 (no warning), VN = 4 (NTPv4), Mode = 3 (Client)

    let mut last_err = "NTP server timeout";
    for server_ip in candidates {
        match net::udp_exchange(server_ip, NTP_PORT, &req, 1500) {
            Ok(resp) => {
                if resp.len() < 48 {
                    last_err = "NTP short reply (< 48 bytes)";
                    continue;
                }
                let mode = resp[0] & 0x07;
                if mode != 4 && mode != 5 {
                    last_err = "NTP unexpected packet mode";
                    continue;
                }

                // Transmit Timestamp (seconds since 1900-01-01) at bytes 40..44 (big-endian)
                let ntp_secs = u32::from_be_bytes([resp[40], resp[41], resp[42], resp[43]]) as u64;
                if ntp_secs <= NTP_TO_UNIX_EPOCH {
                    last_err = "NTP returned unsynchronized timestamp";
                    continue;
                }
                let unix_secs = (ntp_secs - NTP_TO_UNIX_EPOCH) as i64;
                let prev_utc = rtc::now_utc_epoch_secs();
                let delta_secs = unix_secs - prev_utc;
                let local_time = rtc::sync_from_utc_epoch(unix_secs);

                serial_println!(
                    "[NTP] Synchronized clock via {} -> {:04}-{:02}-{:02} {:02}:{:02}:{:02} (delta={:+}s)",
                    net::fmt_ip(server_ip),
                    local_time.year,
                    local_time.month,
                    local_time.day,
                    local_time.hour,
                    local_time.minute,
                    local_time.second,
                    delta_secs
                );

                return Ok(NtpSyncResult {
                    local_time,
                    server_ip,
                    delta_secs,
                });
            }
            Err(e) => last_err = e,
        }
    }

    Err(last_err)
}
