//! # Legacy ATA / PIIX4 IDE PIO Block Driver (`kernel/src/drivers/ata_ide.rs`)
//!
//! Full Phase 16C bare-metal Legacy ATA / IDE driver (`0x1F0/0x3F6` Primary and
//! `0x170/0x376` Secondary channels, Master & Slave) providing full LBA28 & LBA48
//! 16-bit PIO read/write/flush support.
//!
//! Essential for VirtualBox default PIIX4 IDE virtual disks, legacy PCs, and
//! QEMU `-machine pc` / `-device ide-hd` configurations where AHCI/NVMe are absent.

use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::ahci::SECTOR_SIZE;
use crate::io::{inb, inw, outb, outw};
use crate::serial_println;
use crate::sync::IrqSpinLock;

const ATA_SR_BSY: u8 = 0x80;
const ATA_SR_DRQ: u8 = 0x08;
const ATA_SR_DF: u8 = 0x20;
const ATA_SR_ERR: u8 = 0x01;

const ATA_CMD_READ_PIO: u8 = 0x20;
const ATA_CMD_READ_PIO_EXT: u8 = 0x24;
const ATA_CMD_WRITE_PIO: u8 = 0x30;
const ATA_CMD_WRITE_PIO_EXT: u8 = 0x34;
const ATA_CMD_CACHE_FLUSH: u8 = 0xE7;
const ATA_CMD_CACHE_FLUSH_EXT: u8 = 0xEA;
const ATA_CMD_IDENTIFY: u8 = 0xEC;

/// Public metadata for a discovered Legacy ATA / IDE hard disk.
#[derive(Debug, Clone)]
pub struct AtaIdeDiskInfo {
    pub channel_label: &'static str,
    pub io_base: u16,
    pub ctrl_port: u16,
    pub is_slave: bool,
    pub model: String,
    pub total_sectors: u64,
    pub lba48: bool,
}

/// Cumulative ATA/IDE block I/O statistics since boot.
#[derive(Debug, Clone, Copy, Default)]
pub struct AtaIdeIoStats {
    pub sectors_read: u64,
    pub sectors_written: u64,
    pub flushes: u64,
}

struct AtaIdeDriver {
    initialized: bool,
    io_base: u16,
    ctrl_port: u16,
    is_slave: bool,
    lba48: bool,
    total_sectors: u64,
    sectors_read: u64,
    sectors_written: u64,
    flushes: u64,
    info: Option<AtaIdeDiskInfo>,
}

impl AtaIdeDriver {
    const fn empty() -> Self {
        Self {
            initialized: false,
            io_base: 0,
            ctrl_port: 0,
            is_slave: false,
            lba48: false,
            total_sectors: 0,
            sectors_read: 0,
            sectors_written: 0,
            flushes: 0,
            info: None,
        }
    }

    #[inline]
    unsafe fn delay_400ns(ctrl_port: u16) {
        let _ = inb(ctrl_port);
        let _ = inb(ctrl_port);
        let _ = inb(ctrl_port);
        let _ = inb(ctrl_port);
    }

    unsafe fn wait_not_busy(io_base: u16) -> Result<u8, &'static str> {
        for _ in 0..1_500_000 {
            let st = inb(io_base + 7);
            if st == 0xFF {
                return Err("ATA-IDE: Floating bus status 0xFF");
            }
            if (st & ATA_SR_BSY) == 0 {
                return Ok(st);
            }
            core::hint::spin_loop();
        }
        Err("ATA-IDE: Timed out waiting for BSY clear")
    }

    unsafe fn wait_drq(io_base: u16, ctrl_port: u16) -> Result<(), &'static str> {
        Self::delay_400ns(ctrl_port);
        for _ in 0..1_500_000 {
            let st = inb(io_base + 7);
            if (st & ATA_SR_BSY) != 0 {
                core::hint::spin_loop();
                continue;
            }
            if (st & (ATA_SR_ERR | ATA_SR_DF)) != 0 {
                return Err("ATA-IDE: Drive reported ERR/DF during PIO transfer");
            }
            if (st & ATA_SR_DRQ) != 0 {
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err("ATA-IDE: Timed out waiting for DRQ")
    }

    unsafe fn issue_lba_setup(&self, lba: u64, count: u16, use_lba48: bool) {
        let base = self.io_base;
        let slave_bit = if self.is_slave { 0x10 } else { 0x00 };
        if use_lba48 {
            outb(base + 6, 0x40 | slave_bit);
            Self::delay_400ns(self.ctrl_port);
            // High bytes first
            outb(base + 2, ((count >> 8) & 0xFF) as u8);
            outb(base + 3, ((lba >> 24) & 0xFF) as u8);
            outb(base + 4, ((lba >> 32) & 0xFF) as u8);
            outb(base + 5, ((lba >> 40) & 0xFF) as u8);
            // Low bytes next
            outb(base + 2, (count & 0xFF) as u8);
            outb(base + 3, (lba & 0xFF) as u8);
            outb(base + 4, ((lba >> 8) & 0xFF) as u8);
            outb(base + 5, ((lba >> 16) & 0xFF) as u8);
        } else {
            outb(base + 6, 0xE0 | slave_bit | (((lba >> 24) & 0x0F) as u8));
            Self::delay_400ns(self.ctrl_port);
            outb(base + 2, (count & 0xFF) as u8);
            outb(base + 3, (lba & 0xFF) as u8);
            outb(base + 4, ((lba >> 8) & 0xFF) as u8);
            outb(base + 5, ((lba >> 16) & 0xFF) as u8);
        }
    }

    unsafe fn read_sectors_internal(
        &mut self,
        mut start_lba: u64,
        mut remaining: usize,
        out_buf: &mut [u8],
    ) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("ATA-IDE: No IDE hard disk initialized");
        }
        if out_buf.len() < remaining * SECTOR_SIZE {
            return Err("ATA-IDE: Destination buffer too small");
        }
        if remaining == 0 {
            return Ok(());
        }
        if start_lba.saturating_add(remaining as u64) > self.total_sectors {
            return Err("ATA-IDE: Read LBA exceeds disk capacity");
        }

        let mut dst_off = 0usize;
        while remaining > 0 {
            let chunk = remaining.min(128);
            let use_48 = self.lba48 && (start_lba >= 0x0FFF_0000 || chunk > 255);
            Self::wait_not_busy(self.io_base)?;
            self.issue_lba_setup(start_lba, chunk as u16, use_48);
            outb(
                self.io_base + 7,
                if use_48 { ATA_CMD_READ_PIO_EXT } else { ATA_CMD_READ_PIO },
            );

            for _ in 0..chunk {
                Self::wait_drq(self.io_base, self.ctrl_port)?;
                for w in 0..256 {
                    let word = inw(self.io_base);
                    let idx = dst_off + w * 2;
                    out_buf[idx] = (word & 0xFF) as u8;
                    out_buf[idx + 1] = ((word >> 8) & 0xFF) as u8;
                }
                dst_off += SECTOR_SIZE;
            }
            Self::delay_400ns(self.ctrl_port);
            self.sectors_read += chunk as u64;
            start_lba += chunk as u64;
            remaining -= chunk;
        }
        Ok(())
    }

    unsafe fn write_sectors_internal(
        &mut self,
        mut start_lba: u64,
        mut remaining: usize,
        in_buf: &[u8],
    ) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("ATA-IDE: No IDE hard disk initialized");
        }
        if in_buf.len() < remaining * SECTOR_SIZE {
            return Err("ATA-IDE: Source buffer too small");
        }
        if remaining == 0 {
            return Ok(());
        }
        if start_lba.saturating_add(remaining as u64) > self.total_sectors {
            return Err("ATA-IDE: Write LBA exceeds disk capacity");
        }

        let mut src_off = 0usize;
        while remaining > 0 {
            let chunk = remaining.min(128);
            let use_48 = self.lba48 && (start_lba >= 0x0FFF_0000 || chunk > 255);
            Self::wait_not_busy(self.io_base)?;
            self.issue_lba_setup(start_lba, chunk as u16, use_48);
            outb(
                self.io_base + 7,
                if use_48 { ATA_CMD_WRITE_PIO_EXT } else { ATA_CMD_WRITE_PIO },
            );

            for _ in 0..chunk {
                Self::wait_drq(self.io_base, self.ctrl_port)?;
                for w in 0..256 {
                    let idx = src_off + w * 2;
                    let word = u16::from_le_bytes([in_buf[idx], in_buf[idx + 1]]);
                    outw(self.io_base, word);
                }
                src_off += SECTOR_SIZE;
            }
            Self::delay_400ns(self.ctrl_port);
            let _ = Self::wait_not_busy(self.io_base)?;
            self.sectors_written += chunk as u64;
            start_lba += chunk as u64;
            remaining -= chunk;
        }
        Ok(())
    }

    unsafe fn flush_internal(&mut self) -> Result<(), &'static str> {
        if !self.initialized {
            return Err("ATA-IDE: No IDE hard disk initialized");
        }
        Self::wait_not_busy(self.io_base)?;
        let slave_bit = if self.is_slave { 0x10 } else { 0x00 };
        outb(self.io_base + 6, 0xE0 | slave_bit);
        Self::delay_400ns(self.ctrl_port);
        outb(
            self.io_base + 7,
            if self.lba48 {
                ATA_CMD_CACHE_FLUSH_EXT
            } else {
                ATA_CMD_CACHE_FLUSH
            },
        );
        Self::delay_400ns(self.ctrl_port);
        let _ = Self::wait_not_busy(self.io_base)?;
        self.flushes += 1;
        Ok(())
    }
}

static ATA_IDE_DRIVE: IrqSpinLock<AtaIdeDriver> = IrqSpinLock::new(AtaIdeDriver::empty());

fn decode_ata_model(words: &[u16]) -> String {
    let mut bytes = Vec::with_capacity(words.len() * 2);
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
    let s = core::str::from_utf8(&bytes).unwrap_or("Legacy ATA Disk").trim();
    if s.is_empty() {
        String::from("Legacy ATA Disk")
    } else {
        String::from(s)
    }
}

unsafe fn probe_slot(
    label: &'static str,
    io_base: u16,
    ctrl_port: u16,
    is_slave: bool,
) -> Option<AtaIdeDiskInfo> {
    // Skip floating IDE buses immediately (`0xFF` means no controller decodes these ports).
    let initial_st = inb(io_base + 7);
    if initial_st == 0xFF {
        return None;
    }

    // Mask legacy IDE IRQ14/IRQ15 (`nIEN = 1`) for clean synchronous polling.
    outb(ctrl_port, 0x02);
    outb(io_base + 6, if is_slave { 0xB0 } else { 0xA0 });
    AtaIdeDriver::delay_400ns(ctrl_port);

    // Zero sector count & LBA ports before IDENTIFY.
    outb(io_base + 2, 0);
    outb(io_base + 3, 0);
    outb(io_base + 4, 0);
    outb(io_base + 5, 0);
    outb(io_base + 7, ATA_CMD_IDENTIFY);
    AtaIdeDriver::delay_400ns(ctrl_port);

    let st0 = inb(io_base + 7);
    if st0 == 0x00 || st0 == 0xFF {
        return None;
    }

    // Wait for BSY to clear; check mid/high LBA signatures to skip ATAPI CD-ROMs (`0x14/0xEB`).
    for _ in 0..400_000 {
        let st = inb(io_base + 7);
        if (st & ATA_SR_BSY) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    let lba1 = inb(io_base + 4);
    let lba2 = inb(io_base + 5);
    if lba1 != 0 || lba2 != 0 {
        // Non-zero signature indicates ATAPI/SATA/SATAPI device — not a raw ATA hard disk.
        return None;
    }

    let mut ready = false;
    for _ in 0..400_000 {
        let st = inb(io_base + 7);
        if (st & (ATA_SR_ERR | ATA_SR_DF)) != 0 {
            return None;
        }
        if (st & ATA_SR_DRQ) != 0 {
            ready = true;
            break;
        }
        core::hint::spin_loop();
    }
    if !ready {
        return None;
    }

    let mut id_words = [0u16; 256];
    for w in id_words.iter_mut() {
        *w = inw(io_base);
    }

    // Bit 15 of word 0 is 0 for ATA hard disks (1 for ATAPI).
    if (id_words[0] & 0x8000) != 0 {
        return None;
    }

    let model = decode_ata_model(&id_words[27..47]);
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
    if total_sectors == 0 {
        return None;
    }

    Some(AtaIdeDiskInfo {
        channel_label: label,
        io_base,
        ctrl_port,
        is_slave,
        model,
        total_sectors,
        lba48,
    })
}

/// Probes Primary (`0x1F0`) and Secondary (`0x170`) ATA/IDE channels for an ATA hard disk.
pub fn init() -> Result<AtaIdeDiskInfo, &'static str> {
    const SLOTS: [(&str, u16, u16, bool); 4] = [
        ("IDE0-Master", 0x1F0, 0x3F6, false),
        ("IDE0-Slave", 0x1F0, 0x3F6, true),
        ("IDE1-Master", 0x170, 0x376, false),
        ("IDE1-Slave", 0x170, 0x376, true),
    ];

    for (label, io_base, ctrl_port, is_slave) in SLOTS {
        if let Some(info) = unsafe { probe_slot(label, io_base, ctrl_port, is_slave) } {
            let mut drv = ATA_IDE_DRIVE.lock();
            drv.io_base = info.io_base;
            drv.ctrl_port = info.ctrl_port;
            drv.is_slave = info.is_slave;
            drv.lba48 = info.lba48;
            drv.total_sectors = info.total_sectors;
            drv.info = Some(info.clone());
            drv.initialized = true;
            serial_println!(
                "[ATA-IDE] {} (0x{:03x}/0x{:03x}) model='{}' sectors={} ({} MiB, LBA48={})",
                info.channel_label,
                info.io_base,
                info.ctrl_port,
                info.model,
                info.total_sectors,
                (info.total_sectors * 512) / (1024 * 1024),
                info.lba48
            );
            return Ok(info);
        }
    }

    Err("ATA-IDE: No legacy ATA hard disk detected on primary/secondary channels")
}

/// Returns metadata of the active ATA/IDE hard disk, if detected.
pub fn disk_info() -> Option<AtaIdeDiskInfo> {
    ATA_IDE_DRIVE.lock().info.clone()
}

/// Reads `sector_count` 512-byte sectors starting at `start_lba`.
pub fn read_sectors(
    start_lba: u64,
    sector_count: usize,
    out_buf: &mut [u8],
) -> Result<(), &'static str> {
    let mut drv = ATA_IDE_DRIVE.lock();
    unsafe { drv.read_sectors_internal(start_lba, sector_count, out_buf) }
}

/// Writes `sector_count` 512-byte sectors starting at `start_lba`.
pub fn write_sectors(
    start_lba: u64,
    sector_count: usize,
    in_buf: &[u8],
) -> Result<(), &'static str> {
    let mut drv = ATA_IDE_DRIVE.lock();
    unsafe { drv.write_sectors_internal(start_lba, sector_count, in_buf) }
}

/// Flushes drive write caches (`0xEA`/`0xE7`).
pub fn flush() -> Result<(), &'static str> {
    let mut drv = ATA_IDE_DRIVE.lock();
    unsafe { drv.flush_internal() }
}

/// Returns cumulative ATA/IDE block I/O statistics since boot.
pub fn io_stats() -> AtaIdeIoStats {
    let drv = ATA_IDE_DRIVE.lock();
    AtaIdeIoStats {
        sectors_read: drv.sectors_read,
        sectors_written: drv.sectors_written,
        flushes: drv.flushes,
    }
}
