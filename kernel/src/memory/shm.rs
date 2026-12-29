//! # Shared Memory Subsystem (`kernel/src/memory/shm.rs`)
//!
//! Manages kernel-allocated physical frame pools shared between Ring 3 GUI
//! applications and the Ring 0 Artan UI Window Server (`Compositor`).
//!
//! ## Safety & Zero-Leak Guarantees
//! - Each `ShmRegion` owns its backing 4 KiB physical frames exclusively inside
//!   `SHM_TABLE` (never duplicated into `Task::owned_frames`), preventing double-free.
//! - Kernel reads pixels directly through the HHDM (`HHDM_OFFSET + frame_phys`)
//!   with zero `CR3` switch overhead.
//! - When a Ring 3 process exits or crashes, [`cleanup_for_pid`] marks all its
//!   regions as owner-dead and frees frames immediately once any active window
//!   releases its kernel-side reference (zero leaks, zero use-after-free!).

use alloc::vec::Vec;

use artan_shared::HHDM_OFFSET;

use crate::memory::{pmm, vmm::PAGE_SIZE};
use crate::serial_println;
use crate::sync::IrqSpinLock;

/// Maximum size of a single Ring 3 SHM allocation (`12 MiB`, comfortably holds 1920x1080x4 ARGB).
pub const MAX_SHM_BYTES: usize = 12 * 1024 * 1024;

/// Maximum concurrent active SHM regions across the system.
const MAX_SHM_REGIONS: usize = 64;

struct ShmRegion {
    id: u64,
    owner_pid: u64,
    size_bytes: usize,
    frames: Vec<u64>,
    mapped_vaddr: Option<u64>,
    owner_alive: bool,
    kernel_refs: u32,
}

struct ShmTable {
    regions: Vec<ShmRegion>,
    next_id: u64,
}

impl ShmTable {
    const fn new() -> Self {
        Self {
            regions: Vec::new(),
            next_id: 1,
        }
    }

    fn reclaim_unreferenced(&mut self, to_free: &mut Vec<u64>) {
        let mut i = 0usize;
        while i < self.regions.len() {
            let dead = !self.regions[i].owner_alive && self.regions[i].kernel_refs == 0;
            if dead {
                let mut reg = self.regions.remove(i);
                to_free.append(&mut reg.frames);
            } else {
                i += 1;
            }
        }
    }
}

static SHM_TABLE: IrqSpinLock<ShmTable> = IrqSpinLock::new(ShmTable::new());

fn free_frames(frames: Vec<u64>) {
    for phys in frames {
        let _ = pmm::free_frame(phys);
    }
}

/// Allocates a zeroed shared-memory region of `size_bytes` owned by `owner_pid`.
pub fn create(owner_pid: u64, size_bytes: usize) -> Result<u64, &'static str> {
    if size_bytes == 0 || size_bytes > MAX_SHM_BYTES {
        return Err("SHM: Invalid region size");
    }

    let page_count = (size_bytes + (PAGE_SIZE as usize) - 1) / (PAGE_SIZE as usize);
    let mut frames = Vec::with_capacity(page_count);
    for _ in 0..page_count {
        match pmm::alloc_frame_zeroed() {
            Some(phys) => frames.push(phys),
            None => {
                free_frames(frames);
                return Err("SHM: Out of physical frames");
            }
        }
    }

    let mut tbl = SHM_TABLE.lock();
    if tbl.regions.len() >= MAX_SHM_REGIONS {
        drop(tbl);
        free_frames(frames);
        return Err("SHM: Region table full");
    }

    let id = tbl.next_id;
    tbl.next_id += 1;
    tbl.regions.push(ShmRegion {
        id,
        owner_pid,
        size_bytes,
        frames,
        mapped_vaddr: None,
        owner_alive: true,
        kernel_refs: 0,
    });
    Ok(id)
}

/// Looks up the backing physical frames of `shm_id` for mapping into `caller_pid`.
/// Returns `(frames_copy, existing_mapped_vaddr)` if authorized.
pub fn begin_map(caller_pid: u64, shm_id: u64) -> Result<(Vec<u64>, Option<u64>), &'static str> {
    let tbl = SHM_TABLE.lock();
    let reg = tbl
        .regions
        .iter()
        .find(|r| r.id == shm_id && r.owner_pid == caller_pid && r.owner_alive)
        .ok_or("SHM: Region not found or unauthorized")?;
    Ok((reg.frames.clone(), reg.mapped_vaddr))
}

/// Records the user virtual base address where `shm_id` was mapped inside `caller_pid`.
pub fn finish_map(caller_pid: u64, shm_id: u64, user_vaddr: u64) {
    let mut tbl = SHM_TABLE.lock();
    if let Some(reg) = tbl
        .regions
        .iter_mut()
        .find(|r| r.id == shm_id && r.owner_pid == caller_pid)
    {
        reg.mapped_vaddr = Some(user_vaddr);
    }
}

/// Queries the owner's `(mapped_vaddr, page_count)` for `shm_id` WITHOUT freeing backing frames yet,
/// allowing callers to unmap Ring 3 PTEs strictly before physical frames return to the PMM.
pub fn lookup_owner_mapping(
    caller_pid: u64,
    shm_id: u64,
) -> Result<(Option<u64>, usize), &'static str> {
    let tbl = SHM_TABLE.lock();
    let reg = tbl
        .regions
        .iter()
        .find(|r| r.id == shm_id && r.owner_pid == caller_pid && r.owner_alive)
        .ok_or("SHM: Region not found")?;
    Ok((reg.mapped_vaddr, reg.frames.len()))
}

/// Releases the owner's handle on `shm_id` and returns `(mapped_vaddr, page_count)` for unmapping.
pub fn release_by_owner(caller_pid: u64, shm_id: u64) -> Result<(Option<u64>, usize), &'static str> {
    let mut to_free = Vec::new();
    let result = {
        let mut tbl = SHM_TABLE.lock();
        let reg = tbl
            .regions
            .iter_mut()
            .find(|r| r.id == shm_id && r.owner_pid == caller_pid && r.owner_alive)
            .ok_or("SHM: Region not found")?;
        let mapped = reg.mapped_vaddr.take();
        let pages = reg.frames.len();
        reg.owner_alive = false;
        tbl.reclaim_unreferenced(&mut to_free);
        (mapped, pages)
    };
    free_frames(to_free);
    Ok(result)
}

/// Acquires a kernel-side reference on `shm_id` (held by a `RemoteWindowApp` while attached).
pub fn retain_kernel(owner_pid: u64, shm_id: u64) -> bool {
    let mut tbl = SHM_TABLE.lock();
    if let Some(reg) = tbl
        .regions
        .iter_mut()
        .find(|r| r.id == shm_id && r.owner_pid == owner_pid && r.owner_alive)
    {
        reg.kernel_refs = reg.kernel_refs.saturating_add(1);
        true
    } else {
        false
    }
}

/// Releases a kernel-side reference on `shm_id` and frees backing frames if owner also exited.
pub fn release_kernel(shm_id: u64) {
    let mut to_free = Vec::new();
    {
        let mut tbl = SHM_TABLE.lock();
        if let Some(reg) = tbl.regions.iter_mut().find(|r| r.id == shm_id) {
            reg.kernel_refs = reg.kernel_refs.saturating_sub(1);
        }
        tbl.reclaim_unreferenced(&mut to_free);
    }
    free_frames(to_free);
}

/// Returns the total live SHM allocation in bytes currently owned by `pid`.
pub fn bytes_for_pid(pid: u64) -> usize {
    let tbl = SHM_TABLE.lock();
    tbl.regions
        .iter()
        .filter(|r| r.owner_pid == pid && r.owner_alive)
        .map(|r| r.size_bytes)
        .sum()
}

/// Marks all SHM regions owned by `pid` as owner-dead and frees any unreferenced ones immediately.
pub fn cleanup_for_pid(pid: u64) {
    let mut to_free = Vec::new();
    let mut marked = 0usize;
    {
        let mut tbl = SHM_TABLE.lock();
        for reg in tbl.regions.iter_mut() {
            if reg.owner_pid == pid && reg.owner_alive {
                reg.owner_alive = false;
                reg.mapped_vaddr = None;
                marked += 1;
            }
        }
        tbl.reclaim_unreferenced(&mut to_free);
    }
    if !to_free.is_empty() || marked > 0 {
        serial_println!(
            "[SHM] Cleanup PID={}: released {} region(s), freed {} frame(s).",
            pid,
            marked,
            to_free.len()
        );
    }
    free_frames(to_free);
}

/// Copies `pixel_count` `u32` ARGB pixels from `shm_id` into `dst` directly via HHDM.
///
/// Returns `true` on success.
pub fn copy_u32_pixels(shm_id: u64, dst: &mut [u32]) -> bool {
    let byte_len = dst.len().saturating_mul(4);
    if byte_len == 0 {
        return true;
    }

    let tbl = SHM_TABLE.lock();
    let Some(reg) = tbl.regions.iter().find(|r| r.id == shm_id) else {
        return false;
    };
    let copy_bytes = byte_len.min(reg.size_bytes);
    let dst_bytes = unsafe { core::slice::from_raw_parts_mut(dst.as_mut_ptr() as *mut u8, copy_bytes) };

    let mut copied = 0usize;
    let mut page_idx = 0usize;
    while copied < copy_bytes && page_idx < reg.frames.len() {
        let chunk = (copy_bytes - copied).min(PAGE_SIZE as usize);
        let src_ptr = (HHDM_OFFSET + reg.frames[page_idx]) as *const u8;
        unsafe {
            core::ptr::copy_nonoverlapping(src_ptr, dst_bytes.as_mut_ptr().add(copied), chunk);
        }
        copied += chunk;
        page_idx += 1;
    }
    true
}

/// Copies only the clamped `[rx..rx+rw, ry..ry+rh)` sub-rectangle of `u32` ARGB pixels from
/// `shm_id` into `dst` (stride `buf_w` pixels) directly via HHDM, avoiding full-surface copies.
pub fn copy_u32_rect(
    shm_id: u64,
    dst: &mut [u32],
    buf_w: u32,
    buf_h: u32,
    rx: u32,
    ry: u32,
    rw: u32,
    rh: u32,
) -> bool {
    let x0 = rx.min(buf_w);
    let y0 = ry.min(buf_h);
    let x1 = rx.saturating_add(rw).min(buf_w);
    let y1 = ry.saturating_add(rh).min(buf_h);
    if x1 <= x0 || y1 <= y0 {
        return true;
    }
    let bw = buf_w as usize;
    let bh = buf_h as usize;
    let cw = (x1 - x0) as usize;
    let ch = (y1 - y0) as usize;
    if x0 == 0 && y0 == 0 && cw == bw && ch == bh {
        return copy_u32_pixels(shm_id, dst);
    }
    let need = bw.saturating_mul(bh);
    if dst.len() < need {
        return false;
    }

    let tbl = SHM_TABLE.lock();
    let Some(reg) = tbl.regions.iter().find(|r| r.id == shm_id) else {
        return false;
    };
    let page_sz = PAGE_SIZE as usize;
    let dst_base = dst.as_mut_ptr() as *mut u8;
    let row_bytes = cw.saturating_mul(4);

    for y in (y0 as usize)..(y1 as usize) {
        let mut byte_off = y.saturating_mul(bw).saturating_add(x0 as usize).saturating_mul(4);
        let mut rem = row_bytes;
        while rem > 0 && byte_off < reg.size_bytes {
            let page_idx = byte_off / page_sz;
            if page_idx >= reg.frames.len() {
                break;
            }
            let page_off = byte_off % page_sz;
            let chunk = rem
                .min(page_sz - page_off)
                .min(reg.size_bytes - byte_off);
            let src_ptr = (HHDM_OFFSET + reg.frames[page_idx] + (page_off as u64)) as *const u8;
            unsafe {
                core::ptr::copy_nonoverlapping(src_ptr, dst_base.add(byte_off), chunk);
            }
            byte_off += chunk;
            rem -= chunk;
        }
    }
    true
}
