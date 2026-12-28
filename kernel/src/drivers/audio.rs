//! # Audio Multi-Stream Software Mixer, Endpoint Jack Sense & Mic Capture (`kernel/src/drivers/audio.rs`)
//!
//! Kernel audio subsystem powering:
//! - **Multi-Stream Software PCM Mixer (Phase 23B):** up to 8 concurrent application streams
//!   (`System Sounds` + per-PID Ring 3 apps) with live per-app volume/mute controls mixed in
//!   pure integer `i32` with master gain & soft saturation before draining to `audio_hda.artdrv`.
//! - **Headphone & Microphone Jack Sense:** live HDA Pin Sense endpoint state, Auto/Speakers/Headphones
//!   routing persisted in `/Data/System/audio.cfg`, and desktop notifications on headphone plug/unplug.
//! - **Intel HDA Microphone Recording:** 16 kHz mono signed 16-bit PCM capture ring, live peak
//!   level meter, and standards-compliant `.wav` export to `~/Music/voice_YYYYMMDD_HHMMSS.wav`.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

use crate::constants::{parse_bool_flag, DRIVER, PATH};
use crate::drivers::{rtc, timer};
use crate::io::{inb, outb};
use crate::sync::IrqSpinLock;
use crate::{fs, serial_println};

pub const AUDIO_CFG_PATH: &str = PATH.CFG.AUDIO;

/// Output sample rate programmed for both Intel HDA (`0x0011`) and AC'97 hardware DMA.
pub const SAMPLE_RATE_HZ: u32 = 48_000;

/// Microphone capture sample rate (`16 kHz` mono PCM16, downsampled 3:1 from 48 kHz HDA ADC).
pub const MIC_SAMPLE_RATE_HZ: u32 = 16_000;

/// Maximum buffered stereo `i16` samples per mixer channel (`131072` i16 = `256 KiB` ≈ `1.36 s`).
const MAX_CHANNEL_FIFO_SAMPLES: usize = 131_072;

/// Maximum concurrent per-application mixer channels (`Channel 0 = System Sounds` + up to 7 apps).
const MAX_MIXER_CHANNELS: usize = 8;

/// Maximum recorded microphone samples (`1_048_576` i16 = `2 MiB` ≈ `65 s` @ 16 kHz mono).
const MAX_MIC_PCM_SAMPLES: usize = 1_048_576;

/// Quarter-wave 65-entry pure-integer sine table (`0..=90°` scaled to `0..=32767`).
const SIN_QTR: [i16; 65] = [
    0, 804, 1608, 2410, 3212, 4011, 4808, 5602, 6393, 7179, 7962, 8739, 9512, 10278, 11039, 11793,
    12539, 13279, 14010, 14732, 15446, 16151, 16846, 17530, 18204, 18868, 19519, 20159, 20787,
    21403, 22005, 22594, 23170, 23731, 24279, 24811, 25329, 25832, 26319, 26790, 27245, 27683,
    28105, 28510, 28898, 29268, 29621, 29956, 30273, 30571, 30852, 31113, 31356, 31580, 31785,
    31971, 32137, 32285, 32412, 32521, 32609, 32678, 32728, 32757, 32767,
];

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
#[repr(u8)]
pub enum AudioOutputMode {
    Auto = 0,
    Speakers = 1,
    Headphones = 2,
}

impl AudioOutputMode {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Speakers,
            2 => Self::Headphones,
            _ => Self::Auto,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Speakers => "speakers",
            Self::Headphones => "headphones",
        }
    }

    pub fn from_str(s: &str) -> Self {
        let t = s.trim();
        if t.eq_ignore_ascii_case("speakers") || t.eq_ignore_ascii_case("speaker") {
            Self::Speakers
        } else if t.eq_ignore_ascii_case("headphones")
            || t.eq_ignore_ascii_case("headphone")
            || t.eq_ignore_ascii_case("hp")
        {
            Self::Headphones
        } else {
            Self::Auto
        }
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
    pub adc_nid: u8,
    pub pin_nid: u8,
    pub hp_pin_nid: u8,
    pub mic_pin_nid: u8,
    pub dma_ready: bool,
    pub pcm_frames_played: u64,
    pub volume: u8,
    pub muted: bool,
    pub output_mode: AudioOutputMode,
    pub hp_plugged: bool,
    pub spk_present: bool,
    pub active_output_is_hp: bool,
    pub mic_present: bool,
    pub mic_dma_ready: bool,
    pub mic_muted: bool,
    pub mic_volume: u8,
    pub mic_recording: bool,
    pub mic_peak_level: u8,
}

struct AudioMixerChannel {
    id: u32,
    owner_pid: u64,
    app_name: String,
    volume: u8,
    muted: bool,
    paused: bool,
    fifo: VecDeque<i16>,
    last_active_tick: u64,
}

struct AudioDriverBridge {
    owner_pid: Option<u64>,
    channels: Vec<AudioMixerChannel>,
    next_channel_id: u32,
    mic_pcm: Vec<i16>,
    mic_start_tick: u64,
}

static MASTER_VOLUME: AtomicU8 = AtomicU8::new(75);
static MUTED: AtomicBool = AtomicBool::new(false);
static OUTPUT_MODE: AtomicU8 = AtomicU8::new(AudioOutputMode::Auto as u8);
static HP_PLUGGED: AtomicBool = AtomicBool::new(false);
static ACTIVE_OUTPUT_HP: AtomicBool = AtomicBool::new(false);
static MIC_PRESENT: AtomicBool = AtomicBool::new(false);
static MIC_MUTED: AtomicBool = AtomicBool::new(false);
static MIC_VOLUME: AtomicU8 = AtomicU8::new(85);
static MIC_RECORDING: AtomicBool = AtomicBool::new(false);
static MIC_PEAK: AtomicU8 = AtomicU8::new(0);
static DMA_ACTIVE: AtomicBool = AtomicBool::new(false);
static PCM_FRAMES_PLAYED: AtomicU64 = AtomicU64::new(0);

static AUDIO_BRIDGE: IrqSpinLock<AudioDriverBridge> = IrqSpinLock::new(AudioDriverBridge {
    owner_pid: None,
    channels: Vec::new(),
    next_channel_id: 1,
    mic_pcm: Vec::new(),
    mic_start_tick: 0,
});

static AUDIO_INFO: IrqSpinLock<AudioSnapshot> = IrqSpinLock::new(AudioSnapshot {
    controller_name: String::new(),
    backend: AudioBackendKind::PcSpeaker,
    hda_present: false,
    hda_version: (0, 0),
    codec_mask: 0,
    dac_nid: 0,
    adc_nid: 0,
    pin_nid: 0,
    hp_pin_nid: 0,
    mic_pin_nid: 0,
    dma_ready: false,
    pcm_frames_played: 0,
    volume: 75,
    muted: false,
    output_mode: AudioOutputMode::Auto,
    hp_plugged: false,
    spk_present: true,
    active_output_is_hp: false,
    mic_present: false,
    mic_dma_ready: false,
    mic_muted: false,
    mic_volume: 85,
    mic_recording: false,
    mic_peak_level: 0,
});

fn ensure_system_channel(br: &mut AudioDriverBridge) {
    if br.channels.is_empty() {
        br.channels.push(AudioMixerChannel {
            id: 0,
            owner_pid: 0,
            app_name: String::from("System Sounds"),
            volume: 100,
            muted: false,
            paused: false,
            fifo: VecDeque::new(),
            last_active_tick: 0,
        });
    }
}

/// Initializes the kernel audio mixer subsystem (hardware DMA runs in `audio_hda.artdrv`).
pub fn init() {
    {
        let mut br = AUDIO_BRIDGE.lock();
        ensure_system_channel(&mut br);
    }
    let mut info = AUDIO_INFO.lock();
    info.controller_name = String::from(DRIVER.AUDIO.FALLBACK_DEVICE);
    info.backend = AudioBackendKind::PcSpeaker;
    info.dma_ready = false;
    info.spk_present = true;
    DMA_ACTIVE.store(false, Ordering::Release);
    serial_println!(
        "[AUDIO] Multi-stream mixer subsystem ready (awaiting /System/Drivers/audio_hda.artdrv)."
    );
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
        ensure_system_channel(&mut br);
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

/// Updates discovered headphone/speaker/microphone endpoint & jack-sense state from `audio_hda.artdrv`.
#[allow(clippy::too_many_arguments)]
pub fn update_endpoints_from_artdrv(
    pid: u64,
    hp_plugged: bool,
    mic_present: bool,
    spk_present: bool,
    adc_nid: u8,
    hp_pin: u8,
    mic_pin: u8,
    mic_dma_ready: bool,
    active_is_hp: bool,
) -> bool {
    {
        let br = AUDIO_BRIDGE.lock();
        if br.owner_pid != Some(pid) {
            return false;
        }
    }

    let prev_hp = HP_PLUGGED.swap(hp_plugged, Ordering::Relaxed);
    MIC_PRESENT.store(mic_present, Ordering::Relaxed);
    let mode = output_mode();
    let eff_hp = match mode {
        AudioOutputMode::Headphones => true,
        AudioOutputMode::Speakers => false,
        AudioOutputMode::Auto => hp_plugged || active_is_hp,
    };
    ACTIVE_OUTPUT_HP.store(eff_hp, Ordering::Relaxed);

    let first_report = {
        let mut info = AUDIO_INFO.lock();
        let was_unset = info.hp_pin_nid == 0 && info.mic_pin_nid == 0 && info.adc_nid == 0;
        info.hp_plugged = hp_plugged;
        info.mic_present = mic_present;
        info.spk_present = spk_present;
        info.adc_nid = adc_nid;
        info.hp_pin_nid = hp_pin;
        info.mic_pin_nid = mic_pin;
        info.mic_dma_ready = mic_dma_ready;
        info.active_output_is_hp = eff_hp;
        was_unset
    };

    if !first_report && prev_hp != hp_plugged {
        let title = crate::i18n::tr("audio.notify_title", "Audio Output");
        let body = if hp_plugged {
            crate::i18n::tr("audio.hp_connected", "Headphones connected")
        } else {
            crate::i18n::tr("audio.hp_disconnected", "Headphones disconnected - using Speakers")
        };
        crate::ui::notifications::push(
            "Audio",
            &title,
            &body,
            crate::ui::notifications::NotifyTone::Info,
        );
    }

    serial_println!(
        "[AUDIO] Endpoints: hp_plugged={} active={} mic_present={} mic_dma={} (ADC=0x{:02x} HP=0x{:02x} MIC=0x{:02x})",
        hp_plugged,
        if eff_hp { "Headphones" } else { "Speakers" },
        mic_present,
        mic_dma_ready,
        adc_nid,
        hp_pin,
        mic_pin
    );
    true
}

/// Mixes all active per-application software PCM channels and drains up to `out.len()` bytes
/// of 48 kHz 16-bit interleaved stereo PCM to `audio_hda.artdrv`.
pub fn poll_pcm_work(pid: u64, out: &mut [u8]) -> usize {
    let mut br = AUDIO_BRIDGE.lock();
    if br.owner_pid != Some(pid) {
        return 0;
    }
    ensure_system_channel(&mut br);

    let now = timer::ticks();
    // Prune non-system channels that have been empty and idle for > 10 seconds
    br.channels.retain(|ch| {
        ch.id == 0 || !ch.fifo.is_empty() || now.saturating_sub(ch.last_active_tick) < 1000
    });

    let max_samples = (out.len() / 2) & !1; // stereo L/R alignment
    let mut avail_samples = 0usize;
    for ch in &br.channels {
        if !ch.paused && ch.fifo.len() > avail_samples {
            avail_samples = ch.fifo.len();
        }
    }
    let count = avail_samples.min(max_samples) & !1;
    if count == 0 {
        return 0;
    }

    let master_muted = is_muted();
    let master_vol = volume() as i32;

    for i in 0..count {
        let mut acc: i32 = 0;
        for ch in &mut br.channels {
            if ch.paused {
                continue;
            }
            if let Some(s) = ch.fifo.pop_front() {
                if !ch.muted && ch.volume > 0 {
                    acc += (s as i32 * ch.volume as i32) / 100;
                }
            }
        }
        let mixed = if master_muted || master_vol == 0 {
            0i16
        } else {
            ((acc * master_vol) / 100).clamp(-32767, 32767) as i16
        };
        let le = mixed.to_le_bytes();
        out[i * 2] = le[0];
        out[i * 2 + 1] = le[1];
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

/// Appends captured 16 kHz mono PCM16 bytes from Intel HDA Input DMA into the kernel mic ring.
pub fn push_mic_pcm_from_artdrv(pid: u64, pcm_le_bytes: &[u8], raw_peak: u8) -> bool {
    let mut br = AUDIO_BRIDGE.lock();
    if br.owner_pid != Some(pid) {
        return false;
    }
    if !MIC_RECORDING.load(Ordering::Relaxed) {
        MIC_PEAK.store(0, Ordering::Relaxed);
        return true;
    }
    let muted = MIC_MUTED.load(Ordering::Relaxed);
    let gain = MIC_VOLUME.load(Ordering::Relaxed) as i32;
    let eff_peak = if muted || gain == 0 {
        0
    } else {
        (((raw_peak as i32) * gain) / 100).clamp(0, 100) as u8
    };
    MIC_PEAK.store(eff_peak, Ordering::Relaxed);

    let pairs = pcm_le_bytes.len() / 2;
    let avail = MAX_MIC_PCM_SAMPLES.saturating_sub(br.mic_pcm.len());
    let take = pairs.min(avail);
    for i in 0..take {
        let s = i16::from_le_bytes([pcm_le_bytes[i * 2], pcm_le_bytes[i * 2 + 1]]) as i32;
        let scaled = if muted || gain == 0 {
            0i16
        } else {
            ((s * gain) / 100).clamp(-32767, 32767) as i16
        };
        br.mic_pcm.push(scaled);
    }
    true
}

/// Falls back cleanly to PC Speaker when `audio_hda.artdrv` exits or is unloaded.
pub fn on_driver_exit(pid: u64) {
    let unbound = {
        let mut br = AUDIO_BRIDGE.lock();
        if br.owner_pid == Some(pid) {
            br.owner_pid = None;
            for ch in &mut br.channels {
                ch.fifo.clear();
            }
            true
        } else {
            false
        }
    };
    if unbound {
        DMA_ACTIVE.store(false, Ordering::Release);
        HP_PLUGGED.store(false, Ordering::Relaxed);
        ACTIVE_OUTPUT_HP.store(false, Ordering::Relaxed);
        MIC_PRESENT.store(false, Ordering::Relaxed);
        MIC_RECORDING.store(false, Ordering::Relaxed);
        MIC_PEAK.store(0, Ordering::Relaxed);
        let mut info = AUDIO_INFO.lock();
        info.controller_name = String::from(DRIVER.AUDIO.FALLBACK_DEVICE);
        info.backend = AudioBackendKind::PcSpeaker;
        info.hda_present = false;
        info.dma_ready = false;
        info.hp_plugged = false;
        info.active_output_is_hp = false;
        info.mic_present = false;
        info.mic_dma_ready = false;
        serial_println!("[AUDIO] .artdrv unbound (PID={}) -> PC Speaker fallback.", pid);
    }
}

/// Loads saved master volume, mute, output routing & microphone settings from `/Data/System/audio.cfg`.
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
                    } else if key == "output" {
                        let m = AudioOutputMode::from_str(v);
                        OUTPUT_MODE.store(m as u8, Ordering::Relaxed);
                        recompute_active_output();
                    } else if key == "mic_volume" {
                        if let Ok(vol) = v.trim().parse::<u8>() {
                            MIC_VOLUME.store(vol.min(100), Ordering::Relaxed);
                        }
                    } else if key == "mic_muted" {
                        if let Some(m) = parse_bool_flag(v) {
                            MIC_MUTED.store(m, Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    }
}

fn save_config() {
    let body = format!(
        "# Artan OS Audio Mixer & Endpoints\n{}={}\n{}={}\noutput={}\nmic_volume={}\nmic_muted={}\n",
        DRIVER.AUDIO.KEY.VOLUME,
        volume(),
        DRIVER.AUDIO.KEY.MUTED,
        is_muted(),
        output_mode().as_str(),
        mic_volume(),
        is_mic_muted()
    );
    let _ = fs::write_file(AUDIO_CFG_PATH, body.as_bytes());
}

fn recompute_active_output() {
    let eff = match output_mode() {
        AudioOutputMode::Headphones => true,
        AudioOutputMode::Speakers => false,
        AudioOutputMode::Auto => HP_PLUGGED.load(Ordering::Relaxed),
    };
    ACTIVE_OUTPUT_HP.store(eff, Ordering::Relaxed);
    let mut info = AUDIO_INFO.lock();
    info.output_mode = output_mode();
    info.active_output_is_hp = eff;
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

#[inline]
pub fn output_mode() -> AudioOutputMode {
    AudioOutputMode::from_u8(OUTPUT_MODE.load(Ordering::Relaxed))
}

#[inline]
pub fn is_headphones_plugged() -> bool {
    HP_PLUGGED.load(Ordering::Relaxed)
}

#[inline]
pub fn is_active_output_headphones() -> bool {
    ACTIVE_OUTPUT_HP.load(Ordering::Relaxed)
}

pub fn set_output_mode(mode: AudioOutputMode) {
    OUTPUT_MODE.store(mode as u8, Ordering::Relaxed);
    recompute_active_output();
    save_config();
}

#[inline]
pub fn is_mic_present() -> bool {
    MIC_PRESENT.load(Ordering::Relaxed)
}

#[inline]
pub fn mic_volume() -> u8 {
    MIC_VOLUME.load(Ordering::Relaxed)
}

#[inline]
pub fn is_mic_muted() -> bool {
    MIC_MUTED.load(Ordering::Relaxed)
}

#[inline]
pub fn is_mic_recording() -> bool {
    MIC_RECORDING.load(Ordering::Relaxed)
}

#[inline]
pub fn mic_peak_level() -> u8 {
    MIC_PEAK.load(Ordering::Relaxed)
}

pub fn set_mic_volume(vol: u8) {
    MIC_VOLUME.store(vol.min(100), Ordering::Relaxed);
    save_config();
}

pub fn set_mic_muted(muted: bool) {
    MIC_MUTED.store(muted, Ordering::Relaxed);
    if muted {
        MIC_PEAK.store(0, Ordering::Relaxed);
    }
    save_config();
}

/// Starts microphone PCM recording (clearing any previous unsaved recording buffer).
pub fn start_mic_recording() {
    let mut br = AUDIO_BRIDGE.lock();
    br.mic_pcm.clear();
    br.mic_start_tick = timer::ticks();
    MIC_RECORDING.store(true, Ordering::Release);
    MIC_PEAK.store(0, Ordering::Relaxed);
    serial_println!("[AUDIO] Microphone recording started (16 kHz mono PCM16).");
}

/// Stops active microphone recording while retaining buffered samples for [`save_mic_recording_wav`].
pub fn stop_mic_recording() {
    MIC_RECORDING.store(false, Ordering::Release);
    MIC_PEAK.store(0, Ordering::Relaxed);
    serial_println!("[AUDIO] Microphone recording stopped.");
}

/// Encodes captured microphone audio into a standards-compliant 16 kHz mono `.wav` file.
pub fn save_mic_recording_wav(opt_path: Option<&str>) -> Result<(String, usize), &'static str> {
    MIC_RECORDING.store(false, Ordering::Release);
    MIC_PEAK.store(0, Ordering::Relaxed);

    let (mut samples, elapsed_ticks) = {
        let mut br = AUDIO_BRIDGE.lock();
        let elapsed = timer::ticks().saturating_sub(br.mic_start_tick);
        let taken = core::mem::take(&mut br.mic_pcm);
        (taken, elapsed)
    };

    // If running in QEMU without a host mic source, pad clean silence matching duration so the WAV is valid & playable.
    if samples.is_empty() {
        let secs = ((elapsed_ticks / 100).clamp(1, 30)) as usize;
        samples = vec![0i16; secs * (MIC_SAMPLE_RATE_HZ as usize)];
    }

    let wav_bytes = crate::audio::wav::encode_wav_pcm16(&samples, MIC_SAMPLE_RATE_HZ, 1);

    let out_path = if let Some(p) = opt_path {
        if !p.trim().is_empty() {
            String::from(p.trim())
        } else {
            default_voice_wav_path()
        }
    } else {
        default_voice_wav_path()
    };

    fs::write_file(&out_path, &wav_bytes)?;
    serial_println!(
        "[AUDIO] Saved microphone WAV '{}' ({} samples, {} bytes).",
        out_path,
        samples.len(),
        wav_bytes.len()
    );
    Ok((out_path, wav_bytes.len()))
}

fn default_voice_wav_path() -> String {
    let home = crate::security::active_user().home_dir;
    let music_dir = format!("{}/Music", home);
    let _ = fs::create_dir(&music_dir);
    let dt = rtc::now_local();
    let mut out = format!(
        "{}/voice_{:04}{:02}{:02}_{:02}{:02}{:02}.wav",
        music_dir, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
    );
    if fs::read_file(&out).is_ok() {
        for n in 1..=99u32 {
            let cand = format!(
                "{}/voice_{:04}{:02}{:02}_{:02}{:02}{:02}_{}.wav",
                music_dir, dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second, n
            );
            if fs::read_file(&cand).is_err() {
                out = cand;
                break;
            }
        }
    }
    out
}

pub fn snapshot() -> AudioSnapshot {
    let mut snap = AUDIO_INFO.lock().clone();
    snap.volume = volume();
    snap.muted = is_muted();
    snap.output_mode = output_mode();
    snap.hp_plugged = is_headphones_plugged();
    snap.active_output_is_hp = is_active_output_headphones();
    snap.mic_present = is_mic_present();
    snap.mic_muted = is_mic_muted();
    snap.mic_volume = mic_volume();
    snap.mic_recording = is_mic_recording();
    snap.mic_peak_level = mic_peak_level();
    snap.pcm_frames_played = PCM_FRAMES_PLAYED.load(Ordering::Relaxed);
    snap
}

/// Returns active per-application mixer channels as `(id, app_name, volume_pct, muted, is_active)`.
pub fn mixer_snapshot() -> Vec<(u32, String, u8, bool, bool)> {
    let mut br = AUDIO_BRIDGE.lock();
    ensure_system_channel(&mut br);
    br.channels
        .iter()
        .map(|c| (c.id, c.app_name.clone(), c.volume, c.muted, !c.fifo.is_empty()))
        .collect()
}

/// Formats pipe-delimited mixer rows (`id|app_name|vol|muted|active\n`) for Ring 3 clients.
pub fn format_mixer_table() -> String {
    let mut out = String::new();
    for (id, name, vol, muted, active) in mixer_snapshot() {
        let clean = name.replace('|', "/").replace('\n', " ");
        out.push_str(&format!(
            "{}|{}|{}|{}|{}\n",
            id,
            clean,
            vol,
            if muted { 1 } else { 0 },
            if active { 1 } else { 0 }
        ));
    }
    out
}

/// Sets volume (`0..=100`) on a specific mixer channel by `id`.
pub fn set_channel_volume(id: u32, vol: u8) -> bool {
    let mut br = AUDIO_BRIDGE.lock();
    ensure_system_channel(&mut br);
    if let Some(ch) = br.channels.iter_mut().find(|c| c.id == id) {
        ch.volume = vol.min(100);
        true
    } else {
        false
    }
}

/// Sets mute flag on a specific mixer channel by `id`.
pub fn set_channel_muted(id: u32, muted: bool) -> bool {
    let mut br = AUDIO_BRIDGE.lock();
    ensure_system_channel(&mut br);
    if let Some(ch) = br.channels.iter_mut().find(|c| c.id == id) {
        ch.muted = muted;
        true
    } else {
        false
    }
}

/// Toggles mute flag on a specific mixer channel by `id`.
pub fn toggle_channel_muted(id: u32) -> bool {
    let mut br = AUDIO_BRIDGE.lock();
    ensure_system_channel(&mut br);
    if let Some(ch) = br.channels.iter_mut().find(|c| c.id == id) {
        ch.muted = !ch.muted;
        true
    } else {
        false
    }
}

/// Enqueues 48 kHz 16-bit interleaved stereo PCM frames for a specific application channel (`owner_pid`, `app_name`).
pub fn enqueue_stereo_48k_for_app(owner_pid: u64, app_name: &str, stereo_i16: &[i16]) -> bool {
    if stereo_i16.is_empty() || !DMA_ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    let mut br = AUDIO_BRIDGE.lock();
    if br.owner_pid.is_none() {
        return false;
    }
    ensure_system_channel(&mut br);
    let now = timer::ticks();

    let ch_idx = if owner_pid == 0 {
        0usize
    } else if let Some(idx) = br.channels.iter().position(|c| c.owner_pid == owner_pid) {
        idx
    } else if br.channels.len() < MAX_MIXER_CHANNELS {
        let id = br.next_channel_id;
        br.next_channel_id = br.next_channel_id.wrapping_add(1).max(1);
        let label = if app_name.trim().is_empty() {
            format!("App #{}", owner_pid)
        } else {
            String::from(app_name.trim())
        };
        br.channels.push(AudioMixerChannel {
            id,
            owner_pid,
            app_name: label,
            volume: 100,
            muted: false,
            paused: false,
            fifo: VecDeque::new(),
            last_active_tick: now,
        });
        br.channels.len() - 1
    } else {
        0usize
    };

    let ch = &mut br.channels[ch_idx];
    ch.paused = false;
    ch.last_active_tick = now;
    let avail = MAX_CHANNEL_FIFO_SAMPLES.saturating_sub(ch.fifo.len()) & !1;
    let take = stereo_i16.len().min(avail) & !1;
    if take == 0 {
        return false;
    }
    ch.fifo.extend(stereo_i16[..take].iter().copied());
    true
}

/// Stops and clears any queued DMA playback for `owner_pid`.
pub fn stop_app_playback(owner_pid: u64) {
    let mut br = AUDIO_BRIDGE.lock();
    for ch in &mut br.channels {
        if ch.owner_pid == owner_pid {
            ch.fifo.clear();
            ch.paused = false;
        }
    }
}

/// Pauses or resumes hardware DMA playback for `owner_pid`'s mixer channel.
pub fn set_app_paused(owner_pid: u64, paused: bool) -> bool {
    let mut br = AUDIO_BRIDGE.lock();
    for ch in &mut br.channels {
        if ch.owner_pid == owner_pid {
            ch.paused = paused;
            ch.last_active_tick = timer::ticks();
            return true;
        }
    }
    false
}

/// Returns `(has_queued_audio, is_paused, remaining_ms)` for `owner_pid`'s mixer channel.
pub fn app_playback_state(owner_pid: u64) -> (bool, bool, u32) {
    let br = AUDIO_BRIDGE.lock();
    for ch in &br.channels {
        if ch.owner_pid == owner_pid {
            let frames = (ch.fifo.len() / 2) as u64;
            let rem_ms = ((frames * 1000) / (SAMPLE_RATE_HZ as u64)) as u32;
            return (frames > 0, ch.paused, rem_ms);
        }
    }
    (false, false, 0)
}

/// Enqueues 48 kHz 16-bit interleaved stereo PCM frames into System Sounds (Channel 0).
pub fn play_stereo_48k_pcm(stereo_i16: &[i16]) -> bool {
    if is_muted() || volume() == 0 {
        return false;
    }
    enqueue_stereo_48k_for_app(0, "System Sounds", stereo_i16)
}

/// Synthesizes a smooth, envelope-shaped pure-integer sine tone and queues it to `audio_hda.artdrv` (or PC Speaker fallback).
pub fn play_tone(freq_hz: u32, duration_ms: u64) {
    if is_muted() || volume() == 0 || !(20..=20_000).contains(&freq_hz) {
        return;
    }
    let dur_ms = duration_ms.clamp(15, 2_000);

    if DMA_ACTIVE.load(Ordering::Acquire) {
        let total_frames = ((SAMPLE_RATE_HZ as u64 * dur_ms) / 1000) as usize;
        let max_amp: i32 = 14_000; // Master & channel gain applied live in software mixer
        let phase_step_fp16: u64 = ((freq_hz as u64) * (256u64 << 16)) / (SAMPLE_RATE_HZ as u64);
        let env_frames = (total_frames / 10).clamp(64, 480);

        let mut buf = vec![0i16; total_frames * 2];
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
        if enqueue_stereo_48k_for_app(0, "System Sounds", &buf) {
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
