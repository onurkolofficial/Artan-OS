//! # Reference 3rd-Party Vendor Driver (`sample_vendor_gpu.artdrv`)
//!
//! Demonstrates how third-party hardware vendors build crash-isolated Ring 3 drivers
//! for Artan OS using `sdk/libartan-drv`:
//! - Matches PCI display controllers (`1234:1111`, `1AF4:1050`, `15AD:0405`, `80EE:BEEF`),
//! - Maps a 4 KiB window of granted `BAR0` MMIO via `ctx.map_bar(dev, 0, 4096)`,
//! - Verifies kernel sandbox enforcement (unauthorized I/O port reads are cleanly rejected),
//! - Registers its device status with the Artan OS Driver Manager & Device Manager.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;

use libartan_drv::{
    driver_main, drv_class, ArtanDriver, DriverContext, DrvPciDevice, MmioRegion, PollAction,
};

struct VendorGpuProbe {
    gpu: Option<DrvPciDevice>,
    bar0: Option<MmioRegion>,
    sandbox_ok: bool,
    polls: u32,
}

impl VendorGpuProbe {
    fn new() -> Self {
        Self {
            gpu: None,
            bar0: None,
            sandbox_ok: false,
            polls: 0,
        }
    }
}

impl ArtanDriver for VendorGpuProbe {
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let devs = ctx.pci_devices();
        let Some(gpu) = devs.first().copied() else {
            return Err("No matching vendor display adapter");
        };
        let _cmd_status = ctx.pci_read_u32(&gpu, 0x04)?;
        self.gpu = Some(gpu);
        Ok(())
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let gpu = self.gpu.ok_or("Missing GPU")?;
        let mmio = ctx.map_bar(&gpu, 0, 4096)?;
        let sample_word = mmio.read_u32(0).unwrap_or(0);
        let bar_phys = mmio.phys_addr();
        self.bar0 = Some(mmio);

        // Verify least-privilege sandbox: unauthorized I/O port access MUST fail cleanly!
        self.sandbox_ok = ctx.inb(0x3F8).is_err();

        let bdf = DriverContext::fmt_bdf(&gpu);
        let name = format!(
            "3P Display Adapter [{:04x}:{:04x}]",
            gpu.vendor_id, gpu.device_id
        );
        ctx.register_device(&name, drv_class::DISPLAY, &bdf)?;

        let status = format!(
            "BAR0=0x{:X} (px0=0x{:08X}) | Sandbox={}",
            bar_phys,
            sample_word,
            if self.sandbox_ok { "OK" } else { "FAIL" }
        );
        ctx.set_status(&status, 1)?;
        let _ = ctx.publish_event(&format!("3rd-party GPU probe online on {} ({})", bdf, status));
        Ok(())
    }

    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction {
        self.polls = self.polls.saturating_add(1);
        if let Some(ref bar0) = self.bar0 {
            let status = format!(
                "BAR0=0x{:X} | Sandbox={} | polls={}",
                bar0.phys_addr(),
                if self.sandbox_ok { "OK" } else { "FAIL" },
                self.polls
            );
            let _ = ctx.set_status(&status, self.polls);
        }
        PollAction::SleepMs(5000)
    }
}

driver_main!(VendorGpuProbe::new);
