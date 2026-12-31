//! # Pure-Rust `#![no_std]` Cryptography for Encrypted Archives (`src/data/crypto.rs`)
//!
//! Zero-dependency implementations of:
//! - IEEE 802.3 CRC32
//! - Traditional PKWARE ZipCrypto (APPNOTE §6.1) encrypt/decrypt
//! - SHA-1, HMAC-SHA1, PBKDF2-HMAC-SHA1
//! - SHA-256, HMAC-SHA256, PBKDF2-HMAC-SHA256
//! - FIPS 197 AES-128 / AES-192 / AES-256 block cipher
//! - WinZip AE-1 / AE-2 (AES-CTR + HMAC-SHA1-80) encrypt/decrypt
//! - AES-256-CBC decrypt (for RAR5 encrypted headers & file entries)

use alloc::vec;
use alloc::vec::Vec;

// ============================================================================
// IEEE 802.3 CRC32
// ============================================================================

#[inline]
pub fn crc32_update_byte(mut crc: u32, b: u8) -> u32 {
    crc ^= b as u32;
    for _ in 0..8 {
        if (crc & 1) != 0 {
            crc = (crc >> 1) ^ 0xEDB8_8320;
        } else {
            crc >>= 1;
        }
    }
    crc
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = crc32_update_byte(crc, b);
    }
    !crc
}

// ============================================================================
// Traditional PKWARE ZipCrypto (APPNOTE §6.1)
// ============================================================================

pub struct ZipCryptoState {
    keys: [u32; 3],
}

impl ZipCryptoState {
    pub fn new(password: &str) -> Self {
        let mut st = Self {
            keys: [0x1234_5678, 0x2345_6789, 0x3456_7890],
        };
        for &b in password.as_bytes() {
            st.update_keys(b);
        }
        st
    }

    #[inline]
    fn decrypt_byte(&self) -> u8 {
        let temp = (self.keys[2] | 2) as u16;
        ((temp.wrapping_mul(temp ^ 1)) >> 8) as u8
    }

    #[inline]
    fn update_keys(&mut self, b: u8) {
        self.keys[0] = crc32_update_byte(self.keys[0], b);
        self.keys[1] = self.keys[1]
            .wrapping_add(self.keys[0] & 0xFF)
            .wrapping_mul(134_775_813)
            .wrapping_add(1);
        self.keys[2] = crc32_update_byte(self.keys[2], (self.keys[1] >> 24) as u8);
    }

    #[inline]
    fn decrypt_next(&mut self, c: u8) -> u8 {
        let p = c ^ self.decrypt_byte();
        self.update_keys(p);
        p
    }

    #[inline]
    fn encrypt_next(&mut self, p: u8) -> u8 {
        let c = p ^ self.decrypt_byte();
        self.update_keys(p);
        c
    }
}

pub fn zipcrypto_decrypt(
    raw: &[u8],
    password: &str,
    check_byte: u8,
) -> Result<Vec<u8>, &'static str> {
    if raw.len() < 12 {
        return Err("Truncated ZipCrypto stream");
    }
    let mut st = ZipCryptoState::new(password);
    let mut hdr = [0u8; 12];
    for i in 0..12 {
        hdr[i] = st.decrypt_next(raw[i]);
    }
    if hdr[11] != check_byte {
        return Err("wrong_password");
    }
    let mut out = Vec::with_capacity(raw.len() - 12);
    for &c in &raw[12..] {
        out.push(st.decrypt_next(c));
    }
    Ok(out)
}

pub fn zipcrypto_encrypt(
    plain: &[u8],
    password: &str,
    check_byte: u8,
    salt11: [u8; 11],
) -> Vec<u8> {
    let mut st = ZipCryptoState::new(password);
    let mut out = Vec::with_capacity(plain.len() + 12);
    for &s in &salt11 {
        out.push(st.encrypt_next(s));
    }
    out.push(st.encrypt_next(check_byte));
    for &p in plain {
        out.push(st.encrypt_next(p));
    }
    out
}

// ============================================================================
// SHA-1, HMAC-SHA1 & PBKDF2-HMAC-SHA1
// ============================================================================

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, &word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn hmac_sha1(key: &[u8], data: &[u8]) -> [u8; 20] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        k_block[..20].copy_from_slice(&sha1(key));
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    for &b in &k_block {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(data);
    let inner_hash = sha1(&inner);

    let mut outer = [0u8; 84];
    for i in 0..64 {
        outer[i] = k_block[i] ^ 0x5C;
    }
    outer[64..84].copy_from_slice(&inner_hash);
    sha1(&outer)
}

pub fn pbkdf2_hmac_sha1(password: &[u8], salt: &[u8], iterations: u32, dk_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(dk_len);
    let mut block_idx = 1u32;
    while out.len() < dk_len {
        let mut s_buf = Vec::with_capacity(salt.len() + 4);
        s_buf.extend_from_slice(salt);
        s_buf.extend_from_slice(&block_idx.to_be_bytes());
        let mut u = hmac_sha1(password, &s_buf);
        let mut t = u;
        for _ in 1..iterations {
            u = hmac_sha1(password, &u);
            for i in 0..20 {
                t[i] ^= u[i];
            }
        }
        let take = (dk_len - out.len()).min(20);
        out.extend_from_slice(&t[..take]);
        block_idx += 1;
    }
    out
}

// ============================================================================
// SHA-256, HMAC-SHA256 & PBKDF2-HMAC-SHA256 (for RAR5)
// ============================================================================

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, &word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        k_block[..32].copy_from_slice(&sha256(key));
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(64 + data.len());
    for &b in &k_block {
        inner.push(b ^ 0x36);
    }
    inner.extend_from_slice(data);
    let inner_hash = sha256(&inner);

    let mut outer = [0u8; 96];
    for i in 0..64 {
        outer[i] = k_block[i] ^ 0x5C;
    }
    outer[64..96].copy_from_slice(&inner_hash);
    sha256(&outer)
}

/// Derives RAR5 `(aes_key, hash_key, pw_check)` using PBKDF2-HMAC-SHA256 (`1 << kdf_count` rounds).
pub fn rar5_kdf(password: &[u8], salt: &[u8; 16], iterations: u32) -> ([u8; 32], [u8; 32], [u8; 32]) {
    let mut s_buf = [0u8; 20];
    s_buf[..16].copy_from_slice(salt);
    s_buf[19] = 1;
    let mut u = hmac_sha256(password, &s_buf);
    let mut t = u;
    let mut key = [0u8; 32];
    let mut hash_key = [0u8; 32];
    let total = iterations.saturating_add(32);
    for round in 1..total {
        u = hmac_sha256(password, &u);
        for i in 0..32 {
            t[i] ^= u[i];
        }
        if round + 1 == iterations {
            key = t;
        } else if round + 1 == iterations + 16 {
            hash_key = t;
        }
    }
    if iterations <= 1 {
        key = t;
    }
    (key, hash_key, t)
}

// ============================================================================
// FIPS 197 AES-128 / AES-192 / AES-256 + WinZip CTR + CBC
// ============================================================================

const SBOX: [u8; 256] = [
    0x63,0x7c,0x77,0x7b,0xf2,0x6b,0x6f,0xc5,0x30,0x01,0x67,0x2b,0xfe,0xd7,0xab,0x76,
    0xca,0x82,0xc9,0x7d,0xfa,0x59,0x47,0xf0,0xad,0xd4,0xa2,0xaf,0x9c,0xa4,0x72,0xc0,
    0xb7,0xfd,0x93,0x26,0x36,0x3f,0xf7,0xcc,0x34,0xa5,0xe5,0xf1,0x71,0xd8,0x31,0x15,
    0x04,0xc7,0x23,0xc3,0x18,0x96,0x05,0x9a,0x07,0x12,0x80,0xe2,0xeb,0x27,0xb2,0x75,
    0x09,0x83,0x2c,0x1a,0x1b,0x6e,0x5a,0xa0,0x52,0x3b,0xd6,0xb3,0x29,0xe3,0x2f,0x84,
    0x53,0xd1,0x00,0xed,0x20,0xfc,0xb1,0x5b,0x6a,0xcb,0xbe,0x39,0x4a,0x4c,0x58,0xcf,
    0xd0,0xef,0xaa,0xfb,0x43,0x4d,0x33,0x85,0x45,0xf9,0x02,0x7f,0x50,0x3c,0x9f,0xa8,
    0x51,0xa3,0x40,0x8f,0x92,0x9d,0x38,0xf5,0xbc,0xb6,0xda,0x21,0x10,0xff,0xf3,0xd2,
    0xcd,0x0c,0x13,0xec,0x5f,0x97,0x44,0x17,0xc4,0xa7,0x7e,0x3d,0x64,0x5d,0x19,0x73,
    0x60,0x81,0x4f,0xdc,0x22,0x2a,0x90,0x88,0x46,0xee,0xb8,0x14,0xde,0x5e,0x0b,0xdb,
    0xe0,0x32,0x3a,0x0a,0x49,0x06,0x24,0x5c,0xc2,0xd3,0xac,0x62,0x91,0x95,0xe4,0x79,
    0xe7,0xc8,0x37,0x6d,0x8d,0xd5,0x4e,0xa9,0x6c,0x56,0xf4,0xea,0x65,0x7a,0xae,0x08,
    0xba,0x78,0x25,0x2e,0x1c,0xa6,0xb4,0xc6,0xe8,0xdd,0x74,0x1f,0x4b,0xbd,0x8b,0x8a,
    0x70,0x3e,0xb5,0x66,0x48,0x03,0xf6,0x0e,0x61,0x35,0x57,0xb9,0x86,0xc1,0x1d,0x9e,
    0xe1,0xf8,0x98,0x11,0x69,0xd9,0x8e,0x94,0x9b,0x1e,0x87,0xe9,0xce,0x55,0x28,0xdf,
    0x8c,0xa1,0x89,0x0d,0xbf,0xe6,0x42,0x68,0x41,0x99,0x2d,0x0f,0xb0,0x54,0xbb,0x16,
];

const INV_SBOX: [u8; 256] = [
    0x52,0x09,0x6a,0xd5,0x30,0x36,0xa5,0x38,0xbf,0x40,0xa3,0x9e,0x81,0xf3,0xd7,0xfb,
    0x7c,0xe3,0x39,0x82,0x9b,0x2f,0xff,0x87,0x34,0x8e,0x43,0x44,0xc4,0xde,0xe9,0xcb,
    0x54,0x7b,0x94,0x32,0xa6,0xc2,0x23,0x3d,0xee,0x4c,0x95,0x0b,0x42,0xfa,0xc3,0x4e,
    0x08,0x2e,0xa1,0x66,0x28,0xd9,0x24,0xb2,0x76,0x5b,0xa2,0x49,0x6d,0x8b,0xd1,0x25,
    0x72,0xf8,0xf6,0x64,0x86,0x68,0x98,0x16,0xd4,0xa4,0x5c,0xcc,0x5d,0x65,0xb6,0x92,
    0x6c,0x70,0x48,0x50,0xfd,0xed,0xb9,0xda,0x5e,0x15,0x46,0x57,0xa7,0x8d,0x9d,0x84,
    0x90,0xd8,0xab,0x00,0x8c,0xbc,0xd3,0x0a,0xf7,0xe4,0x58,0x05,0xb8,0xb3,0x45,0x06,
    0xd0,0x2c,0x1e,0x8f,0xca,0x3f,0x0f,0x02,0xc1,0xaf,0xbd,0x03,0x01,0x13,0x8a,0x6b,
    0x3a,0x91,0x11,0x41,0x4f,0x67,0xdc,0xea,0x97,0xf2,0xcf,0xce,0xf0,0xb4,0xe6,0x73,
    0x96,0xac,0x74,0x22,0xe7,0xad,0x35,0x85,0xe2,0xf9,0x37,0xe8,0x1c,0x75,0xdf,0x6e,
    0x47,0xf1,0x1a,0x71,0x1d,0x29,0xc5,0x89,0x6f,0xb7,0x62,0x0e,0xaa,0x18,0xbe,0x1b,
    0xfc,0x56,0x3e,0x4b,0xc6,0xd2,0x79,0x20,0x9a,0xdb,0xc0,0xfe,0x78,0xcd,0x5a,0xf4,
    0x1f,0xdd,0xa8,0x33,0x88,0x07,0xc7,0x31,0xb1,0x12,0x10,0x59,0x27,0x80,0xec,0x5f,
    0x60,0x51,0x7f,0xa9,0x19,0xb5,0x4a,0x0d,0x2d,0xe5,0x7a,0x9f,0x93,0xc9,0x9c,0xef,
    0xa0,0xe0,0x3b,0x4d,0xae,0x2a,0xf5,0xb0,0xc8,0xeb,0xbb,0x3c,0x83,0x53,0x99,0x61,
    0x17,0x2b,0x04,0x7e,0xba,0x77,0xd6,0x26,0xe1,0x69,0x14,0x63,0x55,0x21,0x0c,0x7d,
];

const RCON: [u8; 11] = [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

#[inline]
fn xtime(a: u8) -> u8 {
    (a << 1) ^ (if (a & 0x80) != 0 { 0x1b } else { 0 })
}

#[inline]
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    p
}

struct AesKey {
    rounds: usize,
    rk: Vec<[u8; 16]>,
}

impl AesKey {
    fn new(key: &[u8]) -> Option<Self> {
        let (nk, nr) = match key.len() {
            16 => (4usize, 10usize),
            24 => (6usize, 12usize),
            32 => (8usize, 14usize),
            _ => return None,
        };
        let total_words = 4 * (nr + 1);
        let mut w = vec![[0u8; 4]; total_words];
        for i in 0..nk {
            w[i].copy_from_slice(&key[i * 4..i * 4 + 4]);
        }
        for i in nk..total_words {
            let mut tmp = w[i - 1];
            if i % nk == 0 {
                tmp = [
                    SBOX[tmp[1] as usize] ^ RCON[i / nk],
                    SBOX[tmp[2] as usize],
                    SBOX[tmp[3] as usize],
                    SBOX[tmp[0] as usize],
                ];
            } else if nk > 6 && i % nk == 4 {
                for b in &mut tmp {
                    *b = SBOX[*b as usize];
                }
            }
            for j in 0..4 {
                w[i][j] = w[i - nk][j] ^ tmp[j];
            }
        }
        let mut rk = Vec::with_capacity(nr + 1);
        for r in 0..=nr {
            let mut block = [0u8; 16];
            for c in 0..4 {
                block[c * 4..c * 4 + 4].copy_from_slice(&w[r * 4 + c]);
            }
            rk.push(block);
        }
        Some(Self { rounds: nr, rk })
    }

    fn encrypt_block(&self, input: [u8; 16]) -> [u8; 16] {
        let mut s = input;
        for i in 0..16 {
            s[i] ^= self.rk[0][i];
        }
        for r in 1..self.rounds {
            for b in &mut s {
                *b = SBOX[*b as usize];
            }
            // ShiftRows
            let t = s;
            s[1] = t[5]; s[5] = t[9]; s[9] = t[13]; s[13] = t[1];
            s[2] = t[10]; s[6] = t[14]; s[10] = t[2]; s[14] = t[6];
            s[3] = t[15]; s[7] = t[3]; s[11] = t[7]; s[15] = t[11];
            // MixColumns
            for c in 0..4 {
                let i = c * 4;
                let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                let x = a0 ^ a1 ^ a2 ^ a3;
                s[i] ^= x ^ xtime(a0 ^ a1);
                s[i + 1] ^= x ^ xtime(a1 ^ a2);
                s[i + 2] ^= x ^ xtime(a2 ^ a3);
                s[i + 3] ^= x ^ xtime(a3 ^ a0);
            }
            for i in 0..16 {
                s[i] ^= self.rk[r][i];
            }
        }
        // Final round
        for b in &mut s {
            *b = SBOX[*b as usize];
        }
        let t = s;
        s[1] = t[5]; s[5] = t[9]; s[9] = t[13]; s[13] = t[1];
        s[2] = t[10]; s[6] = t[14]; s[10] = t[2]; s[14] = t[6];
        s[3] = t[15]; s[7] = t[3]; s[11] = t[7]; s[15] = t[11];
        for i in 0..16 {
            s[i] ^= self.rk[self.rounds][i];
        }
        s
    }

    fn decrypt_block(&self, input: [u8; 16]) -> [u8; 16] {
        let mut s = input;
        for i in 0..16 {
            s[i] ^= self.rk[self.rounds][i];
        }
        for r in (1..self.rounds).rev() {
            // InvShiftRows
            let t = s;
            s[1] = t[13]; s[5] = t[1]; s[9] = t[5]; s[13] = t[9];
            s[2] = t[10]; s[6] = t[14]; s[10] = t[2]; s[14] = t[6];
            s[3] = t[7]; s[7] = t[11]; s[11] = t[15]; s[15] = t[3];
            // InvSubBytes
            for b in &mut s {
                *b = INV_SBOX[*b as usize];
            }
            for i in 0..16 {
                s[i] ^= self.rk[r][i];
            }
            // InvMixColumns
            for c in 0..4 {
                let i = c * 4;
                let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                s[i] = gf_mul(a0, 14) ^ gf_mul(a1, 11) ^ gf_mul(a2, 13) ^ gf_mul(a3, 9);
                s[i + 1] = gf_mul(a0, 9) ^ gf_mul(a1, 14) ^ gf_mul(a2, 11) ^ gf_mul(a3, 13);
                s[i + 2] = gf_mul(a0, 13) ^ gf_mul(a1, 9) ^ gf_mul(a2, 14) ^ gf_mul(a3, 11);
                s[i + 3] = gf_mul(a0, 11) ^ gf_mul(a1, 13) ^ gf_mul(a2, 9) ^ gf_mul(a3, 14);
            }
        }
        let t = s;
        s[1] = t[13]; s[5] = t[1]; s[9] = t[5]; s[13] = t[9];
        s[2] = t[10]; s[6] = t[14]; s[10] = t[2]; s[14] = t[6];
        s[3] = t[7]; s[7] = t[11]; s[11] = t[15]; s[15] = t[3];
        for b in &mut s {
            *b = INV_SBOX[*b as usize];
        }
        for i in 0..16 {
            s[i] ^= self.rk[0][i];
        }
        s
    }
}

fn aes_winzip_ctr(aes: &AesKey, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut ctr = [0u8; 16];
    let mut block_num = 1u64;
    for chunk in data.chunks(16) {
        ctr[0..8].copy_from_slice(&block_num.to_le_bytes());
        ctr[8..16].fill(0);
        let ks = aes.encrypt_block(ctr);
        for (i, &b) in chunk.iter().enumerate() {
            out.push(b ^ ks[i]);
        }
        block_num = block_num.wrapping_add(1);
    }
    out
}

/// WinZip AE-1/AE-2 decryption (`strength`: `1=AES-128`, `2=AES-192`, `3=AES-256`).
pub fn winzip_aes_decrypt(
    raw: &[u8],
    password: &str,
    strength: u8,
) -> Result<Vec<u8>, &'static str> {
    let (salt_len, key_len) = match strength {
        1 => (8usize, 16usize),
        2 => (12usize, 24usize),
        3 => (16usize, 32usize),
        _ => return Err("Unsupported WinZip AES strength"),
    };
    if raw.len() < salt_len + 2 + 10 {
        return Err("Truncated WinZip AES payload");
    }
    let salt = &raw[..salt_len];
    let stored_pvv = &raw[salt_len..salt_len + 2];
    let ciphertext = &raw[salt_len + 2..raw.len() - 10];
    let stored_mac = &raw[raw.len() - 10..];

    let dk = pbkdf2_hmac_sha1(password.as_bytes(), salt, 1000, key_len * 2 + 2);
    let enc_key = &dk[..key_len];
    let auth_key = &dk[key_len..key_len * 2];
    let calc_pvv = &dk[key_len * 2..key_len * 2 + 2];

    if calc_pvv != stored_pvv {
        return Err("wrong_password");
    }
    let calc_mac = hmac_sha1(auth_key, ciphertext);
    if &calc_mac[..10] != stored_mac {
        return Err("wrong_password");
    }
    let aes = AesKey::new(enc_key).ok_or("Bad AES key")?;
    Ok(aes_winzip_ctr(&aes, ciphertext))
}

/// WinZip AE-2 AES-256 encryption (`salt16 || pvv(2) || ciphertext || hmac10`).
pub fn winzip_aes256_encrypt(plain: &[u8], password: &str, salt16: [u8; 16]) -> Vec<u8> {
    let dk = pbkdf2_hmac_sha1(password.as_bytes(), &salt16, 1000, 66);
    let enc_key = &dk[0..32];
    let auth_key = &dk[32..64];
    let pvv = &dk[64..66];
    let aes = AesKey::new(enc_key).unwrap();
    let ciphertext = aes_winzip_ctr(&aes, plain);
    let mac = hmac_sha1(auth_key, &ciphertext);

    let mut out = Vec::with_capacity(16 + 2 + ciphertext.len() + 10);
    out.extend_from_slice(&salt16);
    out.extend_from_slice(pvv);
    out.extend_from_slice(&ciphertext);
    out.extend_from_slice(&mac[..10]);
    out
}

/// AES-256-CBC decryption (used for RAR5 encrypted headers and file data).
pub fn aes256_cbc_decrypt(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let Some(aes) = AesKey::new(key) else {
        return Vec::new();
    };
    let blocks = data.len() / 16;
    let mut out = Vec::with_capacity(blocks * 16);
    let mut prev = *iv;
    for b in 0..blocks {
        let mut blk = [0u8; 16];
        blk.copy_from_slice(&data[b * 16..b * 16 + 16]);
        let dec = aes.decrypt_block(blk);
        for i in 0..16 {
            out.push(dec[i] ^ prev[i]);
        }
        prev = blk;
    }
    out
}

/// Lightweight deterministic salt generator mixed with uptime & entry index.
pub fn derive_salt(seed: u64, index: usize, out: &mut [u8]) {
    let mut s = seed ^ ((index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    for b in out.iter_mut() {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        let v = s.wrapping_mul(0x2545_F491_4F6C_DD1D);
        *b = (v >> 56) as u8;
    }
}
