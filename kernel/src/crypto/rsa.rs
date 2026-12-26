//! # Pure `#![no_std]` RSA Verification (RSASSA-PSS & RSASSA-PKCS1-v1_5) (`kernel/src/crypto/rsa.rs`)
//!
//! Zero-dependency RFC 8017 RSA signature verification supporting 1024-bit through 4096-bit
//! moduli via CIOS word-by-word Montgomery modular exponentiation:
//! - **RSASSA-PSS (`verify_pss`):** TLS 1.3 `CertificateVerify` (`0x0804`/`0x0805`/`0x0806`) & X.509 PSS.
//! - **RSASSA-PKCS1-v1_5 (`verify_pkcs1v15`):** WebPKI X.509 Root & Intermediate CA chains.

use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::crypto::sha256::{ct_eq, HashAlg};

/// Maximum supported modulus size: 64 × 64-bit limbs = 4096 bits (512 bytes).
const MAX_LIMBS: usize = 64;

/// Fixed-capacity little-endian unsigned big integer (`0 <= val < 2^4096`).
#[derive(Clone, Copy)]
struct BigUint {
    limbs: [u64; MAX_LIMBS],
    len: usize,
}

impl BigUint {
    const ZERO: Self = Self {
        limbs: [0u64; MAX_LIMBS],
        len: 0,
    };

    fn from_u64(v: u64) -> Self {
        let mut r = Self::ZERO;
        if v != 0 {
            r.limbs[0] = v;
            r.len = 1;
        }
        r
    }

    fn from_be_bytes(mut bytes: &[u8]) -> Option<Self> {
        while bytes.first() == Some(&0) {
            bytes = &bytes[1..];
        }
        if bytes.len() > MAX_LIMBS * 8 {
            return None;
        }
        let mut r = Self::ZERO;
        let mut limb_idx = 0usize;
        let mut pos = bytes.len();
        while pos > 0 {
            let start = pos.saturating_sub(8);
            let mut val = 0u64;
            for &b in &bytes[start..pos] {
                val = (val << 8) | (b as u64);
            }
            r.limbs[limb_idx] = val;
            limb_idx += 1;
            pos = start;
        }
        r.len = limb_idx;
        r.trim();
        Some(r)
    }

    fn to_be_bytes_padded(&self, out_len: usize) -> Option<Vec<u8>> {
        let needed = (self.bit_len() + 7) / 8;
        if needed > out_len {
            return None;
        }
        let mut out = vec![0u8; out_len];
        let mut pos = out_len;
        for i in 0..self.len {
            let w = self.limbs[i];
            for shift in 0..8 {
                if pos == 0 {
                    break;
                }
                pos -= 1;
                out[pos] = ((w >> (shift * 8)) & 0xFF) as u8;
            }
        }
        Some(out)
    }

    #[inline]
    fn trim(&mut self) {
        while self.len > 0 && self.limbs[self.len - 1] == 0 {
            self.len -= 1;
        }
    }

    #[inline]
    fn is_zero(&self) -> bool {
        self.len == 0
    }

    #[inline]
    fn is_odd(&self) -> bool {
        self.len > 0 && (self.limbs[0] & 1) == 1
    }

    fn bit_len(&self) -> usize {
        if self.len == 0 {
            return 0;
        }
        let top = self.limbs[self.len - 1];
        (self.len - 1) * 64 + (64 - top.leading_zeros() as usize)
    }

    #[inline]
    fn get_bit(&self, bit: usize) -> bool {
        let limb = bit / 64;
        if limb >= self.len {
            return false;
        }
        ((self.limbs[limb] >> (bit % 64)) & 1) != 0
    }

    fn cmp_val(&self, other: &Self) -> Ordering {
        if self.len != other.len {
            return self.len.cmp(&other.len);
        }
        for i in (0..self.len).rev() {
            if self.limbs[i] != other.limbs[i] {
                return self.limbs[i].cmp(&other.limbs[i]);
            }
        }
        Ordering::Equal
    }

    /// Computes `self = (self * 2) mod modulus`, assuming `self < modulus`.
    fn double_mod(&mut self, modulus: &Self) {
        let k = modulus.len;
        let mut carry = 0u64;
        for i in 0..k {
            let v = self.limbs[i];
            self.limbs[i] = (v << 1) | carry;
            carry = v >> 63;
        }
        self.len = k;
        self.trim();
        if carry != 0 || self.cmp_val(modulus) != Ordering::Less {
            let mut borrow = 0u128;
            for i in 0..k {
                let lhs = self.limbs[i] as u128;
                let rhs = (modulus.limbs[i] as u128) + borrow;
                if lhs >= rhs {
                    self.limbs[i] = (lhs - rhs) as u64;
                    borrow = 0;
                } else {
                    self.limbs[i] = ((1u128 << 64) + lhs - rhs) as u64;
                    borrow = 1;
                }
            }
            self.len = k;
            self.trim();
        }
    }
}

/// Computes `n0_inv = -n0^{-1} mod 2^64` via Newton-Raphson for odd `n0`.
fn compute_n0_inv(n0: u64) -> u64 {
    let mut inv = 1u64;
    for _ in 0..6 {
        inv = inv.wrapping_mul(2u64.wrapping_sub(n0.wrapping_mul(inv)));
    }
    inv.wrapping_neg()
}

/// Computes `R^2 mod n` where `R = 2^(64 * n.len)` via modular doubling.
fn compute_r2_mod_n(n: &BigUint) -> BigUint {
    let mut r = BigUint::from_u64(1);
    let total_bits = n.len * 64 * 2;
    for _ in 0..total_bits {
        r.double_mod(n);
    }
    r
}

/// CIOS word-by-word Montgomery multiplication: returns `a * b * R^{-1} mod n`.
fn mont_mul(a: &BigUint, b: &BigUint, n: &BigUint, n0_inv: u64) -> BigUint {
    let k = n.len;
    let mut t = [0u64; MAX_LIMBS + 2];

    for i in 0..k {
        let ai = if i < a.len { a.limbs[i] as u128 } else { 0 };
        let mut carry = 0u128;
        for j in 0..k {
            let bj = if j < b.len { b.limbs[j] as u128 } else { 0 };
            let prod = (t[j] as u128) + ai * bj + carry;
            t[j] = prod as u64;
            carry = prod >> 64;
        }
        let s1 = (t[k] as u128) + carry;
        t[k] = s1 as u64;
        t[k + 1] = ((t[k + 1] as u128) + (s1 >> 64)) as u64;

        let m = t[0].wrapping_mul(n0_inv) as u128;
        let p0 = (t[0] as u128) + m * (n.limbs[0] as u128);
        let mut carry2 = p0 >> 64;
        for j in 1..k {
            let prod = (t[j] as u128) + m * (n.limbs[j] as u128) + carry2;
            t[j - 1] = prod as u64;
            carry2 = prod >> 64;
        }
        let s2 = (t[k] as u128) + carry2;
        t[k - 1] = s2 as u64;
        t[k] = ((t[k + 1] as u128) + (s2 >> 64)) as u64;
        t[k + 1] = 0;
    }

    // Conditional final subtraction if t >= n
    let mut ge = t[k] != 0;
    if !ge {
        for i in (0..k).rev() {
            if t[i] != n.limbs[i] {
                ge = t[i] > n.limbs[i];
                break;
            }
            if i == 0 {
                ge = true;
            }
        }
    }

    let mut out = BigUint::ZERO;
    if ge {
        let mut borrow = 0u128;
        for i in 0..k {
            let lhs = t[i] as u128;
            let rhs = (n.limbs[i] as u128) + borrow;
            if lhs >= rhs {
                out.limbs[i] = (lhs - rhs) as u64;
                borrow = 0;
            } else {
                out.limbs[i] = ((1u128 << 64) + lhs - rhs) as u64;
                borrow = 1;
            }
        }
    } else {
        out.limbs[..k].copy_from_slice(&t[..k]);
    }
    out.len = k;
    out.trim();
    out
}

/// Computes `base^exp mod modulus` in Montgomery form (rejects invalid/even/oversized moduli).
fn modpow(base: &BigUint, exp: &BigUint, modulus: &BigUint) -> Option<BigUint> {
    let bits = modulus.bit_len();
    if bits < 1024 || bits > 4096 || !modulus.is_odd() || exp.is_zero() {
        return None;
    }
    if base.cmp_val(modulus) != Ordering::Less {
        return None;
    }
    let n0_inv = compute_n0_inv(modulus.limbs[0]);
    let r2 = compute_r2_mod_n(modulus);
    let one = BigUint::from_u64(1);

    let base_m = mont_mul(base, &r2, modulus, n0_inv);
    let mut acc_m = mont_mul(&one, &r2, modulus, n0_inv);

    let ebits = exp.bit_len();
    for i in (0..ebits).rev() {
        acc_m = mont_mul(&acc_m, &acc_m, modulus, n0_inv);
        if exp.get_bit(i) {
            acc_m = mont_mul(&acc_m, &base_m, modulus, n0_inv);
        }
    }
    Some(mont_mul(&acc_m, &one, modulus, n0_inv))
}

/// RFC 8017 Appendix B.2.1 Mask Generation Function 1 (`MGF1`).
fn mgf1(alg: HashAlg, seed: &[u8], out_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(out_len + alg.digest_len());
    let mut buf = Vec::with_capacity(seed.len() + 4);
    let mut counter = 0u32;
    while out.len() < out_len {
        buf.clear();
        buf.extend_from_slice(seed);
        buf.extend_from_slice(&counter.to_be_bytes());
        let block = alg.hash(&buf);
        out.extend_from_slice(&block);
        counter = counter.wrapping_add(1);
    }
    out.truncate(out_len);
    out
}

/// RFC 8017 §8.1.2 & §9.1.2 `RSASSA-PSS-VERIFY` using `MGF1` with the same hash algorithm.
///
/// When `exact_salt_len` is `true` (mandatory for RFC 8446 TLS 1.3 `CertificateVerify`),
/// requires `salt.len() == alg.digest_len()`.
pub fn verify_pss(
    n_be: &[u8],
    e_be: &[u8],
    alg: HashAlg,
    msg: &[u8],
    sig_be: &[u8],
    exact_salt_len: bool,
) -> bool {
    let (Some(n), Some(e), Some(sig)) = (
        BigUint::from_be_bytes(n_be),
        BigUint::from_be_bytes(e_be),
        BigUint::from_be_bytes(sig_be),
    ) else {
        return false;
    };
    let mod_bits = n.bit_len();
    if mod_bits < 1024 || mod_bits > 4096 {
        return false;
    }
    let em_bits = mod_bits - 1;
    let em_len = (em_bits + 7) / 8;
    let h_len = alg.digest_len();
    if em_len < h_len + 2 {
        return false;
    }

    let Some(m) = modpow(&sig, &e, &n) else {
        return false;
    };
    let Some(em) = m.to_be_bytes_padded(em_len) else {
        return false;
    };

    if em[em_len - 1] != 0xBC {
        return false;
    }
    let db_len = em_len - h_len - 1;
    let masked_db = &em[..db_len];
    let h = &em[db_len..db_len + h_len];

    let unused_bits = 8 * em_len - em_bits;
    if unused_bits > 0 {
        let top_mask = 0xFFu8 << (8 - unused_bits);
        if (masked_db[0] & top_mask) != 0 {
            return false;
        }
    }

    let db_mask = mgf1(alg, h, db_len);
    let mut db = vec![0u8; db_len];
    for i in 0..db_len {
        db[i] = masked_db[i] ^ db_mask[i];
    }
    if unused_bits > 0 {
        db[0] &= 0xFFu8 >> unused_bits;
    }

    let mut sep = 0usize;
    while sep < db_len && db[sep] == 0x00 {
        sep += 1;
    }
    if sep >= db_len || db[sep] != 0x01 {
        return false;
    }
    let salt = &db[sep + 1..];
    if exact_salt_len && salt.len() != h_len {
        return false;
    }

    let m_hash = alg.hash(msg);
    let mut m_prime = Vec::with_capacity(8 + h_len + salt.len());
    m_prime.extend_from_slice(&[0u8; 8]);
    m_prime.extend_from_slice(&m_hash);
    m_prime.extend_from_slice(salt);
    let h_prime = alg.hash(&m_prime);
    ct_eq(&h_prime, h)
}

/// RFC 8017 §8.2.2 `RSASSA-PKCS1-v1_5-VERIFY` (used by WebPKI X.509 CA certificates).
pub fn verify_pkcs1v15(n_be: &[u8], e_be: &[u8], alg: HashAlg, msg: &[u8], sig_be: &[u8]) -> bool {
    let (Some(n), Some(e), Some(sig)) = (
        BigUint::from_be_bytes(n_be),
        BigUint::from_be_bytes(e_be),
        BigUint::from_be_bytes(sig_be),
    ) else {
        return false;
    };
    let mod_bits = n.bit_len();
    if mod_bits < 1024 || mod_bits > 4096 {
        return false;
    }
    let em_len = (mod_bits + 7) / 8;

    let Some(m) = modpow(&sig, &e, &n) else {
        return false;
    };
    let Some(em) = m.to_be_bytes_padded(em_len) else {
        return false;
    };

    const PREFIX_SHA256: [u8; 19] = [
        0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01,
        0x05, 0x00, 0x04, 0x20,
    ];
    const PREFIX_SHA384: [u8; 19] = [
        0x30, 0x41, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02,
        0x05, 0x00, 0x04, 0x30,
    ];
    const PREFIX_SHA512: [u8; 19] = [
        0x30, 0x51, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03,
        0x05, 0x00, 0x04, 0x40,
    ];

    let prefix: &[u8] = match alg {
        HashAlg::Sha256 => &PREFIX_SHA256,
        HashAlg::Sha384 => &PREFIX_SHA384,
        HashAlg::Sha512 => &PREFIX_SHA512,
    };
    let digest = alg.hash(msg);
    let t_len = prefix.len() + digest.len();
    if em_len < t_len + 11 {
        return false;
    }

    let ps_len = em_len - t_len - 3;
    let mut expected = Vec::with_capacity(em_len);
    expected.push(0x00);
    expected.push(0x01);
    expected.resize(2 + ps_len, 0xFF);
    expected.push(0x00);
    expected.extend_from_slice(prefix);
    expected.extend_from_slice(&digest);

    ct_eq(&em, &expected)
}

/// Runs deterministic 1024-bit RSASSA-PSS & RSASSA-PKCS1-v1_5 verification self-tests.
pub fn self_test() -> bool {
    const N: [u8; 128] = [
        0xa7, 0x39, 0x65, 0xbc, 0xeb, 0x9e, 0xeb, 0xe4, 0xbc, 0xfb, 0x62, 0x3c, 0xec, 0x5b, 0x90, 0x07,
        0x48, 0xe3, 0x21, 0x78, 0xf5, 0x82, 0xc8, 0xdc, 0x0f, 0x7e, 0xd7, 0x25, 0x52, 0x3c, 0x22, 0x6d,
        0xf3, 0x8b, 0x1c, 0x1b, 0xa4, 0x3d, 0x7b, 0x64, 0x43, 0xb2, 0x06, 0xa7, 0x16, 0x8c, 0x7b, 0x45,
        0x89, 0xba, 0xaf, 0x0c, 0xd0, 0x5c, 0xe2, 0x70, 0x57, 0xdd, 0x76, 0x1c, 0xc0, 0xdd, 0x90, 0x8b,
        0xe8, 0x68, 0x2e, 0x70, 0x45, 0xad, 0xb3, 0x51, 0x55, 0x7e, 0x0d, 0x1a, 0x4e, 0xa8, 0x20, 0x00,
        0x2f, 0x78, 0x1a, 0x80, 0x13, 0xcc, 0x21, 0x29, 0x03, 0xdd, 0xcc, 0x54, 0x6e, 0x28, 0x79, 0x5b,
        0x84, 0x16, 0xf7, 0xa6, 0xe7, 0xe7, 0xf6, 0xa7, 0xc2, 0x39, 0x68, 0x03, 0x93, 0x79, 0x62, 0x25,
        0xd7, 0x8f, 0x25, 0x91, 0x0e, 0x9f, 0xe7, 0xd8, 0x92, 0xc2, 0x98, 0x50, 0x94, 0x18, 0xbe, 0xa9,
    ];
    const E: [u8; 3] = [0x01, 0x00, 0x01];
    const SIG_PKCS1: [u8; 128] = [
        0x47, 0xbe, 0x68, 0xfc, 0x4d, 0x2b, 0x3d, 0x88, 0x18, 0x1a, 0x20, 0x13, 0x04, 0x7f, 0xfc, 0xa5,
        0xf3, 0x78, 0xa9, 0x8a, 0x7b, 0x47, 0x5a, 0x9d, 0xdb, 0xf1, 0x30, 0x9b, 0x5c, 0xc8, 0xce, 0xdc,
        0x92, 0x13, 0xae, 0xfa, 0x5d, 0xcd, 0xf2, 0xde, 0x07, 0xf7, 0xc3, 0x48, 0xc8, 0x94, 0x02, 0x6b,
        0xa5, 0xaf, 0x71, 0x07, 0x50, 0xf2, 0x2f, 0x6d, 0x8c, 0xfe, 0x22, 0x6a, 0x68, 0x69, 0xe6, 0x26,
        0x51, 0x56, 0x67, 0xf7, 0x8d, 0x08, 0x5a, 0xa4, 0x2a, 0x9e, 0x5c, 0xc2, 0x86, 0x63, 0x58, 0x65,
        0x93, 0x15, 0x83, 0xbb, 0x89, 0xd5, 0x43, 0xf2, 0xa5, 0x46, 0xb1, 0x57, 0x7a, 0xa2, 0xa6, 0xaa,
        0xa5, 0x48, 0x0a, 0x4b, 0xe6, 0x4c, 0x6f, 0x96, 0x32, 0xe8, 0x81, 0xcd, 0x6e, 0xfb, 0x38, 0x36,
        0x2f, 0x9b, 0x12, 0x42, 0x04, 0x02, 0x8a, 0xc5, 0x7f, 0xce, 0xe9, 0x69, 0xc1, 0xa3, 0xb8, 0x3e,
    ];
    const SIG_PSS: [u8; 128] = [
        0x04, 0xaa, 0xad, 0x31, 0xf8, 0x06, 0xf4, 0xe5, 0x53, 0x0a, 0xae, 0x24, 0x53, 0x6b, 0x38, 0x79,
        0xc6, 0x57, 0x0b, 0xe2, 0x6e, 0x7e, 0xd8, 0x34, 0xa4, 0xa6, 0xe0, 0x4f, 0x96, 0xe9, 0x2b, 0x88,
        0x88, 0x70, 0xad, 0x21, 0x7d, 0x64, 0xb4, 0xac, 0x02, 0x4c, 0x76, 0x94, 0x6f, 0xd0, 0xce, 0x27,
        0xa6, 0xf1, 0xe9, 0x08, 0x5d, 0xab, 0x41, 0x6c, 0x56, 0xb1, 0x26, 0x05, 0x5b, 0x9a, 0x4c, 0x23,
        0xcc, 0x72, 0xa9, 0x55, 0x39, 0x15, 0x98, 0x05, 0xf0, 0x47, 0x5a, 0x73, 0xf6, 0xac, 0xa0, 0xf5,
        0x5b, 0x65, 0x89, 0xa1, 0x70, 0x2d, 0x6a, 0xfc, 0x7c, 0xfb, 0xe5, 0x9c, 0x4d, 0x63, 0x34, 0x80,
        0xc1, 0xde, 0x12, 0xd4, 0xb5, 0x73, 0xfa, 0x82, 0xab, 0x44, 0x29, 0x3f, 0xec, 0x26, 0xd5, 0x81,
        0x85, 0x10, 0x5c, 0x9e, 0xbd, 0xcc, 0xb2, 0x17, 0xd8, 0x9f, 0x58, 0x02, 0xcd, 0xbd, 0x08, 0x6c,
    ];
    let msg = b"Artan OS Phase 24A RSA Self-Test";

    if !verify_pkcs1v15(&N, &E, HashAlg::Sha256, msg, &SIG_PKCS1) {
        return false;
    }
    if !verify_pss(&N, &E, HashAlg::Sha256, msg, &SIG_PSS, true) {
        return false;
    }

    let mut bad_pss = SIG_PSS;
    bad_pss[0] ^= 0x01;
    if verify_pss(&N, &E, HashAlg::Sha256, msg, &bad_pss, true) {
        return false;
    }
    let mut bad_pkcs = SIG_PKCS1;
    bad_pkcs[127] ^= 0x01;
    if verify_pkcs1v15(&N, &E, HashAlg::Sha256, msg, &bad_pkcs) {
        return false;
    }
    true
}
