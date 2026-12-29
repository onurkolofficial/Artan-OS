//! # Ring 3 User-Space ELF64 Loader (`kernel/src/task/elf_loader.rs`)
//!
//! Reads standalone `x86_64` ELF64 executables from Artan OS's unified VFS
//! (such as `/System/Apps/*.elf` and `/Artan/Apps/*.elf`), constructs an
//! isolated per-process `PML4` address space (`CR3`), loads `PT_LOAD` segments
//! with page-level `R/W/X` permissions, sets up a `32 KiB` non-executable user
//! stack with command-line arguments `(arg_ptr, arg_len)` in `(rdi, rsi)`, and
//! schedules the process for `Ring 3` execution.

use alloc::vec::Vec;

use artan_shared::HHDM_OFFSET;

use crate::crypto::rng;
use crate::fs;
use crate::memory::{
    pmm,
    vmm::{self, PAGE_NO_EXECUTE, PAGE_PRESENT, PAGE_SIZE, PAGE_USER, PAGE_WRITABLE},
};
use crate::security::AppCapabilities;
use crate::task::{register_user_process_hardened, register_user_process_paused};

/// Expected ELF64 magic header (`\x7fELF`).
const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
const ELF_CLASS_64: u8 = 2;
const ELF_DATA_LSB: u8 = 1;
const ET_EXEC: u16 = 2;
const EM_X86_64: u16 = 62;
const PT_LOAD: u32 = 1;

const PF_X: u32 = 1;
const PF_W: u32 = 2;

/// Minimum allowed user virtual load address (`1 MiB`, leaving null/low guard unmapped).
const MIN_USER_VIRT: u64 = 0x0000_0000_0010_0000;

/// Maximum allowed user segment virtual address (`< 128 TiB` lower-half limit).
const MAX_USER_SEG_VIRT: u64 = 0x0000_7FFF_0000_0000;

/// Top virtual address of each Ring 3 process's dedicated user stack.
const USER_STACK_TOP: u64 = 0x0000_7FFF_FFFF_0000;

/// Number of 4 KiB pages allocated for each Ring 3 ELF process stack (`64 KiB`).
const USER_STACK_PAGES: u64 = 16;

/// Maximum command-line argument string bytes copied onto the new process stack.
const MAX_CMDLINE_LEN: usize = 256;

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

/// Frees all physical frames accumulated during a failed ELF load attempt.
fn rollback_frames(frames: &[u64]) {
    for &phys in frames {
        let _ = pmm::free_frame(phys);
    }
}

/// Loads a Ring 3 ELF64 executable from `vfs_path` with `cmdline_args` and schedules it.
///
/// Returns `(pid, entry_virt)` on success.
pub fn spawn_elf_from_vfs(
    vfs_path: &str,
    cmdline_args: &str,
) -> Result<(u64, u64), &'static str> {
    let elf_bytes = fs::read_file(vfs_path)?;
    spawn_elf_from_bytes(vfs_path, &elf_bytes, cmdline_args)
}

/// Parses an ELF64 image buffer, builds an isolated Ring 3 address space, and registers the process.
pub fn spawn_elf_from_bytes(
    proc_name: &str,
    elf_bytes: &[u8],
    cmdline_args: &str,
) -> Result<(u64, u64), &'static str> {
    let short_name = proc_name.rsplit('/').next().unwrap_or(proc_name);
    let exec_path = if proc_name.starts_with('/') {
        proc_name
    } else {
        ""
    };
    spawn_elf_from_bytes_with_exec(short_name, exec_path, elf_bytes, cmdline_args)
}

/// Parses an ELF64 image buffer with explicit `short_name` and `exec_path` (unrestricted legacy helper).
pub fn spawn_elf_from_bytes_with_exec(
    short_name: &str,
    exec_path: &str,
    elf_bytes: &[u8],
    cmdline_args: &str,
) -> Result<(u64, u64), &'static str> {
    spawn_elf_from_bytes_sandboxed(
        short_name,
        "",
        exec_path,
        elf_bytes,
        cmdline_args,
        AppCapabilities::ALL,
    )
}

/// Parses an ELF64 image buffer with Phase 20B manifest capability sandboxing, ASLR,
/// strict `W^X` segment validation, and unmapped user-stack guard pages.
pub fn spawn_elf_from_bytes_sandboxed(
    short_name: &str,
    app_id: &str,
    exec_path: &str,
    elf_bytes: &[u8],
    cmdline_args: &str,
    caps: AppCapabilities,
) -> Result<(u64, u64), &'static str> {
    spawn_elf_from_bytes_sandboxed_inner(
        short_name,
        app_id,
        exec_path,
        elf_bytes,
        cmdline_args,
        caps,
        false,
    )
}

/// Parses an ELF64 image buffer and registers the Ring 3 process paused until the caller
/// finishes installing hardware grants/metadata and calls [`crate::task::mark_task_ready`].
pub fn spawn_elf_from_bytes_sandboxed_paused(
    short_name: &str,
    app_id: &str,
    exec_path: &str,
    elf_bytes: &[u8],
    cmdline_args: &str,
    caps: AppCapabilities,
) -> Result<(u64, u64), &'static str> {
    spawn_elf_from_bytes_sandboxed_inner(
        short_name,
        app_id,
        exec_path,
        elf_bytes,
        cmdline_args,
        caps,
        true,
    )
}

fn spawn_elf_from_bytes_sandboxed_inner(
    short_name: &str,
    app_id: &str,
    exec_path: &str,
    elf_bytes: &[u8],
    cmdline_args: &str,
    caps: AppCapabilities,
    start_paused: bool,
) -> Result<(u64, u64), &'static str> {
    if elf_bytes.len() < core::mem::size_of::<Elf64Ehdr>() {
        return Err("ELF64 file is smaller than header");
    }

    let ehdr = unsafe { core::ptr::read_unaligned(elf_bytes.as_ptr() as *const Elf64Ehdr) };
    if ehdr.e_ident[0..4] != ELF_MAGIC {
        return Err("Invalid ELF magic header");
    }
    if ehdr.e_ident[4] != ELF_CLASS_64 || ehdr.e_ident[5] != ELF_DATA_LSB {
        return Err("Unsupported ELF class or endianness");
    }
    if ehdr.e_type != ET_EXEC || ehdr.e_machine != EM_X86_64 {
        return Err("Expected static x86_64 ELF64 executable (ET_EXEC)");
    }
    if !(MIN_USER_VIRT..MAX_USER_SEG_VIRT).contains(&ehdr.e_entry) {
        return Err("ELF entry point lies outside Ring 3 user virtual range");
    }

    let ph_size = core::mem::size_of::<Elf64Phdr>();
    if (ehdr.e_phentsize as usize) < ph_size {
        return Err("Invalid ELF program header entry size");
    }

    let mut owned_frames: Vec<u64> = Vec::new();
    let user_cr3 = match vmm::create_user_address_space(&mut owned_frames) {
        Ok(cr3) => cr3,
        Err(e) => {
            rollback_frames(&owned_frames);
            return Err(e);
        }
    };

    // Track `(virt_page, phys_frame)` pairs mapped inside `user_cr3` so adjacent segments can share boundary pages.
    let mut page_lookup: Vec<(u64, u64)> = Vec::new();
    let mut loaded_any = false;

    for i in 0..(ehdr.e_phnum as usize) {
        let ph_off = ehdr.e_phoff as usize + i * (ehdr.e_phentsize as usize);
        if ph_off + ph_size > elf_bytes.len() {
            rollback_frames(&owned_frames);
            return Err("ELF program header table exceeds file size");
        }

        let phdr =
            unsafe { core::ptr::read_unaligned(elf_bytes.as_ptr().add(ph_off) as *const Elf64Phdr) };
        if phdr.p_type != PT_LOAD || phdr.p_memsz == 0 {
            continue;
        }
        if phdr.p_filesz > phdr.p_memsz {
            rollback_frames(&owned_frames);
            return Err("ELF segment p_filesz exceeds p_memsz");
        }

        let seg_end = match phdr.p_vaddr.checked_add(phdr.p_memsz) {
            Some(end) if phdr.p_vaddr >= MIN_USER_VIRT && end <= MAX_USER_SEG_VIRT => end,
            _ => {
                rollback_frames(&owned_frames);
                return Err("ELF segment virtual address outside user space");
            }
        };

        let file_start = phdr.p_offset as usize;
        let file_end = match file_start.checked_add(phdr.p_filesz as usize) {
            Some(end) if end <= elf_bytes.len() => end,
            _ => {
                rollback_frames(&owned_frames);
                return Err("ELF segment file range out of bounds");
            }
        };

        // Phase 20B Strict W^X: reject any ELF segment marked simultaneously Writable & Executable.
        if (phdr.p_flags & (PF_W | PF_X)) == (PF_W | PF_X) {
            rollback_frames(&owned_frames);
            return Err("ELF W^X violation: segment is both writable and executable");
        }

        let mut flags = PAGE_PRESENT | PAGE_USER;
        if (phdr.p_flags & PF_W) != 0 {
            flags |= PAGE_WRITABLE;
        }
        if (phdr.p_flags & PF_X) == 0 {
            flags |= PAGE_NO_EXECUTE;
        }

        let first_page = phdr.p_vaddr & !(PAGE_SIZE - 1);
        let last_page = (seg_end + PAGE_SIZE - 1) & !(PAGE_SIZE - 1);

        let mut vpage = first_page;
        while vpage < last_page {
            if !page_lookup.iter().any(|&(vp, _)| vp == vpage) {
                let phys = match pmm::alloc_frame_zeroed() {
                    Some(f) => f,
                    None => {
                        rollback_frames(&owned_frames);
                        return Err("Out of physical frames loading ELF segment");
                    }
                };
                owned_frames.push(phys);
                if let Err(e) = vmm::map_user_page_in(user_cr3, vpage, phys, flags, &mut owned_frames)
                {
                    rollback_frames(&owned_frames);
                    return Err(e);
                }
                page_lookup.push((vpage, phys));
            }
            vpage += PAGE_SIZE;
        }

        // Copy initialized segment bytes (`p_filesz`) across backing physical pages via HHDM.
        let src_slice = &elf_bytes[file_start..file_end];
        let mut copied = 0usize;
        while copied < src_slice.len() {
            let curr_virt = phdr.p_vaddr + (copied as u64);
            let curr_page = curr_virt & !(PAGE_SIZE - 1);
            let in_page_off = (curr_virt & (PAGE_SIZE - 1)) as usize;
            let chunk = (src_slice.len() - copied).min((PAGE_SIZE as usize) - in_page_off);

            let Some(phys_frame) = page_lookup
                .iter()
                .find(|&&(vp, _)| vp == curr_page)
                .map(|&(_, pf)| pf)
            else {
                rollback_frames(&owned_frames);
                return Err("ELF64: Missing mapped segment page in lookup");
            };

            unsafe {
                let dst_ptr = (HHDM_OFFSET + phys_frame + (in_page_off as u64)) as *mut u8;
                core::ptr::copy_nonoverlapping(src_slice.as_ptr().add(copied), dst_ptr, chunk);
            }
            copied += chunk;
        }

        loaded_any = true;
    }

    if !loaded_any {
        rollback_frames(&owned_frames);
        return Err("ELF64 executable has no PT_LOAD segments");
    }

    // Phase 20B ASLR: randomize user stack top within a 16 MiB (4096-page) window
    // and keep `stack_base - PAGE_SIZE` permanently UNMAPPED as a hardware stack guard page!
    let stack_aslr_pages = rng::next_u64() & 0x0FFF;
    let stack_top = USER_STACK_TOP - stack_aslr_pages * PAGE_SIZE;
    let stack_base = stack_top - USER_STACK_PAGES * PAGE_SIZE;
    let user_stack_guard = stack_base - PAGE_SIZE;
    let stack_flags = PAGE_PRESENT | PAGE_WRITABLE | PAGE_USER | PAGE_NO_EXECUTE;
    let mut top_stack_phys: u64 = 0;

    for p in 0..USER_STACK_PAGES {
        let virt = stack_base + p * PAGE_SIZE;
        let phys = match pmm::alloc_frame_zeroed() {
            Some(f) => f,
            None => {
                rollback_frames(&owned_frames);
                return Err("Out of physical frames for Ring 3 ELF stack");
            }
        };
        owned_frames.push(phys);
        if let Err(e) = vmm::map_user_page_in(user_cr3, virt, phys, stack_flags, &mut owned_frames)
        {
            rollback_frames(&owned_frames);
            return Err(e);
        }
        if p == USER_STACK_PAGES - 1 {
            top_stack_phys = phys;
        }
    }

    // Copy command-line arguments into the top 512 bytes of the highest user stack page.
    let arg_bytes = cmdline_args.as_bytes();
    let arg_len = arg_bytes.len().min(MAX_CMDLINE_LEN);
    let arg_virt = stack_top - 512;
    let arg_offset_in_top_page = (PAGE_SIZE as usize) - 512;
    if arg_len > 0 {
        unsafe {
            let dst = (HHDM_OFFSET + top_stack_phys + (arg_offset_in_top_page as u64)) as *mut u8;
            core::ptr::copy_nonoverlapping(arg_bytes.as_ptr(), dst, arg_len);
        }
    }

    // Align initial user RSP below the argument area (`rsp % 16 == 8` per SysV64 entry).
    let initial_user_rsp = ((arg_virt - 16) & !0xFu64) - 8;

    let pid = if start_paused {
        register_user_process_paused(
            short_name,
            app_id,
            exec_path,
            cmdline_args,
            ehdr.e_entry,
            initial_user_rsp,
            stack_top,
            user_stack_guard,
            arg_virt,
            arg_len as u64,
            user_cr3,
            owned_frames,
            caps,
        )
    } else {
        register_user_process_hardened(
            short_name,
            app_id,
            exec_path,
            cmdline_args,
            ehdr.e_entry,
            initial_user_rsp,
            stack_top,
            user_stack_guard,
            arg_virt,
            arg_len as u64,
            user_cr3,
            owned_frames,
            caps,
        )
    };

    Ok((pid, ehdr.e_entry))
}
