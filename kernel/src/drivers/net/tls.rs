//! # RFC 8446 TLS 1.3 Client (`kernel/src/drivers/net/tls.rs`)
//!
//! Pure `#![no_std]` TLS 1.3 client over Artan OS's stateful TCP engine:
//! - Key exchange: `X25519 (0x001D)`
//! - Cipher suites: `TLS_CHACHA20_POLY1305_SHA256 (0x1303)` and `TLS_AES_128_GCM_SHA256 (0x1301)`
//! - Full RFC 8446 §7.1 HKDF-SHA256 key schedule, server `Finished` HMAC authentication,
//!   SNI extension, middlebox `ChangeCipherSpec` compatibility, `NewSessionTicket` skipping,
//!   and X.509 leaf certificate Subject Common Name (CN) extraction.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::crypto::aes_gcm;
use crate::crypto::chacha20;
use crate::crypto::ed25519;
use crate::crypto::p256;
use crate::crypto::rng;
use crate::crypto::rsa;
use crate::crypto::sha256::{
    ct_eq, hkdf_extract, hmac_sha256, sha256, tls13_derive_secret, tls13_hkdf_expand_label,
    HashAlg, Sha256,
};
use crate::crypto::x25519::{x25519, x25519_public};
use crate::crypto::x509::{self, OwnedPublicKey};
use crate::drivers::net::{self, tcp};
use crate::drivers::rtc;
use crate::serial_println;

const CT_CHANGE_CIPHER_SPEC: u8 = 20;
const CT_ALERT: u8 = 21;
const CT_HANDSHAKE: u8 = 22;
const CT_APPLICATION_DATA: u8 = 23;

const HS_CLIENT_HELLO: u8 = 1;
const HS_SERVER_HELLO: u8 = 2;
const HS_NEW_SESSION_TICKET: u8 = 4;
const HS_ENCRYPTED_EXTENSIONS: u8 = 8;
const HS_CERTIFICATE: u8 = 11;
const HS_CERTIFICATE_VERIFY: u8 = 15;
const HS_FINISHED: u8 = 20;

const CS_AES_128_GCM_SHA256: u16 = 0x1301;
const CS_CHACHA20_POLY1305_SHA256: u16 = 0x1303;

/// RFC 8446 §4.1.3 special ServerHello.random sentinel indicating HelloRetryRequest.
const HRR_RANDOM: [u8; 32] = [
    0xCF, 0x21, 0xAD, 0x74, 0xE5, 0x9A, 0x61, 0x11, 0xBE, 0x1D, 0x8C, 0x02, 0x1E, 0x65, 0xB8, 0x91,
    0xC2, 0xA2, 0x11, 0x16, 0x7A, 0xBB, 0x8C, 0x5E, 0x07, 0x9E, 0x09, 0xE2, 0xC8, 0xA8, 0x33, 0x9C,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TlsCipherSuite {
    ChaCha20Poly1305Sha256,
    Aes128GcmSha256,
}

impl TlsCipherSuite {
    pub const fn name(self) -> &'static str {
        match self {
            Self::ChaCha20Poly1305Sha256 => "TLS_CHACHA20_POLY1305_SHA256",
            Self::Aes128GcmSha256 => "TLS_AES_128_GCM_SHA256",
        }
    }

    const fn key_len(self) -> usize {
        match self {
            Self::ChaCha20Poly1305Sha256 => 32,
            Self::Aes128GcmSha256 => 16,
        }
    }
}

struct TrafficKeys {
    cipher: TlsCipherSuite,
    key: [u8; 32],
    iv: [u8; 12],
    seq: u64,
}

impl TrafficKeys {
    fn from_secret(cipher: TlsCipherSuite, secret: &[u8; 32]) -> Self {
        let mut key = [0u8; 32];
        let mut iv = [0u8; 12];
        tls13_hkdf_expand_label(secret, b"key", &[], &mut key[..cipher.key_len()]);
        tls13_hkdf_expand_label(secret, b"iv", &[], &mut iv);
        Self {
            cipher,
            key,
            iv,
            seq: 0,
        }
    }

    fn next_nonce(&mut self) -> [u8; 12] {
        let mut nonce = self.iv;
        let seq_be = self.seq.to_be_bytes();
        for i in 0..8 {
            nonce[4 + i] ^= seq_be[i];
        }
        self.seq = self.seq.wrapping_add(1);
        nonce
    }

    fn encrypt_record(&mut self, inner_type: u8, payload: &[u8]) -> Vec<u8> {
        let mut inner = Vec::with_capacity(payload.len() + 1);
        inner.extend_from_slice(payload);
        inner.push(inner_type);

        let ct_len = inner.len() + 16;
        let aad = [
            CT_APPLICATION_DATA,
            0x03,
            0x03,
            (ct_len >> 8) as u8,
            (ct_len & 0xFF) as u8,
        ];
        let nonce = self.next_nonce();
        let (ct, tag) = match self.cipher {
            TlsCipherSuite::ChaCha20Poly1305Sha256 => {
                chacha20::aead_encrypt(&self.key, &nonce, &aad, &inner)
            }
            TlsCipherSuite::Aes128GcmSha256 => {
                let mut k16 = [0u8; 16];
                k16.copy_from_slice(&self.key[..16]);
                aes_gcm::aead_encrypt(&k16, &nonce, &aad, &inner)
            }
        };

        let mut rec = Vec::with_capacity(5 + ct.len() + 16);
        rec.extend_from_slice(&aad);
        rec.extend_from_slice(&ct);
        rec.extend_from_slice(&tag);
        rec
    }

    fn decrypt_record(&mut self, rec_hdr: &[u8; 5], body: &[u8]) -> Result<(u8, Vec<u8>), &'static str> {
        if body.len() < 17 {
            return Err("TLS encrypted record too short");
        }
        let ct = &body[..body.len() - 16];
        let mut tag = [0u8; 16];
        tag.copy_from_slice(&body[body.len() - 16..]);
        let nonce = self.next_nonce();

        let pt_opt = match self.cipher {
            TlsCipherSuite::ChaCha20Poly1305Sha256 => {
                chacha20::aead_decrypt(&self.key, &nonce, rec_hdr, ct, &tag)
            }
            TlsCipherSuite::Aes128GcmSha256 => {
                let mut k16 = [0u8; 16];
                k16.copy_from_slice(&self.key[..16]);
                aes_gcm::aead_decrypt(&k16, &nonce, rec_hdr, ct, &tag)
            }
        };
        let mut pt = pt_opt.ok_or("TLS AEAD tag verification failed")?;
        // Strip RFC 8446 trailing zero padding
        while pt.last() == Some(&0) {
            pt.pop();
        }
        let inner_type = pt.pop().ok_or("TLS empty inner plaintext")?;
        Ok((inner_type, pt))
    }
}

/// Active authenticated TLS 1.3 encrypted stream over a stateful TCP socket.
pub struct TlsStream {
    tcp_handle: u32,
    tx_keys: TrafficKeys,
    rx_keys: TrafficKeys,
    rx_plain: Vec<u8>,
    rx_plain_pos: usize,
    peer_closed: bool,
    pub cipher: TlsCipherSuite,
    pub peer_cert_cn: String,
    pub cert_verified: bool,
    pub verified_root_ca: String,
}

impl TlsStream {
    /// Performs a full TLS 1.3 handshake over an open TCP connection (`tcp_handle`).
    pub fn connect(tcp_handle: u32, server_name: &str) -> Result<Self, &'static str> {
        let mut client_priv = [0u8; 32];
        rng::fill_bytes(&mut client_priv);
        let client_pub = x25519_public(&client_priv);

        let mut client_random = [0u8; 32];
        let mut session_id = [0u8; 32];
        rng::fill_bytes(&mut client_random);
        rng::fill_bytes(&mut session_id);

        let ch_msg = build_client_hello(server_name, &client_random, &session_id, &client_pub);
        let mut transcript = Sha256::new();
        transcript.update(&ch_msg);

        // Send ClientHello record
        let mut ch_rec = Vec::with_capacity(5 + ch_msg.len());
        ch_rec.extend_from_slice(&[
            CT_HANDSHAKE,
            0x03,
            0x01, // Legacy record version 0x0301 for maximum middlebox compatibility
            (ch_msg.len() >> 8) as u8,
            (ch_msg.len() & 0xFF) as u8,
        ]);
        ch_rec.extend_from_slice(&ch_msg);
        tcp::send(tcp_handle, 0, &ch_rec)?;

        // Read ServerHello (plaintext record)
        let mut hs_buf: Vec<u8> = Vec::new();
        let (hs_type, sh_full) = read_next_handshake(tcp_handle, None, &mut hs_buf)?;
        if hs_type != HS_SERVER_HELLO {
            return Err("TLS expected ServerHello");
        }
        transcript.update(&sh_full);

        let (cipher, server_pub) = parse_server_hello(&sh_full[4..])?;

        // Compute X25519 ECDHE shared secret
        let shared_secret = x25519(&client_priv, &server_pub);
        if shared_secret == [0u8; 32] {
            return Err("TLS invalid X25519 shared secret");
        }

        // RFC 8446 §7.1 Handshake Key Schedule
        let empty_hash = sha256(&[]);
        let early_secret = hkdf_extract(&[0u8; 32], &[0u8; 32]);
        let derived_early = tls13_derive_secret(&early_secret, b"derived", &empty_hash);
        let handshake_secret = hkdf_extract(&derived_early, &shared_secret);

        let ch_sh_hash = transcript.digest_cloned();
        let c_hs_secret = tls13_derive_secret(&handshake_secret, b"c hs traffic", &ch_sh_hash);
        let s_hs_secret = tls13_derive_secret(&handshake_secret, b"s hs traffic", &ch_sh_hash);

        let mut c_hs_keys = TrafficKeys::from_secret(cipher, &c_hs_secret);
        let mut s_hs_keys = TrafficKeys::from_secret(cipher, &s_hs_secret);

        // Process encrypted server handshake flight through Server Finished
        let mut peer_cert_cn = String::new();
        let mut verified_root_ca = String::new();
        let mut cert_verified = false;
        let mut leaf_pub_key: Option<OwnedPublicKey> = None;
        let mut got_cert_verify = false;
        let mut got_server_finished = false;
        let strict_verify = net::tls_strict_verify();

        for _ in 0..16 {
            let (mtype, full_msg) = read_next_handshake(tcp_handle, Some(&mut s_hs_keys), &mut hs_buf)?;
            match mtype {
                HS_ENCRYPTED_EXTENSIONS => {
                    transcript.update(&full_msg);
                }
                HS_CERTIFICATE => {
                    transcript.update(&full_msg);
                    let cert_chain = parse_tls13_certificate_list(&full_msg[4..])?;
                    if let Some(first_der) = cert_chain.first() {
                        if let Ok(parsed_leaf) = x509::parse_cert(first_der) {
                            peer_cert_cn = parsed_leaf.subject_cn.clone();
                            leaf_pub_key = Some(OwnedPublicKey::from(&parsed_leaf.public_key));
                        }
                    }
                    if peer_cert_cn.is_empty() {
                        if let Some(cn) = extract_first_cert_cn(&full_msg[4..]) {
                            peer_cert_cn = cn;
                        }
                    }

                    let now_utc = rtc::now_utc_epoch_secs();
                    match x509::verify_chain(&cert_chain, server_name, now_utc) {
                        Ok(info) => {
                            cert_verified = true;
                            if !info.leaf_cn.is_empty() {
                                peer_cert_cn = info.leaf_cn;
                            }
                            verified_root_ca = info.root_name;
                            leaf_pub_key = Some(info.leaf_key);
                        }
                        Err(e) => {
                            if strict_verify {
                                serial_println!(
                                    "[TLS] X.509 verification FAILED for '{}': {}",
                                    server_name,
                                    e
                                );
                                return Err(e);
                            }
                            serial_println!(
                                "[TLS] WARN: relaxed TLS verification bypassed X.509 error for '{}': {}",
                                server_name,
                                e
                            );
                        }
                    }
                }
                HS_CERTIFICATE_VERIFY => {
                    // RFC 8446 §4.4.3: hash transcript BEFORE adding CertificateVerify!
                    let transcript_before_cv = transcript.digest_cloned();
                    let body = &full_msg[4..];
                    if body.len() < 4 {
                        return Err("TLS CertificateVerify truncated");
                    }
                    let scheme = u16::from_be_bytes([body[0], body[1]]);
                    let sig_len = u16::from_be_bytes([body[2], body[3]]) as usize;
                    if 4 + sig_len > body.len() {
                        return Err("TLS CertificateVerify signature truncated");
                    }
                    let sig = &body[4..4 + sig_len];

                    let mut signed_content = Vec::with_capacity(64 + 33 + 1 + 32);
                    signed_content.extend_from_slice(&[0x20u8; 64]);
                    signed_content.extend_from_slice(b"TLS 1.3, server CertificateVerify");
                    signed_content.push(0x00);
                    signed_content.extend_from_slice(&transcript_before_cv);

                    let sig_ok = match &leaf_pub_key {
                        Some(pk) => verify_tls13_cert_verify(scheme, pk, &signed_content, sig),
                        None => false,
                    };
                    if !sig_ok {
                        if strict_verify {
                            serial_println!(
                                "[TLS] CertificateVerify signature FAILED (scheme=0x{:04x}) for '{}'",
                                scheme,
                                server_name
                            );
                            return Err("TLS CertificateVerify signature verification failed");
                        }
                        cert_verified = false;
                        serial_println!(
                            "[TLS] WARN: relaxed mode bypassed CertificateVerify failure (scheme=0x{:04x})",
                            scheme
                        );
                    }
                    got_cert_verify = true;
                    transcript.update(&full_msg);
                }
                HS_FINISHED => {
                    if strict_verify && !got_cert_verify {
                        return Err("TLS server omitted CertificateVerify");
                    }
                    let verify_data = &full_msg[4..];
                    let mut s_fin_key = [0u8; 32];
                    tls13_hkdf_expand_label(&s_hs_secret, b"finished", &[], &mut s_fin_key);
                    let expected = hmac_sha256(&s_fin_key, &transcript.digest_cloned());
                    if !ct_eq(verify_data, &expected) {
                        return Err("TLS server Finished MAC mismatch");
                    }
                    transcript.update(&full_msg);
                    got_server_finished = true;
                    break;
                }
                _ => {
                    // Other handshake message (e.g. CertificateRequest)
                    transcript.update(&full_msg);
                }
            }
        }

        if !got_server_finished {
            return Err("TLS server Finished not received");
        }

        // Derive Application Traffic Keys from transcript up through Server Finished
        let sf_hash = transcript.digest_cloned();
        let derived_hs = tls13_derive_secret(&handshake_secret, b"derived", &empty_hash);
        let master_secret = hkdf_extract(&derived_hs, &[0u8; 32]);
        let c_ap_secret = tls13_derive_secret(&master_secret, b"c ap traffic", &sf_hash);
        let s_ap_secret = tls13_derive_secret(&master_secret, b"s ap traffic", &sf_hash);

        // Send dummy ChangeCipherSpec (middlebox compatibility) + Encrypted Client Finished
        let mut c_fin_key = [0u8; 32];
        tls13_hkdf_expand_label(&c_hs_secret, b"finished", &[], &mut c_fin_key);
        let c_verify = hmac_sha256(&c_fin_key, &sf_hash);
        let mut c_fin_msg = Vec::with_capacity(36);
        c_fin_msg.push(HS_FINISHED);
        c_fin_msg.extend_from_slice(&[0, 0, 32]);
        c_fin_msg.extend_from_slice(&c_verify);

        let mut flight = Vec::with_capacity(6 + 64);
        flight.extend_from_slice(&[CT_CHANGE_CIPHER_SPEC, 0x03, 0x03, 0x00, 0x01, 0x01]);
        flight.extend_from_slice(&c_hs_keys.encrypt_record(CT_HANDSHAKE, &c_fin_msg));
        tcp::send(tcp_handle, 0, &flight)?;

        serial_println!(
            "[TLS] TLS 1.3 connected to '{}' ({}, CN='{}', verified={}, root='{}')",
            server_name,
            cipher.name(),
            if peer_cert_cn.is_empty() { "-" } else { &peer_cert_cn },
            cert_verified,
            if verified_root_ca.is_empty() { "-" } else { &verified_root_ca }
        );

        Ok(Self {
            tcp_handle,
            tx_keys: TrafficKeys::from_secret(cipher, &c_ap_secret),
            rx_keys: TrafficKeys::from_secret(cipher, &s_ap_secret),
            rx_plain: Vec::new(),
            rx_plain_pos: 0,
            peer_closed: false,
            cipher,
            peer_cert_cn,
            cert_verified,
            verified_root_ca,
        })
    }

    /// Encrypts and transmits `data` as one or more TLS 1.3 Application Data records.
    pub fn write_all(&mut self, data: &[u8]) -> Result<(), &'static str> {
        let mut off = 0usize;
        while off < data.len() {
            let take = (data.len() - off).min(16_384);
            let rec = self
                .tx_keys
                .encrypt_record(CT_APPLICATION_DATA, &data[off..off + take]);
            tcp::send(self.tcp_handle, 0, &rec)?;
            off += take;
        }
        Ok(())
    }

    /// Reads decrypted application data into `out` (`Ok(0)` on clean TLS `close_notify` or EOF).
    pub fn read(&mut self, out: &mut [u8], timeout_ms: u64) -> Result<usize, &'static str> {
        if self.rx_plain_pos < self.rx_plain.len() {
            let avail = self.rx_plain.len() - self.rx_plain_pos;
            let take = avail.min(out.len());
            out[..take].copy_from_slice(&self.rx_plain[self.rx_plain_pos..self.rx_plain_pos + take]);
            self.rx_plain_pos += take;
            if self.rx_plain_pos >= self.rx_plain.len() {
                self.rx_plain.clear();
                self.rx_plain_pos = 0;
            }
            return Ok(take);
        }
        if self.peer_closed {
            return Ok(0);
        }

        loop {
            let Some((rec_hdr, body)) = read_raw_record(self.tcp_handle, timeout_ms)? else {
                self.peer_closed = true;
                return Ok(0);
            };
            match rec_hdr[0] {
                CT_CHANGE_CIPHER_SPEC => continue,
                CT_ALERT => {
                    self.peer_closed = true;
                    return Ok(0);
                }
                CT_APPLICATION_DATA => {
                    let (inner_type, pt) = self.rx_keys.decrypt_record(&rec_hdr, &body)?;
                    match inner_type {
                        CT_APPLICATION_DATA => {
                            if pt.is_empty() {
                                continue;
                            }
                            let take = pt.len().min(out.len());
                            out[..take].copy_from_slice(&pt[..take]);
                            if take < pt.len() {
                                self.rx_plain = pt[take..].to_vec();
                                self.rx_plain_pos = 0;
                            }
                            return Ok(take);
                        }
                        CT_HANDSHAKE => {
                            // Post-handshake messages (e.g. NewSessionTicket): ignore cleanly
                            if pt.first() == Some(&HS_NEW_SESSION_TICKET) || !pt.is_empty() {
                                continue;
                            }
                        }
                        CT_ALERT => {
                            // Alert desc 0 = close_notify
                            self.peer_closed = true;
                            if pt.len() >= 2 && pt[1] == 0 {
                                return Ok(0);
                            }
                            return Ok(0);
                        }
                        _ => continue,
                    }
                }
                _ => return Err("TLS unexpected record type"),
            }
        }
    }

    /// Sends encrypted `close_notify` alert and closes the underlying TCP socket.
    pub fn close(mut self) {
        let alert = self.tx_keys.encrypt_record(CT_ALERT, &[1, 0]);
        let _ = tcp::send(self.tcp_handle, 0, &alert);
        let _ = tcp::close(self.tcp_handle, 0);
    }
}

fn tcp_read_exact(handle: u32, buf: &mut [u8], timeout_ms: u64) -> Result<bool, &'static str> {
    let mut got = 0usize;
    while got < buf.len() {
        let n = tcp::recv(handle, 0, &mut buf[got..], timeout_ms)?;
        if n == 0 {
            if got == 0 {
                return Ok(false);
            }
            return Err("TLS unexpected EOF mid-record");
        }
        got += n;
    }
    Ok(true)
}

fn read_raw_record(handle: u32, timeout_ms: u64) -> Result<Option<([u8; 5], Vec<u8>)>, &'static str> {
    let mut hdr = [0u8; 5];
    if !tcp_read_exact(handle, &mut hdr, timeout_ms)? {
        return Ok(None);
    }
    let len = u16::from_be_bytes([hdr[3], hdr[4]]) as usize;
    if len > 18_432 {
        return Err("TLS record exceeds 18 KiB limit");
    }
    let mut body = vec![0u8; len];
    if len > 0 && !tcp_read_exact(handle, &mut body, timeout_ms)? {
        return Err("TLS truncated record body");
    }
    Ok(Some((hdr, body)))
}

fn read_next_handshake(
    handle: u32,
    mut rx_keys: Option<&mut TrafficKeys>,
    hs_buf: &mut Vec<u8>,
) -> Result<(u8, Vec<u8>), &'static str> {
    loop {
        if hs_buf.len() >= 4 {
            let msg_len = ((hs_buf[1] as usize) << 16)
                | ((hs_buf[2] as usize) << 8)
                | (hs_buf[3] as usize);
            if msg_len > 65_536 {
                return Err("TLS handshake message too large");
            }
            if hs_buf.len() >= 4 + msg_len {
                let msg_type = hs_buf[0];
                let full: Vec<u8> = hs_buf.drain(0..4 + msg_len).collect();
                return Ok((msg_type, full));
            }
        }

        let Some((hdr, body)) = read_raw_record(handle, 5000)? else {
            return Err("TLS EOF during handshake");
        };
        match hdr[0] {
            CT_CHANGE_CIPHER_SPEC => continue,
            CT_ALERT => return Err("TLS server sent fatal alert"),
            CT_HANDSHAKE => {
                if rx_keys.is_some() {
                    return Err("TLS unexpected plaintext handshake after ServerHello");
                }
                hs_buf.extend_from_slice(&body);
            }
            CT_APPLICATION_DATA => {
                let keys = rx_keys
                    .as_deref_mut()
                    .ok_or("TLS unexpected encrypted record before ServerHello")?;
                let (inner_type, pt) = keys.decrypt_record(&hdr, &body)?;
                match inner_type {
                    CT_HANDSHAKE => hs_buf.extend_from_slice(&pt),
                    CT_ALERT => return Err("TLS encrypted alert during handshake"),
                    _ => {}
                }
            }
            _ => return Err("TLS unknown record content type"),
        }
    }
}

fn build_client_hello(
    server_name: &str,
    random: &[u8; 32],
    session_id: &[u8; 32],
    x25519_pub: &[u8; 32],
) -> Vec<u8> {
    let mut exts = Vec::with_capacity(128);

    // 1. SNI (0x0000) — only for DNS hostnames (not raw IPv4 literals per RFC 6066)
    if !server_name.is_empty() && net::parse_ipv4(server_name).is_none() {
        let nb = server_name.as_bytes();
        let sni_list_len = 3 + nb.len();
        exts.extend_from_slice(&0x0000u16.to_be_bytes());
        exts.extend_from_slice(&((sni_list_len + 2) as u16).to_be_bytes());
        exts.extend_from_slice(&(sni_list_len as u16).to_be_bytes());
        exts.push(0); // host_name
        exts.extend_from_slice(&(nb.len() as u16).to_be_bytes());
        exts.extend_from_slice(nb);
    }

    // 2. supported_versions (0x002B): TLS 1.3 (0x0304)
    exts.extend_from_slice(&[0x00, 0x2B, 0x00, 0x03, 0x02, 0x03, 0x04]);

    // 3. supported_groups (0x000A): x25519 (0x001D)
    exts.extend_from_slice(&[0x00, 0x0A, 0x00, 0x04, 0x00, 0x02, 0x00, 0x1D]);

    // 4. signature_algorithms (0x000D) — strictly advertising algorithms verified in Ring 0
    exts.extend_from_slice(&[
        0x00, 0x0D, 0x00, 0x12, 0x00, 0x10,
        0x04, 0x03, // ecdsa_secp256r1_sha256
        0x08, 0x04, // rsa_pss_rsae_sha256
        0x08, 0x05, // rsa_pss_rsae_sha384
        0x08, 0x06, // rsa_pss_rsae_sha512
        0x08, 0x07, // ed25519
        0x04, 0x01, // rsa_pkcs1_sha256 (X.509 cert chain)
        0x05, 0x01, // rsa_pkcs1_sha384 (X.509 cert chain)
        0x06, 0x01, // rsa_pkcs1_sha512 (X.509 cert chain)
    ]);

    // 5. key_share (0x0033): X25519 public key
    exts.extend_from_slice(&0x0033u16.to_be_bytes());
    exts.extend_from_slice(&38u16.to_be_bytes()); // ext len
    exts.extend_from_slice(&36u16.to_be_bytes()); // client_shares len
    exts.extend_from_slice(&0x001Du16.to_be_bytes()); // x25519
    exts.extend_from_slice(&32u16.to_be_bytes()); // key_exchange len
    exts.extend_from_slice(x25519_pub);

    let mut body = Vec::with_capacity(96 + exts.len());
    body.extend_from_slice(&[0x03, 0x03]); // legacy_version
    body.extend_from_slice(random);
    body.push(32);
    body.extend_from_slice(session_id);
    // Cipher suites: ChaCha20-Poly1305-SHA256 & AES-128-GCM-SHA256
    body.extend_from_slice(&[0x00, 0x04, 0x13, 0x03, 0x13, 0x01]);
    body.extend_from_slice(&[0x01, 0x00]); // legacy_compression_methods = [null]
    body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
    body.extend_from_slice(&exts);

    let mut msg = Vec::with_capacity(4 + body.len());
    msg.push(HS_CLIENT_HELLO);
    msg.push(((body.len() >> 16) & 0xFF) as u8);
    msg.push(((body.len() >> 8) & 0xFF) as u8);
    msg.push((body.len() & 0xFF) as u8);
    msg.extend_from_slice(&body);
    msg
}

fn parse_server_hello(body: &[u8]) -> Result<(TlsCipherSuite, [u8; 32]), &'static str> {
    if body.len() < 38 {
        return Err("TLS ServerHello too short");
    }
    if ct_eq(&body[2..34], &HRR_RANDOM) {
        return Err("TLS HelloRetryRequest unsupported");
    }
    let sid_len = body[34] as usize;
    let mut off = 35 + sid_len;
    if off + 5 > body.len() {
        return Err("TLS ServerHello truncated");
    }
    let cs = u16::from_be_bytes([body[off], body[off + 1]]);
    let cipher = match cs {
        CS_CHACHA20_POLY1305_SHA256 => TlsCipherSuite::ChaCha20Poly1305Sha256,
        CS_AES_128_GCM_SHA256 => TlsCipherSuite::Aes128GcmSha256,
        _ => return Err("TLS server picked unsupported cipher suite"),
    };
    off += 3; // cipher_suite (2) + compression (1)
    let exts_len = u16::from_be_bytes([body[off], body[off + 1]]) as usize;
    off += 2;
    let exts_end = (off + exts_len).min(body.len());

    let mut is_tls13 = false;
    let mut server_pub: Option<[u8; 32]> = None;

    while off + 4 <= exts_end {
        let etype = u16::from_be_bytes([body[off], body[off + 1]]);
        let elen = u16::from_be_bytes([body[off + 2], body[off + 3]]) as usize;
        off += 4;
        if off + elen > exts_end {
            break;
        }
        let edata = &body[off..off + elen];
        if etype == 0x002B && elen == 2 && edata == [0x03, 0x04] {
            is_tls13 = true;
        } else if etype == 0x0033 && elen >= 36 {
            let group = u16::from_be_bytes([edata[0], edata[1]]);
            let klen = u16::from_be_bytes([edata[2], edata[3]]) as usize;
            if group == 0x001D && klen == 32 && 4 + 32 <= elen {
                let mut pk = [0u8; 32];
                pk.copy_from_slice(&edata[4..36]);
                server_pub = Some(pk);
            }
        }
        off += elen;
    }

    if !is_tls13 {
        return Err("TLS server does not support TLS 1.3");
    }
    let pub_key = server_pub.ok_or("TLS server did not provide X25519 key_share")?;
    Ok((cipher, pub_key))
}

/// Parses all DER X.509 certificates from a TLS 1.3 `Certificate` handshake payload (RFC 8446 §4.4.2).
fn parse_tls13_certificate_list(cert_body: &[u8]) -> Result<Vec<Vec<u8>>, &'static str> {
    if cert_body.len() < 4 {
        return Err("TLS Certificate message too short");
    }
    let ctx_len = cert_body[0] as usize;
    let mut off = 1 + ctx_len;
    if off + 3 > cert_body.len() {
        return Err("TLS Certificate list truncated");
    }
    let list_len = ((cert_body[off] as usize) << 16)
        | ((cert_body[off + 1] as usize) << 8)
        | (cert_body[off + 2] as usize);
    off += 3;
    let list_end = (off + list_len).min(cert_body.len());

    let mut certs = Vec::new();
    while off + 5 <= list_end && certs.len() < 12 {
        let cert_len = ((cert_body[off] as usize) << 16)
            | ((cert_body[off + 1] as usize) << 8)
            | (cert_body[off + 2] as usize);
        off += 3;
        if off + cert_len + 2 > list_end {
            return Err("TLS Certificate entry truncated");
        }
        certs.push(cert_body[off..off + cert_len].to_vec());
        off += cert_len;
        let ext_len = u16::from_be_bytes([cert_body[off], cert_body[off + 1]]) as usize;
        off += 2;
        if off + ext_len > list_end {
            return Err("TLS Certificate entry extensions truncated");
        }
        off += ext_len;
    }
    if certs.is_empty() {
        return Err("TLS server sent empty certificate chain");
    }
    Ok(certs)
}

/// Verifies RFC 8446 §4.4.3 `CertificateVerify` signature against the leaf X.509 public key.
fn verify_tls13_cert_verify(
    scheme: u16,
    leaf_key: &OwnedPublicKey,
    signed_content: &[u8],
    sig: &[u8],
) -> bool {
    match (scheme, leaf_key) {
        (0x0804, OwnedPublicKey::Rsa { n, e }) => {
            rsa::verify_pss(n, e, HashAlg::Sha256, signed_content, sig, true)
        }
        (0x0805, OwnedPublicKey::Rsa { n, e }) => {
            rsa::verify_pss(n, e, HashAlg::Sha384, signed_content, sig, true)
        }
        (0x0806, OwnedPublicKey::Rsa { n, e }) => {
            rsa::verify_pss(n, e, HashAlg::Sha512, signed_content, sig, true)
        }
        (0x0403, OwnedPublicKey::EcP256(pub_bytes)) => {
            p256::verify_ecdsa_p256_der(pub_bytes, signed_content, sig)
        }
        (0x0807, OwnedPublicKey::Ed25519(pk)) => {
            if sig.len() != 64 {
                return false;
            }
            let mut s64 = [0u8; 64];
            s64.copy_from_slice(sig);
            ed25519::verify(pk, signed_content, &s64)
        }
        _ => false,
    }
}

/// Best-effort ASN.1 DER scan of the leaf certificate in a TLS 1.3 `Certificate` message
/// to extract the last `commonName` (`OID 2.5.4.3 = 06 03 55 04 03`) string (Subject CN).
fn extract_first_cert_cn(cert_body: &[u8]) -> Option<String> {
    if cert_body.len() < 8 {
        return None;
    }
    let ctx_len = cert_body[0] as usize;
    let off = 1 + ctx_len;
    if off + 6 > cert_body.len() {
        return None;
    }
    // Certificate list length (3B) + first cert_data length (3B)
    let c0_len = ((cert_body[off + 3] as usize) << 16)
        | ((cert_body[off + 4] as usize) << 8)
        | (cert_body[off + 5] as usize);
    let cert_start = off + 6;
    let cert_end = (cert_start + c0_len).min(cert_body.len());
    let der = &cert_body[cert_start..cert_end];

    let oid_cn: [u8; 5] = [0x06, 0x03, 0x55, 0x04, 0x03];
    let mut found: Option<String> = None;
    let mut i = 0;
    while i + 7 < der.len() {
        if der[i..i + 5] == oid_cn {
            let tag = der[i + 5];
            let slen = der[i + 6] as usize;
            if matches!(tag, 0x0C | 0x13 | 0x16) && slen > 0 && slen <= 128 && i + 7 + slen <= der.len()
            {
                if let Ok(s) = core::str::from_utf8(&der[i + 7..i + 7 + slen]) {
                    found = Some(String::from(s));
                }
            }
        }
        i += 1;
    }
    found
}
