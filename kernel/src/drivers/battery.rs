//! # Battery & ACPI Power Management Driver (`kernel/src/drivers/battery.rs`)
//!
//! Phase 13D power subsystem probing the ACPI Embedded Controller (`0x66`/`0x62`)
//! and managing system power profiles (`Performance`, `Balanced`, `PowerSaver`)
//! persisted in `/Data/System/power.cfg`.

use alloc::format;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::constants::{matches_any, DRIVER, PATH};
use crate::io::inb;
use crate::{fs, serial_println};

pub const POWER_CFG_PATH: &str = PATH.CFG.POWER;

/// ACPI Embedded Controller Status/Command port.
const ACPI_EC_STATUS_PORT: u16 = 0x66;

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
}

static AC_ONLINE: AtomicBool = AtomicBool::new(true);
static BATTERY_PRESENT: AtomicBool = AtomicBool::new(false);
static EC_DETECTED: AtomicBool = AtomicBool::new(false);
static CHARGE_PERCENT: AtomicU8 = AtomicU8::new(100);
static POWER_PROFILE: AtomicU8 = AtomicU8::new(PowerProfile::Balanced as u8);

/// Probes ACPI EC port `0x66` to detect laptop battery vs desktop/VM AC power source.
pub fn init() {
    let ec_stat = unsafe { inb(ACPI_EC_STATUS_PORT) };
    // `0xFF` indicates floating bus (no EC / desktop or QEMU AC-powered board).
    let ec_ok = ec_stat != 0xFF && (ec_stat & 0x04) == 0;
    EC_DETECTED.store(ec_ok, Ordering::Relaxed);
    BATTERY_PRESENT.store(ec_ok, Ordering::Relaxed);
    AC_ONLINE.store(true, Ordering::Relaxed);
    CHARGE_PERCENT.store(100, Ordering::Relaxed);
    serial_println!(
        "[POWER] ACPI EC={} (status=0x{:02x}) | source={} | charge={}%",
        ec_ok,
        ec_stat,
        if ec_ok { "AC+Battery" } else { "AC Adapter" },
        100
    );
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
    BatterySnapshot {
        ac_online: AC_ONLINE.load(Ordering::Relaxed),
        battery_present: BATTERY_PRESENT.load(Ordering::Relaxed),
        percent: CHARGE_PERCENT.load(Ordering::Relaxed),
        charging: false,
        ec_detected: EC_DETECTED.load(Ordering::Relaxed),
        profile: PowerProfile::from_u8(POWER_PROFILE.load(Ordering::Relaxed)),
    }
}
