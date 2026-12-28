//! # Real ACPI AML Parser & Micro-Evaluator (`kernel/src/drivers/acpi_aml.rs`)
//!
//! Implements **Phase 25B.2 — Real ACPI AML Parsing & Telemetry (`_BIF`/`_BST`/`_PSR`/`_TMP`)**:
//! - Maps and checksum-validates `DSDT`, all `SSDT` tables, and `ECDT` discovered from ACPI `FACP`/XSDT.
//! - Runs a bounded recursive-descent AML bytecode parser decoding `PkgLength`, `NameString`,
//!   `ScopeOp (0x10)`, `DeviceOp (0x5B 0x82)`, `ThermalZoneOp (0x5B 0x85)`, `NameOp (0x08)`,
//!   `MethodOp (0x14)`, `OpRegionOp (0x5B 0x80)`, `PackageOp (0x12)`, and compressed EISA `_HID`s.
//! - Discovers `PNP0C0A` (Control Method Battery), `ACPI0003` (AC Adapter), `PNP0C09` (ACPI EC),
//!   and `ThermalZone` objects, evaluates simple/constant `_BIF`/`_BST`/`_PSR`/`_TMP`/`_CRT`
//!   return values, and probes live ACPI EC `0x66`/`0x62` IBF/OBF registers when present.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::arch::asm;
use core::ptr;

use artan_shared::HHDM_OFFSET;

use crate::drivers::cpu;
use crate::memory::vmm;
use crate::serial_println;
use crate::sync::IrqSpinLock;

const MAX_AML_TABLE_LEN: usize = 512 * 1024;
const MAX_SCAN_DEPTH: usize = 16;

/// Summary of one parsed ACPI Definition Block table (`DSDT`, `SSDT`, `ECDT`).
#[derive(Debug, Clone)]
pub struct AcpiTableInfo {
    pub sig: [u8; 4],
    pub oem_id: String,
    pub oem_table_id: String,
    pub length: u32,
    pub revision: u8,
    pub checksum_ok: bool,
}

/// Discovered ACPI namespace `Device(...)` node with decoded `_HID` and key control methods.
#[derive(Debug, Clone)]
pub struct AcpiDeviceInfo {
    pub path: String,
    pub hid: String,
    pub methods: Vec<String>,
    pub has_ec_region: bool,
}

/// Discovered ACPI `ThermalZone(...)` object with temperatures in tenths of °C (pure integer).
#[derive(Debug, Clone)]
pub struct AcpiThermalZone {
    pub path: String,
    pub temp_decic: Option<i32>,
    pub crit_decic: Option<i32>,
    pub psv_decic: Option<i32>,
    pub has_tmp_method: bool,
}

/// Complete snapshot of parsed ACPI AML tables, discovered devices, and live battery/thermal telemetry.
#[derive(Debug, Clone)]
pub struct AcpiAmlSnapshot {
    pub tables: Vec<AcpiTableInfo>,
    pub dsdt_oem: String,
    pub dsdt_len: u32,
    pub pm_profile: u8,
    pub devices: Vec<AcpiDeviceInfo>,
    pub thermal_zones: Vec<AcpiThermalZone>,
    pub has_aml_battery: bool,
    pub has_aml_ac: bool,
    pub has_aml_ec: bool,
    pub ec_responding: bool,
    pub ec_cmd_port: u16,
    pub ec_data_port: u16,
    pub ac_online: Option<bool>,
    pub design_cap_mwh: u32,
    pub remaining_cap_mwh: u32,
    pub voltage_mv: u32,
    pub rate_mw: u32,
    pub battery_pct: Option<u8>,
    pub battery_charging: Option<bool>,
    pub primary_temp_decic: Option<i32>,
}

impl AcpiAmlSnapshot {
    fn empty() -> Self {
        Self {
            tables: Vec::new(),
            dsdt_oem: String::from("NONE"),
            dsdt_len: 0,
            pm_profile: 0,
            devices: Vec::new(),
            thermal_zones: Vec::new(),
            has_aml_battery: false,
            has_aml_ac: false,
            has_aml_ec: false,
            ec_responding: false,
            ec_cmd_port: 0x66,
            ec_data_port: 0x62,
            ac_online: None,
            design_cap_mwh: 0,
            remaining_cap_mwh: 0,
            voltage_mv: 0,
            rate_mw: 0,
            battery_pct: None,
            battery_charging: None,
            primary_temp_decic: None,
        }
    }
}

static AML_STATE: IrqSpinLock<Option<AcpiAmlSnapshot>> = IrqSpinLock::new(None);

/// Maps ACPI FADT `Preferred_PM_Profile` byte to a human-readable platform form factor.
pub const fn pm_profile_label(profile: u8) -> &'static str {
    match profile {
        1 => "Desktop",
        2 => "Mobile / Laptop",
        3 => "Workstation",
        4 => "Enterprise Server",
        5 => "SOHO Server",
        6 => "Appliance PC",
        7 => "Performance Server",
        8 => "Tablet",
        _ => "Unspecified",
    }
}

#[inline]
unsafe fn inb(port: u16) -> u8 {
    let v: u8;
    asm!("in al, dx", in("dx") port, out("al") v, options(nomem, nostack, preserves_flags));
    v
}

#[inline]
unsafe fn outb(port: u16, val: u8) {
    asm!("out dx, al", in("dx") port, in("al") val, options(nomem, nostack, preserves_flags));
}

/// Performs a bounded ACPI Embedded Controller read (`RD_EC = 0x80`) if the EC port is alive.
fn probe_ec_status(cmd_port: u16, data_port: u16) -> (bool, Option<u8>) {
    if cmd_port == 0 || data_port == 0 {
        return (false, None);
    }
    let st0 = unsafe { inb(cmd_port) };
    if st0 == 0xFF {
        return (false, None);
    }
    // Wait for IBF (bit 1) clear
    for _ in 0..8000 {
        if (unsafe { inb(cmd_port) } & 0x02) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    if (unsafe { inb(cmd_port) } & 0x02) != 0 {
        return (true, None);
    }
    unsafe { outb(cmd_port, 0x80) }; // RD_EC
    for _ in 0..8000 {
        if (unsafe { inb(cmd_port) } & 0x02) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    unsafe { outb(data_port, 0x00) }; // EC register 0x00
    for _ in 0..8000 {
        if (unsafe { inb(cmd_port) } & 0x01) != 0 {
            return (true, Some(unsafe { inb(data_port) }));
        }
        core::hint::spin_loop();
    }
    (true, None)
}

#[inline]
fn is_lead_name_char(b: u8) -> bool {
    b.is_ascii_uppercase() || b == b'_'
}

#[inline]
fn is_name_char(b: u8) -> bool {
    b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_'
}

/// Decodes an ACPI compressed 32-bit EISA ID (`DWord` in `_HID`) into a 7-char string like `"PNP0C0A"`.
fn decode_eisa_id(raw: u32) -> String {
    let b0 = (raw & 0xFF) as u8;
    let b1 = ((raw >> 8) & 0xFF) as u8;
    let b2 = ((raw >> 16) & 0xFF) as u8;
    let b3 = ((raw >> 24) & 0xFF) as u8;
    let c1 = (((b0 >> 2) & 0x1F) + b'@' as u8) as char;
    let c2 = ((((b0 & 0x03) << 3) | ((b1 >> 5) & 0x07)) + b'@' as u8) as char;
    let c3 = ((b1 & 0x1F) + b'@' as u8) as char;
    let prod = ((b2 as u16) << 8) | (b3 as u16);
    format!("{}{}{}{:04X}", c1, c2, c3, prod)
}

/// Converts ACPI tenths-of-Kelvin (e.g. `3052` = `305.2 K`) to tenths-of-Celsius (`320` = `32.0 °C`).
#[inline]
fn decikelvin_to_decicelsius(dk: u64) -> Option<i32> {
    if dk >= 2000 && dk <= 4500 {
        Some((dk as i32) - 2732)
    } else {
        None
    }
}

/// Parses an AML `PkgLength` starting at `pos`, returning `(pkg_total_len, next_pos_after_pkglen)`.
fn parse_pkg_length(aml: &[u8], pos: usize, limit: usize) -> Option<(usize, usize)> {
    if pos >= limit {
        return None;
    }
    let lead = aml[pos];
    let byte_count = (lead >> 6) as usize;
    if byte_count == 0 {
        let len = (lead & 0x3F) as usize;
        return Some((len, pos + 1));
    }
    if pos + 1 + byte_count > limit {
        return None;
    }
    let mut len = (lead & 0x0F) as usize;
    for i in 0..byte_count {
        len |= (aml[pos + 1 + i] as usize) << (4 + i * 8);
    }
    Some((len, pos + 1 + byte_count))
}

/// Parses an AML `NameString` at `pos`, returning `(name_string, next_pos)`.
fn parse_name_string(aml: &[u8], mut pos: usize, limit: usize) -> Option<(String, usize)> {
    if pos >= limit {
        return None;
    }
    let mut out = String::new();
    while pos < limit && (aml[pos] == b'\\' || aml[pos] == b'^') {
        out.push(aml[pos] as char);
        pos += 1;
    }
    if pos >= limit {
        return None;
    }
    match aml[pos] {
        0x00 => {
            // NullName
            Some((out, pos + 1))
        }
        0x2E => {
            // DualNamePrefix (2 x 4-byte segments)
            if pos + 9 > limit {
                return None;
            }
            for s in 0..2 {
                let seg = &aml[pos + 1 + s * 4..pos + 5 + s * 4];
                if !is_lead_name_char(seg[0]) || !seg[1..].iter().all(|&c| is_name_char(c)) {
                    return None;
                }
                if s > 0 {
                    out.push('.');
                }
                for &c in seg {
                    out.push(c as char);
                }
            }
            Some((out, pos + 9))
        }
        0x2F => {
            // MultiNamePrefix (count + N x 4-byte segments)
            if pos + 2 > limit {
                return None;
            }
            let cnt = aml[pos + 1] as usize;
            if cnt == 0 || cnt > 16 || pos + 2 + cnt * 4 > limit {
                return None;
            }
            for s in 0..cnt {
                let seg = &aml[pos + 2 + s * 4..pos + 6 + s * 4];
                if !is_lead_name_char(seg[0]) || !seg[1..].iter().all(|&c| is_name_char(c)) {
                    return None;
                }
                if s > 0 {
                    out.push('.');
                }
                for &c in seg {
                    out.push(c as char);
                }
            }
            Some((out, pos + 2 + cnt * 4))
        }
        b if is_lead_name_char(b) => {
            if pos + 4 > limit {
                return None;
            }
            let seg = &aml[pos..pos + 4];
            if !seg[1..].iter().all(|&c| is_name_char(c)) {
                return None;
            }
            for &c in seg {
                out.push(c as char);
            }
            Some((out, pos + 4))
        }
        _ => None,
    }
}

/// Parses an AML integer literal (`ZeroOp`, `OneOp`, `Byte`, `Word`, `DWord`, `QWord`, `OnesOp`).
fn parse_integer(aml: &[u8], pos: usize, limit: usize) -> Option<(u64, usize)> {
    if pos >= limit {
        return None;
    }
    match aml[pos] {
        0x00 => Some((0, pos + 1)),
        0x01 => Some((1, pos + 1)),
        0xFF => Some((0xFFFF_FFFF, pos + 1)),
        0x0A if pos + 2 <= limit => Some((aml[pos + 1] as u64, pos + 2)),
        0x0B if pos + 3 <= limit => {
            Some((u16::from_le_bytes([aml[pos + 1], aml[pos + 2]]) as u64, pos + 3))
        }
        0x0C if pos + 5 <= limit => Some((
            u32::from_le_bytes([aml[pos + 1], aml[pos + 2], aml[pos + 3], aml[pos + 4]]) as u64,
            pos + 5,
        )),
        0x0E if pos + 9 <= limit => Some((
            u64::from_le_bytes([
                aml[pos + 1],
                aml[pos + 2],
                aml[pos + 3],
                aml[pos + 4],
                aml[pos + 5],
                aml[pos + 6],
                aml[pos + 7],
                aml[pos + 8],
            ]),
            pos + 9,
        )),
        _ => None,
    }
}

/// Parses an AML null-terminated `StringPrefix (0x0D)` literal.
fn parse_string_lit(aml: &[u8], pos: usize, limit: usize) -> Option<(String, usize)> {
    if pos >= limit || aml[pos] != 0x0D {
        return None;
    }
    let mut cur = pos + 1;
    let mut out = String::new();
    while cur < limit && aml[cur] != 0 {
        if out.len() < 48 && aml[cur].is_ascii_graphic() {
            out.push(aml[cur] as char);
        }
        cur += 1;
    }
    if cur < limit && aml[cur] == 0 {
        Some((out, cur + 1))
    } else {
        None
    }
}

/// Extracts up to `max_elems` integer elements from an AML `PackageOp (0x12)`.
fn parse_int_package(aml: &[u8], pos: usize, limit: usize, max_elems: usize) -> Option<Vec<u64>> {
    if pos >= limit || aml[pos] != 0x12 {
        return None;
    }
    let (pkg_len, mut cur) = parse_pkg_length(aml, pos + 1, limit)?;
    let pkg_end = (pos + 1 + pkg_len).min(limit);
    if cur >= pkg_end {
        return None;
    }
    let elem_count = (aml[cur] as usize).min(max_elems);
    cur += 1;
    let mut vals = Vec::with_capacity(elem_count);
    for _ in 0..elem_count {
        if cur >= pkg_end {
            break;
        }
        if let Some((v, next)) = parse_integer(aml, cur, pkg_end) {
            vals.push(v);
            cur = next;
        } else if let Some((_, next)) = parse_string_lit(aml, cur, pkg_end) {
            vals.push(0);
            cur = next;
        } else {
            break;
        }
    }
    if vals.is_empty() {
        None
    } else {
        Some(vals)
    }
}

/// Micro-evaluates a simple AML method body searching for `Return (Integer)` (e.g. `_PSR`, `_TMP`, `_CRT`).
fn eval_method_return_int(aml: &[u8], start: usize, end: usize) -> Option<u64> {
    let mut pos = start;
    while pos < end {
        if aml[pos] == 0xA4 {
            // ReturnOp
            if let Some((v, _)) = parse_integer(aml, pos + 1, end) {
                return Some(v);
            }
        }
        pos += 1;
    }
    None
}

/// Micro-evaluates a simple AML method body searching for `Return (Package { ... })` (e.g. `_BIF`, `_BST`).
fn eval_method_return_pkg(aml: &[u8], start: usize, end: usize) -> Option<Vec<u64>> {
    let mut pos = start;
    while pos < end {
        if aml[pos] == 0xA4 && pos + 1 < end && aml[pos + 1] == 0x12 {
            if let Some(vals) = parse_int_package(aml, pos + 1, end, 16) {
                return Some(vals);
            }
        }
        pos += 1;
    }
    None
}

fn join_scope(scope: &str, name: &str) -> String {
    if name.starts_with('\\') {
        String::from(name)
    } else if scope.is_empty() || scope == "\\" {
        format!("\\{}", name.trim_start_matches('^'))
    } else {
        format!("{}.{}", scope, name.trim_start_matches('^'))
    }
}

struct AmlScanContext {
    snap: AcpiAmlSnapshot,
    cur_dev_idx: Option<usize>,
    cur_tz_idx: Option<usize>,
}

impl AmlScanContext {
    fn apply_battery_bif(&mut self, vals: &[u64]) {
        // ACPI _BIF: [0]=PowerUnit(0=mWh,1=mAh), [1]=DesignCap, [2]=LastFullCap, [4]=DesignVoltage(mV)
        if vals.len() >= 5 {
            let unit = vals[0];
            let dcap = vals[1] as u32;
            let dvolt = vals[4] as u32;
            if dvolt > 0 && dvolt < 100_000 {
                self.snap.voltage_mv = dvolt;
            }
            if dcap > 0 && dcap != 0xFFFF_FFFF {
                self.snap.design_cap_mwh = if unit == 1 && dvolt > 0 {
                    ((dcap as u64 * dvolt as u64) / 1000) as u32
                } else {
                    dcap
                };
            }
        }
    }

    fn apply_battery_bst(&mut self, vals: &[u64]) {
        // ACPI _BST: [0]=State (bit0=Discharging, bit1=Charging), [1]=PresentRate, [2]=RemainingCap, [3]=PresentVoltage
        if vals.len() >= 4 {
            let state = vals[0];
            let rate = vals[1] as u32;
            let rem = vals[2] as u32;
            let volt = vals[3] as u32;
            self.snap.battery_charging = Some((state & 0x02) != 0);
            if rate != 0xFFFF_FFFF {
                self.snap.rate_mw = rate;
            }
            if volt > 0 && volt < 100_000 {
                self.snap.voltage_mv = volt;
            }
            if rem != 0xFFFF_FFFF {
                self.snap.remaining_cap_mwh = rem;
                if self.snap.design_cap_mwh > 0 {
                    let pct = ((rem as u64 * 100) / (self.snap.design_cap_mwh as u64)).min(100) as u8;
                    self.snap.battery_pct = Some(pct);
                }
            }
        }
    }
}

fn scan_aml_block(aml: &[u8], start: usize, end: usize, scope: &str, depth: usize, ctx: &mut AmlScanContext) {
    if depth >= MAX_SCAN_DEPTH || start >= end || end > aml.len() {
        return;
    }
    let mut pos = start;
    while pos < end {
        let op = aml[pos];

        // 1. ScopeOp (0x10)
        if op == 0x10 {
            if let Some((pkg_len, after_len)) = parse_pkg_length(aml, pos + 1, end) {
                let pkg_end = (pos + 1 + pkg_len).min(end);
                if pkg_end > after_len {
                    if let Some((name, body_start)) = parse_name_string(aml, after_len, pkg_end) {
                        let next_scope = join_scope(scope, &name);
                        scan_aml_block(aml, body_start, pkg_end, &next_scope, depth + 1, ctx);
                        pos = pkg_end;
                        continue;
                    }
                }
            }
        }

        // 2. ExtOpPrefix (0x5B): Device (0x82), ThermalZone (0x85), OpRegion (0x80)
        if op == 0x5B && pos + 1 < end {
            let ext = aml[pos + 1];
            if ext == 0x82 {
                // DeviceOp
                if let Some((pkg_len, after_len)) = parse_pkg_length(aml, pos + 2, end) {
                    let pkg_end = (pos + 2 + pkg_len).min(end);
                    if pkg_end > after_len {
                        if let Some((name, body_start)) = parse_name_string(aml, after_len, pkg_end)
                        {
                            let dev_path = join_scope(scope, &name);
                            let prev_dev = ctx.cur_dev_idx;
                            if ctx.snap.devices.len() < 128 {
                                ctx.snap.devices.push(AcpiDeviceInfo {
                                    path: dev_path.clone(),
                                    hid: String::new(),
                                    methods: Vec::new(),
                                    has_ec_region: false,
                                });
                                ctx.cur_dev_idx = Some(ctx.snap.devices.len() - 1);
                            }
                            scan_aml_block(aml, body_start, pkg_end, &dev_path, depth + 1, ctx);
                            ctx.cur_dev_idx = prev_dev;
                            pos = pkg_end;
                            continue;
                        }
                    }
                }
            } else if ext == 0x85 {
                // ThermalZoneOp
                if let Some((pkg_len, after_len)) = parse_pkg_length(aml, pos + 2, end) {
                    let pkg_end = (pos + 2 + pkg_len).min(end);
                    if pkg_end > after_len {
                        if let Some((name, body_start)) = parse_name_string(aml, after_len, pkg_end)
                        {
                            let tz_path = join_scope(scope, &name);
                            let prev_tz = ctx.cur_tz_idx;
                            if ctx.snap.thermal_zones.len() < 16 {
                                ctx.snap.thermal_zones.push(AcpiThermalZone {
                                    path: tz_path.clone(),
                                    temp_decic: None,
                                    crit_decic: None,
                                    psv_decic: None,
                                    has_tmp_method: false,
                                });
                                ctx.cur_tz_idx = Some(ctx.snap.thermal_zones.len() - 1);
                            }
                            scan_aml_block(aml, body_start, pkg_end, &tz_path, depth + 1, ctx);
                            ctx.cur_tz_idx = prev_tz;
                            pos = pkg_end;
                            continue;
                        }
                    }
                }
            } else if ext == 0x80 {
                // OpRegionOp: NameString + RegionSpace (0x03 = EmbeddedControl)
                if let Some((_, after_name)) = parse_name_string(aml, pos + 2, end) {
                    if after_name < end {
                        let space = aml[after_name];
                        if space == 0x03 {
                            ctx.snap.has_aml_ec = true;
                            if let Some(di) = ctx.cur_dev_idx {
                                ctx.snap.devices[di].has_ec_region = true;
                            }
                        }
                        pos = after_name + 1;
                        continue;
                    }
                }
            }
        }

        // 3. NameOp (0x08): capture `_HID`, `_BIF`, `_BST`, `_PSR`, `_TMP`, `_CRT`, `_PSV`
        if op == 0x08 {
            if let Some((name, val_pos)) = parse_name_string(aml, pos + 1, end) {
                let leaf = name.rsplit('.').next().unwrap_or(&name);
                if leaf == "_HID" {
                    let hid_str = if let Some((s, next)) = parse_string_lit(aml, val_pos, end) {
                        pos = next;
                        Some(s)
                    } else if let Some((v, next)) = parse_integer(aml, val_pos, end) {
                        pos = next;
                        Some(decode_eisa_id(v as u32))
                    } else {
                        None
                    };
                    if let Some(hid) = hid_str {
                        if hid.eq_ignore_ascii_case("PNP0C0A") {
                            ctx.snap.has_aml_battery = true;
                        } else if hid.eq_ignore_ascii_case("ACPI0003") {
                            ctx.snap.has_aml_ac = true;
                        } else if hid.eq_ignore_ascii_case("PNP0C09") {
                            ctx.snap.has_aml_ec = true;
                        }
                        if let Some(di) = ctx.cur_dev_idx {
                            ctx.snap.devices[di].hid = hid;
                        }
                        continue;
                    }
                } else if leaf == "_BIF" || leaf == "_BIX" {
                    if let Some(vals) = parse_int_package(aml, val_pos, end, 16) {
                        ctx.apply_battery_bif(&vals);
                    }
                } else if leaf == "_BST" {
                    if let Some(vals) = parse_int_package(aml, val_pos, end, 8) {
                        ctx.apply_battery_bst(&vals);
                    }
                } else if leaf == "_PSR" {
                    if let Some((v, next)) = parse_integer(aml, val_pos, end) {
                        ctx.snap.ac_online = Some(v != 0);
                        pos = next;
                        continue;
                    }
                } else if leaf == "_TMP" || leaf == "_CRT" || leaf == "_PSV" {
                    if let Some((v, next)) = parse_integer(aml, val_pos, end) {
                        if let Some(dc) = decikelvin_to_decicelsius(v) {
                            if let Some(ti) = ctx.cur_tz_idx {
                                if leaf == "_TMP" {
                                    ctx.snap.thermal_zones[ti].temp_decic = Some(dc);
                                    if ctx.snap.primary_temp_decic.is_none() {
                                        ctx.snap.primary_temp_decic = Some(dc);
                                    }
                                } else if leaf == "_CRT" {
                                    ctx.snap.thermal_zones[ti].crit_decic = Some(dc);
                                } else {
                                    ctx.snap.thermal_zones[ti].psv_decic = Some(dc);
                                }
                            }
                        }
                        pos = next;
                        continue;
                    }
                }
            }
        }

        // 4. MethodOp (0x14): register control methods & micro-evaluate simple returns
        if op == 0x14 {
            if let Some((pkg_len, after_len)) = parse_pkg_length(aml, pos + 1, end) {
                let pkg_end = (pos + 1 + pkg_len).min(end);
                if pkg_end > after_len {
                    if let Some((name, after_name)) = parse_name_string(aml, after_len, pkg_end) {
                        let body_start = (after_name + 1).min(pkg_end); // skip MethodFlags byte
                        let leaf = name.rsplit('.').next().unwrap_or(&name);
                        let interesting = matches!(
                            leaf,
                            "_BIF" | "_BIX" | "_BST" | "_PSR" | "_TMP" | "_CRT" | "_PSV" | "_STA"
                        );
                        if interesting {
                            if let Some(di) = ctx.cur_dev_idx {
                                let ms = &mut ctx.snap.devices[di].methods;
                                if ms.len() < 12 && !ms.iter().any(|m| m == leaf) {
                                    ms.push(String::from(leaf));
                                }
                            }
                            match leaf {
                                "_PSR" => {
                                    if let Some(v) = eval_method_return_int(aml, body_start, pkg_end)
                                    {
                                        ctx.snap.ac_online = Some(v != 0);
                                    }
                                }
                                "_BIF" | "_BIX" => {
                                    if let Some(vals) =
                                        eval_method_return_pkg(aml, body_start, pkg_end)
                                    {
                                        ctx.apply_battery_bif(&vals);
                                    }
                                }
                                "_BST" => {
                                    if let Some(vals) =
                                        eval_method_return_pkg(aml, body_start, pkg_end)
                                    {
                                        ctx.apply_battery_bst(&vals);
                                    }
                                }
                                "_TMP" | "_CRT" | "_PSV" => {
                                    if let Some(ti) = ctx.cur_tz_idx {
                                        if leaf == "_TMP" {
                                            ctx.snap.thermal_zones[ti].has_tmp_method = true;
                                        }
                                        if let Some(v) =
                                            eval_method_return_int(aml, body_start, pkg_end)
                                        {
                                            if let Some(dc) = decikelvin_to_decicelsius(v) {
                                                if leaf == "_TMP" {
                                                    ctx.snap.thermal_zones[ti].temp_decic =
                                                        Some(dc);
                                                    if ctx.snap.primary_temp_decic.is_none() {
                                                        ctx.snap.primary_temp_decic = Some(dc);
                                                    }
                                                } else if leaf == "_CRT" {
                                                    ctx.snap.thermal_zones[ti].crit_decic =
                                                        Some(dc);
                                                } else {
                                                    ctx.snap.thermal_zones[ti].psv_decic = Some(dc);
                                                }
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                        pos = pkg_end;
                        continue;
                    }
                }
            }
        }

        pos += 1;
    }
}

fn read_acpi_table(phys: u64, expected_sig: &[u8; 4]) -> Option<(AcpiTableInfo, Vec<u8>)> {
    if phys == 0 || vmm::ensure_mmio_mapped(phys, 4096).is_err() {
        return None;
    }
    let hdr = (HHDM_OFFSET + phys) as *const u8;
    let sig_slice = unsafe { core::slice::from_raw_parts(hdr, 4) };
    if sig_slice != expected_sig {
        return None;
    }
    let length = unsafe { ptr::read_unaligned(hdr.add(4) as *const u32) } as usize;
    if length < 36 || length > MAX_AML_TABLE_LEN {
        return None;
    }
    if vmm::ensure_mmio_mapped(phys, length).is_err() {
        return None;
    }
    let raw = unsafe { core::slice::from_raw_parts((HHDM_OFFSET + phys) as *const u8, length) };
    let sum = raw.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
    let oem_id = String::from(core::str::from_utf8(&raw[10..16]).unwrap_or("").trim());
    let oem_table_id = String::from(core::str::from_utf8(&raw[16..24]).unwrap_or("").trim());
    let info = AcpiTableInfo {
        sig: *expected_sig,
        oem_id,
        oem_table_id,
        length: length as u32,
        revision: raw[8],
        checksum_ok: sum == 0,
    };
    Some((info, raw.to_vec()))
}

/// Initializes the real ACPI AML parser from `DSDT`, `SSDT`s, and `ECDT` discovered by `cpu::init()`.
pub fn init() {
    let ci = cpu::info();
    let mut ctx = AmlScanContext {
        snap: AcpiAmlSnapshot::empty(),
        cur_dev_idx: None,
        cur_tz_idx: None,
    };
    ctx.snap.pm_profile = ci.pm_profile;

    // 1. Parse optional ECDT for custom Embedded Controller command/data ports.
    if let Some((info, raw)) = read_acpi_table(ci.ecdt_phys, b"ECDT") {
        if raw.len() >= 64 {
            let cmd_space = raw[36];
            let cmd_addr = u64::from_le_bytes([
                raw[40], raw[41], raw[42], raw[43], raw[44], raw[45], raw[46], raw[47],
            ]);
            let data_space = raw[48];
            let data_addr = u64::from_le_bytes([
                raw[52], raw[53], raw[54], raw[55], raw[56], raw[57], raw[58], raw[59],
            ]);
            if cmd_space == 1 && data_space == 1 && cmd_addr > 0 && data_addr > 0 {
                ctx.snap.ec_cmd_port = cmd_addr as u16;
                ctx.snap.ec_data_port = data_addr as u16;
                ctx.snap.has_aml_ec = true;
            }
        }
        ctx.snap.tables.push(info);
    }

    // 2. Parse primary DSDT AML bytecode.
    if let Some((info, raw)) = read_acpi_table(ci.dsdt_phys, b"DSDT") {
        ctx.snap.dsdt_oem = info.oem_id.clone();
        ctx.snap.dsdt_len = info.length;
        ctx.snap.tables.push(info);
        if raw.len() > 36 {
            scan_aml_block(&raw, 36, raw.len(), "\\", 0, &mut ctx);
        }
    }

    // 3. Parse all discovered SSDT AML tables.
    for &ssdt_phys in &ci.ssdt_addrs {
        if let Some((info, raw)) = read_acpi_table(ssdt_phys, b"SSDT") {
            ctx.snap.tables.push(info);
            if raw.len() > 36 {
                scan_aml_block(&raw, 36, raw.len(), "\\", 0, &mut ctx);
            }
        }
    }

    // 4. Probe hardware ACPI Embedded Controller handshake if EC was declared or standard ports respond.
    let (ec_alive, _) = probe_ec_status(ctx.snap.ec_cmd_port, ctx.snap.ec_data_port);
    ctx.snap.ec_responding = ec_alive;

    let snap = ctx.snap;
    let bat_cnt = snap
        .devices
        .iter()
        .filter(|d| d.hid.eq_ignore_ascii_case("PNP0C0A"))
        .count();
    let ac_cnt = snap
        .devices
        .iter()
        .filter(|d| d.hid.eq_ignore_ascii_case("ACPI0003"))
        .count();
    serial_println!(
        "[ACPI-AML] Parsed DSDT (OEM='{}', len={}B) | tables={} devices={} thermal_zones={} batteries={} ac={} ec={} (alive={}) pm_profile={}",
        snap.dsdt_oem,
        snap.dsdt_len,
        snap.tables.len(),
        snap.devices.len(),
        snap.thermal_zones.len(),
        bat_cnt,
        ac_cnt,
        snap.has_aml_ec,
        snap.ec_responding,
        pm_profile_label(snap.pm_profile)
    );
    *AML_STATE.lock() = Some(snap);
}

/// Refreshes live EC responsiveness / telemetry state.
#[allow(dead_code)]
pub fn poll_telemetry() {
    let (cmd, data) = {
        let st = AML_STATE.lock();
        st.as_ref()
            .map(|s| (s.ec_cmd_port, s.ec_data_port))
            .unwrap_or((0x66, 0x62))
    };
    let (alive, _) = probe_ec_status(cmd, data);
    if let Some(s) = AML_STATE.lock().as_mut() {
        s.ec_responding = alive;
    }
}

/// Returns a cloned snapshot of all parsed ACPI AML tables, devices, thermal zones, and telemetry.
pub fn snapshot() -> AcpiAmlSnapshot {
    AML_STATE
        .lock()
        .clone()
        .unwrap_or_else(AcpiAmlSnapshot::empty)
}
