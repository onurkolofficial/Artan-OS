//! # 4-Level x86_64 Page Table Builder (`boot/src/paging.rs`)
//!
//! Constructs fresh `PML4 -> PDPT -> PD -> PT` paging structures prior to
//! `ExitBootServices`, enabling:
//! 1. Low identity mapping so the bootloader trampoline continues executing after `CR3` load.
//! 2. Higher-half direct physical map (HHDM) at `artan_shared::HHDM_OFFSET`.
//! 3. Explicit mapping of the GOP framebuffer in HHDM space.
//! 4. 4 KiB page mappings for higher-half kernel ELF segments and the kernel stack.

use artan_shared::HHDM_OFFSET;

use crate::elf::{LoadedKernel, PF_W, PF_X};
use crate::uefi::{is_error, EfiBootServices, ALLOCATE_ANY_PAGES, EFI_LOADER_DATA};

/// Page table entry flag: entry is present in memory.
const PAGE_PRESENT: u64 = 1 << 0;
/// Page table entry flag: page is writable.
const PAGE_WRITABLE: u64 = 1 << 1;
/// Page table entry flag: 2 MiB huge page (valid in PD entries).
const PAGE_HUGE: u64 = 1 << 7;
/// Page table entry flag: disable instruction execution (`NX` bit, requires `EFER.NXE`).
const PAGE_NO_EXECUTE: u64 = 1 << 63;

/// Mask extracting the 4 KiB-aligned physical frame address from an entry.
const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;

/// Size of a standard 4 KiB page.
pub const PAGE_4K: u64 = 4096;

/// Size of a 2 MiB huge page.
const PAGE_2M: u64 = 2 * 1024 * 1024;

/// Number of pages allocated for the initial higher-half kernel stack (64 KiB).
pub const KERNEL_STACK_PAGES: usize = 16;

/// Base virtual address for the kernel stack (preceded by an unmapped 4 KiB guard page).
pub const KERNEL_STACK_VIRT_BASE: u64 = 0xFFFF_FFFF_9000_1000;

/// Top virtual address of the initial kernel stack (grows downward).
pub const KERNEL_STACK_TOP: u64 = KERNEL_STACK_VIRT_BASE + (KERNEL_STACK_PAGES as u64) * PAGE_4K;

/// Hardware 512-entry x86_64 page table aligned to 4 KiB.
#[repr(C, align(4096))]
struct PageTable {
    entries: [u64; 512],
}

/// Allocates a single zeroed 4 KiB page table frame via UEFI Boot Services.
unsafe fn alloc_table(boot_services: &EfiBootServices) -> Result<*mut PageTable, &'static str> {
    let mut phys: u64 = 0;
    let status =
        (boot_services.allocate_pages)(ALLOCATE_ANY_PAGES, EFI_LOADER_DATA, 1, &mut phys);
    if is_error(status) {
        return Err("Failed to allocate page table frame");
    }
    core::ptr::write_bytes(phys as *mut u8, 0, PAGE_4K as usize);
    Ok(phys as *mut PageTable)
}

/// Returns or creates the child page table referenced by `entry`.
unsafe fn get_or_create_table(
    entry: &mut u64,
    boot_services: &EfiBootServices,
) -> Result<*mut PageTable, &'static str> {
    if (*entry & PAGE_PRESENT) != 0 {
        let addr = *entry & ADDR_MASK;
        return Ok(addr as *mut PageTable);
    }

    let child = alloc_table(boot_services)?;
    *entry = (child as u64) | PAGE_PRESENT | PAGE_WRITABLE;
    Ok(child)
}

/// Maps a single 4 KiB virtual page `virt` to physical frame `phys` with `flags`.
unsafe fn map_4k(
    pml4: *mut PageTable,
    virt: u64,
    phys: u64,
    flags: u64,
    boot_services: &EfiBootServices,
) -> Result<(), &'static str> {
    let pml4_idx = ((virt >> 39) & 0x1FF) as usize;
    let pdpt_idx = ((virt >> 30) & 0x1FF) as usize;
    let pd_idx = ((virt >> 21) & 0x1FF) as usize;
    let pt_idx = ((virt >> 12) & 0x1FF) as usize;

    let pdpt = get_or_create_table(&mut (*pml4).entries[pml4_idx], boot_services)?;
    let pd = get_or_create_table(&mut (*pdpt).entries[pdpt_idx], boot_services)?;
    let pt = get_or_create_table(&mut (*pd).entries[pd_idx], boot_services)?;

    (*pt).entries[pt_idx] = (phys & ADDR_MASK) | flags | PAGE_PRESENT;
    Ok(())
}

/// Maps a single 2 MiB-aligned virtual page `virt` to physical address `phys`.
unsafe fn map_2m(
    pml4: *mut PageTable,
    virt: u64,
    phys: u64,
    flags: u64,
    boot_services: &EfiBootServices,
) -> Result<(), &'static str> {
    let pml4_idx = ((virt >> 39) & 0x1FF) as usize;
    let pdpt_idx = ((virt >> 30) & 0x1FF) as usize;
    let pd_idx = ((virt >> 21) & 0x1FF) as usize;

    let pdpt = get_or_create_table(&mut (*pml4).entries[pml4_idx], boot_services)?;
    let pd = get_or_create_table(&mut (*pdpt).entries[pdpt_idx], boot_services)?;

    (*pd).entries[pd_idx] = (phys & !((PAGE_2M) - 1)) | flags | PAGE_PRESENT | PAGE_HUGE;
    Ok(())
}

/// Checks CPUID extended feature flags for hardware NX bit support (`EDX bit 20`).
pub fn cpu_supports_nx() -> bool {
    let edx: u32;
    unsafe {
        core::arch::asm!(
            "push rbx",
            "mov eax, 0x80000001",
            "cpuid",
            "pop rbx",
            out("edx") edx,
            out("eax") _,
            out("ecx") _,
            options(nomem, preserves_flags)
        );
    }
    (edx & (1 << 20)) != 0
}

/// Enables the `NXE` bit (bit 11) in `IA32_EFER` MSR if the CPU supports it.
///
/// Must be called before loading a `CR3` whose page entries set `PAGE_NO_EXECUTE`.
pub unsafe fn enable_nx_if_supported() -> bool {
    if !cpu_supports_nx() {
        return false;
    }

    let low: u32;
    let high: u32;
    core::arch::asm!(
        "rdmsr",
        in("ecx") 0xC000_0080u32,
        out("eax") low,
        out("edx") high,
        options(nomem, nostack, preserves_flags)
    );
    let new_low = low | (1 << 11);
    core::arch::asm!(
        "wrmsr",
        in("ecx") 0xC000_0080u32,
        in("eax") new_low,
        in("edx") high,
        options(nomem, nostack, preserves_flags)
    );
    true
}

/// Builds the complete initial kernel address space and returns the physical `PML4` address.
///
/// # Parameters
/// - `kernel`: Loaded kernel ELF segments.
/// - `stack_phys`: Physical base of the allocated kernel stack (`KERNEL_STACK_PAGES` pages).
/// - `max_phys_addr`: Highest physical RAM address discovered in the UEFI memory map.
/// - `fb_phys`: Physical base address of the GOP framebuffer (or `0` if unavailable).
/// - `fb_size`: Framebuffer byte length.
/// - `nx_enabled`: Whether `IA32_EFER.NXE` has been enabled on the CPU.
///
/// # Safety
/// Must be called while UEFI Boot Services are active.
pub unsafe fn build_kernel_page_tables(
    kernel: &LoadedKernel,
    stack_phys: u64,
    max_phys_addr: u64,
    fb_phys: u64,
    fb_size: usize,
    nx_enabled: bool,
    boot_services: &EfiBootServices,
) -> Result<u64, &'static str> {
    let pml4 = alloc_table(boot_services)?;

    // Always cover at least 4 GiB so UEFI boot code/stack/tables stay mapped during trampoline.
    let four_gib: u64 = 4 * 1024 * 1024 * 1024;
    let map_limit = if max_phys_addr > four_gib {
        (max_phys_addr + PAGE_2M - 1) & !(PAGE_2M - 1)
    } else {
        four_gib
    };

    // 1. Identity-map [0, map_limit) and HHDM-map [HHDM_OFFSET, HHDM_OFFSET + map_limit).
    let mut phys = 0u64;
    while phys < map_limit {
        map_2m(pml4, phys, phys, PAGE_WRITABLE, boot_services)?;
        map_2m(pml4, HHDM_OFFSET + phys, phys, PAGE_WRITABLE, boot_services)?;
        phys += PAGE_2M;
    }

    // 2. Explicitly map any GOP framebuffer pages above `map_limit` in HHDM space
    //    (regions below `map_limit` are already covered by the 2 MiB HHDM pages above).
    if fb_phys != 0 && fb_size > 0 {
        let fb_start = fb_phys & !(PAGE_4K - 1);
        let fb_end = (fb_phys + (fb_size as u64) + PAGE_4K - 1) & !(PAGE_4K - 1);
        let nx_flag = if nx_enabled { PAGE_NO_EXECUTE } else { 0 };
        let mut p = if fb_start < map_limit { map_limit } else { fb_start };
        while p < fb_end {
            map_4k(
                pml4,
                HHDM_OFFSET + p,
                p,
                PAGE_WRITABLE | nx_flag,
                boot_services,
            )?;
            p += PAGE_4K;
        }
    }

    // 3. Map higher-half kernel ELF segments at 4 KiB granularity.
    for i in 0..kernel.segment_count {
        let seg = &kernel.segments[i];
        let mut flags = 0u64;
        if (seg.flags & PF_W) != 0 {
            flags |= PAGE_WRITABLE;
        }
        if nx_enabled && (seg.flags & PF_X) == 0 {
            flags |= PAGE_NO_EXECUTE;
        }

        for page_idx in 0..seg.num_pages {
            let offset = (page_idx as u64) * PAGE_4K;
            map_4k(
                pml4,
                seg.virt_start + offset,
                seg.phys_start + offset,
                flags,
                boot_services,
            )?;
        }
    }

    // 4. Map the dedicated higher-half kernel stack (leaving a 4 KiB unmapped guard below).
    let stack_nx = if nx_enabled { PAGE_NO_EXECUTE } else { 0 };
    for page_idx in 0..KERNEL_STACK_PAGES {
        let offset = (page_idx as u64) * PAGE_4K;
        map_4k(
            pml4,
            KERNEL_STACK_VIRT_BASE + offset,
            stack_phys + offset,
            PAGE_WRITABLE | stack_nx,
            boot_services,
        )?;
    }

    Ok(pml4 as u64)
}
