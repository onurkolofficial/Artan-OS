//! # MPEG Audio (`.mp3`, `.mp2`, `.mp1`) & ID3v2 / ID3v1 Parser (`kernel/src/audio/mp3.rs`)
//!
//! Pure-integer zero-dependency MPEG-1/2/2.5 audio container prober:
//! - Full **ID3v2.2 / v2.3 / v2.4** parser (`TIT2`/`TT2` Title, `TPE1`/`TP1` Artist,
//!   `TALB`/`TAL` Album across Latin-1, UTF-8, and UTF-16LE/BE),
//! - Trailing **ID3v1** (`"TAG"`) parser fallback,
//! - MPEG frame sync verification, Layer I/II/III bitrate & sample rate tables,
//!   and **Xing / Info / VBRI** VBR header duration calculation.

use alloc::string::String;

use super::{AudioFormat, AudioInfo};

const BITRATES_V1_L3: [u32; 16] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0];
const BITRATES_V1_L2: [u32; 16] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0];
const BITRATES_V1_L1: [u32; 16] = [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448, 0];
const BITRATES_V2_L23: [u32; 16] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0];
const BITRATES_V2_L1: [u32; 16] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256, 0];

const SAMPLERATES_V1: [u32; 4] = [44_100, 48_000, 32_000, 0];
const SAMPLERATES_V2: [u32; 4] = [22_050, 24_000, 16_000, 0];
const SAMPLERATES_V25: [u32; 4] = [11_025, 12_000, 8_000, 0];

fn decode_id3_text(payload: &[u8]) -> String {
    if payload.is_empty() {
        return String::new();
    }
    let enc = payload[0];
    let body = &payload[1..];
    match enc {
        // 0 = ISO-8859-1, 3 = UTF-8
        0 | 3 => {
            let end = body.iter().position(|&b| b == 0).unwrap_or(body.len());
            if enc == 3 {
                String::from(core::str::from_utf8(&body[..end]).unwrap_or("").trim())
            } else {
                let mut s = String::new();
                for &b in &body[..end] {
                    if b >= 0x20 {
                        s.push(b as char);
                    }
                }
                String::from(s.trim())
            }
        }
        // 1 = UTF-16 with BOM, 2 = UTF-16BE
        1 | 2 => {
            let (be, slice) = if enc == 1 && body.len() >= 2 {
                if body[0] == 0xFE && body[1] == 0xFF {
                    (true, &body[2..])
                } else if body[0] == 0xFF && body[1] == 0xFE {
                    (false, &body[2..])
                } else {
                    (false, body)
                }
            } else {
                (true, body)
            };
            let mut s = String::new();
            let mut i = 0usize;
            while i + 1 < slice.len() {
                let u = if be {
                    u16::from_be_bytes([slice[i], slice[i + 1]])
                } else {
                    u16::from_le_bytes([slice[i], slice[i + 1]])
                };
                if u == 0 {
                    break;
                }
                if let Some(ch) = char::from_u32(u as u32) {
                    s.push(ch);
                }
                i += 2;
            }
            String::from(s.trim())
        }
        _ => String::new(),
    }
}

fn parse_id3v2(bytes: &[u8]) -> (usize, String, String, String) {
    let mut title = String::new();
    let mut artist = String::new();
    let mut album = String::new();
    if bytes.len() < 10 || &bytes[0..3] != b"ID3" {
        return (0, title, artist, album);
    }
    let ver = bytes[3];
    let total_tag = (((bytes[6] & 0x7F) as usize) << 21)
        | (((bytes[7] & 0x7F) as usize) << 14)
        | (((bytes[8] & 0x7F) as usize) << 7)
        | ((bytes[9] & 0x7F) as usize);
    let tag_end = (10 + total_tag).min(bytes.len());
    let mut pos = 10usize;

    if ver == 2 {
        // ID3v2.2: 3-byte frame ID + 3-byte big-endian size
        while pos + 6 <= tag_end {
            let fid = &bytes[pos..pos + 3];
            if fid[0] == 0 {
                break;
            }
            let fsz = ((bytes[pos + 3] as usize) << 16)
                | ((bytes[pos + 4] as usize) << 8)
                | (bytes[pos + 5] as usize);
            pos += 6;
            if fsz == 0 || pos + fsz > tag_end {
                break;
            }
            let body = &bytes[pos..pos + fsz];
            if fid == b"TT2" && title.is_empty() {
                title = decode_id3_text(body);
            } else if fid == b"TP1" && artist.is_empty() {
                artist = decode_id3_text(body);
            } else if fid == b"TAL" && album.is_empty() {
                album = decode_id3_text(body);
            }
            pos += fsz;
        }
    } else if ver == 3 || ver == 4 {
        // ID3v2.3 / v2.4: 4-byte frame ID + 4-byte size + 2-byte flags
        while pos + 10 <= tag_end {
            let fid = &bytes[pos..pos + 4];
            if fid[0] == 0 {
                break;
            }
            let fsz = if ver == 4 {
                (((bytes[pos + 4] & 0x7F) as usize) << 21)
                    | (((bytes[pos + 5] & 0x7F) as usize) << 14)
                    | (((bytes[pos + 6] & 0x7F) as usize) << 7)
                    | ((bytes[pos + 7] & 0x7F) as usize)
            } else {
                u32::from_be_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]])
                    as usize
            };
            pos += 10;
            if fsz == 0 || pos + fsz > tag_end {
                break;
            }
            let body = &bytes[pos..pos + fsz];
            if fid == b"TIT2" && title.is_empty() {
                title = decode_id3_text(body);
            } else if fid == b"TPE1" && artist.is_empty() {
                artist = decode_id3_text(body);
            } else if fid == b"TALB" && album.is_empty() {
                album = decode_id3_text(body);
            }
            pos += fsz;
        }
    }

    (tag_end, title, artist, album)
}

fn parse_id3v1(bytes: &[u8], title: &mut String, artist: &mut String, album: &mut String) {
    if bytes.len() < 128 {
        return;
    }
    let tail = &bytes[bytes.len() - 128..];
    if &tail[0..3] != b"TAG" {
        return;
    }
    let clean = |s: &[u8]| -> String {
        let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
        String::from(core::str::from_utf8(&s[..end]).unwrap_or("").trim())
    };
    if title.is_empty() {
        *title = clean(&tail[3..33]);
    }
    if artist.is_empty() {
        *artist = clean(&tail[33..63]);
    }
    if album.is_empty() {
        *album = clean(&tail[63..93]);
    }
}

/// Probes an MPEG-1/2/2.5 audio file (`.mp3`/`.mp2`/`.mp1`) for stream metadata & ID3 tags.
pub fn probe_mp3(bytes: &[u8]) -> Result<AudioInfo, &'static str> {
    let (audio_start, mut title, mut artist, mut album) = parse_id3v2(bytes);
    parse_id3v1(bytes, &mut title, &mut artist, &mut album);

    let scan_limit = (audio_start + 8192).min(bytes.len());
    let mut frame_off = None;
    let mut ver_id = 0u8;
    let mut layer = 0u8;
    let mut bitrate_kbps = 0u32;
    let mut sample_rate = 0u32;
    let mut channels = 2u8;

    let mut i = audio_start;
    while i + 4 <= scan_limit {
        if bytes[i] == 0xFF && (bytes[i + 1] & 0xE0) == 0xE0 {
            let v = (bytes[i + 1] >> 3) & 0x03; // 3=MPEG1, 2=MPEG2, 0=MPEG2.5
            let l = (bytes[i + 1] >> 1) & 0x03; // 1=L3, 2=L2, 3=L1
            let br_i = ((bytes[i + 2] >> 4) & 0x0F) as usize;
            let sr_i = ((bytes[i + 2] >> 2) & 0x03) as usize;
            let mode = (bytes[i + 3] >> 6) & 0x03;

            if v != 1 && l != 0 && br_i != 0 && br_i != 15 && sr_i != 3 {
                let br = match (v, l) {
                    (3, 1) => BITRATES_V1_L3[br_i],
                    (3, 2) => BITRATES_V1_L2[br_i],
                    (3, 3) => BITRATES_V1_L1[br_i],
                    (_, 3) => BITRATES_V2_L1[br_i],
                    _ => BITRATES_V2_L23[br_i],
                };
                let sr = match v {
                    3 => SAMPLERATES_V1[sr_i],
                    2 => SAMPLERATES_V2[sr_i],
                    0 => SAMPLERATES_V25[sr_i],
                    _ => 0,
                };
                if br > 0 && sr > 0 {
                    frame_off = Some(i);
                    ver_id = v;
                    layer = l;
                    bitrate_kbps = br;
                    sample_rate = sr;
                    channels = if mode == 3 { 1 } else { 2 };
                    break;
                }
            }
        }
        i += 1;
    }

    let Some(foff) = frame_off else {
        return Err("MP3: No valid MPEG audio frame header found");
    };

    let samples_per_frame: u64 = match (ver_id, layer) {
        (_, 3) => 384,
        (3, _) => 1152,
        (_, 2) => 1152,
        _ => 576,
    };

    // Inspect optional Xing / Info / VBRI VBR header for exact total frame count.
    let side_info: usize = match (ver_id, channels) {
        (3, 1) => 17,
        (3, _) => 32,
        (_, 1) => 9,
        _ => 17,
    };
    let mut vbr_frames: Option<u32> = None;
    let xing_off = foff + 4 + side_info;
    if xing_off + 12 <= bytes.len()
        && (&bytes[xing_off..xing_off + 4] == b"Xing" || &bytes[xing_off..xing_off + 4] == b"Info")
    {
        let flags = u32::from_be_bytes([
            bytes[xing_off + 4],
            bytes[xing_off + 5],
            bytes[xing_off + 6],
            bytes[xing_off + 7],
        ]);
        if (flags & 1) != 0 {
            vbr_frames = Some(u32::from_be_bytes([
                bytes[xing_off + 8],
                bytes[xing_off + 9],
                bytes[xing_off + 10],
                bytes[xing_off + 11],
            ]));
        }
    } else if foff + 36 + 18 <= bytes.len() && &bytes[foff + 36..foff + 40] == b"VBRI" {
        vbr_frames = Some(u32::from_be_bytes([
            bytes[foff + 50],
            bytes[foff + 51],
            bytes[foff + 52],
            bytes[foff + 53],
        ]));
    }

    let id3v1_tail = if bytes.len() >= 128 && &bytes[bytes.len() - 128..bytes.len() - 125] == b"TAG" {
        128usize
    } else {
        0
    };
    let audio_bytes = bytes.len().saturating_sub(foff).saturating_sub(id3v1_tail) as u64;

    let duration_ms = if let Some(frames) = vbr_frames {
        ((frames as u64) * samples_per_frame * 1000) / (sample_rate as u64)
    } else if bitrate_kbps > 0 {
        (audio_bytes * 8) / (bitrate_kbps as u64)
    } else {
        0
    };

    let codec = match (ver_id, layer) {
        (3, 1) => "MPEG-1 Layer III",
        (3, 2) => "MPEG-1 Layer II",
        (3, 3) => "MPEG-1 Layer I",
        (2, 1) => "MPEG-2 Layer III",
        (0, 1) => "MPEG-2.5 Layer III",
        _ => "MPEG Audio",
    };

    let mut info = AudioInfo::empty(AudioFormat::Mp3, codec);
    info.sample_rate = sample_rate;
    info.channels = channels;
    info.bits_per_sample = 16;
    info.bitrate_kbps = bitrate_kbps;
    info.duration_ms = duration_ms;
    info.playable = false;
    info.title = title;
    info.artist = artist;
    info.album = album;
    Ok(info)
}
