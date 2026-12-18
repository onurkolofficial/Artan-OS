//! # Audio Driver & Master Mixer (`kernel/src/drivers/audio.rs`)
//!
//! Phase 13B audio subsystem providing:
//! - PCI **Intel HD Audio (`04:03`)** & **AC'97 (`04:01`)** controller enumeration
//!   with real Intel HDA MMIO register probing (`GCAP`, `VMAJ`, `VMIN`, `GCTL`, `STATESTS`),
//! - Hardware **8254 PIT Channel 2 (`0x42`/`0x43`) + Port `0x61` PC Speaker**
//!   tone synthesizer (`play_tone(freq_hz, ms)` & startup/UI chime),
//! - Persistent master volume (`0..=100%`) and mute mixer (`/Data/System/audio.cfg`).

use alloc::format;
use alloc::string::String;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use artan_shared::HHDM_OFFSET;

use crate::constants::{parse_bool_flag, DRIVER, PATH};
use crate::drivers::pci::{self, PCI_CLASS_MULTIMEDIA};
use crate::drivers::timer;
use crate::io::{inb, outb};
use crate::memory::vmm;
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const AUDIO_CFG_PATH: &str = PATH.CFG.AUDIO;

#[derive(Debug, Clone)]
pub struct AudioSnapshot {
    pub controller_name: String,
    pub hda_present: bool,
    pub hda_version: (u8, u8),
    pub codec_mask: u16,
    pub volume: u8,
    pub muted: bool,
}

static MASTER_VOLUME: AtomicU8 = AtomicU8::new(75);
static MUTED: AtomicBool = AtomicBool::new(false);
static AUDIO_INFO: IrqSpinLock<AudioSnapshot> = IrqSpinLock::new(AudioSnapshot {
    controller_name: String::new(),
    hda_present: false,
    hda_version: (0, 0),
    codec_mask: 0,
    volume: 75,
    muted: false,
});

/// Probes PCI audio hardware (Intel HDA / AC'97) and initializes mixer state.
pub fn init() {
    let devs = pci::enumerate_all();
    let mut info = AUDIO_INFO.lock();
    info.controller_name = String::from(DRIVER.AUDIO.FALLBACK_DEVICE);

    for dev in devs {
        if dev.class_code != PCI_CLASS_MULTIMEDIA {
            continue;
        }
        if dev.subclass == 0x03 {
            // Intel High Definition Audio Controller
            pci::enable_bus_master_and_mmio(dev.bus, dev.device, dev.function);
            let mut ver = (1, 0);
            let mut codecs = 0u16;
            if dev.bar0_phys != 0 && vmm::ensure_mmio_mapped(dev.bar0_phys, 4096).is_ok() {
                let base = (HHDM_OFFSET + dev.bar0_phys) as usize;
                unsafe {
                    let vmin = ptr::read_volatile((base + 0x02) as *const u8);
                    let vmaj = ptr::read_volatile((base + 0x03) as *const u8);
                    // Assert CRST (bit 0 of GCTL @ 0x08) to bring link out of reset
                    let gctl = ptr::read_volatile((base + 0x08) as *const u32);
                    if (gctl & 1) == 0 {
                        ptr::write_volatile((base + 0x08) as *mut u32, gctl | 1);
                        for _ in 0..20_000 {
                            if (ptr::read_volatile((base + 0x08) as *const u32) & 1) != 0 {
                                break;
                            }
                            core::hint::spin_loop();
                        }
                    }
                    codecs = ptr::read_volatile((base + 0x0E) as *const u16);
                    ver = (vmaj, vmin);
                }
            }
            info.hda_present = true;
            info.hda_version = ver;
            info.codec_mask = codecs;
            info.controller_name = format!(
                "{} HD Audio v{}.{} ({:04x}:{:04x})",
                dev.vendor_name(),
                ver.0,
                ver.1,
                dev.vendor_id,
                dev.device_id
            );
            serial_println!(
                "[AUDIO] {} codec_mask=0x{:04x}",
                info.controller_name,
                codecs
            );
            return;
        } else if dev.subclass == 0x01 {
            info.controller_name = format!(
                "{} AC'97 ({:04x}:{:04x})",
                dev.vendor_name(),
                dev.vendor_id,
                dev.device_id
            );
            serial_println!("[AUDIO] Detected {}", info.controller_name);
            return;
        }
    }
    serial_println!("[AUDIO] Active fallback: {}", info.controller_name);
}

/// Loads saved master volume & mute settings from `/Data/System/audio.cfg`.
pub fn load_config() {
    if let Ok(bytes) = fs::read_file(AUDIO_CFG_PATH) {
        if let Ok(text) = core::str::from_utf8(&bytes) {
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    let key = k.trim();
                    if key == DRIVER.AUDIO.KEY.VOLUME {
                        if let Ok(vol) = v.trim().parse::<u8>() {
                            MASTER_VOLUME.store(vol.min(100), Ordering::Relaxed);
                        }
                    } else if key == DRIVER.AUDIO.KEY.MUTED {
                        if let Some(m) = parse_bool_flag(v) {
                            MUTED.store(m, Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    }
}

fn save_config() {
    let body = format!(
        "# Artan OS Audio Mixer (Phase 13B)\n{}={}\n{}={}\n",
        DRIVER.AUDIO.KEY.VOLUME,
        volume(),
        DRIVER.AUDIO.KEY.MUTED,
        is_muted()
    );
    let _ = fs::write_file(AUDIO_CFG_PATH, body.as_bytes());
}

#[inline]
pub fn volume() -> u8 {
    MASTER_VOLUME.load(Ordering::Relaxed)
}

#[inline]
pub fn is_muted() -> bool {
    MUTED.load(Ordering::Relaxed)
}

pub fn set_volume(vol: u8) {
    MASTER_VOLUME.store(vol.min(100), Ordering::Relaxed);
    save_config();
}

pub fn set_muted(muted: bool) {
    MUTED.store(muted, Ordering::Relaxed);
    save_config();
}

pub fn snapshot() -> AudioSnapshot {
    let mut snap = AUDIO_INFO.lock().clone();
    snap.volume = volume();
    snap.muted = is_muted();
    snap
}

/// Plays a square-wave tone on the hardware 8254 PIT Channel 2 speaker (`20..=20000 Hz`).
pub fn play_tone(freq_hz: u32, duration_ms: u64) {
    if is_muted() || volume() == 0 || !(20..=20_000).contains(&freq_hz) {
        return;
    }
    let divisor = (1_193_180u32 / freq_hz).clamp(1, 65_535) as u16;
    unsafe {
        outb(0x43, 0xB6); // PIT Channel 2, lobyte/hibyte, mode 3 square wave
        outb(0x42, (divisor & 0xFF) as u8);
        outb(0x42, (divisor >> 8) as u8);
        let p61 = inb(0x61);
        outb(0x61, p61 | 0x03);
    }
    let wait_ticks = (duration_ms / 10).clamp(1, 50);
    let end = timer::ticks() + wait_ticks;
    while timer::ticks() < end {
        core::hint::spin_loop();
    }
    unsafe {
        let p61 = inb(0x61);
        outb(0x61, p61 & !0x03);
    }
}

/// Plays a short pleasant two-note Artan UI notification chime.
pub fn play_chime() {
    play_tone(660, 60);
    play_tone(880, 90);
}
