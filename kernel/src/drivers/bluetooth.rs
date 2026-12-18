//! # Bluetooth HCI Subsystem (`kernel/src/drivers/bluetooth.rs`)
//!
//! Phase 13C Bluetooth controller discovery, power/discoverable state machine,
//! HCI device scanning, and persistent paired-device registry (`/Data/System/bluetooth.cfg`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::constants::{parse_bool_flag, DRIVER, PATH};
use crate::drivers::pci::{self, PCI_CLASS_WIRELESS};
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const BT_CFG_PATH: &str = PATH.CFG.BLUETOOTH;

#[derive(Debug, Clone)]
pub struct BluetoothDevice {
    pub name: String,
    pub address: String,
    pub kind: String,
    pub connected: bool,
}

#[derive(Debug, Clone)]
pub struct BluetoothSnapshot {
    pub controller_name: String,
    pub hardware_present: bool,
    pub powered: bool,
    pub discoverable: bool,
    pub devices: Vec<BluetoothDevice>,
}

static BT: IrqSpinLock<BluetoothSnapshot> = IrqSpinLock::new(BluetoothSnapshot {
    controller_name: String::new(),
    hardware_present: false,
    powered: false,
    discoverable: false,
    devices: Vec::new(),
});

/// Probes PCI/wireless classes for Bluetooth HCI controllers.
pub fn init() {
    let devs = pci::enumerate_all();
    let mut bt = BT.lock();
    bt.controller_name = String::from(DRIVER.BLUETOOTH.VIRTUAL_CONTROLLER);

    for dev in devs {
        if dev.class_code == PCI_CLASS_WIRELESS && dev.subclass == 0x11 {
            bt.hardware_present = true;
            bt.powered = true;
            bt.controller_name = format!(
                "{} Bluetooth HCI ({:04x}:{:04x})",
                dev.vendor_name(),
                dev.vendor_id,
                dev.device_id
            );
            break;
        }
    }
    serial_println!(
        "[BT] Controller='{}' hw_present={}",
        bt.controller_name,
        bt.hardware_present
    );
}

/// Loads persisted Bluetooth power state and paired device list.
pub fn load_config() {
    if let Ok(bytes) = fs::read_file(BT_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            let mut bt = BT.lock();
            bt.devices.clear();
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim();
                    if key == DRIVER.BLUETOOTH.KEY.POWERED {
                        if let Some(p) = parse_bool_flag(v) {
                            bt.powered = p;
                        }
                    } else if key == DRIVER.BLUETOOTH.KEY.DISCOVERABLE {
                        if let Some(d) = parse_bool_flag(v) {
                            bt.discoverable = d;
                        }
                    } else if key == DRIVER.BLUETOOTH.KEY.DEVICE {
                        let mut parts = v.split('|');
                        if let (Some(name), Some(addr), Some(kind), Some(conn)) =
                            (parts.next(), parts.next(), parts.next(), parts.next())
                        {
                            bt.devices.push(BluetoothDevice {
                                name: String::from(name.trim()),
                                address: String::from(addr.trim()),
                                kind: String::from(kind.trim()),
                                connected: parse_bool_flag(conn).unwrap_or(false),
                            });
                        }
                    }
                }
            }
        }
    }
}

fn save_locked(bt: &BluetoothSnapshot) {
    let mut out = format!(
        "# Artan OS Bluetooth HCI (Phase 13C)\n{}={}\n{}={}\n",
        DRIVER.BLUETOOTH.KEY.POWERED, bt.powered, DRIVER.BLUETOOTH.KEY.DISCOVERABLE, bt.discoverable
    );
    for d in &bt.devices {
        out.push_str(&format!(
            "{}={}|{}|{}|{}\n",
            DRIVER.BLUETOOTH.KEY.DEVICE, d.name, d.address, d.kind, d.connected
        ));
    }
    let _ = fs::write_file(BT_CFG_PATH, out.as_bytes());
}

pub fn snapshot() -> BluetoothSnapshot {
    BT.lock().clone()
}

pub fn set_powered(on: bool) {
    let mut bt = BT.lock();
    bt.powered = on;
    if !on {
        bt.discoverable = false;
        for d in &mut bt.devices {
            d.connected = false;
        }
    }
    save_locked(&bt);
}

#[allow(dead_code)]
pub fn set_discoverable(on: bool) {
    let mut bt = BT.lock();
    if on {
        bt.powered = true;
    }
    bt.discoverable = on;
    save_locked(&bt);
}

/// Pairs/adds a Bluetooth peripheral record into the persistent HCI registry.
pub fn pair_device(name: &str, address: &str, kind: &str) {
    let mut bt = BT.lock();
    bt.powered = true;
    if let Some(existing) = bt.devices.iter_mut().find(|d| d.name == name) {
        existing.connected = true;
    } else {
        bt.devices.push(BluetoothDevice {
            name: String::from(name),
            address: String::from(address),
            kind: String::from(kind),
            connected: true,
        });
    }
    save_locked(&bt);
}
