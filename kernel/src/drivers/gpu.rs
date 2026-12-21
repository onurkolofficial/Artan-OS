//! # Graphics Card (GPU) Class Registry (`kernel/src/drivers/gpu.rs`)
//!
//! Kernel PCI Display/GPU adapter registry populated by the isolated Ring 3 system
//! driver `/System/Drivers/gpu.artdrv` (`artan.drv.gpu`) and 3rd-party GPU `.artdrv`
//! drivers.

use alloc::string::String;
use alloc::vec::Vec;

use crate::serial_println;
use crate::sync::IrqSpinLock;

#[derive(Debug, Clone)]
pub struct GpuDeviceInfo {
    pub owner_pid: u64,
    pub name: String,
    pub pci_addr: String,
    pub vendor_id: u16,
    pub device_id: u16,
    pub revision: u8,
    pub irq_line: u8,
    pub bar0_phys: u64,
    pub backend: String,
}

static GPUS: IrqSpinLock<Vec<GpuDeviceInfo>> = IrqSpinLock::new(Vec::new());

/// Initializes the kernel GPU adapter registry (PCI enumeration runs in `gpu.artdrv`).
pub fn init() {
    GPUS.lock().clear();
    serial_println!("[GPU] Class registry ready (awaiting /System/Drivers/gpu.artdrv).");
}

/// Registers or updates a PCI GPU adapter reported by an authorized `.artdrv` display driver.
pub fn register_artdrv_adapter(rec: GpuDeviceInfo) {
    let mut list = GPUS.lock();
    if let Some(existing) = list.iter_mut().find(|g| g.pci_addr == rec.pci_addr) {
        *existing = rec.clone();
    } else {
        list.push(rec.clone());
    }
    serial_println!(
        "[GPU] .artdrv bound (PID={}): {} ({}) [{:04x}:{:04x} rev={}] BAR0=0x{:x} IRQ={} ({})",
        rec.owner_pid,
        rec.name,
        rec.pci_addr,
        rec.vendor_id,
        rec.device_id,
        rec.revision,
        rec.bar0_phys,
        rec.irq_line,
        rec.backend
    );
}

/// Removes GPU adapter records owned by a `.artdrv` driver upon exit or unload.
pub fn on_driver_exit(pid: u64) {
    let mut list = GPUS.lock();
    let before = list.len();
    list.retain(|g| g.owner_pid != pid);
    if list.len() != before {
        serial_println!("[GPU] .artdrv unbound (PID={}): removed {} adapter(s).", pid, before - list.len());
    }
}

/// Returns all currently registered PCI GPU adapters.
pub fn adapters() -> Vec<GpuDeviceInfo> {
    GPUS.lock().clone()
}
