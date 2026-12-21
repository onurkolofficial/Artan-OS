//! # Artan OS PCI GPU Adapter System Driver (`/System/Drivers/gpu.artdrv`)
//!
//! Crash-isolated Ring 3 official `.artdrv` driver enumerating all PCI Display / GPU
//! controllers (`class 0x03:*`), decoding vendor/device models and BAR0 VRAM apertures,
//! and registering them with the kernel GPU class registry (`kernel/src/drivers/gpu.rs`).

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::vec::Vec;
use libartan_drv::{drv_class, ArtanDriver, DriverContext, DrvPciDevice, PollAction};

struct GpuDriver {
    adapters: Vec<DrvPciDevice>,
    polls: u32,
}

impl GpuDriver {
    fn new() -> Self {
        Self {
            adapters: Vec::new(),
            polls: 0,
        }
    }

    fn identify(dev: &DrvPciDevice) -> (&'static str, &'static str) {
        match (dev.vendor_id, dev.device_id) {
            (0x1234, 0x1111) => ("QEMU / Bochs Standard VGA", "BGA Modeset (.artdrv) + Dirty-Rect"),
            (0x80EE, 0xBEEF) => ("VirtualBox Graphics Adapter", "BGA Modeset (.artdrv) + Dirty-Rect"),
            (0x1AF4, 0x1050) => ("VirtIO-GPU 2D/3D", "VirtIO-GPU / GOP"),
            (0x1B36, 0x0100) => ("QEMU QXL Display", "Linear GOP + Dirty-Rect"),
            (0x15AD, 0x0405) => ("VMware SVGA II", "VMSVGA Modeset (.artdrv) + Dirty-Rect"),
            (0x8086, _) => ("Intel Integrated Graphics", "GOP Framebuffer + Dirty-Rect"),
            (0x1002, _) => ("AMD Radeon Graphics", "GOP Framebuffer + Dirty-Rect"),
            (0x10DE, _) => ("NVIDIA GeForce / Quadro", "GOP Framebuffer + Dirty-Rect"),
            _ => ("PCI Display Adapter", "Linear GOP"),
        }
    }
}

impl ArtanDriver for GpuDriver {
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        self.adapters = ctx.pci_devices();
        if self.adapters.is_empty() {
            return Err("No PCI class 0x03 display controller found");
        }
        Ok(())
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let primary = self.adapters[0];
        let (p_model, _) = Self::identify(&primary);
        let p_bdf = DriverContext::fmt_bdf(&primary);

        ctx.register_device(
            &format!("{} [{:04x}:{:04x}]", p_model, primary.vendor_id, primary.device_id),
            drv_class::DISPLAY,
            &p_bdf,
        )?;

        for dev in &self.adapters {
            let (model, backend) = Self::identify(dev);
            let _ = ctx.publish_gpu_adapter(dev, model, backend);
        }

        let st = format!(
            "{} adapter(s) | BAR0=0x{:X} rev={}",
            self.adapters.len(),
            primary.bar0_phys,
            primary.revision
        );
        let _ = ctx.set_status(&st, self.adapters.len() as u32);
        let _ = ctx.publish_event(&format!("Enumerated {} GPU(s): {} on {}", self.adapters.len(), p_model, p_bdf));
        Ok(())
    }

    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction {
        self.polls = self.polls.wrapping_add(1);
        let primary = self.adapters[0];
        let st = format!(
            "{} GPU(s) | BAR0=0x{:X} | checks={}",
            self.adapters.len(),
            primary.bar0_phys,
            self.polls
        );
        let _ = ctx.set_status(&st, self.polls);
        PollAction::SleepMs(5000)
    }
}

libartan_drv::driver_main!(GpuDriver::new);
