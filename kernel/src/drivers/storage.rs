//! # Unified Storage Driver & Multi-Backend GPT/MBR Inventory (`kernel/src/drivers/storage.rs`)
//!
//! Phase 16C storage controller aggregator combining:
//! - Live **AHCI SATA** drives (`crate::drivers::ahci`),
//! - Live **PCIe NVMe (`01:08:02`)** SSD namespaces (`crate::drivers::nvme`),
//! - Live **Legacy ATA / PIIX4 IDE** disks (`crate::drivers::ata_ide`),
//! - **Live ISO RAM Disk** when active as root fallback,
//! - Live full **MBR / GPT (`EFI PART`, up to 128 entries)** partition-table inspection!

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr;

use artan_shared::HHDM_OFFSET;

use crate::drivers::ahci::{self, RootBackend, SECTOR_SIZE};
use crate::drivers::pci::{self, PCI_CLASS_STORAGE};
use crate::drivers::{ata_ide, nvme};
use crate::memory::vmm;
use crate::serial_println;
use crate::sync::IrqSpinLock;

#[derive(Debug, Clone)]
pub struct StorageDeviceInfo {
    pub kind: &'static str,
    pub name: String,
    pub pci_addr: String,
    pub capacity_mib: u64,
    pub partition_scheme: String,
    pub detail: String,
}

static STORAGE_DEVICES: IrqSpinLock<Vec<StorageDeviceInfo>> = IrqSpinLock::new(Vec::new());

/// Inspects LBA 0, LBA 1 (`EFI PART`), and up to 128 GPT entries on any block device.
fn inspect_partition_scheme<F>(mut read_lba: F) -> String
where
    F: FnMut(u64, &mut [u8; SECTOR_SIZE]) -> Result<(), &'static str>,
{
    let st_const = &crate::constants::DRIVER.STORAGE;
    let mut s0 = [0u8; SECTOR_SIZE];
    if read_lba(0, &mut s0).is_err() {
        return String::from("Unreadable");
    }

    let mut s1 = [0u8; SECTOR_SIZE];
    if read_lba(1, &mut s1).is_ok() && &s1[0..8] == b"EFI PART" {
        let entry_lba = u64::from_le_bytes([
            s1[72], s1[73], s1[74], s1[75], s1[76], s1[77], s1[78], s1[79],
        ]);
        let total_entries = u32::from_le_bytes([s1[80], s1[81], s1[82], s1[83]]).min(128);
        let entry_size = u32::from_le_bytes([s1[84], s1[85], s1[86], s1[87]]).clamp(128, 512) as usize;
        let per_sec = (SECTOR_SIZE / entry_size).max(1);
        let mut active_parts = 0u32;
        let mut scanned = 0u32;
        let mut cur_lba = entry_lba;
        let mut ebuf = [0u8; SECTOR_SIZE];
        while scanned < total_entries {
            if read_lba(cur_lba, &mut ebuf).is_err() {
                break;
            }
            for slot in 0..per_sec {
                if scanned >= total_entries {
                    break;
                }
                let off = slot * entry_size;
                let guid_nonzero = ebuf[off..off + 16].iter().any(|&b| b != 0);
                let first_lba = u64::from_le_bytes([
                    ebuf[off + 32],
                    ebuf[off + 33],
                    ebuf[off + 34],
                    ebuf[off + 35],
                    ebuf[off + 36],
                    ebuf[off + 37],
                    ebuf[off + 38],
                    ebuf[off + 39],
                ]);
                if guid_nonzero && first_lba != 0 {
                    active_parts += 1;
                }
                scanned += 1;
            }
            cur_lba += 1;
        }
        return format!("GPT ({}/{} active)", active_parts, total_entries);
    }

    if s0[510] == 0x55 && s0[511] == 0xAA {
        if &s0[82..87] == b"FAT32" || &s0[54..59] == b"FAT16" {
            return String::from(st_const.SCHEME.FAT_PERSISTENT);
        }
        let mut mbr_parts = 0u32;
        for idx in 0..4 {
            let off = 0x1BE + idx * 16;
            if s0[off + 4] != 0 {
                mbr_parts += 1;
            }
        }
        if mbr_parts > 0 {
            return format!("MBR ({} partition{})", mbr_parts, if mbr_parts == 1 { "" } else { "s" });
        }
        return String::from(st_const.SCHEME.MBR);
    }

    String::from("Unformatted / Raw")
}

/// Probes AHCI SATA, PCIe NVMe, Legacy ATA/IDE, and Live RAM Disk, inspecting MBR/GPT on each.
pub fn init() {
    let mut out = Vec::new();
    let st_const = &crate::constants::DRIVER.STORAGE;
    let active_root = ahci::active_root_backend();

    // 1. Physical AHCI SATA drive
    if let Some(disk) = ahci::physical_disk_info() {
        let scheme = inspect_partition_scheme(|lba, buf| ahci::read_physical_sectors(lba, 1, buf));
        let cap_mib = (disk.total_sectors * 512) / (1024 * 1024);
        let root_tag = if active_root == RootBackend::Ahci { " [ROOT]" } else { "" };
        let rec = StorageDeviceInfo {
            kind: st_const.KIND.AHCI_SATA,
            name: disk.model.clone(),
            pci_addr: format!(
                "{:02x}:{:02x}.{}",
                disk.pci.bus, disk.pci.device, disk.pci.function
            ),
            capacity_mib: cap_mib,
            partition_scheme: scheme,
            detail: format!(
                "[{:04x}:{:04x}] Port {} | {} sectors | LBA48={}{}",
                disk.pci.vendor_id,
                disk.pci.device_id,
                disk.port_index,
                disk.total_sectors,
                disk.lba48,
                root_tag
            ),
        };
        serial_println!(
            "[STORAGE] AHCI '{}' {} MiB scheme='{}'{}",
            rec.name,
            rec.capacity_mib,
            rec.partition_scheme,
            root_tag
        );
        out.push(rec);
    }

    // 2. Active PCIe NVMe SSD (real Namespace 1 I/O + live GPT/MBR inspection)
    let mut nvme_listed_pci: Option<String> = None;
    if let Some(ndisk) = nvme::disk_info() {
        let scheme = inspect_partition_scheme(|lba, buf| nvme::read_sectors(lba, 1, buf));
        let cap_mib = (ndisk.total_sectors_512 * 512) / (1024 * 1024);
        let root_tag = if active_root == RootBackend::Nvme { " [ROOT]" } else { "" };
        nvme_listed_pci = Some(ndisk.pci_addr.clone());
        let rec = StorageDeviceInfo {
            kind: st_const.KIND.NVME_PCIE,
            name: ndisk.model.clone(),
            pci_addr: ndisk.pci_addr.clone(),
            capacity_mib: cap_mib,
            partition_scheme: scheme,
            detail: format!(
                "NVMe v{}.{} | SN={} | NSID {} | {} B/blk | {} blks{}",
                ndisk.version.0,
                ndisk.version.1,
                ndisk.serial,
                ndisk.nsid,
                ndisk.block_size,
                ndisk.total_blocks,
                root_tag
            ),
        };
        serial_println!(
            "[STORAGE] NVMe '{}' {} MiB scheme='{}' ({})",
            rec.name,
            rec.capacity_mib,
            rec.partition_scheme,
            rec.detail
        );
        out.push(rec);
    }

    // Diagnostic fallback for any additional PCIe NVMe controller not initialized above.
    for dev in pci::enumerate_all() {
        if dev.class_code == PCI_CLASS_STORAGE && dev.subclass == 0x08 && dev.prog_if == 0x02 {
            let addr = format!("{:02x}:{:02x}.{}", dev.bus, dev.device, dev.function);
            if nvme_listed_pci.as_deref() == Some(addr.as_str()) {
                continue;
            }
            pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
            let mut detail = format!("BAR0=0x{:x}", dev.bar0_phys);
            if dev.bar0_phys != 0 && vmm::ensure_mmio_mapped(dev.bar0_phys, 4096).is_ok() {
                let base = (HHDM_OFFSET + dev.bar0_phys) as usize;
                unsafe {
                    let cap_lo = ptr::read_volatile(base as *const u32);
                    let vs = ptr::read_volatile((base + 0x08) as *const u32);
                    let csts = ptr::read_volatile((base + 0x1C) as *const u32);
                    let mqes = (cap_lo & 0xFFFF) + 1;
                    detail = format!(
                        "NVMe v{}.{} | MQES={} | RDY={}",
                        (vs >> 16) & 0xFFFF,
                        (vs >> 8) & 0xFF,
                        mqes,
                        (csts & 1) != 0
                    );
                }
            }
            let rec = StorageDeviceInfo {
                kind: st_const.KIND.NVME_PCIE,
                name: format!(
                    "{} NVMe Controller ({:04x}:{:04x})",
                    dev.vendor_name(),
                    dev.vendor_id,
                    dev.device_id
                ),
                pci_addr: addr,
                capacity_mib: 0,
                partition_scheme: String::from(st_const.SCHEME.NVME_NAMESPACE),
                detail,
            };
            serial_println!("[STORAGE] NVMe {} -> {}", rec.pci_addr, rec.detail);
            out.push(rec);
        }
    }

    // 3. Active Legacy ATA / PIIX4 IDE disk
    if let Some(idisk) = ata_ide::disk_info() {
        let scheme = inspect_partition_scheme(|lba, buf| ata_ide::read_sectors(lba, 1, buf));
        let cap_mib = (idisk.total_sectors * 512) / (1024 * 1024);
        let root_tag = if active_root == RootBackend::AtaIde { " [ROOT]" } else { "" };
        let rec = StorageDeviceInfo {
            kind: st_const.KIND.ATA_IDE,
            name: idisk.model.clone(),
            pci_addr: format!("PIO 0x{:03x}", idisk.io_base),
            capacity_mib: cap_mib,
            partition_scheme: scheme,
            detail: format!(
                "{} | {} sectors | LBA48={}{}",
                idisk.channel_label, idisk.total_sectors, idisk.lba48, root_tag
            ),
        };
        serial_println!(
            "[STORAGE] ATA-IDE '{}' {} MiB scheme='{}' ({})",
            rec.name,
            rec.capacity_mib,
            rec.partition_scheme,
            rec.detail
        );
        out.push(rec);
    }

    // 4. Live ISO RAM Disk (shown when active as root fallback)
    if active_root == RootBackend::LiveRam {
        if let Some(ram) = ahci::disk_info() {
            let scheme = inspect_partition_scheme(|lba, buf| ahci::read_sectors(lba, 1, buf));
            let cap_mib = (ram.total_sectors * 512) / (1024 * 1024);
            out.push(StorageDeviceInfo {
                kind: "Live RAM Disk",
                name: ram.model,
                pci_addr: String::from("UEFI-ISO"),
                capacity_mib: cap_mib,
                partition_scheme: scheme,
                detail: format!(
                    "Live ISO Image | {} sectors | In-Memory R/W [ROOT]",
                    ram.total_sectors
                ),
            });
        }
    }

    *STORAGE_DEVICES.lock() = out;
}

/// Returns the aggregated storage inventory (refreshes `[ROOT]` tags dynamically if root switched after `fs::init`).
pub fn devices() -> Vec<StorageDeviceInfo> {
    let cur = STORAGE_DEVICES.lock();
    if cur.is_empty() {
        drop(cur);
        init();
        return STORAGE_DEVICES.lock().clone();
    }
    cur.clone()
}
