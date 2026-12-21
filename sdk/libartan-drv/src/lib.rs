//! # Artan OS Driver Developer SDK (`sdk/libartan-drv`)
//!
//! Pure `#![no_std]` + `alloc` SDK for writing crash-isolated Artan OS **System Drivers**
//! (`/System/Drivers/*.artdrv`), future built-in drivers, and **3rd-Party Vendor Drivers**
//! (`/Artan/Drivers/*.artdrv`).
//!
//! ## Lifecycle
//! Implement [`ArtanDriver`] (`on_probe` -> `on_start` -> `on_poll` -> `on_stop`) and wire
//! the binary entry point with [`driver_main!`]. All PCI, MMIO BAR, DMA, and Port I/O access
//! is strictly validated by the kernel against the driver's signed `driver.manifest` grants.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::size_of;
use core::ptr;

pub use libartan;
pub use libartan::artdrv::drv_class;
pub use libartan::{drv_op, DrvOpDesc, DrvPciDevice, ARTAN_OS_VERSION};

/// Control decision returned by [`ArtanDriver::on_poll`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PollAction {
    /// Sleep `ms` milliseconds before the next `on_poll` invocation.
    SleepMs(u64),
    /// Cleanly stop, unregister, and exit the driver process.
    Stop,
}

/// Safe bounds-checked volatile MMIO window mapped from an authorized PCI BAR.
pub struct MmioRegion {
    virt_base: u64,
    phys_base: u64,
    byte_len: usize,
}

impl MmioRegion {
    #[inline]
    pub fn phys_addr(&self) -> u64 {
        self.phys_base
    }

    #[inline]
    pub fn virt_addr(&self) -> u64 {
        self.virt_base
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.byte_len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.byte_len == 0
    }

    pub fn read_u8(&self, offset: usize) -> Option<u8> {
        if offset >= self.byte_len {
            return None;
        }
        Some(unsafe { ptr::read_volatile((self.virt_base as usize + offset) as *const u8) })
    }

    pub fn write_u8(&self, offset: usize, val: u8) -> bool {
        if offset >= self.byte_len {
            return false;
        }
        unsafe { ptr::write_volatile((self.virt_base as usize + offset) as *mut u8, val) };
        true
    }

    pub fn read_u16(&self, offset: usize) -> Option<u16> {
        if offset + 2 > self.byte_len {
            return None;
        }
        Some(unsafe { ptr::read_volatile((self.virt_base as usize + offset) as *const u16) })
    }

    pub fn write_u16(&self, offset: usize, val: u16) -> bool {
        if offset + 2 > self.byte_len {
            return false;
        }
        unsafe { ptr::write_volatile((self.virt_base as usize + offset) as *mut u16, val) };
        true
    }

    pub fn read_u32(&self, offset: usize) -> Option<u32> {
        if offset + 4 > self.byte_len {
            return None;
        }
        Some(unsafe { ptr::read_volatile((self.virt_base as usize + offset) as *const u32) })
    }

    pub fn write_u32(&self, offset: usize, val: u32) -> bool {
        if offset + 4 > self.byte_len {
            return false;
        }
        unsafe { ptr::write_volatile((self.virt_base as usize + offset) as *mut u32, val) };
        true
    }
}

/// RAII contiguous `< 4 GiB` DMA buffer mapped into the driver's Ring 3 address space.
/// Automatically released back to the kernel PMM on [`Drop`] or process termination.
pub struct DmaBuffer {
    virt_addr: u64,
    phys_addr: u64,
    byte_len: usize,
}

impl DmaBuffer {
    #[inline]
    pub fn phys_addr(&self) -> u64 {
        self.phys_addr
    }

    #[inline]
    pub fn virt_addr(&self) -> u64 {
        self.virt_addr
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.byte_len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.byte_len == 0
    }

    pub fn as_slice(&self) -> &[u8] {
        unsafe { core::slice::from_raw_parts(self.virt_addr as *const u8, self.byte_len) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { core::slice::from_raw_parts_mut(self.virt_addr as *mut u8, self.byte_len) }
    }
}

impl Drop for DmaBuffer {
    fn drop(&mut self) {
        if self.virt_addr != 0 {
            let mut desc = DrvOpDesc {
                virt_addr: self.virt_addr,
                ..DrvOpDesc::default()
            };
            let _ = drv_syscall(drv_op::DMA_FREE, &mut desc);
            self.virt_addr = 0;
        }
    }
}

/// Raw `SYS_DRV_OP (51)` wrapper.
#[inline]
pub fn drv_syscall(op: u64, desc: &mut DrvOpDesc) -> Result<(), &'static str> {
    let r = libartan::syscall2(
        libartan::SYS_DRV_OP,
        op,
        (desc as *mut DrvOpDesc) as u64,
    );
    if r == libartan::SYSCALL_ERR {
        Err("SYS_DRV_OP failed or denied")
    } else {
        Ok(())
    }
}

/// Safe driver execution context exposing authorized PCI, MMIO, DMA, Port I/O, and firmware APIs.
pub struct DriverContext {
    driver_id: String,
    registered: bool,
}

impl DriverContext {
    pub fn new(driver_id: &str) -> Self {
        Self {
            driver_id: String::from(driver_id),
            registered: false,
        }
    }

    #[inline]
    pub fn driver_id(&self) -> &str {
        &self.driver_id
    }

    #[inline]
    pub fn pid(&self) -> u64 {
        libartan::getpid()
    }

    #[inline]
    pub fn uptime_ms(&self) -> u64 {
        libartan::uptime_ms()
    }

    /// Registers this driver as active with the kernel Driver Manager & Device Manager.
    pub fn register_device(
        &mut self,
        device_name: &str,
        class_id: u32,
        bus_addr: &str,
    ) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            value_or_class: class_id,
            in_ptr: device_name.as_ptr() as u64,
            in_len: device_name.len() as u64,
            ..DrvOpDesc::default()
        };
        let b = bus_addr.as_bytes();
        let n = b.len().min(44);
        desc.extra[..n].copy_from_slice(&b[..n]);
        desc.extra_len = n as u32;
        drv_syscall(drv_op::REGISTER, &mut desc)?;
        self.registered = true;
        Ok(())
    }

    /// Updates live status text and processed operation counter displayed by `drv list` & Device Manager.
    pub fn set_status(&self, status: &str, ops_count: u32) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            flags_or_aux: ops_count,
            in_ptr: status.as_ptr() as u64,
            in_len: status.len() as u64,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::SET_STATUS, &mut desc)
    }

    /// Publishes an event message onto the Artan OS kernel Driver Bus.
    pub fn publish_event(&self, message: &str) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            in_ptr: message.as_ptr() as u64,
            in_len: message.len() as u64,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::PUBLISH_EVENT, &mut desc)
    }

    /// Enumerates PCI devices matching this driver's manifest `pci_match` grant.
    pub fn pci_devices(&self) -> Vec<DrvPciDevice> {
        let mut buf = [DrvPciDevice::default(); 16];
        let mut desc = DrvOpDesc {
            out_ptr: buf.as_mut_ptr() as u64,
            out_cap: (buf.len() * size_of::<DrvPciDevice>()) as u64,
            ..DrvOpDesc::default()
        };
        if drv_syscall(drv_op::PCI_ENUM, &mut desc).is_ok() {
            let cnt = (desc.out_len as usize).min(buf.len());
            buf[..cnt].to_vec()
        } else {
            Vec::new()
        }
    }

    /// Reads a 32-bit aligned PCI configuration register on an authorized device.
    pub fn pci_read_u32(&self, dev: &DrvPciDevice, offset: u8) -> Result<u32, &'static str> {
        let mut desc = DrvOpDesc {
            bus: dev.bus,
            device: dev.device,
            function: dev.function,
            port_or_offset: (offset & 0xFC) as u32,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::PCI_CFG_READ, &mut desc)?;
        Ok(desc.value_or_class)
    }

    /// Writes a 32-bit aligned PCI configuration register on an authorized device.
    pub fn pci_write_u32(
        &self,
        dev: &DrvPciDevice,
        offset: u8,
        value: u32,
    ) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            bus: dev.bus,
            device: dev.device,
            function: dev.function,
            port_or_offset: (offset & 0xFC) as u32,
            value_or_class: value,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::PCI_CFG_WRITE, &mut desc)
    }

    /// Enables Bus Master DMA and MMIO/IO space decoding on an authorized PCI device.
    pub fn pci_enable_bus_master(&self, dev: &DrvPciDevice) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            bus: dev.bus,
            device: dev.device,
            function: dev.function,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::PCI_ENABLE_BUSMASTER, &mut desc)
    }

    /// Maps an authorized PCI Memory BAR (`bar_idx` declared in `mmio_bars`) into Ring 3 space.
    pub fn map_bar(
        &self,
        dev: &DrvPciDevice,
        bar_idx: u8,
        byte_len: usize,
    ) -> Result<MmioRegion, &'static str> {
        let mut desc = DrvOpDesc {
            bus: dev.bus,
            device: dev.device,
            function: dev.function,
            bar_or_width: bar_idx,
            byte_len: byte_len as u64,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::MAP_BAR, &mut desc)?;
        Ok(MmioRegion {
            virt_base: desc.virt_addr,
            phys_base: desc.phys_addr,
            byte_len: desc.byte_len as usize,
        })
    }

    /// Allocates a contiguous `< 4 GiB` zeroed physical DMA buffer bounded by manifest `dma_max_kib`.
    pub fn alloc_dma(&self, byte_len: usize) -> Result<DmaBuffer, &'static str> {
        let mut desc = DrvOpDesc {
            byte_len: byte_len as u64,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::DMA_ALLOC, &mut desc)?;
        Ok(DmaBuffer {
            virt_addr: desc.virt_addr,
            phys_addr: desc.phys_addr,
            byte_len: desc.byte_len as usize,
        })
    }

    /// Reads 8/16/32 bits from a whitelisted x86 I/O port (`io_ports` in `driver.manifest`).
    pub fn io_read(&self, port: u16, width: u8) -> Result<u32, &'static str> {
        let mut desc = DrvOpDesc {
            bar_or_width: width,
            port_or_offset: port as u32,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::IO_READ, &mut desc)?;
        Ok(desc.value_or_class)
    }

    pub fn inb(&self, port: u16) -> Result<u8, &'static str> {
        self.io_read(port, 1).map(|v| v as u8)
    }

    pub fn inw(&self, port: u16) -> Result<u16, &'static str> {
        self.io_read(port, 2).map(|v| v as u16)
    }

    pub fn inl(&self, port: u16) -> Result<u32, &'static str> {
        self.io_read(port, 4)
    }

    /// Writes 8/16/32 bits to a whitelisted x86 I/O port (`io_ports` in `driver.manifest`).
    pub fn io_write(&self, port: u16, width: u8, val: u32) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            bar_or_width: width,
            port_or_offset: port as u32,
            value_or_class: val,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::IO_WRITE, &mut desc)
    }

    pub fn outb(&self, port: u16, val: u8) -> Result<(), &'static str> {
        self.io_write(port, 1, val as u32)
    }

    pub fn outw(&self, port: u16, val: u16) -> Result<(), &'static str> {
        self.io_write(port, 2, val as u32)
    }

    pub fn outl(&self, port: u16, val: u32) -> Result<(), &'static str> {
        self.io_write(port, 4, val)
    }

    /// Reads the optional embedded `FIRMWARE` section from this `.artdrv` container.
    pub fn firmware(&self) -> Option<Vec<u8>> {
        let mut probe = DrvOpDesc::default();
        drv_syscall(drv_op::GET_FIRMWARE, &mut probe).ok()?;
        let total = probe.byte_len as usize;
        if total == 0 {
            return Some(Vec::new());
        }
        let mut buf = vec![0u8; total];
        let mut fetch = DrvOpDesc {
            out_ptr: buf.as_mut_ptr() as u64,
            out_cap: total as u64,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::GET_FIRMWARE, &mut fetch).ok()?;
        buf.truncate(fetch.out_len as usize);
        Some(buf)
    }

    /// Formats a PCI BDF address (`"00:02.0"`).
    pub fn fmt_bdf(dev: &DrvPciDevice) -> String {
        format!("{:02x}:{:02x}.{}", dev.bus, dev.device, dev.function)
    }

    /// Sleeps the driver process for `ms` milliseconds (`10 ms` tick resolution).
    pub fn sleep_ms(&self, ms: u64) {
        libartan::sleep_ms(ms);
    }

    /// Returns the x86 I/O-space BAR base port (`pci_io_bars` in `driver.manifest`).
    pub fn pci_io_bar(&self, dev: &DrvPciDevice, bar_idx: u8) -> Result<u16, &'static str> {
        let mut desc = DrvOpDesc {
            bus: dev.bus,
            device: dev.device,
            function: dev.function,
            bar_or_width: bar_idx,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::GET_PCI_IO_BAR, &mut desc)?;
        Ok(desc.port_or_offset as u16)
    }

    /// Publishes Bluetooth HCI controller discovery state to the kernel Bluetooth subsystem.
    pub fn publish_bluetooth_state(
        &self,
        controller_name: &str,
        hw_present: bool,
    ) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            value_or_class: drv_class::BLUETOOTH,
            flags_or_aux: if hw_present { 1 } else { 0 },
            in_ptr: controller_name.as_ptr() as u64,
            in_len: controller_name.len() as u64,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::PUBLISH_STATE, &mut desc)
    }

    /// Publishes ACPI EC battery & power source telemetry to the kernel Power subsystem.
    pub fn publish_battery_state(
        &self,
        ec_detected: bool,
        battery_present: bool,
        ac_online: bool,
        charging: bool,
        percent: u8,
        ec_stat: u8,
    ) -> Result<(), &'static str> {
        let flags = (if ec_detected { 1 } else { 0 })
            | (if battery_present { 2 } else { 0 })
            | (if ac_online { 4 } else { 0 })
            | (if charging { 8 } else { 0 })
            | ((percent as u32) << 8);
        let mut desc = DrvOpDesc {
            value_or_class: drv_class::POWER,
            flags_or_aux: flags,
            port_or_offset: ec_stat as u32,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::PUBLISH_STATE, &mut desc)
    }

    /// Publishes a discovered PCI Display/GPU adapter record to the kernel GPU registry.
    pub fn publish_gpu_adapter(
        &self,
        dev: &DrvPciDevice,
        model_name: &str,
        backend_label: &str,
    ) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            bus: dev.bus,
            device: dev.device,
            function: dev.function,
            bar_or_width: 0,
            port_or_offset: ((dev.device_id as u32) << 16) | (dev.vendor_id as u32),
            value_or_class: drv_class::DISPLAY,
            flags_or_aux: ((dev.irq_line as u32) << 8) | (dev.revision as u32),
            phys_addr: dev.bar0_phys,
            in_ptr: model_name.as_ptr() as u64,
            in_len: model_name.len() as u64,
            ..DrvOpDesc::default()
        };
        let b = backend_label.as_bytes();
        let n = b.len().min(44);
        desc.extra[..n].copy_from_slice(&b[..n]);
        desc.extra_len = n as u32;
        drv_syscall(drv_op::PUBLISH_STATE, &mut desc)
    }

    /// Publishes the active hardware display modesetting backend (`1=BochsBga`, `2=VmwareSvga`).
    pub fn publish_display_modeset(
        &self,
        backend_kind: u8,
        hw_id_or_port: u32,
        label: &str,
    ) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            bar_or_width: 1,
            port_or_offset: hw_id_or_port,
            value_or_class: drv_class::DISPLAY,
            flags_or_aux: backend_kind as u32,
            in_ptr: label.as_ptr() as u64,
            in_len: label.len() as u64,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::PUBLISH_STATE, &mut desc)
    }

    /// Polls for a pending display resolution change `(width, height)` requested by the OS.
    pub fn poll_display_modeset_work(&self) -> Option<(u32, u32)> {
        let mut desc = DrvOpDesc {
            value_or_class: drv_class::DISPLAY,
            ..DrvOpDesc::default()
        };
        if drv_syscall(drv_op::POLL_WORK, &mut desc).is_ok() && desc.flags_or_aux != 0 {
            let w = (desc.port_or_offset >> 16) & 0xFFFF;
            let h = desc.port_or_offset & 0xFFFF;
            Some((w, h))
        } else {
            None
        }
    }

    /// Reports hardware display modeset completion (`fb_phys = 0` keeps existing GOP base).
    pub fn complete_display_modeset_work(
        &self,
        ok: bool,
        fb_phys: u64,
        stride_pixels: u32,
    ) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            value_or_class: drv_class::DISPLAY,
            flags_or_aux: if ok { 1 } else { 0 },
            phys_addr: fb_phys,
            port_or_offset: stride_pixels,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::COMPLETE_WORK, &mut desc)
    }

    /// Publishes an active hardware DMA audio engine (`backend`: `1=IntelHdaDma`, `2=Ac97Dma`).
    #[allow(clippy::too_many_arguments)]
    pub fn publish_audio_engine(
        &self,
        controller_name: &str,
        backend_kind: u8,
        hda_present: bool,
        hda_maj: u8,
        hda_min: u8,
        codec_mask: u16,
        dac_nid: u8,
        pin_nid: u8,
        dma_ready: bool,
    ) -> Result<(), &'static str> {
        let flags = (if hda_present { 1 } else { 0 })
            | (if dma_ready { 2 } else { 0 })
            | (((backend_kind & 0x3) as u32) << 2)
            | ((dac_nid as u32) << 8)
            | ((pin_nid as u32) << 16)
            | (((hda_maj & 0x0F) as u32) << 24)
            | (((hda_min & 0x0F) as u32) << 28);
        let mut desc = DrvOpDesc {
            value_or_class: drv_class::AUDIO,
            flags_or_aux: flags,
            port_or_offset: codec_mask as u32,
            in_ptr: controller_name.as_ptr() as u64,
            in_len: controller_name.len() as u64,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::PUBLISH_STATE, &mut desc)
    }

    /// Drains pending 48 kHz 16-bit interleaved stereo PCM bytes from the kernel audio mixer FIFO.
    /// Returns `(bytes_read, master_volume, muted)`.
    pub fn poll_audio_pcm_work(&self, out_buf: &mut [u8]) -> (usize, u8, bool) {
        let mut desc = DrvOpDesc {
            value_or_class: drv_class::AUDIO,
            out_ptr: out_buf.as_mut_ptr() as u64,
            out_cap: out_buf.len() as u64,
            ..DrvOpDesc::default()
        };
        if drv_syscall(drv_op::POLL_WORK, &mut desc).is_ok() {
            let vol = (desc.port_or_offset & 0xFF) as u8;
            let muted = ((desc.port_or_offset >> 8) & 1) != 0;
            ((desc.out_len as usize).min(out_buf.len()), vol, muted)
        } else {
            (0, 0, true)
        }
    }

    /// Reports completed DMA audio stereo PCM frames back to the kernel audio mixer.
    pub fn complete_audio_pcm_work(&self, frames_played: u64) -> Result<(), &'static str> {
        let mut desc = DrvOpDesc {
            value_or_class: drv_class::AUDIO,
            byte_len: frames_played,
            ..DrvOpDesc::default()
        };
        drv_syscall(drv_op::COMPLETE_WORK, &mut desc)
    }

    fn unregister_if_needed(&mut self) {
        if self.registered {
            let mut desc = DrvOpDesc::default();
            let _ = drv_syscall(drv_op::UNREGISTER, &mut desc);
            self.registered = false;
        }
    }
}

/// Core lifecycle trait implemented by every Artan OS `.artdrv` system or 3rd-party driver.
pub trait ArtanDriver {
    /// Inspects matched hardware / firmware and verifies device compatibility.
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str>;

    /// Initializes hardware, allocates DMA/MMIO, and calls `ctx.register_device(...)`.
    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str>;

    /// Periodic servicing loop invoked according to the returned [`PollAction`].
    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction;

    /// Optional cleanup hook executed prior to driver exit.
    fn on_stop(&mut self, _ctx: &mut DriverContext) {}
}

/// Runs an [`ArtanDriver`] implementation through its standard Artan OS lifecycle.
pub fn run_driver<D: ArtanDriver>(driver_id: &str, mut driver: D) -> i32 {
    let mut ctx = DriverContext::new(driver_id);

    if let Err(err) = driver.on_probe(&mut ctx) {
        let _ = ctx.publish_event(&format!("probe failed: {}", err));
        return 1;
    }

    if let Err(err) = driver.on_start(&mut ctx) {
        let _ = ctx.publish_event(&format!("start failed: {}", err));
        return 2;
    }

    loop {
        match driver.on_poll(&mut ctx) {
            PollAction::SleepMs(ms) => {
                if ms == 0 {
                    libartan::yield_now();
                } else {
                    libartan::sleep_ms(ms.max(10));
                }
            }
            PollAction::Stop => break,
        }
    }

    driver.on_stop(&mut ctx);
    ctx.unregister_if_needed();
    0
}

/// Management helper for apps (e.g. Device Manager) to list all discovered/loaded `.artdrv` drivers.
pub fn list_drivers() -> String {
    let mut buf = vec![0u8; 8192];
    let mut desc = DrvOpDesc {
        out_ptr: buf.as_mut_ptr() as u64,
        out_cap: buf.len() as u64,
        ..DrvOpDesc::default()
    };
    if drv_syscall(drv_op::LIST_DRIVERS, &mut desc).is_ok() {
        let n = (desc.out_len as usize).min(buf.len());
        String::from(core::str::from_utf8(&buf[..n]).unwrap_or(""))
    } else {
        String::new()
    }
}

/// Declares the `_start` Ring 3 entry point and heap allocator for a standalone `.artdrv` driver.
#[macro_export]
macro_rules! driver_main {
    ($ctor:expr) => {
        $crate::libartan::entry_point!(__artan_drv_entry);
        fn __artan_drv_entry(args: &str) -> i32 {
            let drv = ($ctor)();
            $crate::run_driver(args, drv)
        }
    };
}
