//! # Kernel Heap Allocator (`kernel/src/memory/heap.rs`)
//!
//! Implements an address-ordered, coalescing free-list heap allocator backing
//! Rust's global `alloc` crate (`Box`, `Vec`, `String`, `BTreeMap`, etc.).
//!
//! ## Design Highlights
//! - **16-Byte Quantum Invariant:** Every free and allocated block has a start
//!   address and byte length aligned to 16 bytes (`MIN_BLOCK_SIZE`), guaranteeing
//!   any split fragment can hold a `FreeBlock` header with zero lost slivers.
//! - **Immediate Bidirectional Coalescing:** Freed blocks are inserted in
//!   ascending virtual address order and merged with adjacent left/right free
//!   neighbors in `O(n)` list traversal with zero external metadata overhead.
//! - **On-Demand Growth:** Starts at `1 MiB` (`0xFFFFFFFFA0000000`) and can
//!   dynamically map additional 4 KiB frames up to `96 MiB` via PMM + VMM.

use core::alloc::{GlobalAlloc, Layout};
use core::mem::size_of;
use core::ptr;

use crate::memory::{
    pmm,
    vmm::{self, PAGE_NO_EXECUTE, PAGE_PRESENT, PAGE_SIZE, PAGE_WRITABLE},
};
use crate::sync::IrqSpinLock;

/// Base virtual address of the higher-half kernel heap.
pub const KERNEL_HEAP_START: usize = 0xFFFF_FFFF_A000_0000;

/// Initial heap size mapped during `heap::init` (`1 MiB` = 256 pages).
pub const INITIAL_HEAP_SIZE: usize = 1024 * 1024;

/// Maximum virtual size to which the kernel heap may grow on demand (`128 MiB`).
pub const MAX_HEAP_SIZE: usize = 128 * 1024 * 1024;

/// Minimum allocation quantum and alignment (`16` bytes >= `sizeof(FreeBlock)`).
const MIN_BLOCK_SIZE: usize = 16;

/// Intrusive header stored at the start of every unallocated region in the heap.
#[repr(C)]
struct FreeBlock {
    size: usize,
    next: *mut FreeBlock,
}

const _: () = assert!(size_of::<FreeBlock>() <= MIN_BLOCK_SIZE);

/// Snapshot of kernel heap usage and capacity metrics.
#[derive(Debug, Clone, Copy)]
pub struct HeapStats {
    /// Total virtual bytes currently backed by physical frames in the heap.
    pub total_bytes: usize,
    /// Bytes currently handed out to live `alloc` allocations.
    pub used_bytes: usize,
    /// Bytes currently available in the free list.
    pub free_bytes: usize,
    /// Count of currently active (unfreed) heap allocations.
    pub active_allocations: usize,
}

/// Aligns `value` upward to the next multiple of power-of-two `align`.
#[inline]
const fn align_up(value: usize, align: usize) -> usize {
    (value + align - 1) & !(align - 1)
}

/// Rounds a requested `Layout` up to our 16-byte block size/alignment invariant.
#[inline]
fn normalize_layout(layout: Layout) -> (usize, usize) {
    let align = layout.align().max(MIN_BLOCK_SIZE);
    let size = align_up(layout.size().max(MIN_BLOCK_SIZE), MIN_BLOCK_SIZE);
    (size, align)
}

/// Internal state of the address-ordered coalescing free-list allocator.
struct CoalescingHeap {
    head: *mut FreeBlock,
    mapped_end: usize,
    total_bytes: usize,
    used_bytes: usize,
    active_allocations: usize,
    initialized: bool,
}

// Safety: Raw `FreeBlock` pointers inside `CoalescingHeap` are only accessed
// while holding the enclosing `IrqSpinLock`.
unsafe impl Send for CoalescingHeap {}

impl CoalescingHeap {
    /// Creates an empty, uninitialized heap state.
    const fn empty() -> Self {
        Self {
            head: ptr::null_mut(),
            mapped_end: KERNEL_HEAP_START,
            total_bytes: 0,
            used_bytes: 0,
            active_allocations: 0,
            initialized: false,
        }
    }

    /// Maps `num_pages` new 4 KiB frames at `self.mapped_end` and merges them into the free list.
    unsafe fn expand_by_pages(&mut self, num_pages: usize) -> Result<(), &'static str> {
        let added_bytes = num_pages * (PAGE_SIZE as usize);
        if self.total_bytes + added_bytes > MAX_HEAP_SIZE {
            return Err("Heap: Exceeded MAX_HEAP_SIZE limit");
        }

        let region_start = self.mapped_end;
        let flags = PAGE_PRESENT | PAGE_WRITABLE | PAGE_NO_EXECUTE;

        for i in 0..num_pages {
            let virt = (region_start + i * (PAGE_SIZE as usize)) as u64;
            let phys =
                pmm::alloc_frame_zeroed().ok_or("Heap: Out of physical frames during expansion")?;
            vmm::map_page(virt, phys, flags)?;
        }

        self.mapped_end += added_bytes;
        self.total_bytes += added_bytes;
        self.insert_and_coalesce(region_start, added_bytes);
        Ok(())
    }

    /// Inserts `[addr, addr + size)` into the sorted free list and merges adjacent blocks.
    unsafe fn insert_and_coalesce(&mut self, addr: usize, size: usize) {
        let mut prev: *mut FreeBlock = ptr::null_mut();
        let mut curr = self.head;

        while !curr.is_null() && (curr as usize) < addr {
            prev = curr;
            curr = (*curr).next;
        }

        let new_block = addr as *mut FreeBlock;
        (*new_block).size = size;
        (*new_block).next = curr;

        // Coalesce with right neighbor if contiguous.
        if !curr.is_null() && addr + size == (curr as usize) {
            (*new_block).size += (*curr).size;
            (*new_block).next = (*curr).next;
        }

        // Link to left neighbor and coalesce if contiguous.
        if prev.is_null() {
            self.head = new_block;
        } else if (prev as usize) + (*prev).size == addr {
            (*prev).size += (*new_block).size;
            (*prev).next = (*new_block).next;
        } else {
            (*prev).next = new_block;
        }
    }

    /// Updates `prev.next` (or `self.head` when `prev` is null) to point to `target`.
    #[inline]
    unsafe fn set_link(&mut self, prev: *mut FreeBlock, target: *mut FreeBlock) {
        if prev.is_null() {
            self.head = target;
        } else {
            (*prev).next = target;
        }
    }

    /// Searches the free list for the first block able to satisfy `(alloc_size, align)`.
    unsafe fn alloc_from_list(&mut self, alloc_size: usize, align: usize) -> Option<*mut u8> {
        let mut prev: *mut FreeBlock = ptr::null_mut();
        let mut curr = self.head;

        while !curr.is_null() {
            let block_start = curr as usize;
            let block_size = (*curr).size;
            let block_end = block_start + block_size;
            let next_block = (*curr).next;

            let aligned_start = align_up(block_start, align);
            if let Some(alloc_end) = aligned_start.checked_add(alloc_size) {
                if alloc_end <= block_end {
                    let leading = aligned_start - block_start;
                    let trailing = block_end - alloc_end;

                    match (leading > 0, trailing > 0) {
                        (false, false) => {
                            self.set_link(prev, next_block);
                        }
                        (false, true) => {
                            let tail = alloc_end as *mut FreeBlock;
                            (*tail).size = trailing;
                            (*tail).next = next_block;
                            self.set_link(prev, tail);
                        }
                        (true, false) => {
                            (*curr).size = leading;
                        }
                        (true, true) => {
                            let tail = alloc_end as *mut FreeBlock;
                            (*tail).size = trailing;
                            (*tail).next = next_block;
                            (*curr).size = leading;
                            (*curr).next = tail;
                        }
                    }

                    self.used_bytes += alloc_size;
                    self.active_allocations += 1;
                    return Some(aligned_start as *mut u8);
                }
            }

            prev = curr;
            curr = next_block;
        }

        None
    }

    /// Allocates memory matching `layout`, expanding the mapped heap if needed.
    unsafe fn allocate(&mut self, layout: Layout) -> *mut u8 {
        if !self.initialized {
            return ptr::null_mut();
        }

        let (alloc_size, align) = normalize_layout(layout);
        if let Some(ptr) = self.alloc_from_list(alloc_size, align) {
            return ptr;
        }

        // Grow heap on demand by enough 4 KiB pages to satisfy this request.
        let needed_pages = align_up(alloc_size + align, PAGE_SIZE as usize) / (PAGE_SIZE as usize);
        if self.expand_by_pages(needed_pages.max(16)).is_err() {
            return ptr::null_mut();
        }

        self.alloc_from_list(alloc_size, align)
            .unwrap_or(ptr::null_mut())
    }

    /// Releases a previously allocated block back to the sorted free list.
    unsafe fn deallocate(&mut self, ptr: *mut u8, layout: Layout) {
        if ptr.is_null() || !self.initialized {
            return;
        }
        let (alloc_size, _) = normalize_layout(layout);
        self.insert_and_coalesce(ptr as usize, alloc_size);
        self.used_bytes = self.used_bytes.saturating_sub(alloc_size);
        self.active_allocations = self.active_allocations.saturating_sub(1);
    }
}

/// Thread- and IRQ-safe wrapper implementing Rust's `GlobalAlloc` trait.
pub struct LockedKernelHeap {
    inner: IrqSpinLock<CoalescingHeap>,
}

impl LockedKernelHeap {
    /// Creates the global uninitialized kernel heap handle.
    pub const fn new() -> Self {
        Self {
            inner: IrqSpinLock::new(CoalescingHeap::empty()),
        }
    }
}

unsafe impl GlobalAlloc for LockedKernelHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        self.inner.lock().allocate(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        self.inner.lock().deallocate(ptr, layout);
    }
}

/// Global Rust heap allocator instance (`extern crate alloc`).
#[global_allocator]
static KERNEL_HEAP: LockedKernelHeap = LockedKernelHeap::new();

/// Maps the initial `1 MiB` kernel heap region and activates the global allocator.
pub fn init() -> Result<HeapStats, &'static str> {
    let mut heap = KERNEL_HEAP.inner.lock();
    let initial_pages = INITIAL_HEAP_SIZE / (PAGE_SIZE as usize);
    unsafe {
        heap.expand_by_pages(initial_pages)?;
    }
    heap.initialized = true;

    Ok(HeapStats {
        total_bytes: heap.total_bytes,
        used_bytes: heap.used_bytes,
        free_bytes: heap.total_bytes - heap.used_bytes,
        active_allocations: heap.active_allocations,
    })
}

/// Returns a snapshot of current kernel heap usage and free space.
pub fn stats() -> HeapStats {
    let heap = KERNEL_HEAP.inner.lock();
    HeapStats {
        total_bytes: heap.total_bytes,
        used_bytes: heap.used_bytes,
        free_bytes: heap.total_bytes.saturating_sub(heap.used_bytes),
        active_allocations: heap.active_allocations,
    }
}
