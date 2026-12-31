//! # Interrupt-Safe Synchronization Primitives (`kernel/src/sync.rs`)
//!
//! Provides `IrqSpinLock<T>`, a mutual-exclusion spinlock that masks maskable
//! CPU interrupts (`cli`) before acquiring the lock and restores the caller's
//! original `RFLAGS.IF` state when the guard is dropped.
//!
//! This prevents deadlocks if an interrupt handler ever attempts to inspect or
//! allocate kernel state while the interrupted context already holds the lock,
//! and remains safe to use during early boot before `sti` is executed.

use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};

/// Reads the current `RFLAGS` register and disables maskable interrupts (`cli`).
#[inline]
fn save_rflags_and_cli() -> u64 {
    let rflags: u64;
    unsafe {
        core::arch::asm!(
            "pushfq",
            "pop {}",
            "cli",
            out(reg) rflags,
            options(nomem, preserves_flags)
        );
    }
    rflags
}

/// Re-enables maskable interrupts (`sti`) if and only if `RFLAGS.IF` (bit 9) was previously set.
#[inline]
fn restore_rflags(rflags: u64) {
    if (rflags & (1 << 9)) != 0 {
        unsafe {
            core::arch::asm!("sti", options(nomem, nostack, preserves_flags));
        }
    }
}

/// Spinlock that disables local CPU interrupts for the lifetime of its lock guard.
pub struct IrqSpinLock<T> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}

// Safety: `IrqSpinLock` serializes access across cores via `AtomicBool` and
// prevents local interrupt re-entrancy via `cli`.
unsafe impl<T: Send> Sync for IrqSpinLock<T> {}
unsafe impl<T: Send> Send for IrqSpinLock<T> {}

impl<T> IrqSpinLock<T> {
    /// Creates a new unlocked `IrqSpinLock` wrapping `value`.
    pub const fn new(value: T) -> Self {
        Self {
            locked: AtomicBool::new(false),
            data: UnsafeCell::new(value),
        }
    }

    /// Disables local interrupts, spins until the lock is acquired, and returns an RAII guard.
    #[inline]
    pub fn lock(&self) -> IrqSpinLockGuard<'_, T> {
        let saved_rflags = save_rflags_and_cli();
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            while self.locked.load(Ordering::Relaxed) {
                core::hint::spin_loop();
            }
        }
        IrqSpinLockGuard {
            lock: self,
            saved_rflags,
        }
    }

    /// Attempts to acquire the lock without spinning; returns `None` if already locked.
    #[inline]
    pub fn try_lock(&self) -> Option<IrqSpinLockGuard<'_, T>> {
        let saved_rflags = save_rflags_and_cli();
        if self
            .locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            Some(IrqSpinLockGuard {
                lock: self,
                saved_rflags,
            })
        } else {
            restore_rflags(saved_rflags);
            None
        }
    }
}

/// RAII guard releasing [`IrqSpinLock`] and restoring `RFLAGS.IF` on drop.
pub struct IrqSpinLockGuard<'a, T> {
    lock: &'a IrqSpinLock<T>,
    saved_rflags: u64,
}

impl<T> Deref for IrqSpinLockGuard<'_, T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &Self::Target {
        unsafe { &*self.lock.data.get() }
    }
}

impl<T> DerefMut for IrqSpinLockGuard<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        unsafe { &mut *self.lock.data.get() }
    }
}

impl<T> Drop for IrqSpinLockGuard<'_, T> {
    #[inline]
    fn drop(&mut self) {
        self.lock.locked.store(false, Ordering::Release);
        restore_rflags(self.saved_rflags);
    }
}
