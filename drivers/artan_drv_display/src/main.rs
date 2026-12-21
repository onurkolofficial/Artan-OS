//! # Artan OS Hardware Display Modeset System Driver (`/System/Drivers/display_modeset.artdrv`)
//!
//! Crash-isolated Ring 3 official `.artdrv` driver implementing live hardware
//! multi-resolution modesetting (`1024x768`, `1280x720`, `1600x900`, `1920x1080`) for:
//! - **Bochs Graphics Adapter (VBE DISPI)** (`0x01CE`/`0x01CF`: QEMU VGA `1234:1111`, VirtualBox `80EE:BEEF`),
//! - **VMware SVGA II (`VMSVGA`)** (PCI `15AD:0405` via authorized `pci_io_bars=0`).

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use libartan_drv::{drv_class, ArtanDriver, DriverContext, DrvPciDevice, PollAction};

const BGA_INDEX_PORT: u16 = 0x01CE;
const BGA_DATA_PORT: u16 = 0x01CF;
const BGA_REG_ID: u16 = 0x00;
const BGA_REG_XRES: u16 = 0x01;
const BGA_REG_YRES: u16 = 0x02;
const BGA_REG_BPP: u16 = 0x03;
const BGA_REG_ENABLE: u16 = 0x04;
const BGA_REG_VIRT_WIDTH: u16 = 0x06;
const BGA_REG_VIRT_HEIGHT: u16 = 0x07;
const BGA_REG_X_OFFSET: u16 = 0x08;
const BGA_REG_Y_OFFSET: u16 = 0x09;

const SVGA_REG_ID: u32 = 0;
const SVGA_REG_ENABLE: u32 = 1;
const SVGA_REG_WIDTH: u32 = 2;
const SVGA_REG_HEIGHT: u32 = 3;
const SVGA_REG_BITS_PER_PIXEL: u32 = 7;
const SVGA_REG_BYTES_PER_LINE: u32 = 12;
const SVGA_REG_FB_START: u32 = 13;
const SVGA_ID_2: u32 = 0x9000_0002;

#[derive(Clone, Copy)]
enum ModesetHw {
    None,
    BochsBga { bga_id: u16 },
    VmwareSvga { io_base: u16 },
}

struct DisplayModesetDriver {
    dev: Option<DrvPciDevice>,
    hw: ModesetHw,
    switches: u32,
    last_mode: String,
}

impl DisplayModesetDriver {
    fn new() -> Self {
        Self {
            dev: None,
            hw: ModesetHw::None,
            switches: 0,
            last_mode: String::from("boot"),
        }
    }

    fn bga_read(ctx: &DriverContext, reg: u16) -> Result<u16, &'static str> {
        ctx.outw(BGA_INDEX_PORT, reg)?;
        ctx.inw(BGA_DATA_PORT)
    }

    fn bga_write(ctx: &DriverContext, reg: u16, val: u16) -> Result<(), &'static str> {
        ctx.outw(BGA_INDEX_PORT, reg)?;
        ctx.outw(BGA_DATA_PORT, val)
    }

    fn svga_read(ctx: &DriverContext, io_base: u16, reg: u32) -> Result<u32, &'static str> {
        ctx.outl(io_base, reg)?;
        ctx.inl(io_base + 1)
    }

    fn svga_write(ctx: &DriverContext, io_base: u16, reg: u32, val: u32) -> Result<(), &'static str> {
        ctx.outl(io_base, reg)?;
        ctx.outl(io_base + 1, val)
    }

    fn apply_mode(&self, ctx: &DriverContext, width: u32, height: u32) -> Result<(u64, u32), &'static str> {
        match self.hw {
            ModesetHw::BochsBga { .. } => {
                Self::bga_write(ctx, BGA_REG_ENABLE, 0x0000)?;
                Self::bga_write(ctx, BGA_REG_XRES, width as u16)?;
                Self::bga_write(ctx, BGA_REG_YRES, height as u16)?;
                Self::bga_write(ctx, BGA_REG_BPP, 32)?;
                Self::bga_write(ctx, BGA_REG_VIRT_WIDTH, width as u16)?;
                Self::bga_write(ctx, BGA_REG_VIRT_HEIGHT, height as u16)?;
                Self::bga_write(ctx, BGA_REG_X_OFFSET, 0)?;
                Self::bga_write(ctx, BGA_REG_Y_OFFSET, 0)?;
                // VBE_DISPI_ENABLED (0x01) | VBE_DISPI_LFB_ENABLED (0x40)
                Self::bga_write(ctx, BGA_REG_ENABLE, 0x0041)?;
                Ok((0, width))
            }
            ModesetHw::VmwareSvga { io_base } => {
                Self::svga_write(ctx, io_base, SVGA_REG_ENABLE, 0)?;
                Self::svga_write(ctx, io_base, SVGA_REG_WIDTH, width)?;
                Self::svga_write(ctx, io_base, SVGA_REG_HEIGHT, height)?;
                Self::svga_write(ctx, io_base, SVGA_REG_BITS_PER_PIXEL, 32)?;
                Self::svga_write(ctx, io_base, SVGA_REG_ENABLE, 1)?;
                let bpl = Self::svga_read(ctx, io_base, SVGA_REG_BYTES_PER_LINE)?;
                let fb_phys = Self::svga_read(ctx, io_base, SVGA_REG_FB_START)? as u64;
                let stride = if bpl >= width * 4 { bpl / 4 } else { width };
                Ok((fb_phys, stride))
            }
            ModesetHw::None => Err("No modeset hardware bound"),
        }
    }
}

impl ArtanDriver for DisplayModesetDriver {
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let devs = ctx.pci_devices();
        for dev in &devs {
            if dev.vendor_id == 0x15AD && dev.device_id == 0x0405 {
                let _ = ctx.pci_enable_bus_master(dev);
                if let Ok(io_base) = ctx.pci_io_bar(dev, 0) {
                    if Self::svga_write(ctx, io_base, SVGA_REG_ID, SVGA_ID_2).is_ok() {
                        if let Ok(id) = Self::svga_read(ctx, io_base, SVGA_REG_ID) {
                            if id == SVGA_ID_2 {
                                self.dev = Some(*dev);
                                self.hw = ModesetHw::VmwareSvga { io_base };
                                return Ok(());
                            }
                        }
                    }
                }
            }
        }
        for dev in &devs {
            if (dev.vendor_id == 0x1234 && dev.device_id == 0x1111)
                || (dev.vendor_id == 0x80EE && dev.device_id == 0xBEEF)
            {
                if let Ok(id) = Self::bga_read(ctx, BGA_REG_ID) {
                    if (0xB0C0..=0xB0C6).contains(&id) {
                        self.dev = Some(*dev);
                        self.hw = ModesetHw::BochsBga { bga_id: id };
                        return Ok(());
                    }
                }
            }
        }
        Err("No Bochs BGA or VMware SVGA II modeset controller responded")
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let dev = self.dev.ok_or("Missing PCI display device")?;
        let bdf = DriverContext::fmt_bdf(&dev);

        let (dev_name, backend_kind, hw_id, label) = match self.hw {
            ModesetHw::BochsBga { bga_id } => (
                format!("Bochs VBE/BGA Controller (id=0x{:04X})", bga_id),
                1u8,
                bga_id as u32,
                "Bochs VBE/BGA Modeset (.artdrv)",
            ),
            ModesetHw::VmwareSvga { io_base } => (
                format!("VMware SVGA II Controller (io=0x{:04X})", io_base),
                2u8,
                io_base as u32,
                "VMware SVGA II Modeset (.artdrv)",
            ),
            ModesetHw::None => return Err("Unprobed display hardware"),
        };

        ctx.register_device(&dev_name, drv_class::DISPLAY, &bdf)?;
        ctx.publish_display_modeset(backend_kind, hw_id, label)?;
        let st = format!("{} | ready (switches=0)", label);
        let _ = ctx.set_status(&st, 0);
        let _ = ctx.publish_event(&format!("Modeset online on {}: {}", bdf, dev_name));
        Ok(())
    }

    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction {
        if let Some((w, h)) = ctx.poll_display_modeset_work() {
            match self.apply_mode(ctx, w, h) {
                Ok((fb_phys, stride)) => {
                    self.switches = self.switches.wrapping_add(1);
                    self.last_mode = format!("{}x{}", w, h);
                    let _ = ctx.complete_display_modeset_work(true, fb_phys, stride);
                    let st = format!("Mode={} | switches={}", self.last_mode, self.switches);
                    let _ = ctx.set_status(&st, self.switches);
                    let _ = ctx.publish_event(&format!("Switched hardware mode -> {}x{} (stride={})", w, h, stride));
                }
                Err(err) => {
                    let _ = ctx.complete_display_modeset_work(false, 0, 0);
                    let _ = ctx.publish_event(&format!("Modeset {}x{} failed: {}", w, h, err));
                }
            }
        }
        PollAction::SleepMs(20)
    }
}

libartan_drv::driver_main!(DisplayModesetDriver::new);
