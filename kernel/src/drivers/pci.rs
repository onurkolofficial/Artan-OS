//! # PCI Bus Configuration Scanner (`kernel/src/drivers/pci.rs`)
//!
//! Enumerates PCI / PCIe functions via legacy Configuration Mechanism #1
//! (`0xCF8` / `0xCFC`) to discover storage controllers such as the Intel ICH9
//! AHCI SATA HBA (`class = 0x01`, `subclass = 0x06`, `prog_if = 0x01`) and
//! enables PCI Bus Mastering + Memory Space decoding on discovered HBAs.

use crate::io::{inl, outl};

/// PCI Configuration Address I/O port.
const PCI_CONFIG_ADDR: u16 = 0x0CF8;

/// PCI Configuration Data I/O port.
const PCI_CONFIG_DATA: u16 = 0x0CFC;

/// PCI Class Code for Mass Storage Controllers.
const PCI_CLASS_STORAGE: u8 = 0x01;

/// PCI Subclass Code for Serial ATA (SATA) Controllers.
const PCI_SUBCLASS_SATA: u8 = 0x06;

/// PCI Programming Interface for AHCI 1.0 Controllers.
const PCI_PROGIF_AHCI: u8 = 0x01;

/// Metadata describing a discovered PCI device function.
#[derive(Debug, Clone, Copy)]
pub struct PciDeviceInfo {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    /// Base Address Register 5 (`ABAR` on AHCI SATA controllers).
    pub bar5_phys: u64,
}

/// Reads a 32-bit aligned PCI configuration register (`offset` must be a multiple of 4).
#[inline]
pub fn pci_read_u32(bus: u8, device: u8, function: u8, offset: u8) -> u32 {
    let addr: u32 = (1u32 << 31)
        | ((bus as u32) << 16)
        | (((device & 0x1F) as u32) << 11)
        | (((function & 0x07) as u32) << 8)
        | ((offset & 0xFC) as u32);
    unsafe {
        outl(PCI_CONFIG_ADDR, addr);
        inl(PCI_CONFIG_DATA)
    }
}

/// Writes a 32-bit aligned PCI configuration register (`offset` must be a multiple of 4).
#[inline]
pub fn pci_write_u32(bus: u8, device: u8, function: u8, offset: u8, value: u32) {
    let addr: u32 = (1u32 << 31)
        | ((bus as u32) << 16)
        | (((device & 0x1F) as u32) << 11)
        | (((function & 0x07) as u32) << 8)
        | ((offset & 0xFC) as u32);
    unsafe {
        outl(PCI_CONFIG_ADDR, addr);
        outl(PCI_CONFIG_DATA, value);
    }
}

/// Enables PCI Memory Space (`bit 1`) and Bus Master DMA (`bit 2`) in the PCI Command register.
pub fn enable_bus_master_and_mmio(bus: u8, device: u8, function: u8) {
    let cmd_status = pci_read_u32(bus, device, function, 0x04);
    let updated = cmd_status | (1 << 1) | (1 << 2);
    pci_write_u32(bus, device, function, 0x04, updated);
}

/// Scans PCI buses `0..32` to locate the first AHCI 1.0 SATA controller (`01:06:01`).
pub fn find_ahci_controller() -> Option<PciDeviceInfo> {
    for bus in 0u8..32 {
        for device in 0u8..32 {
            let vendor_dev0 = pci_read_u32(bus, device, 0, 0x00);
            if (vendor_dev0 & 0xFFFF) == 0xFFFF {
                continue;
            }

            let header_type = ((pci_read_u32(bus, device, 0, 0x0C) >> 16) & 0xFF) as u8;
            let max_funcs = if (header_type & 0x80) != 0 { 8 } else { 1 };

            for function in 0u8..max_funcs {
                let id_reg = pci_read_u32(bus, device, function, 0x00);
                let vendor_id = (id_reg & 0xFFFF) as u16;
                if vendor_id == 0xFFFF {
                    continue;
                }
                let device_id = ((id_reg >> 16) & 0xFFFF) as u16;

                let class_reg = pci_read_u32(bus, device, function, 0x08);
                let class_code = ((class_reg >> 24) & 0xFF) as u8;
                let subclass = ((class_reg >> 16) & 0xFF) as u8;
                let prog_if = ((class_reg >> 8) & 0xFF) as u8;

                if class_code == PCI_CLASS_STORAGE
                    && subclass == PCI_SUBCLASS_SATA
                    && prog_if == PCI_PROGIF_AHCI
                {
                    enable_bus_master_and_mmio(bus, device, function);
                    let bar5_raw = pci_read_u32(bus, device, function, 0x24);
                    let bar5_phys = (bar5_raw & !0xFu32) as u64;
                    if bar5_phys != 0 {
                        return Some(PciDeviceInfo {
                            bus,
                            device,
                            function,
                            vendor_id,
                            device_id,
                            bar5_phys,
                        });
                    }
                }
            }
        }
    }

    None
}
