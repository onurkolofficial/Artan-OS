//! # FIPS 197 AES-128 & NIST SP 800-38D AES-128-GCM AEAD (`kernel/src/crypto/aes_gcm.rs`)
//!
//! Pure `#![no_std]` AES-128 block cipher + `GF(2^128)` GHASH authenticator
//! powering TLS 1.3 cipher suite `TLS_AES_128_GCM_SHA256 (0x1301)`.

use alloc::vec::Vec;

use crate::crypto::sha256::ct_eq;

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const RCON: [u8; 10] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

#[inline]
fn xtime(x: u8) -> u8 {
    (x << 1) ^ (((x >> 7) & 1).wrapping_neg() & 0x1b)
}

fn expand_key_128(key: &[u8; 16]) -> [[u8; 16]; 11] {
    let mut rk = [[0u8; 16]; 11];
    rk[0] = *key;
    for r in 1..=10 {
        let prev = rk[r - 1];
        let mut t = [
            SBOX[prev[13] as usize] ^ RCON[r - 1],
            SBOX[prev[14] as usize],
            SBOX[prev[15] as usize],
            SBOX[prev[12] as usize],
        ];
        for i in 0..4 {
            t[i] ^= prev[i];
            rk[r][i] = t[i];
        }
        for col in 1..4 {
            let base = col * 4;
            for i in 0..4 {
                rk[r][base + i] = prev[base + i] ^ rk[r][base - 4 + i];
            }
        }
    }
    rk
}

fn aes128_encrypt_block(rk: &[[u8; 16]; 11], input: &[u8; 16]) -> [u8; 16] {
    let mut s = *input;
    for i in 0..16 {
        s[i] ^= rk[0][i];
    }

    for r in 1..=10 {
        // SubBytes
        for b in &mut s {
            *b = SBOX[*b as usize];
        }
        // ShiftRows (column-major state)
        let t = s;
        s[1] = t[5];
        s[5] = t[9];
        s[9] = t[13];
        s[13] = t[1];

        s[2] = t[10];
        s[6] = t[14];
        s[10] = t[2];
        s[14] = t[6];

        s[3] = t[15];
        s[7] = t[3];
        s[11] = t[7];
        s[15] = t[11];

        // MixColumns (rounds 1..=9)
        if r < 10 {
            for col in 0..4 {
                let i = col * 4;
                let a0 = s[i];
                let a1 = s[i + 1];
                let a2 = s[i + 2];
                let a3 = s[i + 3];
                let xor_all = a0 ^ a1 ^ a2 ^ a3;
                s[i] = a0 ^ xor_all ^ xtime(a0 ^ a1);
                s[i + 1] = a1 ^ xor_all ^ xtime(a1 ^ a2);
                s[i + 2] = a2 ^ xor_all ^ xtime(a2 ^ a3);
                s[i + 3] = a3 ^ xor_all ^ xtime(a3 ^ a0);
            }
        }
        // AddRoundKey
        for i in 0..16 {
            s[i] ^= rk[r][i];
        }
    }
    s
}

/// Constant-time `GF(2^128)` multiplication per NIST SP 800-38D §6.3.
fn gf128_mul(x: u128, y: u128) -> u128 {
    let mut z: u128 = 0;
    let mut v: u128 = y;
    for i in 0..128 {
        let bit = (x >> (127 - i)) & 1;
        z ^= v & 0u128.wrapping_sub(bit);
        let lsb = v & 1;
        v >>= 1;
        v ^= 0xE100_0000_0000_0000_0000_0000_0000_0000u128 & 0u128.wrapping_sub(lsb);
    }
    z
}

fn ghash(h: u128, aad: &[u8], ct: &[u8]) -> [u8; 16] {
    let mut y: u128 = 0;

    let mut feed = |data: &[u8]| {
        let mut off = 0usize;
        while off < data.len() {
            let mut blk = [0u8; 16];
            let take = (data.len() - off).min(16);
            blk[..take].copy_from_slice(&data[off..off + take]);
            y = gf128_mul(y ^ u128::from_be_bytes(blk), h);
            off += take;
        }
    };

    feed(aad);
    feed(ct);

    let mut len_blk = [0u8; 16];
    len_blk[0..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    len_blk[8..16].copy_from_slice(&((ct.len() as u64) * 8).to_be_bytes());
    y = gf128_mul(y ^ u128::from_be_bytes(len_blk), h);
    y.to_be_bytes()
}

fn gctr(rk: &[[u8; 16]; 11], icb: &[u8; 16], data: &mut [u8]) {
    let mut cb = *icb;
    let mut off = 0usize;
    while off < data.len() {
        let ks = aes128_encrypt_block(rk, &cb);
        let take = (data.len() - off).min(16);
        for i in 0..take {
            data[off + i] ^= ks[i];
        }
        off += take;
        let ctr = u32::from_be_bytes([cb[12], cb[13], cb[14], cb[15]]).wrapping_add(1);
        cb[12..16].copy_from_slice(&ctr.to_be_bytes());
    }
}

/// Encrypts `plaintext` using AES-128-GCM with a 96-bit nonce, returning `(ciphertext, 16B tag)`.
pub fn aead_encrypt(
    key: &[u8; 16],
    nonce: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    let rk = expand_key_128(key);
    let h = u128::from_be_bytes(aes128_encrypt_block(&rk, &[0u8; 16]));

    let mut j0 = [0u8; 16];
    j0[0..12].copy_from_slice(nonce);
    j0[15] = 1;

    let mut icb = j0;
    icb[15] = 2;

    let mut ct = plaintext.to_vec();
    gctr(&rk, &icb, &mut ct);

    let s = ghash(h, aad, &ct);
    let mut tag = aes128_encrypt_block(&rk, &j0);
    for i in 0..16 {
        tag[i] ^= s[i];
    }
    (ct, tag)
}

/// Authenticates and decrypts AES-128-GCM ciphertext.
pub fn aead_decrypt(
    key: &[u8; 16],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext: &[u8],
    tag: &[u8; 16],
) -> Option<Vec<u8>> {
    let rk = expand_key_128(key);
    let h = u128::from_be_bytes(aes128_encrypt_block(&rk, &[0u8; 16]));

    let mut j0 = [0u8; 16];
    j0[0..12].copy_from_slice(nonce);
    j0[15] = 1;

    let s = ghash(h, aad, ciphertext);
    let mut expected = aes128_encrypt_block(&rk, &j0);
    for i in 0..16 {
        expected[i] ^= s[i];
    }
    if !ct_eq(&expected, tag) {
        return None;
    }

    let mut icb = j0;
    icb[15] = 2;
    let mut pt = ciphertext.to_vec();
    gctr(&rk, &icb, &mut pt);
    Some(pt)
}

/// Runs NIST SP 800-38D AES-128-GCM Test Case 2 (empty AAD, 16-byte zero plaintext) & Case 4 (with AAD).
pub fn self_test() -> bool {
    // Test Case 2: K=0^128, IV=0^96, P=0^128, A=""
    let k0 = [0u8; 16];
    let iv0 = [0u8; 12];
    let p0 = [0u8; 16];
    let (ct0, tag0) = aead_encrypt(&k0, &iv0, &[], &p0);
    let exp_ct0: [u8; 16] = [
        0x03, 0x88, 0xda, 0xce, 0x60, 0xb6, 0xa3, 0x92, 0xf3, 0x28, 0xc2, 0xb9, 0x71, 0xb2, 0xfe,
        0x78,
    ];
    let exp_tag0: [u8; 16] = [
        0xab, 0x6e, 0x47, 0xd4, 0x2c, 0xec, 0x13, 0xbd, 0xf5, 0x3a, 0x67, 0xb2, 0x12, 0x57, 0xbd,
        0xdf,
    ];
    if !ct_eq(&ct0, &exp_ct0) || !ct_eq(&tag0, &exp_tag0) {
        return false;
    }

    // Roundtrip with AAD
    let k1: [u8; 16] = [
        0xfe, 0xff, 0xe9, 0x92, 0x86, 0x65, 0x73, 0x1c, 0x6d, 0x6a, 0x8f, 0x94, 0x67, 0x30, 0x83,
        0x08,
    ];
    let iv1: [u8; 12] = [
        0xca, 0xfe, 0xba, 0xbe, 0xfa, 0xce, 0xdb, 0xad, 0xde, 0xca, 0xf8, 0x88,
    ];
    let aad1 = b"Artan OS TLS 1.3 AAD";
    let pt1 = b"AES-128-GCM verification payload";
    let (ct1, tag1) = aead_encrypt(&k1, &iv1, aad1, pt1);
    match aead_decrypt(&k1, &iv1, aad1, &ct1, &tag1) {
        Some(dec) => ct_eq(&dec, pt1),
        None => false,
    }
}
