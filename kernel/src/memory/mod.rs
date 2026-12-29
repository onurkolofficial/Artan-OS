//! # Memory Management Subsystem (`kernel/src/memory/mod.rs`)
//!
//! Coordinates initialization and runtime self-verification of Artan OS's
//! three memory management layers:
//! 1. **PMM (`pmm.rs`):** Bitmap physical 4 KiB frame allocator.
//! 2. **VMM (`vmm.rs`):** 4-level `x86_64` virtual page table manager.
//! 3. **Heap (`heap.rs`):** Coalescing global kernel heap (`alloc` crate).

pub mod heap;
pub mod pmm;
pub mod shm;
pub mod vmm;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use artan_shared::BootInfo;

use crate::serial_println;

/// Scratch virtual page used during boot to verify dynamic VMM map/translate/unmap
/// (strictly separate from `KERNEL_GUARD_STACK_POOL_BASE = 0xFFFF_FFFF_B000_0000`).
const VMM_SELFTEST_VIRT: u64 = 0xFFFF_FFFF_AF00_0000;

/// Summary returned after Phase 3 memory subsystem initialization and self-tests.
#[derive(Debug, Clone, Copy)]
pub struct MemoryInitReport {
    /// Initial PMM frame statistics after heap mapping and self-tests.
    pub pmm: pmm::PmmStats,
    /// Initial kernel heap statistics after self-tests.
    pub heap: heap::HeapStats,
    /// Number of lower-half boot identity `PML4` entries unmapped.
    pub unmapped_low_pml4: usize,
    /// Whether PMM + VMM + Heap verification checks passed.
    pub selftest_passed: bool,
}

/// Initializes PMM, VMM, and the Kernel Heap, then runs end-to-end verification tests.
pub fn init(boot_info: &BootInfo) -> MemoryInitReport {
    // 1. Initialize Physical Memory Manager from UEFI memory map.
    let initial_pmm = pmm::init(boot_info);
    serial_println!(
        "[MEM] PMM initialized: {} usable frames ({} MiB), {} free frames.",
        initial_pmm.usable_frames,
        (initial_pmm.usable_frames * 4096) / (1024 * 1024),
        initial_pmm.free_frames
    );

    // 2. Initialize Virtual Memory Manager and unmap bootloader low identity mapping.
    let unmapped_low_pml4 = vmm::init(boot_info.hhdm_offset);
    serial_println!(
        "[MEM] VMM initialized (CR3=0x{:x}, cleared {} low PML4 entries, nx={}).",
        vmm::active_pml4_phys(),
        unmapped_low_pml4,
        vmm::is_nx_enabled()
    );

    // 3. Map and activate the 1 MiB higher-half kernel heap.
    let initial_heap = heap::init().expect("Failed to initialize kernel heap");
    serial_println!(
        "[MEM] Kernel heap ready at 0x{:x} ({} KiB mapped).",
        heap::KERNEL_HEAP_START,
        initial_heap.total_bytes / 1024
    );

    // 4. Execute runtime verification of VMM map/unmap and Heap alloc/coalesce.
    let vmm_ok = run_vmm_selftest();
    let heap_ok = run_heap_selftest();
    let selftest_passed = vmm_ok && heap_ok;
    serial_println!(
        "[MEM] Self-tests: VMM={}, Heap={} -> overall={}",
        vmm_ok,
        heap_ok,
        selftest_passed
    );

    MemoryInitReport {
        pmm: pmm::stats(),
        heap: heap::stats(),
        unmapped_low_pml4,
        selftest_passed,
    }
}

/// Exercises `pmm::alloc_frame_zeroed`, `vmm::map_page`, `vmm::translate`, memory R/W, and `vmm::unmap_page`.
fn run_vmm_selftest() -> bool {
    let phys = match pmm::alloc_frame_zeroed() {
        Some(f) => f,
        None => return false,
    };

    let flags = vmm::PAGE_PRESENT | vmm::PAGE_WRITABLE | vmm::PAGE_NO_EXECUTE;
    if vmm::map_page(VMM_SELFTEST_VIRT, phys, flags).is_err() {
        let _ = pmm::free_frame(phys);
        return false;
    }

    let translated = vmm::translate(VMM_SELFTEST_VIRT + 0x128);
    let mut ok = translated == Some(phys + 0x128);

    if ok {
        // Write and read back a 64-bit pattern through the newly mapped virtual page.
        let test_ptr = VMM_SELFTEST_VIRT as *mut u64;
        let pattern: u64 = 0x4152_5441_4E5F_4F53; // "ARTAN_OS"
        let read_back = unsafe {
            test_ptr.write_volatile(pattern);
            test_ptr.read_volatile()
        };
        ok = read_back == pattern;
    }

    // Always unmap and free backing physical frame on every exit path (zero leaks/stale PTEs).
    let unmapped_phys = vmm::unmap_page(VMM_SELFTEST_VIRT);
    let unmap_ok = unmapped_phys == Some(phys) && vmm::translate(VMM_SELFTEST_VIRT).is_none();
    let free_ok = pmm::free_frame(phys).is_ok();

    ok && unmap_ok && free_ok
}

/// Exercises dynamic `Box`, `Vec`, and `String` allocations and verifies full free-list coalescing.
pub fn run_heap_selftest() -> bool {
    let before = heap::stats();

    {
        let boxed = Box::new(0xDEAD_BEEF_CAFE_BABEu64);
        if *boxed != 0xDEAD_BEEF_CAFE_BABEu64 {
            return false;
        }

        let mut numbers = Vec::with_capacity(64);
        for i in 0..64u64 {
            numbers.push(i * i);
        }
        if numbers.len() != 64 || numbers[12] != 144 {
            return false;
        }

        let mut greeting = String::from("Artan OS ");
        greeting.push_str("Kernel Heap OK");
        if greeting != "Artan OS Kernel Heap OK" {
            return false;
        }
    }

    let after = heap::stats();
    after.used_bytes == before.used_bytes && after.active_allocations == before.active_allocations
}
