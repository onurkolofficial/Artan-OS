//! # MC146818 CMOS Real-Time Clock Driver (`kernel/src/drivers/rtc.rs`)
//!
//! Reads hardware wall-clock date and time from the standard `x86_64` CMOS/RTC
//! I/O ports (`0x70` index, `0x71` data) and maintains a fast zero-I/O monotonic
//! wall-clock anchor interpolated via the `100 Hz` PIT timer.
//!
//! ## Features
//! - **Lockless Double-Read Stabilization:** Waits for `UIP == 0` (`Status Reg A`
//!   bit 7) and verifies two consecutive identical register snapshots so rollover
//!   glitches at `:59 -> :00` never occur.
//! - **BCD / Binary & 12h / 24h Support:** Inspects `Status Reg B` (`0x0B`) to
//!   decode both BCD and binary registers as well as 12-hour PM (`0x80`) modes,
//!   plus ACPI Century register `0x32`.
//! - **Proleptic Gregorian Calendar Math:** Exact leap-year-aware conversion
//!   between civil dates and Unix epoch seconds (`i64`), supporting arbitrary
//!   minute-granularity timezone offsets (default `+180` mins = `UTC+03:00`).

use core::sync::atomic::{AtomicI16, AtomicI64, AtomicU64, Ordering};

pub use artan_shared::RtcDateTime;

use crate::drivers::timer::{self, TIMER_HZ};
use crate::io::{inb, outb};

/// CMOS RAM index register (`bit 7` = NMI disable, `bits 0..6` = register address).
const CMOS_ADDR_PORT: u16 = 0x70;
/// CMOS RAM data read/write port.
const CMOS_DATA_PORT: u16 = 0x71;

/// MC146818 RTC register indices.
const RTC_REG_SECONDS: u8 = 0x00;
const RTC_REG_MINUTES: u8 = 0x02;
const RTC_REG_HOURS: u8 = 0x04;
const RTC_REG_DAY: u8 = 0x07;
const RTC_REG_MONTH: u8 = 0x08;
const RTC_REG_YEAR: u8 = 0x09;
const RTC_REG_STATUS_A: u8 = 0x0A;
const RTC_REG_STATUS_B: u8 = 0x0B;
const RTC_REG_CENTURY: u8 = 0x32;

/// Default timezone offset in minutes (`+180` = `UTC+03:00` Türkiye Time).
pub const DEFAULT_TZ_OFFSET_MINS: i16 = 180;

/// Anchored UTC Unix timestamp (seconds since `1970-01-01 00:00:00 UTC`) read at `SYNC_TICKS`.
static BASE_UTC_EPOCH_SECS: AtomicI64 = AtomicI64::new(1_767_225_600); // 2026-01-01 fallback
static SYNC_PIT_TICKS: AtomicU64 = AtomicU64::new(0);
/// Active timezone offset east of UTC in minutes (`-720 ..= +840`).
static TZ_OFFSET_MINS: AtomicI16 = AtomicI16::new(DEFAULT_TZ_OFFSET_MINS);

/// Raw register snapshot captured in a single pass from CMOS RAM.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RawCmosSnapshot {
    sec: u8,
    min: u8,
    hour: u8,
    day: u8,
    month: u8,
    year: u8,
    century: u8,
    reg_b: u8,
}

#[inline]
unsafe fn read_cmos_reg(reg: u8) -> u8 {
    // Keep bit 7 (`NMI_DISABLE`) clear while selecting register `reg`.
    outb(CMOS_ADDR_PORT, reg & 0x7F);
    inb(CMOS_DATA_PORT)
}

#[inline]
fn is_update_in_progress() -> bool {
    unsafe { (read_cmos_reg(RTC_REG_STATUS_A) & 0x80) != 0 }
}

fn read_raw_snapshot() -> RawCmosSnapshot {
    for _ in 0..100_000 {
        if !is_update_in_progress() {
            break;
        }
        core::hint::spin_loop();
    }
    unsafe {
        RawCmosSnapshot {
            sec: read_cmos_reg(RTC_REG_SECONDS),
            min: read_cmos_reg(RTC_REG_MINUTES),
            hour: read_cmos_reg(RTC_REG_HOURS),
            day: read_cmos_reg(RTC_REG_DAY),
            month: read_cmos_reg(RTC_REG_MONTH),
            year: read_cmos_reg(RTC_REG_YEAR),
            century: read_cmos_reg(RTC_REG_CENTURY),
            reg_b: read_cmos_reg(RTC_REG_STATUS_B),
        }
    }
}

#[inline]
fn bcd_to_bin(val: u8) -> u8 {
    (val & 0x0F) + ((val >> 4) * 10)
}

/// Reads and stabilizes the current UTC timestamp directly from CMOS hardware ports.
pub fn read_hardware_utc() -> RtcDateTime {
    let mut prev = read_raw_snapshot();
    for _ in 0..8 {
        let next = read_raw_snapshot();
        if next == prev {
            prev = next;
            break;
        }
        prev = next;
    }

    let is_binary = (prev.reg_b & 0x04) != 0;
    let is_24h = (prev.reg_b & 0x02) != 0;
    let pm_bit = (prev.hour & 0x80) != 0;
    let raw_hour_masked = prev.hour & 0x7F;

    let conv = |v: u8| -> u8 { if is_binary { v } else { bcd_to_bin(v) } };

    let second = conv(prev.sec).min(59);
    let minute = conv(prev.min).min(59);
    let mut hour = conv(raw_hour_masked);
    if !is_24h {
        if pm_bit {
            if hour < 12 {
                hour += 12;
            }
        } else if hour == 12 {
            hour = 0;
        }
    }
    hour = hour.min(23);

    let day = conv(prev.day).clamp(1, 31);
    let month = conv(prev.month).clamp(1, 12);
    let yr2 = conv(prev.year).min(99) as u16;
    let cent_raw = conv(prev.century) as u16;
    let century = if (19..=22).contains(&cent_raw) {
        cent_raw
    } else {
        20
    };
    let year = century * 100 + yr2;

    let epoch = civil_to_epoch_secs(year, month, day, hour, minute, second);
    let mut utc = epoch_secs_to_datetime(epoch, 0);
    utc.tz_offset_mins = 0;
    utc
}

/// Synchronizes the kernel's monotonic wall-clock anchor with the hardware CMOS RTC.
pub fn init() -> RtcDateTime {
    let hw_utc = read_hardware_utc();
    let ticks_now = timer::ticks();
    let utc_secs = civil_to_epoch_secs(
        hw_utc.year,
        hw_utc.month,
        hw_utc.day,
        hw_utc.hour,
        hw_utc.minute,
        hw_utc.second,
    );
    BASE_UTC_EPOCH_SECS.store(utc_secs, Ordering::Relaxed);
    SYNC_PIT_TICKS.store(ticks_now, Ordering::Relaxed);
    now_local()
}

/// Returns the active timezone offset in minutes east of UTC.
#[inline]
pub fn timezone_offset_mins() -> i16 {
    TZ_OFFSET_MINS.load(Ordering::Relaxed)
}

/// Sets the active timezone offset in minutes (`-720 ..= +840`, i.e., `UTC-12:00 .. UTC+14:00`).
pub fn set_timezone_offset_mins(mins: i16) {
    TZ_OFFSET_MINS.store(mins.clamp(-720, 840), Ordering::Relaxed);
}

/// Returns the current UTC Unix timestamp in seconds (zero I/O port accesses).
#[inline]
pub fn now_utc_epoch_secs() -> i64 {
    let base_secs = BASE_UTC_EPOCH_SECS.load(Ordering::Relaxed);
    let base_ticks = SYNC_PIT_TICKS.load(Ordering::Relaxed);
    let elapsed_secs = (timer::ticks().saturating_sub(base_ticks) / TIMER_HZ) as i64;
    base_secs + elapsed_secs
}

/// Returns the current local `RtcDateTime` adjusted by the active timezone offset (zero I/O port accesses).
#[inline]
pub fn now_local() -> RtcDateTime {
    let tz = timezone_offset_mins();
    let utc_secs = now_utc_epoch_secs();
    epoch_secs_to_datetime(utc_secs + (tz as i64) * 60, tz)
}

/// Returns the Turkish day-of-week name (`1=Pazartesi .. 7=Pazar`).
pub fn weekday_name_tr(weekday: u8) -> &'static str {
    match weekday {
        1 => "Pazartesi",
        2 => "Sali",
        3 => "Carsamba",
        4 => "Persembe",
        5 => "Cuma",
        6 => "Cumartesi",
        7 => "Pazar",
        _ => "Bilinmiyor",
    }
}

/// Returns the short 3-letter Turkish weekday (`Pzt`, `Sal`, `Car`, `Per`, `Cum`, `Cmt`, `Paz`).
pub fn weekday_short_tr(weekday: u8) -> &'static str {
    match weekday {
        1 => "Pzt",
        2 => "Sal",
        3 => "Car",
        4 => "Per",
        5 => "Cum",
        6 => "Cmt",
        7 => "Paz",
        _ => "---",
    }
}

/// Converts a proleptic Gregorian civil timestamp into Unix epoch seconds (`1970-01-01T00:00:00Z = 0`).
///
/// Uses Howard Hinnant's exact 400-year era civil-from-days / days-from-civil formulation.
pub fn civil_to_epoch_secs(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> i64 {
    let mut y = year as i64;
    let m = month as i64;
    let d = day as i64;
    if m <= 2 {
        y -= 1;
    }
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m_prime = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * m_prime + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    days * 86_400 + (hour as i64) * 3_600 + (minute as i64) * 60 + (second as i64)
}

/// Converts shifted epoch seconds back into a civil `RtcDateTime` with ISO weekday (`1..=7`).
pub fn epoch_secs_to_datetime(shifted_epoch_secs: i64, tz_offset_mins: i16) -> RtcDateTime {
    let days = shifted_epoch_secs.div_euclid(86_400);
    let secs_of_day = shifted_epoch_secs.rem_euclid(86_400) as u32;

    let hour = (secs_of_day / 3_600) as u8;
    let minute = ((secs_of_day % 3_600) / 60) as u8;
    let second = (secs_of_day % 60) as u8;

    // 1970-01-01 (`days == 0`) was a Thursday (`4` in ISO-8601 `1=Mon .. 7=Sun`).
    let weekday = ((days + 3).rem_euclid(7) + 1) as u8;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365; // [0, 399]
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    if m <= 2 {
        y += 1;
    }

    RtcDateTime {
        year: y.clamp(1970, 9999) as u16,
        month: m as u8,
        day: d as u8,
        hour,
        minute,
        second,
        weekday,
        tz_offset_mins,
        _pad: 0,
    }
}
