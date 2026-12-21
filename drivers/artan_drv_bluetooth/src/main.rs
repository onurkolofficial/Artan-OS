//! # Artan OS Bluetooth HCI System Driver (`/System/Drivers/bluetooth.artdrv`)
//!
//! Crash-isolated Ring 3 official `.artdrv` driver probing PCI Wireless Bluetooth HCI
//! controllers (`class 0x0D:0x11`) and managing Bluetooth controller state with the
//! kernel Bluetooth class subsystem (`kernel/src/drivers/bluetooth.rs`).

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use libartan_drv::{drv_class, ArtanDriver, DriverContext, DrvPciDevice, PollAction};

struct BluetoothDriver {
    pci_dev: Option<DrvPciDevice>,
    controller_name: String,
    hw_present: bool,
    polls: u32,
}

impl BluetoothDriver {
    fn new() -> Self {
        Self {
            pci_dev: None,
            controller_name: String::new(),
            hw_present: false,
            polls: 0,
        }
    }

    fn vendor_name(vid: u16) -> &'static str {
        match vid {
            0x8086 => "Intel",
            0x10EC => "Realtek",
            0x14E4 => "Broadcom",
            0x168C | 0x17CB => "Qualcomm",
            0x1AF4 => "VirtIO",
            _ => "PCI Vendor",
        }
    }
}

impl ArtanDriver for BluetoothDriver {
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let devs = ctx.pci_devices();
        if let Some(dev) = devs.first().copied() {
            self.pci_dev = Some(dev);
            self.hw_present = true;
            self.controller_name = format!(
                "{} Bluetooth HCI ({:04x}:{:04x})",
                Self::vendor_name(dev.vendor_id),
                dev.vendor_id,
                dev.device_id
            );
        } else {
            self.hw_present = false;
            self.controller_name = String::from("Artan Virtual Bluetooth HCI (.artdrv)");
        }
        Ok(())
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let bus_addr = self
            .pci_dev
            .as_ref()
            .map(DriverContext::fmt_bdf)
            .unwrap_or_else(|| String::from("virtual:hci0"));

        ctx.register_device(&self.controller_name, drv_class::BLUETOOTH, &bus_addr)?;
        ctx.publish_bluetooth_state(&self.controller_name, self.hw_present)?;
        let st = if self.hw_present {
            format!("HCI Ready on {}", bus_addr)
        } else {
            String::from("Virtual HCI Ready (no PCI 0D:11 adapter)")
        };
        let _ = ctx.set_status(&st, 1);
        let _ = ctx.publish_event(&format!("{} | {}", self.controller_name, st));
        Ok(())
    }

    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction {
        self.polls = self.polls.wrapping_add(1);
        let st = if self.hw_present {
            format!("HCI Active | checks={}", self.polls)
        } else {
            format!("Virtual HCI Active | checks={}", self.polls)
        };
        let _ = ctx.set_status(&st, self.polls);
        PollAction::SleepMs(4000)
    }
}

libartan_drv::driver_main!(BluetoothDriver::new);
