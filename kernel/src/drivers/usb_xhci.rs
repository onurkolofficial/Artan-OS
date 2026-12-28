//! # USB Host Controller & HID Input Class Registry (`kernel/src/drivers/usb_xhci.rs`)
//!
//! Kernel USB host controller registry and authorized HID input injection bridge
//! populated by the isolated Ring 3 system driver `/System/Drivers/usb_xhci.artdrv`
//! (`artan.drv.usb_xhci`). PS/2 keyboard & mouse remain resident in Ring 0 as a
//! guaranteed recovery/fallback input path if `usb_xhci.artdrv` is stopped.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use crate::arch;
use crate::drivers::{keyboard, mouse, timer};
use crate::serial_println;
use crate::sync::IrqSpinLock;

/// Public summary of a discovered PCI USB Host Controller.
#[derive(Debug, Clone)]
pub struct UsbControllerInfo {
    pub owner_pid: u64,
    pub kind: &'static str,
    pub vendor: String,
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
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Keyboard,
            2 => Self::Tablet,
            _ => Self::Mouse,
        }
    }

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
    pub owner_pid: u64,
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

struct RegisteredHid {
    info: UsbHidDeviceInfo,
    prev_kbd_mods: u8,
    prev_kbd_keys: [u8; 6],
}

/// Public summary of an active USB Mass Storage (BOT/SCSI) block device.
#[derive(Debug, Clone)]
pub struct UsbMscDeviceInfo {
    pub usb_idx: u8,
    pub owner_pid: u64,
    pub port: u8,
    pub slot_id: u8,
    pub vendor_id: u16,
    pub product_id: u16,
    pub speed_str: &'static str,
    pub total_sectors: u64,
    pub block_size: u32,
    pub product_name: String,
    pub active: bool,
}

/// USB Audio (UAC) / USB Video (UVC) peripheral classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbClassKind {
    Audio,
    Video,
}

impl UsbClassKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Audio => "USB Audio (UAC)",
            Self::Video => "USB Video (UVC)",
        }
    }
}

/// Public summary of a discovered USB Audio (UAC) or USB Video (UVC) device.
#[derive(Debug, Clone)]
pub struct UsbClassDeviceInfo {
    pub owner_pid: u64,
    pub kind: UsbClassKind,
    pub port: u8,
    pub slot_id: u8,
    pub vendor_id: u16,
    pub product_id: u16,
    pub speed_str: &'static str,
    pub name: String,
}

struct UsbMscIoJob {
    job_id: u32,
    owner_pid: u64,
    usb_idx: u8,
    slot_id: u8,
    op: u8, // 0=READ, 1=WRITE, 2=FLUSH
    lba: u64,
    count: u16,
    write_data: Vec<u8>,
    read_data: Vec<u8>,
    dispatched: bool,
    done: bool,
    ok: bool,
}

const MAX_USB_MSC_SLOTS: usize = 8;
const MAX_USB_SECTORS_PER_OP: usize = 8; // 4 KiB per SCSI Bulk transfer

static CONTROLLERS: IrqSpinLock<Vec<UsbControllerInfo>> = IrqSpinLock::new(Vec::new());
static HID_DEVICES: IrqSpinLock<Vec<RegisteredHid>> = IrqSpinLock::new(Vec::new());
static MSC_DEVICES: IrqSpinLock<Vec<UsbMscDeviceInfo>> = IrqSpinLock::new(Vec::new());
static CLASS_DEVICES: IrqSpinLock<Vec<UsbClassDeviceInfo>> = IrqSpinLock::new(Vec::new());
static PENDING_USB_MOUNT: IrqSpinLock<Vec<(u8, u64, String)>> = IrqSpinLock::new(Vec::new());
static PENDING_USB_DETACH: IrqSpinLock<Vec<u8>> = IrqSpinLock::new(Vec::new());
static MSC_IO_JOB: IrqSpinLock<Option<UsbMscIoJob>> = IrqSpinLock::new(None);
static NEXT_MSC_JOB_ID: AtomicU32 = AtomicU32::new(1);
static USB_HID_EVENTS: AtomicU64 = AtomicU64::new(0);

#[inline]
const fn kind_label(code: u8) -> &'static str {
    match code {
        0x30 => "USB 3.x xHCI (.artdrv)",
        0x20 => "USB 2.0 EHCI",
        0x10 => "USB 1.1 OHCI",
        0x00 => "USB 1.1 UHCI",
        _ => "USB Controller",
    }
}

#[inline]
const fn speed_name(speed: u8) -> &'static str {
    match speed {
        1 => "Full (12 Mbps)",
        2 => "Low (1.5 Mbps)",
        3 => "High (480 Mbps)",
        4 => "Super (5 Gbps)",
        _ => "USB",
    }
}

/// Initializes the kernel USB class registry (xHCI hardware driver runs in `usb_xhci.artdrv`).
pub fn init() {
    CONTROLLERS.lock().clear();
    HID_DEVICES.lock().clear();
    MSC_DEVICES.lock().clear();
    CLASS_DEVICES.lock().clear();
    PENDING_USB_MOUNT.lock().clear();
    PENDING_USB_DETACH.lock().clear();
    *MSC_IO_JOB.lock() = None;
    serial_println!("[USB] Class subsystem ready (HID + BOT/SCSI MSC + UAC/UVC; awaiting usb_xhci.artdrv).");
}

/// Registers a discovered USB host controller reported by `/System/Drivers/usb_xhci.artdrv`.
#[allow(clippy::too_many_arguments)]
pub fn register_artdrv_controller(
    pid: u64,
    kind_code: u8,
    vendor: &str,
    pci_addr: String,
    hci_version: (u8, u8),
    max_slots: u8,
    max_ports: u8,
    connected_ports: u8,
    bar0_phys: u64,
) {
    let rec = UsbControllerInfo {
        owner_pid: pid,
        kind: kind_label(kind_code),
        vendor: String::from(vendor),
        pci_addr,
        hci_version,
        max_slots,
        max_ports,
        connected_ports,
        bar0_phys,
    };
    serial_println!(
        "[USB] .artdrv bound (PID={}): {} ({}) {} v{}.{:02x} slots={} ports={} connected={}",
        pid,
        rec.kind,
        rec.vendor,
        rec.pci_addr,
        rec.hci_version.0,
        rec.hci_version.1,
        rec.max_slots,
        rec.max_ports,
        rec.connected_ports
    );
    let mut list = CONTROLLERS.lock();
    if let Some(ex) = list.iter_mut().find(|c| c.pci_addr == rec.pci_addr) {
        *ex = rec;
    } else {
        list.push(rec);
    }
}

/// Registers an enumerated USB HID device reported by `/System/Drivers/usb_xhci.artdrv`.
#[allow(clippy::too_many_arguments)]
pub fn register_artdrv_hid(
    owner_pid: u64,
    kind_code: u8,
    port: u8,
    slot_id: u8,
    vendor_id: u16,
    product_id: u16,
    speed_code: u8,
    endpoint_dci: u8,
    max_packet: u16,
) {
    let kind = UsbHidKind::from_u8(kind_code);
    let info = UsbHidDeviceInfo {
        owner_pid,
        kind,
        port,
        slot_id,
        vendor_id,
        product_id,
        speed_str: speed_name(speed_code),
        endpoint_dci,
        max_packet,
        packets: 0,
    };
    serial_println!(
        "[USB-HID] .artdrv bound (PID={}): {} port={} slot={} dci={} ({:04x}:{:04x}, {})",
        owner_pid,
        info.kind.label(),
        port,
        slot_id,
        endpoint_dci,
        vendor_id,
        product_id,
        info.speed_str
    );
    let mut list = HID_DEVICES.lock();
    list.retain(|d| !(d.info.owner_pid == owner_pid && d.info.slot_id == slot_id && d.info.endpoint_dci == endpoint_dci));
    list.push(RegisteredHid {
        info,
        prev_kbd_mods: 0,
        prev_kbd_keys: [0; 6],
    });
}

/// Injects a decoded 8-byte USB HID Boot Keyboard report from the authorized `usb_xhci.artdrv` driver.
pub fn inject_artdrv_keyboard(owner_pid: u64, slot_id: u8, dci: u8, report: &[u8; 8]) {
    let (prev_mods, prev_keys) = {
        let mut list = HID_DEVICES.lock();
        if let Some(dev) = list
            .iter_mut()
            .find(|d| d.info.owner_pid == owner_pid && d.info.slot_id == slot_id && d.info.endpoint_dci == dci)
        {
            let pm = dev.prev_kbd_mods;
            let pk = dev.prev_kbd_keys;
            dev.prev_kbd_mods = report[0];
            dev.prev_kbd_keys.copy_from_slice(&report[2..8]);
            dev.info.packets = dev.info.packets.saturating_add(1);
            (pm, pk)
        } else {
            (0, [0u8; 6])
        }
    };
    USB_HID_EVENTS.fetch_add(1, Ordering::Relaxed);
    keyboard::inject_usb_hid_report(prev_mods, &prev_keys, report);
}

/// Injects an absolute USB Tablet pointer report from the authorized `usb_xhci.artdrv` driver.
#[allow(clippy::too_many_arguments)]
pub fn inject_artdrv_pointer_abs(
    owner_pid: u64,
    slot_id: u8,
    dci: u8,
    ax: u32,
    ay: u32,
    x_max: u32,
    y_max: u32,
    btns: u8,
    wheel: i8,
) {
    {
        let mut list = HID_DEVICES.lock();
        if let Some(dev) = list
            .iter_mut()
            .find(|d| d.info.owner_pid == owner_pid && d.info.slot_id == slot_id && d.info.endpoint_dci == dci)
        {
            dev.info.packets = dev.info.packets.saturating_add(1);
        }
    }
    USB_HID_EVENTS.fetch_add(1, Ordering::Relaxed);
    mouse::inject_absolute(ax, ay, x_max, y_max, btns, wheel);
}

/// Injects a relative USB Mouse pointer report from the authorized `usb_xhci.artdrv` driver.
#[allow(clippy::too_many_arguments)]
pub fn inject_artdrv_pointer_rel(
    owner_pid: u64,
    slot_id: u8,
    dci: u8,
    dx: i32,
    dy: i32,
    btns: u8,
    wheel: i8,
) {
    {
        let mut list = HID_DEVICES.lock();
        if let Some(dev) = list
            .iter_mut()
            .find(|d| d.info.owner_pid == owner_pid && d.info.slot_id == slot_id && d.info.endpoint_dci == dci)
        {
            dev.info.packets = dev.info.packets.saturating_add(1);
        }
    }
    USB_HID_EVENTS.fetch_add(1, Ordering::Relaxed);
    mouse::inject_relative(dx, dy, btns, wheel);
}

/// Unregisters USB controllers, HID, MSC, and UAC/UVC devices owned by `pid` when `usb_xhci.artdrv` exits/restarts.
pub fn on_driver_exit(pid: u64) {
    let mut ctrls = CONTROLLERS.lock();
    let c_before = ctrls.len();
    ctrls.retain(|c| c.owner_pid != pid);
    let mut hids = HID_DEVICES.lock();
    let h_before = hids.len();
    hids.retain(|h| h.info.owner_pid != pid);
    drop(ctrls);
    drop(hids);

    {
        let mut mscs = MSC_DEVICES.lock();
        let mut det = PENDING_USB_DETACH.lock();
        for m in mscs.iter_mut() {
            if m.owner_pid == pid && m.active {
                m.active = false;
                det.push(m.usb_idx);
            }
        }
    }
    CLASS_DEVICES.lock().retain(|c| c.owner_pid != pid);
    {
        let mut job = MSC_IO_JOB.lock();
        if let Some(j) = job.as_mut() {
            if j.owner_pid == pid {
                j.done = true;
                j.ok = false;
            }
        }
    }
    if c_before > 0 || h_before > 0 {
        serial_println!(
            "[USB] .artdrv unbound (PID={}): cleaned up controllers/HID/MSC/UAC/UVC (PS/2 fallback active).",
            pid
        );
    }
}

/// Registers an enumerated USB Mass Storage (BOT/SCSI) device reported by `usb_xhci.artdrv`.
/// Defers VFS partition scan & auto-mount onto `PENDING_USB_MOUNT` so `SYS_DRV_OP` never deadlocks!
#[allow(clippy::too_many_arguments)]
pub fn register_artdrv_msc(
    owner_pid: u64,
    port: u8,
    slot_id: u8,
    vendor_id: u16,
    product_id: u16,
    speed_code: u8,
    total_sectors: u64,
    block_size: u32,
    product_name: &str,
) {
    let clean_name = if product_name.trim().is_empty() {
        String::from("USB Mass Storage")
    } else {
        String::from(product_name.trim())
    };
    let sectors_512 = if block_size > 512 && block_size % 512 == 0 {
        total_sectors.saturating_mul((block_size / 512) as u64)
    } else {
        total_sectors
    };
    let usb_idx = {
        let mut list = MSC_DEVICES.lock();
        if let Some(ex) = list
            .iter_mut()
            .find(|m| m.port == port && m.owner_pid == owner_pid)
        {
            ex.slot_id = slot_id;
            ex.vendor_id = vendor_id;
            ex.product_id = product_id;
            ex.speed_str = speed_name(speed_code);
            ex.total_sectors = sectors_512;
            ex.block_size = block_size.max(512);
            ex.product_name = clean_name.clone();
            ex.active = true;
            ex.usb_idx
        } else {
            let mut chosen = None;
            for cand in 0..MAX_USB_MSC_SLOTS as u8 {
                if !list.iter().any(|m| m.usb_idx == cand && m.active) {
                    chosen = Some(cand);
                    break;
                }
            }
            let Some(idx) = chosen else {
                serial_println!("[USB-MSC] Maximum {} USB storage slots in use; ignoring port {}.", MAX_USB_MSC_SLOTS, port);
                return;
            };
            list.retain(|m| m.usb_idx != idx);
            list.push(UsbMscDeviceInfo {
                usb_idx: idx,
                owner_pid,
                port,
                slot_id,
                vendor_id,
                product_id,
                speed_str: speed_name(speed_code),
                total_sectors: sectors_512,
                block_size: block_size.max(512),
                product_name: clean_name.clone(),
                active: true,
            });
            idx
        }
    };
    let mib = (sectors_512.saturating_mul(512)) / (1024 * 1024);
    serial_println!(
        "[USB-MSC] Bound usb{} ('{}', port={}, slot={}, {:04x}:{:04x}, {}, {} sectors / {} MiB)",
        usb_idx,
        clean_name,
        port,
        slot_id,
        vendor_id,
        product_id,
        speed_name(speed_code),
        sectors_512,
        mib
    );
    PENDING_USB_MOUNT
        .lock()
        .push((usb_idx, sectors_512, clean_name));
}

/// Handles a physical hot-unplug event on root hub `port` reported by `usb_xhci.artdrv`.
pub fn detach_artdrv_port(owner_pid: u64, port: u8) {
    HID_DEVICES
        .lock()
        .retain(|h| !(h.info.owner_pid == owner_pid && h.info.port == port));
    CLASS_DEVICES
        .lock()
        .retain(|c| !(c.owner_pid == owner_pid && c.port == port));
    let mut detached_idx = Vec::new();
    {
        let mut mscs = MSC_DEVICES.lock();
        for m in mscs.iter_mut() {
            if m.owner_pid == owner_pid && m.port == port && m.active {
                m.active = false;
                detached_idx.push(m.usb_idx);
            }
        }
    }
    if !detached_idx.is_empty() {
        let mut det = PENDING_USB_DETACH.lock();
        for idx in detached_idx {
            serial_println!("[USB-MSC] Hot-unplug detected on port {} -> detaching usb{}.", port, idx);
            det.push(idx);
        }
    }
}

/// Registers a discovered USB Audio (`class_kind=1`, UAC) or USB Video (`class_kind=2`, UVC) device.
#[allow(clippy::too_many_arguments)]
pub fn register_artdrv_class_device(
    owner_pid: u64,
    class_kind: u8,
    port: u8,
    slot_id: u8,
    vendor_id: u16,
    product_id: u16,
    speed_code: u8,
    name: &str,
) {
    let kind = if class_kind == 1 {
        UsbClassKind::Audio
    } else {
        UsbClassKind::Video
    };
    let clean_name = if name.trim().is_empty() {
        String::from(kind.label())
    } else {
        String::from(name.trim())
    };
    serial_println!(
        "[USB-{}] Discovered '{}' on port={} slot={} ({:04x}:{:04x}, {})",
        if kind == UsbClassKind::Audio { "UAC" } else { "UVC" },
        clean_name,
        port,
        slot_id,
        vendor_id,
        product_id,
        speed_name(speed_code)
    );
    let mut list = CLASS_DEVICES.lock();
    list.retain(|c| !(c.owner_pid == owner_pid && c.port == port && c.kind == kind));
    list.push(UsbClassDeviceInfo {
        owner_pid,
        kind,
        port,
        slot_id,
        vendor_id,
        product_id,
        speed_str: speed_name(speed_code),
        name: clean_name,
    });
}

/// Drains newly discovered USB Mass Storage devices awaiting asynchronous VFS partition scan & mount.
pub fn take_pending_mounts() -> Vec<(u8, u64, String)> {
    let mut q = PENDING_USB_MOUNT.lock();
    if q.is_empty() {
        Vec::new()
    } else {
        core::mem::take(&mut *q)
    }
}

/// Drains hot-unplugged USB Mass Storage indices awaiting VFS unmount.
pub fn take_pending_detaches() -> Vec<u8> {
    let mut q = PENDING_USB_DETACH.lock();
    if q.is_empty() {
        Vec::new()
    } else {
        core::mem::take(&mut *q)
    }
}

/// Polled by `usb_xhci.artdrv` via `SYS_DRV_OP (POLL_WORK)` to receive one pending SCSI I/O request.
pub fn poll_msc_work(
    owner_pid: u64,
    out_buf: Option<&mut [u8]>,
) -> Option<(u32, u8, u8, u8, u64, u16, usize)> {
    let mut slot = MSC_IO_JOB.lock();
    let job = slot.as_mut()?;
    if job.owner_pid != owner_pid || job.dispatched || job.done {
        return None;
    }
    let mut copied = 0usize;
    if job.op == 1 && !job.write_data.is_empty() {
        if let Some(buf) = out_buf {
            let take = job.write_data.len().min(buf.len());
            buf[..take].copy_from_slice(&job.write_data[..take]);
            copied = take;
        }
    }
    job.dispatched = true;
    Some((job.job_id, job.usb_idx, job.slot_id, job.op, job.lba, job.count, copied))
}

/// Called by `usb_xhci.artdrv` via `SYS_DRV_OP (COMPLETE_WORK, bar_or_width=3)` when SCSI I/O completes.
pub fn complete_msc_work(
    owner_pid: u64,
    job_id: u32,
    ok: bool,
    in_bytes: Option<&[u8]>,
) -> bool {
    let mut slot = MSC_IO_JOB.lock();
    let Some(job) = slot.as_mut() else {
        return false;
    };
    if job.owner_pid != owner_pid || job.job_id != job_id {
        return false;
    }
    if ok && job.op == 0 {
        if let Some(b) = in_bytes {
            job.read_data.clear();
            job.read_data.extend_from_slice(b);
        }
    }
    job.ok = ok;
    job.done = true;
    true
}

fn run_msc_io_single(
    usb_idx: u8,
    op: u8,
    lba: u64,
    count: u16,
    write_payload: &[u8],
) -> Result<Vec<u8>, &'static str> {
    let (owner_pid, slot_id) = {
        let list = MSC_DEVICES.lock();
        let Some(dev) = list.iter().find(|m| m.usb_idx == usb_idx && m.active) else {
            return Err("USB MSC device offline or ejected");
        };
        (dev.owner_pid, dev.slot_id)
    };

    // Wait briefly if another core/caller has an active MSC I/O job in flight.
    let wait_slot_deadline = timer::ticks() + 200;
    let job_id = NEXT_MSC_JOB_ID.fetch_add(1, Ordering::Relaxed).max(1);
    loop {
        {
            let mut slot = MSC_IO_JOB.lock();
            if slot.is_none() {
                *slot = Some(UsbMscIoJob {
                    job_id,
                    owner_pid,
                    usb_idx,
                    slot_id,
                    op,
                    lba,
                    count,
                    write_data: write_payload.to_vec(),
                    read_data: Vec::new(),
                    dispatched: false,
                    done: false,
                    ok: false,
                });
                break;
            }
        }
        if timer::ticks() > wait_slot_deadline {
            return Err("USB MSC I/O queue busy timeout");
        }
        arch::enable_interrupts_and_halt();
    }

    crate::task::set_net_io_waiting(true);
    let deadline = timer::ticks() + 300; // 3.0 seconds
    while timer::ticks() <= deadline {
        {
            let mut slot = MSC_IO_JOB.lock();
            if let Some(job) = slot.as_ref() {
                if job.job_id == job_id && job.done {
                    let finished = slot.take().unwrap();
                    crate::task::set_net_io_waiting(false);
                    return if finished.ok {
                        Ok(finished.read_data)
                    } else {
                        Err("USB MSC SCSI transfer failed")
                    };
                }
            } else {
                crate::task::set_net_io_waiting(false);
                return Err("USB MSC I/O job cancelled");
            }
        }
        arch::enable_interrupts_and_halt();
    }

    crate::task::set_net_io_waiting(false);
    {
        let mut slot = MSC_IO_JOB.lock();
        if slot.as_ref().map(|j| j.job_id) == Some(job_id) {
            *slot = None;
        }
    }
    Err("USB MSC SCSI I/O timed out waiting for usb_xhci.artdrv")
}

/// Reads `count` 512-byte sectors from USB Mass Storage device `usb_idx` via `usb_xhci.artdrv`.
pub fn msc_read_sectors(
    usb_idx: u8,
    lba: u64,
    count: usize,
    out: &mut [u8],
) -> Result<(), &'static str> {
    if count == 0 {
        return Ok(());
    }
    let mut done = 0usize;
    while done < count {
        let chunk = (count - done).min(MAX_USB_SECTORS_PER_OP);
        let bytes = run_msc_io_single(usb_idx, 0, lba + done as u64, chunk as u16, &[])?;
        let need = chunk * 512;
        if bytes.len() < need {
            return Err("USB MSC short read response");
        }
        out[done * 512..(done + chunk) * 512].copy_from_slice(&bytes[..need]);
        done += chunk;
    }
    Ok(())
}

/// Writes `count` 512-byte sectors to USB Mass Storage device `usb_idx` via `usb_xhci.artdrv`.
pub fn msc_write_sectors(
    usb_idx: u8,
    lba: u64,
    count: usize,
    data: &[u8],
) -> Result<(), &'static str> {
    if count == 0 {
        return Ok(());
    }
    let mut done = 0usize;
    while done < count {
        let chunk = (count - done).min(MAX_USB_SECTORS_PER_OP);
        let src = &data[done * 512..(done + chunk) * 512];
        let _ = run_msc_io_single(usb_idx, 1, lba + done as u64, chunk as u16, src)?;
        done += chunk;
    }
    Ok(())
}

/// Sends SCSI `SYNCHRONIZE CACHE(10)` to USB Mass Storage device `usb_idx` prior to Safe Eject.
pub fn msc_flush(usb_idx: u8) -> Result<(), &'static str> {
    let _ = run_msc_io_single(usb_idx, 2, 0, 0, &[])?;
    Ok(())
}

/// Marks `usb_idx` as safely ejected so no further reads/writes target the removed disk.
pub fn mark_msc_ejected(usb_idx: u8) {
    let mut list = MSC_DEVICES.lock();
    if let Some(m) = list.iter_mut().find(|m| m.usb_idx == usb_idx) {
        m.active = false;
    }
}

pub fn msc_devices() -> Vec<UsbMscDeviceInfo> {
    MSC_DEVICES.lock().clone()
}

#[allow(dead_code)]
pub fn msc_device_by_idx(usb_idx: u8) -> Option<UsbMscDeviceInfo> {
    MSC_DEVICES
        .lock()
        .iter()
        .find(|m| m.usb_idx == usb_idx)
        .cloned()
}

pub fn class_devices() -> Vec<UsbClassDeviceInfo> {
    CLASS_DEVICES.lock().clone()
}

/// No-op compatibility hook (USB event polling now runs asynchronously inside Ring 3 `usb_xhci.artdrv`).
#[inline]
pub fn poll() -> bool {
    false
}

pub fn controllers() -> Vec<UsbControllerInfo> {
    CONTROLLERS.lock().clone()
}

pub fn hid_devices() -> Vec<UsbHidDeviceInfo> {
    HID_DEVICES.lock().iter().map(|d| d.info.clone()).collect()
}

#[inline]
pub fn hid_event_count() -> u64 {
    USB_HID_EVENTS.load(Ordering::Relaxed)
}
