//! # Audio Mixer Class Subsystem & Async `.artdrv` PCM Queue (`kernel/src/drivers/audio.rs`)
//!
//! Kernel audio mixer, pure-integer sine tone synthesizer, 8254 PIT PC Speaker
//! fallback, and non-blocking 48 kHz 16-bit stereo PCM FIFO feeding the isolated
//! Ring 3 Intel HDA / AC'97 Bus-Master DMA system driver
//! `/System/Drivers/audio_hda.artdrv` (`artan.drv.audio_hda`).

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

use crate::constants::{parse_bool_flag, DRIVER, PATH};
use crate::drivers::timer;
use crate::io::{inb, outb};
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const AUDIO_CFG_PATH: &str = PATH.CFG.AUDIO;

/// Output sample rate programmed for both Intel HDA (`0x0011`) and AC'97 hardware DMA.
pub const SAMPLE_RATE_HZ: u32 = 48_000;

/// Maximum buffered stereo i16 samples in the kernel async PCM FIFO (`262144` i16 = `512 KiB` ≈ `2.73 s`).
const MAX_PCM_FIFO_SAMPLES: usize = 262_144;

/// Quarter-wave 65-entry pure-integer sine table (`0..=90°` scaled to `0..=32767`).
const SIN_QTR: [i16; 65] = [
    0, 804, 1608, 2410, 3212, 4011, 4808, 5602, 6393, 7179, 7962, 8739, 9512, 10278, 11039, 11793,
    12539, 13279, 14010, 14732, 15446, 16151, 16846, 17530, 18204, 18868, 19519, 20159, 20787,
    21403, 22005, 22594, 23170, 23731, 24279, 24811, 25329, 25832, 26319, 26790, 27245, 27683,
    28105, 28510, 28898, 29268, 29621, 29956, 30273, 30571, 30852, 31113, 31356, 31580, 31785,
    31971, 32137, 32285, 32412, 32521, 32609, 32678, 32728, 32757, 32767,
];

/// Evaluates a pure-integer sine sample (`-32767..=32767`) for phase `p` (`0..=255` = `0..360°`).
#[inline]
fn sin_i16(phase256: u8) -> i16 {
    let q = phase256 >> 6;
    let idx = (phase256 & 0x3F) as usize;
    match q {
        0 => SIN_QTR[idx],
        1 => SIN_QTR[64 - idx],
        2 => -SIN_QTR[idx],
        _ => -SIN_QTR[64 - idx],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioBackendKind {
    PcSpeaker,
    IntelHdaDma,
    Ac97Dma,
}

impl AudioBackendKind {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::IntelHdaDma,
            2 => Self::Ac97Dma,
            _ => Self::PcSpeaker,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::PcSpeaker => "PC Speaker (8254 PIT)",
            Self::IntelHdaDma => "Intel HDA DMA (.artdrv, 48kHz 16-bit Stereo)",
            Self::Ac97Dma => "Intel AC'97 DMA (.artdrv, 48kHz 16-bit Stereo)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AudioSnapshot {
    pub controller_name: String,
    pub backend: AudioBackendKind,
    pub hda_present: bool,
    pub hda_version: (u8, u8),
    pub codec_mask: u16,
    pub dac_nid: u8,
    pub pin_nid: u8,
    pub dma_ready: bool,
    pub pcm_frames_played: u64,
    pub volume: u8,
    pub muted: bool,
}

struct AudioDriverBridge {
    owner_pid: Option<u64>,
    pcm_fifo: VecDeque<i16>,
}

static MASTER_VOLUME: AtomicU8 = AtomicU8::new(75);
static MUTED: AtomicBool = AtomicBool::new(false);
static DMA_ACTIVE: AtomicBool = AtomicBool::new(false);
static PCM_FRAMES_PLAYED: AtomicU64 = AtomicU64::new(0);

static AUDIO_BRIDGE: IrqSpinLock<AudioDriverBridge> = IrqSpinLock::new(AudioDriverBridge {
    owner_pid: None,
    pcm_fifo: VecDeque::new(),
});

static AUDIO_INFO: IrqSpinLock<AudioSnapshot> = IrqSpinLock::new(AudioSnapshot {
    controller_name: String::new(),
    backend: AudioBackendKind::PcSpeaker,
    hda_present: false,
    hda_version: (0, 0),
    codec_mask: 0,
    dac_nid: 0,
    pin_nid: 0,
    dma_ready: false,
    pcm_frames_played: 0,
    volume: 75,
    muted: false,
});

/// Initializes the kernel audio mixer subsystem (hardware DMA runs in `audio_hda.artdrv`).
pub fn init() {
    let mut info = AUDIO_INFO.lock();
    info.controller_name = String::from(DRIVER.AUDIO.FALLBACK_DEVICE);
    info.backend = AudioBackendKind::PcSpeaker;
    info.dma_ready = false;
    DMA_ACTIVE.store(false, Ordering::Release);
    serial_println!("[AUDIO] Mixer subsystem ready (awaiting /System/Drivers/audio_hda.artdrv).");
}

/// Registers an active Ring 3 Intel HDA or AC'97 DMA `.artdrv` audio driver.
#[allow(clippy::too_many_arguments)]
pub fn register_artdrv(
    pid: u64,
    controller_name: &str,
    backend_raw: u8,
    hda_present: bool,
    hda_version: (u8, u8),
    codec_mask: u16,
    dac_nid: u8,
    pin_nid: u8,
    dma_ready: bool,
) {
    let backend = AudioBackendKind::from_u8(backend_raw);
    {
        let mut br = AUDIO_BRIDGE.lock();
        br.owner_pid = Some(pid);
    }
    DMA_ACTIVE.store(dma_ready, Ordering::Release);
    {
        let mut info = AUDIO_INFO.lock();
        info.controller_name = String::from(controller_name);
        info.backend = if dma_ready { backend } else { AudioBackendKind::PcSpeaker };
        info.hda_present = hda_present;
        info.hda_version = hda_version;
        info.codec_mask = codec_mask;
        info.dac_nid = dac_nid;
        info.pin_nid = pin_nid;
        info.dma_ready = dma_ready;
    }
    serial_println!(
        "[AUDIO] .artdrv bound (PID={}): {} | codecs=0x{:04x} (DAC=0x{:02x}, Pin=0x{:02x}) | DMA={}",
        pid,
        controller_name,
        codec_mask,
        dac_nid,
        pin_nid,
        dma_ready
    );
}

/// Drains up to `max_bytes` of pending 48 kHz stereo PCM into `out` for `audio_hda.artdrv`.
pub fn poll_pcm_work(pid: u64, out: &mut [u8]) -> usize {
    let mut br = AUDIO_BRIDGE.lock();
    if br.owner_pid != Some(pid) || br.pcm_fifo.is_empty() {
        return 0;
    }
    let max_samples = (out.len() / 2) & !1; // keep L/R stereo pair aligned
    let count = br.pcm_fifo.len().min(max_samples) & !1;
    for i in 0..count {
        if let Some(s) = br.pcm_fifo.pop_front() {
            let le = s.to_le_bytes();
            out[i * 2] = le[0];
            out[i * 2 + 1] = le[1];
        }
    }
    count * 2
}

/// Records completed DMA stereo PCM frames reported by `audio_hda.artdrv`.
pub fn complete_pcm_work(pid: u64, frames_played: u64) -> bool {
    let br = AUDIO_BRIDGE.lock();
    if br.owner_pid != Some(pid) {
        return false;
    }
    PCM_FRAMES_PLAYED.fetch_add(frames_played, Ordering::Relaxed);
    true
}

/// Falls back cleanly to PC Speaker when `audio_hda.artdrv` exits or is unloaded.
pub fn on_driver_exit(pid: u64) {
    let unbound = {
        let mut br = AUDIO_BRIDGE.lock();
        if br.owner_pid == Some(pid) {
            br.owner_pid = None;
            br.pcm_fifo.clear();
            true
        } else {
            false
        }
    };
    if unbound {
        DMA_ACTIVE.store(false, Ordering::Release);
        let mut info = AUDIO_INFO.lock();
        info.controller_name = String::from(DRIVER.AUDIO.FALLBACK_DEVICE);
        info.backend = AudioBackendKind::PcSpeaker;
        info.hda_present = false;
        info.dma_ready = false;
        serial_println!("[AUDIO] .artdrv unbound (PID={}) -> PC Speaker fallback.", pid);
    }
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
        "# Artan OS Audio Mixer (Phase 16D)\n{}={}\n{}={}\n",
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
    snap.pcm_frames_played = PCM_FRAMES_PLAYED.load(Ordering::Relaxed);
    snap
}

/// Enqueues 48 kHz 16-bit interleaved stereo PCM frames for asynchronous playback by `audio_hda.artdrv`.
pub fn play_stereo_48k_pcm(stereo_i16: &[i16]) -> bool {
    if is_muted() || volume() == 0 || stereo_i16.is_empty() || !DMA_ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    let mut br = AUDIO_BRIDGE.lock();
    if br.owner_pid.is_none() {
        return false;
    }
    let avail = MAX_PCM_FIFO_SAMPLES.saturating_sub(br.pcm_fifo.len()) & !1;
    let take = stereo_i16.len().min(avail) & !1;
    if take == 0 {
        return false;
    }
    br.pcm_fifo.extend(stereo_i16[..take].iter().copied());
    true
}

/// Synthesizes a smooth, envelope-shaped pure-integer sine tone and queues it to `audio_hda.artdrv` (or PC Speaker fallback).
pub fn play_tone(freq_hz: u32, duration_ms: u64) {
    if is_muted() || volume() == 0 || !(20..=20_000).contains(&freq_hz) {
        return;
    }
    let dur_ms = duration_ms.clamp(15, 2_000);

    if DMA_ACTIVE.load(Ordering::Acquire) {
        let total_frames = ((SAMPLE_RATE_HZ as u64 * dur_ms) / 1000) as usize;
        let max_amp = ((volume() as i32) * 14_000) / 100;
        let phase_step_fp16: u64 = ((freq_hz as u64) * (256u64 << 16)) / (SAMPLE_RATE_HZ as u64);
        let env_frames = (total_frames / 10).clamp(64, 480);

        let mut buf = alloc::vec![0i16; total_frames * 2];
        let mut phase_fp16: u64 = 0;
        for f in 0..total_frames {
            let env = if f < env_frames {
                (f as i32 * 256) / (env_frames as i32)
            } else if f + env_frames > total_frames {
                ((total_frames - f) as i32 * 256) / (env_frames as i32)
            } else {
                256
            };
            let s = sin_i16(((phase_fp16 >> 16) & 0xFF) as u8) as i32;
            let sample = (((s * max_amp) >> 15) * env) >> 8;
            let clamped = sample.clamp(-32767, 32767) as i16;
            buf[f * 2] = clamped;
            buf[f * 2 + 1] = clamped;
            phase_fp16 = phase_fp16.wrapping_add(phase_step_fp16);
        }
        if play_stereo_48k_pcm(&buf) {
            return;
        }
    }

    // Legacy 8254 PIT Channel 2 PC Speaker fallback when `audio_hda.artdrv` is not active.
    let divisor = (1_193_180u32 / freq_hz).clamp(1, 65_535) as u16;
    unsafe {
        outb(0x43, 0xB6);
        outb(0x42, (divisor & 0xFF) as u8);
        outb(0x42, (divisor >> 8) as u8);
        let p61 = inb(0x61);
        outb(0x61, p61 | 0x03);
    }
    let wait_ticks = (dur_ms / 10).clamp(1, 50);
    let end = timer::ticks() + wait_ticks;
    while timer::ticks() < end {
        core::hint::spin_loop();
    }
    unsafe {
        let p61 = inb(0x61);
        outb(0x61, p61 & !0x03);
    }
}

/// Plays a pleasant two-note Artan UI chime (E5 -> A5) via `audio_hda.artdrv` DMA PCM (or PC Speaker fallback).
pub fn play_chime() {
    play_tone(659, 85);
    play_tone(880, 120);
}
