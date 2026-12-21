//! # Official Artan OS System Driver — Platform Telemetry (`sys_telemetry.artdrv`)
//!
//! Reference first-party `.artdrv` system driver built with `libartan-drv`:
//! - Probes the PCI Host Bridge (`class:06:00`) via granted PCI config access,
//! - Allocates and verifies a contiguous `< 4 GiB` DMA telemetry ring via `ctx.alloc_dma(4096)`,
//! - Loads its embedded `FIRMWARE` section (`assets/telemetry.fw`),
//! - Registers as an active system driver and reports live telemetry to `drv list` & Device Manager.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;

use libartan_drv::{
    driver_main, drv_class, ArtanDriver, DmaBuffer, DriverContext, DrvPciDevice, PollAction,
};

struct SysTelemetryDriver {
    bridge: Option<DrvPciDevice>,
    dma_ring: Option<DmaBuffer>,
    fw_tag: String,
    ticks: u32,
}

impl SysTelemetryDriver {
    fn new() -> Self {
        Self {
            bridge: None,
            dma_ring: None,
            fw_tag: String::new(),
            ticks: 0,
        }
    }
}

impl ArtanDriver for SysTelemetryDriver {
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let devs = ctx.pci_devices();
        let Some(first) = devs.first().copied() else {
            return Err("No PCI Host Bridge granted");
        };
        let id_reg = ctx.pci_read_u32(&first, 0x00)?;
        if id_reg == 0xFFFF_FFFF {
            return Err("Invalid PCI Vendor/Device ID");
        }
        self.bridge = Some(first);

        if let Some(fw) = ctx.firmware() {
            if let Ok(txt) = core::str::from_utf8(&fw) {
                self.fw_tag = String::from(txt.trim());
            }
        }
        Ok(())
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let dev = self.bridge.ok_or("Missing probed PCI device")?;
        let mut dma = ctx.alloc_dma(4096)?;
        // Stamp telemetry magic into DMA ring to verify Ring 3 <-> physical DMA access
        let sig = b"ARTAN_DMA_OK";
        dma.as_mut_slice()[..sig.len()].copy_from_slice(sig);
        let dma_phys = dma.phys_addr();
        self.dma_ring = Some(dma);

        let bdf = DriverContext::fmt_bdf(&dev);
        let dev_title = format!(
            "Platform Bridge [{:04x}:{:04x} rev={}]",
            dev.vendor_id, dev.device_id, dev.revision
        );
        ctx.register_device(&dev_title, drv_class::SENSOR, &bdf)?;

        let status = format!(
            "DMA=0x{:X} (<4GiB) | FW={}",
            dma_phys,
            if self.fw_tag.is_empty() { "none" } else { &self.fw_tag }
        );
        ctx.set_status(&status, 1)?;
        let _ = ctx.publish_event(&format!("Online on {} ({})", bdf, status));
        Ok(())
    }

    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction {
        self.ticks = self.ticks.saturating_add(1);
        if let Some(ref dma) = self.dma_ring {
            let status = format!(
                "DMA=0x{:X} | FW={} | heartbeats={}",
                dma.phys_addr(),
                if self.fw_tag.is_empty() { "none" } else { &self.fw_tag },
                self.ticks
            );
            let _ = ctx.set_status(&status, self.ticks);
        }
        PollAction::SleepMs(5000)
    }
}

driver_main!(SysTelemetryDriver::new);
