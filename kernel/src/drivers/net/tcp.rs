//! # Stateful RFC 793 / 1122 TCP Engine (`kernel/src/drivers/net/tcp.rs`)
//!
//! Full `#![no_std]` TCP connection table featuring:
//! - 3-way handshake (`SYN -> SYN+ACK -> ACK` with `MSS = 1460` option),
//! - Sliding receive window (`64 KiB` RX buffer) + out-of-order segment reassembly,
//! - MSS chunking (`1400` B), peer window tracking, and exponential-backoff RTO retransmission,
//! - Graceful 4-way teardown (`FIN/ACK`) and automatic Ring 3 owner PID cleanup.

use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

use crate::crypto::rng;
use crate::drivers::net;
use crate::sync::IrqSpinLock;

const MAX_TCP_SOCKETS: usize = 16;
const TCP_MSS: usize = 1400;
const RX_BUF_CAP: usize = 65_536;
const MAX_OOO_SEGMENTS: usize = 16;
const INITIAL_RTO_MS: u64 = 400;
const MAX_RETRIES: u8 = 5;

const FLAG_FIN: u8 = 0x01;
const FLAG_SYN: u8 = 0x02;
const FLAG_RST: u8 = 0x04;
const FLAG_PSH: u8 = 0x08;
const FLAG_ACK: u8 = 0x10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TcpState {
    SynSent,
    Established,
    FinWait1,
    FinWait2,
    CloseWait,
    LastAck,
    Closed,
}

#[inline]
fn seq_le(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) <= 0
}

#[inline]
fn seq_gt(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) > 0
}

struct TcpSocket {
    handle: u32,
    owner_pid: u64,
    state: TcpState,
    local_port: u16,
    remote_ip: [u8; 4],
    remote_port: u16,
    dst_mac: [u8; 6],
    snd_una: u32,
    snd_nxt: u32,
    snd_wnd: u32,
    rcv_nxt: u32,
    rx_buf: VecDeque<u8>,
    ooo: Vec<(u32, Vec<u8>)>,
    unacked: Vec<u8>,
    last_tx_ms: u64,
    rto_ms: u64,
    retries: u8,
    peer_fin: bool,
    rst_received: bool,
    fin_seq: Option<u32>,
}

struct OutgoingSeg {
    remote_ip: [u8; 4],
    dst_mac: [u8; 6],
    local_port: u16,
    remote_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    window: u16,
    mss_opt: bool,
    payload: Vec<u8>,
}

struct TcpTable {
    next_handle: u32,
    next_port: u16,
    sockets: Vec<TcpSocket>,
}

impl TcpTable {
    const fn new() -> Self {
        Self {
            next_handle: 1,
            next_port: 49_200,
            sockets: Vec::new(),
        }
    }

    fn alloc_port(&mut self) -> u16 {
        for _ in 0..4096 {
            let p = self.next_port;
            self.next_port = if self.next_port >= 63_999 {
                49_200
            } else {
                self.next_port + 1
            };
            if !self.sockets.iter().any(|s| s.local_port == p) {
                return p;
            }
        }
        self.next_port
    }
}

static TCP_TABLE: IrqSpinLock<TcpTable> = IrqSpinLock::new(TcpTable::new());

fn transmit_seg(seg: &OutgoingSeg) -> Result<(), &'static str> {
    let opt_len = if seg.mss_opt { 4usize } else { 0usize };
    let hdr_len = 20 + opt_len;
    let total = hdr_len + seg.payload.len();
    let mut pkt = vec![0u8; total];

    pkt[0..2].copy_from_slice(&seg.local_port.to_be_bytes());
    pkt[2..4].copy_from_slice(&seg.remote_port.to_be_bytes());
    pkt[4..8].copy_from_slice(&seg.seq.to_be_bytes());
    pkt[8..12].copy_from_slice(&seg.ack.to_be_bytes());
    pkt[12] = ((hdr_len / 4) as u8) << 4;
    pkt[13] = seg.flags;
    pkt[14..16].copy_from_slice(&seg.window.to_be_bytes());
    if seg.mss_opt {
        pkt[20] = 2; // Kind = MSS
        pkt[21] = 4; // Length = 4
        pkt[22..24].copy_from_slice(&1460u16.to_be_bytes());
    }
    if !seg.payload.is_empty() {
        pkt[hdr_len..].copy_from_slice(&seg.payload);
    }

    let local_ip = net::local_ip();
    let csum = net::transport_checksum(local_ip, seg.remote_ip, 6, &pkt);
    pkt[16..18].copy_from_slice(&csum.to_be_bytes());

    net::send_ipv4_packet(seg.remote_ip, seg.dst_mac, 6, &pkt)
}

impl TcpSocket {
    fn rcv_wnd(&self) -> u16 {
        RX_BUF_CAP.saturating_sub(self.rx_buf.len()).min(65_535) as u16
    }

    fn make_seg(&self, seq: u32, flags: u8, mss_opt: bool, payload: Vec<u8>) -> OutgoingSeg {
        OutgoingSeg {
            remote_ip: self.remote_ip,
            dst_mac: self.dst_mac,
            local_port: self.local_port,
            remote_port: self.remote_port,
            seq,
            ack: self.rcv_nxt,
            flags,
            window: self.rcv_wnd(),
            mss_opt,
            payload,
        }
    }

    fn drain_ooo(&mut self) {
        loop {
            let mut progressed = false;
            let mut i = 0;
            while i < self.ooo.len() {
                let seg_seq = self.ooo[i].0;
                let seg_len = self.ooo[i].1.len() as u32;
                let seg_end = seg_seq.wrapping_add(seg_len);
                if seq_le(seg_end, self.rcv_nxt) {
                    // Entirely duplicate
                    self.ooo.remove(i);
                    continue;
                }
                if seq_le(seg_seq, self.rcv_nxt) {
                    let (_, data) = self.ooo.remove(i);
                    let skip = self.rcv_nxt.wrapping_sub(seg_seq) as usize;
                    let avail = RX_BUF_CAP.saturating_sub(self.rx_buf.len());
                    let take = (data.len().saturating_sub(skip)).min(avail);
                    self.rx_buf.extend(&data[skip..skip + take]);
                    self.rcv_nxt = self.rcv_nxt.wrapping_add(take as u32);
                    progressed = true;
                    continue;
                }
                i += 1;
            }
            if !progressed {
                break;
            }
        }
    }
}

/// Processes one received IPv4 TCP segment and returns any immediate ACK/RST reply to transmit.
pub fn on_rx_segment(src_ip: [u8; 4], tcp: &[u8]) {
    if tcp.len() < 20 {
        return;
    }
    let src_port = u16::from_be_bytes([tcp[0], tcp[1]]);
    let dst_port = u16::from_be_bytes([tcp[2], tcp[3]]);
    let seq = u32::from_be_bytes([tcp[4], tcp[5], tcp[6], tcp[7]]);
    let ack = u32::from_be_bytes([tcp[8], tcp[9], tcp[10], tcp[11]]);
    let data_off = ((tcp[12] >> 4) as usize) * 4;
    if data_off < 20 || data_off > tcp.len() {
        return;
    }
    let flags = tcp[13];
    let peer_wnd = u16::from_be_bytes([tcp[14], tcp[15]]) as u32;
    let payload = &tcp[data_off..];

    let reply: Option<OutgoingSeg> = {
        let mut tbl = TCP_TABLE.lock();
        let Some(sock) = tbl.sockets.iter_mut().find(|s| {
            s.local_port == dst_port && s.remote_port == src_port && s.remote_ip == src_ip
        }) else {
            return;
        };

        if (flags & FLAG_RST) != 0 {
            sock.rst_received = true;
            sock.state = TcpState::Closed;
            return;
        }

        match sock.state {
            TcpState::SynSent => {
                if (flags & (FLAG_SYN | FLAG_ACK)) == (FLAG_SYN | FLAG_ACK)
                    && ack == sock.snd_nxt
                {
                    sock.snd_una = ack;
                    sock.snd_wnd = peer_wnd.max(1460);
                    sock.rcv_nxt = seq.wrapping_add(1);
                    sock.state = TcpState::Established;
                    sock.retries = 0;
                    sock.rto_ms = INITIAL_RTO_MS;
                    Some(sock.make_seg(sock.snd_nxt, FLAG_ACK, false, Vec::new()))
                } else {
                    None
                }
            }
            TcpState::Established
            | TcpState::FinWait1
            | TcpState::FinWait2
            | TcpState::CloseWait
            | TcpState::LastAck => {
                // 1. Advance send window / unacked buffer on valid ACK
                if (flags & FLAG_ACK) != 0 {
                    sock.snd_wnd = peer_wnd;
                    if seq_gt(ack, sock.snd_una) && seq_le(ack, sock.snd_nxt) {
                        let acked = ack.wrapping_sub(sock.snd_una) as usize;
                        let drop_n = acked.min(sock.unacked.len());
                        if drop_n > 0 {
                            sock.unacked.drain(0..drop_n);
                        }
                        sock.snd_una = ack;
                        sock.last_tx_ms = net::now_ms();
                        sock.retries = 0;
                        sock.rto_ms = INITIAL_RTO_MS;

                        if let Some(fseq) = sock.fin_seq {
                            if seq_gt(ack, fseq) {
                                sock.fin_seq = None;
                                if sock.state == TcpState::FinWait1 {
                                    sock.state = TcpState::FinWait2;
                                } else if sock.state == TcpState::LastAck {
                                    sock.state = TcpState::Closed;
                                }
                            }
                        }
                    }
                }

                // 2. Accept in-order or out-of-order payload bytes
                let mut need_ack = false;
                if !payload.is_empty() {
                    need_ack = true;
                    let seg_end = seq.wrapping_add(payload.len() as u32);
                    if seq_le(seq, sock.rcv_nxt) && seq_gt(seg_end, sock.rcv_nxt) {
                        let skip = sock.rcv_nxt.wrapping_sub(seq) as usize;
                        let avail = RX_BUF_CAP.saturating_sub(sock.rx_buf.len());
                        let take = (payload.len().saturating_sub(skip)).min(avail);
                        sock.rx_buf.extend(&payload[skip..skip + take]);
                        sock.rcv_nxt = sock.rcv_nxt.wrapping_add(take as u32);
                        sock.drain_ooo();
                    } else if seq_gt(seq, sock.rcv_nxt) && sock.ooo.len() < MAX_OOO_SEGMENTS {
                        sock.ooo.push((seq, payload.to_vec()));
                    }
                }

                // 3. Handle peer FIN
                let fin_seq_pos = seq.wrapping_add(payload.len() as u32);
                if (flags & FLAG_FIN) != 0 && fin_seq_pos == sock.rcv_nxt {
                    sock.rcv_nxt = sock.rcv_nxt.wrapping_add(1);
                    sock.peer_fin = true;
                    need_ack = true;
                    match sock.state {
                        TcpState::Established => sock.state = TcpState::CloseWait,
                        TcpState::FinWait1 | TcpState::FinWait2 => sock.state = TcpState::Closed,
                        _ => {}
                    }
                }

                if need_ack {
                    Some(sock.make_seg(sock.snd_nxt, FLAG_ACK, false, Vec::new()))
                } else {
                    None
                }
            }
            TcpState::Closed => None,
        }
    };

    if let Some(seg) = reply {
        let _ = transmit_seg(&seg);
    }
}

/// Checks RTO timers on all active sockets and retransmits unacknowledged SYN/DATA/FIN segments.
pub fn drive_timers() {
    let now = net::now_ms();
    let mut retransmits: Vec<OutgoingSeg> = Vec::new();
    {
        let mut tbl = TCP_TABLE.lock();
        for sock in &mut tbl.sockets {
            if sock.state == TcpState::Closed {
                continue;
            }
            let has_in_flight = sock.state == TcpState::SynSent
                || !sock.unacked.is_empty()
                || sock.fin_seq.is_some();
            if !has_in_flight {
                continue;
            }
            if now.saturating_sub(sock.last_tx_ms) < sock.rto_ms {
                continue;
            }
            if sock.retries >= MAX_RETRIES {
                sock.state = TcpState::Closed;
                sock.rst_received = true;
                continue;
            }
            sock.retries += 1;
            sock.last_tx_ms = now;
            sock.rto_ms = (sock.rto_ms * 2).min(4_000);

            if sock.state == TcpState::SynSent {
                retransmits.push(sock.make_seg(sock.snd_una, FLAG_SYN, true, Vec::new()));
            } else if !sock.unacked.is_empty() {
                let chunk_len = sock.unacked.len().min(TCP_MSS);
                retransmits.push(sock.make_seg(
                    sock.snd_una,
                    FLAG_PSH | FLAG_ACK,
                    false,
                    sock.unacked[..chunk_len].to_vec(),
                ));
            } else if let Some(fseq) = sock.fin_seq {
                retransmits.push(sock.make_seg(fseq, FLAG_FIN | FLAG_ACK, false, Vec::new()));
            }
        }
    }
    for seg in retransmits {
        let _ = transmit_seg(&seg);
    }
}

/// Opens a stateful TCP connection to `remote_ip:remote_port`, returning its socket handle.
pub fn connect(
    remote_ip: [u8; 4],
    remote_port: u16,
    owner_pid: u64,
    timeout_ms: u64,
) -> Result<u32, &'static str> {
    let dst_mac = net::resolve_next_hop_mac(remote_ip)?;

    let mut isn_bytes = [0u8; 4];
    rng::fill_bytes(&mut isn_bytes);
    let isn = u32::from_le_bytes(isn_bytes);

    let (handle, syn_seg) = {
        let mut tbl = TCP_TABLE.lock();
        if tbl.sockets.len() >= MAX_TCP_SOCKETS {
            // Reclaim any Closed sockets first
            tbl.sockets.retain(|s| s.state != TcpState::Closed);
            if tbl.sockets.len() >= MAX_TCP_SOCKETS {
                return Err("TCP socket table full");
            }
        }
        let handle = tbl.next_handle;
        tbl.next_handle = tbl.next_handle.wrapping_add(1).max(1);
        let local_port = tbl.alloc_port();
        let sock = TcpSocket {
            handle,
            owner_pid,
            state: TcpState::SynSent,
            local_port,
            remote_ip,
            remote_port,
            dst_mac,
            snd_una: isn,
            snd_nxt: isn.wrapping_add(1),
            snd_wnd: 8192,
            rcv_nxt: 0,
            rx_buf: VecDeque::new(),
            ooo: Vec::new(),
            unacked: Vec::new(),
            last_tx_ms: net::now_ms(),
            rto_ms: INITIAL_RTO_MS,
            retries: 0,
            peer_fin: false,
            rst_received: false,
            fin_seq: None,
        };
        let syn_seg = sock.make_seg(isn, FLAG_SYN, true, Vec::new());
        tbl.sockets.push(sock);
        (handle, syn_seg)
    };

    transmit_seg(&syn_seg)?;

    let deadline = net::now_ms() + timeout_ms.max(500);
    while net::now_ms() < deadline {
        net::poll_rx_all();
        drive_timers();
        let status = {
            let tbl = TCP_TABLE.lock();
            tbl.sockets
                .iter()
                .find(|s| s.handle == handle)
                .map(|s| (s.state, s.rst_received))
        };
        match status {
            Some((TcpState::Established, _)) => return Ok(handle),
            Some((TcpState::Closed, true)) => {
                remove_socket(handle);
                return Err("TCP connection refused / reset");
            }
            None => return Err("TCP socket vanished"),
            _ => core::hint::spin_loop(),
        }
    }

    remove_socket(handle);
    Err("TCP connect timeout")
}

/// Sends `data` reliably over an established TCP socket using MSS chunking and ACK flow control.
pub fn send(handle: u32, owner_pid: u64, data: &[u8]) -> Result<usize, &'static str> {
    if data.is_empty() {
        return Ok(0);
    }

    let mut offset = 0usize;
    while offset < data.len() {
        // Wait if unacknowledged bytes exceed peer window or 8 KiB pacing threshold
        let wait_deadline = net::now_ms() + 4_000; // 4s send flow-control budget
        loop {
            net::poll_rx_all();
            drive_timers();

            let action: Result<Option<OutgoingSeg>, &'static str> = {
                let mut tbl = TCP_TABLE.lock();
                let Some(sock) = tbl
                    .sockets
                    .iter_mut()
                    .find(|s| s.handle == handle && (owner_pid == 0 || s.owner_pid == owner_pid))
                else {
                    return Err("TCP invalid handle");
                };
                if sock.rst_received || sock.state == TcpState::Closed {
                    return Err("TCP connection reset");
                }
                let max_in_flight = (sock.snd_wnd as usize).clamp(TCP_MSS, 16_384);
                if sock.unacked.len() + TCP_MSS <= max_in_flight || sock.unacked.is_empty() {
                    let take = (data.len() - offset).min(TCP_MSS);
                    let chunk = data[offset..offset + take].to_vec();
                    let seq = sock.snd_nxt;
                    sock.snd_nxt = sock.snd_nxt.wrapping_add(take as u32);
                    sock.unacked.extend_from_slice(&chunk);
                    sock.last_tx_ms = net::now_ms();
                    offset += take;
                    Ok(Some(sock.make_seg(seq, FLAG_PSH | FLAG_ACK, false, chunk)))
                } else {
                    Ok(None)
                }
            };

            match action? {
                Some(seg) => {
                    transmit_seg(&seg)?;
                    break;
                }
                None => {
                    if net::now_ms() >= wait_deadline {
                        return Err("TCP send window timeout");
                    }
                    core::hint::spin_loop();
                }
            }
        }
    }

    // Brief flush so peer ACKs arrive smoothly
    let flush_deadline = net::now_ms() + 2_000;
    while net::now_ms() < flush_deadline {
        net::poll_rx_all();
        drive_timers();
        let done = {
            let tbl = TCP_TABLE.lock();
            tbl.sockets
                .iter()
                .find(|s| s.handle == handle)
                .map(|s| s.unacked.is_empty() || s.state == TcpState::Closed)
                .unwrap_or(true)
        };
        if done {
            break;
        }
        core::hint::spin_loop();
    }

    Ok(data.len())
}

/// Receives up to `out.len()` bytes from a TCP socket (`Ok(0)` indicates clean peer EOF).
pub fn recv(
    handle: u32,
    owner_pid: u64,
    out: &mut [u8],
    timeout_ms: u64,
) -> Result<usize, &'static str> {
    if out.is_empty() {
        return Ok(0);
    }
    let deadline = net::now_ms() + timeout_ms.max(10);

    loop {
        net::poll_rx_all();
        drive_timers();

        let (got, eof, reset) = {
            let mut tbl = TCP_TABLE.lock();
            let Some(sock) = tbl
                .sockets
                .iter_mut()
                .find(|s| s.handle == handle && (owner_pid == 0 || s.owner_pid == owner_pid))
            else {
                return Err("TCP invalid handle");
            };
            let take = sock.rx_buf.len().min(out.len());
            for i in 0..take {
                if let Some(b) = sock.rx_buf.pop_front() {
                    out[i] = b;
                }
            }
            let eof = sock.rx_buf.is_empty()
                && (sock.peer_fin
                    || sock.state == TcpState::CloseWait
                    || sock.state == TcpState::Closed);
            (take, eof, sock.rst_received)
        };

        if got > 0 {
            return Ok(got);
        }
        if eof {
            return Ok(0);
        }
        if reset {
            return Err("TCP connection reset");
        }
        if net::now_ms() >= deadline {
            return Err("TCP recv timeout");
        }
        core::hint::spin_loop();
    }
}

/// Gracefully closes a TCP connection (`FIN|ACK`) and frees its socket slot.
pub fn close(handle: u32, owner_pid: u64) -> Result<(), &'static str> {
    let fin_seg = {
        let mut tbl = TCP_TABLE.lock();
        let Some(sock) = tbl
            .sockets
            .iter_mut()
            .find(|s| s.handle == handle && (owner_pid == 0 || s.owner_pid == owner_pid))
        else {
            return Ok(());
        };
        if matches!(sock.state, TcpState::Established | TcpState::CloseWait) {
            let fseq = sock.snd_nxt;
            sock.snd_nxt = sock.snd_nxt.wrapping_add(1);
            sock.fin_seq = Some(fseq);
            sock.last_tx_ms = net::now_ms();
            sock.state = if sock.state == TcpState::CloseWait {
                TcpState::LastAck
            } else {
                TcpState::FinWait1
            };
            Some(sock.make_seg(fseq, FLAG_FIN | FLAG_ACK, false, Vec::new()))
        } else {
            None
        }
    };

    if let Some(seg) = fin_seg {
        let _ = transmit_seg(&seg);
        let deadline = net::now_ms() + 250;
        while net::now_ms() < deadline {
            net::poll_rx_all();
            let closed = {
                let tbl = TCP_TABLE.lock();
                tbl.sockets
                    .iter()
                    .find(|s| s.handle == handle)
                    .map(|s| s.state == TcpState::Closed)
                    .unwrap_or(true)
            };
            if closed {
                break;
            }
            core::hint::spin_loop();
        }
    }

    remove_socket(handle);
    Ok(())
}

fn remove_socket(handle: u32) {
    let mut tbl = TCP_TABLE.lock();
    tbl.sockets.retain(|s| s.handle != handle);
}

/// Reclaims all TCP sockets owned by an exited or crashed Ring 3 process.
pub fn cleanup_owner(pid: u64) {
    if pid == 0 {
        return;
    }
    let handles: Vec<u32> = {
        let tbl = TCP_TABLE.lock();
        tbl.sockets
            .iter()
            .filter(|s| s.owner_pid == pid)
            .map(|s| s.handle)
            .collect()
    };
    for h in handles {
        let _ = close(h, pid);
    }
}

/// Returns active TCP socket count for `net` status telemetry.
pub fn active_count() -> usize {
    TCP_TABLE.lock().sockets.len()
}
