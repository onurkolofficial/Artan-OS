//! # Intel 8254x (`e1000`) Gigabit Ethernet Hardware Driver (`kernel/src/drivers/net/e1000.rs`)
//!
//! Bare-metal PCI MMIO + Bus-Master DMA driver for Intel `82540EM` (`0x100E`),
//! `82545EM` (`0x100F`), `82574L` (`0x10D3`), and compatible QEMU/real NICs.

use alloc::vec::Vec;
use core::ptr;

use artan_shared::HHDM_OFFSET;

use crate::drivers::pci::{self, PciDeviceRecord};
use crate::memory::{pmm, vmm};

/// Number of RX and TX descriptors in each DMA ring.
const RX_RING_LEN: usize = 32;
const TX_RING_LEN: usize = 16;

/// Intel e1000 MMIO register offsets.
const REG_CTRL: usize = 0x0000;
const REG_STATUS: usize = 0x0008;
const REG_EERD: usize = 0x0014;
const REG_IMC: usize = 0x00D8;
const REG_RCTL: usize = 0x0100;
const REG_TCTL: usize = 0x0400;
const REG_TIPG: usize = 0x0410;
const REG_RDBAL: usize = 0x2800;
const REG_RDBAH: usize = 0x2804;
const REG_RDLEN: usize = 0x2808;
const REG_RDH: usize = 0x2810;
const REG_RDT: usize = 0x2818;
const REG_TDBAL: usize = 0x3800;
const REG_TDBAH: usize = 0x3804;
const REG_TDLEN: usize = 0x3808;
const REG_TDH: usize = 0x3810;
const REG_TDT: usize = 0x3818;
const REG_MTA_BASE: usize = 0x5200;
const REG_RAL0: usize = 0x5400;
const REG_RAH0: usize = 0x5404;

/// Legacy e1000 RX Descriptor (`16` bytes, 16-byte aligned).
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct RxDesc {
    addr: u64,
    length: u16,
    checksum: u16,
    status: u8,
    errors: u8,
    special: u16,
}

/// Legacy e1000 TX Descriptor (`16` bytes, 16-byte aligned).
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct TxDesc {
    addr: u64,
    length: u16,
    cso: u8,
    cmd: u8,
    status: u8,
    css: u8,
    special: u16,
}

/// Active Intel `e1000` DMA controller state.
pub struct E1000Driver {
    #[allow(dead_code)]
    pub pci: PciDeviceRecord,
    mmio_virt: usize,
    pub mac: [u8; 6],
    rx_ring_virt: *mut RxDesc,
    rx_bufs_virt: [*mut u8; RX_RING_LEN],
    rx_cur: usize,
    tx_ring_virt: *mut TxDesc,
    tx_bufs_virt: [*mut u8; TX_RING_LEN],
    tx_cur: usize,
    pub tx_packets: u64,
    pub rx_packets: u64,
    pub tx_bytes: u64,
    pub rx_bytes: u64,
}

unsafe impl Send for E1000Driver {}

impl E1000Driver {
    /// Checks whether a PCI record matches a supported Intel `e1000` NIC.
    pub const fn matches(dev: &PciDeviceRecord) -> bool {
        dev.vendor_id == 0x8086
            && matches!(
                dev.device_id,
                0x100E | 0x100F | 0x10D3 | 0x1004 | 0x100C | 0x1019 | 0x107C
            )
    }

    #[inline]
    fn read_reg(&self, off: usize) -> u32 {
        unsafe { ptr::read_volatile((self.mmio_virt + off) as *const u32) }
    }

    #[inline]
    fn write_reg(&self, off: usize, val: u32) {
        unsafe { ptr::write_volatile((self.mmio_virt + off) as *mut u32, val) }
    }

    /// Reads one 16-bit word from the NIC EEPROM via `EERD` (returns `None` if absent).
    fn read_eeprom(&self, addr: u8) -> Option<u16> {
        self.write_reg(REG_EERD, ((addr as u32) << 8) | 0x01);
        for _ in 0..50_000 {
            let v = self.read_reg(REG_EERD);
            if (v & (1 << 4)) != 0 {
                return Some(((v >> 16) & 0xFFFF) as u16);
            }
            core::hint::spin_loop();
        }
        None
    }

    fn read_mac(&self) -> [u8; 6] {
        if let (Some(w0), Some(w1), Some(w2)) = (
            self.read_eeprom(0),
            self.read_eeprom(1),
            self.read_eeprom(2),
        ) {
            let mac = [
                (w0 & 0xFF) as u8,
                (w0 >> 8) as u8,
                (w1 & 0xFF) as u8,
                (w1 >> 8) as u8,
                (w2 & 0xFF) as u8,
                (w2 >> 8) as u8,
            ];
            if mac != [0, 0, 0, 0, 0, 0] && mac != [0xFF; 6] {
                return mac;
            }
        }
        // Fallback: read firmware-programmed `RAL0` / `RAH0`.
        let ral = self.read_reg(REG_RAL0);
        let rah = self.read_reg(REG_RAH0);
        [
            (ral & 0xFF) as u8,
            ((ral >> 8) & 0xFF) as u8,
            ((ral >> 16) & 0xFF) as u8,
            ((ral >> 24) & 0xFF) as u8,
            (rah & 0xFF) as u8,
            ((rah >> 8) & 0xFF) as u8,
        ]
    }

    /// Initializes the `e1000` hardware, maps MMIO, allocates DMA rings, and brings the link up.
    pub fn init(dev: PciDeviceRecord) -> Result<Self, &'static str> {
        if dev.bar0_phys == 0 {
            return Err("e1000 BAR0 is zero");
        }
        pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);

        // Map 128 KiB of e1000 MMIO registers cleanly into the HHDM window.
        vmm::ensure_mmio_mapped(dev.bar0_phys, 128 * 1024)?;
        let mmio_virt = (HHDM_OFFSET + dev.bar0_phys) as usize;

        // Allocate RX & TX descriptor rings (`4 KiB` frame each).
        let rx_ring_phys = pmm::alloc_frame().ok_or("OOM for e1000 RX ring")?;
        let tx_ring_phys = pmm::alloc_frame().ok_or("OOM for e1000 TX ring")?;
        let rx_ring_virt = (HHDM_OFFSET + rx_ring_phys) as *mut RxDesc;
        let tx_ring_virt = (HHDM_OFFSET + tx_ring_phys) as *mut TxDesc;
        unsafe {
            ptr::write_bytes(rx_ring_virt as *mut u8, 0, 4096);
            ptr::write_bytes(tx_ring_virt as *mut u8, 0, 4096);
        }

        let mut rx_bufs_virt = [ptr::null_mut(); RX_RING_LEN];
        let mut rx_bufs_phys = [0u64; RX_RING_LEN];
        for i in 0..RX_RING_LEN {
            let p = pmm::alloc_frame().ok_or("OOM for e1000 RX buf")?;
            let v = (HHDM_OFFSET + p) as *mut u8;
            unsafe { ptr::write_bytes(v, 0, 4096) };
            rx_bufs_phys[i] = p;
            rx_bufs_virt[i] = v;
        }

        let mut tx_bufs_virt = [ptr::null_mut(); TX_RING_LEN];
        let mut tx_bufs_phys = [0u64; TX_RING_LEN];
        for i in 0..TX_RING_LEN {
            let p = pmm::alloc_frame().ok_or("OOM for e1000 TX buf")?;
            let v = (HHDM_OFFSET + p) as *mut u8;
            unsafe { ptr::write_bytes(v, 0, 4096) };
            tx_bufs_phys[i] = p;
            tx_bufs_virt[i] = v;
        }

        let mut drv = Self {
            pci: dev,
            mmio_virt,
            mac: [0; 6],
            rx_ring_virt,
            rx_bufs_virt,
            rx_cur: 0,
            tx_ring_virt,
            tx_bufs_virt,
            tx_cur: 0,
            tx_packets: 0,
            rx_packets: 0,
            tx_bytes: 0,
            rx_bytes: 0,
        };

        // 1. Mask interrupts & trigger soft reset (`CTRL.RST`).
        drv.write_reg(REG_IMC, 0xFFFF_FFFF);
        let ctrl = drv.read_reg(REG_CTRL);
        drv.write_reg(REG_CTRL, ctrl | (1 << 26));
        for _ in 0..50_000 {
            if (drv.read_reg(REG_CTRL) & (1 << 26)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        drv.write_reg(REG_IMC, 0xFFFF_FFFF);

        // 2. Set Link Up (`SLU` bit 6) & Auto-Speed (`ASDE` bit 5).
        let ctrl2 = drv.read_reg(REG_CTRL);
        drv.write_reg(REG_CTRL, (ctrl2 | (1 << 6) | (1 << 5)) & !(1 << 3));

        // 3. Read MAC and program Receive Address 0 (`RAL0` / `RAH0`).
        drv.mac = drv.read_mac();
        let ral = (drv.mac[0] as u32)
            | ((drv.mac[1] as u32) << 8)
            | ((drv.mac[2] as u32) << 16)
            | ((drv.mac[3] as u32) << 24);
        let rah = (drv.mac[4] as u32) | ((drv.mac[5] as u32) << 8) | (1 << 31);
        drv.write_reg(REG_RAL0, ral);
        drv.write_reg(REG_RAH0, rah);

        // Clear multicast table array (`128` entries).
        for i in 0..128 {
            drv.write_reg(REG_MTA_BASE + i * 4, 0);
        }

        // 4. Configure RX descriptor ring (`2048`-byte buffers, broadcast accept).
        for i in 0..RX_RING_LEN {
            unsafe {
                ptr::write_volatile(
                    drv.rx_ring_virt.add(i),
                    RxDesc {
                        addr: rx_bufs_phys[i],
                        length: 0,
                        checksum: 0,
                        status: 0,
                        errors: 0,
                        special: 0,
                    },
                );
            }
        }
        drv.write_reg(REG_RDBAL, rx_ring_phys as u32);
        drv.write_reg(REG_RDBAH, (rx_ring_phys >> 32) as u32);
        drv.write_reg(
            REG_RDLEN,
            (RX_RING_LEN * core::mem::size_of::<RxDesc>()) as u32,
        );
        drv.write_reg(REG_RDH, 0);
        drv.write_reg(REG_RDT, (RX_RING_LEN - 1) as u32);
        // RCTL: EN (1<<1) | SBP (1<<2) | UPE (1<<3) | MPE (1<<4) | BAM (1<<15) | BSIZE_2048 (0) | SECRC (1<<26)
        drv.write_reg(
            REG_RCTL,
            (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 15) | (1 << 26),
        );

        // 5. Configure TX descriptor ring.
        for i in 0..TX_RING_LEN {
            unsafe {
                ptr::write_volatile(
                    drv.tx_ring_virt.add(i),
                    TxDesc {
                        addr: tx_bufs_phys[i],
                        length: 0,
                        cso: 0,
                        cmd: 0,
                        status: 1, // DD = 1 (initially free)
                        css: 0,
                        special: 0,
                    },
                );
            }
        }
        drv.write_reg(REG_TDBAL, tx_ring_phys as u32);
        drv.write_reg(REG_TDBAH, (tx_ring_phys >> 32) as u32);
        drv.write_reg(
            REG_TDLEN,
            (TX_RING_LEN * core::mem::size_of::<TxDesc>()) as u32,
        );
        drv.write_reg(REG_TDH, 0);
        drv.write_reg(REG_TDT, 0);
        drv.write_reg(REG_TIPG, 0x0060_200A);
        // TCTL: EN (1<<1) | PSP (1<<3) | CT=0x10 (16<<4) | COLD=0x40 (0x40<<12)
        drv.write_reg(REG_TCTL, (1 << 1) | (1 << 3) | (0x10 << 4) | (0x40 << 12));

        Ok(drv)
    }

    /// Returns `true` when hardware link status bit (`STATUS.LU`) is high.
    pub fn link_up(&self) -> bool {
        (self.read_reg(REG_STATUS) & (1 << 1)) != 0
    }

    /// Returns negotiated hardware link speed in Mbps (`10`, `100`, or `1000`).
    pub fn speed_mbps(&self) -> u32 {
        match (self.read_reg(REG_STATUS) >> 6) & 0x3 {
            0 => 10,
            1 => 100,
            _ => 1000,
        }
    }

    /// Transmits a raw Ethernet II frame (`14..=1518` bytes) via Bus-Master DMA.
    pub fn send_frame(&mut self, frame: &[u8]) -> Result<(), &'static str> {
        if frame.is_empty() || frame.len() > 2048 {
            return Err("invalid ethernet frame length");
        }
        let idx = self.tx_cur;
        let desc_ptr = unsafe { self.tx_ring_virt.add(idx) };

        // Wait briefly for descriptor DD bit to become ready
        for _ in 0..100_000 {
            let st = unsafe { ptr::read_volatile(&(*desc_ptr).status) };
            if (st & 0x01) != 0 {
                break;
            }
            core::hint::spin_loop();
        }

        unsafe {
            ptr::copy_nonoverlapping(frame.as_ptr(), self.tx_bufs_virt[idx], frame.len());
            ptr::write_volatile(&mut (*desc_ptr).length, frame.len() as u16);
            // CMD: EOP (1<<0) | IFCS (1<<1) | RS (1<<3)
            ptr::write_volatile(&mut (*desc_ptr).cmd, 0x0B);
            ptr::write_volatile(&mut (*desc_ptr).status, 0);
        }

        self.tx_cur = (idx + 1) % TX_RING_LEN;
        self.write_reg(REG_TDT, self.tx_cur as u32);

        self.tx_packets = self.tx_packets.saturating_add(1);
        self.tx_bytes = self.tx_bytes.saturating_add(frame.len() as u64);
        Ok(())
    }

    /// Polls the RX ring for one received Ethernet frame, copying it out and recycling the slot.
    pub fn poll_rx(&mut self) -> Option<Vec<u8>> {
        let idx = self.rx_cur;
        let desc_ptr = unsafe { self.rx_ring_virt.add(idx) };
        let status = unsafe { ptr::read_volatile(&(*desc_ptr).status) };
        if (status & 0x01) == 0 {
            return None;
        }
        let len = (unsafe { ptr::read_volatile(&(*desc_ptr).length) } as usize).min(2048);
        let mut out = Vec::with_capacity(len);
        unsafe {
            let slice = core::slice::from_raw_parts(self.rx_bufs_virt[idx], len);
            out.extend_from_slice(slice);
            ptr::write_volatile(&mut (*desc_ptr).status, 0);
        }

        let old_idx = idx;
        self.rx_cur = (idx + 1) % RX_RING_LEN;
        self.write_reg(REG_RDT, old_idx as u32);

        self.rx_packets = self.rx_packets.saturating_add(1);
        self.rx_bytes = self.rx_bytes.saturating_add(len as u64);
        Some(out)
    }
}
