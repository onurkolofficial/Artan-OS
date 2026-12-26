//! # Ogg Container (`.ogg`, `.oga`, `.opus`) Demuxer — Vorbis, Opus & Ogg-FLAC (`kernel/src/audio/ogg.rs`)
//!
//! Pure-integer zero-dependency `"OggS"` page parser supporting:
//! - **Ogg Vorbis (`\x01vorbis`):** Identification header + `\x03vorbis` Vorbis Comments + exact granule duration,
//! - **Ogg Opus (`OpusHead`):** Channel/pre-skip/rate header + `OpusTags` Vorbis Comments + 48 kHz granule duration,
//! - **Ogg FLAC (`\x7fFLAC`):** Reassembles embedded FLAC stream and delegates directly to `flac.rs` (100% playable!).

use alloc::vec::Vec;

use super::flac;
use super::{parse_vorbis_comments, AudioFormat, AudioInfo, DecodedPcm};

struct OggPage<'a> {
    granule_pos: u64,
    payload: &'a [u8],
    next_off: usize,
}

fn read_ogg_page(bytes: &[u8], off: usize) -> Option<OggPage<'_>> {
    if off + 27 > bytes.len() || &bytes[off..off + 4] != b"OggS" {
        return None;
    }
    let granule_pos = u64::from_le_bytes([
        bytes[off + 6],
        bytes[off + 7],
        bytes[off + 8],
        bytes[off + 9],
        bytes[off + 10],
        bytes[off + 11],
        bytes[off + 12],
        bytes[off + 13],
    ]);
    let seg_count = bytes[off + 26] as usize;
    let seg_start = off + 27;
    if seg_start + seg_count > bytes.len() {
        return None;
    }
    let mut payload_len = 0usize;
    for &s in &bytes[seg_start..seg_start + seg_count] {
        payload_len += s as usize;
    }
    let body_start = seg_start + seg_count;
    let body_end = body_start.saturating_add(payload_len).min(bytes.len());
    Some(OggPage {
        granule_pos,
        payload: &bytes[body_start..body_end],
        next_off: body_end,
    })
}

/// Scans the last 64 KiB of an Ogg file to locate the final page's valid `granule_pos`.
fn find_last_granule(bytes: &[u8]) -> u64 {
    let start = bytes.len().saturating_sub(65_536);
    let mut last = 0u64;
    let mut pos = start;
    while pos + 27 <= bytes.len() {
        if &bytes[pos..pos + 4] == b"OggS" {
            if let Some(p) = read_ogg_page(bytes, pos) {
                if p.granule_pos != u64::MAX {
                    last = p.granule_pos;
                }
                pos = p.next_off.max(pos + 4);
                continue;
            }
        }
        pos += 1;
    }
    last
}

/// Probes an Ogg container (`.ogg`, `.oga`, `.opus`) for Vorbis, Opus, or Ogg-FLAC metadata & tags.
pub fn probe_ogg(bytes: &[u8]) -> Result<AudioInfo, &'static str> {
    let p0 = read_ogg_page(bytes, 0).ok_or("OGG: Invalid 'OggS' header")?;
    let p1 = read_ogg_page(bytes, p0.next_off);
    let last_granule = find_last_granule(bytes);

    // 1. Ogg Vorbis (`\x01vorbis`)
    if p0.payload.len() >= 30 && &p0.payload[0..7] == b"\x01vorbis" {
        let channels = p0.payload[11];
        let sample_rate = u32::from_le_bytes([
            p0.payload[12],
            p0.payload[13],
            p0.payload[14],
            p0.payload[15],
        ]);
        let br_nom = i32::from_le_bytes([
            p0.payload[20],
            p0.payload[21],
            p0.payload[22],
            p0.payload[23],
        ]);
        let duration_ms = if sample_rate > 0 && last_granule > 0 {
            (last_granule * 1000) / (sample_rate as u64)
        } else {
            0
        };
        let mut info = AudioInfo::empty(AudioFormat::OggVorbis, "Ogg Vorbis");
        info.sample_rate = sample_rate;
        info.channels = channels;
        info.bits_per_sample = 16;
        info.bitrate_kbps = if br_nom > 0 {
            (br_nom as u32) / 1000
        } else if duration_ms > 0 {
            (((bytes.len() as u64) * 8) / duration_ms) as u32
        } else {
            0
        };
        info.duration_ms = duration_ms;
        info.playable = true;
        if let Some(pg1) = p1 {
            if pg1.payload.len() > 7 && &pg1.payload[0..7] == b"\x03vorbis" {
                let (t, a, al) = parse_vorbis_comments(&pg1.payload[7..]);
                info.title = t;
                info.artist = a;
                info.album = al;
            }
        }
        return Ok(info);
    }

    // 2. Ogg Opus (`OpusHead`)
    if p0.payload.len() >= 19 && &p0.payload[0..8] == b"OpusHead" {
        let channels = p0.payload[9];
        let pre_skip = u16::from_le_bytes([p0.payload[10], p0.payload[11]]) as u64;
        let orig_sr = u32::from_le_bytes([
            p0.payload[12],
            p0.payload[13],
            p0.payload[14],
            p0.payload[15],
        ]);
        // Opus always decodes at 48 kHz granule clock!
        let duration_ms = if last_granule > pre_skip {
            ((last_granule - pre_skip) * 1000) / 48_000
        } else {
            0
        };
        let mut info = AudioInfo::empty(AudioFormat::OggOpus, "Ogg Opus");
        info.sample_rate = if orig_sr > 0 { orig_sr } else { 48_000 };
        info.channels = channels;
        info.bits_per_sample = 16;
        info.bitrate_kbps = if duration_ms > 0 {
            (((bytes.len() as u64) * 8) / duration_ms) as u32
        } else {
            0
        };
        info.duration_ms = duration_ms;
        info.playable = true;
        if let Some(pg1) = p1 {
            if pg1.payload.len() > 8 && &pg1.payload[0..8] == b"OpusTags" {
                let (t, a, al) = parse_vorbis_comments(&pg1.payload[8..]);
                info.title = t;
                info.artist = a;
                info.album = al;
            }
        }
        return Ok(info);
    }

    // 3. Ogg FLAC (`\x7fFLAC` -> embedded native FLAC stream starting at payload offset 9!)
    if p0.payload.len() >= 51 && &p0.payload[0..5] == b"\x7fFLAC" && &p0.payload[9..13] == b"fLaC" {
        let reassembled = reassemble_ogg_flac(bytes);
        let mut info = flac::probe_flac(&reassembled)?;
        info.format = AudioFormat::OggFlac;
        info.codec = "Ogg FLAC";
        return Ok(info);
    }

    Err("OGG: Unknown Ogg logical bitstream codec")
}

fn reassemble_ogg_flac(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut off = 0usize;
    let mut first = true;
    while let Some(pg) = read_ogg_page(bytes, off) {
        if first {
            if pg.payload.len() > 9 {
                out.extend_from_slice(&pg.payload[9..]);
            }
            first = false;
        } else {
            out.extend_from_slice(pg.payload);
        }
        if pg.next_off <= off {
            break;
        }
        off = pg.next_off;
    }
    out
}

/// Decodes playable Ogg streams (Ogg Vorbis via fixed-point decoder & Ogg-FLAC).
pub fn decode_ogg(bytes: &[u8], max_seconds: u32) -> Result<DecodedPcm, &'static str> {
    let p0 = read_ogg_page(bytes, 0).ok_or("OGG: Invalid 'OggS' header")?;
    if p0.payload.len() >= 30 && &p0.payload[0..7] == b"\x01vorbis" {
        return super::vorbis::decode_ogg_vorbis(bytes, max_seconds);
    }
    if p0.payload.len() >= 51 && &p0.payload[0..5] == b"\x7fFLAC" && &p0.payload[9..13] == b"fLaC" {
        let reassembled = reassemble_ogg_flac(bytes);
        let mut dec = flac::decode_flac(&reassembled, max_seconds)?;
        dec.info.format = AudioFormat::OggFlac;
        dec.info.codec = "Ogg FLAC";
        return Ok(dec);
    }
    Err("OGG: Opus metadata supported; Ogg Vorbis and Ogg-FLAC are playable")
}
