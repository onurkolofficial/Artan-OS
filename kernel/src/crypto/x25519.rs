//! # Field `GF(2^255 - 19)` Arithmetic & RFC 7748 X25519 ECDHE (`kernel/src/crypto/x25519.rs`)
//!
//! Pure `#![no_std]` constant-time 5x51-bit limb arithmetic modulo `p = 2^255 - 19`
//! shared by both X25519 (TLS 1.3 key exchange) and Ed25519 (package signatures).

use crate::crypto::sha256::ct_eq;

const MASK51: u64 = (1u64 << 51) - 1;

/// Element of `GF(2^255 - 19)` represented as 5 radix-`2^51` limbs.
#[derive(Clone, Copy, Debug)]
pub struct Fe(pub [u64; 5]);

impl Fe {
    pub const ZERO: Self = Self([0, 0, 0, 0, 0]);
    pub const ONE: Self = Self([1, 0, 0, 0, 0]);

    #[inline]
    pub fn from_bytes(b: &[u8; 32]) -> Self {
        let load64 = |off: usize| -> u64 {
            u64::from_le_bytes([
                b[off],
                b[off + 1],
                b[off + 2],
                b[off + 3],
                b[off + 4],
                b[off + 5],
                b[off + 6],
                b[off + 7],
            ])
        };
        let l0 = load64(0) & MASK51;
        let l1 = (load64(6) >> 3) & MASK51;
        let l2 = (load64(12) >> 6) & MASK51;
        let l3 = (load64(19) >> 1) & MASK51;
        let l4 = (load64(24) >> 12) & MASK51; // automatically clears bit 255
        Self([l0, l1, l2, l3, l4])
    }

    /// Full canonical reduction modulo `2^255 - 19` into 32 little-endian bytes.
    pub fn to_bytes(self) -> [u8; 32] {
        let mut h = self.0;

        // Reduce carries twice
        for _ in 0..2 {
            let mut c = h[0] >> 51;
            h[0] &= MASK51;
            h[1] += c;
            c = h[1] >> 51;
            h[1] &= MASK51;
            h[2] += c;
            c = h[2] >> 51;
            h[2] &= MASK51;
            h[3] += c;
            c = h[3] >> 51;
            h[3] &= MASK51;
            h[4] += c;
            c = h[4] >> 51;
            h[4] &= MASK51;
            h[0] += c * 19;
        }

        // Subtract p if h >= p by computing q = (h + 19) >> 255
        let mut q = (h[0] + 19) >> 51;
        q = (h[1] + q) >> 51;
        q = (h[2] + q) >> 51;
        q = (h[3] + q) >> 51;
        q = (h[4] + q) >> 51;

        h[0] += 19 * q;
        let mut c = h[0] >> 51;
        h[0] &= MASK51;
        h[1] += c;
        c = h[1] >> 51;
        h[1] &= MASK51;
        h[2] += c;
        c = h[2] >> 51;
        h[2] &= MASK51;
        h[3] += c;
        c = h[3] >> 51;
        h[3] &= MASK51;
        h[4] += c;
        h[4] &= MASK51;

        let mut out = [0u8; 32];
        let w0 = h[0] | (h[1] << 51);
        let w1 = (h[1] >> 13) | (h[2] << 38);
        let w2 = (h[2] >> 26) | (h[3] << 25);
        let w3 = (h[3] >> 39) | (h[4] << 12);
        out[0..8].copy_from_slice(&w0.to_le_bytes());
        out[8..16].copy_from_slice(&w1.to_le_bytes());
        out[16..24].copy_from_slice(&w2.to_le_bytes());
        out[24..32].copy_from_slice(&w3.to_le_bytes());
        out
    }

    #[inline]
    pub fn add(self, rhs: Self) -> Self {
        Self([
            self.0[0] + rhs.0[0],
            self.0[1] + rhs.0[1],
            self.0[2] + rhs.0[2],
            self.0[3] + rhs.0[3],
            self.0[4] + rhs.0[4],
        ])
    }

    #[inline]
    pub fn sub(self, rhs: Self) -> Self {
        // Add 4*p in radix-2^51 limbs (`4*(2^51 - 19)` and `4*(2^51 - 1)`) so subtraction never underflows.
        let r = Self([
            (self.0[0] + 0x001F_FFFF_FFFF_FFB4) - rhs.0[0],
            (self.0[1] + 0x001F_FFFF_FFFF_FFFC) - rhs.0[1],
            (self.0[2] + 0x001F_FFFF_FFFF_FFFC) - rhs.0[2],
            (self.0[3] + 0x001F_FFFF_FFFF_FFFC) - rhs.0[3],
            (self.0[4] + 0x001F_FFFF_FFFF_FFFC) - rhs.0[4],
        ]);
        r.reduce_weak()
    }

    #[inline]
    pub fn neg(self) -> Self {
        Self::ZERO.sub(self)
    }

    #[inline]
    pub fn reduce_weak(self) -> Self {
        let mut h = self.0;
        let c0 = h[0] >> 51;
        h[0] &= MASK51;
        h[1] += c0;
        let c1 = h[1] >> 51;
        h[1] &= MASK51;
        h[2] += c1;
        let c2 = h[2] >> 51;
        h[2] &= MASK51;
        h[3] += c2;
        let c3 = h[3] >> 51;
        h[3] &= MASK51;
        h[4] += c3;
        let c4 = h[4] >> 51;
        h[4] &= MASK51;
        h[0] += c4 * 19;
        Self(h)
    }

    pub fn mul(self, rhs: Self) -> Self {
        let a = self.0;
        let b = rhs.0;
        let a0 = a[0] as u128;
        let a1 = a[1] as u128;
        let a2 = a[2] as u128;
        let a3 = a[3] as u128;
        let a4 = a[4] as u128;

        let b0 = b[0] as u128;
        let b1 = b[1] as u128;
        let b2 = b[2] as u128;
        let b3 = b[3] as u128;
        let b4 = b[4] as u128;

        let b1_19 = b1 * 19;
        let b2_19 = b2 * 19;
        let b3_19 = b3 * 19;
        let b4_19 = b4 * 19;

        let t0 = a0 * b0 + a1 * b4_19 + a2 * b3_19 + a3 * b2_19 + a4 * b1_19;
        let mut t1 = a0 * b1 + a1 * b0 + a2 * b4_19 + a3 * b3_19 + a4 * b2_19;
        let mut t2 = a0 * b2 + a1 * b1 + a2 * b0 + a3 * b4_19 + a4 * b3_19;
        let mut t3 = a0 * b3 + a1 * b2 + a2 * b1 + a3 * b0 + a4 * b4_19;
        let mut t4 = a0 * b4 + a1 * b3 + a2 * b2 + a3 * b1 + a4 * b0;

        let m = MASK51 as u128;
        t1 += t0 >> 51;
        let mut r0 = (t0 & m) as u64;
        t2 += t1 >> 51;
        let mut r1 = (t1 & m) as u64;
        t3 += t2 >> 51;
        let r2 = (t2 & m) as u64;
        t4 += t3 >> 51;
        let r3 = (t3 & m) as u64;
        let carry = (t4 >> 51) as u64;
        let r4 = (t4 & m) as u64;

        r0 += carry * 19;
        r1 += r0 >> 51;
        r0 &= MASK51;
        Self([r0, r1, r2, r3, r4])
    }

    #[inline]
    pub fn sq(self) -> Self {
        self.mul(self)
    }

    #[inline]
    pub fn mul_small(self, k: u64) -> Self {
        let ku = k as u128;
        let m = MASK51 as u128;
        let mut t0 = (self.0[0] as u128) * ku;
        let mut t1 = (self.0[1] as u128) * ku + (t0 >> 51);
        t0 &= m;
        let mut t2 = (self.0[2] as u128) * ku + (t1 >> 51);
        t1 &= m;
        let mut t3 = (self.0[3] as u128) * ku + (t2 >> 51);
        t2 &= m;
        let mut t4 = (self.0[4] as u128) * ku + (t3 >> 51);
        t3 &= m;
        let carry = (t4 >> 51) as u64;
        t4 &= m;
        let mut r0 = (t0 as u64) + carry * 19;
        let r1 = (t1 as u64) + (r0 >> 51);
        r0 &= MASK51;
        Self([r0, r1, t2 as u64, t3 as u64, t4 as u64])
    }

    fn sq_n(mut self, n: usize) -> Self {
        for _ in 0..n {
            self = self.sq();
        }
        self
    }

    /// Computes `self^(2^252 - 3)` (used for Ed25519 square root).
    pub fn pow22523(self) -> Self {
        let t0 = self.sq();
        let t1 = t0.sq_n(2);
        let t2 = self.mul(t1);
        let t3 = t0.mul(t2);
        let t4 = t3.sq();
        let t5 = t2.mul(t4);
        let t6 = t5.sq_n(5);
        let t7 = t6.mul(t5);
        let t8 = t7.sq_n(10);
        let t9 = t8.mul(t7);
        let t10 = t9.sq_n(20);
        let t11 = t10.mul(t9);
        let t12 = t11.sq_n(10);
        let t13 = t12.mul(t7);
        let t14 = t13.sq_n(50);
        let t15 = t14.mul(t13);
        let t16 = t15.sq_n(100);
        let t17 = t16.mul(t15);
        let t18 = t17.sq_n(50);
        let t19 = t18.mul(t13);
        let t20 = t19.sq_n(2);
        t20.mul(self)
    }

    /// Computes multiplicative inverse `self^(p - 2) mod p` via Fermat's Little Theorem.
    pub fn invert(self) -> Self {
        let t0 = self.sq();
        let t1 = t0.sq_n(2);
        let t2 = self.mul(t1);
        let t3 = t0.mul(t2);
        let t4 = t3.sq();
        let t5 = t2.mul(t4);
        let t6 = t5.sq_n(5);
        let t7 = t6.mul(t5);
        let t8 = t7.sq_n(10);
        let t9 = t8.mul(t7);
        let t10 = t9.sq_n(20);
        let t11 = t10.mul(t9);
        let t12 = t11.sq_n(10);
        let t13 = t12.mul(t7);
        let t14 = t13.sq_n(50);
        let t15 = t14.mul(t13);
        let t16 = t15.sq_n(100);
        let t17 = t16.mul(t15);
        let t18 = t17.sq_n(50);
        let t19 = t18.mul(t13);
        let t20 = t19.sq_n(5);
        t20.mul(t3)
    }

    #[inline]
    pub fn cswap(swap: u64, a: &mut Self, b: &mut Self) {
        let mask = 0u64.wrapping_sub(swap & 1);
        for i in 0..5 {
            let x = mask & (a.0[i] ^ b.0[i]);
            a.0[i] ^= x;
            b.0[i] ^= x;
        }
    }

    #[inline]
    pub fn is_zero(self) -> bool {
        ct_eq(&self.to_bytes(), &[0u8; 32])
    }

    #[inline]
    pub fn is_negative(self) -> bool {
        (self.to_bytes()[0] & 1) != 0
    }
}

/// Computes RFC 7748 X25519 scalar multiplication `X25519(k, u)`.
pub fn x25519(k_in: &[u8; 32], u_in: &[u8; 32]) -> [u8; 32] {
    let mut k = *k_in;
    k[0] &= 248;
    k[31] &= 127;
    k[31] |= 64;

    let x_1 = Fe::from_bytes(u_in);
    let mut x_2 = Fe::ONE;
    let mut z_2 = Fe::ZERO;
    let mut x_3 = x_1;
    let mut z_3 = Fe::ONE;
    let mut swap: u64 = 0;

    for t in (0..255).rev() {
        let k_t = ((k[t >> 3] >> (t & 7)) & 1) as u64;
        swap ^= k_t;
        Fe::cswap(swap, &mut x_2, &mut x_3);
        Fe::cswap(swap, &mut z_2, &mut z_3);
        swap = k_t;

        let a = x_2.add(z_2).reduce_weak();
        let aa = a.sq();
        let b = x_2.sub(z_2);
        let bb = b.sq();
        let e = aa.sub(bb);
        let c = x_3.add(z_3).reduce_weak();
        let d = x_3.sub(z_3);
        let da = d.mul(a);
        let cb = c.mul(b);
        x_3 = da.add(cb).reduce_weak().sq();
        z_3 = x_1.mul(da.sub(cb).sq());
        x_2 = aa.mul(bb);
        z_2 = e.mul(aa.add(e.mul_small(121_665)).reduce_weak());
    }

    Fe::cswap(swap, &mut x_2, &mut x_3);
    Fe::cswap(swap, &mut z_2, &mut z_3);

    x_2.mul(z_2.invert()).to_bytes()
}

/// Derives the 32-byte X25519 public key from a 32-byte secret scalar.
pub fn x25519_public(secret: &[u8; 32]) -> [u8; 32] {
    let mut base = [0u8; 32];
    base[0] = 9;
    x25519(secret, &base)
}

/// Runs the official RFC 7748 §6.1 Alice/Bob X25519 Diffie-Hellman test vector.
pub fn self_test() -> bool {
    let alice_priv: [u8; 32] = [
        0x77, 0x07, 0x6d, 0x0a, 0x73, 0x18, 0xa5, 0x7d, 0x3c, 0x16, 0xc1, 0x72, 0x51, 0xb2, 0x66,
        0x45, 0xdf, 0x4c, 0x2f, 0x87, 0xeb, 0xc0, 0x99, 0x2a, 0xb1, 0x77, 0xfb, 0xa5, 0x1d, 0xb9,
        0x2c, 0x2a,
    ];
    let bob_priv: [u8; 32] = [
        0x5d, 0xab, 0x08, 0x7e, 0x62, 0x4a, 0x8a, 0x4b, 0x79, 0xe1, 0x7f, 0x8b, 0x83, 0x80, 0x0e,
        0xe6, 0x6f, 0x3b, 0xb1, 0x29, 0x26, 0x18, 0xb6, 0xfd, 0x1c, 0x2f, 0x8b, 0x27, 0xff, 0x88,
        0xe0, 0xeb,
    ];
    let alice_pub = x25519_public(&alice_priv);
    let bob_pub = x25519_public(&bob_priv);
    let shared_a = x25519(&alice_priv, &bob_pub);
    let shared_b = x25519(&bob_priv, &alice_pub);

    let expected: [u8; 32] = [
        0x4a, 0x5d, 0x9d, 0x5b, 0xa4, 0xce, 0x2d, 0xe1, 0x72, 0x8e, 0x3b, 0xf4, 0x80, 0x35, 0x0f,
        0x25, 0xe0, 0x7e, 0x21, 0xc9, 0x47, 0xd1, 0x9e, 0x33, 0x76, 0xf0, 0x9b, 0x3c, 0x1e, 0x16,
        0x17, 0x42,
    ];
    ct_eq(&shared_a, &expected) && ct_eq(&shared_b, &expected)
}
