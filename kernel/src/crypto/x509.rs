//! # Pure `#![no_std]` X.509v3 ASN.1 DER Parser, Root CA Store & Chain Verifier (`kernel/src/crypto/x509.rs`)
//!
//! Zero-dependency RFC 5280 / RFC 6125 WebPKI certificate verification engine:
//! - Strict ASN.1 DER parser (`TBSCertificate`, `Validity`, `SubjectPublicKeyInfo`,
//!   `BasicConstraints`, `SubjectAltName` DNS + IP),
//! - Pure-Rust Base64/PEM loader for `/System/Security/roots.ca` (+ `/Data/System/custom_roots.ca`),
//! - Cryptographic chain verification supporting **RSA-PSS**, **RSA-PKCS#1 v1.5** (SHA-256/384/512),
//!   **ECDSA P-256 (SHA-256)**, and **Ed25519**,
//! - RFC 6125 SAN hostname & single-label wildcard matching + CMOS/NTP UTC validity enforcement.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::crypto::sha256::HashAlg;
use crate::crypto::{ed25519, p256, rsa};
use crate::drivers::rtc;
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

// ============================================================================
// Standard ASN.1 OID Byte Sequences (Value bytes without tag 0x06 + length)
// ============================================================================

const OID_RSA_ENCRYPTION: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01]; // 1.2.840.113549.1.1.1
const OID_RSA_PSS: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0a]; // 1.2.840.113549.1.1.10
const OID_SHA256_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0b]; // 1.2.840.113549.1.1.11
const OID_SHA384_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0c]; // 1.2.840.113549.1.1.12
const OID_SHA512_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x0d]; // 1.2.840.113549.1.1.13

const OID_EC_PUBLIC_KEY: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01]; // 1.2.840.10045.2.1
const OID_PRIME256V1: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07]; // 1.2.840.10045.3.1.7
const OID_ECDSA_SHA256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02]; // 1.2.840.10045.4.3.2
const OID_ED25519: &[u8] = &[0x2b, 0x65, 0x70]; // 1.3.101.112

const OID_SHA256: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01]; // 2.16.840.1.101.3.4.2.1
const OID_SHA384: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02]; // 2.16.840.1.101.3.4.2.2
const OID_SHA512: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03]; // 2.16.840.1.101.3.4.2.3

const OID_COMMON_NAME: &[u8] = &[0x55, 0x04, 0x03]; // 2.5.4.3
const OID_ORG_NAME: &[u8] = &[0x55, 0x04, 0x0a]; // 2.5.4.10
const OID_ORG_UNIT: &[u8] = &[0x55, 0x04, 0x0b]; // 2.5.4.11

const OID_EXT_SAN: &[u8] = &[0x55, 0x1d, 0x11]; // 2.5.29.17
const OID_EXT_BASIC_CONSTRAINTS: &[u8] = &[0x55, 0x1d, 0x13]; // 2.5.29.19

// ============================================================================
// Public Types
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CertSigAlg {
    RsaPkcs1(HashAlg),
    RsaPss(HashAlg),
    EcdsaP256Sha256,
    Ed25519,
    Unsupported,
}

#[derive(Debug, Clone)]
pub enum SubjectPublicKey<'a> {
    Rsa { n: &'a [u8], e: &'a [u8] },
    EcP256(&'a [u8]),
    Ed25519([u8; 32]),
    Unsupported,
}

impl<'a> SubjectPublicKey<'a> {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::Rsa { n, .. } => {
                let mut s = *n;
                while s.first() == Some(&0) {
                    s = &s[1..];
                }
                if s.len() >= 480 {
                    "RSA-4096"
                } else if s.len() >= 360 {
                    "RSA-3072"
                } else {
                    "RSA-2048"
                }
            }
            Self::EcP256(_) => "ECDSA-P256",
            Self::Ed25519(_) => "Ed25519",
            Self::Unsupported => "Other",
        }
    }
}

/// Owned public key extracted from a TLS leaf certificate for `CertificateVerify`.
#[derive(Debug, Clone)]
pub enum OwnedPublicKey {
    Rsa { n: Vec<u8>, e: Vec<u8> },
    EcP256(Vec<u8>),
    Ed25519([u8; 32]),
    Unsupported,
}

impl<'a> From<&SubjectPublicKey<'a>> for OwnedPublicKey {
    fn from(pk: &SubjectPublicKey<'a>) -> Self {
        match pk {
            SubjectPublicKey::Rsa { n, e } => Self::Rsa {
                n: n.to_vec(),
                e: e.to_vec(),
            },
            SubjectPublicKey::EcP256(b) => Self::EcP256(b.to_vec()),
            SubjectPublicKey::Ed25519(k) => Self::Ed25519(*k),
            SubjectPublicKey::Unsupported => Self::Unsupported,
        }
    }
}

#[derive(Debug, Clone)]
pub struct X509Cert<'a> {
    pub tbs_der: &'a [u8],
    pub version: u8,
    pub sig_alg: CertSigAlg,
    pub issuer_der: &'a [u8],
    pub subject_der: &'a [u8],
    pub subject_cn: String,
    pub issuer_cn: String,
    pub not_before: i64,
    pub not_after: i64,
    pub public_key: SubjectPublicKey<'a>,
    pub is_ca: bool,
    pub path_len: Option<u32>,
    pub san_dns: Vec<String>,
    pub san_ips: Vec<Vec<u8>>,
    pub signature: &'a [u8],
}

#[derive(Debug, Clone)]
pub struct VerifiedChainInfo {
    pub leaf_cn: String,
    pub root_name: String,
    pub chain_len: usize,
    pub leaf_key: OwnedPublicKey,
}

#[derive(Debug, Clone)]
pub struct RootCaSummary {
    pub subject: String,
    pub key_kind: &'static str,
    pub not_after_year: u16,
    pub is_custom: bool,
}

struct StoredRootCa {
    der: Vec<u8>,
    subject_label: String,
    key_kind: &'static str,
    not_after_year: u16,
    is_custom: bool,
}

static ROOT_STORE: IrqSpinLock<Vec<StoredRootCa>> = IrqSpinLock::new(Vec::new());

// ============================================================================
// Strict ASN.1 DER Reader
// ============================================================================

struct DerReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> DerReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn is_empty(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn peek_tag(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    /// Reads one ASN.1 DER TLV returning `(tag, full_tlv_slice, value_slice)`.
    fn read_tlv(&mut self) -> Option<(u8, &'a [u8], &'a [u8])> {
        if self.pos + 2 > self.data.len() {
            return None;
        }
        let start = self.pos;
        let tag = self.data[self.pos];
        self.pos += 1;
        let len_byte = self.data[self.pos];
        self.pos += 1;

        let len: usize = if (len_byte & 0x80) == 0 {
            len_byte as usize
        } else {
            let nbytes = (len_byte & 0x7F) as usize;
            if nbytes == 0 || nbytes > 4 || self.pos + nbytes > self.data.len() {
                return None;
            }
            let mut l = 0usize;
            for i in 0..nbytes {
                l = (l << 8) | (self.data[self.pos + i] as usize);
            }
            self.pos += nbytes;
            l
        };

        if self.pos.checked_add(len)? > self.data.len() {
            return None;
        }
        let val = &self.data[self.pos..self.pos + len];
        self.pos += len;
        let full = &self.data[start..self.pos];
        Some((tag, full, val))
    }

    fn read_expect(&mut self, expected_tag: u8) -> Option<(&'a [u8], &'a [u8])> {
        let (tag, full, val) = self.read_tlv()?;
        if tag != expected_tag {
            return None;
        }
        Some((full, val))
    }

    fn read_seq(&mut self) -> Option<DerReader<'a>> {
        let (_, val) = self.read_expect(0x30)?;
        Some(DerReader::new(val))
    }

    fn read_oid(&mut self) -> Option<&'a [u8]> {
        let (_, val) = self.read_expect(0x06)?;
        Some(val)
    }

    fn read_int_raw(&mut self) -> Option<&'a [u8]> {
        let (_, val) = self.read_expect(0x02)?;
        if val.is_empty() {
            return None;
        }
        Some(val)
    }

    fn read_bit_string(&mut self) -> Option<&'a [u8]> {
        let (_, val) = self.read_expect(0x03)?;
        if val.is_empty() || val[0] != 0 {
            return None;
        }
        Some(&val[1..])
    }
}

fn parse_two_digits(b: &[u8]) -> Option<u32> {
    if b.len() < 2 || !b[0].is_ascii_digit() || !b[1].is_ascii_digit() {
        return None;
    }
    Some(((b[0] - b'0') as u32) * 10 + ((b[1] - b'0') as u32))
}

fn parse_asn1_time(tag: u8, val: &[u8]) -> Option<i64> {
    let (year, rest) = match tag {
        0x17 => {
            // UTCTime: YYMMDDHHMMSSZ (RFC 5280 §4.1.2.5.1)
            if val.len() < 13 || *val.last()? != b'Z' {
                return None;
            }
            let yy = parse_two_digits(&val[0..2])? as u16;
            let yr = if yy >= 50 { 1900 + yy } else { 2000 + yy };
            (yr, &val[2..])
        }
        0x18 => {
            // GeneralizedTime: YYYYMMDDHHMMSSZ
            if val.len() < 15 || *val.last()? != b'Z' {
                return None;
            }
            let c = parse_two_digits(&val[0..2])? as u16;
            let y = parse_two_digits(&val[2..4])? as u16;
            (c * 100 + y, &val[4..])
        }
        _ => return None,
    };
    let month = parse_two_digits(&rest[0..2])? as u8;
    let day = parse_two_digits(&rest[2..4])? as u8;
    let hour = parse_two_digits(&rest[4..6])? as u8;
    let minute = parse_two_digits(&rest[6..8])? as u8;
    let second = parse_two_digits(&rest[8..10])? as u8;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    Some(rtc::civil_to_epoch_secs(year, month, day, hour, minute, second.min(59)))
}

fn parse_sig_alg(seq: &mut DerReader<'_>) -> CertSigAlg {
    let Some(oid) = seq.read_oid() else {
        return CertSigAlg::Unsupported;
    };
    if oid == OID_SHA256_RSA {
        CertSigAlg::RsaPkcs1(HashAlg::Sha256)
    } else if oid == OID_SHA384_RSA {
        CertSigAlg::RsaPkcs1(HashAlg::Sha384)
    } else if oid == OID_SHA512_RSA {
        CertSigAlg::RsaPkcs1(HashAlg::Sha512)
    } else if oid == OID_ECDSA_SHA256 {
        CertSigAlg::EcdsaP256Sha256
    } else if oid == OID_ED25519 {
        CertSigAlg::Ed25519
    } else if oid == OID_RSA_PSS {
        // Parse optional RSASSA-PSS-params SEQUENCE { [0] hashAlgorithm AlgorithmIdentifier ... }
        let mut hash = HashAlg::Sha256;
        if let Some(mut params) = seq.read_seq() {
            while !params.is_empty() {
                let Some((tag, _, val)) = params.read_tlv() else {
                    break;
                };
                if tag == 0xA0 {
                    let mut inner = DerReader::new(val);
                    if let Some(mut alg_seq) = inner.read_seq() {
                        if let Some(h_oid) = alg_seq.read_oid() {
                            if h_oid == OID_SHA256 {
                                hash = HashAlg::Sha256;
                            } else if h_oid == OID_SHA384 {
                                hash = HashAlg::Sha384;
                            } else if h_oid == OID_SHA512 {
                                hash = HashAlg::Sha512;
                            }
                        }
                    }
                }
            }
        }
        CertSigAlg::RsaPss(hash)
    } else {
        CertSigAlg::Unsupported
    }
}

fn extract_name_label(name_val: &[u8]) -> String {
    let mut r = DerReader::new(name_val);
    let mut cn: Option<String> = None;
    let mut org: Option<String> = None;
    let mut ou: Option<String> = None;
    while !r.is_empty() {
        let Some((tag, _, set_val)) = r.read_tlv() else {
            break;
        };
        if tag != 0x31 {
            continue;
        }
        let mut set_r = DerReader::new(set_val);
        while !set_r.is_empty() {
            let Some(mut atv) = set_r.read_seq() else {
                break;
            };
            let Some(oid) = atv.read_oid() else {
                continue;
            };
            let Some((_, _, sval)) = atv.read_tlv() else {
                continue;
            };
            if let Ok(s) = core::str::from_utf8(sval) {
                if oid == OID_COMMON_NAME {
                    cn = Some(String::from(s));
                } else if oid == OID_ORG_NAME && org.is_none() {
                    org = Some(String::from(s));
                } else if oid == OID_ORG_UNIT && ou.is_none() {
                    ou = Some(String::from(s));
                }
            }
        }
    }
    cn.or(org).or(ou).unwrap_or_default()
}

fn parse_spki<'a>(spki: &mut DerReader<'a>) -> SubjectPublicKey<'a> {
    let Some(mut alg_seq) = spki.read_seq() else {
        return SubjectPublicKey::Unsupported;
    };
    let Some(alg_oid) = alg_seq.read_oid() else {
        return SubjectPublicKey::Unsupported;
    };
    let Some(key_bits) = spki.read_bit_string() else {
        return SubjectPublicKey::Unsupported;
    };

    if alg_oid == OID_RSA_ENCRYPTION {
        let mut kr = DerReader::new(key_bits);
        let Some(mut rsa_seq) = kr.read_seq() else {
            return SubjectPublicKey::Unsupported;
        };
        let (Some(mut n), Some(mut e)) = (rsa_seq.read_int_raw(), rsa_seq.read_int_raw()) else {
            return SubjectPublicKey::Unsupported;
        };
        while n.len() > 1 && n[0] == 0 {
            n = &n[1..];
        }
        while e.len() > 1 && e[0] == 0 {
            e = &e[1..];
        }
        SubjectPublicKey::Rsa { n, e }
    } else if alg_oid == OID_EC_PUBLIC_KEY {
        let Some(curve_oid) = alg_seq.read_oid() else {
            return SubjectPublicKey::Unsupported;
        };
        if curve_oid == OID_PRIME256V1 && key_bits.len() == 65 && key_bits[0] == 0x04 {
            SubjectPublicKey::EcP256(key_bits)
        } else {
            SubjectPublicKey::Unsupported
        }
    } else if alg_oid == OID_ED25519 && key_bits.len() == 32 {
        let mut k = [0u8; 32];
        k.copy_from_slice(key_bits);
        SubjectPublicKey::Ed25519(k)
    } else {
        SubjectPublicKey::Unsupported
    }
}

fn parse_extensions(
    exts_wrapper: &[u8],
    is_ca: &mut bool,
    path_len: &mut Option<u32>,
    san_dns: &mut Vec<String>,
    san_ips: &mut Vec<Vec<u8>>,
) {
    let mut wr = DerReader::new(exts_wrapper);
    let Some(mut seq) = wr.read_seq() else {
        return;
    };
    while !seq.is_empty() {
        let Some(mut ext) = seq.read_seq() else {
            break;
        };
        let Some(oid) = ext.read_oid() else {
            continue;
        };
        // Optional BOOLEAN critical (0x01)
        if ext.peek_tag() == Some(0x01) {
            let _ = ext.read_tlv();
        }
        let Some((_, oct_val)) = ext.read_expect(0x04) else {
            continue;
        };

        if oid == OID_EXT_BASIC_CONSTRAINTS {
            let mut bcr = DerReader::new(oct_val);
            if let Some(mut bc_seq) = bcr.read_seq() {
                if bc_seq.peek_tag() == Some(0x01) {
                    if let Some((_, _, bval)) = bc_seq.read_tlv() {
                        *is_ca = bval.first().copied().unwrap_or(0) != 0;
                    }
                }
                if bc_seq.peek_tag() == Some(0x02) {
                    if let Some(pl) = bc_seq.read_int_raw() {
                        let mut v = 0u32;
                        for &b in pl.iter().take(4) {
                            v = (v << 8) | (b as u32);
                        }
                        *path_len = Some(v);
                    }
                }
            }
        } else if oid == OID_EXT_SAN {
            let mut sr = DerReader::new(oct_val);
            if let Some(mut names) = sr.read_seq() {
                while !names.is_empty() {
                    let Some((ntag, _, nval)) = names.read_tlv() else {
                        break;
                    };
                    if ntag == 0x82 {
                        // dNSName (IA5String)
                        if let Ok(s) = core::str::from_utf8(nval) {
                            san_dns.push(String::from(s));
                        }
                    } else if ntag == 0x87 && (nval.len() == 4 || nval.len() == 16) {
                        // iPAddress (IPv4 4B or IPv6 16B)
                        san_ips.push(nval.to_vec());
                    }
                }
            }
        }
    }
}

/// Parses a single DER-encoded X.509 certificate.
pub fn parse_cert<'a>(der: &'a [u8]) -> Result<X509Cert<'a>, &'static str> {
    let mut top = DerReader::new(der);
    let mut cert_seq = top.read_seq().ok_or("X.509 invalid outer SEQUENCE")?;

    let (tbs_der, tbs_val) = cert_seq
        .read_expect(0x30)
        .ok_or("X.509 missing TBSCertificate")?;
    let mut outer_alg_seq = cert_seq
        .read_seq()
        .ok_or("X.509 missing outer signatureAlgorithm")?;
    let sig_alg = parse_sig_alg(&mut outer_alg_seq);
    let signature = cert_seq
        .read_bit_string()
        .ok_or("X.509 missing signatureValue BIT STRING")?;

    let mut tbs = DerReader::new(tbs_val);
    let mut version = 0u8;
    if tbs.peek_tag() == Some(0xA0) {
        let (_, _, vwrap) = tbs.read_tlv().ok_or("X.509 invalid version tag")?;
        let mut vr = DerReader::new(vwrap);
        let vint = vr.read_int_raw().ok_or("X.509 invalid version int")?;
        version = vint.last().copied().unwrap_or(0);
    }

    // serialNumber (INTEGER) + inner signature AlgorithmIdentifier
    let _serial = tbs.read_int_raw().ok_or("X.509 missing serialNumber")?;
    let _inner_sig = tbs.read_seq().ok_or("X.509 missing tbs signature")?;

    // issuer Name
    let (issuer_der, issuer_val) = tbs.read_expect(0x30).ok_or("X.509 missing issuer")?;
    let issuer_cn = extract_name_label(issuer_val);

    // validity SEQUENCE { notBefore, notAfter }
    let mut val_seq = tbs.read_seq().ok_or("X.509 missing validity")?;
    let (t1, _, v1) = val_seq.read_tlv().ok_or("X.509 missing notBefore")?;
    let (t2, _, v2) = val_seq.read_tlv().ok_or("X.509 missing notAfter")?;
    let not_before = parse_asn1_time(t1, v1).ok_or("X.509 invalid notBefore time")?;
    let not_after = parse_asn1_time(t2, v2).ok_or("X.509 invalid notAfter time")?;

    // subject Name
    let (subject_der, subject_val) = tbs.read_expect(0x30).ok_or("X.509 missing subject")?;
    let subject_cn = extract_name_label(subject_val);

    // subjectPublicKeyInfo
    let mut spki_seq = tbs.read_seq().ok_or("X.509 missing SPKI")?;
    let public_key = parse_spki(&mut spki_seq);

    // Optional issuerUniqueID [1], subjectUniqueID [2], extensions [3]
    let mut is_ca = false;
    let mut path_len = None;
    let mut san_dns = Vec::new();
    let mut san_ips = Vec::new();
    while !tbs.is_empty() {
        let Some((tag, _, eval)) = tbs.read_tlv() else {
            break;
        };
        if tag == 0xA3 {
            parse_extensions(eval, &mut is_ca, &mut path_len, &mut san_dns, &mut san_ips);
        }
    }

    Ok(X509Cert {
        tbs_der,
        version,
        sig_alg,
        issuer_der,
        subject_der,
        subject_cn,
        issuer_cn,
        not_before,
        not_after,
        public_key,
        is_ca,
        path_len,
        san_dns,
        san_ips,
        signature,
    })
}

// ============================================================================
// RFC 6125 Hostname / SAN Matching & Cryptographic Verification
// ============================================================================

fn dns_pattern_matches(pattern: &str, host: &str) -> bool {
    let p = pattern.trim().trim_end_matches('.').to_ascii_lowercase();
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if p.is_empty() || h.is_empty() {
        return false;
    }
    if p == h {
        return true;
    }
    // Single-label leftmost wildcard `*.example.com` (RFC 6125 §6.4.3)
    if let Some(suffix) = p.strip_prefix("*.") {
        // Must contain at least one dot in suffix (reject `*.com`, `*`)
        if !suffix.contains('.') || suffix.contains('*') {
            return false;
        }
        if let Some((first_label, rest)) = h.split_once('.') {
            return !first_label.is_empty() && rest == suffix;
        }
    }
    false
}

impl<'a> X509Cert<'a> {
    /// Checks RFC 6125 SAN DNS / IP / fallback CN hostname matching.
    pub fn matches_hostname(&self, host: &str) -> bool {
        let trimmed = host.trim().trim_matches(|c| c == '[' || c == ']');
        if trimmed.is_empty() {
            return false;
        }
        if let Some(ip4) = crate::drivers::net::parse_ipv4(trimmed) {
            return self.san_ips.iter().any(|ip| ip.as_slice() == ip4);
        }
        if let Some(ip6) = crate::drivers::net::ipv6::parse_ipv6(trimmed) {
            return self.san_ips.iter().any(|ip| ip.as_slice() == ip6);
        }
        if !self.san_dns.is_empty() {
            return self.san_dns.iter().any(|pat| dns_pattern_matches(pat, trimmed));
        }
        dns_pattern_matches(&self.subject_cn, trimmed)
    }

    pub fn is_valid_at(&self, now_utc: i64) -> bool {
        now_utc >= self.not_before && now_utc <= self.not_after
    }
}

/// Cryptographically verifies `child`'s X.509 signature using `issuer`'s public key.
pub fn verify_cert_signature(child: &X509Cert<'_>, issuer: &X509Cert<'_>) -> bool {
    match (child.sig_alg, &issuer.public_key) {
        (CertSigAlg::RsaPkcs1(alg), SubjectPublicKey::Rsa { n, e }) => {
            rsa::verify_pkcs1v15(n, e, alg, child.tbs_der, child.signature)
        }
        (CertSigAlg::RsaPss(alg), SubjectPublicKey::Rsa { n, e }) => {
            rsa::verify_pss(n, e, alg, child.tbs_der, child.signature, false)
        }
        (CertSigAlg::EcdsaP256Sha256, SubjectPublicKey::EcP256(pub_bytes)) => {
            p256::verify_ecdsa_p256_der(pub_bytes, child.tbs_der, child.signature)
        }
        (CertSigAlg::Ed25519, SubjectPublicKey::Ed25519(pk)) => {
            if child.signature.len() != 64 {
                return false;
            }
            let mut sig = [0u8; 64];
            sig.copy_from_slice(child.signature);
            ed25519::verify(pk, child.tbs_der, &sig)
        }
        _ => false,
    }
}

// ============================================================================
// Pure-Rust Base64 & PEM Root CA Trust Store (`/System/Security/roots.ca`)
// ============================================================================

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut quad = [0u8; 4];
    let mut qlen = 0usize;
    let mut pad = 0usize;

    for &b in input {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            quad[qlen] = 0;
            qlen += 1;
            pad += 1;
        } else {
            if pad > 0 {
                return None;
            }
            quad[qlen] = b64_val(b)?;
            qlen += 1;
        }
        if qlen == 4 {
            out.push((quad[0] << 2) | (quad[1] >> 4));
            if pad < 2 {
                out.push((quad[1] << 4) | (quad[2] >> 2));
            }
            if pad < 1 {
                out.push((quad[2] << 6) | quad[3]);
            }
            qlen = 0;
            pad = 0;
        }
    }
    if qlen != 0 {
        return None;
    }
    Some(out)
}

/// Extracts all DER certificates enclosed in `-----BEGIN CERTIFICATE-----` PEM blocks.
pub fn parse_pem_certs(pem: &[u8]) -> Vec<Vec<u8>> {
    let Ok(text) = core::str::from_utf8(pem) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut in_block = false;
    let mut b64_buf = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t == "-----BEGIN CERTIFICATE-----" {
            in_block = true;
            b64_buf.clear();
        } else if t == "-----END CERTIFICATE-----" && in_block {
            in_block = false;
            if let Some(der) = base64_decode(&b64_buf) {
                if !der.is_empty() {
                    out.push(der);
                }
            }
            b64_buf.clear();
        } else if in_block {
            b64_buf.extend_from_slice(t.as_bytes());
        }
    }
    out
}

fn load_pem_into_store(path: &str, is_custom: bool, store: &mut Vec<StoredRootCa>) -> usize {
    let Ok(bytes) = fs::read_file(path) else {
        return 0;
    };
    let mut added = 0usize;
    for der in parse_pem_certs(&bytes) {
        let meta = match parse_cert(&der) {
            Ok(parsed) => {
                if matches!(parsed.public_key, SubjectPublicKey::Unsupported) {
                    None
                } else {
                    let dt = rtc::epoch_secs_to_datetime(parsed.not_after, 0);
                    let label = if !parsed.subject_cn.is_empty() {
                        parsed.subject_cn.clone()
                    } else {
                        String::from("(Unnamed Root CA)")
                    };
                    Some((label, parsed.public_key.kind_label(), dt.year))
                }
            }
            Err(_) => None,
        };
        if let Some((subject_label, key_kind, not_after_year)) = meta {
            store.push(StoredRootCa {
                der,
                subject_label,
                key_kind,
                not_after_year,
                is_custom,
            });
            added += 1;
        }
    }
    added
}

/// Loads `/System/Security/roots.ca` and optional `/Data/System/custom_roots.ca` into memory.
pub fn init_root_store() -> usize {
    let mut fresh = Vec::new();
    let sys_n = load_pem_into_store(crate::constants::PATH.CFG.ROOTS_CA, false, &mut fresh);
    let custom_n = load_pem_into_store(crate::constants::PATH.CFG.CUSTOM_ROOTS_CA, true, &mut fresh);
    let total = fresh.len();
    *ROOT_STORE.lock() = fresh;
    serial_println!(
        "[X509] Loaded {} trusted Root CA certificates from {} (+{} custom)",
        sys_n,
        crate::constants::PATH.CFG.ROOTS_CA,
        custom_n
    );
    total
}

/// Reloads the Root CA trust store from disk.
pub fn reload_root_store() -> usize {
    init_root_store()
}

/// Returns the number of loaded trusted Root CA certificates.
pub fn root_ca_count() -> usize {
    ROOT_STORE.lock().len()
}

/// Lists loaded trusted Root CA summaries for CLI (`crypto ca list`) & Settings UI.
pub fn list_root_cas() -> Vec<RootCaSummary> {
    ROOT_STORE
        .lock()
        .iter()
        .map(|r| RootCaSummary {
            subject: r.subject_label.clone(),
            key_kind: r.key_kind,
            not_after_year: r.not_after_year,
            is_custom: r.is_custom,
        })
        .collect()
}

// ============================================================================
// Full X.509 Certificate Chain Verification
// ============================================================================

/// Verifies a DER certificate chain against `roots` (leaf first, optional intermediates).
fn verify_chain_against_roots(
    der_chain: &[Vec<u8>],
    hostname: &str,
    now_utc: i64,
    roots: &[Vec<u8>],
) -> Result<VerifiedChainInfo, &'static str> {
    if der_chain.is_empty() {
        return Err("X.509 empty certificate chain");
    }

    let mut parsed_chain = Vec::with_capacity(der_chain.len());
    for raw in der_chain {
        parsed_chain.push(parse_cert(raw)?);
    }

    let leaf = &parsed_chain[0];
    if !hostname.is_empty() && !leaf.matches_hostname(hostname) {
        return Err("X.509 SAN/CN hostname mismatch");
    }
    if !leaf.is_valid_at(now_utc) {
        return Err("X.509 leaf certificate expired or not yet valid");
    }

    // Parse candidate roots lazily on match
    let mut parsed_roots = Vec::with_capacity(roots.len());
    for raw in roots {
        if let Ok(rc) = parse_cert(raw) {
            parsed_roots.push((raw.as_slice(), rc));
        }
    }

    // Direct pinned-leaf match
    for (raw_root, rc) in &parsed_roots {
        if *raw_root == der_chain[0].as_slice() && rc.is_valid_at(now_utc) {
            return Ok(VerifiedChainInfo {
                leaf_cn: leaf.subject_cn.clone(),
                root_name: rc.subject_cn.clone(),
                chain_len: 1,
                leaf_key: OwnedPublicKey::from(&leaf.public_key),
            });
        }
    }

    let mut cur_idx = 0usize;
    let mut visited = vec![false; parsed_chain.len()];
    visited[0] = true;
    let mut intermediates_used = 0u32;

    for depth in 0..6usize {
        let cur = &parsed_chain[cur_idx];

        // 1. Check if current certificate is directly signed by any trusted Root CA
        for (_, root) in &parsed_roots {
            if root.subject_der == cur.issuer_der {
                if !root.is_valid_at(now_utc) {
                    continue;
                }
                if verify_cert_signature(cur, root) {
                    return Ok(VerifiedChainInfo {
                        leaf_cn: leaf.subject_cn.clone(),
                        root_name: if root.subject_cn.is_empty() {
                            String::from("Trusted Root CA")
                        } else {
                            root.subject_cn.clone()
                        },
                        chain_len: depth + 2,
                        leaf_key: OwnedPublicKey::from(&leaf.public_key),
                    });
                }
            }
        }

        // 2. Otherwise search provided intermediates for the signing CA
        let mut next_idx: Option<usize> = None;
        for i in 1..parsed_chain.len() {
            if visited[i] {
                continue;
            }
            let cand = &parsed_chain[i];
            if cand.subject_der != cur.issuer_der {
                continue;
            }
            if !cand.is_ca {
                continue;
            }
            if let Some(max_pl) = cand.path_len {
                if intermediates_used > max_pl {
                    return Err("X.509 BasicConstraints pathLenConstraint exceeded");
                }
            }
            if !cand.is_valid_at(now_utc) {
                return Err("X.509 intermediate CA expired or not yet valid");
            }
            if verify_cert_signature(cur, cand) {
                next_idx = Some(i);
                break;
            }
        }

        match next_idx {
            Some(ni) => {
                visited[ni] = true;
                intermediates_used += 1;
                cur_idx = ni;
            }
            None => {
                return Err("X.509 certificate chain not anchored to trusted Root CA");
            }
        }
    }

    Err("X.509 certificate chain exceeds maximum depth")
}

/// Verifies a TLS server certificate chain against the loaded `/System/Security/roots.ca` trust store.
pub fn verify_chain(
    der_chain: &[Vec<u8>],
    hostname: &str,
    now_utc: i64,
) -> Result<VerifiedChainInfo, &'static str> {
    let roots: Vec<Vec<u8>> = ROOT_STORE.lock().iter().map(|r| r.der.clone()).collect();
    if roots.is_empty() {
        return Err("X.509 Root CA store is empty (/System/Security/roots.ca)");
    }
    verify_chain_against_roots(der_chain, hostname, now_utc, &roots)
}

// ============================================================================
// Self-Test (Synthetic X.509v3 Root CA -> Leaf Chain + SAN + Validity + Tamper)
// ============================================================================

fn der_tlv(tag: u8, val: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(val.len() + 5);
    out.push(tag);
    let len = val.len();
    if len < 128 {
        out.push(len as u8);
    } else if len <= 0xFF {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xFF) as u8);
    }
    out.extend_from_slice(val);
    out
}

fn der_seq(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for p in parts {
        body.extend_from_slice(p);
    }
    der_tlv(0x30, &body)
}

fn der_name_cn(cn: &str) -> Vec<u8> {
    let atv = der_seq(&[der_tlv(0x06, OID_COMMON_NAME), der_tlv(0x0C, cn.as_bytes())]);
    let rdn = der_tlv(0x31, &atv);
    der_seq(&[rdn])
}

fn build_synthetic_ed25519_cert(
    issuer_cn: &str,
    subject_cn: &str,
    subject_pub: &[u8; 32],
    signer_seed: &[u8; 32],
    is_ca: bool,
    san_dns: &[&str],
    san_ip4: Option<[u8; 4]>,
) -> Vec<u8> {
    let ver = der_tlv(0xA0, &der_tlv(0x02, &[2])); // v3
    let serial = der_tlv(0x02, &[1]);
    let alg = der_seq(&[der_tlv(0x06, OID_ED25519)]);
    let issuer = der_name_cn(issuer_cn);
    let validity = der_seq(&[
        der_tlv(0x17, b"200101000000Z"),
        der_tlv(0x17, b"400101000000Z"),
    ]);
    let subject = der_name_cn(subject_cn);

    let mut spki_bits = Vec::with_capacity(33);
    spki_bits.push(0);
    spki_bits.extend_from_slice(subject_pub);
    let spki = der_seq(&[alg.clone(), der_tlv(0x03, &spki_bits)]);

    let mut exts = Vec::new();
    if is_ca {
        let bc_val = der_seq(&[der_tlv(0x01, &[0xFF])]);
        exts.push(der_seq(&[
            der_tlv(0x06, OID_EXT_BASIC_CONSTRAINTS),
            der_tlv(0x01, &[0xFF]),
            der_tlv(0x04, &bc_val),
        ]));
    }
    if !san_dns.is_empty() || san_ip4.is_some() {
        let mut gnames = Vec::new();
        for &d in san_dns {
            gnames.push(der_tlv(0x82, d.as_bytes()));
        }
        if let Some(ip) = san_ip4 {
            gnames.push(der_tlv(0x87, &ip));
        }
        let san_val = der_seq(&gnames);
        exts.push(der_seq(&[
            der_tlv(0x06, OID_EXT_SAN),
            der_tlv(0x04, &san_val),
        ]));
    }
    let ext_field = der_tlv(0xA3, &der_seq(&exts));

    let tbs = der_seq(&[ver, serial, alg.clone(), issuer, validity, subject, spki, ext_field]);
    let sig = ed25519::sign(signer_seed, &tbs);
    let mut sig_bits = Vec::with_capacity(65);
    sig_bits.push(0);
    sig_bits.extend_from_slice(&sig);
    der_seq(&[tbs, alg, der_tlv(0x03, &sig_bits)])
}

/// Runs pure-Rust X.509v3 DER parser, SAN matching, validity window, and chain signature self-tests.
pub fn self_test() -> bool {
    let root_seed = [0x41u8; 32];
    let leaf_seed = [0x42u8; 32];
    let root_pub = ed25519::public_key(&root_seed);
    let leaf_pub = ed25519::public_key(&leaf_seed);

    let root_der = build_synthetic_ed25519_cert(
        "Artan Test Root CA",
        "Artan Test Root CA",
        &root_pub,
        &root_seed,
        true,
        &[],
        None,
    );
    let leaf_der = build_synthetic_ed25519_cert(
        "Artan Test Root CA",
        "api.artan.os",
        &leaf_pub,
        &root_seed,
        false,
        &["*.artan.os", "example.artan.os"],
        Some([10, 0, 2, 15]),
    );

    let roots = vec![root_der];
    let chain = vec![leaf_der.clone()];
    let ts_2026 = rtc::civil_to_epoch_secs(2026, 6, 1, 12, 0, 0);

    // 1. Valid wildcard SAN, exact SAN, and IP SAN
    let Ok(info) = verify_chain_against_roots(&chain, "sub.artan.os", ts_2026, &roots) else {
        return false;
    };
    if info.root_name != "Artan Test Root CA" || info.chain_len != 2 {
        return false;
    }
    if verify_chain_against_roots(&chain, "example.artan.os", ts_2026, &roots).is_err() {
        return false;
    }
    if verify_chain_against_roots(&chain, "10.0.2.15", ts_2026, &roots).is_err() {
        return false;
    }

    // 2. Hostname mismatch / multi-label wildcard rejection
    if verify_chain_against_roots(&chain, "evil.example.com", ts_2026, &roots).is_ok() {
        return false;
    }
    if verify_chain_against_roots(&chain, "artan.os", ts_2026, &roots).is_ok() {
        return false;
    }
    if verify_chain_against_roots(&chain, "a.b.artan.os", ts_2026, &roots).is_ok() {
        return false;
    }

    // 3. Validity window rejection (before 2020 or after 2040)
    let ts_2019 = rtc::civil_to_epoch_secs(2019, 1, 1, 0, 0, 0);
    let ts_2045 = rtc::civil_to_epoch_secs(2045, 1, 1, 0, 0, 0);
    if verify_chain_against_roots(&chain, "sub.artan.os", ts_2019, &roots).is_ok() {
        return false;
    }
    if verify_chain_against_roots(&chain, "sub.artan.os", ts_2045, &roots).is_ok() {
        return false;
    }

    // 4. Tampered signature rejection
    let mut tampered = leaf_der;
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    if verify_chain_against_roots(&[tampered], "sub.artan.os", ts_2026, &roots).is_ok() {
        return false;
    }

    // 5. PEM roundtrip check
    let pem = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        "AAAA"
    );
    let decoded = parse_pem_certs(pem.as_bytes());
    decoded.len() == 1 && decoded[0] == [0, 0, 0]
}
