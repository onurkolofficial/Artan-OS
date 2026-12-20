//! # RIFF WAVE (`.wav`) Decoder & Encoder (`kernel/src/audio/wav.rs`)
//!
//! Pure-integer zero-dependency `.wav` engine supporting:
//! - Format `1`: Uncompressed Linear PCM (`8`, `16`, `24`, `32`-bit, mono/stereo)
//! - Format `3`: IEEE 754 32-bit Floating-Point PCM (pure-integer bit conversion, zero FPU)
//! - Format `6`: ITU-T G.711 A-Law & Format `7`: ITU-T G.711 u-Law
//! - Format `17`: Microsoft/Intel IMA ADPCM 4-bit block compression
//! - RIFF `LIST`/`INFO` metadata (`INAM`, `IART`, `IPRD`) + PCM16 WAV encoder.

use alloc::string::String;
use alloc::vec::Vec;

use super::{alaw_to_i16, ieee_f32_bits_to_i16, ulaw_to_i16, AudioFormat, AudioInfo, DecodedPcm};

const IMA_INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];

#[inline]
pub fn ima_decode_nibble(nibble: u8, predictor: &mut i32, index: &mut i32) -> i16 {
    let step = IMA_STEP_TABLE[(*index).clamp(0, 88) as usize];
    let mut diff = step >> 3;
    if (nibble & 1) != 0 {
        diff += step >> 2;
    }
    if (nibble & 2) != 0 {
        diff += step >> 1;
    }
    if (nibble & 4) != 0 {
        diff += step;
    }
    if (nibble & 8) != 0 {
        *predictor -= diff;
    } else {
        *predictor += diff;
    }
    *predictor = (*predictor).clamp(-32768, 32767);
    *index = (*index + IMA_INDEX_TABLE[(nibble & 0x0F) as usize]).clamp(0, 88);
    *predictor as i16
}

struct ParsedWav<'a> {
    format_tag: u16,
    channels: u16,
    sample_rate: u32,
    byte_rate: u32,
    block_align: u16,
    bits_per_sample: u16,
    data: &'a [u8],
    title: String,
    artist: String,
    album: String,
}

fn parse_wav_chunks(bytes: &[u8]) -> Result<ParsedWav<'_>, &'static str> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("WAV: Invalid RIFF WAVE header");
    }
    let mut off = 12usize;
    let mut fmt_ok = false;
    let mut format_tag = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut byte_rate = 0u32;
    let mut block_align = 0u16;
    let mut bits_per_sample = 0u16;
    let mut data_slice: Option<&[u8]> = None;
    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();

    while off + 8 <= bytes.len() {
        let cid = &bytes[off..off + 4];
        let clen = u32::from_le_bytes([bytes[off + 4], bytes[off + 5], bytes[off + 6], bytes[off + 7]]) as usize;
        let start = off + 8;
        let end = start.saturating_add(clen).min(bytes.len());

        if cid == b"fmt " && end >= start + 16 {
            let b = &bytes[start..end];
            format_tag = u16::from_le_bytes([b[0], b[1]]);
            channels = u16::from_le_bytes([b[2], b[3]]);
            sample_rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            byte_rate = u32::from_le_bytes([b[8], b[9], b[10], b[11]]);
            block_align = u16::from_le_bytes([b[12], b[13]]);
            bits_per_sample = u16::from_le_bytes([b[14], b[15]]);
            fmt_ok = true;
        } else if cid == b"data" {
            data_slice = Some(&bytes[start..end]);
        } else if cid == b"LIST" && end >= start + 4 && &bytes[start..start + 4] == b"INFO" {
            let mut ioff = start + 4;
            while ioff + 8 <= end {
                let tag = &bytes[ioff..ioff + 4];
                let tlen = u32::from_le_bytes([
                    bytes[ioff + 4],
                    bytes[ioff + 5],
                    bytes[ioff + 6],
                    bytes[ioff + 7],
                ]) as usize;
                let ts = ioff + 8;
                let te = ts.saturating_add(tlen).min(end);
                if let Ok(raw) = core::str::from_utf8(&bytes[ts..te]) {
                    let clean = raw.trim_end_matches('\0').trim();
                    if tag == b"INAM" && title.is_empty() {
                        title = String::from(clean);
                    } else if tag == b"IART" && artist.is_empty() {
                        artist = String::from(clean);
                    } else if tag == b"IPRD" && album.is_empty() {
                        album = String::from(clean);
                    }
                }
                ioff = ts + tlen + (tlen & 1);
            }
        }
        off = start + clen + (clen & 1);
    }

    if !fmt_ok || channels == 0 || sample_rate == 0 {
        return Err("WAV: Missing or invalid 'fmt ' chunk");
    }
    let data = data_slice.ok_or("WAV: Missing 'data' chunk")?;

    Ok(ParsedWav {
        format_tag,
        channels,
        sample_rate,
        byte_rate,
        block_align,
        bits_per_sample,
        data,
        title,
        artist,
        album,
    })
}

fn wav_codec_info(tag: u16, bps: u16) -> (&'static str, bool) {
    match tag {
        1 if matches!(bps, 8 | 16 | 24 | 32) => ("PCM", true),
        3 if bps == 32 => ("IEEE Float32", true),
        6 => ("G.711 A-Law", true),
        7 => ("G.711 u-Law", true),
        17 => ("IMA ADPCM", true),
        _ => ("WAV Unknown", false),
    }
}

pub fn probe_wav(bytes: &[u8]) -> Result<AudioInfo, &'static str> {
    let w = parse_wav_chunks(bytes)?;
    let (codec, playable) = wav_codec_info(w.format_tag, w.bits_per_sample);
    let br = if w.byte_rate > 0 {
        w.byte_rate
    } else {
        w.sample_rate
            .saturating_mul(w.channels as u32)
            .saturating_mul((w.bits_per_sample as u32).max(8) / 8)
    };
    let duration_ms = if br > 0 {
        ((w.data.len() as u64) * 1000) / (br as u64)
    } else {
        0
    };
    let mut info = AudioInfo::empty(AudioFormat::Wav, codec);
    info.sample_rate = w.sample_rate;
    info.channels = w.channels.min(8) as u8;
    info.bits_per_sample = w.bits_per_sample.min(64) as u8;
    info.bitrate_kbps = (br * 8) / 1000;
    info.duration_ms = duration_ms;
    info.playable = playable;
    info.title = w.title;
    info.artist = w.artist;
    info.album = w.album;
    Ok(info)
}

pub fn decode_wav(bytes: &[u8], max_seconds: u32) -> Result<DecodedPcm, &'static str> {
    let w = parse_wav_chunks(bytes)?;
    let info = probe_wav(bytes)?;
    if !info.playable {
        return Err("WAV: Unsupported WAV sub-codec");
    }
    let ch = (w.channels as usize).clamp(1, 2);
    let max_frames = (w.sample_rate as usize).saturating_mul(max_seconds as usize);
    let mut samples = Vec::new();

    match w.format_tag {
        // Uncompressed Linear PCM (8 / 16 / 24 / 32-bit)
        1 => {
            let bps_bytes = (w.bits_per_sample / 8) as usize;
            let frame_bytes = (w.channels as usize) * bps_bytes;
            let frames = (w.data.len() / frame_bytes.max(1)).min(max_frames);
            samples.reserve(frames * ch);
            for f in 0..frames {
                let base = f * frame_bytes;
                for c in 0..ch {
                    let s_off = base + c * bps_bytes;
                    let val: i16 = match w.bits_per_sample {
                        8 => (((w.data[s_off] as i32) - 128) * 256) as i16,
                        16 => i16::from_le_bytes([w.data[s_off], w.data[s_off + 1]]),
                        24 => {
                            let s24 = ((w.data[s_off] as i32)
                                | ((w.data[s_off + 1] as i32) << 8)
                                | ((w.data[s_off + 2] as i8 as i32) << 16))
                                >> 8;
                            s24.clamp(-32768, 32767) as i16
                        }
                        32 => {
                            let s32 = i32::from_le_bytes([
                                w.data[s_off],
                                w.data[s_off + 1],
                                w.data[s_off + 2],
                                w.data[s_off + 3],
                            ]);
                            (s32 >> 16) as i16
                        }
                        _ => 0,
                    };
                    samples.push(val);
                }
            }
        }
        // IEEE 754 32-bit float (pure-integer decode)
        3 => {
            let frame_bytes = (w.channels as usize) * 4;
            let frames = (w.data.len() / frame_bytes.max(1)).min(max_frames);
            samples.reserve(frames * ch);
            for f in 0..frames {
                let base = f * frame_bytes;
                for c in 0..ch {
                    let s_off = base + c * 4;
                    let bits = u32::from_le_bytes([
                        w.data[s_off],
                        w.data[s_off + 1],
                        w.data[s_off + 2],
                        w.data[s_off + 3],
                    ]);
                    samples.push(ieee_f32_bits_to_i16(bits));
                }
            }
        }
        // G.711 A-Law (6) & u-Law (7)
        6 | 7 => {
            let frame_bytes = w.channels as usize;
            let frames = (w.data.len() / frame_bytes.max(1)).min(max_frames);
            samples.reserve(frames * ch);
            for f in 0..frames {
                let base = f * frame_bytes;
                for c in 0..ch {
                    let b = w.data[base + c];
                    samples.push(if w.format_tag == 6 { alaw_to_i16(b) } else { ulaw_to_i16(b) });
                }
            }
        }
        // IMA ADPCM (17)
        17 => {
            let ba = (w.block_align as usize).max(4 * ch);
            let mut off = 0usize;
            while off + 4 * ch <= w.data.len() && (samples.len() / ch) < max_frames {
                let blk_end = (off + ba).min(w.data.len());
                let mut pred = [0i32; 2];
                let mut idx = [0i32; 2];
                for c in 0..ch {
                    let h = off + c * 4;
                    pred[c] = i16::from_le_bytes([w.data[h], w.data[h + 1]]) as i32;
                    idx[c] = (w.data[h + 2] as i32).clamp(0, 88);
                    samples.push(pred[c] as i16);
                }
                let mut p = off + ch * 4;
                if ch == 1 {
                    while p < blk_end && samples.len() < max_frames {
                        let byte = w.data[p];
                        samples.push(ima_decode_nibble(byte & 0x0F, &mut pred[0], &mut idx[0]));
                        if samples.len() < max_frames {
                            samples.push(ima_decode_nibble(byte >> 4, &mut pred[0], &mut idx[0]));
                        }
                        p += 1;
                    }
                } else {
                    // Stereo IMA ADPCM interleaves 4 bytes (8 nibbles) per channel
                    while p + 8 <= blk_end && (samples.len() / 2) < max_frames {
                        let mut l8 = [0i16; 8];
                        let mut r8 = [0i16; 8];
                        for k in 0..4 {
                            let lb = w.data[p + k];
                            l8[k * 2] = ima_decode_nibble(lb & 0x0F, &mut pred[0], &mut idx[0]);
                            l8[k * 2 + 1] = ima_decode_nibble(lb >> 4, &mut pred[0], &mut idx[0]);
                            let rb = w.data[p + 4 + k];
                            r8[k * 2] = ima_decode_nibble(rb & 0x0F, &mut pred[1], &mut idx[1]);
                            r8[k * 2 + 1] = ima_decode_nibble(rb >> 4, &mut pred[1], &mut idx[1]);
                        }
                        for k in 0..8 {
                            if (samples.len() / 2) >= max_frames {
                                break;
                            }
                            samples.push(l8[k]);
                            samples.push(r8[k]);
                        }
                        p += 8;
                    }
                }
                off = blk_end;
            }
        }
        _ => return Err("WAV: Unsupported sub-codec"),
    }

    Ok(DecodedPcm {
        info,
        sample_rate: w.sample_rate,
        channels: ch as u8,
        samples,
    })
}

/// Encodes signed 16-bit interleaved PCM samples into a standards-compliant RIFF `.wav` byte vector.
#[allow(dead_code)]
pub fn encode_wav_pcm16(samples: &[i16], sample_rate: u32, channels: u16) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let block_align = channels * 2;
    let byte_rate = sample_rate.saturating_mul(block_align as u32);

    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}
