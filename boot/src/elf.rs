//! # ELF64 Kernel Loader (`boot/src/elf.rs`)
//!
//! Minimal, from-scratch ELF64 parser and segment loader for `x86_64` kernels.
//! Allocates physical 4 KiB pages through UEFI Boot Services, copies `PT_LOAD`
//! file contents, and zeroes `.bss` ranges before virtual paging is enabled.

use crate::uefi::{is_error, EfiBootServices, ALLOCATE_ANY_PAGES, EFI_LOADER_DATA};

/// Expected ELF magic bytes (`\x7fELF`).
const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];

/// ELF class identifier for 64-bit objects (`ELFCLASS64`).
const ELF_CLASS_64: u8 = 2;

/// ELF endianness identifier for little-endian (`ELFDATA2LSB`).
const ELF_DATA_LSB: u8 = 1;

/// ELF object type for a static executable (`ET_EXEC`).
const ET_EXEC: u16 = 2;

/// ELF machine architecture identifier for AMD64/x86_64 (`EM_X86_64`).
const EM_X86_64: u16 = 62;

/// Program header type indicating a loadable memory segment (`PT_LOAD`).
const PT_LOAD: u32 = 1;

/// Segment permission bit: executable (`PF_X`).
pub const PF_X: u32 = 1;

/// Segment permission bit: writable (`PF_W`).
pub const PF_W: u32 = 2;

/// Maximum number of loadable `PT_LOAD` segments supported in the kernel ELF.
pub const MAX_KERNEL_SEGMENTS: usize = 16;

/// Size of an x86_64 memory page in bytes (4 KiB).
const PAGE_SIZE: u64 = 4096;

/// Raw ELF64 file header (`Elf64_Ehdr`).
#[repr(C)]
#[derive(Clone, Copy)]
struct Elf64Ehdr {
    e_ident: [u8; 16],
    e_type: u16,
    e_machine: u16,
    e_version: u32,
    e_entry: u64,
    e_phoff: u64,
    e_shoff: u64,
    e_flags: u32,
    e_ehsize: u16,
    e_phentsize: u16,
    e_phnum: u16,
    e_shentsize: u16,
    e_shnum: u16,
    e_shstrndx: u16,
}

/// Raw ELF64 program header (`Elf64_Phdr`).
#[repr(C)]
#[derive(Clone, Copy)]
struct Elf64Phdr {
    p_type: u32,
    p_flags: u32,
    p_offset: u64,
    p_vaddr: u64,
    p_paddr: u64,
    p_filesz: u64,
    p_memsz: u64,
    p_align: u64,
}

/// Describes one loaded `PT_LOAD` segment and its backing physical pages.
#[derive(Clone, Copy, Default)]
pub struct LoadedSegment {
    /// Page-aligned virtual start address in the kernel address space.
    pub virt_start: u64,
    /// Page-aligned physical start address allocated via UEFI.
    pub phys_start: u64,
    /// Number of contiguous 4 KiB pages backing this segment.
    pub num_pages: usize,
    /// Original ELF `p_flags` (`PF_X`, `PF_W`, `PF_R`).
    pub flags: u32,
}

/// Result of parsing and loading the kernel ELF64 image into physical memory.
pub struct LoadedKernel {
    /// Virtual address of `kernel_main`.
    pub entry_point: u64,
    /// Array of loaded `PT_LOAD` segments to map into the kernel page tables.
    pub segments: [LoadedSegment; MAX_KERNEL_SEGMENTS],
    /// Number of valid entries inside `segments`.
    pub segment_count: usize,
}

/// Parses an ELF64 byte buffer and loads its `PT_LOAD` segments into UEFI-allocated pages.
///
/// # Safety
/// `boot_services` must point to a valid `EfiBootServices` table prior to `ExitBootServices`.
pub unsafe fn load_elf64(
    elf_bytes: &[u8],
    boot_services: &EfiBootServices,
) -> Result<LoadedKernel, &'static str> {
    if elf_bytes.len() < core::mem::size_of::<Elf64Ehdr>() {
        return Err("ELF buffer smaller than header");
    }

    // Read ELF header safely as an unaligned copy.
    let ehdr = core::ptr::read_unaligned(elf_bytes.as_ptr() as *const Elf64Ehdr);

    if ehdr.e_ident[0..4] != ELF_MAGIC {
        return Err("Invalid ELF magic");
    }
    if ehdr.e_ident[4] != ELF_CLASS_64 || ehdr.e_ident[5] != ELF_DATA_LSB {
        return Err("Unsupported ELF class or endianness");
    }
    if ehdr.e_type != ET_EXEC || ehdr.e_machine != EM_X86_64 {
        return Err("Unsupported ELF type or machine (expected x86_64 ET_EXEC)");
    }

    let ph_size = core::mem::size_of::<Elf64Phdr>();
    if (ehdr.e_phentsize as usize) < ph_size {
        return Err("Invalid ELF program header entry size");
    }

    let mut segments = [LoadedSegment::default(); MAX_KERNEL_SEGMENTS];
    let mut segment_count = 0usize;

    for i in 0..(ehdr.e_phnum as usize) {
        let ph_offset = ehdr.e_phoff as usize + i * (ehdr.e_phentsize as usize);
        if ph_offset + ph_size > elf_bytes.len() {
            return Err("ELF program header out of bounds");
        }

        let phdr = core::ptr::read_unaligned(elf_bytes.as_ptr().add(ph_offset) as *const Elf64Phdr);
        if phdr.p_type != PT_LOAD || phdr.p_memsz == 0 {
            continue;
        }
        if phdr.p_filesz > phdr.p_memsz {
            return Err("ELF segment p_filesz exceeds p_memsz");
        }
        if segment_count >= MAX_KERNEL_SEGMENTS {
            return Err("Too many PT_LOAD segments in kernel ELF");
        }

        let file_start = phdr.p_offset as usize;
        let file_end = file_start
            .checked_add(phdr.p_filesz as usize)
            .ok_or("ELF segment file range overflow")?;
        if file_end > elf_bytes.len() {
            return Err("ELF segment exceeds file length");
        }

        // Align virtual span outward to 4 KiB page boundaries.
        let page_offset = phdr.p_vaddr & (PAGE_SIZE - 1);
        let virt_start = phdr.p_vaddr & !(PAGE_SIZE - 1);
        let virt_end = (phdr.p_vaddr + phdr.p_memsz + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);
        let num_pages = ((virt_end - virt_start) / PAGE_SIZE) as usize;

        // Allocate backing physical pages using UEFI Boot Services.
        let mut phys_start: u64 = 0;
        let status = (boot_services.allocate_pages)(
            ALLOCATE_ANY_PAGES,
            EFI_LOADER_DATA,
            num_pages,
            &mut phys_start,
        );
        if is_error(status) {
            return Err("UEFI AllocatePages failed for kernel segment");
        }

        // Zero entire allocated span (this also zeroes .bss).
        core::ptr::write_bytes(phys_start as *mut u8, 0, num_pages * (PAGE_SIZE as usize));

        // Copy initialized segment bytes into the allocated physical pages.
        if phdr.p_filesz > 0 {
            core::ptr::copy_nonoverlapping(
                elf_bytes.as_ptr().add(file_start),
                (phys_start + page_offset) as *mut u8,
                phdr.p_filesz as usize,
            );
        }

        segments[segment_count] = LoadedSegment {
            virt_start,
            phys_start,
            num_pages,
            flags: phdr.p_flags,
        };
        segment_count += 1;
    }

    if segment_count == 0 {
        return Err("No PT_LOAD segments found in kernel ELF");
    }

    Ok(LoadedKernel {
        entry_point: ehdr.e_entry,
        segments,
        segment_count,
    })
}
