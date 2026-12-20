//! # Monitor / Display Driver, Hardware Modesetting & Brightness Control (`kernel/src/drivers/display.rs`)
//!
//! Phase 13E & Phase 16D display subsystem providing:
//! - Active UEFI GOP framebuffer geometry tracking,
//! - Live **Hardware Multi-Resolution Modesetting** (`1024x768`, `1280x720`, `1600x900`, `1920x1080`)
//!   supporting:
//!   - **Bochs Graphics Adapter (BGA)** (`0x01CE`/`0x01CF`: QEMU Standard VGA `1234:1111`,
//!     VirtualBox `VBoxVGA`/`VBoxSVGA` `80EE:BEEF`, Bochs),
//!   - **VMware SVGA II (`VMSVGA`)** (PCI `15AD:0405`, VirtualBox VMSVGA / VMware),
//! - Persistent resolution, screen brightness (`40..=100%`), and night-light warmth
//!   stored in `/Data/System/display.cfg`.

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU8, Ordering};

use artan_shared::{FramebufferInfo, PixelFormat, HHDM_OFFSET};

use crate::constants::{parse_bool_flag, DRIVER, PATH};
use crate::drivers::pci::{self, PCI_CLASS_DISPLAY};
use crate::io::{inl, inw, outl, outw};
use crate::memory::vmm;
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const DISPLAY_CFG_PATH: &str = PATH.CFG.DISPLAY;

/// Standard desktop resolutions offered by Artan OS Display Settings & `display mode`.
pub const SUPPORTED_MODES: [(u32, u32); 4] = [
    (1024, 768),
    (1280, 720),
    (1600, 900),
    (1920, 1080),
];

// Bochs Graphics Adapter (VBE DISPI) I/O ports & register indices.
const BGA_INDEX_PORT: u16 = 0x01CE;
const BGA_DATA_PORT: u16 = 0x01CF;
const BGA_REG_ID: u16 = 0x00;
const BGA_REG_XRES: u16 = 0x01;
const BGA_REG_YRES: u16 = 0x02;
const BGA_REG_BPP: u16 = 0x03;
const BGA_REG_ENABLE: u16 = 0x04;
const BGA_REG_VIRT_WIDTH: u16 = 0x06;
const BGA_REG_VIRT_HEIGHT: u16 = 0x07;
const BGA_REG_X_OFFSET: u16 = 0x08;
const BGA_REG_Y_OFFSET: u16 = 0x09;

// VMware SVGA II register indices (`io_base + 0` = Index, `io_base + 1` = Value).
const SVGA_REG_ID: u32 = 0;
const SVGA_REG_ENABLE: u32 = 1;
const SVGA_REG_WIDTH: u32 = 2;
const SVGA_REG_HEIGHT: u32 = 3;
const SVGA_REG_BITS_PER_PIXEL: u32 = 7;
const SVGA_REG_BYTES_PER_LINE: u32 = 12;
const SVGA_REG_FB_START: u32 = 13;
const SVGA_ID_2: u32 = 0x9000_0002;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum ModesetBackend {
    GopFixed = 0,
    BochsBga = 1,
    VmwareSvga = 2,
}

impl ModesetBackend {
    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::BochsBga,
            2 => Self::VmwareSvga,
            _ => Self::GopFixed,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::GopFixed => "UEFI GOP (Fixed)",
            Self::BochsBga => "Bochs VBE/BGA Modeset",
            Self::VmwareSvga => "VMware SVGA II Modeset",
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
    pub modeset_backend: &'static str,
    pub supports_modeset: bool,
}

static BRIGHTNESS: AtomicU8 = AtomicU8::new(100);
static NIGHT_LIGHT: AtomicBool = AtomicBool::new(false);
static MODESET_BACKEND: AtomicU8 = AtomicU8::new(ModesetBackend::GopFixed as u8);
static VMSVGA_IO_BASE: AtomicU16 = AtomicU16::new(0);
static SAVED_PREF_W: AtomicU32 = AtomicU32::new(0);
static SAVED_PREF_H: AtomicU32 = AtomicU32::new(0);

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
    modeset_backend: "UEFI GOP (Fixed)",
    supports_modeset: false,
});

#[inline]
unsafe fn bga_read(reg: u16) -> u16 {
    outw(BGA_INDEX_PORT, reg);
    inw(BGA_DATA_PORT)
}

#[inline]
unsafe fn bga_write(reg: u16, val: u16) {
    outw(BGA_INDEX_PORT, reg);
    outw(BGA_DATA_PORT, val);
}

#[inline]
unsafe fn svga_read(io_base: u16, reg: u32) -> u32 {
    outl(io_base, reg);
    inl(io_base + 1)
}

#[inline]
unsafe fn svga_write(io_base: u16, reg: u32, val: u32) {
    outl(io_base, reg);
    outl(io_base + 1, val);
}

/// Probes hardware modesetting capabilities (BGA `0x01CE` / VMware SVGA II `15AD:0405`).
fn detect_modeset_backend() -> ModesetBackend {
    // 1. Check PCI display controllers for VMware SVGA II (`15AD:0405`) or Bochs/QEMU/VBox BGA.
    let mut found_bga_pci = false;
    for dev in pci::enumerate_all() {
        if dev.class_code != PCI_CLASS_DISPLAY {
            continue;
        }
        if dev.vendor_id == 0x15AD && dev.device_id == 0x0405 {
            pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
            let bar0_raw = pci::pci_read_u32(dev.bus, dev.device, dev.function, 0x10);
            if (bar0_raw & 1) != 0 {
                let io_base = (bar0_raw & !0x3) as u16;
                if io_base != 0 {
                    unsafe {
                        svga_write(io_base, SVGA_REG_ID, SVGA_ID_2);
                        if svga_read(io_base, SVGA_REG_ID) == SVGA_ID_2 {
                            VMSVGA_IO_BASE.store(io_base, Ordering::Release);
                            return ModesetBackend::VmwareSvga;
                        }
                    }
                }
            }
        }
        if (dev.vendor_id == 0x1234 && dev.device_id == 0x1111)
            || (dev.vendor_id == 0x80EE && dev.device_id == 0xBEEF)
        {
            found_bga_pci = true;
        }
    }

    // 2. Verify Bochs VBE Dispi signature (`0xB0C0..=0xB0C6`) on ports `0x01CE`/`0x01CF`.
    if found_bga_pci {
        let id = unsafe { bga_read(BGA_REG_ID) };
        if (0xB0C0..=0xB0C6).contains(&id) {
            return ModesetBackend::BochsBga;
        }
    }

    ModesetBackend::GopFixed
}

/// Initializes monitor telemetry from the boot UEFI GOP `FramebufferInfo` and probes hardware modesetting.
pub fn init(fb: FramebufferInfo) {
    let backend = detect_modeset_backend();
    MODESET_BACKEND.store(backend as u8, Ordering::Release);
    *ACTIVE_FB.lock() = fb;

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
    info.modeset_backend = backend.label();
    info.supports_modeset = backend != ModesetBackend::GopFixed;
    serial_println!(
        "[DISPLAY] {} stride={} fmt={} vram={}KiB @{}Hz | backend='{}'",
        info.monitor_name,
        info.stride,
        fmt_str,
        info.vram_kib,
        info.refresh_hz,
        info.modeset_backend
    );
}

/// Returns `true` if runtime display resolution switching is supported by the active GPU.
#[inline]
pub fn supports_modesetting() -> bool {
    ModesetBackend::from_u8(MODESET_BACKEND.load(Ordering::Relaxed)) != ModesetBackend::GopFixed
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

/// Dynamically switches hardware display resolution (BGA or VMware SVGA II) and persists it.
pub fn set_mode(width: u32, height: u32) -> Result<FramebufferInfo, &'static str> {
    if !(640..=1920).contains(&width) || !(480..=1200).contains(&height) || (width & 1) != 0 {
        return Err("Display: Resolution out of supported range (640x480 .. 1920x1080)");
    }

    let backend = ModesetBackend::from_u8(MODESET_BACKEND.load(Ordering::Acquire));
    let mut fb = *ACTIVE_FB.lock();
    if fb.width == width && fb.height == height {
        return Ok(fb);
    }

    let new_size = (width as usize) * (height as usize) * 4;

    match backend {
        ModesetBackend::GopFixed => {
            return Err("Display: Active UEFI GOP adapter does not support runtime modesetting");
        }
        ModesetBackend::BochsBga => {
            let fb_phys = if fb.base_address >= HHDM_OFFSET {
                fb.base_address - HHDM_OFFSET
            } else {
                fb.base_address
            };
            let mapped_virt = vmm::ensure_mmio_mapped(fb_phys, new_size)?;
            unsafe {
                bga_write(BGA_REG_ENABLE, 0x0000);
                bga_write(BGA_REG_XRES, width as u16);
                bga_write(BGA_REG_YRES, height as u16);
                bga_write(BGA_REG_BPP, 32);
                bga_write(BGA_REG_VIRT_WIDTH, width as u16);
                bga_write(BGA_REG_VIRT_HEIGHT, height as u16);
                bga_write(BGA_REG_X_OFFSET, 0);
                bga_write(BGA_REG_Y_OFFSET, 0);
                // VBE_DISPI_ENABLED (0x01) | VBE_DISPI_LFB_ENABLED (0x40).
                // Omit VBE_DISPI_NOCLEARMEM (0x80) and explicitly zero VRAM so stale
                // old-stride pixels never shear diagonally across the new resolution.
                bga_write(BGA_REG_ENABLE, 0x0041);
                core::ptr::write_bytes(mapped_virt as *mut u8, 0, new_size);
            }
            fb.base_address = mapped_virt;
            fb.width = width;
            fb.height = height;
            fb.pixels_per_scanline = width;
            fb.size_bytes = new_size;
        }
        ModesetBackend::VmwareSvga => {
            let io_base = VMSVGA_IO_BASE.load(Ordering::Acquire);
            if io_base == 0 {
                return Err("Display: VMware SVGA II I/O port unavailable");
            }
            let (fb_phys, stride) = unsafe {
                svga_write(io_base, SVGA_REG_ENABLE, 0);
                svga_write(io_base, SVGA_REG_WIDTH, width);
                svga_write(io_base, SVGA_REG_HEIGHT, height);
                svga_write(io_base, SVGA_REG_BITS_PER_PIXEL, 32);
                svga_write(io_base, SVGA_REG_ENABLE, 1);
                let bpl = svga_read(io_base, SVGA_REG_BYTES_PER_LINE);
                let phys = svga_read(io_base, SVGA_REG_FB_START) as u64;
                let s = if bpl >= width * 4 { bpl / 4 } else { width };
                (phys, s)
            };
            let mapped_size = (stride as usize) * (height as usize) * 4;
            let effective_phys = if fb_phys != 0 {
                fb_phys
            } else if fb.base_address >= HHDM_OFFSET {
                fb.base_address - HHDM_OFFSET
            } else {
                fb.base_address
            };
            let mapped_virt = vmm::ensure_mmio_mapped(effective_phys, mapped_size)?;
            unsafe {
                core::ptr::write_bytes(mapped_virt as *mut u8, 0, mapped_size);
            }
            fb.base_address = mapped_virt;
            fb.width = width;
            fb.height = height;
            fb.pixels_per_scanline = stride;
            fb.size_bytes = mapped_size;
        }
    }

    *ACTIVE_FB.lock() = fb;
    crate::ui::boot_splash::register_framebuffer(fb);
    crate::crash::register_framebuffer(fb);
    SAVED_PREF_W.store(width, Ordering::Release);
    SAVED_PREF_H.store(height, Ordering::Release);
    {
        let mut info = DISPLAY_INFO.lock();
        info.monitor_name = format!("{} ({}x{})", backend.label(), fb.width, fb.height);
        info.width = fb.width;
        info.height = fb.height;
        info.stride = fb.pixels_per_scanline;
        info.vram_kib = fb.size_bytes / 1024;
    }
    save_config();
    serial_println!(
        "[DISPLAY] Hardware modeset OK -> {}x{} stride={} ({} KiB VRAM, {})",
        fb.width,
        fb.height,
        fb.pixels_per_scanline,
        fb.size_bytes / 1024,
        backend.label()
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
                    }
                }
            }
        }
    }
}

fn save_config() {
    let fb = *ACTIVE_FB.lock();
    let body = format!(
        "# Artan OS Display Settings (Phase 16D)\n{}={}\n{}={}\nwidth={}\nheight={}\n",
        DRIVER.DISPLAY.KEY.BRIGHTNESS,
        brightness(),
        DRIVER.DISPLAY.KEY.NIGHT_LIGHT,
        night_light(),
        fb.width,
        fb.height
    );
    let _ = fs::write_file(DISPLAY_CFG_PATH, body.as_bytes());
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
    s
}
