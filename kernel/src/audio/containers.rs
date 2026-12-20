//! # ISO BMFF (`.m4a`) & ADTS (`.aac`) Audio Probers (`kernel/src/audio/containers.rs`)
//!
//! Pure-integer metadata parsers for `.m4a` (MP4 Audio: AAC / ALAC) and raw ADTS `.aac`.

use super::{AudioFormat, AudioInfo};

const ADTS_SAMPLE_RATES: [u32; 16] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350, 0, 0, 0,
];

#[inline]
fn be_u32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Probes raw ADTS `.aac` (`0xFFFx`) frames for profile, sample rate, channels, and approximate duration.
pub fn probe_adts_aac(bytes: &[u8]) -> Result<AudioInfo, &'static str> {
    if bytes.len() < 7 || bytes[0] != 0xFF || (bytes[1] & 0xF6) != 0xF0 {
        return Err("AAC: Invalid ADTS sync header");
    }
    let profile = (bytes[2] >> 6) & 0x03;
    let sr_idx = ((bytes[2] >> 2) & 0x0F) as usize;
    let ch = (((bytes[2] & 0x01) << 2) | ((bytes[3] >> 6) & 0x03)).max(1);
    let sample_rate = ADTS_SAMPLE_RATES[sr_idx];
    if sample_rate == 0 {
        return Err("AAC: Invalid ADTS sample rate index");
    }

    // Walk ADTS frames to count total frames (1024 samples/frame) for exact duration.
    let mut off = 0usize;
    let mut frames = 0u64;
    while off + 7 <= bytes.len() && bytes[off] == 0xFF && (bytes[off + 1] & 0xF6) == 0xF0 {
        let flen = (((bytes[off + 3] & 0x03) as usize) << 11)
            | ((bytes[off + 4] as usize) << 3)
            | (((bytes[off + 5] >> 5) & 0x07) as usize);
        if flen < 7 || off + flen > bytes.len() {
            break;
        }
        frames += 1;
        off += flen;
        if frames >= 200_000 {
            break;
        }
    }

    let duration_ms = (frames * 1024 * 1000) / (sample_rate as u64);
    let bitrate_kbps = if duration_ms > 0 {
        (((bytes.len() as u64) * 8) / duration_ms) as u32
    } else {
        0
    };
    let codec = match profile {
        0 => "AAC Main",
        1 => "AAC-LC",
        2 => "AAC SSR",
        _ => "AAC LTP",
    };

    let mut info = AudioInfo::empty(AudioFormat::Aac, codec);
    info.sample_rate = sample_rate;
    info.channels = ch;
    info.bits_per_sample = 16;
    info.bitrate_kbps = bitrate_kbps;
    info.duration_ms = duration_ms;
    info.playable = false;
    Ok(info)
}

/// Probes an ISO BMFF `.m4a` audio file (`ftyp`, `moov` -> `mvhd`, `stsd` `mp4a`/`alac`).
pub fn probe_m4a(bytes: &[u8]) -> Result<AudioInfo, &'static str> {
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        return Err("M4A: Missing ISO BMFF 'ftyp' box");
    }
    let mut info = AudioInfo::empty(AudioFormat::M4a, "M4A / AAC");
    info.sample_rate = 44_100;
    info.channels = 2;
    info.bits_per_sample = 16;

    // Lightweight scan of top-level & nested boxes for `mvhd` duration and `mp4a`/`alac` descriptor.
    let mut off = 0usize;
    while off + 8 <= bytes.len() {
        let sz = be_u32(bytes, off) as usize;
        let btype = &bytes[off + 4..off + 8];
        let next = if sz == 0 {
            bytes.len()
        } else if sz < 8 {
            break;
        } else {
            off.saturating_add(sz).min(bytes.len())
        };
        if btype == b"moov" {
            scan_m4a_moov(&bytes[off + 8..next], &mut info);
            break;
        }
        off = next;
    }
    if info.duration_ms > 0 {
        info.bitrate_kbps = (((bytes.len() as u64) * 8) / info.duration_ms) as u32;
    }
    Ok(info)
}

fn scan_m4a_moov(buf: &[u8], info: &mut AudioInfo) {
    let mut off = 0usize;
    while off + 8 <= buf.len() {
        let sz = be_u32(buf, off) as usize;
        let btype = &buf[off + 4..off + 8];
        if sz < 8 || off + sz > buf.len() {
            break;
        }
        let body = &buf[off + 8..off + sz];
        if btype == b"mvhd" && body.len() >= 20 {
            let ver = body[0];
            if ver == 0 && body.len() >= 20 {
                let scale = be_u32(body, 12).max(1) as u64;
                let dur = be_u32(body, 16) as u64;
                info.duration_ms = (dur * 1000) / scale;
            } else if ver == 1 && body.len() >= 32 {
                let scale = be_u32(body, 20).max(1) as u64;
                let dur = u64::from_be_bytes([
                    body[24], body[25], body[26], body[27], body[28], body[29], body[30], body[31],
                ]);
                info.duration_ms = (dur * 1000) / scale;
            }
        } else if btype == b"trak" || btype == b"mdia" || btype == b"minf" || btype == b"stbl" {
            scan_m4a_moov(body, info);
        } else if btype == b"stsd" && body.len() >= 36 {
            let ent = &body[8..];
            if ent.len() >= 36 {
                let fourcc = &ent[4..8];
                if fourcc == b"mp4a" {
                    info.codec = "M4A AAC";
                } else if fourcc == b"alac" {
                    info.codec = "M4A ALAC";
                }
                let ch = u16::from_be_bytes([ent[24], ent[25]]);
                let sr_hi = u16::from_be_bytes([ent[32], ent[33]]) as u32;
                if (1..=8).contains(&ch) {
                    info.channels = ch as u8;
                }
                if sr_hi >= 8000 {
                    info.sample_rate = sr_hi;
                }
            }
        }
        off += sz;
    }
}
