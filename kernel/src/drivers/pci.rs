//! # PCI / PCIe Bus Configuration Scanner (`kernel/src/drivers/pci.rs`)
//!
//! Enumerates PCI / PCIe functions via Configuration Mechanism #1 (`0xCF8` / `0xCFC`),
//! discovers storage, network, audio, display/GPU, USB xHCI, and wireless controllers,
//! reads 32/64-bit BAR physical addresses, and enables Bus Mastering + MMIO decoding.

use alloc::vec::Vec;

use crate::io::{inl, outl};

/// PCI Configuration Address I/O port.
const PCI_CONFIG_ADDR: u16 = 0x0CF8;

/// PCI Configuration Data I/O port.
const PCI_CONFIG_DATA: u16 = 0x0CFC;

/// PCI Class Codes.
pub const PCI_CLASS_STORAGE: u8 = 0x01;
pub const PCI_CLASS_NETWORK: u8 = 0x02;
pub const PCI_CLASS_DISPLAY: u8 = 0x03;
pub const PCI_CLASS_MULTIMEDIA: u8 = 0x04;
pub const PCI_CLASS_SERIAL_BUS: u8 = 0x0C;
pub const PCI_CLASS_WIRELESS: u8 = 0x0D;

/// PCI Subclasses / Prog-IFs.
const PCI_SUBCLASS_SATA: u8 = 0x06;
const PCI_PROGIF_AHCI: u8 = 0x01;

/// Metadata describing a discovered AHCI controller (preserved for `ahci.rs`).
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

/// Complete PCI function descriptor returned by [`enumerate_all`].
#[derive(Debug, Clone, Copy)]
pub struct PciDeviceRecord {
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class_code: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub revision: u8,
    pub irq_line: u8,
    pub bar0_phys: u64,
}

impl PciDeviceRecord {
    pub const fn class_name(&self) -> &'static str {
        let c = &crate::constants::DRIVER.PCI.CLASS;
        match (self.class_code, self.subclass, self.prog_if) {
            (0x01, 0x06, 0x01) => c.AHCI_SATA,
            (0x01, 0x08, 0x02) => c.NVME_SSD,
            (0x01, 0x01, _) => c.ATA_IDE,
            (0x01, _, _) => c.STORAGE,
            (0x02, 0x00, _) => c.ETHERNET,
            (0x02, 0x80, _) => c.WIFI,
            (0x02, _, _) => c.NETWORK,
            (0x03, 0x00, _) => c.VGA_GPU,
            (0x03, 0x80, _) => c.DISPLAY_3D,
            (0x03, _, _) => c.DISPLAY,
            (0x04, 0x03, _) => c.INTEL_HDA,
            (0x04, 0x01, _) => c.AC97_AUDIO,
            (0x04, _, _) => c.MULTIMEDIA_AUDIO,
            (0x06, 0x00, _) => c.HOST_BRIDGE,
            (0x06, 0x01, _) => c.ISA_LPC_BRIDGE,
            (0x06, 0x04, _) => c.PCIE_BRIDGE,
            (0x06, _, _) => c.SYSTEM_BRIDGE,
            (0x0C, 0x03, 0x30) => c.USB_XHCI,
            (0x0C, 0x03, 0x20) => c.USB_EHCI,
            (0x0C, 0x03, 0x00) => c.USB_UHCI,
            (0x0C, 0x05, _) => c.SMBUS,
            (0x0C, _, _) => c.SERIAL_BUS,
            (0x0D, 0x11, _) => c.BLUETOOTH_HCI,
            (0x0D, _, _) => c.WIRELESS,
            _ => c.GENERIC,
        }
    }

    pub const fn vendor_name(&self) -> &'static str {
        match self.vendor_id {
            0x8086 => "Intel",
            0x1AF4 => "Red Hat / VirtIO",
            0x1234 => "QEMU / Bochs",
            0x10DE => "NVIDIA",
            0x1002 => "AMD / ATI",
            0x10EC => "Realtek",
            0x14E4 => "Broadcom",
            0x1B36 => "QEMU PCIe",
            0x15AD => "VMware",
            0x80EE => "VirtualBox",
            _ => "PCI Vendor",
        }
    }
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

/// Reads a 32-bit or 64-bit Memory BAR physical base address (`bar_idx` in `0..=5`).
pub fn read_bar_phys(bus: u8, device: u8, function: u8, bar_idx: u8) -> u64 {
    if bar_idx > 5 {
        return 0;
    }
    let off = 0x10 + bar_idx * 4;
    let low = pci_read_u32(bus, device, function, off);
    if low == 0 || (low & 1) != 0 {
        // Unassigned or I/O-space BAR
        return 0;
    }
    let bar_type = (low >> 1) & 0x3;
    let base_low = (low & !0xFu32) as u64;
    if bar_type == 0x2 && bar_idx < 5 {
        let high = pci_read_u32(bus, device, function, off + 4) as u64;
        base_low | (high << 32)
    } else {
        base_low
    }
}

/// Reads an x86 I/O-space BAR (`bit 0 == 1`) base port (`bar_idx` in `0..=5`).
pub fn read_io_bar(bus: u8, device: u8, function: u8, bar_idx: u8) -> Option<u16> {
    if bar_idx > 5 {
        return None;
    }
    let off = 0x10 + bar_idx * 4;
    let low = pci_read_u32(bus, device, function, off);
    if low == 0 || (low & 1) == 0 {
        return None;
    }
    let port = (low & 0xFFFC) as u16;
    if port == 0 { None } else { Some(port) }
}

/// Enables PCI I/O Space (`bit 0`), Memory Space (`bit 1`), and Bus Master DMA (`bit 2`).
pub fn enable_bus_master_and_mmio(bus: u8, device: u8, function: u8) {
    let cmd_status = pci_read_u32(bus, device, function, 0x04);
    let updated = cmd_status | (1 << 0) | (1 << 1) | (1 << 2);
    pci_write_u32(bus, device, function, 0x04, updated);
}

/// Enumerates all PCI devices across buses `0..32`.
pub fn enumerate_all() -> Vec<PciDeviceRecord> {
    let mut out = Vec::new();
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
                let revision = (class_reg & 0xFF) as u8;
                let irq_line = (pci_read_u32(bus, device, function, 0x3C) & 0xFF) as u8;
                let bar0_phys = read_bar_phys(bus, device, function, 0);

                out.push(PciDeviceRecord {
                    bus,
                    device,
                    function,
                    vendor_id,
                    device_id,
                    class_code,
                    subclass,
                    prog_if,
                    revision,
                    irq_line,
                    bar0_phys,
                });
            }
        }
    }
    out
}

/// Scans PCI buses `0..32` to locate the first AHCI 1.0 SATA controller (`01:06:01`).
pub fn find_ahci_controller() -> Option<PciDeviceInfo> {
    for dev in enumerate_all() {
        if dev.class_code == PCI_CLASS_STORAGE
            && dev.subclass == PCI_SUBCLASS_SATA
            && dev.prog_if == PCI_PROGIF_AHCI
        {
            enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
            let bar5_raw = pci_read_u32(dev.bus, dev.device, dev.function, 0x24);
            let bar5_phys = (bar5_raw & !0xFu32) as u64;
            if bar5_phys != 0 {
                return Some(PciDeviceInfo {
                    bus: dev.bus,
                    device: dev.device,
                    function: dev.function,
                    vendor_id: dev.vendor_id,
                    device_id: dev.device_id,
                    bar5_phys,
                });
            }
        }
    }
    None
}
