//! # VirtIO-Net (`1AF4:1000` / `1AF4:1041`) Paravirtualized Ethernet Driver
//! (`kernel/src/drivers/net/virtio_net.rs`)
//!
//! Bare-metal VirtIO Legacy PCI Split Virtqueue driver (`I/O BAR0`) supporting
//! QEMU (`-device virtio-net-pci,netdev=net0`), KVM, and VirtualBox VirtIO-Net.

use alloc::vec::Vec;
use core::ptr;
use core::sync::atomic::{fence, Ordering};

use artan_shared::HHDM_OFFSET;

use crate::drivers::pci::{self, PciDeviceRecord};
use crate::io::{inb, inl, inw, outb, outl, outw};
use crate::memory::pmm;

/// Legacy VirtIO PCI I/O register offsets (relative to `BAR0` I/O port).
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

/// VirtIO device status bits.
const STATUS_ACK: u8 = 0x01;
const STATUS_DRIVER: u8 = 0x02;
const STATUS_DRIVER_OK: u8 = 0x04;

/// VirtIO-Net feature bits.
const VIRTIO_NET_F_MAC: u32 = 1 << 5;
const VIRTIO_NET_F_STATUS: u32 = 1 << 16;

/// Virtqueue descriptor flag: device writes into buffer (RX).
const VRING_DESC_F_WRITE: u16 = 2;

/// Legacy non-mergeable `virtio_net_hdr` size (`10` bytes).
const VIRTIO_NET_HDR_LEN: usize = 10;

/// Number of pre-allocated RX and TX buffer slots.
const RX_SLOTS: usize = 32;
const TX_SLOTS: usize = 16;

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
    q_size: u16,
    desc_virt: *mut VringDesc,
    avail_virt: *mut u16,
    used_virt: *mut u16,
    avail_idx: u16,
    last_used_idx: u16,
}

impl SplitVirtqueue {
    fn alloc_and_bind(io_base: u16, q_idx: u16) -> Result<Self, &'static str> {
        unsafe {
            outw(io_base + REG_QUEUE_SEL, q_idx);
        }
        let q_size = unsafe { inw(io_base + REG_QUEUE_SIZE) };
        if q_size == 0 || q_size > 1024 {
            return Err("VirtIO-Net invalid queue size");
        }

        let desc_bytes = (q_size as usize) * core::mem::size_of::<VringDesc>();
        let avail_bytes = 6 + (q_size as usize) * 2;
        let used_off = (desc_bytes + avail_bytes + 4095) & !4095;
        let used_bytes = 6 + (q_size as usize) * core::mem::size_of::<VringUsedElem>();
        let total_pages = (used_off + used_bytes + 4095) / 4096;

        let phys = pmm::alloc_contiguous_low_zeroed(total_pages)
            .ok_or("OOM for VirtIO-Net vring")?;
        let base_virt = (HHDM_OFFSET + phys) as usize;

        unsafe {
            outl(io_base + REG_QUEUE_PFN, (phys >> 12) as u32);
        }

        Ok(Self {
            q_size,
            desc_virt: base_virt as *mut VringDesc,
            avail_virt: (base_virt + desc_bytes) as *mut u16,
            used_virt: (base_virt + used_off) as *mut u16,
            avail_idx: 0,
            last_used_idx: 0,
        })
    }

    #[inline]
    fn push_avail(&mut self, desc_idx: u16) {
        let ring_slot = (self.avail_idx % self.q_size) as usize;
        unsafe {
            // avail ring layout: flags(u16), idx(u16), ring[q_size](u16)
            ptr::write_volatile(self.avail_virt.add(2 + ring_slot), desc_idx);
            fence(Ordering::SeqCst);
            self.avail_idx = self.avail_idx.wrapping_add(1);
            ptr::write_volatile(self.avail_virt.add(1), self.avail_idx);
            fence(Ordering::SeqCst);
        }
    }

    #[inline]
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

/// Active VirtIO-Net driver state.
pub struct VirtioNetDriver {
    #[allow(dead_code)]
    pub pci: PciDeviceRecord,
    io_base: u16,
    has_status_feat: bool,
    pub mac: [u8; 6],
    rx_q: SplitVirtqueue,
    tx_q: SplitVirtqueue,
    rx_bufs_virt: [*mut u8; RX_SLOTS],
    rx_bufs_phys: [u64; RX_SLOTS],
    tx_bufs_virt: [*mut u8; TX_SLOTS],
    tx_bufs_phys: [u64; TX_SLOTS],
    tx_cur: usize,
    pub tx_packets: u64,
    pub rx_packets: u64,
    pub tx_bytes: u64,
    pub rx_bytes: u64,
}

unsafe impl Send for VirtioNetDriver {}

impl VirtioNetDriver {
    /// Checks whether a PCI device is a VirtIO-Net NIC (`1AF4:1000` legacy or `1AF4:1041` modern).
    pub const fn matches(dev: &PciDeviceRecord) -> bool {
        dev.vendor_id == 0x1AF4 && matches!(dev.device_id, 0x1000 | 0x1041)
    }

    /// Initializes the VirtIO-Net controller over legacy PCI I/O BAR0 with RX/TX split virtqueues.
    pub fn init(dev: PciDeviceRecord) -> Result<Self, &'static str> {
        pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
        let io_base = pci::read_io_bar(dev.bus, dev.device, dev.function, 0)
            .ok_or("VirtIO-Net legacy I/O BAR0 not available")?;

        unsafe {
            // 1. Reset device & set ACKNOWLEDGE | DRIVER
            outb(io_base + REG_DEV_STATUS, 0);
            outb(io_base + REG_DEV_STATUS, STATUS_ACK);
            outb(io_base + REG_DEV_STATUS, STATUS_ACK | STATUS_DRIVER);
        }

        // 2. Negotiate minimal clean feature set (MAC + link status; keep MRG_RXBUF off for 10B hdr)
        let host_feat = unsafe { inl(io_base + REG_DEV_FEATURES) };
        let guest_feat = host_feat & (VIRTIO_NET_F_MAC | VIRTIO_NET_F_STATUS);
        unsafe {
            outl(io_base + REG_DRV_FEATURES, guest_feat);
        }

        // 3. Read hardware MAC address from device-specific config space
        let mut mac = [0x52, 0x54, 0x00, 0x12, 0x34, 0x57];
        if (guest_feat & VIRTIO_NET_F_MAC) != 0 {
            for i in 0..6 {
                mac[i] = unsafe { inb(io_base + REG_NET_MAC + i as u16) };
            }
        }

        // 4. Configure RX queue (0) and TX queue (1)
        let mut rx_q = SplitVirtqueue::alloc_and_bind(io_base, 0)?;
        let tx_q = SplitVirtqueue::alloc_and_bind(io_base, 1)?;

        let rx_count = RX_SLOTS.min(rx_q.q_size as usize);
        let mut rx_bufs_virt = [ptr::null_mut(); RX_SLOTS];
        let mut rx_bufs_phys = [0u64; RX_SLOTS];
        for i in 0..rx_count {
            let p = pmm::alloc_frame_zeroed().ok_or("OOM for VirtIO-Net RX buf")?;
            let v = (HHDM_OFFSET + p) as *mut u8;
            rx_bufs_phys[i] = p;
            rx_bufs_virt[i] = v;
            unsafe {
                ptr::write_volatile(
                    rx_q.desc_virt.add(i),
                    VringDesc {
                        addr: p,
                        len: 2048,
                        flags: VRING_DESC_F_WRITE,
                        next: 0,
                    },
                );
            }
            rx_q.push_avail(i as u16);
        }

        let tx_count = TX_SLOTS.min(tx_q.q_size as usize);
        let mut tx_bufs_virt = [ptr::null_mut(); TX_SLOTS];
        let mut tx_bufs_phys = [0u64; TX_SLOTS];
        for i in 0..tx_count {
            let p = pmm::alloc_frame_zeroed().ok_or("OOM for VirtIO-Net TX buf")?;
            tx_bufs_phys[i] = p;
            tx_bufs_virt[i] = (HHDM_OFFSET + p) as *mut u8;
        }

        // 5. Mark DRIVER_OK and kick RX queue so host can deliver frames immediately
        unsafe {
            outb(io_base + REG_DEV_STATUS, STATUS_ACK | STATUS_DRIVER | STATUS_DRIVER_OK);
            outw(io_base + REG_QUEUE_NOTIFY, 0);
        }

        Ok(Self {
            pci: dev,
            io_base,
            has_status_feat: (guest_feat & VIRTIO_NET_F_STATUS) != 0,
            mac,
            rx_q,
            tx_q,
            rx_bufs_virt,
            rx_bufs_phys,
            tx_bufs_virt,
            tx_bufs_phys,
            tx_cur: 0,
            tx_packets: 0,
            rx_packets: 0,
            tx_bytes: 0,
            rx_bytes: 0,
        })
    }

    pub fn link_up(&self) -> bool {
        if self.has_status_feat {
            (unsafe { inw(self.io_base + REG_NET_STATUS) } & 1) != 0
        } else {
            true
        }
    }

    pub const fn speed_mbps(&self) -> u32 {
        10000
    }

    /// Transmits a raw Ethernet II frame by prepending a zeroed 10-byte `virtio_net_hdr`.
    pub fn send_frame(&mut self, frame: &[u8]) -> Result<(), &'static str> {
        if frame.is_empty() || frame.len() + VIRTIO_NET_HDR_LEN > 2048 {
            return Err("invalid ethernet frame length");
        }
        // Drain any completed TX descriptors
        while self.tx_q.pop_used().is_some() {}

        let slots = TX_SLOTS.min(self.tx_q.q_size as usize);
        let idx = self.tx_cur % slots;
        self.tx_cur = (self.tx_cur + 1) % slots;

        let buf = self.tx_bufs_virt[idx];
        let total_len = VIRTIO_NET_HDR_LEN + frame.len();
        unsafe {
            ptr::write_bytes(buf, 0, VIRTIO_NET_HDR_LEN);
            ptr::copy_nonoverlapping(frame.as_ptr(), buf.add(VIRTIO_NET_HDR_LEN), frame.len());
            ptr::write_volatile(
                self.tx_q.desc_virt.add(idx),
                VringDesc {
                    addr: self.tx_bufs_phys[idx],
                    len: total_len as u32,
                    flags: 0,
                    next: 0,
                },
            );
        }
        self.tx_q.push_avail(idx as u16);
        unsafe {
            outw(self.io_base + REG_QUEUE_NOTIFY, 1);
        }

        self.tx_packets = self.tx_packets.saturating_add(1);
        self.tx_bytes = self.tx_bytes.saturating_add(frame.len() as u64);
        Ok(())
    }

    /// Polls the RX used ring for one received frame, stripping the 10-byte `virtio_net_hdr`.
    pub fn poll_rx(&mut self) -> Option<Vec<u8>> {
        let _ = unsafe { inb(self.io_base + REG_ISR_STATUS) };
        let elem = self.rx_q.pop_used()?;
        let idx = elem.id as usize;
        let total = (elem.len as usize).min(2048);

        let frame = if idx < RX_SLOTS && total > VIRTIO_NET_HDR_LEN {
            let payload_len = total - VIRTIO_NET_HDR_LEN;
            let mut out = Vec::with_capacity(payload_len);
            unsafe {
                let slice = core::slice::from_raw_parts(
                    self.rx_bufs_virt[idx].add(VIRTIO_NET_HDR_LEN),
                    payload_len,
                );
                out.extend_from_slice(slice);
            }
            self.rx_packets = self.rx_packets.saturating_add(1);
            self.rx_bytes = self.rx_bytes.saturating_add(payload_len as u64);
            Some(out)
        } else {
            None
        };

        // Re-post descriptor back to RX avail ring
        if idx < RX_SLOTS {
            unsafe {
                ptr::write_volatile(
                    self.rx_q.desc_virt.add(idx),
                    VringDesc {
                        addr: self.rx_bufs_phys[idx],
                        len: 2048,
                        flags: VRING_DESC_F_WRITE,
                        next: 0,
                    },
                );
            }
            self.rx_q.push_avail(idx as u16);
            unsafe {
                outw(self.io_base + REG_QUEUE_NOTIFY, 0);
            }
        }
        frame
    }
}
