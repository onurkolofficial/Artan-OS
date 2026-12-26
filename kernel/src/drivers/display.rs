//! # Monitor / Display Class Subsystem & `.artdrv` Modeset Bridge (`kernel/src/drivers/display.rs`)
//!
//! Keeps the boot UEFI GOP framebuffer always functional in Ring 0 while delegating
//! hardware multi-resolution modesetting (Bochs VBE/BGA `0x01CE`/`0x01CF` and VMware
//! SVGA II `15AD:0405`) to the isolated Ring 3 system driver
//! `/System/Drivers/display_modeset.artdrv` (`artan.drv.display_modeset`).

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU8, Ordering};

use artan_shared::{FramebufferInfo, PixelFormat, HHDM_OFFSET};

use crate::constants::{parse_bool_flag, DRIVER, PATH};
use crate::drivers::timer;
use crate::memory::vmm;
use crate::sync::IrqSpinLock;
use crate::{arch, fs, serial_println};

pub const DISPLAY_CFG_PATH: &str = PATH.CFG.DISPLAY;

/// Standard desktop resolutions offered by Artan OS Display Settings & `display mode`.
pub const SUPPORTED_MODES: [(u32, u32); 6] = [
    (1024, 768),
    (1280, 720),
    (1366, 768),
    (1440, 900),
    (1600, 900),
    (1920, 1080),
];

/// Multi-monitor display topology mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DisplayLayoutMode {
    Single = 0,
    Extend = 1,
    Mirror = 2,
}

impl DisplayLayoutMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Extend => "extend",
            Self::Mirror => "mirror",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("single") || t.eq_ignore_ascii_case("primary") {
            Some(Self::Single)
        } else if t.eq_ignore_ascii_case("extend") || t.eq_ignore_ascii_case("extended") {
            Some(Self::Extend)
        } else if t.eq_ignore_ascii_case("mirror") || t.eq_ignore_ascii_case("duplicate") {
            Some(Self::Mirror)
        } else {
            None
        }
    }
}

/// Multi-monitor topology state persisted in `/Data/System/display.cfg`.
#[derive(Debug, Clone, Copy)]
pub struct DisplayTopology {
    pub layout: DisplayLayoutMode,
    pub primary_idx: u8,       // 1 or 2
    pub secondary_connected: bool,
    pub secondary_on_left: bool,
    pub secondary_offset_y: i32,
    pub mon2_w: u32,
    pub mon2_h: u32,
}

impl DisplayTopology {
    pub const fn default_single() -> Self {
        Self {
            layout: DisplayLayoutMode::Single,
            primary_idx: 1,
            secondary_connected: false,
            secondary_on_left: false,
            secondary_offset_y: 0,
            mon2_w: 1280,
            mon2_h: 720,
        }
    }

    pub fn monitor_positions(&self, mon1_w: u32) -> ((i32, i32), (i32, i32)) {
        match self.layout {
            DisplayLayoutMode::Single | DisplayLayoutMode::Mirror => ((0, 0), (0, 0)),
            DisplayLayoutMode::Extend => {
                if self.secondary_on_left {
                    ((self.mon2_w as i32, 0), (0, self.secondary_offset_y))
                } else {
                    ((0, 0), (mon1_w as i32, self.secondary_offset_y))
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ModesetBackendKind {
    GopFixed = 0,
    BochsBga = 1,
    VmwareSvga = 2,
}

impl ModesetBackendKind {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::BochsBga,
            2 => Self::VmwareSvga,
            _ => Self::GopFixed,
        }
    }

    pub const fn default_label(self) -> &'static str {
        match self {
            Self::GopFixed => "UEFI GOP (Fixed)",
            Self::BochsBga => "Bochs VBE/BGA (.artdrv)",
            Self::VmwareSvga => "VMware SVGA II (.artdrv)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct DisplaySnapshot {
    pub monitor_name: String,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub bpp: u8,
    pub refresh_hz: u16,
    pub pixel_format: &'static str,
    pub vram_kib: usize,
    pub brightness: u8,
    pub night_light: bool,
    pub scale_pct: u16,
    pub modeset_backend: String,
    pub supports_modeset: bool,
}

struct ModesetJob {
    req_w: u32,
    req_h: u32,
    dispatched: bool,
    done: bool,
    ok: bool,
    fb_phys: u64,
    stride: u32,
}

struct ModesetBridge {
    owner_pid: Option<u64>,
    backend: ModesetBackendKind,
    label: String,
    pending_job: Option<ModesetJob>,
}

static BRIGHTNESS: AtomicU8 = AtomicU8::new(100);
static NIGHT_LIGHT: AtomicBool = AtomicBool::new(false);
static DISPLAY_SCALE_PCT: AtomicU16 = AtomicU16::new(100);
static SUPPORTS_MODESET: AtomicBool = AtomicBool::new(false);
static NATIVE_W: AtomicU32 = AtomicU32::new(1280);
static NATIVE_H: AtomicU32 = AtomicU32::new(720);
static SAVED_PREF_W: AtomicU32 = AtomicU32::new(0);
static SAVED_PREF_H: AtomicU32 = AtomicU32::new(0);
static TOPOLOGY: IrqSpinLock<DisplayTopology> = IrqSpinLock::new(DisplayTopology::default_single());

static MODESET_BRIDGE: IrqSpinLock<ModesetBridge> = IrqSpinLock::new(ModesetBridge {
    owner_pid: None,
    backend: ModesetBackendKind::GopFixed,
    label: String::new(),
    pending_job: None,
});

static ACTIVE_FB: IrqSpinLock<FramebufferInfo> = IrqSpinLock::new(FramebufferInfo {
    base_address: 0,
    size_bytes: 0,
    width: 1280,
    height: 720,
    pixels_per_scanline: 1280,
    pixel_format: PixelFormat::Bgr,
});

static DISPLAY_INFO: IrqSpinLock<DisplaySnapshot> = IrqSpinLock::new(DisplaySnapshot {
    monitor_name: String::new(),
    width: 1280,
    height: 720,
    stride: 1280,
    bpp: 32,
    refresh_hz: 60,
    pixel_format: DRIVER.DISPLAY.PIXEL_FMT.BGRX8888,
    vram_kib: 0,
    brightness: 100,
    night_light: false,
    scale_pct: 100,
    modeset_backend: String::new(),
    supports_modeset: false,
});

/// Initializes core UEFI GOP framebuffer telemetry (hardware modesetting registers via `display_modeset.artdrv`).
pub fn init(fb: FramebufferInfo) {
    *ACTIVE_FB.lock() = fb;
    SUPPORTS_MODESET.store(false, Ordering::Release);
    if fb.width >= 640 && fb.height >= 480 {
        NATIVE_W.store(fb.width, Ordering::Release);
        NATIVE_H.store(fb.height, Ordering::Release);
    }

    // Auto-detect secondary PCI display adapter if present on bus.
    let display_adapters = crate::drivers::pci::enumerate_all()
        .into_iter()
        .filter(|d| d.class_code == 0x03)
        .count();
    if display_adapters > 1 {
        let mut topo = TOPOLOGY.lock();
        topo.secondary_connected = true;
        if topo.layout == DisplayLayoutMode::Single {
            topo.layout = DisplayLayoutMode::Extend;
        }
    }

    let fmt_str = match fb.pixel_format {
        PixelFormat::Rgb => DRIVER.DISPLAY.PIXEL_FMT.RGBX8888,
        PixelFormat::Bgr => DRIVER.DISPLAY.PIXEL_FMT.BGRX8888,
        PixelFormat::Unknown => DRIVER.DISPLAY.PIXEL_FMT.UNKNOWN32,
    };
    let mut info = DISPLAY_INFO.lock();
    info.monitor_name = format!("UEFI GOP Digital Panel ({}x{})", fb.width, fb.height);
    info.width = fb.width;
    info.height = fb.height;
    info.stride = fb.pixels_per_scanline;
    info.bpp = 32;
    info.refresh_hz = 60;
    info.pixel_format = fmt_str;
    info.vram_kib = fb.size_bytes / 1024;
    info.modeset_backend = String::from(ModesetBackendKind::GopFixed.default_label());
    info.supports_modeset = false;
    serial_println!(
        "[DISPLAY] {} stride={} fmt={} vram={}KiB @{}Hz | awaiting display_modeset.artdrv",
        info.monitor_name,
        info.stride,
        fmt_str,
        info.vram_kib,
        info.refresh_hz
    );
}

/// Registers an active Ring 3 `.artdrv` hardware modesetting driver (`BochsBga` or `VmwareSvga`).
pub fn register_artdrv_modeset(pid: u64, backend_raw: u8, label: &str) {
    let backend = ModesetBackendKind::from_u8(backend_raw);
    let effective_label = if label.is_empty() {
        String::from(backend.default_label())
    } else {
        String::from(label)
    };
    let supported = backend != ModesetBackendKind::GopFixed;
    {
        let mut br = MODESET_BRIDGE.lock();
        br.owner_pid = Some(pid);
        br.backend = backend;
        br.label = effective_label.clone();
        br.pending_job = None;
    }
    SUPPORTS_MODESET.store(supported, Ordering::Release);
    {
        let mut info = DISPLAY_INFO.lock();
        info.modeset_backend = effective_label.clone();
        info.supports_modeset = supported;
    }
    serial_println!(
        "[DISPLAY] .artdrv modeset bound (PID={}): backend='{}' supports_modeset={}",
        pid,
        effective_label,
        supported
    );
}

/// Polled by `display_modeset.artdrv` via `SYS_DRV_OP (POLL_WORK)` to pick up pending resolution changes.
pub fn poll_modeset_work(pid: u64) -> Option<(u32, u32)> {
    let mut br = MODESET_BRIDGE.lock();
    if br.owner_pid != Some(pid) {
        return None;
    }
    if let Some(job) = br.pending_job.as_mut() {
        if !job.dispatched && !job.done {
            job.dispatched = true;
            return Some((job.req_w, job.req_h));
        }
    }
    None
}

/// Called by `display_modeset.artdrv` via `SYS_DRV_OP (COMPLETE_WORK)` after programming hardware registers.
pub fn complete_modeset_work(pid: u64, ok: bool, fb_phys: u64, stride: u32) -> bool {
    let mut br = MODESET_BRIDGE.lock();
    if br.owner_pid != Some(pid) {
        return false;
    }
    if let Some(job) = br.pending_job.as_mut() {
        job.ok = ok;
        job.fb_phys = fb_phys;
        job.stride = stride;
        job.done = true;
        return true;
    }
    false
}

/// Reverts display modesetting to fixed UEFI GOP when `display_modeset.artdrv` exits or is unloaded.
pub fn on_driver_exit(pid: u64) {
    let unbound = {
        let mut br = MODESET_BRIDGE.lock();
        if br.owner_pid == Some(pid) {
            br.owner_pid = None;
            br.backend = ModesetBackendKind::GopFixed;
            br.label = String::from(ModesetBackendKind::GopFixed.default_label());
            if let Some(job) = br.pending_job.as_mut() {
                job.ok = false;
                job.done = true;
            }
            true
        } else {
            false
        }
    };
    if unbound {
        SUPPORTS_MODESET.store(false, Ordering::Release);
        let mut info = DISPLAY_INFO.lock();
        info.modeset_backend = String::from(ModesetBackendKind::GopFixed.default_label());
        info.supports_modeset = false;
        serial_println!("[DISPLAY] .artdrv modeset unbound (PID={}) -> UEFI GOP fallback.", pid);
    }
}

/// Returns `true` if runtime display resolution switching is supported by an active `.artdrv` driver.
#[inline]
pub fn supports_modesetting() -> bool {
    SUPPORTS_MODESET.load(Ordering::Acquire)
}

/// Returns the monitor's auto-detected native boot resolution (from UEFI GOP).
#[inline]
pub fn native_mode() -> (u32, u32) {
    (
        NATIVE_W.load(Ordering::Acquire).max(640),
        NATIVE_H.load(Ordering::Acquire).max(480),
    )
}

/// Returns monitor-aware available resolutions sorted ascending by width, always
/// including the monitor's detected native resolution.
pub fn detected_modes() -> Vec<(u32, u32)> {
    let native = native_mode();
    if !supports_modesetting() {
        return vec![native];
    }
    let mut modes: Vec<(u32, u32)> = SUPPORTED_MODES.to_vec();
    if !modes.contains(&native) && (640..=1920).contains(&native.0) && (480..=1200).contains(&native.1) {
        modes.push(native);
    }
    modes.sort_by_key(|&(w, h)| (w, h));
    modes
}

/// Returns a copy of the active multi-monitor topology state.
pub fn topology() -> DisplayTopology {
    *TOPOLOGY.lock()
}

/// Updates the multi-monitor layout mode (`Single`, `Extend`, `Mirror`) and persists it.
pub fn set_layout_mode(mode: DisplayLayoutMode) {
    {
        let mut topo = TOPOLOGY.lock();
        topo.layout = mode;
        if mode != DisplayLayoutMode::Single {
            topo.secondary_connected = true;
        }
    }
    save_config();
}

/// Enables or disables the secondary display output (physical or virtual test monitor).
pub fn set_secondary_connected(connected: bool) {
    {
        let mut topo = TOPOLOGY.lock();
        topo.secondary_connected = connected;
        if !connected {
            topo.layout = DisplayLayoutMode::Single;
            topo.primary_idx = 1;
        } else if topo.layout == DisplayLayoutMode::Single {
            topo.layout = DisplayLayoutMode::Extend;
        }
    }
    save_config();
}

/// Updates the left/right arrangement and vertical alignment offset of Display 2 relative to Display 1.
pub fn set_arrangement(secondary_on_left: bool, offset_y: i32) {
    {
        let mut topo = TOPOLOGY.lock();
        topo.secondary_on_left = secondary_on_left;
        topo.secondary_offset_y = offset_y.clamp(-300, 300);
        if topo.secondary_connected && topo.layout == DisplayLayoutMode::Single {
            topo.layout = DisplayLayoutMode::Extend;
        }
    }
    save_config();
}

/// Selects which display (`1` or `2`) is designated Primary.
pub fn set_primary_monitor(idx: u8) {
    {
        let mut topo = TOPOLOGY.lock();
        topo.primary_idx = if idx == 2 && topo.secondary_connected { 2 } else { 1 };
    }
    save_config();
}

/// Returns a saved preferred `(width, height)` from `/Data/System/display.cfg`, if configured.
pub fn saved_preferred_mode() -> Option<(u32, u32)> {
    let w = SAVED_PREF_W.load(Ordering::Relaxed);
    let h = SAVED_PREF_H.load(Ordering::Relaxed);
    if (640..=1920).contains(&w) && (480..=1200).contains(&h) {
        Some((w, h))
    } else {
        None
    }
}

/// Dispatches a hardware resolution switch to `display_modeset.artdrv`, then maps & zeroes VRAM cleanly.
pub fn set_mode(width: u32, height: u32) -> Result<FramebufferInfo, &'static str> {
    if !(640..=1920).contains(&width) || !(480..=1200).contains(&height) || (width & 1) != 0 {
        return Err("Display: Resolution out of supported range (640x480 .. 1920x1080)");
    }

    let mut fb = *ACTIVE_FB.lock();
    if fb.width == width && fb.height == height {
        return Ok(fb);
    }

    let backend_label = {
        let mut br = MODESET_BRIDGE.lock();
        if br.owner_pid.is_none() || br.backend == ModesetBackendKind::GopFixed {
            return Err("Display: No active modeset .artdrv driver loaded");
        }
        br.pending_job = Some(ModesetJob {
            req_w: width,
            req_h: height,
            dispatched: false,
            done: false,
            ok: false,
            fb_phys: 0,
            stride: width,
        });
        br.label.clone()
    };

    // Wait up to 1.5 seconds (150 PIT ticks) for `display_modeset.artdrv` to execute the Ring 3 register sequence.
    let deadline = timer::ticks() + 150;
    let mut completed: Option<(bool, u64, u32)> = None;
    while timer::ticks() <= deadline {
        {
            let mut br = MODESET_BRIDGE.lock();
            if let Some(job) = br.pending_job.as_ref() {
                if job.done {
                    let res = (job.ok, job.fb_phys, job.stride);
                    br.pending_job = None;
                    completed = Some(res);
                    break;
                }
            } else {
                break;
            }
        }
        arch::enable_interrupts_and_halt();
    }

    let Some((ok, new_phys, new_stride_raw)) = completed else {
        MODESET_BRIDGE.lock().pending_job = None;
        return Err("Display: Modeset request timed out waiting for display_modeset.artdrv");
    };
    if !ok {
        return Err("Display: display_modeset.artdrv rejected hardware modeset");
    }

    let stride = if new_stride_raw >= width { new_stride_raw } else { width };
    let new_size = (stride as usize) * (height as usize) * 4;
    let effective_phys = if new_phys != 0 {
        new_phys
    } else if fb.base_address >= HHDM_OFFSET {
        fb.base_address - HHDM_OFFSET
    } else {
        fb.base_address
    };
    let mapped_virt = vmm::ensure_mmio_mapped(effective_phys, new_size)?;
    unsafe {
        core::ptr::write_bytes(mapped_virt as *mut u8, 0, new_size);
    }

    fb.base_address = mapped_virt;
    fb.width = width;
    fb.height = height;
    fb.pixels_per_scanline = stride;
    fb.size_bytes = new_size;

    *ACTIVE_FB.lock() = fb;
    crate::ui::boot_splash::register_framebuffer(fb);
    crate::crash::register_framebuffer(fb);
    SAVED_PREF_W.store(width, Ordering::Release);
    SAVED_PREF_H.store(height, Ordering::Release);
    {
        let mut info = DISPLAY_INFO.lock();
        info.monitor_name = format!("{} ({}x{})", backend_label, fb.width, fb.height);
        info.width = fb.width;
        info.height = fb.height;
        info.stride = fb.pixels_per_scanline;
        info.vram_kib = fb.size_bytes / 1024;
    }
    save_config();
    serial_println!(
        "[DISPLAY] .artdrv hardware modeset OK -> {}x{} stride={} ({} KiB VRAM, {})",
        fb.width,
        fb.height,
        fb.pixels_per_scanline,
        fb.size_bytes / 1024,
        backend_label
    );
    Ok(fb)
}

/// Loads saved resolution, brightness & night-light settings from `/Data/System/display.cfg`.
pub fn load_config() {
    if let Ok(bytes) = fs::read_file(DISPLAY_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim();
                    if key == DRIVER.DISPLAY.KEY.BRIGHTNESS {
                        if let Ok(b) = v.trim().parse::<u8>() {
                            BRIGHTNESS.store(b.clamp(40, 100), Ordering::Relaxed);
                        }
                    } else if key == DRIVER.DISPLAY.KEY.NIGHT_LIGHT {
                        if let Some(nl) = parse_bool_flag(v) {
                            NIGHT_LIGHT.store(nl, Ordering::Relaxed);
                        }
                    } else if key == "width" {
                        if let Ok(w) = v.trim().parse::<u32>() {
                            SAVED_PREF_W.store(w, Ordering::Relaxed);
                        }
                    } else if key == "height" {
                        if let Ok(h) = v.trim().parse::<u32>() {
                            SAVED_PREF_H.store(h, Ordering::Relaxed);
                        }
                    } else if key == "layout" {
                        if let Some(m) = DisplayLayoutMode::from_str(v) {
                            TOPOLOGY.lock().layout = m;
                        }
                    } else if key == "secondary_connected" {
                        if let Some(c) = parse_bool_flag(v) {
                            TOPOLOGY.lock().secondary_connected = c;
                        }
                    } else if key == "secondary_on_left" {
                        if let Some(l) = parse_bool_flag(v) {
                            TOPOLOGY.lock().secondary_on_left = l;
                        }
                    } else if key == "secondary_offset_y" {
                        if let Ok(oy) = v.trim().parse::<i32>() {
                            TOPOLOGY.lock().secondary_offset_y = oy.clamp(-300, 300);
                        }
                    } else if key == "primary_monitor" {
                        if let Ok(pm) = v.trim().parse::<u8>() {
                            TOPOLOGY.lock().primary_idx = if pm == 2 { 2 } else { 1 };
                        }
                    } else if key == "scale" {
                        if let Ok(sc) = v.trim().trim_end_matches('%').parse::<u16>() {
                            DISPLAY_SCALE_PCT.store(normalize_scale_pct(sc), Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    }
}

fn save_config() {
    let fb = *ACTIVE_FB.lock();
    let topo = *TOPOLOGY.lock();
    let body = format!(
        "# Artan OS Display Settings (Phase 16D + Multi-Monitor + DPI Scaling)\n{}={}\n{}={}\nwidth={}\nheight={}\nscale={}\nlayout={}\nsecondary_connected={}\nsecondary_on_left={}\nsecondary_offset_y={}\nprimary_monitor={}\n",
        DRIVER.DISPLAY.KEY.BRIGHTNESS,
        brightness(),
        DRIVER.DISPLAY.KEY.NIGHT_LIGHT,
        night_light(),
        fb.width,
        fb.height,
        scale_pct(),
        topo.layout.as_str(),
        topo.secondary_connected,
        topo.secondary_on_left,
        topo.secondary_offset_y,
        topo.primary_idx
    );
    let _ = fs::write_file(DISPLAY_CFG_PATH, body.as_bytes());
}

/// Snaps any requested DPI scale percentage to the nearest supported Artan OS step (`100..=200`).
#[inline]
pub fn normalize_scale_pct(pct: u16) -> u16 {
    if pct < 113 {
        100
    } else if pct < 138 {
        125
    } else if pct < 163 {
        150
    } else if pct < 188 {
        175
    } else {
        200
    }
}

/// Returns the active Display Scaling percentage (`100`, `125`, `150`, `175`, or `200`).
#[inline]
pub fn scale_pct() -> u16 {
    normalize_scale_pct(DISPLAY_SCALE_PCT.load(Ordering::Acquire))
}

/// Updates and persists the Display Scaling percentage, returning the normalized value.
pub fn set_scale_pct(pct: u16) -> u16 {
    let norm = normalize_scale_pct(pct);
    DISPLAY_SCALE_PCT.store(norm, Ordering::Release);
    save_config();
    norm
}

/// Computes the logical desktop dimensions `(logical_w, logical_h)` for physical framebuffer `(phys_w, phys_h)`.
#[inline]
pub fn logical_dimensions(phys_w: u32, phys_h: u32) -> (u32, u32) {
    let s = scale_pct() as u32;
    if s <= 100 || phys_w <= 640 || phys_h <= 480 {
        return (phys_w, phys_h);
    }
    let lw = (((phys_w * 100) / s).clamp(640, phys_w)) & !1;
    let lh = (((phys_h * 100) / s).clamp(480, phys_h)) & !1;
    (lw.max(640).min(phys_w), lh.max(480).min(phys_h))
}

#[inline]
pub fn brightness() -> u8 {
    BRIGHTNESS.load(Ordering::Relaxed)
}

#[inline]
pub fn night_light() -> bool {
    NIGHT_LIGHT.load(Ordering::Relaxed)
}

pub fn set_brightness(percent: u8) {
    BRIGHTNESS.store(percent.clamp(40, 100), Ordering::Relaxed);
    save_config();
}

pub fn set_night_light(enabled: bool) {
    NIGHT_LIGHT.store(enabled, Ordering::Relaxed);
    save_config();
}

pub fn snapshot() -> DisplaySnapshot {
    let mut s = DISPLAY_INFO.lock().clone();
    s.brightness = brightness();
    s.night_light = night_light();
    s.scale_pct = scale_pct();
    s
}
