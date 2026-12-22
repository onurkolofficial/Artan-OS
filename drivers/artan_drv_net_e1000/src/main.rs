//! # Artan OS Intel `e1000` Gigabit Ethernet System Driver (`/System/Drivers/net_e1000.artdrv`)
//!
//! Crash-isolated Ring 3 official `.artdrv` driver implementing Intel 82540EM/82545EM/82574L
//! MMIO register programming, EEPROM MAC discovery, and Bus-Master DMA RX/TX rings bridged
//! to the kernel TCP/IP stack (`kernel/src/drivers/net/mod.rs`).

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::mem::size_of;
use core::ptr;
use core::sync::atomic::{fence, Ordering};

use libartan_drv::{drv_class, ArtanDriver, DmaBuffer, DriverContext, DrvPciDevice, MmioRegion, PollAction};

const RX_RING_LEN: usize = 32;
const TX_RING_LEN: usize = 16;
const BUF_STRIDE: usize = 2048;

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

struct E1000Hw {
    mmio: MmioRegion,
    mac: [u8; 6],
    rx_ring: DmaBuffer,
    rx_bufs: DmaBuffer,
    rx_cur: usize,
    tx_ring: DmaBuffer,
    tx_bufs: DmaBuffer,
    tx_cur: usize,
    tx_packets: u64,
    rx_packets: u64,
}

impl E1000Hw {
    #[inline]
    fn r32(&self, off: usize) -> u32 {
        self.mmio.read_u32(off).unwrap_or(0)
    }

    #[inline]
    fn w32(&self, off: usize, v: u32) {
        let _ = self.mmio.write_u32(off, v);
    }

    fn read_eeprom(&self, addr: u8) -> Option<u16> {
        self.w32(REG_EERD, ((addr as u32) << 8) | 0x01);
        for _ in 0..50_000 {
            let v = self.r32(REG_EERD);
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
            if mac != [0; 6] && mac != [0xFF; 6] {
                return mac;
            }
        }
        let ral = self.r32(REG_RAL0);
        let rah = self.r32(REG_RAH0);
        [
            (ral & 0xFF) as u8,
            ((ral >> 8) & 0xFF) as u8,
            ((ral >> 16) & 0xFF) as u8,
            ((ral >> 24) & 0xFF) as u8,
            (rah & 0xFF) as u8,
            ((rah >> 8) & 0xFF) as u8,
        ]
    }

    fn link_up(&self) -> bool {
        (self.r32(REG_STATUS) & (1 << 1)) != 0
    }

    fn speed_mbps(&self) -> u32 {
        match (self.r32(REG_STATUS) >> 6) & 0x3 {
            0 => 10,
            1 => 100,
            _ => 1000,
        }
    }

    fn send_frame(&mut self, frame: &[u8]) {
        if frame.is_empty() || frame.len() > BUF_STRIDE {
            return;
        }
        let idx = self.tx_cur;
        let desc_ptr = unsafe { (self.tx_ring.virt_addr() as *mut TxDesc).add(idx) };
        for _ in 0..100_000 {
            let st = unsafe { ptr::read_volatile(&(*desc_ptr).status) };
            if (st & 0x01) != 0 {
                break;
            }
            core::hint::spin_loop();
        }
        let buf_ptr = (self.tx_bufs.virt_addr() as usize + idx * BUF_STRIDE) as *mut u8;
        unsafe {
            ptr::copy_nonoverlapping(frame.as_ptr(), buf_ptr, frame.len());
            fence(Ordering::SeqCst);
            ptr::write_volatile(&mut (*desc_ptr).length, frame.len() as u16);
            ptr::write_volatile(&mut (*desc_ptr).cmd, 0x0B); // EOP | IFCS | RS
            ptr::write_volatile(&mut (*desc_ptr).status, 0);
        }
        self.tx_cur = (idx + 1) % TX_RING_LEN;
        fence(Ordering::SeqCst);
        self.w32(REG_TDT, self.tx_cur as u32);
        self.tx_packets = self.tx_packets.saturating_add(1);
    }

    fn poll_rx(&mut self, out: &mut Vec<u8>) -> bool {
        let idx = self.rx_cur;
        let desc_ptr = unsafe { (self.rx_ring.virt_addr() as *mut RxDesc).add(idx) };
        let status = unsafe { ptr::read_volatile(&(*desc_ptr).status) };
        if (status & 0x01) == 0 {
            return false;
        }
        let len = (unsafe { ptr::read_volatile(&(*desc_ptr).length) } as usize).min(BUF_STRIDE);
        out.clear();
        let buf_ptr = (self.rx_bufs.virt_addr() as usize + idx * BUF_STRIDE) as *const u8;
        unsafe {
            out.extend_from_slice(core::slice::from_raw_parts(buf_ptr, len));
            ptr::write_volatile(&mut (*desc_ptr).status, 0);
        }
        let old_idx = idx;
        self.rx_cur = (idx + 1) % RX_RING_LEN;
        self.w32(REG_RDT, old_idx as u32);
        self.rx_packets = self.rx_packets.saturating_add(1);
        true
    }

    fn stop(&self) {
        self.w32(REG_RCTL, 0);
        self.w32(REG_TCTL, 0);
        self.w32(REG_IMC, 0xFFFF_FFFF);
    }
}

struct E1000Driver {
    dev: Option<DrvPciDevice>,
    hw: Option<E1000Hw>,
    tx_staging: Vec<u8>,
    rx_staging: Vec<u8>,
    idle_polls: u32,
}

impl E1000Driver {
    fn new() -> Self {
        Self {
            dev: None,
            hw: None,
            tx_staging: vec![0u8; BUF_STRIDE],
            rx_staging: Vec::with_capacity(BUF_STRIDE),
            idle_polls: 0,
        }
    }
}

impl ArtanDriver for E1000Driver {
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let devs = ctx.pci_devices();
        let dev = devs
            .into_iter()
            .find(|d| d.bar0_phys != 0)
            .ok_or("No Intel e1000 PCI NIC with valid MMIO BAR0")?;
        self.dev = Some(dev);
        Ok(())
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let dev = self.dev.ok_or("Missing e1000 PCI device")?;
        let bdf = DriverContext::fmt_bdf(&dev);
        ctx.pci_enable_bus_master(&dev)?;

        let mmio = ctx.map_bar(&dev, 0, 128 * 1024)?;
        let rx_ring = ctx.alloc_dma(4096)?;
        let tx_ring = ctx.alloc_dma(4096)?;
        let rx_bufs = ctx.alloc_dma(RX_RING_LEN * BUF_STRIDE)?;
        let tx_bufs = ctx.alloc_dma(TX_RING_LEN * BUF_STRIDE)?;

        let mut hw = E1000Hw {
            mmio,
            mac: [0; 6],
            rx_ring,
            rx_bufs,
            rx_cur: 0,
            tx_ring,
            tx_bufs,
            tx_cur: 0,
            tx_packets: 0,
            rx_packets: 0,
        };

        hw.w32(REG_IMC, 0xFFFF_FFFF);
        let ctrl = hw.r32(REG_CTRL);
        hw.w32(REG_CTRL, ctrl | (1 << 26));
        for _ in 0..50_000 {
            if (hw.r32(REG_CTRL) & (1 << 26)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        hw.w32(REG_IMC, 0xFFFF_FFFF);

        let ctrl2 = hw.r32(REG_CTRL);
        hw.w32(REG_CTRL, (ctrl2 | (1 << 6) | (1 << 5)) & !(1 << 3));

        hw.mac = hw.read_mac();
        let ral = (hw.mac[0] as u32)
            | ((hw.mac[1] as u32) << 8)
            | ((hw.mac[2] as u32) << 16)
            | ((hw.mac[3] as u32) << 24);
        let rah = (hw.mac[4] as u32) | ((hw.mac[5] as u32) << 8) | (1 << 31);
        hw.w32(REG_RAL0, ral);
        hw.w32(REG_RAH0, rah);

        for i in 0..128 {
            hw.w32(REG_MTA_BASE + i * 4, 0);
        }

        let rx_ring_ptr = hw.rx_ring.virt_addr() as *mut RxDesc;
        let rx_buf_base = hw.rx_bufs.phys_addr();
        for i in 0..RX_RING_LEN {
            unsafe {
                ptr::write_volatile(
                    rx_ring_ptr.add(i),
                    RxDesc {
                        addr: rx_buf_base + (i * BUF_STRIDE) as u64,
                        length: 0,
                        checksum: 0,
                        status: 0,
                        errors: 0,
                        special: 0,
                    },
                );
            }
        }
        let rx_ring_pa = hw.rx_ring.phys_addr();
        hw.w32(REG_RDBAL, rx_ring_pa as u32);
        hw.w32(REG_RDBAH, (rx_ring_pa >> 32) as u32);
        hw.w32(REG_RDLEN, (RX_RING_LEN * size_of::<RxDesc>()) as u32);
        hw.w32(REG_RDH, 0);
        hw.w32(REG_RDT, (RX_RING_LEN - 1) as u32);
        hw.w32(
            REG_RCTL,
            (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 15) | (1 << 26),
        );

        let tx_ring_ptr = hw.tx_ring.virt_addr() as *mut TxDesc;
        let tx_buf_base = hw.tx_bufs.phys_addr();
        for i in 0..TX_RING_LEN {
            unsafe {
                ptr::write_volatile(
                    tx_ring_ptr.add(i),
                    TxDesc {
                        addr: tx_buf_base + (i * BUF_STRIDE) as u64,
                        length: 0,
                        cso: 0,
                        cmd: 0,
                        status: 1,
                        css: 0,
                        special: 0,
                    },
                );
            }
        }
        let tx_ring_pa = hw.tx_ring.phys_addr();
        hw.w32(REG_TDBAL, tx_ring_pa as u32);
        hw.w32(REG_TDBAH, (tx_ring_pa >> 32) as u32);
        hw.w32(REG_TDLEN, (TX_RING_LEN * size_of::<TxDesc>()) as u32);
        hw.w32(REG_TDH, 0);
        hw.w32(REG_TDT, 0);
        hw.w32(REG_TIPG, 0x0060_200A);
        hw.w32(REG_TCTL, (1 << 1) | (1 << 3) | (0x10 << 4) | (0x40 << 12));

        let adapter_name = format!(
            "Intel e1000 (.artdrv, {:04x}:{:04x})",
            dev.vendor_id, dev.device_id
        );
        let mac = hw.mac;
        let link = hw.link_up();
        let speed = hw.speed_mbps();
        self.hw = Some(hw);

        ctx.register_device(&adapter_name, drv_class::NETWORK, &bdf)?;
        ctx.publish_network_nic(&adapter_name, mac, link, speed)?;
        let st = format!(
            "MAC {:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} | {} {}Mbps",
            mac[0], mac[1], mac[2], mac[3], mac[4], mac[5],
            if link { "UP" } else { "DOWN" },
            speed
        );
        let _ = ctx.set_status(&st, 0);
        let _ = ctx.publish_event(&format!("{} online on {} ({})", adapter_name, bdf, st));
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
            hw.send_frame(&self.tx_staging[..n]);
            moved = true;
        }
        for _ in 0..32 {
            if !hw.poll_rx(&mut self.rx_staging) {
                break;
            }
            let _ = ctx.inject_network_rx(&self.rx_staging);
            moved = true;
        }

        if moved {
            self.idle_polls = 0;
            let st = format!(
                "{}Mbps | TX={} RX={}",
                hw.speed_mbps(),
                hw.tx_packets,
                hw.rx_packets
            );
            let _ = ctx.set_status(&st, (hw.tx_packets + hw.rx_packets) as u32);
            PollAction::SleepMs(0)
        } else {
            self.idle_polls = self.idle_polls.wrapping_add(1);
            if self.idle_polls % 100 == 0 {
                let _ = ctx.publish_network_nic("", hw.mac, hw.link_up(), hw.speed_mbps());
            }
            PollAction::SleepMs(10)
        }
    }

    fn on_stop(&mut self, _ctx: &mut DriverContext) {
        if let Some(hw) = self.hw.as_ref() {
            hw.stop();
        }
    }
}

libartan_drv::driver_main!(E1000Driver::new);
