//! # Virtual Memory Manager (`kernel/src/memory/vmm.rs`)
//!
//! Manages the active 4-level `x86_64` page table hierarchy (`PML4 -> PDPT -> PD -> PT`)
//! by accessing physical page-table frames through the Higher-Half Direct Map (`HHDM`).
//!
//! Provides:
//! - Cleanup of the bootloader's temporary lower-half identity mapping (`PML4[0..256]`).
//! - Dynamic 4 KiB page mapping (`map_page`) backed by `pmm::alloc_frame_zeroed`.
//! - Page unmapping (`unmap_page`) with single-page `invlpg` TLB invalidation.
//! - Virtual-to-physical address translation (`translate`) across 4 KiB and 2 MiB pages.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::memory::pmm;
use crate::sync::IrqSpinLock;

/// Page-table entry flag: entry is valid and present in RAM.
pub const PAGE_PRESENT: u64 = 1 << 0;
/// Page-table entry flag: writes are permitted to this page.
pub const PAGE_WRITABLE: u64 = 1 << 1;
/// Page-table entry flag: Ring 3 user-mode access permitted.
pub const PAGE_USER: u64 = 1 << 2;
/// Page-table entry flag: write-through caching (`PWT`, used for device MMIO).
pub const PAGE_WRITE_THROUGH: u64 = 1 << 3;
/// Page-table entry flag: disable CPU caching (`PCD`, used for device MMIO).
pub const PAGE_NO_CACHE: u64 = 1 << 4;
/// Page-table entry flag: 2 MiB / 1 GiB huge page leaf in PD / PDPT.
pub const PAGE_HUGE: u64 = 1 << 7;
/// Page-table entry flag: instruction fetch prohibited (`NX`, requires `IA32_EFER.NXE`).
pub const PAGE_NO_EXECUTE: u64 = 1 << 63;

/// Standard 4 KiB virtual page size in bytes.
pub const PAGE_SIZE: u64 = 4096;

/// Mask extracting the 4 KiB-aligned physical address (`bits 12..51`) from a PTE.
const PTE_ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;

/// Mask extracting the 2 MiB-aligned physical address (`bits 21..51`) from a huge PDE.
const PDE_2M_ADDR_MASK: u64 = 0x000F_FFFF_FFE0_0000;

/// Mask extracting the 1 GiB-aligned physical address (`bits 30..51`) from a huge PDPTE.
const PDPTE_1G_ADDR_MASK: u64 = 0x000F_FFFF_C000_0000;

/// Active HHDM base offset cached during `vmm::init`.
static HHDM_BASE: AtomicU64 = AtomicU64::new(0);

/// Master kernel `PML4` physical frame address cached during `vmm::init`.
static KERNEL_PML4_PHYS: AtomicU64 = AtomicU64::new(0);

/// Whether hardware `IA32_EFER.NXE` (bit 11) is active on this CPU.
///
/// When `false` (e.g. hypervisors/CPUs masking CPUID `NX`), bit 63 (`PAGE_NO_EXECUTE`)
/// is a reserved PTE bit that triggers `#PF (RSVD)` if set, so VMM strips it cleanly.
static NX_ENABLED: AtomicBool = AtomicBool::new(false);

/// Serializes page-table mutations across kernel callers.
static VMM_LOCK: IrqSpinLock<()> = IrqSpinLock::new(());

/// Returns whether hardware `NX` (`IA32_EFER.NXE`) is active for PTE mappings.
#[inline]
pub fn is_nx_enabled() -> bool {
    NX_ENABLED.load(Ordering::Relaxed)
}

/// Masks out `PAGE_NO_EXECUTE` when `IA32_EFER.NXE` is inactive to prevent `#PF (RSVD)`.
#[inline]
fn sanitize_pte_flags(flags: u64) -> u64 {
    if NX_ENABLED.load(Ordering::Relaxed) {
        flags
    } else {
        flags & !PAGE_NO_EXECUTE
    }
}

/// Reads `IA32_EFER` (MSR `0xC000_0080`) and checks bit 11 (`NXE`).
#[inline]
unsafe fn detect_efer_nxe() -> bool {
    let low: u32;
    let high: u32;
    core::arch::asm!(
        "rdmsr",
        in("ecx") 0xC000_0080u32,
        out("eax") low,
        out("edx") high,
        options(nomem, nostack, preserves_flags)
    );
    let _ = high;
    (low & (1 << 11)) != 0
}

/// Hardware 512-entry `x86_64` page table (`4 KiB` aligned).
#[repr(C, align(4096))]
struct PageTable {
    entries: [u64; 512],
}

/// Reads the physical base address of the active `PML4` table from `CR3`.
#[inline]
pub fn active_pml4_phys() -> u64 {
    let cr3: u64;
    unsafe {
        core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack, preserves_flags));
    }
    cr3 & PTE_ADDR_MASK
}

/// Returns the master kernel `PML4` physical frame address.
#[inline]
pub fn kernel_pml4_phys() -> u64 {
    KERNEL_PML4_PHYS.load(Ordering::Relaxed)
}

/// Switches the CPU's active address space (`CR3`) to `pml4_phys` if different.
#[inline]
pub fn load_cr3(pml4_phys: u64) {
    if pml4_phys != 0 && active_pml4_phys() != pml4_phys {
        unsafe {
            core::arch::asm!("mov cr3, {}", in(reg) pml4_phys, options(nostack, preserves_flags));
        }
    }
}

/// Flushes all non-global TLB entries on the local CPU by reloading `CR3`.
#[inline]
pub fn flush_tlb_all() {
    unsafe {
        let cr3: u64;
        core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack, preserves_flags));
        core::arch::asm!("mov cr3, {}", in(reg) cr3, options(nostack, preserves_flags));
    }
}

/// Invalidates the TLB entry caching translations for `virt_addr` (`invlpg`).
#[inline]
pub fn flush_tlb_page(virt_addr: u64) {
    unsafe {
        core::arch::asm!(
            "invlpg [{}]",
            in(reg) virt_addr,
            options(nostack, preserves_flags)
        );
    }
}

/// Converts a physical frame address into a mutable `PageTable` pointer via HHDM.
#[inline]
unsafe fn phys_to_table(phys: u64) -> *mut PageTable {
    let hhdm = HHDM_BASE.load(Ordering::Relaxed);
    (hhdm + phys) as *mut PageTable
}

/// Initializes the Virtual Memory Manager and unmaps the bootloader's low identity map.
///
/// Clearing `PML4[0..256]` ensures null pointer dereferences immediately fault (`#PF`)
/// and reserves the entire lower canonical half (`0x0000_0000_0000_0000..0x0000_7FFF_FFFF_FFFF`)
/// for future Ring 3 user-space processes.
pub fn init(hhdm_offset: u64) -> usize {
    HHDM_BASE.store(hhdm_offset, Ordering::Release);
    NX_ENABLED.store(unsafe { detect_efer_nxe() }, Ordering::Release);
    let _guard = VMM_LOCK.lock();

    let pml4_phys = active_pml4_phys();
    KERNEL_PML4_PHYS.store(pml4_phys, Ordering::Release);
    let mut cleared_entries = 0usize;

    unsafe {
        let pml4 = &mut *phys_to_table(pml4_phys);
        for idx in 0..256 {
            if (pml4.entries[idx] & PAGE_PRESENT) != 0 {
                pml4.entries[idx] = 0;
                cleared_entries += 1;
            }
        }
    }

    flush_tlb_all();
    cleared_entries
}

/// Clears any temporary lower-half identity entries (`PML4[0..256]`) on the kernel PML4
/// (used to clean up the temporary `0x8000` AP trampoline mapping after SMP bring-up).
pub fn clear_low_identity() {
    let _guard = VMM_LOCK.lock();
    let pml4_phys = kernel_pml4_phys();
    if pml4_phys == 0 {
        return;
    }
    unsafe {
        let pml4 = &mut *phys_to_table(pml4_phys);
        for idx in 0..256 {
            pml4.entries[idx] = 0;
        }
    }
    flush_tlb_all();
}

/// Returns the child `PageTable` referenced by `entry`, allocating a new zeroed frame if missing.
unsafe fn next_table_or_alloc(
    entry: &mut u64,
    parent_flags: u64,
) -> Result<*mut PageTable, &'static str> {
    if (*entry & PAGE_PRESENT) != 0 {
        if (*entry & PAGE_HUGE) != 0 {
            return Err("VMM: Cannot split existing 2 MiB / 1 GiB huge page mapping");
        }
        return Ok(phys_to_table(*entry & PTE_ADDR_MASK));
    }

    let new_frame = pmm::alloc_frame_zeroed().ok_or("VMM: Out of physical frames for page table")?;
    *entry = new_frame | PAGE_PRESENT | PAGE_WRITABLE | (parent_flags & PAGE_USER);
    Ok(phys_to_table(new_frame))
}

/// Maps a single 4 KiB virtual page `virt_addr` to physical frame `phys_addr` with `flags`.
pub fn map_page(virt_addr: u64, phys_addr: u64, flags: u64) -> Result<(), &'static str> {
    if (virt_addr & (PAGE_SIZE - 1)) != 0 || (phys_addr & (PAGE_SIZE - 1)) != 0 {
        return Err("VMM: Virtual and physical addresses must be 4 KiB aligned");
    }

    let _guard = VMM_LOCK.lock();
    let pml4_idx = ((virt_addr >> 39) & 0x1FF) as usize;
    let pdpt_idx = ((virt_addr >> 30) & 0x1FF) as usize;
    let pd_idx = ((virt_addr >> 21) & 0x1FF) as usize;
    let pt_idx = ((virt_addr >> 12) & 0x1FF) as usize;

    unsafe {
        let pml4 = &mut *phys_to_table(active_pml4_phys());
        let pdpt = &mut *next_table_or_alloc(&mut pml4.entries[pml4_idx], flags)?;
        let pd = &mut *next_table_or_alloc(&mut pdpt.entries[pdpt_idx], flags)?;
        let pt = &mut *next_table_or_alloc(&mut pd.entries[pd_idx], flags)?;

        if (pt.entries[pt_idx] & PAGE_PRESENT) != 0 {
            return Err("VMM: Virtual page is already mapped");
        }

        let effective_flags = sanitize_pte_flags(flags);
        pt.entries[pt_idx] = (phys_addr & PTE_ADDR_MASK) | effective_flags | PAGE_PRESENT;
    }

    flush_tlb_page(virt_addr);
    Ok(())
}

/// Unmaps a 4 KiB virtual page `virt_addr` and returns its former physical frame address.
pub fn unmap_page(virt_addr: u64) -> Option<u64> {
    if (virt_addr & (PAGE_SIZE - 1)) != 0 {
        return None;
    }

    let _guard = VMM_LOCK.lock();
    let pml4_idx = ((virt_addr >> 39) & 0x1FF) as usize;
    let pdpt_idx = ((virt_addr >> 30) & 0x1FF) as usize;
    let pd_idx = ((virt_addr >> 21) & 0x1FF) as usize;
    let pt_idx = ((virt_addr >> 12) & 0x1FF) as usize;

    let phys_frame = unsafe {
        let pml4 = &*phys_to_table(active_pml4_phys());
        let e4 = pml4.entries[pml4_idx];
        if (e4 & PAGE_PRESENT) == 0 {
            return None;
        }

        let pdpt = &*phys_to_table(e4 & PTE_ADDR_MASK);
        let e3 = pdpt.entries[pdpt_idx];
        if (e3 & PAGE_PRESENT) == 0 || (e3 & PAGE_HUGE) != 0 {
            return None;
        }

        let pd = &*phys_to_table(e3 & PTE_ADDR_MASK);
        let e2 = pd.entries[pd_idx];
        if (e2 & PAGE_PRESENT) == 0 || (e2 & PAGE_HUGE) != 0 {
            return None;
        }

        let pt = &mut *phys_to_table(e2 & PTE_ADDR_MASK);
        let e1 = pt.entries[pt_idx];
        if (e1 & PAGE_PRESENT) == 0 {
            return None;
        }

        pt.entries[pt_idx] = 0;
        e1 & PTE_ADDR_MASK
    };

    flush_tlb_page(virt_addr);
    Some(phys_frame)
}

/// Walks the active 4-level page tables to translate `virt_addr` to its physical address.
pub fn translate(virt_addr: u64) -> Option<u64> {
    let _guard = VMM_LOCK.lock();
    let pml4_idx = ((virt_addr >> 39) & 0x1FF) as usize;
    let pdpt_idx = ((virt_addr >> 30) & 0x1FF) as usize;
    let pd_idx = ((virt_addr >> 21) & 0x1FF) as usize;
    let pt_idx = ((virt_addr >> 12) & 0x1FF) as usize;

    unsafe {
        let pml4 = &*phys_to_table(active_pml4_phys());
        let e4 = pml4.entries[pml4_idx];
        if (e4 & PAGE_PRESENT) == 0 {
            return None;
        }

        let pdpt = &*phys_to_table(e4 & PTE_ADDR_MASK);
        let e3 = pdpt.entries[pdpt_idx];
        if (e3 & PAGE_PRESENT) == 0 {
            return None;
        }
        if (e3 & PAGE_HUGE) != 0 {
            return Some((e3 & PDPTE_1G_ADDR_MASK) + (virt_addr & 0x3FFF_FFFF));
        }

        let pd = &*phys_to_table(e3 & PTE_ADDR_MASK);
        let e2 = pd.entries[pd_idx];
        if (e2 & PAGE_PRESENT) == 0 {
            return None;
        }
        if (e2 & PAGE_HUGE) != 0 {
            return Some((e2 & PDE_2M_ADDR_MASK) + (virt_addr & 0x001F_FFFF));
        }

        let pt = &*phys_to_table(e2 & PTE_ADDR_MASK);
        let e1 = pt.entries[pt_idx];
        if (e1 & PAGE_PRESENT) == 0 {
            return None;
        }
        Some((e1 & PTE_ADDR_MASK) + (virt_addr & 0xFFF))
    }
}

/// Validates that `[virt_start, virt_start + len)` lies strictly in lower-half user space
/// and every overlapped 4 KiB page is mapped with `PAGE_PRESENT | PAGE_USER`
/// (plus `PAGE_WRITABLE` when `require_writable` is true).
pub fn is_user_range_accessible(virt_start: u64, len: usize, require_writable: bool) -> bool {
    if len == 0 {
        return true;
    }
    const USER_LIMIT: u64 = 0x0000_8000_0000_0000;
    let virt_end = match virt_start.checked_add(len as u64) {
        Some(end) if end <= USER_LIMIT => end,
        _ => return false,
    };

    let _guard = VMM_LOCK.lock();
    let first_page = virt_start & !(PAGE_SIZE - 1);
    let last_page = (virt_end - 1) & !(PAGE_SIZE - 1);
    let required = PAGE_PRESENT | PAGE_USER | if require_writable { PAGE_WRITABLE } else { 0 };

    let mut page = first_page;
    while page <= last_page {
        let pml4_idx = ((page >> 39) & 0x1FF) as usize;
        let pdpt_idx = ((page >> 30) & 0x1FF) as usize;
        let pd_idx = ((page >> 21) & 0x1FF) as usize;
        let pt_idx = ((page >> 12) & 0x1FF) as usize;

        unsafe {
            let pml4 = &*phys_to_table(active_pml4_phys());
            let e4 = pml4.entries[pml4_idx];
            if (e4 & (PAGE_PRESENT | PAGE_USER)) != (PAGE_PRESENT | PAGE_USER) {
                return false;
            }

            let pdpt = &*phys_to_table(e4 & PTE_ADDR_MASK);
            let e3 = pdpt.entries[pdpt_idx];
            if (e3 & (PAGE_PRESENT | PAGE_USER)) != (PAGE_PRESENT | PAGE_USER)
                || (e3 & PAGE_HUGE) != 0
            {
                return false;
            }

            let pd = &*phys_to_table(e3 & PTE_ADDR_MASK);
            let e2 = pd.entries[pd_idx];
            if (e2 & (PAGE_PRESENT | PAGE_USER)) != (PAGE_PRESENT | PAGE_USER)
                || (e2 & PAGE_HUGE) != 0
            {
                return false;
            }

            let pt = &*phys_to_table(e2 & PTE_ADDR_MASK);
            let e1 = pt.entries[pt_idx];
            if (e1 & required) != required {
                return false;
            }
        }

        page += PAGE_SIZE;
    }

    true
}

/// Ensures physical MMIO range `[phys_addr, phys_addr + size)` is accessible via HHDM
/// and returns its virtual base address (`HHDM_BASE + phys_addr`).
///
/// Pages below 4 GiB are already covered by HHDM; any high PCI BAR pages (`>= 4 GiB`)
/// are mapped dynamically with `PAGE_NO_CACHE | PAGE_WRITE_THROUGH | PAGE_NO_EXECUTE`.
pub fn ensure_mmio_mapped(phys_addr: u64, size: usize) -> Result<u64, &'static str> {
    let hhdm = HHDM_BASE.load(Ordering::Relaxed);
    if size == 0 {
        return Ok(hhdm + phys_addr);
    }

    let first_page = phys_addr & !(PAGE_SIZE - 1);
    let last_page = (phys_addr + (size as u64) - 1) & !(PAGE_SIZE - 1);
    let flags =
        PAGE_PRESENT | PAGE_WRITABLE | PAGE_WRITE_THROUGH | PAGE_NO_CACHE | PAGE_NO_EXECUTE;

    let mut p = first_page;
    while p <= last_page {
        let virt = hhdm + p;
        if translate(virt).is_none() {
            map_page(virt, p, flags)?;
        }
        p += PAGE_SIZE;
    }

    Ok(hhdm + phys_addr)
}

/// Allocates a new isolated `PML4` for a Ring 3 process, cloning higher-half kernel entries (`256..512`).
///
/// Appends the newly allocated `PML4` physical frame onto `owned_frames` so it is
/// automatically reclaimed when the process exits.
pub fn create_user_address_space(owned_frames: &mut Vec<u64>) -> Result<u64, &'static str> {
    let _guard = VMM_LOCK.lock();
    let user_pml4_phys =
        pmm::alloc_frame_zeroed().ok_or("VMM: Out of physical frames for user PML4")?;
    owned_frames.push(user_pml4_phys);

    let kern_pml4_phys = KERNEL_PML4_PHYS.load(Ordering::Relaxed);
    unsafe {
        let kern_pml4 = &*phys_to_table(kern_pml4_phys);
        let user_pml4 = &mut *phys_to_table(user_pml4_phys);
        user_pml4.entries[256..512].copy_from_slice(&kern_pml4.entries[256..512]);
    }

    Ok(user_pml4_phys)
}

/// Helper allocating a child user-space page table and recording its frame in `owned_frames`.
unsafe fn next_user_table_or_alloc(
    entry: &mut u64,
    owned_frames: &mut Vec<u64>,
) -> Result<*mut PageTable, &'static str> {
    if (*entry & PAGE_PRESENT) != 0 {
        if (*entry & PAGE_HUGE) != 0 {
            return Err("VMM: Unexpected huge page in user hierarchy");
        }
        return Ok(phys_to_table(*entry & PTE_ADDR_MASK));
    }

    let new_frame =
        pmm::alloc_frame_zeroed().ok_or("VMM: Out of physical frames for user page table")?;
    owned_frames.push(new_frame);
    *entry = new_frame | PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER;
    Ok(phys_to_table(new_frame))
}

/// Strict `W^X` enforcement counter (number of rejected W+X mappings).
static WX_VIOLATIONS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Virtual base for per-task guarded kernel stacks (lives in shared kernel `PML4[511] / PDPT[510]`).
const KERNEL_GUARD_STACK_POOL_BASE: u64 = 0xFFFF_FFFF_B000_0000;
/// Slot stride: `1` unmapped 4 KiB guard page + `16` mapped 4 KiB stack pages (`64 KiB`) + `3` spare guard pages = `80 KiB`.
const KERNEL_GUARD_STACK_STRIDE: u64 = 20 * PAGE_SIZE;
const KERNEL_GUARD_STACK_MAX_SLOTS: u64 = 2048;

struct GuardStackPool {
    next_slot: u64,
    free_slots: Vec<u64>,
    active_guards: u64,
}

static GUARD_STACK_POOL: IrqSpinLock<GuardStackPool> = IrqSpinLock::new(GuardStackPool {
    next_slot: 0,
    free_slots: Vec::new(),
    active_guards: 0,
});

/// Returns `(nx_enabled, wx_violations, active_kernel_guard_pages)` for Phase 20B `secinfo`.
pub fn hardening_stats() -> (bool, u64, u64) {
    let guards = GUARD_STACK_POOL.lock().active_guards;
    (
        NX_ENABLED.load(Ordering::Relaxed),
        WX_VIOLATIONS.load(Ordering::Relaxed),
        guards,
    )
}

/// Allocates a `pages * 4 KiB` kernel stack preceded by a real unmapped 4 KiB hardware guard page.
///
/// Returns `(guard_page_virt, stack_top_virt, backing_phys_frames)` mapped in the shared kernel PML4.
pub fn alloc_guarded_kernel_stack(pages: usize) -> Result<(u64, u64, Vec<u64>), &'static str> {
    if pages == 0 || pages > 16 {
        return Err("VMM: Guarded kernel stack size must be 1..=16 pages");
    }
    let slot = {
        let mut pool = GUARD_STACK_POOL.lock();
        if let Some(reused) = pool.free_slots.pop() {
            pool.active_guards += 1;
            reused
        } else {
            if pool.next_slot >= KERNEL_GUARD_STACK_MAX_SLOTS {
                return Err("VMM: Guarded kernel stack virtual pool exhausted");
            }
            let s = pool.next_slot;
            pool.next_slot += 1;
            pool.active_guards += 1;
            s
        }
    };

    let guard_virt = KERNEL_GUARD_STACK_POOL_BASE + slot * KERNEL_GUARD_STACK_STRIDE;
    let stack_base = guard_virt + PAGE_SIZE; // Leave `guard_virt` permanently UNMAPPED!
    let mut frames = Vec::with_capacity(pages);
    let flags = PAGE_PRESENT | PAGE_WRITABLE | PAGE_NO_EXECUTE;

    for i in 0..pages {
        let virt = stack_base + (i as u64) * PAGE_SIZE;
        let phys = match pmm::alloc_frame_zeroed() {
            Some(p) => p,
            None => {
                free_guarded_kernel_stack(guard_virt, i, &frames);
                return Err("VMM: Out of physical frames for guarded kernel stack");
            }
        };
        if let Err(e) = map_kernel_page(virt, phys, flags) {
            let _ = pmm::free_frame(phys);
            free_guarded_kernel_stack(guard_virt, i, &frames);
            return Err(e);
        }
        frames.push(phys);
    }

    let stack_top = stack_base + (pages as u64) * PAGE_SIZE;
    Ok((guard_virt, stack_top, frames))
}

/// Unmaps a guarded kernel stack, returns its physical frames to PMM, and recycles its virtual slot.
pub fn free_guarded_kernel_stack(guard_virt: u64, mapped_pages: usize, frames: &[u64]) {
    if guard_virt < KERNEL_GUARD_STACK_POOL_BASE {
        return;
    }
    let stack_base = guard_virt + PAGE_SIZE;
    for i in 0..mapped_pages {
        let _ = unmap_kernel_page(stack_base + (i as u64) * PAGE_SIZE);
    }
    for &phys in frames {
        let _ = pmm::free_frame(phys);
    }
    let slot = (guard_virt - KERNEL_GUARD_STACK_POOL_BASE) / KERNEL_GUARD_STACK_STRIDE;
    let mut pool = GUARD_STACK_POOL.lock();
    pool.active_guards = pool.active_guards.saturating_sub(1);
    pool.free_slots.push(slot);
}

/// Maps a 4 KiB page directly in the master higher-half kernel PML4 (visible across all CR3s).
fn map_kernel_page(virt_addr: u64, phys_addr: u64, flags: u64) -> Result<(), &'static str> {
    let _guard = VMM_LOCK.lock();
    let pml4_idx = ((virt_addr >> 39) & 0x1FF) as usize;
    let pdpt_idx = ((virt_addr >> 30) & 0x1FF) as usize;
    let pd_idx = ((virt_addr >> 21) & 0x1FF) as usize;
    let pt_idx = ((virt_addr >> 12) & 0x1FF) as usize;

    unsafe {
        let pml4 = &mut *phys_to_table(kernel_pml4_phys());
        let pdpt = &mut *next_table_or_alloc(&mut pml4.entries[pml4_idx], flags)?;
        let pd = &mut *next_table_or_alloc(&mut pdpt.entries[pdpt_idx], flags)?;
        let pt = &mut *next_table_or_alloc(&mut pd.entries[pd_idx], flags)?;
        let effective_flags = sanitize_pte_flags(flags);
        pt.entries[pt_idx] = (phys_addr & PTE_ADDR_MASK) | effective_flags | PAGE_PRESENT;
    }
    flush_tlb_page(virt_addr);
    Ok(())
}

/// Unmaps a 4 KiB page directly from the master higher-half kernel PML4.
fn unmap_kernel_page(virt_addr: u64) -> Option<u64> {
    let _guard = VMM_LOCK.lock();
    let pml4_idx = ((virt_addr >> 39) & 0x1FF) as usize;
    let pdpt_idx = ((virt_addr >> 30) & 0x1FF) as usize;
    let pd_idx = ((virt_addr >> 21) & 0x1FF) as usize;
    let pt_idx = ((virt_addr >> 12) & 0x1FF) as usize;

    let phys = unsafe {
        let pml4 = &*phys_to_table(kernel_pml4_phys());
        let e4 = pml4.entries[pml4_idx];
        if (e4 & PAGE_PRESENT) == 0 {
            return None;
        }
        let pdpt = &*phys_to_table(e4 & PTE_ADDR_MASK);
        let e3 = pdpt.entries[pdpt_idx];
        if (e3 & PAGE_PRESENT) == 0 || (e3 & PAGE_HUGE) != 0 {
            return None;
        }
        let pd = &*phys_to_table(e3 & PTE_ADDR_MASK);
        let e2 = pd.entries[pd_idx];
        if (e2 & PAGE_PRESENT) == 0 || (e2 & PAGE_HUGE) != 0 {
            return None;
        }
        let pt = &mut *phys_to_table(e2 & PTE_ADDR_MASK);
        let e1 = pt.entries[pt_idx];
        if (e1 & PAGE_PRESENT) == 0 {
            return None;
        }
        pt.entries[pt_idx] = 0;
        e1 & PTE_ADDR_MASK
    };
    flush_tlb_page(virt_addr);
    Some(phys)
}

/// Maps a lower-half 4 KiB `virt_addr` to `phys_addr` inside `user_pml4_phys`, enforcing strict `W^X`.
pub fn map_user_page_in(
    user_pml4_phys: u64,
    virt_addr: u64,
    phys_addr: u64,
    flags: u64,
    owned_frames: &mut Vec<u64>,
) -> Result<(), &'static str> {
    const USER_LIMIT: u64 = 0x0000_8000_0000_0000;
    if virt_addr >= USER_LIMIT {
        return Err("VMM: User virtual page must reside in canonical lower half");
    }
    if (virt_addr & (PAGE_SIZE - 1)) != 0 || (phys_addr & (PAGE_SIZE - 1)) != 0 {
        return Err("VMM: Virtual and physical addresses must be 4 KiB aligned");
    }
    // Phase 20B Strict W^X policy: never map a Ring 3 page both Writable and Executable.
    if NX_ENABLED.load(Ordering::Relaxed)
        && (flags & PAGE_WRITABLE) != 0
        && (flags & PAGE_NO_EXECUTE) == 0
    {
        WX_VIOLATIONS.fetch_add(1, Ordering::Relaxed);
        return Err("VMM W^X violation: writable Ring 3 page must carry NX");
    }

    let _guard = VMM_LOCK.lock();
    let pml4_idx = ((virt_addr >> 39) & 0x1FF) as usize;
    let pdpt_idx = ((virt_addr >> 30) & 0x1FF) as usize;
    let pd_idx = ((virt_addr >> 21) & 0x1FF) as usize;
    let pt_idx = ((virt_addr >> 12) & 0x1FF) as usize;

    unsafe {
        let pml4 = &mut *phys_to_table(user_pml4_phys);
        let pdpt = &mut *next_user_table_or_alloc(&mut pml4.entries[pml4_idx], owned_frames)?;
        let pd = &mut *next_user_table_or_alloc(&mut pdpt.entries[pdpt_idx], owned_frames)?;
        let pt = &mut *next_user_table_or_alloc(&mut pd.entries[pd_idx], owned_frames)?;

        if (pt.entries[pt_idx] & PAGE_PRESENT) != 0 {
            return Err("VMM: Duplicate user page mapping in ELF segment");
        }
        let effective_flags = sanitize_pte_flags(flags);
        pt.entries[pt_idx] =
            (phys_addr & PTE_ADDR_MASK) | effective_flags | PAGE_PRESENT | PAGE_USER;
    }

    if active_pml4_phys() == user_pml4_phys {
        flush_tlb_page(virt_addr);
    }
    Ok(())
}

/// Unmaps a lower-half 4 KiB `virt_addr` inside `user_pml4_phys` and returns its former physical frame.
pub fn unmap_user_page_in(user_pml4_phys: u64, virt_addr: u64) -> Option<u64> {
    const USER_LIMIT: u64 = 0x0000_8000_0000_0000;
    if virt_addr >= USER_LIMIT || (virt_addr & (PAGE_SIZE - 1)) != 0 {
        return None;
    }

    let _guard = VMM_LOCK.lock();
    let pml4_idx = ((virt_addr >> 39) & 0x1FF) as usize;
    let pdpt_idx = ((virt_addr >> 30) & 0x1FF) as usize;
    let pd_idx = ((virt_addr >> 21) & 0x1FF) as usize;
    let pt_idx = ((virt_addr >> 12) & 0x1FF) as usize;

    let phys_frame = unsafe {
        let pml4 = &*phys_to_table(user_pml4_phys);
        let e4 = pml4.entries[pml4_idx];
        if (e4 & PAGE_PRESENT) == 0 {
            return None;
        }
        let pdpt = &*phys_to_table(e4 & PTE_ADDR_MASK);
        let e3 = pdpt.entries[pdpt_idx];
        if (e3 & PAGE_PRESENT) == 0 || (e3 & PAGE_HUGE) != 0 {
            return None;
        }
        let pd = &*phys_to_table(e3 & PTE_ADDR_MASK);
        let e2 = pd.entries[pd_idx];
        if (e2 & PAGE_PRESENT) == 0 || (e2 & PAGE_HUGE) != 0 {
            return None;
        }
        let pt = &mut *phys_to_table(e2 & PTE_ADDR_MASK);
        let e1 = pt.entries[pt_idx];
        if (e1 & PAGE_PRESENT) == 0 {
            return None;
        }
        pt.entries[pt_idx] = 0;
        e1 & PTE_ADDR_MASK
    };

    if active_pml4_phys() == user_pml4_phys {
        flush_tlb_page(virt_addr);
    }
    Some(phys_frame)
}
