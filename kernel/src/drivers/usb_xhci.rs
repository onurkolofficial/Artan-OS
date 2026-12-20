//! # USB 3.x xHCI Host Controller & USB HID Driver (`kernel/src/drivers/usb_xhci.rs`)
//!
//! Full Phase 16B bare-metal xHCI 1.x Host Controller + USB HID stack:
//! - PCI `0C:03:30` discovery, BIOS-to-OS `USBLEGSUP` handoff, HCRST controller reset,
//!   Scratchpad Buffer allocation, DCBAA, 256-entry Command Ring, Event Ring & ERST.
//! - Root Hub port reset (`PORTSC.PR`), `Enable Slot`, `Address Device`, Control
//!   Transfers (`GET_DESCRIPTOR`, `SET_CONFIGURATION`, `SET_PROTOCOL`, `SET_IDLE`),
//!   and `Configure Endpoint` for Interrupt IN HID pipes.
//! - Live HID Report Descriptor parser automatically supporting:
//!   - **Seamless USB Tablet (Absolute Pointer `0..32767`)** — QEMU `usb-tablet` (`0627:0001`),
//!     VirtualBox USB Tablet (`80EE:0021`), and generic absolute touch/tablet HID devices.
//!   - **USB HID Mouse (Relative + Scroll Wheel)**.
//!   - **USB HID Boot Keyboard** routed through Artan OS's active TR-Q / TR-F / US layout.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ptr;
use core::sync::atomic::{fence, AtomicBool, AtomicU64, Ordering};

use artan_shared::HHDM_OFFSET;

use crate::drivers::pci::{self, PCI_CLASS_SERIAL_BUS};
use crate::drivers::{keyboard, mouse};
use crate::memory::{pmm, vmm};
use crate::serial_println;
use crate::sync::IrqSpinLock;

const RING_TRBS: usize = 256;

// xHCI TRB Types
const TRB_NORMAL: u32 = 1;
const TRB_SETUP_STAGE: u32 = 2;
const TRB_DATA_STAGE: u32 = 3;
const TRB_STATUS_STAGE: u32 = 4;
const TRB_LINK: u32 = 6;
const TRB_ENABLE_SLOT: u32 = 9;
const TRB_ADDRESS_DEVICE: u32 = 11;
const TRB_CONFIGURE_EP: u32 = 12;
const TRB_TRANSFER_EVENT: u32 = 32;
const TRB_CMD_COMPLETION: u32 = 33;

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

/// Public summary of a discovered PCI USB Host Controller.
#[derive(Debug, Clone)]
pub struct UsbControllerInfo {
    pub kind: &'static str,
    pub vendor: &'static str,
    pub pci_addr: String,
    pub hci_version: (u8, u8),
    pub max_slots: u8,
    pub max_ports: u8,
    pub connected_ports: u8,
    pub bar0_phys: u64,
}

/// Classification of an enumerated USB HID device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbHidKind {
    Keyboard,
    Mouse,
    Tablet,
}

impl UsbHidKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Keyboard => "USB HID Keyboard",
            Self::Mouse => "USB HID Mouse",
            Self::Tablet => "USB HID Tablet (Seamless Absolute)",
        }
    }
}

/// Public summary of an active enumerated USB HID input device.
#[derive(Debug, Clone)]
pub struct UsbHidDeviceInfo {
    pub kind: UsbHidKind,
    pub port: u8,
    pub slot_id: u8,
    pub vendor_id: u16,
    pub product_id: u16,
    pub speed_str: &'static str,
    pub endpoint_dci: u8,
    pub max_packet: u16,
    pub packets: u64,
}

/// Parsed field layout for an absolute/relative HID pointer report.
#[derive(Debug, Clone, Copy)]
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
    phys: u64,
    virt: u64,
    enqueue: usize,
    cycle: bool,
}

impl TransferRing {
    fn alloc() -> Option<Self> {
        let phys = alloc_zeroed_frame()?;
        Some(Self {
            phys,
            virt: HHDM_OFFSET + phys,
            enqueue: 0,
            cycle: true,
        })
    }

    unsafe fn push(&mut self, param: u64, status: u32, control_no_cycle: u32) -> u64 {
        let trbs = self.virt as *mut Trb;
        let idx = self.enqueue;
        let trb_phys = self.phys + (idx * 16) as u64;
        let cyc = if self.cycle { 1u32 } else { 0u32 };

        ptr::write_volatile(&mut (*trbs.add(idx)).param, param);
        ptr::write_volatile(&mut (*trbs.add(idx)).status, status);
        fence(Ordering::Release);
        ptr::write_volatile(&mut (*trbs.add(idx)).control, (control_no_cycle & !1) | cyc);

        self.enqueue += 1;
        if self.enqueue >= RING_TRBS - 1 {
            // Populate Link TRB at slot 255 pointing back to ring start with Toggle Cycle (`bit 1`)
            let link_idx = RING_TRBS - 1;
            let link_cyc = if self.cycle { 1u32 } else { 0u32 };
            ptr::write_volatile(&mut (*trbs.add(link_idx)).param, self.phys);
            ptr::write_volatile(&mut (*trbs.add(link_idx)).status, 0);
            fence(Ordering::Release);
            ptr::write_volatile(
                &mut (*trbs.add(link_idx)).control,
                (TRB_LINK << 10) | (1 << 1) | link_cyc,
            );
            self.enqueue = 0;
            self.cycle = !self.cycle;
        }
        trb_phys
    }
}

struct ActiveHidEndpoint {
    info: UsbHidDeviceInfo,
    ep_ring: TransferRing,
    buf_phys: u64,
    buf_virt: u64,
    report_len: u16,
    ptr_layout: PointerLayout,
    prev_kbd_mods: u8,
    prev_kbd_keys: [u8; 6],
}

struct XhciDriver {
    op_base: usize,
    rt_base: usize,
    db_base: usize,
    ctx_size: usize,
    max_slots: u8,
    max_ports: u8,
    dcbaa_virt: u64,
    cmd_ring: TransferRing,
    evt_phys: u64,
    evt_virt: u64,
    evt_dequeue: usize,
    evt_cycle: bool,
    dma_scratch_phys: u64,
    dma_scratch_virt: u64,
    hid_eps: Vec<ActiveHidEndpoint>,
}

static CONTROLLERS: IrqSpinLock<Vec<UsbControllerInfo>> = IrqSpinLock::new(Vec::new());
static XHCI_ACTIVE: IrqSpinLock<Option<XhciDriver>> = IrqSpinLock::new(None);
static HAS_ACTIVE_XHCI: AtomicBool = AtomicBool::new(false);
static USB_HID_EVENTS: AtomicU64 = AtomicU64::new(0);

fn alloc_zeroed_frame() -> Option<u64> {
    let phys = pmm::alloc_frame()?;
    unsafe {
        ptr::write_bytes((HHDM_OFFSET + phys) as *mut u8, 0, 4096);
    }
    Some(phys)
}

#[inline]
fn speed_name(speed: u8) -> &'static str {
    match speed {
        1 => "Full (12 Mbps)",
        2 => "Low (1.5 Mbps)",
        3 => "High (480 Mbps)",
        4 => "Super (5 Gbps)",
        _ => "USB",
    }
}

impl XhciDriver {
    #[inline]
    unsafe fn rd_op32(&self, off: usize) -> u32 {
        ptr::read_volatile((self.op_base + off) as *const u32)
    }

    #[inline]
    unsafe fn wr_op32(&self, off: usize, v: u32) {
        ptr::write_volatile((self.op_base + off) as *mut u32, v);
    }

    #[inline]
    unsafe fn wr_op64(&self, off: usize, v: u64) {
        ptr::write_volatile((self.op_base + off) as *mut u32, v as u32);
        ptr::write_volatile((self.op_base + off + 4) as *mut u32, (v >> 32) as u32);
    }

    #[inline]
    unsafe fn wr_rt32(&self, off: usize, v: u32) {
        ptr::write_volatile((self.rt_base + off) as *mut u32, v);
    }

    #[inline]
    unsafe fn wr_rt64(&self, off: usize, v: u64) {
        ptr::write_volatile((self.rt_base + off) as *mut u32, v as u32);
        ptr::write_volatile((self.rt_base + off + 4) as *mut u32, (v >> 32) as u32);
    }

    #[inline]
    unsafe fn ring_doorbell(&self, slot: u8, target: u32) {
        fence(Ordering::SeqCst);
        ptr::write_volatile((self.db_base + (slot as usize) * 4) as *mut u32, target);
    }

    unsafe fn pop_event(&mut self) -> Option<Trb> {
        let trbs = self.evt_virt as *const Trb;
        let cur = ptr::read_volatile(trbs.add(self.evt_dequeue));
        fence(Ordering::Acquire);
        let cyc = if self.evt_cycle { 1u32 } else { 0u32 };
        if (cur.control & 1) != cyc {
            return None;
        }
        self.evt_dequeue += 1;
        if self.evt_dequeue >= RING_TRBS {
            self.evt_dequeue = 0;
            self.evt_cycle = !self.evt_cycle;
        }
        let next_erdp = self.evt_phys + (self.evt_dequeue * 16) as u64;
        // Clear EHB (bit 3) by writing 1 while updating ERDP
        self.wr_rt64(0x38, next_erdp | (1 << 3));
        Some(cur)
    }

    /// Sends a command TRB on the Command Ring and synchronously awaits its Command Completion Event.
    unsafe fn run_command(&mut self, param: u64, status: u32, control: u32) -> Option<(u8, u8)> {
        let _trb_phys = self.cmd_ring.push(param, status, control);
        self.ring_doorbell(0, 0);

        for _ in 0..800_000 {
            if let Some(ev) = self.pop_event() {
                let ev_type = (ev.control >> 10) & 0x3F;
                if ev_type == TRB_CMD_COMPLETION {
                    let cc = ((ev.status >> 24) & 0xFF) as u8;
                    let slot = ((ev.control >> 24) & 0xFF) as u8;
                    return Some((cc, slot));
                }
            }
            core::hint::spin_loop();
        }
        None
    }

    /// Executes a synchronous USB Control Transfer on Endpoint 0 (`DCI = 1`) for `slot_id`.
    unsafe fn control_transfer(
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

        // 1. Setup Stage TRB (`IDT = bit 6`, `TRT = bits 16..17`, `Length = 8`)
        let _ = ep0_ring.push(
            setup_u64,
            8,
            (TRB_SETUP_STAGE << 10) | (1 << 6) | (trt << 16),
        );

        // 2. Optional Data Stage TRB (`DIR = bit 16` for IN)
        if data_len > 0 {
            let dir_bit = if dir_in { 1u32 << 16 } else { 0 };
            let _ = ep0_ring.push(
                data_phys,
                data_len as u32,
                (TRB_DATA_STAGE << 10) | dir_bit,
            );
        }

        // 3. Status Stage TRB (`IOC = bit 5`, direction opposite of Data Stage, or IN if no Data Stage)
        let status_dir = if data_len > 0 && dir_in { 0 } else { 1u32 << 16 };
        let _ = ep0_ring.push(0, 0, (TRB_STATUS_STAGE << 10) | (1 << 5) | status_dir);

        self.ring_doorbell(slot_id, 1);

        for _ in 0..800_000 {
            if let Some(ev) = self.pop_event() {
                let ev_type = (ev.control >> 10) & 0x3F;
                if ev_type == TRB_TRANSFER_EVENT {
                    let ev_slot = ((ev.control >> 24) & 0xFF) as u8;
                    let cc = ((ev.status >> 24) & 0xFF) as u8;
                    if ev_slot == slot_id {
                        // Completion code 1 = Success, 13 = Short Packet (normal for descriptors!)
                        return cc == 1 || cc == 13;
                    }
                }
            }
            core::hint::spin_loop();
        }
        false
    }

    unsafe fn arm_hid_endpoint(db_base: usize, ep: &mut ActiveHidEndpoint) {
        let len = (ep.report_len as u32).clamp(1, 64);
        // Zero DMA buffer prior to re-arming so short packets never inherit stale wheel/button bytes.
        ptr::write_bytes(ep.buf_virt as *mut u8, 0, len as usize);
        // Normal TRB with `ISP = bit 2` and `IOC = bit 5`
        let _ = ep
            .ep_ring
            .push(ep.buf_phys, len, (TRB_NORMAL << 10) | (1 << 2) | (1 << 5));
        fence(Ordering::SeqCst);
        ptr::write_volatile(
            (db_base + (ep.info.slot_id as usize) * 4) as *mut u32,
            ep.info.endpoint_dci as u32,
        );
    }

    /// Attempts to initialize an xHCI controller at `bar0_phys` and enumerate attached USB HID devices.
    unsafe fn init_controller(bar0_phys: u64) -> Option<(Self, u8)> {
        if vmm::ensure_mmio_mapped(bar0_phys, 65536).is_err() {
            return None;
        }
        let cap_base = (HHDM_OFFSET + bar0_phys) as usize;
        let cap_dw0 = ptr::read_volatile(cap_base as *const u32);
        let caplen = (cap_dw0 & 0xFF) as usize;
        if caplen < 0x20 || caplen > 0x200 {
            return None;
        }
        let hcsparams1 = ptr::read_volatile((cap_base + 0x04) as *const u32);
        let hcsparams2 = ptr::read_volatile((cap_base + 0x08) as *const u32);
        let hccparams1 = ptr::read_volatile((cap_base + 0x10) as *const u32);
        let dboff = (ptr::read_volatile((cap_base + 0x14) as *const u32) & !0x3) as usize;
        let rtsoff = (ptr::read_volatile((cap_base + 0x18) as *const u32) & !0x1F) as usize;

        let max_slots = ((hcsparams1 & 0xFF) as u8).min(32);
        let max_ports = ((hcsparams1 >> 24) & 0xFF) as u8;
        let ctx_size = if (hccparams1 & (1 << 2)) != 0 { 64 } else { 32 };
        let op_base = cap_base + caplen;
        let db_base = cap_base + dboff;
        let rt_base = cap_base + rtsoff;

        // 1. BIOS-to-OS USB Legacy Support (`USBLEGSUP`, Cap ID 1) handoff if present.
        let mut xecp = ((hccparams1 >> 16) as usize) * 4;
        if xecp != 0 && xecp < 0xF000 {
            for _ in 0..32 {
                let reg = ptr::read_volatile((cap_base + xecp) as *const u32);
                let cap_id = reg & 0xFF;
                if cap_id == 1 {
                    if (reg & (1 << 16)) != 0 {
                        ptr::write_volatile((cap_base + xecp) as *mut u32, reg | (1 << 24));
                        for _ in 0..200_000 {
                            if (ptr::read_volatile((cap_base + xecp) as *const u32) & (1 << 16)) == 0
                            {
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

        // 2. Halt controller (`USBCMD.RS = 0`) and wait for `USBSTS.HCH == 1`.
        let cmd = ptr::read_volatile(op_base as *const u32);
        ptr::write_volatile(op_base as *mut u32, cmd & !1);
        for _ in 0..400_000 {
            if (ptr::read_volatile((op_base + 0x04) as *const u32) & 1) != 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // 3. Reset controller (`USBCMD.HCRST = 1`) and wait until `HCRST == 0` & `CNR == 0`.
        ptr::write_volatile(op_base as *mut u32, 1 << 1);
        for _ in 0..800_000 {
            let c = ptr::read_volatile(op_base as *const u32);
            let s = ptr::read_volatile((op_base + 0x04) as *const u32);
            if (c & (1 << 1)) == 0 && (s & (1 << 11)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        if (ptr::read_volatile((op_base + 0x04) as *const u32) & (1 << 11)) != 0 {
            return None;
        }

        // 4. Allocate DMA tables: DCBAA, Scratchpads, Command Ring, Event Ring, ERST, Scratch Buffer.
        let dcbaa_phys = alloc_zeroed_frame()?;
        let dcbaa_virt = HHDM_OFFSET + dcbaa_phys;
        let cmd_ring = TransferRing::alloc()?;
        let evt_phys = alloc_zeroed_frame()?;
        let evt_virt = HHDM_OFFSET + evt_phys;
        let erst_phys = alloc_zeroed_frame()?;
        let erst_virt = HHDM_OFFSET + erst_phys;
        let dma_scratch_phys = alloc_zeroed_frame()?;
        let dma_scratch_virt = HHDM_OFFSET + dma_scratch_phys;

        let max_sp_hi = (hcsparams2 >> 21) & 0x1F;
        let max_sp_lo = (hcsparams2 >> 27) & 0x1F;
        let max_sp = ((max_sp_hi << 5) | max_sp_lo) as usize;
        if max_sp > 0 {
            if let Some(sp_arr_phys) = alloc_zeroed_frame() {
                let sp_arr = (HHDM_OFFSET + sp_arr_phys) as *mut u64;
                for i in 0..max_sp.min(64) {
                    if let Some(buf_p) = alloc_zeroed_frame() {
                        ptr::write_volatile(sp_arr.add(i), buf_p);
                    }
                }
                ptr::write_volatile(dcbaa_virt as *mut u64, sp_arr_phys);
            }
        }

        let mut drv = Self {
            op_base,
            rt_base,
            db_base,
            ctx_size,
            max_slots,
            max_ports,
            dcbaa_virt,
            cmd_ring,
            evt_phys,
            evt_virt,
            evt_dequeue: 0,
            evt_cycle: true,
            dma_scratch_phys,
            dma_scratch_virt,
            hid_eps: Vec::new(),
        };

        // 5. Program CONFIG, DCBAAP, CRCR, Interrupter 0 ERST/ERDP, then start Run/Stop.
        drv.wr_op32(0x38, max_slots as u32);
        drv.wr_op64(0x30, dcbaa_phys);
        drv.wr_op64(0x18, drv.cmd_ring.phys | 1); // RCS = 1

        let erst0 = erst_virt as *mut ErstEntry;
        ptr::write_volatile(
            erst0,
            ErstEntry {
                base: evt_phys,
                size: RING_TRBS as u32,
                rsvd: 0,
            },
        );
        drv.wr_rt32(0x28, 1); // ERSTSZ = 1
        drv.wr_rt64(0x38, evt_phys); // ERDP
        drv.wr_rt64(0x30, erst_phys); // ERSTBA
        drv.wr_rt32(0x20, 0x02); // IMAN.IE = 1 (we poll events cleanly, no PIC IRQ conflict)

        drv.wr_op32(0x00, 0x01); // USBCMD.RS = 1
        for _ in 0..400_000 {
            if (drv.rd_op32(0x04) & 1) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // Brief settle delay for Root Hub ports after HCRST
        for _ in 0..200_000 {
            core::hint::spin_loop();
        }

        // 6. Scan all Root Hub ports and enumerate attached USB HID devices!
        let mut connected = 0u8;
        for port in 1..=drv.max_ports.min(32) {
            let port_off = 0x400 + ((port as usize) - 1) * 0x10;
            let portsc = drv.rd_op32(port_off);
            if (portsc & 0x01) == 0 {
                continue;
            }
            connected = connected.saturating_add(1);
            drv.enumerate_port(port);
        }

        Some((drv, connected))
    }

    unsafe fn enumerate_port(&mut self, port: u8) {
        let port_off = 0x400 + ((port as usize) - 1) * 0x10;
        let mut portsc = self.rd_op32(port_off);

        // Reset USB 1.x / 2.0 ports so they enter Enabled state (`PED == 1`)
        if (portsc & 0x02) == 0 {
            let reset_val = (portsc & 0x0E00_0200) | (1 << 4); // preserve PP, set PR
            self.wr_op32(port_off, reset_val);
            for _ in 0..800_000 {
                portsc = self.rd_op32(port_off);
                if (portsc & (1 << 21)) != 0 || ((portsc & (1 << 4)) == 0 && (portsc & 0x02) != 0)
                {
                    break;
                }
                core::hint::spin_loop();
            }
            // Clear RW1C Port Reset Change bit (bit 21)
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

        let Some(dev_ctx_phys) = alloc_zeroed_frame() else {
            return;
        };
        let Some(in_ctx_phys) = alloc_zeroed_frame() else {
            return;
        };
        let Some(mut ep0_ring) = TransferRing::alloc() else {
            return;
        };

        let dcbaa = self.dcbaa_virt as *mut u64;
        ptr::write_volatile(dcbaa.add(slot_id as usize), dev_ctx_phys);

        let in_ctx = (HHDM_OFFSET + in_ctx_phys) as *mut u8;
        // Input Control Context: Add Slot (bit 0) + EP0 (bit 1)
        ptr::write_volatile((in_ctx as *mut u32).add(1), 0x03);

        // Slot Context (entry 1)
        let slot_ctx = in_ctx.add(self.ctx_size) as *mut u32;
        ptr::write_volatile(slot_ctx.add(0), (1u32 << 27) | ((speed as u32) << 20));
        ptr::write_volatile(slot_ctx.add(1), (port as u32) << 16);

        // EP0 Context (entry 2)
        let ep0_max_pkt: u32 = match speed {
            4 => 512,
            3 => 64,
            _ => 8,
        };
        let ep0_ctx = in_ctx.add(self.ctx_size * 2) as *mut u32;
        ptr::write_volatile(ep0_ctx.add(1), (3 << 1) | (4 << 3) | (ep0_max_pkt << 16));
        ptr::write_volatile(ep0_ctx.add(2), (ep0_ring.phys as u32) | 1);
        ptr::write_volatile(ep0_ctx.add(3), (ep0_ring.phys >> 32) as u32);
        ptr::write_volatile(ep0_ctx.add(4), 8);

        // Address Device (`BSR = 0`)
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

        // GET_DESCRIPTOR (Device, 18 bytes)
        ptr::write_bytes(self.dma_scratch_virt as *mut u8, 0, 512);
        if !self.control_transfer(
            slot_id,
            &mut ep0_ring,
            [0x80, 0x06, 0x00, 0x01, 0x00, 0x00, 18, 0x00],
            self.dma_scratch_phys,
            18,
            true,
        ) {
            return;
        }
        let dev_desc = core::slice::from_raw_parts(self.dma_scratch_virt as *const u8, 18);
        let vid = u16::from_le_bytes([dev_desc[8], dev_desc[9]]);
        let pid = u16::from_le_bytes([dev_desc[10], dev_desc[11]]);

        // GET_DESCRIPTOR (Configuration header 9 bytes -> full config descriptor)
        ptr::write_bytes(self.dma_scratch_virt as *mut u8, 0, 512);
        if !self.control_transfer(
            slot_id,
            &mut ep0_ring,
            [0x80, 0x06, 0x00, 0x02, 0x00, 0x00, 9, 0x00],
            self.dma_scratch_phys,
            9,
            true,
        ) {
            return;
        }
        let cfg_hdr = core::slice::from_raw_parts(self.dma_scratch_virt as *const u8, 9);
        let total_len = u16::from_le_bytes([cfg_hdr[2], cfg_hdr[3]]).min(512);
        let cfg_val = cfg_hdr[5].max(1);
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
            self.dma_scratch_phys,
            total_len,
            true,
        ) {
            return;
        }

        // Copy config descriptor to stack/heap before reusing `dma_scratch`
        let cfg_bytes = core::slice::from_raw_parts(self.dma_scratch_virt as *const u8, total_len as usize).to_vec();

        // Parse HID Interfaces + their Interrupt IN endpoints
        struct FoundHid {
            iface_num: u8,
            subclass: u8,
            protocol: u8,
            report_desc_len: u16,
            ep_addr: u8,
            max_pkt: u16,
            interval: u8,
        }
        let mut hids: Vec<FoundHid> = Vec::new();
        let mut cur_hid_iface: Option<(u8, u8, u8, u16)> = None;
        let mut off = 0usize;
        while off + 2 <= cfg_bytes.len() {
            let dlen = cfg_bytes[off] as usize;
            let dtype = cfg_bytes[off + 1];
            if dlen < 2 || off + dlen > cfg_bytes.len() {
                break;
            }
            match dtype {
                4 if dlen >= 9 => {
                    // Interface Descriptor
                    let inum = cfg_bytes[off + 2];
                    let iclass = cfg_bytes[off + 5];
                    let isub = cfg_bytes[off + 6];
                    let iproto = cfg_bytes[off + 7];
                    if iclass == 0x03 {
                        cur_hid_iface = Some((inum, isub, iproto, 0));
                    } else {
                        cur_hid_iface = None;
                    }
                }
                0x21 if dlen >= 9 => {
                    // HID Class Descriptor -> report descriptor length at bytes 7..9
                    if let Some((inum, isub, iproto, _)) = cur_hid_iface {
                        let rlen = u16::from_le_bytes([cfg_bytes[off + 7], cfg_bytes[off + 8]]);
                        cur_hid_iface = Some((inum, isub, iproto, rlen));
                    }
                }
                5 if dlen >= 7 => {
                    // Endpoint Descriptor: Interrupt (attr & 3 == 3) + IN (addr & 0x80 != 0)
                    if let Some((inum, isub, iproto, rlen)) = cur_hid_iface {
                        let ep_addr = cfg_bytes[off + 2];
                        let attr = cfg_bytes[off + 3];
                        let max_pkt = u16::from_le_bytes([cfg_bytes[off + 4], cfg_bytes[off + 5]]) & 0x7FF;
                        let interval = cfg_bytes[off + 6];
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
                            cur_hid_iface = None;
                        }
                    }
                }
                _ => {}
            }
            off += dlen;
        }

        if hids.is_empty() {
            return;
        }

        // SET_CONFIGURATION(cfg_val)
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

        for h in hids {
            // Read HID Report Descriptor (if non-keyboard) to detect Seamless Absolute Tablet vs Relative Mouse!
            let is_known_tablet = (vid == 0x0627 && pid == 0x0001) // QEMU usb-tablet
                || (vid == 0x80EE && pid == 0x0021); // VirtualBox USB Tablet

            let (kind, ptr_layout) = if h.protocol == 1 {
                // Boot Keyboard -> switch explicitly to Boot Protocol (wValue = 0)
                let _ = self.control_transfer(
                    slot_id,
                    &mut ep0_ring,
                    [0x21, 0x0B, 0x00, 0x00, h.iface_num, 0x00, 0x00, 0x00],
                    0,
                    0,
                    false,
                );
                (UsbHidKind::Keyboard, PointerLayout::default_mouse())
            } else {
                // Boot-subclass mice (`bInterfaceSubClass == 1`) may still be left in 3-byte Boot Protocol
                // (no wheel byte!) by UEFI/OVMF firmware; switch them explicitly to Report Protocol (`wValue = 1`).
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
                    ptr::write_bytes(self.dma_scratch_virt as *mut u8, 0, rlen as usize);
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
                        self.dma_scratch_phys,
                        rlen,
                        true,
                    ) {
                        let rdesc = core::slice::from_raw_parts(
                            self.dma_scratch_virt as *const u8,
                            rlen as usize,
                        );
                        if let Some(parsed) = parse_hid_pointer_descriptor(rdesc) {
                            layout = parsed;
                        }
                    }
                }
                let k = if layout.is_absolute {
                    UsbHidKind::Tablet
                } else {
                    UsbHidKind::Mouse
                };
                (k, layout)
            };

            // SET_IDLE(0) so device only reports on change (lower bus chatter)
            let _ = self.control_transfer(
                slot_id,
                &mut ep0_ring,
                [0x21, 0x0A, 0x00, 0x00, h.iface_num, 0x00, 0x00, 0x00],
                0,
                0,
                false,
            );

            // Configure Interrupt IN Endpoint (`DCI = ep_num * 2 + 1`)
            let ep_num = h.ep_addr & 0x0F;
            let dci = ep_num * 2 + 1;
            if dci < 3 || dci > 31 {
                continue;
            }
            let Some(ep_ring) = TransferRing::alloc() else {
                continue;
            };
            let Some(buf_phys) = alloc_zeroed_frame() else {
                continue;
            };

            // Rebuild Input Context: copy Slot Context from Output Device Context, add Slot + `dci`
            ptr::write_bytes(in_ctx, 0, 4096);
            ptr::write_volatile((in_ctx as *mut u32).add(1), (1u32 << 0) | (1u32 << dci));

            let out_slot = (HHDM_OFFSET + dev_ctx_phys) as *const u8;
            ptr::copy_nonoverlapping(out_slot, in_ctx.add(self.ctx_size), self.ctx_size);
            let sctx = in_ctx.add(self.ctx_size) as *mut u32;
            let old_dw0 = ptr::read_volatile(sctx.add(0));
            let old_entries = (old_dw0 >> 27) & 0x1F;
            let new_entries = old_entries.max(dci as u32);
            ptr::write_volatile(sctx.add(0), (old_dw0 & !(0x1F << 27)) | (new_entries << 27));

            let ep_ctx = in_ctx.add(self.ctx_size * ((dci as usize) + 1)) as *mut u32;
            let xhci_interval: u32 = if speed == 1 || speed == 2 {
                // Full/Low speed bInterval (ms) -> xHCI exponent (2^exp * 125us): 6 => 8ms
                6
            } else {
                (h.interval as u32).clamp(1, 10)
            };
            let mps = h.max_pkt as u32;
            ptr::write_volatile(ep_ctx.add(0), xhci_interval << 16);
            ptr::write_volatile(ep_ctx.add(1), (3 << 1) | (7 << 3) | (mps << 16)); // CErr=3, Interrupt IN (7)
            ptr::write_volatile(ep_ctx.add(2), (ep_ring.phys as u32) | 1);
            ptr::write_volatile(ep_ctx.add(3), (ep_ring.phys >> 32) as u32);
            ptr::write_volatile(ep_ctx.add(4), mps | (mps << 16));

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
                info: UsbHidDeviceInfo {
                    kind,
                    port,
                    slot_id,
                    vendor_id: vid,
                    product_id: pid,
                    speed_str: speed_name(speed),
                    endpoint_dci: dci,
                    max_packet: h.max_pkt,
                    packets: 0,
                },
                ep_ring,
                buf_phys,
                buf_virt: HHDM_OFFSET + buf_phys,
                report_len: h.max_pkt,
                ptr_layout,
                prev_kbd_mods: 0,
                prev_kbd_keys: [0; 6],
            };
            Self::arm_hid_endpoint(self.db_base, &mut active);
            serial_println!(
                "[USB-HID] Bound {} on port {} slot={} dci={} ({:04x}:{:04x}, {}, abs={}, max={}x{}, wheel={:?})",
                active.info.kind.label(),
                port,
                slot_id,
                dci,
                vid,
                pid,
                active.info.speed_str,
                active.ptr_layout.is_absolute,
                active.ptr_layout.x_max,
                active.ptr_layout.y_max,
                active.ptr_layout.wheel_bit_off
            );
            self.hid_eps.push(active);
        }
    }

    unsafe fn poll_events(&mut self) -> bool {
        let mut any = false;
        for _ in 0..32 {
            let Some(ev) = self.pop_event() else {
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
                .find(|e| e.info.slot_id == slot_id && e.info.endpoint_dci == dci)
            {
                if cc == 1 || cc == 13 {
                    let residual = (ev.status & 0x00FF_FFFF) as usize;
                    let actual_len = (ep.report_len as usize)
                        .saturating_sub(residual)
                        .max(1)
                        .min(ep.report_len as usize);
                    let data = core::slice::from_raw_parts(
                        ep.buf_virt as *const u8,
                        actual_len,
                    );
                    ep.info.packets = ep.info.packets.saturating_add(1);
                    USB_HID_EVENTS.fetch_add(1, Ordering::Relaxed);
                    any = true;
                    match ep.info.kind {
                        UsbHidKind::Keyboard => {
                            if data.len() >= 8 {
                                let mut rep = [0u8; 8];
                                rep.copy_from_slice(&data[..8]);
                                keyboard::inject_usb_hid_report(
                                    ep.prev_kbd_mods,
                                    &ep.prev_kbd_keys,
                                    &rep,
                                );
                                ep.prev_kbd_mods = rep[0];
                                ep.prev_kbd_keys.copy_from_slice(&rep[2..8]);
                            }
                        }
                        UsbHidKind::Tablet => {
                            dispatch_pointer_report(data, &ep.ptr_layout);
                        }
                        UsbHidKind::Mouse => {
                            dispatch_pointer_report(data, &ep.ptr_layout);
                        }
                    }
                }
                Self::arm_hid_endpoint(self.db_base, ep);
            }
        }
        any
    }
}

/// Extracts an unsigned bitfield of width `bits` (`1..=32`) at bit offset `bit_off` (little-endian).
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

fn dispatch_pointer_report(data: &[u8], l: &PointerLayout) {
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
        mouse::inject_absolute(ax, ay, l.x_max, l.y_max, btns, wheel);
    } else {
        let dx = extract_bits_i32(payload, l.x_bit_off, l.x_bits);
        let dy = extract_bits_i32(payload, l.y_bit_off, l.y_bits);
        mouse::inject_relative(dx, dy, btns, wheel);
    }
}

/// HID Report Descriptor parser extracting Button, X, Y (Absolute vs Relative + Max), and Wheel fields.
///
/// Supports `Usage Minimum..Usage Maximum`, Global `Push`/`Pop`, and multi-`Report ID` composite devices
/// so each Report ID tracks its own independent bit offsets without clobbering the pointer layout.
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
            // Long item
            if i + 2 >= desc.len() {
                break;
            }
            i += 3 + (desc[i + 1] as usize);
            continue;
        }
        let size_code = prefix & 0x03;
        let len: usize = match size_code {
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
            (1, 0) => usage_page = val,                         // Global: Usage Page
            (1, 2) => logical_max = val,                        // Global: Logical Maximum
            (1, 7) => report_size = val as u16,                 // Global: Report Size
            (1, 8) => cur_report_id = Some(val as u8),          // Global: Report ID
            (1, 9) => report_count = val as u16,                // Global: Report Count
            (1, 10) => global_stack.push((
                usage_page,
                report_size,
                report_count,
                logical_max,
                cur_report_id,
            )),                                                 // Global: Push
            (1, 11) => {                                        // Global: Pop
                if let Some((up, rs, rc, lm, rid)) = global_stack.pop() {
                    usage_page = up;
                    report_size = rs;
                    report_count = rc;
                    logical_max = lm;
                    cur_report_id = rid;
                }
            }
            (2, 0) => usages.push(val),                         // Local: Usage
            (2, 1) => usage_min = Some(val),                    // Local: Usage Minimum
            (2, 2) => usage_max = Some(val),                    // Local: Usage Maximum
            (0, 8) => {
                // Main: Input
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
                                usages
                                    .get(idx)
                                    .copied()
                                    .or_else(|| usages.last().copied())
                                    .unwrap_or(0)
                            } else if let (Some(lo), Some(hi)) = (usage_min, usage_max) {
                                if hi >= lo {
                                    lo.saturating_add(idx as u32).min(hi)
                                } else {
                                    0
                                }
                            } else {
                                0
                            };
                            let foff = cand.bit_off + (idx as u16) * report_size;
                            match u {
                                0x30 if cand.x_info.is_none() => {
                                    cand.x_info = Some((
                                        foff,
                                        report_size as u8,
                                        logical_max.max(1),
                                        !is_rel,
                                    ));
                                }
                                0x31 if cand.y_info.is_none() => {
                                    cand.y_info = Some((
                                        foff,
                                        report_size as u8,
                                        logical_max.max(1),
                                        !is_rel,
                                    ));
                                }
                                0x38 if cand.wheel_info.is_none() => {
                                    cand.wheel_info = Some((foff, report_size as u8));
                                }
                                _ => {}
                            }
                        }
                    }
                }
                cand.bit_off = cand
                    .bit_off
                    .saturating_add(report_size.saturating_mul(report_count));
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

    // Prefer a pointer report containing X, Y, and Wheel; fall back to any valid X+Y pointer report.
    let best = candidates
        .iter()
        .find(|c| c.x_info.is_some() && c.y_info.is_some() && c.wheel_info.is_some())
        .or_else(|| {
            candidates
                .iter()
                .find(|c| c.x_info.is_some() && c.y_info.is_some())
        })?;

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

/// Scans PCI for USB host controllers, initializes the first USB 3.x xHCI controller,
/// and binds all attached USB HID Keyboards, Mice, and Seamless USB Tablets (`Phase 16B`).
pub fn init() {
    let devs = pci::enumerate_all();
    let mut found = Vec::new();
    let mut bound_active = false;

    for dev in devs {
        if dev.class_code != PCI_CLASS_SERIAL_BUS || dev.subclass != 0x03 {
            continue;
        }
        let kind = match dev.prog_if {
            0x30 => "USB 3.x xHCI",
            0x20 => "USB 2.0 EHCI",
            0x10 => "USB 1.1 OHCI",
            0x00 => "USB 1.1 UHCI",
            _ => "USB Controller",
        };
        let mut ver = (0u8, 0u8);
        let mut max_slots = 0u8;
        let mut max_ports = 0u8;
        let mut connected = 0u8;

        if dev.prog_if == 0x30 && dev.bar0_phys != 0 {
            pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
            if vmm::ensure_mmio_mapped(dev.bar0_phys, 65536).is_ok() {
                let base = (HHDM_OFFSET + dev.bar0_phys) as usize;
                unsafe {
                    let cap_dword0 = ptr::read_volatile(base as *const u32);
                    let hciver = ((cap_dword0 >> 16) & 0xFFFF) as u16;
                    let hcsparams1 = ptr::read_volatile((base + 0x04) as *const u32);
                    ver = ((hciver >> 8) as u8, (hciver & 0xFF) as u8);
                    max_slots = (hcsparams1 & 0xFF) as u8;
                    max_ports = ((hcsparams1 >> 24) & 0xFF) as u8;
                }
                if !bound_active {
                    if let Some((drv, conn)) = unsafe { XhciDriver::init_controller(dev.bar0_phys) }
                    {
                        connected = conn;
                        *XHCI_ACTIVE.lock() = Some(drv);
                        HAS_ACTIVE_XHCI.store(true, Ordering::Release);
                        bound_active = true;
                    }
                }
            }
        }

        let info = UsbControllerInfo {
            kind,
            vendor: dev.vendor_name(),
            pci_addr: format!("{:02x}:{:02x}.{}", dev.bus, dev.device, dev.function),
            hci_version: ver,
            max_slots,
            max_ports,
            connected_ports: connected,
            bar0_phys: dev.bar0_phys,
        };
        serial_println!(
            "[USB] {} ({}) {} v{}.{:02x} slots={} ports={} connected={}",
            info.kind,
            info.vendor,
            info.pci_addr,
            info.hci_version.0,
            info.hci_version.1,
            info.max_slots,
            info.max_ports,
            info.connected_ports
        );
        found.push(info);
    }

    *CONTROLLERS.lock() = found;
}

/// Non-blockingly polls the active xHCI Event Ring for USB HID Keyboard, Mouse & Tablet reports.
/// Lock-free instant return (`O(1)`) when no xHCI controller is active.
#[inline]
pub fn poll() -> bool {
    if !HAS_ACTIVE_XHCI.load(Ordering::Relaxed) {
        return false;
    }
    let mut guard = XHCI_ACTIVE.lock();
    if let Some(drv) = guard.as_mut() {
        unsafe { drv.poll_events() }
    } else {
        false
    }
}

pub fn controllers() -> Vec<UsbControllerInfo> {
    CONTROLLERS.lock().clone()
}

pub fn hid_devices() -> Vec<UsbHidDeviceInfo> {
    if !HAS_ACTIVE_XHCI.load(Ordering::Relaxed) {
        return Vec::new();
    }
    let guard = XHCI_ACTIVE.lock();
    match guard.as_ref() {
        Some(drv) => drv.hid_eps.iter().map(|e| e.info.clone()).collect(),
        None => Vec::new(),
    }
}

#[inline]
pub fn hid_event_count() -> u64 {
    USB_HID_EVENTS.load(Ordering::Relaxed)
}
