//! # Kernel Fast-Key-Erasure CSPRNG (`kernel/src/crypto/rng.rs`)
//!
//! ChaCha20-based cryptographically secure PRNG seeded from hardware `RDRAND`
//! (when advertised by CPUID), `RDTSC`, HPET 64-bit counter, CMOS RTC, PIT ticks,
//! and NIC MAC entropy.

use crate::crypto::chacha20::chacha20_block;
use crate::crypto::sha256::Sha256;
use crate::drivers::{apic, cpu, rtc, timer};
use crate::sync::IrqSpinLock;

struct CsprngState {
    key: [u8; 32],
    counter: u64,
    seeded: bool,
}

impl CsprngState {
    const fn new() -> Self {
        Self {
            key: [0u8; 32],
            counter: 0,
            seeded: false,
        }
    }
}

static CSPRNG: IrqSpinLock<CsprngState> = IrqSpinLock::new(CsprngState::new());

#[inline]
fn read_rdtsc() -> u64 {
    let lo: u32;
    let hi: u32;
    unsafe {
        core::arch::asm!(
            "rdtsc",
            out("eax") lo,
            out("edx") hi,
            options(nomem, nostack, preserves_flags)
        );
    }
    ((hi as u64) << 32) | (lo as u64)
}

#[inline]
fn try_rdrand() -> Option<u64> {
    if !cpu::info().has_rdrand {
        return None;
    }
    for _ in 0..8 {
        let val: u64;
        let ok: u8;
        unsafe {
            core::arch::asm!(
                "rdrand {v}",
                "setc {ok}",
                v = out(reg) val,
                ok = out(reg_byte) ok,
                options(nomem, nostack)
            );
        }
        if ok != 0 {
            return Some(val);
        }
    }
    None
}

fn harvest_entropy(h: &mut Sha256) {
    h.update(&read_rdtsc().to_le_bytes());
    h.update(&apic::hpet_ns().to_le_bytes());
    h.update(&timer::ticks().to_le_bytes());
    h.update(&rtc::now_utc_epoch_secs().to_le_bytes());
    for _ in 0..4 {
        if let Some(r) = try_rdrand() {
            h.update(&r.to_le_bytes());
        } else {
            h.update(&read_rdtsc().to_le_bytes());
        }
    }
}

/// Mixes additional runtime entropy (e.g. NIC MAC or packet timing) into the kernel CSPRNG.
pub fn mix_entropy(extra: &[u8]) {
    let mut st = CSPRNG.lock();
    let mut h = Sha256::new();
    h.update(&st.key);
    h.update(extra);
    harvest_entropy(&mut h);
    st.key = h.finalize();
    st.seeded = true;
}

/// Fills `out` with cryptographically strong random bytes using fast-key-erasure ChaCha20.
pub fn fill_bytes(out: &mut [u8]) {
    let mut st = CSPRNG.lock();
    if !st.seeded {
        let mut h = Sha256::new();
        h.update(b"ArtanOS-CSPRNG-v1");
        harvest_entropy(&mut h);
        st.key = h.finalize();
        st.seeded = true;
    }

    let mut pos = 0usize;
    let mut block_ctr = 1u32;
    let mut nonce = [0u8; 12];
    nonce[0..8].copy_from_slice(&st.counter.to_le_bytes());
    let tsc_mix = read_rdtsc() as u32;
    nonce[8..12].copy_from_slice(&tsc_mix.to_le_bytes());

    // First block becomes the new rekeyed state (fast-key-erasure).
    let rekey_blk = chacha20_block(&st.key, 0, &nonce);
    let mut new_key = [0u8; 32];
    new_key.copy_from_slice(&rekey_blk[..32]);

    while pos < out.len() {
        let blk = chacha20_block(&st.key, block_ctr, &nonce);
        let take = (out.len() - pos).min(64);
        out[pos..pos + take].copy_from_slice(&blk[..take]);
        pos += take;
        block_ctr = block_ctr.wrapping_add(1);
    }

    st.key = new_key;
    st.counter = st.counter.wrapping_add(1);
}

/// Returns a cryptographically strong 64-bit random integer from the kernel ChaCha20 CSPRNG.
pub fn next_u64() -> u64 {
    let mut b = [0u8; 8];
    fill_bytes(&mut b);
    u64::from_le_bytes(b)
}
