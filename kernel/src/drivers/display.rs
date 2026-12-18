//! # Monitor / Display Driver & Brightness Control (`kernel/src/drivers/display.rs`)
//!
//! Phase 13E display subsystem recording active UEFI GOP monitor geometry,
//! managing live screen brightness (`40..=100%`) and night-light warmth
//! persisted in `/Data/System/display.cfg`.

use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use artan_shared::{FramebufferInfo, PixelFormat};

use crate::constants::{parse_bool_flag, DRIVER, PATH};
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const DISPLAY_CFG_PATH: &str = PATH.CFG.DISPLAY;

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
}

static BRIGHTNESS: AtomicU8 = AtomicU8::new(100);
static NIGHT_LIGHT: AtomicBool = AtomicBool::new(false);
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
});

/// Initializes monitor telemetry from the boot UEFI GOP `FramebufferInfo`.
pub fn init(fb: FramebufferInfo) {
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
    serial_println!(
        "[DISPLAY] {} stride={} fmt={} vram={}KiB @{}Hz",
        info.monitor_name,
        info.stride,
        fmt_str,
        info.vram_kib,
        info.refresh_hz
    );
}

/// Loads saved brightness & night-light settings from `/Data/System/display.cfg`.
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
                    }
                }
            }
        }
    }
}

fn save_config() {
    let body = format!(
        "# Artan OS Display Settings (Phase 13E)\n{}={}\n{}={}\n",
        DRIVER.DISPLAY.KEY.BRIGHTNESS,
        brightness(),
        DRIVER.DISPLAY.KEY.NIGHT_LIGHT,
        night_light()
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
