//! # Ring 3 Coalescing Dynamic Heap Allocator (`sdk/libartan/src/alloc_heap.rs`)
//!
//! Provides a `#![no_std]` [`GlobalAlloc`] implementation for Artan OS Ring 3
//! applications backed by `SYS_BRK`. Supports arbitrary `Vec`, `String`, and
//! `Box` allocations with immediate free-block coalescing and dynamic page growth.

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::brk;

/// Minimum growth chunk requested from `SYS_BRK` (`64 KiB` = 16 pages).
const GROW_CHUNK_BYTES: usize = 64 * 1024;

/// Header placed immediately before every heap block (both allocated and free).
#[repr(C)]
struct BlockHeader {
    size: usize, // Total block size in bytes including this header.
    free: bool,
    next: *mut BlockHeader,
}

const HEADER_SIZE: usize = core::mem::size_of::<BlockHeader>();

#[inline]
const fn align_up(val: usize, align: usize) -> usize {
    (val + align - 1) & !(align - 1)
}

struct HeapInner {
    head: *mut BlockHeader,
    tail: *mut BlockHeader,
    heap_end: usize,
}

impl HeapInner {
    const fn new() -> Self {
        Self {
            head: ptr::null_mut(),
            tail: ptr::null_mut(),
            heap_end: 0,
        }
    }

    unsafe fn grow(&mut self, min_bytes: usize) -> bool {
        let cur = if self.heap_end == 0 {
            let Some(b) = brk(0) else { return false };
            self.heap_end = b as usize;
            b as usize
        } else {
            self.heap_end
        };

        let request_size = align_up(min_bytes.max(GROW_CHUNK_BYTES), 4096);
        let target = cur.saturating_add(request_size);
        let Some(new_brk) = brk(target as u64) else {
            return false;
        };
        if (new_brk as usize) < target {
            return false;
        }
        self.heap_end = new_brk as usize;

        // If the tail block is already free and contiguous, expand it in place!
        if !self.tail.is_null() && (*self.tail).free {
            let tail_end = (self.tail as usize) + (*self.tail).size;
            if tail_end == cur {
                (*self.tail).size += request_size;
                return true;
            }
        }

        let block = cur as *mut BlockHeader;
        (*block).size = request_size;
        (*block).free = true;
        (*block).next = ptr::null_mut();

        if self.head.is_null() {
            self.head = block;
            self.tail = block;
        } else {
            (*self.tail).next = block;
            self.tail = block;
        }
        true
    }

    unsafe fn alloc_inner(&mut self, layout: Layout) -> *mut u8 {
        let align = layout.align().max(16);
        let req_size = align_up(layout.size().max(16), 16);

        for attempt in 0..2 {
            let mut curr = self.head;
            while !curr.is_null() {
                if (*curr).free {
                    let block_start = curr as usize;
                    let block_end = block_start + (*curr).size;
                    let payload_start = align_up(block_start + HEADER_SIZE, align);
                    let payload_end = payload_start.saturating_add(req_size);

                    if payload_end <= block_end {
                        // Store padding offset immediately before payload if alignment shifted it.
                        // When align <= 16, HEADER_SIZE (24 -> wait: 8+1+7+8=24) -> let's handle exact offset cleanly!
                        let total_used = align_up(payload_end - block_start, 16);
                        let remaining = (*curr).size.saturating_sub(total_used);

                        if remaining >= HEADER_SIZE + 32 {
                            let split = (block_start + total_used) as *mut BlockHeader;
                            (*split).size = remaining;
                            (*split).free = true;
                            (*split).next = (*curr).next;
                            (*curr).size = total_used;
                            (*curr).next = split;
                            if self.tail == curr {
                                self.tail = split;
                            }
                        }

                        (*curr).free = false;
                        // Write back-pointer to BlockHeader just before payload if shifted.
                        let back_slot = (payload_start - core::mem::size_of::<usize>()) as *mut usize;
                        if payload_start > block_start + HEADER_SIZE {
                            *back_slot = block_start;
                        }
                        return payload_start as *mut u8;
                    }
                }
                curr = (*curr).next;
            }

            if attempt == 0 {
                let need = req_size + align + HEADER_SIZE + 64;
                if !self.grow(need) {
                    return ptr::null_mut();
                }
            }
        }
        ptr::null_mut()
    }

    unsafe fn dealloc_inner(&mut self, ptr: *mut u8, _layout: Layout) {
        if ptr.is_null() {
            return;
        }
        let target = ptr as usize;

        // Locate owning block by walking the singly-linked list (safe for all alignments).
        let mut prev: *mut BlockHeader = ptr::null_mut();
        let mut curr = self.head;
        while !curr.is_null() {
            let start = curr as usize;
            let end = start + (*curr).size;
            if target >= start + HEADER_SIZE && target < end {
                (*curr).free = true;
                // Coalesce forward with next block if free & adjacent.
                let next = (*curr).next;
                if !next.is_null() && (*next).free && (curr as usize) + (*curr).size == next as usize
                {
                    (*curr).size += (*next).size;
                    (*curr).next = (*next).next;
                    if self.tail == next {
                        self.tail = curr;
                    }
                }
                // Coalesce backward with previous block if free & adjacent.
                if !prev.is_null() && (*prev).free && (prev as usize) + (*prev).size == curr as usize
                {
                    (*prev).size += (*curr).size;
                    (*prev).next = (*curr).next;
                    if self.tail == curr {
                        self.tail = prev;
                    }
                }
                return;
            }
            prev = curr;
            curr = (*curr).next;
        }
    }
}

/// Global Ring 3 heap allocator backed by Artan OS `SYS_BRK`.
pub struct UserAllocator {
    lock: AtomicBool,
    inner: UnsafeCell<HeapInner>,
}

unsafe impl Sync for UserAllocator {}

impl UserAllocator {
    pub const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            inner: UnsafeCell::new(HeapInner::new()),
        }
    }

    #[inline]
    fn acquire(&self) {
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
    }

    #[inline]
    fn release(&self) {
        self.lock.store(false, Ordering::Release);
    }
}

unsafe impl GlobalAlloc for UserAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.acquire();
        let res = (*self.inner.get()).alloc_inner(layout);
        self.release();
        res
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        self.acquire();
        (*self.inner.get()).dealloc_inner(ptr, layout);
        self.release();
    }
}
