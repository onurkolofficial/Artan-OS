//! # Realtek `RTL8139` (100 Mbps) & `RTL8169/8168` (Gigabit) Ethernet Driver
//! (`kernel/src/drivers/net/rtl81xx.rs`)
//!
//! Bare-metal PCI Bus-Master DMA driver supporting:
//! - **Realtek RTL8139** (`10EC:8139`, QEMU `-device rtl8139` & classic PCI NICs):
//!   I/O BAR0, 8 KiB + wrap RX ring (`RBSTART`/`CAPR`), 4 round-robin TX descriptors.
//! - **Realtek RTL8169 / RTL8168 / RTL8136** (`10EC:8169 | 8168 | 8136`):
//!   MMIO C+ 64-bit descriptor rings (`RDSAR` / `TNPDS`) & `PHYSTATUS` link telemetry.

use alloc::vec::Vec;
use core::ptr;
use core::sync::atomic::{fence, Ordering};

use artan_shared::HHDM_OFFSET;

use crate::drivers::pci::{self, PciDeviceRecord};
use crate::io::{inb, inw, outb, outl, outw};
use crate::memory::{pmm, vmm};

// ============================================================================
// RTL8139 Constants (I/O BAR0)
// ============================================================================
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

// ============================================================================
// RTL8169 / RTL8168 Constants (MMIO)
// ============================================================================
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

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Rtl8169Desc {
    opts1: u32,
    opts2: u32,
    buf_lo: u32,
    buf_hi: u32,
}

enum RtlVariant {
    Rtl8139 {
        io_base: u16,
        rx_buf_virt: *mut u8,
        rx_off: usize,
        tx_bufs_virt: [*mut u8; 4],
        tx_bufs_phys: [u64; 4],
        tx_cur: usize,
    },
    Rtl8169 {
        mmio_virt: usize,
        rx_ring_virt: *mut Rtl8169Desc,
        rx_bufs_virt: [*mut u8; R8169_DESC_COUNT],
        rx_bufs_phys: [u64; R8169_DESC_COUNT],
        rx_cur: usize,
        tx_ring_virt: *mut Rtl8169Desc,
        tx_bufs_virt: [*mut u8; R8169_DESC_COUNT],
        tx_bufs_phys: [u64; R8169_DESC_COUNT],
        tx_cur: usize,
    },
}

/// Active Realtek `RTL8139` / `RTL8169` / `RTL8168` driver.
pub struct Rtl81xxDriver {
    #[allow(dead_code)]
    pub pci: PciDeviceRecord,
    variant: RtlVariant,
    pub mac: [u8; 6],
    pub tx_packets: u64,
    pub rx_packets: u64,
    pub tx_bytes: u64,
    pub rx_bytes: u64,
}

unsafe impl Send for Rtl81xxDriver {}

impl Rtl81xxDriver {
    pub const fn matches(dev: &PciDeviceRecord) -> bool {
        dev.vendor_id == 0x10EC && matches!(dev.device_id, 0x8139 | 0x8169 | 0x8168 | 0x8136)
    }

    pub fn variant_name(&self) -> &'static str {
        match self.variant {
            RtlVariant::Rtl8139 { .. } => "Realtek RTL8139",
            RtlVariant::Rtl8169 { .. } => "Realtek RTL8169/8168",
        }
    }

    pub fn init(dev: PciDeviceRecord) -> Result<Self, &'static str> {
        pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
        if dev.device_id == 0x8139 {
            Self::init_8139(dev)
        } else {
            Self::init_8169(dev)
        }
    }

    fn init_8139(dev: PciDeviceRecord) -> Result<Self, &'static str> {
        let io_base = pci::read_io_bar(dev.bus, dev.device, dev.function, 0)
            .ok_or("RTL8139 I/O BAR0 not found")?;

        unsafe {
            // 1. Power on (`CONFIG1 = 0x00`) & Software Reset (`CMD = 0x10`)
            outb(io_base + R8139_CONFIG1, 0x00);
            outb(io_base + R8139_CMD, 0x10);
            for _ in 0..100_000 {
                if (inb(io_base + R8139_CMD) & 0x10) == 0 {
                    break;
                }
                core::hint::spin_loop();
            }
        }

        let mut mac = [0u8; 6];
        for i in 0..6 {
            mac[i] = unsafe { inb(io_base + i as u16) };
        }

        // 2. Allocate 16 KiB physically contiguous low-RAM RX buffer (8 KiB + 16 + 1500 wrap)
        let rx_phys = pmm::alloc_contiguous_low_zeroed(4).ok_or("OOM for RTL8139 RX ring")?;
        let rx_buf_virt = (HHDM_OFFSET + rx_phys) as *mut u8;

        let mut tx_bufs_virt = [ptr::null_mut(); 4];
        let mut tx_bufs_phys = [0u64; 4];
        for i in 0..4 {
            let p = pmm::alloc_contiguous_low_zeroed(1).ok_or("OOM for RTL8139 TX buf")?;
            tx_bufs_phys[i] = p;
            tx_bufs_virt[i] = (HHDM_OFFSET + p) as *mut u8;
        }

        unsafe {
            outl(io_base + R8139_RBSTART, rx_phys as u32);
            outw(io_base + R8139_IMR, 0x0000); // Polling mode
            outw(io_base + R8139_ISR, 0xFFFF);
            // RCR: AB (8) | AM (4) | APM (2) | AAP (1) | WRAP (0x80) = 0x8F, 8 KiB ring (0<<11)
            outl(io_base + R8139_RCR, 0x0000_008F);
            // Enable Receiver & Transmitter (`RE | TE = 0x0C`)
            outb(io_base + R8139_CMD, 0x0C);
        }

        Ok(Self {
            pci: dev,
            variant: RtlVariant::Rtl8139 {
                io_base,
                rx_buf_virt,
                rx_off: 0,
                tx_bufs_virt,
                tx_bufs_phys,
                tx_cur: 0,
            },
            mac,
            tx_packets: 0,
            rx_packets: 0,
            tx_bytes: 0,
            rx_bytes: 0,
        })
    }

    fn init_8169(dev: PciDeviceRecord) -> Result<Self, &'static str> {
        let mut bar_phys = pci::read_bar_phys(dev.bus, dev.device, dev.function, 2);
        if bar_phys == 0 {
            bar_phys = pci::read_bar_phys(dev.bus, dev.device, dev.function, 0);
        }
        if bar_phys == 0 {
            return Err("RTL8169 MMIO BAR not found");
        }
        vmm::ensure_mmio_mapped(bar_phys, 4096)?;
        let mmio_virt = (HHDM_OFFSET + bar_phys) as usize;

        let rd8 = |off: usize| unsafe { ptr::read_volatile((mmio_virt + off) as *const u8) };
        let wr8 = |off: usize, v: u8| unsafe { ptr::write_volatile((mmio_virt + off) as *mut u8, v) };
        let wr16 = |off: usize, v: u16| unsafe { ptr::write_volatile((mmio_virt + off) as *mut u16, v) };
        let wr32 = |off: usize, v: u32| unsafe { ptr::write_volatile((mmio_virt + off) as *mut u32, v) };

        wr8(R8169_CMD, 0x10);
        for _ in 0..100_000 {
            if (rd8(R8169_CMD) & 0x10) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        let mut mac = [0u8; 6];
        for i in 0..6 {
            mac[i] = rd8(i);
        }

        let rx_ring_phys = pmm::alloc_frame_zeroed().ok_or("OOM for RTL8169 RX ring")?;
        let tx_ring_phys = pmm::alloc_frame_zeroed().ok_or("OOM for RTL8169 TX ring")?;
        let rx_ring_virt = (HHDM_OFFSET + rx_ring_phys) as *mut Rtl8169Desc;
        let tx_ring_virt = (HHDM_OFFSET + tx_ring_phys) as *mut Rtl8169Desc;

        let mut rx_bufs_virt = [ptr::null_mut(); R8169_DESC_COUNT];
        let mut rx_bufs_phys = [0u64; R8169_DESC_COUNT];
        let mut tx_bufs_virt = [ptr::null_mut(); R8169_DESC_COUNT];
        let mut tx_bufs_phys = [0u64; R8169_DESC_COUNT];

        for i in 0..R8169_DESC_COUNT {
            let rp = pmm::alloc_frame_zeroed().ok_or("OOM for RTL8169 RX buf")?;
            let tp = pmm::alloc_frame_zeroed().ok_or("OOM for RTL8169 TX buf")?;
            rx_bufs_phys[i] = rp;
            rx_bufs_virt[i] = (HHDM_OFFSET + rp) as *mut u8;
            tx_bufs_phys[i] = tp;
            tx_bufs_virt[i] = (HHDM_OFFSET + tp) as *mut u8;

            let eor = if i + 1 == R8169_DESC_COUNT { R8169_EOR } else { 0 };
            unsafe {
                ptr::write_volatile(
                    rx_ring_virt.add(i),
                    Rtl8169Desc {
                        opts1: R8169_OWN | eor | 2048,
                        opts2: 0,
                        buf_lo: rp as u32,
                        buf_hi: (rp >> 32) as u32,
                    },
                );
                ptr::write_volatile(
                    tx_ring_virt.add(i),
                    Rtl8169Desc {
                        opts1: eor,
                        opts2: 0,
                        buf_lo: tp as u32,
                        buf_hi: (tp >> 32) as u32,
                    },
                );
            }
        }

        wr8(R8169_9346CR, 0xC0); // Unlock config registers
        wr16(R8169_IMR, 0x0000);
        wr16(R8169_ISR, 0xFFFF);
        wr16(R8169_RMS, 2048);
        wr8(R8169_MTPS, 0x3B);
        wr16(R8169_CPCR, 0x0000);
        wr32(R8169_RDSAR_LO, rx_ring_phys as u32);
        wr32(R8169_RDSAR_HI, (rx_ring_phys >> 32) as u32);
        wr32(R8169_TNPDS_LO, tx_ring_phys as u32);
        wr32(R8169_TNPDS_HI, (tx_ring_phys >> 32) as u32);
        wr32(R8169_RCR, 0x0000_E70F); // Accept broadcast/multicast/physical + max DMA burst
        wr32(R8169_TCR, 0x0300_0700); // Standard IFG + max DMA burst
        wr8(R8169_CMD, 0x0C); // Enable RX + TX
        wr8(R8169_9346CR, 0x00); // Lock config registers

        Ok(Self {
            pci: dev,
            variant: RtlVariant::Rtl8169 {
                mmio_virt,
                rx_ring_virt,
                rx_bufs_virt,
                rx_bufs_phys,
                rx_cur: 0,
                tx_ring_virt,
                tx_bufs_virt,
                tx_bufs_phys,
                tx_cur: 0,
            },
            mac,
            tx_packets: 0,
            rx_packets: 0,
            tx_bytes: 0,
            rx_bytes: 0,
        })
    }

    pub fn link_up(&self) -> bool {
        match self.variant {
            RtlVariant::Rtl8139 { io_base, .. } => {
                // Media Status Register bit 2 = Link Fail (0 = link up)
                (unsafe { inb(io_base + R8139_MSR) } & (1 << 2)) == 0
            }
            RtlVariant::Rtl8169 { mmio_virt, .. } => {
                let phy = unsafe { ptr::read_volatile((mmio_virt + R8169_PHYSTATUS) as *const u8) };
                (phy & 0x02) != 0
            }
        }
    }

    pub fn speed_mbps(&self) -> u32 {
        match self.variant {
            RtlVariant::Rtl8139 { io_base, .. } => {
                if (unsafe { inb(io_base + R8139_MSR) } & (1 << 3)) != 0 {
                    10
                } else {
                    100
                }
            }
            RtlVariant::Rtl8169 { mmio_virt, .. } => {
                let phy = unsafe { ptr::read_volatile((mmio_virt + R8169_PHYSTATUS) as *const u8) };
                if (phy & 0x10) != 0 {
                    1000
                } else if (phy & 0x08) != 0 {
                    100
                } else {
                    10
                }
            }
        }
    }

    pub fn send_frame(&mut self, frame: &[u8]) -> Result<(), &'static str> {
        if frame.is_empty() || frame.len() > 1518 {
            return Err("invalid ethernet frame length");
        }
        let wire_len = frame.len().max(60);

        match &mut self.variant {
            RtlVariant::Rtl8139 {
                io_base,
                tx_bufs_virt,
                tx_bufs_phys,
                tx_cur,
                ..
            } => {
                let slot = *tx_cur & 3;
                *tx_cur = (slot + 1) & 3;
                unsafe {
                    ptr::write_bytes(tx_bufs_virt[slot], 0, wire_len);
                    ptr::copy_nonoverlapping(frame.as_ptr(), tx_bufs_virt[slot], frame.len());
                    fence(Ordering::SeqCst);
                    outl(*io_base + R8139_TSAD0 + (slot as u16) * 4, tx_bufs_phys[slot] as u32);
                    outl(*io_base + R8139_TSD0 + (slot as u16) * 4, wire_len as u32);
                }
            }
            RtlVariant::Rtl8169 {
                mmio_virt,
                tx_ring_virt,
                tx_bufs_virt,
                tx_bufs_phys,
                tx_cur,
                ..
            } => {
                let idx = *tx_cur;
                *tx_cur = (idx + 1) % R8169_DESC_COUNT;
                let eor = if idx + 1 == R8169_DESC_COUNT { R8169_EOR } else { 0 };
                unsafe {
                    ptr::write_bytes(tx_bufs_virt[idx], 0, wire_len);
                    ptr::copy_nonoverlapping(frame.as_ptr(), tx_bufs_virt[idx], frame.len());
                    fence(Ordering::SeqCst);
                    ptr::write_volatile(
                        tx_ring_virt.add(idx),
                        Rtl8169Desc {
                            opts1: R8169_OWN | eor | R8169_FS | R8169_LS | (wire_len as u32),
                            opts2: 0,
                            buf_lo: tx_bufs_phys[idx] as u32,
                            buf_hi: (tx_bufs_phys[idx] >> 32) as u32,
                        },
                    );
                    fence(Ordering::SeqCst);
                    ptr::write_volatile((*mmio_virt + R8169_TPPOLL) as *mut u8, 0x40);
                }
            }
        }

        self.tx_packets = self.tx_packets.saturating_add(1);
        self.tx_bytes = self.tx_bytes.saturating_add(frame.len() as u64);
        Ok(())
    }

    pub fn poll_rx(&mut self) -> Option<Vec<u8>> {
        match &mut self.variant {
            RtlVariant::Rtl8139 {
                io_base,
                rx_buf_virt,
                rx_off,
                ..
            } => {
                let cmd = unsafe { inb(*io_base + R8139_CMD) };
                if (cmd & 0x01) != 0 {
                    // BUFE == 1 (RX ring empty)
                    return None;
                }
                let _ = unsafe { inw(*io_base + R8139_ISR) };
                unsafe { outw(*io_base + R8139_ISR, 0x0005) };

                let hdr_ptr = unsafe { rx_buf_virt.add(*rx_off) };
                let status = unsafe { ptr::read_unaligned(hdr_ptr as *const u16) };
                let pkt_len = unsafe { ptr::read_unaligned(hdr_ptr.add(2) as *const u16) } as usize;

                let frame = if (status & 0x01) != 0 && pkt_len >= 18 && pkt_len <= 1522 {
                    let payload_len = pkt_len.saturating_sub(4); // Strip 4B Ethernet FCS
                    let mut out = Vec::with_capacity(payload_len);
                    unsafe {
                        let slice = core::slice::from_raw_parts(hdr_ptr.add(4), payload_len);
                        out.extend_from_slice(slice);
                    }
                    self.rx_packets = self.rx_packets.saturating_add(1);
                    self.rx_bytes = self.rx_bytes.saturating_add(payload_len as u64);
                    Some(out)
                } else {
                    None
                };

                *rx_off = (*rx_off + pkt_len + 4 + 3) & !3;
                *rx_off %= R8139_RX_RING_BYTES;
                unsafe {
                    outw(*io_base + R8139_CAPR, (*rx_off as u16).wrapping_sub(16));
                }
                frame
            }
            RtlVariant::Rtl8169 {
                rx_ring_virt,
                rx_bufs_virt,
                rx_bufs_phys,
                rx_cur,
                ..
            } => {
                let idx = *rx_cur;
                let desc = unsafe { ptr::read_volatile(rx_ring_virt.add(idx)) };
                if (desc.opts1 & R8169_OWN) != 0 {
                    return None;
                }
                let raw_len = (desc.opts1 & 0x3FFF) as usize;
                let frame = if raw_len >= 18 && raw_len <= 2048 {
                    let payload_len = raw_len.saturating_sub(4);
                    let mut out = Vec::with_capacity(payload_len);
                    unsafe {
                        let slice = core::slice::from_raw_parts(rx_bufs_virt[idx], payload_len);
                        out.extend_from_slice(slice);
                    }
                    self.rx_packets = self.rx_packets.saturating_add(1);
                    self.rx_bytes = self.rx_bytes.saturating_add(payload_len as u64);
                    Some(out)
                } else {
                    None
                };

                let eor = if idx + 1 == R8169_DESC_COUNT { R8169_EOR } else { 0 };
                unsafe {
                    ptr::write_volatile(
                        rx_ring_virt.add(idx),
                        Rtl8169Desc {
                            opts1: R8169_OWN | eor | 2048,
                            opts2: 0,
                            buf_lo: rx_bufs_phys[idx] as u32,
                            buf_hi: (rx_bufs_phys[idx] >> 32) as u32,
                        },
                    );
                }
                *rx_cur = (idx + 1) % R8169_DESC_COUNT;
                frame
            }
        }
    }
}
