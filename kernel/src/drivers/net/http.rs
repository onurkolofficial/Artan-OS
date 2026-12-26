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

use crate::drivers::net::{dns, tcp, tls};

const MAX_HTTP_BODY: usize = 512 * 1024;
const MAX_REDIRECTS: usize = 3;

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

    let req = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: ArtanOS\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        u.path, u.host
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

fn decode_chunked(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while !data.is_empty() && out.len() < MAX_HTTP_BODY {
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
        let take = sz.min(MAX_HTTP_BODY - out.len());
        out.extend_from_slice(&data[..take]);
        data = &data[sz..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    out
}
