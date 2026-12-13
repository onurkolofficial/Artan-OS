//! # USB xHCI / EHCI / UHCI Host Controller Driver (`kernel/src/drivers/usb_xhci.rs`)
//!
//! Phase 13I USB Host Controller discovery: enumerates PCI `0C:03:*` controllers,
//! maps USB 3.x **xHCI (`0C:03:30`)** BAR0 MMIO capability & operational registers,
//! and reports hardware version, max slots, root hub ports, and connected ports.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr;

use artan_shared::HHDM_OFFSET;

use crate::drivers::pci::{self, PCI_CLASS_SERIAL_BUS};
use crate::memory::vmm;
use crate::serial_println;
use crate::sync::IrqSpinLock;

#[derive(Debug, Clone)]
pub struct UsbControllerInfo {
    pub kind: &'static str,
    pub vendor: &'static str,
    pub pci_addr: String,
    pub hci_version: (u8, u8),
    pub max_slots: u8,
    pub max_ports: u8,
    pub connected_ports: u8,
    pub bar0_phys: u64,
}

static CONTROLLERS: IrqSpinLock<Vec<UsbControllerInfo>> = IrqSpinLock::new(Vec::new());

/// Scans PCI for USB host controllers and probes xHCI MMIO capabilities & root ports.
pub fn init() {
    let devs = pci::enumerate_all();
    let mut found = Vec::new();

    for dev in devs {
        if dev.class_code != PCI_CLASS_SERIAL_BUS || dev.subclass != 0x03 {
            continue;
        }
        let kind = match dev.prog_if {
            0x30 => "USB 3.x xHCI",
            0x20 => "USB 2.0 EHCI",
            0x10 => "USB 1.1 OHCI",
            0x00 => "USB 1.1 UHCI",
            _ => "USB Controller",
        };
        let mut ver = (0u8, 0u8);
        let mut max_slots = 0u8;
        let mut max_ports = 0u8;
        let mut connected = 0u8;

        if dev.prog_if == 0x30 && dev.bar0_phys != 0 {
            pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
            if vmm::ensure_mmio_mapped(dev.bar0_phys, 8192).is_ok() {
                let base = (HHDM_OFFSET + dev.bar0_phys) as usize;
                unsafe {
                    let cap_dword0 = ptr::read_volatile(base as *const u32);
                    let caplength = (cap_dword0 & 0xFF) as usize;
                    let hciver = ((cap_dword0 >> 16) & 0xFFFF) as u16;
                    let hcsparams1 = ptr::read_volatile((base + 0x04) as *const u32);
                    ver = ((hciver >> 8) as u8, (hciver & 0xFF) as u8);
                    max_slots = (hcsparams1 & 0xFF) as u8;
                    max_ports = ((hcsparams1 >> 24) & 0xFF) as u8;

                    // Inspect Operational Port Status Registers (`OPBASE + 0x400 + 0x10 * i`)
                    let op_base = base + caplength;
                    for p in 0..(max_ports.min(32) as usize) {
                        let portsc = ptr::read_volatile((op_base + 0x400 + p * 0x10) as *const u32);
                        if (portsc & 0x01) != 0 {
                            connected = connected.saturating_add(1);
                        }
                    }
                }
            }
        }

        let info = UsbControllerInfo {
            kind,
            vendor: dev.vendor_name(),
            pci_addr: format!("{:02x}:{:02x}.{}", dev.bus, dev.device, dev.function),
            hci_version: ver,
            max_slots,
            max_ports,
            connected_ports: connected,
            bar0_phys: dev.bar0_phys,
        };
        serial_println!(
            "[USB] {} ({}) {} v{}.{:02x} slots={} ports={} connected={}",
            info.kind,
            info.vendor,
            info.pci_addr,
            info.hci_version.0,
            info.hci_version.1,
            info.max_slots,
            info.max_ports,
            info.connected_ports
        );
        found.push(info);
    }

    *CONTROLLERS.lock() = found;
}

pub fn controllers() -> Vec<UsbControllerInfo> {
    CONTROLLERS.lock().clone()
}
