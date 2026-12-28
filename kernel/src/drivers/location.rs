//! # Artan OS GPS / GNSS & Location Access Subsystem (`kernel/src/drivers/location.rs`)
//!
//! Pure-integer (`#![no_std]` + `alloc`, zero floats) GPS/GNSS receiver manager,
//! NMEA-0183 (`$GPGGA`/`$GNGGA` & `$GPRMC`/`$GNRMC`) sentence parser, regional
//! coordinate presets, and per-application location permission store persisted
//! in `/Data/System/location.cfg`.
//!
//! ## Privacy Guarantees
//! - Location Services starts **OFF (`false`)** by default.
//! - Every Ring 3 query via `SYS_LOCATION_OP (57)` enforces both the master
//!   Location toggle and the calling `.artapp`'s per-app permission rule.
//! - Lock-free `is_enabled()` and `is_actively_used()` power the live Location
//!   indicator in the Quick Settings panel status capsule.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use artan_shared::LocationFix;

use crate::constants::parse_bool_flag;
use crate::drivers::{rtc, timer};
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const LOCATION_CFG_PATH: &str = "/Data/System/location.cfg";

const ACTIVE_PULSE_TICKS: u64 = 500; // 5 seconds @ 100 Hz

/// Selectable Location Accuracy / Power Modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum LocationMode {
    /// GNSS (GPS/GLONASS/Galileo) + Network Assisted (~5 m accuracy).
    HighAccuracy = 0,
    /// Network / Wi-Fi Assisted only (~80 m accuracy).
    BatterySaving = 1,
    /// Hardware GPS/GNSS Receiver Only (~12 m accuracy).
    DeviceOnly = 2,
}

impl LocationMode {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::HighAccuracy => "high",
            Self::BatterySaving => "battery",
            Self::DeviceOnly => "gps",
        }
    }

    pub const fn as_u32(self) -> u32 {
        self as u32
    }

    pub const fn default_accuracy_m(self) -> u32 {
        match self {
            Self::HighAccuracy => 5,
            Self::BatterySaving => 80,
            Self::DeviceOnly => 12,
        }
    }

    pub fn from_str(raw: &str) -> Option<Self> {
        let s = raw.trim().to_ascii_lowercase();
        match s.as_str() {
            "high" | "high_accuracy" | "accurate" | "0" => Some(Self::HighAccuracy),
            "battery" | "battery_saving" | "saver" | "network" | "1" => Some(Self::BatterySaving),
            "gps" | "device" | "device_only" | "gnss" | "2" => Some(Self::DeviceOnly),
            _ => None,
        }
    }
}

/// Complete live snapshot of the kernel GPS / GNSS & Location Services state.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct LocationSnapshot {
    pub enabled: bool,
    pub has_fix: bool,
    pub mode: LocationMode,
    pub preset: String,
    pub lat_e6: i32,
    pub lon_e6: i32,
    pub alt_dm: i32,
    pub accuracy_m: u32,
    pub satellites: u32,
    pub hdop_x10: u32,
    pub timestamp_utc: i64,
    pub hw_gnss: bool,
    pub provider_name: String,
    pub last_access_app: String,
    pub last_nmea: String,
}

struct LocationState {
    enabled: bool,
    has_fix: bool,
    mode: LocationMode,
    preset: String,
    base_lat_e6: i32,
    base_lon_e6: i32,
    lat_e6: i32,
    lon_e6: i32,
    alt_dm: i32,
    accuracy_m: u32,
    satellites: u32,
    hdop_x10: u32,
    timestamp_utc: i64,
    hw_gnss: bool,
    provider_name: String,
    last_access_app: String,
    last_nmea: String,
    blocked_apps: Vec<String>,
}

impl LocationState {
    const fn new() -> Self {
        Self {
            enabled: false,
            has_fix: false,
            mode: LocationMode::HighAccuracy,
            preset: String::new(),
            base_lat_e6: 41_008_200, // Istanbul, Türkiye (41.008200° N)
            base_lon_e6: 28_978_400, // 28.978400° E
            lat_e6: 41_008_200,
            lon_e6: 28_978_400,
            alt_dm: 400, // 40.0 m
            accuracy_m: 5,
            satellites: 10,
            hdop_x10: 9,
            timestamp_utc: 0,
            hw_gnss: false,
            provider_name: String::new(),
            last_access_app: String::new(),
            last_nmea: String::new(),
            blocked_apps: Vec::new(),
        }
    }

    fn to_snapshot(&self) -> LocationSnapshot {
        LocationSnapshot {
            enabled: self.enabled,
            has_fix: self.enabled && self.has_fix,
            mode: self.mode,
            preset: if self.preset.is_empty() {
                String::from("istanbul")
            } else {
                self.preset.clone()
            },
            lat_e6: self.lat_e6,
            lon_e6: self.lon_e6,
            alt_dm: self.alt_dm,
            accuracy_m: self.accuracy_m,
            satellites: if self.enabled { self.satellites } else { 0 },
            hdop_x10: self.hdop_x10,
            timestamp_utc: self.timestamp_utc,
            hw_gnss: self.hw_gnss,
            provider_name: if self.provider_name.is_empty() {
                String::from("Artan GNSS / NMEA-0183 Receiver")
            } else {
                self.provider_name.clone()
            },
            last_access_app: self.last_access_app.clone(),
            last_nmea: self.last_nmea.clone(),
        }
    }

    fn to_fix(&self, include_coords: bool) -> LocationFix {
        if include_coords && self.enabled && self.has_fix {
            LocationFix {
                enabled: 1,
                has_fix: 1,
                mode: self.mode.as_u32(),
                satellites: self.satellites,
                lat_e6: self.lat_e6,
                lon_e6: self.lon_e6,
                alt_dm: self.alt_dm,
                accuracy_m: self.accuracy_m,
                hdop_x10: self.hdop_x10,
                _pad: 0,
                timestamp_utc: self.timestamp_utc,
            }
        } else {
            LocationFix {
                enabled: if self.enabled { 1 } else { 0 },
                has_fix: 0,
                mode: self.mode.as_u32(),
                satellites: 0,
                lat_e6: 0,
                lon_e6: 0,
                alt_dm: 0,
                accuracy_m: 0,
                hdop_x10: 0,
                _pad: 0,
                timestamp_utc: 0,
            }
        }
    }
}

static LOCATION: IrqSpinLock<LocationState> = IrqSpinLock::new(LocationState::new());
static LOCATION_ENABLED_FAST: AtomicBool = AtomicBool::new(false);
static LOCATION_LAST_ACCESS_TICK: AtomicU64 = AtomicU64::new(0);

/// Lock-free check used by `shell_svc` to display the Location icon in the Quick Settings capsule.
#[inline]
pub fn is_enabled() -> bool {
    LOCATION_ENABLED_FAST.load(Ordering::Acquire)
}

/// Lock-free check returning `true` when an application queried GPS within the last 5 seconds.
#[inline]
pub fn is_actively_used() -> bool {
    if !is_enabled() {
        return false;
    }
    let last = LOCATION_LAST_ACCESS_TICK.load(Ordering::Acquire);
    last > 0 && timer::ticks().saturating_sub(last) <= ACTIVE_PULSE_TICKS
}

/// Initializes the kernel GPS/GNSS & Location Services subsystem.
pub fn init() {
    {
        let mut st = LOCATION.lock();
        st.preset = String::from("istanbul");
        st.provider_name = String::from("Artan GNSS / NMEA-0183 Receiver (Virtual/Serial)");
        st.timestamp_utc = rtc::now_utc_epoch_secs();
    }
    serial_println!("[GPS] Location & GNSS subsystem ready (NMEA-0183, enabled=false).");
}

fn save_config_snapshot(
    enabled: bool,
    mode: LocationMode,
    preset: &str,
    lat_e6: i32,
    lon_e6: i32,
    alt_dm: i32,
    blocked: &[String],
) {
    let mut out = format!(
        "# Artan OS GPS & Location Services Config\nenabled={}\nmode={}\npreset={}\nlat_e6={}\nlon_e6={}\nalt_dm={}\n",
        enabled,
        mode.slug(),
        if preset.is_empty() { "istanbul" } else { preset },
        lat_e6,
        lon_e6,
        alt_dm
    );
    for id in blocked {
        out.push_str("app_block=");
        out.push_str(id);
        out.push('\n');
    }
    crate::security::with_system_write(|| {
        let _ = fs::write_file(LOCATION_CFG_PATH, out.as_bytes());
        let _ = fs::sync();
    });
}

fn persist_current() {
    let (en, mode, preset, lat, lon, alt, blocked) = {
        let st = LOCATION.lock();
        (
            st.enabled,
            st.mode,
            st.preset.clone(),
            st.base_lat_e6,
            st.base_lon_e6,
            st.alt_dm,
            st.blocked_apps.clone(),
        )
    };
    save_config_snapshot(en, mode, &preset, lat, lon, alt, &blocked);
}

/// Loads persisted Location Services settings and per-app block list from `/Data/System/location.cfg`.
pub fn load_config() {
    let mut enabled_loaded = false;
    let mut blocked_cnt = 0usize;
    if let Ok(bytes) = fs::read_file(LOCATION_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            let mut st = LOCATION.lock();
            st.blocked_apps.clear();
            for line in text.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = t.split_once('=') {
                    let key = k.trim();
                    let val = v.trim();
                    match key {
                        "enabled" => {
                            if let Some(b) = parse_bool_flag(val) {
                                st.enabled = b;
                                st.has_fix = b;
                                enabled_loaded = b;
                            }
                        }
                        "mode" => {
                            if let Some(m) = LocationMode::from_str(val) {
                                st.mode = m;
                                st.accuracy_m = m.default_accuracy_m();
                            }
                        }
                        "preset" => {
                            if !val.is_empty() {
                                st.preset = String::from(val);
                            }
                        }
                        "lat_e6" => {
                            if let Ok(n) = val.parse::<i32>() {
                                let c = n.clamp(-90_000_000, 90_000_000);
                                st.base_lat_e6 = c;
                                st.lat_e6 = c;
                            }
                        }
                        "lon_e6" => {
                            if let Ok(n) = val.parse::<i32>() {
                                let c = n.clamp(-180_000_000, 180_000_000);
                                st.base_lon_e6 = c;
                                st.lon_e6 = c;
                            }
                        }
                        "alt_dm" => {
                            if let Ok(n) = val.parse::<i32>() {
                                st.alt_dm = n.clamp(-5_000, 90_000);
                            }
                        }
                        "app_block" => {
                            let id = val.to_ascii_lowercase();
                            if !id.is_empty() && !st.blocked_apps.iter().any(|b| b == &id) {
                                st.blocked_apps.push(id);
                            }
                        }
                        _ => {}
                    }
                }
            }
            if st.enabled {
                st.timestamp_utc = rtc::now_utc_epoch_secs();
            }
            blocked_cnt = st.blocked_apps.len();
        }
    }
    LOCATION_ENABLED_FAST.store(enabled_loaded, Ordering::Release);
    serial_println!(
        "[GPS] Config loaded: enabled={} blocked_apps={}.",
        enabled_loaded,
        blocked_cnt
    );
}

/// Returns a full read-only snapshot of Location Services telemetry.
pub fn snapshot() -> LocationSnapshot {
    LOCATION.lock().to_snapshot()
}

/// Enables or disables system Location Services, persisting config and updating the panel capsule immediately.
pub fn set_enabled(on: bool) {
    {
        let mut st = LOCATION.lock();
        st.enabled = on;
        st.has_fix = on;
        if on {
            st.timestamp_utc = rtc::now_utc_epoch_secs();
            st.accuracy_m = st.mode.default_accuracy_m();
        }
    }
    LOCATION_ENABLED_FAST.store(on, Ordering::Release);
    if !on {
        LOCATION_LAST_ACCESS_TICK.store(0, Ordering::Release);
    }
    persist_current();
    crate::ui::shell_svc::notify_panel_state_changed();
    crate::ui::request_redraw();
    serial_println!("[GPS] Location Services -> {}.", if on { "ON" } else { "OFF" });
}

/// Updates the Location Accuracy mode (`HighAccuracy` / `BatterySaving` / `DeviceOnly`).
pub fn set_mode(mode: LocationMode) {
    {
        let mut st = LOCATION.lock();
        st.mode = mode;
        st.accuracy_m = mode.default_accuracy_m();
        st.hdop_x10 = match mode {
            LocationMode::HighAccuracy => 9,
            LocationMode::DeviceOnly => 13,
            LocationMode::BatterySaving => 42,
        };
    }
    persist_current();
    crate::ui::shell_svc::notify_panel_state_changed();
    crate::ui::request_redraw();
}

/// Refreshes the GNSS fix timestamp and applies realistic microdegree jitter (~±1 m).
pub fn refresh_fix() -> LocationSnapshot {
    let ticks = timer::ticks();
    let now_utc = rtc::now_utc_epoch_secs();
    let snap = {
        let mut st = LOCATION.lock();
        if st.enabled {
            let d_lat = ((ticks.wrapping_mul(37) % 25) as i32) - 12;
            let d_lon = ((ticks.wrapping_mul(53) % 25) as i32) - 12;
            st.lat_e6 = (st.base_lat_e6 + d_lat).clamp(-90_000_000, 90_000_000);
            st.lon_e6 = (st.base_lon_e6 + d_lon).clamp(-180_000_000, 180_000_000);
            st.has_fix = true;
            st.timestamp_utc = now_utc;
        }
        st.to_snapshot()
    };
    crate::ui::shell_svc::notify_panel_state_changed();
    snap
}

/// Selects a built-in regional test coordinate preset (useful inside VMs without hardware GNSS).
pub fn apply_preset(slug_raw: &str) -> bool {
    let s = slug_raw.trim().to_ascii_lowercase();
    let preset_data: Option<(&'static str, i32, i32, i32, u32)> = match s.as_str() {
        "istanbul" => Some(("istanbul", 41_008_200, 28_978_400, 400, 10)),
        "ankara" => Some(("ankara", 39_933_400, 32_859_700, 8_900, 9)),
        "izmir" => Some(("izmir", 38_423_700, 27_142_800, 250, 9)),
        "london" => Some(("london", 51_507_400, -127_800, 110, 8)),
        "newyork" | "ny" => Some(("newyork", 40_712_800, -74_006_000, 100, 11)),
        "tokyo" => Some(("tokyo", 35_676_200, 139_650_300, 400, 12)),
        _ => None,
    };
    let Some((canon, lat, lon, alt, sats)) = preset_data else {
        return false;
    };
    {
        let mut st = LOCATION.lock();
        st.preset = String::from(canon);
        st.base_lat_e6 = lat;
        st.base_lon_e6 = lon;
        st.lat_e6 = lat;
        st.lon_e6 = lon;
        st.alt_dm = alt;
        st.satellites = sats;
        if st.enabled {
            st.has_fix = true;
            st.timestamp_utc = rtc::now_utc_epoch_secs();
        }
    }
    persist_current();
    crate::ui::shell_svc::notify_panel_state_changed();
    true
}

/// Returns `true` if `app_id` is currently allowed to access GPS/Location data.
#[allow(dead_code)]
pub fn is_app_allowed(app_id: &str) -> bool {
    let clean = app_id.trim();
    if clean.is_empty() {
        return true;
    }
    let st = LOCATION.lock();
    !st.blocked_apps
        .iter()
        .any(|b| b.eq_ignore_ascii_case(clean))
}

/// Grants (`allow = true`) or revokes (`allow = false`) location access for `app_id` and persists.
pub fn set_app_allowed(app_id: &str, allow: bool) -> Result<(), &'static str> {
    let clean = app_id.trim().to_ascii_lowercase();
    if clean.is_empty() || clean.contains('=') || clean.contains('\n') {
        return Err("Invalid application ID");
    }
    {
        let mut st = LOCATION.lock();
        if allow {
            st.blocked_apps.retain(|b| !b.eq_ignore_ascii_case(&clean));
        } else if !st.blocked_apps.iter().any(|b| b.eq_ignore_ascii_case(&clean)) {
            st.blocked_apps.push(clean.clone());
        }
    }
    persist_current();
    serial_println!("[GPS] Location policy '{}' -> allow={}.", clean, allow);
    Ok(())
}

/// Returns a sorted snapshot of all application IDs blocked from accessing Location Services.
pub fn blocked_apps_snapshot() -> Vec<String> {
    let mut list = LOCATION.lock().blocked_apps.clone();
    list.sort();
    list
}

/// Clears all per-app location blocks (re-allowing all apps when master Location is ON).
pub fn reset_app_policies() {
    {
        LOCATION.lock().blocked_apps.clear();
    }
    persist_current();
    serial_println!("[GPS] Reset all per-app location permissions (all allowed).");
}

/// Enforces master toggle + per-app permission and returns the live `LocationFix` for `app_id`.
pub fn query_fix_for_app(app_id: &str, do_refresh: bool) -> Result<LocationFix, &'static str> {
    let clean = app_id.trim();
    let now_tick = timer::ticks();
    let now_utc = rtc::now_utc_epoch_secs();
    let fix = {
        let mut st = LOCATION.lock();
        if !st.enabled {
            return Err("Location Services disabled");
        }
        if !clean.is_empty()
            && st
                .blocked_apps
                .iter()
                .any(|b| b.eq_ignore_ascii_case(clean))
        {
            return Err("Location permission denied for application");
        }
        if do_refresh {
            let d_lat = ((now_tick.wrapping_mul(37) % 25) as i32) - 12;
            let d_lon = ((now_tick.wrapping_mul(53) % 25) as i32) - 12;
            st.lat_e6 = (st.base_lat_e6 + d_lat).clamp(-90_000_000, 90_000_000);
            st.lon_e6 = (st.base_lon_e6 + d_lon).clamp(-180_000_000, 180_000_000);
            st.timestamp_utc = now_utc;
        }
        if !clean.is_empty() {
            st.last_access_app = String::from(clean);
        }
        st.has_fix = true;
        st.to_fix(true)
    };
    LOCATION_LAST_ACCESS_TICK.store(now_tick.max(1), Ordering::Release);
    crate::ui::shell_svc::notify_panel_state_changed();
    Ok(fix)
}

/// Returns status (`enabled`, `mode`) for `app_id` without exposing coordinates unless permitted.
pub fn status_for_app(app_id: &str) -> LocationFix {
    let clean = app_id.trim();
    let st = LOCATION.lock();
    let permitted = st.enabled
        && (clean.is_empty()
            || !st
                .blocked_apps
                .iter()
                .any(|b| b.eq_ignore_ascii_case(clean)));
    st.to_fix(permitted)
}

/// Pure-integer parser for NMEA `DDMM.MMMM` / `DDDMM.MMMM` fields -> signed microdegrees (`i32`).
fn parse_nmea_deg_min(field: &str, hemi: &str, deg_digits: usize) -> Option<i32> {
    let s = field.trim();
    if s.len() < deg_digits + 2 {
        return None;
    }
    let deg: i64 = s[..deg_digits].parse().ok()?;
    let min_part = &s[deg_digits..];
    let (m_int_s, m_frac_s) = match min_part.split_once('.') {
        Some((a, b)) => (a, b),
        None => (min_part, ""),
    };
    let m_int: i64 = m_int_s.parse().ok()?;
    // Scale fractional minutes to 4 decimal places (`min_e4`)
    let mut frac_e4: i64 = 0;
    let mut scale: i64 = 1000;
    for b in m_frac_s.bytes().take(4) {
        if !b.is_ascii_digit() {
            return None;
        }
        frac_e4 += ((b - b'0') as i64) * scale;
        scale /= 10;
    }
    let min_e4 = m_int * 10_000 + frac_e4;
    let micro = deg * 1_000_000 + (min_e4 * 100 + 30) / 60;
    let neg = matches!(hemi.trim(), "S" | "s" | "W" | "w");
    let signed = if neg { -micro } else { micro };
    Some(signed as i32)
}

fn parse_fixed_tenths(field: &str) -> Option<i32> {
    let s = field.trim();
    if s.is_empty() {
        return None;
    }
    let (neg, rest) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else {
        (false, s)
    };
    let (i_s, f_s) = match rest.split_once('.') {
        Some((a, b)) => (a, b),
        None => (rest, ""),
    };
    let i_val: i32 = i_s.parse().ok()?;
    let f_val: i32 = f_s
        .bytes()
        .next()
        .filter(|b| b.is_ascii_digit())
        .map(|b| (b - b'0') as i32)
        .unwrap_or(0);
    let total = i_val.saturating_mul(10).saturating_add(f_val);
    Some(if neg { -total } else { total })
}

/// Parses and applies an NMEA-0183 sentence (`$GPGGA`, `$GNGGA`, `$GPRMC`, `$GNRMC`) with optional `*HH` checksum.
pub fn ingest_nmea(raw: &str) -> Result<LocationFix, &'static str> {
    let trimmed = raw.trim();
    let Some(without_dollar) = trimmed.strip_prefix('$') else {
        return Err("NMEA sentence must start with '$'");
    };
    let body = if let Some((payload, csum_hex)) = without_dollar.split_once('*') {
        let mut xor_sum: u8 = 0;
        for b in payload.bytes() {
            xor_sum ^= b;
        }
        let expected = u8::from_str_radix(csum_hex.trim().get(..2).unwrap_or(""), 16)
            .map_err(|_| "Invalid NMEA checksum hex")?;
        if xor_sum != expected {
            return Err("NMEA checksum mismatch");
        }
        payload
    } else {
        without_dollar
    };

    let fields: Vec<&str> = body.split(',').collect();
    if fields.len() < 7 {
        return Err("Incomplete NMEA sentence");
    }
    let talker = fields[0];
    let is_gga = talker.ends_with("GGA");
    let is_rmc = talker.ends_with("RMC");
    if !is_gga && !is_rmc {
        return Err("Unsupported NMEA sentence (expected GGA or RMC)");
    }

    let (lat_e6, lon_e6, sats, hdop_x10, alt_dm) = if is_gga {
        if fields.len() < 10 {
            return Err("Incomplete GGA sentence");
        }
        let fix_q: u32 = fields[6].trim().parse().unwrap_or(0);
        if fix_q == 0 {
            return Err("NMEA GGA reports no satellite fix");
        }
        let lat = parse_nmea_deg_min(fields[2], fields[3], 2).ok_or("Invalid GGA latitude")?;
        let lon = parse_nmea_deg_min(fields[4], fields[5], 3).ok_or("Invalid GGA longitude")?;
        let sats: u32 = fields[7].trim().parse().unwrap_or(6);
        let hdop = parse_fixed_tenths(fields[8]).unwrap_or(10).max(5) as u32;
        let alt = parse_fixed_tenths(fields[9]).unwrap_or(0);
        (lat, lon, sats, hdop, alt)
    } else {
        if fields[2].trim() != "A" {
            return Err("NMEA RMC reports void fix");
        }
        let lat = parse_nmea_deg_min(fields[3], fields[4], 2).ok_or("Invalid RMC latitude")?;
        let lon = parse_nmea_deg_min(fields[5], fields[6], 3).ok_or("Invalid RMC longitude")?;
        (lat, lon, 8, 10, 0)
    };

    let now_utc = rtc::now_utc_epoch_secs();
    let fix = {
        let mut st = LOCATION.lock();
        st.enabled = true;
        st.has_fix = true;
        st.preset = String::from("nmea");
        st.base_lat_e6 = lat_e6.clamp(-90_000_000, 90_000_000);
        st.base_lon_e6 = lon_e6.clamp(-180_000_000, 180_000_000);
        st.lat_e6 = st.base_lat_e6;
        st.lon_e6 = st.base_lon_e6;
        st.satellites = sats;
        st.hdop_x10 = hdop_x10;
        st.alt_dm = alt_dm;
        st.accuracy_m = ((hdop_x10 * 4) / 10).max(3);
        st.timestamp_utc = now_utc;
        st.last_nmea = String::from(trimmed);
        st.to_fix(true)
    };
    LOCATION_ENABLED_FAST.store(true, Ordering::Release);
    persist_current();
    crate::ui::shell_svc::notify_panel_state_changed();
    crate::ui::request_redraw();
    Ok(fix)
}

/// Formats a fixed-point microdegree coordinate cleanly (`41.008200° N`, zero floats).
pub fn format_coord(val_e6: i32, pos_hemi: char, neg_hemi: char) -> String {
    let hemi = if val_e6 < 0 { neg_hemi } else { pos_hemi };
    let abs = val_e6.unsigned_abs();
    let deg = abs / 1_000_000;
    let frac = abs % 1_000_000;
    format!("{}.{:06}° {}", deg, frac, hemi)
}

/// Formats decimeter altitude cleanly (`40.0 m`, zero floats).
pub fn format_altitude(alt_dm: i32) -> String {
    let sign = if alt_dm < 0 { "-" } else { "" };
    let abs = alt_dm.unsigned_abs();
    format!("{}{}.{} m", sign, abs / 10, abs % 10)
}
