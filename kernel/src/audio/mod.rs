//! # Artan OS Multi-Format Audio Codec Engine (`kernel/src/audio/mod.rs`)
//!
//! Zero-dependency, pure-integer `#![no_std]` audio codec & metadata suite:
//! - **Full Playable Decoders (streamed to Intel HDA / AC'97 48 kHz Stereo DMA):**
//!   - `.wav` (RIFF WAVE: 8/16/24/32-bit PCM, IEEE 754 32-bit float, G.711 A-Law / u-Law, IMA ADPCM)
//!   - `.flac` (Full lossless FLAC: CONSTANT, VERBATIM, FIXED 0..4, LPC 1..32, Rice/Rice2, Mid/Side stereo)
//!   - `.aiff` / `.aif` (Apple AIFF big-endian 8/16/24-bit PCM)
//!   - `.au` / `.snd` (Sun/NeXT AU linear PCM, u-Law, A-Law, float)
//!   - `.artau` (Artan Native Audio: raw PCM16 & 4:1 IMA-ADPCM)
//!   - `.ogg` / `.oga` carrying **Ogg-FLAC** streams
//! - **Full Container & Tag Probers (Metadata + ID3v2/ID3v1/Vorbis/Opus/MP4 Tags):**
//!   - `.mp3` / `.mp2` / `.mp1` (ID3v2.2/2.3/2.4, ID3v1, MPEG-1/2/2.5 Layer I/II/III, Xing/Info/VBRI VBR)
//!   - `.ogg` / `.oga` (Ogg Vorbis identification + Vorbis Comments + granule duration)
//!   - `.opus` (Ogg Opus `OpusHead` + `OpusTags` + 48 kHz granule duration)
//!   - `.m4a` / `.aac` (ISO BMFF `mvhd`/`stsd`/`ilst` & raw ADTS `.aac`)

pub mod containers;
pub mod flac;
pub mod mp3;
pub mod mp3_tables;
pub mod ogg;
pub mod pcm_containers;
pub mod vorbis;
pub mod wav;

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::drivers::audio as hw_audio;
use crate::fs;

/// Recognized audio formats supported by Artan OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormat {
    Wav,
    Flac,
    Mp3,
    OggVorbis,
    OggOpus,
    OggFlac,
    Aiff,
    Au,
    M4a,
    Aac,
    ArtAu,
}

impl AudioFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wav => "WAV",
            Self::Flac => "FLAC",
            Self::Mp3 => "MP3",
            Self::OggVorbis => "OGG Vorbis",
            Self::OggOpus => "OGG Opus",
            Self::OggFlac => "OGG FLAC",
            Self::Aiff => "AIFF",
            Self::Au => "AU",
            Self::M4a => "M4A",
            Self::Aac => "AAC",
            Self::ArtAu => "ARTAU",
        }
    }
}

/// Complete probed audio metadata including optional ID3 / Vorbis / RIFF tags.
#[derive(Debug, Clone)]
pub struct AudioInfo {
    pub format: AudioFormat,
    pub codec: &'static str,
    pub sample_rate: u32,
    pub channels: u8,
    pub bits_per_sample: u8,
    pub bitrate_kbps: u32,
    pub duration_ms: u64,
    pub playable: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
}

impl AudioInfo {
    pub fn empty(format: AudioFormat, codec: &'static str) -> Self {
        Self {
            format,
            codec,
            sample_rate: 0,
            channels: 0,
            bits_per_sample: 0,
            bitrate_kbps: 0,
            duration_ms: 0,
            playable: false,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
        }
    }
}

/// Decoded raw interleaved signed 16-bit PCM audio buffer returned by playable decoders.
pub struct DecodedPcm {
    pub info: AudioInfo,
    pub sample_rate: u32,
    pub channels: u8,
    /// Interleaved signed 16-bit samples (`channels` samples per frame).
    pub samples: Vec<i16>,
}

/// Returns `true` if `name` ends with a recognized Artan OS audio file extension.
pub fn is_audio_extension(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.ends_with(".wav")
        || low.ends_with(".mp3")
        || low.ends_with(".mp2")
        || low.ends_with(".ogg")
        || low.ends_with(".oga")
        || low.ends_with(".opus")
        || low.ends_with(".flac")
        || low.ends_with(".aiff")
        || low.ends_with(".aif")
        || low.ends_with(".au")
        || low.ends_with(".snd")
        || low.ends_with(".m4a")
        || low.ends_with(".aac")
        || low.ends_with(".artau")
}

/// Detects format from magic bytes (falling back to extension) and extracts [`AudioInfo`].
pub fn probe_audio(bytes: &[u8], name_hint: &str) -> Result<AudioInfo, &'static str> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return wav::probe_wav(bytes);
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"fLaC" {
        return flac::probe_flac(bytes);
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return ogg::probe_ogg(bytes);
    }
    if bytes.len() >= 12
        && &bytes[0..4] == b"FORM"
        && (&bytes[8..12] == b"AIFF" || &bytes[8..12] == b"AIFC")
    {
        return pcm_containers::probe_aiff(bytes);
    }
    if bytes.len() >= 24 && &bytes[0..4] == b".snd" {
        return pcm_containers::probe_au(bytes);
    }
    if bytes.len() >= 16 && &bytes[0..8] == b"ARTAU01\0" {
        return pcm_containers::probe_artau(bytes);
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        return containers::probe_m4a(bytes);
    }
    if bytes.len() >= 3 && &bytes[0..3] == b"ID3" {
        return mp3::probe_mp3(bytes);
    }
    if bytes.len() >= 7 && bytes[0] == 0xFF && (bytes[1] & 0xF6) == 0xF0 {
        return containers::probe_adts_aac(bytes);
    }
    if bytes.len() >= 4 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0 {
        return mp3::probe_mp3(bytes);
    }

    let low = name_hint.to_ascii_lowercase();
    if low.ends_with(".wav") {
        wav::probe_wav(bytes)
    } else if low.ends_with(".flac") {
        flac::probe_flac(bytes)
    } else if low.ends_with(".ogg") || low.ends_with(".oga") || low.ends_with(".opus") {
        ogg::probe_ogg(bytes)
    } else if low.ends_with(".mp3") || low.ends_with(".mp2") {
        mp3::probe_mp3(bytes)
    } else if low.ends_with(".aiff") || low.ends_with(".aif") {
        pcm_containers::probe_aiff(bytes)
    } else if low.ends_with(".au") || low.ends_with(".snd") {
        pcm_containers::probe_au(bytes)
    } else if low.ends_with(".artau") {
        pcm_containers::probe_artau(bytes)
    } else if low.ends_with(".m4a") {
        containers::probe_m4a(bytes)
    } else if low.ends_with(".aac") {
        containers::probe_adts_aac(bytes)
    } else {
        Err("Audio: Unrecognized audio format")
    }
}

/// Probes any VFS audio file path without decoding the full waveform.
pub fn probe_audio_vfs(path: &str) -> Result<AudioInfo, &'static str> {
    let bytes = fs::read_file(path)?;
    probe_audio(&bytes, path)
}

/// Decodes any playable audio file (`.wav`, `.flac`, `.aiff`, `.au`, `.artau`, Ogg-FLAC) up to `max_seconds`.
pub fn decode_audio(bytes: &[u8], name_hint: &str, max_seconds: u32) -> Result<DecodedPcm, &'static str> {
    let max_secs = max_seconds.clamp(1, 30);
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return wav::decode_wav(bytes, max_secs);
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"fLaC" {
        return flac::decode_flac(bytes, max_secs);
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return ogg::decode_ogg(bytes, max_secs);
    }
    if bytes.len() >= 12
        && &bytes[0..4] == b"FORM"
        && (&bytes[8..12] == b"AIFF" || &bytes[8..12] == b"AIFC")
    {
        return pcm_containers::decode_aiff(bytes, max_secs);
    }
    if bytes.len() >= 24 && &bytes[0..4] == b".snd" {
        return pcm_containers::decode_au(bytes, max_secs);
    }
    if bytes.len() >= 16 && &bytes[0..8] == b"ARTAU01\0" {
        return pcm_containers::decode_artau(bytes, max_secs);
    }
    if (bytes.len() >= 3 && &bytes[0..3] == b"ID3")
        || (bytes.len() >= 4 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0)
        || name_hint.to_ascii_lowercase().ends_with(".mp3")
    {
        return mp3::decode_mp3(bytes, max_secs);
    }

    let info = probe_audio(bytes, name_hint)?;
    if !info.playable {
        return Err("Audio: Container metadata supported, lossy stream codec not playable yet");
    }
    Err("Audio: Decoder unavailable for format")
}

/// Pure-integer linear-interpolation resampler converting any decoded PCM stream to 48 kHz 16-bit Stereo with master volume scaling.
pub fn resample_to_48k_stereo(pcm: &DecodedPcm, volume_pct: u8) -> Vec<i16> {
    let ch = (pcm.channels as usize).max(1);
    let in_frames = pcm.samples.len() / ch;
    if in_frames == 0 || pcm.sample_rate == 0 {
        return Vec::new();
    }
    let out_rate = hw_audio::SAMPLE_RATE_HZ as u64;
    let in_rate = pcm.sample_rate as u64;
    let out_frames = (((in_frames as u64) * out_rate) / in_rate)
        .min(out_rate * 20) as usize;
    let vol = (volume_pct.min(100)) as i32;
    let mut out = vec![0i16; out_frames * 2];

    for of in 0..out_frames {
        // Fixed-point 16.16 source frame index for smooth linear interpolation.
        let pos_fp = ((of as u128) * (in_rate as u128) * 65536u128) / (out_rate as u128);
        let idx0 = ((pos_fp >> 16) as usize).min(in_frames - 1);
        let idx1 = (idx0 + 1).min(in_frames - 1);
        let frac = (pos_fp & 0xFFFF) as i32;
        let inv = 65536 - frac;

        let l0 = pcm.samples[idx0 * ch] as i32;
        let l1 = pcm.samples[idx1 * ch] as i32;
        let r0 = if ch >= 2 { pcm.samples[idx0 * ch + 1] as i32 } else { l0 };
        let r1 = if ch >= 2 { pcm.samples[idx1 * ch + 1] as i32 } else { l1 };

        let l = (l0 * inv + l1 * frac) >> 16;
        let r = (r0 * inv + r1 * frac) >> 16;

        out[of * 2] = ((l * vol) / 100).clamp(-32767, 32767) as i16;
        out[of * 2 + 1] = ((r * vol) / 100).clamp(-32767, 32767) as i16;
    }

    out
}

/// Decodes and plays any playable VFS audio file via the per-application software PCM mixer & hardware DMA.
pub fn play_audio_vfs(path: &str) -> Result<(AudioInfo, u64), &'static str> {
    let bytes = fs::read_file(path)?;
    let decoded = decode_audio(&bytes, path, 15)?;
    // Produce normalized full-scale 48kHz stereo; per-app & master volumes are applied live in the software mixer!
    let stereo_48k = resample_to_48k_stereo(&decoded, 100);
    let frames = (stereo_48k.len() / 2) as u64;
    if frames == 0 {
        return Ok((decoded.info, 0));
    }
    let (pid, app_name, _, _) = crate::task::current_task_meta();
    let ok = if pid == 0 {
        hw_audio::play_stereo_48k_pcm(&stereo_48k)
    } else {
        hw_audio::enqueue_stereo_48k_for_app(pid, &app_name, &stereo_48k)
    };
    if ok {
        Ok((decoded.info, frames))
    } else {
        Err("Audio: No DMA audio backend active or audio is muted")
    }
}

/// Converts one ITU-T G.711 u-Law byte into a 16-bit signed linear PCM sample.
#[inline]
pub fn ulaw_to_i16(u: u8) -> i16 {
    let inv = !u;
    let sign = inv & 0x80;
    let exp = ((inv >> 4) & 0x07) as i32;
    let mant = (inv & 0x0F) as i32;
    let mag = (((mant << 3) + 0x84) << exp) - 0x84;
    if sign != 0 {
        -(mag as i16)
    } else {
        mag as i16
    }
}

/// Converts one ITU-T G.711 A-Law byte into a 16-bit signed linear PCM sample.
#[inline]
pub fn alaw_to_i16(a: u8) -> i16 {
    let v = a ^ 0x55;
    let sign = v & 0x80;
    let exp = ((v >> 4) & 0x07) as i32;
    let mant = (v & 0x0F) as i32;
    let mag = if exp == 0 {
        (mant << 4) + 8
    } else {
        ((mant << 4) + 0x108) << (exp - 1)
    };
    if sign != 0 {
        mag as i16
    } else {
        -(mag as i16)
    }
}

/// Decodes a single IEEE 754 binary32 (`f32`) raw bit pattern in `[-1.0, +1.0]` to `i16` using pure integer math (zero FPU).
#[inline]
pub fn ieee_f32_bits_to_i16(bits: u32) -> i16 {
    let sign = (bits >> 31) != 0;
    let exp_raw = ((bits >> 23) & 0xFF) as i32;
    let mant_raw = bits & 0x007F_FFFF;
    if exp_raw == 0 || exp_raw == 255 {
        return 0;
    }
    let exp = exp_raw - 127;
    let mant = (1u32 << 23) | mant_raw;
    // Scale by 32767 (~ 2^15): value_i16 = mant * 2^(exp + 15 - 23) = mant * 2^(exp - 8)
    let shift = exp - 8;
    let mag: i32 = if shift >= 15 {
        32767
    } else if shift >= 0 {
        (mant << (shift as u32)).min(32767) as i32
    } else if shift > -24 {
        (mant >> ((-shift) as u32)) as i32
    } else {
        0
    };
    if sign {
        (-mag).clamp(-32767, 32767) as i16
    } else {
        mag.clamp(-32767, 32767) as i16
    }
}

/// Parses Vorbis Comment payload (`vendor_len + vendor + count + [len + KEY=VAL]...`) into `(title, artist, album)`.
pub fn parse_vorbis_comments(data: &[u8]) -> (String, String, String) {
    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();
    if data.len() < 8 {
        return (title, artist, album);
    }
    let vlen = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let mut pos = 4usize.saturating_add(vlen);
    if pos + 4 > data.len() {
        return (title, artist, album);
    }
    let count = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
    pos += 4;
    for _ in 0..count.min(64) {
        if pos + 4 > data.len() {
            break;
        }
        let len = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        pos += 4;
        if pos + len > data.len() {
            break;
        }
        if let Ok(entry) = core::str::from_utf8(&data[pos..pos + len]) {
            if let Some((k, v)) = entry.split_once('=') {
                let val = v.trim();
                if k.eq_ignore_ascii_case("TITLE") && title.is_empty() {
                    title = String::from(val);
                } else if k.eq_ignore_ascii_case("ARTIST") && artist.is_empty() {
                    artist = String::from(val);
                } else if k.eq_ignore_ascii_case("ALBUM") && album.is_empty() {
                    album = String::from(val);
                }
            }
        }
        pos += len;
    }
    (title, artist, album)
}
