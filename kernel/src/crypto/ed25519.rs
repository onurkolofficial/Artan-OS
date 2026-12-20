//! # RFC 8032 Ed25519 Digital Signatures (`kernel/src/crypto/ed25519.rs`)
//!
//! Pure `#![no_std]` Ed25519 key generation, signing, and verification using
//! twisted Edwards extended coordinates `(X:Y:Z:T)` over `GF(2^255 - 19)`.
//! Powers `.artapp` package signing, trust verification, and OS update integrity.

use crate::crypto::sha256::{ct_eq, sha512, Sha512};
use crate::crypto::x25519::Fe;

/// Curve constant `d = -121665 / 121666 mod p`.
const D_BYTES: [u8; 32] = [
    0xa3, 0x78, 0x59, 0x13, 0xca, 0x4d, 0xeb, 0x75, 0xab, 0xd8, 0x41, 0x41, 0x4d, 0x0a, 0x70, 0x00,
    0x98, 0xe8, 0x79, 0x77, 0x79, 0x40, 0xc7, 0x8c, 0x73, 0xfe, 0x6f, 0x2b, 0xee, 0x6c, 0x03, 0x52,
];

/// `2 * d mod p` for unified extended point addition.
const D2_BYTES: [u8; 32] = [
    0x59, 0xf1, 0xb2, 0x26, 0x94, 0x9b, 0xd6, 0xeb, 0x56, 0xb1, 0x83, 0x82, 0x9a, 0x14, 0xe0, 0x00,
    0x30, 0xd1, 0xf3, 0xee, 0xf2, 0x80, 0x8e, 0x19, 0xe7, 0xfc, 0xdf, 0x56, 0xdc, 0xd9, 0x06, 0x24,
];

/// `sqrt(-1) = 2^((p - 1) / 4) mod p`.
const SQRT_M1_BYTES: [u8; 32] = [
    0xb0, 0xa0, 0x0e, 0x4a, 0x27, 0x1b, 0xee, 0xc4, 0x78, 0xe4, 0x2f, 0xad, 0x06, 0x18, 0x43, 0x2f,
    0xa7, 0xd7, 0xfb, 0x3d, 0x99, 0x00, 0x4d, 0x2b, 0x0b, 0xdf, 0xc1, 0x4f, 0x80, 0x24, 0x83, 0x2b,
];

/// Basepoint `B` encoded in RFC 8032 format (`By = 4/5 mod p`, positive `Bx`).
const BASE_ENC: [u8; 32] = [
    0x58, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
    0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66,
];

/// Prime subgroup order `L = 2^252 + 27742317777372353535851937790883648493` in 4 x u64 LE limbs.
const L_LIMBS: [u64; 4] = [
    0x5812_631a_5cf5_d3ed,
    0x14de_f9de_a2f7_9cd6,
    0x0000_0000_0000_0000,
    0x1000_0000_0000_0000,
];

/// Prime field modulus `p = 2^255 - 19` in 4 x u64 LE limbs for canonical y check.
const P_LIMBS: [u64; 4] = [
    0xFFFF_FFFF_FFFF_FFED,
    0xFFFF_FFFF_FFFF_FFFF,
    0xFFFF_FFFF_FFFF_FFFF,
    0x7FFF_FFFF_FFFF_FFFF,
];

#[derive(Clone, Copy)]
struct ExtPoint {
    x: Fe,
    y: Fe,
    z: Fe,
    t: Fe,
}

impl ExtPoint {
    const IDENTITY: Self = Self {
        x: Fe::ZERO,
        y: Fe::ONE,
        z: Fe::ONE,
        t: Fe::ZERO,
    };

    /// Unified complete twisted Edwards addition (`a = -1`), valid for all points including doubling.
    fn add(self, other: Self) -> Self {
        let d2 = Fe::from_bytes(&D2_BYTES);
        let a = self.y.sub(self.x).mul(other.y.sub(other.x));
        let b = self.y.add(self.x).reduce_weak().mul(other.y.add(other.x).reduce_weak());
        let c = self.t.mul(d2).mul(other.t);
        let d = self.z.mul(other.z).mul_small(2);
        let e = b.sub(a);
        let f = d.sub(c);
        let g = d.add(c).reduce_weak();
        let h = b.add(a).reduce_weak();
        Self {
            x: e.mul(f),
            y: g.mul(h),
            z: f.mul(g),
            t: e.mul(h),
        }
    }

    fn double(self) -> Self {
        self.add(self)
    }

    fn scalar_mul(self, s: &[u8; 32]) -> Self {
        let mut acc = Self::IDENTITY;
        let mut base = self;
        for byte_idx in 0..32 {
            let byte = s[byte_idx];
            for bit in 0..8 {
                if ((byte >> bit) & 1) != 0 {
                    acc = acc.add(base);
                }
                base = base.double();
            }
        }
        acc
    }

    fn encode(self) -> [u8; 32] {
        let z_inv = self.z.invert();
        let x = self.x.mul(z_inv);
        let y = self.y.mul(z_inv);
        let mut out = y.to_bytes();
        if x.is_negative() {
            out[31] |= 0x80;
        }
        out
    }

    fn decode(enc: &[u8; 32]) -> Option<Self> {
        let sign = (enc[31] >> 7) & 1;
        let mut y_bytes = *enc;
        y_bytes[31] &= 0x7F;

        // Enforce canonical `y < p`
        if !lt_u256(&bytes32_to_u64x4(&y_bytes), &P_LIMBS) {
            return None;
        }

        let y = Fe::from_bytes(&y_bytes);
        let d = Fe::from_bytes(&D_BYTES);
        let y2 = y.sq();
        let u = y2.sub(Fe::ONE);
        let v = d.mul(y2).add(Fe::ONE).reduce_weak();

        // Candidate x = u * v^3 * (u * v^7)^((p - 5) / 8)
        let v2 = v.sq();
        let v3 = v2.mul(v);
        let v7 = v3.sq().mul(v);
        let uv3 = u.mul(v3);
        let uv7 = u.mul(v7);
        let mut x = uv3.mul(uv7.pow22523());

        // Check `v * x^2 == u` or `v * x^2 == -u`
        let vx2 = v.mul(x.sq());
        if !ct_eq(&vx2.to_bytes(), &u.to_bytes()) {
            let neg_u = u.neg();
            if ct_eq(&vx2.to_bytes(), &neg_u.to_bytes()) {
                x = x.mul(Fe::from_bytes(&SQRT_M1_BYTES));
            } else {
                return None;
            }
        }

        if x.is_zero() && sign == 1 {
            return None;
        }
        if (x.is_negative() as u8) != sign {
            x = x.neg();
        }
        Some(Self {
            x,
            y,
            z: Fe::ONE,
            t: x.mul(y),
        })
    }

    fn basepoint() -> Self {
        Self::decode(&BASE_ENC).unwrap_or(Self::IDENTITY)
    }
}

// ============================================================================
// Exact 512-bit / 256-bit Scalar Arithmetic Modulo Subgroup Order `L`
// ============================================================================

fn bytes32_to_u64x4(b: &[u8; 32]) -> [u64; 4] {
    [
        u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]),
        u64::from_le_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]),
        u64::from_le_bytes([b[16], b[17], b[18], b[19], b[20], b[21], b[22], b[23]]),
        u64::from_le_bytes([b[24], b[25], b[26], b[27], b[28], b[29], b[30], b[31]]),
    ]
}

fn u64x4_to_bytes32(w: &[u64; 4]) -> [u8; 32] {
    let mut out = [0u8; 32];
    for i in 0..4 {
        out[i * 8..i * 8 + 8].copy_from_slice(&w[i].to_le_bytes());
    }
    out
}

fn lt_u256(a: &[u64; 4], b: &[u64; 4]) -> bool {
    for i in (0..4).rev() {
        if a[i] != b[i] {
            return a[i] < b[i];
        }
    }
    false
}

/// Exact shift-and-subtract reduction of an arbitrary 512-bit little-endian integer modulo `L`.
fn reduce_512_mod_l(limbs: &[u64; 8]) -> [u8; 32] {
    let mut rem = [0u64; 5]; // 320-bit remainder (always < 2*L < 2^254)
    for bit in (0..512).rev() {
        // rem <<= 1
        let mut carry = (limbs[bit >> 6] >> (bit & 63)) & 1;
        for w in &mut rem {
            let next_carry = *w >> 63;
            *w = (*w << 1) | carry;
            carry = next_carry;
        }
        // If rem >= L, rem -= L
        let ge = rem[4] != 0 || !lt_u256(&[rem[0], rem[1], rem[2], rem[3]], &L_LIMBS);
        if ge {
            let mut borrow: u128 = 0;
            for i in 0..4 {
                let lhs = rem[i] as u128;
                let rhs = (L_LIMBS[i] as u128) + borrow;
                if lhs >= rhs {
                    rem[i] = (lhs - rhs) as u64;
                    borrow = 0;
                } else {
                    rem[i] = ((1u128 << 64) + lhs - rhs) as u64;
                    borrow = 1;
                }
            }
            rem[4] = rem[4].wrapping_sub(borrow as u64);
        }
    }
    u64x4_to_bytes32(&[rem[0], rem[1], rem[2], rem[3]])
}

fn reduce_bytes64_mod_l(b: &[u8; 64]) -> [u8; 32] {
    let mut limbs = [0u64; 8];
    for i in 0..8 {
        let o = i * 8;
        limbs[i] = u64::from_le_bytes([
            b[o],
            b[o + 1],
            b[o + 2],
            b[o + 3],
            b[o + 4],
            b[o + 5],
            b[o + 6],
            b[o + 7],
        ]);
    }
    reduce_512_mod_l(&limbs)
}

/// Computes `(a * b + c) mod L` where `a`, `b`, `c` are 32-byte little-endian scalars.
fn scalar_mul_add_mod_l(a: &[u8; 32], b: &[u8; 32], c: &[u8; 32]) -> [u8; 32] {
    let aw = bytes32_to_u64x4(a);
    let bw = bytes32_to_u64x4(b);
    let cw = bytes32_to_u64x4(c);

    let mut prod = [0u64; 8];
    for i in 0..4 {
        let mut carry: u128 = 0;
        for j in 0..4 {
            let acc = (prod[i + j] as u128) + (aw[i] as u128) * (bw[j] as u128) + carry;
            prod[i + j] = acc as u64;
            carry = acc >> 64;
        }
        prod[i + 4] = carry as u64;
    }

    // Add `c`
    let mut carry: u128 = 0;
    for i in 0..4 {
        let acc = (prod[i] as u128) + (cw[i] as u128) + carry;
        prod[i] = acc as u64;
        carry = acc >> 64;
    }
    for i in 4..8 {
        if carry == 0 {
            break;
        }
        let acc = (prod[i] as u128) + carry;
        prod[i] = acc as u64;
        carry = acc >> 64;
    }
    reduce_512_mod_l(&prod)
}

fn clamp_scalar(h_lo: &[u8]) -> [u8; 32] {
    let mut s = [0u8; 32];
    s.copy_from_slice(&h_lo[..32]);
    s[0] &= 248;
    s[31] &= 127;
    s[31] |= 64;
    s
}

/// Derives the 32-byte Ed25519 public key from a 32-byte secret seed (RFC 8032 §5.1.5).
pub fn public_key(seed: &[u8; 32]) -> [u8; 32] {
    let h = sha512(seed);
    let a = clamp_scalar(&h[..32]);
    ExtPoint::basepoint().scalar_mul(&a).encode()
}

/// Signs `msg` with 32-byte secret `seed`, returning a 64-byte Ed25519 signature (RFC 8032 §5.1.6).
pub fn sign(seed: &[u8; 32], msg: &[u8]) -> [u8; 64] {
    let h = sha512(seed);
    let a = clamp_scalar(&h[..32]);
    let prefix = &h[32..64];
    let pub_bytes = ExtPoint::basepoint().scalar_mul(&a).encode();

    // r = SHA-512(prefix || msg) mod L
    let mut h_r = Sha512::new();
    h_r.update(prefix);
    h_r.update(msg);
    let r = reduce_bytes64_mod_l(&h_r.finalize());
    let r_enc = ExtPoint::basepoint().scalar_mul(&r).encode();

    // k = SHA-512(R || A || msg) mod L
    let mut h_k = Sha512::new();
    h_k.update(&r_enc);
    h_k.update(&pub_bytes);
    h_k.update(msg);
    let k = reduce_bytes64_mod_l(&h_k.finalize());

    // S = (r + k * a) mod L
    let s = scalar_mul_add_mod_l(&k, &a, &r);

    let mut sig = [0u8; 64];
    sig[..32].copy_from_slice(&r_enc);
    sig[32..64].copy_from_slice(&s);
    sig
}

/// Verifies a 64-byte Ed25519 signature against `pubkey` and `msg` (RFC 8032 §5.1.7).
pub fn verify(pubkey: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    let mut r_enc = [0u8; 32];
    let mut s_bytes = [0u8; 32];
    r_enc.copy_from_slice(&sig[..32]);
    s_bytes.copy_from_slice(&sig[32..64]);

    // Enforce canonical `S < L` to prevent signature malleability.
    if !lt_u256(&bytes32_to_u64x4(&s_bytes), &L_LIMBS) {
        return false;
    }

    let Some(a_pt) = ExtPoint::decode(pubkey) else {
        return false;
    };
    let Some(r_pt) = ExtPoint::decode(&r_enc) else {
        return false;
    };

    let mut h_k = Sha512::new();
    h_k.update(&r_enc);
    h_k.update(pubkey);
    h_k.update(msg);
    let k = reduce_bytes64_mod_l(&h_k.finalize());

    let lhs = ExtPoint::basepoint().scalar_mul(&s_bytes).encode();
    let rhs = r_pt.add(a_pt.scalar_mul(&k)).encode();
    ct_eq(&lhs, &rhs)
}

/// Runs official RFC 8032 §7.1 Test Vector 1 (empty message) & tamper rejection check.
pub fn self_test() -> bool {
    let seed: [u8; 32] = [
        0x9d, 0x61, 0xb1, 0x9d, 0xef, 0xfd, 0x5a, 0x60, 0xba, 0x84, 0x4a, 0xf4, 0x92, 0xec, 0x2c,
        0xc4, 0x44, 0x49, 0xc5, 0x69, 0x7b, 0x32, 0x69, 0x19, 0x70, 0x3b, 0xac, 0x03, 0x1c, 0xae,
        0x7f, 0x60,
    ];
    let exp_pub: [u8; 32] = [
        0xd7, 0x5a, 0x98, 0x01, 0x82, 0xb1, 0x0a, 0xb7, 0xd5, 0x4b, 0xfe, 0xd3, 0xc9, 0x64, 0x07,
        0x3a, 0x0e, 0xe1, 0x72, 0xf3, 0xda, 0xa6, 0x23, 0x25, 0xaf, 0x02, 0x1a, 0x68, 0xf7, 0x07,
        0x51, 0x1a,
    ];
    let exp_sig_head: [u8; 8] = [0xe5, 0x56, 0x43, 0x00, 0xc3, 0x60, 0xac, 0x72];
    let exp_sig_tail: [u8; 8] = [0x65, 0x51, 0x41, 0x43, 0x8e, 0x7a, 0x10, 0x0b];

    let pk = public_key(&seed);
    if !ct_eq(&pk, &exp_pub) {
        return false;
    }
    let sig = sign(&seed, b"");
    if !ct_eq(&sig[..8], &exp_sig_head) || !ct_eq(&sig[56..64], &exp_sig_tail) {
        return false;
    }
    if !verify(&pk, b"", &sig) {
        return false;
    }
    // Must reject tampered message
    !verify(&pk, b"x", &sig)
}
