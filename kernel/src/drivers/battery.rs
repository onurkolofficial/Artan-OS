//! # Battery & Power Management Class Subsystem (`kernel/src/drivers/battery.rs`)
//!
//! Kernel power policy store (`/Data/System/power.cfg`: `Performance`, `Balanced`, `PowerSaver`)
//! and live telemetry surface populated by the isolated Ring 3 ACPI Embedded Controller driver
//! `/System/Drivers/battery.artdrv` (`artan.drv.battery`).

use alloc::format;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

use crate::constants::{matches_any, DRIVER, PATH};
use crate::{fs, serial_println};

pub const POWER_CFG_PATH: &str = PATH.CFG.POWER;

/// Selectable system power & thermal management profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PowerProfile {
    Performance = 0,
    Balanced = 1,
    PowerSaver = 2,
}

impl PowerProfile {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Performance => DRIVER.POWER.PROFILE.PERFORMANCE,
            Self::Balanced => DRIVER.POWER.PROFILE.BALANCED,
            Self::PowerSaver => DRIVER.POWER.PROFILE.POWER_SAVER,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Performance => DRIVER.POWER.PROFILE.PERFORMANCE_LABEL,
            Self::Balanced => DRIVER.POWER.PROFILE.BALANCED_LABEL,
            Self::PowerSaver => DRIVER.POWER.PROFILE.POWER_SAVER_LABEL,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        if matches_any(s, DRIVER.POWER.PROFILE.PERFORMANCE_ALIASES) {
            Some(Self::Performance)
        } else if matches_any(s, DRIVER.POWER.PROFILE.BALANCED_ALIASES) {
            Some(Self::Balanced)
        } else if matches_any(s, DRIVER.POWER.PROFILE.POWER_SAVER_ALIASES) {
            Some(Self::PowerSaver)
        } else {
            None
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Performance,
            2 => Self::PowerSaver,
            _ => Self::Balanced,
        }
    }
}

#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub struct BatterySnapshot {
    pub ac_online: bool,
    pub battery_present: bool,
    pub percent: u8,
    pub charging: bool,
    pub ec_detected: bool,
    pub profile: PowerProfile,
    pub design_cap_mwh: u32,
    pub remaining_cap_mwh: u32,
    pub voltage_mv: u32,
    pub rate_mw: u32,
    pub temp_decic: Option<i32>,
    pub acpi_tables: usize,
    pub acpi_devices: usize,
    pub thermal_zones: usize,
    pub has_aml_battery: bool,
}

static OWNER_PID: AtomicU64 = AtomicU64::new(0);
static AC_ONLINE: AtomicBool = AtomicBool::new(true);
static BATTERY_PRESENT: AtomicBool = AtomicBool::new(false);
static CHARGING: AtomicBool = AtomicBool::new(false);
static EC_DETECTED: AtomicBool = AtomicBool::new(false);
static CHARGE_PERCENT: AtomicU8 = AtomicU8::new(100);
static POWER_PROFILE: AtomicU8 = AtomicU8::new(PowerProfile::Balanced as u8);

/// Initializes the kernel power class registry (ACPI EC `0x66` probing runs in `battery.artdrv`).
pub fn init() {
    AC_ONLINE.store(true, Ordering::Relaxed);
    BATTERY_PRESENT.store(false, Ordering::Relaxed);
    EC_DETECTED.store(false, Ordering::Relaxed);
    CHARGE_PERCENT.store(100, Ordering::Relaxed);
    serial_println!("[POWER] Class subsystem ready (awaiting /System/Drivers/battery.artdrv).");
}

/// Updates live battery/AC telemetry reported by `/System/Drivers/battery.artdrv`.
pub fn update_from_artdrv(
    pid: u64,
    ec_detected: bool,
    battery_present: bool,
    ac_online: bool,
    charging: bool,
    percent: u8,
    ec_stat: u8,
) {
    let first_bind = OWNER_PID.swap(pid, Ordering::AcqRel) != pid;
    EC_DETECTED.store(ec_detected, Ordering::Relaxed);
    BATTERY_PRESENT.store(battery_present, Ordering::Relaxed);
    AC_ONLINE.store(ac_online, Ordering::Relaxed);
    CHARGING.store(charging, Ordering::Relaxed);
    CHARGE_PERCENT.store(percent.min(100), Ordering::Relaxed);
    if first_bind {
        serial_println!(
            "[POWER] .artdrv bound (PID={}): ACPI EC={} (status=0x{:02x}) | source={} | charge={}%",
            pid,
            ec_detected,
            ec_stat,
            if battery_present { "AC+Battery" } else { "AC Adapter" },
            percent.min(100)
        );
    }
}

/// Resets EC ownership when `battery.artdrv` exits or is unloaded.
pub fn on_driver_exit(pid: u64) {
    if OWNER_PID.compare_exchange(pid, 0, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
        EC_DETECTED.store(false, Ordering::Relaxed);
        BATTERY_PRESENT.store(false, Ordering::Relaxed);
        serial_println!("[POWER] .artdrv unbound (PID={}).", pid);
    }
}

/// Loads persisted power profile from `/Data/System/power.cfg`.
pub fn load_config() {
    if let Ok(bytes) = fs::read_file(POWER_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    if k.trim() == DRIVER.POWER.KEY.PROFILE {
                        if let Some(p) = PowerProfile::from_str(v) {
                            POWER_PROFILE.store(p as u8, Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    }
}

pub fn set_profile(p: PowerProfile) {
    POWER_PROFILE.store(p as u8, Ordering::Relaxed);
    let body = format!(
        "# Artan OS Power Management (Phase 13D)\n{}={}\n",
        DRIVER.POWER.KEY.PROFILE,
        p.slug()
    );
    let _ = fs::write_file(POWER_CFG_PATH, body.as_bytes());
    crate::ui::request_redraw();
    serial_println!("[POWER] Profile switched -> {}", p.label());
}

/// Lock-free check returning `true` when Power Saver mode is currently active.
#[inline]
pub fn is_power_saver() -> bool {
    POWER_PROFILE.load(Ordering::Relaxed) == PowerProfile::PowerSaver as u8
}

pub fn snapshot() -> BatterySnapshot {
    let aml = crate::drivers::acpi_aml::snapshot();
    let ac = aml
        .ac_online
        .unwrap_or_else(|| AC_ONLINE.load(Ordering::Relaxed));
    let bat_present = BATTERY_PRESENT.load(Ordering::Relaxed) || aml.has_aml_battery;
    let pct = aml
        .battery_pct
        .unwrap_or_else(|| CHARGE_PERCENT.load(Ordering::Relaxed));
    let chg = aml
        .battery_charging
        .unwrap_or_else(|| CHARGING.load(Ordering::Relaxed));
    let ec = EC_DETECTED.load(Ordering::Relaxed) || aml.ec_responding || aml.has_aml_ec;
    BatterySnapshot {
        ac_online: ac,
        battery_present: bat_present,
        percent: pct,
        charging: chg,
        ec_detected: ec,
        profile: PowerProfile::from_u8(POWER_PROFILE.load(Ordering::Relaxed)),
        design_cap_mwh: aml.design_cap_mwh,
        remaining_cap_mwh: aml.remaining_cap_mwh,
        voltage_mv: aml.voltage_mv,
        rate_mw: aml.rate_mw,
        temp_decic: aml.primary_temp_decic,
        acpi_tables: aml.tables.len(),
        acpi_devices: aml.devices.len(),
        thermal_zones: aml.thermal_zones.len(),
        has_aml_battery: aml.has_aml_battery,
    }
}
