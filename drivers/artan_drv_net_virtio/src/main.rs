//! # Artan OS VirtIO-Net Ethernet System Driver (`/System/Drivers/net_virtio.artdrv`)
//!
//! Crash-isolated Ring 3 official `.artdrv` driver implementing Legacy VirtIO PCI
//! Split Virtqueues (`I/O BAR0`) bridged to `kernel/src/drivers/net/mod.rs`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::size_of;
use core::ptr;
use core::sync::atomic::{fence, Ordering};

use libartan_drv::{drv_class, ArtanDriver, DmaBuffer, DriverContext, DrvPciDevice, PollAction};

const REG_DEV_FEATURES: u16 = 0x00;
const REG_DRV_FEATURES: u16 = 0x04;
const REG_QUEUE_PFN: u16 = 0x08;
const REG_QUEUE_SIZE: u16 = 0x0C;
const REG_QUEUE_SEL: u16 = 0x0E;
const REG_QUEUE_NOTIFY: u16 = 0x10;
const REG_DEV_STATUS: u16 = 0x12;
const REG_ISR_STATUS: u16 = 0x13;
const REG_NET_MAC: u16 = 0x14;
const REG_NET_STATUS: u16 = 0x1A;

const STATUS_ACK: u8 = 0x01;
const STATUS_DRIVER: u8 = 0x02;
const STATUS_DRIVER_OK: u8 = 0x04;
const VIRTIO_NET_F_MAC: u32 = 1 << 5;
const VIRTIO_NET_F_STATUS: u32 = 1 << 16;
const VRING_DESC_F_WRITE: u16 = 2;
const VIRTIO_NET_HDR_LEN: usize = 10;

const RX_SLOTS: usize = 32;
const TX_SLOTS: usize = 16;
const BUF_STRIDE: usize = 2048;

#[repr(C)]
#[derive(Clone, Copy)]
struct VringDesc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VringUsedElem {
    id: u32,
    len: u32,
}

struct SplitVirtqueue {
    _dma: DmaBuffer,
    q_size: u16,
    desc_virt: *mut VringDesc,
    avail_virt: *mut u16,
    used_virt: *mut u16,
    avail_idx: u16,
    last_used_idx: u16,
}

impl SplitVirtqueue {
    fn alloc_and_bind(ctx: &DriverContext, io_base: u16, q_idx: u16) -> Result<Self, &'static str> {
        ctx.outw(io_base + REG_QUEUE_SEL, q_idx)?;
        let q_size = ctx.inw(io_base + REG_QUEUE_SIZE)?;
        if q_size == 0 || q_size > 1024 {
            return Err("VirtIO-Net invalid queue size");
        }
        let desc_bytes = (q_size as usize) * size_of::<VringDesc>();
        let avail_bytes = 6 + (q_size as usize) * 2;
        let used_off = (desc_bytes + avail_bytes + 4095) & !4095;
        let used_bytes = 6 + (q_size as usize) * size_of::<VringUsedElem>();
        let total_bytes = (used_off + used_bytes + 4095) & !4095;

        let dma = ctx.alloc_dma(total_bytes)?;
        let base_virt = dma.virt_addr() as usize;
        ctx.outl(io_base + REG_QUEUE_PFN, (dma.phys_addr() >> 12) as u32)?;

        Ok(Self {
            _dma: dma,
            q_size,
            desc_virt: base_virt as *mut VringDesc,
            avail_virt: (base_virt + desc_bytes) as *mut u16,
            used_virt: (base_virt + used_off) as *mut u16,
            avail_idx: 0,
            last_used_idx: 0,
        })
    }

    fn push_avail(&mut self, desc_idx: u16) {
        let ring_slot = (self.avail_idx % self.q_size) as usize;
        unsafe {
            ptr::write_volatile(self.avail_virt.add(2 + ring_slot), desc_idx);
            fence(Ordering::SeqCst);
            self.avail_idx = self.avail_idx.wrapping_add(1);
            ptr::write_volatile(self.avail_virt.add(1), self.avail_idx);
            fence(Ordering::SeqCst);
        }
    }

    fn pop_used(&mut self) -> Option<VringUsedElem> {
        fence(Ordering::SeqCst);
        let cur_used = unsafe { ptr::read_volatile(self.used_virt.add(1)) };
        if cur_used == self.last_used_idx {
            return None;
        }
        let slot = (self.last_used_idx % self.q_size) as usize;
        let elems_ptr = unsafe { (self.used_virt as *const u8).add(4) as *const VringUsedElem };
        let elem = unsafe { ptr::read_volatile(elems_ptr.add(slot)) };
        self.last_used_idx = self.last_used_idx.wrapping_add(1);
        Some(elem)
    }
}

struct VirtioHw {
    io_base: u16,
    has_status: bool,
    rx_q: SplitVirtqueue,
    tx_q: SplitVirtqueue,
    rx_bufs: DmaBuffer,
    tx_bufs: DmaBuffer,
    tx_cur: usize,
    tx_packets: u64,
    rx_packets: u64,
}

impl VirtioHw {
    fn link_up(&self, ctx: &DriverContext) -> bool {
        if self.has_status {
            (ctx.inw(self.io_base + REG_NET_STATUS).unwrap_or(1) & 1) != 0
        } else {
            true
        }
    }

    fn send_frame(&mut self, ctx: &DriverContext, frame: &[u8]) {
        if frame.is_empty() || frame.len() + VIRTIO_NET_HDR_LEN > BUF_STRIDE {
            return;
        }
        while self.tx_q.pop_used().is_some() {}
        let slots = TX_SLOTS.min(self.tx_q.q_size as usize);
        let idx = self.tx_cur % slots;
        self.tx_cur = (self.tx_cur + 1) % slots;

        let buf = (self.tx_bufs.virt_addr() as usize + idx * BUF_STRIDE) as *mut u8;
        let phys = self.tx_bufs.phys_addr() + (idx * BUF_STRIDE) as u64;
        let total = VIRTIO_NET_HDR_LEN + frame.len();
        unsafe {
            ptr::write_bytes(buf, 0, VIRTIO_NET_HDR_LEN);
            ptr::copy_nonoverlapping(frame.as_ptr(), buf.add(VIRTIO_NET_HDR_LEN), frame.len());
            ptr::write_volatile(
                self.tx_q.desc_virt.add(idx),
                VringDesc {
                    addr: phys,
                    len: total as u32,
                    flags: 0,
                    next: 0,
                },
            );
        }
        self.tx_q.push_avail(idx as u16);
        let _ = ctx.outw(self.io_base + REG_QUEUE_NOTIFY, 1);
        self.tx_packets = self.tx_packets.saturating_add(1);
    }

    fn poll_rx(&mut self, ctx: &DriverContext, out: &mut Vec<u8>) -> bool {
        let _ = ctx.inb(self.io_base + REG_ISR_STATUS);
        let Some(elem) = self.rx_q.pop_used() else {
            return false;
        };
        let idx = elem.id as usize;
        let total = (elem.len as usize).min(BUF_STRIDE);
        let mut got = false;
        if idx < RX_SLOTS && total > VIRTIO_NET_HDR_LEN {
            let payload_len = total - VIRTIO_NET_HDR_LEN;
            let buf = (self.rx_bufs.virt_addr() as usize + idx * BUF_STRIDE) as *const u8;
            out.clear();
            unsafe {
                out.extend_from_slice(core::slice::from_raw_parts(buf.add(VIRTIO_NET_HDR_LEN), payload_len));
            }
            self.rx_packets = self.rx_packets.saturating_add(1);
            got = true;
        }
        if idx < RX_SLOTS {
            let phys = self.rx_bufs.phys_addr() + (idx * BUF_STRIDE) as u64;
            unsafe {
                ptr::write_volatile(
                    self.rx_q.desc_virt.add(idx),
                    VringDesc {
                        addr: phys,
                        len: BUF_STRIDE as u32,
                        flags: VRING_DESC_F_WRITE,
                        next: 0,
                    },
                );
            }
            self.rx_q.push_avail(idx as u16);
            let _ = ctx.outw(self.io_base + REG_QUEUE_NOTIFY, 0);
        }
        got
    }
}

struct VirtioNetDriver {
    dev: Option<DrvPciDevice>,
    hw: Option<VirtioHw>,
    tx_staging: Vec<u8>,
    rx_staging: Vec<u8>,
}

impl VirtioNetDriver {
    fn new() -> Self {
        Self {
            dev: None,
            hw: None,
            tx_staging: vec![0u8; BUF_STRIDE],
            rx_staging: Vec::with_capacity(BUF_STRIDE),
        }
    }
}

impl ArtanDriver for VirtioNetDriver {
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let devs = ctx.pci_devices();
        let dev = devs.first().copied().ok_or("No VirtIO-Net PCI device")?;
        self.dev = Some(dev);
        Ok(())
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let dev = self.dev.ok_or("Missing VirtIO-Net PCI device")?;
        let bdf = DriverContext::fmt_bdf(&dev);
        ctx.pci_enable_bus_master(&dev)?;
        let io_base = ctx.pci_io_bar(&dev, 0)?;

        ctx.outb(io_base + REG_DEV_STATUS, 0)?;
        ctx.outb(io_base + REG_DEV_STATUS, STATUS_ACK)?;
        ctx.outb(io_base + REG_DEV_STATUS, STATUS_ACK | STATUS_DRIVER)?;

        let host_feat = ctx.inl(io_base + REG_DEV_FEATURES)?;
        let guest_feat = host_feat & (VIRTIO_NET_F_MAC | VIRTIO_NET_F_STATUS);
        ctx.outl(io_base + REG_DRV_FEATURES, guest_feat)?;

        let mut mac = [0x52, 0x54, 0x00, 0x12, 0x34, 0x57];
        if (guest_feat & VIRTIO_NET_F_MAC) != 0 {
            for i in 0..6 {
                mac[i] = ctx.inb(io_base + REG_NET_MAC + i as u16)?;
            }
        }

        let mut rx_q = SplitVirtqueue::alloc_and_bind(ctx, io_base, 0)?;
        let tx_q = SplitVirtqueue::alloc_and_bind(ctx, io_base, 1)?;
        let rx_bufs = ctx.alloc_dma(RX_SLOTS * BUF_STRIDE)?;
        let tx_bufs = ctx.alloc_dma(TX_SLOTS * BUF_STRIDE)?;

        let rx_count = RX_SLOTS.min(rx_q.q_size as usize);
        for i in 0..rx_count {
            let phys = rx_bufs.phys_addr() + (i * BUF_STRIDE) as u64;
            unsafe {
                ptr::write_volatile(
                    rx_q.desc_virt.add(i),
                    VringDesc {
                        addr: phys,
                        len: BUF_STRIDE as u32,
                        flags: VRING_DESC_F_WRITE,
                        next: 0,
                    },
                );
            }
            rx_q.push_avail(i as u16);
        }

        ctx.outb(io_base + REG_DEV_STATUS, STATUS_ACK | STATUS_DRIVER | STATUS_DRIVER_OK)?;
        ctx.outw(io_base + REG_QUEUE_NOTIFY, 0)?;

        let hw = VirtioHw {
            io_base,
            has_status: (guest_feat & VIRTIO_NET_F_STATUS) != 0,
            rx_q,
            tx_q,
            rx_bufs,
            tx_bufs,
            tx_cur: 0,
            tx_packets: 0,
            rx_packets: 0,
        };
        let link = hw.link_up(ctx);
        let adapter_name = format!("VirtIO-Net (.artdrv, {:04x}:{:04x})", dev.vendor_id, dev.device_id);
        self.hw = Some(hw);

        ctx.register_device(&adapter_name, drv_class::NETWORK, &bdf)?;
        ctx.publish_network_nic(&adapter_name, mac, link, 10000)?;
        let _ = ctx.set_status("VirtIO 10Gbps | Ready", 0);
        let _ = ctx.publish_event(&format!("{} online on {}", adapter_name, bdf));
        Ok(())
    }

    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction {
        let Some(hw) = self.hw.as_mut() else {
            return PollAction::Stop;
        };
        let mut moved = false;
        for _ in 0..16 {
            let n = ctx.poll_network_tx(&mut self.tx_staging);
            if n == 0 {
                break;
            }
            hw.send_frame(ctx, &self.tx_staging[..n]);
            moved = true;
        }
        for _ in 0..32 {
            if !hw.poll_rx(ctx, &mut self.rx_staging) {
                break;
            }
            let _ = ctx.inject_network_rx(&self.rx_staging);
            moved = true;
        }
        if moved {
            let st = format!("10Gbps | TX={} RX={}", hw.tx_packets, hw.rx_packets);
            let _ = ctx.set_status(&st, (hw.tx_packets + hw.rx_packets) as u32);
            PollAction::SleepMs(0)
        } else {
            PollAction::SleepMs(10)
        }
    }

    fn on_stop(&mut self, ctx: &mut DriverContext) {
        if let Some(hw) = self.hw.as_ref() {
            let _ = ctx.outb(hw.io_base + REG_DEV_STATUS, 0);
        }
    }
}

libartan_drv::driver_main!(VirtioNetDriver::new);
