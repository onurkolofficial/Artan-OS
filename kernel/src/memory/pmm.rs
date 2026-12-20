//! # Physical Memory Manager (`kernel/src/memory/pmm.rs`)
//!
//! Manages physical RAM at 4 KiB page-frame granularity using a compact bitmap
//! carved dynamically from the first suitable usable RAM region above `1 MiB`
//! and accessed through the Higher-Half Direct Map (`HHDM`).
//!
//! ## Bitmap Convention
//! - Bit `0`: Frame is **free** and available for allocation.
//! - Bit `1`: Frame is **used** or **reserved** (MMIO, firmware, kernel, page tables, or bitmap).

use core::slice;

use artan_shared::{BootInfo, MemoryRegion, MemoryRegionKind};

use crate::sync::IrqSpinLock;

/// Size of a physical page frame in bytes (`4 KiB`).
pub const FRAME_SIZE: u64 = 4096;

/// Lowest physical address eligible for dynamic allocation (`1 MiB`).
/// Keeping `< 1 MiB` reserved protects legacy BIOS/real-mode/APIC low memory.
const MIN_ALLOCATABLE_PHYS: u64 = 0x0010_0000;

/// Snapshot of Physical Memory Manager frame accounting.
#[derive(Debug, Clone, Copy)]
pub struct PmmStats {
    /// Highest physical frame index tracked by the bitmap (`highest_usable_end / 4096`).
    pub tracked_frames: usize,
    /// Total usable RAM frames discovered above `1 MiB` (including bitmap frames).
    pub usable_frames: usize,
    /// Currently allocated frames out of `usable_frames`.
    pub used_frames: usize,
    /// Currently free 4 KiB frames ready to be allocated.
    pub free_frames: usize,
}

/// Internal state of the bitmap physical frame allocator protected by [`PMM`].
struct BitmapFrameAllocator {
    bitmap: &'static mut [u64],
    tracked_frames: usize,
    usable_frames: usize,
    free_frames: usize,
    search_cursor: usize,
    hhdm_offset: u64,
    initialized: bool,
}

impl BitmapFrameAllocator {
    /// Creates an uninitialized placeholder allocator prior to `pmm::init`.
    const fn empty() -> Self {
        Self {
            bitmap: &mut [],
            tracked_frames: 0,
            usable_frames: 0,
            free_frames: 0,
            search_cursor: 0,
            hhdm_offset: 0,
            initialized: false,
        }
    }

    /// Marks frame `frame_idx` as used (`1`).
    #[inline]
    fn set_used(&mut self, frame_idx: usize) {
        let word = frame_idx / 64;
        let bit = frame_idx % 64;
        self.bitmap[word] |= 1u64 << bit;
    }

    /// Marks frame `frame_idx` as free (`0`).
    #[inline]
    fn set_free(&mut self, frame_idx: usize) {
        let word = frame_idx / 64;
        let bit = frame_idx % 64;
        self.bitmap[word] &= !(1u64 << bit);
    }

    /// Returns `true` if frame `frame_idx` is currently marked used (`1`).
    #[inline]
    fn is_used(&self, frame_idx: usize) -> bool {
        let word = frame_idx / 64;
        let bit = frame_idx % 64;
        ((self.bitmap[word] >> bit) & 1) != 0
    }

    /// Initializes the bitmap allocator from the normalized UEFI memory map.
    unsafe fn init_from_regions(&mut self, regions: &[MemoryRegion], hhdm_offset: u64) {
        // 1. Determine the highest physical address among Usable RAM regions.
        let mut highest_usable_end: u64 = 0;
        for region in regions {
            if region.kind == MemoryRegionKind::Usable {
                let end = region.start.saturating_add(region.length);
                if end > highest_usable_end {
                    highest_usable_end = end;
                }
            }
        }

        let tracked_frames = ((highest_usable_end + FRAME_SIZE - 1) / FRAME_SIZE) as usize;
        let word_count = (tracked_frames + 63) / 64;
        let bitmap_bytes = (word_count * core::mem::size_of::<u64>()) as u64;
        let bitmap_aligned_bytes = (bitmap_bytes + FRAME_SIZE - 1) & !(FRAME_SIZE - 1);

        // 2. Locate the first Usable region above 1 MiB large enough to host the bitmap.
        let mut bitmap_phys: Option<u64> = None;
        for region in regions {
            if region.kind != MemoryRegionKind::Usable {
                continue;
            }
            let start = region.start.max(MIN_ALLOCATABLE_PHYS);
            let aligned_start = (start + FRAME_SIZE - 1) & !(FRAME_SIZE - 1);
            let region_end = region.start.saturating_add(region.length);
            if region_end > aligned_start && (region_end - aligned_start) >= bitmap_aligned_bytes {
                bitmap_phys = Some(aligned_start);
                break;
            }
        }

        let bitmap_phys_base =
            bitmap_phys.expect("PMM: No usable RAM region large enough for frame bitmap");
        let bitmap_virt_ptr = (hhdm_offset + bitmap_phys_base) as *mut u64;
        let bitmap_slice = slice::from_raw_parts_mut(bitmap_virt_ptr, word_count);

        // 3. Default all frames (including holes, reserved regions, and tail bits) to USED (1).
        bitmap_slice.fill(u64::MAX);

        self.bitmap = bitmap_slice;
        self.tracked_frames = tracked_frames;
        self.usable_frames = 0;
        self.free_frames = 0;
        self.hhdm_offset = hhdm_offset;

        // 4. Mark all whole 4 KiB frames inside Usable regions (>= 1 MiB) as FREE (0).
        for region in regions {
            if region.kind != MemoryRegionKind::Usable {
                continue;
            }
            let start = region.start.max(MIN_ALLOCATABLE_PHYS);
            let aligned_start = (start + FRAME_SIZE - 1) & !(FRAME_SIZE - 1);
            let aligned_end = region.start.saturating_add(region.length) & !(FRAME_SIZE - 1);
            if aligned_end <= aligned_start {
                continue;
            }

            let first_frame = (aligned_start / FRAME_SIZE) as usize;
            let last_frame = (aligned_end / FRAME_SIZE) as usize;
            for frame_idx in first_frame..last_frame {
                if frame_idx < self.tracked_frames && self.is_used(frame_idx) {
                    self.set_free(frame_idx);
                    self.usable_frames += 1;
                    self.free_frames += 1;
                }
            }
        }

        // 5. Re-mark the frames occupied by the bitmap itself as USED (1).
        let bitmap_first_frame = (bitmap_phys_base / FRAME_SIZE) as usize;
        let bitmap_frame_count = (bitmap_aligned_bytes / FRAME_SIZE) as usize;
        for frame_idx in bitmap_first_frame..(bitmap_first_frame + bitmap_frame_count) {
            if frame_idx < self.tracked_frames && !self.is_used(frame_idx) {
                self.set_used(frame_idx);
                self.free_frames -= 1;
            }
        }

        self.search_cursor = (MIN_ALLOCATABLE_PHYS / FRAME_SIZE) as usize / 64;
        self.initialized = true;
    }

    /// Allocates one physical 4 KiB frame and returns its physical base address.
    fn alloc_frame(&mut self) -> Option<u64> {
        if !self.initialized || self.free_frames == 0 {
            return None;
        }

        let total_words = self.bitmap.len();
        for offset in 0..total_words {
            let word_idx = (self.search_cursor + offset) % total_words;
            let word = self.bitmap[word_idx];
            if word != u64::MAX {
                let bit = word.trailing_ones() as usize;
                let frame_idx = word_idx * 64 + bit;
                if frame_idx >= self.tracked_frames {
                    continue;
                }

                self.set_used(frame_idx);
                self.free_frames -= 1;
                self.search_cursor = word_idx;
                return Some((frame_idx as u64) * FRAME_SIZE);
            }
        }

        None
    }

    /// Allocates `count` physically contiguous 4 KiB frames strictly below `4 GiB` (32-bit DMA safe).
    fn alloc_contiguous_low(&mut self, count: usize) -> Option<u64> {
        if !self.initialized || count == 0 || self.free_frames < count {
            return None;
        }
        let max_frame = self.tracked_frames.min(0x0010_0000); // 4 GiB / 4096
        let start_frame = (MIN_ALLOCATABLE_PHYS / FRAME_SIZE) as usize;
        let mut run_start = start_frame;
        let mut run_len = 0usize;

        for idx in start_frame..max_frame {
            if !self.is_used(idx) {
                if run_len == 0 {
                    run_start = idx;
                }
                run_len += 1;
                if run_len == count {
                    for f in run_start..(run_start + count) {
                        self.set_used(f);
                    }
                    self.free_frames -= count;
                    return Some((run_start as u64) * FRAME_SIZE);
                }
            } else {
                run_len = 0;
            }
        }
        None
    }

    /// Releases a previously allocated 4 KiB physical frame back to the free pool.
    fn free_frame(&mut self, phys_addr: u64) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("PMM not initialized");
        }
        if (phys_addr & (FRAME_SIZE - 1)) != 0 {
            return Err("Physical address is not 4 KiB page-aligned");
        }
        if phys_addr < MIN_ALLOCATABLE_PHYS {
            return Err("Cannot free reserved low-memory frame (< 1 MiB)");
        }

        let frame_idx = (phys_addr / FRAME_SIZE) as usize;
        if frame_idx >= self.tracked_frames {
            return Err("Physical frame index out of tracked range");
        }
        if !self.is_used(frame_idx) {
            return Err("Double-free detected on physical frame");
        }

        self.set_free(frame_idx);
        self.free_frames += 1;
        let word_idx = frame_idx / 64;
        if word_idx < self.search_cursor {
            self.search_cursor = word_idx;
        }
        Ok(())
    }
}

/// Global interrupt-safe Physical Memory Manager instance.
static PMM: IrqSpinLock<BitmapFrameAllocator> = IrqSpinLock::new(BitmapFrameAllocator::empty());

/// Initializes the global Physical Memory Manager from `BootInfo`.
pub fn init(boot_info: &BootInfo) -> PmmStats {
    let regions = unsafe { boot_info.memory_regions() };
    let mut pmm = PMM.lock();
    unsafe {
        pmm.init_from_regions(regions, boot_info.hhdm_offset);
    }
    PmmStats {
        tracked_frames: pmm.tracked_frames,
        usable_frames: pmm.usable_frames,
        used_frames: pmm.usable_frames - pmm.free_frames,
        free_frames: pmm.free_frames,
    }
}

/// Allocates a single 4 KiB physical frame (uninitialized contents).
#[allow(dead_code)]
pub fn alloc_frame() -> Option<u64> {
    PMM.lock().alloc_frame()
}

/// Allocates a single 4 KiB physical frame and fills all 4096 bytes with `0` via HHDM.
pub fn alloc_frame_zeroed() -> Option<u64> {
    let mut pmm = PMM.lock();
    let phys = pmm.alloc_frame()?;
    let virt_ptr = (pmm.hhdm_offset + phys) as *mut u8;
    unsafe {
        core::ptr::write_bytes(virt_ptr, 0, FRAME_SIZE as usize);
    }
    Some(phys)
}

/// Allocates `count` contiguous 4 KiB physical frames `< 4 GiB` and zeroes them via HHDM.
pub fn alloc_contiguous_low_zeroed(count: usize) -> Option<u64> {
    let mut pmm = PMM.lock();
    let phys = pmm.alloc_contiguous_low(count)?;
    let virt_ptr = (pmm.hhdm_offset + phys) as *mut u8;
    unsafe {
        core::ptr::write_bytes(virt_ptr, 0, count * (FRAME_SIZE as usize));
    }
    Some(phys)
}

/// Returns a previously allocated 4 KiB physical frame to the free pool.
pub fn free_frame(phys_addr: u64) -> Result<(), &'static str> {
    PMM.lock().free_frame(phys_addr)
}

/// Returns a current snapshot of PMM physical frame statistics.
pub fn stats() -> PmmStats {
    let pmm = PMM.lock();
    PmmStats {
        tracked_frames: pmm.tracked_frames,
        usable_frames: pmm.usable_frames,
        used_frames: pmm.usable_frames.saturating_sub(pmm.free_frames),
        free_frames: pmm.free_frames,
    }
}
