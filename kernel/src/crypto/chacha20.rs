//! # RFC 8439 ChaCha20 Stream Cipher & Poly1305 AEAD (`kernel/src/crypto/chacha20.rs`)
//!
//! Pure `#![no_std]` constant-time implementation powering:
//! - TLS 1.3 cipher suite `TLS_CHACHA20_POLY1305_SHA256 (0x1303)`,
//! - Kernel CSPRNG fast-key-erasure stream (`rng.rs`).

use alloc::vec::Vec;

use crate::crypto::sha256::ct_eq;

#[inline]
fn quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(16);

    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(12);

    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(8);

    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(7);
}

/// Computes a single 64-byte ChaCha20 keystream block (RFC 8439 §2.3).
pub fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut state = [0u32; 16];
    state[0] = 0x6170_7865; // "expa"
    state[1] = 0x3320_646e; // "nd 3"
    state[2] = 0x7962_2d32; // "2-by"
    state[3] = 0x6b20_6574; // "te k"
    for i in 0..8 {
        state[4 + i] = u32::from_le_bytes([
            key[i * 4],
            key[i * 4 + 1],
            key[i * 4 + 2],
            key[i * 4 + 3],
        ]);
    }
    state[12] = counter;
    state[13] = u32::from_le_bytes([nonce[0], nonce[1], nonce[2], nonce[3]]);
    state[14] = u32::from_le_bytes([nonce[4], nonce[5], nonce[6], nonce[7]]);
    state[15] = u32::from_le_bytes([nonce[8], nonce[9], nonce[10], nonce[11]]);

    let mut working = state;
    for _ in 0..10 {
        // Column rounds
        quarter_round(&mut working, 0, 4, 8, 12);
        quarter_round(&mut working, 1, 5, 9, 13);
        quarter_round(&mut working, 2, 6, 10, 14);
        quarter_round(&mut working, 3, 7, 11, 15);
        // Diagonal rounds
        quarter_round(&mut working, 0, 5, 10, 15);
        quarter_round(&mut working, 1, 6, 11, 12);
        quarter_round(&mut working, 2, 7, 8, 13);
        quarter_round(&mut working, 3, 4, 9, 14);
    }

    let mut out = [0u8; 64];
    for i in 0..16 {
        let w = working[i].wrapping_add(state[i]);
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}

/// XORs `data` in place with the ChaCha20 keystream starting at `initial_counter`.
pub fn chacha20_xor(key: &[u8; 32], initial_counter: u32, nonce: &[u8; 12], data: &mut [u8]) {
    let mut counter = initial_counter;
    let mut off = 0usize;
    while off < data.len() {
        let ks = chacha20_block(key, counter, nonce);
        let take = (data.len() - off).min(64);
        for i in 0..take {
            data[off + i] ^= ks[i];
        }
        off += take;
        counter = counter.wrapping_add(1);
    }
}

/// Computes the 16-byte RFC 8439 Poly1305 authenticator using exact radix-`2^26` limbs.
pub fn poly1305_mac(otk: &[u8; 32], msg: &[u8]) -> [u8; 16] {
    let t0 = u32::from_le_bytes([otk[0], otk[1], otk[2], otk[3]]);
    let t1 = u32::from_le_bytes([otk[4], otk[5], otk[6], otk[7]]);
    let t2 = u32::from_le_bytes([otk[8], otk[9], otk[10], otk[11]]);
    let t3 = u32::from_le_bytes([otk[12], otk[13], otk[14], otk[15]]);

    // Clamped r in 5 x 26-bit limbs
    let r0 = (t0 & 0x03ff_ffff) as u64;
    let r1 = (((t0 >> 26) | (t1 << 6)) & 0x03ff_ff03) as u64;
    let r2 = (((t1 >> 20) | (t2 << 12)) & 0x03ff_c0ff) as u64;
    let r3 = (((t2 >> 14) | (t3 << 18)) & 0x03f0_3fff) as u64;
    let r4 = ((t3 >> 8) & 0x000f_ffff) as u64;

    let s1 = r1 * 5;
    let s2 = r2 * 5;
    let s3 = r3 * 5;
    let s4 = r4 * 5;

    let (mut h0, mut h1, mut h2, mut h3, mut h4): (u64, u64, u64, u64, u64) = (0, 0, 0, 0, 0);

    let mut pos = 0usize;
    while pos < msg.len() {
        let mut blk = [0u8; 17];
        let take = (msg.len() - pos).min(16);
        blk[..take].copy_from_slice(&msg[pos..pos + take]);
        blk[take] = 1; // hibit
        pos += take;

        let b0 = u32::from_le_bytes([blk[0], blk[1], blk[2], blk[3]]) as u64;
        let b1 = u32::from_le_bytes([blk[4], blk[5], blk[6], blk[7]]) as u64;
        let b2 = u32::from_le_bytes([blk[8], blk[9], blk[10], blk[11]]) as u64;
        let b3 = u32::from_le_bytes([blk[12], blk[13], blk[14], blk[15]]) as u64;
        let hibit = (blk[16] as u64) << 24;

        h0 += b0 & 0x03ff_ffff;
        h1 += ((b0 >> 26) | (b1 << 6)) & 0x03ff_ffff;
        h2 += ((b1 >> 20) | (b2 << 12)) & 0x03ff_ffff;
        h3 += ((b2 >> 14) | (b3 << 18)) & 0x03ff_ffff;
        h4 += (b3 >> 8) | hibit;

        let d0 = h0 * r0 + h1 * s4 + h2 * s3 + h3 * s2 + h4 * s1;
        let mut d1 = h0 * r1 + h1 * r0 + h2 * s4 + h3 * s3 + h4 * s2;
        let mut d2 = h0 * r2 + h1 * r1 + h2 * r0 + h3 * s4 + h4 * s3;
        let mut d3 = h0 * r3 + h1 * r2 + h2 * r1 + h3 * r0 + h4 * s4;
        let mut d4 = h0 * r4 + h1 * r3 + h2 * r2 + h3 * r1 + h4 * r0;

        let mut c = d0 >> 26;
        h0 = d0 & 0x03ff_ffff;
        d1 += c;
        c = d1 >> 26;
        h1 = d1 & 0x03ff_ffff;
        d2 += c;
        c = d2 >> 26;
        h2 = d2 & 0x03ff_ffff;
        d3 += c;
        c = d3 >> 26;
        h3 = d3 & 0x03ff_ffff;
        d4 += c;
        c = d4 >> 26;
        h4 = d4 & 0x03ff_ffff;
        h0 += c * 5;
        c = h0 >> 26;
        h0 &= 0x03ff_ffff;
        h1 += c;
    }

    // Full carry propagation
    let mut c = h1 >> 26;
    h1 &= 0x03ff_ffff;
    h2 += c;
    c = h2 >> 26;
    h2 &= 0x03ff_ffff;
    h3 += c;
    c = h3 >> 26;
    h3 &= 0x03ff_ffff;
    h4 += c;
    c = h4 >> 26;
    h4 &= 0x03ff_ffff;
    h0 += c * 5;
    c = h0 >> 26;
    h0 &= 0x03ff_ffff;
    h1 += c;

    // Compute h - (2^130 - 5) = h + 5 - 2^130
    let mut g0 = h0 + 5;
    c = g0 >> 26;
    g0 &= 0x03ff_ffff;
    let mut g1 = h1 + c;
    c = g1 >> 26;
    g1 &= 0x03ff_ffff;
    let mut g2 = h2 + c;
    c = g2 >> 26;
    g2 &= 0x03ff_ffff;
    let mut g3 = h3 + c;
    c = g3 >> 26;
    g3 &= 0x03ff_ffff;
    let g4 = h4.wrapping_add(c).wrapping_sub(1 << 26);

    // Select g if g4 did not borrow (bit 63 == 0), else keep h
    let mask = (g4 >> 63).wrapping_sub(1); // 0xFFFF.. if g4 >= 0 else 0
    let nmask = !mask;
    h0 = (h0 & nmask) | (g0 & mask);
    h1 = (h1 & nmask) | (g1 & mask);
    h2 = (h2 & nmask) | (g2 & mask);
    h3 = (h3 & nmask) | (g3 & mask);
    h4 = (h4 & nmask) | (g4 & mask);

    // Pack limbs into 4 x 32-bit words and add pad `s = otk[16..32]`
    let mut f0 = (h0 | (h1 << 26)) & 0xFFFF_FFFF;
    let mut f1 = ((h1 >> 6) | (h2 << 20)) & 0xFFFF_FFFF;
    let mut f2 = ((h2 >> 12) | (h3 << 14)) & 0xFFFF_FFFF;
    let mut f3 = ((h3 >> 18) | (h4 << 8)) & 0xFFFF_FFFF;

    let p0 = u32::from_le_bytes([otk[16], otk[17], otk[18], otk[19]]) as u64;
    let p1 = u32::from_le_bytes([otk[20], otk[21], otk[22], otk[23]]) as u64;
    let p2 = u32::from_le_bytes([otk[24], otk[25], otk[26], otk[27]]) as u64;
    let p3 = u32::from_le_bytes([otk[28], otk[29], otk[30], otk[31]]) as u64;

    f0 += p0;
    f1 += p1 + (f0 >> 32);
    f2 += p2 + (f1 >> 32);
    f3 += p3 + (f2 >> 32);

    let mut tag = [0u8; 16];
    tag[0..4].copy_from_slice(&(f0 as u32).to_le_bytes());
    tag[4..8].copy_from_slice(&(f1 as u32).to_le_bytes());
    tag[8..12].copy_from_slice(&(f2 as u32).to_le_bytes());
    tag[12..16].copy_from_slice(&(f3 as u32).to_le_bytes());
    tag
}

fn build_aead_mac_data(aad: &[u8], ct: &[u8]) -> Vec<u8> {
    let aad_pad = (16 - (aad.len() % 16)) % 16;
    let ct_pad = (16 - (ct.len() % 16)) % 16;
    let mut mac_in = Vec::with_capacity(aad.len() + aad_pad + ct.len() + ct_pad + 16);
    mac_in.extend_from_slice(aad);
    mac_in.resize(mac_in.len() + aad_pad, 0);
    mac_in.extend_from_slice(ct);
    mac_in.resize(mac_in.len() + ct_pad, 0);
    mac_in.extend_from_slice(&(aad.len() as u64).to_le_bytes());
    mac_in.extend_from_slice(&(ct.len() as u64).to_le_bytes());
    mac_in
}

/// Encrypts `plaintext` with RFC 8439 AEAD_CHACHA20_POLY1305, returning `(ciphertext, 16B tag)`.
pub fn aead_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    let block0 = chacha20_block(key, 0, nonce);
    let mut otk = [0u8; 32];
    otk.copy_from_slice(&block0[..32]);

    let mut ct = plaintext.to_vec();
    chacha20_xor(key, 1, nonce, &mut ct);

    let mac_in = build_aead_mac_data(aad, &ct);
    let tag = poly1305_mac(&otk, &mac_in);
    (ct, tag)
}

/// Authenticates and decrypts RFC 8439 AEAD_CHACHA20_POLY1305 ciphertext.
pub fn aead_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext: &[u8],
    tag: &[u8; 16],
) -> Option<Vec<u8>> {
    let block0 = chacha20_block(key, 0, nonce);
    let mut otk = [0u8; 32];
    otk.copy_from_slice(&block0[..32]);

    let mac_in = build_aead_mac_data(aad, ciphertext);
    let expected = poly1305_mac(&otk, &mac_in);
    if !ct_eq(&expected, tag) {
        return None;
    }

    let mut pt = ciphertext.to_vec();
    chacha20_xor(key, 1, nonce, &mut pt);
    Some(pt)
}

/// Runs the official RFC 8439 §2.8.2 AEAD test vector.
pub fn self_test() -> bool {
    let key: [u8; 32] = [
        0x80, 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x8b, 0x8c, 0x8d, 0x8e,
        0x8f, 0x90, 0x91, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0x9b, 0x9c, 0x9d,
        0x9e, 0x9f,
    ];
    let nonce: [u8; 12] = [
        0x07, 0x00, 0x00, 0x00, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47,
    ];
    let aad: [u8; 12] = [
        0x50, 0x51, 0x52, 0x53, 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7,
    ];
    let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
    let (ct, tag) = aead_encrypt(&key, &nonce, &aad, pt);

    let exp_tag: [u8; 16] = [
        0x1a, 0xe1, 0x0b, 0x59, 0x4f, 0x09, 0xe2, 0x6a, 0x7e, 0x90, 0x2e, 0xcb, 0xd0, 0x60, 0x06,
        0x91,
    ];
    if !ct_eq(&tag, &exp_tag) {
        return false;
    }
    match aead_decrypt(&key, &nonce, &aad, &ct, &tag) {
        Some(dec) => ct_eq(&dec, pt),
        None => false,
    }
}
