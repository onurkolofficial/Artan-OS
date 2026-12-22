//! # Artan OS Realtek `RTL8139` / `RTL8169` / `RTL8168` System Driver (`/System/Drivers/net_rtl81xx.artdrv`)
//!
//! Crash-isolated Ring 3 official `.artdrv` driver supporting both Realtek RTL8139
//! (`10EC:8139`, I/O BAR0) and RTL8169/8168/8136 (MMIO C+ 64-bit rings).

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::ptr;
use core::sync::atomic::{fence, Ordering};

use libartan_drv::{drv_class, ArtanDriver, DmaBuffer, DriverContext, DrvPciDevice, MmioRegion, PollAction};

const R8139_TSD0: u16 = 0x10;
const R8139_TSAD0: u16 = 0x20;
const R8139_RBSTART: u16 = 0x30;
const R8139_CMD: u16 = 0x37;
const R8139_CAPR: u16 = 0x38;
const R8139_IMR: u16 = 0x3C;
const R8139_ISR: u16 = 0x3E;
const R8139_RCR: u16 = 0x44;
const R8139_CONFIG1: u16 = 0x52;
const R8139_MSR: u16 = 0x58;
const R8139_RX_RING_BYTES: usize = 8192;

const R8169_TNPDS_LO: usize = 0x20;
const R8169_TNPDS_HI: usize = 0x24;
const R8169_CMD: usize = 0x37;
const R8169_TPPOLL: usize = 0x38;
const R8169_IMR: usize = 0x3C;
const R8169_ISR: usize = 0x3E;
const R8169_TCR: usize = 0x40;
const R8169_RCR: usize = 0x44;
const R8169_9346CR: usize = 0x50;
const R8169_PHYSTATUS: usize = 0x6C;
const R8169_RMS: usize = 0xDA;
const R8169_CPCR: usize = 0xE0;
const R8169_RDSAR_LO: usize = 0xE4;
const R8169_RDSAR_HI: usize = 0xE8;
const R8169_MTPS: usize = 0xEC;

const R8169_DESC_COUNT: usize = 16;
const R8169_OWN: u32 = 1 << 31;
const R8169_EOR: u32 = 1 << 30;
const R8169_FS: u32 = 1 << 29;
const R8169_LS: u32 = 1 << 28;
const BUF_STRIDE: usize = 2048;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Rtl8169Desc {
    opts1: u32,
    opts2: u32,
    buf_lo: u32,
    buf_hi: u32,
}

enum RtlHw {
    Rtl8139 {
        io_base: u16,
        rx_buf: DmaBuffer,
        rx_off: usize,
        tx_bufs: DmaBuffer,
        tx_cur: usize,
    },
    Rtl8169 {
        mmio: MmioRegion,
        rx_ring: DmaBuffer,
        rx_bufs: DmaBuffer,
        rx_cur: usize,
        tx_ring: DmaBuffer,
        tx_bufs: DmaBuffer,
        tx_cur: usize,
    },
}

struct Rtl81xxDriver {
    dev: Option<DrvPciDevice>,
    hw: Option<RtlHw>,
    mac: [u8; 6],
    tx_staging: Vec<u8>,
    rx_staging: Vec<u8>,
    tx_packets: u64,
    rx_packets: u64,
}

impl Rtl81xxDriver {
    fn new() -> Self {
        Self {
            dev: None,
            hw: None,
            mac: [0; 6],
            tx_staging: vec![0u8; BUF_STRIDE],
            rx_staging: Vec::with_capacity(BUF_STRIDE),
            tx_packets: 0,
            rx_packets: 0,
        }
    }

    fn link_up(&self, ctx: &DriverContext) -> bool {
        match self.hw.as_ref() {
            Some(RtlHw::Rtl8139 { io_base, .. }) => {
                (ctx.inb(*io_base + R8139_MSR).unwrap_or(0) & (1 << 2)) == 0
            }
            Some(RtlHw::Rtl8169 { mmio, .. }) => (mmio.read_u8(R8169_PHYSTATUS).unwrap_or(0) & 0x02) != 0,
            None => false,
        }
    }

    fn speed_mbps(&self, ctx: &DriverContext) -> u32 {
        match self.hw.as_ref() {
            Some(RtlHw::Rtl8139 { io_base, .. }) => {
                if (ctx.inb(*io_base + R8139_MSR).unwrap_or(0) & (1 << 3)) != 0 {
                    10
                } else {
                    100
                }
            }
            Some(RtlHw::Rtl8169 { mmio, .. }) => {
                let phy = mmio.read_u8(R8169_PHYSTATUS).unwrap_or(0);
                if (phy & 0x10) != 0 { 1000 } else if (phy & 0x08) != 0 { 100 } else { 10 }
            }
            None => 0,
        }
    }

    fn send_frame(&mut self, ctx: &DriverContext, frame: &[u8]) {
        if frame.is_empty() || frame.len() > 1518 {
            return;
        }
        let wire_len = frame.len().max(60);
        match self.hw.as_mut() {
            Some(RtlHw::Rtl8139 { io_base, tx_bufs, tx_cur, .. }) => {
                let slot = *tx_cur & 3;
                *tx_cur = (slot + 1) & 3;
                let dst = (tx_bufs.virt_addr() as usize + slot * BUF_STRIDE) as *mut u8;
                let phys = tx_bufs.phys_addr() + (slot * BUF_STRIDE) as u64;
                unsafe {
                    ptr::write_bytes(dst, 0, wire_len);
                    ptr::copy_nonoverlapping(frame.as_ptr(), dst, frame.len());
                }
                fence(Ordering::SeqCst);
                let _ = ctx.outl(*io_base + R8139_TSAD0 + (slot as u16) * 4, phys as u32);
                let _ = ctx.outl(*io_base + R8139_TSD0 + (slot as u16) * 4, wire_len as u32);
                self.tx_packets = self.tx_packets.saturating_add(1);
            }
            Some(RtlHw::Rtl8169 { mmio, tx_ring, tx_bufs, tx_cur, .. }) => {
                let idx = *tx_cur;
                *tx_cur = (idx + 1) % R8169_DESC_COUNT;
                let eor = if idx + 1 == R8169_DESC_COUNT { R8169_EOR } else { 0 };
                let dst = (tx_bufs.virt_addr() as usize + idx * BUF_STRIDE) as *mut u8;
                let phys = tx_bufs.phys_addr() + (idx * BUF_STRIDE) as u64;
                unsafe {
                    ptr::write_bytes(dst, 0, wire_len);
                    ptr::copy_nonoverlapping(frame.as_ptr(), dst, frame.len());
                    fence(Ordering::SeqCst);
                    ptr::write_volatile(
                        (tx_ring.virt_addr() as *mut Rtl8169Desc).add(idx),
                        Rtl8169Desc {
                            opts1: R8169_OWN | eor | R8169_FS | R8169_LS | (wire_len as u32),
                            opts2: 0,
                            buf_lo: phys as u32,
                            buf_hi: (phys >> 32) as u32,
                        },
                    );
                }
                fence(Ordering::SeqCst);
                let _ = mmio.write_u8(R8169_TPPOLL, 0x40);
                self.tx_packets = self.tx_packets.saturating_add(1);
            }
            None => {}
        }
    }

    fn poll_rx(&mut self, ctx: &DriverContext) -> bool {
        match self.hw.as_mut() {
            Some(RtlHw::Rtl8139 { io_base, rx_buf, rx_off, .. }) => {
                let cmd = ctx.inb(*io_base + R8139_CMD).unwrap_or(1);
                if (cmd & 0x01) != 0 {
                    return false;
                }
                let _ = ctx.inw(*io_base + R8139_ISR);
                let _ = ctx.outw(*io_base + R8139_ISR, 0x0005);

                let hdr_ptr = (rx_buf.virt_addr() as usize + *rx_off) as *const u8;
                let status = unsafe { ptr::read_unaligned(hdr_ptr as *const u16) };
                let pkt_len = unsafe { ptr::read_unaligned(hdr_ptr.add(2) as *const u16) } as usize;
                let mut got = false;
                if (status & 0x01) != 0 && pkt_len >= 18 && pkt_len <= 1522 {
                    let payload_len = pkt_len.saturating_sub(4);
                    self.rx_staging.clear();
                    unsafe {
                        self.rx_staging
                            .extend_from_slice(core::slice::from_raw_parts(hdr_ptr.add(4), payload_len));
                    }
                    self.rx_packets = self.rx_packets.saturating_add(1);
                    got = true;
                }
                *rx_off = (*rx_off + pkt_len + 4 + 3) & !3;
                *rx_off %= R8139_RX_RING_BYTES;
                let _ = ctx.outw(*io_base + R8139_CAPR, (*rx_off as u16).wrapping_sub(16));
                got
            }
            Some(RtlHw::Rtl8169 { rx_ring, rx_bufs, rx_cur, .. }) => {
                let idx = *rx_cur;
                let desc_ptr = unsafe { (rx_ring.virt_addr() as *mut Rtl8169Desc).add(idx) };
                let desc = unsafe { ptr::read_volatile(desc_ptr) };
                if (desc.opts1 & R8169_OWN) != 0 {
                    return false;
                }
                let raw_len = (desc.opts1 & 0x3FFF) as usize;
                let mut got = false;
                if raw_len >= 18 && raw_len <= BUF_STRIDE {
                    let payload_len = raw_len.saturating_sub(4);
                    let src = (rx_bufs.virt_addr() as usize + idx * BUF_STRIDE) as *const u8;
                    self.rx_staging.clear();
                    unsafe {
                        self.rx_staging
                            .extend_from_slice(core::slice::from_raw_parts(src, payload_len));
                    }
                    self.rx_packets = self.rx_packets.saturating_add(1);
                    got = true;
                }
                let eor = if idx + 1 == R8169_DESC_COUNT { R8169_EOR } else { 0 };
                let phys = rx_bufs.phys_addr() + (idx * BUF_STRIDE) as u64;
                unsafe {
                    ptr::write_volatile(
                        desc_ptr,
                        Rtl8169Desc {
                            opts1: R8169_OWN | eor | (BUF_STRIDE as u32),
                            opts2: 0,
                            buf_lo: phys as u32,
                            buf_hi: (phys >> 32) as u32,
                        },
                    );
                }
                *rx_cur = (idx + 1) % R8169_DESC_COUNT;
                got
            }
            None => false,
        }
    }
}

impl ArtanDriver for Rtl81xxDriver {
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let devs = ctx.pci_devices();
        let dev = devs.first().copied().ok_or("No Realtek RTL81xx NIC found")?;
        self.dev = Some(dev);
        Ok(())
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let dev = self.dev.ok_or("Missing Realtek PCI device")?;
        let bdf = DriverContext::fmt_bdf(&dev);
        ctx.pci_enable_bus_master(&dev)?;

        let label = if dev.device_id == 0x8139 {
            let io_base = ctx.pci_io_bar(&dev, 0)?;
            ctx.outb(io_base + R8139_CONFIG1, 0x00)?;
            ctx.outb(io_base + R8139_CMD, 0x10)?;
            for _ in 0..100_000 {
                if (ctx.inb(io_base + R8139_CMD).unwrap_or(0) & 0x10) == 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            for i in 0..6 {
                self.mac[i] = ctx.inb(io_base + i as u16)?;
            }
            let rx_buf = ctx.alloc_dma(16 * 1024)?;
            let tx_bufs = ctx.alloc_dma(4 * BUF_STRIDE)?;
            ctx.outl(io_base + R8139_RBSTART, rx_buf.phys_addr() as u32)?;
            ctx.outw(io_base + R8139_IMR, 0x0000)?;
            ctx.outw(io_base + R8139_ISR, 0xFFFF)?;
            ctx.outl(io_base + R8139_RCR, 0x0000_008F)?;
            ctx.outb(io_base + R8139_CMD, 0x0C)?;
            self.hw = Some(RtlHw::Rtl8139 {
                io_base,
                rx_buf,
                rx_off: 0,
                tx_bufs,
                tx_cur: 0,
            });
            format!("Realtek RTL8139 (.artdrv, {:04x}:{:04x})", dev.vendor_id, dev.device_id)
        } else {
            let mmio = ctx.map_bar(&dev, 2, 4096).or_else(|_| ctx.map_bar(&dev, 0, 4096))?;
            let _ = mmio.write_u8(R8169_CMD, 0x10);
            for _ in 0..100_000 {
                if (mmio.read_u8(R8169_CMD).unwrap_or(0) & 0x10) == 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            for i in 0..6 {
                self.mac[i] = mmio.read_u8(i).unwrap_or(0);
            }
            let rx_ring = ctx.alloc_dma(4096)?;
            let tx_ring = ctx.alloc_dma(4096)?;
            let rx_bufs = ctx.alloc_dma(R8169_DESC_COUNT * BUF_STRIDE)?;
            let tx_bufs = ctx.alloc_dma(R8169_DESC_COUNT * BUF_STRIDE)?;
            for i in 0..R8169_DESC_COUNT {
                let rp = rx_bufs.phys_addr() + (i * BUF_STRIDE) as u64;
                let tp = tx_bufs.phys_addr() + (i * BUF_STRIDE) as u64;
                let eor = if i + 1 == R8169_DESC_COUNT { R8169_EOR } else { 0 };
                unsafe {
                    ptr::write_volatile(
                        (rx_ring.virt_addr() as *mut Rtl8169Desc).add(i),
                        Rtl8169Desc {
                            opts1: R8169_OWN | eor | (BUF_STRIDE as u32),
                            opts2: 0,
                            buf_lo: rp as u32,
                            buf_hi: (rp >> 32) as u32,
                        },
                    );
                    ptr::write_volatile(
                        (tx_ring.virt_addr() as *mut Rtl8169Desc).add(i),
                        Rtl8169Desc {
                            opts1: eor,
                            opts2: 0,
                            buf_lo: tp as u32,
                            buf_hi: (tp >> 32) as u32,
                        },
                    );
                }
            }
            let _ = mmio.write_u8(R8169_9346CR, 0xC0);
            let _ = mmio.write_u16(R8169_IMR, 0);
            let _ = mmio.write_u16(R8169_ISR, 0xFFFF);
            let _ = mmio.write_u16(R8169_RMS, BUF_STRIDE as u16);
            let _ = mmio.write_u8(R8169_MTPS, 0x3B);
            let _ = mmio.write_u16(R8169_CPCR, 0);
            let _ = mmio.write_u32(R8169_RDSAR_LO, rx_ring.phys_addr() as u32);
            let _ = mmio.write_u32(R8169_RDSAR_HI, (rx_ring.phys_addr() >> 32) as u32);
            let _ = mmio.write_u32(R8169_TNPDS_LO, tx_ring.phys_addr() as u32);
            let _ = mmio.write_u32(R8169_TNPDS_HI, (tx_ring.phys_addr() >> 32) as u32);
            let _ = mmio.write_u32(R8169_RCR, 0x0000_E70F);
            let _ = mmio.write_u32(R8169_TCR, 0x0300_0700);
            let _ = mmio.write_u8(R8169_CMD, 0x0C);
            let _ = mmio.write_u8(R8169_9346CR, 0x00);
            self.hw = Some(RtlHw::Rtl8169 {
                mmio,
                rx_ring,
                rx_bufs,
                rx_cur: 0,
                tx_ring,
                tx_bufs,
                tx_cur: 0,
            });
            format!("Realtek RTL8169/8168 (.artdrv, {:04x}:{:04x})", dev.vendor_id, dev.device_id)
        };

        let link = self.link_up(ctx);
        let speed = self.speed_mbps(ctx);
        ctx.register_device(&label, drv_class::NETWORK, &bdf)?;
        ctx.publish_network_nic(&label, self.mac, link, speed)?;
        let _ = ctx.set_status(&format!("{}Mbps | Ready", speed), 0);
        let _ = ctx.publish_event(&format!("{} online on {}", label, bdf));
        Ok(())
    }

    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction {
        let mut moved = false;
        for _ in 0..16 {
            let n = ctx.poll_network_tx(&mut self.tx_staging);
            if n == 0 {
                break;
            }
            let frame = self.tx_staging[..n].to_vec();
            self.send_frame(ctx, &frame);
            moved = true;
        }
        for _ in 0..32 {
            if !self.poll_rx(ctx) {
                break;
            }
            let _ = ctx.inject_network_rx(&self.rx_staging);
            moved = true;
        }
        if moved {
            let st = format!("TX={} RX={}", self.tx_packets, self.rx_packets);
            let _ = ctx.set_status(&st, (self.tx_packets + self.rx_packets) as u32);
            PollAction::SleepMs(0)
        } else {
            PollAction::SleepMs(10)
        }
    }

    fn on_stop(&mut self, ctx: &mut DriverContext) {
        match self.hw.as_ref() {
            Some(RtlHw::Rtl8139 { io_base, .. }) => {
                let _ = ctx.outb(*io_base + R8139_CMD, 0x00);
            }
            Some(RtlHw::Rtl8169 { mmio, .. }) => {
                let _ = mmio.write_u8(R8169_CMD, 0x00);
            }
            None => {}
        }
    }
}

libartan_drv::driver_main!(Rtl81xxDriver::new);
