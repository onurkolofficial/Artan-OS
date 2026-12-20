//! # Apple AIFF, Sun/NeXT AU & Artan Native `.artau` Decoders (`kernel/src/audio/pcm_containers.rs`)
//!
//! Pure-integer zero-dependency audio decoders for:
//! - `.aiff` / `.aif`: Big-endian `FORM`/`AIFF` (`COMM` 80-bit IEEE extended rate + `SSND` 8/16/24-bit PCM)
//! - `.au` / `.snd`: Big-endian Sun/NeXT AU (u-Law, A-Law, 8/16/24/32-bit PCM, IEEE float32)
//! - `.artau`: Artan OS Native Audio container (`"ARTAU01\0"`, PCM16 or 4:1 IMA-ADPCM)

use alloc::string::String;
use alloc::vec::Vec;

use super::wav::ima_decode_nibble;
use super::{alaw_to_i16, ieee_f32_bits_to_i16, ulaw_to_i16, AudioFormat, AudioInfo, DecodedPcm};

#[inline]
fn be_u16(b: &[u8], o: usize) -> u16 {
    u16::from_be_bytes([b[o], b[o + 1]])
}

#[inline]
fn be_u32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Decodes an 80-bit IEEE 754 extended float (used by AIFF `COMM` chunk) into an integer sample rate in Hz (zero FPU).
fn decode_ieee_ext80_u32(b: &[u8]) -> u32 {
    if b.len() < 10 {
        return 44_100;
    }
    let exp = (((b[0] & 0x7F) as i32) << 8 | (b[1] as i32)) - 16383;
    let mant = u64::from_be_bytes([b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]]);
    if exp < 0 || exp > 31 || mant == 0 {
        return 44_100;
    }
    let shift = 63 - exp;
    (mant >> (shift as u32)) as u32
}

// ============================================================================
// Apple AIFF / AIFC (`.aiff`, `.aif`)
// ============================================================================

struct ParsedAiff<'a> {
    channels: u16,
    num_frames: u32,
    sample_size: u16,
    sample_rate: u32,
    ssnd: &'a [u8],
    title: String,
    artist: String,
}

fn parse_aiff(bytes: &[u8]) -> Result<ParsedAiff<'_>, &'static str> {
    if bytes.len() < 38
        || &bytes[0..4] != b"FORM"
        || (&bytes[8..12] != b"AIFF" && &bytes[8..12] != b"AIFC")
    {
        return Err("AIFF: Invalid FORM/AIFF header");
    }
    let mut off = 12usize;
    let mut channels = 0u16;
    let mut num_frames = 0u32;
    let mut sample_size = 0u16;
    let mut sample_rate = 0u32;
    let mut ssnd: Option<&[u8]> = None;
    let mut title = String::new();
    let mut artist = String::new();

    while off + 8 <= bytes.len() {
        let cid = &bytes[off..off + 4];
        let clen = be_u32(bytes, off + 4) as usize;
        let start = off + 8;
        let end = start.saturating_add(clen).min(bytes.len());

        if cid == b"COMM" && end >= start + 18 {
            channels = be_u16(bytes, start);
            num_frames = be_u32(bytes, start + 2);
            sample_size = be_u16(bytes, start + 6);
            sample_rate = decode_ieee_ext80_u32(&bytes[start + 8..start + 18]);
        } else if cid == b"SSND" && end >= start + 8 {
            let ssnd_off = be_u32(bytes, start) as usize;
            let pcm_start = (start + 8).saturating_add(ssnd_off).min(end);
            ssnd = Some(&bytes[pcm_start..end]);
        } else if cid == b"NAME" && title.is_empty() {
            if let Ok(s) = core::str::from_utf8(&bytes[start..end]) {
                title = String::from(s.trim_end_matches('\0').trim());
            }
        } else if cid == b"AUTH" && artist.is_empty() {
            if let Ok(s) = core::str::from_utf8(&bytes[start..end]) {
                artist = String::from(s.trim_end_matches('\0').trim());
            }
        }
        off = start + clen + (clen & 1);
    }

    if channels == 0 || sample_rate == 0 {
        return Err("AIFF: Missing COMM chunk");
    }
    let ssnd_data = ssnd.ok_or("AIFF: Missing SSND audio data")?;
    Ok(ParsedAiff {
        channels,
        num_frames,
        sample_size,
        sample_rate,
        ssnd: ssnd_data,
        title,
        artist,
    })
}

pub fn probe_aiff(bytes: &[u8]) -> Result<AudioInfo, &'static str> {
    let a = parse_aiff(bytes)?;
    let bps = a.sample_size.clamp(8, 32);
    let playable = matches!(bps, 8 | 16 | 24);
    let duration_ms = ((a.num_frames as u64) * 1000) / (a.sample_rate.max(1) as u64);
    let mut info = AudioInfo::empty(AudioFormat::Aiff, "AIFF PCM (BE)");
    info.sample_rate = a.sample_rate;
    info.channels = a.channels.min(8) as u8;
    info.bits_per_sample = bps as u8;
    info.bitrate_kbps = (a.sample_rate * (a.channels as u32) * (bps as u32)) / 1000;
    info.duration_ms = duration_ms;
    info.playable = playable;
    info.title = a.title;
    info.artist = a.artist;
    Ok(info)
}

pub fn decode_aiff(bytes: &[u8], max_seconds: u32) -> Result<DecodedPcm, &'static str> {
    let a = parse_aiff(bytes)?;
    let info = probe_aiff(bytes)?;
    if !info.playable {
        return Err("AIFF: Unsupported sample bit depth");
    }
    let ch = (a.channels as usize).clamp(1, 2);
    let bps_bytes = ((a.sample_size + 7) / 8) as usize;
    let frame_bytes = (a.channels as usize) * bps_bytes;
    let max_frames = (a.sample_rate as usize).saturating_mul(max_seconds as usize);
    let frames = (a.ssnd.len() / frame_bytes.max(1))
        .min(a.num_frames as usize)
        .min(max_frames);
    let mut samples = Vec::with_capacity(frames * ch);
    for f in 0..frames {
        let base = f * frame_bytes;
        for c in 0..ch {
            let o = base + c * bps_bytes;
            let s: i16 = match bps_bytes {
                1 => (a.ssnd[o] as i8 as i16) << 8,
                2 => i16::from_be_bytes([a.ssnd[o], a.ssnd[o + 1]]),
                3 => i16::from_be_bytes([a.ssnd[o], a.ssnd[o + 1]]),
                _ => 0,
            };
            samples.push(s);
        }
    }
    Ok(DecodedPcm {
        info,
        sample_rate: a.sample_rate,
        channels: ch as u8,
        samples,
    })
}

// ============================================================================
// Sun / NeXT AU (`.au`, `.snd`)
// ============================================================================

pub fn probe_au(bytes: &[u8]) -> Result<AudioInfo, &'static str> {
    if bytes.len() < 24 || &bytes[0..4] != b".snd" {
        return Err("AU: Invalid .snd magic");
    }
    let data_off = (be_u32(bytes, 4) as usize).clamp(24, bytes.len());
    let data_size_raw = be_u32(bytes, 8);
    let encoding = be_u32(bytes, 12);
    let sample_rate = be_u32(bytes, 16).max(1);
    let channels = be_u32(bytes, 20).clamp(1, 8) as u8;
    let data_len = if data_size_raw == 0xFFFF_FFFF {
        bytes.len().saturating_sub(data_off)
    } else {
        (data_size_raw as usize).min(bytes.len().saturating_sub(data_off))
    };

    let (codec, bps, playable) = match encoding {
        1 => ("AU G.711 u-Law", 8u8, true),
        2 => ("AU PCM 8-bit", 8u8, true),
        3 => ("AU PCM 16-bit", 16u8, true),
        4 => ("AU PCM 24-bit", 24u8, true),
        5 => ("AU PCM 32-bit", 32u8, true),
        6 => ("AU IEEE Float32", 32u8, true),
        27 => ("AU G.711 A-Law", 8u8, true),
        _ => ("AU Unknown", 8u8, false),
    };
    let frame_bytes = (channels as usize) * ((bps as usize) / 8).max(1);
    let total_frames = data_len / frame_bytes.max(1);
    let mut info = AudioInfo::empty(AudioFormat::Au, codec);
    info.sample_rate = sample_rate;
    info.channels = channels;
    info.bits_per_sample = bps;
    info.bitrate_kbps = (sample_rate * (channels as u32) * (bps as u32)) / 1000;
    info.duration_ms = ((total_frames as u64) * 1000) / (sample_rate as u64);
    info.playable = playable;
    if data_off > 24 {
        if let Ok(ann) = core::str::from_utf8(&bytes[24..data_off]) {
            info.title = String::from(ann.trim_end_matches('\0').trim());
        }
    }
    Ok(info)
}

pub fn decode_au(bytes: &[u8], max_seconds: u32) -> Result<DecodedPcm, &'static str> {
    let info = probe_au(bytes)?;
    if !info.playable {
        return Err("AU: Unsupported AU encoding");
    }
    let data_off = (be_u32(bytes, 4) as usize).clamp(24, bytes.len());
    let encoding = be_u32(bytes, 12);
    let data = &bytes[data_off..];
    let ch = (info.channels as usize).clamp(1, 2);
    let bps_bytes = (info.bits_per_sample as usize / 8).max(1);
    let frame_bytes = (info.channels as usize) * bps_bytes;
    let max_frames = (info.sample_rate as usize).saturating_mul(max_seconds as usize);
    let frames = (data.len() / frame_bytes.max(1)).min(max_frames);
    let mut samples = Vec::with_capacity(frames * ch);

    for f in 0..frames {
        let base = f * frame_bytes;
        for c in 0..ch {
            let o = base + c * bps_bytes;
            let s: i16 = match encoding {
                1 => ulaw_to_i16(data[o]),
                2 => (data[o] as i8 as i16) << 8,
                3 => i16::from_be_bytes([data[o], data[o + 1]]),
                4 => i16::from_be_bytes([data[o], data[o + 1]]),
                5 => i16::from_be_bytes([data[o], data[o + 1]]),
                6 => ieee_f32_bits_to_i16(be_u32(data, o)),
                27 => alaw_to_i16(data[o]),
                _ => 0,
            };
            samples.push(s);
        }
    }
    let sr = info.sample_rate;
    Ok(DecodedPcm {
        info,
        sample_rate: sr,
        channels: ch as u8,
        samples,
    })
}

// ============================================================================
// Artan Native Audio (`.artau`: `"ARTAU01\0"`, PCM16 or 4:1 IMA-ADPCM)
// ============================================================================

pub fn probe_artau(bytes: &[u8]) -> Result<AudioInfo, &'static str> {
    if bytes.len() < 24 || &bytes[0..8] != b"ARTAU01\0" {
        return Err("ARTAU: Invalid header");
    }
    let codec_id = bytes[8];
    let channels = bytes[9].clamp(1, 2);
    let sample_rate = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]).max(1);
    let frame_count = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let (codec, bps, playable) = match codec_id {
        0 => ("ARTAU PCM16", 16u8, true),
        1 => ("ARTAU IMA-ADPCM", 4u8, true),
        _ => ("ARTAU Unknown", 16u8, false),
    };
    let mut info = AudioInfo::empty(AudioFormat::ArtAu, codec);
    info.sample_rate = sample_rate;
    info.channels = channels;
    info.bits_per_sample = bps;
    info.bitrate_kbps = (sample_rate * (channels as u32) * (bps as u32)) / 1000;
    info.duration_ms = ((frame_count as u64) * 1000) / (sample_rate as u64);
    info.playable = playable;
    Ok(info)
}

pub fn decode_artau(bytes: &[u8], max_seconds: u32) -> Result<DecodedPcm, &'static str> {
    let info = probe_artau(bytes)?;
    if !info.playable {
        return Err("ARTAU: Unsupported codec ID");
    }
    let codec_id = bytes[8];
    let ch = info.channels as usize;
    let frame_count = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]) as usize;
    let max_frames = (info.sample_rate as usize)
        .saturating_mul(max_seconds as usize)
        .min(frame_count);
    let payload = &bytes[24..];
    let mut samples = Vec::with_capacity(max_frames * ch);

    if codec_id == 0 {
        let avail = (payload.len() / (ch * 2)).min(max_frames);
        for i in 0..(avail * ch) {
            samples.push(i16::from_le_bytes([payload[i * 2], payload[i * 2 + 1]]));
        }
    } else if codec_id == 1 {
        let mut pred = [0i32; 2];
        let mut idx = [0i32; 2];
        let mut p = 0usize;
        while p < payload.len() && (samples.len() / ch) < max_frames {
            let b = payload[p];
            if ch == 1 {
                samples.push(ima_decode_nibble(b & 0x0F, &mut pred[0], &mut idx[0]));
                if samples.len() < max_frames {
                    samples.push(ima_decode_nibble(b >> 4, &mut pred[0], &mut idx[0]));
                }
            } else {
                samples.push(ima_decode_nibble(b & 0x0F, &mut pred[0], &mut idx[0]));
                samples.push(ima_decode_nibble(b >> 4, &mut pred[1], &mut idx[1]));
            }
            p += 1;
        }
    }

    let sr = info.sample_rate;
    Ok(DecodedPcm {
        info,
        sample_rate: sr,
        channels: ch as u8,
        samples,
    })
}
