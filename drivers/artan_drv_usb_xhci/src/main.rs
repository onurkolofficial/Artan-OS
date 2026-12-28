//! # Artan OS USB 3.x xHCI Host Controller & HID System Driver (`/System/Drivers/usb_xhci.artdrv`)
//!
//! Crash-isolated Ring 3 official `.artdrv` driver implementing full bare-metal USB 3.x xHCI
//! initialization (`USBLEGSUP`, `HCRST`, DCBAA, Scratchpad, 256-TRB Command/Event Rings,
//! ERST, Root Hub port reset, `Enable Slot`, `Address Device`, Control Transfers, HID Report
//! Descriptor parsing, and Interrupt IN HID polling) bridged to `kernel/src/drivers/usb_xhci.rs`.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::ptr;
use core::sync::atomic::{fence, Ordering};

use libartan_drv::{
    drv_class, ArtanDriver, DmaBuffer, DriverContext, DrvPciDevice, MmioRegion, PollAction,
};

const RING_TRBS: usize = 256;

const TRB_NORMAL: u32 = 1;
const TRB_SETUP_STAGE: u32 = 2;
const TRB_DATA_STAGE: u32 = 3;
const TRB_STATUS_STAGE: u32 = 4;
const TRB_LINK: u32 = 6;
const TRB_ENABLE_SLOT: u32 = 9;
const TRB_DISABLE_SLOT: u32 = 10;
const TRB_ADDRESS_DEVICE: u32 = 11;
const TRB_CONFIGURE_EP: u32 = 12;
const TRB_TRANSFER_EVENT: u32 = 32;
const TRB_CMD_COMPLETION: u32 = 33;

const HID_KIND_KEYBOARD: u8 = 0;
const HID_KIND_MOUSE: u8 = 1;
const HID_KIND_TABLET: u8 = 2;

#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct Trb {
    param: u64,
    status: u32,
    control: u32,
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Default)]
struct ErstEntry {
    base: u64,
    size: u32,
    rsvd: u32,
}

#[derive(Clone, Copy)]
struct PointerLayout {
    has_report_id: bool,
    report_id: u8,
    is_absolute: bool,
    btn_bit_off: u16,
    btn_bits: u8,
    x_bit_off: u16,
    x_bits: u8,
    x_max: u32,
    y_bit_off: u16,
    y_bits: u8,
    y_max: u32,
    wheel_bit_off: Option<u16>,
    wheel_bits: u8,
}

impl PointerLayout {
    const fn default_tablet() -> Self {
        Self {
            has_report_id: false,
            report_id: 0,
            is_absolute: true,
            btn_bit_off: 0,
            btn_bits: 3,
            x_bit_off: 8,
            x_bits: 16,
            x_max: 32767,
            y_bit_off: 24,
            y_bits: 16,
            y_max: 32767,
            wheel_bit_off: Some(40),
            wheel_bits: 8,
        }
    }

    const fn default_mouse() -> Self {
        Self {
            has_report_id: false,
            report_id: 0,
            is_absolute: false,
            btn_bit_off: 0,
            btn_bits: 3,
            x_bit_off: 8,
            x_bits: 8,
            x_max: 127,
            y_bit_off: 16,
            y_bits: 8,
            y_max: 127,
            wheel_bit_off: Some(24),
            wheel_bits: 8,
        }
    }
}

struct TransferRing {
    dma: DmaBuffer,
    enqueue: usize,
    cycle: bool,
}

impl TransferRing {
    fn alloc(ctx: &DriverContext) -> Result<Self, &'static str> {
        let dma = ctx.alloc_dma(4096)?;
        Ok(Self {
            dma,
            enqueue: 0,
            cycle: true,
        })
    }

    fn phys(&self) -> u64 {
        self.dma.phys_addr()
    }

    fn push(&mut self, param: u64, status: u32, control_no_cycle: u32) -> u64 {
        let trbs = self.dma.virt_addr() as *mut Trb;
        let idx = self.enqueue;
        let trb_phys = self.dma.phys_addr() + (idx * 16) as u64;
        let cyc = if self.cycle { 1u32 } else { 0u32 };

        unsafe {
            ptr::write_volatile(&mut (*trbs.add(idx)).param, param);
            ptr::write_volatile(&mut (*trbs.add(idx)).status, status);
            fence(Ordering::Release);
            ptr::write_volatile(&mut (*trbs.add(idx)).control, (control_no_cycle & !1) | cyc);
        }

        self.enqueue += 1;
        if self.enqueue >= RING_TRBS - 1 {
            let link_idx = RING_TRBS - 1;
            let link_cyc = if self.cycle { 1u32 } else { 0u32 };
            unsafe {
                ptr::write_volatile(&mut (*trbs.add(link_idx)).param, self.dma.phys_addr());
                ptr::write_volatile(&mut (*trbs.add(link_idx)).status, 0);
                fence(Ordering::Release);
                ptr::write_volatile(
                    &mut (*trbs.add(link_idx)).control,
                    (TRB_LINK << 10) | (1 << 1) | link_cyc,
                );
            }
            self.enqueue = 0;
            self.cycle = !self.cycle;
        }
        trb_phys
    }
}

struct ActiveHidEndpoint {
    kind: u8,
    port: u8,
    slot_id: u8,
    dci: u8,
    ep_ring: TransferRing,
    buf: DmaBuffer,
    report_len: u16,
    ptr_layout: PointerLayout,
}

struct ActiveMscDevice {
    port: u8,
    slot_id: u8,
    dci_out: u8,
    dci_in: u8,
    out_ring: TransferRing,
    in_ring: TransferRing,
    cbw_buf: DmaBuffer,
    data_buf: DmaBuffer,
    next_tag: u32,
    total_sectors: u64,
    block_size: u32,
}

struct ActiveSlotResources {
    port: u8,
    slot_id: u8,
    _dev_ctx: DmaBuffer,
    _in_ctx: DmaBuffer,
    _ep0_ring: TransferRing,
}

struct XhciHw {
    mmio: MmioRegion,
    op_off: usize,
    rt_off: usize,
    db_off: usize,
    ctx_size: usize,
    max_slots: u8,
    max_ports: u8,
    dcbaa: DmaBuffer,
    _scratch_arr: Option<DmaBuffer>,
    _scratch_bufs: Vec<DmaBuffer>,
    cmd_ring: TransferRing,
    evt_ring: DmaBuffer,
    _erst: DmaBuffer,
    evt_dequeue: usize,
    evt_cycle: bool,
    deferred_events: Vec<Trb>,
    dma_scratch: DmaBuffer,
    slot_resources: Vec<ActiveSlotResources>,
    hid_eps: Vec<ActiveHidEndpoint>,
    msc_devs: Vec<ActiveMscDevice>,
    port_connected: [bool; 32],
}

impl XhciHw {
    #[inline]
    fn rd32(&self, off: usize) -> u32 {
        self.mmio.read_u32(off).unwrap_or(0)
    }

    #[inline]
    fn wr32(&self, off: usize, v: u32) {
        let _ = self.mmio.write_u32(off, v);
    }

    #[inline]
    fn rd_op32(&self, off: usize) -> u32 {
        self.rd32(self.op_off + off)
    }

    #[inline]
    fn wr_op32(&self, off: usize, v: u32) {
        self.wr32(self.op_off + off, v);
    }

    #[inline]
    fn wr_op64(&self, off: usize, v: u64) {
        self.wr_op32(off, v as u32);
        self.wr_op32(off + 4, (v >> 32) as u32);
    }

    #[inline]
    fn wr_rt32(&self, off: usize, v: u32) {
        self.wr32(self.rt_off + off, v);
    }

    #[inline]
    fn wr_rt64(&self, off: usize, v: u64) {
        self.wr_rt32(off, v as u32);
        self.wr_rt32(off + 4, (v >> 32) as u32);
    }

    #[inline]
    fn ring_doorbell(&self, slot: u8, target: u32) {
        fence(Ordering::SeqCst);
        self.wr32(self.db_off + (slot as usize) * 4, target);
    }

    fn pop_event(&mut self) -> Option<Trb> {
        let trbs = self.evt_ring.virt_addr() as *const Trb;
        let trb_ptr = unsafe { trbs.add(self.evt_dequeue) };
        let control = unsafe { ptr::read_volatile(&(*trb_ptr).control) };
        let cyc = if self.evt_cycle { 1u32 } else { 0u32 };
        if (control & 1) != cyc {
            return None;
        }
        fence(Ordering::Acquire);
        let param = unsafe { ptr::read_volatile(&(*trb_ptr).param) };
        let status = unsafe { ptr::read_volatile(&(*trb_ptr).status) };
        let cur = Trb { param, status, control };
        self.evt_dequeue += 1;
        if self.evt_dequeue >= RING_TRBS {
            self.evt_dequeue = 0;
            self.evt_cycle = !self.evt_cycle;
        }
        let next_erdp = self.evt_ring.phys_addr() + (self.evt_dequeue * 16) as u64;
        self.wr_rt64(0x38, next_erdp | (1 << 3));
        Some(cur)
    }

    fn run_command(&mut self, param: u64, status: u32, control: u32) -> Option<(u8, u8)> {
        let _ = self.cmd_ring.push(param, status, control);
        self.ring_doorbell(0, 0);

        for _ in 0..800_000 {
            if let Some(ev) = self.pop_event() {
                let ev_type = (ev.control >> 10) & 0x3F;
                if ev_type == TRB_CMD_COMPLETION {
                    let cc = ((ev.status >> 24) & 0xFF) as u8;
                    let slot = ((ev.control >> 24) & 0xFF) as u8;
                    return Some((cc, slot));
                } else if ev_type == TRB_TRANSFER_EVENT && self.deferred_events.len() < 64 {
                    self.deferred_events.push(ev);
                }
            }
            core::hint::spin_loop();
        }
        None
    }

    fn control_transfer(
        &mut self,
        slot_id: u8,
        ep0_ring: &mut TransferRing,
        setup: [u8; 8],
        data_phys: u64,
        data_len: u16,
        dir_in: bool,
    ) -> bool {
        let setup_u64 = u64::from_le_bytes(setup);
        let trt: u32 = if data_len == 0 {
            0
        } else if dir_in {
            3
        } else {
            2
        };

        let _ = ep0_ring.push(
            setup_u64,
            8,
            (TRB_SETUP_STAGE << 10) | (1 << 6) | (trt << 16),
        );
        if data_len > 0 {
            let dir_bit = if dir_in { 1u32 << 16 } else { 0 };
            let _ = ep0_ring.push(data_phys, data_len as u32, (TRB_DATA_STAGE << 10) | dir_bit);
        }
        let status_dir = if data_len > 0 && dir_in { 0 } else { 1u32 << 16 };
        let _ = ep0_ring.push(0, 0, (TRB_STATUS_STAGE << 10) | (1 << 5) | status_dir);

        self.ring_doorbell(slot_id, 1);

        for _ in 0..800_000 {
            if let Some(ev) = self.pop_event() {
                let ev_type = (ev.control >> 10) & 0x3F;
                if ev_type == TRB_TRANSFER_EVENT {
                    let ev_slot = ((ev.control >> 24) & 0xFF) as u8;
                    let ev_dci = ((ev.control >> 16) & 0x1F) as u8;
                    let cc = ((ev.status >> 24) & 0xFF) as u8;
                    if ev_slot == slot_id && ev_dci == 1 {
                        return cc == 1 || cc == 13;
                    } else if self.deferred_events.len() < 64 {
                        self.deferred_events.push(ev);
                    }
                }
            }
            core::hint::spin_loop();
        }
        false
    }

    fn bulk_transfer_wait(
        &mut self,
        slot_id: u8,
        dci: u8,
        ring: &mut TransferRing,
        buf_phys: u64,
        len: u32,
        dir_in: bool,
    ) -> Option<usize> {
        let isp = if dir_in { 1u32 << 2 } else { 0 };
        let _ = ring.push(buf_phys, len, (TRB_NORMAL << 10) | isp | (1 << 5));
        self.ring_doorbell(slot_id, dci as u32);

        for _ in 0..2_000_000 {
            if let Some(ev) = self.pop_event() {
                let ev_type = (ev.control >> 10) & 0x3F;
                if ev_type == TRB_TRANSFER_EVENT {
                    let ev_slot = ((ev.control >> 24) & 0xFF) as u8;
                    let ev_dci = ((ev.control >> 16) & 0x1F) as u8;
                    let cc = ((ev.status >> 24) & 0xFF) as u8;
                    if ev_slot == slot_id && ev_dci == dci {
                        if cc == 1 || cc == 13 {
                            let residual = (ev.status & 0x00FF_FFFF) as usize;
                            return Some((len as usize).saturating_sub(residual));
                        }
                        return None;
                    } else if self.deferred_events.len() < 64 {
                        self.deferred_events.push(ev);
                    }
                }
            }
            core::hint::spin_loop();
        }
        None
    }

    fn bot_scsi_cmd_dev(
        &mut self,
        dev: &mut ActiveMscDevice,
        cdb: &[u8],
        dir_in: bool,
        data_len: usize,
        write_src: &[u8],
    ) -> Result<usize, u8> {
        if data_len > 4096 || cdb.len() > 16 {
            return Err(0xFF);
        }
        let tag = dev.next_tag;
        dev.next_tag = dev.next_tag.wrapping_add(1).max(1);

        let cbw_slice = dev.cbw_buf.as_mut_slice();
        cbw_slice[..128].fill(0);
        cbw_slice[0..4].copy_from_slice(&0x4342_5355u32.to_le_bytes()); // "USBC"
        cbw_slice[4..8].copy_from_slice(&tag.to_le_bytes());
        cbw_slice[8..12].copy_from_slice(&(data_len as u32).to_le_bytes());
        cbw_slice[12] = if dir_in { 0x80 } else { 0x00 };
        cbw_slice[13] = 0; // LUN 0
        cbw_slice[14] = cdb.len() as u8;
        cbw_slice[15..15 + cdb.len()].copy_from_slice(cdb);

        let cbw_phys = dev.cbw_buf.phys_addr();
        let csw_phys = cbw_phys + 64;
        let data_phys = dev.data_buf.phys_addr();

        // 1. Command Block Wrapper (31 bytes Bulk OUT)
        if self
            .bulk_transfer_wait(dev.slot_id, dev.dci_out, &mut dev.out_ring, cbw_phys, 31, false)
            .is_none()
        {
            return Err(0xFE);
        }

        // 2. Optional Data Stage
        let mut xferred = 0usize;
        if data_len > 0 {
            if !dir_in {
                let take = data_len.min(write_src.len());
                dev.data_buf.as_mut_slice()[..data_len].fill(0);
                dev.data_buf.as_mut_slice()[..take].copy_from_slice(&write_src[..take]);
                if self
                    .bulk_transfer_wait(
                        dev.slot_id,
                        dev.dci_out,
                        &mut dev.out_ring,
                        data_phys,
                        data_len as u32,
                        false,
                    )
                    .is_none()
                {
                    return Err(0xFD);
                }
                xferred = data_len;
            } else {
                dev.data_buf.as_mut_slice()[..data_len].fill(0);
                match self.bulk_transfer_wait(
                    dev.slot_id,
                    dev.dci_in,
                    &mut dev.in_ring,
                    data_phys,
                    data_len as u32,
                    true,
                ) {
                    Some(n) => xferred = n,
                    None => return Err(0xFC),
                }
            }
        }

        // 3. Command Status Wrapper (13 bytes Bulk IN)
        let Some(csw_len) =
            self.bulk_transfer_wait(dev.slot_id, dev.dci_in, &mut dev.in_ring, csw_phys, 13, true)
        else {
            return Err(0xFB);
        };
        if csw_len < 13 {
            return Err(0xFA);
        }
        let csw = &dev.cbw_buf.as_slice()[64..77];
        let sig = u32::from_le_bytes([csw[0], csw[1], csw[2], csw[3]]);
        let rtag = u32::from_le_bytes([csw[4], csw[5], csw[6], csw[7]]);
        let status = csw[12];
        if sig != 0x5342_5355 || rtag != tag {
            return Err(0xF9);
        }
        if status != 0 {
            return Err(status);
        }
        Ok(xferred)
    }

    fn execute_msc_job(
        &mut self,
        slot_id: u8,
        op: u8,
        lba: u64,
        count: u16,
        write_data: &[u8],
    ) -> Result<Vec<u8>, ()> {
        let Some(pos) = self.msc_devs.iter().position(|m| m.slot_id == slot_id) else {
            return Err(());
        };
        let mut dev = self.msc_devs.swap_remove(pos);
        let res = match op {
            0 => {
                // SCSI READ(10)
                let blk_sz = dev.block_size.max(512) as usize;
                let byte_len = (count as usize).saturating_mul(blk_sz).min(4096);
                let lba32 = lba as u32;
                let cdb = [
                    0x28,
                    0,
                    (lba32 >> 24) as u8,
                    (lba32 >> 16) as u8,
                    (lba32 >> 8) as u8,
                    lba32 as u8,
                    0,
                    (count >> 8) as u8,
                    count as u8,
                    0,
                ];
                match self.bot_scsi_cmd_dev(&mut dev, &cdb, true, byte_len, &[]) {
                    Ok(_) => Ok(dev.data_buf.as_slice()[..byte_len].to_vec()),
                    Err(_) => Err(()),
                }
            }
            1 => {
                // SCSI WRITE(10)
                let blk_sz = dev.block_size.max(512) as usize;
                let byte_len = (count as usize).saturating_mul(blk_sz).min(4096);
                let lba32 = lba as u32;
                let cdb = [
                    0x2A,
                    0,
                    (lba32 >> 24) as u8,
                    (lba32 >> 16) as u8,
                    (lba32 >> 8) as u8,
                    lba32 as u8,
                    0,
                    (count >> 8) as u8,
                    count as u8,
                    0,
                ];
                match self.bot_scsi_cmd_dev(&mut dev, &cdb, false, byte_len, write_data) {
                    Ok(_) => Ok(Vec::new()),
                    Err(_) => Err(()),
                }
            }
            2 => {
                // SCSI SYNCHRONIZE CACHE(10)
                let cdb = [0x35, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                let _ = self.bot_scsi_cmd_dev(&mut dev, &cdb, false, 0, &[]);
                Ok(Vec::new())
            }
            _ => Err(()),
        };
        self.msc_devs.push(dev);
        res
    }

    fn arm_hid_endpoint(mmio: &MmioRegion, db_off: usize, ep: &mut ActiveHidEndpoint) {
        let len = (ep.report_len as u32).clamp(1, 64);
        ep.buf.as_mut_slice()[..len as usize].fill(0);
        let _ = ep
            .ep_ring
            .push(ep.buf.phys_addr(), len, (TRB_NORMAL << 10) | (1 << 2) | (1 << 5));
        fence(Ordering::SeqCst);
        let _ = mmio.write_u32(db_off + (ep.slot_id as usize) * 4, ep.dci as u32);
    }

    fn enumerate_port(&mut self, ctx: &DriverContext, port: u8) {
        let port_off = 0x400 + ((port as usize) - 1) * 0x10;
        let mut portsc = self.rd_op32(port_off);

        if (portsc & 0x02) == 0 {
            let reset_val = (portsc & 0x0E00_0200) | (1 << 4);
            self.wr_op32(port_off, reset_val);
            for _ in 0..800_000 {
                portsc = self.rd_op32(port_off);
                if (portsc & (1 << 21)) != 0 || ((portsc & (1 << 4)) == 0 && (portsc & 0x02) != 0)
                {
                    break;
                }
                core::hint::spin_loop();
            }
            self.wr_op32(port_off, (portsc & 0x0E00_0200) | (1 << 21) | (1 << 17));
            portsc = self.rd_op32(port_off);
        }
        if (portsc & 0x02) == 0 {
            return;
        }

        let speed = ((portsc >> 10) & 0x0F) as u8;
        let Some((cc, slot_id)) = self.run_command(0, 0, TRB_ENABLE_SLOT << 10) else {
            return;
        };
        if cc != 1 || slot_id == 0 || slot_id > self.max_slots {
            return;
        }

        let Ok(dev_ctx) = ctx.alloc_dma(4096) else {
            return;
        };
        let Ok(in_ctx_dma) = ctx.alloc_dma(4096) else {
            return;
        };
        let Ok(mut ep0_ring) = TransferRing::alloc(ctx) else {
            return;
        };

        let dev_ctx_phys = dev_ctx.phys_addr();
        let dev_ctx_virt = dev_ctx.virt_addr();
        let in_ctx_phys = in_ctx_dma.phys_addr();
        let in_ctx = in_ctx_dma.virt_addr() as *mut u8;

        unsafe {
            let dcbaa = self.dcbaa.virt_addr() as *mut u64;
            ptr::write_volatile(dcbaa.add(slot_id as usize), dev_ctx_phys);

            ptr::write_volatile((in_ctx as *mut u32).add(1), 0x03);
            let slot_ctx = in_ctx.add(self.ctx_size) as *mut u32;
            ptr::write_volatile(slot_ctx.add(0), (1u32 << 27) | ((speed as u32) << 20));
            ptr::write_volatile(slot_ctx.add(1), (port as u32) << 16);

            let ep0_max_pkt: u32 = match speed {
                4 => 512,
                3 => 64,
                _ => 8,
            };
            let ep0_ctx = in_ctx.add(self.ctx_size * 2) as *mut u32;
            ptr::write_volatile(ep0_ctx.add(1), (3 << 1) | (4 << 3) | (ep0_max_pkt << 16));
            ptr::write_volatile(ep0_ctx.add(2), (ep0_ring.phys() as u32) | 1);
            ptr::write_volatile(ep0_ctx.add(3), (ep0_ring.phys() >> 32) as u32);
            ptr::write_volatile(ep0_ctx.add(4), 8);
        }

        let Some((cc_addr, _)) = self.run_command(
            in_ctx_phys,
            0,
            (TRB_ADDRESS_DEVICE << 10) | ((slot_id as u32) << 24),
        ) else {
            return;
        };
        if cc_addr != 1 {
            return;
        }

        self.dma_scratch.as_mut_slice()[..512].fill(0);
        let scratch_phys = self.dma_scratch.phys_addr();
        if !self.control_transfer(
            slot_id,
            &mut ep0_ring,
            [0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 18, 0x00],
            scratch_phys,
            18,
            true,
        ) {
            return;
        }
        let (vid, pid) = {
            let d = &self.dma_scratch.as_slice()[..18];
            (u16::from_le_bytes([d[8], d[9]]), u16::from_le_bytes([d[10], d[11]]))
        };

        self.dma_scratch.as_mut_slice()[..512].fill(0);
        if !self.control_transfer(
            slot_id,
            &mut ep0_ring,
            [0x80, 0x06, 0x00, 0x02, 0x00, 0x00, 9, 0x00],
            scratch_phys,
            9,
            true,
        ) {
            return;
        }
        let (total_len, cfg_val) = {
            let h = &self.dma_scratch.as_slice()[..9];
            (u16::from_le_bytes([h[2], h[3]]).min(512), h[5].max(1))
        };
        if total_len < 9 {
            return;
        }
        if !self.control_transfer(
            slot_id,
            &mut ep0_ring,
            [
                0x80,
                0x06,
                0x00,
                0x02,
                0x00,
                0x00,
                (total_len & 0xFF) as u8,
                (total_len >> 8) as u8,
            ],
            scratch_phys,
            total_len,
            true,
        ) {
            return;
        }
        let cfg_bytes = self.dma_scratch.as_slice()[..total_len as usize].to_vec();

        struct FoundHid {
            iface_num: u8,
            subclass: u8,
            protocol: u8,
            report_desc_len: u16,
            ep_addr: u8,
            max_pkt: u16,
            interval: u8,
        }
        struct FoundMsc {
            ep_in: u8,
            ep_out: u8,
            mps_in: u16,
            mps_out: u16,
        }
        let mut hids: Vec<FoundHid> = Vec::new();
        let mut cur_hid: Option<(u8, u8, u8, u16)> = None;
        let mut in_msc_iface = false;
        let mut msc_ep_in: Option<(u8, u16)> = None;
        let mut msc_ep_out: Option<(u8, u16)> = None;
        let mut found_uac = false;
        let mut found_uvc = false;

        let mut off = 0usize;
        while off + 2 <= cfg_bytes.len() {
            let dlen = cfg_bytes[off] as usize;
            let dtype = cfg_bytes[off + 1];
            if dlen < 2 || off + dlen > cfg_bytes.len() {
                break;
            }
            match dtype {
                4 if dlen >= 9 => {
                    let iclass = cfg_bytes[off + 5];
                    let isub = cfg_bytes[off + 6];
                    let iproto = cfg_bytes[off + 7];
                    cur_hid = None;
                    in_msc_iface = false;
                    if iclass == 0x03 {
                        cur_hid = Some((cfg_bytes[off + 2], isub, iproto, 0));
                    } else if iclass == 0x08 && (isub == 0x06 || isub == 0x05) && iproto == 0x50 {
                        in_msc_iface = true;
                    } else if iclass == 0x01 {
                        found_uac = true;
                    } else if iclass == 0x0E {
                        found_uvc = true;
                    }
                }
                0x21 if dlen >= 9 => {
                    if let Some((inum, isub, iproto, _)) = cur_hid {
                        let rlen = u16::from_le_bytes([cfg_bytes[off + 7], cfg_bytes[off + 8]]);
                        cur_hid = Some((inum, isub, iproto, rlen));
                    }
                }
                5 if dlen >= 7 => {
                    let ep_addr = cfg_bytes[off + 2];
                    let attr = cfg_bytes[off + 3];
                    let max_pkt =
                        u16::from_le_bytes([cfg_bytes[off + 4], cfg_bytes[off + 5]]) & 0x7FF;
                    let interval = cfg_bytes[off + 6];
                    if let Some((inum, isub, iproto, rlen)) = cur_hid {
                        if (ep_addr & 0x80) != 0 && (attr & 0x03) == 0x03 {
                            hids.push(FoundHid {
                                iface_num: inum,
                                subclass: isub,
                                protocol: iproto,
                                report_desc_len: rlen,
                                ep_addr,
                                max_pkt: max_pkt.clamp(4, 64),
                                interval,
                            });
                            cur_hid = None;
                        }
                    } else if in_msc_iface && (attr & 0x03) == 0x02 {
                        let mps = max_pkt.clamp(64, 1024);
                        if (ep_addr & 0x80) != 0 {
                            if msc_ep_in.is_none() {
                                msc_ep_in = Some((ep_addr, mps));
                            }
                        } else if msc_ep_out.is_none() {
                            msc_ep_out = Some((ep_addr, mps));
                        }
                    }
                }
                _ => {}
            }
            off += dlen;
        }
        let msc = match (msc_ep_in, msc_ep_out) {
            (Some((ei, mi)), Some((eo, mo))) => Some(FoundMsc {
                ep_in: ei,
                ep_out: eo,
                mps_in: mi,
                mps_out: mo,
            }),
            _ => None,
        };
        if hids.is_empty() && msc.is_none() && !found_uac && !found_uvc {
            return;
        }

        if !self.control_transfer(
            slot_id,
            &mut ep0_ring,
            [0x00, 0x09, cfg_val, 0x00, 0x00, 0x00, 0x00, 0x00],
            0,
            0,
            false,
        ) {
            return;
        }

        let mut any_bound = false;
        if found_uac {
            let _ = ctx.publish_usb_class_device(
                1,
                port,
                slot_id,
                vid,
                pid,
                speed,
                "USB Audio Interface (UAC)",
            );
            any_bound = true;
        }
        if found_uvc {
            let _ = ctx.publish_usb_class_device(
                2,
                port,
                slot_id,
                vid,
                pid,
                speed,
                "USB Video Camera (UVC)",
            );
            any_bound = true;
        }
        for h in hids {
            let is_known_tablet =
                (vid == 0x0627 && pid == 0x0001) || (vid == 0x80EE && pid == 0x0021);
            let (kind, ptr_layout) = if h.protocol == 1 {
                let _ = self.control_transfer(
                    slot_id,
                    &mut ep0_ring,
                    [0x21, 0x0B, 0x00, 0x00, h.iface_num, 0x00, 0x00, 0x00],
                    0,
                    0,
                    false,
                );
                (HID_KIND_KEYBOARD, PointerLayout::default_mouse())
            } else {
                if h.subclass == 1 {
                    let _ = self.control_transfer(
                        slot_id,
                        &mut ep0_ring,
                        [0x21, 0x0B, 0x01, 0x00, h.iface_num, 0x00, 0x00, 0x00],
                        0,
                        0,
                        false,
                    );
                }
                let mut layout = if is_known_tablet {
                    PointerLayout::default_tablet()
                } else {
                    PointerLayout::default_mouse()
                };
                if h.report_desc_len > 0 && h.report_desc_len <= 512 {
                    let rlen = h.report_desc_len;
                    self.dma_scratch.as_mut_slice()[..rlen as usize].fill(0);
                    if self.control_transfer(
                        slot_id,
                        &mut ep0_ring,
                        [
                            0x81,
                            0x06,
                            0x00,
                            0x22,
                            h.iface_num,
                            0x00,
                            (rlen & 0xFF) as u8,
                            (rlen >> 8) as u8,
                        ],
                        scratch_phys,
                        rlen,
                        true,
                    ) {
                        let rdesc = &self.dma_scratch.as_slice()[..rlen as usize];
                        if let Some(parsed) = parse_hid_pointer_descriptor(rdesc) {
                            layout = parsed;
                        }
                    }
                }
                let k = if layout.is_absolute {
                    HID_KIND_TABLET
                } else {
                    HID_KIND_MOUSE
                };
                (k, layout)
            };

            let _ = self.control_transfer(
                slot_id,
                &mut ep0_ring,
                [0x21, 0x0A, 0x00, 0x00, h.iface_num, 0x00, 0x00, 0x00],
                0,
                0,
                false,
            );

            let ep_num = h.ep_addr & 0x0F;
            let dci = ep_num * 2 + 1;
            if dci < 3 || dci > 31 {
                continue;
            }
            let Ok(ep_ring) = TransferRing::alloc(ctx) else {
                continue;
            };
            let Ok(buf) = ctx.alloc_dma(4096) else {
                continue;
            };

            unsafe {
                ptr::write_bytes(in_ctx, 0, 4096);
                ptr::write_volatile((in_ctx as *mut u32).add(1), (1u32 << 0) | (1u32 << dci));
                ptr::copy_nonoverlapping(
                    dev_ctx_virt as *const u8,
                    in_ctx.add(self.ctx_size),
                    self.ctx_size,
                );
                let sctx = in_ctx.add(self.ctx_size) as *mut u32;
                let old_dw0 = ptr::read_volatile(sctx.add(0));
                let old_entries = (old_dw0 >> 27) & 0x1F;
                let new_entries = old_entries.max(dci as u32);
                ptr::write_volatile(sctx.add(0), (old_dw0 & !(0x1F << 27)) | (new_entries << 27));

                let ep_ctx = in_ctx.add(self.ctx_size * ((dci as usize) + 1)) as *mut u32;
                let xhci_interval: u32 = if speed == 1 || speed == 2 {
                    6
                } else {
                    (h.interval as u32).clamp(1, 10)
                };
                let mps = h.max_pkt as u32;
                ptr::write_volatile(ep_ctx.add(0), xhci_interval << 16);
                ptr::write_volatile(ep_ctx.add(1), (3 << 1) | (7 << 3) | (mps << 16));
                ptr::write_volatile(ep_ctx.add(2), (ep_ring.phys() as u32) | 1);
                ptr::write_volatile(ep_ctx.add(3), (ep_ring.phys() >> 32) as u32);
                ptr::write_volatile(ep_ctx.add(4), mps | (mps << 16));
            }

            let Some((cc_cfg, _)) = self.run_command(
                in_ctx_phys,
                0,
                (TRB_CONFIGURE_EP << 10) | ((slot_id as u32) << 24),
            ) else {
                continue;
            };
            if cc_cfg != 1 {
                continue;
            }

            let mut active = ActiveHidEndpoint {
                kind,
                port,
                slot_id,
                dci,
                ep_ring,
                buf,
                report_len: h.max_pkt,
                ptr_layout,
            };
            Self::arm_hid_endpoint(&self.mmio, self.db_off, &mut active);
            let _ = ctx.publish_usb_hid_device(kind, port, slot_id, vid, pid, speed, dci, h.max_pkt);
            self.hid_eps.push(active);
            any_bound = true;
        }

        if let Some(m) = msc {
            let dci_out = (m.ep_out & 0x0F) * 2;
            let dci_in = (m.ep_in & 0x0F) * 2 + 1;
            if dci_out >= 2 && dci_out <= 30 && dci_in >= 3 && dci_in <= 31 {
                if let (Ok(out_ring), Ok(in_ring), Ok(cbw_buf), Ok(data_buf)) = (
                    TransferRing::alloc(ctx),
                    TransferRing::alloc(ctx),
                    ctx.alloc_dma(4096),
                    ctx.alloc_dma(4096),
                ) {
                    unsafe {
                        ptr::write_bytes(in_ctx, 0, 4096);
                        ptr::write_volatile(
                            (in_ctx as *mut u32).add(1),
                            (1u32 << 0) | (1u32 << dci_out) | (1u32 << dci_in),
                        );
                        ptr::copy_nonoverlapping(
                            dev_ctx_virt as *const u8,
                            in_ctx.add(self.ctx_size),
                            self.ctx_size,
                        );
                        let sctx = in_ctx.add(self.ctx_size) as *mut u32;
                        let old_dw0 = ptr::read_volatile(sctx.add(0));
                        let old_entries = (old_dw0 >> 27) & 0x1F;
                        let new_entries = old_entries.max((dci_out.max(dci_in)) as u32);
                        ptr::write_volatile(
                            sctx.add(0),
                            (old_dw0 & !(0x1F << 27)) | (new_entries << 27),
                        );

                        // Bulk OUT endpoint context (EP Type = 2)
                        let ep_out_ctx =
                            in_ctx.add(self.ctx_size * ((dci_out as usize) + 1)) as *mut u32;
                        ptr::write_volatile(
                            ep_out_ctx.add(1),
                            (3 << 1) | (2 << 3) | ((m.mps_out as u32) << 16),
                        );
                        ptr::write_volatile(ep_out_ctx.add(2), (out_ring.phys() as u32) | 1);
                        ptr::write_volatile(ep_out_ctx.add(3), (out_ring.phys() >> 32) as u32);
                        ptr::write_volatile(ep_out_ctx.add(4), 512);

                        // Bulk IN endpoint context (EP Type = 6)
                        let ep_in_ctx =
                            in_ctx.add(self.ctx_size * ((dci_in as usize) + 1)) as *mut u32;
                        ptr::write_volatile(
                            ep_in_ctx.add(1),
                            (3 << 1) | (6 << 3) | ((m.mps_in as u32) << 16),
                        );
                        ptr::write_volatile(ep_in_ctx.add(2), (in_ring.phys() as u32) | 1);
                        ptr::write_volatile(ep_in_ctx.add(3), (in_ring.phys() >> 32) as u32);
                        ptr::write_volatile(ep_in_ctx.add(4), 512);
                    }

                    if let Some((cc_msc, _)) = self.run_command(
                        in_ctx_phys,
                        0,
                        (TRB_CONFIGURE_EP << 10) | ((slot_id as u32) << 24),
                    ) {
                        if cc_msc == 1 {
                            let mut mdev = ActiveMscDevice {
                                port,
                                slot_id,
                                dci_out,
                                dci_in,
                                out_ring,
                                in_ring,
                                cbw_buf,
                                data_buf,
                                next_tag: 1,
                                total_sectors: 0,
                                block_size: 512,
                            };

                            // 1. SCSI INQUIRY (0x12) -> vendor + product string
                            let mut prod_name = String::from("USB Flash Drive");
                            let inq_cdb = [0x12, 0, 0, 0, 36, 0];
                            if self
                                .bot_scsi_cmd_dev(&mut mdev, &inq_cdb, true, 36, &[])
                                .is_ok()
                            {
                                let d = &mdev.data_buf.as_slice()[..36];
                                let vend = core::str::from_utf8(&d[8..16]).unwrap_or("").trim();
                                let prod = core::str::from_utf8(&d[16..32]).unwrap_or("").trim();
                                let combined = format!("{} {}", vend, prod);
                                let trimmed = combined.trim();
                                if !trimmed.is_empty() {
                                    prod_name = String::from(trimmed);
                                }
                            }

                            // 2. SCSI TEST UNIT READY (0x00) + REQUEST SENSE (0x03) retry loop
                            let tur_cdb = [0x00, 0, 0, 0, 0, 0];
                            let sense_cdb = [0x03, 0, 0, 0, 18, 0];
                            for _ in 0..4 {
                                if self
                                    .bot_scsi_cmd_dev(&mut mdev, &tur_cdb, false, 0, &[])
                                    .is_ok()
                                {
                                    break;
                                }
                                let _ = self.bot_scsi_cmd_dev(&mut mdev, &sense_cdb, true, 18, &[]);
                                ctx.sleep_ms(10);
                            }

                            // 3. SCSI READ CAPACITY(10) (0x25)
                            let cap_cdb = [0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                            if self
                                .bot_scsi_cmd_dev(&mut mdev, &cap_cdb, true, 8, &[])
                                .is_ok()
                            {
                                let d = &mdev.data_buf.as_slice()[..8];
                                let last_lba = u32::from_be_bytes([d[0], d[1], d[2], d[3]]);
                                let blk_sz = u32::from_be_bytes([d[4], d[5], d[6], d[7]]).max(512);
                                mdev.total_sectors = (last_lba as u64).saturating_add(1);
                                mdev.block_size = blk_sz;
                                let _ = ctx.publish_usb_msc_device(
                                    port,
                                    slot_id,
                                    vid,
                                    pid,
                                    speed,
                                    mdev.total_sectors,
                                    mdev.block_size,
                                    &prod_name,
                                );
                                self.msc_devs.push(mdev);
                                any_bound = true;
                            }
                        }
                    }
                }
            }
        }

        if any_bound {
            self.slot_resources.push(ActiveSlotResources {
                port,
                slot_id,
                _dev_ctx: dev_ctx,
                _in_ctx: in_ctx_dma,
                _ep0_ring: ep0_ring,
            });
        } else {
            self.disable_slot(slot_id);
        }
    }

    fn disable_slot(&mut self, slot_id: u8) {
        if slot_id == 0 || slot_id > self.max_slots {
            return;
        }
        let _ = self.run_command(0, 0, (TRB_DISABLE_SLOT << 10) | ((slot_id as u32) << 24));
        unsafe {
            let dcbaa = self.dcbaa.virt_addr() as *mut u64;
            ptr::write_volatile(dcbaa.add(slot_id as usize), 0);
        }
        fence(Ordering::SeqCst);
    }

    fn poll_hotplug(&mut self, ctx: &DriverContext) -> bool {
        let mut changed = false;
        let max_p = self.max_ports.min(32);
        for port in 1..=max_p {
            let idx = (port - 1) as usize;
            let port_off = 0x400 + idx * 0x10;
            let now_conn = (self.rd_op32(port_off) & 0x01) != 0;
            let was_conn = self.port_connected[idx];
            if now_conn && !was_conn {
                self.port_connected[idx] = true;
                self.enumerate_port(ctx, port);
                changed = true;
            } else if !now_conn && was_conn {
                self.port_connected[idx] = false;
                let mut slots_to_disable = Vec::new();
                for res in &self.slot_resources {
                    if res.port == port && !slots_to_disable.contains(&res.slot_id) {
                        slots_to_disable.push(res.slot_id);
                    }
                }
                self.hid_eps.retain(|e| e.port != port);
                self.msc_devs.retain(|m| m.port != port);
                for sid in slots_to_disable {
                    self.disable_slot(sid);
                }
                self.slot_resources.retain(|s| s.port != port);
                let _ = ctx.detach_usb_port(port);
                changed = true;
            }
        }
        changed
    }

    fn poll_events(&mut self, ctx: &DriverContext) -> u32 {
        let mut handled = 0u32;
        for _ in 0..32 {
            let ev = if !self.deferred_events.is_empty() {
                self.deferred_events.remove(0)
            } else if let Some(e) = self.pop_event() {
                e
            } else {
                break;
            };
            let ev_type = (ev.control >> 10) & 0x3F;
            if ev_type != TRB_TRANSFER_EVENT {
                continue;
            }
            let slot_id = ((ev.control >> 24) & 0xFF) as u8;
            let dci = ((ev.control >> 16) & 0x1F) as u8;
            let cc = ((ev.status >> 24) & 0xFF) as u8;

            if let Some(ep) = self
                .hid_eps
                .iter_mut()
                .find(|e| e.slot_id == slot_id && e.dci == dci)
            {
                if cc == 1 || cc == 13 {
                    let residual = (ev.status & 0x00FF_FFFF) as usize;
                    let actual_len = (ep.report_len as usize)
                        .saturating_sub(residual)
                        .max(1)
                        .min(ep.report_len as usize);
                    let data = &ep.buf.as_slice()[..actual_len];
                    handled += 1;
                    match ep.kind {
                        HID_KIND_KEYBOARD => {
                            if data.len() >= 8 {
                                let mut rep = [0u8; 8];
                                rep.copy_from_slice(&data[..8]);
                                let _ = ctx.inject_usb_keyboard(slot_id, dci, &rep);
                            }
                        }
                        _ => {
                            dispatch_pointer_report(ctx, slot_id, dci, data, &ep.ptr_layout);
                        }
                    }
                }
                Self::arm_hid_endpoint(&self.mmio, self.db_off, ep);
            }
        }
        handled
    }

    fn stop(&self) {
        let cmd = self.rd_op32(0x00);
        self.wr_op32(0x00, cmd & !1);
    }
}

fn extract_bits_u32(data: &[u8], bit_off: u16, bits: u8) -> u32 {
    if bits == 0 || bits > 32 {
        return 0;
    }
    let mut val = 0u32;
    for i in 0..(bits as u16) {
        let pos = bit_off + i;
        let byte_idx = (pos / 8) as usize;
        if byte_idx >= data.len() {
            break;
        }
        let bit = (data[byte_idx] >> (pos % 8)) & 1;
        val |= (bit as u32) << i;
    }
    val
}

fn extract_bits_i32(data: &[u8], bit_off: u16, bits: u8) -> i32 {
    let u = extract_bits_u32(data, bit_off, bits);
    if bits == 0 || bits >= 32 {
        u as i32
    } else {
        let sign = 1u32 << (bits - 1);
        if (u & sign) != 0 {
            (u | !((1u32 << bits) - 1)) as i32
        } else {
            u as i32
        }
    }
}

fn dispatch_pointer_report(
    ctx: &DriverContext,
    slot_id: u8,
    dci: u8,
    data: &[u8],
    l: &PointerLayout,
) {
    let payload = if l.has_report_id {
        if data.is_empty() || data[0] != l.report_id {
            return;
        }
        &data[1..]
    } else {
        data
    };
    let btns = extract_bits_u32(payload, l.btn_bit_off, l.btn_bits.min(8)) as u8;
    let payload_bits = payload.len().saturating_mul(8);
    let wheel = match l.wheel_bit_off {
        Some(w_off) if (w_off as usize) + (l.wheel_bits as usize) <= payload_bits => {
            (-extract_bits_i32(payload, w_off, l.wheel_bits)).clamp(-3, 3) as i8
        }
        _ => 0,
    };
    if l.is_absolute {
        let ax = extract_bits_u32(payload, l.x_bit_off, l.x_bits);
        let ay = extract_bits_u32(payload, l.y_bit_off, l.y_bits);
        let _ = ctx.inject_usb_pointer_abs(slot_id, dci, ax, ay, l.x_max, l.y_max, btns, wheel);
    } else {
        let dx = extract_bits_i32(payload, l.x_bit_off, l.x_bits);
        let dy = extract_bits_i32(payload, l.y_bit_off, l.y_bits);
        let _ = ctx.inject_usb_pointer_rel(slot_id, dci, dx, dy, btns, wheel);
    }
}

fn parse_hid_pointer_descriptor(desc: &[u8]) -> Option<PointerLayout> {
    struct ReportCandidate {
        report_id: Option<u8>,
        bit_off: u16,
        btn_bit_off: Option<u16>,
        btn_bits: u8,
        x_info: Option<(u16, u8, u32, bool)>,
        y_info: Option<(u16, u8, u32, bool)>,
        wheel_info: Option<(u16, u8)>,
    }

    let mut usage_page: u32 = 0;
    let mut usages: Vec<u32> = Vec::new();
    let mut usage_min: Option<u32> = None;
    let mut usage_max: Option<u32> = None;
    let mut report_size: u16 = 0;
    let mut report_count: u16 = 0;
    let mut logical_max: u32 = 0;
    let mut cur_report_id: Option<u8> = None;
    let mut global_stack: Vec<(u32, u16, u16, u32, Option<u8>)> = Vec::new();
    let mut candidates: Vec<ReportCandidate> = Vec::new();

    let mut i = 0usize;
    while i < desc.len() {
        let prefix = desc[i];
        if prefix == 0xFE {
            if i + 2 >= desc.len() {
                break;
            }
            i += 3 + (desc[i + 1] as usize);
            continue;
        }
        let len: usize = match prefix & 0x03 {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 4,
        };
        if i + 1 + len > desc.len() {
            break;
        }
        let mut val: u32 = 0;
        for b in 0..len {
            val |= (desc[i + 1 + b] as u32) << (b * 8);
        }
        let item_type = (prefix >> 2) & 0x03;
        let tag = (prefix >> 4) & 0x0F;

        match (item_type, tag) {
            (1, 0) => usage_page = val,
            (1, 2) => logical_max = val,
            (1, 7) => report_size = val as u16,
            (1, 8) => cur_report_id = Some(val as u8),
            (1, 9) => report_count = val as u16,
            (1, 10) => global_stack.push((usage_page, report_size, report_count, logical_max, cur_report_id)),
            (1, 11) => {
                if let Some((up, rs, rc, lm, rid)) = global_stack.pop() {
                    usage_page = up;
                    report_size = rs;
                    report_count = rc;
                    logical_max = lm;
                    cur_report_id = rid;
                }
            }
            (2, 0) => usages.push(val),
            (2, 1) => usage_min = Some(val),
            (2, 2) => usage_max = Some(val),
            (0, 8) => {
                let pos = match candidates.iter().position(|c| c.report_id == cur_report_id) {
                    Some(p) => p,
                    None => {
                        candidates.push(ReportCandidate {
                            report_id: cur_report_id,
                            bit_off: 0,
                            btn_bit_off: None,
                            btn_bits: 3,
                            x_info: None,
                            y_info: None,
                            wheel_info: None,
                        });
                        candidates.len() - 1
                    }
                };
                let cand = &mut candidates[pos];
                let is_const = (val & 0x01) != 0;
                let is_rel = (val & 0x04) != 0;
                if !is_const {
                    if usage_page == 0x09 && cand.btn_bit_off.is_none() {
                        cand.btn_bit_off = Some(cand.bit_off);
                        cand.btn_bits = (report_size * report_count).min(8) as u8;
                    } else if usage_page == 0x01 {
                        for idx in 0..(report_count as usize) {
                            let u = if !usages.is_empty() {
                                usages.get(idx).copied().or_else(|| usages.last().copied()).unwrap_or(0)
                            } else if let (Some(lo), Some(hi)) = (usage_min, usage_max) {
                                if hi >= lo { lo.saturating_add(idx as u32).min(hi) } else { 0 }
                            } else {
                                0
                            };
                            let foff = cand.bit_off + (idx as u16) * report_size;
                            match u {
                                0x30 if cand.x_info.is_none() => {
                                    cand.x_info = Some((foff, report_size as u8, logical_max.max(1), !is_rel));
                                }
                                0x31 if cand.y_info.is_none() => {
                                    cand.y_info = Some((foff, report_size as u8, logical_max.max(1), !is_rel));
                                }
                                0x38 if cand.wheel_info.is_none() => {
                                    cand.wheel_info = Some((foff, report_size as u8));
                                }
                                _ => {}
                            }
                        }
                    }
                }
                cand.bit_off = cand.bit_off.saturating_add(report_size.saturating_mul(report_count));
                usages.clear();
                usage_min = None;
                usage_max = None;
            }
            (0, _) => {
                usages.clear();
                usage_min = None;
                usage_max = None;
            }
            _ => {}
        }
        i += 1 + len;
    }

    let best = candidates
        .iter()
        .find(|c| c.x_info.is_some() && c.y_info.is_some() && c.wheel_info.is_some())
        .or_else(|| candidates.iter().find(|c| c.x_info.is_some() && c.y_info.is_some()))?;

    let (xo, xb, xmax, xabs) = best.x_info?;
    let (yo, yb, ymax, _) = best.y_info?;
    Some(PointerLayout {
        has_report_id: best.report_id.is_some(),
        report_id: best.report_id.unwrap_or(0),
        is_absolute: xabs,
        btn_bit_off: best.btn_bit_off.unwrap_or(0),
        btn_bits: best.btn_bits,
        x_bit_off: xo,
        x_bits: xb,
        x_max: xmax,
        y_bit_off: yo,
        y_bits: yb,
        y_max: ymax,
        wheel_bit_off: best.wheel_info.map(|w| w.0),
        wheel_bits: best.wheel_info.map(|w| w.1).unwrap_or(8),
    })
}

struct UsbXhciDriver {
    all_ctrls: Vec<DrvPciDevice>,
    hw: Option<XhciHw>,
    total_events: u64,
    poll_ticks: u64,
    msc_io_buf: Vec<u8>,
}

impl UsbXhciDriver {
    fn new() -> Self {
        Self {
            all_ctrls: Vec::new(),
            hw: None,
            total_events: 0,
            poll_ticks: 0,
            msc_io_buf: vec![0u8; 4096],
        }
    }

    fn vendor_name(vid: u16) -> &'static str {
        match vid {
            0x8086 => "Intel",
            0x1B36 => "QEMU PCIe",
            0x1022 => "AMD",
            0x1912 => "Renesas",
            0x1B21 => "ASMedia",
            0x80EE => "VirtualBox",
            _ => "PCI Vendor",
        }
    }
}

impl ArtanDriver for UsbXhciDriver {
    fn on_probe(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        self.all_ctrls = ctx.pci_devices();
        if self.all_ctrls.is_empty() {
            return Err("No PCI USB host controller found");
        }
        Ok(())
    }

    fn on_start(&mut self, ctx: &mut DriverContext) -> Result<(), &'static str> {
        let primary = self
            .all_ctrls
            .iter()
            .find(|d| d.prog_if == 0x30 && d.bar0_phys != 0)
            .or_else(|| self.all_ctrls.first())
            .copied()
            .ok_or("Missing USB controller")?;
        let primary_bdf = DriverContext::fmt_bdf(&primary);

        let mut bound_xhci = false;
        let mut primary_title = format!(
            "{} USB Controller [{:04x}:{:04x}]",
            Self::vendor_name(primary.vendor_id),
            primary.vendor_id,
            primary.device_id
        );

        for dev in self.all_ctrls.clone() {
            let vendor = Self::vendor_name(dev.vendor_id);
            if dev.prog_if == 0x30 && dev.bar0_phys != 0 && !bound_xhci {
                let _ = ctx.pci_enable_bus_master(&dev);
                if let Ok(mmio) = ctx.map_bar(&dev, 0, 65536) {
                    let cap_dw0 = mmio.read_u32(0x00).unwrap_or(0);
                    let caplen = (cap_dw0 & 0xFF) as usize;
                    let hciver = ((cap_dw0 >> 16) & 0xFFFF) as u16;
                    let vmaj = (hciver >> 8) as u8;
                    let vmin = (hciver & 0xFF) as u8;
                    let hcsparams1 = mmio.read_u32(0x04).unwrap_or(0);
                    let hcsparams2 = mmio.read_u32(0x08).unwrap_or(0);
                    let hccparams1 = mmio.read_u32(0x10).unwrap_or(0);
                    let db_off = (mmio.read_u32(0x14).unwrap_or(0) & !0x3) as usize;
                    let rt_off = (mmio.read_u32(0x18).unwrap_or(0) & !0x1F) as usize;

                    let max_slots = ((hcsparams1 & 0xFF) as u8).min(32);
                    let max_ports = ((hcsparams1 >> 24) & 0xFF) as u8;
                    let ctx_size = if (hccparams1 & (1 << 2)) != 0 { 64 } else { 32 };

                    if caplen >= 0x20 && caplen <= 0x200 {
                        let op_off = caplen;
                        // BIOS USBLEGSUP handoff
                        let mut xecp = ((hccparams1 >> 16) as usize) * 4;
                        if xecp != 0 && xecp < 0xF000 {
                            for _ in 0..32 {
                                let reg = mmio.read_u32(xecp).unwrap_or(0);
                                if (reg & 0xFF) == 1 {
                                    if (reg & (1 << 16)) != 0 {
                                        let _ = mmio.write_u32(xecp, reg | (1 << 24));
                                        for _ in 0..200_000 {
                                            if (mmio.read_u32(xecp).unwrap_or(0) & (1 << 16)) == 0 {
                                                break;
                                            }
                                            core::hint::spin_loop();
                                        }
                                    }
                                    break;
                                }
                                let next = ((reg >> 8) & 0xFF) as usize * 4;
                                if next == 0 || xecp + next >= 0xF000 {
                                    break;
                                }
                                xecp += next;
                            }
                        }

                        // Halt & HCRST
                        let c0 = mmio.read_u32(op_off).unwrap_or(0);
                        let _ = mmio.write_u32(op_off, c0 & !1);
                        for _ in 0..400_000 {
                            if (mmio.read_u32(op_off + 0x04).unwrap_or(0) & 1) != 0 {
                                break;
                            }
                            core::hint::spin_loop();
                        }
                        let _ = mmio.write_u32(op_off, 1 << 1);
                        for _ in 0..800_000 {
                            let c = mmio.read_u32(op_off).unwrap_or(0);
                            let s = mmio.read_u32(op_off + 0x04).unwrap_or(0);
                            if (c & (1 << 1)) == 0 && (s & (1 << 11)) == 0 {
                                break;
                            }
                            core::hint::spin_loop();
                        }

                        if (mmio.read_u32(op_off + 0x04).unwrap_or(1 << 11) & (1 << 11)) == 0 {
                            if let (Ok(dcbaa), Ok(cmd_ring), Ok(evt_ring), Ok(erst), Ok(dma_scratch)) = (
                                ctx.alloc_dma(4096),
                                TransferRing::alloc(ctx),
                                ctx.alloc_dma(4096),
                                ctx.alloc_dma(4096),
                                ctx.alloc_dma(4096),
                            ) {
                                let max_sp = ((((hcsparams2 >> 21) & 0x1F) << 5)
                                    | ((hcsparams2 >> 27) & 0x1F)) as usize;
                                let mut scratch_arr = None;
                                let mut scratch_bufs = Vec::new();
                                if max_sp > 0 {
                                    if let Ok(arr) = ctx.alloc_dma(4096) {
                                        let arr_ptr = arr.virt_addr() as *mut u64;
                                        for i in 0..max_sp.min(32) {
                                            if let Ok(sb) = ctx.alloc_dma(4096) {
                                                unsafe { ptr::write_volatile(arr_ptr.add(i), sb.phys_addr()) };
                                                scratch_bufs.push(sb);
                                            }
                                        }
                                        unsafe { ptr::write_volatile(dcbaa.virt_addr() as *mut u64, arr.phys_addr()) };
                                        scratch_arr = Some(arr);
                                    }
                                }

                                let dcbaa_pa = dcbaa.phys_addr();
                                let cmd_pa = cmd_ring.phys();
                                let evt_pa = evt_ring.phys_addr();
                                let erst_pa = erst.phys_addr();
                                unsafe {
                                    ptr::write_volatile(
                                        erst.virt_addr() as *mut ErstEntry,
                                        ErstEntry {
                                            base: evt_pa,
                                            size: RING_TRBS as u32,
                                            rsvd: 0,
                                        },
                                    );
                                }

                                let mut hw = XhciHw {
                                    mmio,
                                    op_off,
                                    rt_off,
                                    db_off,
                                    ctx_size,
                                    max_slots,
                                    max_ports,
                                    dcbaa,
                                    _scratch_arr: scratch_arr,
                                    _scratch_bufs: scratch_bufs,
                                    cmd_ring,
                                    evt_ring,
                                    _erst: erst,
                                    evt_dequeue: 0,
                                    evt_cycle: true,
                                    deferred_events: Vec::new(),
                                    dma_scratch,
                                    slot_resources: Vec::new(),
                                    hid_eps: Vec::new(),
                                    msc_devs: Vec::new(),
                                    port_connected: [false; 32],
                                };

                                hw.wr_op32(0x38, max_slots as u32);
                                hw.wr_op64(0x30, dcbaa_pa);
                                hw.wr_op64(0x18, cmd_pa | 1);
                                hw.wr_rt32(0x28, 1);
                                hw.wr_rt64(0x38, evt_pa);
                                hw.wr_rt64(0x30, erst_pa);
                                hw.wr_rt32(0x20, 0x02);
                                hw.wr_op32(0x00, 0x01);
                                for _ in 0..400_000 {
                                    if (hw.rd_op32(0x04) & 1) == 0 {
                                        break;
                                    }
                                    core::hint::spin_loop();
                                }
                                ctx.sleep_ms(20);

                                let mut connected = 0u8;
                                for port in 1..=hw.max_ports.min(32) {
                                    let port_off = 0x400 + ((port as usize) - 1) * 0x10;
                                    if (hw.rd_op32(port_off) & 0x01) != 0 {
                                        hw.port_connected[(port - 1) as usize] = true;
                                        connected = connected.saturating_add(1);
                                        hw.enumerate_port(ctx, port);
                                    }
                                }

                                let _ = ctx.publish_usb_controller(
                                    &dev,
                                    0x30,
                                    vendor,
                                    vmaj,
                                    vmin,
                                    max_slots,
                                    max_ports,
                                    connected,
                                );
                                primary_title = format!(
                                    "{} xHCI v{}.{:02x} ({} HID, {} MSC)",
                                    vendor,
                                    vmaj,
                                    vmin,
                                    hw.hid_eps.len(),
                                    hw.msc_devs.len()
                                );
                                self.hw = Some(hw);
                                bound_xhci = true;
                                continue;
                            }
                        }
                    }
                }
            }
            let _ = ctx.publish_usb_controller(&dev, dev.prog_if, vendor, 0, 0, 0, 0, 0);
        }

        ctx.register_device(&primary_title, drv_class::USB, &primary_bdf)?;
        let hid_cnt = self.hw.as_ref().map(|h| h.hid_eps.len()).unwrap_or(0);
        let msc_cnt = self.hw.as_ref().map(|h| h.msc_devs.len()).unwrap_or(0);
        let st = format!("xHCI Ready | {} HID, {} MSC | events=0", hid_cnt, msc_cnt);
        let _ = ctx.set_status(&st, 0);
        let _ = ctx.publish_event(&format!("{} online on {} ({})", primary_title, primary_bdf, st));
        Ok(())
    }

    fn on_poll(&mut self, ctx: &mut DriverContext) -> PollAction {
        if let Some(hw) = self.hw.as_mut() {
            // 1. Service pending USB Mass Storage SCSI block I/O jobs with zero sleep latency!
            let mut msc_ops = 0u32;
            for _ in 0..8 {
                let Some(req) = ctx.poll_usb_msc_io(&mut self.msc_io_buf) else {
                    break;
                };
                match hw.execute_msc_job(
                    req.slot_id,
                    req.op,
                    req.lba,
                    req.count,
                    &self.msc_io_buf[..req.data_len],
                ) {
                    Ok(read_bytes) => {
                        let _ = ctx.complete_usb_msc_io(req.job_id, true, &read_bytes);
                    }
                    Err(()) => {
                        let _ = ctx.complete_usb_msc_io(req.job_id, false, &[]);
                    }
                }
                msc_ops += 1;
            }

            // 2. Service USB HID Interrupt IN events
            let hid_ops = hw.poll_events(ctx);

            // 3. Periodic root-hub hot-plug check (every ~50 polls ≈ 500ms)
            self.poll_ticks = self.poll_ticks.wrapping_add(1);
            let mut hotplug_changed = false;
            if self.poll_ticks % 50 == 0 {
                hotplug_changed = hw.poll_hotplug(ctx);
            }

            let total_now = msc_ops + hid_ops;
            if total_now > 0 || hotplug_changed {
                let prev = self.total_events;
                self.total_events = self.total_events.saturating_add(total_now as u64);
                if hotplug_changed || prev == 0 || (self.total_events / 64) != (prev / 64) {
                    let st = format!(
                        "xHCI Active | {} HID, {} MSC | ops={}",
                        hw.hid_eps.len(),
                        hw.msc_devs.len(),
                        self.total_events
                    );
                    let _ = ctx.set_status(&st, self.total_events as u32);
                }
                return PollAction::SleepMs(0);
            }
        }
        PollAction::SleepMs(10)
    }

    fn on_stop(&mut self, _ctx: &mut DriverContext) {
        if let Some(hw) = self.hw.as_ref() {
            hw.stop();
        }
    }
}

libartan_drv::driver_main!(UsbXhciDriver::new);
