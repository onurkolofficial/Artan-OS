//! # Artan OS Modular Driver Manager & `.artdrv` Loader (`kernel/src/drivers/artdrv.rs`)
//!
//! Unified driver architecture for:
//! - **Official System Drivers** (`/System/Drivers/*.artdrv`),
//! - **Future First-Party Drivers**, and
//! - **3rd-Party Vendor Drivers** (`/Artan/Drivers/*.artdrv`).
//!
//! Every `.artdrv` driver runs in a crash-isolated Ring 3 address space (ASLR + `W^X` +
//! Guard Pages), is verified by CRC32 + RFC 8032 Ed25519 digital signatures, and receives
//! strictly scoped kernel hardware grants (matched PCI devices, allowed BAR MMIO windows,
//! bounded contiguous `< 4 GiB` DMA buffers, and whitelisted I/O port ranges).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use artan_shared::artdrv::{
    drv_class, drv_section, find_section, get_section_entry, verify_package, ArtDrvHeader,
    ArtDrvSection, ARTDRV_ABI_VERSION, ARTDRV_FLAG_AUTOLOAD, ARTDRV_FLAG_SYSTEM,
    ARTDRV_FLAG_THIRD_PARTY,
};
use artan_shared::DrvPciDevice;

use crate::crypto::pkg_sign::{verify_artdrv_bytes, SignatureStatus};
use crate::drivers::pci::{self, PciDeviceRecord};
use crate::fs::{self, VfsNodeKind};
use crate::memory::{pmm, vmm};
use crate::security::AppCapabilities;
use crate::serial_println;
use crate::sync::IrqSpinLock;
use crate::task::elf_loader;

/// Maximum per-driver DMA buffer cap (`1 MiB`).
const MAX_DRIVER_DMA_KIB: u32 = 1024;
/// Maximum BAR MMIO window mapped into a Ring 3 driver in one call (`256 KiB`).
const MAX_DRIVER_MMIO_BYTES: usize = 256 * 1024;

/// Parsed UTF-8 `key=value` manifest from `drv_section::MANIFEST`.
#[derive(Debug, Clone)]
pub struct ArtDrvManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub vendor: String,
    pub class_id: u32,
    pub bus: String,
    pub pci_match: String,
    pub mmio_bars: u8,
    pub pci_io_bars: u8,
    pub io_ports: Vec<(u16, u16)>,
    pub dma_max_kib: u32,
    pub autoload: bool,
    pub description: String,
    pub min_os_version: String,
    pub api_version: u32,
}

impl ArtDrvManifest {
    pub fn parse(raw: &str, fallback_slug: &str) -> Self {
        let mut m = Self {
            id: String::new(),
            name: String::from(fallback_slug),
            version: String::from(artan_shared::ARTAN_OS_VERSION),
            vendor: String::from("Artan Developer"),
            class_id: drv_class::GENERIC,
            bus: String::from("virtual"),
            pci_match: String::new(),
            mmio_bars: 0,
            pci_io_bars: 0,
            io_ports: Vec::new(),
            dma_max_kib: 64,
            autoload: false,
            description: String::from("Modular Artan OS .artdrv driver"),
            min_os_version: String::from(artan_shared::ARTAN_OS_VERSION),
            api_version: ARTDRV_ABI_VERSION,
        };

        for line in raw.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = t.split_once('=') {
                let val = v.trim();
                match k.trim() {
                    "id" => m.id = String::from(val),
                    "name" => m.name = String::from(val),
                    "version" => m.version = String::from(val),
                    "vendor" => m.vendor = String::from(val),
                    "class" => m.class_id = drv_class::from_str(val),
                    "bus" => m.bus = val.to_ascii_lowercase(),
                    "pci_match" => m.pci_match = String::from(val),
                    "mmio_bars" => {
                        let mut mask = 0u8;
                        for tok in val.split(',') {
                            if let Ok(b) = tok.trim().parse::<u8>() {
                                if b <= 5 {
                                    mask |= 1 << b;
                                }
                            }
                        }
                        m.mmio_bars = mask;
                    }
                    "pci_io_bars" => {
                        let mut mask = 0u8;
                        for tok in val.split(',') {
                            if let Ok(b) = tok.trim().parse::<u8>() {
                                if b <= 5 {
                                    mask |= 1 << b;
                                }
                            }
                        }
                        m.pci_io_bars = mask;
                    }
                    "io_ports" => {
                        m.io_ports = parse_port_ranges(val);
                    }
                    "dma_max_kib" => {
                        if let Ok(kib) = val.parse::<u32>() {
                            m.dma_max_kib = kib.min(MAX_DRIVER_DMA_KIB);
                        }
                    }
                    "autoload" => {
                        m.autoload = crate::constants::parse_bool_flag(val).unwrap_or(false);
                    }
                    "description" => m.description = String::from(val),
                    "min_os_version" => m.min_os_version = String::from(val),
                    "api_version" => {
                        if let Ok(v) = val.parse::<u32>() {
                            m.api_version = v;
                        }
                    }
                    _ => {}
                }
            }
        }
        if m.id.is_empty() {
            m.id = format!("artan.drv.{}", fallback_slug.to_ascii_lowercase());
        }
        m
    }
}

fn parse_hex_u16(s: &str) -> Option<u16> {
    let t = s.trim();
    let hex = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    u16::from_str_radix(hex, 16).ok()
}

fn parse_port_ranges(raw: &str) -> Vec<(u16, u16)> {
    let mut out = Vec::new();
    for tok in raw.split(',') {
        let t = tok.trim();
        if t.is_empty() || t.eq_ignore_ascii_case("none") {
            continue;
        }
        if let Some((a, b)) = t.split_once('-') {
            if let (Some(lo), Some(hi)) = (parse_hex_u16(a), parse_hex_u16(b)) {
                if lo <= hi {
                    out.push((lo, hi));
                }
            }
        } else if let Some(p) = parse_hex_u16(t) {
            out.push((p, p));
        }
    }
    out
}

/// Evaluates manifest `pci_match` rules (`VVVV:DDDD`, `VVVV:*`, `class:CC:SS`, `class:CC:*`) against a PCI device.
pub fn pci_matches_rules(rules: &str, dev: &PciDeviceRecord) -> bool {
    let trimmed = rules.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
        return false;
    }
    for rule in trimmed.split(',') {
        let r = rule.trim();
        if r.is_empty() {
            continue;
        }
        if let Some(rest) = r.strip_prefix("class:").or_else(|| r.strip_prefix("CLASS:")) {
            let mut parts = rest.split(':');
            let c_str = parts.next().unwrap_or("");
            let s_str = parts.next().unwrap_or("*");
            let Ok(cc) = u8::from_str_radix(c_str.trim(), 16) else {
                continue;
            };
            if dev.class_code != cc {
                continue;
            }
            if s_str.trim() == "*" {
                return true;
            }
            if let Ok(sc) = u8::from_str_radix(s_str.trim(), 16) {
                if dev.subclass == sc {
                    return true;
                }
            }
        } else if let Some((v_str, d_str)) = r.split_once(':') {
            let Ok(vid) = u16::from_str_radix(v_str.trim().trim_start_matches("0x"), 16) else {
                continue;
            };
            if dev.vendor_id != vid {
                continue;
            }
            if d_str.trim() == "*" {
                return true;
            }
            if let Ok(did) = u16::from_str_radix(d_str.trim().trim_start_matches("0x"), 16) {
                if dev.device_id == did {
                    return true;
                }
            }
        }
    }
    false
}

/// Runtime lifecycle state of a discovered `.artdrv` driver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriverState {
    Available,
    Starting,
    Running,
    Stopped,
    Crashed,
}

impl DriverState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Available => "Available",
            Self::Starting => "Starting",
            Self::Running => "Running",
            Self::Stopped => "Stopped",
            Self::Crashed => "Crashed",
        }
    }
}

/// Indexed `.artdrv` package descriptor.
#[derive(Debug, Clone)]
pub struct InstalledDriver {
    pub path: String,
    pub is_system: bool,
    pub flags: u32,
    pub file_size: usize,
    pub firmware_bytes: usize,
    pub manifest: ArtDrvManifest,
    pub signature: SignatureStatus,
    pub state: DriverState,
    pub pid: Option<u64>,
    pub registered_device: String,
    pub bus_addr: String,
    pub status_line: String,
    pub ops_count: u64,
}

struct DmaAlloc {
    user_vaddr: u64,
    phys_addr: u64,
    pages: usize,
}

struct MmioMap {
    user_vaddr: u64,
    pages: usize,
}

/// Per-PID kernel hardware grant enforcing least-privilege PCI/MMIO/DMA/Port I/O access.
struct DriverGrant {
    pid: u64,
    driver_id: String,
    vfs_path: String,
    class_id: u32,
    allowed_pci: Vec<PciDeviceRecord>,
    /// Immutable kernel-probed `(bar_phys, bar_size)` per granted PCI device (`bar_idx 0..6`).
    cached_bars: Vec<(u8, u8, u8, [(u64, u64); 6])>,
    /// PCI devices on which this driver enabled Bus Master DMA (quiesced before freeing DMA frames).
    busmaster_devs: Vec<(u8, u8, u8)>,
    allowed_bars: u8,
    allowed_pci_io_bars: u8,
    allowed_io_ports: Vec<(u16, u16)>,
    dma_max_bytes: usize,
    dma_used_bytes: usize,
    dma_allocs: Vec<DmaAlloc>,
    mmio_maps: Vec<MmioMap>,
}

struct DriverManagerState {
    drivers: Vec<InstalledDriver>,
    grants: Vec<DriverGrant>,
    recent_events: Vec<String>,
}

static DRV_MGR: IrqSpinLock<DriverManagerState> = IrqSpinLock::new(DriverManagerState {
    drivers: Vec::new(),
    grants: Vec::new(),
    recent_events: Vec::new(),
});

/// Full package inspection result for `drv info`.
pub struct ArtDrvInspection {
    pub header: ArtDrvHeader,
    pub manifest: ArtDrvManifest,
    pub sections: Vec<ArtDrvSection>,
    pub signature: SignatureStatus,
    pub matched_pci: Vec<PciDeviceRecord>,
}

#[inline]
pub fn is_artdrv_path(path: &str) -> bool {
    path.to_ascii_lowercase().ends_with(".artdrv")
}

/// Scans `/System/Drivers` and `/Artan/Drivers`, verifying CRC32 + Ed25519 signatures.
pub fn scan_installed_drivers() -> usize {
    let mut discovered: Vec<InstalledDriver> = Vec::new();
    let prev_states: Vec<(String, DriverState, Option<u64>, String, String, String, u64)> = {
        let mgr = DRV_MGR.lock();
        mgr.drivers
            .iter()
            .map(|d| {
                (
                    d.manifest.id.clone(),
                    d.state,
                    d.pid,
                    d.registered_device.clone(),
                    d.bus_addr.clone(),
                    d.status_line.clone(),
                    d.ops_count,
                )
            })
            .collect()
    };

    let dirs = [
        (crate::constants::PATH.DIR.SYSTEM_DRIVERS, true),
        (crate::constants::PATH.DIR.USER_DRIVERS, false),
    ];

    for (dir, is_sys) in dirs {
        let Ok(entries) = fs::list_dir(dir) else {
            continue;
        };
        for ent in entries {
            if ent.kind != VfsNodeKind::File || !is_artdrv_path(&ent.name) {
                continue;
            }
            let full_path = format!("{}/{}", dir, ent.name);
            let Ok(bytes) = fs::read_file(&full_path) else {
                continue;
            };
            let Ok(hdr) = verify_package(&bytes) else {
                serial_println!("[ARTDRV] Skipping corrupt driver '{}'.", full_path);
                continue;
            };
            let sig_status = match verify_artdrv_bytes(&bytes) {
                Ok(s) if s.is_tampered() => {
                    serial_println!(
                        "[ARTDRV] REJECTED tampered Ed25519 signature on '{}'.",
                        full_path
                    );
                    continue;
                }
                Ok(s) => s,
                Err(_) => continue,
            };

            let slug = ent
                .name
                .trim_end_matches(".artdrv")
                .trim_end_matches(".ARTDRV");
            let manifest = if let Some(m_bytes) = find_section(&bytes, drv_section::MANIFEST) {
                ArtDrvManifest::parse(core::str::from_utf8(m_bytes).unwrap_or(""), slug)
            } else {
                ArtDrvManifest::parse("", slug)
            };

            let fw_bytes = find_section(&bytes, drv_section::FIRMWARE)
                .map(|b| b.len())
                .unwrap_or(0);

            if discovered
                .iter()
                .any(|d| d.manifest.id.eq_ignore_ascii_case(&manifest.id))
            {
                continue;
            }

            let (state, pid, reg_dev, bus_addr, status_line, ops_count) = prev_states
                .iter()
                .find(|(id, ..)| id.eq_ignore_ascii_case(&manifest.id))
                .map(|(_, st, p, rd, ba, sl, oc)| (*st, *p, rd.clone(), ba.clone(), sl.clone(), *oc))
                .unwrap_or((
                    DriverState::Available,
                    None,
                    String::new(),
                    String::new(),
                    String::from("Idle"),
                    0,
                ));

            serial_println!(
                "[ARTDRV] Discovered '{}' (id='{}', v{}, {}, class={}, {} B, fw={} B, sig='{}')",
                manifest.name,
                manifest.id,
                manifest.version,
                if is_sys { "System" } else { "3rd-Party" },
                drv_class::name(manifest.class_id),
                bytes.len(),
                fw_bytes,
                sig_status.short_label()
            );

            discovered.push(InstalledDriver {
                path: full_path,
                is_system: is_sys || (hdr.flags & ARTDRV_FLAG_SYSTEM) != 0,
                flags: hdr.flags,
                file_size: bytes.len(),
                firmware_bytes: fw_bytes,
                manifest,
                signature: sig_status,
                state,
                pid,
                registered_device: reg_dev,
                bus_addr,
                status_line,
                ops_count,
            });
        }
    }

    let count = discovered.len();
    DRV_MGR.lock().drivers = discovered;
    count
}

/// Scans driver directories and auto-loads trusted drivers with `autoload=true` matching present hardware.
pub fn init_and_autoload() -> (usize, usize) {
    let found = scan_installed_drivers();
    let to_load: Vec<(String, String)> = {
        let mgr = DRV_MGR.lock();
        let pci_all = pci::enumerate_all();
        let mut list = Vec::new();
        for d in &mgr.drivers {
            let auto = d.manifest.autoload || (d.flags & ARTDRV_FLAG_AUTOLOAD) != 0;
            if !auto || !d.signature.is_trusted() {
                continue;
            }
            let hw_ok = if d.manifest.bus == "pci" {
                pci_all.iter().any(|p| pci_matches_rules(&d.manifest.pci_match, p))
            } else {
                true
            };
            if hw_ok {
                list.push((d.manifest.id.clone(), d.path.clone()));
            }
        }
        list
    };

    let mut loaded = 0usize;
    for (id, path) in to_load {
        match load_driver(&path, false) {
            Ok(_) => loaded += 1,
            Err(e) => serial_println!("[ARTDRV] Autoload '{}' skipped: {}", id, e),
        }
    }
    serial_println!(
        "[ARTDRV] Driver Manager ready: {} discovered, {} auto-loaded.",
        found,
        loaded
    );
    (found, loaded)
}

/// Inspects a `.artdrv` container by VFS path or registered driver ID.
pub fn inspect_driver(path_or_id: &str) -> Result<ArtDrvInspection, &'static str> {
    let vfs_path = resolve_driver_path(path_or_id)?;
    let bytes = fs::read_file(&vfs_path)?;
    let header = verify_package(&bytes)?;
    let signature = verify_artdrv_bytes(&bytes)?;

    let slug = vfs_path
        .rsplit('/')
        .next()
        .unwrap_or("driver")
        .trim_end_matches(".artdrv")
        .trim_end_matches(".ARTDRV");
    let manifest = if let Some(m) = find_section(&bytes, drv_section::MANIFEST) {
        ArtDrvManifest::parse(core::str::from_utf8(m).unwrap_or(""), slug)
    } else {
        ArtDrvManifest::parse("", slug)
    };

    let mut sections = Vec::with_capacity(header.section_count as usize);
    for i in 0..(header.section_count as usize) {
        if let Some(sec) = get_section_entry(&bytes, i) {
            sections.push(sec);
        }
    }

    let matched_pci = pci::enumerate_all()
        .into_iter()
        .filter(|p| pci_matches_rules(&manifest.pci_match, p))
        .collect();

    Ok(ArtDrvInspection {
        header,
        manifest,
        sections,
        signature,
        matched_pci,
    })
}

fn resolve_driver_path(path_or_id: &str) -> Result<String, &'static str> {
    let q = path_or_id.trim();
    if q.starts_with('/') {
        return Ok(String::from(q));
    }
    let mgr = DRV_MGR.lock();
    if let Some(d) = mgr.drivers.iter().find(|d| {
        d.manifest.id.eq_ignore_ascii_case(q)
            || d.manifest.name.eq_ignore_ascii_case(q)
            || d.path
                .rsplit('/')
                .next()
                .map(|f| {
                    f.eq_ignore_ascii_case(q)
                        || f.trim_end_matches(".artdrv").eq_ignore_ascii_case(q)
                })
                .unwrap_or(false)
    }) {
        return Ok(d.path.clone());
    }
    Err("ARTDRV: Driver not found (try full path or 'drv list')")
}

/// Verifies, grants hardware access, and spawns an isolated Ring 3 `.artdrv` driver process.
pub fn load_driver(path_or_id: &str, allow_untrusted: bool) -> Result<u64, &'static str> {
    let vfs_path = resolve_driver_path(path_or_id)?;
    let bytes = fs::read_file(&vfs_path)?;
    let hdr = verify_package(&bytes)?;
    let sig_status = verify_artdrv_bytes(&bytes)?;
    if sig_status.is_tampered() {
        return Err("ARTDRV: Refused to load tampered Ed25519 signature");
    }
    if !sig_status.is_trusted() && !allow_untrusted {
        return Err("ARTDRV: Untrusted/unsigned 3rd-party driver (trust key or pass --allow-unsigned)");
    }

    let elf_slice =
        find_section(&bytes, drv_section::ELF64).ok_or("ARTDRV: Missing ELF64 section")?;
    let slug = vfs_path
        .rsplit('/')
        .next()
        .unwrap_or("driver")
        .trim_end_matches(".artdrv")
        .trim_end_matches(".ARTDRV");
    let manifest = if let Some(m) = find_section(&bytes, drv_section::MANIFEST) {
        ArtDrvManifest::parse(core::str::from_utf8(m).unwrap_or(""), slug)
    } else {
        ArtDrvManifest::parse("", slug)
    };

    if manifest.api_version > ARTDRV_ABI_VERSION {
        return Err("ARTDRV: Driver requires a newer kernel Driver ABI version");
    }

    // Reject duplicate concurrent instance of the same driver ID
    {
        let mgr = DRV_MGR.lock();
        if mgr.grants.iter().any(|g| g.driver_id.eq_ignore_ascii_case(&manifest.id)) {
            return Err("ARTDRV: Driver is already loaded");
        }
    }

    let allowed_pci: Vec<PciDeviceRecord> = pci::enumerate_all()
        .into_iter()
        .filter(|p| pci_matches_rules(&manifest.pci_match, p))
        .collect();

    if manifest.bus == "pci" && !manifest.pci_match.is_empty() && allowed_pci.is_empty() {
        return Err("ARTDRV: No matching PCI hardware detected on bus");
    }

    let mut allowed_io_ports = manifest.io_ports.clone();
    if manifest.pci_io_bars != 0 {
        for p in &allowed_pci {
            for b in 0u8..6 {
                if (manifest.pci_io_bars & (1 << b)) != 0 {
                    if let Some(base) = pci::read_io_bar(p.bus, p.device, p.function, b) {
                        allowed_io_ports.push((base, base.saturating_add(255)));
                    }
                }
            }
        }
    }

    let caps = AppCapabilities(AppCapabilities::STORAGE_APPDATA | AppCapabilities::DRIVER_HW);
    let (pid, entry) = elf_loader::spawn_elf_from_bytes_sandboxed_paused(
        &manifest.name,
        &manifest.id,
        &vfs_path,
        elf_slice,
        &manifest.id,
        caps,
    )?;

    let mut cached_bars: Vec<(u8, u8, u8, [(u64, u64); 6])> = Vec::with_capacity(allowed_pci.len());
    for p in &allowed_pci {
        let mut bars = [(0u64, 0u64); 6];
        for b in 0u8..6 {
            if (manifest.mmio_bars & (1 << b)) != 0 {
                let phys = pci::read_bar_phys(p.bus, p.device, p.function, b);
                let sz = if phys != 0 {
                    pci::probe_bar_size(p.bus, p.device, p.function, b)
                } else {
                    0
                };
                bars[b as usize] = (phys, sz);
            }
        }
        cached_bars.push((p.bus, p.device, p.function, bars));
    }

    let grant = DriverGrant {
        pid,
        driver_id: manifest.id.clone(),
        vfs_path: vfs_path.clone(),
        class_id: manifest.class_id,
        allowed_pci: allowed_pci.clone(),
        cached_bars,
        busmaster_devs: Vec::new(),
        allowed_bars: manifest.mmio_bars,
        allowed_pci_io_bars: manifest.pci_io_bars,
        allowed_io_ports,
        dma_max_bytes: (manifest.dma_max_kib as usize).saturating_mul(1024),
        dma_used_bytes: 0,
        dma_allocs: Vec::new(),
        mmio_maps: Vec::new(),
    };

    {
        let mut mgr = DRV_MGR.lock();
        mgr.grants.push(grant);
        if let Some(d) = mgr
            .drivers
            .iter_mut()
            .find(|d| d.manifest.id.eq_ignore_ascii_case(&manifest.id))
        {
            d.state = DriverState::Starting;
            d.pid = Some(pid);
            d.status_line = String::from("Probing hardware...");
        } else {
            mgr.drivers.push(InstalledDriver {
                path: vfs_path.clone(),
                is_system: (hdr.flags & ARTDRV_FLAG_SYSTEM) != 0,
                flags: hdr.flags,
                file_size: bytes.len(),
                firmware_bytes: find_section(&bytes, drv_section::FIRMWARE)
                    .map(|b| b.len())
                    .unwrap_or(0),
                manifest: manifest.clone(),
                signature: sig_status.clone(),
                state: DriverState::Starting,
                pid: Some(pid),
                registered_device: String::new(),
                bus_addr: String::new(),
                status_line: String::from("Probing hardware..."),
                ops_count: 0,
            });
        }
    }

    // Wake driver process only AFTER its hardware grant & metadata are installed in `DRV_MGR`.
    crate::task::mark_task_ready(pid);

    serial_println!(
        "[ARTDRV] Loaded '{}' v{} (id='{}', {}) -> PID={} entry=0x{:X} pci_grants={} bars=0x{:02x} dma_cap={}KiB sig='{}'",
        manifest.name,
        manifest.version,
        manifest.id,
        if (hdr.flags & ARTDRV_FLAG_THIRD_PARTY) != 0 {
            "3rd-Party"
        } else {
            "System"
        },
        pid,
        entry,
        allowed_pci.len(),
        manifest.mmio_bars,
        manifest.dma_max_kib,
        sig_status.short_label()
    );
    Ok(pid)
}

/// Unloads an active `.artdrv` driver by driver ID or PID and reclaims all hardware resources.
pub fn unload_driver(id_or_pid: &str) -> Result<(), &'static str> {
    let target_pid = if let Ok(p) = id_or_pid.trim().parse::<u64>() {
        let mgr = DRV_MGR.lock();
        if mgr.grants.iter().any(|g| g.pid == p) {
            p
        } else {
            return Err("ARTDRV: No active driver with that PID");
        }
    } else {
        let mgr = DRV_MGR.lock();
        mgr.grants
            .iter()
            .find(|g| g.driver_id.eq_ignore_ascii_case(id_or_pid.trim()))
            .map(|g| g.pid)
            .ok_or("ARTDRV: Driver is not currently loaded")?
    };

    if !crate::task::kill_pid_force(target_pid) {
        on_pid_exit(target_pid, false);
    }
    Ok(())
}

/// Restarts a `.artdrv` driver service by ID, filename, or active PID (stops if running, then reloads).
pub fn restart_driver(id_or_pid: &str) -> Result<u64, &'static str> {
    let resolved_path = if let Ok(p) = id_or_pid.trim().parse::<u64>() {
        let mgr = DRV_MGR.lock();
        mgr.grants
            .iter()
            .find(|g| g.pid == p)
            .map(|g| g.vfs_path.clone())
            .ok_or("ARTDRV: No active driver with that PID")?
    } else {
        resolve_driver_path(id_or_pid)?
    };
    let drv_id = {
        let mgr = DRV_MGR.lock();
        mgr.drivers
            .iter()
            .find(|d| d.path.eq_ignore_ascii_case(&resolved_path))
            .map(|d| d.manifest.id.clone())
    };
    if let Some(id) = drv_id {
        let _ = unload_driver(&id);
    } else {
        let _ = unload_driver(id_or_pid);
    }
    load_driver(&resolved_path, false)
}

/// Returns `Some((driver_id, display_name))` when `pid` belongs to an active protected `.artdrv` service.
pub fn is_protected_driver_pid(pid: u64) -> Option<(String, String)> {
    let mgr = DRV_MGR.lock();
    let grant = mgr.grants.iter().find(|g| g.pid == pid)?;
    let disp_name = mgr
        .drivers
        .iter()
        .find(|d| d.manifest.id.eq_ignore_ascii_case(&grant.driver_id))
        .map(|d| d.manifest.name.clone())
        .unwrap_or_else(|| grant.driver_id.clone());
    Some((grant.driver_id.clone(), disp_name))
}

/// Validates and installs a 3rd-party `.artdrv` package into `/Artan/Drivers/`.
pub fn install_driver(src_vfs_path: &str) -> Result<String, &'static str> {
    if !crate::security::can_write_system() {
        return Err("ARTDRV: Administrator privileges required to install drivers");
    }
    let bytes = fs::read_file(src_vfs_path)?;
    let _hdr = verify_package(&bytes)?;
    let sig = verify_artdrv_bytes(&bytes)?;
    if sig.is_tampered() {
        return Err("ARTDRV: Cannot install package with tampered Ed25519 signature");
    }

    let slug = src_vfs_path
        .rsplit('/')
        .next()
        .unwrap_or("vendor_drv")
        .trim_end_matches(".artdrv")
        .trim_end_matches(".ARTDRV");
    let clean_slug: String = slug
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let dest = format!(
        "{}/{}.artdrv",
        crate::constants::PATH.DIR.USER_DRIVERS,
        if clean_slug.is_empty() { "driver" } else { &clean_slug }
    );
    let _ = fs::create_dir("/Artan");
    let _ = fs::create_dir(crate::constants::PATH.DIR.USER_DRIVERS);
    fs::write_file(&dest, &bytes)?;
    let _ = fs::sync();
    let _ = scan_installed_drivers();
    serial_println!(
        "[ARTDRV] Installed 3rd-party driver '{}' -> '{}' (sig='{}')",
        src_vfs_path,
        dest,
        sig.short_label()
    );
    Ok(dest)
}

/// Invoked automatically when a Ring 3 process exits or crashes: revokes grants and frees all DMA frames.
pub fn on_pid_exit(pid: u64, crashed: bool) {
    let removed = {
        let mut mgr = DRV_MGR.lock();
        let Some(pos) = mgr.grants.iter().position(|g| g.pid == pid) else {
            return;
        };
        let grant = mgr.grants.remove(pos);
        if let Some(d) = mgr
            .drivers
            .iter_mut()
            .find(|d| d.manifest.id.eq_ignore_ascii_case(&grant.driver_id))
        {
            d.state = if crashed {
                DriverState::Crashed
            } else {
                DriverState::Stopped
            };
            d.pid = None;
            if crashed {
                d.status_line = String::from("Isolated crash (kernel safe)");
            }
        }
        grant
    };

    // Quiesce PCI Bus Master DMA on all owned devices BEFORE returning DMA physical frames to PMM!
    let mut quiesced_dma = 0usize;
    let mut to_quiesce: Vec<(u8, u8, u8)> = removed.busmaster_devs.clone();
    if !removed.dma_allocs.is_empty() {
        for p in &removed.allowed_pci {
            let bdf = (p.bus, p.device, p.function);
            if !to_quiesce.contains(&bdf) {
                to_quiesce.push(bdf);
            }
        }
    }
    for (b, d, f) in to_quiesce {
        pci::disable_bus_master(b, d, f);
        quiesced_dma += 1;
    }
    if quiesced_dma > 0 {
        crate::drivers::apic::delay_us(100);
    }

    let mut freed_frames = 0usize;
    for dma in &removed.dma_allocs {
        for p in 0..dma.pages {
            let _ = pmm::free_frame(dma.phys_addr + (p as u64) * vmm::PAGE_SIZE);
            freed_frames += 1;
        }
    }
    let mmio_pages: usize = removed.mmio_maps.iter().map(|m| m.pages).sum();
    let first_mmio = removed.mmio_maps.first().map(|m| m.user_vaddr).unwrap_or(0);
    crate::drivers::bluetooth::on_driver_exit(pid);
    crate::drivers::battery::on_driver_exit(pid);
    crate::drivers::gpu::on_driver_exit(pid);
    crate::drivers::display::on_driver_exit(pid);
    crate::drivers::audio::on_driver_exit(pid);
    crate::drivers::camera::on_driver_exit(pid);
    crate::drivers::net::on_driver_exit(pid);
    crate::drivers::usb_xhci::on_driver_exit(pid);
    serial_println!(
        "[ARTDRV] Unloaded '{}' (PID={}, crashed={}) — quiesced {} PCI BusMaster(s), revoked {} MMIO map(s) ({} pages, base0=0x{:X}), freed {} DMA frame(s).",
        removed.driver_id,
        pid,
        crashed,
        quiesced_dma,
        removed.mmio_maps.len(),
        mmio_pages,
        first_mmio,
        freed_frames
    );
}

// ============================================================================
// Syscall Grant Implementations (`SYS_DRV_OP` handlers)
// ============================================================================

pub fn op_register(
    pid: u64,
    dev_name: &str,
    class_id: u32,
    bus_addr: &str,
) -> Result<(), &'static str> {
    let mut mgr = DRV_MGR.lock();
    let drv_id = mgr
        .grants
        .iter()
        .find(|g| g.pid == pid)
        .map(|g| g.driver_id.clone())
        .ok_or("ARTDRV: Caller has no driver grant")?;
    if let Some(d) = mgr
        .drivers
        .iter_mut()
        .find(|d| d.manifest.id.eq_ignore_ascii_case(&drv_id))
    {
        d.state = DriverState::Running;
        d.manifest.class_id = class_id;
        d.registered_device = String::from(dev_name);
        d.bus_addr = String::from(bus_addr);
        d.status_line = String::from("Active");
    }
    serial_println!(
        "[ARTDRV] Registered '{}' (PID={}) -> device='{}' class={} bus='{}'",
        drv_id,
        pid,
        dev_name,
        drv_class::name(class_id),
        bus_addr
    );
    Ok(())
}

pub fn op_set_status(pid: u64, status: &str, ops_count: u64) -> Result<(), &'static str> {
    let mut mgr = DRV_MGR.lock();
    let drv_id = mgr
        .grants
        .iter()
        .find(|g| g.pid == pid)
        .map(|g| g.driver_id.clone())
        .ok_or("ARTDRV: Caller has no driver grant")?;
    if let Some(d) = mgr
        .drivers
        .iter_mut()
        .find(|d| d.manifest.id.eq_ignore_ascii_case(&drv_id))
    {
        d.status_line = String::from(status);
        d.ops_count = ops_count;
    }
    Ok(())
}

pub fn op_pci_enum(pid: u64) -> Result<Vec<DrvPciDevice>, &'static str> {
    let mgr = DRV_MGR.lock();
    let grant = mgr
        .grants
        .iter()
        .find(|g| g.pid == pid)
        .ok_or("ARTDRV: Caller has no driver grant")?;
    Ok(grant
        .allowed_pci
        .iter()
        .map(|p| DrvPciDevice {
            bus: p.bus,
            device: p.device,
            function: p.function,
            irq_line: p.irq_line,
            vendor_id: p.vendor_id,
            device_id: p.device_id,
            class_code: p.class_code,
            subclass: p.subclass,
            prog_if: p.prog_if,
            revision: p.revision,
            _pad: 0,
            bar0_phys: p.bar0_phys,
        })
        .collect())
}

fn verify_pci_grant(pid: u64, bus: u8, dev: u8, func: u8) -> Result<(), &'static str> {
    let mgr = DRV_MGR.lock();
    let grant = mgr
        .grants
        .iter()
        .find(|g| g.pid == pid)
        .ok_or("ARTDRV: Caller has no driver grant")?;
    if grant
        .allowed_pci
        .iter()
        .any(|p| p.bus == bus && p.device == dev && p.function == func)
    {
        Ok(())
    } else {
        serial_println!(
            "[ARTDRV-SEC] Denied PID={} ('{}') unauthorized PCI access {:02x}:{:02x}.{}",
            pid,
            grant.driver_id,
            bus,
            dev,
            func
        );
        Err("ARTDRV: Unauthorized PCI device")
    }
}

pub fn op_pci_cfg_read(pid: u64, bus: u8, dev: u8, func: u8, off: u8) -> Result<u32, &'static str> {
    verify_pci_grant(pid, bus, dev, func)?;
    Ok(pci::pci_read_u32(bus, dev, func, off & 0xFC))
}

pub fn op_pci_cfg_write(
    pid: u64,
    bus: u8,
    dev: u8,
    func: u8,
    off: u8,
    val: u32,
) -> Result<(), &'static str> {
    verify_pci_grant(pid, bus, dev, func)?;
    let aligned_off = off & 0xFC;
    // Block all writes to the standard 64-byte PCI Type 0 header (0x00..0x3F): prevents reprogramming
    // BAR0..BAR5 (0x10..0x24), Expansion ROM (0x30), Command/Status (0x04), or IRQ routing (0x3C).
    if aligned_off < 0x40 {
        serial_println!(
            "[ARTDRV-SEC] Denied PID={} write to protected PCI header/BAR offset 0x{:02x} on {:02x}:{:02x}.{}",
            pid,
            aligned_off,
            bus,
            dev,
            func
        );
        return Err("ARTDRV: Write to protected PCI header/BAR register denied");
    }
    pci::pci_write_u32(bus, dev, func, aligned_off, val);
    Ok(())
}

pub fn op_pci_enable_busmaster(pid: u64, bus: u8, dev: u8, func: u8) -> Result<(), &'static str> {
    verify_pci_grant(pid, bus, dev, func)?;
    pci::enable_bus_master_and_mmio(bus, dev, func);
    let mut mgr = DRV_MGR.lock();
    if let Some(grant) = mgr.grants.iter_mut().find(|g| g.pid == pid) {
        let bdf = (bus, dev, func);
        if !grant.busmaster_devs.contains(&bdf) {
            grant.busmaster_devs.push(bdf);
        }
    }
    Ok(())
}

pub fn op_map_bar(
    pid: u64,
    bus: u8,
    dev: u8,
    func: u8,
    bar_idx: u8,
    req_len: usize,
) -> Result<(u64, u64, usize), &'static str> {
    verify_pci_grant(pid, bus, dev, func)?;
    if bar_idx > 5 {
        return Err("ARTDRV: Invalid PCI BAR index");
    }
    let (bar_phys, bar_size) = {
        let mgr = DRV_MGR.lock();
        let grant = mgr
            .grants
            .iter()
            .find(|g| g.pid == pid)
            .ok_or("ARTDRV: Caller has no driver grant")?;
        if (grant.allowed_bars & (1 << bar_idx)) == 0 {
            serial_println!(
                "[ARTDRV-SEC] Denied PID={} ('{}') unauthorized BAR{} map",
                pid,
                grant.driver_id,
                bar_idx
            );
            return Err("ARTDRV: BAR index not granted in driver manifest");
        }
        grant
            .cached_bars
            .iter()
            .find(|&&(b, d, f, _)| b == bus && d == dev && f == func)
            .map(|&(_, _, _, bars)| bars[bar_idx as usize])
            .unwrap_or((0, 0))
    };

    if bar_phys == 0 || bar_size == 0 {
        return Err("ARTDRV: Requested PCI BAR is unassigned or I/O-space");
    }
    let max_pages = (bar_size.div_ceil(vmm::PAGE_SIZE) as usize)
        .clamp(1, MAX_DRIVER_MMIO_BYTES / (vmm::PAGE_SIZE as usize));
    let pages = req_len
        .max(vmm::PAGE_SIZE as usize)
        .div_ceil(vmm::PAGE_SIZE as usize)
        .min(max_pages);
    let aligned_phys = bar_phys & !(vmm::PAGE_SIZE - 1);

    let user_vaddr = crate::task::current_task_map_phys_region(aligned_phys, pages, true)?;
    {
        let mut mgr = DRV_MGR.lock();
        if let Some(grant) = mgr.grants.iter_mut().find(|g| g.pid == pid) {
            grant.mmio_maps.push(MmioMap { user_vaddr, pages });
        }
    }
    Ok((user_vaddr, aligned_phys, pages * (vmm::PAGE_SIZE as usize)))
}

pub fn op_dma_alloc(pid: u64, req_bytes: usize) -> Result<(u64, u64, usize), &'static str> {
    let byte_len = req_bytes.clamp(4096, (MAX_DRIVER_DMA_KIB as usize) * 1024);
    let pages = byte_len.div_ceil(vmm::PAGE_SIZE as usize);
    let actual_bytes = pages * (vmm::PAGE_SIZE as usize);

    {
        let mgr = DRV_MGR.lock();
        let grant = mgr
            .grants
            .iter()
            .find(|g| g.pid == pid)
            .ok_or("ARTDRV: Caller has no driver grant")?;
        if grant.dma_used_bytes.saturating_add(actual_bytes) > grant.dma_max_bytes {
            return Err("ARTDRV: Exceeds manifest dma_max_kib quota");
        }
    }

    let phys_base = pmm::alloc_contiguous_low_zeroed(pages)
        .ok_or("ARTDRV: Out of contiguous <4GiB DMA frames")?;

    let user_vaddr = match crate::task::current_task_map_phys_region(phys_base, pages, true) {
        Ok(v) => v,
        Err(e) => {
            for p in 0..pages {
                let _ = pmm::free_frame(phys_base + (p as u64) * vmm::PAGE_SIZE);
            }
            return Err(e);
        }
    };

    {
        let mut mgr = DRV_MGR.lock();
        if let Some(grant) = mgr.grants.iter_mut().find(|g| g.pid == pid) {
            grant.dma_used_bytes += actual_bytes;
            grant.dma_allocs.push(DmaAlloc {
                user_vaddr,
                phys_addr: phys_base,
                pages,
            });
        }
    }
    Ok((user_vaddr, phys_base, actual_bytes))
}

pub fn op_dma_free(pid: u64, user_vaddr: u64) -> Result<(), &'static str> {
    let alloc = {
        let mut mgr = DRV_MGR.lock();
        let grant = mgr
            .grants
            .iter_mut()
            .find(|g| g.pid == pid)
            .ok_or("ARTDRV: Caller has no driver grant")?;
        let pos = grant
            .dma_allocs
            .iter()
            .position(|a| a.user_vaddr == user_vaddr)
            .ok_or("ARTDRV: Unknown DMA buffer address")?;
        let a = grant.dma_allocs.remove(pos);
        grant.dma_used_bytes = grant
            .dma_used_bytes
            .saturating_sub(a.pages * (vmm::PAGE_SIZE as usize));
        a
    };

    crate::task::current_task_unmap_region(alloc.user_vaddr, alloc.pages);
    for p in 0..alloc.pages {
        let _ = pmm::free_frame(alloc.phys_addr + (p as u64) * vmm::PAGE_SIZE);
    }
    Ok(())
}

fn verify_io_port_grant(pid: u64, port: u16, width: u8) -> Result<(), &'static str> {
    let end_port = port.saturating_add((width.saturating_sub(1)) as u16);
    let mgr = DRV_MGR.lock();
    let grant = mgr
        .grants
        .iter()
        .find(|g| g.pid == pid)
        .ok_or("ARTDRV: Caller has no driver grant")?;
    if grant
        .allowed_io_ports
        .iter()
        .any(|&(lo, hi)| port >= lo && end_port <= hi)
    {
        Ok(())
    } else {
        serial_println!(
            "[ARTDRV-SEC] Denied PID={} ('{}') unauthorized I/O port 0x{:04x}",
            pid,
            grant.driver_id,
            port
        );
        Err("ARTDRV: Port outside driver manifest io_ports grant")
    }
}

pub fn op_io_read(pid: u64, port: u16, width: u8) -> Result<u32, &'static str> {
    verify_io_port_grant(pid, port, width)?;
    unsafe {
        match width {
            1 => Ok(crate::io::inb(port) as u32),
            2 => Ok(crate::io::inw(port) as u32),
            4 => Ok(crate::io::inl(port)),
            _ => Err("ARTDRV: Invalid I/O width (use 1, 2, or 4)"),
        }
    }
}

pub fn op_io_write(pid: u64, port: u16, width: u8, val: u32) -> Result<(), &'static str> {
    verify_io_port_grant(pid, port, width)?;
    unsafe {
        match width {
            1 => crate::io::outb(port, val as u8),
            2 => crate::io::outw(port, val as u16),
            4 => crate::io::outl(port, val),
            _ => return Err("ARTDRV: Invalid I/O width (use 1, 2, or 4)"),
        }
    }
    Ok(())
}

pub fn op_get_firmware(pid: u64) -> Result<Vec<u8>, &'static str> {
    let path = {
        let mgr = DRV_MGR.lock();
        mgr.grants
            .iter()
            .find(|g| g.pid == pid)
            .map(|g| g.vfs_path.clone())
            .ok_or("ARTDRV: Caller has no driver grant")?
    };
    let bytes = fs::read_file(&path)?;
    let _ = verify_package(&bytes)?;
    find_section(&bytes, drv_section::FIRMWARE)
        .map(|s| s.to_vec())
        .ok_or("ARTDRV: No embedded firmware section")
}

pub fn op_publish_event(pid: u64, msg: &str) -> Result<(), &'static str> {
    let mut mgr = DRV_MGR.lock();
    let drv_id = mgr
        .grants
        .iter()
        .find(|g| g.pid == pid)
        .map(|g| g.driver_id.clone())
        .ok_or("ARTDRV: Caller has no driver grant")?;
    let entry = format!("[{}] {}", drv_id, msg);
    if mgr.recent_events.len() >= 32 {
        mgr.recent_events.remove(0);
    }
    mgr.recent_events.push(entry);
    serial_println!("[ARTDRV-EVT] [{}] {}", drv_id, msg);
    Ok(())
}

/// Returns the x86 I/O-space BAR base port (`bar_idx` in `0..=5`) for an authorized PCI device.
pub fn op_get_pci_io_bar(
    pid: u64,
    bus: u8,
    dev: u8,
    func: u8,
    bar_idx: u8,
) -> Result<u16, &'static str> {
    verify_pci_grant(pid, bus, dev, func)?;
    if bar_idx > 5 {
        return Err("ARTDRV: Invalid PCI BAR index");
    }
    {
        let mgr = DRV_MGR.lock();
        let grant = mgr
            .grants
            .iter()
            .find(|g| g.pid == pid)
            .ok_or("ARTDRV: Caller has no driver grant")?;
        if (grant.allowed_pci_io_bars & (1 << bar_idx)) == 0 {
            return Err("ARTDRV: PCI I/O BAR not granted in manifest pci_io_bars");
        }
    }
    pci::read_io_bar(bus, dev, func, bar_idx).ok_or("ARTDRV: Requested PCI BAR is not I/O-space")
}

/// Publishes hardware state from an authorized `.artdrv` driver to its kernel Class Subsystem.
pub fn op_publish_state(
    pid: u64,
    desc: &artan_shared::DrvOpDesc,
    in_str: &str,
    extra_str: &str,
) -> Result<(), &'static str> {
    let grant_class = {
        let mgr = DRV_MGR.lock();
        mgr.grants
            .iter()
            .find(|g| g.pid == pid)
            .map(|g| g.class_id)
            .ok_or("ARTDRV: Caller has no driver grant")?
    };

    match desc.value_or_class {
        drv_class::BLUETOOTH if grant_class == drv_class::BLUETOOTH => {
            let hw_present = (desc.flags_or_aux & 1) != 0;
            crate::drivers::bluetooth::register_artdrv(pid, in_str, hw_present);
            Ok(())
        }
        drv_class::POWER if grant_class == drv_class::POWER => {
            let ec_detected = (desc.flags_or_aux & 1) != 0;
            let battery_present = (desc.flags_or_aux & 2) != 0;
            let ac_online = (desc.flags_or_aux & 4) != 0;
            let charging = (desc.flags_or_aux & 8) != 0;
            let percent = ((desc.flags_or_aux >> 8) & 0xFF) as u8;
            let ec_stat = (desc.port_or_offset & 0xFF) as u8;
            crate::drivers::battery::update_from_artdrv(
                pid,
                ec_detected,
                battery_present,
                ac_online,
                charging,
                percent,
                ec_stat,
            );
            Ok(())
        }
        drv_class::DISPLAY if grant_class == drv_class::DISPLAY => {
            if desc.bar_or_width == 0 {
                // GPU PCI adapter registration
                let vendor_id = (desc.port_or_offset & 0xFFFF) as u16;
                let device_id = ((desc.port_or_offset >> 16) & 0xFFFF) as u16;
                let revision = (desc.flags_or_aux & 0xFF) as u8;
                let irq_line = ((desc.flags_or_aux >> 8) & 0xFF) as u8;
                let rec = crate::drivers::gpu::GpuDeviceInfo {
                    owner_pid: pid,
                    name: String::from(in_str),
                    pci_addr: format!("{:02x}:{:02x}.{}", desc.bus, desc.device, desc.function),
                    vendor_id,
                    device_id,
                    revision,
                    irq_line,
                    bar0_phys: desc.phys_addr,
                    backend: String::from(extra_str),
                };
                crate::drivers::gpu::register_artdrv_adapter(rec);
                Ok(())
            } else {
                // Display Modeset backend registration (`bar_or_width == 1`)
                let backend_raw = (desc.flags_or_aux & 0xFF) as u8;
                crate::drivers::display::register_artdrv_modeset(pid, backend_raw, in_str);
                Ok(())
            }
        }
        drv_class::AUDIO if grant_class == drv_class::AUDIO => {
            let f = desc.flags_or_aux;
            if desc.bar_or_width == 0 {
                let hda_present = (f & 1) != 0;
                let dma_ready = (f & 2) != 0;
                let backend_raw = ((f >> 2) & 0x3) as u8;
                let dac_nid = ((f >> 8) & 0xFF) as u8;
                let pin_nid = ((f >> 16) & 0xFF) as u8;
                let hda_maj = ((f >> 24) & 0x0F) as u8;
                let hda_min = ((f >> 28) & 0x0F) as u8;
                let codec_mask = (desc.port_or_offset & 0xFFFF) as u16;
                crate::drivers::audio::register_artdrv(
                    pid,
                    in_str,
                    backend_raw,
                    hda_present,
                    (hda_maj, hda_min),
                    codec_mask,
                    dac_nid,
                    pin_nid,
                    dma_ready,
                );
            } else {
                let hp_plugged = (f & 1) != 0;
                let mic_present = (f & 2) != 0;
                let spk_present = (f & 4) != 0;
                let mic_dma_ready = (f & 8) != 0;
                let active_is_hp = (f & 16) != 0;
                let adc_nid = ((f >> 8) & 0xFF) as u8;
                let hp_pin = ((f >> 16) & 0xFF) as u8;
                let mic_pin = ((f >> 24) & 0xFF) as u8;
                crate::drivers::audio::update_endpoints_from_artdrv(
                    pid,
                    hp_plugged,
                    mic_present,
                    spk_present,
                    adc_nid,
                    hp_pin,
                    mic_pin,
                    mic_dma_ready,
                    active_is_hp,
                );
            }
            Ok(())
        }
        drv_class::NETWORK if grant_class == drv_class::NETWORK => {
            let mut mac = [0u8; 6];
            mac.copy_from_slice(&desc.extra[0..6]);
            let link_up = (desc.flags_or_aux & 1) != 0;
            let speed_mbps = desc.port_or_offset;
            crate::drivers::net::register_artdrv_nic(pid, in_str, mac, link_up, speed_mbps);
            Ok(())
        }
        drv_class::USB if grant_class == drv_class::USB => {
            if desc.bar_or_width == 0 {
                // USB Host Controller registration
                let ver_maj = (desc.port_or_offset & 0xFF) as u8;
                let ver_min = ((desc.port_or_offset >> 8) & 0xFF) as u8;
                let max_slots = ((desc.port_or_offset >> 16) & 0xFF) as u8;
                let max_ports = ((desc.port_or_offset >> 24) & 0xFF) as u8;
                let connected_ports = (desc.flags_or_aux & 0xFF) as u8;
                let kind_code = ((desc.flags_or_aux >> 8) & 0xFF) as u8;
                let pci_addr = format!("{:02x}:{:02x}.{}", desc.bus, desc.device, desc.function);
                crate::drivers::usb_xhci::register_artdrv_controller(
                    pid,
                    kind_code,
                    in_str,
                    pci_addr,
                    (ver_maj, ver_min),
                    max_slots,
                    max_ports,
                    connected_ports,
                    desc.phys_addr,
                );
                Ok(())
            } else if desc.bar_or_width == 1 {
                // USB HID Device registration (`bar_or_width == 1`)
                let kind_code = (desc.flags_or_aux & 0xFF) as u8;
                let speed_code = ((desc.flags_or_aux >> 8) & 0xFF) as u8;
                let max_packet = ((desc.flags_or_aux >> 16) & 0xFFFF) as u16;
                let vid = (desc.port_or_offset & 0xFFFF) as u16;
                let pid_usb = ((desc.port_or_offset >> 16) & 0xFFFF) as u16;
                crate::drivers::usb_xhci::register_artdrv_hid(
                    pid,
                    kind_code,
                    desc.bus,      // port
                    desc.device,   // slot_id
                    vid,
                    pid_usb,
                    speed_code,
                    desc.function, // endpoint_dci
                    max_packet,
                );
                Ok(())
            } else if desc.bar_or_width == 2 {
                // USB Mass Storage (BOT/SCSI) registration (`bar_or_width == 2`)
                let vid = (desc.port_or_offset & 0xFFFF) as u16;
                let pid_usb = ((desc.port_or_offset >> 16) & 0xFFFF) as u16;
                crate::drivers::usb_xhci::register_artdrv_msc(
                    pid,
                    desc.bus,      // port
                    desc.device,   // slot_id
                    vid,
                    pid_usb,
                    desc.function, // speed_code
                    desc.byte_len, // total_sectors
                    desc.flags_or_aux, // block_size
                    in_str,
                );
                Ok(())
            } else if desc.bar_or_width == 3 {
                // USB Port Hot-Unplug (`bar_or_width == 3`)
                crate::drivers::usb_xhci::detach_artdrv_port(pid, desc.bus);
                Ok(())
            } else if desc.bar_or_width == 4 {
                // USB Audio (UAC) / Video (UVC) Class Discovery (`bar_or_width == 4`)
                let vid = (desc.port_or_offset & 0xFFFF) as u16;
                let pid_usb = ((desc.port_or_offset >> 16) & 0xFFFF) as u16;
                crate::drivers::usb_xhci::register_artdrv_class_device(
                    pid,
                    (desc.flags_or_aux & 0xFF) as u8,
                    desc.bus,
                    desc.device,
                    vid,
                    pid_usb,
                    desc.function,
                    in_str,
                );
                Ok(())
            } else {
                Err("ARTDRV: Unknown USB PUBLISH_STATE kind")
            }
        }
        drv_class::CAMERA if grant_class == drv_class::CAMERA => {
            let hw_uvc = (desc.flags_or_aux & 1) != 0;
            let fps = ((desc.flags_or_aux >> 8) & 0xFF).max(5);
            let w = (desc.port_or_offset >> 16) & 0xFFFF;
            let h = desc.port_or_offset & 0xFFFF;
            crate::drivers::camera::register_artdrv(pid, in_str, hw_uvc, w, h, fps);
            Ok(())
        }
        _ => Err("ARTDRV: Class mismatch or unsupported PUBLISH_STATE target"),
    }
}

/// Polls pending class-subsystem work for an authorized `.artdrv` driver (`DISPLAY` modeset or `AUDIO` PCM).
pub fn op_poll_work(
    pid: u64,
    desc: &mut artan_shared::DrvOpDesc,
    out_buf: Option<&mut [u8]>,
) -> Result<(), &'static str> {
    let grant_class = {
        let mgr = DRV_MGR.lock();
        mgr.grants
            .iter()
            .find(|g| g.pid == pid)
            .map(|g| g.class_id)
            .ok_or("ARTDRV: Caller has no driver grant")?
    };

    match desc.value_or_class {
        drv_class::DISPLAY if grant_class == drv_class::DISPLAY => {
            if let Some((w, h)) = crate::drivers::display::poll_modeset_work(pid) {
                desc.flags_or_aux = 1;
                desc.port_or_offset = (w << 16) | (h & 0xFFFF);
            } else {
                desc.flags_or_aux = 0;
            }
            Ok(())
        }
        drv_class::AUDIO if grant_class == drv_class::AUDIO => {
            let vol = crate::drivers::audio::volume() as u32;
            let muted = if crate::drivers::audio::is_muted() { 1u32 } else { 0u32 };
            let out_mode = (crate::drivers::audio::output_mode() as u32) & 0x03;
            let mic_rec = if crate::drivers::audio::is_mic_recording() { 1u32 } else { 0u32 };
            desc.port_or_offset = vol | (muted << 8) | (out_mode << 16) | (mic_rec << 19);
            if let Some(buf) = out_buf {
                let n = crate::drivers::audio::poll_pcm_work(pid, buf);
                desc.out_len = n as u64;
                desc.flags_or_aux = if n > 0 { 1 } else { 0 };
            } else {
                desc.out_len = 0;
                desc.flags_or_aux = 0;
            }
            Ok(())
        }
        drv_class::NETWORK if grant_class == drv_class::NETWORK => {
            if let Some(buf) = out_buf {
                let n = crate::drivers::net::poll_artdrv_tx(pid, buf);
                desc.out_len = n as u64;
                desc.flags_or_aux = if n > 0 { 1 } else { 0 };
            } else {
                desc.out_len = 0;
                desc.flags_or_aux = 0;
            }
            Ok(())
        }
        drv_class::USB if grant_class == drv_class::USB => {
            if let Some((job_id, usb_idx, slot_id, op, lba, count, copied)) =
                crate::drivers::usb_xhci::poll_msc_work(pid, out_buf)
            {
                desc.flags_or_aux = 1;
                desc.port_or_offset = job_id;
                desc.bus = usb_idx;
                desc.device = slot_id;
                desc.function = op;
                desc.phys_addr = lba;
                desc.byte_len = count as u64;
                desc.out_len = copied as u64;
            } else {
                desc.flags_or_aux = 0;
                desc.out_len = 0;
            }
            Ok(())
        }
        drv_class::CAMERA if grant_class == drv_class::CAMERA => {
            if let Some((streaming, res_mode)) = crate::drivers::camera::poll_driver_work(pid) {
                desc.flags_or_aux = if streaming { 1 } else { 0 };
                desc.port_or_offset = res_mode;
                Ok(())
            } else {
                Err("ARTDRV: Camera driver not registered")
            }
        }
        _ => Err("ARTDRV: Unsupported POLL_WORK class"),
    }
}

/// Reports completion of a class-subsystem work item (`DISPLAY` modeset, `AUDIO` PCM, `NETWORK` RX, `USB` HID).
pub fn op_complete_work(
    pid: u64,
    desc: &artan_shared::DrvOpDesc,
    in_bytes: Option<&[u8]>,
) -> Result<(), &'static str> {
    let grant_class = {
        let mgr = DRV_MGR.lock();
        mgr.grants
            .iter()
            .find(|g| g.pid == pid)
            .map(|g| g.class_id)
            .ok_or("ARTDRV: Caller has no driver grant")?
    };

    match desc.value_or_class {
        drv_class::DISPLAY if grant_class == drv_class::DISPLAY => {
            let ok = desc.flags_or_aux != 0;
            if crate::drivers::display::complete_modeset_work(
                pid,
                ok,
                desc.phys_addr,
                desc.port_or_offset,
            ) {
                Ok(())
            } else {
                Err("ARTDRV: No matching display modeset job")
            }
        }
        drv_class::AUDIO if grant_class == drv_class::AUDIO => {
            if desc.bar_or_width == 1 {
                let pcm = in_bytes.unwrap_or(&[]);
                if crate::drivers::audio::push_mic_pcm_from_artdrv(
                    pid,
                    pcm,
                    (desc.flags_or_aux & 0xFF) as u8,
                ) {
                    Ok(())
                } else {
                    Err("ARTDRV: Audio driver not registered")
                }
            } else if crate::drivers::audio::complete_pcm_work(pid, desc.byte_len) {
                Ok(())
            } else {
                Err("ARTDRV: Audio driver not registered")
            }
        }
        drv_class::NETWORK if grant_class == drv_class::NETWORK => {
            let frame = in_bytes.ok_or("ARTDRV: Missing Ethernet RX frame bytes")?;
            if crate::drivers::net::inject_artdrv_rx(pid, frame) {
                Ok(())
            } else {
                Err("ARTDRV: Network driver not bound")
            }
        }
        drv_class::USB if grant_class == drv_class::USB => {
            let slot_id = desc.device;
            let dci = desc.function;
            match desc.bar_or_width {
                0 => {
                    // USB HID Keyboard 8-byte boot report
                    let rep = in_bytes.ok_or("ARTDRV: Missing HID keyboard report")?;
                    if rep.len() < 8 {
                        return Err("ARTDRV: Short HID keyboard report");
                    }
                    let mut buf = [0u8; 8];
                    buf.copy_from_slice(&rep[..8]);
                    crate::drivers::usb_xhci::inject_artdrv_keyboard(pid, slot_id, dci, &buf);
                    Ok(())
                }
                1 => {
                    // USB HID Absolute Pointer (Tablet)
                    let ax = (desc.port_or_offset >> 16) & 0xFFFF;
                    let ay = desc.port_or_offset & 0xFFFF;
                    let x_max = ((desc.flags_or_aux >> 16) & 0xFFFF).max(1);
                    let y_max = (desc.flags_or_aux & 0xFFFF).max(1);
                    let btns = (desc.byte_len & 0xFF) as u8;
                    let wheel = ((desc.byte_len >> 8) & 0xFF) as u8 as i8;
                    crate::drivers::usb_xhci::inject_artdrv_pointer_abs(
                        pid, slot_id, dci, ax, ay, x_max, y_max, btns, wheel,
                    );
                    Ok(())
                }
                2 => {
                    // USB HID Relative Pointer (Mouse)
                    let dx = ((desc.port_or_offset >> 16) as u16 as i16) as i32;
                    let dy = ((desc.port_or_offset & 0xFFFF) as u16 as i16) as i32;
                    let btns = (desc.byte_len & 0xFF) as u8;
                    let wheel = ((desc.byte_len >> 8) & 0xFF) as u8 as i8;
                    crate::drivers::usb_xhci::inject_artdrv_pointer_rel(
                        pid, slot_id, dci, dx, dy, btns, wheel,
                    );
                    Ok(())
                }
                3 => {
                    // USB Mass Storage SCSI I/O Completion (`bar_or_width == 3`)
                    let job_id = desc.port_or_offset;
                    let ok = desc.flags_or_aux != 0;
                    if crate::drivers::usb_xhci::complete_msc_work(pid, job_id, ok, in_bytes) {
                        Ok(())
                    } else {
                        Err("ARTDRV: No matching USB MSC I/O job")
                    }
                }
                _ => Err("ARTDRV: Unknown USB completion kind"),
            }
        }
        drv_class::CAMERA if grant_class == drv_class::CAMERA => {
            let bytes = in_bytes.ok_or("ARTDRV: Missing camera frame bytes")?;
            let w = (desc.port_or_offset >> 16) & 0xFFFF;
            let h = desc.port_or_offset & 0xFFFF;
            if crate::drivers::camera::push_frame_rgb565(pid, w, h, desc.flags_or_aux, bytes) {
                Ok(())
            } else {
                Err("ARTDRV: Camera frame rejected")
            }
        }
        _ => Err("ARTDRV: Unsupported COMPLETE_WORK class"),
    }
}

/// Formats structured pipe-delimited service records for System Monitor (`Services` tab):
/// `id|name|tier|class|state|pid|sig|bus|status\n`
pub fn format_services_table() -> String {
    let mut out = String::new();
    out.push_str(&crate::ui::shell_svc::format_service_lines());
    out.push_str(&crate::task::artand::format_service_line());
    for d in snapshot_drivers() {
        let tier = if d.is_system { "SYS" } else { "3P" };
        let pid_num = d.pid.unwrap_or(0);
        let clean = |s: &str| s.replace('|', "/").replace('\n', " ");
        out.push_str(&format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
            clean(&d.manifest.id),
            clean(&d.manifest.name),
            tier,
            drv_class::name(d.manifest.class_id),
            d.state.label(),
            pid_num,
            clean(d.signature.short_label()),
            clean(if d.bus_addr.is_empty() {
                d.manifest.bus.as_str()
            } else {
                d.bus_addr.as_str()
            }),
            clean(&d.status_line),
        ));
    }
    out
}

/// Returns a snapshot of all indexed `.artdrv` packages for CLI (`drv list`) & Device Manager.
pub fn snapshot_drivers() -> Vec<InstalledDriver> {
    DRV_MGR.lock().drivers.clone()
}

/// Formats a compact human-readable driver summary for `SYS_QUERY_HW` / `SYS_DRV_OP (LIST_DRIVERS)`.
pub fn format_driver_inventory() -> String {
    let mut out = String::new();
    let list = snapshot_drivers();
    for d in &list {
        let pid_str = d
            .pid
            .map(|p| format!("PID={}", p))
            .unwrap_or_else(|| String::from("-"));
        let dev_str = if d.registered_device.is_empty() {
            d.manifest.name.as_str()
        } else {
            d.registered_device.as_str()
        };
        out.push_str(&format!(
            "[.artdrv:{}] {} v{} ({}, {}, {}) | {} | {}\n",
            if d.is_system { "SYS" } else { "3P" },
            d.manifest.id,
            d.manifest.version,
            drv_class::name(d.manifest.class_id),
            d.state.label(),
            pid_str,
            dev_str,
            d.status_line
        ));
    }
    out
}
