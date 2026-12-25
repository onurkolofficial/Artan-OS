//! # AHCI 1.3 SATA Block Device Driver (`kernel/src/drivers/ahci.rs`)
//!
//! Drives an Intel ICH9 / standard AHCI 1.0+ Serial ATA Host Bus Adapter over
//! MMIO (`ABAR` / PCI `BAR5`) using hardware Bus-Master DMA.
//!
//! ## Initialization Sequence
//! 1. Maps the HBA MMIO register block via `vmm::ensure_mmio_mapped` and enables `GHC.AE`.
//! 2. Scans `PI` (Ports Implemented) for an active `SATA_SIG_ATA` (`0x00000101`) drive.
//! 3. Stops the port's command/FIS engines and rebases `CLB`, `FB`, and `CTBA` onto
//!    fresh 4 KiB physical frames allocated from `pmm` (replacing UEFI firmware buffers).
//! 4. Issues `ATA_CMD_IDENTIFY` (`0xEC`) over DMA to read drive model, sector count,
//!    and LBA48 capability, then exposes thread-safe `read_sectors` (`0x25` / `0xC8`),
//!    `write_sectors` (`0x35` / `0xCA`), and `flush` (`0xEA` / `0xE7`).

use alloc::string::String;
use core::ptr;
use core::sync::atomic::{AtomicU8, Ordering};

use artan_shared::HHDM_OFFSET;

use crate::drivers::pci::{self, PciDeviceInfo};
use crate::memory::{pmm, vmm};
use crate::sync::IrqSpinLock;

/// Active root block-device backend serving Artan OS's `/` FAT filesystem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum RootBackend {
    None = 0,
    Ahci = 1,
    Nvme = 2,
    AtaIde = 3,
    LiveRam = 4,
}

impl RootBackend {
    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Ahci,
            2 => Self::Nvme,
            3 => Self::AtaIde,
            4 => Self::LiveRam,
            _ => Self::None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ahci => "persistent AHCI SATA",
            Self::Nvme => "persistent PCIe NVMe",
            Self::AtaIde => "persistent ATA/IDE",
            Self::LiveRam => "Live ISO RAM-Disk",
            Self::None => "none",
        }
    }
}

static ACTIVE_ROOT_BACKEND: AtomicU8 = AtomicU8::new(RootBackend::None as u8);

/// Selects the active root block backend (`Ahci`, `Nvme`, `AtaIde`, or `LiveRam`).
pub fn select_root_backend(backend: RootBackend) {
    ACTIVE_ROOT_BACKEND.store(backend as u8, Ordering::Release);
}

/// Returns the currently active root block backend.
#[inline]
pub fn active_root_backend() -> RootBackend {
    RootBackend::from_u8(ACTIVE_ROOT_BACKEND.load(Ordering::Acquire))
}

/// Returns a human-readable label for the currently active root block backend.
#[inline]
pub fn active_backend_label() -> &'static str {
    active_root_backend().label()
}

/// Standard ATA logical sector size in bytes.
pub const SECTOR_SIZE: usize = 512;

/// Number of 4 KiB PRDT scatter-gather DMA frames per AHCI command (`16 * 4 KiB = 64 KiB`).
pub const DMA_PRDT_ENTRIES: usize = 16;

/// Maximum sectors transferred in one 64 KiB scatter-gather DMA operation (`128 * 512 = 65536`).
pub const MAX_SECTORS_PER_DMA: usize = DMA_PRDT_ENTRIES * 8;

/// AHCI HBA `GHC` bit 31: AHCI Enable (`AE`).
const GHC_AHCI_ENABLE: u32 = 1 << 31;

/// AHCI Port `PxCMD` bits: Start (`ST`), FIS Receive Enable (`FRE`), FIS Running (`FR`), Cmd Running (`CR`).
const PXCMD_ST: u32 = 1 << 0;
const PXCMD_FRE: u32 = 1 << 4;
const PXCMD_FR: u32 = 1 << 14;
const PXCMD_CR: u32 = 1 << 15;

/// AHCI Port `PxIS` bit 30: Task File Error Status (`TFES`).
const PXIS_TFES: u32 = 1 << 30;

/// ATA status bits in `PxTFD`: Busy (`BSY`) and Data Request (`DRQ`).
const ATA_SR_BSY: u32 = 0x80;
const ATA_SR_DRQ: u32 = 0x08;

/// Device signature for a standard Serial ATA hard disk (`PxSIG`).
const SATA_SIG_ATA: u32 = 0x0000_0101;

/// FIS Type: Register Host-to-Device (`0x27`).
const FIS_TYPE_REG_H2D: u8 = 0x27;

/// AHCI Command Header flag bit 6: Host-to-Device Write transfer (`W`).
const HBA_CMD_HDR_WRITE: u16 = 1 << 6;

/// ATA Commands: `IDENTIFY`, `READ DMA` (28/48), `WRITE DMA` (28/48), and `FLUSH CACHE` (28/48).
const ATA_CMD_IDENTIFY: u8 = 0xEC;
const ATA_CMD_READ_DMA_28: u8 = 0xC8;
const ATA_CMD_READ_DMA_EXT: u8 = 0x25;
const ATA_CMD_WRITE_DMA_28: u8 = 0xCA;
const ATA_CMD_WRITE_DMA_EXT: u8 = 0x35;
const ATA_CMD_FLUSH_CACHE: u8 = 0xE7;
const ATA_CMD_FLUSH_CACHE_EXT: u8 = 0xEA;

/// Architectural 32-byte AHCI Command Header (`HBA_CMD_HEADER`).
#[repr(C)]
struct HbaCmdHeader {
    flags: u16,
    prdtl: u16,
    prdbc: u32,
    ctba: u32,
    ctbau: u32,
    reserved: [u32; 4],
}

/// Architectural 16-byte AHCI Physical Region Descriptor Table entry (`HBA_PRDT_ENTRY`).
#[repr(C)]
struct HbaPrdtEntry {
    dba: u32,
    dbau: u32,
    reserved: u32,
    dbc_interrupt: u32,
}

/// Architectural AHCI Command Table (`HBA_CMD_TBL`) with 16 PRDT scatter-gather slots (`64 KiB`).
#[repr(C)]
struct HbaCmdTable {
    cfis: [u8; 64],
    acmd: [u8; 16],
    reserved: [u8; 48],
    prdt: [HbaPrdtEntry; DMA_PRDT_ENTRIES],
}

/// Public summary of the discovered AHCI SATA block device.
#[derive(Debug, Clone)]
pub struct AhciDiskInfo {
    pub pci: PciDeviceInfo,
    pub port_index: u8,
    pub model: String,
    pub total_sectors: u64,
    pub lba48: bool,
}

/// Cumulative AHCI block I/O statistics since boot.
#[derive(Debug, Clone, Copy, Default)]
pub struct AhciIoStats {
    pub sectors_read: u64,
    pub sectors_written: u64,
    pub flushes: u64,
}

/// Active AHCI SATA (or Live ISO RAM-Disk fallback) block driver protected by [`AHCI_DRIVE`].
struct AhciPortDriver {
    initialized: bool,
    port_mmio_virt: u64,
    cmd_header_virt: u64,
    cmd_table_virt: u64,
    dma_frames_phys: [u64; DMA_PRDT_ENTRIES],
    dma_frames_virt: [u64; DMA_PRDT_ENTRIES],
    ram_disk_virt: u64,
    ram_disk_sectors: u64,
    ram_disk_active: bool,
    sectors_read: u64,
    sectors_written: u64,
    flushes: u64,
    info: Option<AhciDiskInfo>,
}

impl AhciPortDriver {
    const fn empty() -> Self {
        Self {
            initialized: false,
            port_mmio_virt: 0,
            cmd_header_virt: 0,
            cmd_table_virt: 0,
            dma_frames_phys: [0; DMA_PRDT_ENTRIES],
            dma_frames_virt: [0; DMA_PRDT_ENTRIES],
            ram_disk_virt: 0,
            ram_disk_sectors: 0,
            ram_disk_active: false,
            sectors_read: 0,
            sectors_written: 0,
            flushes: 0,
            info: None,
        }
    }

    #[inline]
    unsafe fn read_port_u32(&self, offset: u64) -> u32 {
        ptr::read_volatile((self.port_mmio_virt + offset) as *const u32)
    }

    #[inline]
    unsafe fn write_port_u32(&self, offset: u64, value: u32) {
        ptr::write_volatile((self.port_mmio_virt + offset) as *mut u32, value);
    }

    /// Stops `ST` and `FRE` DMA engines on this port before rebasing command buffers.
    unsafe fn stop_engine(&self) -> Result<(), &'static str> {
        let mut cmd = self.read_port_u32(0x18);
        cmd &= !PXCMD_ST;
        self.write_port_u32(0x18, cmd);

        for _ in 0..500_000 {
            if (self.read_port_u32(0x18) & PXCMD_CR) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        let mut cmd = self.read_port_u32(0x18);
        cmd &= !PXCMD_FRE;
        self.write_port_u32(0x18, cmd);

        for _ in 0..500_000 {
            if (self.read_port_u32(0x18) & (PXCMD_FR | PXCMD_CR)) == 0 {
                return Ok(());
            }
            core::hint::spin_loop();
        }

        Err("AHCI: Timed out stopping port DMA engine")
    }

    /// Starts `FRE` and `ST` DMA engines after `CLB` and `FB` pointers have been programmed.
    unsafe fn start_engine(&self) -> Result<(), &'static str> {
        for _ in 0..500_000 {
            if (self.read_port_u32(0x18) & PXCMD_CR) == 0 {
                let mut cmd = self.read_port_u32(0x18);
                cmd |= PXCMD_FRE;
                self.write_port_u32(0x18, cmd);
                cmd |= PXCMD_ST;
                self.write_port_u32(0x18, cmd);
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err("AHCI: Timed out starting port DMA engine")
    }

    /// Issues a Slot-0 Host-to-Device Register FIS command (DMA read, DMA write, or non-data flush).
    unsafe fn exec_ata_command(
        &mut self,
        ata_cmd: u8,
        lba: u64,
        sector_count: u16,
        byte_len: usize,
        device_reg: u8,
        is_write: bool,
    ) -> Result<(), &'static str> {
        // 1. Wait until port Task File is not busy (`BSY` and `DRQ` clear).
        for _ in 0..1_000_000 {
            if (self.read_port_u32(0x20) & (ATA_SR_BSY | ATA_SR_DRQ)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        if (self.read_port_u32(0x20) & (ATA_SR_BSY | ATA_SR_DRQ)) != 0 {
            return Err("AHCI: Drive remained busy prior to command");
        }

        // 2. Clear pending port interrupt/error status bits.
        self.write_port_u32(0x10, u32::MAX);
        self.write_port_u32(0x30, u32::MAX);

        // 3. Populate Command Header 0 (`cfl = 5` dwords = 20 bytes, optional `W` bit, `prdtl`).
        let prdt_count = if byte_len > 0 {
            byte_len.div_ceil(4096).min(DMA_PRDT_ENTRIES)
        } else {
            0
        };
        let hdr = &mut *(self.cmd_header_virt as *mut HbaCmdHeader);
        hdr.flags = 5 | if is_write { HBA_CMD_HDR_WRITE } else { 0 };
        hdr.prdtl = prdt_count as u16;
        hdr.prdbc = 0;

        // 4. Populate Command Table 0 PRDT scatter-gather entries and 20-byte Register H2D FIS.
        let tbl = &mut *(self.cmd_table_virt as *mut HbaCmdTable);
        tbl.cfis.fill(0);
        if prdt_count > 0 {
            let mut rem = byte_len;
            for i in 0..prdt_count {
                let seg_bytes = rem.min(4096);
                let phys = self.dma_frames_phys[i];
                tbl.prdt[i] = HbaPrdtEntry {
                    dba: phys as u32,
                    dbau: (phys >> 32) as u32,
                    reserved: 0,
                    dbc_interrupt: (seg_bytes as u32).saturating_sub(1),
                };
                rem -= seg_bytes;
            }
        }

        tbl.cfis[0] = FIS_TYPE_REG_H2D;
        tbl.cfis[1] = 0x80; // Command bit C = 1
        tbl.cfis[2] = ata_cmd;
        tbl.cfis[3] = 0; // Features low

        tbl.cfis[4] = (lba & 0xFF) as u8;
        tbl.cfis[5] = ((lba >> 8) & 0xFF) as u8;
        tbl.cfis[6] = ((lba >> 16) & 0xFF) as u8;
        tbl.cfis[7] = device_reg;

        tbl.cfis[8] = ((lba >> 24) & 0xFF) as u8;
        tbl.cfis[9] = ((lba >> 32) & 0xFF) as u8;
        tbl.cfis[10] = ((lba >> 40) & 0xFF) as u8;
        tbl.cfis[11] = 0; // Features high

        tbl.cfis[12] = (sector_count & 0xFF) as u8;
        tbl.cfis[13] = ((sector_count >> 8) & 0xFF) as u8;

        // Ensure descriptor writes reach memory before ringing `PxCI`.
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);

        // 5. Issue command in Slot 0 (`PxCI = 1`) and poll for completion.
        self.write_port_u32(0x38, 1);

        for _ in 0..5_000_000 {
            let is = self.read_port_u32(0x10);
            if (is & PXIS_TFES) != 0 {
                return Err("AHCI: Task File Error during DMA transfer");
            }
            if (self.read_port_u32(0x38) & 1) == 0 {
                if (self.read_port_u32(0x10) & PXIS_TFES) != 0 {
                    return Err("AHCI: Task File Error on completion");
                }
                return Ok(());
            }
            core::hint::spin_loop();
        }

        Err("AHCI: Timed out waiting for DMA transfer")
    }

    /// Reads `sector_count` 512-byte sectors starting at `start_lba` into `out_buf`.
    unsafe fn read_sectors_internal(
        &mut self,
        mut start_lba: u64,
        mut remaining_sectors: usize,
        out_buf: &mut [u8],
    ) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("AHCI: No SATA disk initialized");
        }
        if out_buf.len() < remaining_sectors * SECTOR_SIZE {
            return Err("AHCI: Destination buffer smaller than requested sector count");
        }
        if remaining_sectors == 0 {
            return Ok(());
        }

        if self.ram_disk_active {
            if start_lba.saturating_add(remaining_sectors as u64) > self.ram_disk_sectors {
                return Err("RAMDisk: Read LBA range exceeds Live ISO image size");
            }
            let byte_len = remaining_sectors * SECTOR_SIZE;
            let src_ptr = (self.ram_disk_virt + start_lba * (SECTOR_SIZE as u64)) as *const u8;
            let src = core::slice::from_raw_parts(src_ptr, byte_len);
            out_buf[..byte_len].copy_from_slice(src);
            self.sectors_read += remaining_sectors as u64;
            return Ok(());
        }

        let lba48 = self.info.as_ref().map(|d| d.lba48).unwrap_or(true);
        let mut dst_offset = 0usize;

        while remaining_sectors > 0 {
            let chunk = remaining_sectors.min(MAX_SECTORS_PER_DMA);
            let byte_len = chunk * SECTOR_SIZE;

            if lba48 {
                self.exec_ata_command(
                    ATA_CMD_READ_DMA_EXT,
                    start_lba,
                    chunk as u16,
                    byte_len,
                    1 << 6, // LBA mode
                    false,
                )?;
            } else {
                let lba28_hi = ((start_lba >> 24) & 0x0F) as u8;
                self.exec_ata_command(
                    ATA_CMD_READ_DMA_28,
                    start_lba & 0x00FF_FFFF,
                    chunk as u16,
                    byte_len,
                    0xE0 | lba28_hi,
                    false,
                )?;
            }

            let mut copied = 0usize;
            let mut frame_idx = 0usize;
            while copied < byte_len {
                let seg = (byte_len - copied).min(4096);
                let src = core::slice::from_raw_parts(
                    self.dma_frames_virt[frame_idx] as *const u8,
                    seg,
                );
                out_buf[dst_offset + copied..dst_offset + copied + seg].copy_from_slice(src);
                copied += seg;
                frame_idx += 1;
            }

            self.sectors_read += chunk as u64;
            start_lba += chunk as u64;
            remaining_sectors -= chunk;
            dst_offset += byte_len;
        }

        Ok(())
    }

    /// Writes `remaining_sectors` 512-byte sectors starting at `start_lba` from `in_buf`.
    unsafe fn write_sectors_internal(
        &mut self,
        mut start_lba: u64,
        mut remaining_sectors: usize,
        in_buf: &[u8],
    ) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("AHCI: No SATA disk initialized");
        }
        if remaining_sectors == 0 {
            return Ok(());
        }
        if in_buf.len() < remaining_sectors * SECTOR_SIZE {
            return Err("AHCI: Source buffer smaller than requested sector count");
        }

        if self.ram_disk_active {
            if start_lba.saturating_add(remaining_sectors as u64) > self.ram_disk_sectors {
                return Err("RAMDisk: Write LBA range exceeds Live ISO image size");
            }
            let byte_len = remaining_sectors * SECTOR_SIZE;
            let dst_ptr = (self.ram_disk_virt + start_lba * (SECTOR_SIZE as u64)) as *mut u8;
            let dst = core::slice::from_raw_parts_mut(dst_ptr, byte_len);
            dst.copy_from_slice(&in_buf[..byte_len]);
            self.sectors_written += remaining_sectors as u64;
            return Ok(());
        }

        let (lba48, total_sectors) = self
            .info
            .as_ref()
            .map(|d| (d.lba48, d.total_sectors))
            .unwrap_or((true, 0));
        if total_sectors > 0 && start_lba.saturating_add(remaining_sectors as u64) > total_sectors {
            return Err("AHCI: Write LBA range exceeds disk capacity");
        }

        let mut src_offset = 0usize;
        while remaining_sectors > 0 {
            let chunk = remaining_sectors.min(MAX_SECTORS_PER_DMA);
            let byte_len = chunk * SECTOR_SIZE;

            let mut copied = 0usize;
            let mut frame_idx = 0usize;
            while copied < byte_len {
                let seg = (byte_len - copied).min(4096);
                let dst = core::slice::from_raw_parts_mut(
                    self.dma_frames_virt[frame_idx] as *mut u8,
                    seg,
                );
                dst.copy_from_slice(&in_buf[src_offset + copied..src_offset + copied + seg]);
                copied += seg;
                frame_idx += 1;
            }
            core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);

            if lba48 {
                self.exec_ata_command(
                    ATA_CMD_WRITE_DMA_EXT,
                    start_lba,
                    chunk as u16,
                    byte_len,
                    1 << 6, // LBA mode
                    true,
                )?;
            } else {
                let lba28_hi = ((start_lba >> 24) & 0x0F) as u8;
                self.exec_ata_command(
                    ATA_CMD_WRITE_DMA_28,
                    start_lba & 0x00FF_FFFF,
                    chunk as u16,
                    byte_len,
                    0xE0 | lba28_hi,
                    true,
                )?;
            }

            self.sectors_written += chunk as u64;
            start_lba += chunk as u64;
            remaining_sectors -= chunk;
            src_offset += byte_len;
        }

        Ok(())
    }

    /// Flushes volatile drive write caches to physical non-volatile media (`0xEA` / `0xE7`).
    unsafe fn flush_internal(&mut self) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("AHCI: No SATA disk initialized");
        }
        if self.ram_disk_active {
            self.flushes += 1;
            return Ok(());
        }
        let lba48 = self.info.as_ref().map(|d| d.lba48).unwrap_or(true);
        if lba48 {
            self.exec_ata_command(ATA_CMD_FLUSH_CACHE_EXT, 0, 0, 0, 1 << 6, false)?;
        } else {
            self.exec_ata_command(ATA_CMD_FLUSH_CACHE, 0, 0, 0, 0xE0, false)?;
        }
        self.flushes += 1;
        Ok(())
    }
}

static AHCI_DRIVE: IrqSpinLock<AhciPortDriver> = IrqSpinLock::new(AhciPortDriver::empty());

/// Registers the bootloader-preloaded Live ISO FAT disk buffer (HHDM virtual address + byte size)
/// as an automatic writable RAM-Disk fallback when no formatted AHCI SATA disk is attached.
pub fn register_live_ram_disk(base_virt: u64, byte_len: usize) {
    if base_virt == 0 || byte_len < SECTOR_SIZE {
        return;
    }
    let mut drv = AHCI_DRIVE.lock();
    drv.ram_disk_virt = base_virt;
    drv.ram_disk_sectors = (byte_len / SECTOR_SIZE) as u64;
}

/// Returns `true` if the UEFI bootloader preloaded a Live ISO FAT disk into RAM.
#[inline]
pub fn has_live_ram_disk() -> bool {
    let drv = AHCI_DRIVE.lock();
    drv.ram_disk_virt != 0 && drv.ram_disk_sectors > 0
}

/// Returns `true` if block I/O is currently backed by the in-memory Live ISO RAM Disk.
#[inline]
pub fn is_live_ram_disk() -> bool {
    active_root_backend() == RootBackend::LiveRam
}

/// Returns `true` if a physical AHCI SATA drive was successfully initialized.
#[inline]
pub fn has_physical_ahci() -> bool {
    let drv = AHCI_DRIVE.lock();
    drv.initialized && !drv.ram_disk_active && drv.port_mmio_virt != 0
}

/// Returns metadata of the physical AHCI SATA drive (ignoring NVMe/IDE/RAM fallbacks).
pub fn physical_disk_info() -> Option<AhciDiskInfo> {
    let drv = AHCI_DRIVE.lock();
    if drv.initialized && drv.port_mmio_virt != 0 {
        drv.info.clone()
    } else {
        None
    }
}

/// Reads sectors directly from the physical AHCI SATA port regardless of active root backend.
pub fn read_physical_sectors(
    start_lba: u64,
    sector_count: usize,
    out_buf: &mut [u8],
) -> Result<(), &'static str> {
    let mut drv = AHCI_DRIVE.lock();
    if !drv.initialized || drv.port_mmio_virt == 0 {
        return Err("AHCI: Physical SATA drive not present");
    }
    let was_ram = drv.ram_disk_active;
    drv.ram_disk_active = false;
    let res = unsafe { drv.read_sectors_internal(start_lba, sector_count, out_buf) };
    drv.ram_disk_active = was_ram;
    res
}

/// Writes sectors directly to the physical AHCI SATA port regardless of active root backend.
pub fn write_physical_sectors(
    start_lba: u64,
    sector_count: usize,
    in_buf: &[u8],
) -> Result<(), &'static str> {
    let mut drv = AHCI_DRIVE.lock();
    if !drv.initialized || drv.port_mmio_virt == 0 {
        return Err("AHCI: Physical SATA drive not present");
    }
    let was_ram = drv.ram_disk_active;
    drv.ram_disk_active = false;
    let res = unsafe { drv.write_sectors_internal(start_lba, sector_count, in_buf) };
    drv.ram_disk_active = was_ram;
    res
}

/// Flushes the physical AHCI SATA port's hardware write cache.
pub fn flush_physical() -> Result<(), &'static str> {
    let mut drv = AHCI_DRIVE.lock();
    if !drv.initialized || drv.port_mmio_virt == 0 {
        return Err("AHCI: Physical SATA drive not present");
    }
    let was_ram = drv.ram_disk_active;
    drv.ram_disk_active = false;
    let res = unsafe { drv.flush_internal() };
    drv.ram_disk_active = was_ram;
    res
}

/// Reads sectors directly from the Live ISO RAM disk buffer.
pub fn read_live_ram_sectors(
    start_lba: u64,
    sector_count: usize,
    out_buf: &mut [u8],
) -> Result<(), &'static str> {
    let mut drv = AHCI_DRIVE.lock();
    if drv.ram_disk_virt == 0 || drv.ram_disk_sectors == 0 {
        return Err("Block: Live RAM disk not present");
    }
    let was_ram = drv.ram_disk_active;
    drv.ram_disk_active = true;
    let res = unsafe { drv.read_sectors_internal(start_lba, sector_count, out_buf) };
    drv.ram_disk_active = was_ram;
    res
}

/// Writes sectors directly to the Live ISO RAM disk buffer.
pub fn write_live_ram_sectors(
    start_lba: u64,
    sector_count: usize,
    in_buf: &[u8],
) -> Result<(), &'static str> {
    let mut drv = AHCI_DRIVE.lock();
    if drv.ram_disk_virt == 0 || drv.ram_disk_sectors == 0 {
        return Err("Block: Live RAM disk not present");
    }
    let was_ram = drv.ram_disk_active;
    drv.ram_disk_active = true;
    let res = unsafe { drv.write_sectors_internal(start_lba, sector_count, in_buf) };
    drv.ram_disk_active = was_ram;
    res
}

/// Returns the sector count of the Live ISO RAM disk, if preloaded by UEFI.
pub fn live_ram_sectors() -> u64 {
    AHCI_DRIVE.lock().ram_disk_sectors
}

/// Activates the preloaded Live ISO RAM Disk as the active block device for `fs::fat`.
pub fn activate_live_ram_disk() -> Option<AhciDiskInfo> {
    let mut drv = AHCI_DRIVE.lock();
    if drv.ram_disk_virt == 0 || drv.ram_disk_sectors == 0 {
        return None;
    }
    let info = AhciDiskInfo {
        pci: PciDeviceInfo {
            bus: 0,
            device: 0,
            function: 0,
            vendor_id: 0,
            device_id: 0,
            bar5_phys: 0,
        },
        port_index: 0,
        model: String::from("Artan Live ISO RAM Disk"),
        total_sectors: drv.ram_disk_sectors,
        lba48: true,
    };
    drv.ram_disk_active = true;
    drv.initialized = true;
    if drv.port_mmio_virt == 0 {
        drv.info = Some(info.clone());
    }
    ACTIVE_ROOT_BACKEND.store(RootBackend::LiveRam as u8, Ordering::Release);
    Some(info)
}

/// Probes PCI for an AHCI controller, rebases the first active SATA port, and identifies the drive.
pub fn init() -> Result<AhciDiskInfo, &'static str> {
    let pci_dev = pci::find_ahci_controller().ok_or("No PCI AHCI controller found")?;

    // Map 8 KiB covering Generic Host Control (`0x00..0x100`) + 32 Port blocks (`0x100..0x1100`).
    let abar_virt = vmm::ensure_mmio_mapped(pci_dev.bar5_phys, 0x2000)?;

    unsafe {
        // Ensure AHCI mode (`GHC.AE`) is enabled.
        let ghc = ptr::read_volatile((abar_virt + 0x04) as *const u32);
        ptr::write_volatile((abar_virt + 0x04) as *mut u32, ghc | GHC_AHCI_ENABLE);

        let pi = ptr::read_volatile((abar_virt + 0x0C) as *const u32);
        for port_idx in 0u8..32 {
            if ((pi >> port_idx) & 1) == 0 {
                continue;
            }

            let port_virt = abar_virt + 0x100 + (port_idx as u64) * 0x80;
            let ssts = ptr::read_volatile((port_virt + 0x28) as *const u32);
            let det = ssts & 0x0F;
            let ipm = (ssts >> 8) & 0x0F;
            if det != 3 || ipm != 1 {
                continue;
            }

            let sig = ptr::read_volatile((port_virt + 0x24) as *const u32);
            if sig != SATA_SIG_ATA {
                continue;
            }

            // Found an active SATA disk! Allocate DMA structures + 16 scatter-gather bounce frames (64 KiB).
            let clb_fb_phys =
                pmm::alloc_frame_zeroed().ok_or("AHCI: Out of frames for CLB/FB")?;
            let ctba_phys =
                pmm::alloc_frame_zeroed().ok_or("AHCI: Out of frames for Command Table")?;
            let mut dma_frames_phys = [0u64; DMA_PRDT_ENTRIES];
            let mut dma_frames_virt = [0u64; DMA_PRDT_ENTRIES];
            for i in 0..DMA_PRDT_ENTRIES {
                let p = pmm::alloc_frame_zeroed()
                    .ok_or("AHCI: Out of frames for 64 KiB DMA scatter-gather pool")?;
                dma_frames_phys[i] = p;
                dma_frames_virt[i] = HHDM_OFFSET + p;
            }

            let fb_phys = clb_fb_phys + 0x400;
            let clb_virt = HHDM_OFFSET + clb_fb_phys;
            let ctba_virt = HHDM_OFFSET + ctba_phys;

            let mut drv = AHCI_DRIVE.lock();
            drv.port_mmio_virt = port_virt;
            drv.cmd_header_virt = clb_virt;
            drv.cmd_table_virt = ctba_virt;
            drv.dma_frames_phys = dma_frames_phys;
            drv.dma_frames_virt = dma_frames_virt;

            drv.stop_engine()?;

            // Program 64-bit Command List Base (`CLB`) and FIS Base (`FB`).
            drv.write_port_u32(0x00, clb_fb_phys as u32);
            drv.write_port_u32(0x04, (clb_fb_phys >> 32) as u32);
            drv.write_port_u32(0x08, fb_phys as u32);
            drv.write_port_u32(0x0C, (fb_phys >> 32) as u32);

            // Point Command Header 0 to `ctba_phys`.
            let hdr0 = &mut *(clb_virt as *mut HbaCmdHeader);
            hdr0.ctba = ctba_phys as u32;
            hdr0.ctbau = (ctba_phys >> 32) as u32;

            drv.write_port_u32(0x30, u32::MAX);
            drv.write_port_u32(0x10, u32::MAX);
            drv.start_engine()?;

            // Issue ATA IDENTIFY DEVICE (`0xEC`) to inspect model & geometry.
            drv.exec_ata_command(ATA_CMD_IDENTIFY, 0, 1, SECTOR_SIZE, 0, false)?;
            let id_words = core::slice::from_raw_parts(dma_frames_virt[0] as *const u16, 256);

            let model = decode_ata_string(&id_words[27..47]);
            let lba48 = (id_words[83] & (1 << 10)) != 0;
            let lba28_sectors = (id_words[60] as u64) | ((id_words[61] as u64) << 16);
            let lba48_sectors = (id_words[100] as u64)
                | ((id_words[101] as u64) << 16)
                | ((id_words[102] as u64) << 32)
                | ((id_words[103] as u64) << 48);
            let total_sectors = if lba48 && lba48_sectors != 0 {
                lba48_sectors
            } else {
                lba28_sectors
            };

            let disk_info = AhciDiskInfo {
                pci: pci_dev,
                port_index: port_idx,
                model,
                total_sectors,
                lba48,
            };
            drv.info = Some(disk_info.clone());
            drv.initialized = true;
            ACTIVE_ROOT_BACKEND.store(RootBackend::Ahci as u8, Ordering::Release);
            return Ok(disk_info);
        }
    }

    Err("AHCI: Controller found, but no SATA hard disk attached")
}

/// Decodes a byte-swapped ATA ASCII word array (`IDENTIFY` words 27..47) and trims spaces.
fn decode_ata_string(words: &[u16]) -> String {
    let mut bytes = alloc::vec::Vec::with_capacity(words.len() * 2);
    for &w in words {
        let hi = ((w >> 8) & 0xFF) as u8;
        let lo = (w & 0xFF) as u8;
        if (0x20..=0x7E).contains(&hi) {
            bytes.push(hi);
        }
        if (0x20..=0x7E).contains(&lo) {
            bytes.push(lo);
        }
    }
    let s = core::str::from_utf8(&bytes).unwrap_or("Unknown SATA Disk");
    String::from(s.trim())
}

/// Reads `sector_count` 512-byte sectors from the active root block backend (`AHCI`, `NVMe`, `ATA/IDE`, or `Live RAM`).
pub fn read_sectors(start_lba: u64, sector_count: usize, out_buf: &mut [u8]) -> Result<(), &'static str> {
    match active_root_backend() {
        RootBackend::Nvme => crate::drivers::nvme::read_sectors(start_lba, sector_count, out_buf),
        RootBackend::AtaIde => {
            crate::drivers::ata_ide::read_sectors(start_lba, sector_count, out_buf)
        }
        RootBackend::Ahci => {
            let mut drv = AHCI_DRIVE.lock();
            drv.ram_disk_active = false;
            unsafe { drv.read_sectors_internal(start_lba, sector_count, out_buf) }
        }
        RootBackend::LiveRam => {
            let mut drv = AHCI_DRIVE.lock();
            drv.ram_disk_active = true;
            unsafe { drv.read_sectors_internal(start_lba, sector_count, out_buf) }
        }
        RootBackend::None => Err("Block: No root storage backend active"),
    }
}

/// Convenience helper reading a single 512-byte sector at `lba`.
pub fn read_sector(lba: u64, out_sector: &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str> {
    read_sectors(lba, 1, out_sector)
}

/// Writes `sector_count` 512-byte sectors to the active root block backend (`AHCI`, `NVMe`, `ATA/IDE`, or `Live RAM`).
pub fn write_sectors(start_lba: u64, sector_count: usize, in_buf: &[u8]) -> Result<(), &'static str> {
    match active_root_backend() {
        RootBackend::Nvme => crate::drivers::nvme::write_sectors(start_lba, sector_count, in_buf),
        RootBackend::AtaIde => {
            crate::drivers::ata_ide::write_sectors(start_lba, sector_count, in_buf)
        }
        RootBackend::Ahci => {
            let mut drv = AHCI_DRIVE.lock();
            drv.ram_disk_active = false;
            unsafe { drv.write_sectors_internal(start_lba, sector_count, in_buf) }
        }
        RootBackend::LiveRam => {
            let mut drv = AHCI_DRIVE.lock();
            drv.ram_disk_active = true;
            unsafe { drv.write_sectors_internal(start_lba, sector_count, in_buf) }
        }
        RootBackend::None => Err("Block: No root storage backend active"),
    }
}

/// Convenience helper writing a single 512-byte sector at `lba`.
pub fn write_sector(lba: u64, sector: &[u8; SECTOR_SIZE]) -> Result<(), &'static str> {
    write_sectors(lba, 1, sector)
}

/// Flushes the active root block device's hardware write cache to persistent storage.
pub fn flush() -> Result<(), &'static str> {
    match active_root_backend() {
        RootBackend::Nvme => crate::drivers::nvme::flush(),
        RootBackend::AtaIde => crate::drivers::ata_ide::flush(),
        RootBackend::Ahci => {
            let mut drv = AHCI_DRIVE.lock();
            drv.ram_disk_active = false;
            unsafe { drv.flush_internal() }
        }
        RootBackend::LiveRam => {
            let mut drv = AHCI_DRIVE.lock();
            drv.ram_disk_active = true;
            unsafe { drv.flush_internal() }
        }
        RootBackend::None => Err("Block: No root storage backend active"),
    }
}

/// Returns cumulative root block-device read/write/flush counters since boot.
pub fn io_stats() -> AhciIoStats {
    match active_root_backend() {
        RootBackend::Nvme => {
            let s = crate::drivers::nvme::io_stats();
            AhciIoStats {
                sectors_read: s.sectors_read,
                sectors_written: s.sectors_written,
                flushes: s.flushes,
            }
        }
        RootBackend::AtaIde => {
            let s = crate::drivers::ata_ide::io_stats();
            AhciIoStats {
                sectors_read: s.sectors_read,
                sectors_written: s.sectors_written,
                flushes: s.flushes,
            }
        }
        _ => {
            let drv = AHCI_DRIVE.lock();
            AhciIoStats {
                sectors_read: drv.sectors_read,
                sectors_written: drv.sectors_written,
                flushes: drv.flushes,
            }
        }
    }
}

/// Returns metadata summary of the currently active root block device (AHCI, NVMe, ATA/IDE, or Live RAM Disk).
pub fn disk_info() -> Option<AhciDiskInfo> {
    match active_root_backend() {
        RootBackend::Ahci => AHCI_DRIVE.lock().info.clone(),
        RootBackend::Nvme => crate::drivers::nvme::disk_info().map(|n| AhciDiskInfo {
            pci: PciDeviceInfo {
                bus: 0,
                device: 0,
                function: 0,
                vendor_id: n.vendor_id,
                device_id: n.device_id,
                bar5_phys: 0,
            },
            port_index: n.nsid as u8,
            model: n.model,
            total_sectors: n.total_sectors_512,
            lba48: true,
        }),
        RootBackend::AtaIde => crate::drivers::ata_ide::disk_info().map(|a| AhciDiskInfo {
            pci: PciDeviceInfo {
                bus: 0,
                device: 0,
                function: 0,
                vendor_id: 0,
                device_id: 0,
                bar5_phys: 0,
            },
            port_index: if a.is_slave { 1 } else { 0 },
            model: a.model,
            total_sectors: a.total_sectors,
            lba48: a.lba48,
        }),
        RootBackend::LiveRam => {
            let drv = AHCI_DRIVE.lock();
            if drv.ram_disk_sectors == 0 {
                None
            } else {
                Some(AhciDiskInfo {
                    pci: PciDeviceInfo {
                        bus: 0,
                        device: 0,
                        function: 0,
                        vendor_id: 0,
                        device_id: 0,
                        bar5_phys: 0,
                    },
                    port_index: 0,
                    model: String::from("Artan Live ISO RAM Disk"),
                    total_sectors: drv.ram_disk_sectors,
                    lba48: true,
                })
            }
        }
        RootBackend::None => None,
    }
}
