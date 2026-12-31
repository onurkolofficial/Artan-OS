//! # HTTP/1.1 & TLS 1.3 HTTPS Client (`kernel/src/drivers/net/http.rs`)
//!
//! Zero-dependency HTTP/HTTPS client supporting:
//! - `http://` (plain stateful TCP) and `https://` (authenticated RFC 8446 TLS 1.3),
//! - `Content-Length`, `Transfer-Encoding: chunked`, and connection-close body decoding,
//! - Automatic `301`/`302`/`307`/`308` redirect following (up to 3 hops),
//! - Bounded response buffer (`512 KiB`) safe for bare-metal kernel & Ring 3 `SYS_NET_OP`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::crypto::hex_encode;
use crate::crypto::sha256::Sha256;
use crate::drivers::net::{dns, tcp, tls};

const MAX_HTTP_BODY: usize = 512 * 1024;
const MAX_REDIRECTS: usize = 6;
const MAX_HDR_BYTES: usize = 16 * 1024;
const MAX_STREAM_DOWNLOAD_BYTES: usize = 24 * 1024 * 1024;
const MAX_CHUNKED_DOWNLOAD_BYTES: usize = 8 * 1024 * 1024;
const STREAM_FLUSH_BYTES: usize = 16 * 1024;

static DL_ACTIVE: AtomicBool = AtomicBool::new(false);
static DL_BYTES: AtomicU64 = AtomicU64::new(0);
static DL_TOTAL: AtomicU64 = AtomicU64::new(0);

/// Live progress snapshot of an active streaming HTTP/HTTPS file download.
#[derive(Debug, Clone, Copy, Default)]
pub struct DownloadProgress {
    pub active: bool,
    pub bytes_received: u64,
    pub total_bytes: u64,
    pub pct: u8,
}

/// Returns current streaming download progress telemetry (safe to poll from any context).
pub fn download_progress() -> DownloadProgress {
    let active = DL_ACTIVE.load(Ordering::Acquire);
    let rx = DL_BYTES.load(Ordering::Relaxed);
    let total = DL_TOTAL.load(Ordering::Relaxed);
    let pct = if total > 0 {
        ((rx.saturating_mul(100)) / total).min(100) as u8
    } else if !active && rx > 0 {
        100
    } else {
        0
    };
    DownloadProgress {
        active,
        bytes_received: rx,
        total_bytes: total,
        pct,
    }
}

struct DownloadGuard;

impl DownloadGuard {
    fn start() -> Self {
        DL_BYTES.store(0, Ordering::Relaxed);
        DL_TOTAL.store(0, Ordering::Relaxed);
        DL_ACTIVE.store(true, Ordering::Release);
        Self
    }
}

impl Drop for DownloadGuard {
    fn drop(&mut self) {
        DL_ACTIVE.store(false, Ordering::Release);
    }
}

/// Result metadata returned by [`download_to_file`].
#[derive(Debug, Clone)]
pub struct HttpDownloadResult {
    pub status: u16,
    pub bytes_written: u64,
    pub sha256: [u8; 32],
    pub sha256_hex: String,
    pub tls_cipher: Option<&'static str>,
    pub cert_verified: bool,
    pub verified_root_ca: String,
    pub resolved_ip: [u8; 4],
}

/// Parsed response returned by [`get`].
#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    pub tls_cipher: Option<&'static str>,
    pub peer_cert_cn: String,
    pub cert_verified: bool,
    pub verified_root_ca: String,
    pub resolved_ip: [u8; 4],
}

struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path: String,
}

fn parse_url(url: &str) -> Result<ParsedUrl, &'static str> {
    let trimmed = url.trim();
    let (https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        (false, trimmed)
    };

    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err("HTTP empty host");
    }

    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p_str)) => {
            let p = p_str.parse::<u16>().map_err(|_| "HTTP invalid port")?;
            (h, p)
        }
        None => (authority, if https { 443 } else { 80 }),
    };

    Ok(ParsedUrl {
        https,
        host: String::from(host),
        port,
        path: String::from(path),
    })
}

/// Performs an HTTP/1.1 or TLS 1.3 HTTPS `GET` request (following up to 3 redirects).
pub fn get(url: &str) -> Result<HttpResponse, &'static str> {
    let mut current_url = String::from(url.trim());
    for _hop in 0..=MAX_REDIRECTS {
        let parsed = parse_url(&current_url)?;
        let (resp, redirect) = get_once(&parsed)?;
        if let Some(loc) = redirect {
            if loc.starts_with("http://") || loc.starts_with("https://") {
                current_url = loc;
            } else if loc.starts_with('/') {
                let scheme = if parsed.https { "https" } else { "http" };
                current_url = format!("{}://{}{}", scheme, parsed.host, loc);
            } else {
                return Ok(resp);
            }
            continue;
        }
        return Ok(resp);
    }
    Err("HTTP too many redirects")
}

fn get_once(u: &ParsedUrl) -> Result<(HttpResponse, Option<String>), &'static str> {
    let (ip, _, _) = dns::resolve(&u.host)?;
    let handle = tcp::connect(ip, u.port, 0, 5000)?;

    let host_hdr = if (u.https && u.port == 443) || (!u.https && u.port == 80) {
        u.host.clone()
    } else {
        format!("{}:{}", u.host, u.port)
    };
    let req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: ArtanOS\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        u.path, host_hdr
    );

    let (raw, tls_cipher, peer_cert_cn, cert_verified, verified_root_ca) = if u.https {
        let mut stream = match tls::TlsStream::connect(handle, &u.host) {
            Ok(s) => s,
            Err(e) => {
                let _ = tcp::close(handle, 0);
                return Err(e);
            }
        };
        if let Err(e) = stream.write_all(req.as_bytes()) {
            stream.close();
            return Err(e);
        }
        let mut raw = Vec::new();
        let mut chunk = vec![0u8; 4096];
        while raw.len() < MAX_HTTP_BODY + 16_384 {
            match stream.read(&mut chunk, 4500) {
                Ok(0) => break,
                Ok(n) => raw.extend_from_slice(&chunk[..n]),
                Err(_) if !raw.is_empty() => break,
                Err(e) => {
                    stream.close();
                    return Err(e);
                }
            }
        }
        let cipher = stream.cipher.name();
        let cn = stream.peer_cert_cn.clone();
        let ok_cert = stream.cert_verified;
        let root_ca = stream.verified_root_ca.clone();
        stream.close();
        (raw, Some(cipher), cn, ok_cert, root_ca)
    } else {
        if let Err(e) = tcp::send(handle, 0, req.as_bytes()) {
            let _ = tcp::close(handle, 0);
            return Err(e);
        }
        let mut raw = Vec::new();
        let mut chunk = vec![0u8; 4096];
        while raw.len() < MAX_HTTP_BODY + 16_384 {
            match tcp::recv(handle, 0, &mut chunk, 4000) {
                Ok(0) => break,
                Ok(n) => raw.extend_from_slice(&chunk[..n]),
                Err(_) if !raw.is_empty() => break,
                Err(e) => {
                    let _ = tcp::close(handle, 0);
                    return Err(e);
                }
            }
        }
        let _ = tcp::close(handle, 0);
        (raw, None, String::new(), false, String::new())
    };

    let hdr_end = find_crlf_crlf(&raw).ok_or("HTTP malformed response headers")?;
    let hdr_text = core::str::from_utf8(&raw[..hdr_end]).map_err(|_| "HTTP non-UTF8 headers")?;
    let mut lines = hdr_text.split("\r\n");
    let status_line = lines.next().ok_or("HTTP empty status line")?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("HTTP invalid status code")?;

    let mut content_type = String::new();
    let mut location: Option<String> = None;
    let mut chunked = false;
    let mut content_len: Option<usize> = None;

    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if kl == "content-type" {
                content_type = String::from(val);
            } else if kl == "location" {
                location = Some(String::from(val));
            } else if kl == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            } else if kl == "content-length" {
                content_len = val.parse::<usize>().ok();
            }
        }
    }

    let raw_body = &raw[hdr_end + 4..];
    let mut body = if chunked {
        decode_chunked(raw_body)
    } else if let Some(cl) = content_len {
        raw_body[..cl.min(raw_body.len())].to_vec()
    } else {
        raw_body.to_vec()
    };
    if body.len() > MAX_HTTP_BODY {
        body.truncate(MAX_HTTP_BODY);
    }

    let redirect = if matches!(status, 301 | 302 | 303 | 307 | 308) {
        location
    } else {
        None
    };

    Ok((
        HttpResponse {
            status,
            content_type,
            body,
            tls_cipher,
            peer_cert_cn,
            cert_verified,
            verified_root_ca,
            resolved_ip: ip,
        },
        redirect,
    ))
}

fn find_crlf_crlf(data: &[u8]) -> Option<usize> {
    if data.len() < 4 {
        return None;
    }
    for i in 0..=(data.len() - 4) {
        if &data[i..i + 4] == b"\r\n\r\n" {
            return Some(i);
        }
    }
    None
}

fn decode_chunked(data: &[u8]) -> Vec<u8> {
    decode_chunked_limit(data, MAX_HTTP_BODY)
}

fn decode_chunked_limit(mut data: &[u8], limit: usize) -> Vec<u8> {
    let mut out = Vec::new();
    while !data.is_empty() && out.len() < limit {
        let Some(nl) = data.windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_str = core::str::from_utf8(&data[..nl])
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let Ok(sz) = usize::from_str_radix(size_str, 16) else {
            break;
        };
        data = &data[nl + 2..];
        if sz == 0 || sz > data.len() {
            break;
        }
        let take = sz.min(limit - out.len());
        out.extend_from_slice(&data[..take]);
        data = &data[sz..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    out
}

enum HttpTransport {
    Plain(u32),
    Tls(tls::TlsStream),
}

impl HttpTransport {
    fn send_all(&mut self, data: &[u8]) -> Result<(), &'static str> {
        match self {
            Self::Plain(h) => tcp::send(*h, 0, data).map(|_| ()),
            Self::Tls(s) => s.write_all(data),
        }
    }

    fn read_chunk(&mut self, buf: &mut [u8], timeout_ms: u64) -> Result<usize, &'static str> {
        match self {
            Self::Plain(h) => tcp::recv(*h, 0, buf, timeout_ms),
            Self::Tls(s) => s.read(buf, timeout_ms),
        }
    }

    fn tls_info(&self) -> (Option<&'static str>, bool, String) {
        match self {
            Self::Plain(_) => (None, false, String::new()),
            Self::Tls(s) => (
                Some(s.cipher.name()),
                s.cert_verified,
                s.verified_root_ca.clone(),
            ),
        }
    }

    fn close(self) {
        match self {
            Self::Plain(h) => {
                let _ = tcp::close(h, 0);
            }
            Self::Tls(s) => s.close(),
        }
    }
}

/// Streams an HTTP/1.1 or TLS 1.3 HTTPS `GET` response directly into `dest_vfs_path`
/// (following up to 3 redirects) without buffering large files in kernel RAM.
pub fn download_to_file(
    url: &str,
    dest_vfs_path: &str,
    max_bytes: usize,
) -> Result<HttpDownloadResult, &'static str> {
    let _guard = DownloadGuard::start();
    let cap = max_bytes.min(MAX_STREAM_DOWNLOAD_BYTES);
    let mut current_url = String::from(url.trim());

    for _hop in 0..=MAX_REDIRECTS {
        let parsed = parse_url(&current_url)?;
        match download_once(&parsed, dest_vfs_path, cap)? {
            DownloadStep::Done(res) => return Ok(res),
            DownloadStep::Redirect(loc) => {
                if loc.starts_with("http://") || loc.starts_with("https://") {
                    current_url = loc;
                } else if loc.starts_with('/') {
                    let scheme = if parsed.https { "https" } else { "http" };
                    let default_port = if parsed.https { 443 } else { 80 };
                    if parsed.port == default_port {
                        current_url = format!("{}://{}{}", scheme, parsed.host, loc);
                    } else {
                        current_url =
                            format!("{}://{}:{}{}", scheme, parsed.host, parsed.port, loc);
                    }
                } else {
                    return Err("HTTP download invalid redirect target");
                }
            }
        }
    }
    Err("HTTP download too many redirects")
}

enum DownloadStep {
    Done(HttpDownloadResult),
    Redirect(String),
}

fn download_once(
    u: &ParsedUrl,
    dest_vfs_path: &str,
    max_bytes: usize,
) -> Result<DownloadStep, &'static str> {
    let (ip, _, _) = dns::resolve(&u.host)?;
    let handle = tcp::connect(ip, u.port, 0, 5000)?;
    let mut transport = if u.https {
        match tls::TlsStream::connect(handle, &u.host) {
            Ok(s) => HttpTransport::Tls(s),
            Err(e) => {
                let _ = tcp::close(handle, 0);
                return Err(e);
            }
        }
    } else {
        HttpTransport::Plain(handle)
    };

    let host_hdr = if (u.https && u.port == 443) || (!u.https && u.port == 80) {
        u.host.clone()
    } else {
        format!("{}:{}", u.host, u.port)
    };
    let req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: ArtanOS\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        u.path, host_hdr
    );
    if let Err(e) = transport.send_all(req.as_bytes()) {
        transport.close();
        return Err(e);
    }

    // 1. Read HTTP response headers incrementally up to 16 KiB.
    let mut hdr_buf = Vec::new();
    let mut tmp = vec![0u8; 4096];
    let hdr_end = loop {
        if let Some(pos) = find_crlf_crlf(&hdr_buf) {
            break pos;
        }
        if hdr_buf.len() >= MAX_HDR_BYTES {
            transport.close();
            return Err("HTTP download headers exceed 16 KiB");
        }
        match transport.read_chunk(&mut tmp, 5000) {
            Ok(0) => {
                transport.close();
                return Err("HTTP download unexpected EOF in headers");
            }
            Ok(n) => hdr_buf.extend_from_slice(&tmp[..n]),
            Err(e) => {
                transport.close();
                return Err(e);
            }
        }
    };

    let hdr_text = match core::str::from_utf8(&hdr_buf[..hdr_end]) {
        Ok(s) => s,
        Err(_) => {
            transport.close();
            return Err("HTTP download non-UTF8 headers");
        }
    };
    let mut lines = hdr_text.split("\r\n");
    let status = lines
        .next()
        .and_then(|sl| sl.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok());
    let Some(status) = status else {
        transport.close();
        return Err("HTTP download invalid status line");
    };

    let mut location: Option<String> = None;
    let mut chunked = false;
    let mut content_len: Option<usize> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if kl == "location" {
                location = Some(String::from(val));
            } else if kl == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            } else if kl == "content-length" {
                content_len = val.parse::<usize>().ok();
            }
        }
    }

    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        transport.close();
        if let Some(loc) = location {
            return Ok(DownloadStep::Redirect(loc));
        }
        return Err("HTTP download redirect missing Location");
    }
    if status != 200 {
        transport.close();
        return Err("HTTP download non-200 status");
    }

    let (tls_cipher, cert_verified, verified_root_ca) = transport.tls_info();
    let leftover = &hdr_buf[hdr_end + 4..];

    // 2. Fast streaming path when exact Content-Length is known (zero multi-MiB RAM buffer).
    if !chunked {
        if let Some(cl) = content_len {
            if cl > max_bytes {
                transport.close();
                return Err("HTTP download exceeds maximum allowed size");
            }
            DL_TOTAL.store(cl as u64, Ordering::Relaxed);
            let mut hasher = Sha256::new();
            let mut written: usize = 0;
            let mut first_chunk = true;
            let mut stage = Vec::with_capacity(STREAM_FLUSH_BYTES);

            let mut total_rx: usize;
            let mut push_bytes = |slice: &[u8]| -> Result<usize, &'static str> {
                if slice.is_empty() {
                    return Ok(written.saturating_add(stage.len()));
                }
                let rem = cl.saturating_sub(written.saturating_add(stage.len()));
                let take = slice.len().min(rem);
                if take == 0 {
                    return Ok(written.saturating_add(stage.len()));
                }
                hasher.update(&slice[..take]);
                stage.extend_from_slice(&slice[..take]);
                let cur_rx = written.saturating_add(stage.len());
                DL_BYTES.store(cur_rx as u64, Ordering::Relaxed);

                if stage.len() >= STREAM_FLUSH_BYTES || cur_rx >= cl {
                    crate::fs::write_file_chunk(dest_vfs_path, written, &stage, cl, first_chunk)?;
                    written = written.saturating_add(stage.len());
                    stage.clear();
                    first_chunk = false;
                }
                Ok(cur_rx)
            };

            if cl == 0 {
                if let Err(e) = crate::fs::write_file(dest_vfs_path, &[]) {
                    transport.close();
                    return Err(e);
                }
            } else {
                match push_bytes(leftover) {
                    Ok(rx) => total_rx = rx,
                    Err(e) => {
                        transport.close();
                        return Err(e);
                    }
                }
                while total_rx < cl {
                    match transport.read_chunk(&mut tmp, 6000) {
                        Ok(0) => break,
                        Ok(n) => match push_bytes(&tmp[..n]) {
                            Ok(rx) => total_rx = rx,
                            Err(e) => {
                                transport.close();
                                return Err(e);
                            }
                        },
                        Err(e) => {
                            transport.close();
                            return Err(e);
                        }
                    }
                }
                drop(push_bytes);
                if !stage.is_empty() {
                    if let Err(e) = crate::fs::write_file_chunk(
                        dest_vfs_path,
                        written,
                        &stage,
                        cl,
                        first_chunk,
                    ) {
                        transport.close();
                        return Err(e);
                    }
                    written = written.saturating_add(stage.len());
                    stage.clear();
                }
            }

            transport.close();
            if written != cl {
                return Err("HTTP download truncated before Content-Length");
            }
            let _ = crate::fs::sync();
            let digest = hasher.finalize();
            return Ok(DownloadStep::Done(HttpDownloadResult {
                status,
                bytes_written: written as u64,
                sha256: digest,
                sha256_hex: hex_encode(&digest),
                tls_cipher,
                cert_verified,
                verified_root_ca,
                resolved_ip: ip,
            }));
        }
    }

    // 3. Fallback path for chunked or unknown Content-Length (bounded to 8 MiB).
    let fallback_cap = max_bytes.min(MAX_CHUNKED_DOWNLOAD_BYTES);
    let mut raw_body = Vec::new();
    raw_body.extend_from_slice(leftover);
    DL_BYTES.store(raw_body.len() as u64, Ordering::Relaxed);
    while raw_body.len() < fallback_cap + 16_384 {
        match transport.read_chunk(&mut tmp, 5000) {
            Ok(0) => break,
            Ok(n) => {
                raw_body.extend_from_slice(&tmp[..n]);
                DL_BYTES.store(raw_body.len() as u64, Ordering::Relaxed);
            }
            Err(_) if !raw_body.is_empty() => break,
            Err(e) => {
                transport.close();
                return Err(e);
            }
        }
    }
    transport.close();

    let body = if chunked {
        decode_chunked_limit(&raw_body, fallback_cap)
    } else {
        if raw_body.len() > fallback_cap {
            return Err("HTTP download exceeds chunked buffer limit");
        }
        raw_body
    };
    crate::fs::write_file(dest_vfs_path, &body)?;
    let _ = crate::fs::sync();

    let mut hasher = Sha256::new();
    hasher.update(&body);
    let digest = hasher.finalize();
    DL_BYTES.store(body.len() as u64, Ordering::Relaxed);
    DL_TOTAL.store(body.len() as u64, Ordering::Relaxed);

    Ok(DownloadStep::Done(HttpDownloadResult {
        status,
        bytes_written: body.len() as u64,
        sha256: digest,
        sha256_hex: hex_encode(&digest),
        tls_cipher,
        cert_verified,
        verified_root_ca,
        resolved_ip: ip,
    }))
}

fn parse_http_response_raw(
    raw: &[u8],
    ip: [u8; 4],
    tls_cipher: Option<&'static str>,
    peer_cert_cn: String,
    cert_verified: bool,
    verified_root_ca: String,
) -> Result<(HttpResponse, Option<String>), &'static str> {
    let hdr_end = find_crlf_crlf(raw).ok_or("HTTP malformed response headers")?;
    let hdr_text = core::str::from_utf8(&raw[..hdr_end]).map_err(|_| "HTTP non-UTF8 headers")?;
    let mut lines = hdr_text.split("\r\n");
    let status_line = lines.next().ok_or("HTTP empty status line")?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("HTTP invalid status code")?;

    let mut content_type = String::new();
    let mut location: Option<String> = None;
    let mut chunked = false;
    let mut content_len: Option<usize> = None;

    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if kl == "content-type" {
                content_type = String::from(val);
            } else if kl == "location" {
                location = Some(String::from(val));
            } else if kl == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                chunked = true;
            } else if kl == "content-length" {
                content_len = val.parse::<usize>().ok();
            }
        }
    }

    let raw_body = &raw[hdr_end + 4..];
    let mut body = if chunked {
        decode_chunked(raw_body)
    } else if let Some(cl) = content_len {
        raw_body[..cl.min(raw_body.len())].to_vec()
    } else {
        raw_body.to_vec()
    };
    if body.len() > MAX_HTTP_BODY {
        body.truncate(MAX_HTTP_BODY);
    }

    let redirect = if matches!(status, 301 | 302 | 303 | 307 | 308) {
        location
    } else {
        None
    };

    Ok((
        HttpResponse {
            status,
            content_type,
            body,
            tls_cipher,
            peer_cert_cn,
            cert_verified,
            verified_root_ca,
            resolved_ip: ip,
        },
        redirect,
    ))
}

fn read_transport_response(
    transport: &mut HttpTransport,
    ip: [u8; 4],
) -> Result<(HttpResponse, Option<String>), &'static str> {
    let mut raw = Vec::new();
    let mut chunk = vec![0u8; 4096];
    while raw.len() < MAX_HTTP_BODY + 16_384 {
        match transport.read_chunk(&mut chunk, 5000) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(_) if !raw.is_empty() => break,
            Err(e) => return Err(e),
        }
    }
    let (tls_cipher, cert_verified, verified_root_ca) = transport.tls_info();
    let peer_cn = match transport {
        HttpTransport::Plain(_) => String::new(),
        HttpTransport::Tls(s) => s.peer_cert_cn.clone(),
    };
    parse_http_response_raw(&raw, ip, tls_cipher, peer_cn, cert_verified, verified_root_ca)
}

/// Performs an HTTP/1.1 or TLS 1.3 HTTPS request (`GET`, `POST`, `DELETE`) with custom headers
/// and optional request body. Follows up to 3 redirects for `GET`.
pub fn request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Result<HttpResponse, &'static str> {
    let mut current_url = String::from(url.trim());
    let is_get = method.eq_ignore_ascii_case("GET");
    let max_hops = if is_get { MAX_REDIRECTS } else { 0 };

    for _hop in 0..=max_hops {
        let u = parse_url(&current_url)?;
        let (ip, _, _) = dns::resolve(&u.host)?;
        let handle = tcp::connect(ip, u.port, 0, 5000)?;
        let mut transport = if u.https {
            match tls::TlsStream::connect(handle, &u.host) {
                Ok(s) => HttpTransport::Tls(s),
                Err(e) => {
                    let _ = tcp::close(handle, 0);
                    return Err(e);
                }
            }
        } else {
            HttpTransport::Plain(handle)
        };

        let host_hdr = if (u.https && u.port == 443) || (!u.https && u.port == 80) {
            u.host.clone()
        } else {
            format!("{}:{}", u.host, u.port)
        };
        let mut req_hdr = format!(
            "{} {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: ArtanOS\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n",
            method, u.path, host_hdr
        );
        for &(k, v) in headers {
            if !k.trim().is_empty() {
                req_hdr.push_str(k.trim());
                req_hdr.push_str(": ");
                req_hdr.push_str(v.trim());
                req_hdr.push_str("\r\n");
            }
        }
        if !body.is_empty() || method.eq_ignore_ascii_case("POST") {
            req_hdr.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        req_hdr.push_str("\r\n");

        if let Err(e) = transport.send_all(req_hdr.as_bytes()) {
            transport.close();
            return Err(e);
        }
        if !body.is_empty() {
            if let Err(e) = transport.send_all(body) {
                transport.close();
                return Err(e);
            }
        }

        let res = read_transport_response(&mut transport, ip);
        transport.close();
        let (resp, redirect) = res?;
        if is_get {
            if let Some(loc) = redirect {
                if loc.starts_with("http://") || loc.starts_with("https://") {
                    current_url = loc;
                    continue;
                } else if loc.starts_with('/') {
                    let scheme = if u.https { "https" } else { "http" };
                    current_url = format!("{}://{}{}", scheme, host_hdr, loc);
                    continue;
                }
            }
        }
        return Ok(resp);
    }
    Err("HTTP too many redirects")
}

/// Streams a local VFS file directly as an HTTP/1.1 or TLS 1.3 HTTPS `POST` binary upload
/// without buffering the entire file in kernel RAM.
pub fn post_file(
    url: &str,
    vfs_path: &str,
    headers: &[(&str, &str)],
    max_bytes: usize,
) -> Result<HttpResponse, &'static str> {
    let meta = crate::fs::stat(vfs_path, true)?;
    let cap = max_bytes.min(16 * 1024 * 1024) as u64;
    if meta.size == 0 {
        return Err("HTTP upload file is empty");
    }
    if meta.size > cap {
        return Err("HTTP upload file exceeds maximum size");
    }
    let file_size = meta.size as usize;

    let u = parse_url(url)?;
    let (ip, _, _) = dns::resolve(&u.host)?;
    let handle = tcp::connect(ip, u.port, 0, 5000)?;
    let mut transport = if u.https {
        match tls::TlsStream::connect(handle, &u.host) {
            Ok(s) => HttpTransport::Tls(s),
            Err(e) => {
                let _ = tcp::close(handle, 0);
                return Err(e);
            }
        }
    } else {
        HttpTransport::Plain(handle)
    };

    let host_hdr = if (u.https && u.port == 443) || (!u.https && u.port == 80) {
        u.host.clone()
    } else {
        format!("{}:{}", u.host, u.port)
    };
    let mut req_hdr = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: ArtanOS\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
        u.path, host_hdr, file_size
    );
    for &(k, v) in headers {
        if !k.trim().is_empty() && !v.trim().is_empty() {
            req_hdr.push_str(k.trim());
            req_hdr.push_str(": ");
            req_hdr.push_str(v.trim());
            req_hdr.push_str("\r\n");
        }
    }
    req_hdr.push_str("\r\n");

    if let Err(e) = transport.send_all(req_hdr.as_bytes()) {
        transport.close();
        return Err(e);
    }

    let mut offset: usize = 0;
    let mut buf = vec![0u8; STREAM_FLUSH_BYTES];
    while offset < file_size {
        let (n, _) = match crate::fs::read_file_range(vfs_path, offset, &mut buf) {
            Ok(v) => v,
            Err(e) => {
                transport.close();
                return Err(e);
            }
        };
        if n == 0 {
            break;
        }
        if let Err(e) = transport.send_all(&buf[..n]) {
            transport.close();
            return Err(e);
        }
        offset = offset.saturating_add(n);
    }

    if offset != file_size {
        transport.close();
        return Err("HTTP upload truncated while reading VFS file");
    }

    let res = read_transport_response(&mut transport, ip);
    transport.close();
    let (resp, _) = res?;
    Ok(resp)
}
