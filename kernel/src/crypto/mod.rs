//! # Pure `#![no_std]` Artan OS Cryptography Subsystem (`kernel/src/crypto/mod.rs`)
//!
//! Zero-dependency cryptographic primitives powering Phase 18B:
//! - FIPS 180-4 `SHA-256` & `SHA-512` + `HMAC-SHA256` + `HKDF-SHA256` (`sha256.rs`)
//! - RFC 8439 `ChaCha20-Poly1305` AEAD (`chacha20.rs`)
//! - FIPS 197 `AES-128` + NIST SP 800-38D `AES-128-GCM` AEAD (`aes_gcm.rs`)
//! - RFC 7748 `X25519` ECDHE (`x25519.rs`)
//! - RFC 8032 `Ed25519` Digital Signatures (`ed25519.rs`)
//! - Fast-key-erasure `CSPRNG` (`rng.rs`)
//! - `.artapp` & System Update Ed25519 signing/verification (`pkg_sign.rs`)

pub mod aes_gcm;
pub mod chacha20;
pub mod ed25519;
pub mod p256;
pub mod pkg_sign;
pub mod rng;
pub mod rsa;
pub mod sha256;
pub mod x25519;
pub mod x509;

use crate::serial_println;

/// Outcome of the built-in RFC/NIST cryptographic self-test suite.
#[derive(Debug, Clone, Copy)]
pub struct CryptoSelfTestReport {
    pub sha_hkdf: bool,
    pub chacha20_poly1305: bool,
    pub aes128_gcm: bool,
    pub x25519: bool,
    pub ed25519: bool,
    pub rsa_pss: bool,
    pub ecdsa_p256: bool,
    pub x509: bool,
}

impl CryptoSelfTestReport {
    pub const fn all_ok(&self) -> bool {
        self.sha_hkdf
            && self.chacha20_poly1305
            && self.aes128_gcm
            && self.x25519
            && self.ed25519
            && self.rsa_pss
            && self.ecdsa_p256
            && self.x509
    }
}

/// Executes all built-in NIST/RFC test vectors and logs the verification status.
pub fn run_self_tests() -> CryptoSelfTestReport {
    let report = CryptoSelfTestReport {
        sha_hkdf: sha256::self_test(),
        chacha20_poly1305: chacha20::self_test(),
        aes128_gcm: aes_gcm::self_test(),
        x25519: x25519::self_test(),
        ed25519: ed25519::self_test(),
        rsa_pss: rsa::self_test(),
        ecdsa_p256: p256::self_test(),
        x509: x509::self_test(),
    };
    serial_println!(
        "[CRYPTO] Self-tests: SHA/HKDF={} ChaCha20-Poly1305={} AES-128-GCM={} X25519={} Ed25519={} RSA-PSS={} ECDSA-P256={} X509={} -> ok={}",
        report.sha_hkdf,
        report.chacha20_poly1305,
        report.aes128_gcm,
        report.x25519,
        report.ed25519,
        report.rsa_pss,
        report.ecdsa_p256,
        report.x509,
        report.all_ok()
    );
    report
}

/// Formats bytes as lowercase hexadecimal string.
pub fn hex_encode(bytes: &[u8]) -> alloc::string::String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = alloc::string::String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0x0F) as usize] as char);
    }
    s
}

/// Decodes a fixed-length lowercase/uppercase hex string into `[u8; 32]`.
pub fn hex_decode_32(s: &str) -> Option<[u8; 32]> {
    let t = s.trim();
    if t.len() != 64 {
        return None;
    }
    let nibble = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let b = t.as_bytes();
    let mut out = [0u8; 32];
    for i in 0..32 {
        let hi = nibble(b[i * 2])?;
        let lo = nibble(b[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}
