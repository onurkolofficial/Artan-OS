//! # USB Host Controller & HID Input Class Registry (`kernel/src/drivers/usb_xhci.rs`)
//!
//! Kernel USB host controller registry and authorized HID input injection bridge
//! populated by the isolated Ring 3 system driver `/System/Drivers/usb_xhci.artdrv`
//! (`artan.drv.usb_xhci`). PS/2 keyboard & mouse remain resident in Ring 0 as a
//! guaranteed recovery/fallback input path if `usb_xhci.artdrv` is stopped.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use crate::drivers::{keyboard, mouse};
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

static CONTROLLERS: IrqSpinLock<Vec<UsbControllerInfo>> = IrqSpinLock::new(Vec::new());
static HID_DEVICES: IrqSpinLock<Vec<RegisteredHid>> = IrqSpinLock::new(Vec::new());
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
    serial_println!("[USB] Class subsystem ready (awaiting /System/Drivers/usb_xhci.artdrv).");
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

/// Unregisters USB controllers & HID endpoints owned by `pid` when `usb_xhci.artdrv` exits/restarts.
pub fn on_driver_exit(pid: u64) {
    let mut ctrls = CONTROLLERS.lock();
    let c_before = ctrls.len();
    ctrls.retain(|c| c.owner_pid != pid);
    let mut hids = HID_DEVICES.lock();
    let h_before = hids.len();
    hids.retain(|h| h.info.owner_pid != pid);
    if ctrls.len() != c_before || hids.len() != h_before {
        serial_println!(
            "[USB] .artdrv unbound (PID={}): removed {} controller(s), {} HID endpoint(s) (PS/2 fallback active).",
            pid,
            c_before - ctrls.len(),
            h_before - hids.len()
        );
    }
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
