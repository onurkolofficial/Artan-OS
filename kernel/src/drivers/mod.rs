//! # Hardware Peripheral Drivers (`kernel/src/drivers/mod.rs`)
//!
//! Initializes core Phase 2 platform peripherals (8254 PIT timer, 8042 PS/2
//! keyboard, and dual 8259A PICs) and dispatches hardware IRQs (`0..=15`).

pub mod acpi_aml;
pub mod ahci;
pub mod apic;
pub mod artdrv;
pub mod ata_ide;
pub mod audio;
pub mod battery;
pub mod bluetooth;
pub mod camera;
pub mod cpu;
pub mod display;
pub mod gpu;
pub mod keyboard;
pub mod location;
pub mod mouse;
pub mod net;
pub mod nvme;
pub mod pci;
pub mod pic;
pub mod rtc;
pub mod storage;
pub mod timer;
pub mod usb_xhci;

use artan_shared::BootInfo;
use crate::serial_println;

/// Configures PIT, PS/2 keyboard/mouse, dual 8259A PICs, and probes all Phase 13 hardware.
///
/// Must be called after the IDT and memory subsystem (`PMM`/`VMM`/`Heap`) are ready,
/// and before enabling CPU interrupts (`sti`).
pub fn init(boot_info: &BootInfo) {
    timer::init();
    serial_println!(
        "[DRV] 8254 PIT initialized at {} Hz (10 ms tick).",
        timer::TIMER_HZ
    );

    let boot_dt = rtc::init();
    serial_println!(
        "[DRV] MC146818 CMOS RTC synchronized: {:04}-{:02}-{:02} {:02}:{:02}:{:02} (UTC{:+03}:{:02}).",
        boot_dt.year,
        boot_dt.month,
        boot_dt.day,
        boot_dt.hour,
        boot_dt.minute,
        boot_dt.second,
        boot_dt.tz_offset_mins / 60,
        (boot_dt.tz_offset_mins.abs()) % 60
    );

    keyboard::init();
    serial_println!("[DRV] 8042 PS/2 keyboard controller initialized.");

    mouse::init();
    serial_println!("[DRV] 8042 PS/2 auxiliary mouse initialized (IRQ12).");

    pic::init();
    serial_println!(
        "[DRV] Dual 8259A PIC remapped to vectors {}..={} (IRQ0, IRQ1, IRQ12 active).",
        pic::PIC1_VECTOR_OFFSET,
        pic::PIC2_VECTOR_OFFSET + 7
    );

    ahci::register_live_ram_disk(boot_info.live_disk_addr, boot_info.live_disk_len);

    // Phase 16C Unified Storage Probing: AHCI SATA -> PCIe NVMe -> Legacy ATA/IDE -> Live ISO RAM Disk
    crate::ui::boot_splash::pump_spinner_once();
    let mut ahci_ok = false;
    match ahci::init() {
        Ok(disk) => {
            ahci_ok = true;
            serial_println!(
                "[DRV] AHCI SATA {:02x}:{:02x}.{} port={} model='{}' sectors={} ({} MiB, LBA48={})",
                disk.pci.bus,
                disk.pci.device,
                disk.pci.function,
                disk.port_index,
                disk.model,
                disk.total_sectors,
                (disk.total_sectors * 512) / (1024 * 1024),
                disk.lba48
            );
        }
        Err(err) => {
            serial_println!("[DRV] AHCI probe: {}", err);
        }
    }

    let mut nvme_ok = false;
    match nvme::init() {
        Ok(ndisk) => {
            nvme_ok = true;
            if !ahci_ok {
                ahci::select_root_backend(ahci::RootBackend::Nvme);
                serial_println!(
                    "[DRV] Selected PCIe NVMe '{}' ({} MiB) as primary root block device.",
                    ndisk.model,
                    (ndisk.total_sectors_512 * 512) / (1024 * 1024)
                );
            }
        }
        Err(err) => {
            serial_println!("[DRV] NVMe probe: {}", err);
        }
    }

    let mut ide_ok = false;
    match ata_ide::init() {
        Ok(idisk) => {
            ide_ok = true;
            if !ahci_ok && !nvme_ok {
                ahci::select_root_backend(ahci::RootBackend::AtaIde);
                serial_println!(
                    "[DRV] Selected Legacy ATA/IDE '{}' ({} MiB) as primary root block device.",
                    idisk.model,
                    (idisk.total_sectors * 512) / (1024 * 1024)
                );
            }
        }
        Err(err) => {
            serial_println!("[DRV] ATA/IDE probe: {}", err);
        }
    }

    if !ahci_ok && !nvme_ok && !ide_ok {
        if let Some(ram) = ahci::activate_live_ram_disk() {
            serial_println!(
                "[DRV] Live ISO RAM Disk active: '{}' sectors={} ({} MiB, writable in-memory).",
                ram.model,
                ram.total_sectors,
                (ram.total_sectors * 512) / (1024 * 1024)
            );
        }
    }

    // Phase 13A-13I: Network, Audio, Bluetooth, Battery, Display, GPU, Storage/NVMe, CPU/MADT, USB xHCI
    crate::ui::boot_splash::pump_spinner_once();
    net::init();
    audio::init();
    camera::init();
    crate::ui::boot_splash::pump_spinner_once();
    bluetooth::init();
    location::init();
    battery::init();
    display::init(boot_info.framebuffer);
    crate::ui::boot_splash::pump_spinner_once();
    gpu::init();
    storage::init();
    cpu::init(boot_info.rsdp_addr);
    acpi_aml::init();
    crate::ui::boot_splash::pump_spinner_once();
    apic::init();
    usb_xhci::init();
    crate::ui::boot_splash::pump_spinner_once();
}

/// Dispatches a hardware interrupt (`irq` in `0..=15`) delivered via Local APIC + I/O APIC (or 8259A PIC fallback).
pub fn on_hardware_irq(irq: u8) {
    let use_apic = apic::is_active();
    if !use_apic && pic::is_spurious_irq(irq) {
        return;
    }

    match irq {
        0 => timer::on_tick(),
        1 => keyboard::on_irq1(),
        12 => mouse::on_irq12(),
        _ => {}
    }

    if use_apic {
        apic::send_eoi();
    } else {
        pic::send_eoi(irq);
    }
}
