//! # SMAP-Scoped User Memory Access Helpers (`kernel/src/arch/syscall/user_mem.rs`)
//!
//! Validates every Ring 3 virtual address range against the active user `PML4`
//! (`vmm::is_user_range_accessible`) and opens hardware SMAP (`stac`) strictly
//! for the exact duration of the raw byte/struct copy (`clac` immediately on drop).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::size_of;

use crate::arch::UserAccessGuard;
use crate::memory::vmm;

/// Copies up to `max_len` bytes from Ring 3 `[user_ptr, user_ptr + clamped_len)` into a kernel `Vec<u8>`.
pub(super) fn copy_from_user_bytes(user_ptr: u64, len: usize, max_len: usize) -> Option<Vec<u8>> {
    let clamped = len.min(max_len);
    if clamped == 0 {
        return Some(Vec::new());
    }
    if !vmm::is_user_range_accessible(user_ptr, clamped, false) {
        return None;
    }
    let mut out = vec![0u8; clamped];
    {
        let _uac = UserAccessGuard::new();
        unsafe {
            core::ptr::copy_nonoverlapping(user_ptr as *const u8, out.as_mut_ptr(), clamped);
        }
    }
    Some(out)
}

/// Copies a UTF-8 string (up to `max_len` bytes) from Ring 3 memory into an owned kernel `String`.
pub(super) fn copy_from_user_string(user_ptr: u64, len: usize, max_len: usize) -> Option<String> {
    let bytes = copy_from_user_bytes(user_ptr, len, max_len)?;
    String::from_utf8(bytes).ok()
}

/// Copies up to `cap` bytes from kernel slice `data` into Ring 3 `[user_ptr, user_ptr + copy_len)`.
/// Returns `Some(copy_len)` on success or `None` if `[user_ptr, user_ptr + cap)` is inaccessible.
pub(super) fn copy_to_user_bytes(user_ptr: u64, cap: usize, data: &[u8]) -> Option<usize> {
    if !vmm::is_user_range_accessible(user_ptr, cap, true) {
        return None;
    }
    let copy_len = data.len().min(cap);
    if copy_len > 0 {
        let _uac = UserAccessGuard::new();
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), user_ptr as *mut u8, copy_len);
        }
    }
    Some(copy_len)
}

/// Reads an unaligned POD struct `T` from Ring 3 memory with SMAP tightly scoped to the read.
pub(super) fn read_user_struct<T: Copy>(user_ptr: u64) -> Option<T> {
    let need = size_of::<T>();
    if !vmm::is_user_range_accessible(user_ptr, need, false) {
        return None;
    }
    let _uac = UserAccessGuard::new();
    Some(unsafe { core::ptr::read_unaligned(user_ptr as *const T) })
}

/// Writes an unaligned POD struct `T` into Ring 3 memory with SMAP tightly scoped to the write.
pub(super) fn write_user_struct<T: Copy>(user_ptr: u64, val: &T) -> bool {
    let need = size_of::<T>();
    if !vmm::is_user_range_accessible(user_ptr, need, true) {
        return false;
    }
    let _uac = UserAccessGuard::new();
    unsafe {
        core::ptr::write_unaligned(user_ptr as *mut T, *val);
    }
    true
}
