//! # Unified Storage Driver & NVMe / GPT Inventory (`kernel/src/drivers/storage.rs`)
//!
//! Phase 13G storage controller aggregator combining:
//! - Live **AHCI SATA** drives (`crate::drivers::ahci`),
//! - Hardware **PCI NVMe (`01:08:02`)** BAR0 MMIO version & queue capability probing,
//! - Live **MBR / GPT (`EFI PART`)** partition-table inspection on sector 0/1!

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr;

use artan_shared::HHDM_OFFSET;

use crate::drivers::ahci;
use crate::drivers::pci::{self, PCI_CLASS_STORAGE};
use crate::memory::vmm;
use crate::sync::IrqSpinLock;
use crate::serial_println;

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

/// Probes AHCI SATA, PCI NVMe controllers, and inspects sector 0/1 for MBR/GPT headers.
pub fn init() {
    let mut out = Vec::new();

    // 1. Primary AHCI SATA drive + live GPT/MBR partition header inspection
    let st_const = &crate::constants::DRIVER.STORAGE;
    if let Some(disk) = ahci::disk_info() {
        let mut scheme = String::from(st_const.SCHEME.RAW_FAT);
        let mut s0 = [0u8; 512];
        let mut s1 = [0u8; 512];
        if ahci::read_sectors(0, 1, &mut s0).is_ok() {
            if ahci::read_sectors(1, 1, &mut s1).is_ok() && &s1[0..8] == b"EFI PART" {
                let parts = u32::from_le_bytes([s1[80], s1[81], s1[82], s1[83]]);
                scheme = format!("GPT ({} partition entries)", parts);
            } else if s0[510] == 0x55 && s0[511] == 0xAA {
                if &s0[82..87] == b"FAT32" || &s0[54..59] == b"FAT16" {
                    scheme = String::from(st_const.SCHEME.FAT_PERSISTENT);
                } else {
                    scheme = String::from(st_const.SCHEME.MBR);
                }
            }
        }

        let cap_mib = (disk.total_sectors * 512) / (1024 * 1024);
        let is_live = ahci::is_live_ram_disk();
        let rec = StorageDeviceInfo {
            kind: if is_live {
                "Live RAM Disk"
            } else {
                st_const.KIND.AHCI_SATA
            },
            name: disk.model.clone(),
            pci_addr: if is_live {
                String::from("UEFI-ISO")
            } else {
                format!(
                    "{:02x}:{:02x}.{}",
                    disk.pci.bus, disk.pci.device, disk.pci.function
                )
            },
            capacity_mib: cap_mib,
            partition_scheme: scheme.clone(),
            detail: if is_live {
                format!("Live ISO Image | {} sectors | In-Memory R/W", disk.total_sectors)
            } else {
                format!(
                    "Port {} | {} sectors | LBA48={}",
                    disk.port_index, disk.total_sectors, disk.lba48
                )
            },
        };
        serial_println!(
            "[STORAGE] AHCI '{}' {} MiB scheme='{}'",
            rec.name,
            rec.capacity_mib,
            rec.partition_scheme
        );
        out.push(rec);
    }

    // 2. PCI NVMe (`01:08:02`) MMIO probe
    for dev in pci::enumerate_all() {
        if dev.class_code == PCI_CLASS_STORAGE && dev.subclass == 0x08 && dev.prog_if == 0x02 {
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
                name: format!("{} NVMe Controller ({:04x}:{:04x})", dev.vendor_name(), dev.vendor_id, dev.device_id),
                pci_addr: format!("{:02x}:{:02x}.{}", dev.bus, dev.device, dev.function),
                capacity_mib: 0,
                partition_scheme: String::from(st_const.SCHEME.NVME_NAMESPACE),
                detail,
            };
            serial_println!("[STORAGE] NVMe {} -> {}", rec.pci_addr, rec.detail);
            out.push(rec);
        }
    }

    *STORAGE_DEVICES.lock() = out;
}

/// Returns the aggregated storage inventory.
pub fn devices() -> Vec<StorageDeviceInfo> {
    STORAGE_DEVICES.lock().clone()
}
