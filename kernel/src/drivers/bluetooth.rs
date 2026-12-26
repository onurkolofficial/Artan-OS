//! # Bluetooth HCI Class Subsystem (`kernel/src/drivers/bluetooth.rs`)
//!
//! Kernel Bluetooth class registry and persistent paired-device store (`/Data/System/bluetooth.cfg`).
//! Actual PCI/HCI hardware discovery and controller probing is performed by the isolated
//! Ring 3 system driver `/System/Drivers/bluetooth.artdrv` (`artan.drv.bluetooth`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::constants::{parse_bool_flag, DRIVER, PATH};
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
    pub auto_reconnect: bool,
    pub audio_profile: String,
    pub devices: Vec<BluetoothDevice>,
}

struct BluetoothState {
    owner_pid: Option<u64>,
    snap: BluetoothSnapshot,
}

static BT: IrqSpinLock<BluetoothState> = IrqSpinLock::new(BluetoothState {
    owner_pid: None,
    snap: BluetoothSnapshot {
        controller_name: String::new(),
        hardware_present: false,
        powered: false,
        discoverable: false,
        auto_reconnect: true,
        audio_profile: String::new(),
        devices: Vec::new(),
    },
});

/// Initializes the kernel Bluetooth class registry (hardware probing runs in `bluetooth.artdrv`).
pub fn init() {
    let mut st = BT.lock();
    st.snap.controller_name = String::from(DRIVER.BLUETOOTH.VIRTUAL_CONTROLLER);
    st.snap.audio_profile = String::from("a2dp");
    serial_println!("[BT] Class subsystem ready (awaiting /System/Drivers/bluetooth.artdrv).");
}

/// Registers controller state reported by `/System/Drivers/bluetooth.artdrv`.
pub fn register_artdrv(pid: u64, controller_name: &str, hw_present: bool) {
    let mut st = BT.lock();
    st.owner_pid = Some(pid);
    st.snap.controller_name = String::from(controller_name);
    st.snap.hardware_present = hw_present;
    if hw_present {
        st.snap.powered = true;
    }
    serial_println!(
        "[BT] .artdrv bound (PID={}): Controller='{}' hw_present={}",
        pid,
        st.snap.controller_name,
        hw_present
    );
}

/// Reverts Bluetooth controller state when the owning `.artdrv` driver exits or is unloaded.
pub fn on_driver_exit(pid: u64) {
    let mut st = BT.lock();
    if st.owner_pid == Some(pid) {
        st.owner_pid = None;
        st.snap.hardware_present = false;
        st.snap.controller_name = String::from("Bluetooth driver unloaded");
        serial_println!("[BT] .artdrv unbound (PID={}).", pid);
    }
}

/// Loads persisted Bluetooth power state and paired device list.
pub fn load_config() {
    if let Ok(bytes) = fs::read_file(BT_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            let mut st = BT.lock();
            st.snap.devices.clear();
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim();
                    if key == DRIVER.BLUETOOTH.KEY.POWERED {
                        if let Some(p) = parse_bool_flag(v) {
                            st.snap.powered = p;
                        }
                    } else if key == DRIVER.BLUETOOTH.KEY.DISCOVERABLE {
                        if let Some(d) = parse_bool_flag(v) {
                            st.snap.discoverable = d;
                        }
                    } else if key == DRIVER.BLUETOOTH.KEY.AUTO_RECONNECT {
                        if let Some(ar) = parse_bool_flag(v) {
                            st.snap.auto_reconnect = ar;
                        }
                    } else if key == DRIVER.BLUETOOTH.KEY.AUDIO_PROFILE {
                        let p = v.trim();
                        if !p.is_empty() {
                            st.snap.audio_profile = String::from(p);
                        }
                    } else if key == DRIVER.BLUETOOTH.KEY.DEVICE {
                        let mut parts = v.split('|');
                        if let (Some(name), Some(addr), Some(kind), Some(conn)) =
                            (parts.next(), parts.next(), parts.next(), parts.next())
                        {
                            st.snap.devices.push(BluetoothDevice {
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
    let prof = if bt.audio_profile.is_empty() {
        "a2dp"
    } else {
        bt.audio_profile.as_str()
    };
    let mut out = format!(
        "# Artan OS Bluetooth HCI\n{}={}\n{}={}\n{}={}\n{}={}\n",
        DRIVER.BLUETOOTH.KEY.POWERED,
        bt.powered,
        DRIVER.BLUETOOTH.KEY.DISCOVERABLE,
        bt.discoverable,
        DRIVER.BLUETOOTH.KEY.AUTO_RECONNECT,
        bt.auto_reconnect,
        DRIVER.BLUETOOTH.KEY.AUDIO_PROFILE,
        prof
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
    let mut s = BT.lock().snap.clone();
    if s.audio_profile.is_empty() {
        s.audio_profile = String::from("a2dp");
    }
    s
}

pub fn set_powered(on: bool) {
    let mut st = BT.lock();
    st.snap.powered = on;
    if !on {
        st.snap.discoverable = false;
        for d in &mut st.snap.devices {
            d.connected = false;
        }
    }
    save_locked(&st.snap);
}

pub fn set_discoverable(on: bool) {
    let mut st = BT.lock();
    if on {
        st.snap.powered = true;
    }
    st.snap.discoverable = on;
    save_locked(&st.snap);
}

/// Pairs/adds a Bluetooth peripheral record into the persistent HCI registry.
pub fn pair_device(name: &str, address: &str, kind: &str) {
    let mut st = BT.lock();
    st.snap.powered = true;
    if let Some(existing) = st.snap.devices.iter_mut().find(|d| d.name == name) {
        existing.connected = true;
    } else {
        st.snap.devices.push(BluetoothDevice {
            name: String::from(name),
            address: String::from(address),
            kind: String::from(kind),
            connected: true,
        });
    }
    save_locked(&st.snap);
}

/// Toggles automatic reconnection for previously paired Bluetooth peripherals.
pub fn set_auto_reconnect(on: bool) {
    let mut st = BT.lock();
    st.snap.auto_reconnect = on;
    save_locked(&st.snap);
}

/// Selects the active Bluetooth audio profile (`"a2dp"` or `"hfp"`).
pub fn set_audio_profile(profile: &str) {
    let norm = match profile.trim().to_ascii_lowercase().as_str() {
        "hfp" | "handsfree" => "hfp",
        _ => "a2dp",
    };
    let mut st = BT.lock();
    st.snap.audio_profile = String::from(norm);
    save_locked(&st.snap);
}

/// Removes all paired peripherals from the persistent Bluetooth HCI registry.
pub fn clear_devices() {
    let mut st = BT.lock();
    st.snap.devices.clear();
    save_locked(&st.snap);
}
