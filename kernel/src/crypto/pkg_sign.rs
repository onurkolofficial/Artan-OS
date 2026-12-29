//! # `.artapp` & System Update Ed25519 Digital Signing & Trust Verification
//! (`kernel/src/crypto/pkg_sign.rs`)
//!
//! Computes the canonical SHA-256 digest of an `.artapp` / `.artdrv` package's
//! non-signature sections, verifies RFC 8032 Ed25519 signatures against Artan OS's
//! built-in official release public key (`ARTAN_OFFICIAL_PUBKEY`, verification-only —
//! no private signing keys are embedded in the kernel binary) and
//! `/Data/System/trusted_keys.cfg`, and supports on-device signing using an explicit
//! developer-supplied Ed25519 seed.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::size_of;

use artan_shared::artapp::{
    crc32, find_section, get_section_entry, section_kind, verify_package, ArtAppHeader,
    ArtAppSection, ARTAPP_ARCH_X86_64, ARTAPP_FLAG_SIGNED, ARTAPP_MAGIC, ARTAPP_VERSION,
};

use crate::crypto::ed25519;
use crate::crypto::sha256::{ct_eq, Sha256};
use crate::crypto::{hex_decode_32, hex_encode};
use crate::fs;

/// Persistent custom developer trust store (`label=64-hex-pubkey`).
pub const TRUSTED_KEYS_PATH: &str = "/Data/System/trusted_keys.cfg";

/// Domain separation tag hashed before canonical `.artapp` sections.
const DOMAIN_TAG: &[u8] = b"ARTAPP-ED25519-V1\0";

/// Domain separation tag hashed before canonical `.artdrv` driver sections.
const DRV_DOMAIN_TAG: &[u8] = b"ARTDRV-ED25519-V1\0";

/// Domain separation tag hashed before canonical `.artupd` system update packages.
const UPD_DOMAIN_TAG: &[u8] = b"ARTUPD-ED25519-V1\0";

/// Official Artan OS Ed25519 release signing public key (verification-only; private key never lives in kernel).
pub const ARTAN_OFFICIAL_PUBKEY: [u8; 32] = [
    0x5b, 0x6c, 0xbc, 0xfc, 0x10, 0x2d, 0x42, 0x17, 0x09, 0xf8, 0x37, 0x4f, 0x84, 0x68, 0xd2, 0xda,
    0x42, 0xa3, 0x97, 0xf4, 0xd4, 0x7f, 0x61, 0xbf, 0x5e, 0xc0, 0xd0, 0x80, 0x3b, 0x57, 0x1f, 0xfb,
];

/// Cryptographic trust classification for an `.artapp` package or system update manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureStatus {
    /// Valid Ed25519 signature issued by the built-in Artan OS Official key.
    TrustedOfficial,
    /// Valid Ed25519 signature issued by a key trusted in `/Data/System/trusted_keys.cfg`.
    TrustedCustom(String),
    /// Cryptographically valid Ed25519 signature, but signer key is not in the trust store.
    ValidUntrusted([u8; 32]),
    /// Package carries a signature section that fails Ed25519 verification (tampered!).
    InvalidTampered,
    /// Package has valid CRC32 integrity but no Ed25519 signature section.
    Unsigned,
}

impl SignatureStatus {
    pub fn short_label(&self) -> &'static str {
        match self {
            Self::TrustedOfficial => "Trusted (Artan Official)",
            Self::TrustedCustom(_) => "Trusted (Custom Key)",
            Self::ValidUntrusted(_) => "Signed (Untrusted Key)",
            Self::InvalidTampered => "INVALID SIGNATURE",
            Self::Unsigned => "Unsigned",
        }
    }

    pub const fn is_tampered(&self) -> bool {
        matches!(self, Self::InvalidTampered)
    }

    pub const fn is_trusted(&self) -> bool {
        matches!(self, Self::TrustedOfficial | Self::TrustedCustom(_))
    }

    /// Encodes trust status as a compact integer code for Ring 3 `SYS_NET_OP (CRYPTO_VERIFY_PKG)`.
    pub const fn status_code(&self) -> u32 {
        match self {
            Self::Unsigned => 0,
            Self::TrustedOfficial => 1,
            Self::TrustedCustom(_) => 2,
            Self::ValidUntrusted(_) => 3,
            Self::InvalidTampered => 4,
        }
    }
}

/// Computes the canonical SHA-256 digest over all non-`SIGNATURE` sections of an `.artapp` buffer.
pub fn compute_artapp_digest(bytes: &[u8]) -> Result<[u8; 32], &'static str> {
    let hdr = verify_package(bytes)?;
    let mut h = Sha256::new();
    h.update(DOMAIN_TAG);

    for i in 0..(hdr.section_count as usize) {
        let sec = get_section_entry(bytes, i).ok_or("ARTAPP: Missing section entry")?;
        if sec.kind == section_kind::SIGNATURE {
            continue;
        }
        let start = sec.offset as usize;
        let end = start
            .checked_add(sec.length as usize)
            .ok_or("ARTAPP: Section bounds overflow")?;
        if end > bytes.len() {
            return Err("ARTAPP: Section out of bounds");
        }
        h.update(&sec.kind.to_le_bytes());
        h.update(&sec.length.to_le_bytes());
        h.update(&bytes[start..end]);
    }
    Ok(h.finalize())
}

/// Loads custom trusted Ed25519 keys from `/Data/System/trusted_keys.cfg`.
pub fn list_trusted_keys() -> Vec<(String, [u8; 32])> {
    let mut out = Vec::new();
    if let Ok(raw) = fs::read_file(TRUSTED_KEYS_PATH) {
        if let Ok(text) = core::str::from_utf8(&raw) {
            for line in text.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                if let Some((label, hex)) = t.split_once('=') {
                    if let Some(pk) = hex_decode_32(hex) {
                        out.push((String::from(label.trim()), pk));
                    }
                }
            }
        }
    }
    out
}

/// Adds a trusted Ed25519 public key to `/Data/System/trusted_keys.cfg`.
pub fn add_trusted_key(label: &str, pubkey: [u8; 32]) -> Result<(), &'static str> {
    let clean = label.trim();
    if clean.is_empty() {
        return Err("Trusted key label cannot be empty");
    }
    let mut keys = list_trusted_keys();
    keys.retain(|(l, pk)| !l.eq_ignore_ascii_case(clean) && !ct_eq(pk, &pubkey));
    keys.push((String::from(clean), pubkey));

    let mut body = String::from("# Artan OS Trusted Ed25519 Package Signing Keys\n");
    for (l, pk) in &keys {
        body.push_str(&format!("{}={}\n", l, hex_encode(pk)));
    }
    fs::write_file(TRUSTED_KEYS_PATH, body.as_bytes())
}

fn classify_pubkey(pubkey: &[u8; 32]) -> SignatureStatus {
    if ct_eq(pubkey, &ARTAN_OFFICIAL_PUBKEY) {
        return SignatureStatus::TrustedOfficial;
    }
    for (label, pk) in list_trusted_keys() {
        if ct_eq(&pk, pubkey) {
            return SignatureStatus::TrustedCustom(label);
        }
    }
    SignatureStatus::ValidUntrusted(*pubkey)
}

/// Validates an `.artapp` binary's CRC32 integrity and Ed25519 digital signature.
pub fn verify_artapp_bytes(bytes: &[u8]) -> Result<SignatureStatus, &'static str> {
    let hdr = verify_package(bytes)?;
    let Some(sig_sec) = find_section(bytes, section_kind::SIGNATURE) else {
        if (hdr.flags & ARTAPP_FLAG_SIGNED) != 0 {
            return Ok(SignatureStatus::InvalidTampered);
        }
        return Ok(SignatureStatus::Unsigned);
    };
    if sig_sec.len() != 96 {
        return Ok(SignatureStatus::InvalidTampered);
    }

    let mut pubkey = [0u8; 32];
    let mut sig = [0u8; 64];
    pubkey.copy_from_slice(&sig_sec[..32]);
    sig.copy_from_slice(&sig_sec[32..96]);

    let digest = compute_artapp_digest(bytes)?;
    if !ed25519::verify(&pubkey, &digest, &sig) {
        return Ok(SignatureStatus::InvalidTampered);
    }
    Ok(classify_pubkey(&pubkey))
}

/// Signs (or re-signs) an existing `.artapp` binary with `seed`, returning a fresh CRC32+Ed25519 container.
pub fn sign_artapp_bytes(bytes: &[u8], seed: &[u8; 32]) -> Result<Vec<u8>, &'static str> {
    let hdr = verify_package(bytes)?;
    let mut sections: Vec<(u16, Vec<u8>)> = Vec::new();
    for i in 0..(hdr.section_count as usize) {
        let sec = get_section_entry(bytes, i).ok_or("ARTAPP: Missing section")?;
        if sec.kind == section_kind::SIGNATURE {
            continue;
        }
        let s = sec.offset as usize;
        let e = s + sec.length as usize;
        sections.push((sec.kind, bytes[s..e].to_vec()));
    }

    // Compute canonical digest over all non-SIGNATURE sections
    let mut h = Sha256::new();
    h.update(DOMAIN_TAG);
    for (kind, payload) in &sections {
        h.update(&kind.to_le_bytes());
        h.update(&(payload.len() as u64).to_le_bytes());
        h.update(payload);
    }
    let digest = h.finalize();

    let pubkey = ed25519::public_key(seed);
    let sig = ed25519::sign(seed, &digest);
    let mut sig_payload = Vec::with_capacity(96);
    sig_payload.extend_from_slice(&pubkey);
    sig_payload.extend_from_slice(&sig);
    sections.push((section_kind::SIGNATURE, sig_payload));

    let hdr_sz = size_of::<ArtAppHeader>();
    let sec_sz = size_of::<ArtAppSection>();
    let dir_end = hdr_sz + sections.len() * sec_sz;
    let mut cursor = (dir_end + 7) & !7;
    let mut offsets = Vec::with_capacity(sections.len());
    for (_, payload) in &sections {
        offsets.push(cursor);
        cursor = (cursor + payload.len() + 7) & !7;
    }

    let mut buf = vec![0u8; cursor];
    for (i, (kind, payload)) in sections.iter().enumerate() {
        let sec_off = hdr_sz + i * sec_sz;
        let entry = ArtAppSection {
            kind: *kind,
            flags: 0,
            reserved: 0,
            offset: offsets[i] as u64,
            length: payload.len() as u64,
            crc32: crc32(payload),
            _pad: 0,
        };
        let entry_bytes = unsafe {
            core::slice::from_raw_parts((&entry as *const ArtAppSection) as *const u8, sec_sz)
        };
        buf[sec_off..sec_off + sec_sz].copy_from_slice(entry_bytes);
        buf[offsets[i]..offsets[i] + payload.len()].copy_from_slice(payload);
    }

    let payload_crc = crc32(&buf[hdr_sz..]);
    let new_hdr = ArtAppHeader {
        magic: ARTAPP_MAGIC,
        version: ARTAPP_VERSION,
        arch: ARTAPP_ARCH_X86_64,
        section_count: sections.len() as u32,
        total_size: cursor as u64,
        payload_crc32: payload_crc,
        flags: hdr.flags | ARTAPP_FLAG_SIGNED,
    };
    let hdr_bytes = unsafe {
        core::slice::from_raw_parts((&new_hdr as *const ArtAppHeader) as *const u8, hdr_sz)
    };
    buf[..hdr_sz].copy_from_slice(hdr_bytes);
    Ok(buf)
}

/// Verifies an optional Ed25519 signature embedded in a system update manifest.
pub fn verify_update_manifest(raw: &str) -> SignatureStatus {
    let mut pub_hex: Option<&str> = None;
    let mut sig_hex: Option<&str> = None;
    let mut canonical = String::new();

    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(v) = t.strip_prefix("pubkey=") {
            pub_hex = Some(v.trim());
        } else if let Some(v) = t.strip_prefix("sig=") {
            sig_hex = Some(v.trim());
        } else {
            canonical.push_str(t);
            canonical.push('\n');
        }
    }

    let (Some(p_s), Some(s_s)) = (pub_hex, sig_hex) else {
        return SignatureStatus::Unsigned;
    };
    let Some(pk) = hex_decode_32(p_s) else {
        return SignatureStatus::InvalidTampered;
    };
    if s_s.len() != 128 {
        return SignatureStatus::InvalidTampered;
    }
    let (Some(s0), Some(s1)) = (hex_decode_32(&s_s[..64]), hex_decode_32(&s_s[64..128])) else {
        return SignatureStatus::InvalidTampered;
    };
    let mut sig = [0u8; 64];
    sig[..32].copy_from_slice(&s0);
    sig[32..64].copy_from_slice(&s1);

    let mut h = Sha256::new();
    h.update(b"ARTAN-UPDATE-ED25519-V1\0");
    h.update(canonical.as_bytes());
    let digest = h.finalize();

    if !ed25519::verify(&pk, &digest, &sig) {
        return SignatureStatus::InvalidTampered;
    }
    classify_pubkey(&pk)
}

/// Computes the canonical SHA-256 digest over all non-`SIGNATURE` sections of an `.artdrv` driver package.
pub fn compute_artdrv_digest(bytes: &[u8]) -> Result<[u8; 32], &'static str> {
    use artan_shared::artdrv::{drv_section, get_section_entry as get_drv_sec, verify_package as verify_drv};
    let hdr = verify_drv(bytes)?;
    let mut h = Sha256::new();
    h.update(DRV_DOMAIN_TAG);

    for i in 0..(hdr.section_count as usize) {
        let sec = get_drv_sec(bytes, i).ok_or("ARTDRV: Missing section entry")?;
        if sec.kind == drv_section::SIGNATURE {
            continue;
        }
        let start = sec.offset as usize;
        let end = start
            .checked_add(sec.length as usize)
            .ok_or("ARTDRV: Section bounds overflow")?;
        if end > bytes.len() {
            return Err("ARTDRV: Section out of bounds");
        }
        h.update(&sec.kind.to_le_bytes());
        h.update(&sec.length.to_le_bytes());
        h.update(&bytes[start..end]);
    }
    Ok(h.finalize())
}

/// Validates an `.artdrv` driver package's CRC32 integrity and Ed25519 digital signature.
pub fn verify_artdrv_bytes(bytes: &[u8]) -> Result<SignatureStatus, &'static str> {
    use artan_shared::artdrv::{
        drv_section, find_section as find_drv_sec, verify_package as verify_drv, ARTDRV_FLAG_SIGNED,
    };
    let hdr = verify_drv(bytes)?;
    let Some(sig_sec) = find_drv_sec(bytes, drv_section::SIGNATURE) else {
        if (hdr.flags & ARTDRV_FLAG_SIGNED) != 0 {
            return Ok(SignatureStatus::InvalidTampered);
        }
        return Ok(SignatureStatus::Unsigned);
    };
    if sig_sec.len() != 96 {
        return Ok(SignatureStatus::InvalidTampered);
    }

    let mut pubkey = [0u8; 32];
    let mut sig = [0u8; 64];
    pubkey.copy_from_slice(&sig_sec[..32]);
    sig.copy_from_slice(&sig_sec[32..96]);

    let digest = compute_artdrv_digest(bytes)?;
    if !ed25519::verify(&pubkey, &digest, &sig) {
        return Ok(SignatureStatus::InvalidTampered);
    }
    Ok(classify_pubkey(&pubkey))
}

/// Computes the canonical SHA-256 digest over an `.artupd` system update container
/// (excluding `entry_action::SIGNATURE` entries).
pub fn compute_artupd_digest(bytes: &[u8]) -> Result<[u8; 32], &'static str> {
    use artan_shared::artupd::{
        entry_action, entry_payload, get_entry, verify_container,
    };
    let hdr = verify_container(bytes)?;
    let mut h = Sha256::new();
    h.update(UPD_DOMAIN_TAG);
    h.update(&hdr.format_version.to_le_bytes());
    h.update(&hdr.flags.to_le_bytes());
    h.update(&hdr.target_version);
    h.update(&hdr.min_version);
    h.update(&hdr.channel);
    h.update(&hdr.summary);

    for i in 0..(hdr.entry_count as usize) {
        let entry = get_entry(bytes, i).ok_or("ARTUPD: Missing entry")?;
        if entry.action == entry_action::SIGNATURE {
            continue;
        }
        let payload = entry_payload(bytes, &entry)?;
        h.update(&[entry.action, entry.target_vol]);
        h.update(&entry.flags.to_le_bytes());
        h.update(&entry.length.to_le_bytes());
        h.update(&entry.path);
        h.update(&entry.sha256);
        h.update(payload);
    }
    Ok(h.finalize())
}

/// Validates an `.artupd` system update container's CRC-32, per-file SHA-256 hashes,
/// and RFC 8032 Ed25519 digital signature.
pub fn verify_artupd_bytes(bytes: &[u8]) -> Result<SignatureStatus, &'static str> {
    use artan_shared::artupd::{
        entry_action, entry_payload, find_signature_section, get_entry, verify_container,
        ARTUPD_FLAG_SIGNED,
    };
    let hdr = verify_container(bytes)?;

    // Verify per-file SHA-256 integrity for every WRITE_FILE entry.
    for i in 0..(hdr.entry_count as usize) {
        let entry = get_entry(bytes, i).ok_or("ARTUPD: Missing entry")?;
        if entry.action == entry_action::WRITE_FILE {
            let payload = entry_payload(bytes, &entry)?;
            let mut h = Sha256::new();
            h.update(payload);
            let actual = h.finalize();
            if !ct_eq(&actual, &entry.sha256) {
                return Ok(SignatureStatus::InvalidTampered);
            }
        }
    }

    let Some(sig_sec) = find_signature_section(bytes) else {
        if (hdr.flags & ARTUPD_FLAG_SIGNED) != 0 {
            return Ok(SignatureStatus::InvalidTampered);
        }
        return Ok(SignatureStatus::Unsigned);
    };
    if sig_sec.len() != 96 {
        return Ok(SignatureStatus::InvalidTampered);
    }

    let mut pubkey = [0u8; 32];
    let mut sig = [0u8; 64];
    pubkey.copy_from_slice(&sig_sec[..32]);
    sig.copy_from_slice(&sig_sec[32..96]);

    let digest = compute_artupd_digest(bytes)?;
    if !ed25519::verify(&pubkey, &digest, &sig) {
        return Ok(SignatureStatus::InvalidTampered);
    }
    Ok(classify_pubkey(&pubkey))
}
