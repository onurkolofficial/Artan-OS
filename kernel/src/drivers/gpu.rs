//! # Graphics Card (GPU) PCI Driver & Diagnostics (`kernel/src/drivers/gpu.rs`)
//!
//! Phase 13F graphics adapter discovery enumerating PCI Display Controllers
//! (`class = 0x03`: QEMU/Bochs VGA `1234:1111`, VirtIO-GPU `1AF4:1050`, Intel,
//! AMD, NVIDIA, VMware) and exposing BAR0 VRAM aperture & pipeline metrics.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::drivers::pci::{self, PCI_CLASS_DISPLAY};
use crate::sync::IrqSpinLock;
use crate::serial_println;

#[derive(Debug, Clone)]
pub struct GpuDeviceInfo {
    pub name: String,
    pub pci_addr: String,
    pub vendor_id: u16,
    pub device_id: u16,
    pub revision: u8,
    pub irq_line: u8,
    pub bar0_phys: u64,
    pub backend: &'static str,
}

static GPUS: IrqSpinLock<Vec<GpuDeviceInfo>> = IrqSpinLock::new(Vec::new());

/// Enumerates all PCI display / GPU adapters on the system bus.
pub fn init() {
    let devs = pci::enumerate_all();
    let mut list = Vec::new();

    for dev in devs {
        if dev.class_code != PCI_CLASS_DISPLAY {
            continue;
        }
        let (model, backend) = match (dev.vendor_id, dev.device_id) {
            (0x1234, 0x1111) => ("QEMU / Bochs Standard VGA", "BGA Hardware Modeset + Dirty-Rect"),
            (0x80EE, 0xBEEF) => ("VirtualBox Graphics Adapter", "BGA Hardware Modeset + Dirty-Rect"),
            (0x1AF4, 0x1050) => ("VirtIO-GPU 2D/3D", "VirtIO-GPU / GOP"),
            (0x1B36, 0x0100) => ("QEMU QXL Display", "Linear GOP + Dirty-Rect"),
            (0x15AD, 0x0405) => ("VMware SVGA II", "VMSVGA Hardware Modeset + Dirty-Rect"),
            (0x8086, _) => ("Intel Integrated Graphics", "GOP Framebuffer + Dirty-Rect"),
            (0x1002, _) => ("AMD Radeon Graphics", "GOP Framebuffer + Dirty-Rect"),
            (0x10DE, _) => ("NVIDIA GeForce / Quadro", "GOP Framebuffer + Dirty-Rect"),
            _ => ("PCI Display Adapter", "Linear GOP"),
        };
        let rec = GpuDeviceInfo {
            name: String::from(model),
            pci_addr: format!("{:02x}:{:02x}.{}", dev.bus, dev.device, dev.function),
            vendor_id: dev.vendor_id,
            device_id: dev.device_id,
            revision: dev.revision,
            irq_line: dev.irq_line,
            bar0_phys: dev.bar0_phys,
            backend,
        };
        serial_println!(
            "[GPU] {} ({}) [{:04x}:{:04x} rev={}] BAR0=0x{:x} IRQ={}",
            rec.name,
            rec.pci_addr,
            rec.vendor_id,
            rec.device_id,
            rec.revision,
            rec.bar0_phys,
            rec.irq_line
        );
        list.push(rec);
    }

    if list.is_empty() {
        serial_println!("[GPU] No PCI class 0x03 display found; relying on UEFI GOP.");
    }
    *GPUS.lock() = list;
}

/// Returns all discovered PCI GPU adapters.
pub fn adapters() -> Vec<GpuDeviceInfo> {
    GPUS.lock().clone()
}
