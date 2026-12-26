//! # Pure `#![no_std]` NIST P-256 (`secp256r1`) ECDSA Verification (`kernel/src/crypto/p256.rs`)
//!
//! Zero-dependency FIPS 186-4 / SEC 2 `secp256r1` ECDSA signature verifier using:
//! - 4-limb `[u64; 4]` Montgomery field arithmetic over both `Fp` (`p = 2^256 - 2^224 + 2^192 + 2^96 - 1`)
//!   and scalar field `Fn` (group order `n`),
//! - Complete projective point addition formulas (Renes–Costello–Batina 2015, Algorithm 4, `a = -3`)
//!   eliminating exceptional branches for point doubling, identity, and negation.

use crate::crypto::sha256::{ct_eq, sha256};

/// Prime modulus `p = 2^256 - 2^224 + 2^192 + 2^96 - 1` (little-endian limbs).
const P: [u64; 4] = [
    0xFFFF_FFFF_FFFF_FFFF,
    0x0000_0000_FFFF_FFFF,
    0x0000_0000_0000_0000,
    0xFFFF_FFFF_0000_0001,
];
const P_N0_INV: u64 = 0x0000_0000_0000_0001;
const P_R1: [u64; 4] = [
    0x0000_0000_0000_0001,
    0xFFFF_FFFF_0000_0000,
    0xFFFF_FFFF_FFFF_FFFF,
    0x0000_0000_FFFF_FFFE,
];
const P_R2: [u64; 4] = [
    0x0000_0000_0000_0003,
    0xFFFF_FFFB_FFFF_FFFF,
    0xFFFF_FFFF_FFFF_FFFE,
    0x0000_0004_FFFF_FFFD,
];

/// Group order `n` of `secp256r1`.
const N: [u64; 4] = [
    0xF3B9_CAC2_FC63_2551,
    0xBCE6_FAAD_A717_9E84,
    0xFFFF_FFFF_FFFF_FFFF,
    0xFFFF_FFFF_0000_0000,
];
const N_N0_INV: u64 = 0xCCD1_C8AA_EE00_BC4F;
const N_R1: [u64; 4] = [
    0x0C46_353D_039C_DAAF,
    0x4319_0552_58E8_617B,
    0x0000_0000_0000_0000,
    0x0000_0000_FFFF_FFFF,
];
const N_R2: [u64; 4] = [
    0x8324_4C95_BE79_EEA2,
    0x4699_799C_49BD_6FA6,
    0x2845_B239_2B6B_EC59,
    0x66E1_2D94_F3D9_5620,
];

/// Curve constant `b` in Montgomery form mod `p`.
const B_MONT: [u64; 4] = [
    0xD89C_DF62_29C4_BDDF,
    0xACF0_05CD_7884_3090,
    0xE5A2_20AB_F721_2ED6,
    0xDC30_061D_0487_4834,
];

/// Standard basepoint `G = (Gx, Gy)` in normal (non-Montgomery) little-endian limbs.
const GX: [u64; 4] = [
    0xF4A1_3945_D898_C296,
    0x7703_7D81_2DEB_33A0,
    0xF8BC_E6E5_63A4_40F2,
    0x6B17_D1F2_E12C_4247,
];
const GY: [u64; 4] = [
    0xCBB6_4068_37BF_51F5,
    0x2BCE_3357_6B31_5ECE,
    0x8EE7_EB4A_7C0F_9E16,
    0x4FE3_42E2_FE1A_7F9B,
];

// ============================================================================
// 256-bit Unsigned & Montgomery Primitives
// ============================================================================

#[inline]
fn is_zero_4(a: &[u64; 4]) -> bool {
    (a[0] | a[1] | a[2] | a[3]) == 0
}

#[inline]
fn ge_4(a: &[u64; 4], b: &[u64; 4]) -> bool {
    for i in (0..4).rev() {
        if a[i] != b[i] {
            return a[i] > b[i];
        }
    }
    true
}

fn add_4(a: &[u64; 4], b: &[u64; 4]) -> ([u64; 4], u64) {
    let mut out = [0u64; 4];
    let mut carry = 0u128;
    for i in 0..4 {
        let s = (a[i] as u128) + (b[i] as u128) + carry;
        out[i] = s as u64;
        carry = s >> 64;
    }
    (out, carry as u64)
}

fn sub_4(a: &[u64; 4], b: &[u64; 4]) -> ([u64; 4], u64) {
    let mut out = [0u64; 4];
    let mut borrow = 0u128;
    for i in 0..4 {
        let lhs = a[i] as u128;
        let rhs = (b[i] as u128) + borrow;
        if lhs >= rhs {
            out[i] = (lhs - rhs) as u64;
            borrow = 0;
        } else {
            out[i] = ((1u128 << 64) + lhs - rhs) as u64;
            borrow = 1;
        }
    }
    (out, borrow as u64)
}

#[inline]
fn mod_add(a: &[u64; 4], b: &[u64; 4], m: &[u64; 4]) -> [u64; 4] {
    let (sum, carry) = add_4(a, b);
    if carry != 0 || ge_4(&sum, m) {
        sub_4(&sum, m).0
    } else {
        sum
    }
}

#[inline]
fn mod_sub(a: &[u64; 4], b: &[u64; 4], m: &[u64; 4]) -> [u64; 4] {
    let (diff, borrow) = sub_4(a, b);
    if borrow != 0 {
        add_4(&diff, m).0
    } else {
        diff
    }
}

/// 4-limb CIOS Montgomery multiplication: `a * b * 2^{-256} mod m`.
fn mont_mul_4(a: &[u64; 4], b: &[u64; 4], m: &[u64; 4], n0_inv: u64) -> [u64; 4] {
    let mut t = [0u64; 6];
    for i in 0..4 {
        let ai = a[i] as u128;
        let mut carry = 0u128;
        for j in 0..4 {
            let p = (t[j] as u128) + ai * (b[j] as u128) + carry;
            t[j] = p as u64;
            carry = p >> 64;
        }
        let s1 = (t[4] as u128) + carry;
        t[4] = s1 as u64;
        t[5] = ((t[5] as u128) + (s1 >> 64)) as u64;

        let u = t[0].wrapping_mul(n0_inv) as u128;
        let p0 = (t[0] as u128) + u * (m[0] as u128);
        let mut carry2 = p0 >> 64;
        for j in 1..4 {
            let p = (t[j] as u128) + u * (m[j] as u128) + carry2;
            t[j - 1] = p as u64;
            carry2 = p >> 64;
        }
        let s2 = (t[4] as u128) + carry2;
        t[3] = s2 as u64;
        t[4] = ((t[5] as u128) + (s2 >> 64)) as u64;
        t[5] = 0;
    }

    let res = [t[0], t[1], t[2], t[3]];
    if t[4] != 0 || ge_4(&res, m) {
        sub_4(&res, m).0
    } else {
        res
    }
}

fn from_be_32(bytes: &[u8; 32]) -> [u64; 4] {
    [
        u64::from_be_bytes([
            bytes[24], bytes[25], bytes[26], bytes[27], bytes[28], bytes[29], bytes[30], bytes[31],
        ]),
        u64::from_be_bytes([
            bytes[16], bytes[17], bytes[18], bytes[19], bytes[20], bytes[21], bytes[22], bytes[23],
        ]),
        u64::from_be_bytes([
            bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
        ]),
        u64::from_be_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]),
    ]
}

fn to_be_32(limbs: &[u64; 4]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0..8].copy_from_slice(&limbs[3].to_be_bytes());
    out[8..16].copy_from_slice(&limbs[2].to_be_bytes());
    out[16..24].copy_from_slice(&limbs[1].to_be_bytes());
    out[24..32].copy_from_slice(&limbs[0].to_be_bytes());
    out
}

fn mont_pow_4(base_m: [u64; 4], exp: &[u64; 4], m: &[u64; 4], n0_inv: u64, r1: [u64; 4]) -> [u64; 4] {
    let mut acc = r1;
    for limb_idx in (0..4).rev() {
        let w = exp[limb_idx];
        for bit in (0..64).rev() {
            acc = mont_mul_4(&acc, &acc, m, n0_inv);
            if ((w >> bit) & 1) != 0 {
                acc = mont_mul_4(&acc, &base_m, m, n0_inv);
            }
        }
    }
    acc
}

// ============================================================================
// Field Element Fp (Montgomery Form)
// ============================================================================

#[derive(Clone, Copy)]
struct Fp([u64; 4]);

impl Fp {
    const ZERO: Self = Self([0; 4]);
    const ONE: Self = Self(P_R1);

    #[inline]
    fn from_raw(limbs: [u64; 4]) -> Self {
        Self(mont_mul_4(&limbs, &P_R2, &P, P_N0_INV))
    }

    #[inline]
    fn to_raw(self) -> [u64; 4] {
        mont_mul_4(&self.0, &[1, 0, 0, 0], &P, P_N0_INV)
    }

    #[inline]
    fn is_zero(self) -> bool {
        is_zero_4(&self.0)
    }

    #[inline]
    fn add(self, rhs: Self) -> Self {
        Self(mod_add(&self.0, &rhs.0, &P))
    }

    #[inline]
    fn sub(self, rhs: Self) -> Self {
        Self(mod_sub(&self.0, &rhs.0, &P))
    }

    #[inline]
    fn mul(self, rhs: Self) -> Self {
        Self(mont_mul_4(&self.0, &rhs.0, &P, P_N0_INV))
    }

    #[inline]
    fn sq(self) -> Self {
        self.mul(self)
    }

    /// Multiplicative inverse in `Fp` via Fermat's Little Theorem: `a^{p - 2} mod p`.
    fn inv(self) -> Self {
        const P_MINUS_2: [u64; 4] = [
            0xFFFF_FFFF_FFFF_FFFD,
            0x0000_0000_FFFF_FFFF,
            0x0000_0000_0000_0000,
            0xFFFF_FFFF_0000_0001,
        ];
        Self(mont_pow_4(self.0, &P_MINUS_2, &P, P_N0_INV, P_R1))
    }
}

// ============================================================================
// Scalar Field Fn (Montgomery Form)
// ============================================================================

#[derive(Clone, Copy)]
struct FnElem([u64; 4]);

impl FnElem {
    #[inline]
    fn from_raw(limbs: [u64; 4]) -> Self {
        let red = if ge_4(&limbs, &N) {
            sub_4(&limbs, &N).0
        } else {
            limbs
        };
        Self(mont_mul_4(&red, &N_R2, &N, N_N0_INV))
    }

    #[inline]
    fn to_raw(self) -> [u64; 4] {
        mont_mul_4(&self.0, &[1, 0, 0, 0], &N, N_N0_INV)
    }

    #[inline]
    fn mul(self, rhs: Self) -> Self {
        Self(mont_mul_4(&self.0, &rhs.0, &N, N_N0_INV))
    }

    /// Multiplicative inverse in `Fn` via `a^{n - 2} mod n`.
    fn inv(self) -> Self {
        const N_MINUS_2: [u64; 4] = [
            0xF3B9_CAC2_FC63_254F,
            0xBCE6_FAAD_A717_9E84,
            0xFFFF_FFFF_FFFF_FFFF,
            0xFFFF_FFFF_0000_0000,
        ];
        Self(mont_pow_4(self.0, &N_MINUS_2, &N, N_N0_INV, N_R1))
    }
}

// ============================================================================
// Complete Projective Point Arithmetic (Renes-Costello-Batina Algorithm 4, a = -3)
// ============================================================================

#[derive(Clone, Copy)]
struct ProjPoint {
    x: Fp,
    y: Fp,
    z: Fp,
}

impl ProjPoint {
    const IDENTITY: Self = Self {
        x: Fp::ZERO,
        y: Fp::ONE,
        z: Fp::ZERO,
    };

    fn from_affine(x: Fp, y: Fp) -> Self {
        Self { x, y, z: Fp::ONE }
    }

    /// Complete projective addition on `y^2 = x^3 - 3x + b` (valid for all points, including P==Q and O).
    fn add(self, q: Self) -> Self {
        let b = Fp(B_MONT);

        let t0 = self.x.mul(q.x);
        let t1 = self.y.mul(q.y);
        let t2 = self.z.mul(q.z);
        let t3 = self.x.add(self.y);
        let t4 = q.x.add(q.y);
        let t3 = t3.mul(t4);
        let t4 = t0.add(t1);
        let t3 = t3.sub(t4);
        let t4 = self.y.add(self.z);
        let x3 = q.y.add(q.z);
        let t4 = t4.mul(x3);
        let x3 = t1.add(t2);
        let t4 = t4.sub(x3);
        let x3 = self.x.add(self.z);
        let y3 = q.x.add(q.z);
        let x3 = x3.mul(y3);
        let y3 = t0.add(t2);
        let y3 = x3.sub(y3);
        let z3 = b.mul(t2);
        let x3 = y3.sub(z3);
        let z3 = x3.add(x3);
        let x3 = x3.add(z3);
        let z3 = t1.sub(x3);
        let x3 = t1.add(x3);
        let y3 = b.mul(y3);
        let t1 = t2.add(t2);
        let t2 = t1.add(t2);
        let y3 = y3.sub(t2);
        let y3 = y3.sub(t0);
        let t1 = y3.add(y3);
        let y3 = t1.add(y3);
        let t1 = t0.add(t0);
        let t0 = t1.add(t0);
        let t0 = t0.sub(t2);
        let t1 = t4.mul(y3);
        let t2 = t0.mul(y3);
        let y3 = x3.mul(z3);
        let y3 = y3.add(t2);
        let x3 = t3.mul(x3);
        let x3 = x3.sub(t1);
        let z3 = t4.mul(z3);
        let t1 = t3.mul(t0);
        let z3 = z3.add(t1);

        Self {
            x: x3,
            y: y3,
            z: z3,
        }
    }

    /// Scalar multiplication `scalar * self` via left-to-right double-and-add.
    fn scalar_mul(self, scalar: &[u64; 4]) -> Self {
        let mut acc = Self::IDENTITY;
        for limb_idx in (0..4).rev() {
            let w = scalar[limb_idx];
            for bit in (0..64).rev() {
                acc = acc.add(acc);
                if ((w >> bit) & 1) != 0 {
                    acc = acc.add(self);
                }
            }
        }
        acc
    }
}

/// Verifies an ECDSA P-256 signature `(r, s)` over a pre-hashed 32-byte SHA-256 `digest32`.
pub fn verify_ecdsa_p256_raw(
    pub_uncompressed: &[u8],
    digest32: &[u8; 32],
    r_be: &[u8; 32],
    s_be: &[u8; 32],
) -> bool {
    if pub_uncompressed.len() != 65 || pub_uncompressed[0] != 0x04 {
        return false;
    }
    let mut qx_bytes = [0u8; 32];
    let mut qy_bytes = [0u8; 32];
    qx_bytes.copy_from_slice(&pub_uncompressed[1..33]);
    qy_bytes.copy_from_slice(&pub_uncompressed[33..65]);

    let qx_raw = from_be_32(&qx_bytes);
    let qy_raw = from_be_32(&qy_bytes);
    if ge_4(&qx_raw, &P) || ge_4(&qy_raw, &P) {
        return false;
    }

    // Verify public key Q lies on secp256r1: y^2 == x^3 - 3x + b (mod p)
    let qx = Fp::from_raw(qx_raw);
    let qy = Fp::from_raw(qy_raw);
    let lhs = qy.sq();
    let x3 = qx.sq().mul(qx);
    let x_plus_x = qx.add(qx);
    let three_x = x_plus_x.add(qx);
    let rhs = x3.sub(three_x).add(Fp(B_MONT));
    if lhs.0 != rhs.0 {
        return false;
    }

    let r_raw = from_be_32(r_be);
    let s_raw = from_be_32(s_be);
    if is_zero_4(&r_raw) || ge_4(&r_raw, &N) || is_zero_4(&s_raw) || ge_4(&s_raw, &N) {
        return false;
    }

    let z_raw = from_be_32(digest32);
    let s_inv = FnElem::from_raw(s_raw).inv();
    let u1 = FnElem::from_raw(z_raw).mul(s_inv).to_raw();
    let u2 = FnElem::from_raw(r_raw).mul(s_inv).to_raw();

    let g = ProjPoint::from_affine(Fp::from_raw(GX), Fp::from_raw(GY));
    let q = ProjPoint::from_affine(qx, qy);

    let r_pt = g.scalar_mul(&u1).add(q.scalar_mul(&u2));
    if r_pt.z.is_zero() {
        return false;
    }

    let rx_raw = r_pt.x.mul(r_pt.z.inv()).to_raw();
    let rx_mod_n = if ge_4(&rx_raw, &N) {
        sub_4(&rx_raw, &N).0
    } else {
        rx_raw
    };
    let rx_bytes = to_be_32(&rx_mod_n);
    ct_eq(&rx_bytes, r_be)
}

/// Parses an ASN.1 DER `Ecdsa-Sig-Value ::= SEQUENCE { r INTEGER, s INTEGER }` into two 32-byte BE arrays.
fn parse_der_ecdsa_sig(der: &[u8]) -> Option<([u8; 32], [u8; 32])> {
    if der.len() < 8 || der[0] != 0x30 {
        return None;
    }
    let (seq_len, mut off) = if (der[1] & 0x80) == 0 {
        (der[1] as usize, 2usize)
    } else if der[1] == 0x81 && der.len() >= 3 {
        (der[2] as usize, 3usize)
    } else {
        return None;
    };
    if off + seq_len != der.len() {
        return None;
    }

    let read_int32 = |data: &[u8], pos: &mut usize| -> Option<[u8; 32]> {
        if *pos + 2 > data.len() || data[*pos] != 0x02 {
            return None;
        }
        let len = data[*pos + 1] as usize;
        *pos += 2;
        if len == 0 || *pos + len > data.len() {
            return None;
        }
        let mut slice = &data[*pos..*pos + len];
        *pos += len;
        if (slice[0] & 0x80) != 0 {
            return None; // Negative integer forbidden
        }
        if slice.len() > 1 && slice[0] == 0x00 {
            slice = &slice[1..];
        }
        if slice.is_empty() || slice.len() > 32 {
            return None;
        }
        let mut out = [0u8; 32];
        out[32 - slice.len()..].copy_from_slice(slice);
        Some(out)
    };

    let r = read_int32(der, &mut off)?;
    let s = read_int32(der, &mut off)?;
    if off != der.len() {
        return None;
    }
    Some((r, s))
}

/// Verifies a DER-encoded ECDSA P-256 + SHA-256 signature over raw `msg`.
pub fn verify_ecdsa_p256_der(pub_bytes: &[u8], msg: &[u8], der_sig: &[u8]) -> bool {
    let Some((r, s)) = parse_der_ecdsa_sig(der_sig) else {
        return false;
    };
    let digest = sha256(msg);
    verify_ecdsa_p256_raw(pub_bytes, &digest, &r, &s)
}

/// Runs RFC 6979 Appendix A.2.5 (`ECDSA P-256, SHA-256, "sample"`) positive & negative self-tests.
pub fn self_test() -> bool {
    const PUB: [u8; 65] = [
        0x04,
        0x60, 0xfe, 0xd4, 0xba, 0x25, 0x5a, 0x9d, 0x31, 0xc9, 0x61, 0xeb, 0x74, 0xc6, 0x35, 0x6d, 0x68,
        0xc0, 0x49, 0xb8, 0x92, 0x3b, 0x61, 0xfa, 0x6c, 0xe6, 0x69, 0x62, 0x2e, 0x60, 0xf2, 0x9f, 0xb6,
        0x79, 0x03, 0xfe, 0x10, 0x08, 0xb8, 0xbc, 0x99, 0xa4, 0x1a, 0xe9, 0xe9, 0x56, 0x28, 0xbc, 0x64,
        0xf2, 0xf1, 0xb2, 0x0c, 0x2d, 0x7e, 0x9f, 0x51, 0x77, 0xa3, 0xc2, 0x94, 0xd4, 0x46, 0x22, 0x99,
    ];
    // DER encoding of RFC 6979 A.2.5 (r, s) for "sample" (both r and s have MSB=1 -> 0x00 prefix)
    const DER_SIG: [u8; 72] = [
        0x30, 0x46,
        0x02, 0x21, 0x00,
        0xef, 0xd4, 0x8b, 0x2a, 0xac, 0xb6, 0xa8, 0xfd, 0x11, 0x40, 0xdd, 0x9c, 0xd4, 0x5e, 0x81, 0xd6,
        0x9d, 0x2c, 0x87, 0x7b, 0x56, 0xaa, 0xf9, 0x91, 0xc3, 0x4d, 0x0e, 0xa8, 0x4e, 0xaf, 0x37, 0x16,
        0x02, 0x21, 0x00,
        0xf7, 0xcb, 0x1c, 0x94, 0x2d, 0x65, 0x7c, 0x41, 0xd4, 0x36, 0xc7, 0xa1, 0xb6, 0xe2, 0x9f, 0x65,
        0xf3, 0xe9, 0x00, 0xdb, 0xb9, 0xaf, 0xf4, 0x06, 0x4d, 0xc4, 0xab, 0x2f, 0x84, 0x3a, 0xcd, 0xa8,
    ];

    if !verify_ecdsa_p256_der(&PUB, b"sample", &DER_SIG) {
        return false;
    }
    let mut bad = DER_SIG;
    bad[10] ^= 0x01;
    if verify_ecdsa_p256_der(&PUB, b"sample", &bad) {
        return false;
    }
    true
}
