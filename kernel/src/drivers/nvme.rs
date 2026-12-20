//! # PCIe NVMe 1.x Block Device Driver (`kernel/src/drivers/nvme.rs`)
//!
//! Full Phase 16C bare-metal NVM Express (NVMe 1.0–1.4+) block device driver:
//! - Discovers PCIe NVMe controllers (`01:08:02`), enables Bus Master DMA & MMIO,
//!   and maps BAR0 (`16 KiB` covering controller registers and SQ/CQ Doorbells).
//! - Cleanly resets the controller (`CC.EN = 0 -> CSTS.RDY = 0`), allocates
//!   physically contiguous 4 KiB Admin (`ASQ`/`ACQ`) and I/O (`IOSQ`/`IOCQ`)
//!   submission/completion queues + DMA bounce buffer via `pmm::alloc_frame_zeroed()`.
//! - Executes Admin `Identify Controller (CNS=1)`, `Identify Namespace 1 (CNS=0)`,
//!   `Create I/O Completion Queue (0x05)`, and `Create I/O Submission Queue (0x01)`.
//! - Exposes full 512-byte sector `read_sectors`, `write_sectors`, and `flush`
//!   backed by hardware NVM `Read (0x02)`, `Write (0x01)`, and `Flush (0x00)`
//!   commands (with automatic support for both 512 B and 4096 B native LBAs).

use alloc::format;
use alloc::string::String;
use core::ptr;
use core::sync::atomic::{fence, Ordering};

use artan_shared::HHDM_OFFSET;

use crate::drivers::ahci::SECTOR_SIZE;
use crate::drivers::pci::{self, PCI_CLASS_STORAGE};
use crate::memory::{pmm, vmm};
use crate::serial_println;
use crate::sync::IrqSpinLock;

/// Admin & I/O Queue depth (`64` entries fits comfortably in 1× 4 KiB page for SQ & CQ).
const QUEUE_DEPTH: u16 = 64;

/// NVMe Controller MMIO register offsets.
const REG_CAP: usize = 0x0000;
const REG_VS: usize = 0x0008;
const REG_INTMS: usize = 0x000C;
const REG_CC: usize = 0x0014;
const REG_CSTS: usize = 0x001C;
const REG_AQA: usize = 0x0024;
const REG_ASQ: usize = 0x0028;
const REG_ACQ: usize = 0x0030;
const REG_DOORBELL_BASE: usize = 0x1000;

/// Admin Command Opcodes.
const ADMIN_CMD_CREATE_IOSQ: u8 = 0x01;
const ADMIN_CMD_CREATE_IOCQ: u8 = 0x05;
const ADMIN_CMD_IDENTIFY: u8 = 0x06;

/// NVM I/O Command Opcodes.
const NVM_CMD_FLUSH: u8 = 0x00;
const NVM_CMD_WRITE: u8 = 0x01;
const NVM_CMD_READ: u8 = 0x02;

/// Architectural 64-byte NVMe Submission Queue Entry (`SQE`).
#[repr(C, align(64))]
#[derive(Clone, Copy, Default)]
struct NvmeSqe {
    cdw0: u32,
    nsid: u32,
    rsvd2: u64,
    mptr: u64,
    prp1: u64,
    prp2: u64,
    cdw10: u32,
    cdw11: u32,
    cdw12: u32,
    cdw13: u32,
    cdw14: u32,
    cdw15: u32,
}

/// Architectural 16-byte NVMe Completion Queue Entry (`CQE`).
#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct NvmeCqe {
    dw0: u32,
    dw1: u32,
    sq_head: u16,
    sq_id: u16,
    cid: u16,
    status: u16,
}

/// Public metadata for an active initialized PCIe NVMe namespace.
#[derive(Debug, Clone)]
pub struct NvmeDiskInfo {
    pub pci_addr: String,
    pub vendor_id: u16,
    pub device_id: u16,
    pub version: (u16, u8),
    pub model: String,
    pub serial: String,
    pub nsid: u32,
    pub block_size: u32,
    pub total_blocks: u64,
    /// Total capacity expressed in 512-byte logical sectors.
    pub total_sectors_512: u64,
}

/// Cumulative NVMe block I/O statistics since boot.
#[derive(Debug, Clone, Copy, Default)]
pub struct NvmeIoStats {
    pub sectors_read: u64,
    pub sectors_written: u64,
    pub flushes: u64,
}

struct NvmeQueuePair {
    qid: u16,
    depth: u16,
    sq_phys: u64,
    sq_virt: u64,
    cq_phys: u64,
    cq_virt: u64,
    sq_tail: u16,
    cq_head: u16,
    cq_phase: u16,
    next_cid: u16,
}

impl NvmeQueuePair {
    fn alloc(qid: u16, depth: u16) -> Option<Self> {
        let sq_phys = pmm::alloc_frame_zeroed()?;
        let cq_phys = pmm::alloc_frame_zeroed()?;
        Some(Self {
            qid,
            depth,
            sq_phys,
            sq_virt: HHDM_OFFSET + sq_phys,
            cq_phys,
            cq_virt: HHDM_OFFSET + cq_phys,
            sq_tail: 0,
            cq_head: 0,
            cq_phase: 1,
            next_cid: 1,
        })
    }
}

struct NvmeController {
    initialized: bool,
    mmio_base: usize,
    doorbell_stride: usize,
    admin_q: Option<NvmeQueuePair>,
    io_q: Option<NvmeQueuePair>,
    dma_bounce_phys: u64,
    dma_bounce_virt: u64,
    nsid: u32,
    block_size: u32,
    total_blocks: u64,
    total_sectors_512: u64,
    sectors_read: u64,
    sectors_written: u64,
    flushes: u64,
    info: Option<NvmeDiskInfo>,
}

impl NvmeController {
    const fn empty() -> Self {
        Self {
            initialized: false,
            mmio_base: 0,
            doorbell_stride: 4,
            admin_q: None,
            io_q: None,
            dma_bounce_phys: 0,
            dma_bounce_virt: 0,
            nsid: 1,
            block_size: 512,
            total_blocks: 0,
            total_sectors_512: 0,
            sectors_read: 0,
            sectors_written: 0,
            flushes: 0,
            info: None,
        }
    }

    #[inline]
    unsafe fn read32(&self, off: usize) -> u32 {
        ptr::read_volatile((self.mmio_base + off) as *const u32)
    }

    #[inline]
    unsafe fn write32(&self, off: usize, val: u32) {
        ptr::write_volatile((self.mmio_base + off) as *mut u32, val);
    }

    #[inline]
    unsafe fn read64(&self, off: usize) -> u64 {
        let lo = self.read32(off) as u64;
        let hi = self.read32(off + 4) as u64;
        lo | (hi << 32)
    }

    #[inline]
    unsafe fn write64(&self, off: usize, val: u64) {
        self.write32(off, val as u32);
        self.write32(off + 4, (val >> 32) as u32);
    }

    #[inline]
    unsafe fn ring_sq_doorbell(mmio_base: usize, stride: usize, qid: u16, tail: u16) {
        let off = REG_DOORBELL_BASE + (2 * (qid as usize)) * stride;
        ptr::write_volatile((mmio_base + off) as *mut u32, tail as u32);
    }

    #[inline]
    unsafe fn ring_cq_doorbell(mmio_base: usize, stride: usize, qid: u16, head: u16) {
        let off = REG_DOORBELL_BASE + (2 * (qid as usize) + 1) * stride;
        ptr::write_volatile((mmio_base + off) as *mut u32, head as u32);
    }

    /// Submits one SQE on `qp`, rings SQ tail doorbell, polls CQ for phase flip, and rings CQ head doorbell.
    unsafe fn submit_sync(
        mmio_base: usize,
        stride: usize,
        qp: &mut NvmeQueuePair,
        mut sqe: NvmeSqe,
    ) -> Result<u32, &'static str> {
        let cid = qp.next_cid;
        qp.next_cid = qp.next_cid.wrapping_add(1);
        if qp.next_cid == 0 {
            qp.next_cid = 1;
        }
        sqe.cdw0 = (sqe.cdw0 & 0x0000_FFFF) | ((cid as u32) << 16);

        let sq_ptr = (qp.sq_virt as *mut NvmeSqe).add(qp.sq_tail as usize);
        ptr::write_volatile(sq_ptr, sqe);
        fence(Ordering::SeqCst);

        qp.sq_tail = (qp.sq_tail + 1) % qp.depth;
        Self::ring_sq_doorbell(mmio_base, stride, qp.qid, qp.sq_tail);

        let cq_ptr = (qp.cq_virt as *const NvmeCqe).add(qp.cq_head as usize);
        for _ in 0..8_000_000 {
            let cqe = ptr::read_volatile(cq_ptr);
            let phase = cqe.status & 1;
            if phase == qp.cq_phase {
                fence(Ordering::SeqCst);
                qp.cq_head += 1;
                if qp.cq_head >= qp.depth {
                    qp.cq_head = 0;
                    qp.cq_phase ^= 1;
                }
                Self::ring_cq_doorbell(mmio_base, stride, qp.qid, qp.cq_head);

                let sc_sct = cqe.status >> 1;
                if sc_sct != 0 {
                    return Err("NVMe: Command completed with non-zero status");
                }
                return Ok(cqe.dw0);
            }
            core::hint::spin_loop();
        }

        Err("NVMe: Timed out waiting for Completion Queue Entry")
    }

    /// Reads `nlb` native blocks starting at `slba` into `dma_bounce_virt` (must fit in 4 KiB).
    unsafe fn read_native_blocks(&mut self, slba: u64, nlb: u16) -> Result<(), &'static str> {
        let mmio = self.mmio_base;
        let stride = self.doorbell_stride;
        let nsid = self.nsid;
        let prp1 = self.dma_bounce_phys;
        let io_q = self.io_q.as_mut().ok_or("NVMe: I/O queue not initialized")?;

        let sqe = NvmeSqe {
            cdw0: NVM_CMD_READ as u32,
            nsid,
            prp1,
            prp2: 0,
            cdw10: (slba & 0xFFFF_FFFF) as u32,
            cdw11: (slba >> 32) as u32,
            cdw12: (nlb.saturating_sub(1)) as u32,
            ..Default::default()
        };
        Self::submit_sync(mmio, stride, io_q, sqe)?;
        Ok(())
    }

    /// Writes `nlb` native blocks starting at `slba` from `dma_bounce_virt` (must fit in 4 KiB).
    unsafe fn write_native_blocks(&mut self, slba: u64, nlb: u16) -> Result<(), &'static str> {
        let mmio = self.mmio_base;
        let stride = self.doorbell_stride;
        let nsid = self.nsid;
        let prp1 = self.dma_bounce_phys;
        let io_q = self.io_q.as_mut().ok_or("NVMe: I/O queue not initialized")?;

        fence(Ordering::SeqCst);
        let sqe = NvmeSqe {
            cdw0: NVM_CMD_WRITE as u32,
            nsid,
            prp1,
            prp2: 0,
            cdw10: (slba & 0xFFFF_FFFF) as u32,
            cdw11: (slba >> 32) as u32,
            cdw12: (nlb.saturating_sub(1)) as u32,
            ..Default::default()
        };
        Self::submit_sync(mmio, stride, io_q, sqe)?;
        Ok(())
    }

    unsafe fn read_sectors_512(
        &mut self,
        mut start_lba: u64,
        mut remaining: usize,
        out_buf: &mut [u8],
    ) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("NVMe: Controller not initialized");
        }
        if out_buf.len() < remaining * SECTOR_SIZE {
            return Err("NVMe: Destination buffer too small");
        }
        if remaining == 0 {
            return Ok(());
        }
        if start_lba.saturating_add(remaining as u64) > self.total_sectors_512 {
            return Err("NVMe: Read LBA exceeds namespace capacity");
        }

        let mut dst_off = 0usize;
        if self.block_size == 512 {
            while remaining > 0 {
                let chunk = remaining.min(8); // 8 * 512 = 4096 B (1 PRP page)
                self.read_native_blocks(start_lba, chunk as u16)?;
                let bytes = chunk * SECTOR_SIZE;
                let src = core::slice::from_raw_parts(self.dma_bounce_virt as *const u8, bytes);
                out_buf[dst_off..dst_off + bytes].copy_from_slice(src);
                self.sectors_read += chunk as u64;
                start_lba += chunk as u64;
                remaining -= chunk;
                dst_off += bytes;
            }
        } else if self.block_size == 4096 {
            while remaining > 0 {
                let native_lba = start_lba / 8;
                let sub_idx = (start_lba % 8) as usize;
                let take = remaining.min(8 - sub_idx);
                self.read_native_blocks(native_lba, 1)?;
                let src = core::slice::from_raw_parts(
                    (self.dma_bounce_virt as *const u8).add(sub_idx * SECTOR_SIZE),
                    take * SECTOR_SIZE,
                );
                out_buf[dst_off..dst_off + take * SECTOR_SIZE].copy_from_slice(src);
                self.sectors_read += take as u64;
                start_lba += take as u64;
                remaining -= take;
                dst_off += take * SECTOR_SIZE;
            }
        } else {
            return Err("NVMe: Unsupported namespace logical block size");
        }

        Ok(())
    }

    unsafe fn write_sectors_512(
        &mut self,
        mut start_lba: u64,
        mut remaining: usize,
        in_buf: &[u8],
    ) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("NVMe: Controller not initialized");
        }
        if in_buf.len() < remaining * SECTOR_SIZE {
            return Err("NVMe: Source buffer too small");
        }
        if remaining == 0 {
            return Ok(());
        }
        if start_lba.saturating_add(remaining as u64) > self.total_sectors_512 {
            return Err("NVMe: Write LBA exceeds namespace capacity");
        }

        let mut src_off = 0usize;
        if self.block_size == 512 {
            while remaining > 0 {
                let chunk = remaining.min(8);
                let bytes = chunk * SECTOR_SIZE;
                let dst = core::slice::from_raw_parts_mut(self.dma_bounce_virt as *mut u8, bytes);
                dst.copy_from_slice(&in_buf[src_off..src_off + bytes]);
                self.write_native_blocks(start_lba, chunk as u16)?;
                self.sectors_written += chunk as u64;
                start_lba += chunk as u64;
                remaining -= chunk;
                src_off += bytes;
            }
        } else if self.block_size == 4096 {
            while remaining > 0 {
                let native_lba = start_lba / 8;
                let sub_idx = (start_lba % 8) as usize;
                let take = remaining.min(8 - sub_idx);
                if sub_idx != 0 || take != 8 {
                    // Read-modify-write partial 4 KiB native block
                    self.read_native_blocks(native_lba, 1)?;
                }
                let dst = core::slice::from_raw_parts_mut(
                    (self.dma_bounce_virt as *mut u8).add(sub_idx * SECTOR_SIZE),
                    take * SECTOR_SIZE,
                );
                dst.copy_from_slice(&in_buf[src_off..src_off + take * SECTOR_SIZE]);
                self.write_native_blocks(native_lba, 1)?;
                self.sectors_written += take as u64;
                start_lba += take as u64;
                remaining -= take;
                src_off += take * SECTOR_SIZE;
            }
        } else {
            return Err("NVMe: Unsupported namespace logical block size");
        }

        Ok(())
    }

    unsafe fn flush_internal(&mut self) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("NVMe: Controller not initialized");
        }
        let mmio = self.mmio_base;
        let stride = self.doorbell_stride;
        let nsid = self.nsid;
        let io_q = self.io_q.as_mut().ok_or("NVMe: I/O queue not initialized")?;

        let sqe = NvmeSqe {
            cdw0: NVM_CMD_FLUSH as u32,
            nsid,
            ..Default::default()
        };
        Self::submit_sync(mmio, stride, io_q, sqe)?;
        self.flushes += 1;
        Ok(())
    }
}

static NVME_DRIVE: IrqSpinLock<NvmeController> = IrqSpinLock::new(NvmeController::empty());

fn clean_ascii(bytes: &[u8], fallback: &str) -> String {
    let mut s = String::new();
    for &b in bytes {
        if (0x20..=0x7E).contains(&b) {
            s.push(b as char);
        }
    }
    let trimmed = s.trim();
    if trimmed.is_empty() {
        String::from(fallback)
    } else {
        String::from(trimmed)
    }
}

/// Discovers and initializes the first PCIe NVMe (`01:08:02`) controller & active Namespace 1.
pub fn init() -> Result<NvmeDiskInfo, &'static str> {
    let mut target_dev = None;
    for dev in pci::enumerate_all() {
        if dev.class_code == PCI_CLASS_STORAGE && dev.subclass == 0x08 && dev.prog_if == 0x02 {
            target_dev = Some(dev);
            break;
        }
    }
    let dev = target_dev.ok_or("No PCIe NVMe controller found")?;
    if dev.bar0_phys == 0 {
        return Err("NVMe: BAR0 physical address is zero");
    }

    pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
    // Map 16 KiB covering controller registers (`0x0000..0x1000`) and doorbells (`0x1000..`).
    let mmio_virt = vmm::ensure_mmio_mapped(dev.bar0_phys, 0x4000)?;

    let mut ctrl = NVME_DRIVE.lock();
    ctrl.mmio_base = mmio_virt as usize;

    unsafe {
        let cap = ctrl.read64(REG_CAP);
        let vs = ctrl.read32(REG_VS);
        let mqes = ((cap & 0xFFFF) + 1) as u16;
        let dstrd = ((cap >> 32) & 0x0F) as usize;
        let stride = 4usize << dstrd;
        ctrl.doorbell_stride = stride;

        let qdepth = QUEUE_DEPTH.min(mqes).max(2);

        // 1. Disable controller (`CC.EN = 0`) and wait for `CSTS.RDY == 0`.
        let cc_old = ctrl.read32(REG_CC);
        if (cc_old & 1) != 0 {
            ctrl.write32(REG_CC, cc_old & !1);
        }
        let mut disabled = false;
        for _ in 0..4_000_000 {
            if (ctrl.read32(REG_CSTS) & 1) == 0 {
                disabled = true;
                break;
            }
            core::hint::spin_loop();
        }
        if !disabled {
            return Err("NVMe: Timed out waiting for controller reset (CSTS.RDY=0)");
        }

        // Mask interrupts (driver uses deterministic synchronous CQ polling).
        ctrl.write32(REG_INTMS, 0xFFFF_FFFF);

        // 2. Allocate Admin Queue, I/O Queue, and 4 KiB DMA bounce buffer.
        let mut admin_q = NvmeQueuePair::alloc(0, qdepth).ok_or("NVMe: Out of memory for Admin Queue")?;
        let io_q = NvmeQueuePair::alloc(1, qdepth).ok_or("NVMe: Out of memory for I/O Queue")?;
        let bounce_phys =
            pmm::alloc_frame_zeroed().ok_or("NVMe: Out of memory for DMA bounce buffer")?;
        let bounce_virt = HHDM_OFFSET + bounce_phys;

        // 3. Configure Admin Queue Attributes (`AQA`), Base Addresses (`ASQ`, `ACQ`).
        let aqa = (((qdepth - 1) as u32) << 16) | ((qdepth - 1) as u32);
        ctrl.write32(REG_AQA, aqa);
        ctrl.write64(REG_ASQ, admin_q.sq_phys);
        ctrl.write64(REG_ACQ, admin_q.cq_phys);
        fence(Ordering::SeqCst);

        // 4. Enable controller: `EN=1`, `CSS=0 (NVM)`, `MPS=0 (4 KiB)`, `IOSQES=6 (64B)`, `IOCQES=4 (16B)`.
        let cc_new: u32 = 1 | (6 << 16) | (4 << 20);
        ctrl.write32(REG_CC, cc_new);

        let mut ready = false;
        for _ in 0..4_000_000 {
            let csts = ctrl.read32(REG_CSTS);
            if (csts & 2) != 0 {
                return Err("NVMe: Controller Fatal Status (CSTS.CFS=1)");
            }
            if (csts & 1) != 0 {
                ready = true;
                break;
            }
            core::hint::spin_loop();
        }
        if !ready {
            return Err("NVMe: Timed out waiting for controller ready (CSTS.RDY=1)");
        }

        // 5. Admin Identify Controller (`CNS = 1`).
        ptr::write_bytes(bounce_virt as *mut u8, 0, 4096);
        let id_ctrl_sqe = NvmeSqe {
            cdw0: ADMIN_CMD_IDENTIFY as u32,
            nsid: 0,
            prp1: bounce_phys,
            cdw10: 1, // CNS = Identify Controller
            ..Default::default()
        };
        NvmeController::submit_sync(ctrl.mmio_base, stride, &mut admin_q, id_ctrl_sqe)?;
        let id_bytes = core::slice::from_raw_parts(bounce_virt as *const u8, 4096);
        let serial = clean_ascii(&id_bytes[4..24], "NVME0");
        let model = clean_ascii(&id_bytes[24..64], "NVMe SSD");
        let nn = u32::from_le_bytes([id_bytes[516], id_bytes[517], id_bytes[518], id_bytes[519]]);

        // 6. Admin Identify Namespace 1 (`CNS = 0`, `NSID = 1`).
        let mut active_nsid = 1u32;
        let mut total_blocks = 0u64;
        let mut block_size = 512u32;
        let max_ns = nn.clamp(1, 8);
        for nsid in 1..=max_ns {
            ptr::write_bytes(bounce_virt as *mut u8, 0, 4096);
            let id_ns_sqe = NvmeSqe {
                cdw0: ADMIN_CMD_IDENTIFY as u32,
                nsid,
                prp1: bounce_phys,
                cdw10: 0, // CNS = Identify Namespace
                ..Default::default()
            };
            if NvmeController::submit_sync(ctrl.mmio_base, stride, &mut admin_q, id_ns_sqe).is_ok() {
                let ns_bytes = core::slice::from_raw_parts(bounce_virt as *const u8, 4096);
                let nsze = u64::from_le_bytes([
                    ns_bytes[0],
                    ns_bytes[1],
                    ns_bytes[2],
                    ns_bytes[3],
                    ns_bytes[4],
                    ns_bytes[5],
                    ns_bytes[6],
                    ns_bytes[7],
                ]);
                if nsze > 0 {
                    let flbas = (ns_bytes[26] & 0x0F) as usize;
                    let lbaf_off = 128 + flbas * 4;
                    let lbaf = u32::from_le_bytes([
                        ns_bytes[lbaf_off],
                        ns_bytes[lbaf_off + 1],
                        ns_bytes[lbaf_off + 2],
                        ns_bytes[lbaf_off + 3],
                    ]);
                    let lbads = ((lbaf >> 16) & 0xFF) as u32;
                    let bs = if (9..=12).contains(&lbads) {
                        1u32 << lbads
                    } else {
                        512
                    };
                    active_nsid = nsid;
                    total_blocks = nsze;
                    block_size = bs;
                    break;
                }
            }
        }
        if total_blocks == 0 {
            return Err("NVMe: Controller active, but no formatted namespace (NSZE=0)");
        }

        // 7. Create I/O Completion Queue (`QID = 1`, physically contiguous, polled).
        let create_iocq = NvmeSqe {
            cdw0: ADMIN_CMD_CREATE_IOCQ as u32,
            prp1: io_q.cq_phys,
            cdw10: (((qdepth - 1) as u32) << 16) | 1,
            cdw11: 1, // PC = 1, IEN = 0
            ..Default::default()
        };
        NvmeController::submit_sync(ctrl.mmio_base, stride, &mut admin_q, create_iocq)?;

        // 8. Create I/O Submission Queue (`QID = 1`, bound to `CQID = 1`, physically contiguous).
        let create_iosq = NvmeSqe {
            cdw0: ADMIN_CMD_CREATE_IOSQ as u32,
            prp1: io_q.sq_phys,
            cdw10: (((qdepth - 1) as u32) << 16) | 1,
            cdw11: (1 << 16) | 1, // CQID = 1, PC = 1
            ..Default::default()
        };
        NvmeController::submit_sync(ctrl.mmio_base, stride, &mut admin_q, create_iosq)?;

        let total_sectors_512 = total_blocks.saturating_mul((block_size / 512) as u64);
        let ver = (((vs >> 16) & 0xFFFF) as u16, ((vs >> 8) & 0xFF) as u8);
        let pci_addr = format!("{:02x}:{:02x}.{}", dev.bus, dev.device, dev.function);

        let info = NvmeDiskInfo {
            pci_addr: pci_addr.clone(),
            vendor_id: dev.vendor_id,
            device_id: dev.device_id,
            version: ver,
            model: model.clone(),
            serial: serial.clone(),
            nsid: active_nsid,
            block_size,
            total_blocks,
            total_sectors_512,
        };

        ctrl.admin_q = Some(admin_q);
        ctrl.io_q = Some(io_q);
        ctrl.dma_bounce_phys = bounce_phys;
        ctrl.dma_bounce_virt = bounce_virt;
        ctrl.nsid = active_nsid;
        ctrl.block_size = block_size;
        ctrl.total_blocks = total_blocks;
        ctrl.total_sectors_512 = total_sectors_512;
        ctrl.info = Some(info.clone());
        ctrl.initialized = true;

        serial_println!(
            "[NVME] PCI {} v{}.{} model='{}' sn='{}' NSID={} blocks={} ({} B/blk, {} MiB) I/O queue ready",
            pci_addr,
            ver.0,
            ver.1,
            model,
            serial,
            active_nsid,
            total_blocks,
            block_size,
            (total_sectors_512 * 512) / (1024 * 1024)
        );
        Ok(info)
    }
}

/// Returns metadata of the active initialized NVMe namespace, if present.
pub fn disk_info() -> Option<NvmeDiskInfo> {
    NVME_DRIVE.lock().info.clone()
}

/// Reads `sector_count` 512-byte sectors from the active NVMe namespace starting at `start_lba`.
pub fn read_sectors(
    start_lba: u64,
    sector_count: usize,
    out_buf: &mut [u8],
) -> Result<(), &'static str> {
    let mut ctrl = NVME_DRIVE.lock();
    unsafe { ctrl.read_sectors_512(start_lba, sector_count, out_buf) }
}

/// Writes `sector_count` 512-byte sectors to the active NVMe namespace starting at `start_lba`.
pub fn write_sectors(
    start_lba: u64,
    sector_count: usize,
    in_buf: &[u8],
) -> Result<(), &'static str> {
    let mut ctrl = NVME_DRIVE.lock();
    unsafe { ctrl.write_sectors_512(start_lba, sector_count, in_buf) }
}

/// Flushes volatile NVMe controller caches to non-volatile NAND media.
pub fn flush() -> Result<(), &'static str> {
    let mut ctrl = NVME_DRIVE.lock();
    unsafe { ctrl.flush_internal() }
}

/// Returns cumulative NVMe block I/O counters since boot.
pub fn io_stats() -> NvmeIoStats {
    let ctrl = NVME_DRIVE.lock();
    NvmeIoStats {
        sectors_read: ctrl.sectors_read,
        sectors_written: ctrl.sectors_written,
        flushes: ctrl.flushes,
    }
}
